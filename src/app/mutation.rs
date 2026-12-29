//! 结构变更：建表 / 改表 / 删表、写入保护的 SQL 生成与派发。

use super::*;

use serde_json::json;

use crate::model::{ColumnEditor, DbNode, MutationContext, NodeKind, PendingAction, TabKind};
use crate::util;

impl Workbench {
    /// Dialect of a connection: the live product name when connected, else the preset label.
    pub fn dialect_of(&self, conn_id: &str) -> crate::dialect::Dialect {
        self.conn_product
            .get(conn_id)
            .map(|p| crate::dialect::dialect_for_product(p))
            .or_else(|| {
                self.config
                    .connections
                    .iter()
                    .find(|c| c.id == conn_id)
                    .map(|c| crate::dialect::dialect_for_db_type(&c.db_type))
            })
            .unwrap_or(crate::dialect::Dialect::Generic)
    }

    pub fn is_mysql_like(&self, conn_id: &str) -> bool {
        self.dialect_of(conn_id).uses_mysql_alter()
    }

    /// Requests a schema-changing statement with a confirmation dialog.
    pub fn request_mutation(
        &mut self,
        tab_id: usize,
        conn_id: String,
        sql: String,
        mutation: MutationContext,
    ) {
        if sql.trim().is_empty() {
            self.toast = Some((crate::i18n::tr("s0018"), true));
            return;
        }
        if let Some(profile) = self.config.connections.iter().find(|c| c.id == conn_id)
            && profile.read_only
        {
            self.toast = Some((crate::i18n::tr("s0019"), true));
            return;
        }
        if !self.connected.contains(&conn_id) {
            self.toast = Some((crate::i18n::tr("s0020"), true));
            return;
        }
        self.confirm_sql = Some(PendingSql {
            tab_id,
            conn_id,
            sql,
            explain: false,
            mutation: Some(mutation),
        });
    }

    pub fn begin_create_table(&mut self, parent: &DbNode) {
        let quote = self
            .conn_quote
            .get(&parent.conn_id)
            .cloned()
            .unwrap_or_else(|| "\"".into());
        let dialect = self.dialect_of(&parent.conn_id);
        let columns = vec![ColumnEditor {
            mode: crate::model::ColumnEditMode::Add,
            name: "id".into(),
            type_name: "BIGINT".into(),
            type_idx: 0,
            nullable: false,
            primary_key: true,
            default_value: String::new(),
            remark: String::new(),
        }];
        let sql = util::create_table_sql(
            dialect,
            &parent.catalog,
            &parent.schema,
            "new_table",
            &quote,
            &columns,
        );
        self.create_table_dialog = Some(CreateTableForm {
            conn_id: parent.conn_id.clone(),
            catalog: parent.catalog.clone(),
            schema: parent.schema.clone(),
            parent_id: parent.id.clone(),
            name: "new_table".into(),
            columns,
            sql,
            sql_edited: false,
        });
    }

    pub fn regenerate_create_sql(
        form: &mut CreateTableForm,
        quote: &str,
        dialect: crate::dialect::Dialect,
    ) {
        form.sql = util::create_table_sql(
            dialect,
            &form.catalog,
            &form.schema,
            form.name.trim(),
            quote,
            &form.columns,
        );
        form.sql_edited = false;
    }

    pub fn request_create_table(&mut self, tab_id: usize, form: &CreateTableForm) {
        if form.name.trim().is_empty() {
            self.toast = Some((crate::i18n::tr("s0021"), true));
            return;
        }
        let quote = self
            .conn_quote
            .get(&form.conn_id)
            .cloned()
            .unwrap_or_else(|| "\"".into());
        let sql = if form.sql_edited {
            form.sql.clone()
        } else {
            util::create_table_sql(
                self.dialect_of(&form.conn_id),
                &form.catalog,
                &form.schema,
                form.name.trim(),
                &quote,
                &form.columns,
            )
        };
        let mutation = MutationContext {
            conn_id: form.conn_id.clone(),
            catalog: form.catalog.clone(),
            schema: form.schema.clone(),
            parent_id: form.parent_id.clone(),
            structure_tab_id: None,
            data_tab_id: None,
            close_table: None,
            success_message: crate::i18n::tr_args("s0827", &[("arg0", &form.name.trim())]),
        };
        self.request_mutation(tab_id, form.conn_id.clone(), sql, mutation);
    }

