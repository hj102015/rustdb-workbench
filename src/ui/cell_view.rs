//! 单元格完整内容查看对话框。


use cpui::{FileDialog, Ui};

use crate::app::{Workbench};

pub fn hex_decode(hex: &str) -> Option<Vec<u8>> {
    let b = hex.as_bytes();
    if b.len() % 2 != 0 { return None; }
    (0..b.len()).step_by(2).map(|i| {
        let hi = (b[i] as char).to_digit(16)?;
        let lo = (b[i + 1] as char).to_digit(16)?;
        Some((hi * 16 + lo) as u8)
    }).collect()
}

pub fn hex_to_text(hex: &str) -> String {
    match hex_decode(hex) {
        Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        None => hex.to_string(),
    }
}

pub fn cell_view_dialog(wb: &mut Workbench, ui: &mut Ui<'_>) {
    if wb.cell_view.is_some() && !ui.is_dialog_open("cell-value") {
        ui.open_dialog("cell-value");
    }
    if wb.cell_save_pending {
        wb.cell_save_pending = false;
        let name = wb.cell_view.as_ref()
            .map(|v| format!("{}-{}.txt", v.table, v.column))
            .unwrap_or_else(|| "cell.txt".into());
        ui.show_file_dialog("save_cell", FileDialog::save_file().file_name(&name));
    }
    if let Some(paths) = ui.file_dialog_result("save_cell") {
        if let Some(path) = paths.first() {
            if let Some(view) = wb.cell_view.as_ref() {
                let result = if view.binary && !view.hex_mode {
                    hex_decode(&view.value)
                        .ok_or_else(|| "十六进制内容无效".to_string())
                        .and_then(|bytes| std::fs::write(path, bytes).map_err(|e| e.to_string()))
                } else {
                    std::fs::write(path, &view.value).map_err(|e| e.to_string())
                };
                match result {
                    Ok(()) => wb.status = format!("已保存 {}", path.display()),
                    Err(e) => wb.toast = Some((format!("保存失败: {e}"), true)),
                }
            }
        }
    }
    let Some(mut view) = wb.cell_view.clone() else { return };
    if ui.dialog_dismissed("cell-value") {
        wb.cell_view = None;
        ui.close_dialog("cell-value");
        return;
    }
    let mut close = false;
    ui.dialog("cell-value")
        .title(format!("{} · {} · 完整单元格", view.table, view.column))
        .children(|ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                ui.text(&view.status).text_sm().muted();
                if view.binary {
                    ui.row().w_fill().gap(6).children(|ui| {
                        if ui.button("十六进制").small().clicked() { view.hex_mode = true; }
                        if ui.button("UTF-8 文本预览").small().clicked() { view.hex_mode = false; }
                    });
                }
                let content = if view.binary && !view.hex_mode {
                    hex_to_text(&view.value)
                } else {
                    view.value.clone()
                };
                let mut shown: String = content.chars().take(200_000).collect();
                if shown.len() < content.len() {
                    ui.text("内容过长，仅预览前 200000 字符；另存文件会写出完整内容").text_sm().muted();
                }
                ui.textarea(&mut shown).mono().read_only().w_fill().h(300);
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button("另存为文件").small().clicked() { wb.cell_save_pending = true; }
                    if ui.button("关闭").small().clicked() { close = true; }
                });
            });
        });
    if close {
        wb.cell_view = None;
        ui.close_dialog("cell-value");
    } else {
        wb.cell_view = Some(view);
    }
}
