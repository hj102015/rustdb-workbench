//! 常用功能快捷键：动作清单、默认绑定、自定义解析与全局派发。
//!
//! 绑定以 [`cpui::Shortcut::to_text`] 的规范形式（`mod-shift-s` 等）保存在
//! `config.json` 的 `settings.keybindings` 中；`mod` 在 macOS 上是 Command，
//! 其他平台上是 Control，因此一套默认配置可跨平台使用。缺省项使用内置默认值，
//! 空字符串表示显式禁用该动作的快捷键。

use std::collections::BTreeMap;

use cpui::{Element, Key, KeyCode, MenuItem, Shortcut, Ui};

use crate::app::Workbench;
use crate::config::Settings;
use crate::ui::shell::is_active_sql_tab;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    NewConnection,
    NewQuery,
    OpenSqlFile,
    SaveSqlFile,
    RunSql,
    ExplainSql,
    FormatSql,
    SqlCompletion,
    SqlLint,
    StopQuery,
    ToggleAutocommit,
    CommitTx,
    RollbackTx,
    RefreshTree,
    QueryHistory,
    Settings,
    ImportData,
    ExecuteSqlFile,
    CloseTab,
    CloseOtherTabs,
}

impl Action {
    pub const ALL: &'static [Action] = &[
        Action::NewConnection,
        Action::NewQuery,
        Action::OpenSqlFile,
        Action::SaveSqlFile,
        Action::RunSql,
        Action::ExplainSql,
        Action::FormatSql,
        Action::SqlCompletion,
        Action::SqlLint,
        Action::StopQuery,
        Action::ToggleAutocommit,
        Action::CommitTx,
        Action::RollbackTx,
        Action::RefreshTree,
        Action::QueryHistory,
        Action::Settings,
        Action::ImportData,
        Action::ExecuteSqlFile,
        Action::CloseTab,
        Action::CloseOtherTabs,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Action::NewConnection => "new_connection",
            Action::NewQuery => "new_query",
            Action::OpenSqlFile => "open_sql_file",
            Action::SaveSqlFile => "save_sql_file",
            Action::RunSql => "run_sql",
            Action::ExplainSql => "explain_sql",
            Action::FormatSql => "format_sql",
            Action::SqlCompletion => "sql_completion",
            Action::SqlLint => "sql_lint",
            Action::StopQuery => "stop_query",
            Action::ToggleAutocommit => "toggle_autocommit",
            Action::CommitTx => "commit_tx",
            Action::RollbackTx => "rollback_tx",
            Action::RefreshTree => "refresh_tree",
            Action::QueryHistory => "query_history",
            Action::Settings => "settings",
            Action::ImportData => "import_data",
            Action::ExecuteSqlFile => "execute_sql_file",
            Action::CloseTab => "close_tab",
            Action::CloseOtherTabs => "close_other_tabs",
        }
    }

    pub fn label(self) -> String {
        match self {
            Action::NewConnection => crate::i18n::tr("s0171"),
            Action::NewQuery => crate::i18n::tr("s0172"),
            Action::OpenSqlFile => crate::i18n::tr("s0173"),
            Action::SaveSqlFile => crate::i18n::tr("s0174"),
            Action::RunSql => crate::i18n::tr("s0175"),
            Action::ExplainSql => crate::i18n::tr("s0176"),
            Action::FormatSql => crate::i18n::tr("s0177"),
            Action::SqlCompletion => crate::i18n::tr("s0178"),
            Action::SqlLint => crate::i18n::tr("s0179"),
            Action::StopQuery => crate::i18n::tr("s0180"),
            Action::ToggleAutocommit => crate::i18n::tr("s0181"),
            Action::CommitTx => crate::i18n::tr("s0182"),
            Action::RollbackTx => crate::i18n::tr("s0183"),
            Action::RefreshTree => crate::i18n::tr("s0184"),
            Action::QueryHistory => crate::i18n::tr("s0185"),
            Action::Settings => crate::i18n::tr("s0186"),
            Action::ImportData => crate::i18n::tr("s0187"),
            Action::ExecuteSqlFile => crate::i18n::tr("s0188"),
            Action::CloseTab => crate::i18n::tr("s0189"),
            Action::CloseOtherTabs => crate::i18n::tr("s0190"),
        }
    }

    pub fn group(self) -> String {
        match self {
            Action::NewConnection => crate::i18n::tr("s0191"),
            Action::NewQuery | Action::OpenSqlFile | Action::SaveSqlFile => {
                crate::i18n::tr("s0192")
            }
            Action::RunSql
            | Action::ExplainSql
            | Action::FormatSql
            | Action::SqlCompletion
            | Action::SqlLint
            | Action::StopQuery => crate::i18n::tr("s0016"),
            Action::ToggleAutocommit | Action::CommitTx | Action::RollbackTx => {
                crate::i18n::tr("s0193")
            }
            Action::RefreshTree => crate::i18n::tr("s0022"),
            Action::QueryHistory
            | Action::Settings
            | Action::ImportData
            | Action::ExecuteSqlFile => crate::i18n::tr("s0194"),
            Action::CloseTab | Action::CloseOtherTabs => crate::i18n::tr("s0195"),
        }
    }

    pub fn default_text(self) -> &'static str {
        match self {
            Action::NewConnection => "mod-shift-n",
            Action::NewQuery => "mod-n",
            Action::OpenSqlFile => "mod-o",
            Action::SaveSqlFile => "mod-s",
            Action::RunSql => "mod-enter",
            Action::ExplainSql => "mod-shift-e",
            Action::FormatSql => "mod-shift-f",
            Action::SqlCompletion => "mod-space",
            Action::SqlLint => "mod-shift-l",
            Action::StopQuery => "mod-.",
            Action::ToggleAutocommit => "mod-shift-t",
            Action::CommitTx => "mod-shift-enter",
            Action::RollbackTx => "mod-shift-r",
            Action::RefreshTree => "f5",
            Action::QueryHistory => "mod-h",
            Action::Settings => "mod-shift-,",
            Action::ImportData => "mod-shift-i",
            Action::ExecuteSqlFile => "mod-shift-o",
            Action::CloseTab => "mod-w",
            Action::CloseOtherTabs => "mod-shift-w",
        }
    }
}

