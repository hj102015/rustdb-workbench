#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cpui::Options;
use rustdb_workbench::app::Workbench;

fn main() -> Result<(), cpui::Error> {
    rustdb_workbench::logging::init();
    rustdb_workbench::logging::info(&format!(
        "启动 RustDB Workbench {} ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    let options = Options::new("RustDB Workbench · Rust 数据库工作台")
        .size(1280, 800)
        .min_size(860, 540)
        .decorations(false);
    let result = cpui::run(options, Workbench::new());
    rustdb_workbench::logging::info("退出");
    result
}
