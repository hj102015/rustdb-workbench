use std::collections::BTreeMap;

use cpui::{IconName, Shortcut, Sort, SortDirection, TableColumn, TableResponse, Ui};

use crate::app::Workbench;
use crate::bridge::protocol::{ColumnMeta, ResultSetBlock};
use crate::model::{DbNode, MutationContext, NodeKind, TabKind};

/// Interactive cell-editing state for a data grid.
pub struct GridEditState<'a> {
    pub enabled: bool,
    pub active: Option<(usize, usize)>,
    pub input: &'a mut String,
    pub drafts: &'a BTreeMap<(usize, usize), Option<String>>,
    pub clicked: Option<(usize, usize)>,
    pub activated: Option<(usize, usize)>,
    pub committed: Option<((usize, usize), Option<String>)>,
}

/// Builds the display order of rows for the current sort. `sort.column` is the index in
/// `block.columns` (client-side sort of the loaded page).
fn row_order(block: &ResultSetBlock, sort: Option<Sort>) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..block.rows.len()).collect();
    if let Some(s) = sort {
        let col = s.column.min(block.columns.len().saturating_sub(1));
        let descending = s.direction == SortDirection::Descending;
        indices.sort_by(|&a, &b| {
            let av = block.rows[a].get(col).and_then(|v| v.as_deref());
            let bv = block.rows[b].get(col).and_then(|v| v.as_deref());
            let ord = match (av, bv) {
                (None, None) => std::cmp::Ordering::Equal,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some(_), None) => std::cmp::Ordering::Less,
                (Some(x), Some(y)) => match (x.parse::<f64>(), y.parse::<f64>()) {
                    (Ok(nx), Ok(ny)) => nx.partial_cmp(&ny).unwrap_or(std::cmp::Ordering::Equal),
                    _ => x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase()),
                },
            };
            if descending { ord.reverse() } else { ord }
        });
    }
    indices
}

/// Renders a result grid with row numbers, PK markers, sortable/resizable columns and optional
/// in-place cell editing. `indices` maps display rows to `block.rows`; an empty slice means
/// identity order. `sort.column` is the data column index (0-based, excluding the row-number column).
pub fn render_grid(
    block: &ResultSetBlock,
    pk_columns: &[String],
    indices: &[usize],
    ui: &mut Ui<'_>,
    sort: &mut Option<Sort>,
    selected: &mut Option<usize>,
    widths: &mut Vec<f32>,
    mut edit: Option<&mut GridEditState<'_>>,
) -> Option<TableResponse> {
    if block.columns.is_empty() {
        if block.rows.is_empty() && block.update_count == 0 {
            ui.text("无结果集").muted();
        } else {
            ui.text(format!("{} 行受影响", block.update_count))
                .text_sm()
                .muted();
        }
        return None;
    }

    let mut columns: Vec<TableColumn<'_>> = Vec::with_capacity(block.columns.len() + 1);
    columns.push(TableColumn::new("#").w(52));
    let last = block.columns.len().saturating_sub(1);
    for (i, c) in block.columns.iter().enumerate() {
        let label = if c.label.is_empty() { &c.name } else { &c.label };
        let mut col = TableColumn::new(label).sortable().resizable();
        col = if i == last { col.w_fill() } else { col.w(160) };
        columns.push(col);
    }

    let row_count = if indices.is_empty() { block.rows.len() } else { indices.len() };
    let mut bound_sort = sort.map(|s| Sort {
        column: s.column + 1,
        direction: s.direction,
    });
    let resp = ui
        .table(&columns, row_count)
        .h_fill()
        .row_height(crate::ui::GRID_ROW_HEIGHT)
        .scrollbar_gutter()
        .column_widths(widths)
        .selected(selected)
        .sort(&mut bound_sort)
        .show(|row, i| {
            let actual = indices.get(i).copied().unwrap_or(i);
            let last = columns.len().saturating_sub(1);
            crate::ui::grid_cell(row, false, |ui| {
                ui.text(format!("{}", actual + 1)).text_sm().muted();
            });
            let values = &block.rows[actual];
            for (col, value) in values.iter().enumerate() {
                let is_pk = block
                    .columns
                    .get(col)
                    .is_some_and(|c| pk_columns.contains(&c.name));
                crate::ui::grid_cell(row, col == last, |ui| {
                    let key = (actual, col);
                    let Some(state) = edit.as_mut() else {
                        show_cell(ui, value, is_pk, false);
                        return;
                    };
                    if state.enabled && state.active == Some(key) {
                        let input = ui
                            .text_input(&mut *state.input)
                            .mono()
                            .w_fill()
                            .autofocus()
                            .response();
                        if input.submitted() || input.lost_focus() {
                            state.committed = Some((key, Some(state.input.clone())));
                            state.active = None;
                        }
                        return;
                    }
                    let draft = state.drafts.get(&key);
                    let display = draft.unwrap_or(value);
                    let (_, cell_resp) = ui
                        .row()
                        .w_fill()
                        .h_fill()
                        .items_center()
                        .children_with_response(|ui| show_cell(ui, display, is_pk, draft.is_some()));
                    if state.enabled {
                        if cell_resp.double_clicked() {
                            state.activated = Some(key);
                        } else if cell_resp.clicked() {
                            state.clicked = Some(key);
                        }
                    }
                });
            }
        });
    *sort = bound_sort.map(|s| Sort {
        column: s.column.saturating_sub(1),
        direction: s.direction,
    });
    Some(resp)
}

