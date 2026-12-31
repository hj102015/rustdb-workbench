//! 连接对话框、分组与驱动管理的界面流程测试。

mod common;

use common::*;

#[test]
fn connection_dialog_creates_profile_and_edit_keeps_form_fields() {
    let _iso = Isolated::new("conn");
    let mut wb = Workbench::new();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "新建连接",
        Some(Role::Button)
    ));
    assert!(wb.connection_dialog.is_some());

    let inputs: Vec<NodeId> = ctx
        .accessibility()
        .nodes
        .into_iter()
        .filter(|(_, n)| n.role() == Role::TextInput)
        .map(|(id, _)| id)
        .collect();
    assert!(!inputs.is_empty(), "connection name input not found");
    assert!(set_value(
        &mut ctx,
        &mut target,
        &mut wb,
        inputs[0],
        "本地 MySQL"
    ));
    assert_eq!(wb.connection_dialog.as_ref().unwrap().name, "本地 MySQL");

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "创建",
        Some(Role::Button)
    ));
    assert!(wb.connection_dialog.is_none());
    assert_eq!(wb.config.connections.len(), 1);
    assert_eq!(wb.config.connections[0].name, "本地 MySQL");
    assert_eq!(
        wb.config.connections[0].url,
        "jdbc:mysql://127.0.0.1:3306/?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai"
    );

    // Reopening an existing connection must populate host/port/database from its URL.
    let profile = wb.config.connections[0].clone();
    wb.begin_connection_dialog(profile, false);
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(wb.connection_form.host, "127.0.0.1");
    assert_eq!(wb.connection_form.port, "3306");
}

#[test]
fn group_dialog_creates_nested_group() {
    let _iso = Isolated::new("group");
    let mut wb = Workbench::new();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "分组",
        Some(Role::Button)
    ));
    let inputs = text_inputs(&ctx);
    assert!(!inputs.is_empty());
    assert!(set_value(
        &mut ctx,
        &mut target,
        &mut wb,
        inputs[0],
        "生产 / 华东 / 核心"
    ));
    assert_eq!(wb.group_dialog.as_ref().unwrap().path, "生产 / 华东 / 核心");
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "确定",
        Some(Role::Button)
    ));
    assert!(
        wb.config
            .groups
            .contains(&vec!["生产".into(), "华东".into(), "核心".into()])
    );
    assert!(wb.nodes.iter().any(|n| n.label == "生产"));
}

#[test]
fn database_type_dropdown_filters_options_and_uses_single_select_items() {
    let _iso = Isolated::new("db-type-filter");
    let mut wb = Workbench::new();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "新建连接",
        Some(Role::Button)
    ));

    let combos: Vec<NodeId> = ctx
        .accessibility()
        .nodes
        .into_iter()
        .filter(|(_, n)| n.role() == Role::ComboBox && n.value() == Some("MySQL 8+"))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(combos.len(), 1);
    assert!(click(&mut ctx, &mut target, &mut wb, combos[0]));

    // 候选项是单选菜单项，不是复选语义。
    assert_eq!(node_ids(&ctx, "达梦 Dameng", Some(Role::MenuItem)).len(), 1);
    assert_eq!(
        node_ids(&ctx, "达梦 Dameng", Some(Role::MenuItemCheckBox)).len(),
        0
    );

    // 搜索框过滤 21 个预设。
    let search: Vec<NodeId> = ctx
        .accessibility()
        .nodes
        .into_iter()
        .filter(|(_, n)| n.role() == Role::TextInput && n.placeholder() == Some("搜索类型 / 连接…"))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(search.len(), 1);
    assert!(set_value(
        &mut ctx,
        &mut target,
        &mut wb,
        search[0],
        "Dameng"
    ));
    assert_eq!(node_ids(&ctx, "达梦 Dameng", Some(Role::MenuItem)).len(), 1);
    assert_eq!(node_ids(&ctx, "PostgreSQL", Some(Role::MenuItem)).len(), 0);
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "达梦 Dameng",
        Some(Role::MenuItem)
    ));
    assert_eq!(wb.connection_form.preset_idx, 7);
    assert_eq!(
        wb.connection_dialog.as_ref().unwrap().db_type,
        "达梦 Dameng"
    );
}

