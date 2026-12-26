use std::collections::{BTreeMap, BTreeSet};

use cpui::{IconName, Key, Shortcut, Sort, SortDirection, TableColumn, TableResponse, Ui};

use crate::app::{DataReloadRequest, Workbench};
use crate::bridge::protocol::{ColumnMeta, ResultSetBlock};
use crate::model::{DbNode, MutationContext, NodeKind, TabKind};

/// A row shown in the grid: an existing result row, or a not-yet-inserted row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridRow {
    Existing(usize),
    New(usize),
}

/// Single-cell actions offered by the toolbar and the cell context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellAction {
    Revert,
    Null,
    Empty,
    ViewFull,
}

/// Interactive cell-editing state for a data grid.
///
/// Cell keys are `(row, column)`: existing rows use their index in `block.rows`, new rows use
/// `block.rows.len() + new row index`, so both kinds share one key space.
pub struct GridEditState<'a> {
    pub enabled: bool,
    pub active: Option<(usize, usize)>,
    pub input: &'a mut String,
    pub existing_len: usize,
    pub drafts: &'a BTreeMap<(usize, usize), Option<String>>,
    pub insert_drafts: &'a BTreeMap<(usize, usize), Option<String>>,
    pub clicked: Option<(usize, usize)>,
    pub activated: Option<(usize, usize)>,
    pub committed: Option<((usize, usize), Option<String>)>,
    /// Next cell to edit, as a position in the displayed `rows` (row, column).
    pub move_to: Option<(usize, usize)>,
    pub cancelled: bool,
    pub cell_action: Option<((usize, usize), CellAction)>,
}

impl GridEditState<'_> {
    fn draft(&self, key: (usize, usize)) -> Option<&Option<String>> {
        if key.0 >= self.existing_len {
            self.insert_drafts.get(&(key.0 - self.existing_len, key.1))
        } else {
            self.drafts.get(&key)
        }
    }
}

