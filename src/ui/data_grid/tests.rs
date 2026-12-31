//! 数据网格 SQL 生成的单元测试。

use super::sql::*;
use super::*;

use crate::dialect::Dialect;

#[test]
fn builds_reviewable_update() {
    let cols = vec![
        ColumnMeta {
            name: "id".into(),
            ..Default::default()
        },
        ColumnMeta {
            name: "name".into(),
            ..Default::default()
        },
    ];
    let row = vec![Some("1".into()), Some("Alice".into())];
    let mut edits = BTreeMap::new();
    edits.insert(1, Some("Bob".into()));
    let sql = build_update_sql(
        Dialect::Postgres,
        "\"",
        &None,
        &Some("public".into()),
        "users",
        &cols,
        &row,
        &["id".into()],
        &edits,
    )
    .unwrap();
    assert!(sql.contains("SET \"name\" = 'Bob'"));
    assert!(sql.contains("WHERE \"id\" = '1'"));
}

#[test]
fn builds_update_statements_per_row() {
    let cols = vec![
        ColumnMeta {
            name: "id".into(),
            ..Default::default()
        },
        ColumnMeta {
            name: "name".into(),
            ..Default::default()
        },
    ];
    let rows = vec![
        vec![Some("1".into()), Some("Alice".into())],
        vec![Some("2".into()), Some("Carol".into())],
    ];
    let mut drafts = BTreeMap::new();
    drafts.insert((0, 1), Some("Bob".into()));
    drafts.insert((1, 1), Some("Dave".into()));
    let sqls = build_update_statements(
        Dialect::Postgres,
        "\"",
        &None,
        &None,
        "users",
        &cols,
        &rows,
        &["id".into()],
        &drafts,
    )
    .unwrap();
    assert_eq!(sqls.len(), 2);
    assert!(sqls[0].contains("SET \"name\" = 'Bob'") && sqls[0].contains("\"id\" = '1'"));
    assert!(sqls[1].contains("SET \"name\" = 'Dave'") && sqls[1].contains("\"id\" = '2'"));
}

#[test]
fn builds_inserts_and_deletes() {
    let cols = vec![
        ColumnMeta {
            name: "id".into(),
            ..Default::default()
        },
        ColumnMeta {
            name: "name".into(),
            ..Default::default()
        },
        ColumnMeta {
            name: "note".into(),
            ..Default::default()
        },
    ];
    let rows = vec![
        vec![Some("1".into()), Some("Alice".into()), None],
        vec![Some("2".into()), Some("Carol".into()), Some("x".into())],
    ];
    let new_rows = vec![vec![None; 3]];
    let mut inserts = BTreeMap::new();
    inserts.insert((0, 1), Some("鲍勃".into()));
    inserts.insert((0, 2), None);
    let sqls = build_insert_statements(
        Dialect::Mysql,
        "`",
        &Some("db".into()),
        &None,
        "users",
        &cols,
        &new_rows,
        &inserts,
    );
    assert_eq!(sqls.len(), 1, "{sqls:?}");
    assert!(
        sqls[0].contains("INSERT INTO `db`.`users` (`name`, `note`)"),
        "{}",
        sqls[0]
    );
    assert!(sqls[0].contains("'鲍勃'"));
    assert!(sqls[0].contains("NULL"));

    let deleted: BTreeSet<usize> = [1].into_iter().collect();
    let dels = build_delete_statements(
        Dialect::Mysql,
        "`",
        &Some("db".into()),
        &None,
        "users",
        &cols,
        &rows,
        &["id".into()],
        &deleted,
    )
    .unwrap();
    assert_eq!(dels, vec!["DELETE FROM `db`.`users` WHERE `id` = '2';"]);
}

