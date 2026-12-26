//! `Workbench` 的单元测试（含隔离配置目录）。

use super::*;

use crate::model::NodeKind;
use crate::transfer::auto_map_import;

pub(crate) struct IsolatedConfig(pub(crate) std::path::PathBuf);
impl IsolatedConfig {
    pub(crate) fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("rustdb-wb-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &dir); }
        #[cfg(windows)]
        unsafe { std::env::set_var("APPDATA", &dir); }
        Self(dir)
    }
}
impl Drop for IsolatedConfig {
    fn drop(&mut self) {
        #[cfg(unix)]
        unsafe { std::env::remove_var("XDG_CONFIG_HOME"); }
        #[cfg(windows)]
        unsafe { std::env::remove_var("APPDATA"); }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn bridge_death_fails_pending_requests() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    // 一个从未成功启动过的 BridgeClient 处于「不存活」状态，等价于桥接进程已经退出。
    wb.bridge = Some(crate::bridge::BridgeClient::new(cpui::Waker::new(|| {})));
    wb.open_sql_tab(Some("conn:a".into()), "SELECT 1".into());
    let tab_id = wb.tabs.last().unwrap().id;
    wb.pending.insert(1, PendingAction::Query(tab_id));
    wb.pending.insert(2, PendingAction::Configure);

    wb.fail_pending_requests();

    assert!(wb.pending.is_empty(), "在途请求必须被清空");
    assert!(wb.status.contains("JDBC 桥接"), "状态栏要给出原因: {}", wb.status);
    assert!(wb.toast.is_some(), "用户需要看到失败提示");
    let tab = wb.tabs.iter().find(|t| t.id == tab_id).unwrap();
    match &tab.kind {
        TabKind::SqlEditor(editor) => assert_eq!(editor.status, "执行失败"),
        other => panic!("unexpected tab kind: {other:?}"),
    }
}

#[test]
fn bridge_death_keeps_requests_when_bridge_is_alive() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    wb.pending.insert(9, PendingAction::Configure);
    // 没有桥接时什么都不做，避免在正常流程里误清 pending。
    wb.fail_pending_requests();
    assert_eq!(wb.pending.len(), 1);
}

#[test]
fn nested_groups_and_rename_preserve_connection_children() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    wb.config.groups = vec![
        vec!["生产".into(), "华东".into()],
        vec!["测试".into()],
    ];
    wb.config.connections = vec![ConnectionProfile {
        id: "a".into(),
        name: "订单库".into(),
        group: vec!["生产".into(), "华东".into()],
        ..Default::default()
    }];
    wb.rebuild_tree();
    assert_eq!(wb.nodes.len(), 2);
    assert_eq!(wb.nodes[0].label, "生产");
    assert_eq!(wb.nodes[0].children[0].label, "华东");
    assert_eq!(wb.nodes[0].children[0].children[0].id, "conn:a");
    assert_eq!(wb.nodes[1].label, "测试");

    wb.find_node_mut("conn:a").unwrap().children.push(DbNode::group("child-x", "X"));
    wb.rename_group(vec!["生产".into()], vec!["线上".into()]);
    let online = wb.nodes.iter().find(|n| n.label == "线上").unwrap();
    assert_eq!(online.children[0].label, "华东");
    assert_eq!(wb.config.connections[0].group, vec!["线上", "华东"]);
    assert_eq!(wb.find_node_mut("conn:a").unwrap().children.len(), 1);

    wb.delete_group(vec!["线上".into()]);
    assert_eq!(wb.config.connections[0].group, vec!["华东"]);
    assert!(wb.nodes.iter().any(|n| n.label == "华东"));
}

#[test]
fn import_connections_overwrites_same_id_and_adds_new() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    wb.config.connections = vec![ConnectionProfile {
        id: "a".into(),
        name: "旧名称".into(),
        ..Default::default()
    }];
    let path = std::env::temp_dir().join(format!(
        "rustdb-wb-import-{}-{}.json",
        std::process::id(),
        crate::ui::chrono_stamp()
    ));
    let bundle = vec![
        ConnectionProfile { id: "a".into(), name: "新名称".into(), ..Default::default() },
        ConnectionProfile { id: "b".into(), name: "新增".into(), ..Default::default() },
    ];
    config::export_connections(&path, &bundle, &[vec!["测试".into()]]).unwrap();
    wb.load_connection_import(&path);
    wb.apply_connection_import();
    assert_eq!(wb.config.connections.len(), 2);
    assert_eq!(wb.config.connections[0].name, "新名称");
    assert!(wb.config.connections.iter().any(|c| c.id == "b"));
    assert!(wb.config.groups.contains(&vec!["测试".to_string()]));
    assert!(wb.nodes.iter().any(|n| n.label == "测试"));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn export_sql_dialog_collects_schema_tables_and_views() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    let mut schema = DbNode {
        id: "conn:c/cat:db/sch:public".into(),
        label: "public".into(),
        kind: NodeKind::Schema,
        conn_id: "c".into(),
        catalog: Some("db".into()),
        schema: Some("public".into()),
        name: "public".into(),
        object_type: String::new(),
        children_loaded: true,
        children: Vec::new(),
    };
    for (name, kind, object_type) in [("t1", NodeKind::Table, "TABLE"), ("v1", NodeKind::View, "VIEW")] {
        schema.children.push(DbNode {
            id: format!("{}/obj:{object_type}:{name}", schema.id),
            label: name.into(),
            kind,
            conn_id: "c".into(),
            catalog: Some("db".into()),
            schema: Some("public".into()),
            name: name.into(),
            object_type: object_type.into(),
            children_loaded: false,
            children: Vec::new(),
        });
    }
    wb.begin_export_sql(&schema);
    let dialog = wb.transfer.export.unwrap();
    assert_eq!(dialog.tables.len(), 2);
    assert!(dialog.selected.contains("t1"));
    assert!(dialog.selected.contains("v1"));
    assert!(dialog.include_schema && dialog.include_data);
}

