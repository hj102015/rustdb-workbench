//! 每种数据库类型的彩色徽标图标。
//!
//! 资源在 `resources/db-icons/`，编译时嵌入二进制，首次使用时一次性解码为 CPUI `Bitmap`；
//! 之后各界面共享同一份位图，按 `IconSource::Bitmap` 绘制，与主题强调色无关。

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use cpui::{Bitmap, IconSource};

use crate::config::ConnectionProfile;

/// 与 `ui::connections::PRESETS` 一一对应的图标资源（MySQL 5.x 与 8+ 共用）。
const PRESET_PNGS: [&[u8]; 21] = [
    include_bytes!("../resources/db-icons/mysql.png"),
    include_bytes!("../resources/db-icons/mysql.png"),
    include_bytes!("../resources/db-icons/postgresql.png"),
    include_bytes!("../resources/db-icons/opengauss.png"),
    include_bytes!("../resources/db-icons/gaussdb.png"),
    include_bytes!("../resources/db-icons/oracle.png"),
    include_bytes!("../resources/db-icons/sqlserver.png"),
    include_bytes!("../resources/db-icons/dameng.png"),
    include_bytes!("../resources/db-icons/kingbase.png"),
    include_bytes!("../resources/db-icons/oscar.png"),
    include_bytes!("../resources/db-icons/gbase8s.png"),
    include_bytes!("../resources/db-icons/gbase8a.png"),
    include_bytes!("../resources/db-icons/tidb.png"),
    include_bytes!("../resources/db-icons/doris.png"),
    include_bytes!("../resources/db-icons/mariadb.png"),
    include_bytes!("../resources/db-icons/clickhouse.png"),
    include_bytes!("../resources/db-icons/oceanbase.png"),
    include_bytes!("../resources/db-icons/db2.png"),
    include_bytes!("../resources/db-icons/h2.png"),
    include_bytes!("../resources/db-icons/sqlite.png"),
    include_bytes!("../resources/db-icons/jdbc.png"),
];

static PRESET_BITMAPS: LazyLock<Vec<Bitmap>> = LazyLock::new(|| {
    PRESET_PNGS
        .iter()
        .map(|png| Bitmap::from_png(png).expect("bundled database icon must be a valid PNG"))
        .collect()
});

static GENERIC_BITMAP: LazyLock<Bitmap> = LazyLock::new(|| {
    Bitmap::from_png(include_bytes!("../resources/db-icons/generic.png"))
        .expect("bundled generic database icon must be a valid PNG")
});

/// 预设序号对应的徽标；未知序号回退到通用数据库徽标。
pub fn preset_bitmap(idx: usize) -> &'static Bitmap {
    PRESET_BITMAPS.get(idx).unwrap_or(&GENERIC_BITMAP)
}

/// 通用数据库徽标（未知类型时使用）。
pub fn generic_bitmap() -> &'static Bitmap {
    &GENERIC_BITMAP
}

/// 按数据库类型标签解析徽标；先精确匹配内置预设，再按别名 / 关键字匹配。
pub fn bitmap_for_db_type(db_type: &str) -> Option<&'static Bitmap> {
    let exact = crate::ui::connections::PRESETS
        .iter()
        .position(|(label, _, _)| *label == db_type);
    if let Some(idx) = exact {
        return Some(preset_bitmap(idx));
    }
    let key = db_type.to_ascii_lowercase();
    let idx = match_alias(&key)?;
    Some(preset_bitmap(idx))
}

/// 按连接配置解析徽标：`db_type` → JDBC URL 协议段 → 驱动类名 → 通用徽标。
/// URL 只解析协议段，避免主机名、库名或查询参数误命中厂商关键字。
pub fn bitmap_for_profile(profile: &ConnectionProfile) -> &'static Bitmap {
    bitmap_for_db_type(&profile.db_type)
        .or_else(|| {
            scheme_from_url(&profile.url)
                .and_then(match_scheme)
                .map(preset_bitmap)
        })
        .or_else(|| match_alias(&profile.driver.to_ascii_lowercase()).map(preset_bitmap))
        .unwrap_or(&GENERIC_BITMAP)
}

