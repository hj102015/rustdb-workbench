//! 数据页编辑、保存与大字段查看的界面流程测试。

mod common;

use common::*;

#[test]
fn data_grid_ctrl_s_generates_update_and_confirmation() {
    let _iso = Isolated::new("data");
    let mut wb = Workbench::new();
    wb.conn_product.insert("test".into(), "MySQL".into());
    wb.conn_quote.insert("test".into(), "`".into());
    wb.connected.insert("test".into());
    let mut drafts = std::collections::BTreeMap::new();
    drafts.insert((0, 1), Some("Bob".into()));
    wb.tabs = vec![Tab::new(
        0,
        "数据 · users",
        TabKind::DataGrid(DataTab {
            conn_id: "test".into(),
            catalog: Some("qiluoopen".into()),
            table: "users".into(),
            result: Some(QueryResult {
                statements: vec![ResultSetBlock {
                    columns: vec![
                        ColumnMeta {
                            name: "id".into(),
                            ..Default::default()
                        },
                        ColumnMeta {
                            name: "name".into(),
                            ..Default::default()
                        },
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
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "保存 (Ctrl+S)",
        Some(Role::Button)
    ));
    let confirm = wb.confirm_sql.as_ref().expect("confirmation dialog SQL");
    assert!(
        confirm.sql.contains("SET `name` = 'Bob'"),
        "{}",
        confirm.sql
    );
    assert!(confirm.sql.contains("WHERE `id` = '1'"), "{}", confirm.sql);
}

#[test]
fn data_grid_insert_and_delete_statements() {
    let _iso = Isolated::new("data-insert");
    let mut wb = Workbench::new();
    wb.conn_quote.insert("test".into(), "`".into());
    wb.connected.insert("test".into());
    wb.tabs = vec![Tab::new(
        0,
        "数据 · users",
        TabKind::DataGrid(DataTab {
            conn_id: "test".into(),
            catalog: Some("qiluoopen".into()),
            table: "users".into(),
            result: Some(QueryResult {
                statements: vec![ResultSetBlock {
                    columns: vec![
                        ColumnMeta {
                            name: "id".into(),
                            ..Default::default()
                        },
                        ColumnMeta {
                            name: "name".into(),
                            ..Default::default()
                        },
                    ],
                    rows: vec![vec![Some("1".into()), Some("Alice".into())]],
                    ..Default::default()
                }],
                ..Default::default()
            }),
            pk_columns: vec!["id".into()],
            editing: true,
            new_rows: vec![vec![None, None]],
            insert_drafts: [((0usize, 1usize), Some("Bob".to_string()))]
                .into_iter()
                .collect(),
            deleted_rows: [0usize].into_iter().collect(),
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
        "保存 (Ctrl+S)",
        Some(Role::Button)
    ));
    let confirm = wb.confirm_sql.as_ref().expect("confirmation dialog SQL");
    assert!(
        confirm
            .sql
            .contains("INSERT INTO `qiluoopen`.`users` (`name`) VALUES ('Bob')"),
        "{}",
        confirm.sql
    );
    assert!(
        confirm
            .sql
            .contains("DELETE FROM `qiluoopen`.`users` WHERE `id` = '1'"),
        "{}",
        confirm.sql
    );
}

#[test]
fn data_grid_tab_and_enter_move_the_cell_editor() {
    let _iso = Isolated::new("data-keys");
    let mut wb = Workbench::new();
    wb.conn_quote.insert("test".into(), "`".into());
    wb.tabs = vec![Tab::new(
        0,
        "数据 · users",
        TabKind::DataGrid(DataTab {
            conn_id: "test".into(),
            table: "users".into(),
            result: Some(QueryResult {
                statements: vec![ResultSetBlock {
                    columns: vec![
                        ColumnMeta {
                            name: "id".into(),
                            ..Default::default()
                        },
                        ColumnMeta {
                            name: "name".into(),
                            ..Default::default()
                        },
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
        }),
    )];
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
    wb.tabs = vec![Tab::new(
        0,
        "数据 · users",
        TabKind::DataGrid(DataTab {
            conn_id: "test".into(),
            catalog: Some("qiluoopen".into()),
            table: "users".into(),
            result: Some(QueryResult {
                statements: vec![ResultSetBlock {
                    columns: vec![
                        ColumnMeta {
                            name: "id".into(),
                            ..Default::default()
                        },
                        ColumnMeta {
                            name: "name".into(),
                            ..Default::default()
                        },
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
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "刷新",
        Some(Role::Button)
    ));
    assert!(
        wb.pending_data_reload.is_some(),
        "reload must wait for confirmation"
    );
    assert_eq!(
        node_ids(&ctx, "放弃未保存的数据修改？", Some(Role::Dialog)).len(),
        1,
        "discard dialog must be visible"
    );
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "放弃并继续",
        Some(Role::Button)
    ));
    assert!(wb.pending_data_reload.is_none());
    match &wb.tabs[0].kind {
        TabKind::DataGrid(g) => assert!(
            g.drafts.is_empty(),
            "edits must be dropped after confirming"
        ),
        _ => panic!("not a data grid"),
    }
}

#[test]
fn escape_asks_before_discarding_the_edit_session() {
    let _iso = Isolated::new("data-escape");
    let mut wb = Workbench::new();
    wb.conn_quote.insert("test".into(), "`".into());
    let mut drafts = std::collections::BTreeMap::new();
    drafts.insert((0, 1), Some("Bob".into()));
    wb.tabs = vec![Tab::new(
        0,
        "数据 · users",
        TabKind::DataGrid(DataTab {
            conn_id: "test".into(),
            catalog: Some("qiluoopen".into()),
            table: "users".into(),
            result: Some(QueryResult {
                statements: vec![ResultSetBlock {
                    columns: vec![
                        ColumnMeta {
                            name: "id".into(),
                            ..Default::default()
                        },
                        ColumnMeta {
                            name: "name".into(),
                            ..Default::default()
                        },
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
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    // Esc 不做静默丢弃：先弹确认框。
    ctx.input.keys.push(cpui::Key::Escape);
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(wb.pending_discard_edit, Some(0));
    assert_eq!(
        node_ids(&ctx, "放弃本次编辑？", Some(Role::Dialog)).len(),
        1,
        "discard-edit dialog must be visible"
    );
    assert_eq!(
        node_ids(&ctx, "放弃编辑", Some(Role::Button)).len(),
        1,
        "discard-edit confirm button must be visible"
    );

    // 取消后编辑内容仍在。
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "取消",
        Some(Role::Button)
    ));
    match &wb.tabs[0].kind {
        TabKind::DataGrid(g) => {
            assert!(g.editing);
            assert_eq!(g.drafts.len(), 1, "drafts stay after cancelling");
        }
        _ => panic!("not a data grid"),
    }

    // 再按 Esc 并确认：草稿清空且退出编辑模式。
    ctx.input.keys.push(cpui::Key::Escape);
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "放弃编辑",
        Some(Role::Button)
    ));
    assert!(wb.pending_discard_edit.is_none());
    match &wb.tabs[0].kind {
        TabKind::DataGrid(g) => {
            assert!(!g.editing, "saving/discarding leaves edit mode");
            assert!(g.drafts.is_empty());
            assert!(g.new_rows.is_empty());
            assert!(g.deleted_rows.is_empty());
        }
        _ => panic!("not a data grid"),
    }
}

#[test]
fn deleting_a_multi_selection_and_undoing_one_row() {
    let _iso = Isolated::new("data-bulk-delete");
    let mut wb = Workbench::new();
    wb.conn_quote.insert("test".into(), "`".into());
    wb.tabs = vec![Tab::new(
        0,
        "数据 · users",
        TabKind::DataGrid(DataTab {
            conn_id: "test".into(),
            catalog: Some("qiluoopen".into()),
            table: "users".into(),
            result: Some(QueryResult {
                statements: vec![ResultSetBlock {
                    columns: vec![
                        ColumnMeta {
                            name: "id".into(),
                            ..Default::default()
                        },
                        ColumnMeta {
                            name: "name".into(),
                            ..Default::default()
                        },
                    ],
                    rows: vec![
                        vec![Some("1".into()), Some("Alice".into())],
                        vec![Some("2".into()), Some("Bob".into())],
                    ],
                    ..Default::default()
                }],
                ..Default::default()
            }),
            pk_columns: vec!["id".into()],
            editing: true,
            selected_rows: [0usize, 1].into_iter().collect(),
            ..Default::default()
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    // 多选时一次删除全部选中行。
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "删除行",
        Some(Role::Button)
    ));
    match &wb.tabs[0].kind {
        TabKind::DataGrid(g) => {
            assert_eq!(g.deleted_rows, [0usize, 1].into_iter().collect());
            assert!(g.selected_rows.is_empty());
        }
        _ => panic!("not a data grid"),
    }

    // 撤销删除只恢复最近一行留下，另一行仍处于删除态。
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "撤销删除",
        Some(Role::Button)
    ));
    match &wb.tabs[0].kind {
        TabKind::DataGrid(g) => {
            assert_eq!(g.deleted_rows, [0usize].into_iter().collect());
            assert_eq!(g.deleted_history, vec![0]);
        }
        _ => panic!("not a data grid"),
    }
}

#[test]
fn reopening_a_table_restores_saved_column_widths() {
    let _iso = Isolated::new("data-widths");
    let mut wb = Workbench::new();
    let node = DbNode {
        id: "conn:test/data:users".into(),
        label: "users".into(),
        kind: NodeKind::Table,
        conn_id: "test".into(),
        catalog: Some("qiluoopen".into()),
        schema: None,
        name: "users".into(),
        object_type: "TABLE".into(),
        children_loaded: true,
        children: Vec::new(),
    };
    let key = rustdb_workbench::config::grid_layout_key(
        &node.conn_id,
        &node.catalog,
        &node.schema,
        &node.name,
    );
    wb.config.settings.grid_layouts.insert(
        key,
        rustdb_workbench::ui::data_grid::view::GridLayout {
            column_widths: vec![52.0, 180.0],
            ..Default::default()
        },
    );
    wb.open_data_tab(&node);
    match &wb.tabs[wb.active_tab].kind {
        TabKind::DataGrid(g) => assert_eq!(g.column_widths, vec![52.0, 180.0]),
        _ => panic!("not a data grid"),
    }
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
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "UTF-8 文本预览",
        Some(Role::Button)
    ));
    assert!(!wb.cell_view.as_ref().unwrap().hex_mode);
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "关闭",
        Some(Role::Button)
    ));
    assert!(wb.cell_view.is_none());
}
