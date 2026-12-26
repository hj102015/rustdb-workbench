use cpui::{IconName, Ui};

use crate::app::Workbench;
use crate::model::{DbNode, NodeKind};

enum TreeAction {
    Connect(String),
    Disconnect(String),
    Delete(String),
    Edit(String),
    OpenData(DbNode),
    OpenStructure(DbNode),
    NewQuery(String),
    Refresh(String),
    NewGroup(Vec<String>),
    RenameGroup(Vec<String>),
    DeleteGroup(Vec<String>),
    NewConnection(Vec<String>),
    NewTable(DbNode),
    DropTable(DbNode),
    ExportSql(DbNode),
    ImportData(DbNode),
    BrowseObjects(DbNode),
    ErDiagram(DbNode),
    ViewSource(DbNode),
    EditSource(DbNode),
    Activate(DbNode),
    ExpandNode(String),
    RefreshNode(String),
}

pub fn render(wb: &mut Workbench, ui: &mut Ui<'_>) {
    ui.column().w_fill().h_fill().children(|ui| {
        ui.row().w_fill().gap(6).px(8).py(6).children(|ui| {
            ui.text_input(&mut wb.tree_search).placeholder("搜索连接 / 表…");
        });
        ui.row().w_fill().gap(6).px(8).py(2).children(|ui| {
            ui.text("对象浏览器").text_sm().muted();
            ui.spacer();
            if ui.button("分组").icon(IconName::FolderPlus).ghost().small().clicked() {
                wb.group_dialog = Some(crate::app::GroupDialog {
                    mode: crate::app::GroupDialogMode::Create,
                    path: String::new(),
                    original: Vec::new(),
                });
                ui.open_dialog("group");
            }
            if ui.button("连接").icon(IconName::Plus).ghost().small().clicked() {
                let selected_group = wb.selected_node.as_deref()
                    .and_then(|id| find_node(&wb.nodes, id))
                    .filter(|n| n.kind == NodeKind::Group)
                    .map(node_group_path)
                    .unwrap_or_default();
                wb.begin_new_connection(selected_group);
                ui.open_dialog("connection");
            }
        });

        let keyword = wb.tree_search.trim().to_ascii_lowercase();
        let visible: Vec<DbNode> = wb
            .nodes
            .iter()
            .filter(|n| keyword.is_empty() || subtree_matches(n, &keyword))
            .cloned()
            .collect();

        let mut actions: Vec<TreeAction> = Vec::new();
        ui.scroll().w_fill().h_fill().children(|ui| {
            let mut selected = wb.selected_node.clone();
            let mut expanded = wb.expanded.clone();
            if !keyword.is_empty() {
                expand_matches(&visible, &keyword, &mut expanded);
            }
            ui.tree(&mut selected).expanded(&mut expanded).children(|tree| {
                for node in &visible {
                    declare_node(tree, node, &keyword, &mut actions);
                }
            });
            wb.selected_node = selected;
            wb.expanded = expanded;
        });

        for id in wb.expanded.clone() {
            let Some(node) = find_node(&wb.nodes, &id) else { continue };
            if node.children_loaded {
                continue;
            }
            match node.kind {
                NodeKind::Connection => {
                    if wb.connected.contains(&node.conn_id) {
                        wb.ensure_node_loaded(&id);
                    }
                }
                NodeKind::Catalog | NodeKind::Schema | NodeKind::Routine => {
                    wb.ensure_node_loaded(&id);
                }
                _ => {}
            }
        }

        for action in actions {
            match action {
                TreeAction::Connect(id) => {
                    if let Some(profile) = wb.config.connections.iter().find(|c| c.id == id).cloned() {
                        wb.connect_profile(&profile);
                    }
                }
                TreeAction::Disconnect(id) => wb.disconnect_profile(&id),
                TreeAction::Delete(id) => wb.delete_connection_id = Some(id),
                TreeAction::Edit(id) => {
                    if let Some(profile) = wb.config.connections.iter().find(|c| c.id == id).cloned() {
                        wb.begin_connection_dialog(profile, false);
                        ui.open_dialog("connection");
                    }
                }
                TreeAction::OpenData(node) => wb.open_data_tab(&node),
                TreeAction::OpenStructure(node) => wb.open_structure_tab(&node),
                TreeAction::NewQuery(conn_id) => wb.open_sql_tab(Some(conn_id), String::new()),
                TreeAction::Refresh(conn_id) => {
                    wb.disconnect_profile(&conn_id);
                    if let Some(profile) = wb.config.connections.iter().find(|c| c.id == conn_id).cloned() {
                        wb.connect_profile(&profile);
                    }
                }
                TreeAction::NewGroup(parent) => {
                    wb.group_dialog = Some(crate::app::GroupDialog {
                        mode: crate::app::GroupDialogMode::Create,
                        path: if parent.is_empty() { String::new() } else { format!("{} / ", crate::config::join_group_path(&parent)) },
                        original: Vec::new(),
                    });
                    ui.open_dialog("group");
                }
                TreeAction::RenameGroup(path) => {
                    wb.group_dialog = Some(crate::app::GroupDialog {
                        mode: crate::app::GroupDialogMode::Rename,
                        path: crate::config::join_group_path(&path),
                        original: path,
                    });
                    ui.open_dialog("group");
                }
                TreeAction::DeleteGroup(path) => wb.delete_group_path = Some(path),
                TreeAction::NewConnection(path) => {
                    wb.begin_new_connection(path);
                    ui.open_dialog("connection");
                }
                TreeAction::Activate(node) => match node.kind {
                    NodeKind::Connection => {
                        if !wb.connected.contains(&node.conn_id) {
                            if let Some(profile) = wb.config.connections.iter()
                                .find(|c| c.id == node.conn_id).cloned()
                            {
                                wb.connect_profile(&profile);
                            }
                        }
                    }
                    NodeKind::Table | NodeKind::View => wb.open_data_tab(&node),
                    NodeKind::Routine => wb.open_source_tab(&node),
                    _ => {}
                },
                TreeAction::ExpandNode(id) => {
                    wb.expanded.insert(id);
                }
                TreeAction::RefreshNode(id) => {
                    wb.refresh_tree_objects(&id);
                }
                TreeAction::NewTable(node) => {
                    wb.begin_create_table(&node);
                    ui.open_dialog("create-table");
                }
                TreeAction::DropTable(node) => {
                    wb.delete_table = Some(node);
                }
                TreeAction::ExportSql(node) => {
                    wb.begin_export_sql(&node);
                }
                TreeAction::ImportData(node) => {
                    wb.begin_import(Some(&node));
                }
                TreeAction::BrowseObjects(node) => {
                    wb.open_object_browser(&node);
                }
                TreeAction::ErDiagram(node) => {
                    wb.open_er_diagram(&node);
                }
                TreeAction::ViewSource(node) => {
                    wb.open_source_tab(&node);
                }
                TreeAction::EditSource(node) => {
                    wb.open_source_tab(&node);
                    if let Some(tab) = wb.tabs.iter()
                        .find(|t| matches!(&t.kind, crate::model::TabKind::Source(s)
                            if s.conn_id == node.conn_id && s.name == node.name))
                    {
                        // Pre-fill the SQL editor once the source response arrives.
                        wb.pending_edit_source = Some((tab.id, node.conn_id.clone()));
                    }
                }
            }
        }
    });
}

