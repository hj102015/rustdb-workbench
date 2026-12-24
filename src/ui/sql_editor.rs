use cpui::{IconName, Ui};

use crate::app::Workbench;
use crate::model::TabKind;
use crate::ui::data_grid::render_grid;
use crate::ui::sql_assist;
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
    let mut completion_open = editor.completion_open;
    let mut completion_selected = editor.completion_selected;
    let mut completion_count = editor.completion_count;
    let mut suppress_start = editor.completion_suppress_start;
    let mut open_requested = false;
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
            if ui.button("补全").small().tooltip("Ctrl+Space").clicked() {
                open_requested = true;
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
                ui.column().w_fill().h_fill().gap(4).children(|ui| {
                    // Claim navigation keys before the text area so the panel, not the caret,
                    // reacts to them. Enter/Tab are only claimed when candidates exist.
                    let keys = if completion_open {
                        sql_assist::take_keys(ui, completion_count > 0)
                    } else {
                        Default::default()
                    };

                    let spans = sql_assist::highlight_sql(ui, &sql);
                    let mut element = ui.textarea(&mut sql).mono().w_fill().h_fill();
                    for (range, color) in spans {
                        element = element.highlight(range, color);
                    }
                    let input = element.response();
                    let caret = ui
                        .text_selection(&input)
                        .map(|selection| selection.caret)
                        .unwrap_or(sql.len());
                    let focused = input.focused();
                    let ctx = sql_assist::context(&sql, caret);
                    // Only build candidates when they could be shown; this keeps typing cheap.
                    let wants_items =
                        completion_open || ctx.prefix.len() >= 2 || ctx.qualifier.is_some();
                    let items = if wants_items {
                        sql_assist::suggestions(wb, conn_id.as_deref(), &sql, caret)
                    } else {
                        Vec::new()
                    };

                    let ctrl_space = sql_assist::toggle_pressed(ui) && focused;
                    if ctrl_space || open_requested {
                        completion_open = true;
                        completion_selected = 0;
                        suppress_start = usize::MAX;
                        if open_requested {
                            ui.focus(&input);
                        }
                    }

                    let mut accept = None;
                    if completion_open {
                        if keys.escape {
                            completion_open = false;
                            suppress_start = ctx.start;
                        } else if keys.up && !items.is_empty() {
                            completion_selected =
                                (completion_selected + items.len() - 1) % items.len();
                        } else if keys.down && !items.is_empty() {
                            completion_selected = (completion_selected + 1) % items.len();
                        } else if keys.enter || keys.tab {
                            accept = items
                                .get(completion_selected)
                                .cloned()
                                .or_else(|| items.first().cloned());
                        }
                    }

                    if let Some(item) = &accept {
                        sql_assist::apply_choice(ui, &input, &sql, caret, item);
                        ui.focus(&input);
                        completion_open = false;
                        completion_selected = 0;
                        // Keep the panel from reopening on the word just inserted.
                        suppress_start = ctx.start;
                    } else if completion_open && items.is_empty() && !ctrl_space && !open_requested {
                        completion_open = false;
                    } else if !completion_open && focused {
                        // Typing two characters, or a dot, opens the panel automatically.
                        let auto = (ctx.prefix.len() >= 2 && ctx.start != suppress_start)
                            || (ctx.qualifier.is_some() && ctx.prefix.is_empty());
                        if auto
                            && !items.is_empty()
                            && !sql_assist::in_literal_or_comment(&sql, caret)
                        {
                            completion_open = true;
                            completion_selected = 0;
                        }
                    }

                    if completion_open && !items.is_empty() {
                        let shown = 12;
                        let selected = completion_selected.min(items.len() - 1);
                        let start = selected
                            .saturating_sub(shown - 1)
                            .min(items.len().saturating_sub(shown));
                        let mut clicked = None;
                        ui.row().w_fill().gap(4).px(8).py(3).items_center().children(|ui| {
                            ui.text(format!("补全 · {}", items[selected].detail))
                                .text_sm()
                                .muted();
                            for (offset, item) in items.iter().skip(start).take(shown).enumerate() {
                                let index = start + offset;
                                let mut button = ui.button(&item.text).small();
                                if index == selected {
                                    button = button.primary();
                                }
                                if button.clicked() {
                                    clicked = Some(index);
                                }
                            }
                            ui.spacer();
                            ui.text("↑↓ 选择 · Tab/Enter 接受 · Esc 关闭")
                                .text_sm()
                                .muted();
                        });
                        if let Some(index) = clicked {
                            if let Some(item) = items.get(index) {
                                sql_assist::apply_choice(ui, &input, &sql, caret, item);
                                ui.focus(&input);
                                completion_open = false;
                                completion_selected = 0;
                                suppress_start = ctx.start;
                            }
                        }
                    }

                    // Losing focus (for example after clicking a toolbar button) closes the panel.
                    if completion_open && !focused && !open_requested {
                        completion_open = false;
                    }
                    completion_count = items.len();

                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        if ui.button("运行选中").small().clicked() {
                            let selection = ui.text_selection(&input);
                            let chosen = selection
                                .map(|s| util::statement_at(&sql, s.range()))
                                .unwrap_or_else(|| sql.clone());
                            wb.send_sql(tab_id, chosen, false, false);
                        }
                        ui.text("Ctrl+Space 补全 · Tab/Enter 接受 · Esc 关闭")
                            .text_sm()
                            .muted();
                    });
                });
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
            e.completion_open = completion_open;
            e.completion_selected = completion_selected;
            e.completion_count = completion_count;
            e.completion_suppress_start = suppress_start;
        }
    }
}
