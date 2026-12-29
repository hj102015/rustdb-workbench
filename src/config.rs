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
    /// Theme palette id (see `palette::PALETTES`).
    #[serde(default = "default_palette")]
    pub theme_palette: String,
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
    /// Action id -> shortcut text (`mod-shift-s`, etc.). Empty value disables the action.
    /// Missing keys fall back to the built-in defaults in `shortcuts::default_bindings`.
    #[serde(default)]
    pub keybindings: BTreeMap<String, String>,
    /// Per-table data grid column layouts, keyed by `connection_id/schema.table`.
    #[serde(default)]
    pub grid_layouts: BTreeMap<String, crate::ui::data_grid::view::GridLayout>,
    /// Optional local directory of `.sql` scripts shown in the SQL library sidebar.
    #[serde(default)]
    pub sql_library_dir: String,
    /// UI language tag (`system`, `zh-CN`, `en-US`).
    #[serde(default = "default_language")]
    pub language: String,
    /// Encrypt stored passwords with a local machine key instead of plain text.
    #[serde(default)]
    pub encrypt_passwords: bool,
    /// Automatically re-establish dropped connections and retry the failed read/query once.
    #[serde(default = "default_true")]
    pub auto_reconnect: bool,
    /// JVM-wide SOCKS5 proxy (empty = disabled). Useful for JDBC over a jump proxy.
    #[serde(default)]
    pub socks_proxy_host: String,
    #[serde(default = "default_socks_port")]
    pub socks_proxy_port: u16,
    /// JVM-wide HTTP proxy (empty = disabled).
    #[serde(default)]
    pub http_proxy_host: String,
    #[serde(default)]
    pub http_proxy_port: u16,
}

fn default_language() -> String {
    "system".into()
}
fn default_socks_port() -> u16 {
    1080
}

fn default_appearance() -> String {
    "system".into()
}
fn default_palette() -> String {
    "default".into()
}
fn default_page_size() -> usize {
    500
}
fn default_timeout() -> u64 {
    30
}
fn default_ssh_port() -> u16 {
    22
}
fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            java_path: String::new(),
            driver_bindings: BTreeMap::new(),
            driver_classes: BTreeMap::new(),
            driver_paths: Vec::new(),
            appearance: default_appearance(),
            theme_palette: default_palette(),
            page_size: default_page_size(),
            query_timeout: default_timeout(),
            confirm_production: true,
            save_passwords: true,
            ssh_known_hosts: BTreeMap::new(),
            keybindings: BTreeMap::new(),
            grid_layouts: BTreeMap::new(),
            sql_library_dir: String::new(),
            language: default_language(),
            encrypt_passwords: false,
            auto_reconnect: true,
            socks_proxy_host: String::new(),
            socks_proxy_port: default_socks_port(),
            http_proxy_host: String::new(),
            http_proxy_port: 0,
        }
    }
}

