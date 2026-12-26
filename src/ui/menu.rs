//! 菜单栏：连接、工具与帮助菜单。

use super::*;

use cpui::{IconName, Ui};

use crate::app::{Workbench};
use crate::model::{TabKind};

pub fn menu_bar(wb: &mut Workbench, ui: &mut Ui<'_>) {
    let sql_tab = is_active_sql_tab(wb);
    ui.menu_bar().children(|ui| {
        ui.menu("文件").children(|ui| {
            if ui.menu_item("新建连接…").icon(IconName::Plus).clicked() {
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
            if ui.menu_item("新建 SQL 查询").icon(IconName::FileCode).clicked() {
                wb.open_sql_tab(wb.active_conn_id(), String::new());
            }
            ui.menu_separator();
            if ui.menu_item("打开 SQL 文件…").icon(IconName::FileOpen).clicked() {
                wb.pending_sql_open = true;
            }
            if ui.menu_item("保存当前 SQL 为…").icon(IconName::Save).disabled(!sql_tab).clicked() {
                wb.pending_sql_save = true;
            }
            ui.menu_separator();
            if ui.menu_item("退出").clicked() {
                ui.quit();
            }
        });
        ui.menu("编辑").children(|ui| {
            if ui.menu_item("格式化 SQL").icon(IconName::Wrench).disabled(!sql_tab).clicked() {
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
            if ui.menu_item("刷新对象树").icon(IconName::Refresh).clicked() {
                let connected: Vec<crate::config::ConnectionProfile> = wb
                    .config
                    .connections
                    .iter()
                    .filter(|c| wb.connected.contains(&c.id))
                    .cloned()
                    .collect();
                for conn in connected {
                    wb.disconnect_profile(&conn.id);
                    wb.connect_profile(&conn);
                }
            }
        });
        ui.menu("工具").children(|ui| {
            if ui.menu_item("连接管理").icon(IconName::Plug).clicked() {
                wb.open_connections_tab();
            }
            if ui.menu_item("查询历史").icon(IconName::History).clicked() {
                wb.open_or_focus_tab(
                    |k| matches!(k, TabKind::History),
                    |id| crate::model::Tab::new(id, "查询历史", TabKind::History),
                );
            }
            if ui.menu_item("导入 CSV / Excel 数据…").icon(IconName::FileOpen).clicked() {
                wb.begin_import(None);
            }
            if ui.menu_item("执行 SQL 文件 / 恢复备份…").icon(IconName::FileOpen).clicked() {
                wb.begin_execute_file();
            }
            if ui.menu_item("设置 / JDBC 驱动").icon(IconName::Settings).clicked() {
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
        });
    });
}
