//! 表设计器的类型映射与 ALTER 语句生成。

use crate::model::{ColumnEditMode, ColumnEditor};
use crate::util::{self};
pub(super) fn qualified_name(
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
) -> String {
    match (catalog, schema) {
        (Some(c), Some(s)) => format!("{c}.{s}.{table}"),
        (None, Some(s)) => format!("{s}.{table}"),
        (Some(c), None) => format!("{c}.{table}"),
        (None, None) => table.to_string(),
    }
}

pub(super) fn fk_target_table(schema: &Option<String>, table: &str) -> String {
    match schema {
        Some(s) if !s.is_empty() => format!("{s}.{table}"),
        _ => table.to_string(),
    }
}

pub(super) fn append_change_sql(buffer: &mut String, sql: &str) {
    if buffer.trim().is_empty() {
        *buffer = sql.to_string();
    } else {
        if !buffer.ends_with('\n') {
            buffer.push('\n');
        }
        buffer.push('\n');
        buffer.push_str(sql);
    }
}

pub(super) const CUSTOM_TYPE: &str = "自定义…";

/// Common SQL types offered in the designer's dropdown. `current` is added as an option when it
/// is not one of the presets, so existing columns show their real type instead of "自定义…".
pub fn type_options(mysql: bool, current: Option<&str>) -> Vec<(usize, String)> {
    let names: &[&str] = if mysql {
        &[
            "BIGINT",
            "INT",
            "SMALLINT",
            "TINYINT",
            "DECIMAL(10,2)",
            "DOUBLE",
            "FLOAT",
            "VARCHAR(64)",
            "VARCHAR(128)",
            "VARCHAR(255)",
            "CHAR(36)",
            "TEXT",
            "LONGTEXT",
            "DATE",
            "DATETIME",
            "TIMESTAMP",
            "TIME",
            "BOOLEAN",
            "JSON",
            "BLOB",
            CUSTOM_TYPE,
        ]
    } else {
        &[
            "BIGINT",
            "INTEGER",
            "SMALLINT",
            "NUMERIC(10,2)",
            "DOUBLE PRECISION",
            "REAL",
            "VARCHAR(64)",
            "VARCHAR(128)",
            "VARCHAR(255)",
            "TEXT",
            "DATE",
            "TIMESTAMP",
            "TIMESTAMPTZ",
            "TIME",
            "BOOLEAN",
            "JSONB",
            "BYTEA",
            "UUID",
            CUSTOM_TYPE,
        ]
    };
    let mut out: Vec<String> = names.iter().map(|n| (*n).to_string()).collect();
    if let Some(cur) = current.map(str::trim).filter(|s| !s.is_empty())
        && !out.iter().any(|n| n.eq_ignore_ascii_case(cur))
    {
        let custom_at = out.len() - 1;
        out.insert(custom_at, cur.to_string());
    }
    out.into_iter().enumerate().collect()
}

pub(super) fn type_index_for(name: &str, options: &[(usize, String)]) -> usize {
    options
        .iter()
        .find(|(_, s)| s.eq_ignore_ascii_case(name.trim()))
        .map(|(i, _)| *i)
        .unwrap_or_else(|| options.len().saturating_sub(1))
}

/// Dropdown selection writes only `type_idx`; sync `type_name` immediately so edits take effect.
pub(super) fn sync_type_from_index(col: &mut ColumnEditor, options: &[(usize, String)]) {
    if let Some((_, name)) = options.get(col.type_idx)
        && name != CUSTOM_TYPE
    {
        col.type_name = name.clone();
    }
}

pub(crate) fn default_type_idx(mysql: bool, name: &str) -> usize {
    let options = type_options(mysql, Some(name));
    type_index_for(name, &options)
}

pub(super) fn same_column(a: &ColumnEditor, b: &ColumnEditor) -> bool {
    a.name.trim().eq_ignore_ascii_case(b.name.trim())
}

pub(super) fn same_definition(a: &ColumnEditor, b: &ColumnEditor) -> bool {
    a.type_name.trim().eq_ignore_ascii_case(b.type_name.trim())
        && a.nullable == b.nullable
        && a.primary_key == b.primary_key
        && a.default_value.trim() == b.default_value.trim()
        && a.remark.trim() == b.remark.trim()
}

/// Diffs the designed column list against the loaded one and returns `ALTER TABLE` statements.
pub fn build_design_changes(
    original: &[ColumnEditor],
    current: &[ColumnEditor],
    dialect: crate::dialect::Dialect,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    quote: &str,
) -> Vec<String> {
    let mysql = dialect.uses_mysql_alter();
    let mut stmts = Vec::new();
    for old in original {
        if !current.iter().any(|c| same_column(c, old)) {
            stmts.push(util::alter_drop_column(
                dialect,
                catalog,
                schema,
                table,
                quote,
                old.name.trim(),
            ));
        }
    }
    for new in current {
        if new.name.trim().is_empty() {
            continue;
        }
        if !original.iter().any(|o| same_column(o, new)) {
            stmts.push(util::alter_add_column(
                dialect, catalog, schema, table, quote, new,
            ));
        } else if let Some(old) = original.iter().find(|o| same_column(o, new))
            && !same_definition(old, new)
        {
            stmts.push(util::alter_modify_column(
                dialect, catalog, schema, table, quote, new,
            ));
        }
    }
    let old_pk: Vec<String> = original
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| c.name.trim().to_ascii_lowercase())
        .collect();
    let new_pk: Vec<String> = current
        .iter()
        .filter(|c| c.primary_key && !c.name.trim().is_empty())
        .map(|c| c.name.trim().to_ascii_lowercase())
        .collect();
    if mysql && old_pk != new_pk {
        let full = util::qualified_ident(dialect, catalog, schema, table, quote);
        if new_pk.is_empty() {
            stmts.push(format!("ALTER TABLE {full} DROP PRIMARY KEY;"));
        } else {
            let cols: Vec<String> = current
                .iter()
                .filter(|c| c.primary_key && !c.name.trim().is_empty())
                .map(|c| util::quote_ident(c.name.trim(), quote))
                .collect();
            stmts.push(format!(
                "ALTER TABLE {full} DROP PRIMARY KEY, ADD PRIMARY KEY ({});",
                cols.join(", ")
            ));
        }
    }
    stmts
}

pub(super) fn new_column(type_idx: usize) -> ColumnEditor {
    ColumnEditor {
        mode: ColumnEditMode::Add,
        name: String::new(),
        type_name: "VARCHAR(64)".into(),
        type_idx,
        nullable: true,
        primary_key: false,
        default_value: String::new(),
        remark: String::new(),
    }
}
