use std::collections::{BTreeMap, BTreeSet};

use crate::bridge::protocol::{
    ColumnInfo, ErRelation, ErTable, ForeignKeyInfo, IndexInfo, QueryResult, TableStat,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Group,
    Connection,
    Catalog,
    Schema,
    Table,
    View,
    Routine,
    Placeholder,
}

#[derive(Debug, Clone)]
pub struct DbNode {
    pub id: String,
    pub label: String,
    pub kind: NodeKind,
    pub conn_id: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub name: String,
    pub object_type: String,
    pub children_loaded: bool,
    pub children: Vec<DbNode>,
}

impl DbNode {
    pub fn group(id: &str, label: &str) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            kind: NodeKind::Group,
            conn_id: String::new(),
            catalog: None,
            schema: None,
            name: label.to_string(),
            object_type: String::new(),
            children_loaded: true,
            children: Vec::new(),
        }
    }

    pub fn connection(id: &str, name: &str) -> Self {
        Self {
            id: format!("conn:{id}"),
            label: name.to_string(),
            kind: NodeKind::Connection,
            conn_id: id.to_string(),
            catalog: None,
            schema: None,
            name: name.to_string(),
            object_type: String::new(),
            children_loaded: false,
            children: Vec::new(),
        }
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut DbNode> {
        if self.id == id {
            return Some(self);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_mut(id) {
                return Some(found);
            }
        }
        None
    }
}

#[derive(Debug, Clone)]
pub struct SqlTab {
    pub conn_id: Option<String>,
    pub sql: String,
    pub result: Option<QueryResult>,
    pub status: String,
    pub last_sql: String,
    pub result_tab: usize,
    pub sort: Option<cpui::Sort>,
    pub split: f32,
    pub column_widths: Vec<f32>,
    pub selected_row: Option<usize>,
    /// SQL 补全面板是否打开。
    pub completion_open: bool,
    /// 补全面板中当前选中的条目。
    pub completion_selected: usize,
    /// 上一帧的候选数量，用于决定是否拦截 Enter/Tab。
    pub completion_count: usize,
    /// 按 Esc 关闭补全时所在单词的起点；同一单词内不再自动弹出。
    pub completion_suppress_start: usize,
    /// 结果区当前展示的是执行计划还是普通查询结果。
    pub is_explain: bool,
    /// 执行计划以图形树展示（false 时显示原始文本表格）。
    pub plan_graph: bool,
    pub plan_filter: String,
    pub plan_zoom: f32,
    pub snippets_open: bool,
    pub snippet_filter: String,
    pub lint_open: bool,
    pub issues: Vec<crate::lint::SqlIssue>,
    /// 固定的运行结果快照，用于多次运行对比。
    pub pinned_results: Vec<PinnedResult>,
    pub compare_open: bool,
}

/// 一次查询结果的固定快照（SQL + 结果集）。
#[derive(Debug, Clone)]
pub struct PinnedResult {
    pub label: String,
    pub sql: String,
    pub result: crate::bridge::protocol::QueryResult,
}

/// 两次运行结果的对比标签页。
#[derive(Debug, Clone)]
pub struct ResultCompareTab {
    pub left: PinnedResult,
    pub right: PinnedResult,
    pub sub_tab: usize,
}

