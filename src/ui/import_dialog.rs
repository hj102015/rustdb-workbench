use cpui::{IconName, TableColumn, Ui};

use crate::app::{ImportStage, Workbench};

pub fn render(wb: &mut Workbench, ui: &mut Ui<'_>) {
    let Some(dlg) = wb.transfer.import.as_mut() else { return };
    let mut choose_file = false;
    let mut reload = false;
    let mut start = false;
    let mut stop = false;
    let mut close = false;

    let source_info = dlg.source.as_ref().map(|s| {
        format!(
            "{} · {} · {} · {} 列",
            s.file_name, s.encoding_label, delimiter_label(s.delimiter), s.headers.len()
        )
    }).unwrap_or_else(|| "尚未选择文件".into());
    let sheets = dlg.source.as_ref().map(|s| s.sheets.clone()).unwrap_or_default();
    let headers = dlg.source.as_ref().map(|s| s.headers.clone()).unwrap_or_default();
    let preview = dlg.source.as_ref().map(|s| s.preview.clone()).unwrap_or_default();
    let target_names: Vec<String> = dlg.target_columns.iter().map(|c| c.name.clone()).collect();
    let mapping = dlg.mapping.clone();
    let has_header = dlg.has_header;
    let empty_as_null = dlg.empty_as_null;
    let stop_on_error = dlg.stop_on_error;
    let sheet = dlg.sheet.clone();
    let batch_idx = match dlg.batch_size {
        100 => 0, 500 => 1, 1000 => 2, 2000 => 3, _ => 4,
    };
    let batch_options = [
        (0usize, "100 行/批"), (1, "500 行/批"), (2, "1000 行/批"),
        (3, "2000 行/批"), (4, "5000 行/批"),
    ];
    let stage = dlg.stage;
    let message = dlg.message.clone();
    let sent_rows = dlg.sent_rows;
    let inserted = dlg.inserted;
    let failed = dlg.failed;
    let errors = dlg.errors.clone();
    let scope = dlg.schema.clone().or_else(|| dlg.catalog.clone()).unwrap_or_default();
    let conn_label = wb.config.connections.iter()
        .find(|c| c.id == dlg.conn_id)
        .map(|c| c.name.clone())
        .unwrap_or_else(|| dlg.conn_id.clone());

    ui.dialog("import-data").title("导入数据（CSV / Excel）").children(|ui| {
        ui.column().w_fill().gap(10).children(|ui| {
            ui.text(format!("连接：{conn_label}{}", if scope.is_empty() { String::new() } else { format!(" · {scope}") }))
                .text_sm().muted();

            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text("目标表").w(70);
                ui.text_input(&mut dlg.table).placeholder("表名").w_fill();
            });

            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.button("选择文件…").icon(IconName::FolderOpen).small().clicked().then(|| choose_file = true);
                ui.text(source_info).text_sm().muted();
            });

            if sheets.len() > 1 {
                let mut sheet_choice = sheet.clone();
                let options: Vec<(String, String)> = sheets.iter().map(|s| (s.clone(), s.clone())).collect();
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text("工作表").w(70);
                    if ui.select(&mut sheet_choice, &options).changed() {
                        dlg.sheet = sheet_choice;
                        reload = true;
                    }
                });
            }

            ui.row().gap(14).children(|ui| {
                let mut hdr = has_header;
                if ui.checkbox(&mut hdr, "首行是表头").changed() {
                    dlg.has_header = hdr;
                    reload = true;
                }
                let mut empty = empty_as_null;
                if ui.checkbox(&mut empty, "空单元格视为 NULL").changed() {
                    dlg.empty_as_null = empty;
                }
                let mut stop_err = stop_on_error;
                if ui.checkbox(&mut stop_err, "遇错停止").changed() {
                    dlg.stop_on_error = stop_err;
                }
            });

            let mut chosen_batch = batch_idx;
            ui.row().gap(8).items_center().children(|ui| {
                ui.text("批次大小").w(70);
                if ui.select(&mut chosen_batch, &batch_options).changed() {
                    dlg.batch_size = match chosen_batch { 0 => 100, 1 => 500, 2 => 1000, 3 => 2000, _ => 5000 };
                }
            });

            if !headers.is_empty() {
                ui.text("列映射（源文件列 → 目标表列）").font_medium();
                let cols = [
                    TableColumn::new("源文件列").w(160),
                    TableColumn::new("示例值").w(160),
                    TableColumn::new("映射到目标列").w_fill(),
                ];
                let target_options: Vec<(usize, String)> = std::iter::once((usize::MAX, "（忽略）".to_string()))
                    .chain(target_names.iter().enumerate().map(|(i, n)| (i, n.clone())))
                    .collect();
                ui.table(&cols, headers.len()).h(150).show(|row, i| {
                    row.text(&headers[i]);
                    let sample = preview.first()
                        .and_then(|r| r.get(i))
                        .and_then(|v| v.as_deref())
                        .unwrap_or("");
                    row.text(sample).muted();
                    row.cell(|ui| {
                        let mut value = mapping.get(i).copied().unwrap_or(usize::MAX);
                        if ui.select(&mut value, &target_options).changed() {
                            if let Some(slot) = dlg.mapping.get_mut(i) {
                                *slot = value;
                            }
                            dlg.mapping_touched = true;
                        }
                    });
                });
            } else {
                ui.text("选择 CSV / Excel 文件后将显示列映射与数据预览")
                    .text_sm().muted();
            }

            if stage != ImportStage::Configure {
                ui.separator();
                ui.text(format!(
                    "已发送 {sent_rows} 行 · 成功 {inserted} 行 · 失败 {failed} 行"
                ));
                if !message.is_empty() {
                    ui.text(&message).text_sm();
                }
                if !errors.is_empty() {
                    ui.scroll().h(100).w_fill().children(|ui| {
                        for e in &errors {
                            ui.text(e).text_sm().muted();
                        }
                    });
                }
            }

            ui.separator();
            ui.row().w_fill().gap(8).children(|ui| {
                ui.spacer();
                match stage {
                    ImportStage::Running => {
                        if ui.button("停止后续批次").small().clicked() {
                            stop = true;
                        }
                        // Never trap the user: the wizard can always be closed, even if a
                        // batch is still running or no response will arrive any more.
                        if ui.button("关闭").small().clicked() {
                            close = true;
                        }
                    }
                    _ => {
                        if ui.button("取消").small().clicked() {
                            close = true;
                        }
                        if ui.button("开始导入").primary().small().clicked() {
                            start = true;
                        }
                    }
                }
            });
        });
    });

    if close {
        wb.transfer.import = None;
        ui.close_dialog("import-data");
        if stage == ImportStage::Running {
            wb.toast = Some((
                "已关闭导入窗口：当前批次仍会在数据库执行完，后续批次不再发送".into(),
                false,
            ));
        }
    } else if choose_file {
        wb.transfer.import_open_pending = true;
    } else if reload {
        wb.reload_import_file();
    } else if start {
        wb.start_import();
    } else if stop {
        if let Some(dlg) = wb.transfer.import.as_mut() {
            dlg.cancel_requested = true;
        }
    }
}

fn delimiter_label(d: u8) -> &'static str {
    match d {
        b';' => "分号分隔",
        b'\t' => "制表符分隔",
        _ => "逗号分隔",
    }
}
