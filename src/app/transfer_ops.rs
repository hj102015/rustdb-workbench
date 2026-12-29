//! 导入 / 导出：连接配置导入导出、SQL 备份脚本、整文件执行与 CSV/Excel 导入。

use super::tree::collect_table_nodes;
use super::*;

use serde_json::{Value, json};

use crate::bridge::protocol::{ColumnInfo, parse_list};
use crate::config::{self, ConnectionProfile};
use crate::import::ImportSource;
use crate::model::{DbNode, NodeKind, PendingAction};
use crate::transfer::auto_map_import;

impl Workbench {
    pub fn begin_connection_export(&mut self) {
        let selected = self
            .config
            .connections
            .iter()
            .map(|c| c.id.clone())
            .collect();
        self.conn_io.dialog = Some(ConnectionIo {
            mode: ConnIoMode::Export,
            selected,
            bundle: None,
            error: None,
            passphrase: String::new(),
        });
    }

    pub fn begin_connection_import(&mut self) {
        self.conn_io.pending_open = true;
    }

    pub fn begin_external_connection_import(&mut self) {
        self.conn_io.external_open = true;
    }

    /// 读取 DBeaver / Navicat / `.env` / docker-compose 配置，转为待确认的连接清单。
    pub fn load_external_connection_import(&mut self, path: &std::path::Path) {
        match crate::util::external_connections::parse_external(path) {
            Ok(bundle) => {
                let selected = bundle.connections.iter().map(|c| c.id.clone()).collect();
                let count = bundle.connections.len();
                self.conn_io.dialog = Some(ConnectionIo {
                    mode: ConnIoMode::Import,
                    selected,
                    bundle: Some(bundle),
                    error: None,
                    passphrase: String::new(),
                });
                self.status = crate::i18n::tr_args(
                    "s0953",
                    &[("path", &(path.display())), ("count", &(count))],
                );
            }
            Err(e) => {
                self.status = e.clone();
                self.toast = Some((e, true));
            }
        }
    }

    pub fn load_connection_import(&mut self, path: &std::path::Path) {
        self.load_connection_import_with_passphrase(path, None);
    }

    pub fn load_connection_import_with_passphrase(
        &mut self,
        path: &std::path::Path,
        passphrase: Option<&str>,
    ) {
        match config::load_connection_bundle(path, passphrase) {
            Ok(bundle) => {
                if bundle.connections.is_empty() {
                    self.toast = Some((crate::i18n::tr("s0063"), true));
                    return;
                }
                let selected = bundle.connections.iter().map(|c| c.id.clone()).collect();
                let count = bundle.connections.len();
                self.conn_io.dialog = Some(ConnectionIo {
                    mode: ConnIoMode::Import,
                    selected,
                    bundle: Some(bundle),
                    error: None,
                    passphrase: String::new(),
                });
                self.conn_io.pending_import_passphrase = None;
                self.status = crate::i18n::tr_args("s0954", &[("count", &(count))]);
            }
            Err(e) if e.contains(&crate::i18n::tr("s0064")) => {
                self.conn_io.pending_import_passphrase = Some(path.to_path_buf());
                self.status = crate::i18n::tr("s0065");
            }
            Err(e) => {
                if e.contains(&crate::i18n::tr("s0066")) {
                    // Keep the prompt open so the user can retry with the right passphrase.
                    self.status = e.clone();
                    self.toast = Some((e, true));
                } else {
                    self.conn_io.pending_import_passphrase = None;
                    self.conn_io.import_passphrase.clear();
                    self.status = e.clone();
                    self.toast = Some((e, true));
                }
            }
        }
    }

    pub fn export_connection_file(&mut self, path: &std::path::Path) {
        let Some(io) = self.conn_io.dialog.clone() else {
            return;
        };
        if io.mode != ConnIoMode::Export {
            return;
        }
        let conns: Vec<ConnectionProfile> = self
            .config
            .connections
            .iter()
            .filter(|c| io.selected.contains(&c.id))
            .cloned()
            .collect();
        if conns.is_empty() {
            self.toast = Some((crate::i18n::tr("s0067"), true));
            return;
        }
        let encrypted = !io.passphrase.trim().is_empty();
        let result = if encrypted {
            config::export_connections_encrypted(
                path,
                &conns,
                &self.config.groups,
                io.passphrase.trim(),
            )
        } else {
            config::export_connections(path, &conns, &self.config.groups)
        };
        match result {
            Ok(count) => {
                let msg = if encrypted {
                    crate::i18n::tr_args(
                        "s0956",
                        &[("count", &(count)), ("path", &(path.display()))],
                    )
                } else {
                    crate::i18n::tr_args(
                        "s0955",
                        &[("count", &(count)), ("path", &(path.display()))],
                    )
                };
                self.status = msg.clone();
                self.toast = Some((msg, false));
                self.conn_io.dialog = None;
            }
            Err(e) => {
                let msg = crate::i18n::tr_args("s0999", &[("e", &(e))]);
                self.status = msg.clone();
                self.toast = Some((msg, true));
            }
        }
    }

