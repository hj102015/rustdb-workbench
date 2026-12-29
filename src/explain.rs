//! Execution plan parsing and tidy tree layout for the SQL editor result pane.
//!
//! The JDBC bridge returns `EXPLAIN` output as a normal `QueryResult` table. Dialects
//! differ widely (PostgreSQL arrow tree, MySQL tabular, Oracle PLAN_TABLE), so the
//! parser normalizes all of them into a flat list of `PlanNode` records with parent
//! links, which the CPUI canvas renders as a tree.

use std::collections::{BTreeMap, BTreeSet};

use crate::bridge::protocol::QueryResult;

pub const NODE_W: f32 = 232.0;
pub const NODE_H: f32 = 56.0;
pub const NODE_GAP_X: f32 = 24.0;
pub const NODE_GAP_Y: f32 = 46.0;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanNode {
    pub id: usize,
    pub parent: Option<usize>,
    pub depth: usize,
    pub label: String,
    pub detail: String,
    pub cost: String,
    pub rows: String,
}

struct Builder {
    nodes: Vec<PlanNode>,
    stack: Vec<(usize, usize)>, // (depth, node id)
}

impl Builder {
    fn new() -> Self {
        Self {
            nodes: Vec::new(),
            stack: Vec::new(),
        }
    }

    fn push(
        &mut self,
        depth: usize,
        label: String,
        detail: String,
        cost: String,
        rows: String,
    ) -> usize {
        while self.stack.last().map(|(d, _)| *d >= depth).unwrap_or(false) {
            self.stack.pop();
        }
        let parent = self.stack.last().map(|(_, id)| *id);
        let id = self.nodes.len();
        self.nodes.push(PlanNode {
            id,
            parent,
            depth,
            label,
            detail,
            cost,
            rows,
        });
        self.stack.push((depth, id));
        id
    }

    fn append_detail(&mut self, id: usize, text: &str) {
        if let Some(node) = self.nodes.get_mut(id) {
            if !node.detail.is_empty() {
                node.detail.push_str(" · ");
            }
            node.detail.push_str(text);
        }
    }
}

/// Converts a `QueryResult` returned by the bridge `explain` command into plan nodes.
pub fn parse_plan(result: &QueryResult) -> Vec<PlanNode> {
    let Some(block) = result.first_grid() else {
        return Vec::new();
    };
    let headers: Vec<String> = block
        .columns
        .iter()
        .map(|c| c.name.to_ascii_lowercase())
        .collect();
    let rows: Vec<Vec<String>> = block
        .rows
        .iter()
        .map(|r| r.iter().map(|c| c.clone().unwrap_or_default()).collect())
        .collect();

    if let Some(n) = oracle_operation_col(&headers) {
        return parse_oracle(&rows, Some(n), &headers);
    }
    if looks_like_oracle_pipe(&rows) {
        return parse_oracle(&rows, None, &headers);
    }
    if is_mysql_tabular(&headers) {
        return parse_mysql(&rows, &headers);
    }
    parse_indented(&rows)
}

fn looks_like_oracle_pipe(rows: &[Vec<String>]) -> bool {
    rows.iter().flatten().any(|c| {
        let upper = c.to_ascii_uppercase();
        upper.contains('|') && (upper.contains("OPERATION") || upper.contains("SELECT STATEMENT"))
    })
}

fn oracle_operation_col(headers: &[String]) -> Option<usize> {
    let has_id = headers
        .iter()
        .position(|h| h == "id" || h == "plan_table_output" || h == "operation");
    let op = headers.iter().position(|h| h == "operation")?;
    if op > 0 && has_id.is_some() {
        Some(op)
    } else {
        None
    }
}

fn header_idx(headers: &[String], needle: &str) -> Option<usize> {
    headers.iter().position(|h| h.contains(needle))
}

fn is_mysql_tabular(headers: &[String]) -> bool {
    headers.iter().any(|h| h == "select_type")
        && headers.iter().any(|h| h == "table")
        && headers.iter().any(|h| h == "id")
}

