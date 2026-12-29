//! 对象树：节点查找、懒加载、分组结构与重建。

use super::*;

use std::collections::HashMap;

use serde_json::json;

use crate::model::{DbNode, NodeKind, PendingAction};

impl Workbench {
    pub fn parent_node_id(&self, child_id: &str) -> Option<String> {
        fn walk(nodes: &[DbNode], child: &str) -> Option<String> {
            for n in nodes {
                if n.children.iter().any(|c| c.id == child) {
                    return Some(n.id.clone());
                }
                if let Some(found) = walk(&n.children, child) {
                    return Some(found);
                }
            }
            None
        }
        walk(&self.nodes, child_id)
    }

    /// Forces the tree node to reload its children from JDBC metadata.
    pub fn refresh_tree_objects(&mut self, parent_id: &str) {
        if let Some(node) = self.find_node_mut(parent_id) {
            node.children_loaded = false;
            node.children.clear();
        }
        self.ensure_node_loaded(parent_id);
    }

    pub(super) fn loading_node(
        &self,
        parent: &str,
        catalog: Option<String>,
        schema: Option<String>,
        conn_id: String,
    ) -> DbNode {
        DbNode {
            id: format!("{parent}/loading"),
            label: crate::i18n::tr("s0080"),
            kind: NodeKind::Placeholder,
            conn_id,
            catalog,
            schema,
            name: String::new(),
            object_type: String::new(),
            children_loaded: true,
            children: Vec::new(),
        }
    }

    pub fn find_node_for_table(
        &self,
        conn_id: &str,
        catalog: &Option<String>,
        schema: &Option<String>,
        table: &str,
    ) -> Option<DbNode> {
        fn walk(nodes: &[DbNode], pred: &dyn Fn(&DbNode) -> bool) -> Option<DbNode> {
            for n in nodes {
                if pred(n) {
                    return Some(n.clone());
                }
                if let Some(found) = walk(&n.children, pred) {
                    return Some(found);
                }
            }
            None
        }
        walk(&self.nodes, &|n| {
            n.conn_id == conn_id
                && n.name == table
                && n.catalog == *catalog
                && n.schema == *schema
                && matches!(n.kind, NodeKind::Table | NodeKind::View)
        })
    }

    pub(super) fn find_node_mut(&mut self, id: &str) -> Option<&mut DbNode> {
        for n in &mut self.nodes {
            if let Some(found) = n.find_mut(id) {
                return Some(found);
            }
        }
        None
    }

    pub(super) fn find_node_by_catalog(&self, conn_id: &str, catalog: &str) -> Option<String> {
        fn walk(node: &DbNode, conn_id: &str, catalog: &str) -> Option<String> {
            if node.conn_id == conn_id
                && node.catalog.as_deref() == Some(catalog)
                && node.kind == NodeKind::Catalog
            {
                return Some(node.id.clone());
            }
            for c in &node.children {
                if let Some(found) = walk(c, conn_id, catalog) {
                    return Some(found);
                }
            }
            None
        }
        self.nodes.iter().find_map(|n| walk(n, conn_id, catalog))
    }

    /// Expand a tree node, lazily loading its children from JDBC metadata.
    pub fn ensure_node_loaded(&mut self, node_id: &str) {
        let Some(node) = self.find_node_mut(node_id) else {
            return;
        };
        if node.children_loaded {
            return;
        }
        let id = node.id.clone();
        let conn_id = node.conn_id.clone();
        let catalog = node.catalog.clone();
        let schema = node.schema.clone();
        let kind = node.kind;
        let loading = self.loading_node(&id, catalog.clone(), schema.clone(), conn_id.clone());
        match kind {
            NodeKind::Connection => {
                self.send(
                    "catalogs",
                    json!({ "session": conn_id }),
                    PendingAction::Catalogs(conn_id),
                );
            }
            NodeKind::Catalog => {
                if let Some(cat) = catalog.clone() {
                    self.send(
                        "schemas",
                        json!({ "session": conn_id.clone(), "catalog": cat.clone() }),
                        PendingAction::Schemas(conn_id, cat),
                    );
                }
            }
            NodeKind::Schema | NodeKind::Routine => {
                self.send(
                    "objects",
                    json!({ "session": conn_id, "catalog": catalog, "schema": schema,
                            "types": OBJECT_TYPES }),
                    PendingAction::Objects(conn_id, id.clone(), String::new()),
                );
            }
            _ => {}
        }
        if let Some(n) = self.find_node_mut(&id) {
            n.children_loaded = true;
            if n.children.is_empty() {
                n.children.push(loading);
            }
        }
    }

