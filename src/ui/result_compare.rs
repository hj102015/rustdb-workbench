//! 多次查询结果固定与对比：展示两次运行的列差异与逐单元格变化。

use cpui::{TableColumn, Ui};

use crate::app::Workbench;
use crate::bridge::protocol::ResultSetBlock;
use crate::model::{PinnedResult, TabKind};

#[derive(Debug, Clone, Default)]
pub struct CompareSummary {
    pub left_rows: usize,
    pub right_rows: usize,
    pub column_added: Vec<String>,
    pub column_removed: Vec<String>,
    /// (row index, column name, left value, right value)
    pub changed_cells: Vec<(usize, String, Option<String>, Option<String>)>,
    pub added_rows: usize,
    pub removed_rows: usize,
}

fn headers(block: &ResultSetBlock) -> Vec<String> {
    block
        .columns
        .iter()
        .map(|c| {
            if c.label.is_empty() {
                c.name.clone()
            } else {
                c.label.clone()
            }
        })
        .collect()
}

/// 对比两次查询的第一个结果集；按行号与列名对齐。
pub fn compare_results(left: &PinnedResult, right: &PinnedResult) -> CompareSummary {
    let mut out = CompareSummary::default();
    let (Some(l), Some(r)) = (left.result.first_grid(), right.result.first_grid()) else {
        return out;
    };
    let lh = headers(l);
    let rh = headers(r);
    out.left_rows = l.rows.len();
    out.right_rows = r.rows.len();
    out.column_added = rh.iter().filter(|h| !lh.contains(h)).cloned().collect();
    out.column_removed = lh.iter().filter(|h| !rh.contains(h)).cloned().collect();
    out.added_rows = r.rows.len().saturating_sub(l.rows.len());
    out.removed_rows = l.rows.len().saturating_sub(r.rows.len());
    for (row_idx, (a, b)) in l.rows.iter().zip(&r.rows).enumerate() {
        for (col_idx, name) in lh.iter().enumerate() {
            let Some(r_col) = rh.iter().position(|h| h == name) else {
                continue;
            };
            let av = a.get(col_idx).cloned().flatten();
            let bv = b.get(r_col).cloned().flatten();
            if av != bv {
                out.changed_cells.push((row_idx, name.clone(), av, bv));
            }
        }
    }
    out
}

