//! DDL 生成：标识符转义、列定义与建表 / 改表语句。

use crate::bridge::protocol::ColumnInfo;
use crate::dialect::Dialect;
use crate::model::ColumnEditor;

/// Formats a JDBC column's type with size/precision when available.
pub fn format_type(c: &ColumnInfo) -> String {
    let upper = c.type_name.to_ascii_uppercase();
    if c.size > 0 {
        if c.decimal_digits > 0 && !upper.contains("CHAR") {
            return format!("{}({},{})", c.type_name, c.size, c.decimal_digits);
        }
        return format!("{}({})", c.type_name, c.size);
    }
    c.type_name.clone()
}

/// 用连接自己的引用符包裹标识符。`[` 是开闭不同的引用符（SQL Server 风格），
/// 必须用 `]` 收尾，否则会生成 `[name[` 这种非法标识符。
pub fn quote_ident(name: &str, q: &str) -> String {
    let close = if q == "[" { "]" } else { q };
    format!(
        "{q}{}{close}",
        name.replace(close, &format!("{close}{close}"))
    )
}

/// 字符串字面量。MySQL / MariaDB 默认 sql_mode 把反斜杠当转义符，`\'` 会被解析成字面引号，
/// 从而提前闭合字面量并改变语句语义，所以 MySQL 方言必须先双写反斜杠。
pub fn sql_literal(value: &str, mysql: bool) -> String {
    let escaped = if mysql {
        value.replace('\\', "\\\\")
    } else {
        value.to_string()
    };
    format!("'{}'", escaped.replace('\'', "''"))
}

/// Picks the qualifier parts a dialect actually accepts for `catalog.schema.table`.
///
/// PostgreSQL / Oracle / 达梦 / DB2 只认 `schema.table`；MySQL 系列的 schema 与 catalog
/// 是同一个库，两段都拼会得到非法的 `db.db.table`；SQL Server / H2 保留三段式。
pub fn qualifier_parts<'a>(
    dialect: Dialect,
    catalog: &'a Option<String>,
    schema: &'a Option<String>,
) -> (Option<&'a str>, Option<&'a str>) {
    let cat = catalog.as_deref().filter(|s| !s.is_empty());
    let sch = schema.as_deref().filter(|s| !s.is_empty());
    match (cat, sch) {
        (Some(c), Some(s)) => {
            if !dialect.qualifies_with_catalog() {
                (None, Some(s))
            } else if dialect.schema_duplicates_catalog() {
                (Some(c), None)
            } else {
                (Some(c), Some(s))
            }
        }
        (Some(c), None) if dialect.qualifies_with_catalog() => (Some(c), None),
        // 只带 catalog 的 PG / Oracle 连接只能退回裸表名，靠 search_path / 当前 schema 解析。
        (Some(_), None) => (None, None),
        (None, sch) => (None, sch),
    }
}

pub fn qualified_ident(
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    q: &str,
) -> String {
    let (cat, sch) = qualifier_parts(dialect, catalog, schema);
    let mut out = String::new();
    if let Some(c) = cat {
        out.push_str(&quote_ident(c, q));
        out.push('.');
    }
    if let Some(s) = sch {
        out.push_str(&quote_ident(s, q));
        out.push('.');
    }
    out.push_str(&quote_ident(table, q));
    out
}

/// Builds a column definition (with or without the column name) for DDL statements.
pub fn column_definition(col: &ColumnEditor, q: &str, mysql: bool, with_name: bool) -> String {
    let mut parts = Vec::new();
    if with_name {
        parts.push(quote_ident(col.name.trim(), q));
    }
    let ty = col.type_name.trim();
    parts.push(if ty.is_empty() {
        "VARCHAR(255)".to_string()
    } else {
        ty.to_string()
    });
    if !col.nullable || col.primary_key {
        parts.push("NOT NULL".into());
    }
    let default = col.default_value.trim();
    if !default.is_empty() {
        if default.eq_ignore_ascii_case("NULL") {
            parts.push("DEFAULT NULL".into());
        } else if mysql && default.eq_ignore_ascii_case("CURRENT_TIMESTAMP") {
            parts.push("DEFAULT CURRENT_TIMESTAMP".into());
        } else if mysql && default.starts_with('(') && default.ends_with(')') {
            parts.push(format!("DEFAULT {default}"));
        } else {
            parts.push(format!("DEFAULT {}", sql_literal(default, mysql)));
        }
    }
    if mysql && !col.remark.trim().is_empty() {
        parts.push(format!("COMMENT {}", sql_literal(col.remark.trim(), mysql)));
    }
    parts.join(" ")
}

pub fn alter_add_column(
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    q: &str,
    col: &ColumnEditor,
) -> String {
    format!(
        "ALTER TABLE {} ADD COLUMN {};",
        qualified_ident(dialect, catalog, schema, table, q),
        column_definition(col, q, dialect.uses_mysql_alter(), true)
    )
}

pub fn alter_modify_column(
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    q: &str,
    col: &ColumnEditor,
) -> String {
    let mysql = dialect.uses_mysql_alter();
    let full = qualified_ident(dialect, catalog, schema, table, q);
    if mysql {
        return format!(
            "ALTER TABLE {full} MODIFY COLUMN {};",
            column_definition(col, q, mysql, true)
        );
    }
    // Standard SQL / PostgreSQL splits type, nullability and default into separate clauses.
    let ty = if col.type_name.trim().is_empty() {
        "VARCHAR(255)"
    } else {
        col.type_name.trim()
    };
    let mut stmts = vec![format!(
        "ALTER TABLE {full} ALTER COLUMN {} TYPE {ty};",
        quote_ident(col.name.trim(), q)
    )];
    stmts.push(format!(
        "ALTER TABLE {full} ALTER COLUMN {} {} NOT NULL;",
        quote_ident(col.name.trim(), q),
        if col.nullable { "DROP" } else { "SET" }
    ));
    let default = col.default_value.trim();
    if default.is_empty() || default.eq_ignore_ascii_case("NULL") {
        stmts.push(format!(
            "ALTER TABLE {full} ALTER COLUMN {} DROP DEFAULT;",
            quote_ident(col.name.trim(), q)
        ));
    } else {
        stmts.push(format!(
            "ALTER TABLE {full} ALTER COLUMN {} SET DEFAULT {};",
            quote_ident(col.name.trim(), q),
            sql_literal(default, mysql)
        ));
    }
    stmts.join("\n")
}

