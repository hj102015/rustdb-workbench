//! 单元格完整内容查看对话框。

use cpui::{FileDialog, Ui};

use crate::app::Workbench;

pub fn hex_decode(hex: &str) -> Option<Vec<u8>> {
    let b = hex.as_bytes();
    if !b.len().is_multiple_of(2) {
        return None;
    }
    (0..b.len())
        .step_by(2)
        .map(|i| {
            let hi = (b[i] as char).to_digit(16)?;
            let lo = (b[i + 1] as char).to_digit(16)?;
            Some((hi * 16 + lo) as u8)
        })
        .collect()
}

pub fn hex_to_text(hex: &str) -> String {
    match hex_decode(hex) {
        Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        None => hex.to_string(),
    }
}

/// 将常见二进制图像列解码为 CPUI 位图；非可识别图像返回 None。
fn image_bitmap(view: &crate::model::CellView) -> Option<cpui::Bitmap> {
    if !view.binary || view.hex_mode {
        return None;
    }
    let kind = crate::ui::data_grid::view::image_kind_from_hex(&view.value)?;
    let bytes = hex_decode(&view.value)?;
    match kind {
        "png" => cpui::Bitmap::from_png(&bytes).ok(),
        // CPUI 仅启用 png 特性，其他格式仅展示类型与十六进制/文本。
        _ => None,
    }
}

pub fn cell_view_dialog(wb: &mut Workbench, ui: &mut Ui<'_>) {
    if wb.cell_view.is_some() && !ui.is_dialog_open("cell-value") {
        ui.open_dialog("cell-value");
    }
    if wb.cell_save_pending {
        wb.cell_save_pending = false;
        let name = wb
            .cell_view
            .as_ref()
            .map(|v| format!("{}-{}.txt", v.table, v.column))
            .unwrap_or_else(|| "cell.txt".into());
        ui.show_file_dialog("save_cell", FileDialog::save_file().file_name(&name));
    }
    if let Some(paths) = ui.file_dialog_result("save_cell")
        && let Some(path) = paths.first()
        && let Some(view) = wb.cell_view.as_ref()
    {
        let result = if view.binary && !view.hex_mode {
            hex_decode(&view.value)
                .ok_or_else(|| crate::i18n::tr("s0229").to_string())
                .and_then(|bytes| std::fs::write(path, bytes).map_err(|e| e.to_string()))
        } else {
            std::fs::write(path, &view.value).map_err(|e| e.to_string())
        };
        match result {
            Ok(()) => wb.status = crate::i18n::tr_args("s0867", &[("arg0", &path.display())]),
            Err(e) => wb.toast = Some((crate::i18n::tr_args("s1000", &[("e", &(e))]), true)),
        }
    }
    let Some(mut view) = wb.cell_view.clone() else {
        return;
    };
    if ui.dialog_dismissed("cell-value") {
        wb.cell_view = None;
        ui.close_dialog("cell-value");
        return;
    }
    let mut close = false;
    ui.dialog("cell-value")
        .title(crate::i18n::tr_args(
            "s0868",
            &[("arg0", &view.table), ("arg1", &view.column)],
        ))
        .children(|ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                ui.text(&view.status).text_sm().muted();
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(format!("{} · {}", view.column, view.column_type))
                        .text_sm()
                        .muted();
                    if !view.column_remark.is_empty() {
                        ui.text(crate::i18n::tr_args(
                            "s0869",
                            &[("arg0", &view.column_remark)],
                        ))
                        .text_sm()
                        .muted();
                    }
                    ui.spacer();
                    ui.text(crate::i18n::tr_args("s0870", &[("arg0", &view.length)]))
                        .text_sm()
                        .muted();
                });
                if view.binary {
                    ui.row().w_fill().gap(6).children(|ui| {
                        if ui.button(crate::i18n::tr("s0230")).small().clicked() {
                            view.hex_mode = true;
                        }
                        if ui.button(crate::i18n::tr("s0231")).small().clicked() {
                            view.hex_mode = false;
                        }
                        if let Some(kind) = view.image_kind {
                            ui.text(crate::i18n::tr_args("s0985", &[("kind", &(kind))]))
                                .text_sm()
                                .muted();
                        }
                    });
                } else {
                    let mut fmt = view.format_json;
                    if ui.checkbox(&mut fmt, crate::i18n::tr("s0232")).changed() {
                        view.format_json = fmt;
                    }
                }
                let content = if view.binary && !view.hex_mode {
                    hex_to_text(&view.value)
                } else if view.format_json {
                    crate::ui::data_grid::view::format_json_if_valid(&view.value)
                } else {
                    view.value.clone()
                };
                let bitmap = image_bitmap(&view);
                if let Some(bitmap) = &bitmap {
                    ui.image(bitmap).w(240).h(240);
                }
                let mut shown: String = content.chars().take(200_000).collect();
                if shown.len() < content.len() {
                    ui.text(crate::i18n::tr("s0233")).text_sm().muted();
                }
                ui.textarea(&mut shown).mono().read_only().w_fill().h(300);
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button(crate::i18n::tr("s0234")).small().clicked() {
                        wb.cell_save_pending = true;
                    }
                    if ui.button(crate::i18n::tr("s0235")).small().clicked() {
                        close = true;
                    }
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
