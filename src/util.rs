use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::bridge::protocol::{ColumnInfo, ResultSetBlock};
use crate::model::ColumnEditor;

/// Strip SQL comments while respecting quoted strings and identifiers.
pub fn strip_comments(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    let mut quote: Option<char> = None;
    let mut line_comment = false;
    let mut block_comment = false;
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        if line_comment {
            if c == '\n' {
                line_comment = false;
                out.push('\n');
            }
            continue;
        }
        if block_comment {
            if c == '*' && next == Some('/') {
                chars.next();
                block_comment = false;
                out.push(' ');
            }
            continue;
        }
        if let Some(q) = quote {
            out.push(c);
            if c == q {
                if next == Some(q) {
                    out.push(chars.next().unwrap());
                } else {
                    quote = None;
                }
            }
            continue;
        }
        if c == '-' && next == Some('-') {
            chars.next();
            line_comment = true;
            continue;
        }
        if c == '/' && next == Some('*') {
            chars.next();
            block_comment = true;
            continue;
        }
        if c == '\'' || c == '"' || c == '`' {
            quote = Some(c);
            out.push(c);
            continue;
        }
        out.push(c);
    }
    out
}

pub fn first_keyword(sql: &str) -> String {
    keywords(sql).into_iter().next().unwrap_or_default()
}

/// Alphabetic keywords of a statement, skipping string literals, quoted identifiers
/// and comments. Used for the read-only / dangerous checks so that a keyword inside
/// `'...'` never changes the verdict.
fn keywords(sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = sql.chars().peekable();
    let mut quote: Option<char> = None;
    let mut line_comment = false;
    let mut block_comment = false;
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        if line_comment {
            if c == '\n' {
                line_comment = false;
            }
            continue;
        }
        if block_comment {
            if c == '*' && next == Some('/') {
                chars.next();
                block_comment = false;
            }
            continue;
        }
        if let Some(q) = quote {
            if c == q {
                if next == Some(q) {
                    chars.next();
                } else {
                    quote = None;
                }
            }
            continue;
        }
        if c == '-' && next == Some('-') {
            chars.next();
            line_comment = true;
            continue;
        }
        if c == '/' && next == Some('*') {
            chars.next();
            block_comment = true;
            continue;
        }
        if c == '\'' || c == '"' || c == '`' {
            quote = Some(c);
            continue;
        }
        if c.is_ascii_alphabetic() {
            let mut word = String::new();
            word.push(c.to_ascii_uppercase());
            while let Some(&nc) = chars.peek() {
                if nc.is_ascii_alphanumeric() || nc == '_' {
                    word.push(chars.next().unwrap().to_ascii_uppercase());
                } else {
                    break;
                }
            }
            out.push(word);
        }
    }
    out
}

const WRITE_KEYWORDS: &[&str] = &[
    "INSERT", "UPDATE", "DELETE", "MERGE", "UPSERT", "REPLACE", "CREATE", "DROP", "ALTER",
    "TRUNCATE", "RENAME", "GRANT", "REVOKE", "CALL", "EXEC", "EXECUTE", "DO", "LOCK",
    "VACUUM", "REINDEX", "ATTACH", "DETACH", "LOAD", "COPY", "SET", "BEGIN", "COMMIT",
    "ROLLBACK", "SAVEPOINT",
];

fn is_write_keyword(word: &str) -> bool {
    WRITE_KEYWORDS.contains(&word)
}

/// Whether a single statement only reads. `WITH` may end in a write on PostgreSQL,
/// and `EXPLAIN ANALYZE` actually executes the statement, so both need a closer look.
fn statement_is_readonly(stmt: &str) -> bool {
    let words = keywords(stmt);
    let Some(first) = words.first().map(String::as_str) else {
        return true;
    };
    match first {
        "WITH" => !words.iter().any(|w| is_write_keyword(w)),
        "EXPLAIN" => words.get(1).map(String::as_str) != Some("ANALYZE"),
        "SELECT" | "SHOW" | "DESCRIBE" | "DESC" | "PRAGMA" | "VALUES" => true,
        _ => false,
    }
}

/// Every statement in the script must be read-only; a trailing `; DROP ...`
/// must not slip through on the strength of the first keyword.
pub fn sql_is_readonly(sql: &str) -> bool {
    split_statements(sql)
        .iter()
        .all(|stmt| statement_is_readonly(stmt))
}

/// Dangerous operations that deserve a confirmation dialog on production connections.
pub fn sql_is_dangerous(sql: &str) -> bool {
    split_statements(sql).iter().any(|stmt| {
        let words = keywords(stmt);
        match words.first().map(String::as_str) {
            Some("DROP" | "TRUNCATE" | "ALTER" | "DELETE" | "UPDATE" | "GRANT" | "REVOKE"
            | "REPLACE" | "MERGE" | "UPSERT") => true,
            Some("WITH") => words.iter().any(|w| is_write_keyword(w)),
            _ => false,
        }
    })
}

