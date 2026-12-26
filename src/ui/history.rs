//! 查询历史面板。

use cpui::{Ui};

use crate::app::{Workbench};

pub fn history(wb: &mut Workbench, ui: &mut Ui<'_>) {
    let items = wb.history.clone();
    ui.column().w_fill().h_fill().gap(8).p(12).children(|ui| {
        ui.row().w_fill().gap(8).children(|ui| {
            ui.heading("查询历史");
            ui.spacer();
            if ui.button("清空历史").small().clicked() {
                wb.history.clear();
                wb.save_history();
            }
        });
        if items.is_empty() {
            ui.empty("暂无查询记录").description("执行过的 SQL 会显示在这里");
        } else {
            ui.scroll().w_fill().h_fill().children(|ui| {
                for (i, sql) in items.iter().enumerate() {
                    ui.key(i, |ui| {
                        ui.card().w_fill().children(|ui| {
                            ui.column().w_fill().gap(6).p(10).children(|ui| {
                                ui.text(format!("#{}", i + 1)).text_sm().muted();
                                ui.text(sql).mono().selectable();
                                ui.row().gap(8).children(|ui| {
                                    if ui.button("复制到编辑器").small().clicked() {
                                        wb.open_sql_tab(wb.active_conn_id(), sql.clone());
                                    }
                                    if ui.button("复制 SQL").small().clicked() {
                                        ui.copy_text(sql);
                                    }
                                });
                            });
                        });
                    });
                }
            });
        }
    });
}
