//! 从第三方工具的配置导入连接：DBeaver、Navicat XML、`.env` 与 docker-compose.yml。
//!
//! 解析结果统一转换成 `ConnectionBundle`，交给现有的「导入配置」确认对话框审阅后再合并，
//! 因此外部文件不会被直接信任或立刻写入用户配置。密码字段无法解密时留空，由用户补全。

use std::collections::BTreeMap;
use std::path::Path;

use crate::config::{ConnectionBundle, ConnectionProfile};
use crate::ui::connections::PRESETS;

/// 根据文件扩展名与内容自动识别格式并解析为连接清单。
pub fn parse_external(path: &Path) -> Result<ConnectionBundle, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("无法读取 {}: {e}", path.display()))?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bundle = if name.ends_with(".json") || text.trim_start().starts_with('{') {
        parse_dbeaver_json(&text)?
    } else if name.ends_with(".xml") || name.ends_with(".ncx") || text.trim_start().starts_with('<')
    {
        parse_navicat_xml(&text)?
    } else if name.ends_with(".yml") || name.ends_with(".yaml") || name == "docker-compose" {
        parse_compose_yaml(&text)?
    } else {
        parse_dotenv(&text).unwrap_or_else(|| parse_compose_yaml(&text).unwrap_or_default())
    };
    if bundle.connections.is_empty() {
        return Err(crate::i18n::tr("s0819"));
    }
    Ok(bundle)
}

/// 把常见数据库别名映射到本项目的预设标签与默认端口；无法识别时返回 `None`。
fn db_hint_to_preset_opt(hint: &str) -> Option<(&'static str, u16)> {
    let h = hint.to_ascii_lowercase();
    if h.contains("mysql8") || h.contains("mysql_8") {
        Some(("MySQL 8+", 3306))
    } else if h.contains("mysql5") || h.contains("mysql_5") {
        Some(("MySQL 5.x", 3306))
    } else if h.contains("mysql") || h.contains("tidb") || h.contains("doris") {
        Some(("MySQL 8+", 3306))
    } else if h.contains("mariadb") {
        Some(("MariaDB", 3306))
    } else if h.contains("postgres") || h.contains("pg") || h.contains("postgresql") {
        Some(("PostgreSQL", 5432))
    } else if h.contains("opengauss") {
        Some(("openGauss", 26000))
    } else if h.contains("gaussdb") {
        Some(("GaussDB", 8000))
    } else if h.contains("oracle") {
        Some(("Oracle", 1521))
    } else if h.contains("sqlserver") || h.contains("mssql") || h.contains("sql_server") {
        Some(("SQL Server", 1433))
    } else if h.contains("dameng") || h.contains("dm8") || h.contains("达梦") {
        Some(("达梦 Dameng", 5236))
    } else if h.contains("kingbase") || h.contains("金仓") {
        Some(("人大金仓 KingbaseES", 54321))
    } else if h.contains("oscar") || h.contains("神通") {
        Some(("神通 Oscar", 2003))
    } else if h.contains("gbase8s") || h.contains("gbasedbt") {
        Some(("南大通用 GBase 8s", 9088))
    } else if h.contains("gbase") {
        Some(("南大通用 GBase 8a", 5050))
    } else if h.contains("clickhouse") {
        Some(("ClickHouse", 8123))
    } else if h.contains("oceanbase") {
        Some(("OceanBase", 2881))
    } else if h.contains("db2") {
        Some(("DB2", 50000))
    } else if h.contains("h2") {
        Some(("H2", 9092))
    } else if h.contains("sqlite") {
        Some(("SQLite", 0))
    } else {
        None
    }
}

fn db_hint_to_preset(hint: &str) -> (&'static str, u16) {
    db_hint_to_preset_opt(hint).unwrap_or(("MySQL 8+", 3306))
}

fn preset_for_label(label: &str) -> Option<(usize, &'static str, &'static str)> {
    PRESETS
        .iter()
        .enumerate()
        .find(|(_, (name, _, _))| *name == label)
        .map(|(i, (_, driver, tpl))| (i, *driver, *tpl))
}