/// Display list: visible existing rows in sort order, then pending new rows.
fn visible_rows(order: &[usize], deleted: &BTreeSet<usize>, new_count: usize) -> Vec<GridRow> {
    let mut rows: Vec<GridRow> = order
        .iter()
        .filter(|row| !deleted.contains(row))
        .map(|&row| GridRow::Existing(row))
        .collect();
    rows.extend((0..new_count).map(GridRow::New));
    rows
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
/// in-place cell editing. `rows` is the display order (existing rows first, then new ones).
/// `sort.column` is the data column index (0-based, excluding the row-number column).
pub fn render_grid(
    block: &ResultSetBlock,
    new_rows: &[Vec<Option<String>>],
    rows: &[GridRow],
    pk_columns: &[String],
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

    let row_count = rows.len();
    let column_count = block.columns.len().max(1);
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
            let row_ref = rows.get(i).copied().unwrap_or(GridRow::Existing(i));
            let row_index = match row_ref {
                GridRow::Existing(actual) => actual,
                GridRow::New(n) => block.rows.len() + n,
            };
            let is_new_row = matches!(row_ref, GridRow::New(_));
            crate::ui::grid_cell(row, false, |ui| match row_ref {
                GridRow::Existing(actual) => {
                    ui.text(format!("{}", actual + 1)).text_sm().muted();
                }
                GridRow::New(n) => {
                    ui.text(format!("新{}", n + 1)).text_sm().muted();
                }
            });
            let values: &[Option<String>] = match row_ref {
                GridRow::Existing(actual) => block
                    .rows
                    .get(actual)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]),
                GridRow::New(n) => new_rows.get(n).map(Vec::as_slice).unwrap_or(&[]),
            };
            let last = columns.len().saturating_sub(1);
            for (col, value) in values.iter().enumerate() {
                let is_pk = block
                    .columns
                    .get(col)
                    .is_some_and(|c| pk_columns.contains(&c.name));
                crate::ui::grid_cell(row, col == last, |ui| {
                    let key = (row_index, col);
                    let Some(state) = edit.as_mut() else {
                        show_cell(ui, value, is_pk, false);
                        return;
                    };
                    if state.enabled && state.active == Some(key) {
                        // Claim these before the input so it neither submits on its own nor
                        // moves focus away, and so Escape cancels instead of clearing.
                        let shift = ui.input().shift;
                        let tab = ui.take_key(Key::Tab);
                        let enter = ui.take_key(Key::Enter);
                        let escape = ui.take_key(Key::Escape);
                        let input = ui
                            .text_input(&mut *state.input)
                            .mono()
                            .w_fill()
                            .autofocus()
                            .response();
                        if escape {
                            state.active = None;
                            state.cancelled = true;
                        } else if enter || tab || input.lost_focus() {
                            state.committed = Some((key, Some(state.input.clone())));
                            state.active = None;
                            state.move_to = next_cell(i, col, row_count, column_count, enter, tab, shift);
                        }
                        return;
                    }
                    let draft = state.draft(key).cloned();
                    let (_, cell_resp) = ui
                        .row()
                        .w_fill()
                        .h_fill()
                        .items_center()
                        .children_with_response(|ui| match &draft {
                            Some(value) => show_cell(ui, value, is_pk, true),
                            None if is_new_row => {
                                ui.text("").mono();
                            }
                            None => show_cell(ui, value, is_pk, false),
                        });
                    if state.enabled {
                        let mut action = None;
                        ui.context_menu(&cell_resp).children(|ui| {
                            if ui.menu_item("查看完整内容").clicked() {
                                action = Some(CellAction::ViewFull);
                            }
                            if ui.menu_item("恢复本格原值").clicked() {
                                action = Some(CellAction::Revert);
                            }
                            if ui.menu_item("设为 NULL").clicked() {
                                action = Some(CellAction::Null);
                            }
                            if ui.menu_item("设为空字符串").clicked() {
                                action = Some(CellAction::Empty);
                            }
                        });
                        if let Some(action) = action {
                            state.cell_action = Some((key, action));
                        }
                        if cell_resp.secondary_clicked() {
                            state.clicked = Some(key);
                        } else if cell_resp.clicked() || cell_resp.double_clicked() {
                            state.activated = Some(key);
                        }
                    } else if cell_resp.double_clicked() {
                        state.activated = Some(key);
                    } else if cell_resp.clicked() {
                        state.clicked = Some(key);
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

/// The cell an Enter/Tab press moves to, as a display position.
fn next_cell(
    row: usize,
    col: usize,
    row_count: usize,
    column_count: usize,
    enter: bool,
    tab: bool,
    shift: bool,
) -> Option<(usize, usize)> {
    if enter {
        return if shift {
            row.checked_sub(1).map(|r| (r, col))
        } else if row + 1 < row_count {
            Some((row + 1, col))
        } else {
            None
        };
    }
    if tab {
        return if shift {
            if col > 0 {
                Some((row, col - 1))
            } else if row > 0 {
                Some((row - 1, column_count - 1))
            } else {
                None
            }
        } else if col + 1 < column_count {
            Some((row, col + 1))
        } else if row + 1 < row_count {
            Some((row + 1, 0))
        } else {
            None
        };
    }
    None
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

/// Requests a data reload. Returns true when it ran at once; false means the page has unsaved
/// changes and the request waits for confirmation. Local filter/paging values are restored in
/// that case so the toolbar keeps describing the data still shown.
fn request_reload(
    wb: &mut Workbench,
    tab_id: usize,
    where_clause: &mut String,
    order_by: &mut String,
    limit: &mut String,
    offset: usize,
) -> bool {
    let previous = wb
        .tabs
        .iter()
        .find(|t| t.id == tab_id)
        .and_then(|t| match &t.kind {
            TabKind::DataGrid(g) => Some((
                g.where_clause.clone(),
                g.order_by.clone(),
                g.limit.clone(),
                g.offset,
            )),
            _ => None,
        });
    let req = DataReloadRequest {
        tab_id,
        where_clause: where_clause.clone(),
        order_by: order_by.clone(),
        limit: limit.clone(),
        offset,
    };
    if wb.request_data_reload(req) {
        true
    } else {
        if let Some((where_saved, order_saved, limit_saved, _offset)) = previous {
            *where_clause = where_saved;
            *order_by = order_saved;
            *limit = limit_saved;
        }
        false
    }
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

/// Applies a single-cell action to the draft maps (revert, explicit NULL or empty string).
fn apply_cell_action(
    action: CellAction,
    key: (usize, usize),
    block: &ResultSetBlock,
    drafts: &mut BTreeMap<(usize, usize), Option<String>>,
    insert_drafts: &mut BTreeMap<(usize, usize), Option<String>>,
) {
    if key.0 >= block.rows.len() {
        let insert_key = (key.0 - block.rows.len(), key.1);
        match action {
            CellAction::Revert => {
                insert_drafts.remove(&insert_key);
            }
            CellAction::Null => {
                insert_drafts.insert(insert_key, None);
            }
            CellAction::Empty => {
                insert_drafts.insert(insert_key, Some(String::new()));
            }
            CellAction::ViewFull => {}
        }
        return;
    }
    match action {
        CellAction::Revert => {
            drafts.remove(&key);
        }
        CellAction::Null => store_draft(drafts, block, key, None),
        CellAction::Empty => store_draft(drafts, block, key, Some(String::new())),
        CellAction::ViewFull => {}
    }
}

/// Current text for a cell: its unsaved draft, else the result value, else empty.
fn cell_value(
    block: &ResultSetBlock,
    new_rows: &[Vec<Option<String>>],
    drafts: &BTreeMap<(usize, usize), Option<String>>,
    insert_drafts: &BTreeMap<(usize, usize), Option<String>>,
    key: (usize, usize),
) -> String {
    if key.0 >= block.rows.len() {
        let insert_key = (key.0 - block.rows.len(), key.1);
        return insert_drafts
            .get(&insert_key)
            .cloned()
            .flatten()
            .or_else(|| {
                new_rows
                    .get(insert_key.0)
                    .and_then(|row| row.get(insert_key.1))
                    .cloned()
                    .flatten()
            })
            .unwrap_or_default();
    }
    drafts
        .get(&key)
        .cloned()
        .flatten()
        .or_else(|| block.rows.get(key.0).and_then(|r| r.get(key.1)).cloned().flatten())
        .unwrap_or_default()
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
                                                            &quote, &catalog, &schema, &table,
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
                &quote, &catalog, &schema, &table, &columns, &block.rows, &pk_columns, &drafts,
            );
            statements.extend(build_insert_statements(
                &quote, &catalog, &schema, &table, &columns, &new_rows, &insert_drafts,
            ));
            statements.extend(build_delete_statements(
                &quote, &catalog, &schema, &table, &columns, &block.rows, &pk_columns, &deleted_rows,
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

fn full_table(
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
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
    full_table
}

/// Columns used in `WHERE`: the primary key when known, otherwise every original column.
fn where_columns(columns: &[ColumnMeta], pk_columns: &[String]) -> Vec<usize> {
    if pk_columns.is_empty() {
        (0..columns.len()).collect()
    } else {
        columns
            .iter()
            .enumerate()
            .filter(|(_, c)| pk_columns.contains(&c.name))
            .map(|(i, _)| i)
            .collect()
    }
}

fn build_where(
    quote: &str,
    columns: &[ColumnMeta],
    row: &[Option<String>],
    pk_columns: &[String],
) -> String {
    let mysql = quote == "`";
    let mut conditions = Vec::new();
    for i in where_columns(columns, pk_columns) {
        if let Some(col) = columns.get(i) {
            let name = if col.name.is_empty() { &col.label } else { &col.name };
            let val = row.get(i).cloned().unwrap_or(None);
            match val {
                None => conditions.push(format!("{} IS NULL", quote_ident(name, quote))),
                Some(_) => conditions.push(format!("{} = {}", quote_ident(name, quote), sql_literal(&val, mysql))),
            }
        }
    }
    if conditions.is_empty() {
        "-- 请补充 WHERE 条件".to_string()
    } else {
        conditions.join(" AND ")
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
    let full_table = full_table(quote, catalog, schema, table);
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
    let where_clause = build_where(quote, columns, row, pk_columns);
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

/// Generates one `INSERT` per pending new row that has at least one filled cell.
pub fn build_insert_statements(
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    columns: &[ColumnMeta],
    new_rows: &[Vec<Option<String>>],
    insert_drafts: &BTreeMap<(usize, usize), Option<String>>,
) -> Vec<String> {
    let mut by_row: BTreeMap<usize, BTreeMap<usize, Option<String>>> = BTreeMap::new();
    for (&(r, c), value) in insert_drafts {
        by_row.entry(r).or_default().insert(c, value.clone());
    }
    let full_table = full_table(quote, catalog, schema, table);
    let mysql = quote == "`";
    by_row
        .iter()
        .filter_map(|(&r, edits)| {
            new_rows.get(r)?;
            if edits.is_empty() {
                return None;
            }
            let mut names = Vec::new();
            let mut values = Vec::new();
            for (&col, value) in edits {
                let c = columns.get(col)?;
                let name = if c.name.is_empty() { &c.label } else { &c.name };
                names.push(quote_ident(name, quote));
                values.push(sql_literal(value, mysql));
            }
            Some(format!(
                "INSERT INTO {full_table} ({}) VALUES ({});",
                names.join(", "),
                values.join(", ")
            ))
        })
        .collect()
}

/// Generates one `DELETE` per row marked for removal, keyed like `UPDATE`.
pub fn build_delete_statements(
    quote: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    columns: &[ColumnMeta],
    rows: &[Vec<Option<String>>],
    pk_columns: &[String],
    deleted: &BTreeSet<usize>,
) -> Vec<String> {
    let full_table = full_table(quote, catalog, schema, table);
    deleted
        .iter()
        .filter_map(|&r| {
            let row = rows.get(r)?;
            let where_clause = build_where(quote, columns, row, pk_columns);
            Some(format!("DELETE FROM {full_table} WHERE {where_clause};"))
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
    fn builds_inserts_and_deletes() {
        let cols = vec![
            ColumnMeta { name: "id".into(), ..Default::default() },
            ColumnMeta { name: "name".into(), ..Default::default() },
            ColumnMeta { name: "note".into(), ..Default::default() },
        ];
        let rows = vec![
            vec![Some("1".into()), Some("Alice".into()), None],
            vec![Some("2".into()), Some("Carol".into()), Some("x".into())],
        ];
        let new_rows = vec![vec![None; 3]];
        let mut inserts = BTreeMap::new();
        inserts.insert((0, 1), Some("鲍勃".into()));
        inserts.insert((0, 2), None);
        let sqls = build_insert_statements(
            "`", &Some("db".into()), &None, "users", &cols, &new_rows, &inserts,
        );
        assert_eq!(sqls.len(), 1, "{sqls:?}");
        assert!(sqls[0].contains("INSERT INTO `db`.`users` (`name`, `note`)"), "{}", sqls[0]);
        assert!(sqls[0].contains("'鲍勃'"));
        assert!(sqls[0].contains("NULL"));

        let deleted: BTreeSet<usize> = [1].into_iter().collect();
        let dels = build_delete_statements(
            "`", &Some("db".into()), &None, "users", &cols, &rows, &["id".into()], &deleted,
        );
        assert_eq!(dels, vec!["DELETE FROM `db`.`users` WHERE `id` = '2';"]);
    }

    #[test]
    fn delete_without_primary_key_uses_all_columns() {
        let cols = vec![ColumnMeta { name: "name".into(), ..Default::default() }];
        let rows = vec![vec![Some("Alice".into())]];
        let deleted: BTreeSet<usize> = [0].into_iter().collect();
        let dels = build_delete_statements("\"", &None, &None, "t", &cols, &rows, &[], &deleted);
        assert_eq!(dels, vec!["DELETE FROM \"t\" WHERE \"name\" = 'Alice';"]);
    }

    #[test]
    fn next_cell_moves_with_enter_and_tab() {
        // Enter down, Shift+Enter up, Tab right and wrapping to the next row.
        assert_eq!(next_cell(0, 1, 3, 4, true, false, false), Some((1, 1)));
        assert_eq!(next_cell(0, 1, 3, 4, true, false, true), None);
        assert_eq!(next_cell(1, 3, 3, 4, false, true, false), Some((2, 0)));
        assert_eq!(next_cell(1, 0, 3, 4, false, true, true), Some((0, 3)));
        assert_eq!(next_cell(2, 1, 3, 4, true, false, false), None);
    }

    #[test]
    fn cell_actions_revert_null_and_empty() {
        let block = ResultSetBlock {
            columns: vec![ColumnMeta { name: "a".into(), ..Default::default() }],
            rows: vec![vec![None]],
            ..Default::default()
        };
        let mut drafts = BTreeMap::new();
        let mut inserts = BTreeMap::new();
        // Explicit NULL on a row that was already NULL leaves no draft behind.
        apply_cell_action(CellAction::Null, (0, 0), &block, &mut drafts, &mut inserts);
        assert!(drafts.is_empty());
        apply_cell_action(CellAction::Empty, (0, 0), &block, &mut drafts, &mut inserts);
        assert_eq!(drafts.get(&(0, 0)), Some(&Some(String::new())));
        apply_cell_action(CellAction::Revert, (0, 0), &block, &mut drafts, &mut inserts);
        assert!(drafts.is_empty());
        // New rows keep an explicit NULL so INSERT can emit it.
        apply_cell_action(CellAction::Null, (1, 0), &block, &mut drafts, &mut inserts);
        assert_eq!(inserts.get(&(0, 0)), Some(&None));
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
