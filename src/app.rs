use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use cpui::{App, AppControl, Appearance, Ui};
use serde_json::{Value, json};

use crate::bridge::BridgeClient;
use crate::bridge::protocol::{
    BridgeInfo, ColumnInfo, ConnectInfo, DriverInfo, ForeignKeyInfo, IndexInfo, ResultSetBlock,
    TableStat,
    parse_list, parse_query,
};
use crate::config::{self, AppConfig, ConnectionProfile};
use crate::import::ImportSource;
use crate::model::{
    ColumnEditor, DataTab, DbNode, MutationContext, NodeKind, ObjectBrowserTab, PendingAction,
    SqlTab, StructureTab, Tab, TabKind,
};
use crate::ui;
use crate::util;

/// JDBC object types requested when expanding a catalog or schema.
/// `SYSTEM TABLE` / `SYSTEM VIEW` are needed for MySQL/MariaDB's
/// `information_schema` and `performance_schema` databases.
const OBJECT_TYPES: &[&str] = &[
    "TABLE", "VIEW", "SYSTEM TABLE", "SYSTEM VIEW", "PROCEDURE", "FUNCTION", "TRIGGER",
];

#[derive(Debug, Clone)]
pub struct PendingSql {
    pub tab_id: usize,
    pub conn_id: String,
    pub sql: String,
    pub explain: bool,
    pub mutation: Option<MutationContext>,
}

/// A data-page reload (refresh / paging / filter) held back until the user confirms
/// that unsaved cell edits, inserted rows and deleted rows may be discarded.
#[derive(Debug, Clone)]
pub struct DataReloadRequest {
    pub tab_id: usize,
    pub where_clause: String,
    pub order_by: String,
    pub limit: String,
    pub offset: usize,
}

/// Editable state of the connection dialog, kept across frames.
#[derive(Debug, Clone)]
pub struct ConnectionForm {
    pub preset_idx: usize,
    pub tab: usize,
    pub host: String,
    pub port: String,
    pub database: String,
    pub group_text: String,
    pub props_text: String,
}

