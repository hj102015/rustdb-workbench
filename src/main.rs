#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rustdb_workbench::app::Workbench;

fn main() -> Result<(), cpui::Error> {
    rustdb_workbench::i18n::install();
    // `--version` / `--help` 在无图形界面（脚本、SSH、打包脚本）里也能用。
    if let Some(arg) = std::env::args().nth(1) {
        match arg.as_str() {
            "-V" | "--version" => {
                println!("rustdb-workbench {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "-h" | "--help" => {
                println!(
                    "{}",
                    rustdb_workbench::i18n::tr_args(
                        "s0159",
                        &[
                            ("arg0", &env!("CARGO_PKG_VERSION")),
                            ("arg1", &rustdb_workbench::logging::log_hint()),
                        ]
                    )
                );
                return Ok(());
            }
            _ => {}
        }
    }
    rustdb_workbench::logging::init();
    rustdb_workbench::logging::info(&rustdb_workbench::i18n::tr_args(
        "s0855",
        &[
            ("arg0", &env!("CARGO_PKG_VERSION")),
            ("arg1", &std::env::consts::OS),
            ("arg2", &std::env::consts::ARCH),
        ],
    ));
    let config = rustdb_workbench::config::load_config();
    let title = rustdb_workbench::i18n::tr("s0160");
    let options = rustdb_workbench::palette::options_with_palette(&title, &config.settings);
    let result = cpui::run(options, Workbench::new());
    rustdb_workbench::logging::info(&rustdb_workbench::i18n::tr("s0161"));
    result
}
