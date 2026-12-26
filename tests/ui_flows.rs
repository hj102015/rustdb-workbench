use std::collections::HashSet;
use std::path::PathBuf;

use cpui::accesskit::{Action, ActionData, ActionRequest, NodeId, Role, TreeId};
use cpui::{Context, Offscreen, Theme};
use rustdb_workbench::app::{DriverStatus, Workbench};
use rustdb_workbench::bridge::protocol::{
    ColumnInfo, ColumnMeta, DriverInfo, ErColumn, ErRelation, ErTable, QueryResult, ResultSetBlock,
    TableStat,
};
use rustdb_workbench::config::ConnectionProfile;
use rustdb_workbench::model::{
    ColumnEditor, ColumnEditMode, DataTab, DbNode, ErDiagramTab, NodeKind, SourceTab, SqlTab,
    StructureTab, Tab, TabKind,
};

// env vars are process-global, so isolate config dirs serially across tests.
static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Isolated {
    dir: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}
impl Isolated {
    fn new(tag: &'static str) -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("rustdb-ui-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &dir); }
        #[cfg(windows)]
        unsafe { std::env::set_var("APPDATA", &dir); }
        Self { dir, _guard: guard }
    }
}
impl Drop for Isolated {
    fn drop(&mut self) {
        #[cfg(unix)]
        unsafe { std::env::remove_var("XDG_CONFIG_HOME"); }
        #[cfg(windows)]
        unsafe { std::env::remove_var("APPDATA"); }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn render(ctx: &mut Context, target: &mut Offscreen, wb: &mut Workbench) {
    ctx.frame(target, wb);
    ctx.frame(target, wb);
}

fn click(ctx: &mut Context, target: &mut Offscreen, wb: &mut Workbench, id: NodeId) -> bool {
    let ok = ctx.accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: id,
        data: None,
    });
    render(ctx, target, wb);
    ok
}

fn pointer_click(ctx: &mut Context, target: &mut Offscreen, wb: &mut Workbench, x: f32, y: f32) {
    ctx.input.pointer = Some((x, y));
    ctx.input.pressed = true;
    ctx.frame(target, wb);
    ctx.input.pressed = false;
    ctx.input.released = true;
    ctx.frame(target, wb);
    ctx.input.released = false;
}

fn set_value(ctx: &mut Context, target: &mut Offscreen, wb: &mut Workbench, id: NodeId, value: &str) -> bool {
    let ok = ctx.accessibility_action(ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: id,
        data: Some(ActionData::Value(value.to_string().into())),
    });
    render(ctx, target, wb);
    ok
}

fn node_ids(ctx: &Context, label: &str, role: Option<Role>) -> Vec<NodeId> {
    ctx.accessibility()
        .nodes
        .into_iter()
        .filter(|(_, n)| {
            let text = n.label();
            text == Some(label) && role.map(|r| n.role() == r).unwrap_or(true)
        })
        .map(|(id, _)| id)
        .collect()
}

fn click_label(ctx: &mut Context, target: &mut Offscreen, wb: &mut Workbench, label: &str, role: Option<Role>) -> bool {
    let Some(id) = node_ids(ctx, label, role).into_iter().next() else {
        panic!("widget not found: {label:?} role={role:?}");
    };
    click(ctx, target, wb, id)
}

fn colors_in_main(target: &Offscreen) -> usize {
    let snap = target.snapshot();
    let width = snap.width as usize;
    let mut colors = HashSet::new();
    for y in (140..700).step_by(12) {
        for x in (340..1240).step_by(12) {
            if let Some(&p) = snap.pixels.get(y * width + x) {
                colors.insert(p);
            }
        }
    }
    colors.len()
}

#[test]
fn connection_export_dialog_lists_connections_and_clears_selection() {
    let _iso = Isolated::new("conn-io");
    let mut wb = Workbench::new();
    wb.config.connections = vec![
        ConnectionProfile { id: "a".into(), name: "订单库".into(), ..Default::default() },
        ConnectionProfile { id: "b".into(), name: "报表库".into(), ..Default::default() },
    ];
    wb.open_connections_tab();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "导出配置", Some(Role::Button)));
    let io = wb.conn_io.dialog.as_ref().expect("export dialog state");
    assert_eq!(io.selected.len(), 2);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "全不选", Some(Role::Button)));
    assert!(wb.conn_io.dialog.as_ref().unwrap().selected.is_empty());

    assert!(click_label(&mut ctx, &mut target, &mut wb, "全选", Some(Role::Button)));
    assert_eq!(wb.conn_io.dialog.as_ref().unwrap().selected.len(), 2);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "取消", Some(Role::Button)));
    assert!(wb.conn_io.dialog.is_none());
}

#[test]
fn settings_and_connections_tabs_switch_and_render() {
    let _iso = Isolated::new("tabs");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    wb.open_connections_tab();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());

    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(wb.tabs[wb.active_tab].title, "连接管理");
    assert!(colors_in_main(&target) > 4);

    // Switch by clicking the "设置" tab in the tab bar.
    let tab_ids = node_ids(&ctx, "设置", Some(Role::Tab));
    assert!(!tab_ids.is_empty(), "settings tab button not found");
    assert!(click(&mut ctx, &mut target, &mut wb, tab_ids[0]));
    assert_eq!(wb.tabs[wb.active_tab].title, "设置");
    assert!(colors_in_main(&target) > 4);

    let conn_ids = node_ids(&ctx, "连接管理", Some(Role::Tab));
    assert!(!conn_ids.is_empty(), "connections tab button not found");
    assert!(click(&mut ctx, &mut target, &mut wb, conn_ids[0]));
    assert_eq!(wb.tabs[wb.active_tab].title, "连接管理");
}