fn show_cell(ui: &mut Ui<'_>, value: &Option<String>, is_pk: bool, modified: bool) {
    if is_pk {
        let muted = ui.theme().muted_foreground;
        ui.icon(IconName::Key).text_color(muted);
    }
    match value {
        Some(text) if modified => {
            ui.text(text).mono().font_bold();
        }
        Some(text) => {
            ui.text(text).mono();
        }
        None => {
            ui.text("NULL").muted();
        }
    }
}

fn apply_filter(
    wb: &mut Workbench,
    tab_id: usize,
    where_clause: &str,
    order_by: &str,
    limit: &str,
    offset: usize,
) {
    if let Some(t) = wb.tabs.iter_mut().find(|t| t.id == tab_id) {
        if let TabKind::DataGrid(g) = &mut t.kind {
            g.where_clause = where_clause.to_string();
            g.order_by = order_by.to_string();
            g.limit = limit.to_string();
            g.offset = offset;
            g.status = "查询中…".into();
        }
    }
    wb.refresh_data_tab(tab_id);
}

fn store_draft(
    drafts: &mut BTreeMap<(usize, usize), Option<String>>,
    block: &ResultSetBlock,
    key: (usize, usize),
    value: Option<String>,
) {
    let original = block.rows.get(key.0).and_then(|r| r.get(key.1)).cloned().flatten();
    if value == original {
        drafts.remove(&key);
    } else {
        drafts.insert(key, value);
    }
}

