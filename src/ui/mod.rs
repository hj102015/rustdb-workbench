pub mod connections;
pub mod data_grid;
pub mod er_diagram;
pub mod import_dialog;
pub mod object_browser;
pub mod plan_view;
pub mod settings;
pub mod sidebar;
pub mod source_view;
pub mod sql_assist;
pub mod sql_editor;
pub mod structure;

use cpui::{FileDialog, IconName, Ui};

use crate::app::{ExportFormat, Workbench};
use crate::model::{PendingAction, Tab, TabKind};

/// Standard row height for database tables and metadata grids.
pub const GRID_ROW_HEIGHT: f32 = 28.0;

/// Declares a table cell with grid borders (vertical column divider and horizontal row divider).
/// CPUI's `Table` draws an outer frame and a header separator, but not cell grid lines.
pub fn grid_cell<R>(
    row: &mut cpui::TableRow<'_, '_>,
    last: bool,
    content: impl FnOnce(&mut Ui<'_>) -> R,
) -> R {
    row.cell(|ui| {
        ui.row().w_fill().h(GRID_ROW_HEIGHT).children(|ui| {
            let result = ui.column().w_fill().h_fill().children(|ui| {
                let result = ui.row().w_fill().h_fill().items_center().px(6).children(content);
                ui.separator();
                result
            });
            if !last {
                ui.vertical_separator();
            }
            result
        })
    })
}

/// Single-layer window bar: menus on the left, window controls on the right,
/// and empty space drags (double-click toggles maximize) the frameless window.
pub fn title_bar(wb: &mut Workbench, ui: &mut Ui<'_>) {
    let bg = ui.theme().background;
    ui.row().w_fill().drag_window().bg(bg).px(4).py(2).children(|ui| {
        ui.row().children(|ui| menu_bar(wb, ui));
        ui.spacer();
        ui.text("RustDB Workbench").text_sm().muted();
        ui.spacer();
        ui.row().gap(0).children(|ui| {
            if ui.button("").icon(IconName::Minus).icon_only().ghost()
                .w(36).tab_stop(false).tooltip("最小化").clicked()
            {
                ui.minimize_window();
            }
            let maximized = ui.window_maximized();
            if ui.button("")
                .icon(if maximized { IconName::WindowRestore } else { IconName::WindowMaximize })
                .icon_only().ghost().w(36).tab_stop(false).maximize_button()
                .tooltip(if maximized { "还原" } else { "最大化" }).clicked()
            {
                ui.set_window_maximized(!maximized);
            }
            if ui.button("").icon(IconName::Close).icon_only().ghost()
                .w(36).tab_stop(false).tooltip("关闭").clicked()
            {
                ui.request_close();
            }
        });
    });
}

fn is_active_sql_tab(wb: &Workbench) -> bool {
    wb.tabs
        .get(wb.active_tab)
        .is_some_and(|t| matches!(t.kind, TabKind::SqlEditor(_)))
}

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

pub fn chrono_stamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "1".into())
}