    /// Rebuild the group/connection skeleton of the sidebar tree while keeping
    /// already-loaded database objects (catalogs, schemas, tables) intact.
    pub fn rebuild_tree(&mut self) {
        fn collect_connections(node: DbNode, map: &mut HashMap<String, DbNode>) {
            if node.kind == NodeKind::Connection {
                map.insert(node.conn_id.clone(), node);
            } else {
                for child in node.children {
                    collect_connections(child, map);
                }
            }
        }
        fn ensure_group(children: &mut Vec<DbNode>, path: &[String], prefix: &str) {
            if path.is_empty() {
                return;
            }
            let label = &path[0];
            let id = if prefix.is_empty() {
                format!("group:{}", label)
            } else {
                format!("{prefix}/{label}")
            };
            let pos = match children
                .iter()
                .position(|c| c.kind == NodeKind::Group && c.label == *label)
            {
                Some(pos) => pos,
                None => {
                    children.push(DbNode::group(&id, label));
                    children.len() - 1
                }
            };
            ensure_group(&mut children[pos].children, &path[1..], &id);
        }
        fn insert(children: &mut Vec<DbNode>, path: &[String], node: DbNode, prefix: &str) {
            if path.is_empty() {
                children.push(node);
                return;
            }
            ensure_group(children, path, prefix);
            let label = &path[0];
            let id = if prefix.is_empty() {
                format!("group:{}", label)
            } else {
                format!("{prefix}/{label}")
            };
            let pos = children
                .iter()
                .position(|c| c.kind == NodeKind::Group && c.label == *label)
                .unwrap();
            insert(&mut children[pos].children, &path[1..], node, &id);
        }

        let mut existing = HashMap::new();
        for node in self.nodes.drain(..) {
            collect_connections(node, &mut existing);
        }
        let mut roots: Vec<DbNode> = Vec::new();
        for path in &self.config.groups {
            ensure_group(&mut roots, path, "");
        }
        for conn in &self.config.connections {
            let node = existing
                .remove(&conn.id)
                .unwrap_or_else(|| DbNode::connection(&conn.id, &conn.name));
            insert(&mut roots, &conn.group, node, "");
        }
        sort_tree(&mut roots, &self.config.connections);
        self.nodes = roots;
    }

    /// 按「置顶连接 → 分组 → 普通连接」稳定排序；同一层级内保留原顺序。
    pub fn move_connection_to_group(&mut self, conn_id: &str, group: Vec<String>) -> bool {
        let Some(profile) = self.config.connections.iter_mut().find(|c| c.id == conn_id) else {
            return false;
        };
        profile.group = group;
        self.rebuild_tree();
        self.persist();
        true
    }

    /// All known group paths (explicitly created groups plus connection groups).
    pub fn group_options(&self) -> Vec<(Vec<String>, String)> {
        let mut paths: Vec<Vec<String>> = self.config.groups.clone();
        for conn in &self.config.connections {
            if !conn.group.is_empty() && !paths.contains(&conn.group) {
                paths.push(conn.group.clone());
            }
        }
        paths.sort();
        paths
            .into_iter()
            .map(|p| {
                let label = crate::config::join_group_path(&p);
                (p, label)
            })
            .collect()
    }

    pub fn create_group(&mut self, path: Vec<String>) {
        if path.is_empty() {
            return;
        }
        if !self.config.groups.contains(&path) {
            self.config.groups.push(path);
            self.rebuild_tree();
            self.persist();
        }
    }

    pub fn rename_group(&mut self, from: Vec<String>, to: Vec<String>) {
        if from.is_empty() || from == to {
            return;
        }
        for group in &mut self.config.groups {
            if group.starts_with(&from) {
                let mut rest: Vec<String> = group[from.len()..].to_vec();
                rest.splice(0..0, to.iter().cloned());
                *group = rest;
            }
        }
        self.config.groups.sort();
        self.config.groups.dedup();
        for conn in &mut self.config.connections {
            if conn.group.starts_with(&from) {
                let mut rest: Vec<String> = conn.group[from.len()..].to_vec();
                rest.splice(0..0, to.iter().cloned());
                conn.group = rest;
            }
        }
        self.rebuild_tree();
        self.persist();
    }

    /// Delete a group and its subgroups, moving their connections up to the parent group.
    pub fn delete_group(&mut self, path: Vec<String>) {
        if path.is_empty() {
            return;
        }
        self.config.groups.retain(|g| !g.starts_with(&path));
        for conn in &mut self.config.connections {
            if conn.group.starts_with(&path) {
                conn.group = conn.group[path.len()..].to_vec();
            }
        }
        self.rebuild_tree();
        self.persist();
        self.status = crate::i18n::tr("s0081");
    }
}

/// Maps source columns to target columns by name first, then by position.
pub(super) fn collect_table_nodes(node: &DbNode) -> Vec<(String, String)> {
    pub(super) fn walk(node: &DbNode, out: &mut Vec<(String, String)>) {
        match node.kind {
            NodeKind::Table | NodeKind::View => {
                if !out.iter().any(|(name, _)| name == &node.name) {
                    out.push((node.name.clone(), node.object_type.clone()));
                }
            }
            _ => {
                for child in &node.children {
                    walk(child, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(node, &mut out);
    out
}

/// Finds a table/view node by connection and name, for completion metadata requests.
pub(super) fn find_table_node<'a>(
    nodes: &'a [DbNode],
    conn_id: &str,
    table: &str,
) -> Option<&'a DbNode> {
    for node in nodes {
        if matches!(node.kind, NodeKind::Table | NodeKind::View)
            && node.conn_id == conn_id
            && node.name.eq_ignore_ascii_case(table)
        {
            return Some(node);
        }
        if let Some(found) = find_table_node(&node.children, conn_id, table) {
            return Some(found);
        }
    }
    None
}

/// Stable ordering: pinned connections first, then groups, then regular connections.
fn sort_tree(nodes: &mut [DbNode], profiles: &[crate::config::ConnectionProfile]) {
    let rank = |node: &DbNode| -> u8 {
        match node.kind {
            NodeKind::Connection => {
                let pinned = profiles
                    .iter()
                    .find(|c| c.id == node.conn_id)
                    .is_some_and(|c| c.pinned);
                if pinned { 0 } else { 2 }
            }
            NodeKind::Group => 1,
            _ => 3,
        }
    };
    nodes.sort_by_key(rank);
    for node in nodes.iter_mut() {
        sort_tree(&mut node.children, profiles);
    }
}
