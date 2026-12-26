//! 关于对话框。

use cpui::{Ui};

use crate::app::{Workbench};

pub fn about(wb: &mut Workbench, ui: &mut Ui<'_>) {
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