pub fn render(wb: &mut Workbench, tab_id: usize, ui: &mut Ui<'_>) {
    let Some(tab) = wb.tabs.iter().find(|t| t.id == tab_id) else { return };
    let TabKind::DataGrid(grid) = &tab.kind else { return };
    let conn_id = grid.conn_id.clone();
    let catalog = grid.catalog.clone();
    let schema = grid.schema.clone();
    let table = grid.table.clone();
    let mut status = grid.status.clone();
    let mut where_clause = grid.where_clause.clone();
    let mut order_by = grid.order_by.clone();
    let mut limit = grid.limit.clone();
    let mut offset = grid.offset;
    let mut selected = grid.selected_row;
    let mut sort = grid.sort;
    let mut edit_column = grid.edit_column;
    let mut edit_value = grid.edit_value.clone();
    let mut split_height = grid.split_height;
    let mut column_widths = grid.column_widths.clone();
    let mut filter_open = grid.filter_open;
    let mut editor_open = grid.editor_open;
    let mut editing = grid.editing;
    let mut edit_cell = grid.edit_cell;
    let mut cell_input = grid.cell_input.clone();
    let mut drafts = grid.drafts.clone();
    let block = grid.result.as_ref().and_then(|r| r.first_grid()).cloned();
    let columns = block.as_ref().map(|b| b.columns.clone()).unwrap_or_default();
    let pk_columns = grid.pk_columns.clone();
    let quote = wb
        .conn_quote
        .get(&conn_id)
        .cloned()
        .unwrap_or_else(|| "\"".into());
    let elapsed_ms = grid.result.as_ref().map(|r| r.elapsed_ms).unwrap_or(0);
    let truncated = grid.result.as_ref().map(|r| r.truncated).unwrap_or(false);
    let row_count = block.as_ref().map(|b| b.rows.len()).unwrap_or(0);
    let page_size = limit.parse::<usize>().unwrap_or(500).max(1);
    let save_pressed = ui.shortcut_pressed(Shortcut::command('s'));
    let mut save_data = false;
    let full_name = match (&catalog, &schema) {
        (Some(c), Some(s)) => format!("{c}.{s}.{table}"),
        (None, Some(s)) => format!("{s}.{table}"),
        (Some(c), None) => format!("{c}.{table}"),
        (None, None) => table.clone(),
    };

    ui.column().w_fill().h_fill().gap(6).children(|ui| {
        // Toolbar
        ui.row().w_fill().gap(6).px(8).py(4).items_center().children(|ui| {
            ui.text(&full_name).font_bold();
            ui.text(format!(
                "{} 行 · {} ms{}",
                row_count,
                elapsed_ms,
                if truncated { " · 已截断" } else { "" }
            ))
            .text_sm()
            .muted();
            ui.spacer();
            if ui.button("刷新").icon(IconName::Refresh).small().tooltip("重新加载当前页").clicked() {
                wb.refresh_data_tab(tab_id);
            }
            if ui.button("结构").icon(IconName::Layers).small().tooltip("打开表设计器").clicked() {
                let node = DbNode {
                    id: format!("conn:{conn_id}/data:{table}"),
                    label: table.clone(),
                    kind: NodeKind::Table,
                    conn_id: conn_id.clone(),
                    catalog: catalog.clone(),
                    schema: schema.clone(),
                    name: table.clone(),
                    object_type: "TABLE".into(),
                    children_loaded: true,
                    children: Vec::new(),
                };
                wb.open_structure_tab(&node);
            }
            if ui.button("筛选").icon(IconName::Filter).small().clicked() {
                filter_open = !filter_open;
            }
            if ui.button(if editing { "退出编辑" } else { "编辑表格" })
                .icon(IconName::Edit).small().clicked()
            {
                editing = !editing;
                if !editing {
                    edit_cell = None;
                }
            }
            if editing {
                if !drafts.is_empty() {
                    ui.text(format!("已修改 {} 格", drafts.len())).text_sm().muted();
                    if ui.button("撤销更改").small().clicked() {
                        drafts.clear();
                        edit_cell = None;
                    }
                    if ui.button("保存 (Ctrl+S)").icon(IconName::Save).primary().small().clicked() {
                        save_data = true;
                    }
                }
            } else if ui.button("编辑行").icon(IconName::FileCode).small().clicked() {
                editor_open = !editor_open;
            }
            if block.is_some()
                && ui.button("导出 CSV").icon(IconName::Download).small().clicked()
            {
                let path = dirs::download_dir()
                    .unwrap_or_else(|| std::env::temp_dir())
                    .join(format!("{}.csv", safe_filename(&table)));
                if let Some(b) = &block {
                    match crate::util::export_csv(b, &path) {
                        Ok(()) => wb.toast = Some((format!("已导出 {}", path.display()), false)),
                        Err(e) => wb.toast = Some((format!("导出失败: {e}"), true)),
                    }
                }
            }
        });

        if editing {
            ui.row().w_fill().gap(6).px(8).py(2).items_center().children(|ui| {
                ui.text("双击单元格编辑，Enter 提交，Ctrl+S 保存到数据库")
                    .text_sm()
                    .muted();
            });
        }

        // Filter / sort / limit bar
        if filter_open {
            let mut apply = false;
            ui.row().w_fill().gap(6).px(8).py(3).items_center().children(|ui| {
                ui.text("WHERE").text_sm().muted().w(52);
                let resp = ui
                    .text_input(&mut where_clause)
                    .placeholder("例如 id > 100")
                    .mono()
                    .w_fill()
                    .response();
                if resp.submitted() {
                    apply = true;
                }
                ui.text("ORDER BY").text_sm().muted().w(68);
                ui.text_input(&mut order_by).placeholder("例如 id DESC").mono().w(160);
                ui.text("LIMIT").text_sm().muted().w(40);
                ui.text_input(&mut limit).mono().w(72);
                if ui.button("应用").icon(IconName::Search).primary().small().clicked() {
                    apply = true;
                }
                if ui.button("重置").small().clicked() {
                    where_clause.clear();
                    order_by.clear();
                    limit = wb.config.settings.page_size.to_string();
                    apply_filter(wb, tab_id, &where_clause, &order_by, &limit, 0);
                }
            });
            if apply {
                apply_filter(wb, tab_id, &where_clause, &order_by, &limit, 0);
            }
        }

        if let Some(block) = &block {
            let order = row_order(block, sort);
            let mut activated = None;
            let (clicked, cell_activated, committed) = {
                let mut state = GridEditState {
                    enabled: editing,
                    active: edit_cell,
                    input: &mut cell_input,
                    drafts: &drafts,
                    clicked: None,
                    activated: None,
                    committed: None,
                };
                let grid_pane = |ui: &mut Ui<'_>| {
                    if let Some(resp) = render_grid(
                        block,
                        &pk_columns,
                        &order,
                        ui,
                        &mut sort,
                        &mut selected,
                        &mut column_widths,
                        Some(&mut state),
                    ) {
                        if resp.changed() {
                            activated = selected;
                        }
                        if let Some(idx) = resp.activated() {
                            activated = Some(idx);
                        }
                    }
                };
                if editor_open && !editing {
                    ui.resizable(&mut split_height)
                        .vertical()
                        .size_second()
                        .min(120.0)
                        .first(grid_pane)
                        .second(|ui| {
                            ui.column().w_fill().h_fill().gap(6).px(8).py(4).children(|ui| {
                                ui.row().w_fill().gap(6).items_center().children(|ui| {
                                    ui.text("行编辑 · 生成可审查的 UPDATE SQL（不直接写库）")
                                        .text_sm()
                                        .muted();
                                    ui.spacer();
                                    if ui.button("收起").small().clicked() {
                                        editor_open = false;
                                    }
                                });
                                let col_options: Vec<(usize, String)> = columns
                                    .iter()
                                    .enumerate()
                                    .map(|(i, c)| {
                                        (i, if c.label.is_empty() { c.name.clone() } else { c.label.clone() })
                                    })
                                    .collect();
                                if let Some(row_idx) = selected {
                                    let actual = order.get(row_idx).copied().unwrap_or(row_idx);
                                    if let Some(row) = block.rows.get(actual) {
                                        let col_idx = edit_column.min(row.len().saturating_sub(1));
                                        let old = row.get(col_idx).cloned().unwrap_or(None);
                                        let old_text = old.as_deref().unwrap_or("NULL");
                                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                                            ui.text(format!("第 {} 行 · 列", actual + 1))
                                                .text_sm()
                                                .muted()
                                                .w(100);
                                            if !col_options.is_empty() {
                                                ui.select(&mut edit_column, &col_options).w(200);
                                            }
                                            ui.text("原值").text_sm().muted().w(40);
                                            ui.text(old_text).mono().w_fill();
                                            if ui.button("复制原值").icon(IconName::Copy).small().clicked() {
                                                ui.copy_text(old_text);
                                            }
                                        });
                                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                                            ui.text("新值").text_sm().muted().w(100);
                                            ui.text_input(&mut edit_value)
                                                .placeholder("输入新值…")
                                                .mono()
                                                .w_fill();
                                            if ui.button("生成 UPDATE SQL")
                                                .icon(IconName::Edit)
                                                .primary()
                                                .small()
                                                .clicked()
                                            {
                                                let mut edits = BTreeMap::new();
                                                edits.insert(col_idx, Some(edit_value.clone()));
                                                let sql = build_update_sql(
                                                    &quote, &catalog, &schema, &table,
                                                    &columns, row, &pk_columns, &edits,
                                                );
                                                wb.open_sql_tab(Some(conn_id.clone()), sql);
                                            }
                                        });
                                    }
                                } else {
                                    ui.text("在上方选中或双击一行以编辑").text_sm().muted();
                                }
                            });
                        });
                } else {
                    ui.column().w_fill().h_fill().children(grid_pane);
                }
                (state.clicked.take(), state.activated.take(), state.committed.take())
            };

            if let Some((key, value)) = committed {
                store_draft(&mut drafts, block, key, value);
                edit_cell = None;
            }
            let prev_active = edit_cell;
            if let Some(key) = clicked {
                if prev_active.is_some_and(|old| old != key) {
                    store_draft(&mut drafts, block, prev_active.unwrap(), Some(cell_input.clone()));
                }
                edit_column = key.1;
                if let Some(row) = block.rows.get(key.0) {
                    let original = drafts.get(&key).cloned().unwrap_or_else(|| row.get(key.1).cloned().flatten());
                    edit_value = original.clone().unwrap_or_default();
                    if !editing {
                        editor_open = true;
                    }
                }
                selected = order.iter().position(|&r| r == key.0);
            }
            if let Some(key) = cell_activated {
                if prev_active.is_some_and(|old| old != key) {
                    store_draft(&mut drafts, block, prev_active.unwrap(), Some(cell_input.clone()));
                }
                edit_cell = Some(key);
                cell_input = drafts
                    .get(&key)
                    .cloned()
                    .flatten()
                    .or_else(|| block.rows.get(key.0).and_then(|r| r.get(key.1)).cloned().flatten())
                    .unwrap_or_default();
                selected = order.iter().position(|&r| r == key.0);
            }
            if let Some(idx) = activated {
                selected = Some(idx);
                if !editing {
                    editor_open = true;
                    let actual = order.get(idx).copied().unwrap_or(idx);
                    if let Some(row) = block.rows.get(actual) {
                        let col_idx = edit_column.min(row.len().saturating_sub(1));
                        edit_value = row.get(col_idx).cloned().flatten().unwrap_or_default();
                    }
                }
            }

            // Pagination and status
            ui.row().w_fill().gap(8).px(8).py(3).items_center().children(|ui| {
                ui.text(format!("偏移 {} · 每页 {}", offset, page_size))
                    .text_sm()
                    .muted();
                ui.text(&status).text_sm().muted();
                ui.spacer();
                if ui.button("首页").small().disabled(offset == 0).clicked() {
                    apply_filter(wb, tab_id, &where_clause, &order_by, &limit, 0);
                }
                if ui.button("上一页").icon(IconName::ChevronLeft).small()
                    .disabled(offset == 0).clicked()
                {
                    offset = offset.saturating_sub(page_size);
                    apply_filter(wb, tab_id, &where_clause, &order_by, &limit, offset);
                }
                if ui.button("下一页").icon(IconName::ChevronRight).small()
                    .disabled(row_count < page_size).clicked()
                {
                    offset += page_size;
                    apply_filter(wb, tab_id, &where_clause, &order_by, &limit, offset);
                }
            });
        } else {
            ui.empty("暂无数据")
                .description("点击「应用」或刷新以加载表数据");
        }
    });

    if (save_pressed || save_data) && editing && !drafts.is_empty() {
        if let Some(block) = &block {
            let sql = build_update_statements(
                &quote, &catalog, &schema, &table, &columns, &block.rows, &pk_columns, &drafts,
            )
            .join("\n");
            let parent_id = wb
                .find_node_for_table(&conn_id, &catalog, &schema, &table)
                .and_then(|n| wb.parent_node_id(&n.id))
                .unwrap_or_default();
            let mutation = MutationContext {
                conn_id: conn_id.clone(),
                catalog: catalog.clone(),
                schema: schema.clone(),
                parent_id,
                structure_tab_id: None,
                data_tab_id: Some(tab_id),
                close_table: None,
                success_message: format!("已保存 {full_name} 的数据修改"),
            };
            wb.request_mutation(tab_id, conn_id.clone(), sql, mutation);
            status = "已提交数据修改，等待确认".into();
        }
    }

    if let Some(t) = wb.tabs.iter_mut().find(|t| t.id == tab_id) {
        if let TabKind::DataGrid(g) = &mut t.kind {
            g.where_clause = where_clause;
            g.order_by = order_by;
            g.limit = limit;
            g.offset = offset;
            g.selected_row = selected;
            g.sort = sort;
            g.edit_column = edit_column;
            g.edit_value = edit_value;
            g.split_height = split_height;
            g.column_widths = column_widths;
            g.filter_open = filter_open;
            g.editor_open = editor_open;
            g.editing = editing;
            g.edit_cell = edit_cell;
            g.cell_input = cell_input;
            g.drafts = drafts;
            g.status = status;
        }
    }
}