/// Split a SQL script into statements, respecting quotes and comments.
pub fn split_statements(sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = sql.chars().peekable();
    let mut quote: Option<char> = None;
    let mut line_comment = false;
    let mut block_comment = false;
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        if line_comment {
            cur.push(c);
            if c == '\n' {
                line_comment = false;
            }
            continue;
        }
        if block_comment {
            cur.push(c);
            if c == '*' && next == Some('/') {
                cur.push(chars.next().unwrap());
                block_comment = false;
            }
            continue;
        }
        if let Some(q) = quote {
            cur.push(c);
            if c == q {
                if next == Some(q) {
                    cur.push(chars.next().unwrap());
                } else {
                    quote = None;
                }
            }
            continue;
        }
        if c == '-' && next == Some('-') {
            line_comment = true;
            cur.push(c);
            continue;
        }
        if c == '/' && next == Some('*') {
            block_comment = true;
            cur.push(c);
            continue;
        }
        if c == '\'' || c == '"' || c == '`' {
            quote = Some(c);
            cur.push(c);
            continue;
        }
        if c == ';' {
            let piece = strip_comments(&cur).trim().to_string();
            if !piece.is_empty() {
                out.push(piece);
            }
            cur.clear();
            continue;
        }
        cur.push(c);
    }
    let piece = strip_comments(&cur).trim().to_string();
    if !piece.is_empty() {
        out.push(piece);
    }
    out
}

/// Return the statement under the caret or the selected text.
pub fn statement_at(sql: &str, range: std::ops::Range<usize>) -> String {
    let start = range.start.min(sql.len());
    let end = range.end.min(sql.len());
    if start != end {
        let selected = sql[start..end].trim();
        if !selected.is_empty() {
            return selected.to_string();
        }
    }
    let mut offset = 0;
    for stmt in split_statements(sql) {
        let idx = sql.find(&stmt).unwrap_or(offset);
        let stmt_end = idx + stmt.len();
        if start >= idx && start <= stmt_end {
            return stmt;
        }
        offset = stmt_end;
    }
    sql.trim().to_string()
}

/// Basic SQL keyword uppercasing for selected SQL.
pub fn format_sql(sql: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "select", "from", "where", "group", "by", "order", "having", "limit", "offset",
        "insert", "into", "values", "update", "set", "delete", "create", "table", "view",
        "alter", "drop", "join", "left", "right", "inner", "outer", "on", "as", "and", "or",
        "not", "null", "distinct", "count", "sum", "avg", "min", "max", "asc", "desc",
        "primary", "key", "foreign", "references", "default", "unique", "index", "begin",
        "commit", "rollback", "with", "union", "all", "case", "when", "then", "else", "end",
    ];
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        if let Some(q) = quote {
            out.push(c);
            if c == q {
                if next == Some(q) {
                    out.push(chars.next().unwrap());
                } else {
                    quote = None;
                }
            }
            continue;
        }
        if c == '\'' || c == '"' || c == '`' {
            quote = Some(c);
            out.push(c);
            continue;
        }
        if c.is_ascii_alphabetic() {
            let mut word = String::new();
            word.push(c);
            while let Some(&nc) = chars.peek() {
                if nc.is_ascii_alphanumeric() || nc == '_' {
                    word.push(chars.next().unwrap());
                } else {
                    break;
                }
            }
            if KEYWORDS.contains(&word.to_ascii_lowercase().as_str()) {
                out.push_str(&word.to_ascii_uppercase());
            } else {
                out.push_str(&word);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn csv_cell(value: &Option<String>) -> String {
    let text = value.as_deref().unwrap_or("");
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

pub fn export_csv(block: &ResultSetBlock, path: &Path) -> io::Result<()> {
    let mut file = BufWriter::new(File::create(path)?);
    // UTF-8 BOM helps Excel on Windows display Chinese correctly.
    file.write_all(b"\xEF\xBB\xBF")?;
    let header: Vec<String> = block
        .columns
        .iter()
        .map(|c| csv_cell(&Some(if c.label.is_empty() { c.name.clone() } else { c.label.clone() })))
        .collect();
    writeln!(file, "{}", header.join(","))?;
    for row in &block.rows {
        let cells: Vec<String> = row.iter().map(csv_cell).collect();
        writeln!(file, "{}", cells.join(","))?;
    }
    file.flush()
}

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

pub fn quote_ident(name: &str, q: &str) -> String {
    format!("{q}{}{q}", name.replace(q, &format!("{q}{q}")))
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

/// Opens an HTTP(S) URL in the user's default browser without blocking the UI thread.
pub fn open_url(url: &str) -> Result<(), String> {
    if (!url.starts_with("https://") && !url.starts_with("http://"))
        || url.contains('"')
        || url.contains('\n')
        || url.contains('\r')
    {
        return Err("无效的链接地址".into());
    }
    let null = || std::process::Stdio::null();
    #[cfg(target_os = "windows")]
    let result = {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd")
            .arg("/C")
            .arg(format!("start \"\" \"{url}\""))
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .stdout(null())
            .stderr(null())
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法打开浏览器: {e}"))
    };
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open")
        .arg(url)
        .stdout(null())
        .stderr(null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开浏览器: {e}"));
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open")
        .arg(url)
        .stdout(null())
        .stderr(null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开浏览器: {e}"));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