pub fn toolbar(wb: &mut Workbench, ui: &mut Ui<'_>) {
    if wb.pending_sql_open {
        wb.pending_sql_open = false;
        ui.show_file_dialog("open_sql", FileDialog::open_file().filter("SQL 脚本", &["sql"]));
    }
    if wb.pending_sql_save {
        wb.pending_sql_save = false;
        ui.show_file_dialog("save_sql", FileDialog::save_file().file_name("query.sql"));
    }
    if wb.source_save_pending {
        wb.source_save_pending = false;
        let name = wb.tabs.get(wb.active_tab).and_then(|t| match &t.kind {
            TabKind::Source(s) => Some(s.name.clone()),
            _ => None,
        }).unwrap_or_else(|| "source".into());
        ui.show_file_dialog(
            "save_source",
            FileDialog::save_file().file_name(&format!("{name}.sql")).filter("SQL 脚本", &["sql"]),
        );
    }
    if let Some(paths) = ui.file_dialog_result("save_source") {
        if let Some(path) = paths.first() {
            let sql = wb.tabs.get(wb.active_tab).and_then(|t| match &t.kind {
                TabKind::Source(s) => Some(s.sql.clone()),
                _ => None,
            });
            if let Some(sql) = sql {
                if let Err(e) = std::fs::write(path, sql) {
                    wb.toast = Some((format!("保存失败: {e}"), true));
                } else {
                    wb.status = format!("已保存 {}", path.display());
                }
            }
        }
    }
    if let Some(paths) = ui.file_dialog_result("open_sql") {
        if let Some(path) = paths.first() {
            if let Ok(text) = std::fs::read_to_string(path) {
                wb.open_sql_tab(wb.active_conn_id(), text);
                wb.status = format!("已打开 {}", path.display());
            }
        }
    }
    if let Some(paths) = ui.file_dialog_result("save_sql") {
        if let Some(path) = paths.first() {
            let sql = wb.tabs.get(wb.active_tab).and_then(|t| match &t.kind {
                TabKind::SqlEditor(e) => Some(e.sql.clone()),
                _ => None,
            });
            if let Some(sql) = sql {
                if let Err(e) = std::fs::write(path, sql) {
                    wb.toast = Some((format!("保存失败: {e}"), true));
                } else {
                    wb.status = format!("已保存 {}", path.display());
                }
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
            FileDialog::open_file().filter("连接配置", &["json"]),
        );
    }
    if let Some(paths) = ui.file_dialog_result("export_connections") {
        if let Some(path) = paths.first() {
            wb.export_connection_file(path);
        }
    }
    if let Some(paths) = ui.file_dialog_result("import_connections") {
        if let Some(path) = paths.first() {
            wb.load_connection_import(path);
        }
    }
    if wb.transfer.import_open_pending {
        wb.transfer.import_open_pending = false;
        ui.show_file_dialog(
            "import_data",
            FileDialog::open_file().filter("CSV / Excel", &["csv", "tsv", "txt", "xlsx", "xls", "xlsb", "ods"]),
        );
    }
    if let Some(paths) = ui.file_dialog_result("import_data") {
        if let Some(path) = paths.first() {
            wb.load_import_file(path);
        }
    }
    if wb.transfer.export_pending {
        wb.transfer.export_pending = false;
        let name = wb
            .transfer.export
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
            Some(ExportFormat::Csv) => FileDialog::save_file().file_name(&name).filter("CSV 数据", &["csv", "gz"]),
            _ => FileDialog::save_file().file_name(&name).filter("SQL 脚本", &["sql", "gz"]),
        };
        ui.show_file_dialog("export_sql", filter);
    }
    if wb.execute_file_pending {
        wb.execute_file_pending = false;
        ui.show_file_dialog(
            "execute_file",
            FileDialog::open_file().filter("SQL 脚本 / 备份", &["sql", "gz"]),
        );
    }
    if let Some(paths) = ui.file_dialog_result("execute_file") {
        if let Some(path) = paths.first() {
            wb.send_execute_file(path.clone());
        }
    }
    if let Some(paths) = ui.file_dialog_result("export_sql") {
        if let Some(path) = paths.first() {
            wb.send_export_sql(path.to_string_lossy().to_string());
        }
    }

    ui.row().w_fill().gap(8).px(10).py(6).children(|ui| {
        if ui.button("新建连接").icon(IconName::Plus).clicked() {
            wb.begin_new_connection(Vec::new());
            ui.open_dialog("connection");
        }

        let connections: Vec<(String, String)> = wb
            .config
            .connections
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
            ui.select(&mut conn_choice, &connections).w(190);
            if conn_choice != wb.active_conn_id().unwrap_or_default() {
                if let Some(tab) = wb.tabs.get_mut(wb.active_tab) {
                    if let TabKind::SqlEditor(editor) = &mut tab.kind {
                        editor.conn_id = Some(conn_choice);
                    }
                }
            }
        } else {
            ui.text("尚未配置连接").muted();
        }

        if ui.button("新建查询").icon(IconName::FileCode).clicked() {
            wb.open_sql_tab(wb.active_conn_id(), String::new());
        }
        if ui.button("执行").icon(IconName::Play).primary()
            .disabled(!is_active_sql_tab(wb)).clicked()
        {
            run_active_sql(wb);
        }
        let active_conn = wb.active_conn_id().filter(|id| wb.connected.contains(id));
        let auto_commit = active_conn.as_deref().map(|id| wb.is_auto_commit(id)).unwrap_or(true);
        if ui.button(if auto_commit { "自动提交" } else { "手动事务" })
            .small()
            .disabled(active_conn.is_none())
            .clicked()
        {
            if let Some(id) = &active_conn {
                wb.set_auto_commit(id, auto_commit);
            }
        }
        if ui.button("提交").small()
            .disabled(active_conn.is_none() || auto_commit).clicked()
        {
            if let Some(id) = &active_conn {
                wb.commit_tx(id);
            }
        }
        if ui.button("回滚").small()
            .disabled(active_conn.is_none() || auto_commit).clicked()
        {
            if let Some(id) = &active_conn {
                wb.rollback_tx(id);
            }
        }
        if ui.button("连接管理").icon(IconName::Plug).clicked() {
            wb.open_connections_tab();
        }
        ui.spacer();
        if ui.button("设置").icon(IconName::Settings).clicked() {
            wb.open_settings_tab();
        }
    });
}

