//! 关于对话框。

use cpui::Ui;

use crate::app::Workbench;

pub fn about(wb: &mut Workbench, ui: &mut Ui<'_>) {
    const REPO_URL: &str = env!("CARGO_PKG_REPOSITORY");
    ui.column().w_fill().gap(10).p(20).children(|ui| {
        ui.heading("RustDB Workbench");
        ui.text(crate::i18n::tr("s0224")).muted();
        ui.text(crate::i18n::tr("s0225"));
        ui.separator();
        ui.text(crate::i18n::tr_args(
            "s0862",
            &[("arg0", &env!("CARGO_PKG_VERSION"))],
        ));
        ui.text(crate::i18n::tr_args(
            "s0863",
            &[("arg0", &wb.info.bridge_version)],
        ));
        ui.text(format!(
            "Java: {} ({})",
            wb.info.java_version, wb.info.java_vendor
        ));
        ui.text(crate::i18n::tr_args(
            "s0864",
            &[("arg0", &wb.info.os_name), ("arg1", &wb.info.os_arch)],
        ));
        ui.text(crate::i18n::tr_args(
            "s0865",
            &[("arg0", &wb.drivers.len())],
        ));
        ui.text(crate::i18n::tr_args(
            "s0866",
            &[("arg0", &crate::config::config_path().display())],
        ))
        .muted();
        ui.separator();
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text("GitHub:");
            if ui
                .button(REPO_URL)
                .link()
                .tooltip(crate::i18n::tr("s0226"))
                .clicked()
                && let Err(err) = crate::util::open_url(REPO_URL)
            {
                wb.toast = Some((err, true));
            }
            if ui.button(crate::i18n::tr("s0227")).small().clicked() {
                ui.copy_text(REPO_URL);
                wb.toast = Some((crate::i18n::tr("s0228"), false));
            }
        });
    });
}
