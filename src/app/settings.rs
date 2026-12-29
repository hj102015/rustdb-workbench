//! 设置页草稿与驱动绑定相关的纯查询 / 变更逻辑。

use super::*;

use crate::config;

impl Workbench {
    pub fn sync_settings_drafts(&mut self) {
        self.settings_form.java_edit = self.config.settings.java_path.clone();
        self.settings_form.driver_bindings = self.config.settings.driver_bindings.clone();
        self.settings_form.driver_path_edit.clear();
        if !self.settings_form.driver_type.is_empty()
            && crate::ui::connections::preset_by_label(&self.settings_form.driver_type).is_none()
            && !self
                .settings_form
                .driver_bindings
                .contains_key(&self.settings_form.driver_type)
            && self.settings_form.driver_type != config::LEGACY_DRIVER_GROUP
        {
            self.settings_form.driver_type = crate::ui::connections::PRESETS[0].0.to_string();
        }
        self.settings_form.driver_classes = self.config.settings.driver_classes.clone();
        self.settings_form.driver_class_edit = self
            .settings_form
            .driver_classes
            .get(&self.settings_form.driver_type)
            .cloned()
            .unwrap_or_default();
        self.settings_form.appearance_edit = self.config.settings.appearance.clone();
        self.settings_form.page_size_edit = self.config.settings.page_size.to_string();
        self.settings_form.timeout_edit = self.config.settings.query_timeout.to_string();
        self.settings_form.confirm_production_edit = self.config.settings.confirm_production;
        self.settings_form.save_passwords_edit = self.config.settings.save_passwords;
    }

    /// Switch the JDBC driver manager to another database type, keeping the edited class.
    pub fn select_driver_type(&mut self, db_type: String) {
        if db_type == self.settings_form.driver_type {
            return;
        }
        self.store_driver_class_edit();
        self.settings_form.driver_type = db_type;
        self.settings_form.driver_class_edit = self
            .settings_form
            .driver_classes
            .get(&self.settings_form.driver_type)
            .cloned()
            .unwrap_or_default();
        self.settings_form.driver_path_edit.clear();
    }

    /// Write the driver-class editor back into the draft map (empty removes the override).
    pub fn store_driver_class_edit(&mut self) {
        if self.settings_form.driver_type.trim().is_empty() {
            return;
        }
        let value = self.settings_form.driver_class_edit.trim().to_string();
        if value.is_empty() {
            self.settings_form
                .driver_classes
                .remove(&self.settings_form.driver_type);
        } else {
            self.settings_form
                .driver_classes
                .insert(self.settings_form.driver_type.clone(), value);
        }
    }

    /// User-configured custom driver class for a database type, if any.
    pub fn custom_driver_class(&self, db_type: &str) -> Option<String> {
        self.config
            .settings
            .driver_classes
            .get(db_type)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    /// Driver class in effect for a database type: the custom override, else the preset default.
    pub fn driver_class_for(&self, db_type: &str) -> String {
        self.custom_driver_class(db_type).unwrap_or_else(|| {
            crate::ui::connections::preset_by_label(db_type)
                .map(|(_, class, _)| class.to_string())
                .unwrap_or_default()
        })
    }

    /// Class sent with `connect`: a per-connection value wins unless it is just the preset
    /// default, in which case the type's configured custom class replaces it.
    pub fn effective_driver(&self, db_type: &str, driver: &str) -> String {
        let driver = driver.trim();
        let Some(custom) = self.custom_driver_class(db_type) else {
            return driver.to_string();
        };
        let preset_default = crate::ui::connections::preset_by_label(db_type)
            .map(|(_, class, _)| class)
            .unwrap_or("");
        if driver.is_empty() || (!preset_default.is_empty() && driver == preset_default) {
            custom
        } else {
            driver.to_string()
        }
    }

    /// JAR/directory paths associated with a database type in the persisted config.
    pub fn driver_binding_paths(&self, db_type: &str) -> &[String] {
        self.config
            .settings
            .driver_bindings
            .get(db_type)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Whether the loaded drivers for `db_type` can supply its expected driver class.
    pub fn driver_status(&self, db_type: &str) -> DriverStatus {
        let paths = self.driver_binding_paths(db_type);
        let expected = self.driver_class_for(db_type);
        let has = |group: &str| {
            self.drivers
                .iter()
                .any(|d| d.group == group && (expected.is_empty() || d.class_name == expected))
        };
        if paths.iter().all(|p| p.trim().is_empty()) {
            // Old global driver paths are kept in `__legacy__` as a compatibility fallback.
            return if has(config::LEGACY_DRIVER_GROUP) {
                DriverStatus::Ready
            } else {
                DriverStatus::MissingJar
            };
        }
        if has(db_type) {
            DriverStatus::Ready
        } else {
            DriverStatus::MissingClass
        }
    }

    /// Add a jar/directory path to the draft bindings of `db_type`.
    pub fn add_driver_binding(&mut self, db_type: &str, path: String) {
        let path = path.trim().to_string();
        if path.is_empty() || db_type.trim().is_empty() {
            return;
        }
        let entry = self
            .settings_form
            .driver_bindings
            .entry(db_type.to_string())
            .or_default();
        if !entry.contains(&path) {
            entry.push(path);
        }
    }
}
