//! SQL syntax highlighting, completion and inline hints shared by every SQL input.

use std::ops::Range;

use cpui::{Color, Key, Response, Shortcut, Theme, Ui};

use crate::app::Workbench;

/// Words highlighted as SQL keywords.
const KEYWORDS: &[&str] = &[
    "add",
    "all",
    "alter",
    "analyze",
    "and",
    "any",
    "as",
    "asc",
    "begin",
    "between",
    "by",
    "cascade",
    "case",
    "cast",
    "check",
    "collate",
    "column",
    "commit",
    "constraint",
    "create",
    "cross",
    "current",
    "current_date",
    "current_time",
    "current_timestamp",
    "database",
    "default",
    "delete",
    "desc",
    "describe",
    "distinct",
    "drop",
    "else",
    "end",
    "except",
    "exists",
    "explain",
    "fetch",
    "first",
    "for",
    "foreign",
    "from",
    "full",
    "group",
    "having",
    "if",
    "in",
    "index",
    "inner",
    "insert",
    "intersect",
    "into",
    "is",
    "join",
    "key",
    "last",
    "left",
    "like",
    "limit",
    "natural",
    "not",
    "null",
    "nulls",
    "offset",
    "on",
    "only",
    "or",
    "order",
    "outer",
    "over",
    "partition",
    "primary",
    "references",
    "rename",
    "replace",
    "returning",
    "revoke",
    "right",
    "rollback",
    "row",
    "rows",
    "savepoint",
    "schema",
    "select",
    "set",
    "show",
    "table",
    "tablespace",
    "then",
    "to",
    "transaction",
    "trigger",
    "truncate",
    "union",
    "unique",
    "update",
    "use",
    "using",
    "values",
    "view",
    "when",
    "where",
    "window",
    "with",
];

/// Common functions offered by completion (and highlighted).
const FUNCTIONS: &[&str] = &[
    "abs",
    "avg",
    "cast",
    "ceil",
    "coalesce",
    "concat",
    "convert",
    "count",
    "current_database",
    "current_schema",
    "current_user",
    "date_add",
    "date_part",
    "date_trunc",
    "datediff",
    "floor",
    "format",
    "greatest",
    "ifnull",
    "initcap",
    "instr",
    "json_agg",
    "json_build_object",
    "lag",
    "last_day",
    "lead",
    "least",
    "length",
    "lower",
    "lpad",
    "ltrim",
    "max",
    "md5",
    "min",
    "now",
    "nvl",
    "nullif",
    "position",
    "random",
    "rank",
    "regexp_replace",
    "replace",
    "round",
    "row_number",
    "rpad",
    "rtrim",
    "split_part",
    "sqrt",
    "string_agg",
    "strpos",
    "substr",
    "substring",
    "sum",
    "sysdate",
    "to_char",
    "to_date",
    "to_number",
    "to_timestamp",
    "translate",
    "trim",
    "trunc",
    "upper",
    "uuid",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Keyword,
    Function,
    Table,
    Column,
    Snippet,
}

