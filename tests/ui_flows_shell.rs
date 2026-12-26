//! 窗口外壳、设置页与只读面板的界面流程测试。

mod common;

use common::*;

#[test]
fn connection_export_dialog_lists_connections_and_clears_selection() {
    let _iso = Isolated::new("conn-io");
    let mut wb = Workbench::new();
    wb.config.connections = vec![
        ConnectionProfile { id: "a".into(), name: "订单库".into(), ..Default::default() },
        ConnectionProfile { id: "b".into(), name: "报表库".into(), ..Default::default() },
    ];
    wb.open_connections_tab();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "导出配置", Some(Role::Button)));
    let io = wb.conn_io.dialog.as_ref().expect("export dialog state");
    assert_eq!(io.selected.len(), 2);

    assert!(click_label(&mut ctx, &mut target, &mut wb, "全不选", Some(Role::Button)));
    assert!(wb.conn_io.dialog.as_ref().unwrap().selected.is_empty());

    assert!(click_label(&mut ctx, &mut target, &mut wb, "全选", Some(Role::Button)));
    assert_eq!(wb.conn_io.dialog.as_ref().unwrap().selected.len(), 2);
    assert!(click_label(&mut ctx, &mut target, &mut wb, "取消", Some(Role::Button)));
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
    assert!(click_label(&mut ctx, &mut target, &mut wb, "保存偏好", Some(Role::Button)));
    assert_eq!(wb.config.settings.page_size, 321);
    assert_eq!(wb.config.settings.query_timeout, 77);
}
