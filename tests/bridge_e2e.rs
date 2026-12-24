use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui::Waker;
use rustdb_workbench::bridge::BridgeClient;
use rustdb_workbench::bridge::protocol::Response;
use rustdb_workbench::config::Settings;
use serde_json::{Value, json};

struct Harness {
    bridge: BridgeClient,
    queue: VecDeque<Response>,
}

impl Harness {
    fn send(&mut self, cmd: &str, params: Value) -> u64 {
        self.bridge.send(cmd, params).unwrap()
    }

    fn wait_for(&mut self, id: u64) -> Response {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            self.queue.extend(self.bridge.drain());
            if let Some(pos) = self.queue.iter().position(|r| r.id == id) {
                return self.queue.remove(pos).unwrap();
            }
            if Instant::now() > deadline {
                panic!("timeout waiting for response id={id}");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn driver_dir() -> Option<String> {
    for key in ["RUSTDBWORKBENCH_TEST_DRIVER", "JDBCWORKBENCH_TEST_DRIVER"] {
        if let Ok(p) = std::env::var(key) {
            if PathBuf::from(&p).exists() {
                return Some(p);
            }
        }
    }
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/test-drivers");
    if local.exists() {
        return Some(local.to_string_lossy().into_owned());
    }
    None
}

#[test]
fn rust_java_jdbc_roundtrip() {
    let Some(driver) = driver_dir() else {
        eprintln!("skip: no JDBC driver configured (set JDBCWORKBENCH_TEST_DRIVER to a directory with h2.jar)");
        return;
    };
    let settings = Settings {
        driver_paths: vec![driver],
        ..Settings::default()
    };
    let bridge = BridgeClient::new(Waker::new(|| {}));
    let (configure_id, info_id) = bridge.restart(&settings).expect("start Java bridge");
    let mut h = Harness { bridge, queue: VecDeque::new() };

    let configure = h.wait_for(configure_id);
    assert!(configure.ok, "configure failed: {:?}", configure.error);
    let info = h.wait_for(info_id);
    assert!(info.ok, "info failed: {:?}", info.error);
    assert!(info.data["javaVersion"].as_str().is_some());

    let id = h.send("connect", json!({
        "session": "e2e",
        "url": "jdbc:h2:mem:e2e;DB_CLOSE_DELAY=-1",
        "driver": "org.h2.Driver",
        "user": "sa",
        "password": ""
    }));
    let connect = h.wait_for(id);
    assert!(connect.ok, "connect failed: {:?}", connect.error);
    assert_eq!(connect.data["dbProduct"], "H2");

    let id = h.send("execute", json!({
        "session": "e2e",
        "sql": "CREATE TABLE people(id INT PRIMARY KEY, name VARCHAR(50)); INSERT INTO people VALUES (1, '张三'), (2, '李四');"
    }));
    let exec = h.wait_for(id);
    assert!(exec.ok, "execute failed: {:?}", exec.error);

    let id = h.send("open_table", json!({
        "session": "e2e", "catalog": "E2E", "schema": "PUBLIC", "table": "PEOPLE", "limit": 10
    }));
    let opened = h.wait_for(id);
    assert!(opened.ok, "open_table failed: {:?}", opened.error);
    let block: &Value = &opened.data["statements"][0];
    assert_eq!(block["rows"][0][1], "张三");
    assert_eq!(block["rows"][1][1], "李四");

    let id = h.send("columns", json!({
        "session": "e2e", "catalog": "E2E", "schema": "PUBLIC", "table": "PEOPLE"
    }));
    let cols = h.wait_for(id);
    assert!(cols.ok, "columns failed: {:?}", cols.error);
    assert_eq!(cols.data.as_array().unwrap().len(), 2);

    let id = h.send("disconnect", json!({ "session": "e2e" }));
    assert!(h.wait_for(id).ok);
}

#[test]
fn export_sql_writes_schema_and_data() {
    let Some(driver) = driver_dir() else {
        eprintln!("skip: no JDBC driver configured");
        return;
    };
    let settings = Settings {
        driver_bindings: [("H2".to_string(), vec![driver])].into_iter().collect(),
        ..Settings::default()
    };
    let bridge = BridgeClient::new(Waker::new(|| {}));
    let (configure_id, _info_id) = bridge.restart(&settings).expect("start bridge");
    let mut h = Harness { bridge, queue: VecDeque::new() };
    assert!(h.wait_for(configure_id).ok);

    let id = h.send("connect", json!({
        "session": "export",
        "dbType": "H2",
        "url": "jdbc:h2:mem:export;DB_CLOSE_DELAY=-1",
        "driver": "org.h2.Driver",
        "user": "sa",
        "password": ""
    }));
    assert!(h.wait_for(id).ok);

    let id = h.send("execute", json!({
        "session": "export",
        "sql": "CREATE TABLE exp_people(id INT PRIMARY KEY, name VARCHAR(50)); \
                INSERT INTO exp_people VALUES (1, 'O''Brien'), (2, NULL);"
    }));
    assert!(h.wait_for(id).ok);

    let file = std::env::temp_dir().join(format!("rustdb-wb-export-{}.sql", std::process::id()));
    let id = h.send("export_sql", json!({
        "session": "export",
        "schema": "PUBLIC",
        "tables": ["EXP_PEOPLE"],
        "types": ["TABLE"],
        "includeSchema": true,
        "includeData": true,
        "file": file.to_string_lossy()
    }));
    let resp = h.wait_for(id);
    assert!(resp.ok, "export_sql failed: {:?}", resp.error);
    assert_eq!(resp.data["rows"], 2);
    assert_eq!(resp.data["failed"].as_array().unwrap().len(), 0);

    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("CREATE TABLE IF NOT EXISTS"), "ddl: {text}");
    assert!(text.contains("INSERT INTO"), "data: {text}");
    assert!(text.contains("O''Brien"), "quotes: {text}");
    assert!(text.contains("NULL"), "null: {text}");
    let _ = std::fs::remove_file(&file);
}

#[test]
fn table_stats_lists_tables_views_and_estimates() {
    let Some(driver) = driver_dir() else {
        eprintln!("skip: no JDBC driver configured");
        return;
    };
    let settings = Settings {
        driver_bindings: [("H2".to_string(), vec![driver])].into_iter().collect(),
        ..Settings::default()
    };
    let bridge = BridgeClient::new(Waker::new(|| {}));
    let (configure_id, _info_id) = bridge.restart(&settings).expect("start bridge");
    let mut h = Harness { bridge, queue: VecDeque::new() };
    assert!(h.wait_for(configure_id).ok);

    let id = h.send("connect", json!({
        "session": "stats",
        "dbType": "H2",
        "url": "jdbc:h2:mem:stats;DB_CLOSE_DELAY=-1",
        "driver": "org.h2.Driver",
        "user": "sa",
        "password": ""
    }));
    assert!(h.wait_for(id).ok);

    let id = h.send("execute", json!({
        "session": "stats",
        "sql": "CREATE TABLE stats_people(id INT PRIMARY KEY, name VARCHAR(50)); \
                COMMENT ON TABLE stats_people IS '人员表'; \
                INSERT INTO stats_people VALUES (1, 'A'), (2, 'B'); \
                CREATE VIEW stats_v AS SELECT * FROM stats_people;"
    }));
    let exec = h.wait_for(id);
    assert!(exec.ok, "setup failed: {:?}", exec.error);

    let id = h.send("table_stats", json!({
        "session": "stats", "catalog": "STATS", "schema": "PUBLIC"
    }));
    let resp = h.wait_for(id);
    assert!(resp.ok, "table_stats failed: {:?}", resp.error);
    assert!(
        resp.data["estimateError"].is_null(),
        "estimate error: {:?}",
        resp.data["estimateError"]
    );
    let items = resp.data["items"].as_array().unwrap();
    let table = items.iter().find(|i| i["name"] == "STATS_PEOPLE")
        .expect("table must be listed");
    let view = items.iter().find(|i| i["name"] == "STATS_V")
        .expect("view must be listed");
    assert!(table["type"].as_str().unwrap_or("").contains("TABLE"));
    assert_eq!(table["remark"], "人员表");
    assert_eq!(table["rows"], 2);
    assert_eq!(view["type"], "VIEW");
    assert!(view["rows"].is_null(), "views should not report misleading row estimates");
}

#[test]
fn restart_reloads_newly_added_driver_jars() {
    // Mirrors "add a JAR in Settings, apply": the running bridge must pick it up at once.
    let Some(driver) = driver_dir() else {
        eprintln!("skip: no JDBC driver configured");
        return;
    };
    let bridge = BridgeClient::new(Waker::new(|| {}));
    let (configure_id, _info_id) = bridge.restart(&Settings::default()).expect("start bridge");
    let mut h = Harness { bridge, queue: VecDeque::new() };
    let first = h.wait_for(configure_id);
    assert!(first.ok, "configure failed: {:?}", first.error);
    assert!(first.data["drivers"].as_array().unwrap().is_empty());

    let settings = Settings {
        driver_bindings: [("H2".to_string(), vec![driver])].into_iter().collect(),
        ..Settings::default()
    };
    let (configure_id, _info_id) = h.bridge.restart(&settings).expect("restart bridge");
    let second = h.wait_for(configure_id);
    assert!(second.ok, "configure failed: {:?}", second.error);
    let drivers = second.data["drivers"].as_array().unwrap();
    assert_eq!(drivers.len(), 1);
    assert_eq!(drivers[0]["group"], "H2");
}

#[test]
fn driver_groups_are_isolated_and_missing_group_is_reported() {
    let Some(driver) = driver_dir() else {
        eprintln!("skip: no JDBC driver configured");
        return;
    };
    let bridge = BridgeClient::new(Waker::new(|| {}));
    // Start the bridge with the H2 group configured: `send` only works once a process is alive.
    let settings = Settings {
        driver_bindings: [("H2".to_string(), vec![driver])].into_iter().collect(),
        ..Settings::default()
    };
    let (configure_id, _info_id) = bridge.restart(&settings).expect("start Java bridge");
    let mut h = Harness { bridge, queue: VecDeque::new() };
    let configure = h.wait_for(configure_id);
    assert!(configure.ok, "configure failed: {:?}", configure.error);
    let drivers = configure.data["drivers"].as_array().unwrap();
    assert_eq!(drivers.len(), 1);
    assert_eq!(drivers[0]["group"], "H2");

    let id = h.send("connect", json!({
        "session": "grouped",
        "dbType": "H2",
        "url": "jdbc:h2:mem:grouped;DB_CLOSE_DELAY=-1",
        "driver": "org.h2.Driver",
        "user": "sa",
        "password": ""
    }));
    assert!(h.wait_for(id).ok);

    let id = h.send("connect", json!({
        "session": "missing",
        "dbType": "openGauss",
        "url": "jdbc:opengauss://127.0.0.1:5432/db",
        "driver": "org.opengauss.Driver"
    }));
    let resp = h.wait_for(id);
    assert!(!resp.ok, "missing driver group must fail");
    assert!(
        resp.error.unwrap_or_default().contains("未配置 JDBC 驱动 JAR"),
        "error must guide user to driver manager"
    );
}
