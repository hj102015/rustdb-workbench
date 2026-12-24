use cpui::{IconName, Shortcut, TableColumn, Ui};

use crate::app::Workbench;
use crate::model::{ColumnEditMode, ColumnEditor, DbNode, MutationContext, NodeKind, TabKind};
use crate::util::{self, format_type};

fn qualified_name(catalog: &Option<String>, schema: &Option<String>, table: &str) -> String {
    match (catalog, schema) {
        (Some(c), Some(s)) => format!("{c}.{s}.{table}"),
        (None, Some(s)) => format!("{s}.{table}"),
        (Some(c), None) => format!("{c}.{table}"),
        (None, None) => table.to_string(),
    }
}

fn fk_target_table(schema: &Option<String>, table: &str) -> String {
    match schema {
        Some(s) if !s.is_empty() => format!("{s}.{table}"),
        _ => table.to_string(),
    }
}

fn append_change_sql(buffer: &mut String, sql: &str) {
    if buffer.trim().is_empty() {
        *buffer = sql.to_string();
    } else {
        if !buffer.ends_with('\n') {
            buffer.push('\n');
        }
        buffer.push('\n');
        buffer.push_str(sql);
    }
}

const CUSTOM_TYPE: &str = "自定义…";

/// Common SQL types offered in the designer's dropdown. `current` is added as an option when it
/// is not one of the presets, so existing columns show their real type instead of "自定义…".
pub fn type_options(mysql: bool, current: Option<&str>) -> Vec<(usize, String)> {
    let names: &[&str] = if mysql {
        &[
            "BIGINT", "INT", "SMALLINT", "TINYINT", "DECIMAL(10,2)", "DOUBLE", "FLOAT",
            "VARCHAR(64)", "VARCHAR(128)", "VARCHAR(255)", "CHAR(36)", "TEXT", "LONGTEXT",
            "DATE", "DATETIME", "TIMESTAMP", "TIME", "BOOLEAN", "JSON", "BLOB", CUSTOM_TYPE,
        ]
    } else {
        &[
            "BIGINT", "INTEGER", "SMALLINT", "NUMERIC(10,2)", "DOUBLE PRECISION", "REAL",
            "VARCHAR(64)", "VARCHAR(128)", "VARCHAR(255)", "TEXT", "DATE", "TIMESTAMP",
            "TIMESTAMPTZ", "TIME", "BOOLEAN", "JSONB", "BYTEA", "UUID", CUSTOM_TYPE,
        ]
    };
    let mut out: Vec<String> = names.iter().map(|n| (*n).to_string()).collect();
    if let Some(cur) = current.map(str::trim).filter(|s| !s.is_empty())
        && !out.iter().any(|n| n.eq_ignore_ascii_case(cur))
    {
        let custom_at = out.len() - 1;
        out.insert(custom_at, cur.to_string());
    }
    out.into_iter().enumerate().map(|(i, n)| (i, n)).collect()
}

fn type_index_for(name: &str, options: &[(usize, String)]) -> usize {
    options
        .iter()
        .find(|(_, s)| s.eq_ignore_ascii_case(name.trim()))
        .map(|(i, _)| *i)
        .unwrap_or_else(|| options.len().saturating_sub(1))
}

/// Dropdown selection writes only `type_idx`; sync `type_name` immediately so edits take effect.
fn sync_type_from_index(col: &mut ColumnEditor, options: &[(usize, String)]) {
    if let Some((_, name)) = options.get(col.type_idx)
        && name != CUSTOM_TYPE
    {
        col.type_name = name.clone();
    }
}

pub(crate) fn default_type_idx(mysql: bool, name: &str) -> usize {
    let options = type_options(mysql, Some(name));
    type_index_for(name, &options)
}

fn same_column(a: &ColumnEditor, b: &ColumnEditor) -> bool {
    a.name.trim().eq_ignore_ascii_case(b.name.trim())
}

fn same_definition(a: &ColumnEditor, b: &ColumnEditor) -> bool {
    a.type_name.trim().eq_ignore_ascii_case(b.type_name.trim())
        && a.nullable == b.nullable
        && a.primary_key == b.primary_key
        && a.default_value.trim() == b.default_value.trim()
        && a.remark.trim() == b.remark.trim()
}

