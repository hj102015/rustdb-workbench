//! 数据网格：可编辑的结果集表格、单元格草稿与 SQL 生成。
//!
//! - `render`：整页渲染（工具栏、筛选栏、表格、分页）
//! - `sql`：把草稿翻译成可审查的 `UPDATE` / `INSERT` / `DELETE`

mod render;
mod sql;
#[cfg(test)]
mod tests;
pub mod view;

pub use render::render;
pub use sql::verify_mutation_row_counts;

use std::collections::{BTreeMap, BTreeSet};

use cpui::{IconName, Key, Sort, SortDirection, TableColumn, TableResponse, Ui};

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

/// Row-level actions offered by the grid's context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    Add,
    Delete,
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
    /// Row-level action chosen from a cell's context menu.
    pub row_action: Option<(GridRow, RowAction)>,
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

/// Marks an existing row for deletion, or drops a pending new row and renumbers the edits of the
/// new rows after it. Shared by the toolbar and the grid's context menu.
fn delete_row(
    row: GridRow,
    drafts: &mut BTreeMap<(usize, usize), Option<String>>,
    new_rows: &mut Vec<Vec<Option<String>>>,
    insert_drafts: &mut BTreeMap<(usize, usize), Option<String>>,
    deleted_rows: &mut BTreeSet<usize>,
    deleted_history: &mut Vec<usize>,
) {
    match row {
        GridRow::Existing(actual) => {
            if deleted_rows.insert(actual) {
                deleted_history.push(actual);
            }
            drafts.retain(|(row, _), _| *row != actual);
        }
        GridRow::New(n) => {
            if n < new_rows.len() {
                new_rows.remove(n);
            }
            let mut remapped = BTreeMap::new();
            for ((row, col), value) in std::mem::take(insert_drafts) {
                if row == n {
                    continue;
                }
                let row = if row > n { row - 1 } else { row };
                remapped.insert((row, col), value);
            }
            *insert_drafts = remapped;
        }
    }
}

