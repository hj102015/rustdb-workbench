//! SQL 执行：语句派发、取消与补全所需的元数据请求。

use super::tree::find_table_node;
use super::*;

use serde_json::json;

use crate::model::{DbNode, NodeKind, PendingAction, TabKind};
use crate::util;

impl Workbench {
    pub fn table_names(&self, conn_id: Option<&str>) -> Vec<(String, Option<String>)> {
        fn walk(node: &DbNode, conn: Option<&str>, out: &mut Vec<(String, Option<String>)>) {
            if matches!(node.kind, NodeKind::Table | NodeKind::View)
                && conn.is_none_or(|c| node.conn_id == c)
            {
                out.push((node.name.to_ascii_lowercase(), node.schema.clone()));
            }
            for child in &node.children {
                walk(child, conn, out);
            }
        }
        let mut out = Vec::new();
        for root in &self.nodes {
            walk(root, conn_id, &mut out);
        }
        // Tables whose columns were cached still complete even if the tree is collapsed.
        for name in self.column_cache.keys() {
            if !out.iter().any(|(known, _)| known == name) {
                out.push((name.clone(), None));
            }
        }
        out
    }

    /// Makes column metadata available to completion, requesting it once per table.
    pub fn request_completion_columns(&mut self, conn_id: &str, table: &str) {
        let key = table.to_ascii_lowercase();
        if self.column_cache.contains_key(&key) || self.bridge.is_none() {
            return;
        }
        let found = find_table_node(&self.nodes, conn_id, &key)
            .map(|n| (n.catalog.clone(), n.schema.clone(), n.name.clone()));
        let (catalog, schema, name) = found.unwrap_or((None, None, table.to_string()));
        // An empty entry marks the table as requested so repeated Ctrl+Space stays cheap.
        self.column_cache.insert(key.clone(), Vec::new());
        self.send(
            "columns",
            json!({ "session": conn_id, "catalog": catalog, "schema": schema, "table": name }),
            PendingAction::CompletionColumns(key),
        );
    }

    pub fn send_sql(
        &mut self,
        tab_id: usize,
        sql: String,
        allow_write: bool,
        explain: bool,
    ) -> bool {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return false;
        };
        let TabKind::SqlEditor(editor) = &tab.kind else {
            return false;
        };
        let Some(conn_id) = editor.conn_id.clone() else {
            self.toast = Some((crate::i18n::tr("s0045"), true));
            return false;
        };
        if !self.connected.contains(&conn_id) {
            self.toast = Some((crate::i18n::tr("s0046"), true));
            return false;
        }
        let profile = self.config.connections.iter().find(|c| c.id == conn_id);
        let profile_readonly = profile.map(|c| c.read_only).unwrap_or(false);
        let profile_production = profile.map(|c| c.production).unwrap_or(false);
        // `#` is a line comment only on MySQL / MariaDB: PostgreSQL uses it as XOR and SQL
        // Server as a temp-table prefix, so the guard must judge with the connection's dialect.
        let dialect = self.dialect_of(&conn_id).as_str();

        // A read-only connection never runs a non-read-only statement, explain included:
        // `EXPLAIN ANALYZE` really executes it, and not every driver limits itself to a plan.
        if profile_readonly && !util::sql_is_readonly_for_dialect(&sql, dialect) {
            self.toast = Some((crate::i18n::tr("s0047"), true));
            return false;
        }
        if !allow_write && !explain && !util::sql_is_readonly_for_dialect(&sql, dialect) {
            self.confirm_sql = Some(PendingSql {
                tab_id,
                conn_id,
                sql,
                explain,
                mutation: None,
            });
            return false;
        }
        if self.config.settings.confirm_production
            && profile_production
            && util::sql_is_dangerous_for_dialect(&sql, dialect)
            && !allow_write
        {
            self.confirm_sql = Some(PendingSql {
                tab_id,
                conn_id,
                sql,
                explain,
                mutation: None,
            });
            return false;
        }
        self.dispatch_sql(tab_id, conn_id, sql, explain);
        true
    }

    pub fn dispatch_sql(&mut self, tab_id: usize, conn_id: String, sql: String, explain: bool) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
            && let TabKind::SqlEditor(editor) = &mut tab.kind
        {
            editor.last_sql = sql.clone();
            editor.status = crate::i18n::tr("s0048");
        }
        let timeout = self.config.settings.query_timeout;
        let max_rows = self.config.settings.page_size as i64;
        let (catalog, schema) = self.selected_database(&conn_id).unwrap_or((None, None));
        let dialect = self.dialect_of(&conn_id).as_str();
        if explain {
            self.send(
                "explain",
                json!({ "session": conn_id, "sql": sql, "timeout": timeout,
                "catalog": catalog, "schema": schema }),
                PendingAction::Explain(tab_id),
            );
        } else if util::sql_is_readonly_for_dialect(&sql, dialect) {
            self.send(
                "query",
                json!({ "session": conn_id, "sql": sql, "maxRows": max_rows,
                "timeout": timeout, "fetchSize": 200,
                "catalog": catalog, "schema": schema }),
                PendingAction::Query(tab_id),
            );
        } else {
            self.send(
                "execute",
                json!({ "session": conn_id, "sql": sql, "maxRows": max_rows,
                "timeout": timeout, "catalog": catalog, "schema": schema }),
                PendingAction::Execute(tab_id),
            );
        }
    }

    /// Interrupts the statement running on `conn_id` (Java bridge `Statement.cancel`).
    pub fn cancel_query(&mut self, conn_id: &str) {
        let Some(bridge) = self.bridge.as_ref() else {
            self.toast = Some((crate::i18n::tr("s0007"), true));
            return;
        };
        match bridge.cancel(conn_id) {
            Ok(id) => {
                // Informational reply only: deliberately not recorded in `pending_sent`, so the
                // timeout sweep never turns a slow cancel into a failure.
                self.pending
                    .insert(id, PendingAction::Cancel(conn_id.to_string()));
                self.status = crate::i18n::tr("s0049");
            }
            Err(e) => {
                self.status = e.clone();
                self.toast = Some((e, true));
            }
        }
    }
}
