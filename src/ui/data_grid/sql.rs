//! 由数据页草稿生成可审查的 SQL 语句。

use super::*;

use crate::dialect::Dialect;
use crate::util::{qualifier_parts, quote_ident};

pub(super) fn safe_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub(super) fn sql_literal(value: &Option<String>, mysql: bool) -> String {
    match value {
        None => "NULL".into(),
        Some(v) => {
            // MySQL/MariaDB treat backslash as an escape character inside string literals
            // unless NO_BACKSLASH_ESCAPES is enabled.
            let escaped = if mysql {
                v.replace('\\', "\\\\")
            } else {
                v.clone()
            };
            format!("'{}'", escaped.replace('\'', "''"))
        }
    }
}

pub(super) fn full_table(
    dialect: Dialect,
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
) -> String {
    let (cat, sch) = qualifier_parts(dialect, catalog, schema);
    let mut full_table = String::new();
    if let Some(c) = cat {
        full_table.push_str(&quote_ident(c, quote));
        full_table.push('.');
    }
    if let Some(s) = sch {
        full_table.push_str(&quote_ident(s, quote));
        full_table.push('.');
    }
    full_table.push_str(&quote_ident(table, quote));
    full_table
}

/// Columns used in `WHERE`: the primary key when known, otherwise every original column.
///
/// 主键列名按大小写不敏感匹配，并在 `name` 为空时回退到 `label`：数据库返回的列名大小写
/// 经常与元数据里的主键名不一致，精确匹配会让 `WHERE` 悄悄退化成「全部列」或空条件。
pub(super) fn where_columns(columns: &[ColumnMeta], pk_columns: &[String]) -> Vec<usize> {
    if pk_columns.is_empty() {
        (0..columns.len()).collect()
    } else {
        columns
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                let name = if c.name.is_empty() { &c.label } else { &c.name };
                pk_columns.iter().any(|pk| pk.eq_ignore_ascii_case(name))
            })
            .map(|(i, _)| i)
            .collect()
    }
}

/// `java.sql.Types` 里值会被桥接端 `formatValue` 截断的 LOB / 长二进制类型。
const UNSAFE_WHERE_JDBC_TYPES: &[i32] = &[
    2004, // BLOB
    2005, // CLOB
    2011, // NCLOB
    -4,   // LONGVARBINARY
    -1,   // LONGVARCHAR
    -16,  // LONGNVARCHAR
    -2,   // BINARY
    -3,   // VARBINARY
];

/// 类型名（大写后包含即视为不可用）里同样可能被截断的 LOB / 长文本类型。
const UNSAFE_WHERE_TYPE_NAMES: &[&str] = &[
    "BLOB",
    "CLOB",
    "TEXT",
    "BYTEA",
    "IMAGE",
    "LONGBLOB",
    "LONGTEXT",
    "MEDIUMTEXT",
];

/// 桥接端 `formatValue` 追加在截断值末尾的省略号（U+2026）。
const TRUNCATION_MARK: char = '\u{2026}';

/// 列类型是否可能让网格里的值是被截断的显示值。
pub(super) fn column_unusable_for_where(col: &ColumnMeta) -> bool {
    if UNSAFE_WHERE_JDBC_TYPES.contains(&col.jdbc_type) {
        return true;
    }
    let upper = col.type_name.to_ascii_uppercase();
    UNSAFE_WHERE_TYPE_NAMES.iter().any(|t| upper.contains(t))
}

/// 值本身是否带截断标记：兜住驱动返回的其他截断形式。
fn value_truncated(value: &Option<String>) -> bool {
    value
        .as_deref()
        .is_some_and(|v| v.ends_with(TRUNCATION_MARK))
}

/// MySQL 系列的字符串字面量把反斜杠当转义符；方言优先，引用符兜底。
pub(super) fn escapes_backslash(dialect: Dialect, quote: &str) -> bool {
    dialect == Dialect::Mysql || quote == "`"
}

/// 生成 `WHERE` 子句；只要需要用到可能被截断的列，或条件为空，就拒绝生成。
pub(super) fn build_where(
    quote: &str,
    mysql: bool,
    columns: &[ColumnMeta],
    row: &[Option<String>],
    pk_columns: &[String],
) -> Result<String, String> {
    let mut conditions = Vec::new();
    for i in where_columns(columns, pk_columns) {
        if let Some(col) = columns.get(i) {
            let name = if col.name.is_empty() {
                &col.label
            } else {
                &col.name
            };
            if column_unusable_for_where(col) {
                return Err(crate::i18n::tr_args("s1002", &[("column", name)]));
            }
            let val = row.get(i).cloned().unwrap_or(None);
            if value_truncated(&val) {
                return Err(crate::i18n::tr_args("s1003", &[("column", name)]));
            }
            match val {
                None => conditions.push(format!("{} IS NULL", quote_ident(name, quote))),
                Some(_) => conditions.push(format!(
                    "{} = {}",
                    quote_ident(name, quote),
                    sql_literal(&val, mysql)
                )),
            }
        }
    }
    if conditions.is_empty() {
        // 之前这里回退成一条 `-- 请补充 WHERE 条件` 注释，拼出的是语法错误的语句。
        return Err(crate::i18n::tr("s1004"));
    }
    Ok(conditions.join(" AND "))
}