/// PostgreSQL / generic indentation tree: `->  Seq Scan on ... (cost=.. rows=..)`.
/// Also accepts single-column `QUERY PLAN` results from Oracle-like text dumps.
fn parse_indented(rows: &[Vec<String>]) -> Vec<PlanNode> {
    let mut b = Builder::new();
    let mut last = None;
    let text_col = 0;
    for row in rows {
        let Some(text) = row.get(text_col) else {
            continue;
        };
        let line = text.trim_end();
        if line.trim().is_empty() {
            continue;
        }
        let leading = line.len() - line.trim_start_matches(' ').len();
        let body = line.trim_start();
        if body.starts_with('|') && body.ends_with('|') {
            // Oracle pipe rows without distinct columns.
            let cells: Vec<String> = body
                .trim_matches('|')
                .split('|')
                .map(|s| s.trim().to_string())
                .collect();
            let op = cells.get(1).map(|s| s.as_str()).unwrap_or("");
            let depth = (op.len() - op.trim_start_matches(' ').len()) / 2;
            let label = op.trim();
            if label.is_empty() || label.eq_ignore_ascii_case("operation") {
                continue;
            }
            let cost = cells
                .get(cells.len().saturating_sub(2))
                .cloned()
                .unwrap_or_default();
            let rows = cells
                .get(cells.len().saturating_sub(3))
                .cloned()
                .unwrap_or_default();
            last = Some(b.push(depth, label.to_string(), String::new(), cost, rows));
            continue;
        }
        let is_arrow = body.starts_with("->");
        let body = if is_arrow {
            body.trim_start_matches("->").trim_start()
        } else {
            body
        };
        let depth = leading / 2;
        let (label, cost, rows_text) = split_cost_rows(body);
        if label.is_empty() {
            continue;
        }
        if is_arrow || body.contains("(cost=") || leading == 0 || last.is_none() {
            last = Some(b.push(depth, label, String::new(), cost, rows_text));
        } else if let Some(id) = last {
            // Predicate / detail lines such as `Filter: (id > 1)` belong to the parent node.
            b.append_detail(id, format!("{label} {cost} {rows_text}").trim());
        }
    }
    b.nodes
}

fn split_cost_rows(text: &str) -> (String, String, String) {
    if let Some(pos) = text.find("(cost=") {
        let (label, rest) = text.split_at(pos);
        let mut rows = String::new();
        if let Some(start) = rest.find("rows=") {
            let tail = &rest[start + 5..];
            let end = tail
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(tail.len());
            rows = tail[..end].to_string();
        }
        let cost = if let Some(end) = rest.find(" width=") {
            let raw = rest[..end].trim_start_matches("(cost=");
            raw.split(" rows=")
                .next()
                .unwrap_or(raw)
                .split("..")
                .last()
                .unwrap_or(raw)
                .to_string()
        } else {
            rest.trim_start_matches("(cost=")
                .split(" rows=")
                .next()
                .unwrap_or("")
                .to_string()
        };
        return (label.trim().to_string(), cost, rows);
    }
    (text.trim().to_string(), String::new(), String::new())
}