pub fn run_active_sql(wb: &mut Workbench) {
    let tab_id = wb.tabs.get(wb.active_tab).map(|t| t.id);
    let Some(tab_id) = tab_id else { return };
    let sql = match wb.tabs.get(tab_id) {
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
    wb.send_sql(tab_id, chosen, false, false);
}

/// CPUI's `tabs` selects by tab id, while `wb.active_tab` is an index into `wb.tabs`.
/// Map the selected (or closed) id back to a valid index after updating `tabs`.
fn resolve_active_index(tabs: &[Tab], previous: usize, selected_id: usize) -> usize {
    tabs.iter()
        .position(|t| t.id == selected_id)
        .unwrap_or_else(|| previous.min(tabs.len().saturating_sub(1)))
}

pub fn main_area(wb: &mut Workbench, ui: &mut Ui<'_>) {
    let tab_list: Vec<(usize, String)> = wb.tabs.iter().map(|t| (t.id, t.title.clone())).collect();
    let mut selected_id = wb.tabs.get(wb.active_tab).map(|t| t.id).unwrap_or(0);
    let mut closed = None;
    ui.tabs(&mut selected_id, &tab_list).closable(&mut closed);
    if let Some(closed_id) = closed {
        if let Some(pos) = wb.tabs.iter().position(|t| t.id == closed_id) {
            wb.tabs.remove(pos);
        }
    }
    wb.active_tab = resolve_active_index(&wb.tabs, wb.active_tab, selected_id);

    let active_id = wb.tabs.get(wb.active_tab).map(|t| t.id);
    if let Some(active_id) = active_id {
        match &wb.tabs[wb.active_tab].kind {
            TabKind::SqlEditor(_) => sql_editor::render(wb, active_id, ui),
            TabKind::DataGrid(_) => data_grid::render(wb, active_id, ui),
            TabKind::Structure(_) => structure::render(wb, active_id, ui),
            TabKind::ObjectBrowser(_) => object_browser::render(wb, active_id, ui),
            TabKind::ErDiagram(_) => er_diagram::render(wb, active_id, ui),
            TabKind::Source(_) => source_view::render(wb, active_id, ui),
            TabKind::Settings => settings::render(wb, ui),
            TabKind::Connections => connections::render(wb, ui),
            TabKind::History => history(wb, ui),
            TabKind::About => about(wb, ui),
        }
    }
}

fn history(wb: &mut Workbench, ui: &mut Ui<'_>) {
    let items = wb.history.clone();
    ui.column().w_fill().h_fill().gap(8).p(12).children(|ui| {
        ui.row().w_fill().gap(8).children(|ui| {
            ui.heading("查询历史");
            ui.spacer();
            if ui.button("清空历史").small().clicked() {
                wb.history.clear();
                wb.save_history();
            }
        });
        if items.is_empty() {
            ui.empty("暂无查询记录").description("执行过的 SQL 会显示在这里");
        } else {
            ui.scroll().w_fill().h_fill().children(|ui| {
                for (i, sql) in items.iter().enumerate() {
                    ui.key(i, |ui| {
                        ui.card().w_fill().children(|ui| {
                            ui.column().w_fill().gap(6).p(10).children(|ui| {
                                ui.text(format!("#{}", i + 1)).text_sm().muted();
                                ui.text(sql).mono().selectable();
                                ui.row().gap(8).children(|ui| {
                                    if ui.button("复制到编辑器").small().clicked() {
                                        wb.open_sql_tab(wb.active_conn_id(), sql.clone());
                                    }
                                    if ui.button("复制 SQL").small().clicked() {
                                        ui.copy_text(sql);
                                    }
                                });
                            });
                        });
                    });
                }
            });
        }
    });
}

fn about(wb: &mut Workbench, ui: &mut Ui<'_>) {
    const REPO_URL: &str = env!("CARGO_PKG_REPOSITORY");
    ui.column().w_fill().gap(10).p(20).children(|ui| {
        ui.heading("RustDB Workbench");
        ui.text("RustDB Workbench 是基于 Rust + CPUI + Java JDBC 的轻量级跨平台数据库工作台。")
            .muted();
        ui.text("纯 CPU 软件渲染，不依赖 GPU 与浏览器内核；通过独立 Java 进程执行 JDBC，避免 JNI 与 glibc 兼容问题。");
        ui.separator();
        ui.text(format!("应用程序版本: {}", env!("CARGO_PKG_VERSION")));
        ui.text(format!("桥接版本: {}", wb.info.bridge_version));
        ui.text(format!("Java: {} ({})", wb.info.java_version, wb.info.java_vendor));
        ui.text(format!("系统: {} / {}", wb.info.os_name, wb.info.os_arch));
        ui.text(format!("已加载 JDBC 驱动: {}", wb.drivers.len()));
        ui.text(format!("配置文件: {}", crate::config::config_path().display())).muted();
        ui.separator();
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text("GitHub:");
            if ui.button(REPO_URL).link().tooltip("在浏览器中打开项目主页").clicked() {
                if let Err(err) = crate::util::open_url(REPO_URL) {
                    wb.toast = Some((err, true));
                }
            }
            if ui.button("复制链接").small().clicked() {
                ui.copy_text(REPO_URL);
                wb.toast = Some(("GitHub 地址已复制".into(), false));
            }
        });
    });
}