// The statement builders take the table scope plus the row/column context explicitly;
// bundling them into a struct would only move the same fields one call deeper.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_update_sql(
    dialect: Dialect,
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    columns: &[ColumnMeta],
    row: &[Option<String>],
    pk_columns: &[String],
    edits: &BTreeMap<usize, Option<String>>,
) -> Result<String, String> {
    let full_table = full_table(dialect, quote, catalog, schema, table);
    let mysql = escapes_backslash(dialect, quote);
    let mut sets = Vec::new();
    for (&col, value) in edits {
        // 草稿指向的列不存在时不能悄悄跳过：少一条 SET 会让用户以为改动已保存。
        let Some(c) = columns.get(col) else {
            return Err(crate::i18n::tr("s1005"));
        };
        let name = if c.name.is_empty() { &c.label } else { &c.name };
        sets.push(format!(
            "{} = {}",
            quote_ident(name, quote),
            sql_literal(value, mysql)
        ));
    }
    if sets.is_empty() {
        return Err(crate::i18n::tr("s1005"));
    }
    let where_clause = build_where(quote, mysql, columns, row, pk_columns)?;
    Ok(format!(
        "UPDATE {full_table}\nSET {}\nWHERE {where_clause};",
        sets.join(", ")
    ))
}

/// Generates one `UPDATE` per modified row, keyed by primary key (or all original columns).
#[allow(clippy::too_many_arguments)]
pub fn build_update_statements(
    dialect: Dialect,
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    columns: &[ColumnMeta],
    rows: &[Vec<Option<String>>],
    pk_columns: &[String],
    drafts: &BTreeMap<(usize, usize), Option<String>>,
) -> Result<Vec<String>, String> {
    let mut by_row: BTreeMap<usize, BTreeMap<usize, Option<String>>> = BTreeMap::new();
    for (&(r, c), value) in drafts {
        by_row.entry(r).or_default().insert(c, value.clone());
    }
    let mut out = Vec::new();
    for (&r, edits) in &by_row {
        let Some(row) = rows.get(r) else {
            return Err(crate::i18n::tr("s1005"));
        };
        out.push(build_update_sql(
            dialect, quote, catalog, schema, table, columns, row, pk_columns, edits,
        )?);
    }
    Ok(out)
}

/// Generates one `INSERT` per pending new row that has at least one filled cell.
#[allow(clippy::too_many_arguments)]
pub fn build_insert_statements(
    dialect: Dialect,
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
    let full_table = full_table(dialect, quote, catalog, schema, table);
    let mysql = escapes_backslash(dialect, quote);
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
#[allow(clippy::too_many_arguments)]
pub fn build_delete_statements(
    dialect: Dialect,
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    columns: &[ColumnMeta],
    rows: &[Vec<Option<String>>],
    pk_columns: &[String],
    deleted: &BTreeSet<usize>,
) -> Result<Vec<String>, String> {
    let full_table = full_table(dialect, quote, catalog, schema, table);
    let mysql = escapes_backslash(dialect, quote);
    let mut out = Vec::new();
    for &r in deleted {
        let Some(row) = rows.get(r) else {
            return Err(crate::i18n::tr("s1005"));
        };
        let where_clause = build_where(quote, mysql, columns, row, pk_columns)?;
        out.push(format!("DELETE FROM {full_table} WHERE {where_clause};"));
    }
    Ok(out)
}

/// 网格保存返回的每条语句必须恰好影响 1 行。
///
/// `WHERE` 用的是网格里的显示值，命中 0 行说明语句没有匹配到用户看到的那一行，命中多行说明
/// 条件不够唯一；两种情况都不能提示成功。返回 `Err(提示文案)` 时调用方必须保留草稿。
///
/// 负数（`-1` / `Statement.SUCCESS_NO_INFO`）表示驱动没有返回计数，不能据此判断命中 0 行或多
/// 行；此时接受本次结果，避免把 SQL Server `SET NOCOUNT ON` 等场景下的成功保存误报为失败。
pub fn verify_mutation_row_counts(statements: &[ResultSetBlock]) -> Result<(), String> {
    let rows: i64 = statements.iter().map(|s| s.update_count.max(0)).sum();
    let exact = !statements.is_empty()
        && statements
            .iter()
            .all(|s| s.update_count == 1 || s.update_count < 0);
    if exact {
        Ok(())
    } else {
        Err(crate::i18n::tr_args(
            "s1006",
            &[("statements", &statements.len()), ("rows", &rows)],
        ))
    }
}