/// 提取 URL 的协议段：`jdbc:mysql://host/db?app=oscar` → `mysql`，`postgresql://` → `postgresql`。
fn scheme_from_url(url: &str) -> Option<&str> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let is_jdbc = url.to_ascii_lowercase().starts_with("jdbc:");
    let rest = if is_jdbc { &url[5..] } else { url };
    if !is_jdbc && !rest.contains("://") {
        return None;
    }
    let end = rest.find([':', '/', ';', '?']).unwrap_or(rest.len());
    let scheme = rest[..end].trim();
    (!scheme.is_empty() && scheme.len() <= 32).then_some(scheme)
}

fn match_scheme(scheme: &str) -> Option<usize> {
    let key = scheme.to_ascii_lowercase();
    match_alias(&key).or_else(|| (key == "ch").then_some(15))
}

/// 按连接 ID 解析徽标；找不到配置时统一回退到彩色通用徽标。
pub fn bitmap_for_conn_id(id: &str, profiles: &[ConnectionProfile]) -> &'static Bitmap {
    profiles
        .iter()
        .find(|c| c.id == id)
        .map(bitmap_for_profile)
        .unwrap_or(&GENERIC_BITMAP)
}

/// 供 CPUI 控件使用的图标源：有徽标时用彩色位图，否则退回彩色通用徽标。
pub fn icon_for_db_type(db_type: &str) -> IconSource {
    IconSource::Bitmap(
        bitmap_for_db_type(db_type)
            .unwrap_or(&GENERIC_BITMAP)
            .clone(),
    )
}

/// 供 CPUI 控件使用的连接图标源。
pub fn icon_for_profile(profile: &ConnectionProfile) -> IconSource {
    IconSource::Bitmap(bitmap_for_profile(profile).clone())
}

/// 供 CPUI 控件使用的连接图标源；找不到配置时退回彩色通用徽标。
pub fn icon_for_conn_id(id: &str, profiles: &[ConnectionProfile]) -> IconSource {
    IconSource::Bitmap(bitmap_for_conn_id(id, profiles).clone())
}

static COLORED_BADGES: LazyLock<Mutex<HashMap<(usize, String), Bitmap>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 在连接徽标右下角叠加颜色圆点，替代树节点中的 emoji 颜色点。
/// 结果按（底图、颜色）缓存，避免每帧重新合成位图。
pub fn icon_for_profile_colored(profile: &ConnectionProfile) -> IconSource {
    let base = bitmap_for_profile(profile);
    let color = profile.color.trim();
    let Some((r, g, b)) = parse_hex_color(color) else {
        return IconSource::Bitmap(base.clone());
    };
    let key = (base.rgba().as_ptr() as usize, color.to_ascii_lowercase());
    let mut cache = COLORED_BADGES.lock().unwrap_or_else(|e| e.into_inner());
    let bitmap = cache
        .entry(key)
        .or_insert_with(|| compose_color_dot(base, r, g, b))
        .clone();
    IconSource::Bitmap(bitmap)
}

fn parse_hex_color(hex: &str) -> Option<(u8, u8, u8)> {
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some((byte(0)?, byte(2)?, byte(4)?))
}

fn compose_color_dot(base: &Bitmap, r: u8, g: u8, b: u8) -> Bitmap {
    let (w, h) = base.size();
    let mut rgba = base.rgba().to_vec();
    let (cx, cy, radius, border) = (w as f32 - 6.0, h as f32 - 6.0, 4.5, 1.5);
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > radius + border {
                continue;
            }
            let i = ((y * w + x) * 4) as usize;
            let (cr, cg, cb, ca) = if dist <= radius {
                (r, g, b, 255)
            } else {
                (20, 24, 36, 255)
            };
            rgba[i..i + 4].copy_from_slice(&[cr, cg, cb, ca]);
        }
    }
    Bitmap::from_rgba(w, h, rgba).unwrap_or_else(|| base.clone())
}

