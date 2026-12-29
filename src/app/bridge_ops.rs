//! 桥接进程的生命周期、请求发送与响应收取。

use super::*;

/// 判断错误是否表示底层物理连接已经断开（而非 SQL 语法 / 权限错误）。
fn is_connection_drop_error(sql_state: Option<&str>, error: &str) -> bool {
    if sql_state.is_some_and(|s| s.starts_with("08")) {
        return true;
    }
    let lower = error.to_ascii_lowercase();
    const AUTH_FAILURES: &[&str] = &[
        "access denied",
        "invalid username",
        "authentication failed",
        "password authentication",
        "ora-01017",
        "login failed",
        "权限不足",
    ];
    if AUTH_FAILURES.iter().any(|s| lower.contains(s)) {
        return false;
    }
    const DROP_MARKERS: &[&str] = &[
        "connection is closed",
        "connection closed",
        "communications link failure",
        "connection reset",
        "broken pipe",
        "socket",
        "unexpected eof",
        "server closed the connection",
        "no more data",
        "connection refused",
        "link failure",
        "connection has been closed",
        "连接已关闭",
        "连接被重置",
        "连接已断开",
        "通信链路",
        "网络中断",
    ];
    DROP_MARKERS.iter().any(|s| lower.contains(s))
}

/// 仅重放幂等的读取类命令，写入与事务类命令绝不自动重放。
///
/// 名字必须与实际发给 Java 的命令一致（`foreignKeys` / `table_stats` 等），否则断线重连后
/// 对应标签页会静默停在「加载中」。
fn is_replayable_cmd(cmd: &str) -> bool {
    matches!(
        cmd,
        "connect"
            | "ping"
            | "query"
            | "explain"
            | "open_table"
            | "columns"
            | "foreignKeys"
            | "objects"
            | "catalogs"
            | "schemas"
            | "ddl"
            | "cell_value"
            | "er_model"
            | "table_stats"
            | "indexes"
            | "triggers"
    )
}

/// 传输类命令本身就是长任务，并且自带进度 UI：导出 / 整文件执行 / 批量导入可能跑几十分钟，
/// 给它们设超时会把一次正常的大表导出误判成「桥接无响应」。因此它们豁免 pending 超时清扫，
/// 只对有界的读取 / 元数据类命令生效。
fn is_long_running_cmd(cmd: &str) -> bool {
    matches!(
        cmd,
        "export_sql" | "export_csv" | "execute_file" | "import_rows"
    )
}

