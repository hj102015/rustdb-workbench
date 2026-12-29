//! 窗口外壳、设置页与只读面板的界面流程测试。

mod common;

use common::*;

#[test]
fn connection_export_dialog_lists_connections_and_clears_selection() {
    let _iso = Isolated::new("conn-io");
    let mut wb = Workbench::new();
    wb.config.connections = vec![
        ConnectionProfile {
            id: "a".into(),
            name: "订单库".into(),
            ..Default::default()
        },
        ConnectionProfile {
            id: "b".into(),
            name: "报表库".into(),
            ..Default::default()
        },
    ];
    wb.open_connections_tab();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "导出配置",
        Some(Role::Button)
    ));
    let io = wb.conn_io.dialog.as_ref().expect("export dialog state");
    assert_eq!(io.selected.len(), 2);

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "全不选",
        Some(Role::Button)
    ));
    assert!(wb.conn_io.dialog.as_ref().unwrap().selected.is_empty());

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "全选",
        Some(Role::Button)
    ));
    assert_eq!(wb.conn_io.dialog.as_ref().unwrap().selected.len(), 2);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "取消",
        Some(Role::Button)
    ));
    assert!(wb.conn_io.dialog.is_none());
}

#[test]
fn settings_and_connections_tabs_switch_and_render() {
    let _iso = Isolated::new("tabs");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    wb.open_connections_tab();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());

    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(wb.tabs[wb.active_tab].title, "连接管理");
    assert!(colors_in_main(&target) > 4);

    // Switch by clicking the "设置" tab in the tab bar.
    let tab_ids = node_ids(&ctx, "设置", Some(Role::Tab));
    assert!(!tab_ids.is_empty(), "settings tab button not found");
    assert!(click(&mut ctx, &mut target, &mut wb, tab_ids[0]));
    assert_eq!(wb.tabs[wb.active_tab].title, "设置");
    assert!(colors_in_main(&target) > 4);

    let conn_ids = node_ids(&ctx, "连接管理", Some(Role::Tab));
    assert!(!conn_ids.is_empty(), "connections tab button not found");
    assert!(click(&mut ctx, &mut target, &mut wb, conn_ids[0]));
    assert_eq!(wb.tabs[wb.active_tab].title, "连接管理");
}

#[test]
fn about_tab_shows_version_and_github_url() {
    let _iso = Isolated::new("about");
    let mut wb = Workbench::new();
    wb.open_or_focus_tab(
        |k| matches!(k, TabKind::About),
        |id| Tab::new(id, "关于", TabKind::About),
    );
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(!node_ids(&ctx, env!("CARGO_PKG_REPOSITORY"), Some(Role::Button)).is_empty());
    assert!(colors_in_main(&target) > 4);
}

#[test]
fn settings_preferences_save_persists_values() {
    let _iso = Isolated::new("settings");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    let inputs = text_inputs(&ctx);
    // 0 = sidebar search, 1 = java path, 2 = driver class, 3 = driver paths,
    // 4 = page size, 5 = timeout.
    assert!(inputs.len() >= 6, "expected settings inputs");
    assert!(set_value(&mut ctx, &mut target, &mut wb, inputs[4], "321"));
    assert!(set_value(&mut ctx, &mut target, &mut wb, inputs[5], "77"));
    assert_eq!(wb.settings_form.page_size_edit, "321");
    assert_eq!(wb.settings_form.timeout_edit, "77");
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "保存偏好",
        Some(Role::Button)
    ));
    assert_eq!(wb.config.settings.page_size, 321);
    assert_eq!(wb.config.settings.query_timeout, 77);
}

#[test]
fn tab_manager_closes_every_selected_tab_at_once() {
    let _iso = Isolated::new("tab-manager");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    wb.open_connections_tab();
    wb.open_sql_tab(None, "SELECT 1".into());
    let total = wb.tabs.len();
    assert_eq!(total, 4, "初始 SQL 编辑器 + 设置 + 连接管理 + 新 SQL");
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    // 状态栏的「标签页 N」按钮打开「标签页管理」。
    let label = format!("标签页 {total}");
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        &label,
        Some(Role::Button)
    ));
    assert!(wb.tab_manager.is_some());

    // 全选后一次关掉全部标签页。
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "全选",
        Some(Role::Button)
    ));
    assert_eq!(wb.tab_manager.as_ref().unwrap().selected.len(), total);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "关闭选中",
        Some(Role::Button)
    ));
    assert!(wb.tabs.is_empty());
    assert!(wb.tab_manager.is_none());

    // 全部关闭后主区域给出空状态入口，而不是一片空白。
    render(&mut ctx, &mut target, &mut wb);
    assert!(wb.tabs.is_empty());
    assert!(!node_ids(&ctx, "新建 SQL 查询", Some(Role::Button)).is_empty());
}

