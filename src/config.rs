use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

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
    /// Database type -> custom JDBC driver class name. Empty = the built-in preset class,
    /// and a custom value is loaded explicitly even when the jar has no service descriptor.
    #[serde(default)]
    pub driver_classes: BTreeMap<String, String>,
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
    /// SSH host:port -> accepted SHA256 host key fingerprint (trust on first use).
    #[serde(default)]
    pub ssh_known_hosts: BTreeMap<String, String>,
}

fn default_appearance() -> String { "system".into() }
fn default_page_size() -> usize { 500 }
fn default_timeout() -> u64 { 30 }
fn default_ssh_port() -> u16 { 22 }
fn default_true() -> bool { true }

impl Default for Settings {
    fn default() -> Self {
        Self {
            java_path: String::new(),
            driver_bindings: BTreeMap::new(),
            driver_classes: BTreeMap::new(),
            driver_paths: Vec::new(),
            appearance: default_appearance(),
            page_size: default_page_size(),
            query_timeout: default_timeout(),
            confirm_production: true,
            save_passwords: true,
            ssh_known_hosts: BTreeMap::new(),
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
    /// SSH tunnel host. Empty = direct connection.
    #[serde(default)]
    pub ssh_host: String,
    #[serde(default = "default_ssh_port")]
    pub ssh_port: u16,
    #[serde(default)]
    pub ssh_user: String,
    #[serde(default)]
    pub ssh_password: String,
    #[serde(default)]
    pub ssh_key_path: String,
    /// 0 = pick a free local port automatically.
    #[serde(default)]
    pub ssh_local_port: u16,
    /// Database host:port as seen from the SSH server.
    #[serde(default)]
    pub ssh_remote_host: String,
    #[serde(default)]
    pub ssh_remote_port: u16,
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
            ssh_host: String::new(),
            ssh_port: default_ssh_port(),
            ssh_user: String::new(),
            ssh_password: String::new(),
            ssh_key_path: String::new(),
            ssh_local_port: 0,
            ssh_remote_host: String::new(),
            ssh_remote_port: 0,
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
    /// Legacy query history. Only read to migrate into `history.json`; never written back.
    #[serde(default, skip_serializing)]
    pub query_history: Vec<String>,
}

/// Portable bundle written by "导出配置" and read by "导入配置".
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ConnectionBundle {
    #[serde(default = "bundle_version")]
    pub version: u32,
    #[serde(default)]
    pub connections: Vec<ConnectionProfile>,
    #[serde(default)]
    pub groups: Vec<Vec<String>>,
}

fn bundle_version() -> u32 { 1 }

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

/// Query history lives in its own file so it never bloats `config.json`.
pub fn history_path() -> PathBuf {
    config_dir().join("history.json")
}

#[derive(Serialize, Deserialize)]
struct HistoryFile {
    #[serde(default)]
    entries: Vec<String>,
}

pub fn load_history() -> Vec<String> {
    let Ok(text) = fs::read_to_string(history_path()) else {
        return Vec::new();
    };
    serde_json::from_str::<HistoryFile>(&text)
        .map(|f| f.entries)
        .unwrap_or_default()
}

pub fn save_history(entries: &[String]) -> std::io::Result<()> {
    let dir = config_dir();
    fs::create_dir_all(&dir)?;
    let text = serde_json::to_string_pretty(&HistoryFile { entries: entries.to_vec() })
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    let path = history_path();
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &path)?;
    Ok(())
}

/// Writes the selected connections (with passwords obfuscated, same as `config.json`)
/// plus the group paths to a portable JSON file.
pub fn export_connections(
    path: &Path,
    connections: &[ConnectionProfile],
    groups: &[Vec<String>],
) -> std::io::Result<usize> {
    let mut bundle = ConnectionBundle {
        version: 1,
        connections: connections.to_vec(),
        groups: groups.to_vec(),
    };
    for conn in &mut bundle.connections {
        if !conn.password.is_empty() {
            conn.password = obfuscate(&conn.password);
        }
        if !conn.ssh_password.is_empty() {
            conn.ssh_password = obfuscate(&conn.ssh_password);
        }
    }
    let text = serde_json::to_string_pretty(&bundle)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    fs::write(path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(bundle.connections.len())
}

/// Reads an exported bundle and restores the obfuscated passwords.
pub fn load_connection_bundle(path: &Path) -> Result<ConnectionBundle, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("无法读取文件: {e}"))?;
    let mut bundle: ConnectionBundle =
        serde_json::from_str(&text).map_err(|e| format!("不是有效的连接配置文件: {e}"))?;
    for conn in &mut bundle.connections {
        if !conn.password.is_empty() {
            conn.password = deobfuscate(&conn.password);
        }
        if !conn.ssh_password.is_empty() {
            conn.ssh_password = deobfuscate(&conn.ssh_password);
        }
    }
    Ok(bundle)
}

/// Outcome of the startup configuration load, so the UI can warn the user
/// instead of silently starting with an empty profile list.
#[derive(Debug, Clone, Default)]
pub struct LoadReport {
    /// Set when an unreadable/corrupt config was moved aside before falling back to defaults.
    pub broken_backup: Option<PathBuf>,
    /// Set when the previous config could not be preserved (neither parsed nor backed up).
    pub broken_error: Option<String>,
}

