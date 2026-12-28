//! Workbench 的应用状态与生命周期。
//!
//! 原先 3000 行的 `app.rs` 按职责拆分：
//! - `connection`：建连 / 断开 / SSH 隧道 / 事务 / 连接配置增删
//! - `tree`：对象树与分组
//! - `tabs`：标签页与对话框的打开与定位
//! - `data`：数据页加载、刷新与重载确认
//! - `mutation`：结构变更与写入保护 SQL
//! - `sql`：SQL 执行、取消与补全元数据
//! - `settings`：设置页与驱动绑定
//! - `transfer_ops`：导入 / 导出
//! - `bridge_ops` / `responses`：桥接进程生命周期与响应分派

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use cpui::{App, AppControl, Appearance, Ui};

use crate::bridge::BridgeClient;
use crate::bridge::protocol::{BridgeInfo, ColumnInfo, DriverInfo};
use crate::config::{self, AppConfig, ConnectionProfile};
use crate::ui;
use crate::model::{ColumnEditor, DbNode, MutationContext, PendingAction, SqlTab, Tab, TabKind};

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
    /// Tabs waiting for confirmation because they contain unsaved data-grid edits.
    pub pending_close_tabs: Option<Vec<usize>>,
    /// Action whose shortcut is being recorded in the settings page.
    pub shortcut_capture: Option<crate::shortcuts::Action>,
    /// 「标签页管理」对话框：勾选后批量关闭标签页。
    pub tab_manager: Option<crate::model::TabManager>,
    /// 标签栏上一帧选中的标签页 id：选中项变化时把它滚进可视区域。
    pub last_active_tab_id: Option<usize>,
    /// 标签栏还要再试几帧把选中项滚进可视区域（矩形来自上一帧布局）。
    pub tab_scroll_retry: u8,
    /// Prevents a key press from firing twice across CPUI's rebuild passes of one frame.
    pub shortcut_frame_guard: Option<cpui::Shortcut>,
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

mod bridge_ops;
mod connection;
mod data;
mod mutation;
mod responses;
mod settings;
mod sql;
mod tabs;
mod transfer_ops;
mod tree;

#[cfg(test)]
pub(crate) mod tests;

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
            pending_close_tabs: None,
            shortcut_capture: None,
            tab_manager: None,
            last_active_tab_id: None,
            tab_scroll_retry: 0,
            shortcut_frame_guard: None,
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

    /// Whether a modal dialog currently owns the keyboard, so global shortcuts stay inert.
    pub fn has_modal_dialog(&self) -> bool {
        self.connection_dialog.is_some()
            || self.group_dialog.is_some()
            || self.confirm_sql.is_some()
            || self.delete_connection_id.is_some()
            || self.delete_group_path.is_some()
            || self.create_table_dialog.is_some()
            || self.delete_table.is_some()
            || self.snippet_dialog.is_some()
            || self.cell_view.is_some()
            || self.conn_io.dialog.is_some()
            || self.transfer.import.is_some()
            || self.transfer.export.is_some()
            || self.pending_data_reload.is_some()
            || self.pending_close_tabs.is_some()
            || self.confirm_sql_file.is_some()
            || self.tab_manager.is_some()
            || self.ssh_trust_prompt().is_some()
    }

    pub fn persist(&self) {
        let _ = config::save_config(&self.config);
    }

    pub fn save_history(&self) {
        let _ = config::save_history(&self.history);
    }
}

impl App for Workbench {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.drain_responses();
        self.fail_pending_requests();
        self.drain_ssh();

        // CPUI may rebuild a frame several times with the same key events: drop the
        // guard only when a new frame's input no longer carries that shortcut.
        if let Some(guard) = self.shortcut_frame_guard {
            if !ui.input().shortcuts.contains(&guard) {
                self.shortcut_frame_guard = None;
            }
        }
        if self.shortcut_frame_guard.is_none()
            && !crate::shortcuts::handle_capture(self, ui)
        {
            crate::shortcuts::dispatch(self, ui);
        }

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