#[test]
fn about_tab_shows_version_and_github_url() {
    let _iso = Isolated::new("about");
    let mut wb = Workbench::new();
    wb.open_or_focus_tab(
        |k| matches!(k, TabKind::About),
        |id| Tab::new(id, "关于", TabKind::About),
    );
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(!node_ids(&ctx, env!("CARGO_PKG_REPOSITORY"), Some(Role::Button)).is_empty());
    assert!(colors_in_main(&target) > 4);
}

#[test]
fn object_browser_tab_renders_table_stats() {
    let _iso = Isolated::new("obj-browser");
    let mut wb = Workbench::new();
    let node = DbNode {
        id: "conn:c1/cat:demo".into(),
        label: "demo".into(),
        kind: NodeKind::Catalog,
        conn_id: "c1".into(),
        catalog: Some("demo".into()),
        schema: None,
        name: "demo".into(),
        object_type: String::new(),
        children_loaded: true,
        children: Vec::new(),
    };
    wb.open_object_browser(&node);
    if let Some(TabKind::ObjectBrowser(b)) = wb
        .tabs
        .iter_mut()
        .find(|t| matches!(&t.kind, TabKind::ObjectBrowser(_)))
        .map(|t| &mut t.kind)
    {
        b.items = vec![
            TableStat {
                name: "users".into(),
                object_type: "TABLE".into(),
                rows: Some(42),
                size: Some(2048),
                remark: "用户表".into(),
            },
            TableStat {
                name: "v_users".into(),
                object_type: "VIEW".into(),
                rows: None,
                size: None,
                remark: String::new(),
            },
        ];
        b.status = "2 个表 · 0 个视图 · 行数与大小为元数据估算".into();
        b.loading = false;
    }
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(wb.tabs[wb.active_tab].title, "浏览对象 · demo");
    assert!(colors_in_main(&target) > 4);
}

#[test]
fn connection_dialog_creates_profile_and_edit_keeps_form_fields() {
    let _iso = Isolated::new("conn");
    let mut wb = Workbench::new();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "新建连接", Some(Role::Button)));
    assert!(wb.connection_dialog.is_some());

    let inputs: Vec<NodeId> = ctx.accessibility().nodes.into_iter()
        .filter(|(_, n)| n.role() == Role::TextInput)
        .map(|(id, _)| id)
        .collect();
    assert!(!inputs.is_empty(), "connection name input not found");
    assert!(set_value(&mut ctx, &mut target, &mut wb, inputs[0], "本地 MySQL"));
    assert_eq!(wb.connection_dialog.as_ref().unwrap().name, "本地 MySQL");

    assert!(click_label(&mut ctx, &mut target, &mut wb, "创建", Some(Role::Button)));
    assert!(wb.connection_dialog.is_none());
    assert_eq!(wb.config.connections.len(), 1);
    assert_eq!(wb.config.connections[0].name, "本地 MySQL");
    assert_eq!(wb.config.connections[0].url, "jdbc:mysql://127.0.0.1:3306/?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai");

    // Reopening an existing connection must populate host/port/database from its URL.
    let profile = wb.config.connections[0].clone();
    wb.begin_connection_dialog(profile, false);
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(wb.connection_form.host, "127.0.0.1");
    assert_eq!(wb.connection_form.port, "3306");
}

#[test]
fn designer_shows_real_type_and_dropdown_selection_updates_column() {
    let _iso = Isolated::new("designer");
    let mut wb = Workbench::new();
    wb.conn_product.insert("test".into(), "MySQL".into());
    wb.conn_quote.insert("test".into(), "`".into());
    wb.connected.insert("test".into());
    wb.tabs = vec![Tab::new(0, "结构 · sys_user", TabKind::Structure(StructureTab {
        conn_id: "test".into(),
        catalog: Some("qiluoopen".into()),
        table: "sys_user".into(),
        columns: vec![ColumnInfo {
            name: "nick_name".into(),
            type_name: "VARCHAR".into(),
            size: 30,
            ..Default::default()
        }],
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "设计表", Some(Role::Button)));
    let s = match &wb.tabs[wb.active_tab].kind {
        TabKind::Structure(s) => s,
        _ => panic!("not structure tab"),
    };
    assert!(s.design_mode);
    assert_eq!(s.design_columns[0].type_name, "VARCHAR(30)");
    // Click the type dropdown at row 1 in the design table and choose VARCHAR(64).
    pointer_click(&mut ctx, &mut target, &mut wb, 570.0, 267.0);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "VARCHAR(64)", Some(Role::ListBoxOption)));
    let s = match &wb.tabs[wb.active_tab].kind {
        TabKind::Structure(s) => s,
        _ => panic!("not structure tab"),
    };
    assert_eq!(s.design_columns[0].type_name, "VARCHAR(64)");
    assert_eq!(s.design_columns[0].type_idx,
        rustdb_workbench::ui::structure::type_options(true, Some("VARCHAR(64)"))
            .iter().find(|(_, n)| n == "VARCHAR(64)").map(|(i, _)| *i).unwrap());
}