/// Diffs the designed column list against the loaded one and returns `ALTER TABLE` statements.
pub fn build_design_changes(
    original: &[ColumnEditor],
    current: &[ColumnEditor],
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
    quote: &str,
    mysql: bool,
) -> Vec<String> {
    let mut stmts = Vec::new();
    for old in original {
        if !current.iter().any(|c| same_column(c, old)) {
            stmts.push(util::alter_drop_column(catalog, schema, table, quote, old.name.trim()));
        }
    }
    for new in current {
        if new.name.trim().is_empty() {
            continue;
        }
        if !original.iter().any(|o| same_column(o, new)) {
            stmts.push(util::alter_add_column(catalog, schema, table, quote, mysql, new));
        } else if let Some(old) = original.iter().find(|o| same_column(o, new))
            && !same_definition(old, new)
        {
            stmts.push(util::alter_modify_column(catalog, schema, table, quote, mysql, new));
        }
    }
    let old_pk: Vec<String> = original
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| c.name.trim().to_ascii_lowercase())
        .collect();
    let new_pk: Vec<String> = current
        .iter()
        .filter(|c| c.primary_key && !c.name.trim().is_empty())
        .map(|c| c.name.trim().to_ascii_lowercase())
        .collect();
    if mysql && old_pk != new_pk {
        let full = util::qualified_ident(catalog, schema, table, quote);
        if new_pk.is_empty() {
            stmts.push(format!("ALTER TABLE {full} DROP PRIMARY KEY;"));
        } else {
            let cols: Vec<String> = current
                .iter()
                .filter(|c| c.primary_key && !c.name.trim().is_empty())
                .map(|c| util::quote_ident(c.name.trim(), quote))
                .collect();
            stmts.push(format!(
                "ALTER TABLE {full} DROP PRIMARY KEY, ADD PRIMARY KEY ({});",
                cols.join(", ")
            ));
        }
    }
    stmts
}

fn new_column(type_idx: usize) -> ColumnEditor {
    ColumnEditor {
        mode: ColumnEditMode::Add,
        name: String::new(),
        type_name: "VARCHAR(64)".into(),
        type_idx,
        nullable: true,
        primary_key: false,
        default_value: String::new(),
        remark: String::new(),
    }
}

