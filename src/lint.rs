//! Lightweight static SQL checks for the editor (no server round trip).

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlIssue {
    pub severity: Severity,
    pub message: String,
    pub offset: usize,
    pub len: usize,
}

#[derive(Debug, Clone)]
struct Word {
    text: String,
    offset: usize,
    len: usize,
}

struct Scan {
    words: Vec<Word>,
    parens: Vec<usize>,
    unclosed_quote: Option<(usize, char)>,
    unclosed_comment: Option<usize>,
    extra_paren: Option<usize>,
    double_eq: Option<usize>,
    stars: Vec<usize>,
}

fn scan(sql: &str) -> Scan {
    let b = sql.as_bytes();
    let mut out = Scan {
        words: Vec::new(),
        parens: Vec::new(),
        unclosed_quote: None,
        unclosed_comment: None,
        extra_paren: None,
        double_eq: None,
        stars: Vec::new(),
    };
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'-' && b.get(i + 1) == Some(&b'-') {
            i += 2;
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let start = i;
            i += 2;
            let mut closed = false;
            while i < b.len() {
                if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                out.unclosed_comment = Some(start);
            }
            continue;
        }
        if c == b'\'' || c == b'"' || c == b'`' {
            let start = i;
            let quote = c;
            i += 1;
            let mut closed = false;
            while i < b.len() {
                if b[i] == quote {
                    if b.get(i + 1) == Some(&quote) {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                out.unclosed_quote = Some((start, quote as char));
            }
            continue;
        }
        if c == b'(' {
            out.parens.push(i);
            i += 1;
            continue;
        }
        if c == b')' {
            if out.parens.pop().is_none() && out.extra_paren.is_none() {
                out.extra_paren = Some(i);
            }
            i += 1;
            continue;
        }
        if c == b'=' && b.get(i + 1) == Some(&b'=') {
            if out.double_eq.is_none() {
                out.double_eq = Some(i);
            }
            i += 2;
            continue;
        }
        if c == b'*' {
            out.stars.push(i);
            i += 1;
            continue;
        }
        if c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80 {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] >= 0x80) {
                i += 1;
            }
            out.words.push(Word {
                text: sql[start..i].to_ascii_lowercase(),
                offset: start,
                len: i - start,
            });
            continue;
        }
        i += 1;
    }
    out
}

const TYPOS: &[(&str, &str)] = &[
    ("selec", "SELECT"),
    ("form", "FROM"),
    ("wher", "WHERE"),
    ("updat", "UPDATE"),
    ("insrt", "INSERT"),
    ("valus", "VALUES"),
    ("groub", "GROUP"),
    ("ordr", "ORDER"),
];