/// Oracle `DBMS_XPLAN.DISPLAY()` output: pipe-delimited rows plus `Id - predicate` lines.
fn parse_oracle(rows: &[Vec<String>], op_col: Option<usize>, headers: &[String]) -> Vec<PlanNode> {
    let mut b = Builder::new();
    let mut by_id: BTreeMap<usize, usize> = BTreeMap::new();
    let mut op_col = op_col.unwrap_or(1);
    let mut cost_col = header_idx(headers, "cost");
    let mut rows_col = header_idx(headers, "rows");
    // When the whole PLAN_TABLE_OUTPUT is one text column, derive column positions
    // from the pipe-separated header line.
    for row in rows {
        if row.len() != 1 || !row[0].contains('|') {
            continue;
        }
        let cells: Vec<String> = row[0]
            .trim()
            .trim_matches('|')
            .split('|')
            .map(|s| s.trim().to_ascii_lowercase())
            .collect();
        if cells.iter().any(|c| c == "operation") {
            op_col = cells
                .iter()
                .position(|c| c == "operation")
                .unwrap_or(op_col);
            cost_col = cells.iter().position(|c| c.contains("cost"));
            rows_col = cells.iter().position(|c| c == "rows");
            break;
        }
    }
    for row in rows {
        let text = if row.len() == 1 {
            row[0].clone()
        } else {
            row.join(" | ")
        };
        let line = text.trim_end();
        if line.trim().is_empty() {
            continue;
        }
        if line.trim_start().starts_with("|") {
            let cells: Vec<String> = if row.len() == 1 {
                line.trim()
                    .trim_matches('|')
                    .split('|')
                    .map(|s| s.to_string())
                    .collect()
            } else {
                row.clone()
            };
            let Some(op_raw) = cells.get(op_col) else {
                continue;
            };
            let op = op_raw.trim();
            if op.eq_ignore_ascii_case("operation") || op.is_empty() {
                continue;
            }
            let depth = (op_raw.len() - op_raw.trim_start_matches(' ').len()) / 2;
            let id = cells.first().and_then(|s| s.trim().parse::<usize>().ok());
            let cost = cost_col
                .and_then(|i| cells.get(i))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let rows = rows_col
                .and_then(|i| cells.get(i))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let node_id = b.push(depth, op.to_string(), String::new(), cost, rows);
            if let Some(oracle_id) = id {
                by_id.insert(oracle_id, node_id);
            }
        } else if let Some(dash) = line.find(" - ") {
            let oracle_id = line[..dash].trim().parse::<usize>().ok();
            if let Some(&node_id) = oracle_id.and_then(|i| by_id.get(&i)) {
                b.append_detail(node_id, line[dash + 3..].trim());
            }
        }
    }
    b.nodes
}

/// MySQL tabular EXPLAIN: each row is a table access; higher `id` subqueries execute first
/// and appear as children of the nearest lower `id` group.
fn parse_mysql(rows: &[Vec<String>], headers: &[String]) -> Vec<PlanNode> {
    let mut b = Builder::new();
    let id_col = header_idx(headers, "id").unwrap_or(0);
    let select_col = header_idx(headers, "select_type").unwrap_or(1);
    let table_col = header_idx(headers, "table").unwrap_or(2);
    let type_col = header_idx(headers, "type");
    let key_col = header_idx(headers, "key");
    let rows_col = header_idx(headers, "rows");
    let extra_col = header_idx(headers, "extra");
    let mut by_id: BTreeMap<i64, usize> = BTreeMap::new();
    let mut last_id = 0i64;
    let mut last_parent = None;
    for row in rows {
        let cell = |idx: Option<usize>| idx.and_then(|i| row.get(i)).cloned().unwrap_or_default();
        let qid = cell(Some(id_col)).trim().parse::<i64>().unwrap_or(1);
        let select_type = cell(Some(select_col));
        let table = cell(Some(table_col));
        let label = if table.trim().is_empty() {
            "<derived>".to_string()
        } else {
            table.trim().to_string()
        };
        let mut detail = vec![select_type.trim().to_string()];
        if let Some(t) = type_col
            .and_then(|i| row.get(i))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            detail.push(format!("type={t}"));
        }
        if let Some(k) = key_col
            .and_then(|i| row.get(i))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            detail.push(format!("key={k}"));
        }
        if let Some(e) = extra_col
            .and_then(|i| row.get(i))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            detail.push(e.to_string());
        }
        let rows_text = rows_col
            .and_then(|i| row.get(i))
            .cloned()
            .unwrap_or_default();
        let parent = if by_id.is_empty() {
            None
        } else if let Some(&existing) = by_id.get(&qid) {
            // Same query block: sibling of the earlier row.
            b.nodes[existing].parent
        } else {
            // A new (usually nested) query block: attach to the nearest lower id.
            let parent_id = by_id.range(..qid).next_back().map(|(_, &id)| id);
            if parent_id.is_none() {
                last_parent
            } else {
                parent_id
            }
        };
        let depth = parent.map(|p| b.nodes[p].depth + 1).unwrap_or(0);
        let node_id = b.push(depth, label, detail.join(" · "), String::new(), rows_text);
        by_id.insert(qid, node_id);
        last_id = qid;
        if parent.is_none() {
            last_parent = Some(node_id);
        }
    }
    let _ = last_id;
    b.nodes
}