/// Dialect-appropriate JDBC properties to enable TLS for a connection type.
pub fn tls_properties(db_type: &str) -> Vec<(String, String)> {
    let t = db_type.to_ascii_lowercase();
    let props: &[(&str, &str)] =
        if t.contains("mysql") || t.contains("mariadb") || t.contains("oceanbase") {
            &[
                ("useSSL", "true"),
                ("requireSSL", "true"),
                ("sslMode", "REQUIRED"),
            ]
        } else if t.contains("sqlserver") || t.contains("mssql") {
            &[("encrypt", "true")]
        } else if t.contains("clickhouse") {
            &[("ssl", "true")]
        } else if t.contains("postgres")
            || t.contains("kingbase")
            || t.contains("dameng")
            || t.contains("dm")
            || t.contains("greenplum")
        {
            &[("ssl", "true"), ("sslmode", "require")]
        } else {
            &[("ssl", "true")]
        };
    props
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Stable key for persisting a table's grid layout.
pub fn grid_layout_key(
    conn_id: &str,
    catalog: &Option<String>,
    schema: &Option<String>,
    table: &str,
) -> String {
    let scope = schema.as_deref().or(catalog.as_deref()).unwrap_or("");
    if scope.is_empty() {
        format!("{conn_id}/{table}")
    } else {
        format!("{conn_id}/{scope}.{table}")
    }
}

/// Split a user-entered group path into unlimited hierarchy levels.
pub fn split_group_path(text: &str) -> Vec<String> {
    text.split(['/', '\\'])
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
    /// AES-GCM encrypted password stored on disk when `settings.encrypt_passwords` is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_enc: Option<String>,
    /// AES-GCM encrypted SSH password stored on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_password_enc: Option<String>,
    /// Optional connection colour tag (hex RGB, e.g. `#2563eb`).
    #[serde(default)]
    pub color: String,
    /// Free-form connection note shown alongside the tree label.
    #[serde(default)]
    pub remark: String,
    /// Pin the connection to the top of its group.
    #[serde(default)]
    pub pinned: bool,
    /// Append dialect-appropriate TLS JDBC properties (e.g. sslmode=require).
    #[serde(default)]
    pub tls: bool,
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
            password_enc: None,
            ssh_password_enc: None,
            color: String::new(),
            remark: String::new(),
            pinned: false,
            tls: false,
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

fn bundle_version() -> u32 {
    1
}

pub fn config_dir() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    let new_dir = base.join("RustDBWorkbench");
    let old_dir = base.join("JdbcWorkbench");
    migrate_legacy_dir(&old_dir, &new_dir);
    new_dir
}

/// 把旧版 `JdbcWorkbench` 目录里的文件搬到新目录，只在新目录还没有配置时执行一次。
///
/// 这里用 `eprintln!` 而不是 `logging`：`logging::log_dir()` 在拿不到 state 目录时会回落到
/// `config_dir()`，从迁移里调用它会在 Windows 上递归。
fn migrate_legacy_dir(old_dir: &Path, new_dir: &Path) {
    if new_dir.join("config.json").exists() || !old_dir.join("config.json").is_file() {
        return;
    }
    if let Err(e) = fs::create_dir_all(new_dir) {
        eprintln!("创建配置目录失败 {}: {e}", new_dir.display());
        return;
    }
    // 历史与片段也要一起搬，否则升级后查询历史和 SQL 片段会「丢失」。
    for name in ["config.json", "history.json", "snippets.json"] {
        let from = old_dir.join(name);
        let to = new_dir.join(name);
        if !from.is_file() || to.exists() {
            continue;
        }
        if fs::rename(&from, &to).is_ok() {
            continue;
        }
        // 旧目录与新目录不在同一挂载点时 rename 会失败（EXDEV），退化为复制再删除。
        match fs::copy(&from, &to) {
            Ok(_) => {
                let _ = fs::remove_file(&from);
            }
            Err(e) => eprintln!("迁移配置 {} 失败: {e}", from.display()),
        }
    }
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

/// Query history lives in its own file so it never bloats `config.json`.
pub fn history_path() -> PathBuf {
    config_dir().join("history.json")
}

/// 查询历史条目；兼容旧版纯字符串数组。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryRecord {
    pub sql: String,
    #[serde(default)]
    pub conn_id: String,
    #[serde(default)]
    pub at: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum HistoryItem {
    Record(HistoryRecord),
    Legacy(String),
}

#[derive(Serialize, Deserialize)]
struct HistoryFile {
    #[serde(default)]
    entries: Vec<HistoryItem>,
}

pub fn load_history_records() -> Vec<HistoryRecord> {
    let Ok(text) = fs::read_to_string(history_path()) else {
        return Vec::new();
    };
    serde_json::from_str::<HistoryFile>(&text)
        .map(|f| {
            f.entries
                .into_iter()
                .map(|item| match item {
                    HistoryItem::Record(r) => r,
                    HistoryItem::Legacy(sql) => HistoryRecord {
                        sql,
                        conn_id: String::new(),
                        at: 0,
                    },
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn load_history() -> Vec<String> {
    load_history_records().into_iter().map(|r| r.sql).collect()
}

pub fn save_history_records(entries: &[HistoryRecord]) -> std::io::Result<()> {
    let dir = config_dir();
    fs::create_dir_all(&dir)?;
    let items: Vec<HistoryItem> = entries.iter().cloned().map(HistoryItem::Record).collect();
    let text = serde_json::to_string_pretty(&HistoryFile { entries: items })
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

pub fn save_history(entries: &[String]) -> std::io::Result<()> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let records: Vec<HistoryRecord> = entries
        .iter()
        .map(|sql| HistoryRecord {
            sql: sql.clone(),
            conn_id: String::new(),
            at: now,
        })
        .collect();
    save_history_records(&records)
}

/// 重启后恢复的 SQL 标签页会话。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SavedSqlTab {
    pub conn_id: Option<String>,
    pub sql: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SessionState {
    #[serde(default)]
    pub sql_tabs: Vec<SavedSqlTab>,
    #[serde(default)]
    pub active: usize,
}

pub fn session_path() -> PathBuf {
    config_dir().join("session.json")
}

pub fn load_session() -> SessionState {
    let Ok(text) = fs::read_to_string(session_path()) else {
        return SessionState::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_session(session: &SessionState) -> std::io::Result<()> {
    let dir = config_dir();
    fs::create_dir_all(&dir)?;
    let text =
        serde_json::to_string_pretty(session).map_err(|e| std::io::Error::other(e.to_string()))?;
    let path = session_path();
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

/// Writes the selected connections plus the group paths to a portable JSON file.
/// Passwords are exported as plain text, exactly like `config.json`.
pub fn export_connections(
    path: &Path,
    connections: &[ConnectionProfile],
    groups: &[Vec<String>],
) -> std::io::Result<usize> {
    let bundle = ConnectionBundle {
        version: 1,
        connections: connections.to_vec(),
        groups: groups.to_vec(),
    };
    let text =
        serde_json::to_string_pretty(&bundle).map_err(|e| std::io::Error::other(e.to_string()))?;
    fs::write(path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(bundle.connections.len())
}

/// 与 `export_connections` 相同，但用口令 + AES-256-GCM 加密整个配置文件。
pub fn export_connections_encrypted(
    path: &Path,
    connections: &[ConnectionProfile],
    groups: &[Vec<String>],
    passphrase: &str,
) -> std::io::Result<usize> {
    let bundle = ConnectionBundle {
        version: 1,
        connections: connections.to_vec(),
        groups: groups.to_vec(),
    };
    let json =
        serde_json::to_string_pretty(&bundle).map_err(|e| std::io::Error::other(e.to_string()))?;
    let text =
        crate::crypto::encrypt_with_passphrase(&json, passphrase).map_err(std::io::Error::other)?;
    fs::write(path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(bundle.connections.len())
}

/// Reads an exported bundle, transparently decrypting AES-GCM bundles with `passphrase`.
pub fn load_connection_bundle(
    path: &Path,
    passphrase: Option<&str>,
) -> Result<ConnectionBundle, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("无法读取文件: {e}"))?;
    let json = if text.trim().starts_with(crate::crypto::ENCRYPTED_HEADER) {
        let pass = passphrase.ok_or_else(|| crate::i18n::tr("s0099").to_string())?;
        crate::crypto::decrypt_with_passphrase(&text, pass)?
    } else {
        text
    };
    let bundle: ConnectionBundle =
        serde_json::from_str(&json).map_err(|e| format!("不是有效的连接配置文件: {e}"))?;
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
    decrypt_config_passwords(&mut cfg, &mut report);
    (cfg, report)
}

/// 把磁盘上的 `*_enc` 字段解密回运行时密码字段。
fn decrypt_config_passwords(cfg: &mut AppConfig, report: &mut LoadReport) {
    for conn in &mut cfg.connections {
        for (enc, plain, field) in [
            (&conn.password_enc, &mut conn.password, "password"),
            (
                &conn.ssh_password_enc,
                &mut conn.ssh_password,
                "ssh_password",
            ),
        ] {
            if let Some(token) = enc.as_deref().filter(|s| !s.is_empty()) {
                match crate::crypto::decrypt_local(token) {
                    Ok(value) => *plain = value,
                    Err(e) => {
                        report.broken_error =
                            Some(format!("连接「{}」的 {field} 解密失败：{e}", conn.name));
                    }
                }
            }
        }
        conn.password_enc = None;
        conn.ssh_password_enc = None;
    }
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
    let mut disk = cfg.clone();
    if cfg.settings.encrypt_passwords {
        for conn in &mut disk.connections {
            conn.password_enc = if conn.password.is_empty() {
                None
            } else {
                Some(crate::crypto::encrypt_local(&conn.password).map_err(std::io::Error::other)?)
            };
            conn.ssh_password_enc = if conn.ssh_password.is_empty() {
                None
            } else {
                Some(
                    crate::crypto::encrypt_local(&conn.ssh_password)
                        .map_err(std::io::Error::other)?,
                )
            };
            conn.password.clear();
            conn.ssh_password.clear();
        }
    }
    let text =
        serde_json::to_string_pretty(&disk).map_err(|e| std::io::Error::other(e.to_string()))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_are_serialized_as_plain_text() {
        let conn = ConnectionProfile {
            id: "c1".into(),
            password: "p@ssw0rd-中文-!@#$%".into(),
            ssh_password: "ssh-secret".into(),
            ..Default::default()
        };
        let text = serde_json::to_string(&conn).unwrap();
        assert!(
            text.contains("p@ssw0rd-中文-!@#$%"),
            "config must not transform passwords"
        );
        assert!(text.contains("ssh-secret"));
        let back: ConnectionProfile = serde_json::from_str(&text).unwrap();
        assert_eq!(back.password, conn.password);
        assert_eq!(back.ssh_password, conn.ssh_password);
    }

    #[test]
    fn connection_bundle_keeps_plain_password() {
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
        assert_eq!(
            export_connections(&path, &conns, &[vec!["生产".into()]]).unwrap(),
            1
        );
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("秘密-pass"));
        let loaded = load_connection_bundle(&path, None).unwrap();
        assert_eq!(loaded.connections[0].password, "秘密-pass");
        assert_eq!(loaded.groups, vec![vec!["生产".to_string()]]);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn encrypted_connection_bundle_roundtrip() {
        let path = std::env::temp_dir().join(format!(
            "rustdb-wb-enc-{}-{}.json",
            std::process::id(),
            unix_secs()
        ));
        let conns = vec![ConnectionProfile {
            id: "c1".into(),
            name: "加密连接".into(),
            password: "top-secret".into(),
            ..Default::default()
        }];
        assert_eq!(
            export_connections_encrypted(&path, &conns, &[], "pass").unwrap(),
            1
        );
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.starts_with(crate::crypto::ENCRYPTED_HEADER));
        assert!(!raw.contains("top-secret"));
        assert!(load_connection_bundle(&path, None).is_err());
        assert!(load_connection_bundle(&path, Some("wrong")).is_err());
        let loaded = load_connection_bundle(&path, Some("pass")).unwrap();
        assert_eq!(loaded.connections[0].password, "top-secret");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn legacy_query_history_is_read_but_not_saved() {
        let cfg: AppConfig = serde_json::from_str(r#"{"query_history":["select 1"]}"#).unwrap();
        assert_eq!(cfg.query_history, vec!["select 1"]);
        assert!(
            !serde_json::to_string(&cfg)
                .unwrap()
                .contains("query_history")
        );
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
        let cfg: AppConfig = serde_json::from_str(
            r#"{
            "connections": [
                {"id":"a","name":"A","url":"jdbc:x","group":"生产 / 华东 / 核心"},
                {"id":"b","name":"B","url":"jdbc:x","group":["测试","集成","一层","二层"]}
            ],
            "groups": [["生产","华东"]]
        }"#,
        )
        .unwrap();
        assert_eq!(cfg.connections[0].group, vec!["生产", "华东", "核心"]);
        assert_eq!(
            cfg.connections[1].group,
            vec!["测试", "集成", "一层", "二层"]
        );
        assert_eq!(cfg.groups, vec![vec!["生产", "华东"]]);
        assert_eq!(
            join_group_path(&cfg.connections[0].group),
            "生产 / 华东 / 核心"
        );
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
        assert_eq!(
            cfg.settings.driver_bindings["openGauss"],
            vec!["/opt/jdbc/opengauss-jdbc.jar"]
        );
        assert_eq!(cfg.settings.driver_bindings["MySQL 8+"].len(), 2);
        assert_eq!(
            cfg.settings.driver_classes["openGauss"],
            "com.vendor.OpenGaussDriver"
        );
        assert_eq!(cfg.connections[0].db_type, "openGauss");
        let saved = serde_json::to_string(&cfg).unwrap();
        assert!(saved.contains("driver_bindings"));
        assert!(saved.contains("driver_classes"));
        assert!(saved.contains("db_type"));
    }
}
