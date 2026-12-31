//! 打开 / 定位各类标签页与对话框（SQL、数据、结构、源码、ER 图、对象浏览、大字段、片段）。

use super::*;

use serde_json::json;

use crate::bridge::protocol::ResultSetBlock;
use crate::model::{
    DataTab, DbNode, ObjectBrowserTab, PendingAction, SqlTab, StructureTab, Tab, TabKind,
};

impl Workbench {
    pub(super) fn set_tab_status(&mut self, tab_id: usize, status: &str) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            match &mut tab.kind {
                TabKind::SqlEditor(e) => e.status = status.into(),
                TabKind::DataGrid(g) => g.status = status.into(),
                TabKind::Structure(s) => s.status = status.into(),
                _ => {}
            }
        }
    }

    pub fn open_or_focus_tab(
        &mut self,
        predicate: impl Fn(&TabKind) -> bool,
        create: impl FnOnce(usize) -> Tab,
    ) {
        if let Some(pos) = self.tabs.iter().position(|t| predicate(&t.kind)) {
            self.active_tab = pos;
        } else {
            let id = self.next_tab_id;
            self.next_tab_id += 1;
            self.tabs.push(create(id));
            self.active_tab = self.tabs.len() - 1;
        }
    }

    /// Id of the tab currently shown.
    pub fn active_tab_id(&self) -> Option<usize> {
        self.tabs.get(self.active_tab).map(|t| t.id)
    }

    /// Closes every tab whose id is in `ids` and returns how many were removed.
    ///
    /// The selection stays on the same tab when it survives; otherwise it moves to whatever
    /// now sits in its place, so a batch close never leaves `active_tab` pointing at a
    /// stale index.
    /// Closes `ids`, first asking for confirmation when a data tab still has unsaved edits.
    pub fn close_tabs(&mut self, ids: &[usize]) -> usize {
        let targets: Vec<usize> = self
            .tabs
            .iter()
            .map(|tab| tab.id)
            .filter(|id| ids.contains(id))
            .collect();
        if targets.is_empty() {
            return 0;
        }
        if targets.iter().any(|id| self.data_tab_has_unsaved(*id)) {
            self.pending_close_tabs = Some(targets);
            self.status = crate::i18n::tr("s0050");
            return 0;
        }
        self.close_tabs_now(&targets)
    }

    /// Applies a close that already passed the unsaved-edit confirmation.
    pub fn confirm_close_tabs(&mut self) -> usize {
        let Some(ids) = self.pending_close_tabs.take() else {
            return 0;
        };
        self.close_tabs_now(&ids)
    }

    fn close_tabs_now(&mut self, ids: &[usize]) -> usize {
        let before = self.tabs.len();
        let active_id = self.active_tab_id();
        let active_pos = self.active_tab;
        // Prefer the first surviving tab to the right of the active one (the next tab in the
        // bar), then the nearest survivor on the left. Using the raw old index would skip a
        // tab when tabs before the active one are closed in the same batch.
        let fallback = self
            .tabs
            .iter()
            .skip(active_pos.saturating_add(1))
            .find(|tab| !ids.contains(&tab.id))
            .map(|tab| tab.id)
            .or_else(|| {
                self.tabs[..active_pos.min(self.tabs.len())]
                    .iter()
                    .rev()
                    .find(|tab| !ids.contains(&tab.id))
                    .map(|tab| tab.id)
            });
        self.tabs.retain(|t| !ids.contains(&t.id));
        let closed = before - self.tabs.len();
        if closed == 0 {
            return 0;
        }
        self.active_tab = match active_id.and_then(|id| self.tabs.iter().position(|t| t.id == id)) {
            Some(pos) => pos,
            None => fallback
                .and_then(|id| self.tabs.iter().position(|t| t.id == id))
                .unwrap_or(0),
        };
        self.status = crate::i18n::tr_args("s0949", &[("closed", &(closed))]);
        closed
    }

    /// Closes every tab except `keep_id`.
    pub fn close_other_tabs(&mut self, keep_id: usize) -> usize {
        let ids: Vec<usize> = self
            .tabs
            .iter()
            .map(|t| t.id)
            .filter(|id| *id != keep_id)
            .collect();
        self.close_tabs(&ids)
    }

    /// Closes the tabs before `id`, leaving `id` and everything after it.
    pub fn close_tabs_left_of(&mut self, id: usize) -> usize {
        let Some(pos) = self.tabs.iter().position(|t| t.id == id) else {
            return 0;
        };
        let ids: Vec<usize> = self.tabs[..pos].iter().map(|t| t.id).collect();
        self.close_tabs(&ids)
    }

    /// Closes the tabs after `id`, leaving `id` and everything before it.
    pub fn close_tabs_right_of(&mut self, id: usize) -> usize {
        let Some(pos) = self.tabs.iter().position(|t| t.id == id) else {
            return 0;
        };
        let ids: Vec<usize> = self.tabs[pos + 1..].iter().map(|t| t.id).collect();
        self.close_tabs(&ids)
    }

    pub fn close_all_tabs(&mut self) -> usize {
        let ids: Vec<usize> = self.tabs.iter().map(|t| t.id).collect();
        self.close_tabs(&ids)
    }

    /// Batch actions relative to the tab currently shown.
    pub fn close_active_tab(&mut self) -> usize {
        self.active_tab_id()
            .map(|id| self.close_tabs(&[id]))
            .unwrap_or(0)
    }

    pub fn close_others_of_active(&mut self) -> usize {
        self.active_tab_id()
            .map(|id| self.close_other_tabs(id))
            .unwrap_or(0)
    }

    pub fn close_left_of_active(&mut self) -> usize {
        self.active_tab_id()
            .map(|id| self.close_tabs_left_of(id))
            .unwrap_or(0)
    }

    pub fn close_right_of_active(&mut self) -> usize {
        self.active_tab_id()
            .map(|id| self.close_tabs_right_of(id))
            .unwrap_or(0)
    }

    /// Opens the tab manager, where any set of tabs can be closed at once.
    pub fn open_tab_manager(&mut self) {
        self.tab_manager = Some(crate::model::TabManager::default());
    }

    pub fn open_settings_tab(&mut self) {
        self.sync_settings_drafts();
        self.open_or_focus_tab(
            |k| matches!(k, TabKind::Settings),
            |id| Tab::new(id, crate::i18n::tr("s0051"), TabKind::Settings),
        );
    }

    pub fn open_connections_tab(&mut self) {
        self.open_or_focus_tab(
            |k| matches!(k, TabKind::Connections),
            |id| Tab::new(id, crate::i18n::tr("s0052"), TabKind::Connections),
        );
    }

    pub fn open_sql_tab(&mut self, conn_id: Option<String>, sql: String) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let conn_name = conn_id.as_deref().and_then(|cid| {
            self.config
                .connections
                .iter()
                .find(|c| c.id == cid)
                .map(|c| c.name.as_str())
        });
        let title = match conn_name {
            Some(name) => crate::i18n::tr_args("s0950", &[("name", &(name))]),
            None => crate::i18n::tr_args("s0846", &[("arg0", &id)]),
        };
        self.tabs.push(Tab::new(
            id,
            title,
            TabKind::SqlEditor(SqlTab {
                conn_id,
                sql,
                ..SqlTab::default()
            }),
        ));
        self.active_tab = self.tabs.len() - 1;
    }

    pub fn open_data_tab(&mut self, node: &DbNode) {
        let title = crate::i18n::tr_args("s0847", &[("arg0", &node.name)]);
        let key =
            crate::config::grid_layout_key(&node.conn_id, &node.catalog, &node.schema, &node.name);
        let layout = self
            .config
            .settings
            .grid_layouts
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let grid = DataTab {
            conn_id: node.conn_id.clone(),
            catalog: node.catalog.clone(),
            schema: node.schema.clone(),
            table: node.name.clone(),
            limit: self.config.settings.page_size.to_string(),
            column_widths: layout.column_widths.clone(),
            layout,
            ..DataTab::default()
        };
        self.open_or_focus_tab(
            |k| {
                matches!(k, TabKind::DataGrid(g) if g.conn_id == node.conn_id
                && g.catalog == node.catalog && g.schema == node.schema && g.table == node.name)
            },
            |id| Tab::new(id, title, TabKind::DataGrid(grid)),
        );
        let tab_id = self.tabs[self.active_tab].id;
        // Re-opening a table reloads it, so go through the same confirmation used by
        // refresh / paging to avoid keeping drafts that point at stale row indices.
        let (where_clause, order_by, limit, offset) = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .and_then(|t| match &t.kind {
                TabKind::DataGrid(g) => Some((
                    g.where_clause.clone(),
                    g.order_by.clone(),
                    g.limit.clone(),
                    g.offset,
                )),
                _ => None,
            })
            .unwrap_or_default();
        self.request_data_reload(DataReloadRequest {
            tab_id,
            where_clause,
            order_by,
            limit,
            offset,
        });
    }

    pub fn open_structure_tab(&mut self, node: &DbNode) {
        let title = crate::i18n::tr_args("s0848", &[("arg0", &node.name)]);
        let structure = StructureTab {
            conn_id: node.conn_id.clone(),
            catalog: node.catalog.clone(),
            schema: node.schema.clone(),
            table: node.name.clone(),
            ..StructureTab::default()
        };
        self.open_or_focus_tab(
            |k| {
                matches!(k, TabKind::Structure(s) if s.conn_id == node.conn_id
                && s.catalog == node.catalog && s.schema == node.schema && s.table == node.name)
            },
            |id| Tab::new(id, title, TabKind::Structure(structure)),
        );
        let tab_id = self.tabs[self.active_tab].id;
        self.send_structure_requests(tab_id);
    }

    /// Opens the structure tab and enters design mode as soon as columns arrive.
    pub fn edit_structure_tab(&mut self, node: &DbNode) {
        self.open_structure_tab(node);
        let tab_id = self.tabs[self.active_tab].id;
        let params = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .and_then(|t| match &t.kind {
                TabKind::Structure(s) => Some(json!({
                    "session": s.conn_id, "catalog": s.catalog,
                    "schema": s.schema, "table": s.table
                })),
                _ => None,
            });
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
            && let TabKind::Structure(ref mut s) = tab.kind
        {
            s.pending_design = true;
        }
        if let Some(params) = params {
            self.send("columns", params, PendingAction::StructureColumns(tab_id));
        }
    }

    /// Opens (or focuses and refreshes) the read-only object browser for a catalog/schema.
    pub fn open_er_diagram(&mut self, node: &DbNode) {
        let scope = node
            .schema
            .clone()
            .or_else(|| node.catalog.clone())
            .unwrap_or_else(|| crate::i18n::tr("s0053"));
        let tab = Tab::new(
            self.next_tab_id,
            crate::i18n::tr_args("s0951", &[("scope", &(scope))]),
            TabKind::ErDiagram(crate::model::ErDiagramTab {
                conn_id: node.conn_id.clone(),
                catalog: node.catalog.clone(),
                schema: node.schema.clone(),
                zoom: 1.0,
                loading: true,
                status: crate::i18n::tr("s0054"),
                ..Default::default()
            }),
        );
        let id = tab.id;
        self.next_tab_id += 1;
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.send_er_model(id);
    }

    pub fn send_er_model(&mut self, tab_id: usize) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let TabKind::ErDiagram(d) = &tab.kind else {
            return;
        };
        self.send(
            "er_model",
            json!({
                "session": d.conn_id,
                "catalog": d.catalog,
                "schema": d.schema,
            }),
            PendingAction::ErModel(tab_id),
        );
    }

    pub fn open_source_tab(&mut self, node: &DbNode) {
        let title = crate::i18n::tr_args(
            "s0849",
            &[("arg0", &node.object_type), ("arg1", &node.name)],
        );
        let tab = Tab::new(
            self.next_tab_id,
            title,
            TabKind::Source(crate::model::SourceTab {
                conn_id: node.conn_id.clone(),
                catalog: node.catalog.clone(),
                schema: node.schema.clone(),
                name: node.name.clone(),
                object_type: node.object_type.clone(),
                status: crate::i18n::tr("s0055"),
                loading: true,
                ..Default::default()
            }),
        );
        let id = tab.id;
        self.next_tab_id += 1;
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.send_source(id);
    }

    pub fn send_source(&mut self, tab_id: usize) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let TabKind::Source(s) = &tab.kind else {
            return;
        };
        self.send(
            "ddl",
            json!({
                "session": s.conn_id,
                "catalog": s.catalog,
                "schema": s.schema,
                "name": s.name,
                "type": s.object_type,
            }),
            PendingAction::Source(tab_id),
        );
    }

    /// Opens the full-cell dialog, fetching LOB content directly from the database by primary key.
    #[allow(clippy::too_many_arguments)]
    pub fn open_cell_value(
        &mut self,
        conn_id: &str,
        catalog: Option<String>,
        schema: Option<String>,
        table: &str,
        pk_columns: &[String],
        block: &ResultSetBlock,
        col_idx: usize,
        row_idx: usize,
    ) {
        let (Some(row), Some(col)) = (block.rows.get(row_idx), block.columns.get(col_idx)) else {
            return;
        };
        let mut pk = serde_json::Map::new();
        for name in pk_columns {
            if let Some(pos) = block
                .columns
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case(name))
                && let Some(Some(v)) = row.get(pos)
            {
                pk.insert(block.columns[pos].name.clone(), json!(v));
            }
        }
        if pk.is_empty() {
            // No declared primary key: fall back to short non-null columns of this row.
            for (i, c) in block.columns.iter().enumerate() {
                if let Some(Some(v)) = row.get(i)
                    && v.len() < 512
                {
                    pk.insert(c.name.clone(), json!(v));
                }
            }
        }
        if pk.is_empty() {
            self.toast = Some((crate::i18n::tr("s0056"), true));
            return;
        }
        let view = crate::model::CellView {
            conn_id: conn_id.to_string(),
            catalog,
            schema,
            table: table.to_string(),
            column: col.name.clone(),
            column_type: col.type_name.clone(),
            pk: pk.clone(),
            status: crate::i18n::tr("s0057"),
            loading: true,
            ..Default::default()
        };
        self.cell_view = Some(view);
        self.send(
            "cell_value",
            json!({
                "session": conn_id,
                "catalog": self.cell_view.as_ref().and_then(|v| v.catalog.clone()),
                "schema": self.cell_view.as_ref().and_then(|v| v.schema.clone()),
                "table": table,
                "column": col.name,
                "pk": pk,
            }),
            PendingAction::CellValue,
        );
    }

    pub fn save_snippet_dialog(&mut self) -> Result<(), String> {
        let Some(dlg) = self.snippet_dialog.clone() else {
            return Ok(());
        };
        let title = dlg.title.trim().to_string();
        if title.is_empty() {
            return Err(crate::i18n::tr("s0058"));
        }
        let body = dlg.body.trim().to_string();
        if body.is_empty() {
            return Err(crate::i18n::tr("s0059"));
        }
        let snippet = crate::snippets::Snippet {
            title,
            prefix: dlg.prefix.trim().to_ascii_lowercase(),
            body,
        };
        if let Some(idx) = dlg.editing {
            if let Some(item) = self.snippets.get_mut(idx) {
                *item = snippet;
            }
        } else {
            self.snippets.push(snippet);
        }
        crate::snippets::save_snippets(&self.snippets)
            .map_err(|e| crate::i18n::tr_args("s0998", &[("e", &(e))]))?;
        self.snippet_dialog = None;
        self.status = crate::i18n::tr("s0060");
        Ok(())
    }

    pub fn delete_snippet(&mut self, idx: usize) {
        if idx < self.snippets.len() {
            self.snippets.remove(idx);
            if let Err(e) = crate::snippets::save_snippets(&self.snippets) {
                self.toast = Some((crate::i18n::tr_args("s0998", &[("e", &(e))]), true));
            } else {
                self.status = crate::i18n::tr("s0061");
            }
        }
        self.snippet_dialog = None;
    }

    pub fn open_object_browser(&mut self, node: &DbNode) {
        let scope = node
            .schema
            .as_deref()
            .or(node.catalog.as_deref())
            .unwrap_or(&node.name);
        let title = crate::i18n::tr_args("s0952", &[("scope", &(scope))]);
        self.open_or_focus_tab(
            |k| {
                matches!(k, TabKind::ObjectBrowser(b) if b.conn_id == node.conn_id
                && b.catalog == node.catalog && b.schema == node.schema)
            },
            |id| {
                Tab::new(
                    id,
                    title,
                    TabKind::ObjectBrowser(ObjectBrowserTab {
                        conn_id: node.conn_id.clone(),
                        catalog: node.catalog.clone(),
                        schema: node.schema.clone(),
                        status: crate::i18n::tr("s0062"),
                        loading: true,
                        ..ObjectBrowserTab::default()
                    }),
                )
            },
        );
        let tab_id = self.tabs[self.active_tab].id;
        self.send_object_browser(tab_id);
    }

    pub fn send_object_browser(&mut self, tab_id: usize) {
        let Some((conn_id, catalog, schema)) =
            self.tabs
                .iter()
                .find(|t| t.id == tab_id)
                .and_then(|t| match &t.kind {
                    TabKind::ObjectBrowser(b) => {
                        Some((b.conn_id.clone(), b.catalog.clone(), b.schema.clone()))
                    }
                    _ => None,
                })
        else {
            return;
        };
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
            && let TabKind::ObjectBrowser(b) = &mut tab.kind
        {
            b.loading = true;
            b.status = crate::i18n::tr("s0062");
        }
        self.send(
            "table_stats",
            json!({
                "session": conn_id,
                "catalog": catalog,
                "schema": schema,
            }),
            PendingAction::ObjectBrowser(tab_id),
        );
    }
}
