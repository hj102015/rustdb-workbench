//! IO 辅助：CSV 导出与打开外部链接。

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::bridge::protocol::ResultSetBlock;

/// A cell that Excel / LibreOffice would evaluate as a formula once the CSV is opened.
/// A leading `-` is only safe when the whole cell is a number: `-5` is data, while
/// `-1+cmd|' /C calc'!A0` is the classic spreadsheet injection payload.
fn looks_like_formula(text: &str) -> bool {
    match text.chars().next() {
        Some('=') | Some('+') | Some('@') => true,
        Some('-') => text.parse::<f64>().is_err(),
        Some('\t') | Some('\r') => true,
        _ => false,
    }
}

fn csv_cell(value: &Option<String>) -> String {
    let raw = value.as_deref().unwrap_or("");
    // Neutralise formulas so a hostile table cannot run commands when the export is
    // opened in a spreadsheet (CSV injection). The leading quote is Excel's text marker.
    let text = if looks_like_formula(raw) {
        format!("'{raw}")
    } else {
        raw.to_string()
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

pub fn export_csv(block: &ResultSetBlock, path: &Path) -> io::Result<()> {
    let mut file = BufWriter::new(File::create(path)?);
    // UTF-8 BOM helps Excel on Windows display Chinese correctly.
    file.write_all(b"\xEF\xBB\xBF")?;
    let header: Vec<String> = block
        .columns
        .iter()
        .map(|c| {
            csv_cell(&Some(if c.label.is_empty() {
                c.name.clone()
            } else {
                c.label.clone()
            }))
        })
        .collect();
    writeln!(file, "{}", header.join(","))?;
    for row in &block.rows {
        let cells: Vec<String> = row.iter().map(csv_cell).collect();
        writeln!(file, "{}", cells.join(","))?;
    }
    file.flush()
}

/// Opens a local directory in the system file manager without blocking the UI thread.
pub fn open_dir(path: &Path) -> Result<(), String> {
    let null = || std::process::Stdio::null();
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("explorer")
        .arg(path)
        .stdout(null())
        .stderr(null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开目录: {e}"));
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open")
        .arg(path)
        .stdout(null())
        .stderr(null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开目录: {e}"));
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open")
        .arg(path)
        .stdout(null())
        .stderr(null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开目录: {e}"));
    result
}

/// Opens an HTTP(S) URL in the user's default browser without blocking the UI thread.
pub fn open_url(url: &str) -> Result<(), String> {
    if (!url.starts_with("https://") && !url.starts_with("http://"))
        || url.contains('"')
        || url.contains('\n')
        || url.contains('\r')
    {
        return Err(crate::i18n::tr("s0822"));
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
