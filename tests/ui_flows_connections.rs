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