/// Computes left-to-right, top-down positions for plan nodes keyed by `PlanNode::id`.
pub fn layout_plan(nodes: &[PlanNode]) -> BTreeMap<usize, (f32, f32)> {
    let mut children: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut roots = Vec::new();
    for n in nodes {
        match n.parent {
            Some(p) => children.entry(p).or_default().push(n.id),
            None => roots.push(n.id),
        }
    }
    let mut widths: BTreeMap<usize, f32> = BTreeMap::new();
    fn subtree_width(
        id: usize,
        children: &BTreeMap<usize, Vec<usize>>,
        widths: &mut BTreeMap<usize, f32>,
    ) -> f32 {
        let kids = children.get(&id).cloned().unwrap_or_default();
        let w = if kids.is_empty() {
            NODE_W
        } else {
            let sum: f32 = kids
                .iter()
                .map(|&k| subtree_width(k, children, widths))
                .sum();
            (NODE_W).max(sum + NODE_GAP_X * (kids.len() - 1) as f32)
        };
        widths.insert(id, w);
        w
    }
    let mut row_height: BTreeMap<usize, f32> = BTreeMap::new();
    for n in nodes {
        let h = NODE_H.max(node_height(n));
        row_height
            .entry(n.depth)
            .and_modify(|v| *v = v.max(h))
            .or_insert(h);
    }
    let mut y_by_depth: BTreeMap<usize, f32> = BTreeMap::new();
    let mut y = 24.0;
    for depth in 0..=nodes.iter().map(|n| n.depth).max().unwrap_or(0) {
        y_by_depth.insert(depth, y);
        y += row_height.get(&depth).copied().unwrap_or(NODE_H) + NODE_GAP_Y;
    }
    let mut out = BTreeMap::new();
    let mut x = 24.0;
    for root in roots {
        let w = subtree_width(root, &children, &mut widths);
        place(root, x, nodes, &widths, &children, &y_by_depth, &mut out);
        x += w + NODE_GAP_X * 2.0;
    }
    out
}

fn place(
    id: usize,
    left: f32,
    nodes: &[PlanNode],
    widths: &BTreeMap<usize, f32>,
    children: &BTreeMap<usize, Vec<usize>>,
    y_by_depth: &BTreeMap<usize, f32>,
    out: &mut BTreeMap<usize, (f32, f32)>,
) {
    let Some(node) = nodes.get(id) else { return };
    let Some(&y) = y_by_depth.get(&node.depth) else {
        return;
    };
    let w = widths.get(&id).copied().unwrap_or(NODE_W);
    out.insert(id, (left + (w - NODE_W) * 0.5, y));
    let kids = children.get(&id).cloned().unwrap_or_default();
    if kids.is_empty() {
        return;
    }
    let total: f32 = kids.iter().fold(0.0f32, |acc, &k| {
        acc + widths.get(&k).copied().unwrap_or(NODE_W)
    }) + NODE_GAP_X * (kids.len() - 1) as f32;
    let mut cx = left + (w - total) * 0.5;
    for kid in kids {
        let kw = widths.get(&kid).copied().unwrap_or(NODE_W);
        place(kid, cx, nodes, widths, children, y_by_depth, out);
        cx += kw + NODE_GAP_X;
    }
}

pub fn node_height(node: &PlanNode) -> f32 {
    let mut h = NODE_H;
    if node.cost.is_empty() && node.rows.is_empty() {
        h -= 15.0;
    }
    if !node.detail.is_empty() {
        h += (node.detail.chars().count() as f32 / 58.0).ceil().min(3.0) * 14.0;
    }
    h
}

