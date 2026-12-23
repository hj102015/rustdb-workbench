use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Group key used for legacy global driver paths without a database type.
pub const LEGACY_DRIVER_GROUP: &str = "__legacy__";

/// User-configurable runtime paths and preferences.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// Path to the `java` executable or its JDK home directory. Empty = auto-detect.
    #[serde(default)]
    pub java_path: String,
    /// Database type -> JDBC jar/directory paths maintained by the user.
    /// Each type gets an isolated class loader in the Java bridge.
    #[serde(default)]
    pub driver_bindings: BTreeMap<String, Vec<String>>,
    /// Legacy global driver paths; migrated into `driver_bindings` on startup.
    #[serde(default)]
    pub driver_paths: Vec<String>,
    /// `system`, `light` or `dark`.
    #[serde(default = "default_appearance")]
    pub appearance: String,
    /// Maximum rows fetched for a data grid page.
    #[serde(default = "default_page_size")]
    pub page_size: usize,
    /// Statement / network timeout in seconds.
    #[serde(default = "default_timeout")]
    pub query_timeout: u64,
    /// Ask for confirmation before executing write SQL on a production connection.
    #[serde(default = "default_true")]
    pub confirm_production: bool,
    #[serde(default = "default_true")]
    pub save_passwords: bool,
}

fn default_appearance() -> String { "system".into() }
fn default_page_size() -> usize { 500 }
fn default_timeout() -> u64 { 30 }
fn default_true() -> bool { true }

impl Default for Settings {
    fn default() -> Self {
        Self {
            java_path: String::new(),
            driver_bindings: BTreeMap::new(),
            driver_paths: Vec::new(),
            appearance: default_appearance(),
            page_size: default_page_size(),
            query_timeout: default_timeout(),
            confirm_production: true,
            save_passwords: true,
        }
    }
}