impl Kind {
    pub fn label(self) -> String {
        match self {
            Kind::Keyword => crate::i18n::tr("s0664"),
            Kind::Function => crate::i18n::tr("s0665"),
            Kind::Table => crate::i18n::tr("s0023"),
            Kind::Column => crate::i18n::tr("s0546"),
            Kind::Snippet => crate::i18n::tr("s0666"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Suggestion {
    pub text: String,
    /// Text inserted in place of the typed word.
    pub insert: String,
    pub kind: Kind,
    pub detail: String,
    /// Where to leave the caret relative to the inserted text (0 = after it).
    pub caret_from_end: usize,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CompletionKeys {
    pub up: bool,
    pub down: bool,
    pub enter: bool,
    pub tab: bool,
    pub escape: bool,
}

/// Claims the keys the completion panel uses before the text area sees them.
/// `accept` is false when there are no candidates, so Enter/Tab keep their normal meaning.
pub fn take_keys(ui: &mut Ui<'_>, accept: bool) -> CompletionKeys {
    CompletionKeys {
        up: ui.take_key(Key::Up),
        down: ui.take_key(Key::Down),
        enter: accept && ui.take_key(Key::Enter),
        tab: accept && ui.take_key(Key::Tab),
        escape: ui.take_key(Key::Escape),
    }
}

/// Whether the configured completion shortcut was pressed while the SQL input is focused.
pub fn toggle_pressed(ui: &Ui<'_>, shortcut: Option<Shortcut>) -> bool {
    shortcut.is_some_and(|s| ui.input().shortcuts.contains(&s))
}

/// Keyword / string / number / comment / function background tints for `theme`.
///
/// CPUI's `highlight()` paints a background band behind the token while keeping the
/// text in `theme.foreground`, so these must be light washes rather than opaque
/// accent colours (which turn every `SELECT` into a solid blue block).
fn palette(theme: &Theme) -> [Color; 5] {
    [
        theme.accent.alpha(0.22),
        theme.success.alpha(0.16),
        theme.warning.alpha(0.18),
        theme.muted_foreground.alpha(0.10),
        theme.accent_hover.alpha(0.12),
    ]
}

/// Colour ranges for `sql`, limited so a huge script cannot slow the frame down.
pub fn highlight_sql(ui: &Ui<'_>, sql: &str) -> Vec<(Range<usize>, Color)> {
    const MAX_SPANS: usize = 4000;
    let [keyword, string, number, comment, function] = palette(&ui.theme());
    let mut spans = Vec::new();
    for (kind, range) in tokenize(sql) {
        let color = match kind {
            Token::Keyword => keyword,
            Token::String => string,
            Token::Number => number,
            Token::Comment => comment,
            Token::Function => function,
            Token::Word | Token::Quoted | Token::Param => continue,
        };
        spans.push((range, color));
        if spans.len() >= MAX_SPANS {
            break;
        }
    }
    spans
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    Keyword,
    Function,
    String,
    Number,
    Comment,
    Word,
    Quoted,
    Param,
}

fn tokenize(sql: &str) -> Vec<(Token, Range<usize>)> {
    let bytes = sql.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        // Line comment
        if b == b'-' && bytes.get(i + 1) == Some(&b'-') {
            let start = i;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            out.push((Token::Comment, start..i));
            continue;
        }
        // Block comment
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push((Token::Comment, start..i));
            continue;
        }
        // String literal, with doubled quotes as the escape
        if b == b'\'' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    if bytes.get(i + 1) == Some(&b'\'') {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push((Token::String, start..i));
            continue;
        }
        // Quoted identifier
        if b == b'"' || b == b'`' || b == b'[' {
            let close = if b == b'[' { b']' } else { b };
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == close {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push((Token::Quoted, start..i));
            continue;
        }
        // Positional / named parameter
        if b == b'?' || (b == b'$' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i].is_ascii_alphabetic()) {
                i += 1;
            }
            out.push((Token::Param, start..i));
            continue;
        }
        // Number
        if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            out.push((Token::Number, start..i));
            continue;
        }
        // Word
        if b.is_ascii_alphabetic() || b == b'_' || b >= 0x80 {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'_'
                    || bytes[i] == b'$'
                    || bytes[i] >= 0x80)
            {
                i += 1;
            }
            let word = sql[start..i].to_ascii_lowercase();
            let mut next = i;
            while next < bytes.len() && bytes[next].is_ascii_whitespace() {
                next += 1;
            }
            let kind = if KEYWORDS.contains(&word.as_str()) {
                Token::Keyword
            } else if FUNCTIONS.contains(&word.as_str())
                || (bytes.get(next) == Some(&b'(') && !word.is_empty())
            {
                Token::Function
            } else {
                Token::Word
            };
            out.push((kind, start..i));
            continue;
        }
        i += 1;
    }
    out
}

/// Whether `caret` sits inside a string literal or a comment, where completion would be noise.
pub fn in_literal_or_comment(sql: &str, caret: usize) -> bool {
    let caret = caret.min(sql.len());
    tokenize(sql).into_iter().any(|(kind, range)| {
        matches!(kind, Token::String | Token::Comment) && range.start < caret && caret < range.end
    })
}

