//! 数据库对象（库 / Schema / 视图 / 例程 / 触发器）管理对话框。
//!
//! 统一生成可审查 SQL 并送入 SQL 编辑器，不直接执行写操作。

use cpui::Ui;

use crate::app::Workbench;
use crate::model::TabKind;
use crate::ui::structure::objects::{
    ObjectKind, create_object_template, drop_object_sql, trigger_control_sql,
};

pub fn object_ddl_dialog(wb: &mut Workbench, ui: &mut Ui<'_>) {
    if wb.object_ddl.is_some() && !ui.is_dialog_open("object-ddl") {
        ui.open_dialog("object-ddl");
    }
    let Some(mut dlg) = wb.object_ddl.clone() else {
        return;
    };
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
    let modes = [
        (0usize, crate::i18n::tr("s0700")),
        (1usize, crate::i18n::tr("s0701")),
        (2usize, crate::i18n::tr("s0702")),
    ];
    let actions = [
        (0usize, crate::i18n::tr("s0703")),
        (1usize, crate::i18n::tr("s0615")),
        (2usize, crate::i18n::tr("s0704")),
    ];
    let mut submit = false;
    ui.dialog("object-ddl")
        .title(crate::i18n::tr("s0705"))
        .children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.row().w_fill().gap(10).children(|ui| {
                    ui.text(crate::i18n::tr("s0706")).w(70);
                    ui.select(&mut dlg.kind_idx, &kinds).w(200);
                    ui.text(crate::i18n::tr("s0612")).w(40);
                    ui.select(&mut dlg.mode, &modes).w(200);
                });
                if dlg.mode == 2 {
                    ui.row().w_fill().gap(10).children(|ui| {
                        ui.text(crate::i18n::tr("s0707")).w(70);
                        ui.select(&mut dlg.trigger_action_idx, &actions).w(200);
                    });
                }
                ui.field(crate::i18n::tr("s0708")).children(|ui| {
                    ui.text_input(&mut dlg.name)
                        .mono()
                        .autofocus()
                        .placeholder(crate::i18n::tr("s0709"));
                });
                let kind = ObjectKind::ALL[dlg.kind_idx.min(ObjectKind::ALL.len() - 1)];
                let quote = wb
                    .conn_quote
                    .get(&dlg.conn_id)
                    .cloned()
                    .unwrap_or_else(|| "\"".into());
                let dialect = wb.dialect_of(&dlg.conn_id);
                let sql = if dlg.name.trim().is_empty() {
                    String::new()
                } else if dlg.mode == 0 {
                    create_object_template(
                        kind,
                        dialect,
                        &dlg.catalog,
                        &dlg.schema,
                        &dlg.name,
                        &quote,
                    )
                } else if dlg.mode == 1 {
                    let table = if kind == ObjectKind::Trigger {
                        wb.tabs
                            .iter()
                            .find(|t| t.id == wb.active_tab)
                            .and_then(|t| match &t.kind {
                                TabKind::Structure(s) if s.conn_id == dlg.conn_id => {
                                    Some(s.table.as_str())
                                }
                                _ => None,
                            })
                    } else {
                        None
                    };
                    drop_object_sql(
                        kind,
                        dialect,
                        &dlg.catalog,
                        &dlg.schema,
                        table,
                        &dlg.name,
                        &quote,
                    )
                } else {
                    let action = ["enable", "disable", "compile"][dlg.trigger_action_idx.min(2)];
                    trigger_control_sql(dialect, &dlg.name, action, &quote)
                        .unwrap_or_else(|| crate::i18n::tr("s0710"))
                };
                ui.textarea(&mut sql.clone()).mono().h(160).read_only();
                ui.text(crate::i18n::tr("s0711")).text_sm().muted();
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                        wb.object_ddl = None;
                        ui.close_dialog("object-ddl");
                    }
                    if ui
                        .button(crate::i18n::tr("s0712"))
                        .primary()
                        .small()
                        .disabled(dlg.name.trim().is_empty())
                        .clicked()
                    {
                        submit = true;
                    }
                });
            });
        });
    if submit {
        let kind = ObjectKind::ALL[dlg.kind_idx.min(ObjectKind::ALL.len() - 1)];
        let quote = wb
            .conn_quote
            .get(&dlg.conn_id)
            .cloned()
            .unwrap_or_else(|| "\"".into());
        let dialect = wb.dialect_of(&dlg.conn_id);
        let sql = if dlg.mode == 0 {
            create_object_template(kind, dialect, &dlg.catalog, &dlg.schema, &dlg.name, &quote)
        } else if dlg.mode == 1 {
            drop_object_sql(
                kind,
                dialect,
                &dlg.catalog,
                &dlg.schema,
                None,
                &dlg.name,
                &quote,
            )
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