/// Built-in default bindings, keyed by [`Action::id`].
pub fn default_bindings() -> BTreeMap<String, String> {
    Action::ALL
        .iter()
        .map(|a| (a.id().to_string(), a.default_text().to_string()))
        .collect()
}

/// Parsed shortcut for `action`, or `None` when disabled or invalid.
pub fn shortcut(settings: &Settings, action: Action) -> Option<Shortcut> {
    let text = settings
        .keybindings
        .get(action.id())
        .map(String::as_str)
        .unwrap_or_else(|| action.default_text());
    if text.trim().is_empty() {
        return None;
    }
    Shortcut::parse(text)
}

/// Human-readable shortcut for menus, tooltips and the settings table.
pub fn display(settings: &Settings, action: Action) -> String {
    shortcut(settings, action)
        .map(|s| s.to_string())
        .unwrap_or_else(|| crate::i18n::tr("s0196"))
}

/// Whether `s` is one of the editing combinations a focused text input handles itself: select
/// all, copy, cut, paste, undo and redo. [`dispatch`] runs a binding without asking whether a
/// widget claimed the key, so such a binding would edit the text and run the action at once.
///
/// Control + Insert and Shift + Delete only copy and cut outside Apple platforms; refusing them
/// everywhere costs nothing.
pub fn is_editing_reserved(s: Shortcut) -> bool {
    let m = s.mods;
    match s.key {
        KeyCode::Char(c) => {
            (m.cmd || m.ctrl) && matches!(c.to_ascii_lowercase(), 'a' | 'c' | 'x' | 'v' | 'z')
        }
        KeyCode::Named(Key::Insert) => m.ctrl && !m.shift,
        KeyCode::Named(Key::Delete) => m.shift && !m.ctrl,
        _ => false,
    }
}