/// The word being completed at `caret`: its start byte and typed prefix, plus a
/// `table.` qualifier when the word follows a dot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Context {
    pub start: usize,
    pub prefix: String,
    pub qualifier: Option<String>,
}

pub fn context(sql: &str, caret: usize) -> Context {
    let mut caret = caret.min(sql.len());
    while caret > 0 && !sql.is_char_boundary(caret) {
        caret -= 1;
    }
    let bytes = sql.as_bytes();
    let mut start = caret;
    while start > 0 && is_word_byte(bytes[start - 1]) {
        start -= 1;
    }
    let mut qualifier = None;
    if start > 0 && bytes[start - 1] == b'.' {
        let end = start - 1;
        let mut begin = end;
        while begin > 0 && is_word_byte(bytes[begin - 1]) {
            begin -= 1;
        }
        if begin < end {
            qualifier = Some(sql[begin..end].to_string());
        }
    }
    Context {
        start,
        prefix: sql[start..caret].to_string(),
        qualifier,
    }
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80
}

/// Words of `sql` with ASCII-lowercasing that keeps byte offsets stable.
fn words(sql: &str) -> Vec<(String, usize, usize)> {
    let bytes = sql.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' {
            // Skip string literals: their contents are not table names.
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    if bytes.get(i + 1) == Some(&b'\'') {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80 {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'_'
                    || bytes[i] == b'$'
                    || bytes[i] >= 0x80)
            {
                i += 1;
            }
            let word: String = sql[start..i]
                .chars()
                .map(|c| c.to_ascii_lowercase())
                .collect();
            out.push((word, start, i));
            continue;
        }
        i += 1;
    }
    out
}

/// `(table, alias)` pairs referenced by FROM / JOIN in `sql`.
pub fn referenced_tables(sql: &str) -> Vec<(String, Option<String>)> {
    const CLAUSE_END: &[&str] = &[
        "where",
        "group",
        "order",
        "limit",
        "having",
        "union",
        "join",
        "left",
        "right",
        "inner",
        "outer",
        "full",
        "cross",
        "on",
        "using",
        "set",
        "values",
        "returning",
        "offset",
        "fetch",
        "for",
        "window",
    ];
    let words = words(sql);
    let mut out: Vec<(String, Option<String>)> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        if words[i].0 == "from" || words[i].0 == "join" {
            let mut j = i + 1;
            if j < words.len() && words[j].0 == "only" {
                j += 1;
            }
            if j >= words.len() {
                break;
            }
            let mut table = words[j].0.clone();
            // schema.table
            if j + 1 < words.len() && sql[words[j].2..words[j + 1].1].trim() == "." {
                table = words[j + 1].0.clone();
                j += 1;
            }
            let mut alias = None;
            if j + 1 < words.len() {
                let next = &words[j + 1];
                let attached = sql[words[j].2..next.1].trim() == ".";
                if !attached {
                    if next.0 == "as" {
                        if j + 2 < words.len() {
                            alias = Some(words[j + 2].0.clone());
                            j += 2;
                        }
                    } else if !CLAUSE_END.contains(&next.0.as_str()) && next.0 != "," {
                        alias = Some(next.0.clone());
                        j += 1;
                    }
                }
            }
            out.push((table, alias));
            i = j + 1;
            continue;
        }
        i += 1;
    }
    out
}

fn matches(text: &str, prefix: &str) -> Option<usize> {
    if prefix.is_empty() {
        return Some(0);
    }
    let text = text.to_ascii_lowercase();
    let prefix = prefix.to_ascii_lowercase();
    if text.starts_with(&prefix) {
        Some(0)
    } else if text.contains(&prefix) {
        Some(1)
    } else {
        None
    }
}

