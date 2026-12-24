use cpui::{IconName, Ui};

use crate::app::Workbench;
use crate::model::TabKind;
use crate::ui::data_grid::render_grid;
use crate::util;

pub fn render(wb: &mut Workbench, tab_id: usize, ui: &mut Ui<'_>) {
    let Some(tab) = wb.tabs.iter().find(|t| t.id == tab_id) else { return };
    let TabKind::SqlEditor(editor) = &tab.kind else { return };
    let mut sql = editor.sql.clone();
    let mut conn_id = editor.conn_id.clone();
    let mut result_tab = editor.result_tab;
    let mut sort = editor.sort;
    let mut split = editor.split;
    let mut column_widths = editor.column_widths.clone();
    let mut selected_row = editor.selected_row;
    let status = editor.status.clone();
    let result = editor.result.clone();
    let connections: Vec<(String, String)> = wb
        .config
        .connections
        .iter()
        .map(|c| (c.id.clone(), c.name.clone()))
        .collect();

    ui.column().w_fill().h_fill().gap(6).children(|ui| {
        ui.row().w_fill().gap(6).px(8).py(4).children(|ui| {
            if !connections.is_empty() {
                let mut choice = conn_id.clone().unwrap_or_default();
                ui.select(&mut choice, &connections).w(170);
                conn_id = Some(choice);
            }
            if ui.button("执行").icon(IconName::Play).primary().small().clicked() {
                wb.send_sql(tab_id, sql.clone(), false, false);
            }
            if ui.button("执行计划").icon(IconName::Wrench).small().clicked() {
                wb.send_sql(tab_id, sql.clone(), false, true);
            }
            let running = status.starts_with("执行中");
            if ui.button("停止")
                .icon(IconName::Stop)
                .small()
                .disabled(!running)
                .clicked()
            {
                if let Some(id) = conn_id.clone() {
                    wb.cancel_query(&id);
                }
            }
            if ui.button("格式化").small().clicked() {
                sql = util::format_sql(&sql);
            }
            if ui.button("清空结果").small().clicked() {
                if let Some(t) = wb.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let TabKind::SqlEditor(e) = &mut t.kind {
                        e.result = None;
                        e.status = "就绪".into();
                    }
                }
            }
            ui.spacer();
            if let Some(block) = result.as_ref().and_then(|r| r.first_grid()) {
                if ui.button("导出 CSV").icon(IconName::Download).small().clicked() {
                    let path = dirs::download_dir()
                        .unwrap_or_else(|| std::env::temp_dir())
                        .join("rustdb-workbench-result.csv");
                    match crate::util::export_csv(block, &path) {
                        Ok(()) => wb.toast = Some((format!("已导出 {}", path.display()), false)),
                        Err(e) => wb.toast = Some((format!("导出失败: {e}"), true)),
                    }
                }
            }
        });

        ui.resizable(&mut split)
            .vertical()
            .min(120.0)
            .first(|ui| {
                let input = ui.textarea(&mut sql).mono().h_fill().response();
                let selection = ui.text_selection(&input);
                if ui.button("运行选中").small().clicked() {
                    let chosen = selection
                        .map(|s| util::statement_at(&sql, s.range()))
                        .unwrap_or_else(|| sql.clone());
                    wb.send_sql(tab_id, chosen, false, false);
                }
            })
            .second(|ui| {
                ui.column().w_fill().h_fill().gap(4).children(|ui| {
                    if let Some(res) = &result {
                        let labels: Vec<(usize, String)> = res
                            .statements
                            .iter()
                            .enumerate()
                            .map(|(i, b)| {
                                if b.columns.is_empty() {
                                    (i, format!("语句 {} · {} 行受影响", i + 1, b.update_count))
                                } else {
                                    (i, format!("语句 {} · {} 行", i + 1, b.rows.len()))
                                }
                            })
                            .collect();
                        if labels.len() > 1 {
                            ui.tabs(&mut result_tab, &labels);
                        }
                        if let Some(block) = res.statements.get(result_tab) {
                            let rows: Vec<super::data_grid::GridRow> = (0..block.rows.len())
                                .map(super::data_grid::GridRow::Existing)
                                .collect();
                            render_grid(
                                block,
                                &[],
                                &rows,
                                &[],
                                ui,
                                &mut sort,
                                &mut selected_row,
                                &mut column_widths,
                                None,
                            );
                        }
                        ui.text(format!("{} · {} ms", status, res.elapsed_ms))
                            .text_sm()
                            .muted();
                    } else {
                        ui.empty("结果区").description("编写 SQL 后点击「执行」或「运行选中」");
                    }
                });
            });
    });

    if let Some(t) = wb.tabs.iter_mut().find(|t| t.id == tab_id) {
        if let TabKind::SqlEditor(e) = &mut t.kind {
            e.sql = sql;
            e.conn_id = conn_id;
            e.result_tab = result_tab;
            e.sort = sort;
            e.split = split;
            e.column_widths = column_widths;
            e.selected_row = selected_row;
        }
    }
}
