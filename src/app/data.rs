//! 数据页：整页加载、刷新与「有未保存修改」时的重载确认。

use super::*;

use serde_json::{Value, json};

use crate::model::{PendingAction, TabKind};

impl Workbench {
    pub(super) fn send_open_table(&mut self, tab_id: usize) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let TabKind::DataGrid(g) = &tab.kind else {
            return;
        };
        let (conn_id, catalog, schema, table) = (
            g.conn_id.clone(),
            g.catalog.clone(),
            g.schema.clone(),
            g.table.clone(),
        );
        let params = json!({
            "session": conn_id,
            "catalog": catalog,
            "schema": schema,
            "table": table,
            "where": if g.where_clause.trim().is_empty() { Value::Null } else { Value::String(g.where_clause.clone()) },
            "orderBy": if g.order_by.trim().is_empty() { Value::Null } else { Value::String(g.order_by.clone()) },
            "limit": g.limit.parse::<i64>().unwrap_or(self.config.settings.page_size as i64).max(1),
            "offset": g.offset,
            "maxRows": self.config.settings.page_size,
            "timeout": self.config.settings.query_timeout,
        });
        self.send("open_table", params, PendingAction::OpenTable(tab_id));
        self.send(
            "columns",
            json!({ "session": conn_id, "catalog": catalog, "schema": schema, "table": table }),
            PendingAction::DataColumns(tab_id),
        );
        self.send(
            "foreignKeys",
            json!({ "session": conn_id, "catalog": catalog, "schema": schema, "table": table }),
            PendingAction::DataForeignKeys(tab_id),
        );
    }

    pub fn refresh_data_tab(&mut self, tab_id: usize) {
        self.send_open_table(tab_id);
    }

    /// Whether a data tab holds unsaved grid edits (cells, inserted or deleted rows).
    pub fn data_tab_has_unsaved(&self, tab_id: usize) -> bool {
        self.tabs
            .iter()
            .find(|t| t.id == tab_id)
            .is_some_and(|t| match &t.kind {
                TabKind::DataGrid(g) => {
                    !g.drafts.is_empty()
                        || !g.insert_drafts.is_empty()
                        || !g.deleted_rows.is_empty()
                        // 空的新增行也算一次未保存编辑：刷新不能静默丢掉它。
                        || !g.new_rows.is_empty()
                }
                _ => false,
            })
    }

    /// Reload a data page, asking for confirmation first when edits would be lost.
    /// Returns true when the reload ran immediately.
    pub fn request_data_reload(&mut self, req: DataReloadRequest) -> bool {
        if self.data_tab_has_unsaved(req.tab_id) {
            self.pending_data_reload = Some(req);
            false
        } else {
            self.apply_data_reload(req);
            true
        }
    }

    /// Drops every pending grid edit (cells, new rows, deleted rows) and leaves edit mode.
    /// Used by the Esc "discard this edit session" confirmation.
    pub fn discard_data_edit(&mut self, tab_id: usize) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
            && let TabKind::DataGrid(g) = &mut tab.kind
        {
            g.drafts.clear();
            g.new_rows.clear();
            g.insert_drafts.clear();
            g.deleted_rows.clear();
            g.deleted_history.clear();
            g.edit_cell = None;
            g.cell_input.clear();
            g.editing = false;
        }
    }

    /// Applies the reload parameters, drops pending grid edits, then queries the page.
    pub fn apply_data_reload(&mut self, req: DataReloadRequest) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == req.tab_id)
            && let TabKind::DataGrid(g) = &mut tab.kind
        {
            g.where_clause = req.where_clause;
            g.order_by = req.order_by;
            g.limit = req.limit;
            g.offset = req.offset;
            g.drafts.clear();
            g.new_rows.clear();
            g.insert_drafts.clear();
            g.deleted_rows.clear();
            g.deleted_history.clear();
            g.edit_cell = None;
            g.cell_input.clear();
            g.editing = false;
            g.selected_row = None;
            g.status = crate::i18n::tr("s0015");
        }
        self.send_open_table(req.tab_id);
    }
}
