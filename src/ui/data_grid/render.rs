//! 数据页渲染：工具栏、筛选栏、表格与分页。

use super::*;
use super::sql::*;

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
    let mut new_rows = grid.new_rows.clone();
    let mut insert_drafts = grid.insert_drafts.clone();
    let mut deleted_rows = grid.deleted_rows.clone();
    let block = grid.result.as_ref().and_then(|r| r.first_grid()).cloned();
    let columns = block.as_ref().map(|b| b.columns.clone()).unwrap_or_default();
    let pk_columns = grid.pk_columns.clone();
    let quote = wb
        .conn_quote
        .get(&conn_id)
        .cloned()
        .unwrap_or_else(|| "\"".into());
    let dialect = wb.dialect_of(&conn_id);
    let elapsed_ms = grid.result.as_ref().map(|r| r.elapsed_ms).unwrap_or(0);
    let truncated = grid.result.as_ref().map(|r| r.truncated).unwrap_or(false);
    let row_count = block.as_ref().map(|b| b.rows.len()).unwrap_or(0);
    let page_size = limit.parse::<usize>().unwrap_or(500).max(1);
    let save_pressed = ui.shortcut_pressed(crate::shortcuts::save_edits_key());
    let mut save_data = false;
    let full_name = match (&catalog, &schema) {
        (Some(c), Some(s)) => format!("{c}.{s}.{table}"),
        (None, Some(s)) => format!("{s}.{table}"),
        (Some(c), None) => format!("{c}.{table}"),
        (None, None) => table.clone(),
    };
    let order = block
        .as_ref()
        .map(|b| row_order(b, sort))
        .unwrap_or_default();
    let existing_len = block.as_ref().map(|b| b.rows.len()).unwrap_or(0);
    let mut has_changes = !drafts.is_empty() || !insert_drafts.is_empty() || !deleted_rows.is_empty();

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
                if request_reload(wb, tab_id, &mut where_clause, &mut order_by, &mut limit, offset) {
                    selected = None;
                    edit_cell = None;
                }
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
                if ui.button("新增行").icon(IconName::Plus).small()
                    .disabled(columns.is_empty()).clicked()
                {
                    new_rows.push(vec![None; columns.len()]);
                    // Scrolling follows the selection, so select the new row to bring it into view.
                    selected = Some(
                        visible_rows(&order, &deleted_rows, new_rows.len())
                            .len()
                            .saturating_sub(1),
                    );
                    edit_cell = Some((existing_len + new_rows.len() - 1, 0));
                    cell_input.clear();
                }
                let rows_now = visible_rows(&order, &deleted_rows, new_rows.len());
                let target_row = selected.and_then(|pos| rows_now.get(pos).copied());
                if ui.button("删除行").icon(IconName::Trash).small()
                    .disabled(target_row.is_none()).clicked()
                {
                    match target_row.unwrap() {
                        GridRow::Existing(actual) => {
                            deleted_rows.insert(actual);
                            drafts.retain(|(row, _), _| *row != actual);
                        }
                        GridRow::New(n) => {
                            if n < new_rows.len() {
                                new_rows.remove(n);
                            }
                            let mut remapped = BTreeMap::new();
                            for ((row, col), value) in std::mem::take(&mut insert_drafts) {
                                if row == n {
                                    continue;
                                }
                                let row = if row > n { row - 1 } else { row };
                                remapped.insert((row, col), value);
                            }
                            insert_drafts = remapped;
                        }
                    }
                    selected = None;
                    edit_cell = None;
                }
                if !deleted_rows.is_empty() {
                    ui.text(format!("待删除 {} 行", deleted_rows.len())).text_sm().muted();
                    if ui.button("恢复删除").small().clicked() {
                        deleted_rows.clear();
                    }
                }
            } else if ui.button("编辑行").icon(IconName::FileCode).small().clicked() {
                editor_open = !editor_open;
            }
            // Pending edits stay savable after leaving edit mode, so they are never stranded.
            if has_changes {
                if ui.button("撤销更改").small().clicked() {
                    drafts.clear();
                    insert_drafts.clear();
                    new_rows.clear();
                    deleted_rows.clear();
                    edit_cell = None;
                }
                if ui.button("保存 (Ctrl+S)").icon(IconName::Save).primary().small().clicked() {
                    save_data = true;
                }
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
            // Cell-level actions for the active/last clicked cell.
            let rows_now = visible_rows(&order, &deleted_rows, new_rows.len());
            let target_key = edit_cell.or_else(|| {
                selected.and_then(|pos| rows_now.get(pos).copied()).map(|row| match row {
                    GridRow::Existing(actual) => (actual, edit_column),
                    GridRow::New(n) => (existing_len + n, edit_column),
                })
            });
            ui.row().w_fill().gap(6).px(8).py(2).items_center().children(|ui| {
                ui.text("单击或双击单元格编辑 · Enter/Shift+Enter 上下移动 · Tab/Shift+Tab 左右移动 · Esc 取消 · Ctrl+S 保存")
                    .text_sm()
                    .muted();
                ui.spacer();
                if ui.button("查看完整内容").small().disabled(target_key.is_none()).clicked() {
                    if let (Some(key), Some(block)) = (target_key, block.as_ref()) {
                        wb.open_cell_value(&conn_id, catalog.clone(), schema.clone(), &table,
                            &pk_columns, block, key.1, key.0);
                    }
                }
                if ui.button("恢复本格").small().disabled(target_key.is_none()).clicked() {
                    if let (Some(key), Some(block)) = (target_key, block.as_ref()) {
                        apply_cell_action(CellAction::Revert, key, block, &mut drafts, &mut insert_drafts);
                        if edit_cell == Some(key) {
                            edit_cell = None;
                        }
                    }
                }
                if ui.button("设为 NULL").small().disabled(target_key.is_none()).clicked() {
                    if let (Some(key), Some(block)) = (target_key, block.as_ref()) {
                        apply_cell_action(CellAction::Null, key, block, &mut drafts, &mut insert_drafts);
                        if edit_cell == Some(key) {
                            edit_cell = None;
                        }
                    }
                }
            });
        }

        // Filter / sort / limit bar
        if filter_open {
            let mut apply = false;
            ui.row().w_fill().gap(6).px(8).py(3).items_center().children(|ui| {
                ui.text("WHERE").text_sm().muted().w(52);
                let spans = crate::ui::sql_assist::highlight_sql(ui, &where_clause);
                let mut element = ui
                    .text_input(&mut where_clause)
                    .placeholder("例如 id > 100")
                    .mono()
                    .w_fill();
                for (range, color) in spans {
                    element = element.highlight(range, color);
                }
                let resp = element.response();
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
                    if request_reload(wb, tab_id, &mut where_clause, &mut order_by, &mut limit, 0) {
                        offset = 0;
                        selected = None;
                        edit_cell = None;
                    }
                }
            });
            if apply
                && request_reload(wb, tab_id, &mut where_clause, &mut order_by, &mut limit, 0)
            {
                offset = 0;
                selected = None;
                edit_cell = None;
            }
        }

        // Recompute after the toolbar may have added or removed rows.
        let rows = visible_rows(&order, &deleted_rows, new_rows.len());
        let changed_cells = drafts.len() + insert_drafts.len();
        has_changes = !drafts.is_empty() || !insert_drafts.is_empty() || !deleted_rows.is_empty();

        if let Some(block) = &block {
            let mut activated = None;
            let (clicked, cell_activated, committed, moved, cancelled, cell_action, active_after) = {
                let mut state = GridEditState {
                    enabled: editing,
                    active: edit_cell,
                    input: &mut cell_input,
                    existing_len: block.rows.len(),
                    drafts: &drafts,
                    insert_drafts: &insert_drafts,
                    clicked: None,
                    activated: None,
                    committed: None,
                    move_to: None,
                    cancelled: false,
                    cell_action: None,
                };
                let grid_pane = |ui: &mut Ui<'_>| {
                    if let Some(resp) = render_grid(
                        block,
                        &new_rows,
                        &rows,
                        &pk_columns,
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
                                    match rows.get(row_idx).copied() {
                                        Some(GridRow::Existing(actual)) => {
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
                                                            dialect, &quote, &catalog, &schema, &table,
                                                            &columns, row, &pk_columns, &edits,
                                                        );
                                                        wb.open_sql_tab(Some(conn_id.clone()), sql);
                                                    }
                                                });
                                            }
                                        }
                                        Some(GridRow::New(_)) => {
                                            ui.text("新增行：「编辑表格」中填写单元格后保存即可生成 INSERT")
                                                .text_sm()
                                                .muted();
                                        }
                                        None => {
                                            ui.text("在上方选中或双击一行以编辑").text_sm().muted();
                                        }
                                    }
                                } else {
                                    ui.text("在上方选中或双击一行以编辑").text_sm().muted();
                                }
                            });
                        });
                } else {
                    ui.column().w_fill().h_fill().children(grid_pane);
                }
                (
                    state.clicked.take(),
                    state.activated.take(),
                    state.committed.take(),
                    state.move_to.take(),
                    state.cancelled,
                    state.cell_action.take(),
                    state.active,
                )
            };

            edit_cell = active_after;
            if cancelled {
                cell_input.clear();
            }
            if let Some((key, value)) = committed {
                if key.0 >= block.rows.len() {
                    insert_drafts.insert((key.0 - block.rows.len(), key.1), value);
                } else {
                    store_draft(&mut drafts, block, key, value);
                }
            }
            if let Some((pos, col)) = moved {
                if let Some(row_ref) = rows.get(pos).copied() {
                    let key = match row_ref {
                        GridRow::Existing(actual) => (actual, col),
                        GridRow::New(n) => (block.rows.len() + n, col),
                    };
                    edit_cell = Some(key);
                    cell_input = cell_value(block, &new_rows, &drafts, &insert_drafts, key);
                    selected = Some(pos);
                }
            }
            if let Some((key, action)) = cell_action {
                if action == CellAction::ViewFull {
                    wb.open_cell_value(&conn_id, catalog.clone(), schema.clone(), &table,
                        &pk_columns, block, key.1, key.0);
                } else {
                    apply_cell_action(action, key, block, &mut drafts, &mut insert_drafts);
                    if edit_cell == Some(key) {
                        edit_cell = None;
                    }
                }
            }
            let prev_active = edit_cell;
            let display_row = |key: (usize, usize)| {
                if key.0 >= block.rows.len() {
                    GridRow::New(key.0 - block.rows.len())
                } else {
                    GridRow::Existing(key.0)
                }
            };
            if let Some(key) = clicked {
                edit_column = key.1;
                if let Some(row) = block.rows.get(key.0) {
                    let original = drafts.get(&key).cloned().unwrap_or_else(|| row.get(key.1).cloned().flatten());
                    edit_value = original.clone().unwrap_or_default();
                    if !editing {
                        editor_open = true;
                    }
                }
                selected = rows.iter().position(|r| *r == display_row(key));
                if prev_active != Some(key) {
                    cell_input.clear();
                }
            }
            if let Some(key) = cell_activated {
                edit_cell = Some(key);
                cell_input = cell_value(block, &new_rows, &drafts, &insert_drafts, key);
                selected = rows.iter().position(|r| *r == display_row(key));
            }
            if let Some(idx) = activated {
                selected = Some(idx);
                if !editing {
                    editor_open = true;
                    if let Some(GridRow::Existing(actual)) = rows.get(idx).copied() {
                        if let Some(row) = block.rows.get(actual) {
                            let col_idx = edit_column.min(row.len().saturating_sub(1));
                            edit_value = row.get(col_idx).cloned().flatten().unwrap_or_default();
                        }
                    }
                }
            }

            // Pagination and status
            ui.row().w_fill().gap(8).px(8).py(3).items_center().children(|ui| {
                ui.text(format!("偏移 {} · 每页 {}", offset, page_size))
                    .text_sm()
                    .muted();
                ui.text(&status).text_sm().muted();
                if has_changes {
                    let inserted = insert_drafts
                        .keys()
                        .map(|(row, _)| *row)
                        .collect::<BTreeSet<_>>()
                        .len();
                    let mut parts = vec![format!("已改 {changed_cells} 格")];
                    if inserted > 0 {
                        parts.push(format!("新增 {inserted} 行"));
                    }
                    if !deleted_rows.is_empty() {
                        parts.push(format!("删除 {} 行", deleted_rows.len()));
                    }
                    ui.text(parts.join(" · ")).text_sm();
                }
                ui.spacer();
                if ui.button("首页").small().disabled(offset == 0).clicked() {
                    if request_reload(wb, tab_id, &mut where_clause, &mut order_by, &mut limit, 0) {
                        offset = 0;
                        selected = None;
                        edit_cell = None;
                    }
                }
                if ui.button("上一页").icon(IconName::ChevronLeft).small()
                    .disabled(offset == 0).clicked()
                {
                    let next = offset.saturating_sub(page_size);
                    if request_reload(wb, tab_id, &mut where_clause, &mut order_by, &mut limit, next) {
                        offset = next;
                        selected = None;
                        edit_cell = None;
                    }
                }
                if ui.button("下一页").icon(IconName::ChevronRight).small()
                    .disabled(row_count < page_size).clicked()
                {
                    let next = offset + page_size;
                    if request_reload(wb, tab_id, &mut where_clause, &mut order_by, &mut limit, next) {
                        offset = next;
                        selected = None;
                        edit_cell = None;
                    }
                }
            });
        } else {
            ui.empty("暂无数据")
                .description("点击「应用」或刷新以加载表数据");
        }
    });

    if (save_pressed || save_data) && has_changes {
        if let Some(block) = &block {
            let mut statements = build_update_statements(
                dialect, &quote, &catalog, &schema, &table, &columns, &block.rows, &pk_columns, &drafts,
            );
            statements.extend(build_insert_statements(
                dialect, &quote, &catalog, &schema, &table, &columns, &new_rows, &insert_drafts,
            ));
            statements.extend(build_delete_statements(
                dialect, &quote, &catalog, &schema, &table, &columns, &block.rows, &pk_columns, &deleted_rows,
            ));
            if statements.is_empty() {
                wb.toast = Some(("新增行尚未填写任何单元格，没有可保存的语句".into(), true));
            } else {
                let sql = statements.join("\n");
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
            g.new_rows = new_rows;
            g.insert_drafts = insert_drafts;
            g.deleted_rows = deleted_rows;
            g.status = status;
        }
    }
}
