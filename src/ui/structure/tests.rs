//! 表设计器的单元测试。

use super::design::*;

use crate::bridge::protocol::ColumnInfo;
use crate::model::ColumnEditor;
use crate::util::format_type;

#[test]
fn formats_column_type() {
    use crate::bridge::protocol::ColumnInfo;
    let c = ColumnInfo {
        type_name: "VARCHAR".into(),
        size: 64,
        ..Default::default()
    };
    assert_eq!(format_type(&c), "VARCHAR(64)");
    let d = ColumnInfo {
        type_name: "DECIMAL".into(),
        size: 10,
        decimal_digits: 2,
        ..Default::default()
    };
    assert_eq!(format_type(&d), "DECIMAL(10,2)");
}

#[test]
fn design_changes_generate_add_modify_and_drop() {
    let mut old = ColumnEditor::from_column(&ColumnInfo {
        name: "name".into(),
        type_name: "VARCHAR".into(),
        size: 32,
        nullable: true,
        ..Default::default()
    });
    old.type_idx = 0;
    let mut dropped = old.clone();
    dropped.name = "legacy".into();
    dropped.type_name = "INT".into();
    let mut modified = old.clone();
    modified.type_name = "VARCHAR(128)".into();
    let mut added = new_column(0);
    added.name = "note".into();
    added.type_name = "TEXT".into();

    let stmts = build_design_changes(
        &[old, dropped],
        &[modified, added],
        crate::dialect::Dialect::Mysql,
        &Some("db".into()),
        &None,
        "t",
        "`",
    );
    assert_eq!(stmts.len(), 3, "drop, modify, add: {stmts:?}");
    assert!(stmts.iter().any(|s| s.contains("DROP COLUMN `legacy`")));
    assert!(
        stmts
            .iter()
            .any(|s| s.contains("MODIFY COLUMN `name` VARCHAR(128)"))
    );
    assert!(stmts.iter().any(|s| s.contains("ADD COLUMN `note` TEXT")));
}

#[test]
fn existing_column_type_is_not_custom_and_selection_changes_ddl() {
    let mut col = ColumnEditor::from_column(&ColumnInfo {
        name: "nick_name".into(),
        type_name: "VARCHAR".into(),
        size: 30,
        ..Default::default()
    });
    let mut opts = type_options(true, Some(&col.type_name));
    col.type_idx = type_index_for(&col.type_name, &opts);
    assert_eq!(opts[col.type_idx].1, "VARCHAR(30)");

    // Selecting a preset immediately updates the column type.
    let varchar64 = type_index_for("VARCHAR(64)", &opts);
    col.type_idx = varchar64;
    sync_type_from_index(&mut col, &opts);
    assert_eq!(col.type_name, "VARCHAR(64)");

    // A custom type stays intact across re-derived options.
    opts = type_options(true, Some("NUMERIC(12,4)"));
    let mut custom = ColumnEditor::from_column(&ColumnInfo {
        name: "amount".into(),
        type_name: "NUMERIC".into(),
        size: 12,
        decimal_digits: 4,
        ..Default::default()
    });
    custom.type_idx = type_index_for("NUMERIC(12,4)", &opts);
    sync_type_from_index(&mut custom, &opts);
    assert_eq!(custom.type_name, "NUMERIC(12,4)");
    // Selecting a preset still overrides the custom type.
    custom.type_idx = type_index_for("DECIMAL(10,2)", &opts);
    sync_type_from_index(&mut custom, &opts);
    assert_eq!(custom.type_name, "DECIMAL(10,2)");

    let stmts = build_design_changes(
        std::slice::from_ref(&ColumnEditor::from_column(&ColumnInfo {
            name: "nick_name".into(),
            type_name: "VARCHAR".into(),
            size: 30,
            ..Default::default()
        })),
        std::slice::from_ref(&col),
        crate::dialect::Dialect::Mysql,
        &Some("db".into()),
        &None,
        "sys_user",
        "`",
    );
    assert!(
        stmts
            .iter()
            .any(|s| s.contains("MODIFY COLUMN `nick_name` VARCHAR(64)"))
    );
}
