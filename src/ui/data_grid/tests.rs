//! 数据网格 SQL 生成的单元测试。

use super::*;
use super::sql::*;

use crate::dialect::Dialect;

#[test]
fn builds_reviewable_update() {
    let cols = vec![
        ColumnMeta { name: "id".into(), ..Default::default() },
        ColumnMeta { name: "name".into(), ..Default::default() },
    ];
    let row = vec![Some("1".into()), Some("Alice".into())];
    let mut edits = BTreeMap::new();
    edits.insert(1, Some("Bob".into()));
    let sql = build_update_sql(
        Dialect::Postgres, "\"", &None, &Some("public".into()), "users",
        &cols, &row, &["id".into()], &edits,
    );
    assert!(sql.contains("SET \"name\" = 'Bob'"));
    assert!(sql.contains("WHERE \"id\" = '1'"));
}

#[test]
fn builds_update_statements_per_row() {
    let cols = vec![
        ColumnMeta { name: "id".into(), ..Default::default() },
        ColumnMeta { name: "name".into(), ..Default::default() },
    ];
    let rows = vec![
        vec![Some("1".into()), Some("Alice".into())],
        vec![Some("2".into()), Some("Carol".into())],
    ];
    let mut drafts = BTreeMap::new();
    drafts.insert((0, 1), Some("Bob".into()));
    drafts.insert((1, 1), Some("Dave".into()));
    let sqls = build_update_statements(
        Dialect::Postgres, "\"", &None, &None, "users", &cols, &rows, &["id".into()], &drafts,
    );
    assert_eq!(sqls.len(), 2);
    assert!(sqls[0].contains("SET \"name\" = 'Bob'") && sqls[0].contains("\"id\" = '1'"));
    assert!(sqls[1].contains("SET \"name\" = 'Dave'") && sqls[1].contains("\"id\" = '2'"));
}

#[test]
fn builds_inserts_and_deletes() {
    let cols = vec![
        ColumnMeta { name: "id".into(), ..Default::default() },
        ColumnMeta { name: "name".into(), ..Default::default() },
        ColumnMeta { name: "note".into(), ..Default::default() },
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
        Dialect::Mysql, "`", &Some("db".into()), &None, "users", &cols, &new_rows, &inserts,
    );
    assert_eq!(sqls.len(), 1, "{sqls:?}");
    assert!(sqls[0].contains("INSERT INTO `db`.`users` (`name`, `note`)"), "{}", sqls[0]);
    assert!(sqls[0].contains("'鲍勃'"));
    assert!(sqls[0].contains("NULL"));

    let deleted: BTreeSet<usize> = [1].into_iter().collect();
    let dels = build_delete_statements(
        Dialect::Mysql, "`", &Some("db".into()), &None, "users", &cols, &rows, &["id".into()], &deleted,
    );
    assert_eq!(dels, vec!["DELETE FROM `db`.`users` WHERE `id` = '2';"]);
}

#[test]
fn statements_drop_the_qualifier_parts_the_dialect_rejects() {
    let cols = vec![ColumnMeta { name: "id".into(), ..Default::default() }];
    let rows = vec![vec![Some("2".into())]];
    let deleted: BTreeSet<usize> = [0].into_iter().collect();
    let catalog = Some("sales".into());
    let schema = Some("public".into());
    // PostgreSQL 只接受 schema.table
    let dels = build_delete_statements(
        Dialect::Postgres, "\"", &catalog, &schema, "users", &cols, &rows, &["id".into()], &deleted,
    );
    assert_eq!(dels, vec!["DELETE FROM \"public\".\"users\" WHERE \"id\" = '2';"]);
    // MySQL 的 schema 与 catalog 是同一个库
    let dels = build_delete_statements(
        Dialect::Mysql, "`", &catalog, &schema, "users", &cols, &rows, &["id".into()], &deleted,
    );
    assert_eq!(dels, vec!["DELETE FROM `sales`.`users` WHERE `id` = '2';"]);
    // SQL Server 保留三段式
    let dels = build_delete_statements(
        Dialect::SqlServer, "\"", &catalog, &schema, "users", &cols, &rows, &["id".into()], &deleted,
    );
    assert_eq!(dels, vec!["DELETE FROM \"sales\".\"public\".\"users\" WHERE \"id\" = '2';"]);
}

#[test]
fn delete_without_primary_key_uses_all_columns() {
    let cols = vec![ColumnMeta { name: "name".into(), ..Default::default() }];
    let rows = vec![vec![Some("Alice".into())]];
    let deleted: BTreeSet<usize> = [0].into_iter().collect();
    let dels = build_delete_statements(
        Dialect::Postgres, "\"", &None, &None, "t", &cols, &rows, &[], &deleted,
    );
    assert_eq!(dels, vec!["DELETE FROM \"t\" WHERE \"name\" = 'Alice';"]);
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
        columns: vec![ColumnMeta { name: "a".into(), ..Default::default() }],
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
    apply_cell_action(CellAction::Revert, (0, 0), &block, &mut drafts, &mut inserts);
    assert!(drafts.is_empty());
    // New rows keep an explicit NULL so INSERT can emit it.
    apply_cell_action(CellAction::Null, (1, 0), &block, &mut drafts, &mut inserts);
    assert_eq!(inserts.get(&(0, 0)), Some(&None));
}

#[test]
fn sorts_numerically_and_puts_nulls_last() {
    let block = ResultSetBlock {
        columns: vec![ColumnMeta { name: "n".into(), ..Default::default() }],
        rows: vec![
            vec![None],
            vec![Some("10".into())],
            vec![Some("2".into())],
        ],
        ..Default::default()
    };
    assert_eq!(row_order(&block, None), vec![0, 1, 2]);
    let asc = row_order(&block, Some(Sort::ascending(0)));
    assert_eq!(asc, vec![2, 1, 0]);
    let desc = row_order(&block, Some(Sort::descending(0)));
    assert_eq!(desc, vec![0, 1, 2]);
}
