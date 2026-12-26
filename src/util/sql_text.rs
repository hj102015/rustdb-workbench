//! SQL 文本分析：关键字、只读 / 危险判定、语句拆分与格式化。
//!
//! 只读判定规范与 Java `Session.isSelectOnly` 保持一致，由 `tests/bridge_e2e.rs`
//! 的跨语言一致性测试守护：
//! - 词法：`'`、`"`、`` ` ``、`[...]` 为引用；`--`、`#`、`/* */` 为注释。
//! - 空语句视为只读。
//! - `EXPLAIN`：出现 `ANALYZE` / `ANALYSE` 时非只读（会真正执行语句）。
//! - `WITH` / `SELECT`：出现任意写关键字或 `INTO` 时非只读（含 `SELECT ... FOR UPDATE`）。
//! - `SHOW` / `DESCRIBE` / `DESC` / `PRAGMA` / `VALUES`：只读。
//! - 其余首关键字：非只读。

/// A `$tag$` opening marker at `i`: the marker text plus the index just past it.
fn dollar_tag(chars: &[char], i: usize) -> Option<(String, usize)> {
    if chars.get(i) != Some(&'$') {
        return None;
    }
    let mut j = i + 1;
    while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_') {
        j += 1;
    }
    if chars.get(j) == Some(&'$') {
        Some((chars[i..=j].iter().collect(), j + 1))
    } else {
        None
    }
}

/// Index just past the next `tag` (e.g. `$$`) at or after `from`.
fn find_tag_end(chars: &[char], from: usize, tag: &str) -> Option<usize> {
    let tag: Vec<char> = tag.chars().collect();
    let mut j = from;
    while j + tag.len() <= chars.len() {
        if chars[j..j + tag.len()] == tag[..] {
            return Some(j + tag.len());
        }
        j += 1;
    }
    None
}

/// Index just past the quoted run starting at `i` (`'...'`, `"..."`, `` `...` ``, `[...]`).
fn skip_quoted(chars: &[char], i: usize) -> usize {
    let open = chars[i];
    let close = if open == '[' { ']' } else { open };
    let mut j = i + 1;
    while j < chars.len() {
        if chars[j] == close {
            if chars.get(j + 1) == Some(&close) {
                j += 2;
                continue;
            }
            return j + 1;
        }
        j += 1;
    }
    j
}

/// `DELIMITER $$` is a MySQL client directive, not SQL: it only counts at the start of a
/// line and must never end up in the statements sent to the server.
fn delimiter_directive(chars: &[char], i: usize) -> Option<(String, usize)> {
    const KEY: [char; 9] = ['D', 'E', 'L', 'I', 'M', 'I', 'T', 'E', 'R'];
    if i + KEY.len() > chars.len() {
        return None;
    }
    for (k, expected) in KEY.iter().enumerate() {
        if !chars[i + k].eq_ignore_ascii_case(expected) {
            return None;
        }
    }
    let mut j = i + KEY.len();
    if !chars.get(j).is_some_and(|c| *c == ' ' || *c == '\t') {
        return None;
    }
    while chars.get(j).is_some_and(|c| *c == ' ' || *c == '\t') {
        j += 1;
    }
    let start = j;
    while j < chars.len() && chars[j] != '\n' && chars[j] != '\r' {
        j += 1;
    }
    let delim: String = chars[start..j].iter().collect::<String>().trim().to_string();
    if delim.is_empty() {
        return None;
    }
    while chars.get(j).is_some_and(|c| *c == '\n' || *c == '\r') {
        j += 1;
    }
    Some((delim, j))
}

fn starts_with_str(chars: &[char], i: usize, s: &str) -> bool {
    let mut j = i;
    for c in s.chars() {
        if chars.get(j) != Some(&c) {
            return false;
        }
        j += 1;
    }
    true
}

