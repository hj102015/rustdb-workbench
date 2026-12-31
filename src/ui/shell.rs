//! 窗口外壳：标题栏、主区域与状态栏，以及表格网格的公共渲染工具。

use super::*;

use cpui::{IconName, Ui};

use crate::app::Workbench;
use crate::db_icons;
use crate::model::{PendingAction, TabKind};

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
                let result = ui
                    .row()
                    .w_fill()
                    .h_fill()
                    .items_center()
                    .px(6)
                    .children(content);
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
    ui.row()
        .w_fill()
        .drag_window()
        .bg(bg)
        .px(4)
        .py(2)
        .children(|ui| {
            ui.row().children(|ui| menu_bar(wb, ui));
            ui.spacer();
            ui.text("RustDB Workbench").text_sm().muted();
            ui.spacer();
            ui.row().gap(0).children(|ui| {
                if ui
                    .button("")
                    .icon(IconName::Minus)
                    .icon_only()
                    .ghost()
                    .w(36)
                    .tab_stop(false)
                    .tooltip(crate::i18n::tr("s0618"))
                    .clicked()
                {
                    ui.minimize_window();
                }
                let maximized = ui.window_maximized();
                if ui
                    .button("")
                    .icon(if maximized {
                        IconName::WindowRestore
                    } else {
                        IconName::WindowMaximize
                    })
                    .icon_only()
                    .ghost()
                    .w(36)
                    .tab_stop(false)
                    .maximize_button()
                    .tooltip(if maximized {
                        crate::i18n::tr("s0619")
                    } else {
                        crate::i18n::tr("s0620")
                    })
                    .clicked()
                {
                    ui.set_window_maximized(!maximized);
                }
                if ui
                    .button("")
                    .icon(IconName::Close)
                    .icon_only()
                    .ghost()
                    .w(36)
                    .tab_stop(false)
                    .tooltip(crate::i18n::tr("s0235"))
                    .clicked()
                {
                    ui.request_close();
                }
            });
        });
}

pub fn is_active_sql_tab(wb: &Workbench) -> bool {
    wb.tabs
        .get(wb.active_tab)
        .is_some_and(|t| matches!(t.kind, TabKind::SqlEditor(_)))
}

pub fn chrono_stamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "1".into())
}

pub fn main_area(wb: &mut Workbench, ui: &mut Ui<'_>) {
    // Self-drawn so that every tab answers a right-click with the batch-close menu.
    tab_bar::tab_bar(wb, ui);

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
            TabKind::ResultCompare(_) => result_compare::render(wb, active_id, ui),
            TabKind::About => about(wb, ui),
        }
    } else {
        // Closing every tab (batch close included) must not leave a blank pane.
        ui.empty(crate::i18n::tr("s0621"))
            .icon(IconName::Layers)
            .description(crate::i18n::tr("s0622"))
            .children(|ui| {
                if ui
                    .button(crate::i18n::tr("s0172"))
                    .icon(IconName::FileCode)
                    .primary()
                    .clicked()
                {
                    wb.open_sql_tab(wb.active_conn_id(), String::new());
                }
            });
    }
}

pub fn status_bar(wb: &mut Workbench, ui: &mut Ui<'_>) {
    ui.row().w_fill().gap(12).px(10).py(4).children(|ui| {
        let alive = wb.bridge.as_ref().map(|b| b.is_alive()).unwrap_or(false);
        let dot = if alive {
            crate::i18n::tr("s0623")
        } else {
            crate::i18n::tr("s0624")
        };
        ui.text(dot).text_sm();
        if let Some(profile) = wb
            .active_conn_id()
            .and_then(|cid| wb.config.connections.iter().find(|c| c.id == cid))
        {
            ui.image(db_icons::bitmap_for_profile(profile)).size(14, 14);
        }
        if !alive && let Some(err) = wb.bridge.as_ref().and_then(|b| b.last_error()) {
            ui.text(err).text_sm().muted();
        }
        if let Some(db) = wb
            .active_conn_id()
            .as_deref()
            .and_then(|cid| wb.conn_database.get(cid))
            .filter(|db| !db.is_empty())
        {
            ui.text(crate::i18n::tr_args("s0973", &[("db", &(db))]))
                .text_sm()
                .muted();
        }
        ui.text(&wb.status).text_sm().muted();
        // Long-running export / script execution has no other cancel affordance.
        let busy = wb.pending.values().find_map(|action| match action {
            PendingAction::ExportSql(conn_id) | PendingAction::ExecuteFile(conn_id) => {
                Some(conn_id.clone())
            }
            _ => None,
        });
        if let Some(conn_id) = busy
            && ui
                .button(crate::i18n::tr("s0625"))
                .icon(IconName::Stop)
                .small()
                .clicked()
        {
            wb.cancel_query(&conn_id);
        }
        if let Some(conn_id) = wb.active_conn_id().filter(|id| wb.connected.contains(id)) {
            let tx = if wb.is_auto_commit(&conn_id) {
                crate::i18n::tr("s0626")
            } else {
                crate::i18n::tr("s0627")
            };
            ui.text(tx).text_sm().muted();
        }
        ui.spacer();
        // Entry point for closing several tabs at once.
        if ui
            .button(crate::i18n::tr_args("s0908", &[("arg0", &wb.tabs.len())]))
            .icon(IconName::Layers)
            .ghost()
            .small()
            .tooltip(crate::i18n::tr("s0628"))
            .clicked()
        {
            wb.open_tab_manager();
        }
        ui.text(crate::i18n::tr_args(
            "s0909",
            &[
                ("arg0", &wb.info.java_version),
                ("arg1", &wb.drivers.len()),
                ("arg2", &wb.connected.len()),
            ],
        ))
        .text_sm()
        .muted();
    });
}
