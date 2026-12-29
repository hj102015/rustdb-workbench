//! 本地 SQL 文件库：递归列出 `.sql` 脚本，供侧边栏快速检索与打开。

use std::path::{Path, PathBuf};

/// 递归列出目录下的 `.sql` 文件（最多 500 个，按路径排序）。
pub fn list_sql_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if out.len() < 500 {
                    stack.push(path);
                }
            } else if kind.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("sql"))
            {
                out.push(path);
                if out.len() >= 500 {
                    break;
                }
            }
        }
    }
    out.sort();
    out
}

/// 相对库根目录的展示名。
pub fn display_name(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_sql_files_recursively() {
        let dir = std::env::temp_dir().join(format!("rustdb-sql-lib-{}", std::process::id()));
        let _ = std::fs::create_dir_all(dir.join("sub"));
        let _ = std::fs::write(dir.join("a.sql"), "select 1;");
        let _ = std::fs::write(dir.join("b.txt"), "ignored");
        let _ = std::fs::write(dir.join("sub").join("c.SQL"), "select 2;");
        let files = list_sql_files(&dir);
        assert_eq!(files.len(), 2);
        assert_eq!(display_name(&dir, &files[1]), "sub/c.SQL");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
