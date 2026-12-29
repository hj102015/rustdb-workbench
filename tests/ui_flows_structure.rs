//! 表设计器、建表 / 改表确认与 ER 图的界面流程测试。

mod common;

use common::*;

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
fn designer_shows_real_type_and_dropdown_selection_updates_column() {
    let _iso = Isolated::new("designer");
    let mut wb = Workbench::new();
    wb.conn_product.insert("test".into(), "MySQL".into());
    wb.conn_quote.insert("test".into(), "`".into());
    wb.connected.insert("test".into());
    wb.tabs = vec![Tab::new(
        0,
        "结构 · sys_user",
        TabKind::Structure(StructureTab {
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
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "设计表",
        Some(Role::Button)
    ));
    let s = match &wb.tabs[wb.active_tab].kind {
        TabKind::Structure(s) => s,
        _ => panic!("not structure tab"),
    };
    assert!(s.design_mode);
    assert_eq!(s.design_columns[0].type_name, "VARCHAR(30)");
    // Click the type dropdown at row 1 in the design table and choose VARCHAR(64).
    pointer_click(&mut ctx, &mut target, &mut wb, 570.0, 267.0);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "VARCHAR(64)",
        Some(Role::ListBoxOption)
    ));
    let s = match &wb.tabs[wb.active_tab].kind {
        TabKind::Structure(s) => s,
        _ => panic!("not structure tab"),
    };
    assert_eq!(s.design_columns[0].type_name, "VARCHAR(64)");
    assert_eq!(
        s.design_columns[0].type_idx,
        rustdb_workbench::ui::structure::type_options(true, Some("VARCHAR(64)"))
            .iter()
            .find(|(_, n)| n == "VARCHAR(64)")
            .map(|(i, _)| *i)
            .unwrap()
    );
}

#[test]
fn field_editor_dropdown_selection_immediately_updates_type_and_generates_sql() {
    let _iso = Isolated::new("field-editor");
    let mut wb = Workbench::new();
    wb.conn_product.insert("test".into(), "MySQL".into());
    wb.conn_quote.insert("test".into(), "`".into());
    wb.connected.insert("test".into());
    wb.tabs = vec![Tab::new(
        0,
        "结构 · sys_user",
        TabKind::Structure(StructureTab {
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
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    let combo = node_ids(&ctx, "类型", Some(Role::ComboBox));
    assert_eq!(combo.len(), 1, "expected type dropdown in field editor");
    assert!(click(&mut ctx, &mut target, &mut wb, combo[0]));
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "VARCHAR(64)",
        Some(Role::ListBoxOption)
    ));
    let form = match &wb.tabs[0].kind {
        TabKind::Structure(s) => s.column_editor.as_ref().unwrap(),
        _ => panic!("not structure tab"),
    };
    assert_eq!(form.type_name, "VARCHAR(64)");

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "生成 SQL",
        Some(Role::Button)
    ));
    let s = match &wb.tabs[0].kind {
        TabKind::Structure(s) => s,
        _ => panic!("not structure tab"),
    };
    assert!(s.column_editor.is_none());
    assert!(
        s.change_sql
            .contains("MODIFY COLUMN `nick_name` VARCHAR(64)"),
        "{}",
        s.change_sql
    );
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
    assert!(set_value(
        &mut ctx,
        &mut target,
        &mut wb,
        inputs[0],
        "demo_table"
    ));
    assert_eq!(wb.create_table_dialog.as_ref().unwrap().name, "demo_table");
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "创建表",
        Some(Role::Button)
    ));
    let confirm = wb.confirm_sql.as_ref().expect("create table confirmation");
    assert!(
        confirm
            .sql
            .contains("CREATE TABLE `qiluoopen`.`demo_table`"),
        "{}",
        confirm.sql
    );
    assert!(
        confirm.sql.contains("PRIMARY KEY (`id`)"),
        "{}",
        confirm.sql
    );
}

#[test]
fn designer_save_button_generates_alter_confirmation() {
    let _iso = Isolated::new("designer-save");
    let mut wb = Workbench::new();
    wb.conn_product.insert("test".into(), "MySQL".into());
    wb.conn_quote.insert("test".into(), "`".into());
    wb.connected.insert("test".into());
    wb.tabs = vec![Tab::new(
        0,
        "结构 · sys_user",
        TabKind::Structure(StructureTab {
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
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    click_label(&mut ctx, &mut target, &mut wb, "设计表", Some(Role::Button));
    pointer_click(&mut ctx, &mut target, &mut wb, 570.0, 267.0);
    click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "VARCHAR(64)",
        Some(Role::ListBoxOption),
    );
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "保存结构",
        Some(Role::Button)
    ));
    let confirm = wb.confirm_sql.as_ref().expect("alter confirmation");
    assert!(
        confirm
            .sql
            .contains("MODIFY COLUMN `nick_name` VARCHAR(64)"),
        "{}",
        confirm.sql
    );
}

#[test]
fn write_confirmation_dialog_appears_and_dispatches() {
    let _iso = Isolated::new("confirm");
    let mut wb = Workbench::new();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    wb.connected.insert("test".into());
    wb.request_mutation(
        0,
        "test".into(),
        "UPDATE t SET a = 1;".into(),
        rustdb_workbench::model::MutationContext {
            conn_id: "test".into(),
            catalog: None,
            schema: None,
            parent_id: String::new(),
            structure_tab_id: None,
            data_tab_id: None,
            close_table: None,
            success_message: "已保存".into(),
        },
    );
    render(&mut ctx, &mut target, &mut wb);
    assert!(
        node_ids(&ctx, "确认执行写入语句？", Some(Role::Dialog)).len() == 1,
        "confirm dialog must be visible"
    );
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "继续执行",
        Some(Role::Button)
    ));
    assert!(wb.confirm_sql.is_none());
    assert!(wb.status.contains("桥接未启动"), "{}", wb.status);
}

#[test]
fn import_dialog_renders_preview_and_mapping() {
    let _iso = Isolated::new("import-wizard");
    let mut wb = Workbench::new();
    wb.config.connections = vec![ConnectionProfile {
        id: "c".into(),
        name: "测试库".into(),
        ..Default::default()
    }];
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
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "取消",
        Some(Role::Button)
    ));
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
    wb.tabs = vec![Tab::new(
        0,
        "ER 图: PUBLIC",
        TabKind::ErDiagram(ErDiagramTab {
            conn_id: "c".into(),
            schema: Some("PUBLIC".into()),
            tables,
            relations,
            positions,
            zoom: 1.0,
            status: "2 个表 · 1 条外键关系".into(),
            ..Default::default()
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert!(colors_in_main(&target) > 4);
    assert_eq!(node_ids(&ctx, "放大", Some(Role::Button)).len(), 1);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "放大",
        Some(Role::Button)
    ));
    match &wb.tabs[0].kind {
        TabKind::ErDiagram(d) => assert!((d.zoom - 1.15).abs() < 0.001),
        _ => panic!("not ER diagram tab"),
    }
    render(&mut ctx, &mut target, &mut wb);
    assert!(colors_in_main(&target) > 4);
}
