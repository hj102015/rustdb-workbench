//! util 的单元测试。

use super::*;

use crate::model::ColumnEditor;

#[test]
fn open_url_rejects_non_http_links() {
    assert!(open_url("file:///etc/passwd").is_err());
    assert!(open_url("https://example.com\" & calc").is_err());
}

#[test]
fn splits_statements_with_quotes_and_comments() {
    let sql = "SELECT ';' AS a; -- SELECT 2;\n /* ; */ UPDATE t SET a='x;y';";
    let parts = split_statements(sql);
    assert_eq!(parts.len(), 2);
    assert!(parts[0].starts_with("SELECT"));
    assert!(parts[1].starts_with("UPDATE"));
}

#[test]
fn detects_readonly_and_dangerous() {
    assert!(sql_is_readonly("  -- comment\n SELECT * FROM t"));
    assert!(!sql_is_readonly("DELETE FROM t"));
    assert!(sql_is_dangerous("DROP TABLE t"));
    assert!(sql_is_dangerous("DELETE FROM t"));
    assert!(sql_is_dangerous("DELETE FROM t WHERE id = 1"));
    assert!(!sql_is_dangerous("SELECT * FROM t"));
}

#[test]
fn readonly_check_covers_every_statement() {
    // A write hidden behind a leading SELECT must not pass the read-only guard.
    assert!(!sql_is_readonly("SELECT 1; DROP TABLE t;"));
    assert!(!sql_is_readonly("SELECT 1;\nDELETE FROM t"));
    assert!(sql_is_readonly("SELECT 1; SELECT 2;"));
    // Keywords inside literals and comments are not statements.
    assert!(sql_is_readonly("SELECT 'DROP TABLE t' AS note"));
    assert!(sql_is_readonly("-- DELETE FROM t\nSELECT 1"));
}

#[test]
fn readonly_check_handles_with_and_explain_analyze() {
    assert!(sql_is_readonly("WITH x AS (SELECT 1) SELECT * FROM x"));
    assert!(!sql_is_readonly("WITH x AS (SELECT 1) DELETE FROM t"));
    assert!(!sql_is_readonly("EXPLAIN ANALYZE DELETE FROM t"));
    assert!(sql_is_readonly("EXPLAIN SELECT * FROM t"));
}

#[test]
fn formats_keywords_without_touching_strings() {
    assert_eq!(format_sql("select 'select' from t"), "SELECT 'select' FROM t");
}

#[test]
fn generates_dialect_aware_schema_changes() {
    let col = ColumnEditor {
        mode: crate::model::ColumnEditMode::Add,
        name: "nick_name".into(),
        type_name: "VARCHAR(64)".into(),
        type_idx: 0,
        nullable: false,
        primary_key: false,
        default_value: "anon".into(),
        remark: "昵称".into(),
    };
    let cat = Some("qiluoopen".into());
    let add = alter_add_column(&cat, &None, "sys_user", "`", true, &col);
    assert_eq!(
        add,
        "ALTER TABLE `qiluoopen`.`sys_user` ADD COLUMN `nick_name` VARCHAR(64) NOT NULL DEFAULT 'anon' COMMENT '昵称';"
    );
    let modify = alter_modify_column(&cat, &None, "sys_user", "\"", false, &col);
    assert!(modify.contains("ALTER COLUMN \"nick_name\" TYPE VARCHAR(64)"));
    assert!(modify.contains("SET NOT NULL"));
    assert!(modify.contains("SET DEFAULT 'anon'"));
    let drop = alter_drop_column(&cat, &None, "sys_user", "`", "nick_name");
    assert_eq!(drop, "ALTER TABLE `qiluoopen`.`sys_user` DROP COLUMN `nick_name`;");
    let rename = rename_table_sql(&cat, &None, "sys_user", "`", true, "new_user");
    assert_eq!(rename, "RENAME TABLE `qiluoopen`.`sys_user` TO `qiluoopen`.`new_user`;");
    let mut pk = col.clone();
    pk.name = "id".into();
    pk.type_name = "BIGINT".into();
    pk.primary_key = true;
    pk.remark.clear();
    pk.default_value.clear();
    let create = create_table_sql(&cat, &None, "demo", "`", true, &[pk, col]);
    assert!(create.starts_with("CREATE TABLE `qiluoopen`.`demo` ("));
    assert!(create.contains("PRIMARY KEY (`id`)"));
    assert!(create.contains("COMMENT '昵称'"));
}
