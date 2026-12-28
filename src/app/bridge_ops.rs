//! 桥接进程的生命周期、请求发送与响应收取。

use super::*;

/// 判断错误是否表示底层物理连接已经断开（而非 SQL 语法 / 权限错误）。
fn is_connection_drop_error(sql_state: Option<&str>, error: &str) -> bool {
    if sql_state.is_some_and(|s| s.starts_with("08")) {
        return true;
    }
    let lower = error.to_ascii_lowercase();
    const AUTH_FAILURES: &[&str] = &[
        "access denied", "invalid username", "authentication failed", "password authentication",
        "ora-01017", "login failed", "权限不足",
    ];
    if AUTH_FAILURES.iter().any(|s| lower.contains(s)) {
        return false;
    }
    const DROP_MARKERS: &[&str] = &[
        "connection is closed", "connection closed", "communications link failure",
        "connection reset", "broken pipe", "socket", "unexpected eof", "server closed the connection",
        "no more data", "connection refused", "link failure", "connection has been closed",
        "连接已关闭", "连接被重置", "连接已断开", "通信链路", "网络中断",
    ];
    DROP_MARKERS.iter().any(|s| lower.contains(s))
}

/// 仅重放幂等的读取类命令，写入与事务类命令绝不自动重放。
fn is_replayable_cmd(cmd: &str) -> bool {
    matches!(
        cmd,
        "connect"
            | "ping"
            | "query"
            | "explain"
            | "open_table"
            | "columns"
            | "foreign_keys"
            | "complete_columns"
            | "objects"
            | "catalogs"
            | "schemas"
            | "ddl"
            | "source"
            | "cell_value"
            | "object_browser"
            | "er_model"
            | "table_stat"
    )
}

use serde_json::Value;

use crate::bridge::protocol::Response;
use crate::model::{DbNode, NodeKind, PendingAction};

impl Workbench {
    /// Sends a command to the bridge. Returns false when the request could not be queued,
    /// so callers that wait for a response can fail fast instead of hanging forever.
    pub fn send(&mut self, cmd: &str, params: Value, action: PendingAction) -> bool {
        self.send_logged(cmd, params, action, false)
    }

    fn send_logged(&mut self, cmd: &str, params: Value, action: PendingAction, retried: bool) -> bool {
        let Some(bridge) = self.bridge.as_ref() else {
            self.status = crate::i18n::tr("s0007").into();
            return false;
        };
        match bridge.send(cmd, params.clone()) {
            Ok(id) => {
                self.pending.insert(id, action.clone());
                self.request_log.insert(id, (cmd.to_string(), params, action, retried));
                while self.request_log.len() > 256 {
                    let oldest = *self.request_log.keys().next().unwrap();
                    self.request_log.remove(&oldest);
                }
                true
            }
            Err(e) => {
                self.status = e.clone();
                self.toast = Some((e, true));
                false
            }
        }
    }

    pub(super) fn start_bridge(&mut self, waker: cpui::Waker) {
        let client = BridgeClient::new(waker);
        match client.restart(&self.config.settings) {
            Ok((configure_id, info_id)) => {
                self.pending.insert(configure_id, PendingAction::Configure);
                self.pending.insert(info_id, PendingAction::BridgeInfo);
                self.status = crate::i18n::tr("s0008").into();
            }
            Err(e) => {
                self.status = e.clone();
                self.toast = Some((e, true));
            }
        }
        self.bridge = Some(client);
    }

    /// Restart the Java bridge immediately. CPUI only runs `App::update` on wake events, so
    /// deferring this to `update` made "保存并重启 JDBC 桥接" appear to do nothing until the
    /// whole tool was restarted; callers now invoke it directly from the click handler.
    pub fn restart_bridge(&mut self) {
        self.connected.clear();
        self.conn_quote.clear();
        self.conn_product.clear();
        self.conn_tx.clear();
        self.column_cache.clear();
        self.ssh.stop_all();
        for root in &mut self.nodes {
            reset_loaded_children(root);
        }
        fn reset_loaded_children(node: &mut DbNode) {
            if node.kind == NodeKind::Connection {
                node.children_loaded = false;
                node.children.clear();
            }
            for child in &mut node.children {
                reset_loaded_children(child);
            }
        }
        self.sync_settings_drafts();
        // Dropping the in-flight requests means no response will ever arrive for them, so a
        // running import has to be ended explicitly instead of waiting forever.
        self.abort_import(&crate::i18n::tr("s0009"));
        self.pending.clear();
        if let Some(bridge) = self.bridge.as_ref() {
            match bridge.restart(&self.config.settings) {
                Ok((configure_id, info_id)) => {
                    self.pending.insert(configure_id, PendingAction::Configure);
                    self.pending.insert(info_id, PendingAction::BridgeInfo);
                    self.status = crate::i18n::tr("s0010").into();
                    self.toast = Some((crate::i18n::tr("s0011").into(), false));
                }
                Err(e) => {
                    self.status = e.clone();
                    self.toast = Some((e, true));
                }
            }
        }
    }