/// Candidates for the word at `caret`: keywords, functions, tables and (after a
/// `table.` qualifier or a FROM clause) columns.
pub fn suggestions(
    wb: &mut Workbench,
    conn_id: Option<&str>,
    sql: &str,
    caret: usize,
) -> Vec<Suggestion> {
    let ctx = context(sql, caret);
    let prefix = ctx.prefix.trim();
    let mut found: Vec<(usize, Suggestion)> = Vec::new();

    if let Some(qualifier) = &ctx.qualifier {
        let qualifier = qualifier.to_ascii_lowercase();
        let tail = qualifier
            .rsplit('.')
            .next()
            .unwrap_or(&qualifier)
            .to_string();
        let resolved = referenced_tables(sql)
            .into_iter()
            .find(|(table, alias)| {
                alias.as_deref() == Some(qualifier.as_str())
                    || alias.as_deref() == Some(tail.as_str())
                    || table == &qualifier
                    || table == &tail
            })
            .map(|(table, _)| table)
            .unwrap_or_else(|| tail.clone());
        if let Some(cols) = wb.column_cache.get(&resolved) {
            for col in cols {
                if let Some(rank) = matches(&col.name, prefix) {
                    found.push((
                        rank,
                        Suggestion {
                            text: col.name.clone(),
                            insert: col.name.clone(),
                            kind: Kind::Column,
                            detail: format!("{} · {}", col.type_name, resolved),
                            caret_from_end: 0,
                        },
                    ));
                }
            }
        } else if let Some(conn) = conn_id {
            // Fetch once, so the next Ctrl+Space can offer the columns.
            wb.request_completion_columns(conn, &resolved);
        }
    } else {
        for (rank, keyword) in keywords(prefix) {
            found.push((
                rank,
                Suggestion {
                    text: keyword.to_uppercase(),
                    insert: keyword.to_uppercase(),
                    kind: Kind::Keyword,
                    detail: crate::i18n::tr("s0664"),
                    caret_from_end: 0,
                },
            ));
        }
        for (rank, function) in functions(prefix) {
            found.push((
                rank,
                Suggestion {
                    text: format!("{}()", function.to_uppercase()),
                    insert: format!("{}(", function.to_uppercase()),
                    kind: Kind::Function,
                    detail: crate::i18n::tr("s0665"),
                    caret_from_end: 0,
                },
            ));
        }
        for (table, schema) in wb.table_names(conn_id) {
            if let Some(rank) = matches(&table, prefix) {
                found.push((
                    rank + 2,
                    Suggestion {
                        text: table.clone(),
                        insert: table.clone(),
                        kind: Kind::Table,
                        detail: schema.clone().unwrap_or_else(|| crate::i18n::tr("s0667")),
                        caret_from_end: 0,
                    },
                ));
            }
            if let Some(schema) = schema {
                let qualified = format!("{schema}.{table}");
                if let Some(rank) = matches(&qualified, prefix) {
                    found.push((
                        rank + 2,
                        Suggestion {
                            text: qualified.clone(),
                            insert: qualified,
                            kind: Kind::Table,
                            detail: crate::i18n::tr_args("s0974", &[("schema", &(schema))]),
                            caret_from_end: 0,
                        },
                    ));
                }
            }
        }
        for snippet in &wb.snippets {
            let rank = matches(&snippet.prefix, prefix).or_else(|| matches(&snippet.title, prefix));
            if let Some(rank) = rank {
                let (body, caret) = crate::snippets::expand(&snippet.body);
                let caret_from_end = caret.map(|c| body.len().saturating_sub(c)).unwrap_or(0);
                found.push((
                    rank + 4,
                    Suggestion {
                        text: snippet.prefix.clone(),
                        insert: body,
                        kind: Kind::Snippet,
                        detail: crate::i18n::tr_args("s0912", &[("arg0", &snippet.title)]),
                        caret_from_end,
                    },
                ));
            }
        }
        // Columns of the tables already named in this statement.
        let tables = referenced_tables(sql);
        for (table, _) in &tables {
            if let Some(cols) = wb.column_cache.get(table) {
                for col in cols {
                    if let Some(rank) = matches(&col.name, prefix) {
                        found.push((
                            rank + 3,
                            Suggestion {
                                text: col.name.clone(),
                                insert: col.name.clone(),
                                kind: Kind::Column,
                                detail: format!("{} · {}", col.type_name, table),
                                caret_from_end: 0,
                            },
                        ));
                    }
                }
            }
        }
        for (table, _) in &tables {
            if !wb.column_cache.contains_key(table)
                && let Some(conn) = conn_id
            {
                wb.request_completion_columns(conn, table);
            }
        }
    }

    found.sort_by_key(|a| a.0);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (_, item) in found {
        if seen.insert(item.text.to_ascii_lowercase()) {
            out.push(item);
            if out.len() >= 40 {
                break;
            }
        }
    }
    out
}

