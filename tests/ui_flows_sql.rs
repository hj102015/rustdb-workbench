//! SQL 编辑器补全、格式化、执行计划与片段的界面流程测试。

mod common;

use common::*;

#[test]
fn sql_editor_completion_accepts_with_enter() {
    let _iso = Isolated::new("sql-completion");
    let mut wb = Workbench::new();
    wb.tabs = vec![Tab::new(
        0,
        "SQL",
        TabKind::SqlEditor(SqlTab {
            sql: "SEL".into(),
            ..Default::default()
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "补全",
        Some(Role::Button)
    ));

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
    wb.tabs = vec![Tab::new(
        0,
        "SQL",
        TabKind::SqlEditor(SqlTab {
            sql: "COU".into(),
            ..Default::default()
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "补全",
        Some(Role::Button)
    ));
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "COUNT()",
        Some(Role::Button)
    ));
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
    wb.tabs = vec![Tab::new(
        0,
        "SQL 编辑器",
        TabKind::SqlEditor(SqlTab {
            sql: "select 'select' from users where id = 1".into(),
            ..Default::default()
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "格式化",
        Some(Role::Button)
    ));
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => assert_eq!(e.sql, "SELECT 'select' FROM users WHERE id = 1"),
        _ => panic!("not sql tab"),
    }

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "执行",
        Some(Role::Button)
    ));
    let labels: Vec<String> = ctx
        .accessibility()
        .nodes
        .into_iter()
        .filter_map(|(_, n)| n.label().map(str::to_string))
        .collect();
    assert!(
        labels.iter().any(|l| l.contains("请先选择一个连接")),
        "{labels:?}"
    );
}

#[test]
fn sql_editor_plan_view_switches_between_graph_and_text() {
    let _iso = Isolated::new("plan-view");
    let mut wb = Workbench::new();
    wb.tabs = vec![Tab::new(
        0,
        "SQL",
        TabKind::SqlEditor(SqlTab {
            sql: "SELECT * FROM users WHERE id > 1".into(),
            result: Some(QueryResult {
                statements: vec![ResultSetBlock {
                    columns: vec![ColumnMeta {
                        name: "QUERY PLAN".into(),
                        ..Default::default()
                    }],
                    rows: vec![
                        vec![Some("Hash Join  (cost=1.00..9.00 rows=5 width=32)".into())],
                        vec![Some(
                            "  ->  Seq Scan on users  (cost=0.00..2.00 rows=5 width=16)".into(),
                        )],
                        vec![Some(
                            "  ->  Seq Scan on orders  (cost=0.00..3.00 rows=7 width=16)".into(),
                        )],
                    ],
                    ..Default::default()
                }],
                ..Default::default()
            }),
            is_explain: true,
            plan_graph: true,
            ..Default::default()
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(node_ids(&ctx, "图形计划", Some(Role::Button)).len(), 1);
    assert_eq!(node_ids(&ctx, "文本计划", Some(Role::Button)).len(), 1);
    assert!(colors_in_main(&target) > 4);

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "文本计划",
        Some(Role::Button)
    ));
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => assert!(!e.plan_graph),
        _ => panic!("not sql tab"),
    }
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "图形计划",
        Some(Role::Button)
    ));
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => assert!(e.plan_graph),
        _ => panic!("not sql tab"),
    }
}

#[test]
fn source_view_opens_sql_editor_with_routine_body() {
    let _iso = Isolated::new("source-view");
    let mut wb = Workbench::new();
    wb.tabs = vec![Tab::new(
        0,
        "源码 · PROCEDURE p1",
        TabKind::Source(SourceTab {
            conn_id: "c".into(),
            name: "p1".into(),
            object_type: "PROCEDURE".into(),
            sql: "CREATE PROCEDURE p1() BEGIN SELECT 1; END".into(),
            status: "已读取源码".into(),
            ..Default::default()
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert!(colors_in_main(&target) > 4);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "在 SQL 编辑器中编辑",
        Some(Role::Button)
    ));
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
    wb.tabs = vec![Tab::new(
        0,
        "SQL",
        TabKind::SqlEditor(SqlTab {
            sql: "DELETE FROM users;".into(),
            ..Default::default()
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "静态检查",
        Some(Role::Button)
    ));
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => {
            assert!(e.lint_open);
            assert!(e.issues.iter().any(|i| i.message.contains("WHERE")));
        }
        _ => panic!("not sql tab"),
    }
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "片段",
        Some(Role::Button)
    ));
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => assert!(e.snippets_open),
        _ => panic!("not sql tab"),
    }
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "新建片段",
        Some(Role::Button)
    ));
    let dlg = wb.snippet_dialog.as_ref().expect("snippet dialog");
    assert!(dlg.editing.is_none());
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "取消",
        Some(Role::Button)
    ));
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
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "保存片段",
        Some(Role::Button)
    ));
    assert!(wb.snippet_dialog.is_none());
    assert!(
        wb.snippets
            .iter()
            .any(|s| s.prefix == "page" && s.title == "分页查询")
    );
    assert!(
        rustdb_workbench::snippets::load_snippets()
            .iter()
            .any(|s| s.prefix == "page")
    );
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
    let items =
        rustdb_workbench::ui::sql_assist::suggestions(&mut wb, Some("c"), "SELECT * FROM pub", 17);
    assert!(items.iter().any(|i| i.text == "public.users"), "{items:?}");
    let items = rustdb_workbench::ui::sql_assist::suggestions(&mut wb, Some("c"), "qq", 2);
    assert!(
        items.iter().any(
            |i| i.kind == rustdb_workbench::ui::sql_assist::Kind::Snippet
                && i.insert == "SELECT id FROM users;"
        ),
        "{items:?}"
    );
}

