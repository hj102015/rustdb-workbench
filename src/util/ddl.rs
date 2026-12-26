//! DDL 生成：标识符转义、列定义与建表 / 改表语句。

use crate::bridge::protocol::ColumnInfo;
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
    format!("{q}{}{close}", name.replace(close, &format!("{close}{close}")))
}

pub fn sql_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub fn qualified_ident(catalog: &Option<String>, schema: &Option<String>, table: &str, q: &str) -> String {
    let mut out = String::new();
    if let Some(c) = catalog.as_deref().filter(|s| !s.is_empty()) {
        out.push_str(&quote_ident(c, q));
        out.push('.');
    }
    if let Some(s) = schema.as_deref().filter(|s| !s.is_empty()) {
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
    parts.push(if ty.is_empty() { "VARCHAR(255)".to_string() } else { ty.to_string() });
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
            parts.push(format!("DEFAULT {}", sql_literal(default)));
        }
    }
    if mysql && !col.remark.trim().is_empty() {
        parts.push(format!("COMMENT {}", sql_literal(col.remark.trim())));
    }
    parts.join(" ")
}

pub fn alter_add_column(
    catalog: &Option<String>, schema: &Option<String>, table: &str,
    q: &str, mysql: bool, col: &ColumnEditor,
) -> String {
    format!(
        "ALTER TABLE {} ADD COLUMN {};",
        qualified_ident(catalog, schema, table, q),
        column_definition(col, q, mysql, true)
    )
}

pub fn alter_modify_column(
    catalog: &Option<String>, schema: &Option<String>, table: &str,
    q: &str, mysql: bool, col: &ColumnEditor,
) -> String {
    let full = qualified_ident(catalog, schema, table, q);
    if mysql {
        return format!(
            "ALTER TABLE {full} MODIFY COLUMN {};",
            column_definition(col, q, mysql, true)
        );
    }
    // Standard SQL / PostgreSQL splits type, nullability and default into separate clauses.
    let ty = if col.type_name.trim().is_empty() { "VARCHAR(255)" } else { col.type_name.trim() };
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
            sql_literal(default)
        ));
    }
    stmts.join("\n")
}

pub fn alter_drop_column(
    catalog: &Option<String>, schema: &Option<String>, table: &str,
    q: &str, column: &str,
) -> String {
    format!(
        "ALTER TABLE {} DROP COLUMN {};",
        qualified_ident(catalog, schema, table, q),
        quote_ident(column, q)
    )
}

pub fn rename_table_sql(
    catalog: &Option<String>, schema: &Option<String>, table: &str,
    q: &str, mysql: bool, new_name: &str,
) -> String {
    let old = qualified_ident(catalog, schema, table, q);
    let mut target = String::new();
    if let Some(c) = catalog.as_deref().filter(|s| !s.is_empty()) {
        target.push_str(&quote_ident(c, q));
        target.push('.');
    }
    if let Some(s) = schema.as_deref().filter(|s| !s.is_empty()) {
        target.push_str(&quote_ident(s, q));
        target.push('.');
    }
    target.push_str(&quote_ident(new_name.trim(), q));
    if mysql {
        format!("RENAME TABLE {old} TO {target};")
    } else {
        format!("ALTER TABLE {old} RENAME TO {target};")
    }
}

pub fn create_table_sql(
    catalog: &Option<String>, schema: &Option<String>, table: &str,
    q: &str, mysql: bool, columns: &[ColumnEditor],
) -> String {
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
        qualified_ident(catalog, schema, table, q),
        lines.join(",\n")
    )
}
