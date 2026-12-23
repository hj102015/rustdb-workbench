#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cpui::Options;
use rustdb_workbench::app::Workbench;

fn main() -> Result<(), cpui::Error> {
    let options = Options::new("RustDB Workbench · Rust 数据库工作台")
        .size(1280, 800)
        .min_size(860, 540)
        .decorations(false);
    cpui::run(options, Workbench::new())
}