#[test]
fn migrates_legacy_driver_paths_and_infers_db_type() {
    let _isolated = IsolatedConfig::new();
    let mut cfg: config::AppConfig = serde_json::from_str(r#"{
        "settings": { "driver_paths": ["/opt/jdbc/opengauss-jdbc.jar"] },
        "connections": [
            {"id":"g","name":"高斯","driver":"org.opengauss.Driver","url":"jdbc:opengauss://127.0.0.1:5432/db"}
        ]
    }"#).unwrap();
    migrate_legacy_drivers(&mut cfg);
    assert_eq!(cfg.connections[0].db_type, "openGauss");
    assert!(cfg.settings.driver_paths.is_empty());
    assert_eq!(
        cfg.settings.driver_bindings["openGauss"],
        vec!["/opt/jdbc/opengauss-jdbc.jar"]
    );
}

#[test]
fn import_column_mapping_matches_names_then_positions() {
    use crate::bridge::protocol::ColumnInfo;
    use crate::import::ImportSource;
    let _isolated = IsolatedConfig::new();
    let path = std::env::temp_dir().join(format!("rwb-map-{}.csv", std::process::id()));
    std::fs::write(&path, "NAME,EXTRA,ID\nAlice,x,1\n").unwrap();
    let source = ImportSource::load(&path, true, None).unwrap();
    let target_columns = vec![
        ColumnInfo { name: "ID".into(), ..ColumnInfo::default() },
        ColumnInfo { name: "NAME".into(), ..ColumnInfo::default() },
        ColumnInfo { name: "AGE".into(), ..ColumnInfo::default() },
    ];
    let mut dlg = ImportDialog {
        conn_id: "c".into(),
        catalog: None,
        schema: None,
        table: "T".into(),
        target_columns,
        source: Some(source),
        has_header: true,
        sheet: String::new(),
        empty_as_null: true,
        mapping: vec![usize::MAX; 3],
        batch_size: 500,
        stop_on_error: true,
        stage: ImportStage::Configure,
        sent_rows: 0,
        inserted: 0,
        failed: 0,
        errors: Vec::new(),
        cancel_requested: false,
        message: String::new(),
    };
    auto_map_import(&mut dlg);
    assert_eq!(dlg.mapping[0], 1); // NAME -> NAME
    assert_eq!(dlg.mapping[1], 2); // EXTRA -> AGE (positional)
    assert_eq!(dlg.mapping[2], 0); // ID -> ID
    let _ = std::fs::remove_file(&path);
}

#[test]
fn domestic_dialects_drive_mysql_ddl_and_system_schema_filtering() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    wb.config.connections = vec![
        ConnectionProfile { id: "ob".into(), db_type: "OceanBase".into(), ..Default::default() },
        ConnectionProfile { id: "dm".into(), db_type: "达梦 Dameng".into(), ..Default::default() },
        ConnectionProfile { id: "gb".into(), db_type: "南大通用 GBase 8s".into(), ..Default::default() },
    ];
    wb.conn_product.insert("ob".into(), "OceanBase".into());
    wb.conn_product.insert("dm".into(), "DM DBMS".into());
    wb.conn_product.insert("gb".into(), "GBase 8s".into());

    assert!(wb.is_mysql_like("ob"), "OceanBase needs MySQL MODIFY COLUMN");
    assert!(!wb.is_mysql_like("dm"), "Dameng must not use MySQL ALTER syntax");
    assert!(wb.is_system_schema("dm", "SYSDBA"));
    assert!(wb.is_system_schema("gb", "SYSMASTER"));

    wb.conn_catalogs.insert("dm".into(), vec!["DMDB".into()]);
    wb.conn_schemas.insert("dm".into(), vec!["SYSDBA".into(), "SALES".into()]);
    assert_eq!(wb.database_options("dm"), vec![("SALES".into(), Some("DMDB".into()), Some("SALES".into()))]);
}