impl Default for SqlTab {
    fn default() -> Self {
        Self {
            conn_id: None,
            sql: String::new(),
            result: None,
            status: crate::i18n::tr("s0162"),
            last_sql: String::new(),
            result_tab: 0,
            sort: None,
            split: 220.0,
            column_widths: Vec::new(),
            selected_row: None,
            completion_open: false,
            completion_selected: 0,
            completion_count: 0,
            completion_suppress_start: usize::MAX,
            is_explain: false,
            plan_graph: true,
            plan_filter: String::new(),
            plan_zoom: 1.0,
            snippets_open: false,
            snippet_filter: String::new(),
            lint_open: false,
            issues: Vec::new(),
            pinned_results: Vec::new(),
            compare_open: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CellView {
    pub conn_id: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub table: String,
    pub column: String,
    pub pk: serde_json::Map<String, serde_json::Value>,
    pub value: String,
    pub binary: bool,
    pub length: usize,
    pub hex_mode: bool,
    pub format_json: bool,
    pub column_type: String,
    pub column_remark: String,
    pub image_kind: Option<&'static str>,
    pub status: String,
    pub loading: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SnippetDialog {
    pub editing: Option<usize>,
    pub title: String,
    pub prefix: String,
    pub body: String,
}

#[derive(Debug, Clone)]
pub struct DataTab {
    pub conn_id: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub table: String,
    pub where_clause: String,
    pub order_by: String,
    pub limit: String,
    pub offset: usize,
    pub result: Option<QueryResult>,
    pub selected_row: Option<usize>,
    pub sort: Option<cpui::Sort>,
    pub status: String,
    pub pk_columns: Vec<String>,
    pub edit_column: usize,
    pub edit_value: String,
    pub split_height: f32,
    pub column_widths: Vec<f32>,
    pub filter_open: bool,
    pub editor_open: bool,
    pub editing: bool,
    pub edit_cell: Option<(usize, usize)>,
    pub cell_input: String,
    /// Unsaved cell edits, keyed by (row index in `block.rows`, column index).
    pub drafts: BTreeMap<(usize, usize), Option<String>>,
    /// New rows added in the grid, one value per result column (None = still empty).
    pub new_rows: Vec<Vec<Option<String>>>,
    /// Unsaved edits inside `new_rows`, keyed by (new row index, column index).
    pub insert_drafts: BTreeMap<(usize, usize), Option<String>>,
    /// Existing rows marked for deletion (indices into `block.rows`).
    pub deleted_rows: BTreeSet<usize>,
    /// 删除顺序栈（运行时状态）：支持逐行撤销删除，最新的在末尾。
    pub deleted_history: Vec<usize>,
    /// Column layout (order, hidden, frozen, transpose, auto-refresh).
    pub layout: crate::ui::data_grid::view::GridLayout,
    /// Local (client-side) search and per-column filters.
    pub filters: crate::ui::data_grid::view::LocalFilters,
    /// Multi-row selection (display indices into the loaded page).
    pub selected_rows: BTreeSet<usize>,
    pub view_options_open: bool,
    pub column_filter_open: bool,
    pub column_search: String,
    pub copy_format_idx: usize,
    /// Imported foreign keys used for FK navigation from cells.
    pub foreign_keys: Vec<ForeignKeyInfo>,
    pub fk_jump_open: bool,
    pub mass_update_open: bool,
    pub mass_update_column: usize,
    pub mass_update_value: String,
    /// Wall-clock instant of the last automatic refresh (runtime only).
    pub last_auto_refresh: Option<std::time::Instant>,
}

impl Default for DataTab {
    fn default() -> Self {
        Self {
            conn_id: String::new(),
            catalog: None,
            schema: None,
            table: String::new(),
            where_clause: String::new(),
            order_by: String::new(),
            limit: "500".into(),
            offset: 0,
            result: None,
            selected_row: None,
            sort: None,
            status: crate::i18n::tr("s0162"),
            pk_columns: Vec::new(),
            edit_column: 0,
            edit_value: String::new(),
            split_height: 200.0,
            column_widths: Vec::new(),
            filter_open: true,
            editor_open: false,
            editing: false,
            edit_cell: None,
            cell_input: String::new(),
            drafts: BTreeMap::new(),
            new_rows: Vec::new(),
            insert_drafts: BTreeMap::new(),
            deleted_rows: BTreeSet::new(),
            deleted_history: Vec::new(),
            layout: Default::default(),
            filters: Default::default(),
            selected_rows: BTreeSet::new(),
            view_options_open: false,
            column_filter_open: false,
            column_search: String::new(),
            copy_format_idx: 0,
            foreign_keys: Vec::new(),
            fk_jump_open: false,
            mass_update_open: false,
            mass_update_column: 0,
            mass_update_value: String::new(),
            last_auto_refresh: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnEditMode {
    Add,
    Modify,
}

/// Editable column definition used to generate `ALTER TABLE` statements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnEditor {
    pub mode: ColumnEditMode,
    pub name: String,
    pub type_name: String,
    pub type_idx: usize,
    pub nullable: bool,
    pub primary_key: bool,
    pub default_value: String,
    pub remark: String,
}

impl ColumnEditor {
    pub fn from_column(c: &ColumnInfo) -> Self {
        Self {
            mode: ColumnEditMode::Modify,
            name: c.name.clone(),
            type_name: crate::util::format_type(c),
            type_idx: 0,
            nullable: c.nullable,
            primary_key: c.primary_key,
            default_value: c.default_value.clone(),
            remark: c.remark.clone(),
        }
    }
}

/// 新建索引表单（生成可审查 DDL，不直接执行）。
#[derive(Debug, Clone, Default)]
pub struct IndexForm {
    pub name: String,
    pub columns: String,
    pub unique: bool,
}

/// 新建外键表单。
#[derive(Debug, Clone, Default)]
pub struct FkForm {
    pub name: String,
    pub fk_column: String,
    pub pk_table: String,
    pub pk_column: String,
}

/// 数据库级对象创建 / 删除 / 触发器控制对话框。
#[derive(Debug, Clone)]
pub struct ObjectDdlDialog {
    pub conn_id: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub kind_idx: usize,
    pub name: String,
    pub mode: usize, // 0 = 创建模板, 1 = 删除, 2 = 触发器启停/编译
    pub trigger_action_idx: usize,
}

#[derive(Debug, Clone)]
pub struct StructureTab {
    pub conn_id: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub table: String,
    pub sub_tab: usize,
    pub columns: Vec<ColumnInfo>,
    pub indexes: Vec<IndexInfo>,
    pub foreign_keys: Vec<ForeignKeyInfo>,
    pub ddl: String,
    pub status: String,
    pub selected_column: Option<usize>,
    pub column_widths: Vec<f32>,
    pub split: f32,
    pub change_sql: String,
    pub column_editor: Option<ColumnEditor>,
    pub design_mode: bool,
    pub design_columns: Vec<ColumnEditor>,
    pub design_original: Vec<ColumnEditor>,
    /// Enter design mode automatically once column metadata arrives.
    pub pending_design: bool,
    pub selected_index: Option<usize>,
    pub selected_fk: Option<usize>,
    pub index_form: Option<IndexForm>,
    pub fk_form: Option<FkForm>,
    pub options_open: bool,
    pub table_comment: String,
    pub charset: String,
    pub collation: String,
}

impl Default for StructureTab {
    fn default() -> Self {
        Self {
            conn_id: String::new(),
            catalog: None,
            schema: None,
            table: String::new(),
            sub_tab: 0,
            columns: Vec::new(),
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            ddl: String::new(),
            status: crate::i18n::tr("s0162"),
            selected_column: None,
            column_widths: Vec::new(),
            split: 160.0,
            change_sql: String::new(),
            column_editor: None,
            design_mode: false,
            design_columns: Vec::new(),
            design_original: Vec::new(),
            pending_design: false,
            selected_index: None,
            selected_fk: None,
            index_form: None,
            fk_form: None,
            options_open: false,
            table_comment: String::new(),
            charset: String::new(),
            collation: String::new(),
        }
    }
}

/// Read-only overview of all tables/views in a catalog or schema.
#[derive(Debug, Clone, Default)]
pub struct ObjectBrowserTab {
    pub conn_id: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub items: Vec<TableStat>,
    pub filter: String,
    pub sort: Option<cpui::Sort>,
    pub selected: Option<usize>,
    pub column_widths: Vec<f32>,
    pub status: String,
    pub loading: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ErDiagramTab {
    pub conn_id: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub tables: Vec<ErTable>,
    pub relations: Vec<ErRelation>,
    pub filter: String,
    pub positions: BTreeMap<String, (f32, f32)>,
    pub selected: Option<String>,
    pub zoom: f32,
    pub status: String,
    pub loading: bool,
    pub dragging: Option<String>,
    pub last_pointer: Option<(f32, f32)>,
}

#[derive(Debug, Clone, Default)]
pub struct SourceTab {
    pub conn_id: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub name: String,
    pub object_type: String,
    pub sql: String,
    pub note: String,
    pub status: String,
    pub loading: bool,
}

/// Context for a schema/data mutation (CREATE / ALTER / DROP / UPDATE), used to refresh the UI after success.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutationContext {
    pub conn_id: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub parent_id: String,
    pub structure_tab_id: Option<usize>,
    pub data_tab_id: Option<usize>,
    pub close_table: Option<String>,
    pub success_message: String,
}

#[derive(Debug, Clone)]
pub enum TabKind {
    SqlEditor(SqlTab),
    DataGrid(DataTab),
    Structure(StructureTab),
    ObjectBrowser(ObjectBrowserTab),
    ErDiagram(ErDiagramTab),
    Source(SourceTab),
    Settings,
    Connections,
    History,
    ResultCompare(ResultCompareTab),
    About,
}

#[derive(Debug, Clone)]
pub struct Tab {
    pub id: usize,
    pub title: String,
    pub kind: TabKind,
}

impl Tab {
    pub fn new(id: usize, title: impl Into<String>, kind: TabKind) -> Self {
        Self {
            id,
            title: title.into(),
            kind,
        }
    }
}

/// 「标签页管理」对话框：勾选要关闭的标签页后一次关掉。
#[derive(Debug, Clone, Default)]
pub struct TabManager {
    /// 已勾选待关闭的标签页 id。
    pub selected: BTreeSet<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingAction {
    BridgeInfo,
    Configure,
    Connect(String),
    TestConnect,
    Disconnect(String),
    Catalogs(String),
    Schemas(String, String),
    Objects(String, String, String),
    CompletionColumns(String),
    OpenTable(usize),
    DataColumns(usize),
    DataForeignKeys(usize),
    Query(usize),
    Execute(usize),
    Explain(usize),
    StructureColumns(usize),
    StructureIndexes(usize),
    StructureFks(usize),
    StructureDdl(usize),
    ObjectBrowser(usize),
    ErModel(usize),
    Source(usize),
    CellValue,
    UseDatabase(String, String, Option<String>),
    EditorSchemas(String),
    Ping(String),
    Cancel(String),
    SetAutoCommit(String),
    Commit(String),
    Rollback(String),
    /// Export a schema or table as a .sql / .csv file (structure and/or data).
    ExportSql(String),
    ExecuteFile(String),
    ImportColumns,
    ImportBatch,
    SchemaMutation(MutationContext),
}
