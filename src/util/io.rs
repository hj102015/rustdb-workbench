//! IO 辅助：CSV 导出与打开外部链接。

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::bridge::protocol::ResultSetBlock;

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