pub fn alter_drop_column(
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    q: &str,
    column: &str,
) -> String {
    format!(
        "ALTER TABLE {} DROP COLUMN {};",
        qualified_ident(dialect, catalog, schema, table, q),
        quote_ident(column, q)
    )
}

pub fn rename_table_sql(
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    q: &str,
    new_name: &str,
) -> String {
    let old = qualified_ident(dialect, catalog, schema, table, q);
    let new = quote_ident(new_name.trim(), q);
    if dialect.uses_mysql_alter() {
        // RENAME TABLE accepts a qualified target, so keep the new table in the same database.
        let (cat, sch) = qualifier_parts(dialect, catalog, schema);
        let mut target = String::new();
        if let Some(c) = cat {
            target.push_str(&quote_ident(c, q));
            target.push('.');
        }
        if let Some(s) = sch {
            target.push_str(&quote_ident(s, q));
            target.push('.');
        }
        target.push_str(&new);
        format!("RENAME TABLE {old} TO {target};")
    } else {
        // PostgreSQL/Oracle/DB2/SQLite reject a qualified new name; moving schemas uses
        // SET SCHEMA instead, so only the bare identifier belongs after RENAME TO.
        format!("ALTER TABLE {old} RENAME TO {new};")
    }
}

pub fn create_table_sql(
    dialect: Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    q: &str,
    columns: &[ColumnEditor],
) -> String {
    let mysql = dialect.uses_mysql_alter();
    let mut lines = Vec::new();
    for c in columns {
        if c.name.trim().is_empty() {
            continue;
        }
        lines.push(format!("  {}", column_definition(c, q, mysql, true)));
    }
    let pks: Vec<String> = columns
        .iter()
        .filter(|c| c.primary_key && !c.name.trim().is_empty())
        .map(|c| quote_ident(c.name.trim(), q))
        .collect();
    if !pks.is_empty() {
        lines.push(format!("  PRIMARY KEY ({})", pks.join(", ")));
    }
    format!(
        "CREATE TABLE {} (\n{}\n);",
        qualified_ident(dialect, catalog, schema, table, q),
        lines.join(",\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(name: &str, ty: &str, default_value: &str, remark: &str) -> ColumnEditor {
        ColumnEditor {
            mode: crate::model::ColumnEditMode::Add,
            name: name.into(),
            type_name: ty.into(),
            type_idx: 0,
            nullable: true,
            primary_key: false,
            default_value: default_value.into(),
            remark: remark.into(),
        }
    }

    /// 按 MySQL 默认 sql_mode 扫描一个以 `'` 开头的字面量，返回闭合引号之后的剩余文本；
    /// 字面量没有闭合时返回 `None`。
    fn mysql_literal_tail(sql: &str) -> Option<&str> {
        let bytes = sql.as_bytes();
        if bytes.first() != Some(&b'\'') {
            return None;
        }
        let mut i = 1;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b'\'' => {
                    if bytes.get(i + 1) == Some(&b'\'') {
                        i += 2;
                    } else {
                        return Some(&sql[i + 1..]);
                    }
                }
                _ => i += 1,
            }
        }
        None
    }

    #[test]
    fn mysql_literals_double_backslashes() {
        // MySQL 把 `\'` 解析成字面引号，所以反斜杠必须先双写。
        assert_eq!(sql_literal("a\\'", true), "'a\\\\'''");
        // 标准 SQL / PostgreSQL 不把反斜杠当转义符，保持原样。
        assert_eq!(sql_literal("a\\'", false), "'a\\'''");
    }

    /// 缺陷 2：MySQL 方言下 `remark` 为 `a\'` 时生成的 COMMENT 子句不能提前闭合字面量。
    #[test]
    fn mysql_remark_cannot_close_the_comment_literal() {
        let col = column("c", "VARCHAR(20)", "", "a\\'");
        let ddl = column_definition(&col, "`", true, true);
        assert_eq!(ddl, "`c` VARCHAR(20) COMMENT 'a\\\\'''");
        let tail = ddl.split_once("COMMENT ").expect("COMMENT 子句").1;
        assert_eq!(
            mysql_literal_tail(tail),
            Some(""),
            "COMMENT 字面量必须恰好在子句末尾闭合: {ddl}"
        );

        // DEFAULT 走同一条转义路径。
        let with_default = column("c", "VARCHAR(20)", "a\\'", "");
        let ddl = column_definition(&with_default, "`", true, true);
        let tail = ddl.split_once("DEFAULT ").expect("DEFAULT 子句").1;
        assert_eq!(mysql_literal_tail(tail), Some(""), "{ddl}");

        // 非 MySQL 方言不转义反斜杠（PostgreSQL 的 standard_conforming_strings 生效）。
        let pg = alter_modify_column(Dialect::Postgres, &None, &None, "t", "\"", &with_default);
        let tail = pg
            .lines()
            .find_map(|l| l.split_once("SET DEFAULT "))
            .expect("SET DEFAULT 子句")
            .1;
        assert!(tail.starts_with("'a\\''"), "{pg}");
    }
}
