//! SQL 文本分析：关键字、只读 / 危险判定、语句拆分与格式化。
//!
//! 只读判定规范与 Java `Session.isSelectOnly` 保持一致，由 `tests/bridge_e2e.rs`
//! 的跨语言一致性测试守护：
//! - 词法：`'`、`"`、`` ` ``、`[...]` 为引用；`--`、`#`、`/* */` 为注释。
//! - `#` **只在 MySQL / MariaDB 是行注释**：PostgreSQL 里它是按位异或运算符，SQL Server 里
//!   `#tmp` 是临时表名。因此只有方言为 `mysql` 时才把 `#` 当注释；其余方言（含未知的
//!   `generic`）一律当普通代码——这个方向是保守的：扫描器会看到更多关键字，绝不会更少。
//!   没有方言信息的入口同样走保守默认。
//! - MySQL / MariaDB 的可执行注释 `/*! ... */`、`/*M! ... */` 按代码处理，否则
//!   `/*!50000 DELETE FROM t */` 会被当成空语句放行。
//! - `--` 只有后面跟空白、控制字符或文件结尾才算注释（MySQL 规则）；`--x` 按代码处理，
//!   宁可多看到关键字，也不漏掉服务端会执行的内容。
//! - 空语句视为只读。
//! - `EXPLAIN`：出现 `ANALYZE` / `ANALYSE` 时非只读（会真正执行语句）。
//! - `WITH` / `SELECT`：出现任意写关键字或 `INTO` 时非只读（含 `SELECT ... FOR UPDATE`）。
//! - `SHOW` / `DESCRIBE` / `DESC` / `PRAGMA` / `VALUES`：只读。
//! - 其余首关键字：非只读。
//!
//! 字符串里的反斜杠转义**故意不处理**：不处理会让扫描器比 MySQL 更早结束字符串，
//! 从而看到更多代码（偏保守）；一旦按 MySQL 处理，遇到开启 `NO_BACKSLASH_ESCAPES`
//! 的会话反而会漏判。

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

/// Length of a MySQL / MariaDB executable comment opener (`/*!` or `/*M!`) at `i`, else 0.
fn executable_comment_open(chars: &[char], i: usize) -> usize {
    if chars.get(i) != Some(&'/') || chars.get(i + 1) != Some(&'*') {
        return 0;
    }
    match chars.get(i + 2) {
        Some('!') => 3,
        Some('M') | Some('m') if chars.get(i + 3) == Some(&'!') => 4,
        _ => 0,
    }
}

/// Index just past the `*/` closing a comment body that starts at `from`.
fn block_comment_end(chars: &[char], from: usize) -> usize {
    let mut j = from;
    while j < chars.len() {
        if chars[j] == '*' && chars.get(j + 1) == Some(&'/') {
            return j + 2;
        }
        j += 1;
    }
    chars.len()
}

/// `#` starts a comment only when `hash_is_comment` is set (MySQL / MariaDB); `--` only does
/// when followed by whitespace, a control character or the end of input (the MySQL rule).
/// Everything else is code, so a dialect that treats `--x` as a comment only makes the guard
/// see extra keywords.
fn line_comment_start(chars: &[char], i: usize, hash_is_comment: bool) -> bool {
    match chars.get(i) {
        Some('#') => hash_is_comment,
        Some('-') if chars.get(i + 1) == Some(&'-') => match chars.get(i + 2) {
            None => true,
            Some(c) => c.is_whitespace() || c.is_control(),
        },
        _ => false,
    }
}

/// `#` is a line comment **iff** the dialect is `mysql` (Java `D_MYSQL`). Every other dialect,
/// including the unknown `generic` one, treats `#` as ordinary code: PostgreSQL uses it as the
/// bitwise XOR operator and SQL Server as a temporary-table prefix, so swallowing the rest of
/// the line would hide a `; DROP TABLE t` behind it.
fn hash_is_comment_for(dialect: &str) -> bool {
    dialect == "mysql"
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
    let delim: String = chars[start..j]
        .iter()
        .collect::<String>()
        .trim()
        .to_string();
    if delim.is_empty() {
        return None;
    }
    while chars.get(j).is_some_and(|c| *c == '\n' || *c == '\r') {
        j += 1;
    }
    Some((delim, j))
}

fn starts_with_str(chars: &[char], i: usize, s: &str) -> bool {
    s.chars()
        .enumerate()
        .all(|(offset, c)| chars.get(i + offset) == Some(&c))
}

/// Strip SQL comments while respecting quoted strings, identifiers and `$tag$` bodies.
/// MySQL executable comments are kept verbatim so the server still sees what the user wrote.
///
/// Conservative default: `#` is code, because no dialect is known here.
pub fn strip_comments(sql: &str) -> String {
    strip_comments_with(sql, false)
}

