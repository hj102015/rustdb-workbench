//! 连接的建立、断开、SSH 隧道、事务模式与连接配置增删。

use super::*;

use serde_json::{Value, json};

use crate::config::{self, ConnectionProfile};
use crate::model::{PendingAction, TabKind};

impl Workbench {
    /// Whether a schema is a known system schema for this connection's dialect.
    pub fn is_system_schema(&self, conn_id: &str, schema: &str) -> bool {
        let upper = schema.to_ascii_uppercase();
        let dialect = self.dialect_of(conn_id);
        crate::dialect::COMMON_SYSTEM_SCHEMAS.contains(&upper.as_str())
            || dialect.system_schemas().contains(&upper.as_str())
    }

    /// Databases (or schemas) selectable in the SQL editor for `conn_id`.
    pub fn database_options(&self, conn_id: &str) -> Vec<(String, Option<String>, Option<String>)> {
        let catalogs = self.conn_catalogs.get(conn_id).cloned().unwrap_or_default();
        let schemas = self.conn_schemas.get(conn_id).cloned().unwrap_or_default();
        let mut out = Vec::new();
        if catalogs.len() > 1 {
            for c in catalogs {
                out.push((c.clone(), Some(c), None));
            }
        } else if !schemas.is_empty() {
            let cat = catalogs.first().cloned();
            for s in schemas {
                if s.is_empty() || self.is_system_schema(conn_id, &s) {
                    continue;
                }
                out.push((s.clone(), cat.clone(), Some(s)));
            }
        } else {
            for c in catalogs {
                out.push((c.clone(), Some(c), None));
            }
        }
        out
    }

    pub fn selected_database(&self, conn_id: &str) -> Option<(Option<String>, Option<String>)> {
        let label = self.conn_database.get(conn_id)?;
        self.database_options(conn_id)
            .into_iter()
            .find(|(name, _, _)| name == label)
            .map(|(_, catalog, schema)| (catalog, schema))
    }

    pub fn select_database(&mut self, conn_id: &str, label: &str) {
        if label.is_empty() {
            return;
        }
        let Some((_, catalog, schema)) = self
            .database_options(conn_id)
            .into_iter()
            .find(|(name, _, _)| name == label)
        else {
            return;
        };
        let previous = self.conn_database.get(conn_id).cloned();
        self.conn_database
            .insert(conn_id.to_string(), label.to_string());
        self.send(
            "use_database",
            json!({ "session": conn_id, "catalog": catalog, "schema": schema }),
            PendingAction::UseDatabase(conn_id.to_string(), label.to_string(), previous),
        );
        self.status = crate::i18n::tr_args("s0939", &[("label", &(label))]);
    }

    pub fn connect_profile(&mut self, profile: &ConnectionProfile) {
        let session = profile.id.clone();
        self.start_connection(profile, &session, false);
    }

    /// Connects a profile selected in the SQL editor when it is not connected yet.
    pub fn connect_if_needed(&mut self, conn_id: &str) {
        if self.connected.contains(conn_id) {
            return;
        }
        if let Some(profile) = self
            .config
            .connections
            .iter()
            .find(|c| c.id == conn_id)
            .cloned()
        {
            self.connect_profile(&profile);
        }
    }

    /// Reconnects all connected profiles to refresh catalogs, schemas and object tree.
    pub fn refresh_object_tree(&mut self) {
        let connected: Vec<crate::config::ConnectionProfile> = self
            .config
            .connections
            .iter()
            .filter(|c| self.connected.contains(&c.id))
            .cloned()
            .collect();
        for conn in connected {
            self.disconnect_profile(&conn.id);
            self.connect_profile(&conn);
        }
    }

    /// Re-queries catalogs and schemas for the SQL editor's database selector.
    pub fn refresh_databases(&mut self, conn_id: &str) {
        if !self.connected.contains(conn_id) {
            return;
        }
        self.send(
            "catalogs",
            json!({ "session": conn_id }),
            PendingAction::Catalogs(conn_id.to_string()),
        );
    }

    /// Entry point for both "连接" and "测试连接": waits for the SSH tunnel when needed.
    pub fn start_connection(&mut self, profile: &ConnectionProfile, session: &str, test: bool) {
        let url = if profile.ssh_host.trim().is_empty() {
            profile.url.clone()
        } else if let Some(url) = self.ssh.current_url(&profile.id, &profile.url) {
            url
        } else {
            match self.ssh.begin(
                profile,
                &self.config.settings.ssh_known_hosts,
                session.to_string(),
                test,
            ) {
                Ok(host_key) => {
                    self.status = crate::i18n::tr_args("s0940", &[("host_key", &(host_key))]);
                }
                Err(e) => {
                    self.status = e.clone();
                    self.toast = Some((e, true));
                }
            }
            return;
        };
        self.send_connect_request(profile, session, test, url);
    }