#[test]
fn delete_connection_confirmation_appears_and_deletes() {
    let _iso = Isolated::new("delete-conn");
    let mut wb = Workbench::new();
    wb.begin_new_connection(Vec::new());
    wb.connection_dialog.as_mut().unwrap().name = "临时连接".into();
    wb.save_connection(wb.connection_dialog.clone().unwrap());
    wb.connection_dialog = None;
    assert_eq!(wb.config.connections.len(), 1);
    wb.delete_connection_id = Some(wb.config.connections[0].id.clone());
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(
        node_ids(&ctx, "删除连接？", Some(Role::Dialog)).len(),
        1,
        "delete connection dialog must be visible"
    );
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "删除",
        Some(Role::Button)
    ));
    assert!(wb.config.connections.is_empty());
}

#[test]
fn driver_manager_maps_database_type_to_jar_paths() {
    let _iso = Isolated::new("driver-manager");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert_eq!(wb.driver_status("openGauss"), DriverStatus::MissingJar);
    wb.settings_form.driver_type = "openGauss".into();
    render(&mut ctx, &mut target, &mut wb);

    let inputs = text_inputs(&ctx);
    // 0 = sidebar search, 1 = java path, 2 = driver class, 3 = driver path,
    // 4 = page size, 5 = timeout.
    assert!(inputs.len() >= 6, "expected settings inputs");
    assert!(set_value(
        &mut ctx,
        &mut target,
        &mut wb,
        inputs[3],
        "/opt/jdbc/opengauss-jdbc.jar"
    ));
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "添加路径",
        Some(Role::Button)
    ));
    assert_eq!(
        wb.settings_form.driver_bindings["openGauss"],
        vec!["/opt/jdbc/opengauss-jdbc.jar"]
    );

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "保存并重启 JDBC 桥接",
        Some(Role::Button)
    ));
    assert_eq!(
        wb.config.settings.driver_bindings["openGauss"],
        vec!["/opt/jdbc/opengauss-jdbc.jar"]
    );
    assert_eq!(wb.driver_status("openGauss"), DriverStatus::MissingClass);
    assert_eq!(wb.driver_status("MySQL 8+"), DriverStatus::MissingJar);
    wb.drivers.push(DriverInfo {
        group: "openGauss".into(),
        class_name: "org.opengauss.Driver".into(),
        ..Default::default()
    });
    assert_eq!(wb.driver_status("openGauss"), DriverStatus::Ready);
}

#[test]
fn driver_manager_custom_class_is_saved_and_used() {
    let _iso = Isolated::new("driver-class");
    let mut wb = Workbench::new();
    wb.open_settings_tab();
    wb.select_driver_type("openGauss".into());
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    let inputs = text_inputs(&ctx);
    assert!(set_value(
        &mut ctx,
        &mut target,
        &mut wb,
        inputs[2],
        "com.vendor.OpenGaussDriver"
    ));
    assert!(set_value(
        &mut ctx,
        &mut target,
        &mut wb,
        inputs[3],
        "/opt/jdbc/opengauss-jdbc.jar"
    ));
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "添加路径",
        Some(Role::Button)
    ));
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "保存并重启 JDBC 桥接",
        Some(Role::Button)
    ));

    assert_eq!(
        wb.config.settings.driver_classes["openGauss"],
        "com.vendor.OpenGaussDriver"
    );
    // A custom class replaces the built-in default on connect, while an explicit
    // per-connection class still wins.
    assert_eq!(
        wb.effective_driver("openGauss", "org.opengauss.Driver"),
        "com.vendor.OpenGaussDriver"
    );
    assert_eq!(wb.effective_driver("openGauss", "ml.Custom"), "ml.Custom");
    assert_eq!(wb.driver_status("openGauss"), DriverStatus::MissingClass);

    wb.drivers.push(DriverInfo {
        group: "openGauss".into(),
        class_name: "com.vendor.OpenGaussDriver".into(),
        ..Default::default()
    });
    assert_eq!(wb.driver_status("openGauss"), DriverStatus::Ready);
}

#[test]
fn connection_dialog_warns_when_type_has_no_jar() {
    let _iso = Isolated::new("missing-jar");
    let mut wb = Workbench::new();
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "新建连接",
        Some(Role::Button)
    ));
    {
        let profile = wb.connection_dialog.as_mut().unwrap();
        profile.db_type = "openGauss".into();
        profile.driver = "org.opengauss.Driver".into();
    }
    render(&mut ctx, &mut target, &mut wb);
    assert_eq!(wb.driver_status("openGauss"), DriverStatus::MissingJar);

    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "测试连接",
        Some(Role::Button)
    ));
    assert!(wb.status.contains("尚未配置可用的 JDBC 驱动 JAR"));
}

