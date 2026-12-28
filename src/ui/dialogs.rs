//! 对话框调度：按当前状态挂载各个弹窗。

use super::*;

use cpui::{IconName, Ui};

use crate::app::{Workbench};

pub fn dialogs(wb: &mut Workbench, ui: &mut Ui<'_>) {
    cell_view_dialog(wb, ui);
    crate::ui::structure::object_dialog::object_ddl_dialog(wb, ui);
    // First connection to an SSH host: nothing is trusted (and no credential is sent)
    // until the user compares the fingerprint with the server operator.
    if let Some(prompt) = wb.ssh_trust_prompt().cloned() {
        if ui.dialog_dismissed("ssh-trust") {
            wb.cancel_ssh_trust();
        } else {
            if !ui.is_dialog_open("ssh-trust") {
                ui.open_dialog("ssh-trust");
            }
            let confirmed = ui
                .alert_dialog("ssh-trust", "确认 SSH 主机密钥")
                .description(format!(
                    "首次连接 {}，尚未信任其主机密钥：\n\n{}\n\n请与服务器管理员核对指纹；指纹不符说明可能存在中间人攻击。",
                    prompt.host_key, prompt.fingerprint
                ))
                .confirm("信任并连接")
                .confirmed();
            if confirmed {
                wb.trust_ssh_host();
            }
        }
    }
    if wb.transfer.import.is_some() && ui.dialog_dismissed("import-data") {
        // Esc / 关闭按钮：直接收起向导，避免 Running 阶段被反复重新打开而无法退出。
        let running = wb
            .transfer
            .import
            .as_ref()
            .is_some_and(|d| d.stage == crate::app::ImportStage::Running);
        wb.transfer.import = None;
        if running {
            wb.toast = Some((
                "已关闭导入窗口：当前批次仍会在数据库执行完，后续批次不再发送".into(),
                false,
            ));
        }
    }
    if wb.transfer.import.is_some() && !ui.is_dialog_open("import-data") {
        ui.open_dialog("import-data");
    }
    if wb.transfer.import.is_some() {
        import_dialog::render(wb, ui);
    }
    if let Some((conn_id, file)) = wb.confirm_sql_file.clone() {
        if ui.dialog_dismissed("confirm-sql-file") {
            wb.confirm_sql_file = None;
        }
        if wb.confirm_sql_file.is_some() && !ui.is_dialog_open("confirm-sql-file") {
            ui.open_dialog("confirm-sql-file");
        }
        let confirmed = ui
            .alert_dialog("confirm-sql-file", "执行 SQL 文件？")
            .description(format!(
                "将按分号逐条执行文件 {}，不会开启事务。\n遇错即停；生产库请务必先核对脚本内容。",
                file
            ))
            .confirm("开始执行")
            .confirmed();
        if confirmed {
            wb.confirm_sql_file = None;
            wb.dispatch_execute_file(conn_id, file);
        }
    }
    // A refresh / page / filter change waits here when the data grid has unsaved edits.
    if wb.pending_data_reload.is_some() && !ui.is_dialog_open("discard-data") {
        ui.open_dialog("discard-data");
    }
    if let Some(req) = wb.pending_data_reload.clone() {
        if ui.dialog_dismissed("discard-data") {
            wb.pending_data_reload = None;
        }
        let confirmed = ui
            .alert_dialog("discard-data", "放弃未保存的数据修改？")
            .description(
                "当前数据页有未保存的单元格修改、新增行或删除行。\n继续刷新 / 翻页 / 更改筛选会丢弃这些修改。",
            )
            .confirm("放弃并继续")
            .danger()
            .confirmed();
        if confirmed {
            wb.pending_data_reload = None;
            wb.apply_data_reload(req);
        }
    }

    // Closing tabs uses the same protection: unsaved cell edits are discarded only on confirm.
    if wb.pending_close_tabs.is_some() && !ui.is_dialog_open("discard-tabs") {
        ui.open_dialog("discard-tabs");
    }
    if wb.pending_close_tabs.is_some() {
        if ui.dialog_dismissed("discard-tabs") {
            wb.pending_close_tabs = None;
        }
        let count = wb.pending_close_tabs.as_ref().map(Vec::len).unwrap_or(0);
        if count > 0
            && ui
                .alert_dialog("discard-tabs", "关闭标签页并放弃未保存的修改？")
                .description(format!(
                    "有 {count} 个标签页包含未保存的单元格修改、新增行或删除行。\n关闭后这些修改会丢失。"
                ))
                .confirm("放弃并关闭")
                .danger()
                .confirmed()
        {
            wb.confirm_close_tabs();
        }
    }

    // CPUI only shows a dialog after `open_dialog`, even when its trigger is app state.
    if wb.confirm_sql.is_some() && !ui.is_dialog_open("confirm-sql") {
        ui.open_dialog("confirm-sql");
    }
    if let Some(confirm) = wb.confirm_sql.clone() {
        if ui.dialog_dismissed("confirm-sql") {
            wb.confirm_sql = None;
        }
        let confirmed = ui
            .alert_dialog("confirm-sql", "确认执行写入语句？")
            .description(format!(
                "即将在连接 {} 上执行写入或高风险 SQL：\n{}\n\n请确认已核对语句。",
                confirm.conn_id,
                truncate(&confirm.sql, 260)
            ))
            .confirm("继续执行")
            .danger()
            .confirmed();
        if confirmed {
            wb.confirm_sql = None;
            if let Some(mutation) = confirm.mutation {
                wb.dispatch_mutation(confirm.tab_id, confirm.conn_id, confirm.sql, mutation);
            } else {
                wb.dispatch_sql(confirm.tab_id, confirm.conn_id, confirm.sql, confirm.explain);
            }
        }
    }

    if wb.delete_connection_id.is_some() && !ui.is_dialog_open("delete-connection") {
        ui.open_dialog("delete-connection");
    }
    if let Some(id) = wb.delete_connection_id.clone() {
        if ui.dialog_dismissed("delete-connection") {
            wb.delete_connection_id = None;
        }
        let confirmed = ui
            .alert_dialog("delete-connection", "删除连接？")
            .description("该连接配置将从本地配置文件中移除。")
            .confirm("删除")
            .danger()
            .confirmed();
        if confirmed {
            wb.delete_connection_id = None;
            wb.delete_connection(&id);
        }
    }

    if wb.delete_group_path.is_some() && !ui.is_dialog_open("delete-group") {
        ui.open_dialog("delete-group");
    }
    if let Some(path) = wb.delete_group_path.clone() {
        if ui.dialog_dismissed("delete-group") {
            wb.delete_group_path = None;
        }
        let confirmed = ui
            .alert_dialog("delete-group", "删除分组？")
            .description(format!(
                "将删除分组「{}」及其子分组；其中的连接会移动到上级分组，不会被删除。",
                crate::config::join_group_path(&path)
            ))
            .confirm("删除")
            .danger()
            .confirmed();
        if confirmed {
            wb.delete_group_path = None;
            wb.delete_group(path);
        }
    }

    if wb.snippet_dialog.is_some() && !ui.is_dialog_open("snippet") {
        ui.open_dialog("snippet");
    }
    if let Some(mut dialog) = wb.snippet_dialog.clone() {
        if ui.dialog_dismissed("snippet") {
            wb.snippet_dialog = None;
        }
        let mut submit = false;
        let mut delete = false;
        let mut cancelled = false;
        ui.dialog("snippet").title("编辑 SQL 片段").children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.field("名称").children(|ui| {
                    ui.text_input(&mut dialog.title).placeholder("例如：分页查询").w_fill();
                });
                ui.field("触发前缀").children(|ui| {
                    ui.text_input(&mut dialog.prefix).placeholder("例如：sel").w_fill();
                });
                ui.field("SQL 模板（支持 ${1:列名} 占位符）").children(|ui| {
                    ui.textarea(&mut dialog.body).mono().w_fill().h(150);
                });
                ui.row().w_fill().gap(8).children(|ui| {
                    if dialog.editing.is_some() && ui.button("删除片段").danger().small().clicked() {
                        delete = true;
                    }
                    ui.spacer();
                    if ui.button("取消").small().clicked() { cancelled = true; }
                    if ui.button("保存片段").primary().small().clicked() { submit = true; }
                });
            });
        });
        if cancelled {
            wb.snippet_dialog = None;
            ui.close_dialog("snippet");
        } else if delete {
            if let Some(idx) = dialog.editing { wb.delete_snippet(idx); }
            ui.close_dialog("snippet");
        } else if submit {
            wb.snippet_dialog = Some(dialog);
            if let Err(e) = wb.save_snippet_dialog() {
                wb.toast = Some((e, true));
            } else {
                ui.close_dialog("snippet");
            }
        } else {
            wb.snippet_dialog = Some(dialog);
        }
    }

    if let Some(mut dialog) = wb.group_dialog.clone() {
        if ui.dialog_dismissed("group") {
            wb.group_dialog = None;
        }
        let title = match dialog.mode {
            crate::app::GroupDialogMode::Create => "新建分组",
            crate::app::GroupDialogMode::Rename => "重命名分组",
        };
        let mut submit = false;
        ui.dialog("group").title(title).children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.field("分组路径").children(|ui| {
                    ui.text_input(&mut dialog.path)
                        .placeholder("例如 生产 / 华东 / 核心")
                        .autofocus();
                });
                ui.text("使用 / 分隔可创建任意层级分组。")
                    .text_sm()
                    .muted();
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button("取消").small().clicked() {
                        wb.group_dialog = None;
                        ui.close_dialog("group");
                    }
                    if ui.button("确定").primary().small().clicked() {
                        submit = true;
                    }
                });
            });
        });
        if submit {
            let path = crate::config::split_group_path(&dialog.path);
            match dialog.mode {
                crate::app::GroupDialogMode::Create => wb.create_group(path),
                crate::app::GroupDialogMode::Rename => wb.rename_group(dialog.original, path),
            }
            wb.group_dialog = None;
            ui.close_dialog("group");
        } else {
            wb.group_dialog = Some(dialog);
        }
    }

    if wb.delete_table.is_some() && !ui.is_dialog_open("delete-table") {
        ui.open_dialog("delete-table");
    }
    if let Some(node) = wb.delete_table.clone() {
        if ui.dialog_dismissed("delete-table") {
            wb.delete_table = None;
        }
        let quote = wb
            .conn_quote
            .get(&node.conn_id)
            .cloned()
            .unwrap_or_else(|| "\"".into());
        let target = crate::util::qualified_ident(
            wb.dialect_of(&node.conn_id),
            &node.catalog,
            &node.schema,
            &node.name,
            &quote,
        );
        let verb = if node.kind == crate::model::NodeKind::View
            || node.object_type.eq_ignore_ascii_case("VIEW")
            || node.object_type.eq_ignore_ascii_case("SYSTEM VIEW")
        {
            "DROP VIEW"
        } else {
            "DROP TABLE"
        };
        let confirmed = ui
            .alert_dialog("delete-table", "删除表 / 视图？")
            .description(format!(
                "即将执行：\n{verb} {target};\n\n表结构与数据将被数据库删除，且不可撤销。相关的打开标签页会被关闭。"
            ))
            .confirm("删除")
            .danger()
            .confirmed();
        if confirmed {
            wb.delete_table = None;
            wb.request_delete_table(&node);
        }
    }

    if wb.create_table_dialog.is_some() && !ui.is_dialog_open("create-table") {
        ui.open_dialog("create-table");
    }
    if let Some(mut dialog) = wb.create_table_dialog.clone() {
        if ui.dialog_dismissed("create-table") {
            wb.create_table_dialog = None;
        }
        let mut submit = false;
        let mut cancel = false;
        let mut remove_column = None;
        let quote = wb
            .conn_quote
            .get(&dialog.conn_id)
            .cloned()
            .unwrap_or_else(|| "\"".into());
        let dialect = wb.dialect_of(&dialog.conn_id);
        ui.dialog("create-table").title("新建表").children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.field("表名").children(|ui| {
                    ui.text_input(&mut dialog.name).placeholder("例如 sys_user").mono().autofocus();
                });
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text("列定义").text_sm().muted();
                    ui.spacer();
                    if ui.button("添加列").icon(IconName::Plus).small().clicked() {
                        dialog.columns.push(crate::model::ColumnEditor {
                            mode: crate::model::ColumnEditMode::Add,
                            name: String::new(),
                            type_name: "VARCHAR(64)".into(),
                            type_idx: 0,
                            nullable: true,
                            primary_key: false,
                            default_value: String::new(),
                            remark: String::new(),
                        });
                    }
                    if ui.button("重新生成 SQL").icon(IconName::Refresh).small().clicked() {
                        Workbench::regenerate_create_sql(&mut dialog, &quote, dialect);
                    }
                });
                ui.scroll().h(160).w_fill().children(|ui| {
                    ui.column().w_fill().gap(4).children(|ui| {
                        for i in 0..dialog.columns.len() {
                            let col = &mut dialog.columns[i];
                            ui.row().w_fill().gap(4).items_center().children(|ui| {
                                ui.text_input(&mut col.name).placeholder("列名").mono().w(120);
                                ui.text_input(&mut col.type_name).mono().w(110);
                                ui.checkbox(&mut col.primary_key, "PK");
                                ui.checkbox(&mut col.nullable, "空");
                                if ui.button("").icon(IconName::Trash).ghost().small().clicked() {
                                    remove_column = Some(i);
                                }
                            });
                        }
                    });
                });
                ui.field("CREATE TABLE 语句（可直接编辑）").children(|ui| {
                    let spans = crate::ui::sql_assist::highlight_sql(ui, &dialog.sql);
                    let mut element = ui.textarea(&mut dialog.sql).mono().h(140);
                    for (range, color) in spans {
                        element = element.highlight(range, color);
                    }
                    let resp = element.response();
                    if resp.changed() {
                        dialog.sql_edited = true;
                    }
                });
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button("取消").small().clicked() {
                        cancel = true;
                    }
                    if ui.button("创建表").primary().small().clicked() {
                        submit = true;
                    }
                });
            });
        });
        if let Some(i) = remove_column {
            if i < dialog.columns.len() {
                dialog.columns.remove(i);
            }
        }
        if cancel {
            wb.create_table_dialog = None;
            ui.close_dialog("create-table");
        } else if submit {
            let tab_id = wb.active_tab;
            wb.request_create_table(tab_id, &dialog);
            wb.create_table_dialog = None;
            ui.close_dialog("create-table");
        } else {
            wb.create_table_dialog = Some(dialog);
        }
    }

    if wb.conn_io.pending_import_passphrase.is_some() && !ui.is_dialog_open("import-passphrase") {
        ui.open_dialog("import-passphrase");
    }
    if let Some(path) = wb.conn_io.pending_import_passphrase.clone() {
        let mut pass = wb.conn_io.import_passphrase.clone();
        let mut cancel = false;
        let mut submit = false;
        ui.dialog("import-passphrase").title("输入解密口令").children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.text(format!("文件 {} 已加密，请输入导出时设置的口令。", path.display()))
                    .text_sm()
                    .muted();
                ui.field("解密口令").children(|ui| {
                    ui.text_input(&mut pass).password().autofocus().w_fill();
                });
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button("取消").small().clicked() { cancel = true; }
                    if ui.button("解密并导入").primary().small().clicked() { submit = true; }
                });
            });
        });
        if cancel {
            wb.conn_io.pending_import_passphrase = None;
            wb.conn_io.import_passphrase.clear();
            ui.close_dialog("import-passphrase");
        } else if submit {
            wb.load_connection_import_with_passphrase(&path, Some(&pass));
            if wb.conn_io.pending_import_passphrase.is_none() {
                wb.conn_io.import_passphrase.clear();
                ui.close_dialog("import-passphrase");
            }
        } else {
            wb.conn_io.import_passphrase = pass;
        }
    }

    if wb.conn_io.dialog.is_some() && !ui.is_dialog_open("conn-io") {
        ui.open_dialog("conn-io");
    }
    connections::connection_io_dialog(wb, ui);

    if wb.transfer.export.is_some() && !ui.is_dialog_open("export-sql") {
        ui.open_dialog("export-sql");
    }
    export_sql_dialog(wb, ui);

    if wb.connection_dialog.is_some() {
        connections::connection_dialog(wb, ui);
    }

    // 「标签页管理」：勾选任意标签页后一次关闭。
    if wb.tab_manager.is_some() && ui.dialog_dismissed("tab-manager") {
        wb.tab_manager = None;
    }
    if wb.tab_manager.is_some() && !ui.is_dialog_open("tab-manager") {
        ui.open_dialog("tab-manager");
    }
    if wb.tab_manager.is_some() {
        tab_manager::tab_manager_dialog(wb, ui);
    }
}