/// Filters nodes to those matching `key` plus their ancestors, so edges stay connected.
pub fn matching_nodes(nodes: &[PlanNode], filter: &str) -> BTreeSet<usize> {
    let key = filter.trim().to_ascii_lowercase();
    let mut out = BTreeSet::new();
    if key.is_empty() {
        return nodes.iter().map(|n| n.id).collect();
    }
    for n in nodes {
        let hay = format!("{} {} {} {}", n.label, n.detail, n.cost, n.rows).to_ascii_lowercase();
        if hay.contains(&key) {
            let mut cur = Some(n.id);
            while let Some(id) = cur {
                if !out.insert(id) {
                    break;
                }
                cur = nodes.get(id).and_then(|x| x.parent);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::protocol::{ColumnMeta, ResultSetBlock};

    fn result(columns: &[&str], rows: &[&[&str]]) -> QueryResult {
        QueryResult {
            statements: vec![ResultSetBlock {
                columns: columns
                    .iter()
                    .map(|c| ColumnMeta {
                        name: c.to_string(),
                        ..Default::default()
                    })
                    .collect(),
                rows: rows
                    .iter()
                    .map(|r| r.iter().map(|v| Some(v.to_string())).collect())
                    .collect(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn parses_postgres_arrow_tree_with_cost_and_predicate() {
        let res = result(
            &["QUERY PLAN"],
            &[
                &["Nested Loop  (cost=0.29..25.55 rows=10 width=64)"],
                &["  ->  Seq Scan on users  (cost=0.00..12.25 rows=10 width=36)"],
                &["        Filter: (id > 1)"],
                &[
                    "  ->  Index Scan using orders_uidx on orders  (cost=0.29..1.30 rows=1 width=28)",
                ],
            ],
        );
        let nodes = parse_plan(&res);
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[0].label, "Nested Loop");
        assert_eq!(nodes[0].cost, "25.55");
        assert_eq!(nodes[0].rows, "10");
        assert_eq!(nodes[1].label, "Seq Scan on users");
        assert_eq!(nodes[1].parent, Some(0));
        assert!(nodes[1].detail.contains("Filter: (id > 1)"));
        assert_eq!(nodes[2].parent, Some(0));
        let pos = layout_plan(&nodes);
        assert!(pos[&1].1 > pos[&0].1);
        assert!(pos[&2].0 > pos[&1].0);
    }

    #[test]
    fn parses_mysql_tabular_explain() {
        let res = result(
            &["id", "select_type", "table", "type", "key", "rows", "Extra"],
            &[
                &["1", "SIMPLE", "users", "ALL", "", "10", "Using where"],
                &["2", "SUBQUERY", "orders", "ref", "idx_user", "3", ""],
            ],
        );
        let nodes = parse_plan(&res);
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].label, "users");
        assert_eq!(nodes[0].rows, "10");
        assert!(nodes[0].detail.contains("Using where"));
        assert_eq!(nodes[1].label, "orders");
        assert_eq!(nodes[1].parent, Some(0));
        assert!(nodes[1].detail.contains("key=idx_user"));
    }

    #[test]
    fn parses_oracle_plan_table_output_and_predicates() {
        let res = result(
            &["PLAN_TABLE_OUTPUT"],
            &[
                &["| Id  | Operation          | Name  | Rows  | Cost (%CPU)|"],
                &["|   0 | SELECT STATEMENT   |       |     5 |     3   (0)|"],
                &["|   1 |  TABLE ACCESS FULL | USERS |     5 |     3   (0)|"],
                &["   1 - filter(\"ID\">1)"],
            ],
        );
        let nodes = parse_plan(&res);
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].label, "SELECT STATEMENT");
        assert_eq!(nodes[1].label, "TABLE ACCESS FULL");
        assert_eq!(nodes[1].parent, Some(0));
        assert!(nodes[1].detail.contains("filter(\"ID\">1)"));
    }

    #[test]
    fn filter_keeps_ancestors_for_connected_edges() {
        let res = result(
            &["QUERY PLAN"],
            &[
                &["Hash Join  (cost=1.00..9.00 rows=5 width=32)"],
                &["  ->  Seq Scan on users  (cost=0.00..2.00 rows=5 width=16)"],
                &["  ->  Seq Scan on orders  (cost=0.00..3.00 rows=7 width=16)"],
            ],
        );
        let nodes = parse_plan(&res);
        let shown = matching_nodes(&nodes, "orders");
        assert!(shown.contains(&0));
        assert!(shown.contains(&2));
        assert!(!shown.contains(&1));
    }
}