fn safe_filename(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect()
}

fn quote_ident(name: &str, q: &str) -> String {
    format!("{q}{}{q}", name.replace(q, &format!("{q}{q}")))
}

fn sql_literal(value: &Option<String>, mysql: bool) -> String {
    match value {
        None => "NULL".into(),
        Some(v) => {
            // MySQL/MariaDB treat backslash as an escape character inside string literals
            // unless NO_BACKSLASH_ESCAPES is enabled.
            let escaped = if mysql { v.replace('\\', "\\\\") } else { v.clone() };
            format!("'{}'", escaped.replace('\'', "''"))
        }
    }
}

fn build_update_sql(
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    columns: &[ColumnMeta],
    row: &[Option<String>],
    pk_columns: &[String],
    edits: &BTreeMap<usize, Option<String>>,
) -> String {
    let mut full_table = String::new();
    if let Some(c) = catalog {
        full_table.push_str(&quote_ident(c, quote));
        full_table.push('.');
    }
    if let Some(s) = schema {
        full_table.push_str(&quote_ident(s, quote));
        full_table.push('.');
    }
    full_table.push_str(&quote_ident(table, quote));

    let mysql = quote == "`";
    let set_clause = edits
        .iter()
        .filter_map(|(&col, value)| {
            let c = columns.get(col)?;
            let name = if c.name.is_empty() { &c.label } else { &c.name };
            Some(format!("{} = {}", quote_ident(name, quote), sql_literal(value, mysql)))
        })
        .collect::<Vec<_>>()
        .join(", ");

    let where_cols: Vec<usize> = if pk_columns.is_empty() {
        (0..columns.len()).collect()
    } else {
        columns
            .iter()
            .enumerate()
            .filter(|(_, c)| pk_columns.contains(&c.name))
            .map(|(i, _)| i)
            .collect()
    };
    let mut conditions = Vec::new();
    for i in where_cols {
        if let Some(col) = columns.get(i) {
            let name = if col.name.is_empty() { &col.label } else { &col.name };
            let val = row.get(i).cloned().unwrap_or(None);
            match val {
                None => conditions.push(format!("{} IS NULL", quote_ident(name, quote))),
                Some(_) => conditions.push(format!("{} = {}", quote_ident(name, quote), sql_literal(&val, mysql))),
            }
        }
    }
    let where_clause = if conditions.is_empty() {
        "-- 请补充 WHERE 条件".to_string()
    } else {
        conditions.join(" AND ")
    };
    format!("UPDATE {full_table}\nSET {set_clause}\nWHERE {where_clause};")
}