/// Deletes several rows at once. Pending new rows are removed from the end so the indices of the
/// rows still to delete stay valid.
fn delete_rows(
    targets: Vec<GridRow>,
    drafts: &mut BTreeMap<(usize, usize), Option<String>>,
    new_rows: &mut Vec<Vec<Option<String>>>,
    insert_drafts: &mut BTreeMap<(usize, usize), Option<String>>,
    deleted_rows: &mut BTreeSet<usize>,
    deleted_history: &mut Vec<usize>,
) {
    let mut existing = Vec::new();
    let mut pending = Vec::new();
    for row in targets {
        match row {
            GridRow::Existing(actual) => existing.push(actual),
            GridRow::New(n) => pending.push(n),
        }
    }
    existing.sort_unstable();
    existing.dedup();
    for actual in existing {
        delete_row(
            GridRow::Existing(actual),
            drafts,
            new_rows,
            insert_drafts,
            deleted_rows,
            deleted_history,
        );
    }
    pending.sort_unstable();
    pending.dedup();
    for n in pending.into_iter().rev() {
        delete_row(
            GridRow::New(n),
            drafts,
            new_rows,
            insert_drafts,
            deleted_rows,
            deleted_history,
        );
    }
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
#[allow(clippy::too_many_arguments)]
pub fn render_grid(
    block: &ResultSetBlock,
    new_rows: &[Vec<Option<String>>],
    rows: &[GridRow],
    pk_columns: &[String],
    ui: &mut Ui<'_>,
    sort: &mut Option<Sort>,
    selected: &mut Option<usize>,
    widths: &mut Vec<f32>,
    visible_cols: &[usize],
    frozen: usize,
    selected_rows: &mut BTreeSet<usize>,
    mut edit: Option<&mut GridEditState<'_>>,
) -> Option<TableResponse> {
    if block.columns.is_empty() || visible_cols.is_empty() {
        if block.rows.is_empty() && block.update_count == 0 {
            ui.text("无结果集").muted();
        } else {
            ui.text(format!("{} 行受影响", block.update_count))
                .text_sm()
                .muted();
        }
        return None;
    }

    let labels: Vec<String> = visible_cols
        .iter()
        .enumerate()
        .map(|(pos, &data_col)| {
            let c = &block.columns[data_col];
            let name = if c.label.is_empty() {
                &c.name
            } else {
                &c.label
            };
            if pos < frozen {
                format!("📌 {name}")
            } else {
                name.to_string()
            }
        })
        .collect();
    let mut columns: Vec<TableColumn<'_>> = Vec::with_capacity(labels.len() + 1);
    columns.push(TableColumn::new("#").w(52));
    let last = labels.len().saturating_sub(1);
    for (i, label) in labels.iter().enumerate() {
        let mut col = TableColumn::new(label).sortable().resizable();
        col = if i == last { col.w_fill() } else { col.w(160) };
        columns.push(col);
    }

    let row_count = rows.len();
    let column_count = visible_cols.len().max(1);
    let bound_col = sort
        .and_then(|s| visible_cols.iter().position(|&c| c == s.column))
        .map(|p| p + 1)
        .unwrap_or(1);
    let mut bound_sort = sort.map(|s| Sort {
        column: bound_col,
        direction: s.direction,
    });
    let resp = ui
        .table(&columns, row_count)
        .h_fill()
        .row_height(crate::ui::GRID_ROW_HEIGHT)
        .scrollbar_gutter()
        .column_widths(widths)
        .selected(selected)
        .selection(selected_rows)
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
                GridRow::Existing(actual) => {
                    block.rows.get(actual).map(Vec::as_slice).unwrap_or(&[])
                }
                GridRow::New(n) => new_rows.get(n).map(Vec::as_slice).unwrap_or(&[]),
            };
            let last = columns.len().saturating_sub(1);
            for (col, &data_col) in visible_cols.iter().enumerate() {
                let value = values.get(data_col);
                let is_pk = block
                    .columns
                    .get(data_col)
                    .is_some_and(|c| pk_columns.contains(&c.name));
                crate::ui::grid_cell(row, col == last, |ui| {
                    let key = (row_index, data_col);
                    let Some(state) = edit.as_mut() else {
                        show_cell(ui, value.unwrap_or(&None), is_pk, false);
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
                            state.move_to =
                                next_cell(i, col, row_count, column_count, enter, tab, shift);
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
                            None => show_cell(ui, value.unwrap_or(&None), is_pk, false),
                        });
                    let mut action = None;
                    let mut row_action = None;
                    let menu_enabled = state.enabled;
                    ui.context_menu(&cell_resp).children(|ui| {
                        if ui
                            .menu_item(crate::i18n::tr("s1011"))
                            .icon(IconName::Plus)
                            .clicked()
                        {
                            row_action = Some(RowAction::Add);
                        }
                        if ui
                            .menu_item(crate::i18n::tr("s1012"))
                            .icon(IconName::Trash)
                            .danger()
                            .clicked()
                        {
                            row_action = Some(RowAction::Delete);
                        }
                        if menu_enabled {
                            ui.menu_separator();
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
                        }
                    });
                    if let Some(action) = action {
                        state.cell_action = Some((key, action));
                    }
                    if let Some(row_action) = row_action {
                        state.row_action = Some((row_ref, row_action));
                    }
                    if cell_resp.secondary_clicked() {
                        state.clicked = Some(key);
                    } else if cell_resp.double_clicked() || (state.enabled && cell_resp.clicked()) {
                        // 双击（以及编辑模式下单击）直接进入本格编辑，不必先开启编辑模式。
                        state.activated = Some(key);
                    } else if cell_resp.clicked() {
                        state.clicked = Some(key);
                    }
                });
            }
        });
    *sort = bound_sort.map(|s| Sort {
        column: visible_cols
            .get(s.column.saturating_sub(1))
            .copied()
            .unwrap_or(0),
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
    let original = block
        .rows
        .get(key.0)
        .and_then(|r| r.get(key.1))
        .cloned()
        .flatten();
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
        .or_else(|| {
            block
                .rows
                .get(key.0)
                .and_then(|r| r.get(key.1))
                .cloned()
                .flatten()
        })
        .unwrap_or_default()
}
