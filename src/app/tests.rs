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
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", &dir);
        }
        #[cfg(windows)]
        unsafe {
            std::env::set_var("APPDATA", &dir);
        }
        Self(dir)
    }
}
impl Drop for IsolatedConfig {
    fn drop(&mut self) {
        #[cfg(unix)]
        unsafe {
            std::env::remove_var("XDG_CONFIG_HOME");
        }
        #[cfg(windows)]
        unsafe {
            std::env::remove_var("APPDATA");
        }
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
    assert!(
        wb.status.contains("JDBC 桥接"),
        "状态栏要给出原因: {}",
        wb.status
    );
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
    wb.config.groups = vec![vec!["生产".into(), "华东".into()], vec!["测试".into()]];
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

    wb.find_node_mut("conn:a")
        .unwrap()
        .children
        .push(DbNode::group("child-x", "X"));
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
        ConnectionProfile {
            id: "a".into(),
            name: "新名称".into(),
            ..Default::default()
        },
        ConnectionProfile {
            id: "b".into(),
            name: "新增".into(),
            ..Default::default()
        },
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
    for (name, kind, object_type) in [
        ("t1", NodeKind::Table, "TABLE"),
        ("v1", NodeKind::View, "VIEW"),
    ] {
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
        ColumnInfo {
            name: "ID".into(),
            ..ColumnInfo::default()
        },
        ColumnInfo {
            name: "NAME".into(),
            ..ColumnInfo::default()
        },
        ColumnInfo {
            name: "AGE".into(),
            ..ColumnInfo::default()
        },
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
        mapping_touched: false,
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
fn late_import_columns_keeps_a_manual_mapping() {
    use crate::import::ImportSource;
    let _isolated = IsolatedConfig::new();
    let path = std::env::temp_dir().join(format!("rwb-map-late-{}.csv", std::process::id()));
    std::fs::write(&path, "NAME,EXTRA,ID\nAlice,x,1\n").unwrap();
    let source = ImportSource::load(&path, true, None).unwrap();
    let mut wb = Workbench::new();
    wb.transfer.import = Some(ImportDialog {
        conn_id: "c".into(),
        catalog: None,
        schema: None,
        table: "T".into(),
        target_columns: Vec::new(),
        source: Some(source),
        has_header: true,
        sheet: String::new(),
        empty_as_null: true,
        // Hand-picked mapping, including a slot that no longer exists after the refresh.
        mapping: vec![1, usize::MAX, 7],
        mapping_touched: true,
        batch_size: 500,
        stop_on_error: true,
        stage: ImportStage::Configure,
        sent_rows: 0,
        inserted: 0,
        failed: 0,
        errors: Vec::new(),
        cancel_requested: false,
        message: String::new(),
    });
    wb.handle_import_columns(&serde_json::json!([
        { "name": "ID" },
        { "name": "NAME" },
    ]));
    let dlg = wb.transfer.import.as_ref().unwrap();
    assert_eq!(dlg.target_columns.len(), 2);
    // The manual choice survives; only the out-of-range slot is dropped.
    assert_eq!(dlg.mapping, vec![1, usize::MAX, usize::MAX]);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn abort_import_ends_a_running_wizard() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    wb.transfer.import = Some(ImportDialog {
        conn_id: "c".into(),
        catalog: None,
        schema: None,
        table: "T".into(),
        target_columns: Vec::new(),
        source: None,
        has_header: true,
        sheet: String::new(),
        empty_as_null: true,
        mapping: Vec::new(),
        mapping_touched: false,
        batch_size: 500,
        stop_on_error: true,
        stage: ImportStage::Running,
        sent_rows: 10,
        inserted: 4,
        failed: 1,
        errors: Vec::new(),
        cancel_requested: false,
        message: "正在导入…".into(),
    });
    wb.abort_import("JDBC 桥接已重启，导入已中止");
    let dlg = wb.transfer.import.as_ref().unwrap();
    assert_eq!(dlg.stage, ImportStage::Done);
    assert!(dlg.message.contains("导入中止"), "{}", dlg.message);
    // A finished wizard is left untouched.
    wb.abort_import("再次中止");
    assert!(
        wb.transfer
            .import
            .as_ref()
            .unwrap()
            .message
            .contains("导入中止")
    );
}

#[test]
fn domestic_dialects_drive_mysql_ddl_and_system_schema_filtering() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    wb.config.connections = vec![
        ConnectionProfile {
            id: "ob".into(),
            db_type: "OceanBase".into(),
            ..Default::default()
        },
        ConnectionProfile {
            id: "dm".into(),
            db_type: "达梦 Dameng".into(),
            ..Default::default()
        },
        ConnectionProfile {
            id: "gb".into(),
            db_type: "南大通用 GBase 8s".into(),
            ..Default::default()
        },
    ];
    wb.conn_product.insert("ob".into(), "OceanBase".into());
    wb.conn_product.insert("dm".into(), "DM DBMS".into());
    wb.conn_product.insert("gb".into(), "GBase 8s".into());

    assert!(
        wb.is_mysql_like("ob"),
        "OceanBase needs MySQL MODIFY COLUMN"
    );
    assert!(
        !wb.is_mysql_like("dm"),
        "Dameng must not use MySQL ALTER syntax"
    );
    assert!(wb.is_system_schema("dm", "SYSDBA"));
    assert!(wb.is_system_schema("gb", "SYSMASTER"));

    wb.conn_catalogs.insert("dm".into(), vec!["DMDB".into()]);
    wb.conn_schemas
        .insert("dm".into(), vec!["SYSDBA".into(), "SALES".into()]);
    assert_eq!(
        wb.database_options("dm"),
        vec![("SALES".into(), Some("DMDB".into()), Some("SALES".into()))]
    );
}

#[test]
fn batch_close_keeps_the_active_tab_valid() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    wb.tabs = vec![
        Tab::new(1, "A", TabKind::Settings),
        Tab::new(2, "B", TabKind::Settings),
        Tab::new(3, "C", TabKind::Settings),
    ];
    wb.active_tab = 2;
    // Closing the active tab falls back to whatever now sits in its place.
    assert_eq!(wb.close_tabs(&[3]), 1);
    assert_eq!(wb.active_tab_id(), Some(2));
    // Closing the tabs around the active one keeps the selection where it is.
    assert_eq!(wb.close_other_tabs(2), 1);
    assert_eq!(wb.tabs.len(), 1);
    assert_eq!(wb.active_tab_id(), Some(2));
    assert!(wb.status.contains("已关闭"), "{}", wb.status);
}

#[test]
fn batch_close_directions_unknown_ids_and_everything() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    wb.tabs = vec![
        Tab::new(1, "A", TabKind::Settings),
        Tab::new(2, "B", TabKind::Settings),
        Tab::new(3, "C", TabKind::Settings),
        Tab::new(4, "D", TabKind::Settings),
    ];
    wb.active_tab = 2;
    assert_eq!(wb.close_tabs_left_of(3), 2);
    assert_eq!(wb.tabs.iter().map(|t| t.id).collect::<Vec<_>>(), vec![3, 4]);
    assert_eq!(wb.active_tab_id(), Some(3));
    assert_eq!(wb.close_tabs_right_of(3), 1);
    assert_eq!(wb.tabs.len(), 1);
    // An id that is not open changes nothing, not even the status line.
    let status = wb.status.clone();
    assert_eq!(wb.close_tabs(&[99]), 0);
    assert_eq!(wb.status, status);
    assert_eq!(wb.close_all_tabs(), 1);
    assert!(wb.tabs.is_empty());
    assert_eq!(wb.active_tab, 0);
    assert_eq!(wb.active_tab_id(), None);
    // Closing when nothing is open is a no-op.
    assert_eq!(wb.close_active_tab(), 0);
    assert_eq!(wb.close_others_of_active(), 0);
    assert_eq!(wb.close_left_of_active(), 0);
    assert_eq!(wb.close_right_of_active(), 0);
}