#[test]
fn tab_manager_closes_only_the_checked_tabs() {
    let _iso = Isolated::new("tab-manager-partial");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    let total = wb.tabs.len();
    assert_eq!(total, 2);
    // 回到初始 SQL 编辑器，避免活动页在列表里带上「（当前）」后缀。
    wb.active_tab = 0;
    wb.open_tab_manager();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    // 只勾选「设置」页，关闭后初始 SQL 编辑器仍在。
    let checked = node_ids(&ctx, "设置", Some(Role::CheckBox));
    assert_eq!(
        checked.len(),
        1,
        "tab manager should list one checkbox per tab"
    );
    assert!(click(&mut ctx, &mut target, &mut wb, checked[0]));
    assert_eq!(wb.tab_manager.as_ref().unwrap().selected.len(), 1);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "关闭选中",
        Some(Role::Button)
    ));
    assert_eq!(wb.tabs.len(), 1);
    assert_eq!(wb.tabs[0].title, "SQL 编辑器");
    assert!(wb.tab_manager.is_none());
}

/// 在标签栏上按右键，直到弹出批量关闭菜单；`title` 指定要右键的那个标签页。
/// 标签页的坐标随布局浮动，所以逐点试探；右键同时会把该标签页设为当前页。
fn right_click_tab(
    ctx: &mut Context,
    target: &mut Offscreen,
    wb: &mut Workbench,
    title: &str,
) -> bool {
    for y in (60..140).step_by(4) {
        let mut x = 280.0;
        while x < 900.0 {
            ctx.input.pointer = Some((x, y as f32));
            ctx.frame(target, wb);
            ctx.input.secondary = true;
            ctx.frame(target, wb);
            ctx.input.secondary = false;
            ctx.frame(target, wb);
            if !node_ids(ctx, "关闭非当前标签页", None).is_empty() {
                if wb.tabs.get(wb.active_tab).map(|t| t.title.as_str()) == Some(title) {
                    return true;
                }
                // 右键到了别的标签页：点空白处收起菜单，继续找。
                ctx.input.pointer = Some((640.0, 500.0));
                ctx.frame(target, wb);
                ctx.input.pressed = true;
                ctx.frame(target, wb);
                ctx.input.pressed = false;
                ctx.frame(target, wb);
            }
            x += 20.0;
        }
    }
    false
}

#[test]
fn tab_right_click_menu_closes_the_other_tabs() {
    let _iso = Isolated::new("tab-menu-others");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    wb.open_connections_tab();
    wb.open_sql_tab(None, "SELECT 1".into());
    assert_eq!(wb.tabs.len(), 4);
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(
        right_click_tab(&mut ctx, &mut target, &mut wb, "SQL 编辑器"),
        "右键应弹出批量关闭菜单"
    );
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "关闭非当前标签页",
        Some(Role::MenuItem)
    ));
    assert_eq!(wb.tabs.len(), 1);
    assert_eq!(wb.tabs[0].title, "SQL 编辑器");
}

#[test]
fn tab_right_click_menu_closes_tabs_on_both_sides() {
    let _iso = Isolated::new("tab-menu-sides");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    wb.open_connections_tab();
    wb.open_sql_tab(None, "SELECT 1".into());
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(right_click_tab(&mut ctx, &mut target, &mut wb, "连接管理"));
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "关闭左侧全部",
        Some(Role::MenuItem)
    ));
    let titles: Vec<&str> = wb.tabs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, vec!["连接管理", "SQL 编辑器 3"]);

    assert!(right_click_tab(&mut ctx, &mut target, &mut wb, "连接管理"));
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "关闭右侧全部",
        Some(Role::MenuItem)
    ));
    assert_eq!(wb.tabs.len(), 1);
    assert_eq!(wb.tabs[0].title, "连接管理");
}

#[test]
fn tab_right_click_menu_closes_every_tab() {
    let _iso = Isolated::new("tab-menu-all");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(right_click_tab(&mut ctx, &mut target, &mut wb, "设置"));
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "全部关闭",
        Some(Role::MenuItem)
    ));
    assert!(wb.tabs.is_empty());
    // 全部关闭后主区域给出空状态入口，而不是一片空白。
    render(&mut ctx, &mut target, &mut wb);
    assert!(!node_ids(&ctx, "新建 SQL 查询", Some(Role::Button)).is_empty());
}