#[test]
fn statements_drop_the_qualifier_parts_the_dialect_rejects() {
    let cols = vec![ColumnMeta {
        name: "id".into(),
        ..Default::default()
    }];
    let rows = vec![vec![Some("2".into())]];
    let deleted: BTreeSet<usize> = [0].into_iter().collect();
    let catalog = Some("sales".into());
    let schema = Some("public".into());
    // PostgreSQL 只接受 schema.table
    let dels = build_delete_statements(
        Dialect::Postgres,
        "\"",
        &catalog,
        &schema,
        "users",
        &cols,
        &rows,
        &["id".into()],
        &deleted,
    )
    .unwrap();
    assert_eq!(
        dels,
        vec!["DELETE FROM \"public\".\"users\" WHERE \"id\" = '2';"]
    );
    // MySQL 的 schema 与 catalog 是同一个库
    let dels = build_delete_statements(
        Dialect::Mysql,
        "`",
        &catalog,
        &schema,
        "users",
        &cols,
        &rows,
        &["id".into()],
        &deleted,
    )
    .unwrap();
    assert_eq!(dels, vec!["DELETE FROM `sales`.`users` WHERE `id` = '2';"]);
    // SQL Server 保留三段式
    let dels = build_delete_statements(
        Dialect::SqlServer,
        "\"",
        &catalog,
        &schema,
        "users",
        &cols,
        &rows,
        &["id".into()],
        &deleted,
    )
    .unwrap();
    assert_eq!(
        dels,
        vec!["DELETE FROM \"sales\".\"public\".\"users\" WHERE \"id\" = '2';"]
    );
}

#[test]
fn delete_without_primary_key_uses_all_columns() {
    let cols = vec![ColumnMeta {
        name: "name".into(),
        ..Default::default()
    }];
    let rows = vec![vec![Some("Alice".into())]];
    let deleted: BTreeSet<usize> = [0].into_iter().collect();
    let dels = build_delete_statements(
        Dialect::Postgres,
        "\"",
        &None,
        &None,
        "t",
        &cols,
        &rows,
        &[],
        &deleted,
    )
    .unwrap();
    assert_eq!(dels, vec!["DELETE FROM \"t\" WHERE \"name\" = 'Alice';"]);
}

/// 缺陷 1(a)：LOB / 长文本列与带截断标记的值都不能进 WHERE，否则会静默命中 0 行或多行。
#[test]
fn refuses_where_on_lob_or_truncated_columns() {
    let deleted: BTreeSet<usize> = [0].into_iter().collect();
    let rows = vec![vec![Some("0x0102".into())]];
    let mut drafts = BTreeMap::new();
    drafts.insert((0, 0), Some("x".into()));

    // 主键是 BLOB：Java formatValue 只取前 64 字节，WHERE 永远匹配不上。
    let blob = vec![ColumnMeta {
        name: "id".into(),
        type_name: "BLOB".into(),
        jdbc_type: 2004,
        ..Default::default()
    }];
    assert!(
        build_update_statements(
            Dialect::Postgres,
            "\"",
            &None,
            &None,
            "t",
            &blob,
            &rows,
            &["id".into()],
            &drafts
        )
        .is_err(),
        "LOB 主键必须拒绝生成 UPDATE"
    );
    assert!(
        build_delete_statements(
            Dialect::Postgres,
            "\"",
            &None,
            &None,
            "t",
            &blob,
            &rows,
            &["id".into()],
            &deleted
        )
        .is_err(),
        "LOB 主键必须拒绝生成 DELETE"
    );

    // 无主键时全部列进 WHERE，类型名带 TEXT 的列同样不可用。
    let text = vec![ColumnMeta {
        name: "note".into(),
        type_name: "longtext".into(),
        ..Default::default()
    }];
    assert!(
        build_delete_statements(
            Dialect::Mysql,
            "`",
            &None,
            &None,
            "t",
            &text,
            &rows,
            &[],
            &deleted
        )
        .is_err(),
        "TEXT 列必须拒绝生成 DELETE"
    );

    // 驱动返回的其他截断形式：值以 … 结尾。
    let plain = vec![ColumnMeta {
        name: "id".into(),
        type_name: "VARCHAR".into(),
        ..Default::default()
    }];
    let truncated = vec![vec![Some("abcdef…".into())]];
    assert!(
        build_delete_statements(
            Dialect::Postgres,
            "\"",
            &None,
            &None,
            "t",
            &plain,
            &truncated,
            &["id".into()],
            &deleted
        )
        .is_err(),
        "带截断标记的值必须拒绝生成 DELETE"
    );
    // 同一个列类型，值没有截断标记时照常生成。
    let intact = vec![vec![Some("abcdef".into())]];
    assert!(
        build_delete_statements(
            Dialect::Postgres,
            "\"",
            &None,
            &None,
            "t",
            &plain,
            &intact,
            &["id".into()],
            &deleted
        )
        .is_ok(),
        "普通列不应被误判"
    );
}