#[test]
fn field_editor_dropdown_selection_immediately_updates_type_and_generates_sql() {
    let _iso = Isolated::new("field-editor");
    let mut wb = Workbench::new();
    wb.conn_product.insert("test".into(), "MySQL".into());
    wb.conn_quote.insert("test".into(), "`".into());
    wb.connected.insert("test".into());
    wb.tabs = vec![Tab::new(0, "结构 · sys_user", TabKind::Structure(StructureTab {
        conn_id: "test".into(),
        catalog: Some("qiluoopen".into()),
        table: "sys_user".into(),
        columns: vec![ColumnInfo {
            name: "nick_name".into(),
            type_name: "VARCHAR".into(),
            size: 30,
            ..Default::default()
        }],
        column_editor: Some(ColumnEditor {
            mode: ColumnEditMode::Modify,
            name: "nick_name".into(),
            type_name: "VARCHAR(30)".into(),
            type_idx: 0,
            nullable: true,
            primary_key: false,
            default_value: String::new(),
            remark: String::new(),
        }),
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    let combo = node_ids(&ctx, "类型", Some(Role::ComboBox));
    assert_eq!(combo.len(), 1, "expected type dropdown in field editor");
    assert!(click(&mut ctx, &mut target, &mut wb, combo[0]));
    assert!(click_label(&mut ctx, &mut target, &mut wb, "VARCHAR(64)", Some(Role::ListBoxOption)));
    let form = match &wb.tabs[0].kind {
        TabKind::Structure(s) => s.column_editor.as_ref().unwrap(),
        _ => panic!("not structure tab"),
    };
    assert_eq!(form.type_name, "VARCHAR(64)");

    assert!(click_label(&mut ctx, &mut target, &mut wb, "生成 SQL", Some(Role::Button)));
    let s = match &wb.tabs[0].kind {
        TabKind::Structure(s) => s,
        _ => panic!("not structure tab"),
    };
    assert!(s.column_editor.is_none());
    assert!(s.change_sql.contains("MODIFY COLUMN `nick_name` VARCHAR(64)"), "{}", s.change_sql);
}

#[test]
fn data_grid_ctrl_s_generates_update_and_confirmation() {
    let _iso = Isolated::new("data");
    let mut wb = Workbench::new();
    wb.conn_product.insert("test".into(), "MySQL".into());
    wb.conn_quote.insert("test".into(), "`".into());
    wb.connected.insert("test".into());
    let mut drafts = std::collections::BTreeMap::new();
    drafts.insert((0, 1), Some("Bob".into()));
    wb.tabs = vec![Tab::new(0, "数据 · users", TabKind::DataGrid(DataTab {
        conn_id: "test".into(),
        catalog: Some("qiluoopen".into()),
        table: "users".into(),
        result: Some(QueryResult {
            statements: vec![ResultSetBlock {
                columns: vec![
                    ColumnMeta { name: "id".into(), ..Default::default() },
                    ColumnMeta { name: "name".into(), ..Default::default() },
                ],
                rows: vec![vec![Some("1".into()), Some("Alice".into())]],
                ..Default::default()
            }],
            ..Default::default()
        }),
        pk_columns: vec!["id".into()],
        editing: true,
        drafts,
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "保存 (Ctrl+S)", Some(Role::Button)));
    let confirm = wb.confirm_sql.as_ref().expect("confirmation dialog SQL");
    assert!(confirm.sql.contains("SET `name` = 'Bob'"), "{}", confirm.sql);
    assert!(confirm.sql.contains("WHERE `id` = '1'"), "{}", confirm.sql);
}

#[test]
fn data_grid_insert_and_delete_statements() {
    let _iso = Isolated::new("data-insert");
    let mut wb = Workbench::new();
    wb.conn_quote.insert("test".into(), "`".into());
    wb.connected.insert("test".into());
    wb.tabs = vec![Tab::new(0, "数据 · users", TabKind::DataGrid(DataTab {
        conn_id: "test".into(),
        catalog: Some("qiluoopen".into()),
        table: "users".into(),
        result: Some(QueryResult {
            statements: vec![ResultSetBlock {
                columns: vec![
                    ColumnMeta { name: "id".into(), ..Default::default() },
                    ColumnMeta { name: "name".into(), ..Default::default() },
                ],
                rows: vec![vec![Some("1".into()), Some("Alice".into())]],
                ..Default::default()
            }],
            ..Default::default()
        }),
        pk_columns: vec!["id".into()],
        editing: true,
        new_rows: vec![vec![None, None]],
        insert_drafts: [((0usize, 1usize), Some("Bob".to_string()))].into_iter().collect(),
        deleted_rows: [0usize].into_iter().collect(),
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "保存 (Ctrl+S)", Some(Role::Button)));
    let confirm = wb.confirm_sql.as_ref().expect("confirmation dialog SQL");
    assert!(
        confirm.sql.contains("INSERT INTO `qiluoopen`.`users` (`name`) VALUES ('Bob')"),
        "{}",
        confirm.sql
    );
    assert!(
        confirm.sql.contains("DELETE FROM `qiluoopen`.`users` WHERE `id` = '1'"),
        "{}",
        confirm.sql
    );
}

#[test]
fn data_grid_tab_and_enter_move_the_cell_editor() {
    let _iso = Isolated::new("data-keys");
    let mut wb = Workbench::new();
    wb.conn_quote.insert("test".into(), "`".into());
    wb.tabs = vec![Tab::new(0, "数据 · users", TabKind::DataGrid(DataTab {
        conn_id: "test".into(),
        table: "users".into(),
        result: Some(QueryResult {
            statements: vec![ResultSetBlock {
                columns: vec![
                    ColumnMeta { name: "id".into(), ..Default::default() },
                    ColumnMeta { name: "name".into(), ..Default::default() },
                ],
                rows: vec![
                    vec![Some("1".into()), Some("Alice".into())],
                    vec![Some("2".into()), Some("Carol".into())],
                ],
                ..Default::default()
            }],
            ..Default::default()
        }),
        pk_columns: vec!["id".into()],
        editing: true,
        edit_cell: Some((0, 0)),
        cell_input: "1".into(),
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    let editor = |wb: &Workbench| match &wb.tabs[0].kind {
        TabKind::DataGrid(g) => (g.edit_cell, g.cell_input.clone()),
        _ => panic!("not a data grid"),
    };
    assert_eq!(editor(&wb), (Some((0, 0)), "1".into()));

    // Tab commits and moves one column right.
    ctx.input.keys.push(cpui::Key::Tab);
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(editor(&wb), (Some((0, 1)), "Alice".into()));

    // Enter commits and moves one row down in the same column.
    ctx.input.keys.push(cpui::Key::Enter);
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(editor(&wb), (Some((1, 1)), "Carol".into()));

    // Shift+Enter moves back up.
    ctx.input.shift = true;
    ctx.input.keys.push(cpui::Key::Enter);
    render(&mut ctx, &mut target, &mut wb);
    ctx.input.shift = false;
    assert_eq!(editor(&wb), (Some((0, 1)), "Alice".into()));

    // Escape stops editing without touching the value.
    ctx.input.keys.push(cpui::Key::Escape);
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(editor(&wb).0, None);
    match &wb.tabs[0].kind {
        TabKind::DataGrid(g) => assert!(g.drafts.is_empty()),
        _ => panic!("not a data grid"),
    }
}

#[test]
fn refresh_with_unsaved_edits_asks_before_discarding() {
    let _iso = Isolated::new("data-guard");
    let mut wb = Workbench::new();
    wb.conn_quote.insert("test".into(), "`".into());
    let mut drafts = std::collections::BTreeMap::new();
    drafts.insert((0, 1), Some("Bob".into()));
    wb.tabs = vec![Tab::new(0, "数据 · users", TabKind::DataGrid(DataTab {
        conn_id: "test".into(),
        catalog: Some("qiluoopen".into()),
        table: "users".into(),
        result: Some(QueryResult {
            statements: vec![ResultSetBlock {
                columns: vec![
                    ColumnMeta { name: "id".into(), ..Default::default() },
                    ColumnMeta { name: "name".into(), ..Default::default() },
                ],
                rows: vec![vec![Some("1".into()), Some("Alice".into())]],
                ..Default::default()
            }],
            ..Default::default()
        }),
        pk_columns: vec!["id".into()],
        editing: true,
        drafts,
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "刷新", Some(Role::Button)));
    assert!(wb.pending_data_reload.is_some(), "reload must wait for confirmation");
    assert_eq!(
        node_ids(&ctx, "放弃未保存的数据修改？", Some(Role::Dialog)).len(),
        1,
        "discard dialog must be visible"
    );
    assert!(click_label(&mut ctx, &mut target, &mut wb, "放弃并继续", Some(Role::Button)));
    assert!(wb.pending_data_reload.is_none());
    match &wb.tabs[0].kind {
        TabKind::DataGrid(g) => assert!(g.drafts.is_empty(), "edits must be dropped after confirming"),
        _ => panic!("not a data grid"),
    }
}

#[test]
fn sql_editor_completion_accepts_with_enter() {
    let _iso = Isolated::new("sql-completion");
    let mut wb = Workbench::new();
    wb.tabs = vec![Tab::new(0, "SQL", TabKind::SqlEditor(SqlTab {
        sql: "SEL".into(),
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "补全", Some(Role::Button)));

    // The panel offers the keyword to accept.
    assert_eq!(node_ids(&ctx, "SELECT", Some(Role::Button)).len(), 1);

    ctx.input.keys.push(cpui::Key::Enter);
    render(&mut ctx, &mut target, &mut wb);
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => {
            assert_eq!(e.sql, "SELECT");
            assert!(!e.completion_open, "panel closes after accepting");
        }
        _ => panic!("not a SQL editor"),
    }
}

#[test]
fn sql_editor_completion_click_inserts_function_call() {
    let _iso = Isolated::new("sql-completion-click");
    let mut wb = Workbench::new();
    wb.tabs = vec![Tab::new(0, "SQL", TabKind::SqlEditor(SqlTab {
        sql: "COU".into(),
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "补全", Some(Role::Button)));
    assert!(click_label(&mut ctx, &mut target, &mut wb, "COUNT()", Some(Role::Button)));
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => {
            assert_eq!(e.sql, "COUNT(", "function inserts its opening parenthesis");
            assert!(!e.completion_open);
        }
        _ => panic!("not a SQL editor"),
    }
}

#[test]
fn sql_editor_format_and_run_selection() {
    let _iso = Isolated::new("sql");
    let mut wb = Workbench::new();
    wb.tabs = vec![Tab::new(0, "SQL 编辑器", TabKind::SqlEditor(SqlTab {
        sql: "select 'select' from users where id = 1".into(),
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "格式化", Some(Role::Button)));
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => assert_eq!(e.sql, "SELECT 'select' FROM users WHERE id = 1"),
        _ => panic!("not sql tab"),
    }

    assert!(click_label(&mut ctx, &mut target, &mut wb, "执行", Some(Role::Button)));
    let labels: Vec<String> = ctx.accessibility().nodes.into_iter()
        .filter_map(|(_, n)| n.label().map(str::to_string))
        .collect();
    assert!(labels.iter().any(|l| l.contains("请先选择一个连接")), "{labels:?}");
}


fn text_inputs(ctx: &Context) -> Vec<NodeId> {
    ctx.accessibility().nodes.into_iter()
        .filter(|(_, n)| n.role() == Role::TextInput)
        .map(|(id, _)| id)
        .collect()
}

#[test]
fn group_dialog_creates_nested_group() {
    let _iso = Isolated::new("group");
    let mut wb = Workbench::new();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "分组", Some(Role::Button)));
    let inputs = text_inputs(&ctx);
    assert!(!inputs.is_empty());
    assert!(set_value(&mut ctx, &mut target, &mut wb, inputs[0], "生产 / 华东 / 核心"));
    assert_eq!(wb.group_dialog.as_ref().unwrap().path, "生产 / 华东 / 核心");
    assert!(click_label(&mut ctx, &mut target, &mut wb, "确定", Some(Role::Button)));
    assert!(wb.config.groups.contains(&vec!["生产".into(), "华东".into(), "核心".into()]));
    assert!(wb.nodes.iter().any(|n| n.label == "生产"));
}

#[test]
fn create_table_dialog_persists_inputs_and_generates_confirmation() {
    let _iso = Isolated::new("create-table");
    let mut wb = Workbench::new();
    wb.conn_product.insert("test".into(), "MySQL".into());
    wb.conn_quote.insert("test".into(), "`".into());
    wb.connected.insert("test".into());
    let parent = rustdb_workbench::model::DbNode {
        id: "conn:test/cat:qiluoopen".into(),
        label: "qiluoopen".into(),
        kind: rustdb_workbench::model::NodeKind::Catalog,
        conn_id: "test".into(),
        catalog: Some("qiluoopen".into()),
        schema: None,
        name: "qiluoopen".into(),
        object_type: String::new(),
        children_loaded: true,
        children: Vec::new(),
    };
    wb.begin_create_table(&parent);
    wb.rebuild_tree();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    let inputs = text_inputs(&ctx);
    assert!(!inputs.is_empty());
    assert!(set_value(&mut ctx, &mut target, &mut wb, inputs[0], "demo_table"));
    assert_eq!(wb.create_table_dialog.as_ref().unwrap().name, "demo_table");
    assert!(click_label(&mut ctx, &mut target, &mut wb, "创建表", Some(Role::Button)));
    let confirm = wb.confirm_sql.as_ref().expect("create table confirmation");
    assert!(confirm.sql.contains("CREATE TABLE `qiluoopen`.`demo_table`"), "{}", confirm.sql);
    assert!(confirm.sql.contains("PRIMARY KEY (`id`)"), "{}", confirm.sql);
}

#[test]
fn settings_preferences_save_persists_values() {
    let _iso = Isolated::new("settings");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    let inputs = text_inputs(&ctx);
    // 0 = sidebar search, 1 = java path, 2 = driver class, 3 = driver paths,
    // 4 = page size, 5 = timeout.
    assert!(inputs.len() >= 6, "expected settings inputs");
    assert!(set_value(&mut ctx, &mut target, &mut wb, inputs[4], "321"));
    assert!(set_value(&mut ctx, &mut target, &mut wb, inputs[5], "77"));
    assert_eq!(wb.settings_form.page_size_edit, "321");
    assert_eq!(wb.settings_form.timeout_edit, "77");
    assert!(click_label(&mut ctx, &mut target, &mut wb, "保存偏好", Some(Role::Button)));
    assert_eq!(wb.config.settings.page_size, 321);
    assert_eq!(wb.config.settings.query_timeout, 77);
}

#[test]
fn designer_save_button_generates_alter_confirmation() {
    let _iso = Isolated::new("designer-save");
    let mut wb = Workbench::new();
    wb.conn_product.insert("test".into(), "MySQL".into());
    wb.conn_quote.insert("test".into(), "`".into());
    wb.connected.insert("test".into());
    wb.tabs = vec![Tab::new(0, "结构 · sys_user", TabKind::Structure(StructureTab {
        conn_id: "test".into(),
        catalog: Some("qiluoopen".into()),
        table: "sys_user".into(),
        columns: vec![ColumnInfo {
            name: "nick_name".into(),
            type_name: "VARCHAR".into(),
            size: 30,
            ..Default::default()
        }],
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    click_label(&mut ctx, &mut target, &mut wb, "设计表", Some(Role::Button));
    pointer_click(&mut ctx, &mut target, &mut wb, 570.0, 267.0);
    click_label(&mut ctx, &mut target, &mut wb, "VARCHAR(64)", Some(Role::ListBoxOption));
    assert!(click_label(&mut ctx, &mut target, &mut wb, "保存结构", Some(Role::Button)));
    let confirm = wb.confirm_sql.as_ref().expect("alter confirmation");
    assert!(confirm.sql.contains("MODIFY COLUMN `nick_name` VARCHAR(64)"), "{}", confirm.sql);
}

#[test]
fn write_confirmation_dialog_appears_and_dispatches() {
    let _iso = Isolated::new("confirm");
    let mut wb = Workbench::new();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    wb.connected.insert("test".into());
    wb.request_mutation(0, "test".into(), "UPDATE t SET a = 1;".into(),
        rustdb_workbench::model::MutationContext {
            conn_id: "test".into(),
            catalog: None,
            schema: None,
            parent_id: String::new(),
            structure_tab_id: None,
            data_tab_id: None,
            close_table: None,
            success_message: "已保存".into(),
        });
    render(&mut ctx, &mut target, &mut wb);
    assert!(node_ids(&ctx, "确认执行写入语句？", Some(Role::Dialog)).len() == 1,
        "confirm dialog must be visible");
    assert!(click_label(&mut ctx, &mut target, &mut wb, "继续执行", Some(Role::Button)));
    assert!(wb.confirm_sql.is_none());
    assert!(wb.status.contains("桥接未启动"), "{}", wb.status);
}

#[test]
fn delete_connection_confirmation_appears_and_deletes() {
    let _iso = Isolated::new("delete-conn");
    let mut wb = Workbench::new();
    wb.begin_new_connection(Vec::new());
    wb.connection_dialog.as_mut().unwrap().name = "临时连接".into();
    wb.save_connection(wb.connection_dialog.clone().unwrap());
    wb.connection_dialog = None;
    assert_eq!(wb.config.connections.len(), 1);
    wb.delete_connection_id = Some(wb.config.connections[0].id.clone());
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(node_ids(&ctx, "删除连接？", Some(Role::Dialog)).len(), 1,
        "delete connection dialog must be visible");
    assert!(click_label(&mut ctx, &mut target, &mut wb, "删除", Some(Role::Button)));
    assert!(wb.config.connections.is_empty());
}

#[test]
fn driver_manager_maps_database_type_to_jar_paths() {
    let _iso = Isolated::new("driver-manager");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert_eq!(wb.driver_status("openGauss"), DriverStatus::MissingJar);
    wb.settings_form.driver_type = "openGauss".into();
    render(&mut ctx, &mut target, &mut wb);

    let inputs = text_inputs(&ctx);
    // 0 = sidebar search, 1 = java path, 2 = driver class, 3 = driver path,
    // 4 = page size, 5 = timeout.
    assert!(inputs.len() >= 6, "expected settings inputs");
    assert!(set_value(&mut ctx, &mut target, &mut wb, inputs[3], "/opt/jdbc/opengauss-jdbc.jar"));
    assert!(click_label(&mut ctx, &mut target, &mut wb, "添加路径", Some(Role::Button)));
    assert_eq!(
        wb.settings_form.driver_bindings["openGauss"],
        vec!["/opt/jdbc/opengauss-jdbc.jar"]
    );

    assert!(click_label(&mut ctx, &mut target, &mut wb, "保存并重启 JDBC 桥接", Some(Role::Button)));
    assert_eq!(
        wb.config.settings.driver_bindings["openGauss"],
        vec!["/opt/jdbc/opengauss-jdbc.jar"]
    );
    assert_eq!(wb.driver_status("openGauss"), DriverStatus::MissingClass);
    assert_eq!(wb.driver_status("MySQL 8+"), DriverStatus::MissingJar);
    wb.drivers.push(DriverInfo {
        group: "openGauss".into(),
        class_name: "org.opengauss.Driver".into(),
        ..Default::default()
    });
    assert_eq!(wb.driver_status("openGauss"), DriverStatus::Ready);
}

#[test]
fn driver_manager_custom_class_is_saved_and_used() {
    let _iso = Isolated::new("driver-class");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    wb.select_driver_type("openGauss".into());
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    let inputs = text_inputs(&ctx);
    assert!(set_value(&mut ctx, &mut target, &mut wb, inputs[2], "com.vendor.OpenGaussDriver"));
    assert!(set_value(&mut ctx, &mut target, &mut wb, inputs[3], "/opt/jdbc/opengauss-jdbc.jar"));
    assert!(click_label(&mut ctx, &mut target, &mut wb, "添加路径", Some(Role::Button)));
    assert!(click_label(&mut ctx, &mut target, &mut wb, "保存并重启 JDBC 桥接", Some(Role::Button)));

    assert_eq!(
        wb.config.settings.driver_classes["openGauss"],
        "com.vendor.OpenGaussDriver"
    );
    // A custom class replaces the built-in default on connect, while an explicit
    // per-connection class still wins.
    assert_eq!(
        wb.effective_driver("openGauss", "org.opengauss.Driver"),
        "com.vendor.OpenGaussDriver"
    );
    assert_eq!(wb.effective_driver("openGauss", "ml.Custom"), "ml.Custom");
    assert_eq!(wb.driver_status("openGauss"), DriverStatus::MissingClass);

    wb.drivers.push(DriverInfo {
        group: "openGauss".into(),
        class_name: "com.vendor.OpenGaussDriver".into(),
        ..Default::default()
    });
    assert_eq!(wb.driver_status("openGauss"), DriverStatus::Ready);
}

#[test]
fn connection_dialog_warns_when_type_has_no_jar() {
    let _iso = Isolated::new("missing-jar");
    let mut wb = Workbench::new();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "新建连接", Some(Role::Button)));
    {
        let profile = wb.connection_dialog.as_mut().unwrap();
        profile.db_type = "openGauss".into();
        profile.driver = "org.opengauss.Driver".into();
    }
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(wb.driver_status("openGauss"), DriverStatus::MissingJar);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "测试连接", Some(Role::Button)));
    assert!(wb.status.contains("尚未配置可用的 JDBC 驱动 JAR"));
}

#[test]
fn import_dialog_renders_preview_and_mapping() {
    let _iso = Isolated::new("import-wizard");
    let mut wb = Workbench::new();
    wb.config.connections = vec![
        ConnectionProfile { id: "c".into(), name: "测试库".into(), ..Default::default() },
    ];
    wb.connected.insert("c".into());
    if let TabKind::SqlEditor(editor) = &mut wb.tabs[0].kind {
        editor.conn_id = Some("c".into());
    }
    wb.begin_import(None);
    let path = std::env::temp_dir().join(format!("rwb-ui-import-{}.csv", std::process::id()));
    std::fs::write(&path, "id,name\n1,Alice\n2,Bob\n").unwrap();
    wb.load_import_file(&path);
    let dlg = wb.transfer.import.as_ref().expect("import dialog");
    assert_eq!(dlg.source.as_ref().unwrap().headers, vec!["id", "name"]);
    assert_eq!(dlg.mapping.len(), 2);
    assert_eq!(dlg.source.as_ref().unwrap().preview.len(), 2);

    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "取消", Some(Role::Button)));
    assert!(wb.transfer.import.is_none());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn er_diagram_tab_draws_tables_and_relations_and_supports_zoom() {
    let _iso = Isolated::new("er-diagram");
    let mut wb = Workbench::new();
    let tables = vec![
        ErTable {
            name: "USERS".into(),
            columns: vec![ErColumn {
                name: "ID".into(),
                type_name: "INTEGER".into(),
                primary_key: true,
                nullable: false,
                ..Default::default()
            }],
            ..Default::default()
        },
        ErTable {
            name: "ORDERS".into(),
            columns: vec![ErColumn {
                name: "USER_ID".into(),
                type_name: "INTEGER".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    ];
    let relations = vec![ErRelation {
        from_table: "ORDERS".into(),
        from_column: "USER_ID".into(),
        to_table: "USERS".into(),
        to_column: "ID".into(),
        ..Default::default()
    }];
    let model = rustdb_workbench::bridge::protocol::ErModel {
        tables: tables.clone(),
        relations: relations.clone(),
    };
    let positions = rustdb_workbench::ui::er_diagram::layout_positions(&model);
    assert!(positions["USERS"].0 < positions["ORDERS"].0);
    wb.tabs = vec![Tab::new(0, "ER 图: PUBLIC", TabKind::ErDiagram(ErDiagramTab {
        conn_id: "c".into(),
        schema: Some("PUBLIC".into()),
        tables,
        relations,
        positions,
        zoom: 1.0,
        status: "2 个表 · 1 条外键关系".into(),
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert!(colors_in_main(&target) > 4);
    assert_eq!(node_ids(&ctx, "放大", Some(Role::Button)).len(), 1);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "放大", Some(Role::Button)));
    match &wb.tabs[0].kind {
        TabKind::ErDiagram(d) => assert!((d.zoom - 1.15).abs() < 0.001),
        _ => panic!("not ER diagram tab"),
    }
    render(&mut ctx, &mut target, &mut wb);
    assert!(colors_in_main(&target) > 4);
}

#[test]
fn sql_editor_plan_view_switches_between_graph_and_text() {
    let _iso = Isolated::new("plan-view");
    let mut wb = Workbench::new();
    wb.tabs = vec![Tab::new(0, "SQL", TabKind::SqlEditor(SqlTab {
        sql: "SELECT * FROM users WHERE id > 1".into(),
        result: Some(QueryResult {
            statements: vec![ResultSetBlock {
                columns: vec![ColumnMeta { name: "QUERY PLAN".into(), ..Default::default() }],
                rows: vec![
                    vec![Some("Hash Join  (cost=1.00..9.00 rows=5 width=32)".into())],
                    vec![Some("  ->  Seq Scan on users  (cost=0.00..2.00 rows=5 width=16)".into())],
                    vec![Some("  ->  Seq Scan on orders  (cost=0.00..3.00 rows=7 width=16)".into())],
                ],
                ..Default::default()
            }],
            ..Default::default()
        }),
        is_explain: true,
        plan_graph: true,
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(node_ids(&ctx, "图形计划", Some(Role::Button)).len(), 1);
    assert_eq!(node_ids(&ctx, "文本计划", Some(Role::Button)).len(), 1);
    assert!(colors_in_main(&target) > 4);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "文本计划", Some(Role::Button)));
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => assert!(!e.plan_graph),
        _ => panic!("not sql tab"),
    }
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "图形计划", Some(Role::Button)));
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => assert!(e.plan_graph),
        _ => panic!("not sql tab"),
    }
}

#[test]
fn source_view_opens_sql_editor_with_routine_body() {
    let _iso = Isolated::new("source-view");
    let mut wb = Workbench::new();
    wb.tabs = vec![Tab::new(0, "源码 · PROCEDURE p1", TabKind::Source(SourceTab {
        conn_id: "c".into(),
        name: "p1".into(),
        object_type: "PROCEDURE".into(),
        sql: "CREATE PROCEDURE p1() BEGIN SELECT 1; END".into(),
        status: "已读取源码".into(),
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert!(colors_in_main(&target) > 4);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "在 SQL 编辑器中编辑", Some(Role::Button)));
    assert_eq!(wb.tabs.len(), 2);
    match &wb.tabs[1].kind {
        TabKind::SqlEditor(e) => {
            assert_eq!(e.sql, "CREATE PROCEDURE p1() BEGIN SELECT 1; END");
            assert_eq!(e.conn_id.as_deref(), Some("c"));
        }
        _ => panic!("expected SQL editor tab"),
    }
}

#[test]
fn sql_editor_lint_and_snippet_panel_work() {
    let _iso = Isolated::new("lint-snippets");
    let mut wb = Workbench::new();
    wb.tabs = vec![Tab::new(0, "SQL", TabKind::SqlEditor(SqlTab {
        sql: "DELETE FROM users;".into(),
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "静态检查", Some(Role::Button)));
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => {
            assert!(e.lint_open);
            assert!(e.issues.iter().any(|i| i.message.contains("WHERE")));
        }
        _ => panic!("not sql tab"),
    }
    assert!(click_label(&mut ctx, &mut target, &mut wb, "片段", Some(Role::Button)));
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => assert!(e.snippets_open),
        _ => panic!("not sql tab"),
    }
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "新建片段", Some(Role::Button)));
    let dlg = wb.snippet_dialog.as_ref().expect("snippet dialog");
    assert!(dlg.editing.is_none());
    assert!(click_label(&mut ctx, &mut target, &mut wb, "取消", Some(Role::Button)));
    assert!(wb.snippet_dialog.is_none());
}

#[test]
fn snippet_dialog_creates_and_persists_snippet() {
    let _iso = Isolated::new("snippet-save");
    let mut wb = Workbench::new();
    wb.snippet_dialog = Some(rustdb_workbench::model::SnippetDialog {
        title: "分页查询".into(),
        prefix: "page".into(),
        body: "SELECT ${1:*} FROM ${2:users} LIMIT 100;".into(),
        ..Default::default()
    });
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "保存片段", Some(Role::Button)));
    assert!(wb.snippet_dialog.is_none());
    assert!(wb.snippets.iter().any(|s| s.prefix == "page" && s.title == "分页查询"));
    assert!(rustdb_workbench::snippets::load_snippets()
        .iter().any(|s| s.prefix == "page"));
    let idx = wb.snippets.iter().position(|s| s.prefix == "page").unwrap();
    wb.delete_snippet(idx);
    assert!(!wb.snippets.iter().any(|s| s.prefix == "page"));
}

#[test]
fn completion_offers_qualified_table_and_snippet() {
    let _iso = Isolated::new("completion-extras");
    let mut wb = Workbench::new();
    wb.bridge = None;
    let table = DbNode {
        id: "conn:c/cat:db/schema:public/obj:TABLE:users".into(),
        label: "users".into(),
        kind: NodeKind::Table,
        conn_id: "c".into(),
        catalog: Some("db".into()),
        schema: Some("public".into()),
        name: "users".into(),
        object_type: "TABLE".into(),
        children_loaded: true,
        children: Vec::new(),
    };
    let schema = DbNode {
        id: "conn:c/cat:db/schema:public".into(),
        label: "public".into(),
        kind: NodeKind::Schema,
        conn_id: "c".into(),
        catalog: Some("db".into()),
        schema: Some("public".into()),
        name: "public".into(),
        object_type: String::new(),
        children_loaded: true,
        children: vec![table],
    };
    wb.nodes = vec![DbNode {
        id: "conn:c/cat:db".into(),
        label: "db".into(),
        kind: NodeKind::Catalog,
        conn_id: "c".into(),
        catalog: Some("db".into()),
        schema: None,
        name: "db".into(),
        object_type: String::new(),
        children_loaded: true,
        children: vec![schema],
    }];
    wb.snippets = vec![rustdb_workbench::snippets::Snippet {
        title: "快速查询".into(),
        prefix: "qq".into(),
        body: "SELECT ${1:id} FROM users;".into(),
    }];
    let items = rustdb_workbench::ui::sql_assist::suggestions(&mut wb, Some("c"), "SELECT * FROM pub", 17);
    assert!(items.iter().any(|i| i.text == "public.users"), "{items:?}");
    let items = rustdb_workbench::ui::sql_assist::suggestions(&mut wb, Some("c"), "qq", 2);
    assert!(items.iter().any(|i| i.kind == rustdb_workbench::ui::sql_assist::Kind::Snippet
        && i.insert == "SELECT id FROM users;"), "{items:?}");
}

#[test]
fn cell_view_dialog_shows_binary_toggle_and_closes() {
    let _iso = Isolated::new("cell-view");
    let mut wb = Workbench::new();
    wb.cell_view = Some(rustdb_workbench::model::CellView {
        conn_id: "c".into(),
        table: "DOCS".into(),
        column: "BIN".into(),
        value: "48656c6c6f".into(),
        binary: true,
        length: 5,
        hex_mode: true,
        status: "二进制字段 · 5 字节".into(),
        ..Default::default()
    });
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "UTF-8 文本预览", Some(Role::Button)));
    assert_eq!(wb.cell_view.as_ref().unwrap().hex_mode, false);
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "关闭", Some(Role::Button)));
    assert!(wb.cell_view.is_none());
}

#[test]
fn sql_editor_database_selector_switches_active_database() {
    let _iso = Isolated::new("db-selector");
    let mut wb = Workbench::new();
    wb.bridge = None;
    wb.config.connections = vec![
        ConnectionProfile { id: "c".into(), name: "本地库".into(), ..Default::default() },
    ];
    wb.connected.insert("c".into());
    wb.conn_catalogs.insert("c".into(), vec!["db1".into(), "db2".into()]);
    wb.conn_database.insert("c".into(), "db1".into());
    wb.tabs = vec![Tab::new(0, "SQL", TabKind::SqlEditor(SqlTab {
        conn_id: Some("c".into()),
        ..Default::default()
    }))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert_eq!(wb.database_options("c"), vec![
        ("db1".into(), Some("db1".into()), None),
        ("db2".into(), Some("db2".into()), None),
    ]);
    let combos: Vec<(NodeId, Option<String>)> = ctx.accessibility().nodes.into_iter()
        .filter(|(_, n)| n.role() == Role::ComboBox)
        .map(|(id, n)| (id, n.value().map(str::to_string)))
        .collect();
    assert!(combos.iter().any(|(_, value)| value.as_deref() == Some("本地库")), "{combos:?}");
    let combo = combos.iter().find(|(_, value)| value.as_deref() == Some("db1"))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("database ComboBox showing db1 not found: {combos:?}"));
    assert!(click(&mut ctx, &mut target, &mut wb, combo));
    assert!(click_label(&mut ctx, &mut target, &mut wb, "db2", Some(Role::ListBoxOption)));
    assert_eq!(wb.conn_database.get("c").map(String::as_str), Some("db2"));
    assert!(wb.status.contains("正在切换数据库 db2"), "{}", wb.status);
}