    pub(super) fn send_connect_request(
        &mut self,
        profile: &ConnectionProfile,
        session: &str,
        test: bool,
        url: String,
    ) {
        let mut props = serde_json::Map::new();
        if profile.tls {
            for (k, v) in config::tls_properties(&profile.db_type) {
                props.entry(k).or_insert_with(|| Value::String(v));
            }
        }
        for (k, v) in &profile.properties {
            if !k.trim().is_empty() {
                props.insert(k.clone(), Value::String(v.clone()));
            }
        }
        let db_type = if profile.db_type.trim().is_empty() {
            config::LEGACY_DRIVER_GROUP.to_string()
        } else {
            profile.db_type.clone()
        };
        let driver = self.effective_driver(&profile.db_type, &profile.driver);
        let params = json!({
            "session": session,
            "dbType": db_type,
            "url": url,
            "driver": driver,
            "user": profile.user,
            "password": profile.password,
            "properties": Value::Object(props),
            "readOnly": profile.read_only,
            "loginTimeout": self.config.settings.query_timeout,
            "timeout": self.config.settings.query_timeout,
        });
        let action = if test {
            PendingAction::TestConnect
        } else {
            PendingAction::Connect(profile.id.clone())
        };
        self.send("connect", params, action);
    }

    pub fn disconnect_profile(&mut self, conn_id: &str) {
        self.send(
            "disconnect",
            json!({ "session": conn_id }),
            PendingAction::Disconnect(conn_id.to_string()),
        );
    }

    /// Applies finished tunnel attempts; called once per frame before rendering.
    pub fn drain_ssh(&mut self) {
        for event in self.ssh.drain() {
            match event {
                crate::ssh_controller::Event::Ready {
                    conn_id,
                    session,
                    test,
                } => {
                    self.status = crate::i18n::tr("s0013");
                    if let Some(profile) = self.profile_by_id(&conn_id) {
                        self.start_connection(&profile, &session, test);
                    }
                }
                crate::ssh_controller::Event::NeedsTrust(prompt) => {
                    self.status = crate::i18n::tr_args("s0824", &[("arg0", &prompt.host_key)]);
                }
                crate::ssh_controller::Event::Failed { message } => {
                    self.status = message.clone();
                    self.toast = Some((message, true));
                }
            }
        }
    }

    pub(super) fn profile_by_id(&self, conn_id: &str) -> Option<ConnectionProfile> {
        self.config
            .connections
            .iter()
            .find(|c| c.id == conn_id)
            .cloned()
    }

    pub fn connect_profile_by_id(&mut self, conn_id: &str) {
        if let Some(profile) = self.profile_by_id(conn_id) {
            self.connect_profile(&profile);
        }
    }

    pub fn ssh_trust_prompt(&self) -> Option<&SshTrustPrompt> {
        self.ssh.trust_prompt()
    }

    /// Accepts the pending host key, stores the fingerprint and retries the connection.
    pub fn trust_ssh_host(&mut self) {
        let Some(prompt) = self.ssh.take_trust() else {
            return;
        };
        self.config
            .settings
            .ssh_known_hosts
            .insert(prompt.host_key.clone(), prompt.fingerprint.clone());
        self.persist();
        self.toast = Some((
            crate::i18n::tr_args("s0825", &[("arg0", &prompt.host_key)]),
            false,
        ));
        if let Some(profile) = self.profile_by_id(&prompt.conn_id) {
            self.start_connection(&profile, &prompt.session, prompt.test);
        }
    }

    pub fn cancel_ssh_trust(&mut self) {
        if let Some(prompt) = self.ssh.cancel_trust() {
            self.status = crate::i18n::tr_args("s0826", &[("arg0", &prompt.host_key)]);
        }
    }

    pub fn stop_ssh_tunnel(&mut self, key: &str) {
        self.ssh.stop(key);
    }

    pub fn set_auto_commit(&mut self, conn_id: &str, auto: bool) {
        self.send(
            "set_auto_commit",
            json!({ "session": conn_id, "autoCommit": auto }),
            PendingAction::SetAutoCommit(conn_id.to_string()),
        );
    }

