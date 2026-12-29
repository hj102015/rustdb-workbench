//! util 的单元测试。

use super::*;

use crate::bridge::protocol::ResultSetBlock;
use crate::dialect::Dialect;
use crate::model::ColumnEditor;

#[test]
fn quotes_identifiers_per_dialect() {
    assert_eq!(quote_ident("usr", "\""), "\"usr\"");
    assert_eq!(quote_ident("a\"b", "\""), "\"a\"\"b\"");
    assert_eq!(quote_ident("usr", "`"), "`usr`");
    // `[` 开、`]` 闭，内部 `]` 需要双写
    assert_eq!(quote_ident("usr", "["), "[usr]");
    assert_eq!(quote_ident("a]b", "["), "[a]]b]");
}

#[test]
fn csv_export_neutralises_formula_cells() {
    let block: ResultSetBlock = serde_json::from_value(serde_json::json!({
        "columns": [{ "name": "a" }, { "name": "b" }, { "name": "c" }],
        "rows": [
            ["=1+1", "-5", "@cmd"],
            ["-1+cmd|' /C calc'!A0", "+3", "plain"]
        ]
    }))
    .unwrap();
    let path = std::env::temp_dir().join(format!("rustdb-csv-{}.csv", std::process::id()));
    export_csv(&block, &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let body = text.trim_start_matches('\u{feff}');
    // 公式前加单引号，负数保持原样，普通文本不变。
    assert!(body.contains("'=1+1"), "{body}");
    assert!(body.contains(",-5,"), "{body}");
    assert!(body.contains("'@cmd"), "{body}");
    assert!(body.contains("'-1+cmd"), "{body}");
    assert!(body.contains("'+3"), "{body}");
    assert!(body.contains(",plain"), "{body}");
}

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
fn dollar_quoted_bodies_stay_in_one_statement() {
    let sql = "CREATE FUNCTION f() RETURNS void AS $$ BEGIN PERFORM 1; END $$ LANGUAGE plpgsql;\n\
               SELECT 2;";
    let parts = split_statements(sql);
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert!(parts[0].contains("PERFORM 1; END"));
    assert_eq!(parts[1], "SELECT 2");

    // 带标签的 $body$ 与函数体里的注释都原样保留
    let tagged = "SELECT $tag$ -- not a comment\n a;b $tag$";
    let parts = split_statements(tagged);
    assert_eq!(parts.len(), 1);
    assert!(parts[0].contains("-- not a comment"));
    // 函数体里的关键字不会影响只读判定
    assert!(sql_is_readonly("SELECT $$DROP TABLE t$$"));
}

#[test]
fn mysql_delimiter_directive_switches_separator() {
    let sql = "DELIMITER $$\n\
               CREATE PROCEDURE p() BEGIN SELECT 1; SELECT 2; END$$\n\
               DELIMITER ;\n\
               SELECT 3;";
    let parts = split_statements(sql);
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert!(parts[0].starts_with("CREATE PROCEDURE"));
    assert!(parts[0].contains("SELECT 2;"));
    assert_eq!(parts[1], "SELECT 3");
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
    assert!(!sql_is_readonly("EXPLAIN (ANALYZE, BUFFERS) DELETE FROM t"));
    assert!(!sql_is_readonly("EXPLAIN ANALYSE SELECT 1"));
    assert!(sql_is_readonly("EXPLAIN SELECT * FROM t"));
}

#[test]
fn readonly_check_matches_java_rules_on_dialect_syntax() {
    assert!(!sql_is_readonly("SELECT * INTO t2 FROM t"));
    assert!(!sql_is_readonly("SELECT * FROM t FOR UPDATE"));
    assert!(!sql_is_readonly(
        "WITH x AS (SELECT 1) SELECT * FROM x FOR UPDATE"
    ));
    // `#` is only a comment on MySQL, so the dialect-aware guard is used for these two.
    assert!(sql_is_readonly_for_dialect(
        "# DROP TABLE t\nSELECT 1",
        "mysql"
    ));
    assert!(!sql_is_readonly_for_dialect(
        "# DROP TABLE t\nSELECT 1",
        "postgres"
    ));
    assert!(sql_is_readonly("/* DELETE FROM t */ SELECT 1"));
    assert!(sql_is_readonly("SELECT [DROP], [UPDATE] FROM [INSERT]"));
    assert!(!sql_is_readonly_for_dialect(
        "SELECT 1 # comment\n; DROP TABLE t",
        "mysql"
    ));
    assert!(sql_is_readonly("SELECT `DROP`, \"DELETE\" FROM t"));
    assert_eq!(
        split_statements_for_dialect("SELECT 1 # ;\n; SELECT 2", "mysql").len(),
        2
    );
}

/// `#` must be a line comment for MySQL only: PostgreSQL uses it as bitwise XOR and SQL Server
/// as a temporary-table prefix, so the statements behind it stay visible to the guard.
#[test]
fn hash_comment_depends_on_the_dialect() {
    // MySQL / MariaDB: the rest of the line is a comment.
    assert!(sql_is_readonly_for_dialect("SELECT 1 # c", "mysql"));
    assert!(sql_is_readonly_for_dialect(
        "SELECT 1 # DROP TABLE t",
        "mysql"
    ));
    assert!(sql_is_readonly_for_dialect(
        "# DROP TABLE t\nSELECT 1",
        "mysql"
    ));
    // PostgreSQL: `#` is code, so `DROP TABLE t` is a second statement and never read-only.
    assert!(!sql_is_readonly_for_dialect(
        "SELECT 1 # 1; DROP TABLE t",
        "postgres"
    ));
    assert!(!sql_is_readonly_for_dialect(
        "# DROP TABLE t\nSELECT 1",
        "postgres"
    ));
    // SQL Server temporary tables and the unknown `generic` dialect are code as well.
    assert!(!sql_is_readonly_for_dialect(
        "SELECT 1 # 1; DROP TABLE t",
        "sqlserver"
    ));
    assert!(!sql_is_readonly_for_dialect(
        "SELECT 1 # 1; DROP TABLE t",
        "generic"
    ));
    // No dialect information keeps the conservative default (`#` is code).
    assert!(!sql_is_readonly("SELECT 1 # 1; DROP TABLE t"));
    assert!(!sql_is_readonly("# DROP TABLE t\nSELECT 1"));
    // `--` keeps its existing rule in every dialect.
    assert!(sql_is_readonly_for_dialect(
        "SELECT 1 -- DROP TABLE t",
        "postgres"
    ));
    assert!(sql_is_readonly_for_dialect(
        "SELECT 1 -- DROP TABLE t",
        "mysql"
    ));
    // The dangerous check follows the same dialect rule.
    assert!(!sql_is_dangerous_for_dialect(
        "SELECT 1 # DROP TABLE t",
        "mysql"
    ));
    assert!(sql_is_dangerous_for_dialect(
        "SELECT 1 # 1; DROP TABLE t",
        "postgres"
    ));
}

#[test]
fn mysql_executable_comments_are_scanned_as_code() {
    // MySQL runs the body of `/*! ... */`, so a write hidden there must not pass.
    assert!(!sql_is_readonly("/*!50000 DELETE FROM t */"));
    assert!(!sql_is_readonly("/*! DELETE FROM t */"));
    assert!(!sql_is_readonly("/*M!100100 DELETE FROM t */"));
    assert!(!sql_is_readonly("SELECT 1 /*!50000 ; DROP TABLE t */"));
    assert!(sql_is_readonly("SELECT 1 /*!50000 , 2 AS b */"));
    assert!(sql_is_readonly("SELECT 1 /* plain comment with DELETE */"));
    assert!(sql_is_dangerous("/*!50000 DROP TABLE t */"));
    // The comment survives stripping so the server still executes what the user wrote.
    assert!(strip_comments("SELECT 1 /*!50000 , 2 */").contains("/*!50000"));
}

#[test]
fn double_dash_needs_whitespace_to_start_a_comment() {
    // MySQL only treats `--` as a comment when whitespace follows it.
    assert!(sql_is_readonly("SELECT 1 -- DROP TABLE t"));
    assert!(sql_is_readonly("SELECT 1 --"));
    assert!(sql_is_readonly("SELECT 1--1"));
    assert!(!sql_is_readonly("SELECT 1--x; DROP TABLE t"));
}

#[test]
fn explain_analyze_of_a_write_is_dangerous() {
    assert!(sql_is_dangerous("EXPLAIN ANALYZE DELETE FROM t"));
    assert!(sql_is_dangerous("EXPLAIN (ANALYZE) UPDATE t SET a = 1"));
    assert!(!sql_is_dangerous("EXPLAIN ANALYZE SELECT 1"));
    assert!(!sql_is_dangerous("EXPLAIN DELETE FROM t"));
}

#[test]
fn statement_at_resolves_repeated_text_to_the_caret() {
    let sql = "SELECT 1;\nDELETE FROM t;\nSELECT 1;";
    // The caret in the third statement must not resolve to the first `SELECT 1`.
    assert_eq!(statement_at(sql, 26..26), "SELECT 1");
    assert_eq!(statement_at(sql, 11..11), "DELETE FROM t");
    assert_eq!(statement_at(sql, 0..0), "SELECT 1");
    // A selection still wins over the caret.
    assert_eq!(statement_at(sql, 0..8), "SELECT 1");
}

#[test]
fn formats_keywords_without_touching_strings() {
    assert_eq!(
        format_sql("select 'select' from t"),
        "SELECT 'select' FROM t"
    );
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
    let add = alter_add_column(Dialect::Mysql, &cat, &None, "sys_user", "`", &col);
    assert_eq!(
        add,
        "ALTER TABLE `qiluoopen`.`sys_user` ADD COLUMN `nick_name` VARCHAR(64) NOT NULL DEFAULT 'anon' COMMENT '昵称';"
    );
    let modify = alter_modify_column(Dialect::Postgres, &cat, &None, "sys_user", "\"", &col);
    assert!(modify.contains("ALTER COLUMN \"nick_name\" TYPE VARCHAR(64)"));
    assert!(modify.contains("SET NOT NULL"));
    assert!(modify.contains("SET DEFAULT 'anon'"));
    let drop = alter_drop_column(Dialect::Mysql, &cat, &None, "sys_user", "`", "nick_name");
    assert_eq!(
        drop,
        "ALTER TABLE `qiluoopen`.`sys_user` DROP COLUMN `nick_name`;"
    );
    let rename = rename_table_sql(Dialect::Mysql, &cat, &None, "sys_user", "`", "new_user");
    assert_eq!(
        rename,
        "RENAME TABLE `qiluoopen`.`sys_user` TO `qiluoopen`.`new_user`;"
    );
    let mut pk = col.clone();
    pk.name = "id".into();
    pk.type_name = "BIGINT".into();
    pk.primary_key = true;
    pk.remark.clear();
    pk.default_value.clear();
    let create = create_table_sql(Dialect::Mysql, &cat, &None, "demo", "`", &[pk, col]);
    assert!(create.starts_with("CREATE TABLE `qiluoopen`.`demo` ("));
    assert!(create.contains("PRIMARY KEY (`id`)"));
    assert!(create.contains("COMMENT '昵称'"));
}

#[test]
fn drops_the_qualifier_parts_a_dialect_rejects() {
    let cat = Some("sales".into());
    let sch = Some("public".into());
    // PostgreSQL / Oracle / 达梦 / DB2 只接受 schema.table
    for d in [
        Dialect::Postgres,
        Dialect::Oracle,
        Dialect::Dameng,
        Dialect::Db2,
    ] {
        assert_eq!(
            qualified_ident(d, &cat, &sch, "orders", "\""),
            "\"public\".\"orders\""
        );
    }
    // MySQL 系列的 schema 与 catalog 是同一个库，两段都拼会得到非法的 db.db.table
    assert_eq!(
        qualified_ident(Dialect::Mysql, &cat, &sch, "orders", "`"),
        "`sales`.`orders`"
    );
    // SQL Server / H2 / 未知驱动保留三段式
    for d in [Dialect::SqlServer, Dialect::H2, Dialect::Generic] {
        assert_eq!(
            qualified_ident(d, &cat, &sch, "orders", "\""),
            "\"sales\".\"public\".\"orders\""
        );
    }
    // 只有 catalog 的 PG 连接退回裸表名，交给 search_path 解析
    assert_eq!(
        qualified_ident(Dialect::Postgres, &cat, &None, "orders", "\""),
        "\"orders\""
    );
    // 空字符串等价于没有该限定段
    assert_eq!(
        qualified_ident(
            Dialect::Postgres,
            &Some(String::new()),
            &sch,
            "orders",
            "\""
        ),
        "\"public\".\"orders\""
    );
    // 非 MySQL 方言的 RENAME TO 只接受非限定新名
    assert_eq!(
        rename_table_sql(Dialect::Postgres, &cat, &sch, "orders", "\"", "orders2"),
        "ALTER TABLE \"public\".\"orders\" RENAME TO \"orders2\";"
    );
    assert_eq!(
        rename_table_sql(Dialect::Oracle, &cat, &sch, "orders", "\"", "orders2"),
        "ALTER TABLE \"public\".\"orders\" RENAME TO \"orders2\";"
    );
}