/// 缺陷 1(b)：主键列名大小写不敏感、`name` 为空时回退 `label`；匹配不到时拒绝生成语句。
#[test]
fn where_columns_match_pk_case_insensitively_and_fall_back_to_label() {
    let cols = vec![
        ColumnMeta {
            name: "ID".into(),
            ..Default::default()
        },
        ColumnMeta {
            name: String::new(),
            label: "name".into(),
            ..Default::default()
        },
    ];
    assert_eq!(where_columns(&cols, &["id".into()]), vec![0]);
    assert_eq!(where_columns(&cols, &["NAME".into()]), vec![1]);

    let row = vec![Some("1".into()), Some("Alice".into())];
    let mut edits = BTreeMap::new();
    edits.insert(1, Some("Bob".into()));
    let sql = build_update_sql(
        Dialect::Postgres,
        "\"",
        &None,
        &None,
        "t",
        &cols,
        &row,
        &["id".into()],
        &edits,
    )
    .unwrap();
    assert!(sql.contains("WHERE \"ID\" = '1'"), "{sql}");

    // 主键列一个都匹配不到：以前会退化成注释语句（语法错误），现在必须拒绝。
    let rows = vec![row];
    let deleted: BTreeSet<usize> = [0].into_iter().collect();
    let refused = build_delete_statements(
        Dialect::Postgres,
        "\"",
        &None,
        &None,
        "t",
        &cols,
        &rows,
        &["missing".into()],
        &deleted,
    );
    assert!(refused.is_err(), "空 WHERE 必须拒绝生成语句: {refused:?}");
}

/// 缺陷 1(c)：网格保存的每条语句必须恰好影响 1 行，否则不能再提示成功。
#[test]
fn grid_save_requires_exactly_one_row_per_statement() {
    let block = |update_count: i64| ResultSetBlock {
        update_count,
        ..Default::default()
    };
    assert!(verify_mutation_row_counts(&[block(1), block(1)]).is_ok());
    assert!(
        verify_mutation_row_counts(&[block(1), block(0)]).is_err(),
        "有一条语句影响 0 行时不能提示成功"
    );
    assert!(
        verify_mutation_row_counts(&[block(2)]).is_err(),
        "有一条语句影响 2 行时不能提示成功"
    );
    // 桥接端没有返回任何语句块时同样无法确认成功。
    assert!(verify_mutation_row_counts(&[]).is_err());
    // 驱动没有返回计数（-1 / SUCCESS_NO_INFO）时不能当作 0 行失败。
    assert!(verify_mutation_row_counts(&[block(-1), block(1)]).is_ok());
    assert!(verify_mutation_row_counts(&[block(-2)]).is_ok());
}

#[test]
fn next_cell_moves_with_enter_and_tab() {
    // Enter down, Shift+Enter up, Tab right and wrapping to the next row.
    assert_eq!(next_cell(0, 1, 3, 4, true, false, false), Some((1, 1)));
    assert_eq!(next_cell(0, 1, 3, 4, true, false, true), None);
    assert_eq!(next_cell(1, 3, 3, 4, false, true, false), Some((2, 0)));
    assert_eq!(next_cell(1, 0, 3, 4, false, true, true), Some((0, 3)));
    assert_eq!(next_cell(2, 1, 3, 4, true, false, false), None);
}