    /// Locates the tree node for a catalog/schema scope, used when a table comes from
    /// the object browser rather than the tree itself.
    pub(super) fn find_parent_for_scope(
        &self,
        conn_id: &str,
        catalog: &Option<String>,
        schema: &Option<String>,
    ) -> Option<String> {
        fn walk(
            nodes: &[DbNode],
            conn_id: &str,
            catalog: &Option<String>,
            schema: &Option<String>,
        ) -> Option<String> {
            for n in nodes {
                if n.conn_id != conn_id {
                    continue;
                }
                let matched = match n.kind {
                    NodeKind::Schema if schema.as_deref() == Some(n.name.as_str()) => {
                        catalog.is_none() || catalog.as_deref() == n.catalog.as_deref()
                    }
                    NodeKind::Catalog => {
                        schema.is_none() && catalog.as_deref() == Some(n.name.as_str())
                    }
                    _ => false,
                };
                if matched {
                    return Some(n.id.clone());
                }
                if let Some(found) = walk(&n.children, conn_id, catalog, schema) {
                    return Some(found);
                }
            }
            None
        }
        walk(&self.nodes, conn_id, catalog, schema)
    }

    pub fn request_delete_table(&mut self, node: &DbNode) {
        let parent_id = self
            .parent_node_id(&node.id)
            .or_else(|| self.find_parent_for_scope(&node.conn_id, &node.catalog, &node.schema))
            .unwrap_or_else(|| format!("conn:{}", node.conn_id));
        let quote = self
            .conn_quote
            .get(&node.conn_id)
            .cloned()
            .unwrap_or_else(|| "\"".into());
        let is_view = node.kind == NodeKind::View
            || node.object_type.eq_ignore_ascii_case("VIEW")
            || node.object_type.eq_ignore_ascii_case("SYSTEM VIEW");
        let verb = if is_view { "DROP VIEW" } else { "DROP TABLE" };
        let sql = format!(
            "{verb} {};",
            util::qualified_ident(
                self.dialect_of(&node.conn_id),
                &node.catalog,
                &node.schema,
                &node.name,
                &quote
            )
        );
        let mutation = MutationContext {
            conn_id: node.conn_id.clone(),
            catalog: node.catalog.clone(),
            schema: node.schema.clone(),
            parent_id,
            structure_tab_id: None,
            data_tab_id: None,
            close_table: Some(node.name.clone()),
            success_message: crate::i18n::tr_args(
                "s0828",
                &[
                    (
                        "arg0",
                        &if is_view {
                            crate::i18n::tr("s0022")
                        } else {
                            crate::i18n::tr("s0023")
                        },
                    ),
                    ("arg1", &node.name),
                ],
            ),
        };
        let tab_id = self.active_tab;
        self.request_mutation(tab_id, node.conn_id.clone(), sql, mutation);
    }

    /// Executes a confirmed schema-changing statement as a single `execute` command.
    pub fn dispatch_mutation(
        &mut self,
        tab_id: usize,
        conn_id: String,
        sql: String,
        mutation: MutationContext,
    ) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
            && let TabKind::Structure(s) = &mut tab.kind
        {
            s.status = crate::i18n::tr("s0024");
        }
        self.send(
            "execute",
            json!({
                "session": conn_id,
                "sql": sql,
                "timeout": self.config.settings.query_timeout,
                // 数据页保存的是一批 DML：整体成功或整体回滚，避免行数复核失败时留下半提交状态。
                "atomic": mutation.data_tab_id.is_some(),
            }),
            PendingAction::SchemaMutation(mutation),
        );
    }

    pub fn send_structure_requests(&mut self, tab_id: usize) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let TabKind::Structure(s) = &tab.kind else {
            return;
        };
        let base = json!({
            "session": s.conn_id, "catalog": s.catalog, "schema": s.schema, "table": s.table
        });
        let mut p = base.clone();
        p["name"] = json!(s.table);
        p["type"] = json!("TABLE");
        self.send(
            "columns",
            base.clone(),
            PendingAction::StructureColumns(tab_id),
        );
        self.send(
            "indexes",
            base.clone(),
            PendingAction::StructureIndexes(tab_id),
        );
        self.send(
            "foreignKeys",
            base.clone(),
            PendingAction::StructureFks(tab_id),
        );
        self.send("ddl", p, PendingAction::StructureDdl(tab_id));
    }
}
