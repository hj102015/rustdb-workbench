use cpui::{IconName, IconSource, Ui};

use crate::app::Workbench;
use crate::db_icons;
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
    ObjectDdl(DbNode),
    BatchConnect(Vec<String>),
    BatchDisconnect(Vec<String>),
    MoveGroup(String),
    Activate(DbNode),
    ExpandNode(String),
    RefreshNode(String),
}

pub fn render(wb: &mut Workbench, ui: &mut Ui<'_>) {
    ui.tabs(
        &mut wb.sidebar_tab,
        &[(0, crate::i18n::tr("s0629")), (1, crate::i18n::tr("s0630"))],
    );
    if wb.sidebar_tab == 1 {
        render_sql_library(wb, ui);
        return;
    }
    ui.column().w_fill().h_fill().children(|ui| {
        ui.row().w_fill().gap(6).px(8).py(6).children(|ui| {
            ui.text_input(&mut wb.tree_search)
                .placeholder(crate::i18n::tr("s0631"));
        });
        ui.row().w_fill().gap(6).px(8).py(2).children(|ui| {
            ui.text(crate::i18n::tr("s0629")).text_sm().muted();
            ui.spacer();
            if ui
                .button(crate::i18n::tr("s0246"))
                .icon(IconName::FolderPlus)
                .ghost()
                .small()
                .clicked()
            {
                wb.group_dialog = Some(crate::app::GroupDialog {
                    mode: crate::app::GroupDialogMode::Create,
                    path: String::new(),
                    original: Vec::new(),
                });
                ui.open_dialog("group");
            }
            if ui
                .button(crate::i18n::tr("s0191"))
                .icon(IconName::Plus)
                .ghost()
                .small()
                .clicked()
            {
                let selected_group = wb
                    .selected_node
                    .as_deref()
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

        let decor: std::collections::HashMap<String, (IconSource, String)> = wb
            .config
            .connections
            .iter()
            .map(|c| (c.id.clone(), connection_decor(c)))
            .collect();
        let mut actions: Vec<TreeAction> = Vec::new();
        ui.scroll().w_fill().h_fill().children(|ui| {
            let mut selected = wb.selected_node.clone();
            let mut expanded = wb.expanded.clone();
            let mut multi = wb.selected_nodes.clone();
            if !keyword.is_empty() {
                expand_matches(&visible, &keyword, &mut expanded);
            }
            ui.tree(&mut selected)
                .expanded(&mut expanded)
                .selection(&mut multi)
                .children(|tree| {
                    for node in &visible {
                        declare_node(tree, node, &keyword, &decor, &mut actions);
                    }
                });
            wb.selected_node = selected;
            wb.expanded = expanded;
            wb.selected_nodes = multi;
        });

        // 多选连接批量操作 / 移动到分组
        let conn_ids: Vec<String> = wb
            .selected_nodes
            .iter()
            .filter_map(|id| id.strip_prefix("conn:").map(str::to_string))
            .filter(|id| wb.config.connections.iter().any(|c| &c.id == id))
            .collect();
        if conn_ids.len() > 1 {
            ui.row()
                .w_fill()
                .gap(6)
                .px(8)
                .py(3)
                .items_center()
                .children(|ui| {
                    ui.text(crate::i18n::tr_args("s0910", &[("arg0", &conn_ids.len())]))
                        .text_sm();
                    if ui.button(crate::i18n::tr("s0632")).small().clicked() {
                        actions.push(TreeAction::BatchConnect(conn_ids.clone()));
                    }
                    if ui.button(crate::i18n::tr("s0633")).small().clicked() {
                        actions.push(TreeAction::BatchDisconnect(conn_ids.clone()));
                    }
                    if ui.button(crate::i18n::tr("s0634")).small().clicked() {
                        wb.move_group_conn = Some(conn_ids.join(","));
                        wb.move_group_text = wb
                            .group_options()
                            .first()
                            .map(|(_, label)| label.clone())
                            .unwrap_or_default();
                    }
                    if ui.button(crate::i18n::tr("s0635")).small().clicked() {
                        wb.selected_nodes.clear();
                    }
                });
        }
        if let Some(targets) = wb.move_group_conn.clone() {
            ui.row()
                .w_fill()
                .gap(6)
                .px(8)
                .py(3)
                .items_center()
                .children(|ui| {
                    ui.text(crate::i18n::tr("s0246")).text_sm().muted().w(40);
                    ui.text_input(&mut wb.move_group_text)
                        .placeholder(crate::i18n::tr("s0636"))
                        .w_fill();
                    let opts = wb.group_options();
                    let mut chosen: Vec<String> = Vec::new();
                    if ui.select(&mut chosen, &opts).w(90).small().changed() && !chosen.is_empty() {
                        wb.move_group_text = crate::config::join_group_path(&chosen);
                    }
                    if ui
                        .button(crate::i18n::tr("s0637"))
                        .primary()
                        .small()
                        .clicked()
                    {
                        let group = crate::config::split_group_path(&wb.move_group_text);
                        for id in targets.split(',') {
                            wb.move_connection_to_group(id, group.clone());
                        }
                        wb.move_group_conn = None;
                    }
                    if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                        wb.move_group_conn = None;
                    }
                });
        }

        for id in wb.expanded.clone() {
            let Some(node) = find_node(&wb.nodes, &id) else {
                continue;
            };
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
                    if let Some(profile) =
                        wb.config.connections.iter().find(|c| c.id == id).cloned()
                    {
                        wb.connect_profile(&profile);
                    }
                }
                TreeAction::Disconnect(id) => wb.disconnect_profile(&id),
                TreeAction::Delete(id) => wb.delete_connection_id = Some(id),
                TreeAction::Edit(id) => {
                    if let Some(profile) =
                        wb.config.connections.iter().find(|c| c.id == id).cloned()
                    {
                        wb.begin_connection_dialog(profile, false);
                        ui.open_dialog("connection");
                    }
                }
                TreeAction::OpenData(node) => wb.open_data_tab(&node),
                TreeAction::OpenStructure(node) => wb.open_structure_tab(&node),
                TreeAction::NewQuery(conn_id) => wb.open_sql_tab(Some(conn_id), String::new()),
                TreeAction::Refresh(conn_id) => {
                    wb.disconnect_profile(&conn_id);
                    if let Some(profile) = wb
                        .config
                        .connections
                        .iter()
                        .find(|c| c.id == conn_id)
                        .cloned()
                    {
                        wb.connect_profile(&profile);
                    }
                }
                TreeAction::NewGroup(parent) => {
                    wb.group_dialog = Some(crate::app::GroupDialog {
                        mode: crate::app::GroupDialogMode::Create,
                        path: if parent.is_empty() {
                            String::new()
                        } else {
                            format!("{} / ", crate::config::join_group_path(&parent))
                        },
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
                        if !wb.connected.contains(&node.conn_id)
                            && let Some(profile) = wb
                                .config
                                .connections
                                .iter()
                                .find(|c| c.id == node.conn_id)
                                .cloned()
                        {
                            wb.connect_profile(&profile);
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
                TreeAction::BatchConnect(ids) => {
                    for id in ids {
                        if let Some(profile) =
                            wb.config.connections.iter().find(|c| c.id == id).cloned()
                        {
                            wb.connect_profile(&profile);
                        }
                    }
                }
                TreeAction::BatchDisconnect(ids) => {
                    for id in ids {
                        wb.disconnect_profile(&id);
                    }
                }
                TreeAction::MoveGroup(id) => {
                    wb.move_group_conn = Some(id);
                    wb.move_group_text = wb
                        .group_options()
                        .first()
                        .map(|(_, label)| label.clone())
                        .unwrap_or_default();
                }
                TreeAction::ObjectDdl(node) => {
                    wb.object_ddl = Some(crate::model::ObjectDdlDialog {
                        conn_id: node.conn_id.clone(),
                        catalog: node.catalog.clone(),
                        schema: node.schema.clone(),
                        kind_idx: 0,
                        name: String::new(),
                        mode: 0,
                        trigger_action_idx: 0,
                    });
                    ui.open_dialog("object-ddl");
                }
                TreeAction::EditSource(node) => {
                    wb.open_source_tab(&node);
                    if let Some(tab) = wb.tabs.iter().find(|t| {
                        matches!(&t.kind, crate::model::TabKind::Source(s)
                            if s.conn_id == node.conn_id && s.name == node.name)
                    }) {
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

fn connection_decor(c: &crate::config::ConnectionProfile) -> (IconSource, String) {
    let remark = if c.remark.trim().is_empty() {
        String::new()
    } else {
        format!(
            " · {}",
            c.remark.trim().chars().take(24).collect::<String>()
        )
    };
    // 颜色标签以徽标右下角圆点呈现，不再叠加 emoji 圆点，避免与徽标、备注拥挤。
    (db_icons::icon_for_profile_colored(c), remark)
}

fn declare_node(
    tree: &mut cpui::TreeUi<'_, '_, String>,
    node: &DbNode,
    keyword: &str,
    decor: &std::collections::HashMap<String, (IconSource, String)>,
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
    let icon = if node.kind == NodeKind::Connection {
        decor
            .get(&node.conn_id)
            .map(|(ic, _)| ic.clone())
            .unwrap_or_else(|| IconSource::Bitmap(db_icons::generic_bitmap().clone()))
    } else {
        IconSource::Named(icon_for(node))
    };
    let value = node.id.clone();
    let label = if node.kind == NodeKind::Connection {
        format!(
            "{}{}",
            node.label,
            decor
                .get(&node.conn_id)
                .map(|(_, text)| text.as_str())
                .unwrap_or("")
        )
    } else {
        node.label.clone()
    };
    // Declare lazy-loading nodes as branches even before their children arrive,
    // otherwise CPUI renders them as leaves with no arrow to expand.
    let resp = if is_branch(node.kind) {
        tree.item(value.clone(), label).icon(icon).children(|tree| {
            for child in children {
                declare_node(tree, child, keyword, decor, actions);
            }
        })
    } else {
        tree.item(value.clone(), label).icon(icon).show()
    };
    if resp.submitted() {
        actions.push(TreeAction::Activate(node.clone()));
    }

    let ui = tree.ui();
    ui.context_menu(&resp).children(|ui| match node.kind {
        NodeKind::Group => {
            let path = node_group_path(node);
            if ui
                .menu_item(crate::i18n::tr("s0638"))
                .icon(IconName::FolderPlus)
                .clicked()
            {
                actions.push(TreeAction::NewGroup(path.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0639"))
                .icon(IconName::Plus)
                .clicked()
            {
                actions.push(TreeAction::NewConnection(path.clone()));
            }
            ui.menu_separator();
            if ui
                .menu_item(crate::i18n::tr("s0640"))
                .icon(IconName::Edit)
                .clicked()
            {
                actions.push(TreeAction::RenameGroup(path.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0641"))
                .icon(IconName::Trash)
                .danger()
                .clicked()
            {
                actions.push(TreeAction::DeleteGroup(path));
            }
        }
        NodeKind::Connection => {
            let conn_id = node.conn_id.clone();
            if ui
                .menu_item(crate::i18n::tr("s0191"))
                .icon(IconName::Plug)
                .clicked()
            {
                actions.push(TreeAction::Connect(conn_id.clone()));
            }
            if ui.menu_item(crate::i18n::tr("s0642")).clicked() {
                actions.push(TreeAction::Disconnect(conn_id.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0259"))
                .icon(IconName::FileCode)
                .clicked()
            {
                actions.push(TreeAction::NewQuery(conn_id.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0643"))
                .icon(IconName::Plus)
                .clicked()
            {
                actions.push(TreeAction::ObjectDdl(node.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0323"))
                .icon(IconName::Refresh)
                .clicked()
            {
                actions.push(TreeAction::Refresh(conn_id.clone()));
            }
            ui.menu_separator();
            if ui
                .menu_item(crate::i18n::tr("s0644"))
                .icon(IconName::Edit)
                .clicked()
            {
                actions.push(TreeAction::Edit(conn_id.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0634"))
                .icon(IconName::Folder)
                .clicked()
            {
                actions.push(TreeAction::MoveGroup(conn_id.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0645"))
                .icon(IconName::Trash)
                .danger()
                .clicked()
            {
                actions.push(TreeAction::Delete(conn_id.clone()));
            }
        }
        NodeKind::Table | NodeKind::View => {
            let n = node.clone();
            if ui
                .menu_item(crate::i18n::tr("s0449"))
                .icon(IconName::Table)
                .clicked()
            {
                actions.push(TreeAction::OpenData(n.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0532"))
                .icon(IconName::Layers)
                .clicked()
            {
                actions.push(TreeAction::OpenStructure(n.clone()));
            }
            if n.kind == NodeKind::Table
                && ui
                    .menu_item(crate::i18n::tr("s0646"))
                    .icon(IconName::Download)
                    .clicked()
            {
                actions.push(TreeAction::ImportData(n.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0647"))
                .icon(IconName::Save)
                .clicked()
            {
                actions.push(TreeAction::ExportSql(n.clone()));
            }
            ui.menu_separator();
            if ui
                .menu_item(if n.kind == NodeKind::View {
                    crate::i18n::tr("s0534")
                } else {
                    crate::i18n::tr("s0535")
                })
                .icon(IconName::Trash)
                .danger()
                .clicked()
            {
                actions.push(TreeAction::DropTable(n));
            }
        }
        NodeKind::Routine => {
            let n = node.clone();
            if ui
                .menu_item(crate::i18n::tr("s0648"))
                .icon(IconName::Code)
                .clicked()
            {
                actions.push(TreeAction::ViewSource(n.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0649"))
                .icon(IconName::Wrench)
                .clicked()
            {
                actions.push(TreeAction::EditSource(n.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0650"))
                .icon(IconName::Trash)
                .clicked()
            {
                actions.push(TreeAction::ObjectDdl(n));
            }
        }
        NodeKind::Catalog | NodeKind::Schema => {
            if ui
                .menu_item(crate::i18n::tr("s0651"))
                .icon(IconName::Table)
                .clicked()
            {
                actions.push(TreeAction::BrowseObjects(node.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0652"))
                .icon(IconName::Layers)
                .clicked()
            {
                actions.push(TreeAction::ErDiagram(node.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0653"))
                .icon(IconName::ChevronRight)
                .clicked()
            {
                actions.push(TreeAction::ExpandNode(node.id.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0654"))
                .icon(IconName::Plus)
                .clicked()
            {
                actions.push(TreeAction::NewTable(node.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0655"))
                .icon(IconName::Plus)
                .clicked()
            {
                actions.push(TreeAction::ObjectDdl(node.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0647"))
                .icon(IconName::Save)
                .clicked()
            {
                actions.push(TreeAction::ExportSql(node.clone()));
            }
            if ui
                .menu_item(crate::i18n::tr("s0323"))
                .icon(IconName::Refresh)
                .clicked()
            {
                actions.push(TreeAction::RefreshNode(node.id.clone()));
            }
        }
        _ => {}
    });
}

/// Temporarily expand every branch that contains a search match without changing saved expansion.
fn expand_matches(
    nodes: &[DbNode],
    keyword: &str,
    expanded: &mut std::collections::BTreeSet<String>,
) {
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

fn render_sql_library(wb: &mut Workbench, ui: &mut Ui<'_>) {
    let dir = wb.config.settings.sql_library_dir.clone();
    let path = std::path::PathBuf::from(&dir);
    if dir.is_empty() || !path.is_dir() {
        wb.sql_library_cache.clear();
    } else {
        let current = wb
            .sql_library_cache
            .first()
            .and_then(|p| p.parent().map(std::path::PathBuf::from))
            .unwrap_or_default();
        if current != path {
            wb.sql_library_cache = crate::util::sql_library::list_sql_files(&path);
        }
    }
    let keyword = wb.sql_library_search.trim().to_ascii_lowercase();
    let files: Vec<std::path::PathBuf> = wb
        .sql_library_cache
        .iter()
        .filter(|p| {
            keyword.is_empty() || p.to_string_lossy().to_ascii_lowercase().contains(&keyword)
        })
        .cloned()
        .collect();

    ui.column().w_fill().h_fill().gap(6).children(|ui| {
        ui.row().w_fill().gap(6).px(8).py(6).children(|ui| {
            ui.text(crate::i18n::tr("s0630")).font_bold();
            ui.spacer();
            if !dir.is_empty()
                && ui
                    .button(crate::i18n::tr("s0323"))
                    .icon(IconName::Refresh)
                    .ghost()
                    .small()
                    .clicked()
            {
                wb.sql_library_cache = crate::util::sql_library::list_sql_files(&path);
            }
        });
        ui.row().w_fill().gap(6).px(8).py(2).children(|ui| {
            ui.text_input(&mut wb.config.settings.sql_library_dir)
                .placeholder(crate::i18n::tr("s0656"))
                .w_fill();
            if ui.button(crate::i18n::tr("s0361")).small().clicked() {
                wb.sql_library_cache = crate::util::sql_library::list_sql_files(
                    std::path::Path::new(&wb.config.settings.sql_library_dir),
                );
                wb.persist();
            }
        });
        ui.row().w_fill().gap(6).px(8).py(2).children(|ui| {
            ui.text_input(&mut wb.sql_library_search)
                .placeholder(crate::i18n::tr("s0657"));
        });
        if dir.is_empty() {
            ui.empty(crate::i18n::tr("s0658"))
                .description(crate::i18n::tr("s0659"));
        } else if !path.is_dir() {
            ui.empty(crate::i18n::tr("s0660"))
                .description(crate::i18n::tr("s0661"));
        } else {
            ui.scroll().w_fill().h_fill().children(|ui| {
                for (i, file) in files.iter().enumerate() {
                    let name = crate::util::sql_library::display_name(&path, file);
                    ui.key(i, |ui| {
                        if ui.button(&name).ghost().small().w_fill().clicked() {
                            match std::fs::read_to_string(file) {
                                Ok(sql) => {
                                    wb.open_sql_tab(wb.active_conn_id(), sql);
                                    wb.status = crate::i18n::tr_args("s0911", &[("arg0", &name)]);
                                }
                                Err(e) => {
                                    wb.toast = Some((
                                        crate::i18n::tr_args(
                                            "s0980",
                                            &[("name", &(name)), ("e", &(e))],
                                        ),
                                        true,
                                    ))
                                }
                            }
                        }
                    });
                }
                if files.is_empty() {
                    ui.text(crate::i18n::tr("s0662")).text_sm().muted();
                }
            });
        }
    });
}

fn icon_for(node: &DbNode) -> IconName {
    match node.kind {
        // 用户分组用“多层文件夹”，避免和单层目录（数据库）混淆。
        NodeKind::Group => IconName::Folders,
        NodeKind::Connection => IconName::Server,
        NodeKind::Catalog => IconName::Database,
        NodeKind::Schema => IconName::Layers,
        NodeKind::Table => IconName::Table,
        NodeKind::View => IconName::Eye,
        NodeKind::Routine => match node.object_type.as_str() {
            "FUNCTION" => IconName::Braces,
            "TRIGGER" => IconName::Zap,
            _ => IconName::Code,
        },
        NodeKind::Placeholder => IconName::Info,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(kind: NodeKind, object_type: &str) -> DbNode {
        DbNode {
            id: "n".into(),
            label: "n".into(),
            kind,
            conn_id: "test".into(),
            catalog: None,
            schema: None,
            name: "n".into(),
            object_type: object_type.into(),
            children_loaded: false,
            children: Vec::new(),
        }
    }

    #[test]
    fn icons_distinguish_node_kinds() {
        let group = icon_for(&node(NodeKind::Group, ""));
        let catalog = icon_for(&node(NodeKind::Catalog, ""));
        let schema = icon_for(&node(NodeKind::Schema, ""));
        let table = icon_for(&node(NodeKind::Table, "TABLE"));
        let view = icon_for(&node(NodeKind::View, "VIEW"));
        let routine = icon_for(&node(NodeKind::Routine, "PROCEDURE"));

        assert_eq!(group, IconName::Folders);
        assert_eq!(catalog, IconName::Database);
        let kinds = [group, catalog, schema, table, view, routine];
        for (i, a) in kinds.iter().enumerate() {
            for b in &kinds[i + 1..] {
                assert_ne!(a, b, "每个节点类型都应有独立图标");
            }
        }

        // 例程内部仍按对象类型细分。
        assert_eq!(
            icon_for(&node(NodeKind::Routine, "FUNCTION")),
            IconName::Braces
        );
        assert_eq!(icon_for(&node(NodeKind::Routine, "TRIGGER")), IconName::Zap);
    }
}