    /// 连接异常断开后自动重建会话，并把刚失败的只读请求原样重试一次。
    ///
    /// 只针对幂等的读取类命令：写入、导入、事务提交/回滚等绝不自动重放，
    /// 以免在「网络其实已送达」的情况下产生重复写入或丢失显式事务。
    pub(super) fn maybe_auto_reconnect(
        &mut self,
        resp: &crate::bridge::protocol::Response,
        action: &PendingAction,
        error: &str,
    ) {
        if !self.config.settings.auto_reconnect {
            return;
        }
        if !is_connection_drop_error(resp.sql_state.as_deref(), error) {
            return;
        }
        let Some((cmd, params, _, retried)) = self.request_log.remove(&resp.id) else {
            return;
        };
        if retried || !is_replayable_cmd(&cmd) {
            return;
        }
        let Some(conn_id) = self.conn_id_for_action(action) else {
            return;
        };
        // Explicit transactions stay on the same physical connection: reconnecting would
        // silently roll back work the user still believes is pending.
        if !self.is_auto_commit(&conn_id) {
            return;
        }
        let Some(profile) = self.profile_by_id(&conn_id) else {
            return;
        };
        if !self.connected.contains(&conn_id) && !matches!(action, PendingAction::Connect(_)) {
            return;
        }
        if !profile.ssh_host.trim().is_empty() && self.ssh.current_url(&profile.id, &profile.url).is_none() {
            // Tunnel needs to be re-established asynchronously; cannot replay immediately.
            return;
        }
        self.status = crate::i18n::tr_args("s0938", &[("conn_id", &(conn_id))]);
        self.connect_profile(&profile);
        self.send_logged(&cmd, params, action.clone(), true);
    }

    pub(super) fn conn_id_for_action(&self, action: &PendingAction) -> Option<String> {
        match action {
            PendingAction::Connect(id)
            | PendingAction::Disconnect(id)
            | PendingAction::Catalogs(id)
            | PendingAction::Schemas(id, _)
            | PendingAction::Objects(id, _, _)
            | PendingAction::CompletionColumns(id)
            | PendingAction::UseDatabase(id, _, _)
            | PendingAction::EditorSchemas(id)
            | PendingAction::Ping(id)
            | PendingAction::Cancel(id)
            | PendingAction::SetAutoCommit(id)
            | PendingAction::Commit(id)
            | PendingAction::Rollback(id)
            | PendingAction::ExecuteFile(id) => Some(id.clone()),
            PendingAction::Query(tab)
            | PendingAction::Execute(tab)
            | PendingAction::Explain(tab)
            | PendingAction::OpenTable(tab)
            | PendingAction::DataColumns(tab)
            | PendingAction::DataForeignKeys(tab)
            | PendingAction::StructureColumns(tab)
            | PendingAction::StructureIndexes(tab)
            | PendingAction::StructureFks(tab)
            | PendingAction::StructureDdl(tab)
            | PendingAction::ObjectBrowser(tab)
            | PendingAction::ErModel(tab)
            | PendingAction::Source(tab) => self.tabs.iter().find(|t| t.id == *tab).and_then(|t| {
                match &t.kind {
                    TabKind::SqlEditor(e) => e.conn_id.clone(),
                    TabKind::DataGrid(g) => Some(g.conn_id.clone()),
                    TabKind::Structure(s) => Some(s.conn_id.clone()),
                    _ => None,
                }
            }),
            PendingAction::SchemaMutation(ctx) => Some(ctx.conn_id.clone()),
            _ => None,
        }
    }

    pub(super) fn drain_responses(&mut self) {
        let Some(responses) = self.bridge.as_ref().map(|b| b.drain()) else {
            return;
        };
        for resp in responses {
            let action = self.pending.remove(&resp.id);
            if let Some(action) = action {
                self.handle_response(resp, action);
            }
        }
    }

    /// 桥接进程意外退出后，把仍在等待的请求统一按失败收尾。
    ///
    /// 不做这一步时，数据页、连接按钮会永远停在「加载中 / 连接中」：响应不会再来，
    /// `pending` 又只有收到响应才会被移除。这里用一条合成失败响应复用既有的失败分支，
    /// 让每个标签页和导入流程都能拿到明确的错误提示。
    pub(super) fn fail_pending_requests(&mut self) {
        let Some(bridge) = self.bridge.as_ref() else {
            return;
        };
        if bridge.is_alive() || self.pending.is_empty() {
            return;
        }
        let reason = bridge
            .last_error()
            .unwrap_or_else(|| crate::i18n::tr("s0012").into());
        crate::logging::error(&crate::i18n::tr_args("s0823", &[("arg0", &self.pending.len())]));
        let pending = std::mem::take(&mut self.pending);
        for (id, action) in pending {
            let resp = Response {
                id,
                ok: false,
                data: Value::Null,
                error: Some(reason.clone()),
                sql_state: None,
                vendor_code: None,
            };
            self.handle_response(resp, action);
        }
    }
}
