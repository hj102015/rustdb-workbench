//! 工具栏：执行、停止、事务、导入导出等常用动作。

use super::*;

use cpui::{FileDialog, IconName, Ui};

use crate::app::{ExportFormat, Workbench};
use crate::db_icons;
use crate::model::TabKind;
use crate::ui::connections::icon_select;

pub fn toolbar(wb: &mut Workbench, ui: &mut Ui<'_>) {
    if wb.pending_sql_open {
        wb.pending_sql_open = false;
        ui.show_file_dialog(
            "open_sql",
            FileDialog::open_file().filter(crate::i18n::tr("s0812"), &["sql"]),
        );
    }
    if wb.pending_sql_save {
        wb.pending_sql_save = false;
        ui.show_file_dialog("save_sql", FileDialog::save_file().file_name("query.sql"));
    }
    if wb.source_save_pending {
        wb.source_save_pending = false;
        let name = wb
            .tabs
            .get(wb.active_tab)
            .and_then(|t| match &t.kind {
                TabKind::Source(s) => Some(s.name.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "source".into());
        ui.show_file_dialog(
            "save_source",
            FileDialog::save_file()
                .file_name(format!("{name}.sql"))
                .filter(crate::i18n::tr("s0812"), &["sql"]),
        );
    }
    if let Some(paths) = ui.file_dialog_result("save_source")
        && let Some(path) = paths.first()
    {
        let sql = wb.tabs.get(wb.active_tab).and_then(|t| match &t.kind {
            TabKind::Source(s) => Some(s.sql.clone()),
            _ => None,
        });
        if let Some(sql) = sql {
            if let Err(e) = std::fs::write(path, sql) {
                wb.toast = Some((crate::i18n::tr_args("s0981", &[("e", &(e))]), true));
            } else {
                wb.status = crate::i18n::tr_args("s0867", &[("arg0", &path.display())]);
            }
        }
    }
    if let Some(paths) = ui.file_dialog_result("open_sql")
        && let Some(path) = paths.first()
        && let Ok(text) = std::fs::read_to_string(path)
    {
        wb.open_sql_tab(wb.active_conn_id(), text);
        wb.status = crate::i18n::tr_args("s0936", &[("arg0", &path.display())]);
    }
    if let Some(paths) = ui.file_dialog_result("save_sql")
        && let Some(path) = paths.first()
    {
        let sql = wb.tabs.get(wb.active_tab).and_then(|t| match &t.kind {
            TabKind::SqlEditor(e) => Some(e.sql.clone()),
            _ => None,
        });
        if let Some(sql) = sql {
            if let Err(e) = std::fs::write(path, sql) {
                wb.toast = Some((crate::i18n::tr_args("s0981", &[("e", &(e))]), true));
            } else {
                wb.status = crate::i18n::tr_args("s0867", &[("arg0", &path.display())]);
            }
        }
    }

    if wb.conn_io.pending_save {
        wb.conn_io.pending_save = false;
        ui.show_file_dialog(
            "export_connections",
            FileDialog::save_file().file_name("connections.json"),
        );
    }
    if wb.conn_io.pending_open {
        wb.conn_io.pending_open = false;
        ui.show_file_dialog(
            "import_connections",
            FileDialog::open_file().filter(crate::i18n::tr("s0813"), &["json"]),
        );
    }
    if wb.conn_io.external_open {
        wb.conn_io.external_open = false;
        ui.show_file_dialog(
            "import_external_connections",
            FileDialog::open_file().filter(
                "DBeaver / Navicat / .env / Compose",
                &["json", "ncx", "xml", "env", "yml", "yaml", "txt"],
            ),
        );
    }
    if let Some(paths) = ui.file_dialog_result("import_external_connections")
        && let Some(path) = paths.first()
    {
        wb.load_external_connection_import(path);
    }
    if let Some(paths) = ui.file_dialog_result("export_connections")
        && let Some(path) = paths.first()
    {
        wb.export_connection_file(path);
    }
    if let Some(paths) = ui.file_dialog_result("import_connections")
        && let Some(path) = paths.first()
    {
        wb.load_connection_import(path);
    }
    if wb.transfer.import_open_pending {
        wb.transfer.import_open_pending = false;
        ui.show_file_dialog(
            "import_data",
            FileDialog::open_file().filter(
                "CSV / Excel",
                &["csv", "tsv", "txt", "xlsx", "xls", "xlsb", "ods"],
            ),
        );
    }
    if let Some(paths) = ui.file_dialog_result("import_data")
        && let Some(path) = paths.first()
    {
        wb.load_import_file(path);
    }
    if wb.transfer.export_pending {
        wb.transfer.export_pending = false;
        let name = wb
            .transfer
            .export
            .as_ref()
            .map(|d| {
                let base = d
                    .schema
                    .clone()
                    .or_else(|| d.catalog.clone())
                    .or_else(|| d.tables.first().map(|(name, _)| name.clone()))
                    .unwrap_or_else(|| "export".into());
                let ext = match (d.format, d.gzip) {
                    (ExportFormat::Csv, true) => "csv.gz",
                    (ExportFormat::Csv, false) => "csv",
                    (ExportFormat::Sql, true) => "sql.gz",
                    (ExportFormat::Sql, false) => "sql",
                };
                format!("{base}.{ext}")
            })
            .unwrap_or_else(|| "export.sql".into());
        let filter = match wb.transfer.export.as_ref().map(|d| d.format) {
            Some(ExportFormat::Csv) => FileDialog::save_file()
                .file_name(&name)
                .filter(crate::i18n::tr("s0457"), &["csv", "gz"]),
            _ => FileDialog::save_file()
                .file_name(&name)
                .filter(crate::i18n::tr("s0812"), &["sql", "gz"]),
        };
        ui.show_file_dialog("export_sql", filter);
    }
    if wb.execute_file_pending {
        wb.execute_file_pending = false;
        ui.show_file_dialog(
            "execute_file",
            FileDialog::open_file().filter(crate::i18n::tr("s0814"), &["sql", "gz"]),
        );
    }
    if let Some(paths) = ui.file_dialog_result("execute_file")
        && let Some(path) = paths.first()
    {
        wb.send_execute_file(path.clone());
    }
    if let Some(paths) = ui.file_dialog_result("export_sql")
        && let Some(path) = paths.first()
    {
        wb.send_export_sql(path.to_string_lossy().to_string());
    }

    ui.row().w_fill().gap(8).px(10).py(6).children(|ui| {
        if ui
            .button(crate::i18n::tr("s0171"))
            .icon(IconName::Plus)
            .tooltip(crate::shortcuts::tooltip(
                &wb.config.settings,
                crate::shortcuts::Action::NewConnection,
                &crate::i18n::tr("s0171"),
            ))
            .clicked()
        {
            wb.begin_new_connection(Vec::new());
            ui.open_dialog("connection");
        }

        let profiles = wb.config.connections.clone();
        let connections: Vec<(String, String)> = profiles
            .iter()
            .map(|c| {
                let label = if c.group.is_empty() {
                    c.name.clone()
                } else {
                    format!("{} / {}", crate::config::join_group_path(&c.group), c.name)
                };
                (c.id.clone(), label)
            })
            .collect();
        let mut conn_choice = wb.active_conn_id().unwrap_or_default();
        if !connections.is_empty() {
            icon_select(
                ui,
                &mut conn_choice,
                &connections,
                |id| db_icons::icon_for_conn_id(id, &profiles),
                &mut wb.icon_select_query,
                Some(190.0),
            );
            if conn_choice != wb.active_conn_id().unwrap_or_default() {
                if let Some(tab) = wb.tabs.get_mut(wb.active_tab)
                    && let TabKind::SqlEditor(editor) = &mut tab.kind
                {
                    editor.conn_id = Some(conn_choice.clone());
                }
                wb.connect_if_needed(&conn_choice);
            }
        } else {
            ui.text(crate::i18n::tr("s0815")).muted();
        }

        if ui
            .button(crate::i18n::tr("s0259"))
            .icon(IconName::FileCode)
            .tooltip(crate::shortcuts::tooltip(
                &wb.config.settings,
                crate::shortcuts::Action::NewQuery,
                &crate::i18n::tr("s0259"),
            ))
            .clicked()
        {
            wb.open_sql_tab(wb.active_conn_id(), String::new());
        }
        if ui
            .button(crate::i18n::tr("s0674"))
            .icon(IconName::Play)
            .primary()
            .tooltip(crate::shortcuts::tooltip(
                &wb.config.settings,
                crate::shortcuts::Action::RunSql,
                &crate::i18n::tr("s0175"),
            ))
            .disabled(!is_active_sql_tab(wb))
            .clicked()
        {
            run_active_sql(wb);
        }
        let active_conn = wb.active_conn_id().filter(|id| wb.connected.contains(id));
        let auto_commit = active_conn
            .as_deref()
            .map(|id| wb.is_auto_commit(id))
            .unwrap_or(true);
        if ui
            .button(if auto_commit {
                crate::i18n::tr("s0626")
            } else {
                crate::i18n::tr("s0816")
            })
            .small()
            .disabled(active_conn.is_none())
            .clicked()
            && let Some(id) = &active_conn
        {
            wb.set_auto_commit(id, !auto_commit);
        }
        if ui
            .button(crate::i18n::tr("s0817"))
            .small()
            .tooltip(crate::shortcuts::tooltip(
                &wb.config.settings,
                crate::shortcuts::Action::CommitTx,
                &crate::i18n::tr("s0182"),
            ))
            .disabled(active_conn.is_none() || auto_commit)
            .clicked()
            && let Some(id) = &active_conn
        {
            wb.commit_tx(id);
        }
        if ui
            .button(crate::i18n::tr("s0818"))
            .small()
            .tooltip(crate::shortcuts::tooltip(
                &wb.config.settings,
                crate::shortcuts::Action::RollbackTx,
                &crate::i18n::tr("s0183"),
            ))
            .disabled(active_conn.is_none() || auto_commit)
            .clicked()
            && let Some(id) = &active_conn
        {
            wb.rollback_tx(id);
        }
        if ui
            .button(crate::i18n::tr("s0052"))
            .icon(IconName::Plug)
            .clicked()
        {
            wb.open_connections_tab();
        }
        ui.spacer();
        if ui
            .button(crate::i18n::tr("s0051"))
            .icon(IconName::Settings)
            .tooltip(crate::shortcuts::tooltip(
                &wb.config.settings,
                crate::shortcuts::Action::Settings,
                &crate::i18n::tr("s0186"),
            ))
            .clicked()
        {
            wb.open_settings_tab();
        }
    });
}

pub fn run_active_sql(wb: &mut Workbench) {
    run_active_sql_ex(wb, false);
}

pub fn run_active_sql_ex(wb: &mut Workbench, explain: bool) {
    // `active_tab` is a position, while `send_sql` and the responses address tabs by id:
    // resolve the tab by id, or a tab whose id differs from its position would be skipped.
    let Some(tab_id) = wb.active_tab_id() else {
        return;
    };
    let sql = match wb.tabs.iter().find(|t| t.id == tab_id) {
        Some(t) => match &t.kind {
            TabKind::SqlEditor(e) => e.sql.clone(),
            _ => return,
        },
        None => return,
    };
    let statements = crate::util::split_statements(&sql);
    let chosen = if statements.len() > 1 {
        statements.join(";\n")
    } else {
        sql
    };
    wb.send_sql(tab_id, chosen, false, explain);
}