pub fn render(wb: &mut Workbench, tab_id: usize, ui: &mut Ui<'_>) {
    let Some(tab) = wb.tabs.iter().find(|t| t.id == tab_id) else { return };
    let TabKind::Structure(s) = &tab.kind else { return };
    let mut sub_tab = s.sub_tab;
    let mut selected_column = s.selected_column;
    let mut split = s.split;
    let mut column_widths = s.column_widths.clone();
    let columns = s.columns.clone();
    let indexes = s.indexes.clone();
    let foreign_keys = s.foreign_keys.clone();
    let mut ddl = s.ddl.clone();
    let mut change_sql = s.change_sql.clone();
    let mut column_editor = s.column_editor.clone();
    let mut design_mode = s.design_mode;
    let mut design_columns = s.design_columns.clone();
    let mut design_original = s.design_original.clone();
    let conn_id = s.conn_id.clone();
    let catalog = s.catalog.clone();
    let schema = s.schema.clone();
    let table = s.table.clone();
    let mut status = s.status.clone();
    let quote = wb.conn_quote.get(&conn_id).cloned().unwrap_or_else(|| "\"".into());
    let mysql = wb.is_mysql_like(&conn_id);
    let full_name = qualified_name(&catalog, &schema, &table);
    let pk_count = columns.iter().filter(|c| c.primary_key).count();
    let index_count = indexes
        .iter()
        .map(|i| i.name.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    let parent_id = wb
        .find_node_for_table(&conn_id, &catalog, &schema, &table)
        .and_then(|n| wb.parent_node_id(&n.id))
        .unwrap_or_default();
    let save_pressed = ui.shortcut_pressed(Shortcut::command('s')) && column_editor.is_none();
    let mut save_design = false;
    let mut save_sql = false;

    let open_editor = |mode: ColumnEditMode,
                       selected: Option<usize>,
                       form: &mut Option<ColumnEditor>,
                       ui: &mut Ui<'_>| {
        let mut initial = match mode {
            ColumnEditMode::Add => new_column(default_type_idx(mysql, "VARCHAR(64)")),
            ColumnEditMode::Modify => selected
                .and_then(|i| columns.get(i))
                .map(ColumnEditor::from_column)
                .unwrap_or_else(|| new_column(default_type_idx(mysql, "VARCHAR(64)"))),
        };
        initial.mode = mode;
        initial.type_idx = default_type_idx(mysql, &initial.type_name);
        *form = Some(initial);
        ui.open_dialog("column-editor");
    };

    ui.column().w_fill().h_fill().gap(6).children(|ui| {
        // Toolbar
        ui.row().w_fill().gap(6).px(8).py(4).items_center().children(|ui| {
            ui.text(&full_name).font_bold();
            ui.text(format!(
                "{} 个字段 · {} 个主键 · {} 个索引 · {} 个外键",
                columns.len(),
                pk_count,
                index_count,
                foreign_keys.len()
            ))
            .text_sm()
            .muted();
            ui.spacer();
            if ui.button("刷新").icon(IconName::Refresh).small().tooltip("重新加载表结构").clicked() {
                design_mode = false;
                wb.send_structure_requests(tab_id);
            }
            if ui.button("打开数据").icon(IconName::Table).small().clicked() {
                let node = wb.find_node_for_table(&conn_id, &catalog, &schema, &table)
                    .unwrap_or_else(|| DbNode {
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
                    });
                wb.open_data_tab(&node);
            }
            if ui.button("复制 DDL").icon(IconName::Copy).small().clicked() {
                ui.copy_text(&ddl);
                wb.toast = Some(("DDL 已复制到剪贴板".into(), false));
            }
            if ui.button("结构变更").icon(IconName::Edit).small().clicked() {
                sub_tab = 4;
            }
        });

        ui.tabs(
            &mut sub_tab,
            &[
                (0, format!("字段 ({})", columns.len())),
                (1, format!("索引 ({})", index_count)),
                (2, format!("外键 ({})", foreign_keys.len())),
                (3, "DDL".to_string()),
                (4, "变更 SQL".to_string()),
            ],
        );

        match sub_tab {
            0 => {
                if design_mode {
                    ui.row().w_fill().gap(6).px(8).py(2).items_center().children(|ui| {
                        if ui.button("添加列").icon(IconName::Plus).small().clicked() {
                            design_columns.push(new_column(default_type_idx(mysql, "VARCHAR(64)")));
                        }
                        if ui.button("放弃修改").small().clicked() {
                            design_mode = false;
                            design_columns.clear();
                            design_original.clear();
                            status = "已放弃结构修改".into();
                        }
                        ui.spacer();
                        ui.text("Ctrl+S 保存").text_sm().muted();
                        if ui.button("保存结构").icon(IconName::Save).primary().small().clicked() {
                            save_design = true;
                        }
                    });
                    let cols = [
                        TableColumn::new("#").w(44),
                        TableColumn::new("名称").w(150).resizable(),
                        TableColumn::new("类型").w(150).resizable(),
                        TableColumn::new("可空").w(50),
                        TableColumn::new("主键").w(50),
                        TableColumn::new("默认值").w(120).resizable(),
                        TableColumn::new("注释").w(140).resizable(),
                        TableColumn::new("").w(36),
                    ];
                    let mut remove_row = None;
                    ui.table(&cols, design_columns.len())
                        .h_fill()
                        .row_height(crate::ui::GRID_ROW_HEIGHT)
                        .scrollbar_gutter()
                        .column_widths(&mut column_widths)
                        .show(|row, i| {
                            let col = &mut design_columns[i];
                            let row_options: Vec<(usize, String)> = type_options(mysql, Some(&col.type_name))
                                .into_iter()
                                .filter(|(_, name)| name != CUSTOM_TYPE)
                                .collect();
                            col.type_idx = type_index_for(&col.type_name, &row_options);
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text(format!("{}", i + 1)).text_sm().muted();
                            });
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text_input(&mut col.name).placeholder("列名").mono().w_fill();
                            });
                            crate::ui::grid_cell(row, false, |ui| {
                                if ui.select(&mut col.type_idx, &row_options).w_fill().changed() {
                                    sync_type_from_index(col, &row_options);
                                }
                            });
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.checkbox(&mut col.nullable, "");
                            });
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.checkbox(&mut col.primary_key, "");
                            });
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text_input(&mut col.default_value).mono().w_fill();
                            });
                            crate::ui::grid_cell(row, false, |ui| {
                                ui.text_input(&mut col.remark).w_fill();
                            });
                            crate::ui::grid_cell(row, true, |ui| {
                                if ui.button("").icon(IconName::Trash).ghost().small().clicked() {
                                    remove_row = Some(i);
                                }
                            });
                        });
                    if let Some(i) = remove_row {
                        if i < design_columns.len() {
                            design_columns.remove(i);
                        }
                    }
                } else {
                    ui.row().w_fill().gap(6).px(8).py(2).items_center().children(|ui| {
                        if ui.button("添加字段…").icon(IconName::Plus).small().clicked() {
                            open_editor(ColumnEditMode::Add, selected_column, &mut column_editor, ui);
                        }
                        if ui.button("修改字段…").icon(IconName::Edit).small()
                            .disabled(selected_column.is_none()).clicked()
                        {
                            open_editor(ColumnEditMode::Modify, selected_column, &mut column_editor, ui);
                        }
                        if ui.button("删除字段").icon(IconName::Trash).small()
                            .disabled(selected_column.is_none()).clicked()
                        {
                            if let Some(col) = selected_column.and_then(|i| columns.get(i)) {
                                append_change_sql(
                                    &mut change_sql,
                                    &util::alter_drop_column(&catalog, &schema, &table, &quote, &col.name),
                                );
                                sub_tab = 4;
                                wb.toast = Some(("已生成 DROP COLUMN 语句，请在「变更 SQL」确认执行".into(), false));
                            }
                        }
                        ui.spacer();
                        if ui.button("设计表").icon(IconName::Layers).primary().small().clicked() {
                            design_original = columns.iter().map(ColumnEditor::from_column).collect();
                            for c in &mut design_original {
                                c.type_idx = default_type_idx(mysql, &c.type_name);
                            }
                            design_columns = design_original.clone();
                            design_mode = true;
                            status = "设计态：可编辑列定义与类型，Ctrl+S 保存".into();
                        }
                    });
                    let cols = [
                        TableColumn::new("#").w(48),
                        TableColumn::new("名称").w(170).resizable(),
                        TableColumn::new("类型").w(150).resizable(),
                        TableColumn::new("可空").w(56),
                        TableColumn::new("主键").w(56),
                        TableColumn::new("自增").w(56),
                        TableColumn::new("默认值").w(130).resizable(),
                        TableColumn::new("注释").w_fill(),
                    ];
                    ui.resizable(&mut split)
                        .vertical()
                        .size_second()
                        .min(120.0)
                        .first(|ui| {
                            let muted = ui.theme().muted_foreground;
                            ui.table(&cols, columns.len())
                                .h_fill()
                                .row_height(crate::ui::GRID_ROW_HEIGHT)
                                .scrollbar_gutter()
                                .column_widths(&mut column_widths)
                                .selected(&mut selected_column)
                                .show(|row, i| {
                                    let c = &columns[i];
                                    crate::ui::grid_cell(row, false, |ui| {
                                        ui.text(c.ordinal.to_string()).text_sm().muted();
                                    });
                                    crate::ui::grid_cell(row, false, |ui| {
                                        if c.primary_key {
                                            ui.icon(IconName::Key).text_color(muted);
                                        }
                                        ui.text(&c.name).mono();
                                    });
                                    crate::ui::grid_cell(row, false, |ui| {
                                        ui.text(format_type(c)).mono();
                                    });
                                    crate::ui::grid_cell(row, false, |ui| {
                                        ui.text(if c.nullable { "是" } else { "否" });
                                    });
                                    crate::ui::grid_cell(row, false, |ui| {
                                        ui.text(if c.primary_key { "PK" } else { "" });
                                    });
                                    crate::ui::grid_cell(row, false, |ui| {
                                        ui.text(if c.auto_increment { "是" } else { "" });
                                    });
                                    crate::ui::grid_cell(row, false, |ui| {
                                        ui.text(&c.default_value).muted();
                                    });
                                    crate::ui::grid_cell(row, true, |ui| {
                                        ui.text(&c.remark).muted();
                                    });
                                });
                        })
                        .second(|ui| {
                            ui.column().w_fill().h_fill().gap(6).px(8).py(4).children(|ui| {
                                if let Some(idx) = selected_column {
                                    if let Some(c) = columns.get(idx) {
                                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                                            ui.text("列详情").text_sm().muted();
                                            ui.text(&c.name).mono().font_bold();
                                            ui.spacer();
                                            if ui.button("复制列名").icon(IconName::Copy).small().clicked() {
                                                ui.copy_text(&c.name);
                                            }
                                        });
                                        ui.row().w_fill().gap(16).items_center().children(|ui| {
                                            ui.text(format!("序号 {}", c.ordinal)).text_sm().muted();
                                            ui.text(format!("JDBC 类型 {}", c.jdbc_type)).text_sm().muted();
                                            ui.text(format!("类型 {}", format_type(c))).text_sm();
                                            ui.text(if c.nullable { "允许 NULL" } else { "NOT NULL" })
                                                .text_sm()
                                                .muted();
                                            if c.primary_key {
                                                ui.text("主键").text_sm();
                                            }
                                            if c.auto_increment {
                                                ui.text("自增").text_sm();
                                            }
                                        });
                                        ui.row().w_fill().gap(16).items_center().children(|ui| {
                                            ui.text("默认值").text_sm().muted().w(56);
                                            ui.text(if c.default_value.is_empty() { "—" } else { &c.default_value })
                                                .mono()
                                                .w(180);
                                            ui.text("注释").text_sm().muted().w(40);
                                            ui.text(if c.remark.is_empty() { "—" } else { &c.remark })
                                                .muted()
                                                .w_fill();
                                        });
                                    }
                                } else {
                                    ui.text("选中一行字段以查看详细信息").text_sm().muted();
                                }
                            });
                        });
                }
            }
            1 => {
                let cols = [
                    TableColumn::new("索引名").w(200).resizable(),
                    TableColumn::new("字段").w(180).resizable(),
                    TableColumn::new("唯一").w(70),
                    TableColumn::new("序号").w(70),
                    TableColumn::new("类型").w_fill(),
                ];
                ui.table(&cols, indexes.len())
                    .h_fill()
                    .row_height(crate::ui::GRID_ROW_HEIGHT)
                    .scrollbar_gutter()
                    .show(|row, i| {
                        let idx = &indexes[i];
                        crate::ui::grid_cell(row, false, |ui| { ui.text(&idx.name).mono(); });
                        crate::ui::grid_cell(row, false, |ui| { ui.text(&idx.column).mono(); });
                        crate::ui::grid_cell(row, false, |ui| { ui.text(if idx.unique { "是" } else { "否" }); });
                        crate::ui::grid_cell(row, false, |ui| { ui.text(idx.ordinal.to_string()); });
                        crate::ui::grid_cell(row, true, |ui| { ui.text(idx.r#type.to_string()).muted(); });
                    });
            }
            2 => {
                let cols = [
                    TableColumn::new("外键名").w(180).resizable(),
                    TableColumn::new("本表字段").w(160).resizable(),
                    TableColumn::new("引用表").w(200).resizable(),
                    TableColumn::new("引用字段").w(160).resizable(),
                    TableColumn::new("引用库 / Schema").w_fill(),
                ];
                ui.table(&cols, foreign_keys.len())
                    .h_fill()
                    .row_height(crate::ui::GRID_ROW_HEIGHT)
                    .scrollbar_gutter()
                    .show(|row, i| {
                        let fk = &foreign_keys[i];
                        crate::ui::grid_cell(row, false, |ui| { ui.text(&fk.name).mono(); });
                        crate::ui::grid_cell(row, false, |ui| { ui.text(&fk.fk_column).mono(); });
                        crate::ui::grid_cell(row, false, |ui| {
                            ui.text(fk_target_table(&fk.pk_schema, &fk.pk_table)).mono();
                        });
                        crate::ui::grid_cell(row, false, |ui| { ui.text(&fk.pk_column).mono(); });
                        crate::ui::grid_cell(row, true, |ui| {
                            let target = match (&fk.pk_catalog, &fk.pk_schema) {
                                (Some(c), Some(s)) => format!("{c}.{s}"),
                                (Some(c), None) => c.clone(),
                                (None, Some(s)) => s.clone(),
                                (None, None) => String::new(),
                            };
                            ui.text(target).muted();
                        });
                    });
            }
            3 => {
                ui.row().w_fill().gap(6).px(8).py(2).items_center().children(|ui| {
                    ui.text("建表语句（只读参考）").text_sm().muted();
                    ui.spacer();
                    if ui.button("复制").icon(IconName::Copy).small().clicked() {
                        ui.copy_text(&ddl);
                        wb.toast = Some(("DDL 已复制到剪贴板".into(), false));
                    }
                    if ui.button("在 SQL 编辑器打开").icon(IconName::Code).small().clicked() {
                        wb.open_sql_tab(Some(conn_id.clone()), ddl.clone());
                    }
                });
                if ddl.trim().is_empty() {
                    ui.empty("暂无 DDL")
                        .description("正在加载，或当前数据库不支持 DDL 反查");
                } else {
                    ui.textarea(&mut ddl).mono().h_fill().read_only();
                }
            }
            _ => {
                ui.row().w_fill().gap(6).px(8).py(2).items_center().children(|ui| {
                    if ui.button("添加字段…").icon(IconName::Plus).small().clicked() {
                        open_editor(ColumnEditMode::Add, selected_column, &mut column_editor, ui);
                    }
                    if ui.button("修改字段…").icon(IconName::Edit).small()
                        .disabled(selected_column.is_none()).clicked()
                    {
                        open_editor(ColumnEditMode::Modify, selected_column, &mut column_editor, ui);
                    }
                    if ui.button("删除字段").icon(IconName::Trash).small()
                        .disabled(selected_column.is_none()).clicked()
                    {
                        if let Some(col) = selected_column.and_then(|i| columns.get(i)) {
                            append_change_sql(
                                &mut change_sql,
                                &util::alter_drop_column(&catalog, &schema, &table, &quote, &col.name),
                            );
                        }
                    }
                    if ui.button("重命名表…").icon(IconName::Edit).small().clicked() {
                        append_change_sql(
                            &mut change_sql,
                            &util::rename_table_sql(&catalog, &schema, &table, &quote, mysql, "new_table_name"),
                        );
                        wb.toast = Some(("已生成重命名语句，请修改新表名后执行".into(), false));
                    }
                    ui.spacer();
                    if ui.button("清空").small().clicked() {
                        change_sql.clear();
                    }
                    if ui.button("在 SQL 编辑器打开").icon(IconName::Code).small().clicked() {
                        wb.open_sql_tab(Some(conn_id.clone()), change_sql.clone());
                    }
                    if ui.button("保存并执行").icon(IconName::Save).primary().small().clicked() {
                        save_sql = true;
                    }
                });
                ui.textarea(&mut change_sql)
                    .mono()
                    .h_fill()
                    .placeholder("在此编辑或粘贴 ALTER TABLE 语句，然后点击「保存并执行」或按 Ctrl+S…");
            }
        }

        ui.row().w_fill().px(8).py(2).children(|ui| {
            ui.text(&status).text_sm().muted();
        });
    });

    if save_design || (save_pressed && sub_tab == 0 && design_mode) {
        let stmts = build_design_changes(
            &design_original, &design_columns, &catalog, &schema, &table, &quote, mysql,
        );
        if stmts.is_empty() {
            wb.toast = Some(("表结构没有改动".into(), false));
        } else {
            change_sql = stmts.join("\n");
            let mutation = MutationContext {
                conn_id: conn_id.clone(),
                catalog: catalog.clone(),
                schema: schema.clone(),
                parent_id: parent_id.clone(),
                structure_tab_id: Some(tab_id),
                data_tab_id: None,
                close_table: None,
                success_message: format!("已保存 {full_name} 的结构变更"),
            };
            wb.request_mutation(tab_id, conn_id.clone(), change_sql.clone(), mutation);
            status = "已提交结构变更，等待确认".into();
        }
    }
    if save_sql || (save_pressed && sub_tab == 4) {
        let mutation = MutationContext {
            conn_id: conn_id.clone(),
            catalog: catalog.clone(),
            schema: schema.clone(),
            parent_id: parent_id.clone(),
            structure_tab_id: Some(tab_id),
            data_tab_id: None,
            close_table: None,
            success_message: format!("已执行 {full_name} 的结构变更"),
        };
        wb.request_mutation(tab_id, conn_id.clone(), change_sql.clone(), mutation);
    }

    if column_editor.is_some() && !ui.is_dialog_open("column-editor") {
        ui.open_dialog("column-editor");
    }
    if let Some(mut form) = column_editor.clone() {
        if ui.dialog_dismissed("column-editor") {
            column_editor = None;
        }
        let title = match form.mode {
            ColumnEditMode::Add => "添加字段",
            ColumnEditMode::Modify => "修改字段",
        };
        let options = type_options(mysql, Some(&form.type_name));
        form.type_idx = type_index_for(&form.type_name, &options);
        let mut submit = false;
        ui.dialog("column-editor").title(title).children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.field("列名").children(|ui| {
                    ui.text_input(&mut form.name).placeholder("例如 user_name").mono().autofocus();
                });
                ui.field("类型").children(|ui| {
                    if ui.select(&mut form.type_idx, &options).changed() {
                        sync_type_from_index(&mut form, &options);
                    }
                    ui.text_input(&mut form.type_name).mono()
                        .placeholder("可从下拉选择或自定义类型");
                });
                ui.row().w_fill().gap(12).children(|ui| {
                    ui.checkbox(&mut form.nullable, "允许 NULL");
                    ui.checkbox(&mut form.primary_key, "主键");
                });
                ui.field("默认值").children(|ui| {
                    ui.text_input(&mut form.default_value).placeholder("留空表示无默认值").mono();
                });
                if mysql {
                    ui.field("注释").children(|ui| {
                        ui.text_input(&mut form.remark).placeholder("字段说明（可选）");
                    });
                }
                ui.text("将生成可审查的 ALTER TABLE 语句，不会立即写库。")
                    .text_sm()
                    .muted();
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button("取消").small().clicked() {
                        column_editor = None;
                        ui.close_dialog("column-editor");
                    }
                    if ui.button("生成 SQL").primary().small().clicked() {
                        submit = true;
                    }
                });
            });
        });
        if submit {
            if form.name.trim().is_empty() {
                wb.toast = Some(("请填写列名".into(), true));
            } else {
                let sql = match form.mode {
                    ColumnEditMode::Add => {
                        util::alter_add_column(&catalog, &schema, &table, &quote, mysql, &form)
                    }
                    ColumnEditMode::Modify => {
                        util::alter_modify_column(&catalog, &schema, &table, &quote, mysql, &form)
                    }
                };
                append_change_sql(&mut change_sql, &sql);
                sub_tab = 4;
                column_editor = None;
                ui.close_dialog("column-editor");
            }
        }
        // Persist in-progress edits (type selection, name, flags, default, remark) across frames.
        if column_editor.is_some() {
            column_editor = Some(form);
        }
    }

    if let Some(t) = wb.tabs.iter_mut().find(|t| t.id == tab_id) {
        if let TabKind::Structure(s) = &mut t.kind {
            s.sub_tab = sub_tab;
            s.ddl = ddl;
            s.change_sql = change_sql;
            s.column_editor = column_editor;
            s.design_mode = design_mode;
            s.design_columns = design_columns;
            s.design_original = design_original;
            s.selected_column = selected_column;
            s.column_widths = column_widths;
            s.split = split;
            s.status = status;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::protocol::ColumnInfo;

    #[test]
    fn formats_column_type() {
        use crate::bridge::protocol::ColumnInfo;
        let c = ColumnInfo {
            type_name: "VARCHAR".into(),
            size: 64,
            ..Default::default()
        };
        assert_eq!(format_type(&c), "VARCHAR(64)");
        let d = ColumnInfo {
            type_name: "DECIMAL".into(),
            size: 10,
            decimal_digits: 2,
            ..Default::default()
        };
        assert_eq!(format_type(&d), "DECIMAL(10,2)");
    }

    #[test]
    fn design_changes_generate_add_modify_and_drop() {
        let mut old = ColumnEditor::from_column(&ColumnInfo {
            name: "name".into(),
            type_name: "VARCHAR".into(),
            size: 32,
            nullable: true,
            ..Default::default()
        });
        old.type_idx = 0;
        let mut dropped = old.clone();
        dropped.name = "legacy".into();
        dropped.type_name = "INT".into();
        let mut modified = old.clone();
        modified.type_name = "VARCHAR(128)".into();
        let mut added = new_column(0);
        added.name = "note".into();
        added.type_name = "TEXT".into();

        let stmts = build_design_changes(
            &[old, dropped],
            &[modified, added],
            &Some("db".into()),
            &None,
            "t",
            "`",
            true,
        );
        assert_eq!(stmts.len(), 3, "drop, modify, add: {stmts:?}");
        assert!(stmts.iter().any(|s| s.contains("DROP COLUMN `legacy`")));
        assert!(stmts.iter().any(|s| s.contains("MODIFY COLUMN `name` VARCHAR(128)")));
        assert!(stmts.iter().any(|s| s.contains("ADD COLUMN `note` TEXT")));
    }

    #[test]
    fn existing_column_type_is_not_custom_and_selection_changes_ddl() {
        let mut col = ColumnEditor::from_column(&ColumnInfo {
            name: "nick_name".into(),
            type_name: "VARCHAR".into(),
            size: 30,
            ..Default::default()
        });
        let mut opts = type_options(true, Some(&col.type_name));
        col.type_idx = type_index_for(&col.type_name, &opts);
        assert_eq!(opts[col.type_idx].1, "VARCHAR(30)");

        // Selecting a preset immediately updates the column type.
        let varchar64 = type_index_for("VARCHAR(64)", &opts);
        col.type_idx = varchar64;
        sync_type_from_index(&mut col, &opts);
        assert_eq!(col.type_name, "VARCHAR(64)");

        // A custom type stays intact across re-derived options.
        opts = type_options(true, Some("NUMERIC(12,4)"));
        let mut custom = ColumnEditor::from_column(&ColumnInfo {
            name: "amount".into(),
            type_name: "NUMERIC".into(),
            size: 12,
            decimal_digits: 4,
            ..Default::default()
        });
        custom.type_idx = type_index_for("NUMERIC(12,4)", &opts);
        sync_type_from_index(&mut custom, &opts);
        assert_eq!(custom.type_name, "NUMERIC(12,4)");
        // Selecting a preset still overrides the custom type.
        custom.type_idx = type_index_for("DECIMAL(10,2)", &opts);
        sync_type_from_index(&mut custom, &opts);
        assert_eq!(custom.type_name, "DECIMAL(10,2)");

        let stmts = build_design_changes(
            std::slice::from_ref(&ColumnEditor::from_column(&ColumnInfo {
                name: "nick_name".into(),
                type_name: "VARCHAR".into(),
                size: 30,
                ..Default::default()
            })),
            std::slice::from_ref(&col),
            &Some("db".into()),
            &None,
            "sys_user",
            "`",
            true,
        );
        assert!(stmts.iter().any(|s| s.contains("MODIFY COLUMN `nick_name` VARCHAR(64)")));
    }
}