pub fn load_config_report() -> (AppConfig, LoadReport) {
    let path = config_path();
    let mut report = LoadReport::default();
    let Ok(text) = fs::read_to_string(&path) else {
        return (AppConfig::default(), report);
    };
    let mut cfg: AppConfig = match serde_json::from_str(&text) {
        Ok(cfg) => cfg,
        Err(e) => {
            // Never let a later save overwrite the user's connections with defaults:
            // keep the original file next to the new one.
            let backup = path.with_file_name(format!("config.broken-{}.json", unix_secs()));
            match fs::copy(&path, &backup) {
                Ok(_) => report.broken_backup = Some(backup),
                Err(err) => report.broken_error = Some(format!("{e}；备份失败: {err}")),
            }
            AppConfig::default()
        }
    };
    for conn in &mut cfg.connections {
        if !conn.password.is_empty() {
            conn.password = deobfuscate(&conn.password);
        }
        if !conn.ssh_password.is_empty() {
            conn.ssh_password = deobfuscate(&conn.ssh_password);
        }
    }
    (cfg, report)
}

pub fn load_config() -> AppConfig {
    load_config_report().0
}

/// Seconds-resolution suffix used for backup file names.
fn unix_secs() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .to_string()
}

pub fn save_config(cfg: &AppConfig) -> std::io::Result<()> {
    let dir = config_dir();
    fs::create_dir_all(&dir)?;
    let mut copy = cfg.clone();
    for conn in &mut copy.connections {
        if !conn.password.is_empty() {
            conn.password = obfuscate(&conn.password);
        }
        if !conn.ssh_password.is_empty() {
            conn.ssh_password = obfuscate(&conn.ssh_password);
        }
    }
    let text = serde_json::to_string_pretty(&copy)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    // Write then rename so an interrupted save can never leave a half-written config,
    // which would otherwise be treated as corrupt on the next start.
    let path = config_path();
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &path)?;
    Ok(())
}

/// Lightweight obfuscation so passwords are not stored in plain text.
/// This is NOT encryption: use OS credential storage for high-security needs.
/// Keep the historical key so existing saved passwords remain readable after the rename.
pub(crate) fn obfuscate(plain: &str) -> String {
    const KEY: &[u8] = b"JdbcWorkbench-0.1";
    let mut out = String::with_capacity(plain.len() * 2);
    for (i, b) in plain.as_bytes().iter().enumerate() {
        let x = b ^ KEY[i % KEY.len()] ^ 0x5a;
        out.push_str(&format!("{:02x}", x));
    }
    out
}

pub(crate) fn deobfuscate(encoded: &str) -> String {
    const KEY: &[u8] = b"JdbcWorkbench-0.1";
    // Hand-edited or corrupted configs may hold plain text here; decode only when the
    // value is well-formed hex so slicing can never land inside a multi-byte character.
    if encoded.len() % 2 != 0 || !encoded.bytes().all(|b| b.is_ascii_hexdigit()) {
        return encoded.to_string();
    }
    let bytes: Vec<u8> = (0..encoded.len())
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(&encoded[i..i + 2], 16).ok())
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
    fn deobfuscate_keeps_plain_text_that_is_not_hex() {
        // Hand-edited configs must not crash the startup path.
        assert_eq!(deobfuscate("明文密码"), "明文密码");
        assert_eq!(deobfuscate("p@ss"), "p@ss");
        assert_eq!(deobfuscate("abc"), "abc");
    }

    #[test]
    fn connection_bundle_roundtrip_obfuscates_password() {
        let path = std::env::temp_dir().join(format!(
            "rustdb-wb-bundle-{}-{}.json",
            std::process::id(),
            unix_secs()
        ));
        let conns = vec![ConnectionProfile {
            id: "c1".into(),
            name: "测试".into(),
            password: "秘密-pass".into(),
            ..Default::default()
        }];
        assert_eq!(export_connections(&path, &conns, &[vec!["生产".into()]]).unwrap(), 1);
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("秘密-pass"));
        let loaded = load_connection_bundle(&path).unwrap();
        assert_eq!(loaded.connections[0].password, "秘密-pass");
        assert_eq!(loaded.groups, vec![vec!["生产".to_string()]]);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn legacy_query_history_is_read_but_not_saved() {
        let cfg: AppConfig = serde_json::from_str(r#"{"query_history":["select 1"]}"#).unwrap();
        assert_eq!(cfg.query_history, vec!["select 1"]);
        assert!(!serde_json::to_string(&cfg).unwrap().contains("query_history"));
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
                },
                "driver_classes": {
                    "openGauss": "com.vendor.OpenGaussDriver"
                }
            },
            "connections": [
                {"id":"c1","name":"Gauss","db_type":"openGauss","driver":"org.opengauss.Driver","url":"jdbc:opengauss://127.0.0.1:5432/db"}
            ]
        }"#).unwrap();
        assert_eq!(cfg.settings.driver_bindings["openGauss"], vec!["/opt/jdbc/opengauss-jdbc.jar"]);
        assert_eq!(cfg.settings.driver_bindings["MySQL 8+"].len(), 2);
        assert_eq!(cfg.settings.driver_classes["openGauss"], "com.vendor.OpenGaussDriver");
        assert_eq!(cfg.connections[0].db_type, "openGauss");
        let saved = serde_json::to_string(&cfg).unwrap();
        assert!(saved.contains("driver_bindings"));
        assert!(saved.contains("driver_classes"));
        assert!(saved.contains("db_type"));
    }
}