/// Split a user-entered group path into unlimited hierarchy levels.
pub fn split_group_path(text: &str) -> Vec<String> {
    text.split(|c| c == '/' || c == '\\')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn join_group_path(path: &[String]) -> String {
    path.join(" / ")
}

mod group_serde {
    use serde::{Deserialize, Deserializer};

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum GroupValue {
            Path(Vec<String>),
            Legacy(String),
        }
        match GroupValue::deserialize(d)? {
            GroupValue::Path(parts) => Ok(parts
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()),
            GroupValue::Legacy(s) => Ok(super::split_group_path(&s)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionProfile {
    pub id: String,
    pub name: String,
    /// Nested group path, e.g. ["生产", "华东", "核心"]. Accepts legacy "A/B" strings.
    #[serde(default, deserialize_with = "group_serde::deserialize")]
    pub group: Vec<String>,
    /// Database type key (matches the JDBC driver manager preset label).
    /// Determines which configured jar group is used when connecting.
    #[serde(default)]
    pub db_type: String,
    /// JDBC driver class name; empty = auto-detect via `acceptsURL`.
    #[serde(default)]
    pub driver: String,
    pub url: String,
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub production: bool,
    #[serde(default)]
    pub properties: Vec<(String, String)>,
}

impl Default for ConnectionProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            group: Vec::new(),
            db_type: String::new(),
            driver: String::new(),
            url: String::new(),
            user: String::new(),
            password: String::new(),
            read_only: false,
            production: false,
            properties: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppConfig {
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub connections: Vec<ConnectionProfile>,
    /// Persisted group paths, including empty groups.
    #[serde(default)]
    pub groups: Vec<Vec<String>>,
    #[serde(default)]
    pub query_history: Vec<String>,
}

pub fn config_dir() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    let new_dir = base.join("RustDBWorkbench");
    let old_dir = base.join("JdbcWorkbench");
    // Migrate the previous JdbcWorkbench configuration once so saved connections are kept.
    if !new_dir.join("config.json").exists() && old_dir.join("config.json").is_file() {
        let _ = fs::create_dir_all(&new_dir);
        let _ = fs::rename(old_dir.join("config.json"), new_dir.join("config.json"));
    }
    new_dir
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    let Ok(text) = fs::read_to_string(&path) else {
        return AppConfig::default();
    };
    let mut cfg: AppConfig = serde_json::from_str(&text).unwrap_or_default();
    for conn in &mut cfg.connections {
        if !conn.password.is_empty() {
            conn.password = deobfuscate(&conn.password);
        }
    }
    cfg
}

pub fn save_config(cfg: &AppConfig) -> std::io::Result<()> {
    let dir = config_dir();
    fs::create_dir_all(&dir)?;
    let mut copy = cfg.clone();
    for conn in &mut copy.connections {
        if !conn.password.is_empty() {
            conn.password = obfuscate(&conn.password);
        }
    }
    let text = serde_json::to_string_pretty(&copy)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    fs::write(config_path(), text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(config_path(), fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Lightweight obfuscation so passwords are not stored in plain text.
/// This is NOT encryption: use OS credential storage for high-security needs.
/// Keep the historical key so existing saved passwords remain readable after the rename.
fn obfuscate(plain: &str) -> String {
    const KEY: &[u8] = b"JdbcWorkbench-0.1";
    let mut out = String::with_capacity(plain.len() * 2);
    for (i, b) in plain.as_bytes().iter().enumerate() {
        let x = b ^ KEY[i % KEY.len()] ^ 0x5a;
        out.push_str(&format!("{:02x}", x));
    }
    out
}

fn deobfuscate(encoded: &str) -> String {
    const KEY: &[u8] = b"JdbcWorkbench-0.1";
    let bytes: Vec<u8> = (0..encoded.len())
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(&encoded[i..(i + 2).min(encoded.len())], 16).ok())
        .collect();
    let mut out = Vec::with_capacity(bytes.len());
    for (i, b) in bytes.iter().enumerate() {
        out.push(b ^ KEY[i % KEY.len()] ^ 0x5a);
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_roundtrip() {
        let p = "p@ssw0rd-中文-!@#$%";
        assert_eq!(deobfuscate(&obfuscate(p)), p);
        assert_ne!(obfuscate(p), p);
    }

    #[test]
    fn config_defaults() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.settings.page_size, 500);
        assert_eq!(cfg.settings.query_timeout, 30);
        assert!(cfg.settings.java_path.is_empty());
    }

    #[test]
    fn group_path_legacy_and_nested() {
        let cfg: AppConfig = serde_json::from_str(r#"{
            "connections": [
                {"id":"a","name":"A","url":"jdbc:x","group":"生产 / 华东 / 核心"},
                {"id":"b","name":"B","url":"jdbc:x","group":["测试","集成","一层","二层"]}
            ],
            "groups": [["生产","华东"]]
        }"#).unwrap();
        assert_eq!(cfg.connections[0].group, vec!["生产", "华东", "核心"]);
        assert_eq!(cfg.connections[1].group, vec!["测试", "集成", "一层", "二层"]);
        assert_eq!(cfg.groups, vec![vec!["生产", "华东"]]);
        assert_eq!(join_group_path(&cfg.connections[0].group), "生产 / 华东 / 核心");
    }

    #[test]
    fn driver_bindings_and_db_type_roundtrip() {
        let cfg: AppConfig = serde_json::from_str(r#"{
            "settings": {
                "driver_bindings": {
                    "openGauss": ["/opt/jdbc/opengauss-jdbc.jar"],
                    "MySQL 8+": ["/opt/jdbc/mysql", "/opt/jdbc/mysql/mysql-connector-j.jar"]
                }
            },
            "connections": [
                {"id":"c1","name":"Gauss","db_type":"openGauss","driver":"org.opengauss.Driver","url":"jdbc:opengauss://127.0.0.1:5432/db"}
            ]
        }"#).unwrap();
        assert_eq!(cfg.settings.driver_bindings["openGauss"], vec!["/opt/jdbc/opengauss-jdbc.jar"]);
        assert_eq!(cfg.settings.driver_bindings["MySQL 8+"].len(), 2);
        assert_eq!(cfg.connections[0].db_type, "openGauss");
        let saved = serde_json::to_string(&cfg).unwrap();
        assert!(saved.contains("driver_bindings"));
        assert!(saved.contains("db_type"));
    }
}
