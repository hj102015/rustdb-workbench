//! 桥接进程的生命周期、请求发送与响应收取。

use super::*;

use serde_json::Value;

use crate::bridge::protocol::Response;
use crate::model::{DbNode, NodeKind, PendingAction};

impl Workbench {
    /// Sends a command to the bridge. Returns false when the request could not be queued,
    /// so callers that wait for a response can fail fast instead of hanging forever.
    pub fn send(&mut self, cmd: &str, params: Value, action: PendingAction) -> bool {
        let Some(bridge) = self.bridge.as_ref() else {
            self.status = "Java JDBC 桥接未启动".into();
            return false;
        };
        match bridge.send(cmd, params) {
            Ok(id) => {
                self.pending.insert(id, action);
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
                self.status = "Java JDBC 桥接已启动，正在扫描驱动…".into();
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
        self.abort_import("JDBC 桥接已重启，导入已中止");
        self.pending.clear();
        if let Some(bridge) = self.bridge.as_ref() {
            match bridge.restart(&self.config.settings) {
                Ok((configure_id, info_id)) => {
                    self.pending.insert(configure_id, PendingAction::Configure);
                    self.pending.insert(info_id, PendingAction::BridgeInfo);
                    self.status = "已重启 Java JDBC 桥接，正在重新扫描驱动…".into();
                    self.toast = Some(("JDBC 桥接已重启，驱动已重新加载".into(), false));
                }
                Err(e) => {
                    self.status = e.clone();
                    self.toast = Some((e, true));
                }
            }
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
            .unwrap_or_else(|| "Java JDBC 桥接进程已退出".into());
        crate::logging::error(&format!("桥接不可用，{} 个在途请求按失败处理", self.pending.len()));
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