/// A capture is usable when it has a modifier (Ctrl/Cmd/Alt/Shift) or is a function key, and
/// leaves the text input's own editing combinations alone. Plain letters would prevent typing
/// in SQL editors and input fields.
pub fn is_bindable(s: Shortcut) -> bool {
    let m = s.mods;
    !is_editing_reserved(s)
        && ((m.ctrl || m.cmd || m.alt || m.shift)
            || matches!(
                s.key,
                KeyCode::Named(
                    Key::F1
                        | Key::F2
                        | Key::F3
                        | Key::F4
                        | Key::F5
                        | Key::F6
                        | Key::F7
                        | Key::F8
                        | Key::F9
                        | Key::F10
                        | Key::F11
                        | Key::F12
                )
            ))
}

/// Why `s` cannot be bound to an action, or `None` when it can.
fn reject_reason(s: Shortcut) -> Option<String> {
    if is_editing_reserved(s) {
        Some(crate::i18n::tr("s0197"))
    } else if !is_bindable(s) {
        Some(crate::i18n::tr("s0198"))
    } else {
        None
    }
}

/// Menu item with its currently configured shortcut shown on the right.
pub fn menu_item<'u, 'a>(
    wb: &Workbench,
    ui: &'u mut Ui<'a>,
    action: Action,
    label: &str,
) -> Element<'u, 'a, MenuItem> {
    let mut item = ui.menu_item(label);
    if let Some(s) = shortcut(&wb.config.settings, action) {
        item = item.shortcut(s);
    }
    item
}

/// Button tooltip with the shortcut suffix, e.g. `执行 SQL (Ctrl+Enter)`.
pub fn tooltip(settings: &Settings, action: Action, label: &str) -> String {
    match shortcut(settings, action) {
        Some(s) => format!("{label} ({s})"),
        None => label.to_string(),
    }
}

/// The key the data grid and the structure designer claim to save their edits. It is not an
/// [`Action`], so it is invisible to the conflict check in [`assign_in`]: binding an action to it
/// would fire that action together with the save.
pub fn save_edits_key() -> Shortcut {
    Shortcut::command('s')
}

/// Binds `shortcut` to `action` in `settings`, clearing any conflicting action's binding.
/// Returns the toast text describing the result.
pub fn assign_in(settings: &mut Settings, action: Action, key: Shortcut) -> String {
    let Some(text) = key.to_text() else {
        return crate::i18n::tr("s0199");
    };
    if let Some(reason) = reject_reason(key) {
        return reason;
    }
    // 「保存当前 SQL 为」already defaults to this key and does nothing outside a SQL tab, so only
    // the other actions would collide with the data grid's and the structure designer's save.
    if action != Action::SaveSqlFile && key == save_edits_key() {
        return crate::i18n::tr_args("s0975", &[("key", &(key))]);
    }
    let conflicts: Vec<Action> = Action::ALL
        .iter()
        .copied()
        .filter(|&a| a != action && shortcut(settings, a) == Some(key))
        .collect();
    for other in &conflicts {
        settings
            .keybindings
            .insert(other.id().into(), String::new());
    }
    settings.keybindings.insert(action.id().into(), text);
    if conflicts.is_empty() {
        crate::i18n::tr_args("s0856", &[("arg0", &action.label()), ("arg1", &key)])
    } else {
        let names: Vec<String> = conflicts.iter().map(|a| a.label()).collect();
        crate::i18n::tr_args(
            "s0857",
            &[
                ("arg0", &action.label()),
                ("arg1", &key),
                ("arg2", &names.join("、")),
            ],
        )
    }
}

/// Binds `shortcut` to `action` and persists the settings.
pub fn assign(wb: &mut Workbench, action: Action, shortcut: Shortcut) -> String {
    let message = assign_in(&mut wb.config.settings, action, shortcut);
    wb.persist();
    message
}

/// Disables the shortcut of `action` without affecting other actions.
pub fn disable(wb: &mut Workbench, action: Action) {
    wb.config
        .settings
        .keybindings
        .insert(action.id().into(), String::new());
    wb.persist();
}