    /// Merge the selected connections: same id replaces the existing profile, new ids are added.
    pub fn apply_connection_import(&mut self) {
        let Some(io) = self.conn_io.dialog.clone() else {
            return;
        };
        if io.mode != ConnIoMode::Import {
            return;
        }
        let Some(bundle) = io.bundle else { return };
        let mut added = 0;
        let mut updated = 0;
        for conn in bundle.connections {
            if !io.selected.contains(&conn.id) {
                continue;
            }
            if self.connected.contains(&conn.id) {
                self.disconnect_profile(&conn.id);
            }
            if let Some(existing) = self.config.connections.iter_mut().find(|c| c.id == conn.id) {
                *existing = conn;
                updated += 1;
            } else {
                self.config.connections.push(conn);
                added += 1;
            }
        }
        for group in bundle.groups {
            let mut prefix = Vec::new();
            for part in group {
                prefix.push(part);
                if !self.config.groups.contains(&prefix) {
                    self.config.groups.push(prefix.clone());
                }
            }
        }
        self.config.groups.sort();
        self.config.groups.dedup();
        self.rebuild_tree();
        self.persist();
        self.conn_io.dialog = None;
        let msg = crate::i18n::tr_args("s0957", &[("added", &(added)), ("updated", &(updated))]);
        self.status = msg.clone();
        self.toast = Some((msg, false));
    }

    pub fn begin_export_sql(&mut self, node: &DbNode) {
        let tables = collect_table_nodes(node);
        // A schema/catalog whose children were never expanded has no table list yet;
        // load it in the background and fill the dialog when `objects` returns.
        let loading = tables.is_empty()
            && matches!(node.kind, NodeKind::Catalog | NodeKind::Schema)
            && !node.children_loaded;
        let selected = tables.iter().map(|(name, _)| name.clone()).collect();
        self.transfer.export = Some(ExportSqlDialog {
            conn_id: node.conn_id.clone(),
            catalog: node.catalog.clone(),
            schema: node.schema.clone(),
            parent_id: node.id.clone(),
            tables,
            selected,
            include_schema: true,
            include_data: true,
            format: ExportFormat::Sql,
            gzip: false,
            insert_batch: 100,
            loading,
        });
        if loading {
            self.ensure_node_loaded(&node.id);
        }
    }

    pub fn send_export_sql(&mut self, file: String) {
        let Some(dialog) = self.transfer.export.clone() else {
            return;
        };
        if !dialog.include_schema && !dialog.include_data {
            self.toast = Some((crate::i18n::tr("s0069"), true));
            return;
        }
        let mut tables = Vec::new();
        let mut types = Vec::new();
        for (name, object_type) in &dialog.tables {
            if dialog.selected.contains(name) {
                tables.push(name.clone());
                types.push(object_type.clone());
            }
        }
        if tables.is_empty() {
            self.toast = Some((crate::i18n::tr("s0070"), true));
            return;
        }
        let count = tables.len();
        let cmd = match dialog.format {
            ExportFormat::Sql => "export_sql",
            ExportFormat::Csv => "export_csv",
        };
        self.transfer.export = None;
        self.send(
            cmd,
            json!({
                "session": dialog.conn_id,
                "catalog": dialog.catalog,
                "schema": dialog.schema,
                "tables": tables,
                "types": types,
                "includeSchema": dialog.include_schema,
                "includeData": dialog.include_data,
                "gzip": dialog.gzip,
                "batchSize": dialog.insert_batch,
                "file": file,
                "timeout": self.config.settings.query_timeout,
            }),
            PendingAction::ExportSql(dialog.conn_id.clone()),
        );
        self.status = crate::i18n::tr_args("s0958", &[("count", &(count))]);
    }

    pub fn begin_execute_file(&mut self) {
        let Some(conn_id) = self.active_conn_id() else {
            self.toast = Some((crate::i18n::tr("s0071"), true));
            return;
        };
        if !self.connected.contains(&conn_id) {
            self.toast = Some((crate::i18n::tr("s0020"), true));
            return;
        }
        self.execute_file_pending = true;
    }

