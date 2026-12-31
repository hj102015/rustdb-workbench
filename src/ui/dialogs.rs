//! 对话框调度：按当前状态挂载各个弹窗。

use super::*;

use cpui::{IconName, Ui};

use crate::app::Workbench;
use crate::db_icons;

pub fn dialogs(wb: &mut Workbench, ui: &mut Ui<'_>) {
    cell_view_dialog(wb, ui);
    crate::ui::structure::object_dialog::object_ddl_dialog(wb, ui);
    // First connection to an SSH host: nothing is trusted (and no credential is sent)
    // until the user compares the fingerprint with the server operator.
    if let Some(prompt) = wb.ssh_trust_prompt().cloned() {
        if ui.dialog_dismissed("ssh-trust") {
            wb.cancel_ssh_trust();
        } else {
            if !ui.is_dialog_open("ssh-trust") {
                ui.open_dialog("ssh-trust");
            }
            let confirmed = ui
                .alert_dialog("ssh-trust", crate::i18n::tr("s0404"))
                .description(crate::i18n::tr_args(
                    "s0886",
                    &[("arg0", &prompt.host_key), ("arg1", &prompt.fingerprint)],
                ))
                .confirm(crate::i18n::tr("s0405"))
                .confirmed();
            if confirmed {
                wb.trust_ssh_host();
            }
        }
    }
    if wb.transfer.import.is_some() && ui.dialog_dismissed("import-data") {
        // Esc / 关闭按钮：直接收起向导，避免 Running 阶段被反复重新打开而无法退出。
        let running = wb
            .transfer
            .import
            .as_ref()
            .is_some_and(|d| d.stage == crate::app::ImportStage::Running);
        wb.transfer.import = None;
        if running {
            wb.toast = Some((crate::i18n::tr("s0406"), false));
        }
    }
    if wb.transfer.import.is_some() && !ui.is_dialog_open("import-data") {
        ui.open_dialog("import-data");
    }
    if wb.transfer.import.is_some() {
        import_dialog::render(wb, ui);
    }
    if let Some((conn_id, file)) = wb.confirm_sql_file.clone() {
        if ui.dialog_dismissed("confirm-sql-file") {
            wb.confirm_sql_file = None;
        }
        if wb.confirm_sql_file.is_some() && !ui.is_dialog_open("confirm-sql-file") {
            ui.open_dialog("confirm-sql-file");
        }
        let confirmed = ui
            .alert_dialog("confirm-sql-file", crate::i18n::tr("s0407"))
            .description(crate::i18n::tr_args("s0887", &[("arg0", &file)]))
            .confirm(crate::i18n::tr("s0408"))
            .confirmed();
        if confirmed {
            wb.confirm_sql_file = None;
            wb.dispatch_execute_file(conn_id, file);
        }
    }
    // A refresh / page / filter change waits here when the data grid has unsaved edits.
    if wb.pending_data_reload.is_some() && !ui.is_dialog_open("discard-data") {
        ui.open_dialog("discard-data");
    }
    if let Some(req) = wb.pending_data_reload.clone() {
        if ui.dialog_dismissed("discard-data") {
            wb.pending_data_reload = None;
        }
        let confirmed = ui
            .alert_dialog("discard-data", crate::i18n::tr("s0409"))
            .description(crate::i18n::tr("s0410"))
            .confirm(crate::i18n::tr("s0411"))
            .danger()
            .confirmed();
        if confirmed {
            wb.pending_data_reload = None;
            wb.apply_data_reload(req);
        }
    }

    // Esc in a data grid: discarding the whole edit session needs confirmation as well.
    if wb.pending_discard_edit.is_some() && !ui.is_dialog_open("discard-edit") {
        ui.open_dialog("discard-edit");
    }
    if let Some(tab_id) = wb.pending_discard_edit {
        if ui.dialog_dismissed("discard-edit") {
            wb.pending_discard_edit = None;
        }
        let confirmed = ui
            .alert_dialog("discard-edit", crate::i18n::tr("s1013"))
            .description(crate::i18n::tr("s1014"))
            .confirm(crate::i18n::tr("s1015"))
            .danger()
            .confirmed();
        if confirmed {
            wb.pending_discard_edit = None;
            wb.discard_data_edit(tab_id);
        }
    }

    // Closing tabs uses the same protection: unsaved cell edits are discarded only on confirm.
    if wb.pending_close_tabs.is_some() && !ui.is_dialog_open("discard-tabs") {
        ui.open_dialog("discard-tabs");
    }
    if wb.pending_close_tabs.is_some() {
        if ui.dialog_dismissed("discard-tabs") {
            wb.pending_close_tabs = None;
        }
        let count = wb.pending_close_tabs.as_ref().map(Vec::len).unwrap_or(0);
        if count > 0
            && ui
                .alert_dialog("discard-tabs", crate::i18n::tr("s0412"))
                .description(crate::i18n::tr_args("s0961", &[("count", &(count))]))
                .confirm(crate::i18n::tr("s0413"))
                .danger()
                .confirmed()
        {
            wb.confirm_close_tabs();
        }
    }

    // CPUI only shows a dialog after `open_dialog`, even when its trigger is app state.
    if wb.confirm_sql.is_some() && !ui.is_dialog_open("confirm-sql") {
        ui.open_dialog("confirm-sql");
    }
    if let Some(confirm) = wb.confirm_sql.clone() {
        if ui.dialog_dismissed("confirm-sql") {
            wb.confirm_sql = None;
        }
        let confirmed = ui
            .alert_dialog("confirm-sql", crate::i18n::tr("s0414"))
            .description(crate::i18n::tr_args(
                "s0888",
                &[
                    ("arg0", &confirm.conn_id),
                    ("arg1", &truncate(&confirm.sql, 260)),
                ],
            ))
            .confirm(crate::i18n::tr("s0415"))
            .danger()
            .confirmed();
        if confirmed {
            wb.confirm_sql = None;
            if let Some(mutation) = confirm.mutation {
                wb.dispatch_mutation(confirm.tab_id, confirm.conn_id, confirm.sql, mutation);
            } else {
                wb.dispatch_sql(
                    confirm.tab_id,
                    confirm.conn_id,
                    confirm.sql,
                    confirm.explain,
                );
            }
        }
    }

    if wb.delete_connection_id.is_some() && !ui.is_dialog_open("delete-connection") {
        ui.open_dialog("delete-connection");
    }
    if let Some(id) = wb.delete_connection_id.clone() {
        if ui.dialog_dismissed("delete-connection") {
            wb.delete_connection_id = None;
        } else {
            let icon = db_icons::bitmap_for_conn_id(&id, &wb.config.connections);
            let name = wb
                .config
                .connections
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.name.clone())
                .unwrap_or_else(|| id.clone());
            let mut confirmed = false;
            let mut cancel = false;
            ui.dialog("delete-connection")
                .title(crate::i18n::tr("s0416"))
                .children(|ui| {
                    ui.column().w_fill().gap(12).children(|ui| {
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            ui.image(icon).size(20, 20);
                            ui.text(&name).text_sm();
                        });
                        ui.text(crate::i18n::tr("s0417")).text_sm().muted();
                        ui.row().w_fill().gap(8).children(|ui| {
                            ui.spacer();
                            if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                                cancel = true;
                            }
                            if ui
                                .button(crate::i18n::tr("s0261"))
                                .danger()
                                .small()
                                .clicked()
                            {
                                confirmed = true;
                            }
                        });
                    });
                });
            if confirmed {
                wb.delete_connection_id = None;
                ui.close_dialog("delete-connection");
                wb.delete_connection(&id);
            } else if cancel {
                wb.delete_connection_id = None;
                ui.close_dialog("delete-connection");
            }
        }
    }

    if wb.delete_group_path.is_some() && !ui.is_dialog_open("delete-group") {
        ui.open_dialog("delete-group");
    }
    if let Some(path) = wb.delete_group_path.clone() {
        if ui.dialog_dismissed("delete-group") {
            wb.delete_group_path = None;
        }
        let confirmed = ui
            .alert_dialog("delete-group", crate::i18n::tr("s0418"))
            .description(crate::i18n::tr_args(
                "s0889",
                &[("arg0", &crate::config::join_group_path(&path))],
            ))
            .confirm(crate::i18n::tr("s0261"))
            .danger()
            .confirmed();
        if confirmed {
            wb.delete_group_path = None;
            wb.delete_group(path);
        }
    }

    if wb.snippet_dialog.is_some() && !ui.is_dialog_open("snippet") {
        ui.open_dialog("snippet");
    }
    if let Some(mut dialog) = wb.snippet_dialog.clone() {
        if ui.dialog_dismissed("snippet") {
            wb.snippet_dialog = None;
        }
        let mut submit = false;
        let mut delete = false;
        let mut cancelled = false;
        ui.dialog("snippet")
            .title(crate::i18n::tr("s0419"))
            .children(|ui| {
                ui.column().w_fill().gap(10).children(|ui| {
                    ui.field(crate::i18n::tr("s0245")).children(|ui| {
                        ui.text_input(&mut dialog.title)
                            .placeholder(crate::i18n::tr("s0420"))
                            .w_fill();
                    });
                    ui.field(crate::i18n::tr("s0421")).children(|ui| {
                        ui.text_input(&mut dialog.prefix)
                            .placeholder(crate::i18n::tr("s0422"))
                            .w_fill();
                    });
                    ui.field(crate::i18n::tr("s0423")).children(|ui| {
                        ui.textarea(&mut dialog.body).mono().w_fill().h(150);
                    });
                    ui.row().w_fill().gap(8).children(|ui| {
                        if dialog.editing.is_some()
                            && ui
                                .button(crate::i18n::tr("s0424"))
                                .danger()
                                .small()
                                .clicked()
                        {
                            delete = true;
                        }
                        ui.spacer();
                        if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                            cancelled = true;
                        }
                        if ui
                            .button(crate::i18n::tr("s0425"))
                            .primary()
                            .small()
                            .clicked()
                        {
                            submit = true;
                        }
                    });
                });
            });
        if cancelled {
            wb.snippet_dialog = None;
            ui.close_dialog("snippet");
        } else if delete {
            if let Some(idx) = dialog.editing {
                wb.delete_snippet(idx);
            }
            ui.close_dialog("snippet");
        } else if submit {
            wb.snippet_dialog = Some(dialog);
            if let Err(e) = wb.save_snippet_dialog() {
                wb.toast = Some((e, true));
            } else {
                ui.close_dialog("snippet");
            }
        } else {
            wb.snippet_dialog = Some(dialog);
        }
    }

    if let Some(mut dialog) = wb.group_dialog.clone() {
        if ui.dialog_dismissed("group") {
            wb.group_dialog = None;
        }
        let title = match dialog.mode {
            crate::app::GroupDialogMode::Create => crate::i18n::tr("s0250"),
            crate::app::GroupDialogMode::Rename => crate::i18n::tr("s0426"),
        };
        let mut submit = false;
        ui.dialog("group").title(title).children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.field(crate::i18n::tr("s0427")).children(|ui| {
                    ui.text_input(&mut dialog.path)
                        .placeholder(crate::i18n::tr("s0428"))
                        .autofocus();
                });
                ui.text(crate::i18n::tr("s0429")).text_sm().muted();
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                        wb.group_dialog = None;
                        ui.close_dialog("group");
                    }
                    if ui
                        .button(crate::i18n::tr("s0430"))
                        .primary()
                        .small()
                        .clicked()
                    {
                        submit = true;
                    }
                });
            });
        });
        if submit {
            let path = crate::config::split_group_path(&dialog.path);
            match dialog.mode {
                crate::app::GroupDialogMode::Create => wb.create_group(path),
                crate::app::GroupDialogMode::Rename => wb.rename_group(dialog.original, path),
            }
            wb.group_dialog = None;
            ui.close_dialog("group");
        } else {
            wb.group_dialog = Some(dialog);
        }
    }

    if wb.delete_table.is_some() && !ui.is_dialog_open("delete-table") {
        ui.open_dialog("delete-table");
    }
    if let Some(node) = wb.delete_table.clone() {
        if ui.dialog_dismissed("delete-table") {
            wb.delete_table = None;
        }
        let quote = wb
            .conn_quote
            .get(&node.conn_id)
            .cloned()
            .unwrap_or_else(|| "\"".into());
        let target = crate::util::qualified_ident(
            wb.dialect_of(&node.conn_id),
            &node.catalog,
            &node.schema,
            &node.name,
            &quote,
        );
        let verb = if node.kind == crate::model::NodeKind::View
            || node.object_type.eq_ignore_ascii_case("VIEW")
            || node.object_type.eq_ignore_ascii_case("SYSTEM VIEW")
        {
            "DROP VIEW"
        } else {
            "DROP TABLE"
        };
        let confirmed = ui
            .alert_dialog("delete-table", crate::i18n::tr("s0431"))
            .description(crate::i18n::tr_args(
                "s0962",
                &[("verb", &(verb)), ("target", &(target))],
            ))
            .confirm(crate::i18n::tr("s0261"))
            .danger()
            .confirmed();
        if confirmed {
            wb.delete_table = None;
            wb.request_delete_table(&node);
        }
    }

    if wb.create_table_dialog.is_some() && !ui.is_dialog_open("create-table") {
        ui.open_dialog("create-table");
    }
    if let Some(mut dialog) = wb.create_table_dialog.clone() {
        if ui.dialog_dismissed("create-table") {
            wb.create_table_dialog = None;
        }
        let mut submit = false;
        let mut cancel = false;
        let mut remove_column = None;
        let quote = wb
            .conn_quote
            .get(&dialog.conn_id)
            .cloned()
            .unwrap_or_else(|| "\"".into());
        let dialect = wb.dialect_of(&dialog.conn_id);
        ui.dialog("create-table")
            .title(crate::i18n::tr("s0432"))
            .children(|ui| {
                ui.column().w_fill().gap(10).children(|ui| {
                    ui.field(crate::i18n::tr("s0433")).children(|ui| {
                        ui.text_input(&mut dialog.name)
                            .placeholder(crate::i18n::tr("s0434"))
                            .mono()
                            .autofocus();
                    });
                    ui.row().w_fill().items_center().children(|ui| {
                        ui.text(crate::i18n::tr("s0435")).text_sm().muted();
                        ui.spacer();
                        if ui
                            .button(crate::i18n::tr("s0436"))
                            .icon(IconName::Plus)
                            .small()
                            .clicked()
                        {
                            dialog.columns.push(crate::model::ColumnEditor {
                                mode: crate::model::ColumnEditMode::Add,
                                name: String::new(),
                                type_name: "VARCHAR(64)".into(),
                                type_idx: 0,
                                nullable: true,
                                primary_key: false,
                                default_value: String::new(),
                                remark: String::new(),
                            });
                        }
                        if ui
                            .button(crate::i18n::tr("s0437"))
                            .icon(IconName::Refresh)
                            .small()
                            .clicked()
                        {
                            Workbench::regenerate_create_sql(&mut dialog, &quote, dialect);
                        }
                    });
                    ui.scroll().h(160).w_fill().children(|ui| {
                        ui.column().w_fill().gap(4).children(|ui| {
                            for i in 0..dialog.columns.len() {
                                let col = &mut dialog.columns[i];
                                ui.row().w_fill().gap(4).items_center().children(|ui| {
                                    ui.text_input(&mut col.name)
                                        .placeholder(crate::i18n::tr("s0438"))
                                        .mono()
                                        .w(120);
                                    ui.text_input(&mut col.type_name).mono().w(110);
                                    ui.checkbox(&mut col.primary_key, "PK");
                                    ui.checkbox(&mut col.nullable, crate::i18n::tr("s0439"));
                                    if ui
                                        .button("")
                                        .icon(IconName::Trash)
                                        .ghost()
                                        .small()
                                        .clicked()
                                    {
                                        remove_column = Some(i);
                                    }
                                });
                            }
                        });
                    });
                    ui.field(crate::i18n::tr("s0440")).children(|ui| {
                        let spans = crate::ui::sql_assist::highlight_sql(ui, &dialog.sql);
                        let mut element = ui.textarea(&mut dialog.sql).mono().h(140);
                        for (range, color) in spans {
                            element = element.highlight(range, color);
                        }
                        let resp = element.response();
                        if resp.changed() {
                            dialog.sql_edited = true;
                        }
                    });
                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.spacer();
                        if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                            cancel = true;
                        }
                        if ui
                            .button(crate::i18n::tr("s0441"))
                            .primary()
                            .small()
                            .clicked()
                        {
                            submit = true;
                        }
                    });
                });
            });
        if let Some(i) = remove_column
            && i < dialog.columns.len()
        {
            dialog.columns.remove(i);
        }
        if cancel {
            wb.create_table_dialog = None;
            ui.close_dialog("create-table");
        } else if submit {
            let tab_id = wb.active_tab;
            wb.request_create_table(tab_id, &dialog);
            wb.create_table_dialog = None;
            ui.close_dialog("create-table");
        } else {
            wb.create_table_dialog = Some(dialog);
        }
    }

    if wb.conn_io.pending_import_passphrase.is_some() && !ui.is_dialog_open("import-passphrase") {
        ui.open_dialog("import-passphrase");
    }
    if let Some(path) = wb.conn_io.pending_import_passphrase.clone() {
        let mut pass = wb.conn_io.import_passphrase.clone();
        let mut cancel = false;
        let mut submit = false;
        ui.dialog("import-passphrase")
            .title(crate::i18n::tr("s0442"))
            .children(|ui| {
                ui.column().w_fill().gap(10).children(|ui| {
                    ui.text(crate::i18n::tr_args("s0890", &[("arg0", &path.display())]))
                        .text_sm()
                        .muted();
                    ui.field(crate::i18n::tr("s0443")).children(|ui| {
                        ui.text_input(&mut pass).password().autofocus().w_fill();
                    });
                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.spacer();
                        if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                            cancel = true;
                        }
                        if ui
                            .button(crate::i18n::tr("s0444"))
                            .primary()
                            .small()
                            .clicked()
                        {
                            submit = true;
                        }
                    });
                });
            });
        if cancel {
            wb.conn_io.pending_import_passphrase = None;
            wb.conn_io.import_passphrase.clear();
            ui.close_dialog("import-passphrase");
        } else if submit {
            wb.load_connection_import_with_passphrase(&path, Some(&pass));
            if wb.conn_io.pending_import_passphrase.is_none() {
                wb.conn_io.import_passphrase.clear();
                ui.close_dialog("import-passphrase");
            }
        } else {
            wb.conn_io.import_passphrase = pass;
        }
    }

    if wb.conn_io.dialog.is_some() && !ui.is_dialog_open("conn-io") {
        ui.open_dialog("conn-io");
    }
    connections::connection_io_dialog(wb, ui);

    if wb.transfer.export.is_some() && !ui.is_dialog_open("export-sql") {
        ui.open_dialog("export-sql");
    }
    export_sql_dialog(wb, ui);

    if wb.connection_dialog.is_some() {
        connections::connection_dialog(wb, ui);
    }

    // 「标签页管理」：勾选任意标签页后一次关闭。
    if wb.tab_manager.is_some() && ui.dialog_dismissed("tab-manager") {
        wb.tab_manager = None;
    }
    if wb.tab_manager.is_some() && !ui.is_dialog_open("tab-manager") {
        ui.open_dialog("tab-manager");
    }
    if wb.tab_manager.is_some() {
        tab_manager::tab_manager_dialog(wb, ui);
    }
}