#[test]
fn sql_editor_database_selector_switches_active_database() {
    let _iso = Isolated::new("db-selector");
    let mut wb = Workbench::new();
    wb.bridge = None;
    wb.config.connections = vec![ConnectionProfile {
        id: "c".into(),
        name: "本地库".into(),
        ..Default::default()
    }];
    wb.connected.insert("c".into());
    wb.conn_catalogs
        .insert("c".into(), vec!["db1".into(), "db2".into()]);
    wb.conn_database.insert("c".into(), "db1".into());
    wb.tabs = vec![Tab::new(
        0,
        "SQL",
        TabKind::SqlEditor(SqlTab {
            conn_id: Some("c".into()),
            ..Default::default()
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert_eq!(
        wb.database_options("c"),
        vec![
            ("db1".into(), Some("db1".into()), None),
            ("db2".into(), Some("db2".into()), None),
        ]
    );
    let combos: Vec<(NodeId, Option<String>)> = ctx
        .accessibility()
        .nodes
        .into_iter()
        .filter(|(_, n)| n.role() == Role::ComboBox)
        .map(|(id, n)| (id, n.value().map(str::to_string)))
        .collect();
    assert!(
        combos
            .iter()
            .any(|(_, value)| value.as_deref() == Some("本地库")),
        "{combos:?}"
    );
    let combo = combos
        .iter()
        .find(|(_, value)| value.as_deref() == Some("db1"))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("database ComboBox showing db1 not found: {combos:?}"));
    assert!(click(&mut ctx, &mut target, &mut wb, combo));
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "db2",
        Some(Role::ListBoxOption)
    ));
    assert_eq!(wb.conn_database.get("c").map(String::as_str), Some("db2"));
    assert!(wb.status.contains("正在切换数据库 db2"), "{}", wb.status);
}

#[test]
fn sql_editor_shows_database_selector_and_connects_on_selection() {
    let _iso = Isolated::new("sql-connect");
    let mut wb = Workbench::new();
    wb.bridge = None;
    wb.config.connections = vec![
        ConnectionProfile {
            id: "c".into(),
            name: "订单库".into(),
            url: "jdbc:mysql://127.0.0.1:3306/orders".into(),
            ..Default::default()
        },
        ConnectionProfile {
            id: "d".into(),
            name: "分析库".into(),
            url: "jdbc:mysql://127.0.0.1:3306/analytics".into(),
            ..Default::default()
        },
    ];
    wb.tabs = vec![Tab::new(0, "SQL", TabKind::SqlEditor(SqlTab::default()))];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    // The database selector is always visible, even before metadata arrives.
    let combos: Vec<(NodeId, Option<String>)> = ctx
        .accessibility()
        .nodes
        .into_iter()
        .filter(|(_, n)| n.role() == Role::ComboBox)
        .map(|(id, n)| (id, n.value().map(str::to_string)))
        .collect();
    assert_eq!(combos.len(), 3, "{combos:?}");
    assert_eq!(combos[2].1.as_deref(), Some("（连接后可选）"));

    // Selecting via the global toolbar must actually connect, not just set editor.conn_id.
    assert!(click(&mut ctx, &mut target, &mut wb, combos[0].0));
    wb.status = "初始".into();
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "订单库",
        Some(Role::ListBoxOption)
    ));
    assert_eq!(wb.status, "Java JDBC 桥接未启动");
    match &wb.tabs[0].kind {
        TabKind::SqlEditor(e) => assert_eq!(e.conn_id.as_deref(), Some("c")),
        _ => panic!("not sql tab"),
    }

    // Selecting via the SQL editor's own connection selector also connects.
    wb.status = "初始".into();
    let combos: Vec<NodeId> = ctx
        .accessibility()
        .nodes
        .into_iter()
        .filter(|(_, n)| n.role() == Role::ComboBox)
        .map(|(id, _)| id)
        .collect();
    assert!(click(&mut ctx, &mut target, &mut wb, combos[1]));
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "分析库",
        Some(Role::ListBoxOption)
    ));
    assert_eq!(wb.status, "Java JDBC 桥接未启动");
    assert!(!node_ids(&ctx, "连接", Some(Role::Button)).is_empty());
}