/// Replaces the word at the caret with `item` and leaves the caret in a useful spot.
pub fn apply_choice(ui: &mut Ui<'_>, input: &Response, sql: &str, caret: usize, item: &Suggestion) {
    let ctx = context(sql, caret);
    let end = caret.min(sql.len());
    ui.replace_text(input, ctx.start..end, &item.insert);
    let position = ctx.start + item.insert.len().saturating_sub(item.caret_from_end);
    ui.select_text(input, position..position);
}

fn keywords(prefix: &str) -> Vec<(usize, &'static str)> {
    let mut out: Vec<_> = KEYWORDS
        .iter()
        .filter_map(|k| matches(k, prefix).map(|rank| (rank, *k)))
        .collect();
    out.sort_by_key(|a| a.0);
    out
}

fn functions(prefix: &str) -> Vec<(usize, &'static str)> {
    let mut out: Vec<_> = FUNCTIONS
        .iter()
        .filter_map(|f| matches(f, prefix).map(|rank| (rank + 1, *f)))
        .collect();
    out.sort_by_key(|a| a.0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_use_soft_translucent_tints() {
        for theme in [Theme::dark(), Theme::light()] {
            for color in palette(&theme) {
                assert!(color.a <= 0.25, "SQL highlight tint too heavy: {color:?}");
            }
        }
        assert_eq!(palette(&Theme::dark())[0].a, 0.22);
    }

    #[test]
    fn highlights_keywords_strings_numbers_and_comments() {
        let sql = "SELECT id, 'a''b' FROM t -- note\nWHERE n = 42";
        let kinds = tokenize(sql);
        assert!(
            kinds
                .iter()
                .any(|(k, r)| *k == Token::Keyword && &sql[r.clone()] == "SELECT")
        );
        assert!(
            kinds
                .iter()
                .any(|(k, r)| *k == Token::Keyword && &sql[r.clone()] == "WHERE")
        );
        assert!(
            kinds
                .iter()
                .any(|(k, r)| *k == Token::String && &sql[r.clone()] == "'a''b'")
        );
        assert!(
            kinds
                .iter()
                .any(|(k, r)| *k == Token::Number && &sql[r.clone()] == "42")
        );
        assert!(
            kinds
                .iter()
                .any(|(k, r)| *k == Token::Comment && &sql[r.clone()] == "-- note")
        );
    }

    #[test]
    fn completes_the_word_before_the_caret() {
        let sql = "SELECT u.na FROM users u";
        let caret = sql.find("na ").unwrap() + 2;
        let ctx = context(sql, caret);
        assert_eq!(ctx.prefix, "na");
        assert_eq!(ctx.start, sql.find("na ").unwrap());
        assert_eq!(ctx.qualifier.as_deref(), Some("u"));
    }

    #[test]
    fn resolves_aliases_in_from_and_join() {
        let tables = referenced_tables("select * from app.users u join orders o on o.uid = u.id");
        assert_eq!(tables[0], ("users".to_string(), Some("u".to_string())));
        assert_eq!(tables[1], ("orders".to_string(), Some("o".to_string())));
    }

    #[test]
    fn qualifies_the_word_after_a_dot() {
        let ctx = context("select a.b", 10);
        assert_eq!(ctx.prefix, "b");
        assert_eq!(ctx.qualifier.as_deref(), Some("a"));
        let ctx = context("select ab", 9);
        assert_eq!(ctx.prefix, "ab");
        assert!(ctx.qualifier.is_none());
    }

    #[test]
    fn prefix_ranking_prefers_starts_with() {
        assert_eq!(matches("select", "se"), Some(0));
        assert_eq!(matches("insert_select", "se"), Some(1));
        assert_eq!(matches("update", "se"), None);
    }
}
