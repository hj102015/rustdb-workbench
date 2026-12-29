//! ER diagram tab: renders JDBC tables and foreign-key relations on a CPUI canvas.

use std::collections::{BTreeMap, BTreeSet};

use cpui::{Font, IconName, Ui};

use crate::app::Workbench;
use crate::bridge::protocol::{ErModel, ErTable};
use crate::model::{DbNode, NodeKind, TabKind};

pub const CARD_W: f32 = 212.0;
pub const HEADER_H: f32 = 28.0;
pub const ROW_H: f32 = 19.0;
pub const PAD: f32 = 8.0;
pub const COL_GAP: f32 = 76.0;

pub fn card_height(columns: usize) -> f32 {
    HEADER_H + columns as f32 * ROW_H + PAD
}

/// Longest-path layering: referenced (PK) tables on the left, referencing (FK) on the right.
/// Cycles are broken by capping the number of relaxation passes.
pub fn layout_positions(model: &ErModel) -> BTreeMap<String, (f32, f32)> {
    let mut layer: BTreeMap<String, usize> = BTreeMap::new();
    for t in &model.tables {
        layer.insert(t.name.clone(), 0);
    }
    let n = model.tables.len();
    for _ in 0..n.min(32) {
        let mut changed = false;
        for rel in &model.relations {
            let from = layer.get(&rel.from_table).copied().unwrap_or(0);
            let to = layer.get(&rel.to_table).copied().unwrap_or(0);
            let wanted = (to + 1).min(n.saturating_sub(1));
            if from < wanted && layer.contains_key(&rel.from_table) {
                layer.insert(rel.from_table.clone(), wanted);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut by_layer: BTreeMap<usize, Vec<&ErTable>> = BTreeMap::new();
    for t in &model.tables {
        by_layer
            .entry(layer.get(&t.name).copied().unwrap_or(0))
            .or_default()
            .push(t);
    }
    let mut out = BTreeMap::new();
    for (&col, tables) in &by_layer {
        let mut y = 24.0;
        for t in tables {
            out.insert(t.name.clone(), (24.0 + col as f32 * (CARD_W + COL_GAP), y));
            y += card_height(t.columns.len()) + 28.0;
        }
    }
    out
}

fn visible_tables<'a>(tables: &'a [ErTable], filter: &str) -> Vec<&'a ErTable> {
    let key = filter.trim().to_ascii_lowercase();
    tables
        .iter()
        .filter(|t| {
            key.is_empty()
                || t.name.to_ascii_lowercase().contains(&key)
                || t.columns
                    .iter()
                    .any(|c| c.name.to_ascii_lowercase().contains(&key))
        })
        .collect()
}

fn column_row(table: &ErTable, column: &str) -> Option<usize> {
    table.columns.iter().position(|c| c.name == column)
}

pub fn render(wb: &mut Workbench, tab_id: usize, ui: &mut Ui<'_>) {
    let Some(tab) = wb.tabs.iter().find(|t| t.id == tab_id) else {
        return;
    };
    let TabKind::ErDiagram(d) = &tab.kind else {
        return;
    };
    let tables = d.tables.clone();
    let relations = d.relations.clone();
    let mut positions = d.positions.clone();
    let mut filter = d.filter.clone();
    let mut zoom = d.zoom;
    let mut selected = d.selected.clone();
    let mut dragging = d.dragging.clone();
    let mut last_pointer = d.last_pointer;
    let status = d.status.clone();
    let loading = d.loading;
    let scope = d
        .schema
        .clone()
        .or_else(|| d.catalog.clone())
        .unwrap_or_default();
    let mut refresh = false;
    let mut relayout = false;
    let mut open_data = None;
    let mut open_structure = None;

    let shown = visible_tables(&tables, &filter);
    let shown_names: BTreeSet<String> = shown.iter().map(|t| t.name.clone()).collect();
    let by_name: BTreeMap<String, &ErTable> = shown.iter().map(|t| (t.name.clone(), *t)).collect();
    let max_x = shown
        .iter()
        .filter_map(|t| positions.get(&t.name).map(|(x, _)| *x + CARD_W))
        .fold(600.0, f32::max);
    let max_y = shown
        .iter()
        .filter_map(|t| {
            positions
                .get(&t.name)
                .map(|(_, y)| *y + card_height(t.columns.len()))
        })
        .fold(400.0, f32::max);
    let canvas_w = (max_x + 40.0) * zoom;
    let canvas_h = (max_y + 40.0) * zoom;

    ui.column().w_fill().h_fill().gap(6).children(|ui| {
        ui.row()
            .w_fill()
            .gap(8)
            .px(8)
            .py(4)
            .items_center()
            .children(|ui| {
                ui.text(crate::i18n::tr_args("s0951", &[("scope", &(scope))]))
                    .font_bold();
                ui.text(crate::i18n::tr_args(
                    "s0891",
                    &[
                        ("arg0", &shown.len()),
                        (
                            "arg1",
                            &relations
                                .iter()
                                .filter(|r| {
                                    shown_names.contains(&r.from_table)
                                        && shown_names.contains(&r.to_table)
                                })
                                .count(),
                        ),
                    ],
                ))
                .text_sm()
                .muted();
                ui.text_input(&mut filter)
                    .placeholder(crate::i18n::tr("s0445"))
                    .w(180);
                if ui
                    .button(crate::i18n::tr("s0323"))
                    .icon(IconName::Refresh)
                    .small()
                    .clicked()
                {
                    refresh = true;
                }
                if ui.button(crate::i18n::tr("s0446")).small().clicked() {
                    relayout = true;
                }
                if ui.button(crate::i18n::tr("s0447")).small().clicked() {
                    zoom = (zoom - 0.15).max(0.4);
                }
                ui.text(format!("{}%", (zoom * 100.0) as i32))
                    .text_sm()
                    .muted();
                if ui.button(crate::i18n::tr("s0448")).small().clicked() {
                    zoom = (zoom + 0.15).min(2.0);
                }
                if let Some(name) = &selected
                    && let Some(t) = by_name.get(name)
                {
                    let node = DbNode {
                        id: format!("er:{name}"),
                        label: t.name.clone(),
                        kind: NodeKind::Table,
                        conn_id: d.conn_id.clone(),
                        catalog: d.catalog.clone(),
                        schema: d.schema.clone(),
                        name: t.name.clone(),
                        object_type: "TABLE".into(),
                        children_loaded: true,
                        children: Vec::new(),
                    };
                    if ui
                        .button(crate::i18n::tr("s0449"))
                        .icon(IconName::Table)
                        .small()
                        .clicked()
                    {
                        open_data = Some(node.clone());
                    }
                    if ui
                        .button(crate::i18n::tr("s0450"))
                        .icon(IconName::Layers)
                        .small()
                        .clicked()
                    {
                        open_structure = Some(node);
                    }
                }
                ui.spacer();
                ui.text(crate::i18n::tr("s0451")).text_sm().muted();
            });
        ui.row().w_fill().gap(8).px(8).children(|ui| {
            ui.text(if loading {
                crate::i18n::tr("s0452")
            } else {
                status.clone()
            })
            .text_sm()
            .muted();
        });

        let bg = ui.theme().background;
        let surface = ui.theme().surface;
        let muted = ui.theme().muted;
        let border = ui.theme().border;
        let foreground = ui.theme().foreground;
        let muted_fg = ui.theme().muted_foreground;
        let accent = ui.theme().accent;
        let danger = ui.theme().danger;
        let title_font = Font::ui(12.0).bold();
        let text_font = Font::ui(11.0);

        let resp = ui.scroll().w_fill().h_fill().children(|ui| {
            ui.canvas(canvas_w, canvas_h).paint(|p| {
                p.rect(cpui::Rect::new(0.0, 0.0, canvas_w, canvas_h), bg);
                // Foreign-key edges first so they pass behind the table cards.
                for rel in &relations {
                    if !shown_names.contains(&rel.from_table)
                        || !shown_names.contains(&rel.to_table)
                    {
                        continue;
                    }
                    let (Some((fx, fy)), Some((tx, ty)), Some(from), Some(to)) = (
                        positions.get(&rel.from_table),
                        positions.get(&rel.to_table),
                        by_name.get(&rel.from_table),
                        by_name.get(&rel.to_table),
                    ) else {
                        continue;
                    };
                    let fy_row = column_row(from, &rel.from_column).unwrap_or(0);
                    let ty_row = column_row(to, &rel.to_column).unwrap_or(0);
                    let start = (
                        (fx + CARD_W) * zoom,
                        (fy + HEADER_H + fy_row as f32 * ROW_H + ROW_H * 0.5) * zoom,
                    );
                    let end = (
                        tx * zoom,
                        (ty + HEADER_H + ty_row as f32 * ROW_H + ROW_H * 0.5) * zoom,
                    );
                    let mid_x = (start.0 + end.0) * 0.5;
                    let line_color = if selected.as_deref() == Some(&rel.from_table)
                        || selected.as_deref() == Some(&rel.to_table)
                    {
                        accent
                    } else {
                        border
                    };
                    p.line(start, (mid_x, start.1), 1.5, line_color);
                    p.line((mid_x, start.1), (mid_x, end.1), 1.5, line_color);
                    p.line((mid_x, end.1), end, 1.5, line_color);
                    p.circle(end, 3.5 * zoom, 1.5, accent);
                }
                // Table cards.
                for t in &shown {
                    let Some(&(x, y)) = positions.get(&t.name) else {
                        continue;
                    };
                    let x = x * zoom;
                    let y = y * zoom;
                    let w = CARD_W * zoom;
                    let h = card_height(t.columns.len()) * zoom;
                    let is_selected = selected.as_deref() == Some(t.name.as_str());
                    p.rounded(cpui::Rect::new(x, y, w, h), 6.0 * zoom, surface);
                    p.rect(cpui::Rect::new(x, y, w, HEADER_H * zoom), muted);
                    p.rect(
                        cpui::Rect::new(x, y, w, 1.0),
                        if is_selected { accent } else { border },
                    );
                    p.rect(
                        cpui::Rect::new(x, y + h - 1.0, w, 1.0),
                        if is_selected { accent } else { border },
                    );
                    p.rect(
                        cpui::Rect::new(x, y, 1.0, h),
                        if is_selected { accent } else { border },
                    );
                    p.rect(
                        cpui::Rect::new(x + w - 1.0, y, 1.0, h),
                        if is_selected { accent } else { border },
                    );
                    p.text(
                        title_font,
                        (x + 8.0 * zoom, y + 6.0 * zoom),
                        &t.name,
                        foreground,
                    );
                    for (i, c) in t.columns.iter().enumerate() {
                        let cy = y + (HEADER_H + i as f32 * ROW_H + 3.0) * zoom;
                        if c.primary_key {
                            p.text(text_font, (x + 8.0 * zoom, cy), "PK", accent);
                        }
                        p.text(
                            text_font,
                            (x + (if c.primary_key { 32.0 } else { 8.0 }) * zoom, cy),
                            &c.name,
                            if c.primary_key { foreground } else { muted_fg },
                        );
                        let label_w = p.measure(text_font, &c.name);
                        let start_x =
                            x + (if c.primary_key { 34.0 } else { 10.0 }) * zoom + label_w;
                        let type_label = if c.nullable {
                            c.type_name.clone()
                        } else {
                            format!("{} NOT NULL", c.type_name)
                        };
                        p.text(text_font, (start_x + 6.0, cy), type_label, danger);
                    }
                }
            })
        });

        // Click / drag handling based on the canvas rect and global pointer position.
        let local = ui.pointer().map(|(px, py)| {
            let r = resp.rect();
            ((px - r.x) / zoom, (py - r.y) / zoom)
        });
        let hit = local.and_then(|(x, y)| {
            for t in &shown {
                if let Some(&(tx, ty)) = positions.get(&t.name)
                    && x >= tx
                    && x <= tx + CARD_W
                    && y >= ty
                    && y <= ty + card_height(t.columns.len())
                {
                    return Some(t.name.clone());
                }
            }
            None
        });
        if resp.pressed() {
            if let Some((x, y)) = local {
                if dragging.is_none() {
                    if let Some(name) = hit {
                        dragging = Some(name.clone());
                        selected = Some(name);
                        last_pointer = Some((x, y));
                    }
                } else if let (Some(name), Some((lx, ly))) = (&dragging, last_pointer) {
                    if let Some(pos) = positions.get_mut(name) {
                        pos.0 += x - lx;
                        pos.1 += y - ly;
                    }
                    last_pointer = Some((x, y));
                }
            }
        } else {
            dragging = None;
            last_pointer = None;
        }
    });

    if let Some(tab) = wb.tabs.iter_mut().find(|t| t.id == tab_id)
        && let TabKind::ErDiagram(ref mut d) = tab.kind
    {
        d.filter = filter;
        d.zoom = zoom;
        d.selected = selected;
        d.positions = positions;
        d.dragging = dragging;
        d.last_pointer = last_pointer;
    }
    if refresh || relayout {
        if let Some(tab) = wb.tabs.iter_mut().find(|t| t.id == tab_id)
            && let TabKind::ErDiagram(ref mut d) = tab.kind
            && relayout
        {
            d.positions = layout_positions(&ErModel {
                tables: d.tables.clone(),
                relations: d.relations.clone(),
            });
        }
        if refresh {
            wb.send_er_model(tab_id);
        }
    }
    if let Some(node) = open_data {
        wb.open_data_tab(&node);
    }
    if let Some(node) = open_structure {
        wb.open_structure_tab(&node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::protocol::{ErColumn, ErRelation};

    #[test]
    fn layers_referenced_tables_before_referencing_tables() {
        let model = ErModel {
            tables: ["ORDERS", "USERS", "AUDIT"]
                .iter()
                .map(|n| ErTable {
                    name: n.to_string(),
                    columns: vec![ErColumn {
                        name: "ID".into(),
                        primary_key: true,
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .collect(),
            relations: vec![
                ErRelation {
                    from_table: "ORDERS".into(),
                    from_column: "USER_ID".into(),
                    to_table: "USERS".into(),
                    to_column: "ID".into(),
                    ..Default::default()
                },
                ErRelation {
                    from_table: "AUDIT".into(),
                    from_column: "ORDER_ID".into(),
                    to_table: "ORDERS".into(),
                    to_column: "ID".into(),
                    ..Default::default()
                },
            ],
        };
        let pos = layout_positions(&model);
        assert!(pos["USERS"].0 < pos["ORDERS"].0);
        assert!(pos["ORDERS"].0 < pos["AUDIT"].0);
        assert_eq!(card_height(3), HEADER_H + 3.0 * ROW_H + PAD);
    }
}