/// 关键字匹配顺序从更具体的厂商别名到通用协议名；短词要求独立词边界，
/// 避免 `8a` / `8s` / `dm` / `h2` 命中版本号或普通字符片段。
fn match_alias(key: &str) -> Option<usize> {
    if key.is_empty() {
        return None;
    }
    let idx = if key.contains("opengauss") {
        3
    } else if key.contains("gaussdb") {
        4
    } else if key.contains("kingbase") || key.contains("金仓") {
        8
    } else if key.contains("oscar") || key.contains("神通") {
        9
    } else if key.contains("dameng")
        || key.contains("达梦")
        || key.contains("dm.jdbc")
        || key.contains("dm8")
    {
        7
    } else if key.contains("tidb") {
        12
    } else if key.contains("doris") || key.contains("selectdb") {
        13
    } else if key.contains("oceanbase") {
        16
    } else if key.contains("mariadb") {
        14
    } else if key.contains("mysql") {
        0
    } else if key.contains("postgres") || key.contains("pgsql") || key.contains("greenplum") {
        2
    } else if key.contains("oracle") {
        5
    } else if key.contains("sqlserver") || key.contains("sql server") || key.contains("mssql") {
        6
    } else if key.contains("clickhouse") {
        15
    } else if key.contains("db2") {
        17
    } else if key.contains("sqlite") {
        19
    } else if key.contains("gbase") {
        if key.contains("gbasedbt") || key.contains("gbase8s") || has_token(key, "8s") {
            10
        } else {
            11
        }
    } else if has_token(key, "8s") {
        10
    } else if has_token(key, "8a") {
        11
    } else if has_token(key, "dm") {
        7
    } else if has_token(key, "h2") {
        18
    } else if key.contains("jdbc") || key.contains("自定义") {
        20
    } else {
        return None;
    };
    Some(idx)
}