/// Checks `sql` for syntax hazards and common typing mistakes.
pub fn lint_sql(sql: &str) -> Vec<SqlIssue> {
    let mut issues = Vec::new();
    if sql.trim().is_empty() {
        return issues;
    }
    let s = scan(sql);
    if let Some((offset, quote)) = s.unclosed_quote {
        issues.push(SqlIssue {
            severity: Severity::Error,
            message: crate::i18n::tr_args("s0996", &[("quote", &(quote))]),
            offset,
            len: 1,
        });
    }
    if let Some(offset) = s.unclosed_comment {
        issues.push(SqlIssue {
            severity: Severity::Error,
            message: crate::i18n::tr("s0147"),
            offset,
            len: 2,
        });
    }
    if let Some(offset) = s.extra_paren {
        issues.push(SqlIssue {
            severity: Severity::Error,
            message: crate::i18n::tr("s0148"),
            offset,
            len: 1,
        });
    }
    if let Some(offset) = s.parens.last().copied() {
        issues.push(SqlIssue {
            severity: Severity::Error,
            message: crate::i18n::tr("s0149"),
            offset,
            len: 1,
        });
    }
    if let Some(offset) = s.double_eq {
        issues.push(SqlIssue {
            severity: Severity::Error,
            message: crate::i18n::tr("s0150"),
            offset,
            len: 2,
        });
    }
    for w in &s.words {
        if let Some((_, fix)) = TYPOS.iter().find(|(typo, _)| *typo == w.text) {
            issues.push(SqlIssue {
                severity: Severity::Warning,
                message: crate::i18n::tr_args(
                    "s0997",
                    &[("arg0", &(w.text.to_uppercase())), ("fix", &(fix))],
                ),
                offset: w.offset,
                len: w.len,
            });
        }
    }

    // Statement-level checks split on semicolons outside literals/comments.
    let mut start = 0;
    let mut depth: i32 = 0;
    let mut segments = Vec::new();
    for (i, c) in sql.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ';' if depth == 0 => {
                segments.push((start, i));
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < sql.len() {
        segments.push((start, sql.len()));
    }

    for (from, to) in segments {
        let stmt = &sql[from..to];
        let words: Vec<&Word> = s
            .words
            .iter()
            .filter(|w| w.offset >= from && w.offset + w.len <= to)
            .collect();
        if words.is_empty() {
            continue;
        }
        let first = words[0].text.as_str();
        if first == "select" {
            let from_off = words
                .iter()
                .find(|w| w.text == "from")
                .map(|w| w.offset)
                .unwrap_or(to);
            let select_off = words[0].offset;
            let star =
                s.stars.iter().copied().find(|&o| {
                    o >= select_off && o < from_off && !sql[..o].trim_end().ends_with('(')
                });
            if let Some(offset) = star {
                issues.push(SqlIssue {
                    severity: Severity::Warning,
                    message: crate::i18n::tr("s0151"),
                    offset,
                    len: 1,
                });
            }
        }
        if (first == "update" || first == "delete") && !words[1..].iter().any(|w| w.text == "where")
        {
            issues.push(SqlIssue {
                severity: Severity::Error,
                message: crate::i18n::tr_args("s0853", &[("arg0", &first.to_uppercase())]),
                offset: words[0].offset,
                len: words[0].len,
            });
        }
        if words.windows(4).any(|w| {
            w[0].text == "where" && w[1].text == "1" && w[2].text == "=" && w[3].text == "1"
        }) && let Some(pos) = stmt.to_ascii_lowercase().find("where 1 = 1")
        {
            issues.push(SqlIssue {
                severity: Severity::Warning,
                message: crate::i18n::tr("s0152"),
                offset: from + pos,
                len: 11,
            });
        }
        if first == "drop" || first == "truncate" {
            issues.push(SqlIssue {
                severity: Severity::Warning,
                message: crate::i18n::tr_args("s0854", &[("arg0", &first.to_uppercase())]),
                offset: words[0].offset,
                len: words[0].len,
            });
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_unclosed_quote_and_paren() {
        let issues = lint_sql("SELECT * FROM users WHERE name = 'Alice");
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Error && i.message.contains("引号"))
        );
        let issues = lint_sql("SELECT (id FROM users");
        assert!(issues.iter().any(|i| i.message.contains("未闭合的左括号")));
        let issues = lint_sql("SELECT id) FROM users");
        assert!(issues.iter().any(|i| i.message.contains("多余的右括号")));
    }

    #[test]
    fn warns_on_select_star_and_missing_where() {
        let issues = lint_sql("SELECT * FROM users;");
        assert!(issues.iter().any(|i| i.message.contains("SELECT *")));
        let issues = lint_sql("DELETE FROM users;");
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Error && i.message.contains("WHERE"))
        );
        let issues = lint_sql("DELETE FROM users WHERE id = 1;");
        assert!(issues.is_empty());
    }

    #[test]
    fn detects_double_equals_and_typos() {
        let issues = lint_sql("SELEC id FROM users WHERE id == 1");
        assert!(issues.iter().any(|i| i.message.contains("单个 =")));
        assert!(issues.iter().any(|i| i.message.contains("SELECT")));
    }

    #[test]
    fn ignores_keywords_inside_literals_and_comments() {
        let issues = lint_sql("SELECT id FROM users WHERE name = 'DELETE FROM x' -- UPDATE y\n");
        assert!(issues.is_empty(), "{issues:?}");
    }
}