const PG_BLUE: (u8, u8, u8) = (49, 95, 153);

fn assert_badge_painted(
    ctx: &mut Context,
    target: &mut Offscreen,
    wb: &mut Workbench,
    id: NodeId,
    name: &str,
) {
    // 弹窗/下拉有基于时间的入场动画；快速机器上连续渲染可能还没到完全不透明，
    // 颜色会被背景混合，导致按精确色值统计不到像素。这里重试若干帧并留出真实时间。
    let mut last = 0;
    let mut last_bounds = None;
    for _ in 0..30 {
        render(ctx, target, wb);
        let bounds = node_bounds(ctx, id).unwrap_or_else(|| panic!("{name}: missing bounds"));
        last = count_pixels_near(target, bounds, PG_BLUE, 60);
        last_bounds = Some(bounds);
        if last >= 8 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("{name}: expected PostgreSQL badge pixels, got {last} in {last_bounds:?}");
}

#[test]
fn database_badges_are_painted_in_main_views() {
    let _iso = Isolated::new("badge-paint-main");
    let mut wb = Workbench::new();
    wb.config.connections.push(ConnectionProfile {
        id: "pg".into(),
        name: "生产 PG".into(),
        db_type: "PostgreSQL".into(),
        url: "jdbc:postgresql://127.0.0.1:5432/app".into(),
        ..Default::default()
    });
    wb.rebuild_tree();
    if let TabKind::SqlEditor(e) = &mut wb.tabs[0].kind {
        e.conn_id = Some("pg".into());
    }
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    // 侧边栏树节点的徽标与颜色角标
    let tree = ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, n)| {
            n.role() == Role::TreeItem && n.label().is_some_and(|l| l.contains("生产 PG"))
        })
        .map(|(id, _)| id)
        .expect("connection tree item");
    assert_badge_painted(&mut ctx, &mut target, &mut wb, tree, "sidebar tree node");

    // 工具栏与 SQL 编辑器内的连接选择器
    let combos: Vec<NodeId> = ctx
        .accessibility()
        .nodes
        .into_iter()
        .filter(|(_, n)| n.role() == Role::ComboBox && n.value() == Some("生产 PG"))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(combos.len(), 2, "toolbar + SQL editor selectors");
    for (i, id) in combos.iter().enumerate() {
        assert_badge_painted(
            &mut ctx,
            &mut target,
            &mut wb,
            *id,
            &format!("connection combo {i}"),
        );
    }

    // 连接管理表格首列图标：取名称文本节点左侧同一行的像素
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "连接管理",
        Some(Role::Button)
    ));
    let row = ctx
        .accessibility()
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Row && n.bounds().is_some_and(|b| b.y0 > 120.0))
        .and_then(|(_, n)| n.bounds())
        .expect("connection table row");
    let icon_rect = (
        row.x0 as usize,
        row.y0 as usize,
        (row.x0 + 40.0) as usize,
        row.y1 as usize,
    );
    let count = count_pixels_near(&target, icon_rect, PG_BLUE, 60);
    assert!(
        count >= 8,
        "connection table icon: got {count} in {icon_rect:?}"
    );
}