    pub fn commit_tx(&mut self, conn_id: &str) {
        self.send(
            "commit",
            json!({ "session": conn_id }),
            PendingAction::Commit(conn_id.to_string()),
        );
    }

    pub fn rollback_tx(&mut self, conn_id: &str) {
        self.send(
            "rollback",
            json!({ "session": conn_id }),
            PendingAction::Rollback(conn_id.to_string()),
        );
    }

    pub fn is_auto_commit(&self, conn_id: &str) -> bool {
        self.conn_tx.get(conn_id).copied().unwrap_or(true)
    }

    pub fn active_conn_id(&self) -> Option<String> {
        if let Some(tab) = self.tabs.get(self.active_tab)
            && let TabKind::SqlEditor(e) = &tab.kind
        {
            return e.conn_id.clone();
        }
        self.config.connections.first().map(|c| c.id.clone())
    }

    pub fn save_connection(&mut self, mut profile: ConnectionProfile) {
        profile.group = crate::config::split_group_path(&profile.group.join("/"));
        if !self.config.settings.save_passwords {
            profile.password.clear();
            profile.ssh_password.clear();
        }
        if let Some(existing) = self
            .config
            .connections
            .iter_mut()
            .find(|c| c.id == profile.id)
        {
            *existing = profile;
        } else {
            self.config.connections.push(profile);
        }
        self.rebuild_tree();
        self.persist();
    }

    pub fn delete_connection(&mut self, id: &str) {
        self.disconnect_profile(id);
        self.config.connections.retain(|c| c.id != id);
        self.expanded.remove(&format!("conn:{id}"));
        self.rebuild_tree();
        self.persist();
        self.status = crate::i18n::tr("s0014");
    }

    pub fn new_connection_profile(&self, group: Vec<String>) -> ConnectionProfile {
        ConnectionProfile {
            id: format!("conn-{}", crate::ui::chrono_stamp()),
            name: String::new(),
            group,
            db_type: String::new(),
            driver: String::new(),
            url: String::new(),
            user: String::new(),
            password: String::new(),
            read_only: false,
            production: false,
            properties: Vec::new(),
            ..ConnectionProfile::default()
        }
    }

    pub fn begin_new_connection(&mut self, group: Vec<String>) {
        let profile = self.new_connection_profile(group);
        self.begin_connection_dialog(profile, true);
    }

    pub fn begin_connection_dialog(&mut self, mut profile: ConnectionProfile, is_new: bool) {
        // 同一驱动可能被多个预设共享（如 TiDB / Doris / MySQL 都用 com.mysql.cj.jdbc.Driver），
        // 因此先按 db_type 精确定位预设，再退回按驱动类名匹配。
        let mut preset_idx = crate::ui::connections::PRESETS
            .iter()
            .position(|(label, _, _)| *label == profile.db_type)
            .or_else(|| {
                crate::ui::connections::PRESETS
                    .iter()
                    .position(|(_, driver, _)| !driver.is_empty() && *driver == profile.driver)
            })
            .unwrap_or(crate::ui::connections::PRESETS.len() - 1);
        let (host, port, database): (String, String, String);
        if is_new && profile.driver.is_empty() && profile.url.is_empty() {
            // Mainstream default: start with MySQL 8+ and host/port fields ready to fill.
            preset_idx = 0;
            let (label, driver, template) = crate::ui::connections::PRESETS[preset_idx];
            profile.db_type = label.to_string();
            profile.driver = driver.to_string();
            host = "127.0.0.1".into();
            port = crate::ui::connections::default_port(preset_idx).into();
            database = String::new();
            profile.url = template
                .replace("{host}", &host)
                .replace("{port}", &port)
                .replace("{database}", "");
        } else {
            let template = crate::ui::connections::PRESETS[preset_idx].2;
            (host, port, database) =
                crate::ui::connections::parse_url_fields(template, &profile.url);
        }
        self.connection_form = ConnectionForm {
            preset_idx,
            tab: 0,
            host,
            port,
            database,
            group_text: crate::config::join_group_path(&profile.group),
            props_text: profile
                .properties
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("\n"),
        };
        if profile.db_type.trim().is_empty() {
            profile.db_type = crate::ui::connections::preset_label_for_driver(&profile.driver)
                .unwrap_or("")
                .to_string();
        }
        self.connection_dialog = Some(profile);
        self.connection_is_new = is_new;
    }
}