    pub fn send_execute_file(&mut self, file: std::path::PathBuf) {
        let Some(conn_id) = self.active_conn_id() else {
            return;
        };
        if let Some(profile) = self.config.connections.iter().find(|c| c.id == conn_id)
            && profile.read_only
        {
            self.toast = Some((crate::i18n::tr("s0072"), true));
            return;
        }
        self.confirm_sql_file = Some((conn_id, file.to_string_lossy().into_owned()));
    }

    pub fn dispatch_execute_file(&mut self, conn_id: String, file: String) {
        self.send(
            "execute_file",
            json!({
                "session": conn_id,
                "file": file,
                "timeout": self.config.settings.query_timeout,
                "stopOnError": true,
            }),
            PendingAction::ExecuteFile(conn_id),
        );
        self.status = crate::i18n::tr("s0073");
    }

    pub fn begin_import(&mut self, node: Option<&DbNode>) {
        let conn_id = node
            .map(|n| n.conn_id.clone())
            .or_else(|| self.active_conn_id());
        let Some(conn_id) = conn_id else {
            self.toast = Some((crate::i18n::tr("s0071"), true));
            return;
        };
        if !self.connected.contains(&conn_id) {
            self.toast = Some((crate::i18n::tr("s0020"), true));
            return;
        }
        let (catalog, schema, table) = match node {
            Some(n) => (n.catalog.clone(), n.schema.clone(), n.name.clone()),
            None => (None, None, String::new()),
        };
        self.transfer.import = Some(ImportDialog {
            conn_id: conn_id.clone(),
            catalog: catalog.clone(),
            schema: schema.clone(),
            table: table.clone(),
            target_columns: Vec::new(),
            source: None,
            has_header: true,
            sheet: String::new(),
            empty_as_null: true,
            mapping: Vec::new(),
            mapping_touched: false,
            batch_size: 500,
            stop_on_error: true,
            stage: ImportStage::Configure,
            sent_rows: 0,
            inserted: 0,
            failed: 0,
            errors: Vec::new(),
            cancel_requested: false,
            message: String::new(),
        });
        if !table.is_empty() {
            self.send(
                "columns",
                json!({ "session": conn_id, "catalog": catalog, "schema": schema, "table": table }),
                PendingAction::ImportColumns,
            );
        }
    }

    pub fn load_import_file(&mut self, path: &std::path::Path) {
        let (has_header, sheet) = self
            .transfer
            .import
            .as_ref()
            .map(|d| (d.has_header, d.sheet.clone()))
            .unwrap_or((true, String::new()));
        match ImportSource::load(
            path,
            has_header,
            if sheet.is_empty() { None } else { Some(&sheet) },
        ) {
            Ok(source) => {
                if let Some(dlg) = self.transfer.import.as_mut() {
                    dlg.sheet = source.sheet.clone();
                    dlg.mapping = vec![usize::MAX; source.headers.len()];
                    dlg.mapping_touched = false;
                    dlg.source = Some(source);
                    auto_map_import(dlg);
                    dlg.message = String::new();
                    dlg.errors.clear();
                }
            }
            Err(e) => self.toast = Some((e, true)),
        }
    }

    pub fn reload_import_file(&mut self) {
        let Some(path) = self
            .transfer
            .import
            .as_ref()
            .and_then(|d| d.source.as_ref())
            .map(|s| s.path.clone())
        else {
            return;
        };
        self.load_import_file(std::path::Path::new(&path));
    }

    pub fn start_import(&mut self) {
        let Some(dlg) = self.transfer.import.as_ref() else {
            return;
        };
        if dlg.table.trim().is_empty() {
            self.toast = Some((crate::i18n::tr("s0074"), true));
            return;
        }
        if dlg.source.is_none() {
            self.toast = Some((crate::i18n::tr("s0075"), true));
            return;
        }
        if !dlg.mapping.iter().any(|&m| m != usize::MAX) {
            self.toast = Some((crate::i18n::tr("s0076"), true));
            return;
        }
        if let Some(dlg) = self.transfer.import.as_mut() {
            dlg.stage = ImportStage::Running;
            dlg.sent_rows = 0;
            dlg.inserted = 0;
            dlg.failed = 0;
            dlg.errors.clear();
            dlg.cancel_requested = false;
            dlg.message = crate::i18n::tr("s0077");
        }
        self.send_import_batch();
    }