fn subtree_matches(node: &DbNode, keyword: &str) -> bool {
    node.label.to_ascii_lowercase().contains(keyword)
        || node.name.to_ascii_lowercase().contains(keyword)
        || node.children.iter().any(|c| subtree_matches(c, keyword))
}

fn find_node<'a>(nodes: &'a [DbNode], id: &str) -> Option<&'a DbNode> {
    for n in nodes {
        if n.id == id {
            return Some(n);
        }
        if let Some(found) = find_node(&n.children, id) {
            return Some(found);
        }
    }
    None
}

fn declare_node(
    tree: &mut cpui::TreeUi<'_, '_, String>,
    node: &DbNode,
    keyword: &str,
    actions: &mut Vec<TreeAction>,
) {
    let matches_self = keyword.is_empty()
        || node.label.to_ascii_lowercase().contains(keyword)
        || node.name.to_ascii_lowercase().contains(keyword);
    let children: Vec<&DbNode> = if keyword.is_empty() {
        node.children.iter().collect()
    } else {
        node.children
            .iter()
            .filter(|c| subtree_matches(c, keyword))
            .collect()
    };
    if !matches_self && children.is_empty() {
        return;
    }
    let icon = icon_for(node.kind);
    let value = node.id.clone();
    let label = node.label.clone();
    // Declare lazy-loading nodes as branches even before their children arrive,
    // otherwise CPUI renders them as leaves with no arrow to expand.
    let resp = if is_branch(node.kind) {
        tree.item(value.clone(), label)
            .icon(icon)
            .children(|tree| {
                for child in children {
                    declare_node(tree, child, keyword, actions);
                }
            })
    } else {
        tree.item(value.clone(), label).icon(icon).show()
    };
    if resp.submitted() {
        actions.push(TreeAction::Activate(node.clone()));
    }

    let ui = tree.ui();
    ui.context_menu(&resp).children(|ui| {
        match node.kind {
            NodeKind::Group => {
                let path = node_group_path(node);
                if ui.menu_item("新建子分组…").icon(IconName::FolderPlus).clicked() {
                    actions.push(TreeAction::NewGroup(path.clone()));
                }
                if ui.menu_item("在此新建连接…").icon(IconName::Plus).clicked() {
                    actions.push(TreeAction::NewConnection(path.clone()));
                }
                ui.menu_separator();
                if ui.menu_item("重命名分组…").icon(IconName::Edit).clicked() {
                    actions.push(TreeAction::RenameGroup(path.clone()));
                }
                if ui.menu_item("删除分组…").icon(IconName::Trash).danger().clicked() {
                    actions.push(TreeAction::DeleteGroup(path));
                }
            }
            NodeKind::Connection => {
                let conn_id = node.conn_id.clone();
                if ui.menu_item("连接").icon(IconName::Plug).clicked() {
                    actions.push(TreeAction::Connect(conn_id.clone()));
                }
                if ui.menu_item("断开连接").clicked() {
                    actions.push(TreeAction::Disconnect(conn_id.clone()));
                }
                if ui.menu_item("新建查询").icon(IconName::FileCode).clicked() {
                    actions.push(TreeAction::NewQuery(conn_id.clone()));
                }
                if ui.menu_item("刷新").icon(IconName::Refresh).clicked() {
                    actions.push(TreeAction::Refresh(conn_id.clone()));
                }
                ui.menu_separator();
                if ui.menu_item("编辑连接…").icon(IconName::Edit).clicked() {
                    actions.push(TreeAction::Edit(conn_id.clone()));
                }
                if ui.menu_item("删除连接").icon(IconName::Trash).danger().clicked() {
                    actions.push(TreeAction::Delete(conn_id.clone()));
                }
            }
            NodeKind::Table | NodeKind::View => {
                let n = node.clone();
                if ui.menu_item("打开数据").icon(IconName::Table).clicked() {
                    actions.push(TreeAction::OpenData(n.clone()));
                }
                if ui.menu_item("查看结构 / DDL").icon(IconName::Layers).clicked() {
                    actions.push(TreeAction::OpenStructure(n.clone()));
                }
                if n.kind == NodeKind::Table {
                    if ui.menu_item("导入 CSV / Excel…").icon(IconName::Download).clicked() {
                        actions.push(TreeAction::ImportData(n.clone()));
                    }
                }
                if ui.menu_item("导出 SQL…").icon(IconName::Save).clicked() {
                    actions.push(TreeAction::ExportSql(n.clone()));
                }
                ui.menu_separator();
                if ui.menu_item(if n.kind == NodeKind::View { "删除视图…" } else { "删除表…" })
                    .icon(IconName::Trash).danger().clicked()
                {
                    actions.push(TreeAction::DropTable(n));
                }
            }
            NodeKind::Routine => {
                let n = node.clone();
                if ui.menu_item("查看源码").icon(IconName::Code).clicked() {
                    actions.push(TreeAction::ViewSource(n.clone()));
                }
                if ui.menu_item("在 SQL 编辑器中编辑").icon(IconName::Wrench).clicked() {
                    actions.push(TreeAction::EditSource(n));
                }
            }
            NodeKind::Catalog | NodeKind::Schema => {
                if ui.menu_item("浏览对象").icon(IconName::Table).clicked() {
                    actions.push(TreeAction::BrowseObjects(node.clone()));
                }
                if ui.menu_item("查看 ER 图…").icon(IconName::Layers).clicked() {
                    actions.push(TreeAction::ErDiagram(node.clone()));
                }
                if ui.menu_item("展开 / 加载对象").icon(IconName::ChevronRight).clicked() {
                    actions.push(TreeAction::ExpandNode(node.id.clone()));
                }
                if ui.menu_item("新建表…").icon(IconName::Plus).clicked() {
                    actions.push(TreeAction::NewTable(node.clone()));
                }
                if ui.menu_item("导出 SQL…").icon(IconName::Save).clicked() {
                    actions.push(TreeAction::ExportSql(node.clone()));
                }
                if ui.menu_item("刷新").icon(IconName::Refresh).clicked() {
                    actions.push(TreeAction::RefreshNode(node.id.clone()));
                }
            }
            _ => {}
        }
    });
}