fn build_jdbc_url(db_type: &str, host: &str, port: u16, database: &str) -> String {
    let host = if host.trim().is_empty() {
        "127.0.0.1"
    } else {
        host.trim()
    };
    let port = if port == 0 {
        db_hint_to_preset(db_type).1
    } else {
        port
    };
    let database = database.trim();
    match preset_for_label(db_type) {
        Some((_, _, template)) if template.contains('{') => template
            .replace("{host}", host)
            .replace("{port}", &port.to_string())
            .replace("{database}", database),
        _ => format!("jdbc:{db_type}://{host}:{port}/{database}"),
    }
}

fn make_profile(
    id: String,
    name: String,
    db_type: &str,
    url: String,
    user: String,
    password: String,
    group: Vec<String>,
) -> ConnectionProfile {
    let driver = preset_for_label(db_type)
        .map(|(_, d, _)| d.to_string())
        .unwrap_or_default();
    ConnectionProfile {
        id,
        name,
        group,
        db_type: db_type.to_string(),
        driver,
        url,
        user,
        password,
        ..Default::default()
    }
}

/// 从 DBeaver `data-sources.json` 读取连接（文件夹映射为分组，密码不可解密时留空）。
pub fn parse_dbeaver_json(text: &str) -> Result<ConnectionBundle, String> {
    let root: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("不是有效的 DBeaver JSON: {e}"))?;
    let mut folders = BTreeMap::new();
    if let Some(arr) = root.get("folders").and_then(|v| v.as_array()) {
        for f in arr {
            if let (Some(name), Some(path)) = (
                f.get("name").and_then(|v| v.as_str()),
                f.get("parentPath").and_then(|v| v.as_str()),
            ) {
                let mut parts = crate::config::split_group_path(path);
                if !name.is_empty() {
                    parts.push(name.to_string());
                }
                folders.insert(
                    f.get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    parts,
                );
            }
        }
    }
    let sources = root
        .get("data-sources")
        .or_else(|| root.get("dataSources"))
        .and_then(|v| v.as_array())
        .ok_or_else(|| crate::i18n::tr("s0820").to_string())?;
    let mut out = ConnectionBundle::default();
    for (i, ds) in sources.iter().enumerate() {
        let name = ds.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        let url = ds.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
        if name.is_empty() && url.is_empty() {
            continue;
        }
        let hint = ds.get("driver").and_then(|v| v.as_str()).unwrap_or("");
        let (db_type, _) = db_hint_to_preset(hint);
        let user = ds
            .get("user")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        // DBeaver 通常会加密或打码导出密码；只接收常见占位符以外的明文。
        let password = ds
            .get("password")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty() && !s.chars().all(|c| c == '*'))
            .unwrap_or("")
            .to_string();
        let group = ds
            .get("folder")
            .and_then(|v| v.as_str())
            .and_then(|f| folders.get(f).cloned())
            .unwrap_or_default();
        let id = format!("ext-dbeaver-{i}-{}", hex_of(name));
        out.connections.push(make_profile(
            id,
            if name.is_empty() {
                crate::i18n::tr_args("s0937", &[("arg0", &(i + 1))])
            } else {
                name.to_string()
            },
            db_type,
            if url.is_empty() {
                build_jdbc_url(db_type, "127.0.0.1", 0, "")
            } else {
                url.to_string()
            },
            user,
            password,
            group,
        ));
    }
    Ok(out)
}

fn hex_of(s: &str) -> String {
    s.bytes().take(8).map(|b| format!("{b:02x}")).collect()
}

/// 最小化的 XML 标签提取（不依赖额外 crate，足以读取 Navicat 导出的 `*.ncx`）。
fn xml_tag(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = block.find(&open)?;
    let rest = &block[start + open.len()..];
    let gt = rest.find('>')?;
    let body = &rest[gt + 1..];
    let end = body.find(&close)?;
    let raw = body[..end].trim();
    let value = raw
        .strip_prefix("<![CDATA[")
        .and_then(|s| s.strip_suffix("]]>"))
        .unwrap_or(raw);
    Some(decode_xml_entities(value.trim()))
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Navicat 部分版本会用十六进制存储密码；仅在可打印 UTF-8 时解码。
fn maybe_hex_decode(s: &str) -> String {
    let s = s.trim();
    if s.len() < 4 || !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return s.to_string();
    }
    let bytes: Option<Vec<u8>> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect();
    if let Some(bytes) = bytes {
        if let Ok(text) = String::from_utf8(bytes.clone())
            && !text.chars().any(|c| c.is_control())
        {
            return text;
        }
        if bytes
            .iter()
            .all(|b| *b == 0 || (0x20..0x7f).contains(b) || *b >= 0x80)
        {
            return String::from_utf8_lossy(&bytes).into_owned();
        }
    }
    s.to_string()
}