    /// Sends the next batch of mapped rows to the JDBC bridge.
    pub fn send_import_batch(&mut self) {
        let Some(dlg) = self.transfer.import.as_mut() else {
            return;
        };
        if dlg.stage != ImportStage::Running {
            return;
        }
        if dlg.cancel_requested || dlg.source.as_ref().is_none_or(|s| s.is_done()) {
            dlg.stage = ImportStage::Done;
            dlg.message = if dlg.cancel_requested {
                crate::i18n::tr("s0078")
            } else {
                crate::i18n::tr_args("s0844", &[("arg0", &dlg.inserted), ("arg1", &dlg.failed)])
            };
            self.status = dlg.message.clone();
            return;
        }
        let batch_size = dlg.batch_size.clamp(1, 5000);
        let raw = match dlg.source.as_mut().unwrap().next_batch(batch_size) {
            Ok(rows) => rows,
            Err(e) => {
                // A broken CSV row stops the run explicitly instead of looking like a
                // completed import.
                dlg.stage = ImportStage::Done;
                dlg.message = crate::i18n::tr_args(
                    "s0959",
                    &[
                        ("arg0", &(dlg.inserted)),
                        ("arg1", &(dlg.failed)),
                        ("e", &(e)),
                    ],
                );
                let msg = dlg.message.clone();
                self.status = msg.clone();
                self.toast = Some((msg, true));
                return;
            }
        };
        if raw.is_empty() {
            dlg.stage = ImportStage::Done;
            dlg.message =
                crate::i18n::tr_args("s0844", &[("arg0", &dlg.inserted), ("arg1", &dlg.failed)]);
            self.status = dlg.message.clone();
            return;
        }
        let mapping = dlg.mapping.clone();
        let empty_as_null = dlg.empty_as_null;
        let headers = dlg
            .source
            .as_ref()
            .map(|s| s.headers.clone())
            .unwrap_or_default();
        let columns: Vec<String> = mapping
            .iter()
            .enumerate()
            .filter_map(|(src, &dst)| {
                if dst == usize::MAX {
                    return None;
                }
                dlg.target_columns
                    .get(dst)
                    .map(|c| c.name.clone())
                    .or_else(|| headers.get(src).cloned())
            })
            .collect();
        let rows: Vec<Vec<Option<String>>> = raw
            .iter()
            .map(|r| {
                mapping
                    .iter()
                    .enumerate()
                    .filter_map(|(src, &dst)| {
                        if dst == usize::MAX {
                            return None;
                        }
                        let value = r.get(src).and_then(|v| v.clone());
                        Some(if empty_as_null {
                            value.filter(|s| !s.is_empty())
                        } else {
                            value
                        })
                    })
                    .collect()
            })
            .collect();
        let params = json!({
            "session": dlg.conn_id,
            "catalog": dlg.catalog,
            "schema": dlg.schema,
            "table": dlg.table,
            "columns": columns,
            "rows": rows,
            "batchSize": batch_size,
            "stopOnError": dlg.stop_on_error,
        });
        dlg.sent_rows += rows.len();
        self.status =
            crate::i18n::tr_args("s0850", &[("arg0", &dlg.table), ("arg1", &dlg.sent_rows)]);
        if !self.send("import_rows", params, PendingAction::ImportBatch) {
            // No response will ever arrive for this batch, so the wizard must not stay
            // in `Running` with no way to close it.
            self.abort_import(&crate::i18n::tr("s0079"));
        }
    }

    /// Ends a running import when no response can arrive any more (bridge restart, send
    /// failure). Without this the wizard stays in `Running` forever.
    pub fn abort_import(&mut self, reason: &str) {
        let Some(dlg) = self.transfer.import.as_mut() else {
            return;
        };
        if dlg.stage != ImportStage::Running {
            return;
        }
        dlg.stage = ImportStage::Done;
        dlg.cancel_requested = true;
        dlg.message = crate::i18n::tr_args(
            "s0960",
            &[
                ("arg0", &(dlg.inserted)),
                ("arg1", &(dlg.failed)),
                ("reason", &(reason)),
            ],
        );
        let msg = dlg.message.clone();
        self.status = msg.clone();
        self.toast = Some((msg, true));
    }

    pub fn handle_import_columns(&mut self, data: &Value) {
        let cols: Vec<ColumnInfo> = parse_list(data);
        let Some(dlg) = self.transfer.import.as_mut() else {
            return;
        };
        dlg.target_columns = cols;
        if !dlg.mapping_touched {
            auto_map_import(dlg);
            return;
        }
        // A late `columns` response must not wipe a mapping the user picked by hand; only
        // drop the slots that no longer exist so no out-of-range index is ever sent.
        let len = dlg.target_columns.len();
        for slot in dlg.mapping.iter_mut() {
            if *slot != usize::MAX && *slot >= len {
                *slot = usize::MAX;
            }
        }
    }
}
