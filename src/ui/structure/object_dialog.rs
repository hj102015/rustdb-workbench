//! 数据库对象（库 / Schema / 视图 / 例程 / 触发器）管理对话框。
//!
//! 统一生成可审查 SQL 并送入 SQL 编辑器，不直接执行写操作。

use cpui::Ui;

use crate::app::Workbench;
use crate::model::TabKind;
use crate::ui::structure::objects::{ObjectKind, create_object_template, drop_object_sql, trigger_control_sql};

pub fn object_ddl_dialog(wb: &mut Workbench, ui: &mut Ui<'_>) {
    if wb.object_ddl.is_some() && !ui.is_dialog_open("object-ddl") {
        ui.open_dialog("object-ddl");
    }
    let Some(mut dlg) = wb.object_ddl.clone() else { return };
    if ui.dialog_dismissed("object-ddl") {
        wb.object_ddl = None;
        ui.close_dialog("object-ddl");
        return;
    }
    let kinds: Vec<(usize, String)> = ObjectKind::ALL
        .iter()
        .enumerate()
        .map(|(i, k)| (i, k.label().to_string()))
        .collect();
    let modes = [(0usize, "创建模板"), (1usize, "删除语句"), (2usize, "触发器启停 / 编译")];
    let actions = [(0usize, "启用"), (1usize, "禁用"), (2usize, "编译")];
    let mut submit = false;
    ui.dialog("object-ddl").title("对象管理 · 生成可审查 SQL").children(|ui| {
        ui.column().w_fill().gap(10).children(|ui| {
            ui.row().w_fill().gap(10).children(|ui| {
                ui.text("对象类型").w(70);
                ui.select(&mut dlg.kind_idx, &kinds).w(200);
                ui.text("操作").w(40);
                ui.select(&mut dlg.mode, &modes).w(200);
            });
            if dlg.mode == 2 {
                ui.row().w_fill().gap(10).children(|ui| {
                    ui.text("触发器动作").w(70);
                    ui.select(&mut dlg.trigger_action_idx, &actions).w(200);
                });
            }
            ui.field("对象名称").children(|ui| {
                ui.text_input(&mut dlg.name).mono().autofocus().placeholder("例如 v_active_users");
            });
            let kind = ObjectKind::ALL[dlg.kind_idx.min(ObjectKind::ALL.len() - 1)];
            let quote = wb.conn_quote.get(&dlg.conn_id).cloned().unwrap_or_else(|| "\"".into());
            let dialect = wb.dialect_of(&dlg.conn_id);
            let sql = if dlg.name.trim().is_empty() {
                String::new()
            } else if dlg.mode == 0 {
                create_object_template(kind, dialect, &dlg.catalog, &dlg.schema, &dlg.name, &quote)
            } else if dlg.mode == 1 {
                let table = if kind == ObjectKind::Trigger {
                    wb.tabs.iter().find(|t| t.id == wb.active_tab).and_then(|t| match &t.kind {
                        TabKind::Structure(s) if s.conn_id == dlg.conn_id => Some(s.table.as_str()),
                        _ => None,
                    })
                } else {
                    None
                };
                drop_object_sql(kind, dialect, &dlg.catalog, &dlg.schema, table, &dlg.name, &quote)
            } else {
                let action = ["enable", "disable", "compile"][dlg.trigger_action_idx.min(2)];
                trigger_control_sql(dialect, &dlg.name, action, &quote)
                    .unwrap_or_else(|| "当前方言不支持直接启停 / 编译触发器，请编辑下方 SQL".into())
            };
            ui.textarea(&mut sql.clone()).mono().h(160).read_only();
            ui.text("SQL 将插入编辑器供你检查修改后再执行；删除与触发器操作请务必确认目标连接与 Schema。")
                .text_sm().muted();
            ui.row().w_fill().gap(8).children(|ui| {
                ui.spacer();
                if ui.button("取消").small().clicked() {
                    wb.object_ddl = None;
                    ui.close_dialog("object-ddl");
                }
                if ui.button("在 SQL 编辑器中打开").primary().small()
                    .disabled(dlg.name.trim().is_empty()).clicked()
                {
                    submit = true;
                }
            });
        });
    });
    if submit {
        let kind = ObjectKind::ALL[dlg.kind_idx.min(ObjectKind::ALL.len() - 1)];
        let quote = wb.conn_quote.get(&dlg.conn_id).cloned().unwrap_or_else(|| "\"".into());
        let dialect = wb.dialect_of(&dlg.conn_id);
        let sql = if dlg.mode == 0 {
            create_object_template(kind, dialect, &dlg.catalog, &dlg.schema, &dlg.name, &quote)
        } else if dlg.mode == 1 {
            drop_object_sql(kind, dialect, &dlg.catalog, &dlg.schema, None, &dlg.name, &quote)
        } else {
            let action = ["enable", "disable", "compile"][dlg.trigger_action_idx.min(2)];
            trigger_control_sql(dialect, &dlg.name, action, &quote).unwrap_or_default()
        };
        wb.open_sql_tab(Some(dlg.conn_id.clone()), sql);
        wb.object_ddl = None;
        ui.close_dialog("object-ddl");
    } else {
        wb.object_ddl = Some(dlg);
    }
}
