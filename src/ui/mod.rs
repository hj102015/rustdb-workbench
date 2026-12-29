//! UI 图层：外壳、菜单、工具栏与各类对话框。
//!
//! 每个文件只负责一块界面区域，避免单个 `mod.rs` 继续膨胀。

pub mod connections;
pub mod data_grid;
pub mod er_diagram;
pub mod import_dialog;
pub mod object_browser;
pub mod plan_view;
pub mod result_compare;
pub mod settings;
pub mod sidebar;
pub mod source_view;
pub mod sql_assist;
pub mod sql_editor;
pub mod structure;
pub mod tab_bar;
pub mod tab_manager;

pub mod about;
pub mod cell_view;
pub mod dialogs;
pub mod export_dialog;
pub mod history;
pub mod menu;
pub mod shell;
#[cfg(test)]
mod tests;
pub mod toolbar;

pub use about::about;
pub use cell_view::{cell_view_dialog, hex_decode, hex_to_text};
pub use dialogs::dialogs;
pub use export_dialog::{export_sql_dialog, truncate};
pub use history::history;
pub use menu::menu_bar;
pub use shell::{
    GRID_ROW_HEIGHT, chrono_stamp, grid_cell, is_active_sql_tab, main_area, status_bar, title_bar,
};
pub use toolbar::{run_active_sql, toolbar};
