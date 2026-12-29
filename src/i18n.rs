//! 多语种支持：以 `zh-CN` 为源语言，译文由 cpui 的 Fluent catalog 管理。
//!
//! - 所有用户可见文案使用 `tr("key")` / `tr!("key", name = value)` 查找当前语言；
//! - `zh-CN` 目录逐字保留原有中文，保证中文用户和现有 UI 测试行为不变；
//! - `Translations::check()` 用于单元测试守护 key 完整性与变量一致性。

use std::sync::Once;

use cpui::i18n::Translations;

pub const SOURCE_LANGUAGE: &str = "zh-CN";
pub const LANGUAGES: &[(&str, &str)] = &[
    ("system", "跟随系统"),
    ("zh-CN", "简体中文"),
    ("en-US", "English"),
];

static INSTALLED: Once = Once::new();

pub fn translations() -> Translations {
    Translations::new()
        .add("zh-CN", include_str!("../locales/zh-CN.ftl"))
        .add("en-US", include_str!("../locales/en-US.ftl"))
}

/// 在程序入口安装 catalog，按系统偏好语言选择初始语言。
pub fn install() {
    INSTALLED.call_once(|| {});
    translations().install();
}

/// 确保库调用（含测试）也有可用的 catalog；默认使用源语言 zh-CN。
pub fn ensure_installed() {
    INSTALLED.call_once(|| {
        translations().install();
        cpui::i18n::set_language(SOURCE_LANGUAGE);
    });
}

/// Localized language choices shown in the View menu and Settings page.
pub fn language_options() -> Vec<(String, String)> {
    LANGUAGES
        .iter()
        .map(|(id, _)| {
            let label = match *id {
                "system" => tr("s0137"),
                "zh-CN" => tr("s0138"),
                _ => "English".to_string(),
            };
            ((*id).to_string(), label)
        })
        .collect()
}

pub fn check() -> Vec<String> {
    translations().check()
}

/// 查找当前语言的文案并返回 `String`（用于状态栏、toast、格式化模板等）。
pub fn tr(id: &str) -> String {
    ensure_installed();
    cpui::i18n::Message::new(id).to_string()
}

/// 带变量的翻译（返回 `String`），替代原先的 `format!("…{name}…", …)`。
pub fn tr_args(id: &str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    ensure_installed();
    let mut message = cpui::i18n::Message::new(id);
    for (name, value) in args {
        message = message.arg(name, value.to_string());
    }
    message.to_string()
}

/// 在 `impl Display` 上下文（按钮、标签、菜单项）中直接使用的翻译宏。
#[macro_export]
macro_rules! tr {
    ($id:expr $(, $name:ident = $value:expr)* $(,)?) => {{
        $crate::i18n::ensure_installed();
        cpui::t!($id $(, $name = $value)*)
    }};
}

#[cfg(test)]
mod tests {
    #[test]
    fn translation_catalogs_are_consistent() {
        let problems = super::check();
        assert!(
            problems.is_empty(),
            "译文缺失或不一致:\n{}",
            problems.join("\n")
        );
    }

    #[test]
    fn source_language_keeps_chinese_text() {
        super::ensure_installed();
        assert!(cpui::i18n::set_language("zh-CN"));
        assert_eq!(super::tr("s0140"), "保存");
    }

    /// format! 占位符被误转成 Fluent 字面大括号时，动态内容会静默丢失，
    /// 而两语种一致性检查发现不了（两边丢的一样）。这里直接断言取值出现在输出里。
    #[test]
    fn formatted_messages_keep_dynamic_values() {
        super::ensure_installed();
        assert!(cpui::i18n::set_language("zh-CN"));
        let started = super::tr_args(
            "s0855",
            &[("arg0", &"9.9.9"), ("arg1", &"linux"), ("arg2", &"x86_64")],
        );
        assert!(
            started.contains("9.9.9") && started.contains("linux") && started.contains("x86_64"),
            "启动日志丢失版本/平台: {started}"
        );
        let done = super::tr_args("s0837", &[("secs", &"1.25")]);
        assert!(done.contains("1.25"), "状态栏丢失耗时: {done}");
    }
}
