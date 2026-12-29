use cpui::{IconName, SortDirection, TableColumn, Ui};

use crate::app::Workbench;
use crate::bridge::protocol::TableStat;
use crate::model::{DbNode, NodeKind, ObjectBrowserTab, TabKind};

fn format_rows(rows: Option<i64>) -> String {
    match rows {
        Some(n) => n.to_string(),
        None => "—".into(),
    }
}

fn format_size(size: Option<i64>) -> String {
    match size {
        None => "—".into(),
        Some(n) if n < 1024 => format!("{n} B"),
        Some(n) if n < 1024 * 1024 => format!("{:.1} KB", n as f64 / 1024.0),
        Some(n) if n < 1024 * 1024 * 1024 => format!("{:.1} MB", n as f64 / (1024.0 * 1024.0)),
        Some(n) => format!("{:.2} GB", n as f64 / (1024.0 * 1024.0 * 1024.0)),
    }
}

fn visible_items(tab: &ObjectBrowserTab) -> Vec<TableStat> {
    let keyword = tab.filter.trim().to_ascii_lowercase();
    let mut items: Vec<TableStat> = tab
        .items
        .iter()
        .filter(|i| {
            keyword.is_empty()
                || i.name.to_ascii_lowercase().contains(&keyword)
                || i.remark.to_ascii_lowercase().contains(&keyword)
        })
        .cloned()
        .collect();
    let desc = tab
        .sort
        .as_ref()
        .is_some_and(|s| s.direction == SortDirection::Descending);
    let col = tab.sort.as_ref().map(|s| s.column).unwrap_or(0);
    items.sort_by(|a, b| {
        let ord = match col {
            0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            1 => a
                .object_type
                .to_lowercase()
                .cmp(&b.object_type.to_lowercase()),
            2 => a.rows.cmp(&b.rows),
            3 => a.remark.to_lowercase().cmp(&b.remark.to_lowercase()),
            4 => a.size.cmp(&b.size),
            _ => std::cmp::Ordering::Equal,
        };
        if desc { ord.reverse() } else { ord }
    });
    items
}

fn node_for_tab(tab: &ObjectBrowserTab) -> DbNode {
    DbNode {
        id: format!(
            "browse:{}:{}",
            tab.schema
                .as_deref()
                .or(tab.catalog.as_deref())
                .unwrap_or(""),
            ""
        ),
        label: tab
            .schema
            .clone()
            .or_else(|| tab.catalog.clone())
            .unwrap_or_default(),
        kind: NodeKind::Schema,
        conn_id: tab.conn_id.clone(),
        catalog: tab.catalog.clone(),
        schema: tab.schema.clone(),
        name: String::new(),
        object_type: "SCHEMA".into(),
        children_loaded: true,
        children: Vec::new(),
    }
}

fn node_for(stat: &TableStat, tab: &ObjectBrowserTab) -> DbNode {
    let kind = if stat.is_view() {
        NodeKind::View
    } else {
        NodeKind::Table
    };
    DbNode {
        id: format!("browse:{}:{}", stat.object_type, stat.name),
        label: stat.name.clone(),
        kind,
        conn_id: tab.conn_id.clone(),
        catalog: tab.catalog.clone(),
        schema: tab.schema.clone(),
        name: stat.name.clone(),
        object_type: stat.object_type.clone(),
        children_loaded: true,
        children: Vec::new(),
    }
}

