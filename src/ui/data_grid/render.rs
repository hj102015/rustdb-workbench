//! 数据页渲染：工具栏、筛选栏、表格与分页。

use super::sql::*;
use super::view::*;
use super::*;

use std::time::Instant;

pub fn render(wb: &mut Workbench, tab_id: usize, ui: &mut Ui<'_>) {
    let Some(tab) = wb.tabs.iter().find(|t| t.id == tab_id) else {
        return;
    };
    let TabKind::DataGrid(grid) = &tab.kind else {
        return;
    };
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
    let original_column_widths = column_widths.clone();
    let mut filter_open = grid.filter_open;
    let mut editor_open = grid.editor_open;
    let mut editing = grid.editing;
    let mut edit_cell = grid.edit_cell;
    let mut cell_input = grid.cell_input.clone();
    let mut drafts = grid.drafts.clone();
    let mut new_rows = grid.new_rows.clone();
    let mut insert_drafts = grid.insert_drafts.clone();
    let mut deleted_rows = grid.deleted_rows.clone();
    let mut deleted_history = grid.deleted_history.clone();
    let mut layout = grid.layout.clone();
    let mut filters = grid.filters.clone();
    let mut selected_rows = grid.selected_rows.clone();
    let mut view_options_open = grid.view_options_open;
    let mut column_filter_open = grid.column_filter_open;
    let mut column_search = grid.column_search.clone();
    let mut copy_format_idx = grid.copy_format_idx;
    let mut fk_jump_open = grid.fk_jump_open;
    let mut mass_update_open = grid.mass_update_open;
    let mut mass_update_column = grid.mass_update_column;
    let mut mass_update_value = grid.mass_update_value.clone();
    let foreign_keys = grid.foreign_keys.clone();
    let last_auto_refresh = grid.last_auto_refresh;
    let block = grid.result.as_ref().and_then(|r| r.first_grid()).cloned();
    let columns = block
        .as_ref()
        .map(|b| b.columns.clone())
        .unwrap_or_default();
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
    let mut layout_changed = false;
    let mut auto_reload = false;
    let full_name = match (&catalog, &schema) {
        (Some(c), Some(s)) => format!("{c}.{s}.{table}"),
        (None, Some(s)) => format!("{s}.{table}"),
        (Some(c), None) => format!("{c}.{table}"),
        (None, None) => table.clone(),
    };
    let visible_cols = block
        .as_ref()
        .map(|b| layout.visible_columns(b))
        .unwrap_or_default();
    let allowed_rows: std::collections::BTreeSet<usize> = block
        .as_ref()
        .map(|b| filter_rows(b, &filters).into_iter().collect())
        .unwrap_or_default();
    let order = block
        .as_ref()
        .map(|b| {
            row_order(b, sort)
                .into_iter()
                .filter(|r| allowed_rows.contains(r))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let rows = visible_rows(&order, &deleted_rows, new_rows.len());
    let existing_len = block.as_ref().map(|b| b.rows.len()).unwrap_or(0);
    let mut has_changes = !drafts.is_empty()
        || !insert_drafts.is_empty()
        || !deleted_rows.is_empty()
        || !new_rows.is_empty();

    ui.column().w_fill().h_fill().gap(6).children(|ui| {
        // Toolbar
        ui.row()
            .w_fill()
            .gap(6)
            .px(8)
            .py(4)
            .items_center()
            .children(|ui| {
                ui.text(&full_name).font_bold();
                ui.text(crate::i18n::tr_args(
                    "s0872",
                    &[
                        ("arg0", &(row_count)),
                        ("arg1", &(elapsed_ms)),
                        (
                            "arg2",
                            &if truncated {
                                crate::i18n::tr("s0322")
                            } else {
                                String::new()
                            },
                        ),
                    ],
                ))
                .text_sm()
                .muted();
                ui.spacer();
                if ui
                    .button(crate::i18n::tr("s0323"))
                    .icon(IconName::Refresh)
                    .small()
                    .tooltip(crate::i18n::tr("s0324"))
                    .clicked()
                    && request_reload(
                        wb,
                        tab_id,
                        &mut where_clause,
                        &mut order_by,
                        &mut limit,
                        offset,
                    )
                {
                    selected = None;
                    edit_cell = None;
                }
                if ui
                    .button(crate::i18n::tr("s0325"))
                    .icon(IconName::Layers)
                    .small()
                    .tooltip(crate::i18n::tr("s0326"))
                    .clicked()
                {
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
                if ui
                    .button(crate::i18n::tr("s0327"))
                    .icon(IconName::Filter)
                    .small()
                    .clicked()
                {
                    filter_open = !filter_open;
                }
                if ui
                    .button(crate::i18n::tr("s0328"))
                    .icon(IconName::Layers)
                    .small()
                    .clicked()
                {
                    view_options_open = !view_options_open;
                }
                if ui
                    .button(if layout.transposed {
                        crate::i18n::tr("s0329")
                    } else {
                        crate::i18n::tr("s0330")
                    })
                    .small()
                    .clicked()
                {
                    layout.transposed = !layout.transposed;
                    layout_changed = true;
                }
                if ui
                    .button(crate::i18n::tr("s0331"))
                    .icon(IconName::Copy)
                    .small()
                    .clicked()
                    && let Some(b) = block.as_ref()
                {
                    let sel: std::collections::BTreeSet<usize> = selected_rows
                        .iter()
                        .filter_map(|&pos| match rows.get(pos).copied() {
                            Some(GridRow::Existing(actual)) => Some(actual),
                            _ => None,
                        })
                        .collect();
                    let fmt = CopyFormat::ALL[copy_format_idx.min(CopyFormat::ALL.len() - 1)];
                    let text = format_selection(b, &order, &sel, &visible_cols, fmt, &table);
                    ui.copy_text(text);
                    wb.toast = Some((
                        crate::i18n::tr_args(
                            "s0873",
                            &[
                                ("arg0", &(fmt.label())),
                                (
                                    "arg1",
                                    &if sel.is_empty() {
                                        order.len()
                                    } else {
                                        sel.len()
                                    },
                                ),
                            ],
                        ),
                        false,
                    ));
                }
                if ui
                    .button(if editing {
                        crate::i18n::tr("s0332")
                    } else {
                        crate::i18n::tr("s0333")
                    })
                    .icon(IconName::Edit)
                    .small()
                    .clicked()
                {
                    editing = !editing;
                    if !editing {
                        edit_cell = None;
                    }
                }
                if editing {
                    if ui
                        .button(crate::i18n::tr("s0334"))
                        .icon(IconName::Plus)
                        .small()
                        .disabled(columns.is_empty())
                        .clicked()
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
                    // 多选优先：选中多行时“删除行”一次删掉全部选中行。
                    let mut targets: Vec<GridRow> = selected_rows
                        .iter()
                        .filter_map(|&pos| rows_now.get(pos).copied())
                        .collect();
                    if targets.is_empty() {
                        targets.extend(selected.and_then(|pos| rows_now.get(pos).copied()));
                    }
                    if ui
                        .button(crate::i18n::tr("s0335"))
                        .icon(IconName::Trash)
                        .small()
                        .disabled(targets.is_empty())
                        .clicked()
                    {
                        delete_rows(
                            targets,
                            &mut drafts,
                            &mut new_rows,
                            &mut insert_drafts,
                            &mut deleted_rows,
                            &mut deleted_history,
                        );
                        selected_rows.clear();
                        selected = None;
                        edit_cell = None;
                    }
                    if !deleted_rows.is_empty() {
                        ui.text(crate::i18n::tr_args(
                            "s0874",
                            &[("arg0", &(deleted_rows.len()))],
                        ))
                        .text_sm()
                        .muted();
                        if ui
                            .button(crate::i18n::tr("s1016"))
                            .icon(IconName::Undo)
                            .small()
                            .disabled(deleted_history.is_empty())
                            .clicked()
                        {
                            // 跳过已被“恢复全部删除”清掉的旧记录，只恢复最近一条仍处于删除态的行。
                            while let Some(actual) = deleted_history.pop() {
                                if deleted_rows.remove(&actual) {
                                    break;
                                }
                            }
                            selected = None;
                            edit_cell = None;
                        }
                        if ui.button(crate::i18n::tr("s0336")).small().clicked() {
                            deleted_rows.clear();
                            deleted_history.clear();
                            selected = None;
                            edit_cell = None;
                        }
                    }
                } else if ui
                    .button(crate::i18n::tr("s0337"))
                    .icon(IconName::FileCode)
                    .small()
                    .clicked()
                {
                    editor_open = !editor_open;
                }
                // Pending edits stay savable after leaving edit mode, so they are never stranded.
                if has_changes {
                    if ui.button(crate::i18n::tr("s0338")).small().clicked() {
                        drafts.clear();
                        insert_drafts.clear();
                        new_rows.clear();
                        deleted_rows.clear();
                        deleted_history.clear();
                        edit_cell = None;
                    }
                    if ui
                        .button(crate::i18n::tr("s0339"))
                        .icon(IconName::Save)
                        .primary()
                        .small()
                        .clicked()
                    {
                        save_data = true;
                    }
                }
                if block.is_some()
                    && ui
                        .button(crate::i18n::tr("s0340"))
                        .icon(IconName::Download)
                        .small()
                        .clicked()
                {
                    let path = dirs::download_dir()
                        .unwrap_or_else(std::env::temp_dir)
                        .join(format!("{}.csv", safe_filename(&table)));
                    if let Some(b) = &block {
                        match crate::util::export_csv(b, &path) {
                            Ok(()) => {
                                wb.toast = Some((
                                    crate::i18n::tr_args("s0875", &[("arg0", &(path.display()))]),
                                    false,
                                ))
                            }
                            Err(e) => {
                                wb.toast =
                                    Some((crate::i18n::tr_args("s0999", &[("e", &(e))]), true))
                            }
                        }
                    }
                }
            });

        if view_options_open {
            ui.column().w_fill().gap(6).px(8).py(6).children(|ui| {
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    ui.text(crate::i18n::tr("s0328")).font_bold();
                    if ui
                        .checkbox(&mut layout.hide_empty_columns, crate::i18n::tr("s0341"))
                        .changed()
                    {
                        layout_changed = true;
                    }
                    if ui
                        .checkbox(&mut layout.transposed, crate::i18n::tr("s0330"))
                        .changed()
                    {
                        layout_changed = true;
                    }
                    let mut refresh_idx = match layout.auto_refresh_secs {
                        0 => 0,
                        5 => 1,
                        15 => 2,
                        30 => 3,
                        60 => 4,
                        _ => 5,
                    };
                    ui.text(crate::i18n::tr("s0342")).text_sm().muted();
                    if ui
                        .select(
                            &mut refresh_idx,
                            &[
                                (0usize, crate::i18n::tr("s0235")),
                                (1, crate::i18n::tr("s0343")),
                                (2, crate::i18n::tr("s0344")),
                                (3, crate::i18n::tr("s0345")),
                                (4, crate::i18n::tr("s0346")),
                                (5, crate::i18n::tr("s0347")),
                            ],
                        )
                        .changed()
                    {
                        layout.auto_refresh_secs = match refresh_idx {
                            0 => 0,
                            1 => 5,
                            2 => 15,
                            3 => 30,
                            4 => 60,
                            _ => 300,
                        };
                        layout_changed = true;
                    }
                    ui.spacer();
                    if ui.button(crate::i18n::tr("s0348")).small().clicked()
                        && let Some(b) = block.as_ref()
                    {
                        column_widths = layout.auto_fit_widths(b, &visible_cols);
                    }
                    if ui.button(crate::i18n::tr("s0349")).small().clicked() {
                        layout = GridLayout::default();
                        column_widths.clear();
                        layout_changed = true;
                    }
                    if ui.button(crate::i18n::tr("s0235")).small().clicked() {
                        view_options_open = false;
                    }
                });
                ui.row().w_fill().gap(6).items_center().children(|ui| {
                    ui.text(crate::i18n::tr("s0350")).text_sm().muted().w(56);
                    ui.text_input(&mut column_search)
                        .placeholder(crate::i18n::tr("s0351"))
                        .w(220);
                    ui.text(crate::i18n::tr_args(
                        "s0876",
                        &[("arg0", &(visible_cols.len())), ("arg1", &(columns.len()))],
                    ))
                    .text_sm()
                    .muted();
                });
                let needle = column_search.trim().to_ascii_lowercase();
                let order = layout.display_order(columns.len());
                ui.scroll().w_fill().h(140.0).children(|ui| {
                    for (pos, &col_idx) in order.iter().enumerate() {
                        let c = &columns[col_idx];
                        let label = if c.label.is_empty() {
                            c.name.clone()
                        } else {
                            format!("{} ({})", c.label, c.name)
                        };
                        if !needle.is_empty()
                            && !label.to_ascii_lowercase().contains(&needle)
                            && !c.type_name.to_ascii_lowercase().contains(&needle)
                        {
                            continue;
                        }
                        let mut shown = !layout.hidden.contains(&col_idx);
                        ui.row().w_fill().gap(6).items_center().children(|ui| {
                            if ui.checkbox(&mut shown, &label).changed() {
                                if shown {
                                    layout.hidden.remove(&col_idx);
                                } else {
                                    layout.hidden.insert(col_idx);
                                }
                                layout_changed = true;
                            }
                            if pos < layout.frozen {
                                ui.text(crate::i18n::tr("s0352")).text_sm();
                                if ui.button(crate::i18n::tr("s0353")).small().clicked() {
                                    layout.frozen = layout.frozen.saturating_sub(1);
                                    layout_changed = true;
                                }
                            } else if ui.button(crate::i18n::tr("s0354")).small().clicked() {
                                layout.pin_column(columns.len(), col_idx);
                                layout_changed = true;
                            }
                            if ui.button(crate::i18n::tr("s0355")).small().clicked() {
                                layout.move_column(columns.len(), col_idx, true);
                                layout_changed = true;
                            }
                            if ui.button(crate::i18n::tr("s0356")).small().clicked() {
                                layout.move_column(columns.len(), col_idx, false);
                                layout_changed = true;
                            }
                        });
                    }
                });
            });
        }

        if editing {
            // Cell-level actions for the active/last clicked cell.
            let rows_now = visible_rows(&order, &deleted_rows, new_rows.len());
            let target_key = edit_cell.or_else(|| {
                selected
                    .and_then(|pos| rows_now.get(pos).copied())
                    .map(|row| match row {
                        GridRow::Existing(actual) => (actual, edit_column),
                        GridRow::New(n) => (existing_len + n, edit_column),
                    })
            });
            ui.row()
                .w_fill()
                .gap(6)
                .px(8)
                .py(2)
                .items_center()
                .children(|ui| {
                    ui.text(crate::i18n::tr("s0357")).text_sm().muted();
                    ui.spacer();
                    if ui
                        .button(crate::i18n::tr("s0318"))
                        .small()
                        .disabled(target_key.is_none())
                        .clicked()
                        && let (Some(key), Some(block)) = (target_key, block.as_ref())
                    {
                        wb.open_cell_value(
                            &conn_id,
                            catalog.clone(),
                            schema.clone(),
                            &table,
                            &pk_columns,
                            block,
                            key.1,
                            key.0,
                        );
                    }
                    if ui
                        .button(crate::i18n::tr("s0358"))
                        .small()
                        .disabled(target_key.is_none())
                        .clicked()
                        && let (Some(key), Some(block)) = (target_key, block.as_ref())
                    {
                        apply_cell_action(
                            CellAction::Revert,
                            key,
                            block,
                            &mut drafts,
                            &mut insert_drafts,
                        );
                        if edit_cell == Some(key) {
                            edit_cell = None;
                        }
                    }
                    if ui
                        .button(crate::i18n::tr("s0320"))
                        .small()
                        .disabled(target_key.is_none())
                        .clicked()
                        && let (Some(key), Some(block)) = (target_key, block.as_ref())
                    {
                        apply_cell_action(
                            CellAction::Null,
                            key,
                            block,
                            &mut drafts,
                            &mut insert_drafts,
                        );
                        if edit_cell == Some(key) {
                            edit_cell = None;
                        }
                    }
                });
        }

        // Filter / sort / limit bar
        if filter_open {
            let mut apply = false;
            ui.row()
                .w_fill()
                .gap(6)
                .px(8)
                .py(3)
                .items_center()
                .children(|ui| {
                    ui.text("WHERE").text_sm().muted().w(52);
                    let spans = crate::ui::sql_assist::highlight_sql(ui, &where_clause);
                    let mut element = ui
                        .text_input(&mut where_clause)
                        .placeholder(crate::i18n::tr("s0359"))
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
                    ui.text_input(&mut order_by)
                        .placeholder(crate::i18n::tr("s0360"))
                        .mono()
                        .w(160);
                    ui.text("LIMIT").text_sm().muted().w(40);
                    ui.text_input(&mut limit).mono().w(72);
                    if ui
                        .button(crate::i18n::tr("s0361"))
                        .icon(IconName::Search)
                        .primary()
                        .small()
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button(crate::i18n::tr("s0362")).small().clicked() {
                        where_clause.clear();
                        order_by.clear();
                        limit = wb.config.settings.page_size.to_string();
                        if request_reload(
                            wb,
                            tab_id,
                            &mut where_clause,
                            &mut order_by,
                            &mut limit,
                            0,
                        ) {
                            offset = 0;
                            selected = None;
                            edit_cell = None;
                        }
                    }
                });
            if apply && request_reload(wb, tab_id, &mut where_clause, &mut order_by, &mut limit, 0)
            {
                offset = 0;
                selected = None;
                edit_cell = None;
            }
            ui.row()
                .w_fill()
                .gap(6)
                .px(8)
                .py(2)
                .items_center()
                .children(|ui| {
                    ui.text(crate::i18n::tr("s0363")).text_sm().muted().w(68);
                    ui.text_input(&mut filters.search)
                        .placeholder(crate::i18n::tr("s0364"))
                        .w(220);
                    ui.text(crate::i18n::tr("s0365")).text_sm().muted().w(64);
                    let formats: Vec<(usize, String)> = CopyFormat::ALL
                        .iter()
                        .enumerate()
                        .map(|(i, f)| (i, f.label().to_string()))
                        .collect();
                    ui.select(&mut copy_format_idx, &formats).w(100);
                    if ui
                        .button(if column_filter_open {
                            crate::i18n::tr("s0366")
                        } else {
                            crate::i18n::tr("s0367")
                        })
                        .small()
                        .clicked()
                    {
                        column_filter_open = !column_filter_open;
                    }
                    if !filters.columns.is_empty() {
                        ui.button(crate::i18n::tr("s0368"))
                            .small()
                            .clicked()
                            .then(|| filters.columns.clear());
                    }
                    ui.spacer();
                    ui.text(crate::i18n::tr_args(
                        "s0877",
                        &[("arg0", &(order.len())), ("arg1", &(row_count))],
                    ))
                    .text_sm()
                    .muted();
                });
            if column_filter_open {
                ui.row().w_fill().gap(6).px(8).py(2).children(|ui| {
                    ui.text(crate::i18n::tr("s0369")).text_sm().muted().w(68);
                    for &col in &visible_cols {
                        if let Some(c) = columns.get(col) {
                            let name = if c.label.is_empty() {
                                c.name.clone()
                            } else {
                                c.label.clone()
                            };
                            let entry = filters.columns.entry(col).or_default();
                            ui.text(name).text_sm().muted().w(80);
                            ui.text_input(entry)
                                .placeholder(crate::i18n::tr("s0370"))
                                .mono()
                                .w(150);
                        }
                    }
                });
            }
        }

        // Recompute after the toolbar may have added or removed rows.
        let mut rows = visible_rows(&order, &deleted_rows, new_rows.len());
        let changed_cells = drafts.len() + insert_drafts.len();
        has_changes = !drafts.is_empty()
            || !insert_drafts.is_empty()
            || !deleted_rows.is_empty()
            || !new_rows.is_empty();

        if let Some(block) = &block {
            let mut activated = None;
            let (
                clicked,
                cell_activated,
                committed,
                moved,
                cancelled,
                cell_action,
                row_action,
                active_after,
            ) = {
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
                    row_action: None,
                };
                let grid_pane = |ui: &mut Ui<'_>| {
                    if layout.transposed {
                        // 转置视图：行=字段，列=当前页数据行（最多 50 行）。
                        let preview: Vec<usize> = order.iter().copied().take(50).collect();
                        let t_headers: Vec<String> = preview
                            .iter()
                            .enumerate()
                            .map(|(i, _)| crate::i18n::tr_args("s0878", &[("arg0", &(i + 1))]))
                            .collect();
                        let i18n_col_s0371 = crate::i18n::tr("s0371");
                        let t_cols: Vec<TableColumn<'_>> =
                            std::iter::once(TableColumn::new(&i18n_col_s0371).w(160))
                                .chain(t_headers.iter().map(|h| TableColumn::new(h).w(160)))
                                .collect();
                        let t_labels: Vec<String> = visible_cols
                            .iter()
                            .map(|&c| {
                                let meta = &columns[c];
                                let name = if meta.label.is_empty() {
                                    meta.name.clone()
                                } else {
                                    meta.label.clone()
                                };
                                format!("{name} · {}", meta.type_name)
                            })
                            .collect();
                        ui.table(&t_cols, visible_cols.len())
                            .h_fill()
                            .row_height(crate::ui::GRID_ROW_HEIGHT)
                            .scrollbar_gutter()
                            .show(|row, r| {
                                let &data_col = &visible_cols[r];
                                crate::ui::grid_cell(row, false, |ui| {
                                    ui.text(&t_labels[r]).mono();
                                });
                                for (i, &actual) in preview.iter().enumerate() {
                                    let val = block
                                        .rows
                                        .get(actual)
                                        .and_then(|values| values.get(data_col))
                                        .cloned()
                                        .flatten()
                                        .unwrap_or_else(|| "NULL".into());
                                    crate::ui::grid_cell(row, i + 1 == t_cols.len() - 1, |ui| {
                                        ui.text(val).mono();
                                    });
                                }
                            });
                        return;
                    }
                    if let Some(resp) = render_grid(
                        block,
                        &new_rows,
                        &rows,
                        &pk_columns,
                        ui,
                        &mut sort,
                        &mut selected,
                        &mut column_widths,
                        &visible_cols,
                        layout.frozen.min(visible_cols.len()),
                        &mut selected_rows,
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
                            ui.column()
                                .w_fill()
                                .h_fill()
                                .gap(6)
                                .px(8)
                                .py(4)
                                .children(|ui| {
                                    ui.row().w_fill().gap(6).items_center().children(|ui| {
                                        ui.text(crate::i18n::tr("s0372")).text_sm().muted();
                                        ui.spacer();
                                        if ui.button(crate::i18n::tr("s0373")).small().clicked() {
                                            editor_open = false;
                                        }
                                    });
                                    let col_options: Vec<(usize, String)> = columns
                                        .iter()
                                        .enumerate()
                                        .map(|(i, c)| {
                                            (
                                                i,
                                                if c.label.is_empty() {
                                                    c.name.clone()
                                                } else {
                                                    c.label.clone()
                                                },
                                            )
                                        })
                                        .collect();
                                    if let Some(row_idx) = selected {
                                        match rows.get(row_idx).copied() {
                                            Some(GridRow::Existing(actual)) => {
                                                if let Some(row) = block.rows.get(actual) {
                                                    let col_idx = edit_column
                                                        .min(row.len().saturating_sub(1));
                                                    let old =
                                                        row.get(col_idx).cloned().unwrap_or(None);
                                                    let old_text = old.as_deref().unwrap_or("NULL");
                                                    ui.row()
                                                        .w_fill()
                                                        .gap(8)
                                                        .items_center()
                                                        .children(|ui| {
                                                            ui.text(crate::i18n::tr_args(
                                                                "s0879",
                                                                &[("arg0", &(actual + 1))],
                                                            ))
                                                            .text_sm()
                                                            .muted()
                                                            .w(100);
                                                            if !col_options.is_empty() {
                                                                ui.select(
                                                                    &mut edit_column,
                                                                    &col_options,
                                                                )
                                                                .w(200);
                                                            }
                                                            ui.text(crate::i18n::tr("s0374"))
                                                                .text_sm()
                                                                .muted()
                                                                .w(40);
                                                            ui.text(old_text).mono().w_fill();
                                                            if ui
                                                                .button(crate::i18n::tr("s0375"))
                                                                .icon(IconName::Copy)
                                                                .small()
                                                                .clicked()
                                                            {
                                                                ui.copy_text(old_text);
                                                            }
                                                        });
                                                    ui.row()
                                                        .w_fill()
                                                        .gap(8)
                                                        .items_center()
                                                        .children(|ui| {
                                                            ui.text(crate::i18n::tr("s0376"))
                                                                .text_sm()
                                                                .muted()
                                                                .w(100);
                                                            ui.text_input(&mut edit_value)
                                                                .placeholder(crate::i18n::tr(
                                                                    "s0377",
                                                                ))
                                                                .mono()
                                                                .w_fill();
                                                            if ui
                                                                .button(crate::i18n::tr("s0378"))
                                                                .icon(IconName::Edit)
                                                                .primary()
                                                                .small()
                                                                .clicked()
                                                            {
                                                                let mut edits = BTreeMap::new();
                                                                edits.insert(
                                                                    col_idx,
                                                                    Some(edit_value.clone()),
                                                                );
                                                                match build_update_sql(
                                                                    dialect,
                                                                    &quote,
                                                                    &catalog,
                                                                    &schema,
                                                                    &table,
                                                                    &columns,
                                                                    row,
                                                                    &pk_columns,
                                                                    &edits,
                                                                ) {
                                                                    Ok(sql) => wb.open_sql_tab(
                                                                        Some(conn_id.clone()),
                                                                        sql,
                                                                    ),
                                                                    // WHERE 无法安全构造时不能生成语句，改为明确报错。
                                                                    Err(msg) => {
                                                                        wb.toast = Some((msg, true))
                                                                    }
                                                                }
                                                            }
                                                        });
                                                }
                                            }
                                            Some(GridRow::New(_)) => {
                                                ui.text(crate::i18n::tr("s0379")).text_sm().muted();
                                            }
                                            None => {
                                                ui.text(crate::i18n::tr("s0380")).text_sm().muted();
                                            }
                                        }
                                    } else {
                                        ui.text(crate::i18n::tr("s0380")).text_sm().muted();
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
                    state.row_action.take(),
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
            if let Some((pos, col)) = moved
                && let Some(row_ref) = rows.get(pos).copied()
            {
                let key = match row_ref {
                    GridRow::Existing(actual) => (actual, col),
                    GridRow::New(n) => (block.rows.len() + n, col),
                };
                edit_cell = Some(key);
                cell_input = cell_value(block, &new_rows, &drafts, &insert_drafts, key);
                selected = Some(pos);
            }
            if let Some((key, action)) = cell_action {
                if action == CellAction::ViewFull {
                    wb.open_cell_value(
                        &conn_id,
                        catalog.clone(),
                        schema.clone(),
                        &table,
                        &pk_columns,
                        block,
                        key.1,
                        key.0,
                    );
                } else {
                    apply_cell_action(action, key, block, &mut drafts, &mut insert_drafts);
                    if edit_cell == Some(key) {
                        edit_cell = None;
                    }
                }
            }
            if let Some((row, action)) = row_action {
                // 右键增加 / 删除行会直接进入编辑模式，待保存的改动因此始终有「保存 / 放弃」出口。
                editing = true;
                match action {
                    RowAction::Add => {
                        new_rows.push(vec![None; columns.len()]);
                        rows = visible_rows(&order, &deleted_rows, new_rows.len());
                        selected = Some(rows.len().saturating_sub(1));
                        edit_cell = Some((existing_len + new_rows.len() - 1, 0));
                        cell_input.clear();
                    }
                    RowAction::Delete => {
                        delete_row(
                            row,
                            &mut drafts,
                            &mut new_rows,
                            &mut insert_drafts,
                            &mut deleted_rows,
                            &mut deleted_history,
                        );
                        selected_rows.clear();
                        rows = visible_rows(&order, &deleted_rows, new_rows.len());
                        selected = None;
                        edit_cell = None;
                        cell_input.clear();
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
                    let original = drafts
                        .get(&key)
                        .cloned()
                        .unwrap_or_else(|| row.get(key.1).cloned().flatten());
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
                // 双击单元格直接修改：自动进入编辑模式并打开该格的输入框。
                editing = true;
                edit_cell = Some(key);
                cell_input = cell_value(block, &new_rows, &drafts, &insert_drafts, key);
                selected = rows.iter().position(|r| *r == display_row(key));
            }
            if let Some(idx) = activated {
                selected = Some(idx);
                if !editing {
                    editor_open = true;
                    if let Some(GridRow::Existing(actual)) = rows.get(idx).copied()
                        && let Some(row) = block.rows.get(actual)
                    {
                        let col_idx = edit_column.min(row.len().saturating_sub(1));
                        edit_value = row.get(col_idx).cloned().flatten().unwrap_or_default();
                    }
                }
            }

            // 多选摘要与批量操作
            let sel_existing: std::collections::BTreeSet<usize> = selected_rows
                .iter()
                .filter_map(|&pos| match rows.get(pos).copied() {
                    Some(GridRow::Existing(actual)) => Some(actual),
                    _ => None,
                })
                .collect();
            let summary = selection_summary(block, &sel_existing);
            if !summary.is_empty() || editing {
                ui.row()
                    .w_fill()
                    .gap(6)
                    .px(8)
                    .py(2)
                    .items_center()
                    .children(|ui| {
                        if !summary.is_empty() {
                            ui.text(summary.clone()).text_sm();
                        }
                        if !sel_existing.is_empty() {
                            if ui.button(crate::i18n::tr("s0381")).small().clicked() {
                                for &actual in &sel_existing {
                                    if let Some(src) = block.rows.get(actual) {
                                        let mut row: Vec<Option<String>> = src.clone();
                                        for (c, meta) in columns.iter().enumerate() {
                                            if pk_columns.contains(&meta.name)
                                                && let Some(slot) = row.get_mut(c)
                                            {
                                                *slot = None;
                                            }
                                        }
                                        let new_idx = new_rows.len();
                                        for (c, val) in row.iter().enumerate() {
                                            if let Some(v) = val {
                                                insert_drafts.insert((new_idx, c), Some(v.clone()));
                                            }
                                        }
                                        new_rows.push(row);
                                    }
                                }
                                editing = true;
                                wb.toast = Some((
                                    crate::i18n::tr_args(
                                        "s0880",
                                        &[("arg0", &(sel_existing.len()))],
                                    ),
                                    false,
                                ));
                            }
                            if ui
                                .button(crate::i18n::tr_args(
                                    "s1017",
                                    &[("arg0", &(sel_existing.len()))],
                                ))
                                .icon(IconName::Trash)
                                .small()
                                .clicked()
                            {
                                let targets = sel_existing
                                    .iter()
                                    .map(|&actual| GridRow::Existing(actual))
                                    .collect();
                                delete_rows(
                                    targets,
                                    &mut drafts,
                                    &mut new_rows,
                                    &mut insert_drafts,
                                    &mut deleted_rows,
                                    &mut deleted_history,
                                );
                                editing = true;
                                selected_rows.clear();
                                selected = None;
                                edit_cell = None;
                                cell_input.clear();
                            }
                            if ui.button(crate::i18n::tr("s0382")).small().clicked() {
                                fk_jump_open = !fk_jump_open;
                            }
                            if ui.button(crate::i18n::tr("s0383")).small().clicked() {
                                mass_update_open = !mass_update_open;
                                mass_update_column =
                                    edit_column.min(columns.len().saturating_sub(1));
                            }
                        }
                        if editing
                            && ui.clipboard_text().is_some()
                            && ui.button(crate::i18n::tr("s0384")).small().clicked()
                            && let Some(text) = ui.clipboard_text()
                        {
                            let pasted = parse_tsv_paste(&text);
                            let added = pasted.len();
                            for row in pasted {
                                let idx = new_rows.len();
                                let mut normalized = vec![None; columns.len()];
                                for (c, val) in row.iter().enumerate().take(columns.len()) {
                                    if let Some(v) = val {
                                        insert_drafts.insert((idx, c), Some(v.clone()));
                                    }
                                    if let Some(slot) = normalized.get_mut(c) {
                                        *slot = val.clone();
                                    }
                                }
                                new_rows.push(normalized);
                            }
                            wb.toast = Some((
                                crate::i18n::tr_args("s0991", &[("added", &(added))]),
                                false,
                            ));
                        }
                        ui.spacer();
                    });
            }

            // 外键跳转：根据当前选中行的外键值打开目标表数据页
            if fk_jump_open {
                let fks_for_col: Vec<_> = foreign_keys
                    .iter()
                    .filter(|fk| {
                        fk.fk_column.eq_ignore_ascii_case(
                            columns
                                .get(edit_column)
                                .map(|c| c.name.as_str())
                                .unwrap_or(""),
                        )
                    })
                    .collect();
                ui.column().w_fill().gap(4).px(8).py(4).children(|ui| {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(crate::i18n::tr("s0382")).font_bold();
                        ui.text(if fks_for_col.is_empty() {
                            crate::i18n::tr_args(
                                "s0881",
                                &[(
                                    "arg0",
                                    &columns
                                        .get(edit_column)
                                        .map(|c| c.name.as_str())
                                        .unwrap_or(""),
                                )],
                            )
                        } else {
                            crate::i18n::tr_args("s0882", &[("arg0", &(fks_for_col.len()))])
                        })
                        .text_sm()
                        .muted();
                        ui.spacer();
                        if ui.button(crate::i18n::tr("s0235")).small().clicked() {
                            fk_jump_open = false;
                        }
                    });
                    let pos = selected.or_else(|| selected_rows.iter().next().copied());
                    if let Some(Some(GridRow::Existing(actual))) = pos.map(|p| rows.get(p).copied())
                    {
                        for fk in fks_for_col {
                            let value = block
                                .rows
                                .get(actual)
                                .and_then(|r| r.get(edit_column))
                                .and_then(|v| v.as_deref())
                                .unwrap_or("NULL");
                            let label = crate::i18n::tr_args(
                                "s0992",
                                &[
                                    ("name", &(fk.name)),
                                    ("pk_table", &(fk.pk_table)),
                                    ("pk_column", &(fk.pk_column)),
                                    ("value", &(value)),
                                ],
                            );
                            if ui.button(label).small().clicked() {
                                let target_col = fk.pk_column.clone();
                                let pred = if value.eq_ignore_ascii_case("NULL") {
                                    format!("{target_col} IS NULL")
                                } else {
                                    let lit = value.replace('\'', "''");
                                    format!("{target_col} = '{lit}'")
                                };
                                let node = DbNode {
                                    id: format!("fk:{}:{}", fk.pk_table, target_col),
                                    label: fk.pk_table.clone(),
                                    kind: NodeKind::Table,
                                    conn_id: conn_id.clone(),
                                    catalog: fk.pk_catalog.clone(),
                                    schema: fk.pk_schema.clone().or_else(|| schema.clone()),
                                    name: fk.pk_table.clone(),
                                    object_type: "TABLE".into(),
                                    children_loaded: true,
                                    children: Vec::new(),
                                };
                                wb.open_data_tab(&node);
                                if let Some(t) = wb.tabs.iter_mut().find(|t| t.id == wb.active_tab)
                                    && let TabKind::DataGrid(g) = &mut t.kind
                                {
                                    g.where_clause = pred;
                                    g.limit = wb.config.settings.page_size.to_string();
                                    g.offset = 0;
                                }
                                wb.refresh_data_tab(wb.active_tab_id().unwrap_or(0));
                                wb.status = crate::i18n::tr_args(
                                    "s0993",
                                    &[("name", &(fk.name)), ("target_col", &(target_col))],
                                );
                            }
                        }
                    } else {
                        ui.text(crate::i18n::tr("s0385")).text_sm().muted();
                    }
                });
            }

            // 按 WHERE 批量更新（先生成可审查 SQL）
            if mass_update_open {
                ui.column().w_fill().gap(6).px(8).py(4).children(|ui| {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(crate::i18n::tr("s0386")).font_bold();
                        ui.text(crate::i18n::tr("s0387")).text_sm().muted();
                        ui.spacer();
                        if ui.button(crate::i18n::tr("s0235")).small().clicked() {
                            mass_update_open = false;
                        }
                    });
                    let col_opts: Vec<(usize, String)> = columns
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            (
                                i,
                                if c.label.is_empty() {
                                    c.name.clone()
                                } else {
                                    c.label.clone()
                                },
                            )
                        })
                        .collect();
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(crate::i18n::tr("s0388")).text_sm().muted().w(56);
                        if !col_opts.is_empty() {
                            ui.select(&mut mass_update_column, &col_opts).w(180);
                        }
                        ui.text(crate::i18n::tr("s0376")).text_sm().muted().w(40);
                        ui.text_input(&mut mass_update_value)
                            .placeholder(crate::i18n::tr("s0389"))
                            .mono()
                            .w_fill();
                    });
                    let preview = build_where_update_sql(
                        dialect,
                        &quote,
                        &crate::util::qualified_ident(dialect, &catalog, &schema, &table, &quote),
                        columns
                            .get(mass_update_column)
                            .map(|c| c.name.as_str())
                            .unwrap_or(""),
                        if mass_update_value.is_empty() {
                            None
                        } else {
                            Some(mass_update_value.as_str())
                        },
                        &where_clause,
                    );
                    match preview {
                        Ok(sql) => {
                            ui.text(&sql).mono().selectable();
                            if ui
                                .button(crate::i18n::tr("s0390"))
                                .primary()
                                .small()
                                .clicked()
                            {
                                wb.open_sql_tab(Some(conn_id.clone()), sql);
                                mass_update_open = false;
                            }
                        }
                        Err(e) => {
                            ui.text(e).text_sm();
                        }
                    }
                });
            }

            // Pagination and status
            ui.row()
                .w_fill()
                .gap(8)
                .px(8)
                .py(3)
                .items_center()
                .children(|ui| {
                    ui.text(crate::i18n::tr_args(
                        "s0883",
                        &[("arg0", &(offset)), ("arg1", &(page_size))],
                    ))
                    .text_sm()
                    .muted();
                    ui.text(&status).text_sm().muted();
                    if has_changes {
                        let inserted = insert_drafts
                            .keys()
                            .map(|(row, _)| *row)
                            .collect::<BTreeSet<_>>()
                            .len();
                        let mut parts = vec![crate::i18n::tr_args(
                            "s0994",
                            &[("changed_cells", &(changed_cells))],
                        )];
                        if inserted > 0 {
                            parts.push(crate::i18n::tr_args("s0995", &[("inserted", &(inserted))]));
                        }
                        if !deleted_rows.is_empty() {
                            parts.push(crate::i18n::tr_args(
                                "s0884",
                                &[("arg0", &(deleted_rows.len()))],
                            ));
                        }
                        ui.text(parts.join(" · ")).text_sm();
                    }
                    ui.spacer();
                    if ui
                        .button(crate::i18n::tr("s0391"))
                        .small()
                        .disabled(offset == 0)
                        .clicked()
                        && request_reload(
                            wb,
                            tab_id,
                            &mut where_clause,
                            &mut order_by,
                            &mut limit,
                            0,
                        )
                    {
                        offset = 0;
                        selected = None;
                        edit_cell = None;
                    }
                    if ui
                        .button(crate::i18n::tr("s0392"))
                        .icon(IconName::ChevronLeft)
                        .small()
                        .disabled(offset == 0)
                        .clicked()
                    {
                        let next = offset.saturating_sub(page_size);
                        if request_reload(
                            wb,
                            tab_id,
                            &mut where_clause,
                            &mut order_by,
                            &mut limit,
                            next,
                        ) {
                            offset = next;
                            selected = None;
                            edit_cell = None;
                        }
                    }
                    if ui
                        .button(crate::i18n::tr("s0393"))
                        .icon(IconName::ChevronRight)
                        .small()
                        .disabled(row_count < page_size)
                        .clicked()
                    {
                        let next = offset + page_size;
                        if request_reload(
                            wb,
                            tab_id,
                            &mut where_clause,
                            &mut order_by,
                            &mut limit,
                            next,
                        ) {
                            offset = next;
                            selected = None;
                            edit_cell = None;
                        }
                    }
                });
        } else {
            ui.empty(crate::i18n::tr("s0394"))
                .description(crate::i18n::tr("s0395"));
        }
    });

    // Esc 放弃本次编辑：有未保存改动时先确认，没有改动则直接退出编辑模式。
    // 单元格输入框会先消费 Esc（只取消当前格），因此这里只在没有活动输入时生效。
    has_changes = !drafts.is_empty()
        || !insert_drafts.is_empty()
        || !deleted_rows.is_empty()
        || !new_rows.is_empty();
    if editing
        && !wb.has_modal_dialog()
        && ui.key_pressed(cpui::Key::Escape)
        && wb.pending_discard_edit.is_none()
    {
        if has_changes {
            wb.pending_discard_edit = Some(tab_id);
        } else {
            editing = false;
            edit_cell = None;
            cell_input.clear();
        }
    }

    if (save_pressed || save_data)
        && has_changes
        && let Some(block) = &block
    {
        // 任何一条 UPDATE / DELETE 无法安全构造 WHERE 时整批拒绝：只发出部分语句会让
        // 用户以为其余改动也已保存。
        let built = build_update_statements(
            dialect,
            &quote,
            &catalog,
            &schema,
            &table,
            &columns,
            &block.rows,
            &pk_columns,
            &drafts,
        )
        .and_then(|mut statements| {
            statements.extend(build_insert_statements(
                dialect,
                &quote,
                &catalog,
                &schema,
                &table,
                &columns,
                &new_rows,
                &insert_drafts,
            ));
            build_delete_statements(
                dialect,
                &quote,
                &catalog,
                &schema,
                &table,
                &columns,
                &block.rows,
                &pk_columns,
                &deleted_rows,
            )
            .map(|deletes| {
                statements.extend(deletes);
                statements
            })
        });
        match built {
            Err(msg) => {
                wb.toast = Some((msg.clone(), true));
                status = msg;
            }
            Ok(statements) if statements.is_empty() => {
                // 只有空新增行时不算失败：提示原因即可，行仍保留供继续填写。
                wb.toast = Some((crate::i18n::tr("s0396"), false));
            }
            Ok(statements) => {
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
                    success_message: crate::i18n::tr_args("s0963", &[("full_name", &(full_name))]),
                };
                wb.request_mutation(tab_id, conn_id.clone(), sql, mutation);
                status = crate::i18n::tr("s0397");
            }
        }
    }

    let mut next_last_refresh = last_auto_refresh;
    if layout.auto_refresh_secs > 0 && !has_changes && wb.connected.contains(&conn_id) {
        let due =
            last_auto_refresh.is_none_or(|t| t.elapsed().as_secs() >= layout.auto_refresh_secs);
        if due {
            auto_reload = true;
            next_last_refresh = Some(Instant::now());
        }
    }

    let widths_changed = column_widths != original_column_widths;
    if layout_changed {
        layout.column_widths = column_widths.clone();
        let key = crate::config::grid_layout_key(&conn_id, &catalog, &schema, &table);
        wb.config.settings.grid_layouts.insert(key, layout.clone());
        wb.persist();
    } else if widths_changed && !ui.input().down {
        // 拖动列宽的每一帧都会改变宽度，等松手后再落盘，避免频繁写配置文件。
        layout.column_widths = column_widths.clone();
        let key = crate::config::grid_layout_key(&conn_id, &catalog, &schema, &table);
        wb.config.settings.grid_layouts.insert(key, layout.clone());
        wb.persist();
    }
    if auto_reload
        && request_reload(
            wb,
            tab_id,
            &mut where_clause,
            &mut order_by,
            &mut limit,
            offset,
        )
    {
        selected = None;
        edit_cell = None;
    }

    if let Some(t) = wb.tabs.iter_mut().find(|t| t.id == tab_id)
        && let TabKind::DataGrid(g) = &mut t.kind
    {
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
        g.deleted_history = deleted_history;
        g.layout = layout;
        g.filters = filters;
        g.selected_rows = selected_rows;
        g.view_options_open = view_options_open;
        g.column_filter_open = column_filter_open;
        g.column_search = column_search;
        g.copy_format_idx = copy_format_idx;
        g.fk_jump_open = fk_jump_open;
        g.mass_update_open = mass_update_open;
        g.mass_update_column = mass_update_column;
        g.mass_update_value = mass_update_value;
        g.last_auto_refresh = next_last_refresh;
        g.status = status;
    }
}