#[test]
fn database_badges_are_painted_in_dialogs_and_status_bar() {
    let _iso = Isolated::new("badge-paint-dialogs");
    let mut wb = Workbench::new();
    wb.config.connections.push(ConnectionProfile {
        id: "pg".into(),
        name: "生产 PG".into(),
        db_type: "PostgreSQL".into(),
        url: "jdbc:postgresql://127.0.0.1:5432/app".into(),
        ..Default::default()
    });
    wb.rebuild_tree();
    if let TabKind::SqlEditor(e) = &mut wb.tabs[0].kind {
        e.conn_id = Some("pg".into());
    }
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    // 状态栏当前连接徽标
    let status = count_pixels_near(&target, (0, 775, 400, 800), PG_BLUE, 60);
    assert!(status >= 8, "status bar icon: got {status}");

    // 标签栏中与连接关联的标签图标
    let tab = ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, n)| n.role() == Role::Tab && n.label().is_some_and(|l| l.contains("SQL 编辑器")))
        .map(|(id, _)| id)
        .expect("SQL editor tab");
    assert_badge_painted(&mut ctx, &mut target, &mut wb, tab, "tab bar icon");

    // 建连接对话框：数据库类型选择器与候选项
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "新建连接",
        Some(Role::Button)
    ));
    for _ in 0..8 {
        render(&mut ctx, &mut target, &mut wb);
    }
    let dlg_combo = ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, n)| n.role() == Role::ComboBox && n.value() == Some("MySQL 8+"))
        .map(|(id, _)| id)
        .expect("database type combo");
    assert_badge_painted(
        &mut ctx,
        &mut target,
        &mut wb,
        dlg_combo,
        "connection dialog type combo",
    );
    assert!(click(&mut ctx, &mut target, &mut wb, dlg_combo));
    for _ in 0..8 {
        render(&mut ctx, &mut target, &mut wb);
    }
    let option = node_ids(&ctx, "PostgreSQL", Some(Role::MenuItem))
        .into_iter()
        .next()
        .expect("PostgreSQL dropdown option");
    assert_badge_painted(
        &mut ctx,
        &mut target,
        &mut wb,
        option,
        "dropdown option icon",
    );

    // 删除连接确认弹窗中的目标连接徽标
    assert!(click_label(
        &mut ctx,
        &mut target,
        &mut wb,
        "取消",
        Some(Role::Button)
    ));
    wb.delete_connection_id = Some("pg".into());
    for _ in 0..8 {
        render(&mut ctx, &mut target, &mut wb);
    }
    let dlg = node_ids(&ctx, "删除连接？", Some(Role::Dialog))
        .into_iter()
        .next()
        .expect("delete connection dialog");
    assert_badge_painted(
        &mut ctx,
        &mut target,
        &mut wb,
        dlg,
        "delete connection dialog icon",
    );
}

#[test]
fn database_badges_are_painted_in_settings_history_and_tab_manager() {
    let _iso = Isolated::new("badge-paint-more");
    let mut wb = Workbench::new();
    wb.config.connections.push(ConnectionProfile {
        id: "pg".into(),
        name: "生产 PG".into(),
        db_type: "PostgreSQL".into(),
        url: "jdbc:postgresql://127.0.0.1:5432/app".into(),
        ..Default::default()
    });
    wb.rebuild_tree();
    wb.select_driver_type("PostgreSQL".into());
    wb.history_records
        .push(rustdb_workbench::config::HistoryRecord {
            sql: "SELECT 1".into(),
            conn_id: "pg".into(),
            at: 0,
        });
    let settings_idx = wb.tabs.len();
    wb.tabs.push(Tab::new(10, "设置", TabKind::Settings));
    let history_idx = wb.tabs.len();
    wb.tabs.push(Tab::new(11, "查询历史", TabKind::History));

    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());

    // 设置页 JDBC 驱动管理的数据库类型下拉与状态行
    wb.active_tab = settings_idx;
    for _ in 0..8 {
        render(&mut ctx, &mut target, &mut wb);
    }
    let settings_combo = ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, n)| n.role() == Role::ComboBox && n.value() == Some("PostgreSQL"))
        .map(|(id, _)| id)
        .expect("settings driver type combo");
    assert_badge_painted(
        &mut ctx,
        &mut target,
        &mut wb,
        settings_combo,
        "settings type combo",
    );

    // 查询历史记录行的连接徽标
    wb.active_tab = history_idx;
    for _ in 0..8 {
        render(&mut ctx, &mut target, &mut wb);
    }
    // 第一条历史记录行（复制到编辑器按钮同高）左侧的连接徽标
    let copy_btn = ctx
        .accessibility()
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("复制到编辑器"))
        .and_then(|(_, n)| n.bounds())
        .expect("history copy button");
    let icon_rect = (280, copy_btn.y0 as usize - 4, 420, copy_btn.y1 as usize + 4);
    let count = count_pixels_near(&target, icon_rect, PG_BLUE, 60);
    assert!(
        count >= 8,
        "history record icon: got {count} in {icon_rect:?}"
    );

    // 标签页管理器中的连接徽标
    wb.tab_manager = Some(rustdb_workbench::model::TabManager {
        selected: Default::default(),
    });
    for _ in 0..8 {
        render(&mut ctx, &mut target, &mut wb);
    }
    let mgr = node_ids(&ctx, "标签页管理", Some(Role::Dialog))
        .into_iter()
        .next()
        .expect("tab manager dialog");
    assert_badge_painted(
        &mut ctx,
        &mut target,
        &mut wb,
        mgr,
        "tab manager dialog icon",
    );
}