/// Generates one `UPDATE` per modified row, keyed by primary key (or all original columns).
pub fn build_update_statements(
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    columns: &[ColumnMeta],
    rows: &[Vec<Option<String>>],
    pk_columns: &[String],
    drafts: &BTreeMap<(usize, usize), Option<String>>,
) -> Vec<String> {
    let mut by_row: BTreeMap<usize, BTreeMap<usize, Option<String>>> = BTreeMap::new();
    for (&(r, c), value) in drafts {
        by_row.entry(r).or_default().insert(c, value.clone());
    }
    by_row
        .iter()
        .filter_map(|(&r, edits)| {
            let row = rows.get(r)?;
            Some(build_update_sql(
                quote, catalog, schema, table, columns, row, pk_columns, edits,
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_reviewable_update() {
        let cols = vec![
            ColumnMeta { name: "id".into(), ..Default::default() },
            ColumnMeta { name: "name".into(), ..Default::default() },
        ];
        let row = vec![Some("1".into()), Some("Alice".into())];
        let mut edits = BTreeMap::new();
        edits.insert(1, Some("Bob".into()));
        let sql = build_update_sql(
            "\"", &None, &Some("public".into()), "users",
            &cols, &row, &["id".into()], &edits,
        );
        assert!(sql.contains("SET \"name\" = 'Bob'"));
        assert!(sql.contains("WHERE \"id\" = '1'"));
    }

    #[test]
    fn builds_update_statements_per_row() {
        let cols = vec![
            ColumnMeta { name: "id".into(), ..Default::default() },
            ColumnMeta { name: "name".into(), ..Default::default() },
        ];
        let rows = vec![
            vec![Some("1".into()), Some("Alice".into())],
            vec![Some("2".into()), Some("Carol".into())],
        ];
        let mut drafts = BTreeMap::new();
        drafts.insert((0, 1), Some("Bob".into()));
        drafts.insert((1, 1), Some("Dave".into()));
        let sqls = build_update_statements(
            "\"", &None, &None, "users", &cols, &rows, &["id".into()], &drafts,
        );
        assert_eq!(sqls.len(), 2);
        assert!(sqls[0].contains("SET \"name\" = 'Bob'") && sqls[0].contains("\"id\" = '1'"));
        assert!(sqls[1].contains("SET \"name\" = 'Dave'") && sqls[1].contains("\"id\" = '2'"));
    }

    #[test]
    fn sorts_numerically_and_puts_nulls_last() {
        let block = ResultSetBlock {
            columns: vec![ColumnMeta { name: "n".into(), ..Default::default() }],
            rows: vec![
                vec![None],
                vec![Some("10".into())],
                vec![Some("2".into())],
            ],
            ..Default::default()
        };
        assert_eq!(row_order(&block, None), vec![0, 1, 2]);
        let asc = row_order(&block, Some(Sort::ascending(0)));
        assert_eq!(asc, vec![2, 1, 0]);
        let desc = row_order(&block, Some(Sort::descending(0)));
        assert_eq!(desc, vec![0, 1, 2]);
    }
}
