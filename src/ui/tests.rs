//! UI 图层的单元测试。

use super::*;
use crate::app::Workbench;
use crate::model::{SqlTab, Tab, TabKind};

#[test]
fn tab_ids_map_back_to_valid_indices_after_close() {
    // Simulate closing tabs and opening new ones so ids are no longer contiguous with indices.
    let tabs = vec![
        Tab::new(0, "SQL 编辑器", TabKind::SqlEditor(SqlTab::default())),
        Tab::new(4, "设置", TabKind::Settings),
        Tab::new(7, "连接管理", TabKind::Connections),
    ];
    assert_eq!(resolve_active_index(&tabs, 0, 7), 2);
    assert_eq!(resolve_active_index(&tabs, 2, 4), 1);
    // A stale/unknown selected id falls back to the nearest valid index.
    assert_eq!(resolve_active_index(&tabs, 2, 99), 2);
    assert_eq!(resolve_active_index(&[], 0, 0), 0);
}

#[test]
fn renders_settings_and_connections_after_tab_id_gaps() {
    use cpui::{Context, Offscreen, Theme};

    use crate::app::tests::IsolatedConfig;

    let _isolated = IsolatedConfig::new();
    let mut wb = Workbench::new();
    wb.tabs = vec![
        Tab::new(0, "SQL 编辑器", TabKind::SqlEditor(SqlTab::default())),
        Tab::new(5, "设置", TabKind::Settings),
        Tab::new(9, "连接管理", TabKind::Connections),
    ];
    wb.active_tab = 2;
    wb.next_tab_id = 10;

    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    for expected in ["连接管理", "设置"] {
        ctx.frame(&mut target, &mut wb);
        ctx.frame(&mut target, &mut wb);
        assert_eq!(wb.tabs[wb.active_tab].title, expected);
        let snap = target.snapshot();
        // Sample the main content area; a blank page would be a single flat color.
        let mut colors = std::collections::HashSet::new();
        let width = snap.width as usize;
        for y in (140..700).step_by(12) {
            for x in (340..1240).step_by(12) {
                let off = y * width + x;
                if let Some(&pixel) = snap.pixels.get(off) {
                    colors.insert(pixel);
                }
            }
        }
        assert!(colors.len() > 4, "{} tab rendered blank", expected);
        if expected == "连接管理" {
            wb.active_tab = 1;
        }
    }
}