/// Strip SQL comments while respecting quoted strings, identifiers and `$tag$` bodies.
pub fn strip_comments(sql: &str) -> String {
    let chars: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if (c == '-' && next == Some('-')) || c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            i += 2;
            while i < chars.len() {
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    i += 2;
                    break;
                }
                i += 1;
            }
            out.push(' ');
            continue;
        }
        // A dollar-quoted body is a PostgreSQL string literal: keep it verbatim so that
        // `--` or `;` inside a function body is never mistaken for a comment or boundary.
        if c == '$' {
            if let Some((tag, after)) = dollar_tag(&chars, i) {
                if let Some(end) = find_tag_end(&chars, after, &tag) {
                    out.extend(&chars[i..end]);
                    i = end;
                    continue;
                }
            }
        }
        if c == '[' || c == '\'' || c == '"' || c == '`' {
            let end = skip_quoted(&chars, i);
            out.extend(&chars[i..end]);
            i = end;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

pub fn first_keyword(sql: &str) -> String {
    keywords(sql).into_iter().next().unwrap_or_default()
}

/// Alphabetic keywords of a statement, skipping string literals, quoted identifiers,
/// `$tag$` bodies and comments. Used for the read-only / dangerous checks so that a
/// keyword inside `'...'` never changes the verdict.
fn keywords(sql: &str) -> Vec<String> {
    let chars: Vec<char> = sql.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if (c == '-' && next == Some('-')) || c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            i += 2;
            while i < chars.len() {
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    i += 2;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if c == '$' {
            if let Some((tag, after)) = dollar_tag(&chars, i) {
                if let Some(end) = find_tag_end(&chars, after, &tag) {
                    i = end;
                    continue;
                }
            }
        }
        if c == '[' || c == '\'' || c == '"' || c == '`' {
            i = skip_quoted(&chars, i);
            continue;
        }
        if c.is_ascii_alphabetic() {
            let mut word = String::new();
            word.push(c.to_ascii_uppercase());
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                word.push(chars[i].to_ascii_uppercase());
                i += 1;
            }
            out.push(word);
            continue;
        }
        i += 1;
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
/// `SELECT ... INTO` creates a table, `FOR UPDATE` locks rows, and
/// `EXPLAIN ANALYZE` actually executes the statement, so all need a closer look.
fn statement_is_readonly(stmt: &str) -> bool {
    let words = keywords(stmt);
    let Some(first) = words.first().map(String::as_str) else {
        return true;
    };
    match first {
        "EXPLAIN" => !words.iter().any(|w| w == "ANALYZE" || w == "ANALYSE"),
        "WITH" | "SELECT" => !words
            .iter()
            .any(|w| w == "INTO" || is_write_keyword(w)),
        "SHOW" | "DESCRIBE" | "DESC" | "PRAGMA" | "VALUES" => true,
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

/// Split a SQL script into statements, respecting quotes, `$tag$` bodies, comments and
/// MySQL `DELIMITER` directives.
pub fn split_statements(sql: &str) -> Vec<String> {
    let chars: Vec<char> = sql.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut delimiter = ";".to_string();
    let mut line_start = true;
    let mut i = 0;
    while i < chars.len() {
        if line_start {
            let mut j = i;
            while chars.get(j).is_some_and(|c| *c == ' ' || *c == '\t') {
                j += 1;
            }
            if let Some((delim, next)) = delimiter_directive(&chars, j) {
                delimiter = delim;
                i = next;
                line_start = true;
                continue;
            }
        }
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        line_start = false;
        if (c == '-' && next == Some('-')) || c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                cur.push(chars[i]);
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            let mut j = i + 2;
            while j < chars.len() {
                if chars[j] == '*' && chars.get(j + 1) == Some(&'/') {
                    j += 2;
                    break;
                }
                j += 1;
            }
            cur.extend(&chars[i..j]);
            i = j;
            continue;
        }
        // `$tag$` is a literal only while the current separator does not itself start with
        // `$`; in a `DELIMITER $$` script the same characters are statement boundaries.
        if c == '$' && !delimiter.starts_with('$') {
            if let Some((tag, after)) = dollar_tag(&chars, i) {
                if let Some(end) = find_tag_end(&chars, after, &tag) {
                    cur.extend(&chars[i..end]);
                    i = end;
                    continue;
                }
            }
        }
        if c == '[' || c == '\'' || c == '"' || c == '`' {
            let end = skip_quoted(&chars, i);
            cur.extend(&chars[i..end]);
            i = end;
            continue;
        }
        if starts_with_str(&chars, i, &delimiter) {
            i += delimiter.chars().count();
            let piece = strip_comments(&cur).trim().to_string();
            if !piece.is_empty() {
                out.push(piece);
            }
            cur.clear();
            line_start = true;
            continue;
        }
        cur.push(c);
        i += 1;
        if c == '\n' {
            line_start = true;
        }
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
