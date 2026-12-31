//! 查询历史面板：关键字搜索、按连接筛选与一键恢复到编辑器。

use cpui::Ui;

use crate::app::Workbench;
use crate::db_icons;
use crate::ui::connections::icon_select;

fn connection_name(wb: &Workbench, id: &str) -> String {
    if id.is_empty() {
        return crate::i18n::tr("s0472");
    }
    wb.config
        .connections
        .iter()
        .find(|c| c.id == id)
        .map(|c| c.name.clone())
        .unwrap_or_else(|| crate::i18n::tr("s0014"))
}

fn format_time(secs: u64) -> String {
    if secs == 0 {
        return String::new();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let age = now.saturating_sub(secs);
    if age < 60 {
        crate::i18n::tr("s0473")
    } else if age < 3600 {
        crate::i18n::tr_args("s0893", &[("arg0", &(age / 60))])
    } else if age < 86400 {
        crate::i18n::tr_args("s0894", &[("arg0", &(age / 3600))])
    } else {
        crate::i18n::tr_args("s0895", &[("arg0", &(age / 86400))])
    }
}

pub fn history(wb: &mut Workbench, ui: &mut Ui<'_>) {
    let items = wb.history_records.clone();
    let keyword = wb.history_search.trim().to_ascii_lowercase();
    let filter = wb.history_conn_filter.clone();
    let profiles = wb.config.connections.clone();
    let mut conn_options: Vec<(String, String)> = vec![("".into(), crate::i18n::tr("s0474"))];
    for c in &profiles {
        conn_options.push((c.id.clone(), c.name.clone()));
    }
    let shown: Vec<(usize, &crate::config::HistoryRecord)> = items
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            let conn_ok = match filter.as_str() {
                "" => true,
                "__current__" => wb.active_conn_id().is_none_or(|id| r.conn_id == id),
                other => r.conn_id == other,
            };
            let kw_ok = keyword.is_empty() || r.sql.to_ascii_lowercase().contains(&keyword);
            conn_ok && kw_ok
        })
        .collect();

    ui.column().w_fill().h_fill().gap(8).p(12).children(|ui| {
        ui.row().w_fill().gap(8).children(|ui| {
            ui.heading(crate::i18n::tr("s0185"));
            ui.text(crate::i18n::tr_args(
                "s0896",
                &[("arg0", &(shown.len())), ("arg1", &(items.len()))],
            ))
            .text_sm()
            .muted();
            ui.spacer();
            if ui.button(crate::i18n::tr("s0475")).small().clicked() {
                wb.history.clear();
                wb.history_records.clear();
                wb.save_history();
            }
        });
        ui.row().w_fill().gap(8).children(|ui| {
            ui.text_input(&mut wb.history_search)
                .placeholder(crate::i18n::tr("s0476"))
                .w_fill();
            icon_select(
                ui,
                &mut wb.history_conn_filter,
                &conn_options,
                |id| db_icons::icon_for_conn_id(id, &profiles),
                &mut wb.icon_select_query,
                Some(180.0),
            );
        });
        if shown.is_empty() {
            ui.empty(crate::i18n::tr("s0477"))
                .description(crate::i18n::tr("s0478"));
        } else {
            ui.scroll().w_fill().h_fill().children(|ui| {
                for (i, rec) in shown {
                    ui.key(i, |ui| {
                        ui.card().w_fill().children(|ui| {
                            ui.column().w_fill().gap(6).p(10).children(|ui| {
                                ui.row().w_fill().gap(8).items_center().children(|ui| {
                                    ui.text(format!("#{}", i + 1)).text_sm().muted();
                                    if let Some(profile) =
                                        profiles.iter().find(|c| c.id == rec.conn_id)
                                    {
                                        ui.image(db_icons::bitmap_for_profile(profile))
                                            .size(14, 14);
                                    }
                                    ui.text(connection_name(wb, &rec.conn_id)).text_sm().muted();
                                    let ts = format_time(rec.at);
                                    if !ts.is_empty() {
                                        ui.text(ts).text_sm().muted();
                                    }
                                    ui.spacer();
                                    if ui.button(crate::i18n::tr("s0479")).small().clicked() {
                                        wb.open_sql_tab(wb.active_conn_id(), rec.sql.clone());
                                    }
                                    if ui.button(crate::i18n::tr("s0480")).small().clicked() {
                                        ui.copy_text(&rec.sql);
                                    }
                                });
                                ui.text(&rec.sql).mono().selectable();
                            });
                        });
                    });
                }
            });
        }
    });
}