/// 数据页保存与 DDL 元数据请求可能远超客户端阈值：前者是一个 `execute` 里串行执行的
/// 多条 DML，后者可能被元数据锁或复杂对象拖住。对它们做客户端超时会让界面先报失败、
/// 而数据库仍在继续，因此不参与 pending 清扫。
fn is_long_running_action(action: &PendingAction) -> bool {
    matches!(
        action,
        PendingAction::SchemaMutation(_) | PendingAction::StructureDdl(_)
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

    fn send_logged(
        &mut self,
        cmd: &str,
        params: Value,
        action: PendingAction,
        retried: bool,
    ) -> bool {
        let Some(bridge) = self.bridge.as_ref() else {
            self.status = crate::i18n::tr("s0007");
            return false;
        };
        match bridge.send(cmd, params.clone()) {
            Ok(id) => {
                self.track_pending(id, cmd, action.clone());
                self.request_log
                    .insert(id, (cmd.to_string(), params, action, retried));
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

    /// Registers an in-flight request together with the command name and the moment it was
    /// sent, so `timeout_pending_requests` can tell bounded reads from long transfers.
    fn track_pending(&mut self, id: u64, cmd: &str, action: PendingAction) {
        self.pending.insert(id, action);
        self.pending_sent
            .insert(id, (cmd.to_string(), std::time::Instant::now()));
    }

    pub(super) fn start_bridge(&mut self, waker: cpui::Waker) {
        let client = BridgeClient::new(waker);
        match client.restart(&self.config.settings) {
            Ok((configure_id, info_id)) => {
                self.track_pending(configure_id, "configure", PendingAction::Configure);
                self.track_pending(info_id, "info", PendingAction::BridgeInfo);
                self.status = crate::i18n::tr("s0008");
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
        self.pending_sent.clear();
        if let Some(bridge) = self.bridge.as_ref() {
            match bridge.restart(&self.config.settings) {
                Ok((configure_id, info_id)) => {
                    self.track_pending(configure_id, "configure", PendingAction::Configure);
                    self.track_pending(info_id, "info", PendingAction::BridgeInfo);
                    self.status = crate::i18n::tr("s0010");
                    self.toast = Some((crate::i18n::tr("s0011"), false));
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
        if !profile.ssh_host.trim().is_empty()
            && self.ssh.current_url(&profile.id, &profile.url).is_none()
        {
            // Tunnel needs to be re-established asynchronously; cannot replay immediately.
            return;
        }
        self.status = crate::i18n::tr_args("s0938", &[("conn_id", &(conn_id))]);
        self.connect_profile(&profile);
        // `connect_profile` already sends a fresh `connect` for this session. Replaying the
        // original request on top of it would connect twice: Java drops the first session
        // (`sessions.remove` + `old.close()`), answers with two `Connect` responses and
        // issues duplicate `catalogs` requests.
        if cmd == "connect" {
            return;
        }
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
            | PendingAction::Source(tab) => {
                self.tabs
                    .iter()
                    .find(|t| t.id == *tab)
                    .and_then(|t| match &t.kind {
                        TabKind::SqlEditor(e) => e.conn_id.clone(),
                        TabKind::DataGrid(g) => Some(g.conn_id.clone()),
                        TabKind::Structure(s) => Some(s.conn_id.clone()),
                        _ => None,
                    })
            }
            PendingAction::SchemaMutation(ctx) => Some(ctx.conn_id.clone()),
            _ => None,
        }
    }

    pub(super) fn drain_responses(&mut self) {
        let Some(responses) = self.bridge.as_ref().map(|b| b.drain()) else {
            return;
        };
        for resp in responses {
            self.pending_sent.remove(&resp.id);
            let action = self.pending.remove(&resp.id);
            if let Some(action) = action {
                self.handle_response(resp, action);
            }
        }
    }

    /// 超时阈值：有界读取 / 元数据类命令的响应时间上限。
    ///
    /// `query_timeout` 是发给服务端的语句超时；桥接侧还要算上取数、序列化与进程间传输，
    /// 所以放宽到 `query_timeout * 2 + 30` 秒。阈值宁可偏大：误判一次正常请求为超时，
    /// 比让标签页永远停在「加载中」更糟。
    fn pending_timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.config.settings.query_timeout * 2 + 30)
    }

    /// 定期清扫长时间收不到响应的在途请求，按合成失败响应收尾。
    ///
    /// 桥接进程还活着时没有任何兜底：驱动 native 代码把输出写到 stdout（`System.setOut`
    /// 拦不住 JNI），或某一行响应被截断，`bridge` 只会记日志并丢弃那一行，对应 id 的响应
    /// 永远不会来，标签页和导入流程就永久停在「加载中」。这里给每个在途请求记下发出时间，
    /// 超时后走与 `fail_pending_requests` 相同的失败分支，让界面拿到明确错误。
    ///
    /// 传输类命令（`export_sql` / `export_csv` / `execute_file` / `import_rows`）本身就是
    /// 长任务且自带进度 UI，**不设超时**，见 `is_long_running_cmd`。
    pub(super) fn timeout_pending_requests(&mut self) {
        if self.pending.is_empty() || self.pending_sent.is_empty() {
            return;
        }
        let Some(bridge) = self.bridge.as_ref() else {
            return;
        };
        if !bridge.is_alive() {
            // 桥接已退出时由 `fail_pending_requests` 统一收尾，避免同一批请求报两次错。
            return;
        }
        let limit = self.pending_timeout();
        let now = std::time::Instant::now();
        let pending = &self.pending;
        // Drop bookkeeping for ids that are no longer in flight so the map cannot grow forever.
        self.pending_sent.retain(|id, _| pending.contains_key(id));
        let expired: Vec<u64> = self
            .pending_sent
            .iter()
            .filter(|(id, (cmd, sent))| {
                let long_running = is_long_running_cmd(cmd)
                    || pending.get(*id).is_some_and(is_long_running_action);
                !long_running && now.duration_since(*sent) >= limit && pending.contains_key(*id)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            let Some((cmd, _)) = self.pending_sent.remove(&id) else {
                continue;
            };
            let Some(action) = self.pending.remove(&id) else {
                continue;
            };
            // `cancel` 的响应只是信息性的（桥接可能正在取消一条长语句），不参与超时判定。
            if matches!(action, PendingAction::Cancel(_)) {
                self.pending.insert(id, action);
                self.pending_sent.insert(id, (cmd, now));
                continue;
            }
            // 丢弃重放记录：超时请求即使稍后真的返回，也不能再被自动重放一次。
            self.request_log.remove(&id);
            let reason = crate::i18n::tr_args(
                "s1007",
                &[("id", &id), ("cmd", &cmd), ("seconds", &limit.as_secs())],
            );
            crate::logging::error(&reason);
            let resp = Response {
                id,
                ok: false,
                data: Value::Null,
                error: Some(reason),
                sql_state: None,
                vendor_code: None,
            };
            self.handle_response(resp, action);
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
            .unwrap_or_else(|| crate::i18n::tr("s0012"));
        crate::logging::error(&crate::i18n::tr_args(
            "s0823",
            &[("arg0", &self.pending.len())],
        ));
        let pending = std::mem::take(&mut self.pending);
        self.pending_sent.clear();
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
