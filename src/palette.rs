//! UI 主题色板：浅色 / 深色各一套强调色，支持运行时即时切换。

use cpui::{Appearance, Color, Options, Theme, Ui};

use crate::config::Settings;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub id: &'static str,
    pub name: &'static str,
    pub light_accent: u32,
    pub dark_accent: u32,
}

/// 8 套色板，覆盖常见冷/暖/中性偏好；`default` 保持 CPUI 原生强调色。
pub const PALETTES: [Palette; 8] = [
    Palette {
        id: "default",
        name: "默认蓝",
        light_accent: 0x2563eb,
        dark_accent: 0x60a5fa,
    },
    Palette {
        id: "ocean",
        name: "海洋青",
        light_accent: 0x0891b2,
        dark_accent: 0x22d3ee,
    },
    Palette {
        id: "forest",
        name: "森林绿",
        light_accent: 0x16a34a,
        dark_accent: 0x4ade80,
    },
    Palette {
        id: "amber",
        name: "琥珀橙",
        light_accent: 0xd97706,
        dark_accent: 0xfbbf24,
    },
    Palette {
        id: "rose",
        name: "玫瑰红",
        light_accent: 0xe11d48,
        dark_accent: 0xfb7185,
    },
    Palette {
        id: "violet",
        name: "紫罗兰",
        light_accent: 0x7c3aed,
        dark_accent: 0xa78bfa,
    },
    Palette {
        id: "slate",
        name: "石墨灰",
        light_accent: 0x475569,
        dark_accent: 0x94a3b8,
    },
    Palette {
        id: "teal",
        name: "松石绿",
        light_accent: 0x0d9488,
        dark_accent: 0x2dd4bf,
    },
];

/// Localized palette name for display; `id` remains the stable persisted key.
pub fn display_name(id: &str) -> String {
    let keys = [
        "s0163", "s0164", "s0165", "s0166", "s0167", "s0168", "s0169", "s0170",
    ];
    let idx = PALETTES.iter().position(|p| p.id == id).unwrap_or(0);
    crate::i18n::tr(keys[idx])
}

pub fn palette_by_id(id: &str) -> Palette {
    PALETTES
        .iter()
        .find(|p| p.id == id)
        .copied()
        .unwrap_or(PALETTES[0])
}

pub fn themes_for(palette: Palette) -> (Theme, Theme) {
    let light = Theme::light().with_accent(Color::hex(palette.light_accent));
    let dark = Theme::dark().with_accent(Color::hex(palette.dark_accent));
    (light, dark)
}

pub fn apply_to_ui(settings: &Settings, ui: &mut Ui<'_>) {
    let (light, dark) = themes_for(palette_by_id(&settings.theme_palette));
    ui.set_themes(light, dark);
    let appearance = match settings.appearance.as_str() {
        "light" => Appearance::Light,
        "dark" => Appearance::Dark,
        _ => Appearance::System,
    };
    ui.set_appearance(appearance);
}

pub fn options_with_palette(title: &str, settings: &Settings) -> Options {
    let (light, dark) = themes_for(palette_by_id(&settings.theme_palette));
    let appearance = match settings.appearance.as_str() {
        "light" => Appearance::Light,
        "dark" => Appearance::Dark,
        _ => Appearance::System,
    };
    Options::new(title)
        .size(1280, 800)
        .min_size(860, 540)
        .decorations(false)
        .themes(light, dark)
        .appearance(appearance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_have_unique_ids() {
        let mut ids = std::collections::BTreeSet::new();
        for p in PALETTES {
            assert!(ids.insert(p.id));
            let (light, dark) = themes_for(p);
            assert_ne!(light.accent, dark.accent);
        }
        assert_eq!(palette_by_id("unknown").id, "default");
    }
}