#[test]
fn cell_actions_revert_null_and_empty() {
    let block = ResultSetBlock {
        columns: vec![ColumnMeta {
            name: "a".into(),
            ..Default::default()
        }],
        rows: vec![vec![None]],
        ..Default::default()
    };
    let mut drafts = BTreeMap::new();
    let mut inserts = BTreeMap::new();
    // Explicit NULL on a row that was already NULL leaves no draft behind.
    apply_cell_action(CellAction::Null, (0, 0), &block, &mut drafts, &mut inserts);
    assert!(drafts.is_empty());
    apply_cell_action(CellAction::Empty, (0, 0), &block, &mut drafts, &mut inserts);
    assert_eq!(drafts.get(&(0, 0)), Some(&Some(String::new())));
    apply_cell_action(
        CellAction::Revert,
        (0, 0),
        &block,
        &mut drafts,
        &mut inserts,
    );
    assert!(drafts.is_empty());
    // New rows keep an explicit NULL so INSERT can emit it.
    apply_cell_action(CellAction::Null, (1, 0), &block, &mut drafts, &mut inserts);
    assert_eq!(inserts.get(&(0, 0)), Some(&None));
}

#[test]
fn sorts_numerically_and_puts_nulls_last() {
    let block = ResultSetBlock {
        columns: vec![ColumnMeta {
            name: "n".into(),
            ..Default::default()
        }],
        rows: vec![vec![None], vec![Some("10".into())], vec![Some("2".into())]],
        ..Default::default()
    };
    assert_eq!(row_order(&block, None), vec![0, 1, 2]);
    let asc = row_order(&block, Some(Sort::ascending(0)));
    assert_eq!(asc, vec![2, 1, 0]);
    let desc = row_order(&block, Some(Sort::descending(0)));
    assert_eq!(desc, vec![0, 1, 2]);
}

#[test]
fn deleting_rows_updates_drafts_and_new_row_indices() {
    let mut drafts = BTreeMap::new();
    drafts.insert((0, 0), Some("y".into()));
    drafts.insert((1, 0), Some("x".into()));
    let mut new_rows = vec![vec![None], vec![None], vec![None]];
    let mut inserts = BTreeMap::new();
    inserts.insert((0, 0), Some("a".into()));
    inserts.insert((2, 0), Some("c".into()));
    let mut deleted = BTreeSet::new();
    let mut history = Vec::new();

    // 删除已有行：该行草稿移除，其余草稿保留，并记入撤销栈。
    delete_row(
        GridRow::Existing(1),
        &mut drafts,
        &mut new_rows,
        &mut inserts,
        &mut deleted,
        &mut history,
    );
    assert_eq!(deleted, [1].into_iter().collect());
    assert_eq!(history, vec![1]);
    assert!(!drafts.contains_key(&(1, 0)));
    assert!(drafts.contains_key(&(0, 0)));
    assert_eq!(new_rows.len(), 3);

    // 删除新增行：后续新增行的草稿索引整体前移。
    delete_row(
        GridRow::New(0),
        &mut drafts,
        &mut new_rows,
        &mut inserts,
        &mut deleted,
        &mut history,
    );
    assert_eq!(new_rows.len(), 2);
    assert!(!inserts.contains_key(&(0, 0)));
    assert_eq!(inserts.get(&(1, 0)), Some(&Some("c".into())));
}

#[test]
fn deleting_selected_rows_reports_them_for_undo() {
    let mut drafts = BTreeMap::new();
    drafts.insert((0, 0), Some("a".into()));
    let mut new_rows = vec![vec![None], vec![None], vec![None]];
    let mut inserts = BTreeMap::new();
    inserts.insert((2, 0), Some("c".into()));
    let mut deleted = BTreeSet::new();
    let mut history = Vec::new();

    // 同时删除两行已有行和两行新增行：新增行按下标倒序删除，剩余草稿仍指向正确行。
    delete_rows(
        vec![
            GridRow::Existing(0),
            GridRow::Existing(2),
            GridRow::New(0),
            GridRow::New(1),
        ],
        &mut drafts,
        &mut new_rows,
        &mut inserts,
        &mut deleted,
        &mut history,
    );
    assert_eq!(deleted, [0, 2].into_iter().collect());
    assert_eq!(history, vec![0, 2]);
    assert_eq!(new_rows.len(), 1);
    assert!(!drafts.contains_key(&(0, 0)));
    assert_eq!(inserts.get(&(0, 0)), Some(&Some("c".into())));

    // 撤销栈按后进先出逐行恢复。
    while let Some(actual) = history.pop() {
        assert!(deleted.remove(&actual));
    }
    assert!(deleted.is_empty());
}
