//! 「标签页管理」对话框：列出全部标签页，勾选后一次关闭。

use cpui::{IconName, Ui};

use crate::app::Workbench;
use crate::db_icons;

pub fn tab_manager_dialog(wb: &mut Workbench, ui: &mut Ui<'_>) {
    // Snapshot the list first: rendering needs it while the selection mutates.
    let active_id = wb.active_tab_id();
    let rows: Vec<(usize, String, bool, Option<&'static cpui::Bitmap>)> = wb
        .tabs
        .iter()
        .map(|t| {
            let icon = crate::ui::tab_bar::tab_conn_id(&t.kind)
                .map(|cid| db_icons::bitmap_for_conn_id(cid, &wb.config.connections));
            (t.id, t.title.clone(), Some(t.id) == active_id, icon)
        })
        .collect();
    let mut close_selected: Option<Vec<usize>> = None;
    let mut dismiss = false;
    {
        let Some(mgr) = wb.tab_manager.as_mut() else {
            return;
        };
        // Tabs may have been closed while the dialog stayed open.
        mgr.selected
            .retain(|id| rows.iter().any(|(row_id, _, _, _)| row_id == id));
        let mut select_all = false;
        let mut select_none = false;
        ui.dialog("tab-manager")
            .title(crate::i18n::tr("s0810"))
            .children(|ui| {
                ui.column().w_fill().gap(10).children(|ui| {
                    ui.text(crate::i18n::tr_args(
                        "s0935",
                        &[("arg0", &rows.len()), ("arg1", &mgr.selected.len())],
                    ))
                    .text_sm()
                    .muted();
                    ui.row().gap(8).children(|ui| {
                        if ui
                            .button(crate::i18n::tr("s0311"))
                            .icon(IconName::Check)
                            .small()
                            .disabled(rows.is_empty())
                            .clicked()
                        {
                            select_all = true;
                        }
                        if ui
                            .button(crate::i18n::tr("s0312"))
                            .small()
                            .disabled(mgr.selected.is_empty())
                            .clicked()
                        {
                            select_none = true;
                        }
                    });
                    if rows.is_empty() {
                        ui.text(crate::i18n::tr("s0621")).text_sm().muted();
                    } else {
                        ui.scroll().h(260).w_fill().children(|ui| {
                            ui.column().w_fill().gap(2).children(|ui| {
                                for (id, title, is_active, icon) in &rows {
                                    let mut checked = mgr.selected.contains(id);
                                    let label = if *is_active {
                                        crate::i18n::tr_args("s0967", &[("title", &(title))])
                                    } else {
                                        title.clone()
                                    };
                                    let changed = if let Some(bitmap) = icon {
                                        let mut changed = false;
                                        ui.row().gap(6).items_center().children(|ui| {
                                            ui.image(bitmap).size(16, 16);
                                            changed = ui.checkbox(&mut checked, label).changed();
                                        });
                                        changed
                                    } else {
                                        ui.checkbox(&mut checked, label).changed()
                                    };
                                    if changed {
                                        if checked {
                                            mgr.selected.insert(*id);
                                        } else {
                                            mgr.selected.remove(id);
                                        }
                                    }
                                }
                            });
                        });
                    }
                    ui.separator();
                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.spacer();
                        if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                            dismiss = true;
                        }
                        if ui
                            .button(crate::i18n::tr("s0811"))
                            .icon(IconName::Trash)
                            .danger()
                            .small()
                            .disabled(mgr.selected.is_empty())
                            .clicked()
                        {
                            close_selected = Some(mgr.selected.iter().copied().collect());
                        }
                    });
                });
            });
        if select_all {
            mgr.selected = rows.iter().map(|(id, _, _, _)| *id).collect();
        }
        if select_none {
            mgr.selected.clear();
        }
    }
    if let Some(ids) = close_selected {
        wb.close_tabs(&ids);
        wb.tab_manager = None;
        ui.close_dialog("tab-manager");
    } else if dismiss {
        wb.tab_manager = None;
        ui.close_dialog("tab-manager");
    }
}