pub fn status_bar(wb: &mut Workbench, ui: &mut Ui<'_>) {
    ui.row().w_fill().gap(12).px(10).py(4).children(|ui| {
        let alive = wb.bridge.as_ref().map(|b| b.is_alive()).unwrap_or(false);
        let dot = if alive {
            "● JDBC 桥接运行中"
        } else {
            "○ JDBC 桥接未启动"
        };
        ui.text(dot).text_sm();
        if !alive {
            if let Some(err) = wb.bridge.as_ref().and_then(|b| b.last_error()) {
                ui.text(err).text_sm().muted();
            }
        }
        if let Some(db) = wb.active_conn_id().as_deref()
            .and_then(|cid| wb.conn_database.get(cid))
            .filter(|db| !db.is_empty())
        {
            ui.text(format!("数据库: {db}")).text_sm().muted();
        }
        ui.text(&wb.status).text_sm().muted();
        // Long-running export / script execution has no other cancel affordance.
        let busy = wb.pending.values().find_map(|action| match action {
            PendingAction::ExportSql(conn_id) | PendingAction::ExecuteFile(conn_id) => {
                Some(conn_id.clone())
            }
            _ => None,
        });
        if let Some(conn_id) = busy {
            if ui.button("停止").icon(IconName::Stop).small().clicked() {
                wb.cancel_query(&conn_id);
            }
        }
        if let Some(conn_id) = wb.active_conn_id().filter(|id| wb.connected.contains(id)) {
            let tx = if wb.is_auto_commit(&conn_id) { "自动提交" } else { "手动事务（未提交）" };
            ui.text(tx).text_sm().muted();
        }
        ui.spacer();
        ui.text(format!(
            "Java {} · {} 驱动 · {} 连接",
            wb.info.java_version,
            wb.drivers.len(),
            wb.connected.len()
        ))
        .text_sm()
        .muted();
    });
}

