//! Procedure / function / trigger source viewer tab.

use cpui::{IconName, Ui};

use crate::app::Workbench;
use crate::model::TabKind;

pub fn render(wb: &mut Workbench, tab_id: usize, ui: &mut Ui<'_>) {
    let Some(tab) = wb.tabs.iter().find(|t| t.id == tab_id) else {
        return;
    };
    let TabKind::Source(s) = &tab.kind else {
        return;
    };
    let sql = s.sql.clone();
    let status = s.status.clone();
    let note = s.note.clone();
    let object_type = s.object_type.clone();
    let name = s.name.clone();
    let conn_id = s.conn_id.clone();
    let loading = s.loading;
    let mut edit_sql = None;
    let mut refresh = false;
    let mut save = false;

    ui.column().w_fill().h_fill().gap(6).children(|ui| {
        ui.row()
            .w_fill()
            .gap(8)
            .px(8)
            .py(4)
            .items_center()
            .children(|ui| {
                ui.text(format!("{object_type} · {name}")).font_bold();
                ui.spacer();
                if ui
                    .button(crate::i18n::tr("s0323"))
                    .icon(IconName::Refresh)
                    .small()
                    .clicked()
                {
                    refresh = true;
                }
                if ui
                    .button(crate::i18n::tr("s0649"))
                    .icon(IconName::Code)
                    .small()
                    .clicked()
                {
                    edit_sql = Some(sql.clone());
                }
                if ui
                    .button(crate::i18n::tr("s0663"))
                    .icon(IconName::Download)
                    .small()
                    .clicked()
                {
                    save = true;
                }
            });
        ui.row().w_fill().gap(8).px(8).children(|ui| {
            ui.text(if loading {
                crate::i18n::tr("s0055")
            } else {
                status.clone()
            })
            .text_sm()
            .muted();
            if !note.is_empty() {
                ui.text(&note).text_sm().muted();
            }
        });
        ui.column().w_fill().h_fill().px(8).children(|ui| {
            let mut source = sql.clone();
            ui.textarea(&mut source)
                .mono()
                .read_only()
                .w_fill()
                .h_fill();
        });
    });

    if refresh {
        wb.send_source(tab_id);
    }
    if save {
        wb.source_save_pending = true;
    }
    if let Some(sql) = edit_sql {
        wb.open_sql_tab(Some(conn_id), sql);
    }
}
