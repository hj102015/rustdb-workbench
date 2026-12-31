use cpui::{IconName, TableColumn, Ui};

use crate::app::{ImportStage, Workbench};
use crate::db_icons;

pub fn render(wb: &mut Workbench, ui: &mut Ui<'_>) {
    let Some(dlg) = wb.transfer.import.as_mut() else {
        return;
    };
    let mut choose_file = false;
    let mut reload = false;
    let mut start = false;
    let mut stop = false;
    let mut close = false;

    let source_info = dlg
        .source
        .as_ref()
        .map(|s| {
            crate::i18n::tr_args(
                "s0897",
                &[
                    ("arg0", &s.file_name),
                    ("arg1", &s.encoding_label),
                    ("arg2", &delimiter_label(s.delimiter)),
                    ("arg3", &s.headers.len()),
                ],
            )
        })
        .unwrap_or_else(|| crate::i18n::tr("s0481"));
    let sheets = dlg
        .source
        .as_ref()
        .map(|s| s.sheets.clone())
        .unwrap_or_default();
    let headers = dlg
        .source
        .as_ref()
        .map(|s| s.headers.clone())
        .unwrap_or_default();
    let preview = dlg
        .source
        .as_ref()
        .map(|s| s.preview.clone())
        .unwrap_or_default();
    let target_names: Vec<String> = dlg.target_columns.iter().map(|c| c.name.clone()).collect();
    let mapping = dlg.mapping.clone();
    let has_header = dlg.has_header;
    let empty_as_null = dlg.empty_as_null;
    let stop_on_error = dlg.stop_on_error;
    let sheet = dlg.sheet.clone();
    let batch_idx = match dlg.batch_size {
        100 => 0,
        500 => 1,
        1000 => 2,
        2000 => 3,
        _ => 4,
    };
    let batch_options = [
        (0usize, crate::i18n::tr("s0482")),
        (1, crate::i18n::tr("s0483")),
        (2, crate::i18n::tr("s0484")),
        (3, crate::i18n::tr("s0485")),
        (4, crate::i18n::tr("s0486")),
    ];
    let stage = dlg.stage;
    let message = dlg.message.clone();
    let sent_rows = dlg.sent_rows;
    let inserted = dlg.inserted;
    let failed = dlg.failed;
    let errors = dlg.errors.clone();
    let scope = dlg
        .schema
        .clone()
        .or_else(|| dlg.catalog.clone())
        .unwrap_or_default();
    let conn_icon = db_icons::bitmap_for_conn_id(&dlg.conn_id, &wb.config.connections);
    let conn_label = wb
        .config
        .connections
        .iter()
        .find(|c| c.id == dlg.conn_id)
        .map(|c| c.name.clone())
        .unwrap_or_else(|| dlg.conn_id.clone());

    let scope_text = if scope.is_empty() {
        String::new()
    } else {
        format!(" · {scope}")
    };
    ui.dialog("import-data")
        .title(crate::i18n::tr("s0487"))
        .children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.row().w_fill().gap(6).items_center().children(|ui| {
                    ui.image(conn_icon).size(18, 18);
                    ui.text(crate::i18n::tr_args(
                        "s0968",
                        &[("conn_label", &conn_label), ("scope", &scope_text)],
                    ))
                    .text_sm()
                    .muted();
                });

                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(crate::i18n::tr("s0488")).w(70);
                    ui.text_input(&mut dlg.table)
                        .placeholder(crate::i18n::tr("s0433"))
                        .w_fill();
                });

                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.button(crate::i18n::tr("s0489"))
                        .icon(IconName::FolderOpen)
                        .small()
                        .clicked()
                        .then(|| choose_file = true);
                    ui.text(source_info).text_sm().muted();
                });

                if sheets.len() > 1 {
                    let mut sheet_choice = sheet.clone();
                    let options: Vec<(String, String)> =
                        sheets.iter().map(|s| (s.clone(), s.clone())).collect();
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(crate::i18n::tr("s0490")).w(70);
                        if ui.select(&mut sheet_choice, &options).changed() {
                            dlg.sheet = sheet_choice;
                            reload = true;
                        }
                    });
                }

                ui.row().gap(14).children(|ui| {
                    let mut hdr = has_header;
                    if ui.checkbox(&mut hdr, crate::i18n::tr("s0491")).changed() {
                        dlg.has_header = hdr;
                        reload = true;
                    }
                    let mut empty = empty_as_null;
                    if ui.checkbox(&mut empty, crate::i18n::tr("s0492")).changed() {
                        dlg.empty_as_null = empty;
                    }
                    let mut stop_err = stop_on_error;
                    if ui
                        .checkbox(&mut stop_err, crate::i18n::tr("s0493"))
                        .changed()
                    {
                        dlg.stop_on_error = stop_err;
                    }
                });

                let mut chosen_batch = batch_idx;
                ui.row().gap(8).items_center().children(|ui| {
                    ui.text(crate::i18n::tr("s0494")).w(70);
                    if ui.select(&mut chosen_batch, &batch_options).changed() {
                        dlg.batch_size = match chosen_batch {
                            0 => 100,
                            1 => 500,
                            2 => 1000,
                            3 => 2000,
                            _ => 5000,
                        };
                    }
                });

                if !headers.is_empty() {
                    ui.text(crate::i18n::tr("s0495")).font_medium();
                    let i18n_col_s0496 = crate::i18n::tr("s0496");
                    let i18n_col_s0497 = crate::i18n::tr("s0497");
                    let i18n_col_s0498 = crate::i18n::tr("s0498");
                    let cols = [
                        TableColumn::new(&i18n_col_s0496).w(160),
                        TableColumn::new(&i18n_col_s0497).w(160),
                        TableColumn::new(&i18n_col_s0498).w_fill(),
                    ];
                    let target_options: Vec<(usize, String)> =
                        std::iter::once((usize::MAX, crate::i18n::tr("s0499").to_string()))
                            .chain(target_names.iter().enumerate().map(|(i, n)| (i, n.clone())))
                            .collect();
                    ui.table(&cols, headers.len()).h(150).show(|row, i| {
                        row.text(&headers[i]);
                        let sample = preview
                            .first()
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
                    ui.text(crate::i18n::tr("s0500")).text_sm().muted();
                }

                if stage != ImportStage::Configure {
                    ui.separator();
                    ui.text(crate::i18n::tr_args(
                        "s0969",
                        &[
                            ("sent_rows", &(sent_rows)),
                            ("inserted", &(inserted)),
                            ("failed", &(failed)),
                        ],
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
                            if ui.button(crate::i18n::tr("s0501")).small().clicked() {
                                stop = true;
                            }
                            // Never trap the user: the wizard can always be closed, even if a
                            // batch is still running or no response will arrive any more.
                            if ui.button(crate::i18n::tr("s0235")).small().clicked() {
                                close = true;
                            }
                        }
                        _ => {
                            if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                                close = true;
                            }
                            if ui
                                .button(crate::i18n::tr("s0502"))
                                .primary()
                                .small()
                                .clicked()
                            {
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
            wb.toast = Some((crate::i18n::tr("s0406"), false));
        }
    } else if choose_file {
        wb.transfer.import_open_pending = true;
    } else if reload {
        wb.reload_import_file();
    } else if start {
        wb.start_import();
    } else if stop && let Some(dlg) = wb.transfer.import.as_mut() {
        dlg.cancel_requested = true;
    }
}

fn delimiter_label(d: u8) -> String {
    match d {
        b';' => crate::i18n::tr("s0503"),
        b'\t' => crate::i18n::tr("s0504"),
        _ => crate::i18n::tr("s0505"),
    }
}