fn hex_decode(hex: &str) -> Option<Vec<u8>> {
    let b = hex.as_bytes();
    if b.len() % 2 != 0 { return None; }
    (0..b.len()).step_by(2).map(|i| {
        let hi = (b[i] as char).to_digit(16)?;
        let lo = (b[i + 1] as char).to_digit(16)?;
        Some((hi * 16 + lo) as u8)
    }).collect()
}

fn hex_to_text(hex: &str) -> String {
    match hex_decode(hex) {
        Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        None => hex.to_string(),
    }
}

fn cell_view_dialog(wb: &mut Workbench, ui: &mut Ui<'_>) {
    if wb.cell_view.is_some() && !ui.is_dialog_open("cell-value") {
        ui.open_dialog("cell-value");
    }
    if wb.cell_save_pending {
        wb.cell_save_pending = false;
        let name = wb.cell_view.as_ref()
            .map(|v| format!("{}-{}.txt", v.table, v.column))
            .unwrap_or_else(|| "cell.txt".into());
        ui.show_file_dialog("save_cell", FileDialog::save_file().file_name(&name));
    }
    if let Some(paths) = ui.file_dialog_result("save_cell") {
        if let Some(path) = paths.first() {
            if let Some(view) = wb.cell_view.as_ref() {
                let result = if view.binary && !view.hex_mode {
                    hex_decode(&view.value)
                        .ok_or_else(|| "十六进制内容无效".to_string())
                        .and_then(|bytes| std::fs::write(path, bytes).map_err(|e| e.to_string()))
                } else {
                    std::fs::write(path, &view.value).map_err(|e| e.to_string())
                };
                match result {
                    Ok(()) => wb.status = format!("已保存 {}", path.display()),
                    Err(e) => wb.toast = Some((format!("保存失败: {e}"), true)),
                }
            }
        }
    }
    let Some(mut view) = wb.cell_view.clone() else { return };
    if ui.dialog_dismissed("cell-value") {
        wb.cell_view = None;
        ui.close_dialog("cell-value");
        return;
    }
    let mut close = false;
    ui.dialog("cell-value")
        .title(format!("{} · {} · 完整单元格", view.table, view.column))
        .children(|ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                ui.text(&view.status).text_sm().muted();
                if view.binary {
                    ui.row().w_fill().gap(6).children(|ui| {
                        if ui.button("十六进制").small().clicked() { view.hex_mode = true; }
                        if ui.button("UTF-8 文本预览").small().clicked() { view.hex_mode = false; }
                    });
                }
                let content = if view.binary && !view.hex_mode {
                    hex_to_text(&view.value)
                } else {
                    view.value.clone()
                };
                let mut shown: String = content.chars().take(200_000).collect();
                if shown.len() < content.len() {
                    ui.text("内容过长，仅预览前 200000 字符；另存文件会写出完整内容").text_sm().muted();
                }
                ui.textarea(&mut shown).mono().read_only().w_fill().h(300);
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button("另存为文件").small().clicked() { wb.cell_save_pending = true; }
                    if ui.button("关闭").small().clicked() { close = true; }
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

pub fn dialogs(wb: &mut Workbench, ui: &mut Ui<'_>) {
    cell_view_dialog(wb, ui);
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
                .alert_dialog("ssh-trust", "确认 SSH 主机密钥")
                .description(format!(
                    "首次连接 {}，尚未信任其主机密钥：\n\n{}\n\n请与服务器管理员核对指纹；指纹不符说明可能存在中间人攻击。",
                    prompt.host_key, prompt.fingerprint
                ))
                .confirm("信任并连接")
                .confirmed();
            if confirmed {
                wb.trust_ssh_host();
            }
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
            .alert_dialog("confirm-sql-file", "执行 SQL 文件？")
            .description(format!(
                "将按分号逐条执行文件 {}，不会开启事务。\n遇错即停；生产库请务必先核对脚本内容。",
                file
            ))
            .confirm("开始执行")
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
            .alert_dialog("discard-data", "放弃未保存的数据修改？")
            .description(
                "当前数据页有未保存的单元格修改、新增行或删除行。\n继续刷新 / 翻页 / 更改筛选会丢弃这些修改。",
            )
            .confirm("放弃并继续")
            .danger()
            .confirmed();
        if confirmed {
            wb.pending_data_reload = None;
            wb.apply_data_reload(req);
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
            .alert_dialog("confirm-sql", "确认执行写入语句？")
            .description(format!(
                "即将在连接 {} 上执行写入或高风险 SQL：\n{}\n\n请确认已核对语句。",
                confirm.conn_id,
                truncate(&confirm.sql, 260)
            ))
            .confirm("继续执行")
            .danger()
            .confirmed();
        if confirmed {
            wb.confirm_sql = None;
            if let Some(mutation) = confirm.mutation {
                wb.dispatch_mutation(confirm.tab_id, confirm.conn_id, confirm.sql, mutation);
            } else {
                wb.dispatch_sql(confirm.tab_id, confirm.conn_id, confirm.sql, confirm.explain);
            }
        }
    }

    if wb.delete_connection_id.is_some() && !ui.is_dialog_open("delete-connection") {
        ui.open_dialog("delete-connection");
    }
    if let Some(id) = wb.delete_connection_id.clone() {
        if ui.dialog_dismissed("delete-connection") {
            wb.delete_connection_id = None;
        }
        let confirmed = ui
            .alert_dialog("delete-connection", "删除连接？")
            .description("该连接配置将从本地配置文件中移除。")
            .confirm("删除")
            .danger()
            .confirmed();
        if confirmed {
            wb.delete_connection_id = None;
            wb.delete_connection(&id);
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
            .alert_dialog("delete-group", "删除分组？")
            .description(format!(
                "将删除分组「{}」及其子分组；其中的连接会移动到上级分组，不会被删除。",
                crate::config::join_group_path(&path)
            ))
            .confirm("删除")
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
        ui.dialog("snippet").title("编辑 SQL 片段").children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.field("名称").children(|ui| {
                    ui.text_input(&mut dialog.title).placeholder("例如：分页查询").w_fill();
                });
                ui.field("触发前缀").children(|ui| {
                    ui.text_input(&mut dialog.prefix).placeholder("例如：sel").w_fill();
                });
                ui.field("SQL 模板（支持 ${1:列名} 占位符）").children(|ui| {
                    ui.textarea(&mut dialog.body).mono().w_fill().h(150);
                });
                ui.row().w_fill().gap(8).children(|ui| {
                    if dialog.editing.is_some() && ui.button("删除片段").danger().small().clicked() {
                        delete = true;
                    }
                    ui.spacer();
                    if ui.button("取消").small().clicked() { cancelled = true; }
                    if ui.button("保存片段").primary().small().clicked() { submit = true; }
                });
            });
        });
        if cancelled {
            wb.snippet_dialog = None;
            ui.close_dialog("snippet");
        } else if delete {
            if let Some(idx) = dialog.editing { wb.delete_snippet(idx); }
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
            crate::app::GroupDialogMode::Create => "新建分组",
            crate::app::GroupDialogMode::Rename => "重命名分组",
        };
        let mut submit = false;
        ui.dialog("group").title(title).children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.field("分组路径").children(|ui| {
                    ui.text_input(&mut dialog.path)
                        .placeholder("例如 生产 / 华东 / 核心")
                        .autofocus();
                });
                ui.text("使用 / 分隔可创建任意层级分组。")
                    .text_sm()
                    .muted();
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button("取消").small().clicked() {
                        wb.group_dialog = None;
                        ui.close_dialog("group");
                    }
                    if ui.button("确定").primary().small().clicked() {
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
        let target = crate::util::qualified_ident(&node.catalog, &node.schema, &node.name, &quote);
        let verb = if node.kind == crate::model::NodeKind::View
            || node.object_type.eq_ignore_ascii_case("VIEW")
            || node.object_type.eq_ignore_ascii_case("SYSTEM VIEW")
        {
            "DROP VIEW"
        } else {
            "DROP TABLE"
        };
        let confirmed = ui
            .alert_dialog("delete-table", "删除表 / 视图？")
            .description(format!(
                "即将执行：\n{verb} {target};\n\n表结构与数据将被数据库删除，且不可撤销。相关的打开标签页会被关闭。"
            ))
            .confirm("删除")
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
        let mysql = wb.is_mysql_like(&dialog.conn_id);
        ui.dialog("create-table").title("新建表").children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.field("表名").children(|ui| {
                    ui.text_input(&mut dialog.name).placeholder("例如 sys_user").mono().autofocus();
                });
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text("列定义").text_sm().muted();
                    ui.spacer();
                    if ui.button("添加列").icon(IconName::Plus).small().clicked() {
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
                    if ui.button("重新生成 SQL").icon(IconName::Refresh).small().clicked() {
                        Workbench::regenerate_create_sql(&mut dialog, &quote, mysql);
                    }
                });
                ui.scroll().h(160).w_fill().children(|ui| {
                    ui.column().w_fill().gap(4).children(|ui| {
                        for i in 0..dialog.columns.len() {
                            let col = &mut dialog.columns[i];
                            ui.row().w_fill().gap(4).items_center().children(|ui| {
                                ui.text_input(&mut col.name).placeholder("列名").mono().w(120);
                                ui.text_input(&mut col.type_name).mono().w(110);
                                ui.checkbox(&mut col.primary_key, "PK");
                                ui.checkbox(&mut col.nullable, "空");
                                if ui.button("").icon(IconName::Trash).ghost().small().clicked() {
                                    remove_column = Some(i);
                                }
                            });
                        }
                    });
                });
                ui.field("CREATE TABLE 语句（可直接编辑）").children(|ui| {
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
                    if ui.button("取消").small().clicked() {
                        cancel = true;
                    }
                    if ui.button("创建表").primary().small().clicked() {
                        submit = true;
                    }
                });
            });
        });
        if let Some(i) = remove_column {
            if i < dialog.columns.len() {
                dialog.columns.remove(i);
            }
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
}