/// Temporarily expand every branch that contains a search match without changing saved expansion.
fn expand_matches(nodes: &[DbNode], keyword: &str, expanded: &mut std::collections::BTreeSet<String>) {
    for node in nodes {
        if !subtree_matches(node, keyword) {
            continue;
        }
        let has_match = node.label.to_ascii_lowercase().contains(keyword)
            || node.name.to_ascii_lowercase().contains(keyword);
        let mut children_match = false;
        for child in &node.children {
            if subtree_matches(child, keyword) {
                children_match = true;
                expand_matches(std::slice::from_ref(child), keyword, expanded);
            }
        }
        if is_branch(node.kind) && (children_match || (has_match && !node.children.is_empty())) {
            expanded.insert(node.id.clone());
        }
    }
}

fn node_group_path(node: &DbNode) -> Vec<String> {
    node.id
        .strip_prefix("group:")
        .map(|rest| rest.split('/').map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

fn is_branch(kind: NodeKind) -> bool {
    // Tables and views are leaves: their columns / indexes / triggers live in the
    // "结构" tab instead of cluttering the object browser.
    matches!(
        kind,
        NodeKind::Group | NodeKind::Connection | NodeKind::Catalog | NodeKind::Schema
    )
}

fn icon_for(kind: NodeKind) -> IconName {
    match kind {
        NodeKind::Group => IconName::Folder,
        NodeKind::Connection => IconName::Database,
        NodeKind::Catalog => IconName::Folder,
        NodeKind::Schema => IconName::Braces,
        NodeKind::Table => IconName::Table,
        NodeKind::View => IconName::Eye,
        NodeKind::Routine => IconName::Code,
        NodeKind::Placeholder => IconName::Info,
    }
}