/// Restores the default binding of `action` in `settings`, clearing any action that would then
/// share it: [`dispatch`] runs only the first action whose binding was pressed, so a duplicate
/// would silently disable the other one.
/// Returns the toast text describing the result.
pub fn reset_in(settings: &mut Settings, action: Action) -> String {
    settings.keybindings.remove(action.id());
    let conflicts: Vec<Action> = shortcut(settings, action)
        .map(|key| {
            Action::ALL
                .iter()
                .copied()
                .filter(|&a| a != action && shortcut(settings, a) == Some(key))
                .collect()
        })
        .unwrap_or_default();
    for other in &conflicts {
        settings
            .keybindings
            .insert(other.id().into(), String::new());
    }
    if conflicts.is_empty() {
        crate::i18n::tr_args("s0858", &[("arg0", &action.label())])
    } else {
        let names: Vec<String> = conflicts.iter().map(|a| a.label()).collect();
        crate::i18n::tr_args(
            "s0859",
            &[("arg0", &action.label()), ("arg1", &names.join("、"))],
        )
    }
}

/// Restores the default binding of `action` and persists the settings.
pub fn reset(wb: &mut Workbench, action: Action) -> String {
    let message = reset_in(&mut wb.config.settings, action);
    wb.persist();
    message
}

/// Restores all default bindings.
pub fn reset_all(wb: &mut Workbench) {
    wb.config.settings.keybindings.clear();
    wb.persist();
}

/// The shortcut currently being recorded in the settings page, if any.
pub fn capturing(wb: &Workbench) -> Option<Action> {
    wb.shortcut_capture
}

/// Handles key recording in the settings page. Call before [`dispatch`].
/// Returns true when a key press was consumed (including cancellation).
pub fn handle_capture(wb: &mut Workbench, ui: &Ui<'_>) -> bool {
    let Some(action) = wb.shortcut_capture else {
        return false;
    };
    // A modal dialog owns the keyboard: its keys belong to the dialog, not to the recording.
    if wb.has_modal_dialog() {
        return false;
    }
    let Some(&first) = ui.input().shortcuts.first() else {
        return false;
    };
    wb.shortcut_frame_guard = Some(first);
    wb.shortcut_capture = None;
    if first == Shortcut::new(Key::Escape) {
        wb.toast = Some((crate::i18n::tr("s0200"), false));
        return true;
    }
    if let Some(reason) = reject_reason(first) {
        wb.toast = Some((reason, true));
        return true;
    }
    let message = assign(wb, action, first);
    wb.toast = Some((message, false));
    true
}

/// Dispatches one configured global shortcut per frame pass.
/// Returns true when an action was executed.
pub fn dispatch(wb: &mut Workbench, ui: &mut Ui<'_>) -> bool {
    if wb.shortcut_capture.is_some() || wb.has_modal_dialog() {
        return false;
    }
    let pressed = ui.input().shortcuts.clone();
    for &action in Action::ALL {
        // Completion is handled in the SQL editor where focus is known, so opening
        // a completion panel only happens when the SQL input itself is focused.
        if action == Action::SqlCompletion {
            continue;
        }
        let Some(s) = shortcut(&wb.config.settings, action) else {
            continue;
        };
        if !pressed.contains(&s) {
            continue;
        }
        wb.shortcut_frame_guard = Some(s);
        execute(wb, ui, action);
        return true;
    }
    false
}

