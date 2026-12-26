//! 由数据页草稿生成可审查的 SQL 语句。

use super::*;

pub(super) fn safe_filename(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect()
}

pub(super) fn quote_ident(name: &str, q: &str) -> String {
    format!("{q}{}{q}", name.replace(q, &format!("{q}{q}")))
}

pub(super) fn sql_literal(value: &Option<String>, mysql: bool) -> String {
    match value {
        None => "NULL".into(),
        Some(v) => {
            // MySQL/MariaDB treat backslash as an escape character inside string literals
            // unless NO_BACKSLASH_ESCAPES is enabled.
            let escaped = if mysql { v.replace('\\', "\\\\") } else { v.clone() };
            format!("'{}'", escaped.replace('\'', "''"))
        }
    }
}

pub(super) fn full_table(
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
) -> String {
    let mut full_table = String::new();
    if let Some(c) = catalog {
        full_table.push_str(&quote_ident(c, quote));
        full_table.push('.');
    }
    if let Some(s) = schema {
        full_table.push_str(&quote_ident(s, quote));
        full_table.push('.');
    }
    full_table.push_str(&quote_ident(table, quote));
    full_table
}

/// Columns used in `WHERE`: the primary key when known, otherwise every original column.
pub(super) fn where_columns(columns: &[ColumnMeta], pk_columns: &[String]) -> Vec<usize> {
    if pk_columns.is_empty() {
        (0..columns.len()).collect()
    } else {
        columns
            .iter()
            .enumerate()
            .filter(|(_, c)| pk_columns.contains(&c.name))
            .map(|(i, _)| i)
            .collect()
    }
}

pub(super) fn build_where(
    quote: &str,
    columns: &[ColumnMeta],
    row: &[Option<String>],
    pk_columns: &[String],
) -> String {
    let mysql = quote == "`";
    let mut conditions = Vec::new();
    for i in where_columns(columns, pk_columns) {
        if let Some(col) = columns.get(i) {
            let name = if col.name.is_empty() { &col.label } else { &col.name };
            let val = row.get(i).cloned().unwrap_or(None);
            match val {
                None => conditions.push(format!("{} IS NULL", quote_ident(name, quote))),
                Some(_) => conditions.push(format!("{} = {}", quote_ident(name, quote), sql_literal(&val, mysql))),
            }
        }
    }
    if conditions.is_empty() {
        "-- 请补充 WHERE 条件".to_string()
    } else {
        conditions.join(" AND ")
    }
}

pub(super) fn build_update_sql(
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    columns: &[ColumnMeta],
    row: &[Option<String>],
    pk_columns: &[String],
    edits: &BTreeMap<usize, Option<String>>,
) -> String {
    let full_table = full_table(quote, catalog, schema, table);
    let mysql = quote == "`";
    let set_clause = edits
        .iter()
        .filter_map(|(&col, value)| {
            let c = columns.get(col)?;
            let name = if c.name.is_empty() { &c.label } else { &c.name };
            Some(format!("{} = {}", quote_ident(name, quote), sql_literal(value, mysql)))
        })
        .collect::<Vec<_>>()
        .join(", ");
    let where_clause = build_where(quote, columns, row, pk_columns);
    format!("UPDATE {full_table}\nSET {set_clause}\nWHERE {where_clause};")
}

/// Generates one `UPDATE` per modified row, keyed by primary key (or all original columns).
pub fn build_update_statements(
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    columns: &[ColumnMeta],
    rows: &[Vec<Option<String>>],
    pk_columns: &[String],
    drafts: &BTreeMap<(usize, usize), Option<String>>,
) -> Vec<String> {
    let mut by_row: BTreeMap<usize, BTreeMap<usize, Option<String>>> = BTreeMap::new();
    for (&(r, c), value) in drafts {
        by_row.entry(r).or_default().insert(c, value.clone());
    }
    by_row
        .iter()
        .filter_map(|(&r, edits)| {
            let row = rows.get(r)?;
            Some(build_update_sql(
                quote, catalog, schema, table, columns, row, pk_columns, edits,
            ))
        })
        .collect()
}

/// Generates one `INSERT` per pending new row that has at least one filled cell.
pub fn build_insert_statements(
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    columns: &[ColumnMeta],
    new_rows: &[Vec<Option<String>>],
    insert_drafts: &BTreeMap<(usize, usize), Option<String>>,
) -> Vec<String> {
    let mut by_row: BTreeMap<usize, BTreeMap<usize, Option<String>>> = BTreeMap::new();
    for (&(r, c), value) in insert_drafts {
        by_row.entry(r).or_default().insert(c, value.clone());
    }
    let full_table = full_table(quote, catalog, schema, table);
    let mysql = quote == "`";
    by_row
        .iter()
        .filter_map(|(&r, edits)| {
            new_rows.get(r)?;
            if edits.is_empty() {
                return None;
            }
            let mut names = Vec::new();
            let mut values = Vec::new();
            for (&col, value) in edits {
                let c = columns.get(col)?;
                let name = if c.name.is_empty() { &c.label } else { &c.name };
                names.push(quote_ident(name, quote));
                values.push(sql_literal(value, mysql));
            }
            Some(format!(
                "INSERT INTO {full_table} ({}) VALUES ({});",
                names.join(", "),
                values.join(", ")
            ))
        })
        .collect()
}

/// Generates one `DELETE` per row marked for removal, keyed like `UPDATE`.
pub fn build_delete_statements(
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    columns: &[ColumnMeta],
    rows: &[Vec<Option<String>>],
    pk_columns: &[String],
    deleted: &BTreeSet<usize>,
) -> Vec<String> {
    let full_table = full_table(quote, catalog, schema, table);
    deleted
        .iter()
        .filter_map(|&r| {
            let row = rows.get(r)?;
            let where_clause = build_where(quote, columns, row, pk_columns);
            Some(format!("DELETE FROM {full_table} WHERE {where_clause};"))
        })
        .collect()
}
