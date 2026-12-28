//! 结构标签页渲染：字段、索引、外键与 DDL。

use super::design::*;
use super::objects::*;

use crate::app::Workbench;

use cpui::{IconName, TableColumn, Ui};

use crate::model::{ColumnEditMode, ColumnEditor, DbNode, FkForm, IndexForm, MutationContext, NodeKind, TabKind};
use crate::util::{self, format_type};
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
    let mut selected_index = s.selected_index;
    let mut selected_fk = s.selected_fk;
    let mut index_form = s.index_form.clone();
    let mut fk_form = s.fk_form.clone();
    let mut options_open = s.options_open;
    let mut table_comment = s.table_comment.clone();
    let mut charset = s.charset.clone();
    let mut collation = s.collation.clone();
    let conn_id = s.conn_id.clone();
    let catalog = s.catalog.clone();
    let schema = s.schema.clone();
    let table = s.table.clone();
    let mut status = s.status.clone();
    let quote = wb.conn_quote.get(&conn_id).cloned().unwrap_or_else(|| "\"".into());
    let dialect = wb.dialect_of(&conn_id);
    let mysql = dialect.uses_mysql_alter();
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
    let save_pressed =
        ui.shortcut_pressed(crate::shortcuts::save_edits_key()) && column_editor.is_none();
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
            if ui.button("表选项 / 注释").icon(IconName::Settings).small().clicked() {
                options_open = !options_open;
            }
            if ui.button("结构变更").icon(IconName::Edit).small().clicked() {
                sub_tab = 4;
            }
        });

        if options_open {
            ui.column().w_fill().gap(6).px(8).py(6).children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text("表注释").w(70).text_sm().muted();
                    ui.text_input(&mut table_comment).placeholder("表级说明（可选）").w_fill();
                    if ui.button("生成注释 SQL").small().clicked() {
                        match comment_sql(dialect, &catalog, &schema, &table, None, &table_comment, &quote) {
                            Some(sql) => {
                                append_change_sql(&mut change_sql, &sql);
                                sub_tab = 4;
                                wb.toast = Some(("已生成表注释 SQL，请在「变更 SQL」确认".into(), false));
                            }
                            None => wb.toast = Some(("当前方言不支持 COMMENT ON，请在变更 SQL 中手工编辑".into(), true)),
                        }
                    }
                });
                let chosen_col = selected_column.and_then(|i| columns.get(i));
                if let Some(c) = chosen_col {
                    let mut col_comment = c.remark.clone();
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(format!("列 {} 注释", c.name)).w(110).text_sm().muted();
                        ui.text_input(&mut col_comment).placeholder("列说明").w_fill();
                        if ui.button("生成列注释 SQL").small().clicked() {
                            match comment_sql(
                                dialect, &catalog, &schema, &table,
                                Some((&c.name, &format_type(c))), &col_comment, &quote,
                            ) {
                                Some(sql) => {
                                    append_change_sql(&mut change_sql, &sql);
                                    sub_tab = 4;
                                }
                                None => wb.toast = Some(("当前方言不支持列注释".into(), true)),
                            }
                        }
                    });
                }
                if mysql {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text("字符集").w(70).text_sm().muted();
                        ui.text_input(&mut charset).placeholder("例如 utf8mb4").w(180).mono();
                        ui.text("排序规则").w(64).text_sm().muted();
                        ui.text_input(&mut collation).placeholder("例如 utf8mb4_general_ci").w(220).mono();
                        if ui.button("生成字符集 SQL").small().clicked() {
                            if let Some(sql) = table_options_sql(dialect, &catalog, &schema, &table, &charset, &collation, &quote) {
                                append_change_sql(&mut change_sql, &sql);
                                sub_tab = 4;
                            }
                        }
                    });
                }
            });
        }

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
                                    &util::alter_drop_column(dialect, &catalog, &schema, &table, &quote, &col.name),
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
                ui.row().w_fill().gap(6).px(8).py(2).items_center().children(|ui| {
                    if ui.button("新建索引…").icon(IconName::Plus).small().clicked() {
                        index_form = Some(IndexForm::default());
                    }
                    if ui.button("删除选中索引").icon(IconName::Trash).small()
                        .disabled(selected_index.and_then(|i| indexes.get(i)).is_none()).clicked()
                    {
                        if let Some(idx) = selected_index.and_then(|i| indexes.get(i)) {
                            append_change_sql(&mut change_sql, &drop_index_sql(dialect, &catalog, &schema, &table, &idx.name, &quote));
                            sub_tab = 4;
                            wb.toast = Some(("已生成 DROP INDEX 语句，请在「变更 SQL」确认".into(), false));
                        }
                    }
                    ui.spacer();
                    ui.text("索引变更生成可审查 DDL，不立即写库").text_sm().muted();
                });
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
                    .selected(&mut selected_index)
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
                ui.row().w_fill().gap(6).px(8).py(2).items_center().children(|ui| {
                    if ui.button("新建外键…").icon(IconName::Plus).small().clicked() {
                        fk_form = Some(FkForm::default());
                    }
                    if ui.button("删除选中外键").icon(IconName::Trash).small()
                        .disabled(selected_fk.and_then(|i| foreign_keys.get(i)).is_none()).clicked()
                    {
                        if let Some(fk) = selected_fk.and_then(|i| foreign_keys.get(i)) {
                            append_change_sql(&mut change_sql, &drop_foreign_key_sql(dialect, &catalog, &schema, &table, &fk.name, &quote));
                            sub_tab = 4;
                            wb.toast = Some(("已生成 DROP CONSTRAINT 语句，请在「变更 SQL」确认".into(), false));
                        }
                    }
                    ui.spacer();
                    ui.text("外键变更生成可审查 DDL，不立即写库").text_sm().muted();
                });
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
                    .selected(&mut selected_fk)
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
                                &util::alter_drop_column(dialect, &catalog, &schema, &table, &quote, &col.name),
                            );
                        }
                    }
                    if ui.button("重命名表…").icon(IconName::Edit).small().clicked() {
                        append_change_sql(
                            &mut change_sql,
                            &util::rename_table_sql(dialect, &catalog, &schema, &table, &quote, "new_table_name"),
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
            &design_original, &design_columns, dialect, &catalog, &schema, &table, &quote,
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
                        util::alter_add_column(dialect, &catalog, &schema, &table, &quote, &form)
                    }
                    ColumnEditMode::Modify => {
                        util::alter_modify_column(dialect, &catalog, &schema, &table, &quote, &form)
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

    if index_form.is_some() && !ui.is_dialog_open("index-editor") {
        ui.open_dialog("index-editor");
    }
    if let Some(mut form) = index_form.clone() {
        if ui.dialog_dismissed("index-editor") {
            index_form = None;
        }
        let mut submit = false;
        ui.dialog("index-editor").title("新建索引").children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.field("索引名").children(|ui| {
                    ui.text_input(&mut form.name).mono().autofocus().placeholder("例如 idx_user_name");
                });
                ui.field("索引列").children(|ui| {
                    ui.text_input(&mut form.columns).mono().placeholder("多个列用逗号分隔，例如 id, name");
                });
                ui.checkbox(&mut form.unique, "唯一索引");
                ui.text("将生成 CREATE INDEX 语句供审查，不立即写库。").text_sm().muted();
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button("取消").small().clicked() { index_form = None; }
                    if ui.button("生成 SQL").primary().small().clicked() { submit = true; }
                });
            });
        });
        if submit {
            let cols: Vec<String> = form.columns.split(',')
                .map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            match create_index_sql(dialect, &catalog, &schema, &table, &form.name, &cols, form.unique, &quote) {
                Ok(sql) => {
                    append_change_sql(&mut change_sql, &sql);
                    sub_tab = 4;
                    index_form = None;
                    ui.close_dialog("index-editor");
                }
                Err(e) => wb.toast = Some((e, true)),
            }
        } else if index_form.is_some() {
            index_form = Some(form);
        }
    }

    if fk_form.is_some() && !ui.is_dialog_open("fk-editor") {
        ui.open_dialog("fk-editor");
    }
    if let Some(mut form) = fk_form.clone() {
        if ui.dialog_dismissed("fk-editor") {
            fk_form = None;
        }
        let mut submit = false;
        ui.dialog("fk-editor").title("新建外键").children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.field("外键名").children(|ui| {
                    ui.text_input(&mut form.name).mono().autofocus().placeholder("例如 fk_orders_user");
                });
                ui.field("本表字段").children(|ui| {
                    ui.text_input(&mut form.fk_column).mono().placeholder("例如 user_id");
                });
                ui.field("引用表").children(|ui| {
                    ui.text_input(&mut form.pk_table).mono().placeholder("例如 users");
                });
                ui.field("引用字段").children(|ui| {
                    ui.text_input(&mut form.pk_column).mono().placeholder("例如 id");
                });
                ui.text("将生成 ALTER TABLE ... ADD CONSTRAINT 语句供审查，不立即写库。")
                    .text_sm().muted();
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button("取消").small().clicked() { fk_form = None; }
                    if ui.button("生成 SQL").primary().small().clicked() { submit = true; }
                });
            });
        });
        if submit {
            match add_foreign_key_sql(
                dialect, &catalog, &schema, &table, &form.name, &form.fk_column,
                &form.pk_table, &form.pk_column, &schema, &quote,
            ) {
                Ok(sql) => {
                    append_change_sql(&mut change_sql, &sql);
                    sub_tab = 4;
                    fk_form = None;
                    ui.close_dialog("fk-editor");
                }
                Err(e) => wb.toast = Some((e, true)),
            }
        } else if fk_form.is_some() {
            fk_form = Some(form);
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
            s.selected_index = selected_index;
            s.selected_fk = selected_fk;
            s.index_form = index_form;
            s.fk_form = fk_form;
            s.options_open = options_open;
            s.table_comment = table_comment;
            s.charset = charset;
            s.collation = collation;
            s.selected_column = selected_column;
            s.column_widths = column_widths;
            s.split = split;
            s.status = status;
        }
    }
}