fn execute(wb: &mut Workbench, ui: &mut Ui<'_>, action: Action) {
    match action {
        Action::NewConnection => {
            wb.begin_new_connection(Vec::new());
            ui.open_dialog("connection");
        }
        Action::NewQuery => wb.open_sql_tab(wb.active_conn_id(), String::new()),
        Action::OpenSqlFile => wb.pending_sql_open = true,
        Action::SaveSqlFile => {
            if is_active_sql_tab(wb) {
                wb.pending_sql_save = true;
            }
        }
        Action::RunSql => crate::ui::toolbar::run_active_sql_ex(wb, false),
        Action::ExplainSql => crate::ui::toolbar::run_active_sql_ex(wb, true),
        Action::FormatSql => {
            if let Some(tab) = wb.tabs.get_mut(wb.active_tab)
                && let crate::model::TabKind::SqlEditor(editor) = &mut tab.kind
            {
                editor.sql = crate::util::format_sql(&editor.sql);
            }
        }
        Action::SqlCompletion => {}
        Action::SqlLint => {
            if let Some(tab) = wb.tabs.get_mut(wb.active_tab)
                && let crate::model::TabKind::SqlEditor(editor) = &mut tab.kind
            {
                editor.issues = crate::lint::lint_sql(&editor.sql);
                editor.lint_open = true;
                wb.status = crate::i18n::tr_args("s0860", &[("arg0", &editor.issues.len())]);
            }
        }
        Action::StopQuery => {
            let cid = wb.active_conn_id().filter(|id| wb.connected.contains(id));
            if let Some(id) = cid {
                wb.cancel_query(&id);
            }
        }
        Action::ToggleAutocommit => {
            let cid = wb.active_conn_id().filter(|id| wb.connected.contains(id));
            if let Some(id) = cid {
                let auto = wb.is_auto_commit(&id);
                wb.set_auto_commit(&id, !auto);
            }
        }
        Action::CommitTx => {
            let cid = wb.active_conn_id().filter(|id| wb.connected.contains(id));
            if let Some(id) = cid
                && !wb.is_auto_commit(&id)
            {
                wb.commit_tx(&id);
            }
        }
        Action::RollbackTx => {
            let cid = wb.active_conn_id().filter(|id| wb.connected.contains(id));
            if let Some(id) = cid
                && !wb.is_auto_commit(&id)
            {
                wb.rollback_tx(&id);
            }
        }
        Action::RefreshTree => wb.refresh_object_tree(),
        Action::QueryHistory => wb.open_or_focus_tab(
            |k| matches!(k, crate::model::TabKind::History),
            |id| {
                crate::model::Tab::new(id, crate::i18n::tr("s0185"), crate::model::TabKind::History)
            },
        ),
        Action::Settings => wb.open_settings_tab(),
        Action::ImportData => wb.begin_import(None),
        Action::ExecuteSqlFile => wb.begin_execute_file(),
        Action::CloseTab => {
            wb.close_active_tab();
        }
        Action::CloseOtherTabs => {
            wb.close_others_of_active();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_bindings_are_unique_and_parseable() {
        let mut seen = std::collections::HashSet::new();
        for action in Action::ALL {
            let text = action.default_text();
            let s = Shortcut::parse(text)
                .unwrap_or_else(|| panic!("default for {} is invalid: {text}", action.id()));
            assert!(
                is_bindable(s),
                "default for {} is not bindable",
                action.id()
            );
            assert!(seen.insert(s), "duplicate default shortcut: {text}");
        }
        assert_eq!(default_bindings().len(), Action::ALL.len());
    }

    #[test]
    fn settings_override_and_disable_defaults() {
        let mut settings = Settings::default();
        assert_eq!(
            shortcut(&settings, Action::RunSql),
            Shortcut::parse("mod-enter")
        );
        settings
            .keybindings
            .insert("run_sql".into(), "mod-shift-x".into());
        assert_eq!(
            shortcut(&settings, Action::RunSql),
            Shortcut::parse("mod-shift-x")
        );
        settings.keybindings.insert("run_sql".into(), String::new());
        assert_eq!(shortcut(&settings, Action::RunSql), None);
        assert_eq!(display(&settings, Action::RunSql), "未设置");
    }

    #[test]
    fn assign_clears_conflicting_binding_and_roundtrips_through_json() {
        let mut settings = Settings::default();
        let run = shortcut(&settings, Action::RunSql).unwrap();
        let msg = assign_in(&mut settings, Action::ExplainSql, run);
        assert!(msg.contains("执行 SQL"), "{msg}");
        assert_eq!(shortcut(&settings, Action::ExplainSql), Some(run));
        assert_eq!(shortcut(&settings, Action::RunSql), None);

        let json = serde_json::to_string(&settings).unwrap();
        let reloaded: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(shortcut(&reloaded, Action::ExplainSql), Some(run));
        assert_eq!(shortcut(&reloaded, Action::RunSql), None);

        settings.keybindings.remove(Action::ExplainSql.id());
        assert_eq!(
            shortcut(&settings, Action::ExplainSql),
            Shortcut::parse("mod-shift-e")
        );
        settings.keybindings.clear();
        assert!(settings.keybindings.is_empty());
    }

    #[test]
    fn reset_default_clears_a_conflicting_custom_binding() {
        let mut settings = Settings::default();
        // 录制「执行 SQL」为 mod-shift-f 会解除「格式化 SQL」的默认绑定。
        assign_in(
            &mut settings,
            Action::RunSql,
            Shortcut::parse("mod-shift-f").unwrap(),
        );
        assert_eq!(shortcut(&settings, Action::FormatSql), None);

        // 恢复默认不能让两个动作共用一个键，否则排在后面的那个会静默失效。
        let msg = reset_in(&mut settings, Action::FormatSql);
        assert!(msg.contains("执行 SQL"), "{msg}");
        assert_eq!(
            shortcut(&settings, Action::FormatSql),
            Shortcut::parse("mod-shift-f")
        );
        assert_eq!(shortcut(&settings, Action::RunSql), None);

        // 没有冲突时只恢复自己。
        let msg = reset_in(&mut settings, Action::RunSql);
        assert!(!msg.contains("已解除"), "{msg}");
        assert_eq!(
            shortcut(&settings, Action::RunSql),
            Shortcut::parse("mod-enter")
        );
    }

    #[test]
    fn the_save_edits_key_cannot_be_assigned_to_another_action() {
        let mut settings = Settings::default();
        let msg = assign_in(&mut settings, Action::RunSql, save_edits_key());
        assert!(msg.contains("保存数据"), "{msg}");
        assert_eq!(
            shortcut(&settings, Action::RunSql),
            Shortcut::parse("mod-enter")
        );

        // 「保存当前 SQL 为」本身仍可显式绑定它：它在非 SQL 标签页上不做任何事。
        let msg = assign_in(&mut settings, Action::SaveSqlFile, save_edits_key());
        assert!(msg.contains("保存当前 SQL 为"), "{msg}");
        assert_eq!(
            shortcut(&settings, Action::SaveSqlFile),
            Some(save_edits_key())
        );
    }

    #[test]
    fn bindable_requires_modifier_or_function_key() {
        assert!(!is_bindable(Shortcut::new('a')));
        assert!(is_bindable(Shortcut::new('q').ctrl()));
        assert!(is_bindable(Shortcut::new(Key::F5)));
    }

    #[test]
    fn editing_combinations_cannot_be_bound() {
        let mut settings = Settings::default();
        let reserved = [
            "mod-a",
            "mod-c",
            "mod-x",
            "mod-v",
            "mod-z",
            "mod-shift-z",
            "ctrl-insert",
            "shift-delete",
        ];
        for text in reserved {
            let key = Shortcut::parse(text).unwrap_or_else(|| panic!("cannot parse {text}"));
            assert!(is_editing_reserved(key), "{text} must be reserved");
            assert!(!is_bindable(key), "{text} must not be bindable");
            let msg = assign_in(&mut settings, Action::RunSql, key);
            assert!(msg.contains("文本编辑"), "{text}: {msg}");
        }
        // 被拒绝的录制不能改动任何绑定。
        assert_eq!(
            shortcut(&settings, Action::RunSql),
            Shortcut::parse("mod-enter")
        );
        // 其它组合键不受影响。
        assert!(is_bindable(Shortcut::parse("mod-q").unwrap()));
        assert!(is_bindable(Shortcut::parse("mod-shift-f").unwrap()));
        assert!(is_bindable(Shortcut::parse("f5").unwrap()));
    }
}
