//! 「设置」页的编辑草稿状态。
//!
//! 这里的字段都是尚未保存到 `config.json` 的界面草稿（输入框内容、下拉选择等），
//! 与运行时状态无关。单独成组后 `Workbench` 不再需要为每个输入框保留一个字段。

use std::collections::BTreeMap;

use crate::config::AppConfig;
use crate::ui::connections::PRESETS;

#[derive(Debug, Clone, Default)]
pub struct SettingsForm {
    /// Java 可执行文件路径输入框。
    pub java_edit: String,
    /// 「驱动管理」左侧选中的数据库类型。
    pub driver_type: String,
    /// 待添加到当前类型的 jar / 目录输入框。
    pub driver_path_edit: String,
    /// 数据库类型 -> 已配置的 jar 与目录。
    pub driver_bindings: BTreeMap<String, Vec<String>>,
    /// 数据库类型 -> 自定义驱动类草稿（保存时写回设置）。
    pub driver_classes: BTreeMap<String, String>,
    /// 当前类型的驱动类输入框内容。
    pub driver_class_edit: String,
    pub appearance_edit: String,
    pub palette_edit: String,
    pub language_edit: String,
    pub page_size_edit: String,
    pub timeout_edit: String,
    pub confirm_production_edit: bool,
    pub save_passwords_edit: bool,
    pub encrypt_passwords_edit: bool,
    pub auto_reconnect_edit: bool,
    pub sql_library_edit: String,
    pub socks_proxy_host_edit: String,
    pub socks_proxy_port_edit: String,
    pub http_proxy_host_edit: String,
    pub http_proxy_port_edit: String,
}

impl SettingsForm {
    /// 用已加载的配置填充草稿，供「设置」页首次渲染使用。
    pub fn from_config(cfg: &AppConfig) -> Self {
        let driver_type = cfg
            .settings
            .driver_bindings
            .keys()
            .next()
            .cloned()
            .unwrap_or_else(|| PRESETS[0].0.to_string());
        let driver_classes = cfg.settings.driver_classes.clone();
        let driver_class_edit = driver_classes
            .get(&driver_type)
            .cloned()
            .unwrap_or_default();
        Self {
            java_edit: cfg.settings.java_path.clone(),
            driver_type,
            driver_path_edit: String::new(),
            driver_bindings: cfg.settings.driver_bindings.clone(),
            driver_classes,
            driver_class_edit,
            appearance_edit: cfg.settings.appearance.clone(),
            palette_edit: cfg.settings.theme_palette.clone(),
            language_edit: cfg.settings.language.clone(),
            page_size_edit: cfg.settings.page_size.to_string(),
            timeout_edit: cfg.settings.query_timeout.to_string(),
            confirm_production_edit: cfg.settings.confirm_production,
            save_passwords_edit: cfg.settings.save_passwords,
            encrypt_passwords_edit: cfg.settings.encrypt_passwords,
            auto_reconnect_edit: cfg.settings.auto_reconnect,
            sql_library_edit: cfg.settings.sql_library_dir.clone(),
            socks_proxy_host_edit: cfg.settings.socks_proxy_host.clone(),
            socks_proxy_port_edit: cfg.settings.socks_proxy_port.to_string(),
            http_proxy_host_edit: cfg.settings.http_proxy_host.clone(),
            http_proxy_port_edit: cfg.settings.http_proxy_port.to_string(),
        }
    }
}
