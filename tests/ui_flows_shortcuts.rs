//! 常用功能快捷键与「设置」页自定义快捷键的界面流程测试。

mod common;

use common::*;

use cpui::Shortcut;
use rustdb_workbench::shortcuts::{self, Action};

fn press(ctx: &mut Context, target: &mut Offscreen, wb: &mut Workbench, combo: &str) {
    ctx.input.shortcuts.push(Shortcut::parse(combo).unwrap());
    ctx.frame(target, wb);
    ctx.frame(target, wb);
}

#[test]
fn default_shortcuts_trigger_common_actions() {
    let _iso = Isolated::new("shortcuts-default");
    let mut wb = Workbench::new();
    wb.bridge = None;
    wb.tabs = vec![Tab::new(
        0,
        "SQL",
        TabKind::SqlEditor(SqlTab {
            sql: "select * from users".into(),
            ..Default::default()
        }),
    )];
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    // Ctrl+N / Cmd+N opens a new SQL tab.
    press(&mut ctx, &mut target, &mut wb, "mod-n");
    assert_eq!(wb.tabs.len(), 2);
    assert!(matches!(wb.tabs[1].kind, TabKind::SqlEditor(_)));
    if let TabKind::SqlEditor(e) = &mut wb.tabs[1].kind {
        e.sql = "select * from users".into();
    }

    // Ctrl+Shift+F formats the active SQL editor.
    press(&mut ctx, &mut target, &mut wb, "mod-shift-f");
    match &wb.tabs[1].kind {
        TabKind::SqlEditor(e) => assert_eq!(e.sql, "SELECT * FROM users"),
        _ => panic!("not sql tab"),
    }

    // Ctrl+Shift+L opens the static lint panel.
    press(&mut ctx, &mut target, &mut wb, "mod-shift-l");
    match &wb.tabs[1].kind {
        TabKind::SqlEditor(e) => assert!(e.lint_open),
        _ => panic!("not sql tab"),
    }

    // Ctrl+H opens query history, Ctrl+Shift+, opens settings.
    press(&mut ctx, &mut target, &mut wb, "mod-h");
    assert!(wb.tabs.iter().any(|t| matches!(t.kind, TabKind::History)));
    press(&mut ctx, &mut target, &mut wb, "mod-shift-,");
    assert!(wb.tabs.iter().any(|t| matches!(t.kind, TabKind::Settings)));
}

#[test]
fn run_sql_shortcut_targets_the_active_tab_when_ids_differ_from_positions() {
    let _iso = Isolated::new("shortcuts-run-sql");
    let mut wb = Workbench::new();
    wb.bridge = None;
    // Real sessions create tabs from `next_tab_id` (starting at 1) and close them, so a tab's
    // id rarely matches its position: here the only tab has id 7 at position 0.
    wb.tabs = vec![Tab::new(
        7,
        "SQL",
        TabKind::SqlEditor(SqlTab {
            conn_id: Some("c".into()),
            sql: "DELETE FROM t".into(),
            ..Default::default()
        }),
    )];
    wb.active_tab = 0;
    wb.connected.insert("c".into());
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    // A write statement stops at the confirmation dialog, which records the tab it came from.
    press(&mut ctx, &mut target, &mut wb, "mod-enter");
    let pending = wb
        .confirm_sql
        .expect("the run shortcut must reach send_sql");
    assert_eq!(pending.tab_id, 7);
    assert_eq!(pending.sql, "DELETE FROM t");
}

#[test]
fn settings_can_record_apply_and_persist_custom_shortcut() {
    let _iso = Isolated::new("shortcuts-custom");
    let mut wb = Workbench::new();
    wb.bridge = None;
    wb.open_settings_tab();
    wb.active_tab = wb.tabs.len() - 1;
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    let modify: Vec<NodeId> = node_ids(&ctx, "修改…", Some(Role::Button));
    assert_eq!(modify.len(), Action::ALL.len());
    // Action::ALL[1] is NewQuery.
    assert_eq!(Action::ALL[1], Action::NewQuery);
    assert!(click(&mut ctx, &mut target, &mut wb, modify[1]));
    assert_eq!(wb.shortcut_capture, Some(Action::NewQuery));
    // The captured row swaps "修改…" for "取消".
    assert_eq!(
        node_ids(&ctx, "修改…", Some(Role::Button)).len(),
        Action::ALL.len() - 1
    );
    assert_eq!(node_ids(&ctx, "取消", Some(Role::Button)).len(), 1);

    // Record Ctrl+Shift+Q.
    ctx.input
        .shortcuts
        .push(Shortcut::parse("mod-shift-q").unwrap());
    ctx.frame(&mut target, &mut wb);
    assert_eq!(wb.shortcut_capture, None);
    assert_eq!(
        shortcuts::shortcut(&wb.config.settings, Action::NewQuery),
        Shortcut::parse("mod-shift-q")
    );
    assert_eq!(
        shortcuts::shortcut(&wb.config.settings, Action::RunSql),
        Shortcut::parse("mod-enter")
    );
    // Back to the SQL tab: the new binding works and the old default no longer does.
    wb.active_tab = 0;
    let before = wb.tabs.len();
    press(&mut ctx, &mut target, &mut wb, "mod-shift-q");
    assert_eq!(wb.tabs.len(), before + 1);
    press(&mut ctx, &mut target, &mut wb, "mod-n");
    assert_eq!(wb.tabs.len(), before + 1);

    // Custom binding survives a config reload.
    let saved: rustdb_workbench::config::AppConfig = serde_json::from_str(
        &std::fs::read_to_string(rustdb_workbench::config::config_path()).unwrap(),
    )
    .unwrap();
    assert_eq!(
        shortcuts::shortcut(&saved.settings, Action::NewQuery),
        Shortcut::parse("mod-shift-q")
    );
}

#[test]
fn settings_can_disable_and_restore_default_shortcut() {
    let _iso = Isolated::new("shortcuts-disable");
    let mut wb = Workbench::new();
    wb.bridge = None;
    wb.open_settings_tab();
    wb.active_tab = wb.tabs.len() - 1;
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    let disable: Vec<NodeId> = node_ids(&ctx, "禁用", Some(Role::Button));
    assert_eq!(disable.len(), Action::ALL.len());
    assert!(click(&mut ctx, &mut target, &mut wb, disable[1]));
    assert_eq!(
        shortcuts::shortcut(&wb.config.settings, Action::NewQuery),
        None
    );
    assert_eq!(
        shortcuts::display(&wb.config.settings, Action::NewQuery),
        "未设置"
    );

    let restore: Vec<NodeId> = node_ids(&ctx, "恢复默认", Some(Role::Button));
    assert_eq!(restore.len(), 1);
    assert!(click(&mut ctx, &mut target, &mut wb, restore[0]));
    assert_eq!(
        shortcuts::shortcut(&wb.config.settings, Action::NewQuery),
        Shortcut::parse("mod-n")
    );
}

#[test]
fn modal_dialog_blocks_global_shortcuts() {
    let _iso = Isolated::new("shortcuts-modal");
    let mut wb = Workbench::new();
    wb.bridge = None;
    wb.confirm_sql = Some(rustdb_workbench::app::PendingSql {
        tab_id: 0,
        conn_id: "c".into(),
        sql: "DELETE FROM t".into(),
        explain: false,
        mutation: None,
    });
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::dark());
    render(&mut ctx, &mut target, &mut wb);

    let before = wb.tabs.len();
    press(&mut ctx, &mut target, &mut wb, "mod-n");
    assert_eq!(wb.tabs.len(), before);
}
