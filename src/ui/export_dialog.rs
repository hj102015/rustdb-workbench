//! SQL 导出对话框。


use cpui::{Ui};

use crate::app::{ExportFormat, Workbench};

pub fn export_sql_dialog(wb: &mut Workbench, ui: &mut Ui<'_>) {
    if wb.transfer.export.is_none() {
        return;
    }
    if ui.dialog_dismissed("export-sql") {
        wb.transfer.export = None;
        return;
    }
    let Some(mut dialog) = wb.transfer.export.clone() else { return };
    let mut start = false;
    let mut cancel = false;
    let target = dialog
        .schema
        .clone()
        .or_else(|| dialog.catalog.clone())
        .unwrap_or_else(|| "当前连接".into());
    let tables = dialog.tables.clone();
    ui.dialog("export-sql").title("导出数据 / 备份").children(|ui| {
        ui.column().w_fill().gap(10).children(|ui| {
            ui.text(format!("导出对象：{target}"))
                .text_sm()
                .muted();
            let mut fmt_idx = match dialog.format { ExportFormat::Sql => 0, ExportFormat::Csv => 1 };
            ui.row().gap(12).items_center().children(|ui| {
                ui.text("导出格式").w(70);
                if ui.select(&mut fmt_idx, &[(0, "SQL 备份脚本"), (1, "CSV 数据")]).changed() {
                    dialog.format = if fmt_idx == 0 { ExportFormat::Sql } else { ExportFormat::Csv };
                    if dialog.format == ExportFormat::Csv {
                        dialog.include_schema = false;
                        dialog.include_data = true;
                    }
                }
                ui.checkbox(&mut dialog.gzip, "Gzip 压缩");
            });
            ui.row().gap(16).children(|ui| {
                ui.checkbox(&mut dialog.include_schema, "表结构")
                    .disabled(dialog.format == ExportFormat::Csv);
                ui.checkbox(&mut dialog.include_data, "数据");
            });
            if dialog.format == ExportFormat::Sql {
                let mut batch_idx = match dialog.insert_batch {
                    1 => 0, 100 => 1, 500 => 2, _ => 3,
                };
                ui.row().gap(8).items_center().children(|ui| {
                    ui.text("INSERT 批大小").w(110);
                    if ui.select(&mut batch_idx, &[
                        (0usize, "逐行 INSERT"), (1, "100 行/句"), (2, "500 行/句"), (3, "1000 行/句"),
                    ]).changed() {
                        dialog.insert_batch = match batch_idx { 0 => 1, 1 => 100, 2 => 500, _ => 1000 };
                    }
                });
                ui.text("表结构使用 CREATE TABLE IF NOT EXISTS；Oracle / SQL Server / DB2 保留原生 CREATE。")
                    .text_sm().muted();
            } else {
                ui.text("CSV 使用 UTF-8 BOM，每张表生成一个文件；多表导出时按表名添加后缀。")
                    .text_sm().muted();
            }
            if dialog.loading && tables.is_empty() {
                ui.text("正在读取表列表…").text_sm().muted();
            } else if tables.is_empty() {
                ui.empty("没有可导出的表").description("请先展开并加载该库的对象");
            } else {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(format!("已选 {} / {} 个对象", dialog.selected.len(), tables.len()))
                        .text_sm()
                        .muted();
                    ui.spacer();
                    if ui.button("全选").small().clicked() {
                        dialog.selected = tables.iter().map(|(name, _)| name.clone()).collect();
                    }
                    if ui.button("全不选").small().clicked() {
                        dialog.selected.clear();
                    }
                });
                ui.scroll().h(220).w_fill().children(|ui| {
                    ui.column().w_fill().gap(2).children(|ui| {
                        for (name, kind) in &tables {
                            let label = if kind.eq_ignore_ascii_case("VIEW")
                                || kind.eq_ignore_ascii_case("SYSTEM VIEW")
                            {
                                format!("{name}（视图）")
                            } else {
                                name.clone()
                            };
                            let mut checked = dialog.selected.contains(name);
                            ui.checkbox(&mut checked, label.as_str());
                            if checked != dialog.selected.contains(name) {
                                if checked {
                                    dialog.selected.insert(name.clone());
                                } else {
                                    dialog.selected.remove(name);
                                }
                            }
                        }
                    });
                });
            }
            ui.separator();
            ui.row().w_fill().gap(8).children(|ui| {
                ui.spacer();
                if ui.button("取消").small().clicked() {
                    cancel = true;
                }
                if ui.button("选择文件并导出")
                    .primary()
                    .small()
                    .disabled(dialog.selected.is_empty())
                    .clicked()
                {
                    start = true;
                }
            });
        });
    });
    if cancel {
        wb.transfer.export = None;
        ui.close_dialog("export-sql");
    } else if start {
        wb.transfer.export = Some(dialog);
        wb.transfer.export_pending = true;
        ui.close_dialog("export-sql");
    } else {
        wb.transfer.export = Some(dialog);
    }
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let take: String = s.chars().take(max).collect();
        format!("{take}…")
    }
}