pub fn render(wb: &mut Workbench, tab_id: usize, ui: &mut Ui<'_>) {
    let Some(tab) = wb.tabs.iter().find(|t| t.id == tab_id) else {
        return;
    };
    let TabKind::ObjectBrowser(b) = &tab.kind else {
        return;
    };
    let scope = b.schema.as_deref().or(b.catalog.as_deref()).unwrap_or("");
    let status = b.status.clone();
    let visible = visible_items(b);
    let mut filter = b.filter.clone();
    let mut sort = b.sort;
    let mut selected = b.selected;
    let mut widths = b.column_widths.clone();
    let mut refresh = false;
    let mut open_data = None;
    let mut open_structure = None;
    let mut edit_structure = None;
    let mut delete_table = None;
    let mut open_er = None;

    ui.column().w_fill().h_fill().gap(6).children(|ui| {
        ui.row()
            .w_fill()
            .gap(8)
            .px(8)
            .py(4)
            .items_center()
            .children(|ui| {
                ui.text(crate::i18n::tr_args("s0972", &[("scope", &(scope))]))
                    .font_bold();
                ui.spacer();
                ui.text_input(&mut filter)
                    .placeholder(crate::i18n::tr("s0525"))
                    .w(220);
                if ui
                    .button(crate::i18n::tr("s0526"))
                    .icon(IconName::Layers)
                    .small()
                    .clicked()
                {
                    open_er = Some(node_for_tab(b));
                }
                if ui
                    .button(crate::i18n::tr("s0323"))
                    .icon(IconName::Refresh)
                    .small()
                    .clicked()
                {
                    refresh = true;
                }
                if let Some(idx) = selected.and_then(|i| visible.get(i)) {
                    if ui
                        .button(crate::i18n::tr("s0449"))
                        .icon(IconName::Table)
                        .small()
                        .clicked()
                    {
                        open_data = Some(node_for(idx, b));
                    }
                    if ui
                        .button(crate::i18n::tr("s0450"))
                        .icon(IconName::Layers)
                        .small()
                        .clicked()
                    {
                        open_structure = Some(node_for(idx, b));
                    }
                }
            });
        ui.row().w_fill().gap(8).px(8).children(|ui| {
            ui.text(&status).text_sm().muted();
            ui.spacer();
            ui.text(crate::i18n::tr("s0527")).text_sm().muted();
        });

        let i18n_col_s0245 = crate::i18n::tr("s0245");
        let i18n_col_s0528 = crate::i18n::tr("s0528");
        let i18n_col_s0529 = crate::i18n::tr("s0529");
        let i18n_col_s0530 = crate::i18n::tr("s0530");
        let i18n_col_s0531 = crate::i18n::tr("s0531");
        let cols = [
            TableColumn::new(&i18n_col_s0245)
                .sortable()
                .resizable()
                .w(220),
            TableColumn::new(&i18n_col_s0528).sortable().w(110),
            TableColumn::new(&i18n_col_s0529).sortable().w(120),
            TableColumn::new(&i18n_col_s0530)
                .sortable()
                .resizable()
                .w_fill(),
            TableColumn::new(&i18n_col_s0531).sortable().w(120),
        ];
        let table = ui
            .table(&cols, visible.len())
            .h_fill()
            .row_height(crate::ui::GRID_ROW_HEIGHT)
            .scrollbar_gutter()
            .column_widths(&mut widths)
            .selected(&mut selected)
            .sort(&mut sort)
            .show(|row, i| {
                let Some(item) = visible.get(i) else { return };
                let vals = [
                    item.name.clone(),
                    if item.is_view() {
                        crate::i18n::tr("s0022")
                    } else {
                        crate::i18n::tr("s0023")
                    }
                    .to_string(),
                    format_rows(item.rows),
                    item.remark.replace('\n', " "),
                    format_size(item.size),
                ];
                let last = vals.len() - 1;
                for (col, val) in vals.iter().enumerate() {
                    crate::ui::grid_cell(row, col == last, |ui| {
                        ui.text(val).text_sm();
                    });
                }
            });
        ui.context_menu(&table.response()).children(|ui| {
            let Some(stat) = selected.and_then(|i| visible.get(i)) else {
                return;
            };
            let node = node_for(stat, b);
            if ui
                .menu_item(crate::i18n::tr("s0449"))
                .icon(IconName::Table)
                .clicked()
            {
                open_data = Some(node.clone());
            }
            if stat.is_view() {
                if ui
                    .menu_item(crate::i18n::tr("s0532"))
                    .icon(IconName::Layers)
                    .clicked()
                {
                    open_structure = Some(node.clone());
                }
            } else if ui
                .menu_item(crate::i18n::tr("s0533"))
                .icon(IconName::Edit)
                .clicked()
            {
                edit_structure = Some(node.clone());
            }
            let label = if stat.is_view() {
                crate::i18n::tr("s0534")
            } else {
                crate::i18n::tr("s0535")
            };
            if ui.menu_item(label).icon(IconName::Trash).danger().clicked() {
                delete_table = Some(node);
            }
        });
        if let Some(i) = table.activated()
            && let Some(stat) = visible.get(i)
        {
            open_data = Some(node_for(stat, b));
        }
    });

    if let Some(tab) = wb.tabs.iter_mut().find(|t| t.id == tab_id)
        && let TabKind::ObjectBrowser(ref mut b) = tab.kind
    {
        b.filter = filter;
        b.sort = sort;
        b.selected = selected;
        b.column_widths = widths;
    }
    if refresh {
        wb.send_object_browser(tab_id);
    }
    if let Some(node) = open_data {
        wb.open_data_tab(&node);
    }
    if let Some(node) = open_structure {
        wb.open_structure_tab(&node);
    }
    if let Some(node) = edit_structure {
        wb.edit_structure_tab(&node);
    }
    if let Some(node) = delete_table {
        wb.delete_table = Some(node);
    }
    if let Some(node) = open_er {
        wb.open_er_diagram(&node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::Sort;
    use serde_json::json;

    #[test]
    fn formats_estimates() {
        assert_eq!(format_rows(None), "—");
        assert_eq!(format_rows(Some(1234)), "1234");
        assert_eq!(format_size(None), "—");
        assert_eq!(format_size(Some(512)), "512 B");
        assert_eq!(format_size(Some(2048)), "2.0 KB");
        assert_eq!(format_size(Some(1024 * 1024 * 3)), "3.0 MB");
    }

    #[test]
    fn filters_and_sorts_items() {
        let tab = ObjectBrowserTab {
            items: vec![
                TableStat {
                    name: "alpha".into(),
                    object_type: "TABLE".into(),
                    rows: Some(10),
                    size: Some(100),
                    remark: "用户表".into(),
                },
                TableStat {
                    name: "beta".into(),
                    object_type: "VIEW".into(),
                    rows: None,
                    size: None,
                    remark: String::new(),
                },
                TableStat {
                    name: "gamma".into(),
                    object_type: "TABLE".into(),
                    rows: Some(50),
                    size: Some(500),
                    remark: "订单表".into(),
                },
            ],
            filter: "表".into(),
            sort: Some(Sort {
                column: 2,
                direction: SortDirection::Descending,
            }),
            ..Default::default()
        };
        let visible = visible_items(&tab);
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].name, "gamma");
        assert_eq!(visible[1].name, "alpha");
    }

    #[test]
    fn parses_camel_case_table_stat() {
        let stat: TableStat = serde_json::from_value(json!({
            "name": "t1", "type": "VIEW", "rows": null, "size": null, "remark": "备注"
        }))
        .unwrap();
        assert!(stat.is_view());
        assert_eq!(stat.rows, None);
        assert_eq!(stat.remark, "备注");
    }
}
