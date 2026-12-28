//! 菜单栏：连接、工具与帮助菜单。

use super::*;

use cpui::{IconName, Ui};

use crate::app::{Workbench};
use crate::model::{TabKind};
use crate::shortcuts::{Action, menu_item};

pub fn menu_bar(wb: &mut Workbench, ui: &mut Ui<'_>) {
    let sql_tab = is_active_sql_tab(wb);
    ui.menu_bar().children(|ui| {
        ui.menu("文件").children(|ui| {
            if menu_item(wb, ui, Action::NewConnection, "新建连接…").icon(IconName::Plus).clicked() {
                wb.begin_new_connection(Vec::new());
                ui.open_dialog("connection");
            }
            if ui.menu_item("新建分组…").icon(IconName::FolderPlus).clicked() {
                wb.group_dialog = Some(crate::app::GroupDialog {
                    mode: crate::app::GroupDialogMode::Create,
                    path: String::new(),
                    original: Vec::new(),
                });
                ui.open_dialog("group");
            }
            if menu_item(wb, ui, Action::NewQuery, "新建 SQL 查询").icon(IconName::FileCode).clicked() {
                wb.open_sql_tab(wb.active_conn_id(), String::new());
            }
            ui.menu_separator();
            if menu_item(wb, ui, Action::OpenSqlFile, "打开 SQL 文件…").icon(IconName::FileOpen).clicked() {
                wb.pending_sql_open = true;
            }
            if menu_item(wb, ui, Action::SaveSqlFile, "保存当前 SQL 为…").icon(IconName::Save).disabled(!sql_tab).clicked() {
                wb.pending_sql_save = true;
            }
            ui.menu_separator();
            if ui.menu_item("退出").clicked() {
                ui.quit();
            }
        });
        ui.menu("编辑").children(|ui| {
            if menu_item(wb, ui, Action::FormatSql, "格式化 SQL").icon(IconName::Wrench).disabled(!sql_tab).clicked() {
                if let Some(tab) = wb.tabs.get_mut(wb.active_tab) {
                    if let TabKind::SqlEditor(editor) = &mut tab.kind {
                        editor.sql = crate::util::format_sql(&editor.sql);
                    }
                }
            }
            if ui.menu_item("清空结果").disabled(!sql_tab).clicked() {
                if let Some(tab) = wb.tabs.get_mut(wb.active_tab) {
                    if let TabKind::SqlEditor(editor) = &mut tab.kind {
                        editor.result = None;
                        editor.status = "就绪".into();
                    }
                }
            }
        });
        ui.menu("视图").children(|ui| {
            for (key, label) in [("system", "跟随系统"), ("light", "浅色主题"), ("dark", "深色主题")] {
                if ui.menu_item(label).clicked() {
                    wb.config.settings.appearance = key.into();
                    wb.settings_form.appearance_edit = key.into();
                    wb.persist();
                }
            }
            ui.menu_separator();
            for p in crate::palette::PALETTES {
                let mark = if wb.config.settings.theme_palette == p.id { "● " } else { "   " };
                if ui.menu_item(format!("{mark}主题色板 · {}", p.name)).clicked() {
                    wb.config.settings.theme_palette = p.id.into();
                    wb.settings_form.palette_edit = p.id.into();
                    wb.persist();
                }
            }
            ui.menu_separator();
            if menu_item(wb, ui, Action::RefreshTree, "刷新对象树").icon(IconName::Refresh).clicked() {
                wb.refresh_object_tree();
            }
        });
        ui.menu("窗口").children(|ui| {
            let empty = wb.tabs.is_empty();
            if menu_item(wb, ui, Action::CloseTab, "关闭当前标签页")
                .icon(IconName::Close)
                .disabled(empty)
                .clicked()
            {
                wb.close_active_tab();
            }
            if menu_item(wb, ui, Action::CloseOtherTabs, "关闭其他标签页")
                .icon(IconName::Files)
                .disabled(wb.tabs.len() < 2)
                .clicked()
            {
                wb.close_others_of_active();
            }
            if ui.menu_item("关闭左侧标签页").icon(IconName::ChevronsLeft).disabled(empty).clicked() {
                wb.close_left_of_active();
            }
            if ui.menu_item("关闭右侧标签页").icon(IconName::ChevronsRight).disabled(empty).clicked() {
                wb.close_right_of_active();
            }
            if ui.menu_item("关闭全部标签页").icon(IconName::Trash).disabled(empty).clicked() {
                wb.close_all_tabs();
            }
            ui.menu_separator();
            if ui.menu_item("标签页管理…").icon(IconName::List).clicked() {
                wb.open_tab_manager();
            }
        });
        ui.menu("工具").children(|ui| {
            if ui.menu_item("连接管理").icon(IconName::Plug).clicked() {
                wb.open_connections_tab();
            }
            if ui.menu_item("导入外部连接配置…").icon(IconName::FolderOpen).clicked() {
                wb.begin_external_connection_import();
            }
            if menu_item(wb, ui, Action::QueryHistory, "查询历史").icon(IconName::History).clicked() {
                wb.open_or_focus_tab(
                    |k| matches!(k, TabKind::History),
                    |id| crate::model::Tab::new(id, "查询历史", TabKind::History),
                );
            }
            if menu_item(wb, ui, Action::ImportData, "导入 CSV / Excel 数据…").icon(IconName::FileOpen).clicked() {
                wb.begin_import(None);
            }
            if menu_item(wb, ui, Action::ExecuteSqlFile, "执行 SQL 文件 / 恢复备份…").icon(IconName::FileOpen).clicked() {
                wb.begin_execute_file();
            }
            if menu_item(wb, ui, Action::Settings, "设置 / JDBC 驱动").icon(IconName::Settings).clicked() {
                wb.open_settings_tab();
            }
            ui.menu_separator();
            if ui.menu_item("重启 Java JDBC 桥接").icon(IconName::Refresh).clicked() {
                wb.restart_bridge();
            }
        });
        ui.menu("帮助").children(|ui| {
            if ui.menu_item("关于 RustDB Workbench").icon(IconName::Info).clicked() {
                wb.open_or_focus_tab(
                    |k| matches!(k, TabKind::About),
                    |id| crate::model::Tab::new(id, "关于", TabKind::About),
                );
            }
            // 用户不需要知道 state 目录在哪，但排查问题时要能一键打开。
            if ui.menu_item("打开日志目录").icon(IconName::FolderOpen).clicked() {
                let dir = crate::logging::log_dir();
                let _ = std::fs::create_dir_all(&dir);
                match crate::util::open_dir(&dir) {
                    Ok(()) => {
                        wb.status = format!("已打开日志目录 {}", dir.display());
                        wb.toast = Some((wb.status.clone(), false));
                    }
                    Err(e) => {
                        wb.status = format!("无法打开日志目录 {}：{e}", dir.display());
                        wb.toast = Some((wb.status.clone(), true));
                    }
                }
            }
        });
    });
}
