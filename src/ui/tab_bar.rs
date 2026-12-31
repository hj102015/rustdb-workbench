//! 标签栏：自绘标签页，每个标签页都能右键弹出批量关闭菜单。
//!
//! CPUI 的 `tabs` 复合控件不暴露单个标签页的 `Response`，拿不到「右键点在哪个标签页上」，
//! 所以这里自己画：选中、关闭按钮、中键关闭、Delete 关闭都保留，并新增右键菜单。

use cpui::accesskit::Role;
use cpui::{IconName, IconSource, Key, Ui};

use crate::app::Workbench;
use crate::db_icons;
use crate::model::TabKind;

/// What a click, a key or a menu choice in the bar asks for; applied once the bar is laid out.
enum TabAction {
    Select(usize),
    Close(usize),
    CloseOthers(usize),
    CloseLeft(usize),
    CloseRight(usize),
    CloseAll,
    OpenManager,
}

pub(crate) fn tab_conn_id(kind: &TabKind) -> Option<&str> {
    match kind {
        TabKind::SqlEditor(e) => e.conn_id.as_deref(),
        TabKind::DataGrid(d) => Some(&d.conn_id),
        TabKind::Structure(s) => Some(&s.conn_id),
        TabKind::ObjectBrowser(o) => Some(&o.conn_id),
        TabKind::ErDiagram(e) => Some(&e.conn_id),
        TabKind::Source(s) => Some(&s.conn_id),
        _ => None,
    }
}

pub fn tab_bar(wb: &mut Workbench, ui: &mut Ui<'_>) {
    // Tabs can also disappear outside the bar (a dropped table closes its tabs).
    if wb.active_tab >= wb.tabs.len() {
        wb.active_tab = wb.tabs.len().saturating_sub(1);
    }
    let rows: Vec<(usize, String, bool, Option<IconSource>)> = wb
        .tabs
        .iter()
        .enumerate()
        .map(|(pos, tab)| {
            let icon = tab_conn_id(&tab.kind).and_then(|cid| {
                wb.config
                    .connections
                    .iter()
                    .find(|c| c.id == cid)
                    .map(db_icons::icon_for_profile)
            });
            (tab.id, tab.title.clone(), pos == wb.active_tab, icon)
        })
        .collect();
    let count = rows.len();
    let mut actions: Vec<TabAction> = Vec::new();
    let mut active_rect = None;
    // Same height as the tabs widget this bar replaces, so the layout below does not shift.
    let bar_height = ui.theme().control_height;

    let (_, area) = ui
        .scroll()
        .flex_row()
        .w_fill()
        .h(bar_height)
        .gap(2)
        .px(6)
        .items_center()
        .bg_muted()
        .rounded_md()
        .children_with_response(|ui| {
            for (pos, (id, title, active, icon)) in rows.iter().enumerate() {
                ui.key(*id, |ui| {
                    let mut tab = ui.button(title.clone()).small().aria_role(Role::Tab);
                    if let Some(icon) = icon {
                        tab = tab.icon(icon.clone());
                    }
                    // The accent marks the current tab; the others stay quiet until hovered.
                    if *active {
                        tab = tab.primary();
                    } else {
                        tab = tab.ghost();
                    }
                    let resp = tab.response();
                    if resp.clicked() {
                        actions.push(TabAction::Select(*id));
                    }
                    if resp.middle_clicked() || ui.key_pressed_on(&resp, Key::Delete) {
                        actions.push(TabAction::Close(*id));
                    }
                    // Right-clicking makes the tab current, as editors do, so that
                    // 「关闭非当前」 and the left / right actions read relative to it.
                    if resp.secondary_clicked() {
                        actions.push(TabAction::Select(*id));
                    }
                    if *active {
                        active_rect = Some(resp.rect());
                    }
                    ui.context_menu(&resp).children(|ui| {
                        if ui
                            .menu_item(crate::i18n::tr("s0189"))
                            .icon(IconName::Close)
                            .clicked()
                        {
                            actions.push(TabAction::Close(*id));
                        }
                        if ui
                            .menu_item(crate::i18n::tr("s0805"))
                            .icon(IconName::Files)
                            .disabled(count < 2)
                            .clicked()
                        {
                            actions.push(TabAction::CloseOthers(*id));
                        }
                        if ui
                            .menu_item(crate::i18n::tr("s0806"))
                            .icon(IconName::ChevronsLeft)
                            .disabled(pos == 0)
                            .clicked()
                        {
                            actions.push(TabAction::CloseLeft(*id));
                        }
                        if ui
                            .menu_item(crate::i18n::tr("s0807"))
                            .icon(IconName::ChevronsRight)
                            .disabled(pos + 1 >= count)
                            .clicked()
                        {
                            actions.push(TabAction::CloseRight(*id));
                        }
                        if ui
                            .menu_item(crate::i18n::tr("s0808"))
                            .icon(IconName::Trash)
                            .danger()
                            .clicked()
                        {
                            actions.push(TabAction::CloseAll);
                        }
                        ui.menu_separator();
                        if ui
                            .menu_item(crate::i18n::tr("s0516"))
                            .icon(IconName::List)
                            .clicked()
                        {
                            actions.push(TabAction::OpenManager);
                        }
                    });
                    if ui
                        .button("")
                        .icon(IconName::Close)
                        .icon_only()
                        .ghost()
                        .small()
                        .aria_label(crate::i18n::tr("s0809"))
                        .tooltip(crate::i18n::tr("s0235"))
                        .clicked()
                    {
                        actions.push(TabAction::Close(*id));
                    }
                });
            }
        });

    // Bring the selected tab into view when the selection moves; scrolling by hand stays put.
    // The rects are last frame's, so a tab opened this frame needs a few passes to be measured.
    let active_id = wb.active_tab_id();
    if wb.last_active_tab_id != active_id {
        wb.last_active_tab_id = active_id;
        wb.tab_scroll_retry = 4;
    }
    if wb.tab_scroll_retry > 0
        && let (Some(view), Some(metrics), Some(rect)) = (
            ui.scroll_viewport(&area),
            ui.scroll_metrics(&area),
            active_rect,
        )
        && rect.w > 0.0
    {
        let mut offset = metrics.offset;
        if rect.x < view.x {
            offset -= view.x - rect.x;
        } else if rect.right() > view.right() {
            offset += rect.right() - view.right();
        }
        if (offset - metrics.offset).abs() > 0.5 {
            ui.set_scroll_offset(&area, offset.max(0.0));
        } else {
            // Already in view: stop, so a later scroll by hand is not undone.
            wb.tab_scroll_retry = 0;
        }
    }
    wb.tab_scroll_retry = wb.tab_scroll_retry.saturating_sub(1);

    for action in actions {
        match action {
            TabAction::Select(id) => {
                if let Some(pos) = wb.tabs.iter().position(|t| t.id == id) {
                    wb.active_tab = pos;
                }
            }
            TabAction::Close(id) => {
                wb.close_tabs(&[id]);
            }
            TabAction::CloseOthers(id) => {
                wb.close_other_tabs(id);
            }
            TabAction::CloseLeft(id) => {
                wb.close_tabs_left_of(id);
            }
            TabAction::CloseRight(id) => {
                wb.close_tabs_right_of(id);
            }
            TabAction::CloseAll => {
                wb.close_all_tabs();
            }
            TabAction::OpenManager => wb.open_tab_manager(),
        }
    }
}