pub fn render(wb: &mut Workbench, tab_id: usize, ui: &mut Ui<'_>) {
    let Some(tab) = wb.tabs.iter().find(|t| t.id == tab_id) else {
        return;
    };
    let TabKind::ResultCompare(cmp) = &tab.kind else {
        return;
    };
    let left = cmp.left.clone();
    let right = cmp.right.clone();
    let mut sub_tab = cmp.sub_tab;
    let summary = compare_results(&left, &right);

    ui.column().w_fill().h_fill().gap(6).children(|ui| {
        ui.row()
            .w_fill()
            .gap(8)
            .px(8)
            .py(4)
            .items_center()
            .children(|ui| {
                ui.text(crate::i18n::tr("s0540")).font_bold();
                ui.text(crate::i18n::tr_args(
                    "s0899",
                    &[
                        ("arg0", &summary.left_rows),
                        ("arg1", &summary.right_rows),
                        ("arg2", &summary.changed_cells.len()),
                    ],
                ))
                .text_sm()
                .muted();
                ui.spacer();
                if ui.button(crate::i18n::tr("s0541")).small().clicked() {
                    wb.close_active_tab();
                }
            });
        ui.tabs(
            &mut sub_tab,
            &[
                (0, crate::i18n::tr("s0542")),
                (1, crate::i18n::tr("s0543")),
                (2, crate::i18n::tr("s0544")),
            ],
        );
        match sub_tab {
            0 => {
                let i18n_col_s0545 = crate::i18n::tr("s0545");
                let i18n_col_s0546 = crate::i18n::tr("s0546");
                let cols = [
                    TableColumn::new(&i18n_col_s0545).w(60),
                    TableColumn::new(&i18n_col_s0546).w(160).resizable(),
                    TableColumn::new(&left.label).w_fill().resizable(),
                    TableColumn::new(&right.label).w_fill().resizable(),
                ];
                let rows = summary.changed_cells.len()
                    + summary.column_added.len()
                    + summary.column_removed.len()
                    + summary.added_rows
                    + summary.removed_rows;
                ui.table(&cols, rows)
                    .h_fill()
                    .row_height(crate::ui::GRID_ROW_HEIGHT)
                    .scrollbar_gutter()
                    .show(|row, i| {
                        let mut offset = i;
                        if offset < summary.changed_cells.len() {
                            let (r, name, a, b) = &summary.changed_cells[offset];
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text((r + 1).to_string()).muted();
                            });
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text(name).mono();
                            });
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text(a.as_deref().unwrap_or("NULL").to_string()).mono();
                            });
                            crate::ui::grid_cell(row, true, |ui| {
                                ui.text(b.as_deref().unwrap_or("NULL").to_string()).mono();
                            });
                            return;
                        }
                        offset -= summary.changed_cells.len();
                        if offset < summary.column_added.len() {
                            let name = &summary.column_added[offset];
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text("—").muted();
                            });
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text(name).mono();
                            });
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text(crate::i18n::tr("s0547")).muted();
                            });
                            crate::ui::grid_cell(row, true, |ui| {
                                ui.text(crate::i18n::tr("s0548")).mono();
                            });
                            return;
                        }
                        offset -= summary.column_added.len();
                        if offset < summary.column_removed.len() {
                            let name = &summary.column_removed[offset];
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text("—").muted();
                            });
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text(name).mono();
                            });
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text(crate::i18n::tr("s0549")).mono();
                            });
                            crate::ui::grid_cell(row, true, |ui| {
                                ui.text(crate::i18n::tr("s0547")).muted();
                            });
                            return;
                        }
                        offset -= summary.column_removed.len();
                        let is_left = offset >= summary.added_rows;
                        let r = if is_left {
                            summary.left_rows - (offset - summary.added_rows + 1)
                        } else {
                            summary.right_rows - summary.added_rows + offset
                        };
                        crate::ui::grid_cell(row, false, |ui| {
                            ui.text((r + 1).to_string()).muted();
                        });
                        crate::ui::grid_cell(row, false, |ui| {
                            ui.text(crate::i18n::tr("s0550")).muted();
                        });
                        if is_left {
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text(crate::i18n::tr("s0551")).muted();
                            });
                            crate::ui::grid_cell(row, true, |ui| {
                                ui.text("").mono();
                            });
                        } else {
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text("").mono();
                            });
                            crate::ui::grid_cell(row, true, |ui| {
                                ui.text(crate::i18n::tr("s0552")).muted();
                            });
                        }
                    });
                if rows == 0 {
                    ui.row().w_fill().px(8).py(4).children(|ui| {
                        ui.text(crate::i18n::tr("s0553"));
                    });
                }
            }
            1 => {
                ui.text(&left.sql).mono().selectable().w_fill();
            }
            _ => {
                ui.text(&right.sql).mono().selectable().w_fill();
            }
        }
    });

    if let Some(t) = wb.tabs.iter_mut().find(|t| t.id == tab_id)
        && let TabKind::ResultCompare(c) = &mut t.kind
    {
        c.sub_tab = sub_tab;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::protocol::{ColumnMeta, QueryResult};

    fn pinned(rows: Vec<Vec<Option<String>>>, sql: &str) -> PinnedResult {
        PinnedResult {
            label: sql.into(),
            sql: sql.into(),
            result: QueryResult {
                statements: vec![ResultSetBlock {
                    columns: vec![
                        ColumnMeta {
                            name: "id".into(),
                            ..Default::default()
                        },
                        ColumnMeta {
                            name: "name".into(),
                            ..Default::default()
                        },
                    ],
                    rows,
                    ..Default::default()
                }],
                ..Default::default()
            },
        }
    }

    #[test]
    fn compares_cells_and_row_count() {
        let l = pinned(vec![vec![Some("1".into()), Some("a".into())]], "select 1");
        let r = pinned(
            vec![
                vec![Some("1".into()), Some("b".into())],
                vec![Some("2".into()), Some("c".into())],
            ],
            "select 2",
        );
        let s = compare_results(&l, &r);
        assert_eq!(s.changed_cells.len(), 1);
        assert_eq!(s.changed_cells[0].1, "name");
        assert_eq!(s.added_rows, 1);
        assert_eq!(s.left_rows, 1);
        assert_eq!(s.right_rows, 2);
    }
}
