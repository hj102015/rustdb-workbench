//! 菜单栏：连接、工具与帮助菜单。

use super::*;

use cpui::{IconName, Ui};

use crate::app::Workbench;
use crate::model::TabKind;
use crate::shortcuts::{Action, menu_item};

pub fn menu_bar(wb: &mut Workbench, ui: &mut Ui<'_>) {
    let sql_tab = is_active_sql_tab(wb);
    ui.menu_bar().children(|ui| {
        ui.menu(crate::i18n::tr("s0192")).children(|ui| {
            if menu_item(wb, ui, Action::NewConnection, &crate::i18n::tr("s0506"))
                .icon(IconName::Plus)
                .clicked()
            {
                wb.begin_new_connection(Vec::new());
                ui.open_dialog("connection");
            }
            if ui
                .menu_item(crate::i18n::tr("s0507"))
                .icon(IconName::FolderPlus)
                .clicked()
            {
                wb.group_dialog = Some(crate::app::GroupDialog {
                    mode: crate::app::GroupDialogMode::Create,
                    path: String::new(),
                    original: Vec::new(),
                });
                ui.open_dialog("group");
            }
            if menu_item(wb, ui, Action::NewQuery, &crate::i18n::tr("s0172"))
                .icon(IconName::FileCode)
                .clicked()
            {
                wb.open_sql_tab(wb.active_conn_id(), String::new());
            }
            ui.menu_separator();
            if menu_item(wb, ui, Action::OpenSqlFile, &crate::i18n::tr("s0508"))
                .icon(IconName::FileOpen)
                .clicked()
            {
                wb.pending_sql_open = true;
            }
            if menu_item(wb, ui, Action::SaveSqlFile, &crate::i18n::tr("s0509"))
                .icon(IconName::Save)
                .disabled(!sql_tab)
                .clicked()
            {
                wb.pending_sql_save = true;
            }
            ui.menu_separator();
            if ui.menu_item(crate::i18n::tr("s0161")).clicked() {
                ui.quit();
            }
        });
        ui.menu(crate::i18n::tr("s0260")).children(|ui| {
            if menu_item(wb, ui, Action::FormatSql, &crate::i18n::tr("s0177"))
                .icon(IconName::Wrench)
                .disabled(!sql_tab)
                .clicked()
                && let Some(tab) = wb.tabs.get_mut(wb.active_tab)
                && let TabKind::SqlEditor(editor) = &mut tab.kind
            {
                editor.sql = crate::util::format_sql(&editor.sql);
            }
            if ui
                .menu_item(crate::i18n::tr("s0510"))
                .disabled(!sql_tab)
                .clicked()
                && let Some(tab) = wb.tabs.get_mut(wb.active_tab)
                && let TabKind::SqlEditor(editor) = &mut tab.kind
            {
                editor.result = None;
                editor.status = crate::i18n::tr("s0162");
            }
        });
        ui.menu(crate::i18n::tr("s0022")).children(|ui| {
            for (key, label) in [
                ("system", crate::i18n::tr("s0137")),
                ("light", crate::i18n::tr("s0511")),
                ("dark", crate::i18n::tr("s0512")),
            ] {
                if ui.menu_item(label).clicked() {
                    wb.config.settings.appearance = key.into();
                    wb.settings_form.appearance_edit = key.into();
                    wb.persist();
                }
            }
            ui.menu_separator();
            for p in crate::palette::PALETTES {
                let mark = if wb.config.settings.theme_palette == p.id {
                    "● "
                } else {
                    "   "
                };
                if ui
                    .menu_item(format!(
                        "{mark}{}",
                        crate::i18n::tr_args(
                            "s0984",
                            &[("name", &(crate::palette::display_name(p.id)))]
                        )
                    ))
                    .clicked()
                {
                    wb.config.settings.theme_palette = p.id.into();
                    wb.settings_form.palette_edit = p.id.into();
                    wb.persist();
                }
            }
            ui.menu_separator();
            for (tag, label) in crate::i18n::language_options() {
                let mark = if wb.config.settings.language == tag {
                    "● "
                } else {
                    "   "
                };
                if ui.menu_item(format!("{mark}{label}")).clicked() {
                    wb.config.settings.language = tag.clone();
                    wb.settings_form.language_edit = tag;
                    wb.persist();
                }
            }
            ui.menu_separator();
            if menu_item(wb, ui, Action::RefreshTree, &crate::i18n::tr("s0184"))
                .icon(IconName::Refresh)
                .clicked()
            {
                wb.refresh_object_tree();
            }
        });
        ui.menu(crate::i18n::tr("s0195")).children(|ui| {
            let empty = wb.tabs.is_empty();
            if menu_item(wb, ui, Action::CloseTab, &crate::i18n::tr("s0189"))
                .icon(IconName::Close)
                .disabled(empty)
                .clicked()
            {
                wb.close_active_tab();
            }
            if menu_item(wb, ui, Action::CloseOtherTabs, &crate::i18n::tr("s0190"))
                .icon(IconName::Files)
                .disabled(wb.tabs.len() < 2)
                .clicked()
            {
                wb.close_others_of_active();
            }
            if ui
                .menu_item(crate::i18n::tr("s0513"))
                .icon(IconName::ChevronsLeft)
                .disabled(empty)
                .clicked()
            {
                wb.close_left_of_active();
            }
            if ui
                .menu_item(crate::i18n::tr("s0514"))
                .icon(IconName::ChevronsRight)
                .disabled(empty)
                .clicked()
            {
                wb.close_right_of_active();
            }
            if ui
                .menu_item(crate::i18n::tr("s0515"))
                .icon(IconName::Trash)
                .disabled(empty)
                .clicked()
            {
                wb.close_all_tabs();
            }
            ui.menu_separator();
            if ui
                .menu_item(crate::i18n::tr("s0516"))
                .icon(IconName::List)
                .clicked()
            {
                wb.open_tab_manager();
            }
        });
        ui.menu(crate::i18n::tr("s0194")).children(|ui| {
            if ui
                .menu_item(crate::i18n::tr("s0052"))
                .icon(IconName::Plug)
                .clicked()
            {
                wb.open_connections_tab();
            }
            if ui
                .menu_item(crate::i18n::tr("s0517"))
                .icon(IconName::FolderOpen)
                .clicked()
            {
                wb.begin_external_connection_import();
            }
            if menu_item(wb, ui, Action::QueryHistory, &crate::i18n::tr("s0185"))
                .icon(IconName::History)
                .clicked()
            {
                wb.open_or_focus_tab(
                    |k| matches!(k, TabKind::History),
                    |id| crate::model::Tab::new(id, crate::i18n::tr("s0185"), TabKind::History),
                );
            }
            if menu_item(wb, ui, Action::ImportData, &crate::i18n::tr("s0518"))
                .icon(IconName::FileOpen)
                .clicked()
            {
                wb.begin_import(None);
            }
            if menu_item(wb, ui, Action::ExecuteSqlFile, &crate::i18n::tr("s0519"))
                .icon(IconName::FileOpen)
                .clicked()
            {
                wb.begin_execute_file();
            }
            if menu_item(wb, ui, Action::Settings, &crate::i18n::tr("s0186"))
                .icon(IconName::Settings)
                .clicked()
            {
                wb.open_settings_tab();
            }
            ui.menu_separator();
            if ui
                .menu_item(crate::i18n::tr("s0520"))
                .icon(IconName::Refresh)
                .clicked()
            {
                wb.restart_bridge();
            }
        });
        ui.menu(crate::i18n::tr("s0521")).children(|ui| {
            if ui
                .menu_item(crate::i18n::tr("s0522"))
                .icon(IconName::Info)
                .clicked()
            {
                wb.open_or_focus_tab(
                    |k| matches!(k, TabKind::About),
                    |id| crate::model::Tab::new(id, crate::i18n::tr("s0523"), TabKind::About),
                );
            }
            // 用户不需要知道 state 目录在哪，但排查问题时要能一键打开。
            if ui
                .menu_item(crate::i18n::tr("s0524"))
                .icon(IconName::FolderOpen)
                .clicked()
            {
                let dir = crate::logging::log_dir();
                let _ = std::fs::create_dir_all(&dir);
                match crate::util::open_dir(&dir) {
                    Ok(()) => {
                        wb.status = crate::i18n::tr_args("s0898", &[("arg0", &dir.display())]);
                        wb.toast = Some((wb.status.clone(), false));
                    }
                    Err(e) => {
                        wb.status = crate::i18n::tr_args(
                            "s0979",
                            &[("dir", &(dir.display())), ("e", &(e))],
                        );
                        wb.toast = Some((wb.status.clone(), true));
                    }
                }
            }
        });
    });
}