fn export_sql_dialog(wb: &mut Workbench, ui: &mut Ui<'_>) {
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

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let take: String = s.chars().take(max).collect();
        format!("{take}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{SqlTab, Tab};

    #[test]
    fn tab_ids_map_back_to_valid_indices_after_close() {
        // Simulate closing tabs and opening new ones so ids are no longer contiguous with indices.
        let tabs = vec![
            Tab::new(0, "SQL 编辑器", TabKind::SqlEditor(SqlTab::default())),
            Tab::new(4, "设置", TabKind::Settings),
            Tab::new(7, "连接管理", TabKind::Connections),
        ];
        assert_eq!(resolve_active_index(&tabs, 0, 7), 2);
        assert_eq!(resolve_active_index(&tabs, 2, 4), 1);
        // A stale/unknown selected id falls back to the nearest valid index.
        assert_eq!(resolve_active_index(&tabs, 2, 99), 2);
        assert_eq!(resolve_active_index(&[], 0, 0), 0);
    }

    #[test]
    fn renders_settings_and_connections_after_tab_id_gaps() {
        use cpui::{Context, Offscreen, Theme};

        use crate::app::tests::IsolatedConfig;

        let _isolated = IsolatedConfig::new();
        let mut wb = Workbench::new();
        wb.tabs = vec![
            Tab::new(0, "SQL 编辑器", TabKind::SqlEditor(SqlTab::default())),
            Tab::new(5, "设置", TabKind::Settings),
            Tab::new(9, "连接管理", TabKind::Connections),
        ];
        wb.active_tab = 2;
        wb.next_tab_id = 10;

        let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
        let mut ctx = Context::new(Theme::dark());
        for expected in ["连接管理", "设置"] {
            ctx.frame(&mut target, &mut wb);
            ctx.frame(&mut target, &mut wb);
            assert_eq!(wb.tabs[wb.active_tab].title, expected);
            let snap = target.snapshot();
            // Sample the main content area; a blank page would be a single flat color.
            let mut colors = std::collections::HashSet::new();
            let width = snap.width as usize;
            for y in (140..700).step_by(12) {
                for x in (340..1240).step_by(12) {
                    let off = y * width + x;
                    if let Some(&pixel) = snap.pixels.get(off) {
                        colors.insert(pixel);
                    }
                }
            }
            assert!(colors.len() > 4, "{} tab rendered blank", expected);
            if expected == "连接管理" {
                wb.active_tab = 1;
            }
        }
    }
}
