//! SQL 文本分析：关键字、只读 / 危险判定、语句拆分与格式化。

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