impl Default for ConnectionForm {
    fn default() -> Self {
        Self {
            preset_idx: 0,
            tab: 0,
            host: String::new(),
            port: String::new(),
            database: String::new(),
            group_text: String::new(),
            props_text: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupDialogMode {
    Create,
    Rename,
}

#[derive(Debug, Clone)]
pub struct GroupDialog {
    pub mode: GroupDialogMode,
    pub path: String,
    pub original: Vec<String>,
}

/// Editable state of the "create table" dialog.
#[derive(Debug, Clone)]
pub struct CreateTableForm {
    pub conn_id: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub parent_id: String,
    pub name: String,
    pub columns: Vec<ColumnEditor>,
    pub sql: String,
    pub sql_edited: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnIoMode {
    Export,
    Import,
}

/// State of the "导出配置 / 导入配置" dialog.
#[derive(Debug, Clone)]
pub struct ConnectionIo {
    pub mode: ConnIoMode,
    /// Selected connection ids in `config.connections` (export) or in `bundle` (import).
    pub selected: BTreeSet<String>,
    pub bundle: Option<config::ConnectionBundle>,
    pub error: Option<String>,
}

/// 「导出配置 / 导入配置」的整套状态：已打开的对话框加上跨帧的延迟动作。
#[derive(Debug, Clone, Default)]
pub struct ConnectionIoState {
    pub dialog: Option<ConnectionIo>,
    /// 用户确认导出 / 导入后，留到下一帧再保存文件。
    pub pending_save: bool,
    /// 文件选择框关闭后，留到下一帧再读取文件。
    pub pending_open: bool,
}

/// Long-running transfer flows keep their state together; see `transfer` for the split.
pub use crate::transfer::{ExportFormat, ExportSqlDialog, ImportDialog, ImportStage, TransferState};
use crate::transfer::auto_map_import;

/// First-contact SSH host key awaiting the user's decision.
pub use crate::ssh_controller::TrustPrompt as SshTrustPrompt;

pub struct Workbench {
    pub config: AppConfig,
    pub bridge: Option<BridgeClient>,
    /// All SSH tunnel state lives here; see `ssh_controller` for why it is not a field soup.
    pub ssh: crate::ssh_controller::SshController,
    pub pending: HashMap<u64, PendingAction>,
    pub nodes: Vec<DbNode>,
    pub expanded: BTreeSet<String>,
    pub connected: HashSet<String>,
    pub conn_quote: HashMap<String, String>,
    pub conn_product: HashMap<String, String>,
    /// Connection id -> auto-commit mode (`true` by default).
    pub conn_tx: HashMap<String, bool>,
    /// 小写表名 -> 列信息，供 SQL 补全使用（来自数据页、结构页与按需加载）。
    pub column_cache: BTreeMap<String, Vec<ColumnInfo>>,
    pub selected_node: Option<String>,
    pub tree_search: String,
    pub tabs: Vec<Tab>,
    pub active_tab: usize,
    pub next_tab_id: usize,
    pub sidebar_width: f32,
    pub status: String,
    pub info: BridgeInfo,
    pub drivers: Vec<DriverInfo>,
    pub connection_dialog: Option<ConnectionProfile>,
    pub connection_is_new: bool,
    pub connection_form: ConnectionForm,
    pub group_dialog: Option<GroupDialog>,
    pub confirm_sql: Option<PendingSql>,
    pub delete_connection_id: Option<String>,
    pub delete_group_path: Option<Vec<String>>,
    pub create_table_dialog: Option<CreateTableForm>,
    pub delete_table: Option<DbNode>,
    /// 「设置」页尚未保存的编辑草稿；见 `settings_form`。
    pub settings_form: crate::settings_form::SettingsForm,
    pub toast: Option<(String, bool)>,
    pub pending_sql_open: bool,
    pub pending_sql_save: bool,
    pub source_save_pending: bool,
    pub pending_edit_source: Option<(usize, String)>,
    pub snippets: Vec<crate::snippets::Snippet>,
    pub snippet_dialog: Option<crate::model::SnippetDialog>,
    pub cell_view: Option<crate::model::CellView>,
    pub cell_save_pending: bool,
    pub conn_catalogs: HashMap<String, Vec<String>>,
    pub conn_schemas: HashMap<String, Vec<String>>,
    pub conn_database: HashMap<String, String>,
    /// Query history persisted in `history.json` instead of `config.json`.
    pub history: Vec<String>,
    pub conn_io: ConnectionIoState,
    pub transfer: crate::transfer::TransferState,
    pub execute_file_pending: bool,
    pub confirm_sql_file: Option<(String, String)>,
    /// Reload waiting for confirmation because the data tab has unsaved changes.
    pub pending_data_reload: Option<DataReloadRequest>,
}

/// Outcome of checking whether the configured jars for a database type can supply its driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverStatus {
    Ready,
    MissingJar,
    MissingClass,
}

/// Migrate legacy global `driver_paths` and infer `db_type` on saved connections.
/// Returns true when the configuration was changed.
pub fn migrate_legacy_drivers(cfg: &mut config::AppConfig) -> bool {
    let mut changed = false;
    for conn in &mut cfg.connections {
        if conn.db_type.trim().is_empty() && !conn.driver.trim().is_empty() {
            if let Some(label) = crate::ui::connections::preset_label_for_driver(&conn.driver) {
                conn.db_type = label.to_string();
                changed = true;
            }
        }
    }
    let legacy: Vec<String> = cfg
        .settings
        .driver_paths
        .drain(..)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if legacy.is_empty() {
        return changed;
    }
    changed = true;
    let mut targets: BTreeSet<String> = cfg
        .connections
        .iter()
        .map(|c| c.db_type.clone())
        .filter(|s| !s.is_empty())
        .collect();
    if targets.is_empty() {
        targets.insert(String::new());
    }
    for target in targets {
        let key = if target.is_empty() {
            config::LEGACY_DRIVER_GROUP.to_string()
        } else {
            target
        };
        let entry = cfg.settings.driver_bindings.entry(key).or_default();
        for path in &legacy {
            if !entry.contains(path) {
                entry.push(path.clone());
            }
        }
    }
    changed
}

impl Workbench {
    pub fn new() -> Self {
        let (mut config, load_report) = config::load_config_report();
        let migrated = migrate_legacy_drivers(&mut config);
        let settings_form = crate::settings_form::SettingsForm::from_config(&config);
        // Move history out of config.json the first time this version starts, then keep
        // it in its own file so saving connections never rewrites the history.
        let legacy_history = std::mem::take(&mut config.query_history);
        let mut history = config::load_history();
        if !config::history_path().exists() && !legacy_history.is_empty() {
            history = legacy_history;
            let _ = config::save_history(&history);
            let _ = config::save_config(&config);
        }
        let mut wb = Self {
            config,
            bridge: None,
            ssh: crate::ssh_controller::SshController::new(),
            pending: HashMap::new(),
            nodes: Vec::new(),
            expanded: BTreeSet::new(),
            connected: HashSet::new(),
            conn_quote: HashMap::new(),
            conn_product: HashMap::new(),
            conn_tx: HashMap::new(),
            column_cache: BTreeMap::new(),
            selected_node: None,
            tree_search: String::new(),
            tabs: vec![Tab::new(0, "SQL 编辑器", TabKind::SqlEditor(SqlTab::default()))],
            active_tab: 0,
            next_tab_id: 1,
            sidebar_width: 260.0,
            status: "正在启动 Java JDBC 桥接…".into(),
            info: BridgeInfo::default(),
            drivers: Vec::new(),
            connection_dialog: None,
            connection_is_new: true,
            connection_form: ConnectionForm::default(),
            group_dialog: None,
            confirm_sql: None,
            delete_connection_id: None,
            delete_group_path: None,
            create_table_dialog: None,
            delete_table: None,
            settings_form,
            toast: None,
            pending_sql_open: false,
            pending_sql_save: false,
            source_save_pending: false,
            pending_edit_source: None,
            snippets: crate::snippets::load_snippets(),
            snippet_dialog: None,
            cell_view: None,
            cell_save_pending: false,
            conn_catalogs: HashMap::new(),
            conn_schemas: HashMap::new(),
            conn_database: HashMap::new(),
            history,
            conn_io: ConnectionIoState::default(),
            transfer: crate::transfer::TransferState::default(),
            execute_file_pending: false,
            confirm_sql_file: None,
            pending_data_reload: None,
        };
        wb.rebuild_tree();
        if migrated {
            wb.persist();
        }
        if let Some(path) = load_report.broken_backup {
            // Tell the user their profiles are gone but recoverable, instead of
            // silently starting empty and overwriting the file later.
            let msg = format!(
                "配置文件解析失败，已备份为 {}，当前以空配置启动；请检查后重命名恢复",
                path.display()
            );
            wb.status = msg.clone();
            wb.toast = Some((msg, true));
        } else if let Some(err) = load_report.broken_error {
            wb.status = format!("配置文件解析失败且无法备份: {err}");
            wb.toast = Some((wb.status.clone(), true));
        }
        wb
    }

    pub fn persist(&self) {
        let _ = config::save_config(&self.config);
    }

    pub fn save_history(&self) {
        let _ = config::save_history(&self.history);
    }

    pub fn send(&mut self, cmd: &str, params: Value, action: PendingAction) {
        let Some(bridge) = self.bridge.as_ref() else {
            self.status = "Java JDBC 桥接未启动".into();
            return;
        };
        match bridge.send(cmd, params) {
            Ok(id) => {
                self.pending.insert(id, action);
            }
            Err(e) => {
                self.status = e.clone();
                self.toast = Some((e, true));
            }
        }
    }

    fn start_bridge(&mut self, waker: cpui::Waker) {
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

    fn drain_responses(&mut self) {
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

    fn handle_response(&mut self, resp: crate::bridge::protocol::Response, action: PendingAction) {
        if !resp.ok {
            let msg = resp.error.unwrap_or_else(|| "未知错误".into());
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
                resp.id, action
            ));
            if matches!(action, PendingAction::ImportBatch) {
                if let Some(dlg) = self.transfer.import.as_mut() {
                    dlg.stage = ImportStage::Done;
                    dlg.message = full.clone();
                }
            }
            if let Some(tab_id) = match action {
                PendingAction::OpenTable(id)
                | PendingAction::Query(id)
                | PendingAction::Execute(id)
                | PendingAction::Explain(id) => Some(id),
                PendingAction::SchemaMutation(ref ctx) => ctx.structure_tab_id,
                _ => None,
            } {
                self.set_tab_status(tab_id, "执行失败");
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
                self.drivers = parse_list(&resp.data.get("drivers").unwrap_or(&Value::Null));
                self.status = format!("已加载 {} 个 JDBC 驱动", self.drivers.len());
            }
            PendingAction::BridgeInfo => {
                self.info = serde_json::from_value(resp.data).unwrap_or_default();
                self.status = format!(
                    "Java {} · {} 个 JDBC 驱动就绪",
                    self.info.java_version,
                    self.drivers.len()
                );
            }
            PendingAction::Connect(conn_id) => {
                let info: ConnectInfo = serde_json::from_value(resp.data).unwrap_or_default();
                self.connected.insert(conn_id.clone());
                self.conn_quote.insert(
                    conn_id.clone(),
                    info.identifier_quote.unwrap_or_else(|| "\"".into()),
                );
                self.conn_product.insert(conn_id.clone(), info.db_product.clone());
                self.conn_tx.insert(conn_id.clone(), info.auto_commit);
                self.conn_catalogs.insert(
                    conn_id.clone(),
                    info.catalog.clone().map(|c| vec![c]).unwrap_or_default(),
                );
                let current_db = info.catalog.clone().or_else(|| info.schema.clone()).unwrap_or_default();
                if !current_db.is_empty() {
                    self.conn_database.insert(conn_id.clone(), current_db);
                }
                self.expanded.insert(format!("conn:{conn_id}"));
                self.status = format!(
                    "已连接 {} ({})",
                    info.db_product, info.db_version
                );
                self.toast = Some((format!("已连接 {}", info.db_product), false));
                let node_id = format!("conn:{conn_id}");
                if let Some(node) = self.find_node_mut(&node_id) {
                    // `catalogs` is already in flight; avoid a duplicate request from the tree loop.
                    node.children_loaded = true;
                    node.children.clear();
                }
                self.send("catalogs", json!({ "session": conn_id }), PendingAction::Catalogs(conn_id));
            }
            PendingAction::TestConnect => {
                let info: ConnectInfo = serde_json::from_value(resp.data).unwrap_or_default();
                self.toast = Some((format!("连接测试成功: {} {}", info.db_product, info.db_version), false));
                self.send("disconnect", json!({ "session": "__test__" }), PendingAction::Disconnect("__test__".into()));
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
                self.status = "已断开连接".into();
            }
            PendingAction::Catalogs(conn_id) => {
                let catalogs = parse_list::<String>(&resp.data);
                self.conn_catalogs.insert(conn_id.clone(), catalogs.clone());
                if catalogs.len() == 1 && !self.conn_database.contains_key(&conn_id) {
                    self.conn_database.insert(conn_id.clone(), catalogs[0].clone());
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
                let loading = self.loading_node(&parent, Some(catalog.clone()), None, conn_id.clone());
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
                    .transfer.export
                    .as_ref()
                    .is_some_and(|d| d.loading && d.parent_id == parent);
                let mut export_tables = None;
                let Some(node) = self.find_node_mut(&parent) else { return };
                node.children.retain(|c| matches!(c.kind, NodeKind::Catalog | NodeKind::Schema));
                node.children_loaded = true;
                if objects.is_empty() {
                    node.children.push(DbNode {
                        id: format!("{parent}/empty"),
                        label: "（无对象）".into(),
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
                if let (Some(tables), Some(dialog)) = (export_tables, self.transfer.export.as_mut()) {
                    if dialog.parent_id == parent {
                        dialog.selected = tables.iter().map(|(name, _)| name.clone()).collect();
                        dialog.tables = tables;
                        dialog.loading = false;
                    }
                }
            }
            PendingAction::OpenTable(tab_id) => {
                let result = parse_query(&resp.data);
                let mut cache_entry = None;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let TabKind::DataGrid(ref mut grid) = tab.kind {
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
                        grid.status = format!("已加载 {} 行", grid.result.as_ref().map(|r| r.first_grid().map(|b| b.rows.len()).unwrap_or(0)).unwrap_or(0));
                    }
                }
                if let Some((table, cols)) = cache_entry {
                    self.column_cache.insert(table, cols);
                }
            }
            PendingAction::DataColumns(tab_id) => {
                let cols = parse_list::<ColumnInfo>(&resp.data);
                let pks: Vec<String> = cols.iter().filter(|c| c.primary_key).map(|c| c.name.clone()).collect();
                let mut cache_entry = None;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let TabKind::DataGrid(ref mut grid) = tab.kind {
                        grid.pk_columns = pks;
                        cache_entry = Some((grid.table.to_ascii_lowercase(), cols));
                    }
                }
                if let Some((table, cols)) = cache_entry {
                    self.column_cache.insert(table, cols);
                }
            }
            PendingAction::CompletionColumns(table) => {
                let cols = parse_list::<ColumnInfo>(&resp.data);
                self.column_cache.insert(table, cols);
            }
            PendingAction::Query(tab_id) | PendingAction::Execute(tab_id) | PendingAction::Explain(tab_id) => {
                let result = parse_query(&resp.data);
                let secs = result.elapsed_ms as f64 / 1000.0;
                let status = format!(
                    "{} 条语句 · {} ms · 影响 {} 行{}",
                    result.statements.len(),
                    result.elapsed_ms,
                    result.update_count,
                    if result.truncated { "（结果已截断）" } else { "" }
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
                    if !sql.trim().is_empty() {
                        self.history.insert(0, sql);
                        self.history.truncate(200);
                        self.save_history();
                    }
                }
                self.status = format!("SQL 执行完成（{secs:.2}s）");
            }
            PendingAction::StructureColumns(tab_id) => {
                let cols = parse_list::<ColumnInfo>(&resp.data);
                let conn_id = self.tabs.iter().find(|t| t.id == tab_id).and_then(|t| {
                    match &t.kind {
                        TabKind::Structure(s) => Some(s.conn_id.clone()),
                        _ => None,
                    }
                });
                let mysql = conn_id.as_deref().map(|id| self.is_mysql_like(id)).unwrap_or(false);
                let mut cache_entry = None;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let TabKind::Structure(ref mut s) = tab.kind {
                        s.columns = cols;
                        s.status = format!("{} 个字段", s.columns.len());
                        cache_entry = Some((s.table.to_ascii_lowercase(), s.columns.clone()));
                        if s.pending_design {
                            s.pending_design = false;
                            let mut original: Vec<ColumnEditor> = s
                                .columns
                                .iter()
                                .map(ColumnEditor::from_column)
                                .collect();
                            for c in &mut original {
                                c.type_idx = crate::ui::structure::default_type_idx(mysql, &c.type_name);
                            }
                            s.design_columns = original.clone();
                            s.design_original = original;
                            s.design_mode = true;
                            s.sub_tab = 0;
                            s.status = "设计态：可编辑列定义与类型，Ctrl+S 保存".into();
                        }
                    }
                }
                if let Some((table, cols)) = cache_entry {
                    self.column_cache.insert(table, cols);
                }
            }
            PendingAction::StructureIndexes(tab_id) => {
                let idx = parse_list::<IndexInfo>(&resp.data);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let TabKind::Structure(ref mut s) = tab.kind {
                        s.indexes = idx;
                    }
                }
            }
            PendingAction::StructureFks(tab_id) => {
                let fks = parse_list::<ForeignKeyInfo>(&resp.data);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let TabKind::Structure(ref mut s) = tab.kind {
                        s.foreign_keys = fks;
                    }
                }
            }
            PendingAction::StructureDdl(tab_id) => {
                let ddl = resp.data.get("sql").and_then(Value::as_str).unwrap_or("").to_string();
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let TabKind::Structure(ref mut s) = tab.kind {
                        s.ddl = ddl;
                    }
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
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let TabKind::ObjectBrowser(ref mut b) = tab.kind {
                        let tables = items.iter().filter(|i| !i.is_view()).count();
                        let views = items.len() - tables;
                        b.items = items;
                        b.loading = false;
                        b.selected = None;
                        b.status = match estimate_error {
                            Some(err) => format!("{tables} 个表 · {views} 个视图 · 估算不可用: {err}"),
                            None => format!("{tables} 个表 · {views} 个视图 · 行数与大小为元数据估算"),
                        };
                    }
                }
            }
            PendingAction::EditorSchemas(conn_id) => {
                let schemas = parse_list::<String>(&resp.data);
                self.conn_schemas.insert(conn_id, schemas);
            }
            PendingAction::UseDatabase(conn_id, label, _) => {
                if let Some(catalog) = resp.data.get("catalog").and_then(Value::as_str) {
                    if !catalog.is_empty() {
                        let entry = self.conn_catalogs.entry(conn_id.clone()).or_default();
                        if !entry.iter().any(|c| c == catalog) { entry.push(catalog.to_string()); }
                    }
                }
                if let Some(schema) = resp.data.get("schema").and_then(Value::as_str) {
                    if !schema.is_empty() {
                        let entry = self.conn_schemas.entry(conn_id.clone()).or_default();
                        if !entry.iter().any(|s| s == schema) { entry.push(schema.to_string()); }
                    }
                }
                self.conn_database.insert(conn_id, label.clone());
                let status = format!("已切换数据库 {label}");
                self.status = status.clone();
                self.toast = Some((status, false));
            }
            PendingAction::CellValue => {
                if let Some(view) = self.cell_view.as_mut() {
                    view.value = resp.data.get("value").and_then(Value::as_str).unwrap_or("").to_string();
                    view.binary = resp.data.get("binary").and_then(Value::as_bool).unwrap_or(false);
                    view.length = resp.data.get("length").and_then(Value::as_u64).unwrap_or(0) as usize;
                    view.hex_mode = view.binary;
                    view.loading = false;
                    view.status = if view.binary {
                        format!("二进制字段 · {} 字节", view.length)
                    } else {
                        format!("完整内容 · {} 字符", view.length)
                    };
                }
                self.status = "已读取完整单元格内容".into();
            }
            PendingAction::Source(tab_id) => {
                let sql = resp.data.get("sql").and_then(Value::as_str).unwrap_or("").to_string();
                let note = resp.data.get("note").and_then(Value::as_str).unwrap_or("").to_string();
                let available = resp.data.get("available").and_then(Value::as_bool).unwrap_or(true);
                let status = if available { "已读取源码".to_string() } else { "源码不可用".to_string() };
                let mut for_editor = None;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let TabKind::Source(ref mut s) = tab.kind {
                        s.sql = sql.clone();
                        s.note = note;
                        s.loading = false;
                        s.status = status.clone();
                        if self.pending_edit_source.as_ref().map(|(id, _)| *id) == Some(tab_id) {
                            for_editor = Some((s.conn_id.clone(), sql));
                        }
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
                    tables: parse_list(&resp.data.get("tables").unwrap_or(&Value::Null)),
                    relations: parse_list(&resp.data.get("relations").unwrap_or(&Value::Null)),
                };
                let positions = crate::ui::er_diagram::layout_positions(&model);
                let status = format!(
                    "{} 个表 · {} 条外键关系",
                    model.tables.len(), model.relations.len()
                );
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let TabKind::ErDiagram(ref mut d) = tab.kind {
                        d.tables = model.tables;
                        d.relations = model.relations;
                        d.positions = positions;
                        d.loading = false;
                        d.status = status.clone();
                    }
                }
                self.status = status;
            }
            PendingAction::Ping(conn_id) => {
                self.status = format!("连接 {conn_id} 健康检查完成");
            }
            PendingAction::Cancel(_) => {
                let cancelled = resp.data.get("cancelled").and_then(Value::as_bool).unwrap_or(false);
                let (msg, danger) = if cancelled {
                    ("已发送取消请求".to_string(), false)
                } else {
                    ("没有正在执行的语句可取消".to_string(), true)
                };
                self.status = msg.clone();
                self.toast = Some((msg, danger));
            }
            PendingAction::SetAutoCommit(conn_id) => {
                let auto = resp.data.get("autoCommit").and_then(Value::as_bool).unwrap_or(true);
                self.conn_tx.insert(conn_id, auto);
                self.status = if auto {
                    "已切换为自动提交（如有未提交事务已隐式提交）".into()
                } else {
                    "已开启手动事务：后续语句需点「提交」才会生效".into()
                };
            }
            PendingAction::Commit(_) => {
                self.status = "事务已提交".into();
                self.toast = Some(("事务已提交".into(), false));
            }
            PendingAction::Rollback(_) => {
                self.status = "事务已回滚".into();
                self.toast = Some(("事务已回滚".into(), false));
            }
            PendingAction::ImportColumns => {
                self.handle_import_columns(&resp.data);
            }
            PendingAction::ImportBatch => {
                let (stop, message) = {
                    let Some(dlg) = self.transfer.import.as_mut() else { return };
                    let inserted = resp.data.get("inserted").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let failed = resp.data.get("failed").and_then(Value::as_u64).unwrap_or(0) as usize;
                    dlg.inserted += inserted;
                    dlg.failed += failed;
                    if let Some(errs) = resp.data.get("errors").and_then(Value::as_array) {
                        for e in errs.iter().take(200) {
                            let row = e.get("row").and_then(Value::as_u64).unwrap_or(0);
                            let msg = e.get("message").and_then(Value::as_str).unwrap_or("未知错误");
                            dlg.errors.push(format!("第 {row} 行: {msg}"));
                        }
                    }
                    let stop = dlg.cancel_requested
                        || (dlg.stop_on_error && failed > 0)
                        || dlg.source.as_ref().is_none_or(|s| s.is_done());
                    if stop {
                        dlg.stage = ImportStage::Done;
                        dlg.message = if dlg.cancel_requested {
                            format!("已停止导入：成功 {} 行，失败 {} 行", dlg.inserted, dlg.failed)
                        } else if failed > 0 {
                            format!("导入结束：成功 {} 行，失败 {} 行（请查看错误明细）", dlg.inserted, dlg.failed)
                        } else {
                            format!("导入完成：成功 {} 行，失败 {} 行", dlg.inserted, dlg.failed)
                        };
                    } else {
                        dlg.message = format!("已导入 {} 行…", dlg.inserted);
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
                let mut msg = format!("已导出 {tables} 个对象、{rows} 行数据到 {file}（{} KB）", bytes / 1024);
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
                    msg.push_str(&format!("；{failed} 个对象失败：{names}"));
                }
                self.status = msg.clone();
                self.toast = Some((msg, failed > 0));
            }
            PendingAction::ExecuteFile(_) => {
                let statements = resp.data.get("statements").and_then(Value::as_u64).unwrap_or(0);
                let update_count = resp.data.get("updateCount").and_then(Value::as_u64).unwrap_or(0);
                let errors = resp.data.get("errors").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
                let mut msg = format!("SQL 文件已执行 {statements} 条语句，影响 {update_count} 行");
                if errors > 0 {
                    let first = resp.data.get("errors").and_then(Value::as_array)
                        .and_then(|a| a.first())
                        .and_then(|e| e.get("message"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    msg.push_str(&format!("；{errors} 条失败：{first}"));
                }
                self.status = msg.clone();
                self.toast = Some((msg, errors > 0));
            }
            PendingAction::SchemaMutation(ctx) => {
                self.status = ctx.success_message.clone();
                self.toast = Some((ctx.success_message.clone(), false));
                self.refresh_tree_objects(&ctx.parent_id);
                if let Some(tab_id) = ctx.structure_tab_id {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                        if let TabKind::Structure(s) = &mut tab.kind {
                            s.design_mode = false;
                            s.design_columns.clear();
                            s.design_original.clear();
                            s.status = "结构已更新".into();
                        }
                    }
                    self.send_structure_requests(tab_id);
                }
                if let Some(data_tab) = ctx.data_tab_id {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == data_tab) {
                        if let TabKind::DataGrid(g) = &mut tab.kind {
                            g.drafts.clear();
                            g.new_rows.clear();
                            g.insert_drafts.clear();
                            g.deleted_rows.clear();
                            g.edit_cell = None;
                            g.status = "保存成功".into();
                        }
                    }
                    self.refresh_data_tab(data_tab);
                }
                if let Some(removed) = ctx.close_table.as_deref() {
                    let conn_id = ctx.conn_id.clone();
                    let catalog = ctx.catalog.clone();
                    let schema = ctx.schema.clone();
                    self.tabs.retain(|t| match &t.kind {
                        TabKind::DataGrid(g) => !(g.conn_id == conn_id
                            && g.catalog == catalog && g.schema == schema && g.table == removed),
                        TabKind::Structure(s) => !(s.conn_id == conn_id
                            && s.catalog == catalog && s.schema == schema && s.table == removed),
                        _ => true,
                    });
                    if self.tabs.is_empty() {
                        self.tabs.push(Tab::new(self.next_tab_id, "SQL 编辑器", TabKind::SqlEditor(SqlTab::default())));
                        self.next_tab_id += 1;
                        self.active_tab = 0;
                    } else {
                        self.active_tab = self.active_tab.min(self.tabs.len() - 1);
                    }
                }
            }
        }
    }

    pub fn parent_node_id(&self, child_id: &str) -> Option<String> {
        fn walk(nodes: &[DbNode], child: &str) -> Option<String> {
            for n in nodes {
                if n.children.iter().any(|c| c.id == child) {
                    return Some(n.id.clone());
                }
                if let Some(found) = walk(&n.children, child) {
                    return Some(found);
                }
            }
            None
        }
        walk(&self.nodes, child_id)
    }

    /// Forces the tree node to reload its children from JDBC metadata.
    pub fn refresh_tree_objects(&mut self, parent_id: &str) {
        if let Some(node) = self.find_node_mut(parent_id) {
            node.children_loaded = false;
            node.children.clear();
        }
        self.ensure_node_loaded(parent_id);
    }

    pub fn is_mysql_like(&self, conn_id: &str) -> bool {
        self.conn_product
            .get(conn_id)
            .is_some_and(|p| p.to_ascii_lowercase().contains("mysql") || p.to_ascii_lowercase().contains("mariadb"))
    }

    /// Requests a schema-changing statement with a confirmation dialog.
    pub fn request_mutation(
        &mut self,
        tab_id: usize,
        conn_id: String,
        sql: String,
        mutation: MutationContext,
    ) {
        if sql.trim().is_empty() {
            self.toast = Some(("请填写要执行的 SQL".into(), true));
            return;
        }
        if let Some(profile) = self.config.connections.iter().find(|c| c.id == conn_id) {
            if profile.read_only {
                self.toast = Some(("只读连接禁止修改表结构".into(), true));
                return;
            }
        }
        if !self.connected.contains(&conn_id) {
            self.toast = Some(("当前连接尚未建立，请先连接".into(), true));
            return;
        }
        self.confirm_sql = Some(PendingSql {
            tab_id,
            conn_id,
            sql,
            explain: false,
            mutation: Some(mutation),
        });
    }

    pub fn begin_create_table(&mut self, parent: &DbNode) {
        let quote = self.conn_quote.get(&parent.conn_id).cloned().unwrap_or_else(|| "\"".into());
        let mysql = self.is_mysql_like(&parent.conn_id);
        let columns = vec![ColumnEditor {
            mode: crate::model::ColumnEditMode::Add,
            name: "id".into(),
            type_name: "BIGINT".into(),
            type_idx: 0,
            nullable: false,
            primary_key: true,
            default_value: String::new(),
            remark: String::new(),
        }];
        let sql = util::create_table_sql(&parent.catalog, &parent.schema, "new_table", &quote, mysql, &columns);
        self.create_table_dialog = Some(CreateTableForm {
            conn_id: parent.conn_id.clone(),
            catalog: parent.catalog.clone(),
            schema: parent.schema.clone(),
            parent_id: parent.id.clone(),
            name: "new_table".into(),
            columns,
            sql,
            sql_edited: false,
        });
    }

    pub fn regenerate_create_sql(form: &mut CreateTableForm, quote: &str, mysql: bool) {
        form.sql = util::create_table_sql(
            &form.catalog, &form.schema, form.name.trim(), quote, mysql, &form.columns,
        );
        form.sql_edited = false;
    }

    pub fn request_create_table(&mut self, tab_id: usize, form: &CreateTableForm) {
        if form.name.trim().is_empty() {
            self.toast = Some(("请填写表名".into(), true));
            return;
        }
        let quote = self.conn_quote.get(&form.conn_id).cloned().unwrap_or_else(|| "\"".into());
        let sql = if form.sql_edited {
            form.sql.clone()
        } else {
            util::create_table_sql(
                &form.catalog, &form.schema, form.name.trim(), &quote,
                self.is_mysql_like(&form.conn_id), &form.columns,
            )
        };
        let mutation = MutationContext {
            conn_id: form.conn_id.clone(),
            catalog: form.catalog.clone(),
            schema: form.schema.clone(),
            parent_id: form.parent_id.clone(),
            structure_tab_id: None,
            data_tab_id: None,
            close_table: None,
            success_message: format!("表 {} 已创建", form.name.trim()),
        };
        self.request_mutation(tab_id, form.conn_id.clone(), sql, mutation);
    }

    /// Locates the tree node for a catalog/schema scope, used when a table comes from
    /// the object browser rather than the tree itself.
    fn find_parent_for_scope(
        &self,
        conn_id: &str,
        catalog: &Option<String>,
        schema: &Option<String>,
    ) -> Option<String> {
        fn walk(
            nodes: &[DbNode],
            conn_id: &str,
            catalog: &Option<String>,
            schema: &Option<String>,
        ) -> Option<String> {
            for n in nodes {
                if n.conn_id != conn_id {
                    continue;
                }
                let matched = match n.kind {
                    NodeKind::Schema if schema.as_deref() == Some(n.name.as_str()) => {
                        catalog.is_none() || catalog.as_deref() == n.catalog.as_deref()
                    }
                    NodeKind::Catalog => {
                        schema.is_none() && catalog.as_deref() == Some(n.name.as_str())
                    }
                    _ => false,
                };
                if matched {
                    return Some(n.id.clone());
                }
                if let Some(found) = walk(&n.children, conn_id, catalog, schema) {
                    return Some(found);
                }
            }
            None
        }
        walk(&self.nodes, conn_id, catalog, schema)
    }

    pub fn request_delete_table(&mut self, node: &DbNode) {
        let parent_id = self
            .parent_node_id(&node.id)
            .or_else(|| self.find_parent_for_scope(&node.conn_id, &node.catalog, &node.schema))
            .unwrap_or_else(|| format!("conn:{}", node.conn_id));
        let quote = self.conn_quote.get(&node.conn_id).cloned().unwrap_or_else(|| "\"".into());
        let is_view = node.kind == NodeKind::View
            || node.object_type.eq_ignore_ascii_case("VIEW")
            || node.object_type.eq_ignore_ascii_case("SYSTEM VIEW");
        let verb = if is_view { "DROP VIEW" } else { "DROP TABLE" };
        let sql = format!(
            "{verb} {};",
            util::qualified_ident(&node.catalog, &node.schema, &node.name, &quote)
        );
        let mutation = MutationContext {
            conn_id: node.conn_id.clone(),
            catalog: node.catalog.clone(),
            schema: node.schema.clone(),
            parent_id,
            structure_tab_id: None,
            data_tab_id: None,
            close_table: Some(node.name.clone()),
            success_message: format!("已删除 {} {}", if is_view { "视图" } else { "表" }, node.name),
        };
        let tab_id = self.active_tab;
        self.request_mutation(tab_id, node.conn_id.clone(), sql, mutation);
    }

    /// Executes a confirmed schema-changing statement as a single `execute` command.
    pub fn dispatch_mutation(&mut self, tab_id: usize, conn_id: String, sql: String, mutation: MutationContext) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            if let TabKind::Structure(s) = &mut tab.kind {
                s.status = "执行结构变更…".into();
            }
        }
        self.send(
            "execute",
            json!({ "session": conn_id, "sql": sql, "timeout": self.config.settings.query_timeout }),
            PendingAction::SchemaMutation(mutation),
        );
    }

    fn loading_node(&self, parent: &str, catalog: Option<String>, schema: Option<String>, conn_id: String) -> DbNode {
        DbNode {
            id: format!("{parent}/loading"),
            label: "加载对象…".into(),
            kind: NodeKind::Placeholder,
            conn_id,
            catalog,
            schema,
            name: String::new(),
            object_type: String::new(),
            children_loaded: true,
            children: Vec::new(),
        }
    }

    pub fn find_node_for_table(
        &self,
        conn_id: &str,
        catalog: &Option<String>,
        schema: &Option<String>,
        table: &str,
    ) -> Option<DbNode> {
        fn walk(nodes: &[DbNode], pred: &dyn Fn(&DbNode) -> bool) -> Option<DbNode> {
            for n in nodes {
                if pred(n) {
                    return Some(n.clone());
                }
                if let Some(found) = walk(&n.children, pred) {
                    return Some(found);
                }
            }
            None
        }
        walk(&self.nodes, &|n| {
            n.conn_id == conn_id
                && n.name == table
                && n.catalog == *catalog
                && n.schema == *schema
                && matches!(n.kind, NodeKind::Table | NodeKind::View)
        })
    }

    fn find_node_mut(&mut self, id: &str) -> Option<&mut DbNode> {
        for n in &mut self.nodes {
            if let Some(found) = n.find_mut(id) {
                return Some(found);
            }
        }
        None
    }

    fn find_node_by_catalog(&self, conn_id: &str, catalog: &str) -> Option<String> {
        fn walk(node: &DbNode, conn_id: &str, catalog: &str) -> Option<String> {
            if node.conn_id == conn_id && node.catalog.as_deref() == Some(catalog) {
                if node.kind == NodeKind::Catalog {
                    return Some(node.id.clone());
                }
            }
            for c in &node.children {
                if let Some(found) = walk(c, conn_id, catalog) {
                    return Some(found);
                }
            }
            None
        }
        self.nodes.iter().find_map(|n| walk(n, conn_id, catalog))
    }

    fn set_tab_status(&mut self, tab_id: usize, status: &str) {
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

    pub fn sync_settings_drafts(&mut self) {
        self.settings_form.java_edit = self.config.settings.java_path.clone();
        self.settings_form.driver_bindings = self.config.settings.driver_bindings.clone();
        self.settings_form.driver_path_edit.clear();
        if !self.settings_form.driver_type.is_empty()
            && crate::ui::connections::preset_by_label(&self.settings_form.driver_type).is_none()
            && !self.settings_form.driver_bindings.contains_key(&self.settings_form.driver_type)
            && self.settings_form.driver_type != config::LEGACY_DRIVER_GROUP
        {
            self.settings_form.driver_type = crate::ui::connections::PRESETS[0].0.to_string();
        }
        self.settings_form.driver_classes = self.config.settings.driver_classes.clone();
        self.settings_form.driver_class_edit = self
            .settings_form.driver_classes
            .get(&self.settings_form.driver_type)
            .cloned()
            .unwrap_or_default();
        self.settings_form.appearance_edit = self.config.settings.appearance.clone();
        self.settings_form.page_size_edit = self.config.settings.page_size.to_string();
        self.settings_form.timeout_edit = self.config.settings.query_timeout.to_string();
        self.settings_form.confirm_production_edit = self.config.settings.confirm_production;
        self.settings_form.save_passwords_edit = self.config.settings.save_passwords;
    }

    /// Switch the JDBC driver manager to another database type, keeping the edited class.
    pub fn select_driver_type(&mut self, db_type: String) {
        if db_type == self.settings_form.driver_type {
            return;
        }
        self.store_driver_class_edit();
        self.settings_form.driver_type = db_type;
        self.settings_form.driver_class_edit = self
            .settings_form.driver_classes
            .get(&self.settings_form.driver_type)
            .cloned()
            .unwrap_or_default();
        self.settings_form.driver_path_edit.clear();
    }

    /// Write the driver-class editor back into the draft map (empty removes the override).
    pub fn store_driver_class_edit(&mut self) {
        if self.settings_form.driver_type.trim().is_empty() {
            return;
        }
        let value = self.settings_form.driver_class_edit.trim().to_string();
        if value.is_empty() {
            self.settings_form.driver_classes.remove(&self.settings_form.driver_type);
        } else {
            self.settings_form.driver_classes
                .insert(self.settings_form.driver_type.clone(), value);
        }
    }

    /// User-configured custom driver class for a database type, if any.
    pub fn custom_driver_class(&self, db_type: &str) -> Option<String> {
        self.config
            .settings
            .driver_classes
            .get(db_type)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    /// Driver class in effect for a database type: the custom override, else the preset default.
    pub fn driver_class_for(&self, db_type: &str) -> String {
        self.custom_driver_class(db_type).unwrap_or_else(|| {
            crate::ui::connections::preset_by_label(db_type)
                .map(|(_, class, _)| class.to_string())
                .unwrap_or_default()
        })
    }

    /// Class sent with `connect`: a per-connection value wins unless it is just the preset
    /// default, in which case the type's configured custom class replaces it.
    pub fn effective_driver(&self, db_type: &str, driver: &str) -> String {
        let driver = driver.trim();
        let Some(custom) = self.custom_driver_class(db_type) else {
            return driver.to_string();
        };
        let preset_default = crate::ui::connections::preset_by_label(db_type)
            .map(|(_, class, _)| class)
            .unwrap_or("");
        if driver.is_empty() || (!preset_default.is_empty() && driver == preset_default) {
            custom
        } else {
            driver.to_string()
        }
    }

    /// JAR/directory paths associated with a database type in the persisted config.
    pub fn driver_binding_paths(&self, db_type: &str) -> &[String] {
        self.config
            .settings
            .driver_bindings
            .get(db_type)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Whether the loaded drivers for `db_type` can supply its expected driver class.
    pub fn driver_status(&self, db_type: &str) -> DriverStatus {
        let paths = self.driver_binding_paths(db_type);
        let expected = self.driver_class_for(db_type);
        let has = |group: &str| {
            self.drivers.iter().any(|d| {
                d.group == group && (expected.is_empty() || d.class_name == expected)
            })
        };
        if paths.iter().all(|p| p.trim().is_empty()) {
            // Old global driver paths are kept in `__legacy__` as a compatibility fallback.
            return if has(config::LEGACY_DRIVER_GROUP) {
                DriverStatus::Ready
            } else {
                DriverStatus::MissingJar
            };
        }
        if has(db_type) {
            DriverStatus::Ready
        } else {
            DriverStatus::MissingClass
        }
    }

    /// Add a jar/directory path to the draft bindings of `db_type`.
    pub fn add_driver_binding(&mut self, db_type: &str, path: String) {
        let path = path.trim().to_string();
        if path.is_empty() || db_type.trim().is_empty() {
            return;
        }
        let entry = self.settings_form.driver_bindings.entry(db_type.to_string()).or_default();
        if !entry.contains(&path) {
            entry.push(path);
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

    fn send_open_table(&mut self, tab_id: usize) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else { return };
        let TabKind::DataGrid(g) = &tab.kind else { return };
        let (conn_id, catalog, schema, table) = (g.conn_id.clone(), g.catalog.clone(), g.schema.clone(), g.table.clone());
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
    }

    pub fn refresh_data_tab(&mut self, tab_id: usize) {
        self.send_open_table(tab_id);
    }

    /// Table and view names loaded in the object tree, for SQL completion.
    /// Databases (or schemas) selectable in the SQL editor for `conn_id`.
    pub fn database_options(&self, conn_id: &str) -> Vec<(String, Option<String>, Option<String>)> {
        let catalogs = self.conn_catalogs.get(conn_id).cloned().unwrap_or_default();
        let schemas = self.conn_schemas.get(conn_id).cloned().unwrap_or_default();
        const SYSTEM: &[&str] = &[
            "INFORMATION_SCHEMA", "PG_CATALOG", "PG_TOAST", "SYS", "SYSTEM", "SYSCAT",
            "SYSIBM", "PERFORMANCE_SCHEMA", "MYSQL", "SQLJ", "SQLITE_MASTER",
        ];
        let mut out = Vec::new();
        if catalogs.len() > 1 {
            for c in catalogs {
                out.push((c.clone(), Some(c), None));
            }
        } else if !schemas.is_empty() {
            let cat = catalogs.first().cloned();
            for s in schemas {
                if s.is_empty() || SYSTEM.contains(&s.to_ascii_uppercase().as_str()) {
                    continue;
                }
                out.push((s.clone(), cat.clone(), Some(s)));
            }
        } else {
            for c in catalogs {
                out.push((c.clone(), Some(c), None));
            }
        }
        out
    }

    pub fn selected_database(&self, conn_id: &str) -> Option<(Option<String>, Option<String>)> {
        let label = self.conn_database.get(conn_id)?;
        self.database_options(conn_id).into_iter()
            .find(|(name, _, _)| name == label)
            .map(|(_, catalog, schema)| (catalog, schema))
    }

    pub fn select_database(&mut self, conn_id: &str, label: &str) {
        if label.is_empty() { return; }
        let Some((_, catalog, schema)) = self.database_options(conn_id).into_iter()
            .find(|(name, _, _)| name == label) else { return };
        let previous = self.conn_database.get(conn_id).cloned();
        self.conn_database.insert(conn_id.to_string(), label.to_string());
        self.send(
            "use_database",
            json!({ "session": conn_id, "catalog": catalog, "schema": schema }),
            PendingAction::UseDatabase(conn_id.to_string(), label.to_string(), previous),
        );
        self.status = format!("正在切换数据库 {label}…");
    }

    pub fn table_names(&self, conn_id: Option<&str>) -> Vec<(String, Option<String>)> {
        fn walk(node: &DbNode, conn: Option<&str>, out: &mut Vec<(String, Option<String>)>) {
            if matches!(node.kind, NodeKind::Table | NodeKind::View)
                && conn.map_or(true, |c| node.conn_id == c)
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
                        || g.new_rows.iter().any(|r| r.iter().any(|v| v.is_some()))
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

    /// Applies the reload parameters, drops pending grid edits, then queries the page.
    pub fn apply_data_reload(&mut self, req: DataReloadRequest) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == req.tab_id) {
            if let TabKind::DataGrid(g) = &mut tab.kind {
                g.where_clause = req.where_clause;
                g.order_by = req.order_by;
                g.limit = req.limit;
                g.offset = req.offset;
                g.drafts.clear();
                g.new_rows.clear();
                g.insert_drafts.clear();
                g.deleted_rows.clear();
                g.edit_cell = None;
                g.selected_row = None;
                g.status = "查询中…".into();
            }
        }
        self.send_open_table(req.tab_id);
    }

    pub fn send_structure_requests(&mut self, tab_id: usize) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else { return };
        let TabKind::Structure(s) = &tab.kind else { return };
        let base = json!({
            "session": s.conn_id, "catalog": s.catalog, "schema": s.schema, "table": s.table
        });
        let mut p = base.clone();
        p["name"] = json!(s.table);
        p["type"] = json!("TABLE");
        self.send("columns", base.clone(), PendingAction::StructureColumns(tab_id));
        self.send("indexes", base.clone(), PendingAction::StructureIndexes(tab_id));
        self.send("foreignKeys", base.clone(), PendingAction::StructureFks(tab_id));
        self.send("ddl", p, PendingAction::StructureDdl(tab_id));
    }

    pub fn connect_profile(&mut self, profile: &ConnectionProfile) {
        let session = profile.id.clone();
        self.start_connection(profile, &session, false);
    }

    /// Entry point for both "连接" and "测试连接": waits for the SSH tunnel when needed.
    pub fn start_connection(&mut self, profile: &ConnectionProfile, session: &str, test: bool) {
        let url = if profile.ssh_host.trim().is_empty() {
            profile.url.clone()
        } else if let Some(url) = self.ssh.current_url(&profile.id, &profile.url) {
            url
        } else {
            match self.ssh.begin(
                profile,
                &self.config.settings.ssh_known_hosts,
                session.to_string(),
                test,
            ) {
                Ok(host_key) => {
                    self.status = format!("正在建立 SSH 隧道 {host_key}…（界面可继续操作）");
                }
                Err(e) => {
                    self.status = e.clone();
                    self.toast = Some((e, true));
                }
            }
            return;
        };
        self.send_connect_request(profile, session, test, url);
    }

    fn send_connect_request(
        &mut self,
        profile: &ConnectionProfile,
        session: &str,
        test: bool,
        url: String,
    ) {
        let mut props = serde_json::Map::new();
        for (k, v) in &profile.properties {
            if !k.trim().is_empty() {
                props.insert(k.clone(), Value::String(v.clone()));
            }
        }
        let db_type = if profile.db_type.trim().is_empty() {
            config::LEGACY_DRIVER_GROUP.to_string()
        } else {
            profile.db_type.clone()
        };
        let driver = self.effective_driver(&profile.db_type, &profile.driver);
        let params = json!({
            "session": session,
            "dbType": db_type,
            "url": url,
            "driver": driver,
            "user": profile.user,
            "password": profile.password,
            "properties": Value::Object(props),
            "readOnly": profile.read_only,
            "loginTimeout": self.config.settings.query_timeout,
            "timeout": self.config.settings.query_timeout,
        });
        let action = if test {
            PendingAction::TestConnect
        } else {
            PendingAction::Connect(profile.id.clone())
        };
        self.send("connect", params, action);
    }

    pub fn disconnect_profile(&mut self, conn_id: &str) {
        self.send("disconnect", json!({ "session": conn_id }), PendingAction::Disconnect(conn_id.to_string()));
    }

    /// Expand a tree node, lazily loading its children from JDBC metadata.
    pub fn ensure_node_loaded(&mut self, node_id: &str) {
        let Some(node) = self.find_node_mut(node_id) else { return };
        if node.children_loaded {
            return;
        }
        let id = node.id.clone();
        let conn_id = node.conn_id.clone();
        let catalog = node.catalog.clone();
        let schema = node.schema.clone();
        let kind = node.kind;
        let loading = self.loading_node(&id, catalog.clone(), schema.clone(), conn_id.clone());
        match kind {
            NodeKind::Connection => {
                self.send("catalogs", json!({ "session": conn_id }), PendingAction::Catalogs(conn_id));
            }
            NodeKind::Catalog => {
                if let Some(cat) = catalog.clone() {
                    self.send("schemas", json!({ "session": conn_id.clone(), "catalog": cat.clone() }),
                        PendingAction::Schemas(conn_id, cat));
                }
            }
            NodeKind::Schema | NodeKind::Routine => {
                self.send(
                    "objects",
                    json!({ "session": conn_id, "catalog": catalog, "schema": schema,
                            "types": OBJECT_TYPES }),
                    PendingAction::Objects(conn_id, id.clone(), String::new()),
                );
            }
            _ => {}
        }
        if let Some(n) = self.find_node_mut(&id) {
            n.children_loaded = true;
            if n.children.is_empty() {
                n.children.push(loading);
            }
        }
    }

    pub fn send_sql(&mut self, tab_id: usize, sql: String, allow_write: bool, explain: bool) -> bool {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else { return false };
        let TabKind::SqlEditor(editor) = &tab.kind else { return false };
        let Some(conn_id) = editor.conn_id.clone() else {
            self.toast = Some(("请先选择一个连接（工具栏下拉框）".into(), true));
            return false;
        };
        if !self.connected.contains(&conn_id) {
            self.toast = Some(("当前连接尚未建立，请先在左侧连接".into(), true));
            return false;
        }
        let profile = self.config.connections.iter().find(|c| c.id == conn_id);
        let profile_readonly = profile.map(|c| c.read_only).unwrap_or(false);
        let profile_production = profile.map(|c| c.production).unwrap_or(false);

        if profile_readonly && !explain && !util::sql_is_readonly(&sql) {
            self.toast = Some(("只读连接禁止执行写入语句".into(), true));
            return false;
        }
        if !allow_write && !explain && !util::sql_is_readonly(&sql) {
            self.confirm_sql = Some(PendingSql { tab_id, conn_id, sql, explain, mutation: None });
            return false;
        }
        if self.config.settings.confirm_production
            && profile_production
            && !explain
            && util::sql_is_dangerous(&sql)
            && !allow_write
        {
            self.confirm_sql = Some(PendingSql { tab_id, conn_id, sql, explain, mutation: None });
            return false;
        }
        self.dispatch_sql(tab_id, conn_id, sql, explain);
        true
    }

    pub fn dispatch_sql(&mut self, tab_id: usize, conn_id: String, sql: String, explain: bool) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            if let TabKind::SqlEditor(editor) = &mut tab.kind {
                editor.last_sql = sql.clone();
                editor.status = "执行中…".into();
            }
        }
        let timeout = self.config.settings.query_timeout;
        let max_rows = self.config.settings.page_size as i64;
        let (catalog, schema) = self.selected_database(&conn_id)
            .unwrap_or((None, None));
        if explain {
            self.send("explain", json!({ "session": conn_id, "sql": sql, "timeout": timeout,
                "catalog": catalog, "schema": schema }),
                PendingAction::Explain(tab_id));
        } else if util::sql_is_readonly(&sql) {
            self.send("query", json!({ "session": conn_id, "sql": sql, "maxRows": max_rows,
                "timeout": timeout, "fetchSize": 200,
                "catalog": catalog, "schema": schema }), PendingAction::Query(tab_id));
        } else {
            self.send("execute", json!({ "session": conn_id, "sql": sql, "maxRows": max_rows,
                "timeout": timeout, "catalog": catalog, "schema": schema }),
                PendingAction::Execute(tab_id));
        }
    }

    /// Interrupts the statement running on `conn_id` (Java bridge `Statement.cancel`).
    pub fn cancel_query(&mut self, conn_id: &str) {
        let Some(bridge) = self.bridge.as_ref() else {
            self.toast = Some(("Java JDBC 桥接未启动".into(), true));
            return;
        };
        match bridge.cancel(conn_id) {
            Ok(id) => {
                self.pending.insert(id, PendingAction::Cancel(conn_id.to_string()));
                self.status = "已请求取消当前语句…".into();
            }
            Err(e) => {
                self.status = e.clone();
                self.toast = Some((e, true));
            }
        }
    }

    /// Applies finished tunnel attempts; called once per frame before rendering.
    pub fn drain_ssh(&mut self) {
        for event in self.ssh.drain() {
            match event {
                crate::ssh_controller::Event::Ready {
                    conn_id,
                    session,
                    test,
                } => {
                    self.status = "SSH 隧道已就绪，正在连接数据库…".into();
                    if let Some(profile) = self.profile_by_id(&conn_id) {
                        self.start_connection(&profile, &session, test);
                    }
                }
                crate::ssh_controller::Event::NeedsTrust(prompt) => {
                    self.status = format!("SSH 主机 {} 的密钥需要确认", prompt.host_key);
                }
                crate::ssh_controller::Event::Failed { message } => {
                    self.status = message.clone();
                    self.toast = Some((message, true));
                }
            }
        }
    }

    fn profile_by_id(&self, conn_id: &str) -> Option<ConnectionProfile> {
        self.config
            .connections
            .iter()
            .find(|c| c.id == conn_id)
            .cloned()
    }

    pub fn connect_profile_by_id(&mut self, conn_id: &str) {
        if let Some(profile) = self.profile_by_id(conn_id) {
            self.connect_profile(&profile);
        }
    }

    pub fn ssh_trust_prompt(&self) -> Option<&SshTrustPrompt> {
        self.ssh.trust_prompt()
    }

    /// Accepts the pending host key, stores the fingerprint and retries the connection.
    pub fn trust_ssh_host(&mut self) {
        let Some(prompt) = self.ssh.take_trust() else { return };
        self.config
            .settings
            .ssh_known_hosts
            .insert(prompt.host_key.clone(), prompt.fingerprint.clone());
        self.persist();
        self.toast = Some((
            format!("已信任 SSH 主机 {} 的密钥指纹", prompt.host_key),
            false,
        ));
        if let Some(profile) = self.profile_by_id(&prompt.conn_id) {
            self.start_connection(&profile, &prompt.session, prompt.test);
        }
    }

    pub fn cancel_ssh_trust(&mut self) {
        if let Some(prompt) = self.ssh.cancel_trust() {
            self.status = format!("已取消连接：未信任 SSH 主机 {}", prompt.host_key);
        }
    }

    pub fn stop_ssh_tunnel(&mut self, key: &str) {
        self.ssh.stop(key);
    }

    pub fn set_auto_commit(&mut self, conn_id: &str, auto: bool) {
        self.send(
            "set_auto_commit",
            json!({ "session": conn_id, "autoCommit": auto }),
            PendingAction::SetAutoCommit(conn_id.to_string()),
        );
    }

    pub fn commit_tx(&mut self, conn_id: &str) {
        self.send(
            "commit",
            json!({ "session": conn_id }),
            PendingAction::Commit(conn_id.to_string()),
        );
    }

    pub fn rollback_tx(&mut self, conn_id: &str) {
        self.send(
            "rollback",
            json!({ "session": conn_id }),
            PendingAction::Rollback(conn_id.to_string()),
        );
    }

    pub fn is_auto_commit(&self, conn_id: &str) -> bool {
        self.conn_tx.get(conn_id).copied().unwrap_or(true)
    }

    pub fn active_conn_id(&self) -> Option<String> {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            if let TabKind::SqlEditor(e) = &tab.kind {
                return e.conn_id.clone();
            }
        }
        self.config.connections.first().map(|c| c.id.clone())
    }

    pub fn save_connection(&mut self, mut profile: ConnectionProfile) {
        profile.group = crate::config::split_group_path(&profile.group.join("/"));
        if !self.config.settings.save_passwords {
            profile.password.clear();
            profile.ssh_password.clear();
        }
        if let Some(existing) = self.config.connections.iter_mut().find(|c| c.id == profile.id) {
            *existing = profile;
        } else {
            self.config.connections.push(profile);
        }
        self.rebuild_tree();
        self.persist();
    }

    pub fn delete_connection(&mut self, id: &str) {
        self.disconnect_profile(id);
        self.config.connections.retain(|c| c.id != id);
        self.expanded.remove(&format!("conn:{id}"));
        self.rebuild_tree();
        self.persist();
        self.status = "已删除连接".into();
    }

    pub fn new_connection_profile(&self, group: Vec<String>) -> ConnectionProfile {
        ConnectionProfile {
            id: format!("conn-{}", crate::ui::chrono_stamp()),
            name: String::new(),
            group,
            db_type: String::new(),
            driver: String::new(),
            url: String::new(),
            user: String::new(),
            password: String::new(),
            read_only: false,
            production: false,
            properties: Vec::new(),
            ..ConnectionProfile::default()
        }
    }

    pub fn begin_new_connection(&mut self, group: Vec<String>) {
        let profile = self.new_connection_profile(group);
        self.begin_connection_dialog(profile, true);
    }

    pub fn begin_connection_dialog(&mut self, mut profile: ConnectionProfile, is_new: bool) {
        let mut preset_idx = crate::ui::connections::PRESETS
            .iter()
            .position(|(_, driver, _)| !driver.is_empty() && *driver == profile.driver)
            .unwrap_or(crate::ui::connections::PRESETS.len() - 1);
        let (host, port, database): (String, String, String);
        if is_new && profile.driver.is_empty() && profile.url.is_empty() {
            // Mainstream default: start with MySQL 8+ and host/port fields ready to fill.
            preset_idx = 0;
            let (label, driver, template) = crate::ui::connections::PRESETS[preset_idx];
            profile.db_type = label.to_string();
            profile.driver = driver.to_string();
            host = "127.0.0.1".into();
            port = crate::ui::connections::default_port(preset_idx).into();
            database = String::new();
            profile.url = template
                .replace("{host}", &host)
                .replace("{port}", &port)
                .replace("{database}", "");
        } else {
            let template = crate::ui::connections::PRESETS[preset_idx].2;
            (host, port, database) = crate::ui::connections::parse_url_fields(template, &profile.url);
        }
        self.connection_form = ConnectionForm {
            preset_idx,
            tab: 0,
            host,
            port,
            database,
            group_text: crate::config::join_group_path(&profile.group),
            props_text: profile
                .properties
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("\n"),
        };
        if profile.db_type.trim().is_empty() {
            profile.db_type = crate::ui::connections::preset_label_for_driver(&profile.driver)
                .unwrap_or("")
                .to_string();
        }
        self.connection_dialog = Some(profile);
        self.connection_is_new = is_new;
    }

    /// Rebuild the group/connection skeleton of the sidebar tree while keeping
    /// already-loaded database objects (catalogs, schemas, tables) intact.
    pub fn rebuild_tree(&mut self) {
        fn collect_connections(node: DbNode, map: &mut HashMap<String, DbNode>) {
            if node.kind == NodeKind::Connection {
                map.insert(node.conn_id.clone(), node);
            } else {
                for child in node.children {
                    collect_connections(child, map);
                }
            }
        }
        fn ensure_group(children: &mut Vec<DbNode>, path: &[String], prefix: &str) {
            if path.is_empty() {
                return;
            }
            let label = &path[0];
            let id = if prefix.is_empty() {
                format!("group:{}", label)
            } else {
                format!("{prefix}/{label}")
            };
            let pos = match children
                .iter()
                .position(|c| c.kind == NodeKind::Group && c.label == *label)
            {
                Some(pos) => pos,
                None => {
                    children.push(DbNode::group(&id, label));
                    children.len() - 1
                }
            };
            ensure_group(&mut children[pos].children, &path[1..], &id);
        }
        fn insert(
            children: &mut Vec<DbNode>,
            path: &[String],
            node: DbNode,
            prefix: &str,
        ) {
            if path.is_empty() {
                children.push(node);
                return;
            }
            ensure_group(children, path, prefix);
            let label = &path[0];
            let id = if prefix.is_empty() {
                format!("group:{}", label)
            } else {
                format!("{prefix}/{label}")
            };
            let pos = children
                .iter()
                .position(|c| c.kind == NodeKind::Group && c.label == *label)
                .unwrap();
            insert(&mut children[pos].children, &path[1..], node, &id);
        }

        let mut existing = HashMap::new();
        for node in self.nodes.drain(..) {
            collect_connections(node, &mut existing);
        }
        let mut roots: Vec<DbNode> = Vec::new();
        for path in &self.config.groups {
            ensure_group(&mut roots, path, "");
        }
        for conn in &self.config.connections {
            let node = existing
                .remove(&conn.id)
                .unwrap_or_else(|| DbNode::connection(&conn.id, &conn.name));
            insert(&mut roots, &conn.group, node, "");
        }
        self.nodes = roots;
    }

    /// All known group paths (explicitly created groups plus connection groups).
    pub fn group_options(&self) -> Vec<(Vec<String>, String)> {
        let mut paths: Vec<Vec<String>> = self.config.groups.clone();
        for conn in &self.config.connections {
            if !conn.group.is_empty() && !paths.contains(&conn.group) {
                paths.push(conn.group.clone());
            }
        }
        paths.sort();
        paths
            .into_iter()
            .map(|p| {
                let label = crate::config::join_group_path(&p);
                (p, label)
            })
            .collect()
    }

    pub fn create_group(&mut self, path: Vec<String>) {
        if path.is_empty() {
            return;
        }
        if !self.config.groups.contains(&path) {
            self.config.groups.push(path);
            self.rebuild_tree();
            self.persist();
        }
    }

    pub fn rename_group(&mut self, from: Vec<String>, to: Vec<String>) {
        if from.is_empty() || from == to {
            return;
        }
        for group in &mut self.config.groups {
            if group.starts_with(&from) {
                let mut rest: Vec<String> = group[from.len()..].to_vec();
                rest.splice(0..0, to.iter().cloned());
                *group = rest;
            }
        }
        self.config.groups.sort();
        self.config.groups.dedup();
        for conn in &mut self.config.connections {
            if conn.group.starts_with(&from) {
                let mut rest: Vec<String> = conn.group[from.len()..].to_vec();
                rest.splice(0..0, to.iter().cloned());
                conn.group = rest;
            }
        }
        self.rebuild_tree();
        self.persist();
    }

    /// Delete a group and its subgroups, moving their connections up to the parent group.
    pub fn delete_group(&mut self, path: Vec<String>) {
        if path.is_empty() {
            return;
        }
        self.config.groups.retain(|g| !g.starts_with(&path));
        for conn in &mut self.config.connections {
            if conn.group.starts_with(&path) {
                conn.group = conn.group[path.len()..].to_vec();
            }
        }
        self.rebuild_tree();
        self.persist();
        self.status = "已删除分组（连接已移至上级）".into();
    }

    /* ----------------------- 连接配置导入 / 导出 ----------------------- */

    pub fn begin_connection_export(&mut self) {
        let selected = self
            .config
            .connections
            .iter()
            .map(|c| c.id.clone())
            .collect();
        self.conn_io.dialog = Some(ConnectionIo {
            mode: ConnIoMode::Export,
            selected,
            bundle: None,
            error: None,
        });
    }

    pub fn begin_connection_import(&mut self) {
        self.conn_io.pending_open = true;
    }

    pub fn load_connection_import(&mut self, path: &std::path::Path) {
        match config::load_connection_bundle(path) {
            Ok(bundle) => {
                if bundle.connections.is_empty() {
                    self.toast = Some(("该文件不包含任何连接".into(), true));
                    return;
                }
                let selected = bundle.connections.iter().map(|c| c.id.clone()).collect();
                let count = bundle.connections.len();
                self.conn_io.dialog = Some(ConnectionIo {
                    mode: ConnIoMode::Import,
                    selected,
                    bundle: Some(bundle),
                    error: None,
                });
                self.status = format!("已读取 {count} 个连接，请选择要导入的项");
            }
            Err(e) => {
                self.status = e.clone();
                self.toast = Some((e, true));
            }
        }
    }

    pub fn export_connection_file(&mut self, path: &std::path::Path) {
        let Some(io) = self.conn_io.dialog.clone() else { return };
        if io.mode != ConnIoMode::Export {
            return;
        }
        let conns: Vec<ConnectionProfile> = self
            .config
            .connections
            .iter()
            .filter(|c| io.selected.contains(&c.id))
            .cloned()
            .collect();
        if conns.is_empty() {
            self.toast = Some(("请至少选择一个连接".into(), true));
            return;
        }
        match config::export_connections(path, &conns, &self.config.groups) {
            Ok(count) => {
                let msg = format!("已导出 {count} 个连接配置到 {}", path.display());
                self.status = msg.clone();
                self.toast = Some((msg, false));
                self.conn_io.dialog = None;
            }
            Err(e) => {
                let msg = format!("导出失败: {e}");
                self.status = msg.clone();
                self.toast = Some((msg, true));
            }
        }
    }

    /// Merge the selected connections: same id replaces the existing profile, new ids are added.
    pub fn apply_connection_import(&mut self) {
        let Some(io) = self.conn_io.dialog.clone() else { return };
        if io.mode != ConnIoMode::Import {
            return;
        }
        let Some(bundle) = io.bundle else { return };
        let mut added = 0;
        let mut updated = 0;
        for conn in bundle.connections {
            if !io.selected.contains(&conn.id) {
                continue;
            }
            if self.connected.contains(&conn.id) {
                self.disconnect_profile(&conn.id);
            }
            if let Some(existing) = self.config.connections.iter_mut().find(|c| c.id == conn.id) {
                *existing = conn;
                updated += 1;
            } else {
                self.config.connections.push(conn);
                added += 1;
            }
        }
        for group in bundle.groups {
            let mut prefix = Vec::new();
            for part in group {
                prefix.push(part);
                if !self.config.groups.contains(&prefix) {
                    self.config.groups.push(prefix.clone());
                }
            }
        }
        self.config.groups.sort();
        self.config.groups.dedup();
        self.rebuild_tree();
        self.persist();
        self.conn_io.dialog = None;
        let msg = format!("导入完成：新增 {added} 个，覆盖 {updated} 个连接");
        self.status = msg.clone();
        self.toast = Some((msg, false));
    }

    /* --------------------------- 导出 SQL 脚本 --------------------------- */

    pub fn begin_export_sql(&mut self, node: &DbNode) {
        let tables = collect_table_nodes(node);
        // A schema/catalog whose children were never expanded has no table list yet;
        // load it in the background and fill the dialog when `objects` returns.
        let loading = tables.is_empty()
            && matches!(node.kind, NodeKind::Catalog | NodeKind::Schema)
            && !node.children_loaded;
        let selected = tables.iter().map(|(name, _)| name.clone()).collect();
        self.transfer.export = Some(ExportSqlDialog {
            conn_id: node.conn_id.clone(),
            catalog: node.catalog.clone(),
            schema: node.schema.clone(),
            parent_id: node.id.clone(),
            tables,
            selected,
            include_schema: true,
            include_data: true,
            format: ExportFormat::Sql,
            gzip: false,
            insert_batch: 100,
            loading,
        });
        if loading {
            self.ensure_node_loaded(&node.id);
        }
    }

    pub fn send_export_sql(&mut self, file: String) {
        let Some(dialog) = self.transfer.export.clone() else { return };
        if !dialog.include_schema && !dialog.include_data {
            self.toast = Some(("请至少选择“表结构”或“数据”".into(), true));
            return;
        }
        let mut tables = Vec::new();
        let mut types = Vec::new();
        for (name, object_type) in &dialog.tables {
            if dialog.selected.contains(name) {
                tables.push(name.clone());
                types.push(object_type.clone());
            }
        }
        if tables.is_empty() {
            self.toast = Some(("请至少选择一张表".into(), true));
            return;
        }
        let count = tables.len();
        let cmd = match dialog.format {
            ExportFormat::Sql => "export_sql",
            ExportFormat::Csv => "export_csv",
        };
        self.transfer.export = None;
        self.send(
            cmd,
            json!({
                "session": dialog.conn_id,
                "catalog": dialog.catalog,
                "schema": dialog.schema,
                "tables": tables,
                "types": types,
                "includeSchema": dialog.include_schema,
                "includeData": dialog.include_data,
                "gzip": dialog.gzip,
                "batchSize": dialog.insert_batch,
                "file": file,
                "timeout": self.config.settings.query_timeout,
            }),
            PendingAction::ExportSql(dialog.conn_id.clone()),
        );
        self.status = format!("正在导出 {count} 个对象…（可点状态栏「停止」中断）");
    }

    pub fn begin_execute_file(&mut self) {
        let Some(conn_id) = self.active_conn_id() else {
            self.toast = Some(("请先选择一个连接".into(), true));
            return;
        };
        if !self.connected.contains(&conn_id) {
            self.toast = Some(("当前连接尚未建立，请先连接".into(), true));
            return;
        }
        self.execute_file_pending = true;
    }

    pub fn send_execute_file(&mut self, file: std::path::PathBuf) {
        let Some(conn_id) = self.active_conn_id() else { return };
        if let Some(profile) = self.config.connections.iter().find(|c| c.id == conn_id) {
            if profile.read_only {
                self.toast = Some(("只读连接禁止执行写入脚本".into(), true));
                return;
            }
        }
        self.confirm_sql_file = Some((conn_id, file.to_string_lossy().into_owned()));
    }

    pub fn dispatch_execute_file(&mut self, conn_id: String, file: String) {
        self.send(
            "execute_file",
            json!({
                "session": conn_id,
                "file": file,
                "timeout": self.config.settings.query_timeout,
                "stopOnError": true,
            }),
            PendingAction::ExecuteFile(conn_id),
        );
        self.status = "正在执行 SQL 文件…（可点状态栏「停止」中断）".into();
    }

    pub fn begin_import(&mut self, node: Option<&DbNode>) {
        let conn_id = node.map(|n| n.conn_id.clone()).or_else(|| self.active_conn_id());
        let Some(conn_id) = conn_id else {
            self.toast = Some(("请先选择一个连接".into(), true));
            return;
        };
        if !self.connected.contains(&conn_id) {
            self.toast = Some(("当前连接尚未建立，请先连接".into(), true));
            return;
        }
        let (catalog, schema, table) = match node {
            Some(n) => (n.catalog.clone(), n.schema.clone(), n.name.clone()),
            None => (None, None, String::new()),
        };
        self.transfer.import = Some(ImportDialog {
            conn_id: conn_id.clone(),
            catalog: catalog.clone(),
            schema: schema.clone(),
            table: table.clone(),
            target_columns: Vec::new(),
            source: None,
            has_header: true,
            sheet: String::new(),
            empty_as_null: true,
            mapping: Vec::new(),
            batch_size: 500,
            stop_on_error: true,
            stage: ImportStage::Configure,
            sent_rows: 0,
            inserted: 0,
            failed: 0,
            errors: Vec::new(),
            cancel_requested: false,
            message: String::new(),
        });
        if !table.is_empty() {
            self.send(
                "columns",
                json!({ "session": conn_id, "catalog": catalog, "schema": schema, "table": table }),
                PendingAction::ImportColumns,
            );
        }
    }

    pub fn load_import_file(&mut self, path: &std::path::Path) {
        let (has_header, sheet) = self.transfer.import.as_ref()
            .map(|d| (d.has_header, d.sheet.clone()))
            .unwrap_or((true, String::new()));
        match ImportSource::load(path, has_header, if sheet.is_empty() { None } else { Some(&sheet) }) {
            Ok(source) => {
                if let Some(dlg) = self.transfer.import.as_mut() {
                    dlg.sheet = source.sheet.clone();
                    dlg.mapping = vec![usize::MAX; source.headers.len()];
                    dlg.source = Some(source);
                    auto_map_import(dlg);
                    dlg.message = String::new();
                    dlg.errors.clear();
                }
            }
            Err(e) => self.toast = Some((e, true)),
        }
    }

    pub fn reload_import_file(&mut self) {
        let Some(path) = self.transfer.import.as_ref()
            .and_then(|d| d.source.as_ref())
            .map(|s| s.path.clone())
        else { return };
        self.load_import_file(std::path::Path::new(&path));
    }

    pub fn start_import(&mut self) {
        let Some(dlg) = self.transfer.import.as_ref() else { return };
        if dlg.table.trim().is_empty() {
            self.toast = Some(("请填写目标表名".into(), true));
            return;
        }
        if dlg.source.is_none() {
            self.toast = Some(("请先选择 CSV 或 Excel 文件".into(), true));
            return;
        }
        if !dlg.mapping.iter().any(|&m| m != usize::MAX) {
            self.toast = Some(("请至少映射一列".into(), true));
            return;
        }
        if let Some(dlg) = self.transfer.import.as_mut() {
            dlg.stage = ImportStage::Running;
            dlg.sent_rows = 0;
            dlg.inserted = 0;
            dlg.failed = 0;
            dlg.errors.clear();
            dlg.cancel_requested = false;
            dlg.message = "正在导入…".into();
        }
        self.send_import_batch();
    }

    /// Sends the next batch of mapped rows to the JDBC bridge.
    pub fn send_import_batch(&mut self) {
        let Some(dlg) = self.transfer.import.as_mut() else { return };
        if dlg.stage != ImportStage::Running {
            return;
        }
        if dlg.cancel_requested || dlg.source.as_ref().is_none_or(|s| s.is_done()) {
            dlg.stage = ImportStage::Done;
            dlg.message = if dlg.cancel_requested {
                "已停止导入（当前批次执行完后不再继续）".into()
            } else {
                format!("导入完成：成功 {} 行，失败 {} 行", dlg.inserted, dlg.failed)
            };
            self.status = dlg.message.clone();
            return;
        }
        let batch_size = dlg.batch_size.clamp(1, 5000);
        let raw = match dlg.source.as_mut().unwrap().next_batch(batch_size) {
            Ok(rows) => rows,
            Err(e) => {
                // A broken CSV row stops the run explicitly instead of looking like a
                // completed import.
                dlg.stage = ImportStage::Done;
                dlg.message = format!(
                    "导入中止（已成功 {} 行，失败 {} 行）：{e}",
                    dlg.inserted, dlg.failed
                );
                let msg = dlg.message.clone();
                self.status = msg.clone();
                self.toast = Some((msg, true));
                return;
            }
        };
        if raw.is_empty() {
            dlg.stage = ImportStage::Done;
            dlg.message = format!("导入完成：成功 {} 行，失败 {} 行", dlg.inserted, dlg.failed);
            self.status = dlg.message.clone();
            return;
        }
        let mapping = dlg.mapping.clone();
        let empty_as_null = dlg.empty_as_null;
        let headers = dlg.source.as_ref().map(|s| s.headers.clone()).unwrap_or_default();
        let columns: Vec<String> = mapping.iter().enumerate().filter_map(|(src, &dst)| {
            if dst == usize::MAX { return None; }
            dlg.target_columns.get(dst).map(|c| c.name.clone())
                .or_else(|| headers.get(src).cloned())
        }).collect();
        let rows: Vec<Vec<Option<String>>> = raw.iter().map(|r| {
            mapping.iter().enumerate().filter_map(|(src, &dst)| {
                if dst == usize::MAX { return None; }
                let value = r.get(src).and_then(|v| v.clone());
                Some(if empty_as_null { value.filter(|s| !s.is_empty()) } else { value })
            }).collect()
        }).collect();
        let params = json!({
            "session": dlg.conn_id,
            "catalog": dlg.catalog,
            "schema": dlg.schema,
            "table": dlg.table,
            "columns": columns,
            "rows": rows,
            "batchSize": batch_size,
            "stopOnError": dlg.stop_on_error,
        });
        dlg.sent_rows += rows.len();
        self.status = format!("正在导入 {}（已发送 {} 行）…", dlg.table, dlg.sent_rows);
        self.send("import_rows", params, PendingAction::ImportBatch);
    }

    pub fn handle_import_columns(&mut self, data: &Value) {
        let cols: Vec<ColumnInfo> = parse_list(data);
        if let Some(dlg) = self.transfer.import.as_mut() {
            dlg.target_columns = cols;
            auto_map_import(dlg);
        }
    }
}

