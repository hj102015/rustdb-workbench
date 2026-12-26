//! 打开 / 定位各类标签页与对话框（SQL、数据、结构、源码、ER 图、对象浏览、大字段、片段）。

use super::*;

use serde_json::json;

use crate::bridge::protocol::ResultSetBlock;
use crate::model::{
    DataTab,
    DbNode,
    ObjectBrowserTab,
    PendingAction,
    SqlTab,
    StructureTab,
    Tab,
    TabKind,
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

    pub fn open_or_focus_tab(&mut self, predicate: impl Fn(&TabKind) -> bool, create: impl FnOnce(usize) -> Tab) {
        if let Some(pos) = self.tabs.iter().position(|t| predicate(&t.kind)) {
            self.active_tab = pos;
        } else {
            let id = self.next_tab_id;
            self.next_tab_id += 1;
            self.tabs.push(create(id));
            self.active_tab = self.tabs.len() - 1;
        }
    }

    pub fn open_settings_tab(&mut self) {
        self.sync_settings_drafts();
        self.open_or_focus_tab(
            |k| matches!(k, TabKind::Settings),
            |id| Tab::new(id, "设置", TabKind::Settings),
        );
    }

    pub fn open_connections_tab(&mut self) {
        self.open_or_focus_tab(
            |k| matches!(k, TabKind::Connections),
            |id| Tab::new(id, "连接管理", TabKind::Connections),
        );
    }

    pub fn open_sql_tab(&mut self, conn_id: Option<String>, sql: String) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let conn_name = conn_id.as_deref().and_then(|cid| {
            self.config.connections.iter().find(|c| c.id == cid).map(|c| c.name.as_str())
        });
        let title = match conn_name {
            Some(name) => format!("查询 · {name}"),
            None => format!("SQL 编辑器 {}", id),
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
        let title = format!("数据 · {}", node.name);
        let grid = DataTab {
            conn_id: node.conn_id.clone(),
            catalog: node.catalog.clone(),
            schema: node.schema.clone(),
            table: node.name.clone(),
            limit: self.config.settings.page_size.to_string(),
            ..DataTab::default()
        };
        self.open_or_focus_tab(
            |k| matches!(k, TabKind::DataGrid(g) if g.conn_id == node.conn_id
                && g.catalog == node.catalog && g.schema == node.schema && g.table == node.name),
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
        let title = format!("结构 · {}", node.name);
        let structure = StructureTab {
            conn_id: node.conn_id.clone(),
            catalog: node.catalog.clone(),
            schema: node.schema.clone(),
            table: node.name.clone(),
            ..StructureTab::default()
        };
        self.open_or_focus_tab(
            |k| matches!(k, TabKind::Structure(s) if s.conn_id == node.conn_id
                && s.catalog == node.catalog && s.schema == node.schema && s.table == node.name),
            |id| Tab::new(id, title, TabKind::Structure(structure)),
        );
        let tab_id = self.tabs[self.active_tab].id;
        self.send_structure_requests(tab_id);
    }

    /// Opens the structure tab and enters design mode as soon as columns arrive.
    pub fn edit_structure_tab(&mut self, node: &DbNode) {
        self.open_structure_tab(node);
        let tab_id = self.tabs[self.active_tab].id;
        let params = self.tabs.iter().find(|t| t.id == tab_id).and_then(|t| match &t.kind {
            TabKind::Structure(s) => Some(json!({
                "session": s.conn_id, "catalog": s.catalog,
                "schema": s.schema, "table": s.table
            })),
            _ => None,
        });
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            if let TabKind::Structure(ref mut s) = tab.kind {
                s.pending_design = true;
            }
        }
        if let Some(params) = params {
            self.send("columns", params, PendingAction::StructureColumns(tab_id));
        }
    }

    /// Opens (or focuses and refreshes) the read-only object browser for a catalog/schema.
    pub fn open_er_diagram(&mut self, node: &DbNode) {
        let scope = node.schema.clone().or_else(|| node.catalog.clone())
            .unwrap_or_else(|| "当前库".into());
        let tab = Tab::new(
            self.next_tab_id,
            format!("ER 图: {scope}"),
            TabKind::ErDiagram(crate::model::ErDiagramTab {
                conn_id: node.conn_id.clone(),
                catalog: node.catalog.clone(),
                schema: node.schema.clone(),
                zoom: 1.0,
                loading: true,
                status: "正在读取表与外键元数据…".into(),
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
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else { return };
        let TabKind::ErDiagram(d) = &tab.kind else { return };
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
        let title = format!("源码 · {} {}", node.object_type, node.name);
        let tab = Tab::new(self.next_tab_id, title, TabKind::Source(crate::model::SourceTab {
            conn_id: node.conn_id.clone(),
            catalog: node.catalog.clone(),
            schema: node.schema.clone(),
            name: node.name.clone(),
            object_type: node.object_type.clone(),
            status: "正在读取源码…".into(),
            loading: true,
            ..Default::default()
        }));
        let id = tab.id;
        self.next_tab_id += 1;
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.send_source(id);
    }

    pub fn send_source(&mut self, tab_id: usize) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else { return };
        let TabKind::Source(s) = &tab.kind else { return };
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
            if let Some(pos) = block.columns.iter().position(|c| c.name.eq_ignore_ascii_case(name)) {
                if let Some(Some(v)) = row.get(pos) {
                    pk.insert(block.columns[pos].name.clone(), json!(v));
                }
            }
        }
        if pk.is_empty() {
            // No declared primary key: fall back to short non-null columns of this row.
            for (i, c) in block.columns.iter().enumerate() {
                if let Some(Some(v)) = row.get(i) {
                    if v.len() < 512 {
                        pk.insert(c.name.clone(), json!(v));
                    }
                }
            }
        }
        if pk.is_empty() {
            self.toast = Some(("无法确定行定位条件，无法读取完整单元格".into(), true));
            return;
        }
        let view = crate::model::CellView {
            conn_id: conn_id.to_string(),
            catalog,
            schema,
            table: table.to_string(),
            column: col.name.clone(),
            pk: pk.clone(),
            status: "正在读取完整内容…".into(),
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
        let Some(dlg) = self.snippet_dialog.clone() else { return Ok(()) };
        let title = dlg.title.trim().to_string();
        if title.is_empty() { return Err("片段名称不能为空".into()); }
        let body = dlg.body.trim().to_string();
        if body.is_empty() { return Err("片段内容不能为空".into()); }
        let snippet = crate::snippets::Snippet {
            title,
            prefix: dlg.prefix.trim().to_ascii_lowercase(),
            body,
        };
        if let Some(idx) = dlg.editing {
            if let Some(item) = self.snippets.get_mut(idx) { *item = snippet; }
        } else {
            self.snippets.push(snippet);
        }
        crate::snippets::save_snippets(&self.snippets)
            .map_err(|e| format!("保存片段失败: {e}"))?;
        self.snippet_dialog = None;
        self.status = "SQL 片段已保存".into();
        Ok(())
    }

    pub fn delete_snippet(&mut self, idx: usize) {
        if idx < self.snippets.len() {
            self.snippets.remove(idx);
            if let Err(e) = crate::snippets::save_snippets(&self.snippets) {
                self.toast = Some((format!("保存片段失败: {e}"), true));
            } else {
                self.status = "SQL 片段已删除".into();
            }
        }
        self.snippet_dialog = None;
    }

    pub fn open_object_browser(&mut self, node: &DbNode) {
        let scope = node.schema.as_deref().or(node.catalog.as_deref()).unwrap_or(&node.name);
        let title = format!("浏览对象 · {scope}");
        self.open_or_focus_tab(
            |k| matches!(k, TabKind::ObjectBrowser(b) if b.conn_id == node.conn_id
                && b.catalog == node.catalog && b.schema == node.schema),
            |id| Tab::new(id, title, TabKind::ObjectBrowser(ObjectBrowserTab {
                conn_id: node.conn_id.clone(),
                catalog: node.catalog.clone(),
                schema: node.schema.clone(),
                status: "加载中…".into(),
                loading: true,
                ..ObjectBrowserTab::default()
            })),
        );
        let tab_id = self.tabs[self.active_tab].id;
        self.send_object_browser(tab_id);
    }

    pub fn send_object_browser(&mut self, tab_id: usize) {
        let Some((conn_id, catalog, schema)) = self.tabs.iter().find(|t| t.id == tab_id)
            .and_then(|t| match &t.kind {
                TabKind::ObjectBrowser(b) => Some((b.conn_id.clone(), b.catalog.clone(), b.schema.clone())),
                _ => None,
            })
        else { return };
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            if let TabKind::ObjectBrowser(b) = &mut tab.kind {
                b.loading = true;
                b.status = "加载中…".into();
            }
        }
        self.send("table_stats", json!({
            "session": conn_id,
            "catalog": catalog,
            "schema": schema,
        }), PendingAction::ObjectBrowser(tab_id));
    }
}
