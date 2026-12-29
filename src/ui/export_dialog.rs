//! SQL 导出对话框。

use cpui::Ui;

use crate::app::{ExportFormat, Workbench};

pub fn export_sql_dialog(wb: &mut Workbench, ui: &mut Ui<'_>) {
    if wb.transfer.export.is_none() {
        return;
    }
    if ui.dialog_dismissed("export-sql") {
        wb.transfer.export = None;
        return;
    }
    let Some(mut dialog) = wb.transfer.export.clone() else {
        return;
    };
    let mut start = false;
    let mut cancel = false;
    let target = dialog
        .schema
        .clone()
        .or_else(|| dialog.catalog.clone())
        .unwrap_or_else(|| crate::i18n::tr("s0453"));
    let tables = dialog.tables.clone();
    ui.dialog("export-sql")
        .title(crate::i18n::tr("s0454"))
        .children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.text(crate::i18n::tr_args("s0970", &[("target", &(target))]))
                    .text_sm()
                    .muted();
                let mut fmt_idx = match dialog.format {
                    ExportFormat::Sql => 0,
                    ExportFormat::Csv => 1,
                };
                ui.row().gap(12).items_center().children(|ui| {
                    ui.text(crate::i18n::tr("s0455")).w(70);
                    if ui
                        .select(
                            &mut fmt_idx,
                            &[(0, crate::i18n::tr("s0456")), (1, crate::i18n::tr("s0457"))],
                        )
                        .changed()
                    {
                        dialog.format = if fmt_idx == 0 {
                            ExportFormat::Sql
                        } else {
                            ExportFormat::Csv
                        };
                        if dialog.format == ExportFormat::Csv {
                            dialog.include_schema = false;
                            dialog.include_data = true;
                        }
                    }
                    ui.checkbox(&mut dialog.gzip, crate::i18n::tr("s0458"));
                });
                ui.row().gap(16).children(|ui| {
                    ui.checkbox(&mut dialog.include_schema, crate::i18n::tr("s0459"))
                        .disabled(dialog.format == ExportFormat::Csv);
                    ui.checkbox(&mut dialog.include_data, crate::i18n::tr("s0460"));
                });
                if dialog.format == ExportFormat::Sql {
                    let mut batch_idx = match dialog.insert_batch {
                        1 => 0,
                        100 => 1,
                        500 => 2,
                        _ => 3,
                    };
                    ui.row().gap(8).items_center().children(|ui| {
                        ui.text(crate::i18n::tr("s0461")).w(110);
                        if ui
                            .select(
                                &mut batch_idx,
                                &[
                                    (0usize, crate::i18n::tr("s0462")),
                                    (1, crate::i18n::tr("s0463")),
                                    (2, crate::i18n::tr("s0464")),
                                    (3, crate::i18n::tr("s0465")),
                                ],
                            )
                            .changed()
                        {
                            dialog.insert_batch = match batch_idx {
                                0 => 1,
                                1 => 100,
                                2 => 500,
                                _ => 1000,
                            };
                        }
                    });
                    ui.text(crate::i18n::tr("s0466")).text_sm().muted();
                } else {
                    ui.text(crate::i18n::tr("s0467")).text_sm().muted();
                }
                if dialog.loading && tables.is_empty() {
                    ui.text(crate::i18n::tr("s0468")).text_sm().muted();
                } else if tables.is_empty() {
                    ui.empty(crate::i18n::tr("s0469"))
                        .description(crate::i18n::tr("s0470"));
                } else {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(crate::i18n::tr_args(
                            "s0892",
                            &[("arg0", &dialog.selected.len()), ("arg1", &tables.len())],
                        ))
                        .text_sm()
                        .muted();
                        ui.spacer();
                        if ui.button(crate::i18n::tr("s0311")).small().clicked() {
                            dialog.selected = tables.iter().map(|(name, _)| name.clone()).collect();
                        }
                        if ui.button(crate::i18n::tr("s0312")).small().clicked() {
                            dialog.selected.clear();
                        }
                    });
                    ui.scroll().h(220).w_fill().children(|ui| {
                        ui.column().w_fill().gap(2).children(|ui| {
                            for (name, kind) in &tables {
                                let label = if kind.eq_ignore_ascii_case("VIEW")
                                    || kind.eq_ignore_ascii_case("SYSTEM VIEW")
                                {
                                    crate::i18n::tr_args("s0971", &[("name", &(name))])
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
                    if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                        cancel = true;
                    }
                    if ui
                        .button(crate::i18n::tr("s0471"))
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