pub fn parse_navicat_xml(text: &str) -> Result<ConnectionBundle, String> {
    let mut out = ConnectionBundle::default();
    let mut idx = 0;
    let mut search = 0;
    while let Some(rel) = text[search..].find("<Connection") {
        let start = search + rel;
        let Some(end_rel) = text[start..].find("</Connection>") else {
            break;
        };
        let block = &text[start..start + end_rel];
        search = start + end_rel + "</Connection>".len();
        let name = xml_tag(block, "ConnectionName")
            .or_else(|| xml_tag(block, "Name"))
            .unwrap_or_default();
        let host = xml_tag(block, "Host")
            .or_else(|| xml_tag(block, "HostName"))
            .unwrap_or_default();
        let url = xml_tag(block, "URL").unwrap_or_default();
        if name.is_empty() && host.is_empty() && url.is_empty() {
            continue;
        }
        let hint = xml_tag(block, "Driver")
            .or_else(|| xml_tag(block, "ServerType"))
            .or_else(|| xml_tag(block, "Provider"))
            .unwrap_or_default();
        let (db_type, default_port) =
            db_hint_to_preset(if hint.is_empty() { &name } else { &hint });
        let port = xml_tag(block, "Port")
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(default_port);
        let database = xml_tag(block, "Database")
            .or_else(|| xml_tag(block, "DefaultDatabase"))
            .unwrap_or_default();
        let user = xml_tag(block, "UserName")
            .or_else(|| xml_tag(block, "User"))
            .unwrap_or_default();
        let password = xml_tag(block, "Password")
            .map(|p| maybe_hex_decode(&p))
            .unwrap_or_default();
        let group = xml_tag(block, "Group")
            .map(|g| crate::config::split_group_path(&g))
            .unwrap_or_default();
        let final_url = if url.starts_with("jdbc:") {
            url
        } else if !host.is_empty() {
            build_jdbc_url(db_type, &host, port, &database)
        } else {
            continue;
        };
        idx += 1;
        out.connections.push(make_profile(
            format!("ext-navicat-{idx}-{}", hex_of(&name)),
            if name.is_empty() {
                crate::i18n::tr_args("s1001", &[("idx", &(idx))])
            } else {
                name
            },
            db_type,
            final_url,
            user,
            password,
            group,
        ));
    }
    Ok(out)
}

fn environ_kv(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    let line = line.strip_prefix("export ").unwrap_or(line);
    let (key, val) = line.split_once('=')?;
    let key = key.trim().to_string();
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let mut val = val.trim().to_string();
    // Strip inline comment only when unquoted.
    if !val.starts_with('"')
        && !val.starts_with('\'')
        && let Some(pos) = val.find(" #")
    {
        val = val[..pos].trim().to_string();
    }
    if val.len() >= 2
        && ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
    {
        val = val[1..val.len() - 1].to_string();
    }
    Some((key, val))
}

/// Parse a `postgres://user:pass@host:port/db` style URL into its parts.
fn parse_uri_url(url: &str) -> Option<(String /*db_type*/, String, u16, String, String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let (db_type, default_port) = db_hint_to_preset(scheme);
    let (auth, hostdb) = match rest.rsplit_once('@') {
        Some((a, b)) => (Some(a), b),
        None => (None, rest),
    };
    let (user, password) = match auth {
        Some(a) => {
            let mut it = a.splitn(2, ':');
            (
                it.next().unwrap_or("").to_string(),
                it.next().unwrap_or("").to_string(),
            )
        }
        None => (String::new(), String::new()),
    };
    let (hostport, database) = match hostdb.split_once('/') {
        Some((h, d)) => (h, d.split('?').next().unwrap_or("").to_string()),
        None => (hostdb.split('?').next().unwrap_or(""), String::new()),
    };
    let (host, port) = if let Some((h, p)) = hostport.rsplit_once(':') {
        (h.to_string(), p.parse::<u16>().unwrap_or(default_port))
    } else {
        (hostport.to_string(), default_port)
    };
    Some((db_type.to_string(), host, port, database, user, password))
}

