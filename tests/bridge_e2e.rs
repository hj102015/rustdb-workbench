use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui::Waker;
use rustdb_workbench::bridge::BridgeClient;
use rustdb_workbench::bridge::protocol::Response;
use rustdb_workbench::config::Settings;
use rustdb_workbench::ssh::{SshManager, SshOptions};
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
        if let Ok(p) = std::env::var(key)
            && PathBuf::from(&p).exists()
        {
            return Some(p);
        }
    }
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/test-drivers");
    if local.exists() {
        return Some(local.to_string_lossy().into_owned());
    }
    // CI sets this so a missing driver fails the job instead of quietly skipping every
    // end-to-end case (which made a green build look like JDBC was covered).
    if std::env::var_os("RUSTDBWORKBENCH_REQUIRE_TEST_DRIVER").is_some() {
        panic!(
            "RUSTDBWORKBENCH_REQUIRE_TEST_DRIVER 已设置，但没有找到 JDBC 驱动：\
             请设置 RUSTDBWORKBENCH_TEST_DRIVER 或放入 resources/test-drivers/"
        );
    }
    None
}

#[test]
fn rust_java_jdbc_roundtrip() {
    let Some(driver) = driver_dir() else {
        eprintln!(
            "skip: no JDBC driver configured (set JDBCWORKBENCH_TEST_DRIVER to a directory with h2.jar)"
        );
        return;
    };
    let settings = Settings {
        driver_paths: vec![driver],
        ..Settings::default()
    };
    let bridge = BridgeClient::new(Waker::new(|| {}));
    let (configure_id, info_id) = bridge.restart(&settings).expect("start Java bridge");
    let mut h = Harness {
        bridge,
        queue: VecDeque::new(),
    };

    let configure = h.wait_for(configure_id);
    assert!(configure.ok, "configure failed: {:?}", configure.error);
    let info = h.wait_for(info_id);
    assert!(info.ok, "info failed: {:?}", info.error);
    assert!(info.data["javaVersion"].as_str().is_some());

    let id = h.send(
        "connect",
        json!({
            "session": "e2e",
            "url": "jdbc:h2:mem:e2e;DB_CLOSE_DELAY=-1",
            "driver": "org.h2.Driver",
            "user": "sa",
            "password": ""
        }),
    );
    let connect = h.wait_for(id);
    assert!(connect.ok, "connect failed: {:?}", connect.error);
    assert_eq!(connect.data["dbProduct"], "H2");

    let id = h.send("execute", json!({
        "session": "e2e",
        "sql": "CREATE TABLE people(id INT PRIMARY KEY, name VARCHAR(50)); INSERT INTO people VALUES (1, '张三'), (2, '李四');"
    }));
    let exec = h.wait_for(id);
    assert!(exec.ok, "execute failed: {:?}", exec.error);

    let id = h.send(
        "open_table",
        json!({
            "session": "e2e", "catalog": "E2E", "schema": "PUBLIC", "table": "PEOPLE", "limit": 10
        }),
    );
    let opened = h.wait_for(id);
    assert!(opened.ok, "open_table failed: {:?}", opened.error);
    let block: &Value = &opened.data["statements"][0];
    assert_eq!(block["rows"][0][1], "张三");
    assert_eq!(block["rows"][1][1], "李四");

    let id = h.send(
        "columns",
        json!({
            "session": "e2e", "catalog": "E2E", "schema": "PUBLIC", "table": "PEOPLE"
        }),
    );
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
    let mut h = Harness {
        bridge,
        queue: VecDeque::new(),
    };
    assert!(h.wait_for(configure_id).ok);

    let id = h.send(
        "connect",
        json!({
            "session": "export",
            "dbType": "H2",
            "url": "jdbc:h2:mem:export;DB_CLOSE_DELAY=-1",
            "driver": "org.h2.Driver",
            "user": "sa",
            "password": ""
        }),
    );
    assert!(h.wait_for(id).ok);

    let id = h.send(
        "execute",
        json!({
            "session": "export",
            "sql": "CREATE TABLE exp_people(id INT PRIMARY KEY, name VARCHAR(50)); \
                    INSERT INTO exp_people VALUES (1, 'O''Brien'), (2, NULL);"
        }),
    );
    assert!(h.wait_for(id).ok);

    let file = std::env::temp_dir().join(format!("rustdb-wb-export-{}.sql", std::process::id()));
    let id = h.send(
        "export_sql",
        json!({
            "session": "export",
            "schema": "PUBLIC",
            "tables": ["EXP_PEOPLE"],
            "types": ["TABLE"],
            "includeSchema": true,
            "includeData": true,
            "file": file.to_string_lossy()
        }),
    );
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
    let mut h = Harness {
        bridge,
        queue: VecDeque::new(),
    };
    assert!(h.wait_for(configure_id).ok);

    let id = h.send(
        "connect",
        json!({
            "session": "stats",
            "dbType": "H2",
            "url": "jdbc:h2:mem:stats;DB_CLOSE_DELAY=-1",
            "driver": "org.h2.Driver",
            "user": "sa",
            "password": ""
        }),
    );
    assert!(h.wait_for(id).ok);

    let id = h.send(
        "execute",
        json!({
            "session": "stats",
            "sql": "CREATE TABLE stats_people(id INT PRIMARY KEY, name VARCHAR(50)); \
                    COMMENT ON TABLE stats_people IS '人员表'; \
                    INSERT INTO stats_people VALUES (1, 'A'), (2, 'B'); \
                    CREATE VIEW stats_v AS SELECT * FROM stats_people;"
        }),
    );
    let exec = h.wait_for(id);
    assert!(exec.ok, "setup failed: {:?}", exec.error);

    let id = h.send(
        "table_stats",
        json!({
            "session": "stats", "catalog": "STATS", "schema": "PUBLIC"
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "table_stats failed: {:?}", resp.error);
    assert!(
        resp.data["estimateError"].is_null(),
        "estimate error: {:?}",
        resp.data["estimateError"]
    );
    let items = resp.data["items"].as_array().unwrap();
    let table = items
        .iter()
        .find(|i| i["name"] == "STATS_PEOPLE")
        .expect("table must be listed");
    let view = items
        .iter()
        .find(|i| i["name"] == "STATS_V")
        .expect("view must be listed");
    assert!(table["type"].as_str().unwrap_or("").contains("TABLE"));
    assert_eq!(table["remark"], "人员表");
    assert_eq!(table["rows"], 2);
    assert_eq!(view["type"], "VIEW");
    assert!(
        view["rows"].is_null(),
        "views should not report misleading row estimates"
    );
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
    let mut h = Harness {
        bridge,
        queue: VecDeque::new(),
    };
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
    let mut h = Harness {
        bridge,
        queue: VecDeque::new(),
    };
    let configure = h.wait_for(configure_id);
    assert!(configure.ok, "configure failed: {:?}", configure.error);
    let drivers = configure.data["drivers"].as_array().unwrap();
    assert_eq!(drivers.len(), 1);
    assert_eq!(drivers[0]["group"], "H2");

    let id = h.send(
        "connect",
        json!({
            "session": "grouped",
            "dbType": "H2",
            "url": "jdbc:h2:mem:grouped;DB_CLOSE_DELAY=-1",
            "driver": "org.h2.Driver",
            "user": "sa",
            "password": ""
        }),
    );
    assert!(h.wait_for(id).ok);

    let id = h.send(
        "connect",
        json!({
            "session": "missing",
            "dbType": "openGauss",
            "url": "jdbc:opengauss://127.0.0.1:5432/db",
            "driver": "org.opengauss.Driver"
        }),
    );
    let resp = h.wait_for(id);
    assert!(!resp.ok, "missing driver group must fail");
    assert!(
        resp.error
            .unwrap_or_default()
            .contains("未配置 JDBC 驱动 JAR"),
        "error must guide user to driver manager"
    );
}

#[test]
fn er_model_extracts_tables_columns_and_foreign_keys() {
    let Some(mut h) = setup_e2e("er") else {
        eprintln!("skip: no JDBC driver");
        return;
    };
    let id = h.send(
        "execute",
        json!({
            "session": "e2e",
            "sql": "CREATE TABLE users(id INT PRIMARY KEY, name VARCHAR(50)); \
                    CREATE TABLE orders(id INT PRIMARY KEY, user_id INT, \
                      CONSTRAINT fk_user FOREIGN KEY(user_id) REFERENCES users(id));"
        }),
    );
    assert!(h.wait_for(id).ok);

    let id = h.send("er_model", json!({ "session": "e2e" }));
    let resp = h.wait_for(id);
    assert!(resp.ok, "er_model failed: {:?}", resp.error);
    let tables = resp.data["tables"].as_array().unwrap();
    assert!(
        tables
            .iter()
            .any(|t| t["name"] == "USERS"
                && t["columns"].as_array().unwrap()[0]["primaryKey"] == true)
    );
    assert!(tables.iter().any(|t| t["name"] == "ORDERS"));
    let rels = resp.data["relations"].as_array().unwrap();
    assert_eq!(rels.len(), 1);
    assert_eq!(rels[0]["fromTable"], "ORDERS");
    assert_eq!(rels[0]["toTable"], "USERS");
    assert_eq!(rels[0]["fromColumn"], "USER_ID");
}

#[test]
fn explain_returns_plan_rows_for_select() {
    let Some(mut h) = setup_e2e("explain") else {
        eprintln!("skip: no JDBC driver");
        return;
    };
    let id = h.send(
        "execute",
        json!({
            "session": "e2e",
            "sql": "CREATE TABLE users(id INT PRIMARY KEY, name VARCHAR(50));"
        }),
    );
    assert!(h.wait_for(id).ok);
    let id = h.send(
        "explain",
        json!({
            "session": "e2e",
            "sql": "SELECT * FROM users WHERE id = 1",
            "timeout": 10
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "explain failed: {:?}", resp.error);
    let block = &resp.data["statements"][0];
    assert!(!block["rows"].as_array().unwrap().is_empty());
    let text = block["rows"].to_string();
    assert!(text.to_ascii_uppercase().contains("USERS"), "{text}");
}

#[test]
fn routine_and_trigger_source_are_retrievable() {
    let Some(mut h) = setup_e2e("routine") else {
        eprintln!("skip: no JDBC driver");
        return;
    };
    let id = h.send(
        "execute",
        json!({
            "session": "e2e",
            "sql": "CREATE TABLE users(id INT PRIMARY KEY); \
                    CREATE ALIAS MY_ABS FOR 'java.lang.Math.abs(double)'; \
                    CREATE TRIGGER my_trig BEFORE INSERT ON users FOR EACH ROW \
                      CALL \"org.h2.fulltext.FullText$FullTextTrigger\";"
        }),
    );
    assert!(h.wait_for(id).ok, "setup failed");

    let id = h.send(
        "objects",
        json!({
            "session": "e2e", "types": ["TRIGGER"]
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "objects failed: {:?}", resp.error);
    let objs = resp.data.as_array().unwrap();
    assert!(
        objs.iter()
            .any(|o| o["name"] == "MY_TRIG" && o["type"] == "TRIGGER"),
        "{objs:?}"
    );

    let id = h.send(
        "ddl",
        json!({
            "session": "e2e", "name": "MY_TRIG", "type": "TRIGGER"
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "trigger ddl failed: {:?}", resp.error);
    assert_eq!(resp.data["available"], true);
    assert!(
        resp.data["sql"]
            .as_str()
            .unwrap()
            .contains("CREATE TRIGGER \"MY_TRIG\""),
        "{}",
        resp.data["sql"]
    );

    let id = h.send(
        "ddl",
        json!({
            "session": "e2e", "name": "MY_ABS", "type": "FUNCTION"
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "function ddl failed: {:?}", resp.error);
    assert_eq!(resp.data["available"], true);
    assert!(
        resp.data["sql"].as_str().unwrap().contains("MY_ABS"),
        "{}",
        resp.data["sql"]
    );
}

#[test]
fn cell_value_reads_full_clob_and_blob() {
    let Some(mut h) = setup_e2e("cell") else {
        eprintln!("skip: no JDBC driver");
        return;
    };
    let big = "A".repeat(10_000);
    let hex: String = (0..100).map(|i| format!("{:02x}", i % 256)).collect();
    let id = h.send(
        "execute",
        json!({
            "session": "e2e",
            "sql": format!(
                "CREATE TABLE docs(id INT PRIMARY KEY, txt CLOB, bin BLOB); \
                 INSERT INTO docs VALUES(1, '{big}', X'{hex}');"
            )
        }),
    );
    assert!(h.wait_for(id).ok, "setup failed");

    let id = h.send(
        "cell_value",
        json!({
            "session": "e2e", "table": "DOCS", "column": "TXT", "pk": { "ID": 1 }
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "clob cell_value failed: {:?}", resp.error);
    assert_eq!(resp.data["binary"], false);
    assert_eq!(resp.data["length"], 10_000);
    assert_eq!(resp.data["value"].as_str().unwrap(), big);

    let id = h.send(
        "cell_value",
        json!({
            "session": "e2e", "table": "DOCS", "column": "BIN", "pk": { "ID": 1 }
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "blob cell_value failed: {:?}", resp.error);
    assert_eq!(resp.data["binary"], true);
    assert_eq!(resp.data["length"], 100);
    assert_eq!(resp.data["value"].as_str().unwrap(), hex);
}

#[test]
fn use_database_switches_schema_for_sql_execution() {
    let Some(mut h) = setup_e2e("usedb") else {
        eprintln!("skip: no JDBC driver");
        return;
    };
    let id = h.send("execute", json!({
        "session": "e2e",
        "sql": "CREATE SCHEMA sales; CREATE TABLE sales.items(id INT PRIMARY KEY, name VARCHAR(20)); \
                INSERT INTO sales.items VALUES(1, 'widget'); \
                CREATE TABLE PUBLIC.items(id INT PRIMARY KEY, name VARCHAR(20)); \
                INSERT INTO PUBLIC.items VALUES(2, 'public-item');"
    }));
    assert!(h.wait_for(id).ok, "setup failed");

    let id = h.send(
        "use_database",
        json!({ "session": "e2e", "schema": "SALES" }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "use_database failed: {:?}", resp.error);
    assert_eq!(resp.data["schema"], "SALES");

    let id = h.send(
        "query",
        json!({ "session": "e2e", "sql": "SELECT name FROM items" }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "query after switch failed: {:?}", resp.error);
    assert_eq!(resp.data["statements"][0]["rows"][0][0], "widget");

    // Explicit catalog/schema on a SQL request ensures the right database even if the
    // session was switched elsewhere.
    let id = h.send(
        "query",
        json!({
            "session": "e2e", "schema": "PUBLIC", "sql": "SELECT name FROM items"
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "query with schema param failed: {:?}", resp.error);
    assert_eq!(resp.data["statements"][0]["rows"][0][0], "public-item");
}

fn setup_e2e(name: &str) -> Option<Harness> {
    let driver = driver_dir()?;
    let settings = Settings {
        driver_paths: vec![driver],
        ..Settings::default()
    };
    let bridge = BridgeClient::new(Waker::new(|| {}));
    let (configure_id, info_id) = bridge.restart(&settings).expect("start Java bridge");
    let mut h = Harness {
        bridge,
        queue: VecDeque::new(),
    };
    assert!(h.wait_for(configure_id).ok);
    assert!(h.wait_for(info_id).ok);
    let id = h.send(
        "connect",
        json!({
            "session": "e2e",
            "url": format!("jdbc:h2:mem:{name};DB_CLOSE_DELAY=-1"),
            "driver": "org.h2.Driver",
            "user": "sa",
            "password": ""
        }),
    );
    assert!(h.wait_for(id).ok, "connect failed");
    Some(h)
}

#[test]
fn manual_transaction_commit_and_rollback() {
    let Some(mut h) = setup_e2e("tx") else {
        eprintln!("skip: no JDBC driver");
        return;
    };

    let id = h.send(
        "execute",
        json!({
            "session": "e2e", "sql": "CREATE TABLE tx_items(id INT PRIMARY KEY, name VARCHAR(50))"
        }),
    );
    assert!(h.wait_for(id).ok);

    let id = h.send(
        "set_auto_commit",
        json!({ "session": "e2e", "autoCommit": false }),
    );
    assert_eq!(h.wait_for(id).data["autoCommit"], false);

    {
        let sql = "INSERT INTO tx_items VALUES (1, '未提交')";
        let id = h.send("execute", json!({ "session": "e2e", "sql": sql }));
        assert!(h.wait_for(id).ok);
    }
    let id = h.send("rollback", json!({ "session": "e2e" }));
    assert!(h.wait_for(id).ok);
    let id = h.send(
        "query",
        json!({ "session": "e2e", "sql": "SELECT COUNT(*) AS c FROM tx_items" }),
    );
    assert_eq!(h.wait_for(id).data["statements"][0]["rows"][0][0], "0");

    let id = h.send(
        "execute",
        json!({ "session": "e2e", "sql": "INSERT INTO tx_items VALUES (2, '已提交')" }),
    );
    assert!(h.wait_for(id).ok);
    let id = h.send("commit", json!({ "session": "e2e" }));
    assert!(h.wait_for(id).ok);
    let id = h.send(
        "query",
        json!({ "session": "e2e", "sql": "SELECT name FROM tx_items" }),
    );
    assert_eq!(h.wait_for(id).data["statements"][0]["rows"][0][0], "已提交");

    let id = h.send(
        "set_auto_commit",
        json!({ "session": "e2e", "autoCommit": true }),
    );
    assert_eq!(h.wait_for(id).data["autoCommit"], true);
    let id = h.send("rollback", json!({ "session": "e2e" }));
    assert!(!h.wait_for(id).ok, "rollback in auto-commit mode must fail");
}

#[test]
fn import_rows_reports_row_level_errors() {
    let Some(mut h) = setup_e2e("import") else {
        eprintln!("skip: no JDBC driver");
        return;
    };

    let id = h.send(
        "execute",
        json!({
            "session": "e2e",
            "sql": "CREATE TABLE imported(id INT PRIMARY KEY, name VARCHAR(50))"
        }),
    );
    assert!(h.wait_for(id).ok);

    let id = h.send(
        "import_rows",
        json!({
            "session": "e2e",
            "table": "IMPORTED",
            "columns": ["ID", "NAME"],
            "rows": [["1", "Alice"], ["1", "Duplicate"], ["2", "Bob"]],
            "batchSize": 2,
            "stopOnError": false
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "import_rows failed: {:?}", resp.error);
    assert_eq!(resp.data["inserted"], 2);
    assert_eq!(resp.data["failed"], 1);
    assert_eq!(resp.data["errors"][0]["row"], 2);

    let id = h.send(
        "query",
        json!({ "session": "e2e", "sql": "SELECT COUNT(*) FROM IMPORTED" }),
    );
    assert_eq!(h.wait_for(id).data["statements"][0]["rows"][0][0], "2");
}

#[test]
fn gzip_backup_csv_export_and_file_restore() {
    let Some(mut h) = setup_e2e("backup") else {
        eprintln!("skip: no JDBC driver");
        return;
    };

    let id = h.send(
        "execute",
        json!({
            "session": "e2e",
            "sql": "CREATE TABLE backup_items(id INT PRIMARY KEY, name VARCHAR(50)); \
                    INSERT INTO backup_items VALUES (1, '甲,乙'), (2, '丙');"
        }),
    );
    assert!(h.wait_for(id).ok);

    let dir = std::env::temp_dir().join(format!("rwb-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sql_file = dir.join("backup.sql");
    let csv_file = dir.join("backup.csv");

    let id = h.send(
        "export_sql",
        json!({
            "session": "e2e",
            "tables": ["BACKUP_ITEMS"],
            "types": ["TABLE"],
            "includeSchema": true,
            "includeData": true,
            "gzip": true,
            "batchSize": 1,
            "file": sql_file.to_string_lossy()
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "export_sql failed: {:?}", resp.error);
    let gz_path = PathBuf::from(resp.data["file"].as_str().unwrap());
    assert!(gz_path.to_string_lossy().ends_with(".sql.gz"));
    let bytes = std::fs::read(&gz_path).unwrap();
    assert_eq!(&bytes[..2], &[0x1f, 0x8b], "must be gzip compressed");

    let id = h.send(
        "export_csv",
        json!({
            "session": "e2e",
            "tables": ["BACKUP_ITEMS"],
            "gzip": false,
            "file": csv_file.to_string_lossy()
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "export_csv failed: {:?}", resp.error);
    assert_eq!(resp.data["rows"], 2);
    let csv = std::fs::read_to_string(&csv_file).unwrap();
    assert!(csv.starts_with('\u{feff}'));
    assert!(csv.contains("\"甲,乙\""), "CSV must quote commas: {csv}");

    // Drop the table and restore it from the compressed SQL backup.
    let id = h.send(
        "execute",
        json!({ "session": "e2e", "sql": "DROP TABLE BACKUP_ITEMS" }),
    );
    assert!(h.wait_for(id).ok);
    let id = h.send(
        "execute_file",
        json!({
            "session": "e2e",
            "file": gz_path.to_string_lossy(),
            "timeout": 30,
            "stopOnError": true
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "execute_file failed: {:?}", resp.error);
    assert!(resp.data["errors"].as_array().unwrap().is_empty());
    assert!(resp.data["statements"].as_u64().unwrap() >= 2);
    let id = h.send(
        "query",
        json!({ "session": "e2e", "sql": "SELECT COUNT(*) FROM BACKUP_ITEMS" }),
    );
    assert_eq!(h.wait_for(id).data["statements"][0]["rows"][0][0], "2");

    let _ = std::fs::remove_dir_all(&dir);
}

/// Opt-in live SSH forwarding test. Set `RUSTDBWORKBENCH_TEST_SSH_KEY` (private key),
/// `RUSTDBWORKBENCH_TEST_SSH_HOST` / `_PORT` / `_USER` to run against a local sshd.
#[test]
fn ssh_tunnel_forwards_local_port() {
    let (Ok(key), Ok(host), Ok(user)) = (
        std::env::var("RUSTDBWORKBENCH_TEST_SSH_KEY"),
        std::env::var("RUSTDBWORKBENCH_TEST_SSH_HOST"),
        std::env::var("RUSTDBWORKBENCH_TEST_SSH_USER"),
    ) else {
        eprintln!("skip: no SSH test server configured");
        return;
    };
    let port = std::env::var("RUSTDBWORKBENCH_TEST_SSH_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(22);
    let echo = TcpListener::bind("127.0.0.1:0").unwrap();
    let echo_port = echo.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in echo.incoming().flatten() {
            std::thread::spawn(move || {
                let mut s = stream;
                let mut buf = [0u8; 64];
                if s.read(&mut buf).ok().is_some() {
                    let _ = s.write_all(b"pong");
                }
            });
        }
    });

    let mgr = SshManager::new().unwrap();
    let opts = SshOptions {
        host: host.clone(),
        port,
        user,
        password: String::new(),
        key_path: key,
        local_port: 0,
        remote_host: "127.0.0.1".into(),
        remote_port: echo_port,
        known_fingerprint: None,
    };
    let (url, fingerprint) = mgr
        .ensure_tunnel("tunnel-test", &opts, "jdbc:mysql://127.0.0.1:3306/db")
        .expect("SSH tunnel must connect");
    assert!(!fingerprint.is_empty());
    let local_port: u16 = url
        .split("127.0.0.1:")
        .nth(1)
        .unwrap()
        .split(|c: char| !c.is_ascii_digit())
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", local_port)).unwrap();
    stream.write_all(b"ping").unwrap();
    let mut reply = [0u8; 4];
    stream.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, b"pong");
    mgr.stop_tunnel("tunnel-test");
}

/// Regression: connecting from the object tree must start the SSH tunnel too,
/// not just the "test connection" button in the connection dialog.
#[test]
fn connect_profile_starts_ssh_tunnel() {
    let (Ok(key), Ok(host), Ok(user)) = (
        std::env::var("RUSTDBWORKBENCH_TEST_SSH_KEY"),
        std::env::var("RUSTDBWORKBENCH_TEST_SSH_HOST"),
        std::env::var("RUSTDBWORKBENCH_TEST_SSH_USER"),
    ) else {
        eprintln!("skip: no SSH test server configured");
        return;
    };
    let port = std::env::var("RUSTDBWORKBENCH_TEST_SSH_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(22);
    let mut wb = rustdb_workbench::app::Workbench::new();
    let profile = rustdb_workbench::config::ConnectionProfile {
        id: "ssh-tree-connect".into(),
        name: "SSH 树连接".into(),
        db_type: "MySQL 8+".into(),
        driver: "com.mysql.cj.jdbc.Driver".into(),
        url: "jdbc:mysql://127.0.0.1:3306/db".into(),
        ssh_host: host,
        ssh_port: port,
        ssh_user: user,
        ssh_key_path: key,
        ssh_remote_host: "127.0.0.1".into(),
        ssh_remote_port: 3306,
        ..Default::default()
    };
    wb.connect_profile(&profile);
    assert!(
        wb.toast.as_ref().is_none_or(|(_, danger)| !*danger),
        "unexpected error: {:?}",
        wb.toast
    );
    assert!(wb.ssh.is_active("ssh-tree-connect"));
    wb.stop_ssh_tunnel("ssh-tree-connect");
}

/// Keeps Rust's fast pre-check (`util::sql_is_readonly`) and Java's authoritative
/// `Session.isSelectOnly` in lockstep. Runs without a JDBC driver.
#[test]
fn rust_java_readonly_classification_agrees() {
    let bridge = BridgeClient::new(Waker::new(|| {}));
    let (configure_id, info_id) = bridge
        .restart(&Settings::default())
        .expect("start Java bridge");
    let mut h = Harness {
        bridge,
        queue: VecDeque::new(),
    };
    assert!(h.wait_for(configure_id).ok);
    assert!(h.wait_for(info_id).ok);

    let corpus = [
        "SELECT 1",
        "SELECT * INTO t2 FROM t",
        "SELECT * FROM t FOR UPDATE",
        "SELECT [DROP], [UPDATE] FROM [INSERT]",
        "SELECT 'DROP TABLE t' AS note",
        "WITH x AS (SELECT 1) SELECT * FROM x",
        "WITH x AS (SELECT 1) DELETE FROM t",
        "WITH x AS (SELECT 1) SELECT * FROM x FOR UPDATE",
        "EXPLAIN SELECT * FROM t",
        "EXPLAIN ANALYZE DELETE FROM t",
        "EXPLAIN (ANALYZE, BUFFERS) DELETE FROM t",
        "EXPLAIN ANALYSE SELECT 1",
        "SHOW TABLES",
        "DESCRIBE t",
        "VALUES (1)",
        "PRAGMA table_info(t)",
        "DELETE FROM t",
        "MERGE INTO t USING s ON t.id = s.id WHEN MATCHED THEN UPDATE SET t.a = s.a",
        "CALL my_proc()",
        "SELECT 1; DROP TABLE t;",
        "SELECT 1; SELECT 2;",
        "-- DELETE FROM t\nSELECT 1",
        "/* DELETE FROM t */ SELECT 1",
        // `#` cases live in `rust_java_hash_comment_dialect_agrees`: whether it is a comment
        // depends on the dialect, so they cannot sit in this dialect-less corpus.
        "SELECT `DROP`, \"DELETE\" FROM t",
        // MySQL / MariaDB executable comments are executed, so the guard must see their body.
        "/*!50000 DELETE FROM t */",
        "/*! DELETE FROM t */",
        "/*M!100100 DELETE FROM t */",
        "SELECT 1 /*!50000 , 2 AS b */",
        "SELECT 1 /*!50000 ; DROP TABLE t */",
        // `--` only starts a comment when whitespace follows it.
        "SELECT 1--x; DROP TABLE t",
        "SELECT 1 -- DROP TABLE t",
        "SELECT 1--1",
        "SELECT 1 --",
        "",
    ];
    for sql in corpus {
        let rust_readonly = rustdb_workbench::util::sql_is_readonly(sql);
        let id = h.send("sql_classify", json!({ "sql": sql }));
        let resp = h.wait_for(id);
        assert!(resp.ok, "sql_classify failed for {sql:?}: {:?}", resp.error);
        let java_readonly = resp.data["readonly"].as_bool().unwrap_or(false);
        assert_eq!(
            rust_readonly, java_readonly,
            "read-only verdict mismatch for {sql:?}"
        );
    }
}

/// `#` is a line comment on MySQL / MariaDB only: PostgreSQL reads it as bitwise XOR and
/// SQL Server uses `#tmp` for temporary tables, so treating it as a comment everywhere let
/// `SELECT 1 # 1; DROP TABLE t` pass the read-only guard. Keeps Rust
/// `util::sql_is_readonly_for_dialect` and Java `sql_classify` (which now takes an optional
/// `dialect`) in lockstep for `mysql`, `postgres`, `generic` and the dialect-less default.
#[test]
fn rust_java_hash_comment_dialect_agrees() {
    let bridge = BridgeClient::new(Waker::new(|| {}));
    let (configure_id, info_id) = bridge
        .restart(&Settings::default())
        .expect("start Java bridge");
    let mut h = Harness {
        bridge,
        queue: VecDeque::new(),
    };
    assert!(h.wait_for(configure_id).ok);
    assert!(h.wait_for(info_id).ok);

    // (dialect, sql, expected read-only verdict, expected statement count)
    let cases: &[(&str, &str, bool, usize)] = &[
        // MySQL: everything after `#` on the line really is a comment.
        ("mysql", "SELECT 1 # c", true, 1),
        ("mysql", "# DROP TABLE t\nSELECT 1", true, 1),
        ("mysql", "SELECT 1 # c; DROP TABLE t", true, 1),
        // The comment still ends at the newline, so the next line splits normally.
        ("mysql", "SELECT 1 # c\n; DROP TABLE t", false, 2),
        // PostgreSQL: `#` is an operator / identifier prefix, never a comment.
        ("postgres", "SELECT 1 # 1", true, 1),
        ("postgres", "SELECT 1 # 1; DROP TABLE t", false, 2),
        ("postgres", "SELECT * FROM #tmp", true, 1),
        ("postgres", "SELECT * FROM #tmp; DROP TABLE t", false, 2),
        ("postgres", "# DROP TABLE t\nSELECT 1", false, 1),
        // Unknown driver: same conservative behaviour as every non-MySQL dialect.
        ("generic", "SELECT 1 # 1; DROP TABLE t", false, 2),
        ("generic", "SELECT * FROM #tmp; DROP TABLE t", false, 2),
        ("sqlserver", "SELECT * FROM #tmp; DROP TABLE t", false, 2),
    ];
    for (dialect, sql, expected_readonly, expected_statements) in cases {
        let rust_readonly = rustdb_workbench::util::sql_is_readonly_for_dialect(sql, dialect);
        let rust_statements =
            rustdb_workbench::util::split_statements_for_dialect(sql, dialect).len();
        let id = h.send("sql_classify", json!({ "sql": sql, "dialect": dialect }));
        let resp = h.wait_for(id);
        assert!(
            resp.ok,
            "sql_classify failed for {dialect}/{sql:?}: {:?}",
            resp.error
        );
        let java_readonly = resp.data["readonly"].as_bool().unwrap_or(false);
        let java_statements = resp.data["statements"]
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0);
        assert_eq!(
            rust_readonly, java_readonly,
            "read-only verdict mismatch for {dialect}/{sql:?}"
        );
        assert_eq!(
            *expected_readonly, java_readonly,
            "unexpected Java verdict for {dialect}/{sql:?}"
        );
        assert_eq!(
            rust_statements, java_statements,
            "statement count mismatch for {dialect}/{sql:?}"
        );
        assert_eq!(
            *expected_statements, java_statements,
            "unexpected statement count for {dialect}/{sql:?}"
        );
    }

    // No dialect at all: the conservative default treats `#` as code.
    for sql in [
        "SELECT 1 # 1; DROP TABLE t",
        "SELECT * FROM #tmp; DROP TABLE t",
        "# DROP TABLE t\nSELECT 1",
    ] {
        let rust_readonly = rustdb_workbench::util::sql_is_readonly(sql);
        let id = h.send("sql_classify", json!({ "sql": sql }));
        let resp = h.wait_for(id);
        assert!(resp.ok, "sql_classify failed for {sql:?}: {:?}", resp.error);
        let java_readonly = resp.data["readonly"].as_bool().unwrap_or(false);
        assert_eq!(
            rust_readonly, java_readonly,
            "read-only verdict mismatch for {sql:?}"
        );
        assert!(
            !java_readonly,
            "dialect-less default must not treat `#` as a comment: {sql:?}"
        );
    }
}

/// Keeps Rust `dialect::dialect_for_product` and Java `Session.dialectFor` in lockstep.
#[test]
fn rust_java_dialect_classification_agrees() {
    let bridge = BridgeClient::new(Waker::new(|| {}));
    let (configure_id, info_id) = bridge
        .restart(&Settings::default())
        .expect("start Java bridge");
    let mut h = Harness {
        bridge,
        queue: VecDeque::new(),
    };
    assert!(h.wait_for(configure_id).ok);
    assert!(h.wait_for(info_id).ok);

    let products = [
        "MySQL",
        "MariaDB",
        "OceanBase",
        "TiDB",
        "Apache Doris",
        "TDSQL",
        "GBase 8a",
        "PostgreSQL",
        "openGauss",
        "GaussDB",
        "KingbaseES",
        "Oscar",
        "Greenplum",
        "GBase 8c",
        "Oracle",
        "DM DBMS",
        "Dameng",
        "XuGu",
        "SQL Server",
        "Microsoft SQL Server",
        "DB2",
        "GBase 8s",
        "Informix",
        "SQLite",
        "H2",
        "ClickHouse",
        "Some Unknown DB",
    ];
    for product in products {
        let rust_dialect = rustdb_workbench::dialect::dialect_for_product(product).as_str();
        let id = h.send("dialect_info", json!({ "product": product }));
        let resp = h.wait_for(id);
        assert!(
            resp.ok,
            "dialect_info failed for {product:?}: {:?}",
            resp.error
        );
        assert_eq!(
            Some(rust_dialect),
            resp.data["dialect"].as_str(),
            "dialect mismatch for {product:?}"
        );
    }
}

#[test]
fn atomic_data_grid_save_rolls_back_on_row_count_mismatch() {
    let Some(driver) = driver_dir() else {
        eprintln!("skip: no JDBC driver configured");
        return;
    };
    let settings = Settings {
        driver_paths: vec![driver],
        ..Settings::default()
    };
    let bridge = BridgeClient::new(Waker::new(|| {}));
    let (configure_id, info_id) = bridge.restart(&settings).expect("start Java bridge");
    let mut h = Harness {
        bridge,
        queue: VecDeque::new(),
    };
    assert!(h.wait_for(configure_id).ok);
    assert!(h.wait_for(info_id).ok);

    let id = h.send(
        "connect",
        json!({
            "session": "atomic_save",
            "driver": "org.h2.Driver",
            "url": "jdbc:h2:mem:atomic_save;DB_CLOSE_DELAY=-1",
            "user": "sa",
            "password": ""
        }),
    );
    let connect = h.wait_for(id);
    assert!(connect.ok, "connect failed: {:?}", connect.error);

    let id = h.send(
        "execute",
        json!({
            "session": "atomic_save",
            "sql": "CREATE TABLE atomic_people(id INT PRIMARY KEY, name VARCHAR(50));\
                    INSERT INTO atomic_people VALUES (1, 'A'), (2, 'B');"
        }),
    );
    assert!(h.wait_for(id).ok);

    // 第二条 UPDATE 命中 0 行：整批必须回滚，第一条也不能提交。
    let id = h.send(
        "execute",
        json!({
            "session": "atomic_save",
            "atomic": true,
            "sql": "UPDATE atomic_people SET name = 'X' WHERE id = 1;\
                    UPDATE atomic_people SET name = 'Y' WHERE id = 999;"
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "atomic execute failed: {:?}", resp.error);
    assert_eq!(resp.data["rolledBack"], true);
    assert_eq!(resp.data["statements"][0]["updateCount"], 1);
    assert_eq!(resp.data["statements"][1]["updateCount"], 0);

    let id = h.send(
        "query",
        json!({
            "session": "atomic_save",
            "sql": "SELECT COUNT(*) FROM atomic_people WHERE name = 'X'",
            "maxRows": 10
        }),
    );
    let resp = h.wait_for(id);
    assert!(resp.ok, "verify query failed: {:?}", resp.error);
    assert_eq!(resp.data["statements"][0]["rows"][0][0], "0");
}