#[test]
fn batch_close_prefers_the_next_surviving_tab() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    wb.tabs = vec![
        Tab::new(1, "A", TabKind::Settings),
        Tab::new(2, "B", TabKind::Settings),
        Tab::new(3, "C", TabKind::Settings),
        Tab::new(4, "D", TabKind::Settings),
    ];
    wb.active_tab = 1;
    // Closing the active tab together with the one on its left must land on C, not D.
    assert_eq!(wb.close_tabs(&[1, 2]), 2);
    assert_eq!(wb.active_tab_id(), Some(3));
    assert_eq!(wb.tabs.len(), 2);
}

#[test]
fn closing_a_data_tab_with_unsaved_edits_waits_for_confirmation() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    let mut grid = crate::model::DataTab {
        conn_id: "c".into(),
        table: "t".into(),
        ..Default::default()
    };
    grid.drafts.insert((0, 0), Some("edited".into()));
    wb.tabs = vec![
        Tab::new(5, "数据", TabKind::DataGrid(grid)),
        Tab::new(6, "设置", TabKind::Settings),
    ];
    wb.active_tab = 0;
    assert_eq!(wb.close_tabs(&[5]), 0);
    assert_eq!(wb.tabs.len(), 2);
    assert_eq!(wb.pending_close_tabs.as_deref(), Some(&[5usize][..]));
    assert_eq!(wb.confirm_close_tabs(), 1);
    assert_eq!(wb.tabs.len(), 1);
    assert_eq!(wb.active_tab_id(), Some(6));
    assert!(wb.pending_close_tabs.is_none());
}

#[test]
fn connection_dialog_picks_preset_by_db_type_before_shared_driver() {
    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    // TiDB / Doris / MySQL 共用 com.mysql.cj.jdbc.Driver，编辑时不能回退成 MySQL 8+。
    let profile = ConnectionProfile {
        id: "tidb".into(),
        name: "TiDB 测试".into(),
        db_type: "TiDB".into(),
        driver: "com.mysql.cj.jdbc.Driver".into(),
        url: "jdbc:mysql://127.0.0.1:4000/app".into(),
        ..Default::default()
    };
    wb.begin_connection_dialog(profile, false);
    assert_eq!(wb.connection_form.preset_idx, 12);
    assert_eq!(wb.connection_form.host, "127.0.0.1");
    assert_eq!(wb.connection_form.port, "4000");
    assert_eq!(wb.connection_form.database, "app");
    assert_eq!(wb.connection_dialog.as_ref().unwrap().db_type, "TiDB");
}