/// Same as [`strip_comments`], but `#` is a line comment only for the `mysql` dialect.
pub fn strip_comments_for_dialect(sql: &str, dialect: &str) -> String {
    strip_comments_with(sql, hash_is_comment_for(dialect))
}

fn strip_comments_with(sql: &str, hash_is_comment: bool) -> String {
    let chars: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if line_comment_start(&chars, i, hash_is_comment) {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            let open = executable_comment_open(&chars, i);
            if open > 0 {
                // `/*! ... */` is executed by MySQL: keep it, and let the scanners see its body.
                let end = block_comment_end(&chars, i + open);
                out.extend(&chars[i..end]);
                i = end;
                continue;
            }
            i = block_comment_end(&chars, i + 2);
            out.push(' ');
            continue;
        }
        // A dollar-quoted body is a PostgreSQL string literal: keep it verbatim so that
        // `--` or `;` inside a function body is never mistaken for a comment or boundary.
        if c == '$'
            && let Some((tag, after)) = dollar_tag(&chars, i)
            && let Some(end) = find_tag_end(&chars, after, &tag)
        {
            out.extend(&chars[i..end]);
            i = end;
            continue;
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

/// Conservative default: `#` is code, because no dialect is known here.
pub fn first_keyword(sql: &str) -> String {
    keywords(sql, false).into_iter().next().unwrap_or_default()
}

/// Alphabetic keywords of a statement, skipping string literals, quoted identifiers,
/// `$tag$` bodies and comments. Used for the read-only / dangerous checks so that a
/// keyword inside `'...'` never changes the verdict.
fn keywords(sql: &str, hash_is_comment: bool) -> Vec<String> {
    let chars: Vec<char> = sql.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if line_comment_start(&chars, i, hash_is_comment) {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            let open = executable_comment_open(&chars, i);
            if open > 0 {
                // MySQL runs the body as SQL, so scan it as code instead of skipping it.
                i += open;
                continue;
            }
            i = block_comment_end(&chars, i + 2);
            continue;
        }
        if c == '$'
            && let Some((tag, after)) = dollar_tag(&chars, i)
            && let Some(end) = find_tag_end(&chars, after, &tag)
        {
            i = end;
            continue;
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
    "INSERT",
    "UPDATE",
    "DELETE",
    "MERGE",
    "UPSERT",
    "REPLACE",
    "CREATE",
    "DROP",
    "ALTER",
    "TRUNCATE",
    "RENAME",
    "GRANT",
    "REVOKE",
    "CALL",
    "EXEC",
    "EXECUTE",
    "DO",
    "LOCK",
    "VACUUM",
    "REINDEX",
    "ATTACH",
    "DETACH",
    "LOAD",
    "COPY",
    "SET",
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "SAVEPOINT",
];

fn is_write_keyword(word: &str) -> bool {
    WRITE_KEYWORDS.contains(&word)
}

/// Whether a single statement only reads. `WITH` may end in a write on PostgreSQL,
/// `SELECT ... INTO` creates a table, `FOR UPDATE` locks rows, and
/// `EXPLAIN ANALYZE` actually executes the statement, so all need a closer look.
fn statement_is_readonly(stmt: &str, hash_is_comment: bool) -> bool {
    let words = keywords(stmt, hash_is_comment);
    let Some(first) = words.first().map(String::as_str) else {
        return true;
    };
    match first {
        "EXPLAIN" => !words.iter().any(|w| w == "ANALYZE" || w == "ANALYSE"),
        "WITH" | "SELECT" => !words.iter().any(|w| w == "INTO" || is_write_keyword(w)),
        "SHOW" | "DESCRIBE" | "DESC" | "PRAGMA" | "VALUES" => true,
        _ => false,
    }
}

/// Every statement in the script must be read-only; a trailing `; DROP ...`
/// must not slip through on the strength of the first keyword.
///
/// Conservative default (no dialect known): `#` is ordinary code.
pub fn sql_is_readonly(sql: &str) -> bool {
    sql_is_readonly_with(sql, false)
}

/// Dialect-aware read-only guard: `#` starts a line comment only for the `mysql` dialect.
/// Any other dialect (including the unknown `generic` one) sees `#` as code, so a
/// `SELECT 1 # 1; DROP TABLE t` on PostgreSQL / SQL Server can no longer hide its second
/// statement behind a comment that dialect does not have.
pub fn sql_is_readonly_for_dialect(sql: &str, dialect: &str) -> bool {
    sql_is_readonly_with(sql, hash_is_comment_for(dialect))
}

fn sql_is_readonly_with(sql: &str, hash_is_comment: bool) -> bool {
    split_statements_with(sql, hash_is_comment)
        .iter()
        .all(|stmt| statement_is_readonly(stmt, hash_is_comment))
}

/// Dangerous operations that deserve a confirmation dialog on production connections.
///
/// Conservative default (no dialect known): `#` is ordinary code.
pub fn sql_is_dangerous(sql: &str) -> bool {
    sql_is_dangerous_with(sql, false)
}

/// Dialect-aware variant of [`sql_is_dangerous`]; `#` is a comment only for `mysql`.
pub fn sql_is_dangerous_for_dialect(sql: &str, dialect: &str) -> bool {
    sql_is_dangerous_with(sql, hash_is_comment_for(dialect))
}

fn sql_is_dangerous_with(sql: &str, hash_is_comment: bool) -> bool {
    split_statements_with(sql, hash_is_comment)
        .iter()
        .any(|stmt| {
            let words = keywords(stmt, hash_is_comment);
            match words.first().map(String::as_str) {
                Some(
                    "DROP" | "TRUNCATE" | "ALTER" | "DELETE" | "UPDATE" | "GRANT" | "REVOKE"
                    | "REPLACE" | "MERGE" | "UPSERT",
                ) => true,
                Some("WITH") => words.iter().any(|w| is_write_keyword(w)),
                // `EXPLAIN ANALYZE` really runs the statement, so a write behind it is dangerous.
                Some("EXPLAIN") => {
                    words.iter().any(|w| w == "ANALYZE" || w == "ANALYSE")
                        && words.iter().any(|w| is_write_keyword(w))
                }
                _ => false,
            }
        })
}

/// Split a SQL script into statements, respecting quotes, `$tag$` bodies, comments and
/// MySQL `DELIMITER` directives.
///
/// Conservative default (no dialect known): `#` is ordinary code. Editor helpers that only
/// need "the statement under the caret" keep this signature so their behaviour is unchanged.
pub fn split_statements(sql: &str) -> Vec<String> {
    split_statements_with(sql, false)
}

/// Dialect-aware variant of [`split_statements`]; `#` is a comment only for `mysql`.
pub fn split_statements_for_dialect(sql: &str, dialect: &str) -> Vec<String> {
    split_statements_with(sql, hash_is_comment_for(dialect))
}

fn split_statements_with(sql: &str, hash_is_comment: bool) -> Vec<String> {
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
        if line_comment_start(&chars, i, hash_is_comment) {
            while i < chars.len() && chars[i] != '\n' {
                cur.push(chars[i]);
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            // Copied verbatim: regular comments are removed by `strip_comments`, while
            // MySQL executable comments must survive so the server executes them as written.
            let end = block_comment_end(&chars, i + 2);
            cur.extend(&chars[i..end]);
            i = end;
            continue;
        }
        // `$tag$` is a literal only while the current separator does not itself start with
        // `$`; in a `DELIMITER $$` script the same characters are statement boundaries.
        if c == '$'
            && !delimiter.starts_with('$')
            && let Some((tag, after)) = dollar_tag(&chars, i)
            && let Some(end) = find_tag_end(&chars, after, &tag)
        {
            cur.extend(&chars[i..end]);
            i = end;
            continue;
        }
        if c == '[' || c == '\'' || c == '"' || c == '`' {
            let end = skip_quoted(&chars, i);
            cur.extend(&chars[i..end]);
            i = end;
            continue;
        }
        if starts_with_str(&chars, i, &delimiter) {
            i += delimiter.chars().count();
            let piece = strip_comments_with(&cur, hash_is_comment)
                .trim()
                .to_string();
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
    let piece = strip_comments_with(&cur, hash_is_comment)
        .trim()
        .to_string();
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
    // Search forward from the previous statement so repeated text resolves to the
    // occurrence under the caret instead of always the first one in the script.
    let mut cursor = 0;
    for stmt in split_statements(sql) {
        let idx = sql
            .get(cursor..)
            .and_then(|rest| rest.find(&stmt))
            .map(|offset| cursor + offset)
            .unwrap_or(cursor);
        let stmt_end = (idx + stmt.len()).min(sql.len());
        if start >= idx && start <= stmt_end {
            return stmt;
        }
        cursor = stmt_end;
    }
    sql.trim().to_string()
}

/// Basic SQL keyword uppercasing for selected SQL.
pub fn format_sql(sql: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "select",
        "from",
        "where",
        "group",
        "by",
        "order",
        "having",
        "limit",
        "offset",
        "insert",
        "into",
        "values",
        "update",
        "set",
        "delete",
        "create",
        "table",
        "view",
        "alter",
        "drop",
        "join",
        "left",
        "right",
        "inner",
        "outer",
        "on",
        "as",
        "and",
        "or",
        "not",
        "null",
        "distinct",
        "count",
        "sum",
        "avg",
        "min",
        "max",
        "asc",
        "desc",
        "primary",
        "key",
        "foreign",
        "references",
        "default",
        "unique",
        "index",
        "begin",
        "commit",
        "rollback",
        "with",
        "union",
        "all",
        "case",
        "when",
        "then",
        "else",
        "end",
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