/// Maps source columns to target columns by name first, then by position.
fn collect_table_nodes(node: &DbNode) -> Vec<(String, String)> {
    fn walk(node: &DbNode, out: &mut Vec<(String, String)>) {
        match node.kind {
            NodeKind::Table | NodeKind::View => {
                if !out.iter().any(|(name, _)| name == &node.name) {
                    out.push((node.name.clone(), node.object_type.clone()));
                }
            }
            _ => {
                for child in &node.children {
                    walk(child, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(node, &mut out);
    out
}

/// Finds a table/view node by connection and name, for completion metadata requests.
fn find_table_node<'a>(nodes: &'a [DbNode], conn_id: &str, table: &str) -> Option<&'a DbNode> {
    for node in nodes {
        if matches!(node.kind, NodeKind::Table | NodeKind::View)
            && node.conn_id == conn_id
            && node.name.eq_ignore_ascii_case(table)
        {
            return Some(node);
        }
        if let Some(found) = find_table_node(&node.children, conn_id, table) {
            return Some(found);
        }
    }
    None
}

impl App for Workbench {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.drain_responses();
        self.drain_ssh();

        let appearance = match self.config.settings.appearance.as_str() {
            "light" => Appearance::Light,
            "dark" => Appearance::Dark,
            _ => Appearance::System,
        };
        ui.set_appearance(appearance);

        if let Some((text, danger)) = self.toast.take() {
            let toast = ui.toast(text);
            if danger { drop(toast.danger()); } else { drop(toast.success()); }
        }

        let mut sidebar_width = self.sidebar_width;
        ui.column().fill().children(|ui| {
            ui::title_bar(self, ui);
            ui::toolbar(self, ui);

            ui.resizable(&mut sidebar_width)
                .min(180.0)
                .max(520.0)
                .first(|ui| ui::sidebar::render(self, ui))
                .second(|ui| ui::main_area(self, ui));

            ui::status_bar(self, ui);
        });
        self.sidebar_width = sidebar_width;

        ui::dialogs(self, ui);
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        // Startup is the only place the bridge is created; restarts are applied from the UI
        // click handlers so they never wait for the next wake event.
        if self.bridge.is_none() {
            self.start_bridge(app.waker());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) struct IsolatedConfig(pub(crate) std::path::PathBuf);
    impl IsolatedConfig {
        pub(crate) fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("rustdb-wb-test-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            #[cfg(unix)]
            unsafe { std::env::set_var("XDG_CONFIG_HOME", &dir); }
            #[cfg(windows)]
            unsafe { std::env::set_var("APPDATA", &dir); }
            Self(dir)
        }
    }
    impl Drop for IsolatedConfig {
        fn drop(&mut self) {
            #[cfg(unix)]
            unsafe { std::env::remove_var("XDG_CONFIG_HOME"); }
            #[cfg(windows)]
            unsafe { std::env::remove_var("APPDATA"); }
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn nested_groups_and_rename_preserve_connection_children() {
        let _isolated = IsolatedConfig::new();
        let mut wb = Workbench::new();
        wb.config.groups = vec![
            vec!["生产".into(), "华东".into()],
            vec!["测试".into()],
        ];
        wb.config.connections = vec![ConnectionProfile {
            id: "a".into(),
            name: "订单库".into(),
            group: vec!["生产".into(), "华东".into()],
            ..Default::default()
        }];
        wb.rebuild_tree();
        assert_eq!(wb.nodes.len(), 2);
        assert_eq!(wb.nodes[0].label, "生产");
        assert_eq!(wb.nodes[0].children[0].label, "华东");
        assert_eq!(wb.nodes[0].children[0].children[0].id, "conn:a");
        assert_eq!(wb.nodes[1].label, "测试");

        wb.find_node_mut("conn:a").unwrap().children.push(DbNode::group("child-x", "X"));
        wb.rename_group(vec!["生产".into()], vec!["线上".into()]);
        let online = wb.nodes.iter().find(|n| n.label == "线上").unwrap();
        assert_eq!(online.children[0].label, "华东");
        assert_eq!(wb.config.connections[0].group, vec!["线上", "华东"]);
        assert_eq!(wb.find_node_mut("conn:a").unwrap().children.len(), 1);

        wb.delete_group(vec!["线上".into()]);
        assert_eq!(wb.config.connections[0].group, vec!["华东"]);
        assert!(wb.nodes.iter().any(|n| n.label == "华东"));
    }

    #[test]
    fn import_connections_overwrites_same_id_and_adds_new() {
        let _isolated = IsolatedConfig::new();
        let mut wb = Workbench::new();
        wb.config.connections = vec![ConnectionProfile {
            id: "a".into(),
            name: "旧名称".into(),
            ..Default::default()
        }];
        let path = std::env::temp_dir().join(format!(
            "rustdb-wb-import-{}-{}.json",
            std::process::id(),
            crate::ui::chrono_stamp()
        ));
        let bundle = vec![
            ConnectionProfile { id: "a".into(), name: "新名称".into(), ..Default::default() },
            ConnectionProfile { id: "b".into(), name: "新增".into(), ..Default::default() },
        ];
        config::export_connections(&path, &bundle, &[vec!["测试".into()]]).unwrap();
        wb.load_connection_import(&path);
        wb.apply_connection_import();
        assert_eq!(wb.config.connections.len(), 2);
        assert_eq!(wb.config.connections[0].name, "新名称");
        assert!(wb.config.connections.iter().any(|c| c.id == "b"));
        assert!(wb.config.groups.contains(&vec!["测试".to_string()]));
        assert!(wb.nodes.iter().any(|n| n.label == "测试"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn export_sql_dialog_collects_schema_tables_and_views() {
        let _isolated = IsolatedConfig::new();
        let mut wb = Workbench::new();
        let mut schema = DbNode {
            id: "conn:c/cat:db/sch:public".into(),
            label: "public".into(),
            kind: NodeKind::Schema,
            conn_id: "c".into(),
            catalog: Some("db".into()),
            schema: Some("public".into()),
            name: "public".into(),
            object_type: String::new(),
            children_loaded: true,
            children: Vec::new(),
        };
        for (name, kind, object_type) in [("t1", NodeKind::Table, "TABLE"), ("v1", NodeKind::View, "VIEW")] {
            schema.children.push(DbNode {
                id: format!("{}/obj:{object_type}:{name}", schema.id),
                label: name.into(),
                kind,
                conn_id: "c".into(),
                catalog: Some("db".into()),
                schema: Some("public".into()),
                name: name.into(),
                object_type: object_type.into(),
                children_loaded: false,
                children: Vec::new(),
            });
        }
        wb.begin_export_sql(&schema);
        let dialog = wb.transfer.export.unwrap();
        assert_eq!(dialog.tables.len(), 2);
        assert!(dialog.selected.contains("t1"));
        assert!(dialog.selected.contains("v1"));
        assert!(dialog.include_schema && dialog.include_data);
    }

    #[test]
    fn migrates_legacy_driver_paths_and_infers_db_type() {
        let _isolated = IsolatedConfig::new();
        let mut cfg: config::AppConfig = serde_json::from_str(r#"{
            "settings": { "driver_paths": ["/opt/jdbc/opengauss-jdbc.jar"] },
            "connections": [
                {"id":"g","name":"高斯","driver":"org.opengauss.Driver","url":"jdbc:opengauss://127.0.0.1:5432/db"}
            ]
        }"#).unwrap();
        migrate_legacy_drivers(&mut cfg);
        assert_eq!(cfg.connections[0].db_type, "openGauss");
        assert!(cfg.settings.driver_paths.is_empty());
        assert_eq!(
            cfg.settings.driver_bindings["openGauss"],
            vec!["/opt/jdbc/opengauss-jdbc.jar"]
        );
    }

    #[test]
    fn import_column_mapping_matches_names_then_positions() {
        use crate::bridge::protocol::ColumnInfo;
        use crate::import::ImportSource;
        let _isolated = IsolatedConfig::new();
        let path = std::env::temp_dir().join(format!("rwb-map-{}.csv", std::process::id()));
        std::fs::write(&path, "NAME,EXTRA,ID\nAlice,x,1\n").unwrap();
        let source = ImportSource::load(&path, true, None).unwrap();
        let target_columns = vec![
            ColumnInfo { name: "ID".into(), ..ColumnInfo::default() },
            ColumnInfo { name: "NAME".into(), ..ColumnInfo::default() },
            ColumnInfo { name: "AGE".into(), ..ColumnInfo::default() },
        ];
        let mut dlg = ImportDialog {
            conn_id: "c".into(),
            catalog: None,
            schema: None,
            table: "T".into(),
            target_columns,
            source: Some(source),
            has_header: true,
            sheet: String::new(),
            empty_as_null: true,
            mapping: vec![usize::MAX; 3],
            batch_size: 500,
            stop_on_error: true,
            stage: ImportStage::Configure,
            sent_rows: 0,
            inserted: 0,
            failed: 0,
            errors: Vec::new(),
            cancel_requested: false,
            message: String::new(),
        };
        auto_map_import(&mut dlg);
        assert_eq!(dlg.mapping[0], 1); // NAME -> NAME
        assert_eq!(dlg.mapping[1], 2); // EXTRA -> AGE (positional)
        assert_eq!(dlg.mapping[2], 0); // ID -> ID
        let _ = std::fs::remove_file(&path);
    }
}