/// 解析 `.env` / Spring 环境变量：识别 `*_HOST`、`*_PORT`、`*_USER`、`*_PASSWORD` 或 `DATABASE_URL`。
pub fn parse_dotenv(text: &str) -> Option<ConnectionBundle> {
    let mut envs: BTreeMap<String, String> = BTreeMap::new();
    for line in text.lines() {
        if let Some((k, v)) = environ_kv(line) {
            envs.insert(k, v);
        }
    }
    let mut out = ConnectionBundle::default();
    let mut seen_prefixes = std::collections::BTreeSet::new();

    // 1) 直接的 JDBC / URI 连接串
    for (key, val) in &envs {
        let is_url = key.contains("DATABASE_URL")
            || key.contains("DB_URL")
            || key.contains("JDBC_URL")
            || key.starts_with("SPRING_DATASOURCE_URL");
        if !is_url || val.is_empty() {
            continue;
        }
        let (db_type, host, port, database, user, password) = if val.starts_with("jdbc:") {
            let hint = val.strip_prefix("jdbc:").unwrap_or("");
            let (t, p) = db_hint_to_preset(hint);
            let u = envs
                .get(&key.replace("URL", "USERNAME"))
                .or_else(|| envs.get(&key.replace("URL", "USER")))
                .cloned()
                .unwrap_or_default();
            let pw = envs
                .get(&key.replace("URL", "PASSWORD"))
                .cloned()
                .unwrap_or_default();
            (t.to_string(), String::new(), p, String::new(), u, pw)
        } else if let Some(parts) = parse_uri_url(val) {
            parts
        } else {
            continue;
        };
        let prefix = key.split('_').next().unwrap_or("ENV").to_string();
        seen_prefixes.insert(prefix.clone());
        let final_user = if user.is_empty() {
            envs.get(&format!("{prefix}_USER"))
                .or_else(|| envs.get("DB_USER"))
                .cloned()
                .unwrap_or_default()
        } else {
            user
        };
        let final_pass = if password.is_empty() {
            envs.get(&format!("{prefix}_PASSWORD"))
                .or_else(|| envs.get("DB_PASSWORD"))
                .cloned()
                .unwrap_or_default()
        } else {
            password
        };
        out.connections.push(make_profile(
            format!("ext-env-url-{}-{}", seen_prefixes.len(), hex_of(key)),
            prefix.clone(),
            &db_type,
            if val.starts_with("jdbc:") {
                if host.is_empty() {
                    val.clone()
                } else {
                    build_jdbc_url(&db_type, &host, port, &database)
                }
            } else {
                build_jdbc_url(&db_type, &host, port, &database)
            },
            final_user,
            final_pass,
            Vec::new(),
        ));
    }

    // 2) 按 HOST 变量分组
    let mut groups: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (key, val) in &envs {
        let upper = key.to_ascii_uppercase();
        let suffix = [
            "HOST", "PORT", "DATABASE", "DB", "NAME", "USER", "USERNAME", "PASSWORD", "PASS",
            "TYPE", "ENGINE", "DRIVER",
        ]
        .iter()
        .find(|s| upper.ends_with(*s) || upper.ends_with(&format!("_{s}")));
        let Some(suffix) = suffix else { continue };
        let prefix = upper[..upper.len() - suffix.len()]
            .trim_end_matches('_')
            .to_string();
        let prefix = prefix.strip_suffix("_DB").unwrap_or(&prefix).to_string();
        if prefix.is_empty() || seen_prefixes.contains(&prefix) {
            continue;
        }
        groups
            .entry(prefix)
            .or_default()
            .insert(suffix.to_string(), val.clone());
    }
    for (prefix, fields) in groups {
        let Some(host) = fields.get("HOST") else {
            continue;
        };
        if host.is_empty() {
            continue;
        }
        let hint = fields
            .get("TYPE")
            .or_else(|| fields.get("ENGINE"))
            .or_else(|| fields.get("DRIVER"))
            .map(String::as_str)
            .unwrap_or(&prefix);
        let (db_type, default_port) = db_hint_to_preset(hint);
        let port = fields
            .get("PORT")
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(default_port);
        let database = fields
            .get("DATABASE")
            .or_else(|| fields.get("DB"))
            .or_else(|| fields.get("NAME"))
            .cloned()
            .unwrap_or_default();
        let user = fields
            .get("USER")
            .or_else(|| fields.get("USERNAME"))
            .cloned()
            .unwrap_or_default();
        let password = fields
            .get("PASSWORD")
            .or_else(|| fields.get("PASS"))
            .cloned()
            .unwrap_or_default();
        out.connections.push(make_profile(
            format!("ext-env-{}-{}", hex_of(&prefix), hex_of(host)),
            prefix,
            db_type,
            build_jdbc_url(db_type, host, port, &database),
            user,
            password,
            Vec::new(),
        ));
    }
    if out.connections.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// 解析 docker-compose.yml 中的数据库服务（支持 environment 列表/映射与 ports 映射）。
pub fn parse_compose_yaml(text: &str) -> Result<ConnectionBundle, String> {
    let lines: Vec<(usize, &str)> = text
        .lines()
        .map(|l| {
            let indent = l.chars().take_while(|c| *c == ' ').count();
            (indent, l.trim())
        })
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let mut out = ConnectionBundle::default();
    let mut i = 0;
    while i < lines.len() {
        let (indent, line) = lines[i];
        if indent == 0 && (line == "services:" || line.starts_with("services:")) {
            i += 1;
            continue;
        }
        let Some(name) = line.strip_suffix(':') else {
            i += 1;
            continue;
        };
        if indent != 2
            || name.is_empty()
            || name == "services"
            || name == "volumes"
            || name == "networks"
        {
            i += 1;
            continue;
        }
        // We are at a service block (2-space indent); gather its properties at deeper indent.
        let mut env: BTreeMap<String, String> = BTreeMap::new();
        let mut image = String::new();
        let mut host_port = 0u16;
        let start = i + 1;
        let mut j = start;
        while j < lines.len() && lines[j].0 > indent {
            let (ind, l) = lines[j];
            if let Some(img) = l.strip_prefix("image:") {
                image = img.trim().trim_matches('"').trim_matches('\'').to_string();
            } else if l == "environment:" {
                let mut k = j + 1;
                while k < lines.len() && lines[k].0 > ind {
                    let line = lines[k].1;
                    if let Some(item) = line.strip_prefix("- ") {
                        if let Some((ek, ev)) = environ_kv(item) {
                            env.insert(ek, ev);
                        }
                    } else if let Some((ek, ev)) = line.split_once(':') {
                        env.insert(
                            ek.trim().to_string(),
                            ev.trim().trim_matches('"').trim_matches('\'').to_string(),
                        );
                    }
                    k += 1;
                }
                j = k;
                continue;
            } else if l == "ports:" {
                let mut k = j + 1;
                while k < lines.len() && lines[k].0 > ind {
                    let item = lines[k].1.trim_start_matches("- ").trim().trim_matches('"');
                    let first = item.split(':').next().unwrap_or("");
                    let port_str = first.rsplit_once(':').map(|(_, p)| p).unwrap_or(first);
                    if let Ok(p) = port_str.parse::<u16>() {
                        host_port = p;
                    }
                    k += 1;
                }
                j = k;
                continue;
            }
            j += 1;
        }
        i = j;
        let hint = if image.is_empty() { name } else { &image };
        let Some((db_type, default_port)) = db_hint_to_preset_opt(hint) else {
            continue;
        };
        let (user, password, database) =
            if db_type == "PostgreSQL" || db_type == "openGauss" || db_type == "GaussDB" {
                (
                    env.get("POSTGRES_USER")
                        .cloned()
                        .unwrap_or_else(|| "postgres".into()),
                    env.get("POSTGRES_PASSWORD").cloned().unwrap_or_default(),
                    env.get("POSTGRES_DB")
                        .cloned()
                        .unwrap_or_else(|| "postgres".into()),
                )
            } else if db_type == "SQL Server" {
                (
                    "sa".into(),
                    env.get("MSSQL_SA_PASSWORD")
                        .or_else(|| env.get("SA_PASSWORD"))
                        .cloned()
                        .unwrap_or_default(),
                    env.get("MSSQL_DATABASE")
                        .cloned()
                        .unwrap_or_else(|| "master".into()),
                )
            } else if db_type == "ClickHouse" {
                (
                    env.get("CLICKHOUSE_USER")
                        .cloned()
                        .unwrap_or_else(|| "default".into()),
                    env.get("CLICKHOUSE_PASSWORD").cloned().unwrap_or_default(),
                    env.get("CLICKHOUSE_DB")
                        .cloned()
                        .unwrap_or_else(|| "default".into()),
                )
            } else {
                (
                    env.get("MYSQL_ROOT_USER")
                        .or_else(|| env.get("MYSQL_USER"))
                        .cloned()
                        .unwrap_or_else(|| "root".into()),
                    env.get("MYSQL_ROOT_PASSWORD")
                        .or_else(|| env.get("MYSQL_PASSWORD"))
                        .cloned()
                        .unwrap_or_default(),
                    env.get("MYSQL_DATABASE").cloned().unwrap_or_default(),
                )
            };
        out.connections.push(make_profile(
            format!("ext-compose-{}-{}", hex_of(name), hex_of(&image)),
            format!("Compose · {name}"),
            db_type,
            build_jdbc_url(
                db_type,
                "127.0.0.1",
                if host_port == 0 {
                    default_port
                } else {
                    host_port
                },
                &database,
            ),
            user,
            password,
            vec!["Docker Compose".into()],
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dbeaver_json_import() {
        let json = r#"{
          "folders": [{"name": "核心", "parentPath": "生产"}],
          "data-sources": [
            {"name": "prod-mysql", "driver": "mysql", "url": "jdbc:mysql://10.0.0.1:3306/app", "user": "app", "password": "********", "folder": "核心"},
            {"name": "dev-pg", "driver": "postgresql", "url": "jdbc:postgresql://127.0.0.1:5432/dev", "user": "dev"}
          ]
        }"#;
        let bundle = parse_dbeaver_json(json).unwrap();
        assert_eq!(bundle.connections.len(), 2);
        assert_eq!(bundle.connections[0].db_type, "MySQL 8+");
        assert_eq!(bundle.connections[0].group, vec!["生产", "核心"]);
        assert_eq!(bundle.connections[0].password, "");
        assert_eq!(bundle.connections[1].db_type, "PostgreSQL");
    }

    #[test]
    fn navicat_xml_import() {
        let xml = r#"<Connections>
          <Connection>
            <ConnectionName>本地库</ConnectionName><Host>127.0.0.1</Host>
            <Port>3306</Port><UserName>root</UserName><Password>31323334</Password>
            <Database>demo</Database><Driver>MySQL</Driver>
          </Connection>
        </Connections>"#;
        let bundle = parse_navicat_xml(xml).unwrap();
        assert_eq!(bundle.connections.len(), 1);
        let c = &bundle.connections[0];
        assert_eq!(c.name, "本地库");
        assert_eq!(c.password, "1234");
        assert!(c.url.contains("127.0.0.1:3306/demo"));
    }

    #[test]
    fn dotenv_import() {
        let env = "APP_DB_HOST=db.internal\nAPP_DB_PORT=5432\nAPP_DB_NAME=orders\nAPP_DB_USER=readonly\nAPP_DB_PASSWORD=s3cret\nAPP_DB_TYPE=postgresql\n";
        let bundle = parse_dotenv(env).unwrap();
        assert_eq!(bundle.connections.len(), 1);
        let c = &bundle.connections[0];
        assert_eq!(c.name, "APP");
        assert_eq!(c.db_type, "PostgreSQL");
        assert_eq!(c.user, "readonly");
        assert_eq!(c.password, "s3cret");
        assert!(c.url.contains("db.internal:5432/orders"));
    }

    #[test]
    fn dotenv_url_import() {
        let env = "DATABASE_URL=mysql://u:p@db:3306/shop\n";
        let bundle = parse_dotenv(env).unwrap();
        assert_eq!(bundle.connections.len(), 1);
        assert_eq!(bundle.connections[0].user, "u");
        assert_eq!(bundle.connections[0].password, "p");
        assert!(bundle.connections[0].url.contains("db:3306/shop"));
    }

    #[test]
    fn docker_compose_import() {
        let yaml = r#"
services:
  db:
    image: postgres:16
    environment:
      POSTGRES_USER: admin
      POSTGRES_PASSWORD: secret
      POSTGRES_DB: main
    ports:
      - "5439:5432"
  cache:
    image: redis:7
"#;
        let bundle = parse_compose_yaml(yaml).unwrap();
        assert_eq!(bundle.connections.len(), 1);
        let c = &bundle.connections[0];
        assert_eq!(c.db_type, "PostgreSQL");
        assert_eq!(c.user, "admin");
        assert_eq!(c.password, "secret");
        assert!(c.url.contains("127.0.0.1:5439/main"));
    }
}
