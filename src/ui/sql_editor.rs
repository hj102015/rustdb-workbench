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
    let last_sql = editor.last_sql.clone();
    let mut completion_open = editor.completion_open;
    let mut completion_selected = editor.completion_selected;
    let mut completion_count = editor.completion_count;
    let mut suppress_start = editor.completion_suppress_start;
    let mut is_explain = editor.is_explain;
    let mut plan_graph = editor.plan_graph;
    let mut plan_filter = editor.plan_filter.clone();
    let mut plan_zoom = editor.plan_zoom;
    let mut snippets_open = editor.snippets_open;
    let mut snippet_filter = editor.snippet_filter.clone();
    let mut lint_open = editor.lint_open;
    let mut issues = editor.issues.clone();
    let mut pinned_results = editor.pinned_results.clone();
    let mut compare_open = editor.compare_open;
    let mut open_requested = false;
    let mut pending_snippet: Option<usize> = None;
    let snippets = wb.snippets.clone();
    let completion_shortcut = crate::shortcuts::shortcut(
        &wb.config.settings,
        crate::shortcuts::Action::SqlCompletion,
    );
    let connections: Vec<(String, String)> = wb
        .config
        .connections
        .iter()
        .map(|c| (c.id.clone(), c.name.clone()))
        .collect();
    let mut refresh_db: Option<String> = None;
    ui.column().w_fill().h_fill().gap(8).px(10).py(8).children(|ui| {
        // ── 工具栏：第一行是连接 / 数据库与执行，第二行是辅助工具 ──────────────
        ui.column().w_fill().bg_surface().bordered().rounded_md().children(|ui| {
            ui.row().w_fill().gap(8).px(10).py(7).items_center().children(|ui| {
                ui.text("连接").text_sm().muted();
                if !connections.is_empty() {
                    let mut choice = conn_id.clone().unwrap_or_default();
                    ui.select(&mut choice, &connections).w(180);
                    if !choice.is_empty() && Some(&choice) != conn_id.as_ref() {
                        conn_id = Some(choice.clone());
                        wb.connect_if_needed(&choice);
                    }
                } else {
                    ui.text("未配置连接").text_sm().muted();
                }
                let connected = conn_id.as_deref()
                    .is_some_and(|cid| wb.connected.contains(cid));
                ui.row().bg_muted().rounded_full().px(8).py(2).children(|ui| {
                    ui.text(if connected { "● 已连接" } else { "○ 未连接" })
                        .text_sm();
                });
                if !connected {
                    if let Some(cid) = conn_id.clone() {
                        if ui.button("连接").small().primary().clicked() {
                            wb.connect_if_needed(&cid);
                        }
                    }
                }
                ui.vertical_separator();
                ui.text("数据库").text_sm().muted();
                let databases: Vec<(String, String)> = conn_id.as_deref()
                    .map(|cid| wb.database_options(cid))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(label, _, _)| (label.clone(), label))
                    .collect();
                if databases.is_empty() {
                    let mut placeholder = String::new();
                    ui.select(&mut placeholder, &[(String::new(), "（连接后可选）".to_string())])
                        .w(170);
                } else {
                    let cid = conn_id.clone().unwrap_or_default();
                    let current = wb.conn_database.get(&cid).cloned().unwrap_or_default();
                    let mut choice = current.clone();
                    ui.select(&mut choice, &databases).w(170);
                    if choice != current && !choice.is_empty() {
                        wb.select_database(&cid, &choice);
                    }
                }
                if connected {
                    if ui.button("")
                        .icon(IconName::Refresh)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip("刷新数据库列表")
                        .clicked()
                    {
                        refresh_db = conn_id.clone();
                    }
                }
                ui.spacer();
                let running = status.starts_with("执行中");
                if ui.button("执行").icon(IconName::Play).primary().small()
                    .tooltip(crate::shortcuts::tooltip(&wb.config.settings, crate::shortcuts::Action::RunSql, "执行 SQL"))
                    .clicked()
                {
                    wb.send_sql(tab_id, sql.clone(), false, false);
                }
                if ui.button("执行计划").icon(IconName::Wrench).small()
                    .tooltip(crate::shortcuts::tooltip(&wb.config.settings, crate::shortcuts::Action::ExplainSql, "执行计划"))
                    .clicked()
                {
                    wb.send_sql(tab_id, sql.clone(), false, true);
                }
                if ui.button("停止")
                    .icon(IconName::Stop)
                    .small()
                    .danger()
                    .tooltip(crate::shortcuts::tooltip(&wb.config.settings, crate::shortcuts::Action::StopQuery, "停止执行"))
                    .disabled(!running)
                    .clicked()
                {
                    if let Some(id) = conn_id.clone() {
                        wb.cancel_query(&id);
                    }
                }
            });
            ui.separator();
            ui.row().w_fill().gap(6).px(10).py(5).items_center().children(|ui| {
                if ui.button("补全").small().ghost()
                    .tooltip(crate::shortcuts::tooltip(&wb.config.settings, crate::shortcuts::Action::SqlCompletion, "SQL 补全"))
                    .clicked()
                {
                    open_requested = true;
                }
                if ui.button("格式化").small().ghost()
                    .tooltip(crate::shortcuts::tooltip(&wb.config.settings, crate::shortcuts::Action::FormatSql, "格式化 SQL"))
                    .clicked()
                {
                    sql = util::format_sql(&sql);
                }
                let mut snippets_btn = ui.button("片段").small().ghost();
                if snippets_open { snippets_btn = snippets_btn.primary(); }
                if snippets_btn.clicked() {
                    snippets_open = !snippets_open;
                }
                let mut lint_btn = ui.button("静态检查").small().ghost()
                    .tooltip(crate::shortcuts::tooltip(&wb.config.settings, crate::shortcuts::Action::SqlLint, "SQL 静态检查"));
                if lint_open { lint_btn = lint_btn.primary(); }
                if lint_btn.clicked() {
                    issues = crate::lint::lint_sql(&sql);
                    lint_open = !lint_open;
                    wb.status = format!("SQL 静态检查：{} 个问题", issues.len());
                }
                if ui.button("清空结果").small().ghost().clicked() {
                    if let Some(t) = wb.tabs.iter_mut().find(|t| t.id == tab_id) {
                        if let TabKind::SqlEditor(e) = &mut t.kind {
                            e.result = None;
                            e.status = "就绪".into();
                        }
                    }
                }
                if let Some(res) = result.as_ref() {
                    if ui.button("固定结果").icon(IconName::Save).small().ghost().clicked() {
                        let label = format!("运行 #{}", pinned_results.len() + 1);
                        pinned_results.push(crate::model::PinnedResult {
                            label,
                            sql: last_sql.clone(),
                            result: res.clone(),
                        });
                        if pinned_results.len() > 10 {
                            pinned_results.remove(0);
                        }
                        wb.toast = Some((format!("已固定结果（共 {} 条快照）", pinned_results.len()), false));
                    }
                    if pinned_results.len() >= 2 && ui.button("结果对比").small().ghost().clicked() {
                        compare_open = true;
                    }
                }
                ui.spacer();
                if let Some(block) = result.as_ref().and_then(|r| r.first_grid()) {
                    if ui.button("导出 CSV").icon(IconName::Download).small().ghost().clicked() {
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
        });
        if let Some(cid) = refresh_db.take() {
            wb.refresh_databases(&cid);
        }

        if snippets_open {
            let key = snippet_filter.trim().to_ascii_lowercase();
            let shown: Vec<(usize, &crate::snippets::Snippet)> = snippets.iter()
                .enumerate()
                .filter(|(_, s)| key.is_empty()
                    || s.title.to_ascii_lowercase().contains(&key)
                    || s.prefix.to_ascii_lowercase().contains(&key))
                .collect();
            ui.row().w_fill().gap(6).px(8).py(3).items_center().children(|ui| {
                ui.text("片段").text_sm().muted();
                ui.text_input(&mut snippet_filter).placeholder("筛选片段…").w(140);
                if ui.button("新建片段").small().clicked() {
                    wb.snippet_dialog = Some(crate::model::SnippetDialog::default());
                }
                ui.spacer();
                ui.text(format!("{} 个片段", shown.len())).text_sm().muted();
            });
            ui.row().w_fill().gap(4).px(8).py(3).items_center().children(|ui| {
                for (idx, s) in shown.iter().take(10) {
                    if ui.button(format!("{} ({})", s.title, s.prefix)).small().clicked() {
                        pending_snippet = Some(*idx);
                    }
                    if ui.button("编辑").small().clicked() {
                        wb.snippet_dialog = Some(crate::model::SnippetDialog {
                            editing: Some(*idx),
                            title: s.title.clone(),
                            prefix: s.prefix.clone(),
                            body: s.body.clone(),
                        });
                    }
                }
            });
        }

        ui.resizable(&mut split)
            .vertical()
            .min(120.0)
            .first(|ui| {
                ui.column().w_fill().h_fill().gap(0).bg_surface().bordered().rounded_md().children(|ui| {
                    ui.row().w_fill().gap(8).px(10).py(5).items_center().children(|ui| {
                        ui.text("SQL 编辑器").text_sm().muted();
                        ui.text(format!("{} 行 · {} 字符", sql.lines().count(), sql.chars().count()))
                            .text_sm().muted();
                        ui.spacer();
                        ui.text(&status).text_sm().muted();
                    });
                    ui.separator();
                    ui.column().w_fill().h_fill().gap(4).px(8).py(6).children(|ui| {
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
                    if let Some(idx) = pending_snippet {
                        if let Some(s) = snippets.get(idx) {
                            let (body, caret_at) = crate::snippets::expand(&s.body);
                            ui.replace_text(&input, ctx.start..caret, &body);
                            if let Some(pos) = caret_at {
                                ui.select_text(&input, ctx.start + pos..ctx.start + pos);
                            }
                            ui.focus(&input);
                            completion_open = false;
                        }
                    }
                    // Only build candidates when they could be shown; this keeps typing cheap.
                    let wants_items =
                        completion_open || ctx.prefix.len() >= 2 || ctx.qualifier.is_some();
                    let items = if wants_items {
                        sql_assist::suggestions(wb, conn_id.as_deref(), &sql, caret)
                    } else {
                        Vec::new()
                    };

                    let ctrl_space = sql_assist::toggle_pressed(ui, completion_shortcut) && focused;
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
                                    button = button.outline();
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

                    ui.row().w_fill().gap(8).px(8).py(2).items_center().children(|ui| {
                        if ui.button("运行选中").small().ghost().clicked() {
                            let selection = ui.text_selection(&input);
                            let chosen = selection
                                .map(|s| util::statement_at(&sql, s.range()))
                                .unwrap_or_else(|| sql.clone());
                            wb.send_sql(tab_id, chosen, false, false);
                        }
                        ui.spacer();
                        ui.text(format!(
                            "{} 补全 · Tab/Enter 接受 · Esc 关闭",
                            crate::shortcuts::display(&wb.config.settings, crate::shortcuts::Action::SqlCompletion)
                        ))
                            .text_sm()
                            .muted();
                    });
                    });
                });
            })
            .second(|ui| {
                ui.column().w_fill().h_fill().gap(0).bg_surface().bordered().rounded_md().children(|ui| {
                    ui.row().w_fill().gap(8).px(10).py(5).items_center().children(|ui| {
                        ui.text("查询结果").text_sm().muted();
                        if let Some(res) = &result {
                            ui.text(format!("{} ms · {} 条语句", res.elapsed_ms, res.statements.len()))
                                .text_sm().muted();
                        }
                        ui.spacer();
                        ui.text(&status).text_sm().muted();
                    });
                    ui.separator();
                    ui.column().w_fill().h_fill().gap(4).px(8).py(6).children(|ui| {
                    if lint_open {
                        ui.row().w_fill().gap(8).px(8).py(3).items_center().children(|ui| {
                            ui.text(format!("静态检查 · {} 个问题", issues.len())).text_sm().muted();
                            ui.spacer();
                            if ui.button("关闭检查").small().clicked() { lint_open = false; }
                        });
                        if issues.is_empty() {
                            ui.text("未发现语法风险").text_sm().muted();
                        } else {
                            for issue in issues.iter().take(8) {
                                ui.row().w_fill().gap(6).px(8).py(2).items_center().children(|ui| {
                                    ui.text(match issue.severity {
                                        crate::lint::Severity::Error => "错误",
                                        crate::lint::Severity::Warning => "警告",
                                    }).text_sm();
                                    ui.text(&issue.message).text_sm();
                                    ui.spacer();
                                    ui.text(format!("位置 {}", issue.offset)).text_sm().muted();
                                });
                            }
                        }
                    }
                    if let Some(res) = &result {
                        if is_explain {
                            ui.row().w_fill().gap(8).px(8).py(3).items_center().children(|ui| {
                                let mut graph_btn = ui.button("图形计划").small();
                                if plan_graph { graph_btn = graph_btn.primary(); }
                                if graph_btn.clicked() { plan_graph = true; }
                                let mut text_btn = ui.button("文本计划").small();
                                if !plan_graph { text_btn = text_btn.primary(); }
                                if text_btn.clicked() { plan_graph = false; }
                                if plan_graph {
                                    ui.text_input(&mut plan_filter).placeholder("筛选节点…").w(160);
                                    if ui.button("缩小").small().clicked() {
                                        plan_zoom = (plan_zoom - 0.15).max(0.4);
                                    }
                                    ui.text(format!("{}%", (plan_zoom * 100.0) as i32))
                                        .text_sm().muted();
                                    if ui.button("放大").small().clicked() {
                                        plan_zoom = (plan_zoom + 0.15).min(2.0);
                                    }
                                }
                                ui.spacer();
                                ui.text(format!("{} · {} ms", status, res.elapsed_ms))
                                    .text_sm().muted();
                            });
                            if plan_graph {
                                super::plan_view::render_plan(ui, res, &plan_filter, &mut plan_zoom);
                            } else {
                                render_raw_result(ui, res, &mut result_tab, &mut sort,
                                    &mut selected_row, &mut column_widths);
                            }
                            return;
                        }
                        render_raw_result(ui, res, &mut result_tab, &mut sort,
                            &mut selected_row, &mut column_widths);
                        ui.text(format!("{} · {} ms", status, res.elapsed_ms))
                            .text_sm()
                            .muted();
                    } else {
                        is_explain = false;
                        ui.empty("暂无查询结果")
                            .description("在上方编写 SQL，点击「执行」或选中语句后「运行选中」");
                    }
                    });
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
            e.is_explain = is_explain;
            e.plan_graph = plan_graph;
            e.plan_filter = plan_filter;
            e.plan_zoom = plan_zoom;
            e.snippets_open = snippets_open;
            e.snippet_filter = snippet_filter;
            e.lint_open = lint_open;
            e.issues = issues;
            e.pinned_results = pinned_results.clone();
            e.compare_open = compare_open;
        }
    }

    if compare_open {
        if !ui.is_dialog_open("result-compare") {
            ui.open_dialog("result-compare");
        }
        let mut left_idx = 0usize;
        let mut right_idx = pinned_results.len().saturating_sub(1);
        let mut cancel = false;
        let opts: Vec<(usize, String)> = pinned_results.iter().enumerate()
            .map(|(i, p)| (i, format!("{} · {} 行", p.label,
                p.result.first_grid().map(|b| b.rows.len()).unwrap_or(0))))
            .collect();
        ui.dialog("result-compare").title("选择两次运行结果进行对比").children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.text("左侧（基准）").w(100);
                    ui.select(&mut left_idx, &opts).w_fill();
                });
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.text("右侧（对照）").w(100);
                    ui.select(&mut right_idx, &opts).w_fill();
                });
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button("取消").small().clicked() { cancel = true; }
                    if ui.button("开始对比").primary().small().clicked() {
                        if let (Some(l), Some(r)) = (pinned_results.get(left_idx), pinned_results.get(right_idx)) {
                            let cmp = crate::model::ResultCompareTab {
                                left: l.clone(), right: r.clone(), sub_tab: 0,
                            };
                            wb.open_or_focus_tab(
                                |_k| false,
                                |id| crate::model::Tab::new(id, format!("结果对比 · {} vs {}", l.label, r.label),
                                    crate::model::TabKind::ResultCompare(cmp)),
                            );
                            if let Some(t) = wb.tabs.iter_mut().find(|t| t.id == tab_id) {
                                if let TabKind::SqlEditor(e) = &mut t.kind {
                                    e.compare_open = false;
                                }
                            }
                            ui.close_dialog("result-compare");
                        }
                    }
                });
            });
        });
        if cancel {
            ui.close_dialog("result-compare");
            if let Some(t) = wb.tabs.iter_mut().find(|t| t.id == tab_id) {
                if let TabKind::SqlEditor(e) = &mut t.kind {
                    e.compare_open = false;
                }
            }
        }
    }
}

fn render_raw_result(
    ui: &mut Ui<'_>,
    res: &crate::bridge::protocol::QueryResult,
    result_tab: &mut usize,
    sort: &mut Option<cpui::Sort>,
    selected_row: &mut Option<usize>,
    column_widths: &mut Vec<f32>,
) {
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
        ui.tabs(result_tab, &labels);
    }
    if let Some(block) = res.statements.get(*result_tab) {
        let rows: Vec<super::data_grid::GridRow> = (0..block.rows.len())
            .map(super::data_grid::GridRow::Existing)
            .collect();
        let all_cols: Vec<usize> = (0..block.columns.len()).collect();
        let mut selected_rows = std::collections::BTreeSet::new();
        render_grid(
            block,
            &[],
            &rows,
            &[],
            ui,
            sort,
            selected_row,
            column_widths,
            &all_cols,
            0,
            &mut selected_rows,
            None,
        );
    }
}
