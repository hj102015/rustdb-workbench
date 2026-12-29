//! Graphical execution-plan renderer (CPUI canvas) for the SQL editor result pane.

use std::collections::{BTreeMap, BTreeSet};

use cpui::{Font, Ui};

use crate::bridge::protocol::QueryResult;
use crate::explain::{self, PlanNode};

pub fn render_plan(ui: &mut Ui<'_>, result: &QueryResult, filter: &str, zoom: &mut f32) {
    let nodes = explain::parse_plan(result);
    if nodes.is_empty() {
        ui.empty(crate::i18n::tr("s0538"))
            .description(crate::i18n::tr("s0539"));
        return;
    }
    let shown: BTreeSet<usize> = explain::matching_nodes(&nodes, filter);
    let positions = explain::layout_plan(&nodes);
    let max_x = shown
        .iter()
        .filter_map(|&id| positions.get(&id).map(|(x, _)| *x + explain::NODE_W))
        .fold(600.0, f32::max);
    let max_y = shown
        .iter()
        .filter_map(|&id| positions.get(&id).map(|(_, y)| *y + nodes[id].height()))
        .fold(300.0, f32::max);
    let canvas_w = (max_x + 40.0) * *zoom;
    let canvas_h = (max_y + 40.0) * *zoom;

    let bg = ui.theme().background;
    let surface = ui.theme().surface;
    let border = ui.theme().border;
    let foreground = ui.theme().foreground;
    let muted_fg = ui.theme().muted_foreground;
    let accent = ui.theme().accent;
    let title_font = Font::ui(12.0).bold();
    let text_font = Font::ui(10.5);
    let chip_font = Font::ui(10.0);

    let by_id: BTreeMap<usize, &PlanNode> = nodes.iter().map(|n| (n.id, n)).collect();

    ui.scroll().w_fill().h_fill().children(|ui| {
        ui.canvas(canvas_w, canvas_h).paint(|p| {
            p.rect(cpui::Rect::new(0.0, 0.0, canvas_w, canvas_h), bg);
            // Edges first so they pass behind the node cards.
            for node in &nodes {
                let Some(parent_id) = node.parent else {
                    continue;
                };
                if !shown.contains(&node.id) || !shown.contains(&parent_id) {
                    continue;
                }
                let (Some((px, py)), Some((cx, cy))) =
                    (positions.get(&parent_id), positions.get(&node.id))
                else {
                    continue;
                };
                let parent_h = by_id[&parent_id].height();
                let start = (
                    (px + explain::NODE_W * 0.5) * *zoom,
                    (py + parent_h) * *zoom,
                );
                let end = ((cx + explain::NODE_W * 0.5) * *zoom, cy * *zoom);
                let mid_y = (start.1 + end.1) * 0.5;
                p.line(start, (start.0, mid_y), 1.5, border);
                p.line((start.0, mid_y), (end.0, mid_y), 1.5, border);
                p.line((end.0, mid_y), end, 1.5, accent);
                p.circle(end, 3.0 * *zoom, 1.5, accent);
            }
            for node in &nodes {
                if !shown.contains(&node.id) {
                    continue;
                }
                let Some(&(x, y)) = positions.get(&node.id) else {
                    continue;
                };
                let x = x * *zoom;
                let y = y * *zoom;
                let w = explain::NODE_W * *zoom;
                let h = node.height() * *zoom;
                p.rounded(cpui::Rect::new(x, y, w, h), 6.0 * *zoom, surface);
                p.rect(cpui::Rect::new(x, y, w, 3.0 * *zoom), accent);
                p.rect(cpui::Rect::new(x, y, 1.0, h), border);
                p.rect(cpui::Rect::new(x + w - 1.0, y, 1.0, h), border);
                p.rect(cpui::Rect::new(x, y + h - 1.0, w, 1.0), border);
                p.text(
                    title_font,
                    (x + 9.0 * *zoom, y + 8.0 * *zoom),
                    truncate(&node.label, 30),
                    foreground,
                );
                let mut cy = y + 28.0 * *zoom;
                if !node.cost.is_empty() || !node.rows.is_empty() {
                    let mut meta = String::new();
                    if !node.cost.is_empty() {
                        meta.push_str(&format!("cost {} · ", node.cost));
                    }
                    if !node.rows.is_empty() {
                        meta.push_str(&format!("rows {}", node.rows));
                    }
                    p.text(chip_font, (x + 9.0 * *zoom, cy), &meta, accent);
                    cy += 15.0 * *zoom;
                }
                if !node.detail.is_empty() {
                    p.text(
                        text_font,
                        (x + 9.0 * *zoom, cy),
                        truncate(&node.detail, 58),
                        muted_fg,
                    );
                }
            }
        });
    });
}

fn truncate(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let prefix: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}…", prefix)
}

trait NodeHeight {
    fn height(&self) -> f32;
}
impl NodeHeight for PlanNode {
    fn height(&self) -> f32 {
        explain::node_height(self)
    }
}
