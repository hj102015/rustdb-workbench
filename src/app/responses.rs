//! 把桥接响应分派回对应的界面状态（`PendingAction` 的落地实现）。

use super::tree::collect_table_nodes;
use super::*;

use serde_json::{Value, json};

use crate::bridge::protocol::{
    BridgeInfo, ColumnInfo, ConnectInfo, ForeignKeyInfo, IndexInfo, TableStat, parse_list,
    parse_query,
};
use crate::model::{ColumnEditor, DbNode, NodeKind, PendingAction, SqlTab, Tab, TabKind};

/// 解析响应体；失败时写日志并返回 `None`。
///
/// 之前这里用的是 `unwrap_or_default()`：协议字段一旦改名，界面会把「解析失败」显示成
/// 「空的产品名 / 空的引用符」，比直接报错难排查得多。
fn decode<T: serde::de::DeserializeOwned>(data: Value, what: &str) -> Option<T> {
    match serde_json::from_value::<T>(data) {
        Ok(value) => Some(value),
        Err(e) => {
            crate::logging::error(&crate::i18n::tr_args(
                "s0983",
                &[("what", &(what)), ("e", &(e))],
            ));
            None
        }
    }
}

impl Workbench {
    pub(super) fn handle_response(
        &mut self,
        resp: crate::bridge::protocol::Response,
        action: PendingAction,
    ) {
        if !resp.ok {
            let msg = resp
                .error
                .as_deref()
                .unwrap_or(&crate::i18n::tr("s0025"))
                .to_string();
            let full = match (&resp.sql_state, resp.vendor_code) {
                (Some(state), Some(code)) => format!("[{state}/{code}] {msg}"),
                (Some(state), None) => format!("[{state}] {msg}"),
                (None, Some(code)) => format!("[{code}] {msg}"),
                _ => msg,
            };
            self.status = full.clone();
            self.toast = Some((full.clone(), true));
            crate::logging::error(&format!(
                "请求 #{} 失败 ({:?}): {full}",
                resp.id,
                action,
                full = full
            ));
            self.maybe_auto_reconnect(&resp, &action, &full);
            if matches!(action, PendingAction::ImportBatch)
                && let Some(dlg) = self.transfer.import.as_mut()
            {
                dlg.stage = ImportStage::Done;
                dlg.message = full.clone();
            }
            if let Some(tab_id) = match action {
                PendingAction::OpenTable(id)
                | PendingAction::Query(id)
                | PendingAction::Execute(id)
                | PendingAction::Explain(id) => Some(id),
                PendingAction::SchemaMutation(ref ctx) => ctx.structure_tab_id,
                _ => None,
            } {
                self.set_tab_status(tab_id, &crate::i18n::tr("s0026"));
            }
            match action {
                PendingAction::UseDatabase(conn_id, _, Some(previous)) => {
                    self.conn_database.insert(conn_id, previous);
                }
                PendingAction::UseDatabase(conn_id, _, None) => {
                    self.conn_database.remove(&conn_id);
                }
                _ => {}
            }
            return;
        }

        let is_explain = matches!(action, PendingAction::Explain(_));
        match action {
            PendingAction::Configure => {
                self.drivers = parse_list(resp.data.get("drivers").unwrap_or(&Value::Null));
                self.status = crate::i18n::tr_args("s0830", &[("arg0", &self.drivers.len())]);
            }
            PendingAction::BridgeInfo => {
                let Some(info) = decode::<BridgeInfo>(resp.data, "bridge info") else {
                    self.status = crate::i18n::tr("s0027");
                    self.toast = Some((self.status.clone(), true));
                    return;
                };
                self.info = info;
                self.status = crate::i18n::tr_args(
                    "s0831",
                    &[
                        ("arg0", &self.info.java_version),
                        ("arg1", &self.drivers.len()),
                    ],
                );
            }
            PendingAction::Connect(conn_id) => {
                let Some(info) = decode::<ConnectInfo>(resp.data, "connect") else {
                    // 不能把解析失败当成连接成功：否则后续 SQL 会用空的引用符生成错误语句。
                    self.connected.remove(&conn_id);
                    self.status = crate::i18n::tr("s0028");
                    self.toast = Some((self.status.clone(), true));
                    self.send(
                        "disconnect",
                        json!({ "session": conn_id }),
                        PendingAction::Disconnect(conn_id),
                    );
                    return;
                };
                self.connected.insert(conn_id.clone());
                self.conn_quote.insert(
                    conn_id.clone(),
                    info.identifier_quote.unwrap_or_else(|| "\"".into()),
                );
                self.conn_product
                    .insert(conn_id.clone(), info.db_product.clone());
                self.conn_tx.insert(conn_id.clone(), info.auto_commit);
                self.conn_catalogs.insert(
                    conn_id.clone(),
                    info.catalog.clone().map(|c| vec![c]).unwrap_or_default(),
                );
                let current_db = info
                    .catalog
                    .clone()
                    .or_else(|| info.schema.clone())
                    .unwrap_or_default();
                if !current_db.is_empty() {
                    self.conn_database.insert(conn_id.clone(), current_db);
                }
                self.expanded.insert(format!("conn:{conn_id}"));
                self.status = crate::i18n::tr_args(
                    "s0832",
                    &[("arg0", &info.db_product), ("arg1", &info.db_version)],
                );
                self.toast = Some((
                    crate::i18n::tr_args("s0833", &[("arg0", &info.db_product)]),
                    false,
                ));
                let node_id = format!("conn:{conn_id}");
                if let Some(node) = self.find_node_mut(&node_id) {
                    // `catalogs` is already in flight; avoid a duplicate request from the tree loop.
                    node.children_loaded = true;
                    node.children.clear();
                }
                self.send(
                    "catalogs",
                    json!({ "session": conn_id }),
                    PendingAction::Catalogs(conn_id),
                );
            }
            PendingAction::TestConnect => {
                let Some(info) = decode::<ConnectInfo>(resp.data, "test connect") else {
                    self.status = crate::i18n::tr("s0029");
                    self.toast = Some((self.status.clone(), true));
                    self.send(
                        "disconnect",
                        json!({ "session": "__test__" }),
                        PendingAction::Disconnect("__test__".into()),
                    );
                    return;
                };
                self.toast = Some((
                    crate::i18n::tr_args(
                        "s0834",
                        &[("arg0", &info.db_product), ("arg1", &info.db_version)],
                    ),
                    false,
                ));
                self.send(
                    "disconnect",
                    json!({ "session": "__test__" }),
                    PendingAction::Disconnect("__test__".into()),
                );
                // The tunnel is keyed by the connection id now, so it is intentionally kept
                // alive: connecting right after a successful test reuses it.
            }
            PendingAction::Disconnect(conn_id) => {
                self.stop_ssh_tunnel(&conn_id);
                self.connected.remove(&conn_id);
                self.conn_quote.remove(&conn_id);
                self.conn_product.remove(&conn_id);
                self.conn_tx.remove(&conn_id);
                self.conn_catalogs.remove(&conn_id);
                self.conn_schemas.remove(&conn_id);
                self.conn_database.remove(&conn_id);
                self.expanded.remove(&format!("conn:{conn_id}"));
                if let Some(node) = self.find_node_mut(&format!("conn:{conn_id}")) {
                    node.children_loaded = false;
                    node.children.clear();
                }
                self.status = crate::i18n::tr("s0030");
            }
            PendingAction::Catalogs(conn_id) => {
                let catalogs = parse_list::<String>(&resp.data);
                self.conn_catalogs.insert(conn_id.clone(), catalogs.clone());
                if catalogs.len() == 1 && !self.conn_database.contains_key(&conn_id) {
                    self.conn_database
                        .insert(conn_id.clone(), catalogs[0].clone());
                }
                self.send(
                    "schemas",
                    json!({ "session": conn_id, "catalog": catalogs.first() }),
                    PendingAction::EditorSchemas(conn_id.clone()),
                );
                let parent = format!("conn:{conn_id}");
                let loading = self.loading_node(&parent, None, None, conn_id.clone());
                if let Some(node) = self.find_node_mut(&parent) {
                    node.children.clear();
                    if catalogs.is_empty() {
                        node.children_loaded = true;
                        node.children.push(loading);
                    } else {
                        for cat in &catalogs {
                            let id = format!("{parent}/cat:{cat}");
                            node.children.push(DbNode {
                                id,
                                label: cat.clone(),
                                kind: NodeKind::Catalog,
                                conn_id: conn_id.clone(),
                                catalog: Some(cat.clone()),
                                schema: None,
                                name: cat.clone(),
                                object_type: String::new(),
                                children_loaded: false,
                                children: Vec::new(),
                            });
                        }
                    }
                }
                if catalogs.is_empty() {
                    self.send(
                        "objects",
                        json!({ "session": conn_id, "types": OBJECT_TYPES }),
                        PendingAction::Objects(conn_id, parent, String::new()),
                    );
                }
            }
            PendingAction::Schemas(conn_id, catalog) => {
                let schemas = parse_list::<String>(&resp.data);
                let parent = match self.find_node_by_catalog(&conn_id, &catalog) {
                    Some(id) => id,
                    None => return,
                };
                let loading =
                    self.loading_node(&parent, Some(catalog.clone()), None, conn_id.clone());
                if let Some(node) = self.find_node_mut(&parent) {
                    node.children.clear();
                    if !schemas.is_empty() {
                        for s in &schemas {
                            let id = format!("{parent}/sch:{s}");
                            node.children.push(DbNode {
                                id,
                                label: s.clone(),
                                kind: NodeKind::Schema,
                                conn_id: conn_id.clone(),
                                catalog: Some(catalog.clone()),
                                schema: Some(s.clone()),
                                name: s.clone(),
                                object_type: String::new(),
                                children_loaded: false,
                                children: Vec::new(),
                            });
                        }
                    } else {
                        node.children.push(loading);
                        self.send(
                            "objects",
                            json!({ "session": conn_id, "catalog": catalog, "schema": null,
                                    "types": OBJECT_TYPES }),
                            PendingAction::Objects(conn_id, parent, String::new()),
                        );
                    }
                }
            }
            PendingAction::Objects(conn_id, parent, _schema) => {
                let objects = parse_list::<crate::bridge::protocol::DbObject>(&resp.data);
                let export_waiting = self
                    .transfer
                    .export
                    .as_ref()
                    .is_some_and(|d| d.loading && d.parent_id == parent);
                let mut export_tables = None;
                let Some(node) = self.find_node_mut(&parent) else {
                    return;
                };
                node.children
                    .retain(|c| matches!(c.kind, NodeKind::Catalog | NodeKind::Schema));
                node.children_loaded = true;
                if objects.is_empty() {
                    node.children.push(DbNode {
                        id: format!("{parent}/empty"),
                        label: crate::i18n::tr("s0031"),
                        kind: NodeKind::Placeholder,
                        conn_id: conn_id.clone(),
                        catalog: node.catalog.clone(),
                        schema: node.schema.clone(),
                        name: String::new(),
                        object_type: String::new(),
                        children_loaded: true,
                        children: Vec::new(),
                    });
                }
                for obj in objects {
                    let kind = match obj.object_type.as_str() {
                        "VIEW" | "SYSTEM VIEW" => NodeKind::View,
                        "PROCEDURE" | "FUNCTION" | "TRIGGER" => NodeKind::Routine,
                        _ => NodeKind::Table,
                    };
                    let id = format!("{parent}/obj:{}:{}", obj.object_type, obj.name);
                    let label = if obj.remark.is_empty() {
                        obj.name.clone()
                    } else {
                        format!("{}  · {}", obj.name, obj.remark)
                    };
                    node.children.push(DbNode {
                        id,
                        label,
                        kind,
                        conn_id: conn_id.clone(),
                        catalog: obj.catalog.or_else(|| node.catalog.clone()),
                        schema: obj.schema.or_else(|| node.schema.clone()),
                        name: obj.name,
                        object_type: obj.object_type,
                        children_loaded: false,
                        children: Vec::new(),
                    });
                }
                if export_waiting {
                    export_tables = Some(collect_table_nodes(node));
                }
                if let (Some(tables), Some(dialog)) = (export_tables, self.transfer.export.as_mut())
                    && dialog.parent_id == parent
                {
                    dialog.selected = tables.iter().map(|(name, _)| name.clone()).collect();
                    dialog.tables = tables;
                    dialog.loading = false;
                }
            }
            PendingAction::OpenTable(tab_id) => {
                let result = parse_query(&resp.data);
                let mut cache_entry = None;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
                    && let TabKind::DataGrid(ref mut grid) = tab.kind
                {
                    if let Some(block) = result.first_grid() {
                        // The page already carries the column names; reuse them for completion.
                        cache_entry = Some((
                            grid.table.to_ascii_lowercase(),
                            block
                                .columns
                                .iter()
                                .map(|c| ColumnInfo {
                                    name: c.name.clone(),
                                    type_name: c.type_name.clone(),
                                    ..Default::default()
                                })
                                .collect::<Vec<_>>(),
                        ));
                    }
                    grid.result = Some(result);
                    grid.status = crate::i18n::tr_args(
                        "s0835",
                        &[(
                            "arg0",
                            &grid
                                .result
                                .as_ref()
                                .map(|r| r.first_grid().map(|b| b.rows.len()).unwrap_or(0))
                                .unwrap_or(0),
                        )],
                    );
                }
                if let Some((table, cols)) = cache_entry {
                    self.column_cache.insert(table, cols);
                }
            }
            PendingAction::DataColumns(tab_id) => {
                let cols = parse_list::<ColumnInfo>(&resp.data);
                let pks: Vec<String> = cols
                    .iter()
                    .filter(|c| c.primary_key)
                    .map(|c| c.name.clone())
                    .collect();
                let mut cache_entry = None;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
                    && let TabKind::DataGrid(ref mut grid) = tab.kind
                {
                    grid.pk_columns = pks;
                    cache_entry = Some((grid.table.to_ascii_lowercase(), cols));
                }
                if let Some((table, cols)) = cache_entry {
                    self.column_cache.insert(table, cols);
                }
            }
            PendingAction::DataForeignKeys(tab_id) => {
                let fks = parse_list::<ForeignKeyInfo>(&resp.data);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
                    && let TabKind::DataGrid(ref mut grid) = tab.kind
                {
                    grid.foreign_keys = fks;
                }
            }
            PendingAction::CompletionColumns(table) => {
                let cols = parse_list::<ColumnInfo>(&resp.data);
                self.column_cache.insert(table, cols);
            }
            PendingAction::Query(tab_id)
            | PendingAction::Execute(tab_id)
            | PendingAction::Explain(tab_id) => {
                let result = parse_query(&resp.data);
                let secs = result.elapsed_ms as f64 / 1000.0;
                let status = crate::i18n::tr_args(
                    "s0836",
                    &[
                        ("arg0", &result.statements.len()),
                        ("arg1", &result.elapsed_ms),
                        ("arg2", &result.update_count),
                        (
                            "arg3",
                            &if result.truncated {
                                crate::i18n::tr("s0032")
                            } else {
                                String::new()
                            },
                        ),
                    ],
                );
                let sql = if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let TabKind::SqlEditor(ref mut editor) = tab.kind {
                        editor.result = Some(result);
                        editor.status = status.clone();
                        editor.is_explain = is_explain;
                        editor.result_tab = 0;
                        Some(editor.last_sql.clone())
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(sql) = sql {
                    let conn_id = self
                        .tabs
                        .iter()
                        .find(|t| t.id == tab_id)
                        .and_then(|t| match &t.kind {
                            TabKind::SqlEditor(e) => e.conn_id.clone(),
                            _ => None,
                        });
                    self.record_history(&sql, conn_id.as_deref());
                }
                self.status = crate::i18n::tr_args("s0837", &[("secs", &format!("{secs:.2}"))]);
            }
            PendingAction::StructureColumns(tab_id) => {
                let cols = parse_list::<ColumnInfo>(&resp.data);
                let conn_id =
                    self.tabs
                        .iter()
                        .find(|t| t.id == tab_id)
                        .and_then(|t| match &t.kind {
                            TabKind::Structure(s) => Some(s.conn_id.clone()),
                            _ => None,
                        });
                let mysql = conn_id
                    .as_deref()
                    .map(|id| self.is_mysql_like(id))
                    .unwrap_or(false);
                let mut cache_entry = None;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
                    && let TabKind::Structure(ref mut s) = tab.kind
                {
                    s.columns = cols;
                    s.status = crate::i18n::tr_args("s0838", &[("arg0", &s.columns.len())]);
                    cache_entry = Some((s.table.to_ascii_lowercase(), s.columns.clone()));
                    if s.pending_design {
                        s.pending_design = false;
                        let mut original: Vec<ColumnEditor> =
                            s.columns.iter().map(ColumnEditor::from_column).collect();
                        for c in &mut original {
                            c.type_idx =
                                crate::ui::structure::default_type_idx(mysql, &c.type_name);
                        }
                        s.design_columns = original.clone();
                        s.design_original = original;
                        s.design_mode = true;
                        s.sub_tab = 0;
                        s.status = crate::i18n::tr("s0033");
                    }
                }
                if let Some((table, cols)) = cache_entry {
                    self.column_cache.insert(table, cols);
                }
            }
            PendingAction::StructureIndexes(tab_id) => {
                let idx = parse_list::<IndexInfo>(&resp.data);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
                    && let TabKind::Structure(ref mut s) = tab.kind
                {
                    s.indexes = idx;
                }
            }
            PendingAction::StructureFks(tab_id) => {
                let fks = parse_list::<ForeignKeyInfo>(&resp.data);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
                    && let TabKind::Structure(ref mut s) = tab.kind
                {
                    s.foreign_keys = fks;
                }
            }
            PendingAction::StructureDdl(tab_id) => {
                let ddl = resp
                    .data
                    .get("sql")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
                    && let TabKind::Structure(ref mut s) = tab.kind
                {
                    s.ddl = ddl;
                }
            }
            PendingAction::ObjectBrowser(tab_id) => {
                let items = parse_list::<TableStat>(resp.data.get("items").unwrap_or(&Value::Null));
                let estimate_error = resp
                    .data
                    .get("estimateError")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
                    && let TabKind::ObjectBrowser(ref mut b) = tab.kind
                {
                    let tables = items.iter().filter(|i| !i.is_view()).count();
                    let views = items.len() - tables;
                    b.items = items;
                    b.loading = false;
                    b.selected = None;
                    b.status = match estimate_error {
                        Some(err) => crate::i18n::tr_args(
                            "s0941",
                            &[("tables", &(tables)), ("views", &(views)), ("err", &(err))],
                        ),
                        None => crate::i18n::tr_args(
                            "s0942",
                            &[("tables", &(tables)), ("views", &(views))],
                        ),
                    };
                }
            }
            PendingAction::EditorSchemas(conn_id) => {
                let schemas = parse_list::<String>(&resp.data);
                self.conn_schemas.insert(conn_id, schemas);
            }
            PendingAction::UseDatabase(conn_id, label, _) => {
                if let Some(catalog) = resp.data.get("catalog").and_then(Value::as_str)
                    && !catalog.is_empty()
                {
                    let entry = self.conn_catalogs.entry(conn_id.clone()).or_default();
                    if !entry.iter().any(|c| c == catalog) {
                        entry.push(catalog.to_string());
                    }
                }
                if let Some(schema) = resp.data.get("schema").and_then(Value::as_str)
                    && !schema.is_empty()
                {
                    let entry = self.conn_schemas.entry(conn_id.clone()).or_default();
                    if !entry.iter().any(|s| s == schema) {
                        entry.push(schema.to_string());
                    }
                }
                self.conn_database.insert(conn_id, label.clone());
                let status = crate::i18n::tr_args("s0943", &[("label", &(label))]);
                self.status = status.clone();
                self.toast = Some((status, false));
            }
            PendingAction::CellValue => {
                if let Some(view) = self.cell_view.as_mut() {
                    view.value = resp
                        .data
                        .get("value")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    view.binary = resp
                        .data
                        .get("binary")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    view.length =
                        resp.data.get("length").and_then(Value::as_u64).unwrap_or(0) as usize;
                    view.hex_mode = view.binary;
                    if view.binary {
                        view.image_kind =
                            crate::ui::data_grid::view::image_kind_from_hex(&view.value);
                    }
                    view.column_remark = self
                        .column_cache
                        .get(&view.table.to_ascii_lowercase())
                        .and_then(|cols| {
                            cols.iter()
                                .find(|c| c.name.eq_ignore_ascii_case(&view.column))
                        })
                        .map(|c| c.remark.clone())
                        .unwrap_or_default();
                    view.loading = false;
                    view.status = if view.binary {
                        crate::i18n::tr_args("s0839", &[("arg0", &view.length)])
                    } else {
                        crate::i18n::tr_args("s0840", &[("arg0", &view.length)])
                    };
                }
                self.status = crate::i18n::tr("s0034");
            }
            PendingAction::Source(tab_id) => {
                let sql = resp
                    .data
                    .get("sql")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let note = resp
                    .data
                    .get("note")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let available = resp
                    .data
                    .get("available")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let status = if available {
                    crate::i18n::tr("s0035").to_string()
                } else {
                    crate::i18n::tr("s0036").to_string()
                };
                let mut for_editor = None;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
                    && let TabKind::Source(ref mut s) = tab.kind
                {
                    s.sql = sql.clone();
                    s.note = note;
                    s.loading = false;
                    s.status = status.clone();
                    if self.pending_edit_source.as_ref().map(|(id, _)| *id) == Some(tab_id) {
                        for_editor = Some((s.conn_id.clone(), sql));
                    }
                }
                if for_editor.is_some() {
                    self.pending_edit_source = None;
                }
                if let Some((conn_id, sql)) = for_editor {
                    self.open_sql_tab(Some(conn_id), sql);
                }
                self.status = status;
            }
            PendingAction::ErModel(tab_id) => {
                let model = crate::bridge::protocol::ErModel {
                    tables: parse_list(resp.data.get("tables").unwrap_or(&Value::Null)),
                    relations: parse_list(resp.data.get("relations").unwrap_or(&Value::Null)),
                };
                let positions = crate::ui::er_diagram::layout_positions(&model);
                let status = crate::i18n::tr_args(
                    "s0841",
                    &[
                        ("arg0", &model.tables.len()),
                        ("arg1", &model.relations.len()),
                    ],
                );
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
                    && let TabKind::ErDiagram(ref mut d) = tab.kind
                {
                    d.tables = model.tables;
                    d.relations = model.relations;
                    d.positions = positions;
                    d.loading = false;
                    d.status = status.clone();
                }
                self.status = status;
            }
            PendingAction::Ping(conn_id) => {
                self.status = crate::i18n::tr_args("s0944", &[("conn_id", &(conn_id))]);
            }
            PendingAction::Cancel(_) => {
                let cancelled = resp
                    .data
                    .get("cancelled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let (msg, danger) = if cancelled {
                    (crate::i18n::tr("s0037").to_string(), false)
                } else {
                    (crate::i18n::tr("s0038").to_string(), true)
                };
                self.status = msg.clone();
                self.toast = Some((msg, danger));
            }
            PendingAction::SetAutoCommit(conn_id) => {
                let auto = resp
                    .data
                    .get("autoCommit")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                self.conn_tx.insert(conn_id, auto);
                self.status = if auto {
                    crate::i18n::tr("s0039")
                } else {
                    crate::i18n::tr("s0040")
                };
            }
            PendingAction::Commit(_) => {
                self.status = crate::i18n::tr("s0041");
                self.toast = Some((crate::i18n::tr("s0041"), false));
            }
            PendingAction::Rollback(_) => {
                self.status = crate::i18n::tr("s0042");
                self.toast = Some((crate::i18n::tr("s0042"), false));
            }
            PendingAction::ImportColumns => {
                self.handle_import_columns(&resp.data);
            }
            PendingAction::ImportBatch => {
                let (stop, message) = {
                    let Some(dlg) = self.transfer.import.as_mut() else {
                        return;
                    };
                    let inserted = resp
                        .data
                        .get("inserted")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let failed =
                        resp.data.get("failed").and_then(Value::as_u64).unwrap_or(0) as usize;
                    dlg.inserted += inserted;
                    dlg.failed += failed;
                    if let Some(errs) = resp.data.get("errors").and_then(Value::as_array) {
                        for e in errs.iter().take(200) {
                            let row = e.get("row").and_then(Value::as_u64).unwrap_or(0);
                            let default_msg = crate::i18n::tr("s0025");
                            let msg = e
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or(&default_msg);
                            dlg.errors.push(crate::i18n::tr_args(
                                "s0978",
                                &[("row", &(row)), ("msg", &(msg))],
                            ));
                        }
                    }
                    let stop = dlg.cancel_requested
                        || (dlg.stop_on_error && failed > 0)
                        || dlg.source.as_ref().is_none_or(|s| s.is_done());
                    if stop {
                        dlg.stage = ImportStage::Done;
                        dlg.message = if dlg.cancel_requested {
                            crate::i18n::tr_args(
                                "s0842",
                                &[("arg0", &dlg.inserted), ("arg1", &dlg.failed)],
                            )
                        } else if failed > 0 {
                            crate::i18n::tr_args(
                                "s0843",
                                &[("arg0", &dlg.inserted), ("arg1", &dlg.failed)],
                            )
                        } else {
                            crate::i18n::tr_args(
                                "s0844",
                                &[("arg0", &dlg.inserted), ("arg1", &dlg.failed)],
                            )
                        };
                    } else {
                        dlg.message = crate::i18n::tr_args("s0845", &[("arg0", &dlg.inserted)]);
                    }
                    (stop, dlg.message.clone())
                };
                self.status = message.clone();
                if stop {
                    self.toast = Some((message, false));
                } else {
                    self.send_import_batch();
                }
            }
            PendingAction::ExportSql(_) => {
                let file = resp.data.get("file").and_then(Value::as_str).unwrap_or("");
                let tables = resp.data.get("tables").and_then(Value::as_u64).unwrap_or(0);
                let rows = resp.data.get("rows").and_then(Value::as_u64).unwrap_or(0);
                let bytes = resp.data.get("bytes").and_then(Value::as_u64).unwrap_or(0);
                let failed = resp
                    .data
                    .get("failed")
                    .and_then(Value::as_array)
                    .map(|a| a.len())
                    .unwrap_or(0);
                let mut msg = crate::i18n::tr_args(
                    "s0945",
                    &[
                        ("tables", &(tables)),
                        ("rows", &(rows)),
                        ("file", &(file)),
                        ("kb", &(bytes / 1024)),
                    ],
                );
                if failed > 0 {
                    let names = resp
                        .data
                        .get("failed")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .take(3)
                                .collect::<Vec<_>>()
                                .join("；")
                        })
                        .unwrap_or_default();
                    msg.push_str(&crate::i18n::tr_args(
                        "s0946",
                        &[("failed", &(failed)), ("names", &(names))],
                    ));
                }
                self.status = msg.clone();
                self.toast = Some((msg, failed > 0));
            }
            PendingAction::ExecuteFile(_) => {
                let statements = resp
                    .data
                    .get("statements")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let update_count = resp
                    .data
                    .get("updateCount")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let errors = resp
                    .data
                    .get("errors")
                    .and_then(Value::as_array)
                    .map(|a| a.len())
                    .unwrap_or(0);
                let mut msg = crate::i18n::tr_args(
                    "s0947",
                    &[
                        ("statements", &(statements)),
                        ("update_count", &(update_count)),
                    ],
                );
                if errors > 0 {
                    let first = resp
                        .data
                        .get("errors")
                        .and_then(Value::as_array)
                        .and_then(|a| a.first())
                        .and_then(|e| e.get("message"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    msg.push_str(&crate::i18n::tr_args(
                        "s0948",
                        &[("errors", &(errors)), ("first", &(first))],
                    ));
                }
                self.status = msg.clone();
                self.toast = Some((msg, errors > 0));
            }
            PendingAction::SchemaMutation(ctx) => {
                // 数据网格保存的 WHERE 用的是网格里的显示值，必须逐条核对影响行数：命中 0 行
                // 或多行都说明语句没有精确命中用户看到的那一行，此时既不能提示成功，也不
                // 能清空草稿（用户需要复核后重试）。结构变更不设 data_tab_id，不受影响。
                if let Some(data_tab) = ctx.data_tab_id {
                    let result = parse_query(&resp.data);
                    if let Err(msg) =
                        crate::ui::data_grid::verify_mutation_row_counts(&result.statements)
                    {
                        crate::logging::error(&format!("数据网格保存影响行数异常: {msg}"));
                        self.status = msg.clone();
                        self.toast = Some((msg.clone(), true));
                        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == data_tab)
                            && let TabKind::DataGrid(g) = &mut tab.kind
                        {
                            g.status = msg;
                        }
                        return;
                    }
                }
                self.status = ctx.success_message.clone();
                self.toast = Some((ctx.success_message.clone(), false));
                self.refresh_tree_objects(&ctx.parent_id);
                if let Some(tab_id) = ctx.structure_tab_id {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
                        && let TabKind::Structure(s) = &mut tab.kind
                    {
                        s.design_mode = false;
                        s.design_columns.clear();
                        s.design_original.clear();
                        s.status = crate::i18n::tr("s0043");
                    }
                    self.send_structure_requests(tab_id);
                }
                if let Some(data_tab) = ctx.data_tab_id {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == data_tab)
                        && let TabKind::DataGrid(g) = &mut tab.kind
                    {
                        g.drafts.clear();
                        g.new_rows.clear();
                        g.insert_drafts.clear();
                        g.deleted_rows.clear();
                        g.deleted_history.clear();
                        g.edit_cell = None;
                        g.cell_input.clear();
                        // 保存成功后自动退出本次编辑，工具栏回到浏览状态。
                        g.editing = false;
                        g.status = crate::i18n::tr("s0044");
                    }
                    self.refresh_data_tab(data_tab);
                }
                if let Some(removed) = ctx.close_table.as_deref() {
                    let conn_id = ctx.conn_id.clone();
                    let catalog = ctx.catalog.clone();
                    let schema = ctx.schema.clone();
                    self.tabs.retain(|t| match &t.kind {
                        TabKind::DataGrid(g) => {
                            !(g.conn_id == conn_id
                                && g.catalog == catalog
                                && g.schema == schema
                                && g.table == removed)
                        }
                        TabKind::Structure(s) => {
                            !(s.conn_id == conn_id
                                && s.catalog == catalog
                                && s.schema == schema
                                && s.table == removed)
                        }
                        _ => true,
                    });
                    if self.tabs.is_empty() {
                        self.tabs.push(Tab::new(
                            self.next_tab_id,
                            crate::i18n::tr("s0016"),
                            TabKind::SqlEditor(SqlTab::default()),
                        ));
                        self.next_tab_id += 1;
                        self.active_tab = 0;
                    } else {
                        self.active_tab = self.active_tab.min(self.tabs.len() - 1);
                    }
                }
            }
        }
    }
}