fn has_token(key: &str, token: &str) -> bool {
    let bytes = key.as_bytes();
    let needle = token.as_bytes();
    if needle.is_empty() || bytes.len() < needle.len() {
        return false;
    }
    for start in 0..=bytes.len() - needle.len() {
        if &bytes[start..start + needle.len()] != needle {
            continue;
        }
        let before = start == 0 || !is_word_byte(bytes[start - 1]);
        let after = start + needle.len();
        if before && (after == bytes.len() || !is_word_byte(bytes[after])) {
            return true;
        }
    }
    false
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_presets_have_bitmaps() {
        assert_eq!(PRESET_PNGS.len(), crate::ui::connections::PRESETS.len());
        for (i, bitmap) in PRESET_BITMAPS.iter().enumerate() {
            assert_eq!(bitmap.size(), (32, 32), "preset {i}");
        }
        assert_eq!(GENERIC_BITMAP.size(), (32, 32));
    }

    #[test]
    fn preset_and_alias_lookup() {
        for (i, (label, _, _)) in crate::ui::connections::PRESETS.iter().enumerate() {
            assert_eq!(
                bitmap_for_db_type(label).map(|b| b.size()),
                Some(preset_bitmap(i).size()),
                "{label}"
            );
        }
        assert_eq!(bitmap_for_db_type("MySQL"), Some(preset_bitmap(0)));
        assert_eq!(bitmap_for_db_type("Dameng"), Some(preset_bitmap(7)));
        assert_eq!(bitmap_for_db_type("PostgreSQL 16"), Some(preset_bitmap(2)));
        assert_eq!(bitmap_for_db_type("达梦"), Some(preset_bitmap(7)));
        assert!(bitmap_for_db_type("Some Unknown DB").is_none());
    }

    #[test]
    fn profile_resolves_type_url_scheme_and_driver() {
        let profile = ConnectionProfile {
            db_type: "TiDB".into(),
            driver: "com.mysql.cj.jdbc.Driver".into(),
            url: "jdbc:mysql://localhost:4000/test".into(),
            ..Default::default()
        };
        assert_eq!(bitmap_for_profile(&profile), preset_bitmap(12));

        let profile = ConnectionProfile {
            driver: "org.postgresql.Driver".into(),
            ..Default::default()
        };
        assert_eq!(bitmap_for_profile(&profile), preset_bitmap(2));

        let profile = ConnectionProfile {
            url: "jdbc:oracle:thin:@localhost:1521:orcl".into(),
            ..Default::default()
        };
        assert_eq!(bitmap_for_profile(&profile), preset_bitmap(5));

        // URL 协议段优先于共享驱动，区分 GBase 8s / 8a。
        let profile = ConnectionProfile {
            driver: "com.gbase.jdbc.Driver".into(),
            url: "jdbc:gbasedbt-sqli://localhost:9088/testdb".into(),
            ..Default::default()
        };
        assert_eq!(bitmap_for_profile(&profile), preset_bitmap(10));

        let profile = ConnectionProfile {
            driver: "com.neusoft.solid.driver.Driver".into(),
            url: "jdbc:oscar://localhost:2003/testdb".into(),
            ..Default::default()
        };
        assert_eq!(bitmap_for_profile(&profile), preset_bitmap(9));

        let profile = ConnectionProfile {
            url: "jdbc:ch://localhost:8123/default".into(),
            ..Default::default()
        };
        assert_eq!(bitmap_for_profile(&profile), preset_bitmap(15));

        let profile = ConnectionProfile::default();
        assert_eq!(bitmap_for_profile(&profile), generic_bitmap());
    }

    #[test]
    fn url_params_and_version_suffixes_do_not_hijack_the_icon() {
        // 库名、查询参数中的关键字不得影响 URL 协议推断。
        let profile = ConnectionProfile {
            url: "jdbc:mysql://127.0.0.1:3306/shop?app=oscar&cluster=gaussdb".into(),
            ..Default::default()
        };
        assert_eq!(bitmap_for_profile(&profile), preset_bitmap(0));

        let profile = ConnectionProfile {
            url: "jdbc:postgresql://db.local:5432/orders?application_name=gaussdb_replica".into(),
            ..Default::default()
        };
        assert_eq!(bitmap_for_profile(&profile), preset_bitmap(2));

        // 版本号 / 库名中的短 token 不覆盖明确的产品名。
        assert_eq!(bitmap_for_db_type("PostgreSQL 8a"), Some(preset_bitmap(2)));
        assert_eq!(bitmap_for_db_type("MySQL 8s"), Some(preset_bitmap(0)));
        assert_eq!(bitmap_for_db_type("GBase 8s"), Some(preset_bitmap(10)));
        assert_eq!(bitmap_for_db_type("GBase 8a"), Some(preset_bitmap(11)));

        let profile = ConnectionProfile {
            url: "jdbc:custom://localhost:9999/db8a".into(),
            ..Default::default()
        };
        assert_eq!(bitmap_for_profile(&profile), generic_bitmap());
    }

    #[test]
    fn fallback_and_color_dot_are_consistent() {
        let profiles = vec![ConnectionProfile {
            id: "c1".into(),
            db_type: "PostgreSQL".into(),
            color: "#16a34a".into(),
            ..Default::default()
        }];
        assert_eq!(bitmap_for_conn_id("c1", &profiles), preset_bitmap(2));
        assert_eq!(bitmap_for_conn_id("missing", &profiles), generic_bitmap());
        assert_eq!(
            icon_for_conn_id("missing", &profiles),
            icon_for_db_type("Unknown DB")
        );

        let colored = icon_for_profile_colored(&profiles[0]);
        let IconSource::Bitmap(dotted) = colored.clone() else {
            panic!("expected bitmap icon");
        };
        assert_eq!(dotted.size(), (32, 32));
        assert_ne!(dotted.rgba(), preset_bitmap(2).rgba());
        // 同一颜色复用缓存位图，避免逐帧重新合成。
        assert_eq!(icon_for_profile_colored(&profiles[0]), colored);

        let plain = ConnectionProfile {
            color: "not-a-color".into(),
            ..profiles[0].clone()
        };
        assert_eq!(icon_for_profile_colored(&plain), icon_for_profile(&plain));
    }
}
