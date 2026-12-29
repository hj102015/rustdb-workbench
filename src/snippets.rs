//! Persistent SQL snippets stored in `snippets.json` next to `config.json`.

use serde::{Deserialize, Serialize};

use crate::config;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub title: String,
    pub prefix: String,
    pub body: String,
}

pub fn snippets_path() -> std::path::PathBuf {
    config::config_dir().join("snippets.json")
}

pub fn default_snippets() -> Vec<Snippet> {
    vec![
        Snippet {
            title: crate::i18n::tr("s0204"),
            prefix: "sel".into(),
            body: "SELECT ${1:*} FROM ${2:table_name} LIMIT ${3:100};".into(),
        },
        Snippet {
            title: crate::i18n::tr("s0205"),
            prefix: "whr".into(),
            body: "SELECT ${1:columns} FROM ${2:table_name}\nWHERE ${3:id} = ${4:1};".into(),
        },
        Snippet {
            title: crate::i18n::tr("s0206"),
            prefix: "lj".into(),
            body: "SELECT ${1:a.*}\nFROM ${2:left_table} a\nLEFT JOIN ${3:right_table} b ON a.${4:id} = b.${5:left_id};".into(),
        },
        Snippet {
            title: crate::i18n::tr("s0207"),
            prefix: "grp".into(),
            body: "SELECT ${1:column}, COUNT(*) AS cnt\nFROM ${2:table_name}\nGROUP BY ${1:column}\nORDER BY cnt DESC;".into(),
        },
        Snippet {
            title: crate::i18n::tr("s0208"),
            prefix: "ins".into(),
            body: "INSERT INTO ${1:table_name} (${2:col1}, ${3:col2})\nVALUES (${4:val1}, ${5:val2});".into(),
        },
        Snippet {
            title: crate::i18n::tr("s0209"),
            prefix: "upd".into(),
            body: "UPDATE ${1:table_name}\nSET ${2:column} = ${3:value}\nWHERE ${4:id} = ${5:1};".into(),
        },
        Snippet {
            title: crate::i18n::tr("s0210"),
            prefix: "del".into(),
            body: "DELETE FROM ${1:table_name}\nWHERE ${2:id} = ${3:1};".into(),
        },
        Snippet {
            title: crate::i18n::tr("s0211"),
            prefix: "cte".into(),
            body: "WITH ${1:cte_name} AS (\n  SELECT ${2:columns} FROM ${3:table_name}\n)\nSELECT * FROM ${1:cte_name};".into(),
        },
    ]
}

pub fn load_snippets() -> Vec<Snippet> {
    load_snippets_from(snippets_path())
}

pub fn load_snippets_from(path: std::path::PathBuf) -> Vec<Snippet> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return default_snippets();
    };
    match serde_json::from_str::<Vec<Snippet>>(&text) {
        Ok(list) => list,
        Err(_) => default_snippets(),
    }
}

pub fn save_snippets(list: &[Snippet]) -> std::io::Result<()> {
    save_snippets_to(snippets_path(), list)
}

pub fn save_snippets_to(path: std::path::PathBuf, list: &[Snippet]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text =
        serde_json::to_string_pretty(list).map_err(|e| std::io::Error::other(e.to_string()))?;
    std::fs::write(path, text)
}

/// Expands `${1:default}` / `${name:default}` placeholders into editable text.
/// Returns the expanded SQL and the byte offset of the first placeholder.
pub fn expand(body: &str) -> (String, Option<usize>) {
    let mut out = String::new();
    let mut first = None;
    let mut rest = body;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        let inner = &rest[start + 2..start + end];
        let default = inner.split_once(':').map(|(_, d)| d).unwrap_or(inner);
        if first.is_none() {
            first = Some(out.len());
        }
        out.push_str(default);
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    (out, first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_placeholders_and_tracks_first_caret() {
        let (text, caret) = expand("SELECT ${1:*} FROM ${2:users};");
        assert_eq!(text, "SELECT * FROM users;");
        assert_eq!(caret, Some(7));
    }

    #[test]
    fn save_and_load_roundtrip() {
        let path = std::env::temp_dir().join(format!(
            "rwb-snippets-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let list = vec![Snippet {
            title: "T".into(),
            prefix: "t".into(),
            body: "SELECT 1;".into(),
        }];
        save_snippets_to(path.clone(), &list).unwrap();
        assert_eq!(load_snippets_from(path.clone()), list);
        let _ = std::fs::remove_file(path);
    }
}
