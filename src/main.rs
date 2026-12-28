#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rustdb_workbench::app::Workbench;

fn main() -> Result<(), cpui::Error> {
    // `--version` / `--help` 在无图形界面（脚本、SSH、打包脚本）里也能用。
    if let Some(arg) = std::env::args().nth(1) {
        match arg.as_str() {
            "-V" | "--version" => {
                println!("rustdb-workbench {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "-h" | "--help" => {
                println!(
                    "RustDB Workbench {}\n\n用法: rustdb-workbench [选项]\n\n  -V, --version  输出版本\n  -h, --help     显示帮助\n\n运行日志: {}",
                    env!("CARGO_PKG_VERSION"),
                    rustdb_workbench::logging::log_hint()
                );
                return Ok(());
            }
            _ => {}
        }
    }
    rustdb_workbench::logging::init();
    rustdb_workbench::logging::info(&format!(
        "启动 RustDB Workbench {} ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    let config = rustdb_workbench::config::load_config();
    let options = rustdb_workbench::palette::options_with_palette(
        "RustDB Workbench · Rust 数据库工作台",
        &config.settings,
    );
    let result = cpui::run(options, Workbench::new());
    rustdb_workbench::logging::info("退出");
    result
}
