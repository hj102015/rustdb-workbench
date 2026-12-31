use cpui::accesskit::Role;
use cpui::{FileDialog, IconName, IconSource, TableColumn, Ui};
use serde_json::json;

use crate::app::{ConnectionForm, Workbench};
use crate::config::{ConnectionProfile, join_group_path, split_group_path};
use crate::db_icons;

/// Built-in JDBC presets, including domestic (信创) databases.
/// 连接颜色标签；空字符串表示不标记。
pub const CONN_COLORS: &[(&str, &str)] = &[
    ("无", ""),
    ("蓝色", "#2563eb"),
    ("青色", "#0891b2"),
    ("绿色", "#16a34a"),
    ("橙色", "#ea580c"),
    ("红色", "#e11d48"),
    ("紫色", "#7c3aed"),
    ("灰色", "#64748b"),
];

pub const PRESETS: &[(&str, &str, &str)] = &[
    (
        "MySQL 8+",
        "com.mysql.cj.jdbc.Driver",
        "jdbc:mysql://{host}:{port}/{database}?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai",
    ),
    (
        "MySQL 5.x",
        "com.mysql.jdbc.Driver",
        "jdbc:mysql://{host}:{port}/{database}?useUnicode=true&characterEncoding=utf8",
    ),
    (
        "PostgreSQL",
        "org.postgresql.Driver",
        "jdbc:postgresql://{host}:{port}/{database}",
    ),
    (
        "openGauss",
        "org.opengauss.Driver",
        "jdbc:opengauss://{host}:{port}/{database}",
    ),
    (
        "GaussDB",
        "com.huawei.gaussdb.jdbc.Driver",
        "jdbc:gaussdb://{host}:{port}/{database}",
    ),
    (
        "Oracle",
        "oracle.jdbc.OracleDriver",
        "jdbc:oracle:thin:@{host}:{port}:{database}",
    ),
    (
        "SQL Server",
        "com.microsoft.sqlserver.jdbc.SQLServerDriver",
        "jdbc:sqlserver://{host}:{port};databaseName={database};encrypt=false",
    ),
    (
        "达梦 Dameng",
        "dm.jdbc.driver.DmDriver",
        "jdbc:dm://{host}:{port}/{database}",
    ),
    (
        "人大金仓 KingbaseES",
        "com.kingbase8.Driver",
        "jdbc:kingbase8://{host}:{port}/{database}",
    ),
    (
        "神通 Oscar",
        "com.neusoft.solid.driver.Driver",
        "jdbc:oscar://{host}:{port}/{database}",
    ),
    (
        "南大通用 GBase 8s",
        "com.gbase.jdbc.Driver",
        "jdbc:gbasedbt-sqli://{host}:{port}/{database}",
    ),
    (
        "南大通用 GBase 8a",
        "com.gbase.jdbc.Driver",
        "jdbc:gbase://{host}:{port}/{database}",
    ),
    (
        "TiDB",
        "com.mysql.cj.jdbc.Driver",
        "jdbc:mysql://{host}:{port}/{database}",
    ),
    (
        "Apache Doris",
        "com.mysql.cj.jdbc.Driver",
        "jdbc:mysql://{host}:{port}/{database}",
    ),
    (
        "MariaDB",
        "org.mariadb.jdbc.Driver",
        "jdbc:mariadb://{host}:{port}/{database}",
    ),
    (
        "ClickHouse",
        "com.clickhouse.jdbc.ClickHouseDriver",
        "jdbc:ch://{host}:{port}/{database}",
    ),
    (
        "OceanBase",
        "com.alibaba.oceanbase.jdbc.Driver",
        "jdbc:oceanbase://{host}:{port}/{database}",
    ),
    (
        "DB2",
        "com.ibm.db2.jcc.DB2Driver",
        "jdbc:db2://{host}:{port}/{database}",
    ),
    (
        "H2",
        "org.h2.Driver",
        "jdbc:h2:tcp://{host}:{port}/{database}",
    ),
    ("SQLite", "org.sqlite.JDBC", "jdbc:sqlite:{database}"),
    ("自定义 JDBC URL", "", ""),
];

/// Look up a preset by its database-type label.
pub fn preset_by_label(label: &str) -> Option<(usize, &'static str, &'static str)> {
    PRESETS
        .iter()
        .enumerate()
        .find(|(_, (name, _, _))| *name == label)
        .map(|(i, (_, driver, template))| (i, *driver, *template))
}

/// Resolve the database-type label for a JDBC driver class name.
pub fn preset_label_for_driver(driver: &str) -> Option<&'static str> {
    PRESETS
        .iter()
        .find(|(_, class, _)| !class.is_empty() && *class == driver)
        .map(|(label, _, _)| *label)
}

/// Default port shown when switching to a preset in the connection dialog.
pub fn default_port(preset_idx: usize) -> &'static str {
    match PRESETS.get(preset_idx).map(|(label, _, _)| *label) {
        Some("MySQL 8+" | "MySQL 5.x" | "MariaDB" | "OceanBase") => "3306",
        Some("南大通用 GBase 8a") => "5258",
        Some("TiDB") => "4000",
        Some("Apache Doris") => "9030",
        Some("PostgreSQL" | "openGauss" | "人大金仓 KingbaseES") => "5432",
        Some("GaussDB") => "8000",
        Some("Oracle") => "1521",
        Some("SQL Server") => "1433",
        Some("达梦 Dameng") => "5236",
        Some("神通 Oscar") => "2003",
        Some("南大通用 GBase 8s") => "9088",
        Some("ClickHouse") => "8123",
        Some("DB2") => "50000",
        Some("H2") => "9092",
        _ => "",
    }
}

pub fn render(wb: &mut Workbench, ui: &mut Ui<'_>) {
    let i18n_col_s0245 = crate::i18n::tr("s0245");
    let i18n_col_s0246 = crate::i18n::tr("s0246");
    let i18n_col_s0247 = crate::i18n::tr("s0247");
    let i18n_col_s0248 = crate::i18n::tr("s0248");
    let i18n_col_s0249 = crate::i18n::tr("s0249");
    let cols = [
        TableColumn::new("").w(32),
        TableColumn::new(&i18n_col_s0245).w(160),
        TableColumn::new(&i18n_col_s0246).w(140),
        TableColumn::new(&i18n_col_s0247).w(200),
        TableColumn::new("JDBC URL"),
        TableColumn::new(&i18n_col_s0248).w(56),
        TableColumn::new(&i18n_col_s0249).w(80),
    ];
    let items = wb.config.connections.clone();
    let mut selected = None;

    ui.column().w_fill().h_fill().gap(8).p(12).children(|ui| {
        ui.row().w_fill().gap(8).children(|ui| {
            ui.heading(crate::i18n::tr("s0052"));
            ui.spacer();
            if ui
                .button(crate::i18n::tr("s0250"))
                .icon(IconName::FolderPlus)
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
                .button(crate::i18n::tr("s0171"))
                .icon(IconName::Plus)
                .primary()
                .small()
                .clicked()
            {
                wb.begin_new_connection(Vec::new());
                ui.open_dialog("connection");
            }
            if ui
                .button(crate::i18n::tr("s0251"))
                .icon(IconName::Save)
                .small()
                .clicked()
            {
                wb.begin_connection_export();
                ui.open_dialog("conn-io");
            }
            if ui
                .button(crate::i18n::tr("s0252"))
                .icon(IconName::FileOpen)
                .small()
                .clicked()
            {
                wb.begin_connection_import();
            }
            if ui
                .button(crate::i18n::tr("s0253"))
                .icon(IconName::FolderOpen)
                .small()
                .clicked()
            {
                wb.begin_external_connection_import();
            }
        });
        ui.table(&cols, items.len())
            .h_fill()
            .selected(&mut selected)
            .show(|row, i| {
                let c = &items[i];
                row.cell(|ui| {
                    ui.image(db_icons::bitmap_for_profile(c)).size(20, 20);
                });
                row.text(&c.name);
                row.text(join_group_path(&c.group)).muted();
                row.text(&c.driver).mono();
                row.text(&c.url).mono();
                row.text(if c.read_only {
                    crate::i18n::tr("s0254")
                } else {
                    String::new()
                });
                row.text(if wb.connected.contains(&c.id) {
                    crate::i18n::tr("s0255")
                } else {
                    crate::i18n::tr("s0256")
                });
            });
        if let Some(idx) = selected {
            let c = &items[idx];
            ui.row().w_fill().gap(8).children(|ui| {
                if ui
                    .button(crate::i18n::tr("s0191"))
                    .icon(IconName::Plug)
                    .small()
                    .clicked()
                {
                    wb.connect_profile(c);
                }
                if wb.connected.contains(&c.id)
                    && ui.button(crate::i18n::tr("s0257")).small().clicked()
                {
                    wb.disconnect_profile(&c.id);
                }
                if ui
                    .button(crate::i18n::tr("s0258"))
                    .icon(IconName::Plug)
                    .small()
                    .clicked()
                {
                    wb.send(
                        "ping",
                        json!({ "session": c.id, "timeout": 5 }),
                        crate::model::PendingAction::Ping(c.id.clone()),
                    );
                }
                if ui
                    .button(crate::i18n::tr("s0259"))
                    .icon(IconName::FileCode)
                    .small()
                    .clicked()
                {
                    wb.open_sql_tab(Some(c.id.clone()), String::new());
                }
                if ui
                    .button(crate::i18n::tr("s0260"))
                    .icon(IconName::Edit)
                    .small()
                    .clicked()
                {
                    wb.begin_connection_dialog(c.clone(), false);
                    ui.open_dialog("connection");
                }
                if ui
                    .button(crate::i18n::tr("s0261"))
                    .icon(IconName::Trash)
                    .danger()
                    .small()
                    .clicked()
                {
                    wb.delete_connection_id = Some(c.id.clone());
                }
            });
        }
    });
}

/// Extract `{host}` / `{port}` / `{database}` from a JDBC URL using its preset template.
pub fn parse_url_fields(template: &str, url: &str) -> (String, String, String) {
    let mut out = [String::new(), String::new(), String::new()];
    if template.is_empty() {
        return (out[0].clone(), out[1].clone(), out[2].clone());
    }
    let mut t_pos = 0;
    let mut u_pos = 0;
    while t_pos < template.len() {
        let Some(ph_start) = template[t_pos..].find('{') else {
            break;
        };
        let lit = &template[t_pos..t_pos + ph_start];
        let Some(found) = url[u_pos..].find(lit) else {
            break;
        };
        u_pos += found + lit.len();
        let ph_start = t_pos + ph_start;
        let Some(ph_end) = template[ph_start..].find('}').map(|i| ph_start + i + 1) else {
            break;
        };
        let ph = &template[ph_start..ph_end];
        let next_lit_end = template[ph_end..]
            .find('{')
            .map(|i| ph_end + i)
            .unwrap_or(template.len());
        let next_lit = &template[ph_end..next_lit_end];
        let end = if next_lit.is_empty() {
            url.len()
        } else {
            url[u_pos..]
                .find(next_lit)
                .map(|i| u_pos + i)
                .unwrap_or(url.len())
        };
        let idx = match ph {
            "{host}" => 0,
            "{port}" => 1,
            "{database}" => 2,
            _ => {
                t_pos = ph_end;
                continue;
            }
        };
        out[idx] = url[u_pos..end].to_string();
        u_pos = end;
        t_pos = ph_end;
    }
    (out[0].clone(), out[1].clone(), out[2].clone())
}

fn build_url(template: &str, form: &ConnectionForm) -> String {
    template
        .replace("{host}", &form.host)
        .replace("{port}", &form.port)
        .replace("{database}", &form.database)
}

fn form_row(ui: &mut Ui<'_>, label: &str, f: impl FnOnce(&mut Ui<'_>)) {
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text(label).w(96).text_sm().muted();
        f(ui);
    });
}

/// 带徽标图标的下拉选择器：触发按钮与候选项都显示对应数据库图标。
/// 候选项采用单选菜单项（`Role::MenuItem`，选中即关闭菜单）而非复选语义；
/// 选项较多时提供搜索过滤，避免长列表难以定位。
pub fn icon_select<V, F>(
    ui: &mut Ui<'_>,
    selected: &mut V,
    options: &[(V, String)],
    icon_for: F,
    query: &mut String,
    width: Option<f32>,
) -> bool
where
    V: PartialEq + Clone,
    F: Fn(&V) -> IconSource,
{
    let current = options.iter().find(|(v, _)| v == selected);
    let label = current.map(|(_, l)| l.as_str()).unwrap_or("");
    let icon = current
        .map(|(v, _)| icon_for(v))
        .unwrap_or_else(|| IconSource::Bitmap(db_icons::generic_bitmap().clone()));
    let mut trigger = ui
        .button(label)
        .icon(icon)
        .icon_end(IconName::ChevronDown)
        .outline()
        .aria_role(Role::ComboBox)
        .aria_value(label);
    trigger = match width {
        Some(w) => trigger.w(w),
        None => trigger.w_fill(),
    };
    let trigger = trigger.response();
    if trigger.clicked() {
        query.clear();
    }
    let picked = ui.dropdown_menu(&trigger).children(|ui| {
        if options.len() > 8 {
            ui.text_input(query)
                .placeholder(crate::i18n::tr("s1008"))
                .icon(IconName::Search)
                .w_fill();
        } else {
            query.clear();
        }
        let needle = query.trim().to_lowercase();
        let mut found = 0;
        let mut picked = None;
        for (value, label) in options {
            if !needle.is_empty() && !label.to_lowercase().contains(&needle) {
                continue;
            }
            found += 1;
            let mut item = ui.menu_item(label.as_str()).icon(icon_for(value));
            if value == selected {
                item = item.description(crate::i18n::tr("s1009"));
            }
            if item.clicked() {
                picked = Some(value.clone());
            }
        }
        if found == 0 {
            ui.text(crate::i18n::tr("s1010")).text_sm().muted();
        }
        picked
    });
    if let Some(Some(value)) = picked {
        query.clear();
        *selected = value;
        true
    } else {
        false
    }
}

pub fn connection_dialog(wb: &mut Workbench, ui: &mut Ui<'_>) {
    if wb.connection_dialog.is_none() {
        return;
    }
    if ui.dialog_dismissed("connection") {
        wb.connection_dialog = None;
        return;
    }

    let title = if wb.connection_is_new {
        crate::i18n::tr("s0171")
    } else {
        crate::i18n::tr("s0262")
    };
    let preset_labels: Vec<(usize, String)> = PRESETS
        .iter()
        .enumerate()
        .map(|(i, (label, _, _))| (i, (*label).to_string()))
        .collect();
    let group_options = wb.group_options();
    let driver_count = wb.drivers.len();
    let mut ssh_port_text = wb
        .connection_dialog
        .as_ref()
        .map(|p| p.ssh_port.to_string())
        .unwrap_or_default();
    let mut ssh_local_text = wb
        .connection_dialog
        .as_ref()
        .map(|p| p.ssh_local_port.to_string())
        .unwrap_or_default();
    let mut ssh_remote_text = wb
        .connection_dialog
        .as_ref()
        .map(|p| p.ssh_remote_port.to_string())
        .unwrap_or_default();

    ui.dialog("connection").title(title).children(|ui| {
        ui.column().w_fill().gap(10).children(|ui| {
            // Database type selector
            form_row(ui, &crate::i18n::tr("s0263"), |ui| {
                let form = &mut wb.connection_form;
                if icon_select(
                    ui,
                    &mut form.preset_idx,
                    &preset_labels,
                    |idx| IconSource::Bitmap(db_icons::preset_bitmap(*idx).clone()),
                    &mut wb.icon_select_query,
                    Some(260.0),
                ) {
                    let (label, driver, template) = PRESETS[form.preset_idx];
                    if let Some(profile) = wb.connection_dialog.as_mut() {
                        profile.db_type = label.to_string();
                        profile.driver = driver.to_string();
                        if !template.is_empty() {
                            form.host = "127.0.0.1".into();
                            form.port = default_port(form.preset_idx).into();
                            form.database.clear();
                            profile.url = build_url(template, form);
                        }
                    }
                }
            });
            ui.separator();

            let driver_hint = {
                let db_type = wb
                    .connection_dialog
                    .as_ref()
                    .map(|p| p.db_type.clone())
                    .unwrap_or_default();
                let expected = wb.driver_class_for(&db_type);
                let custom = wb.custom_driver_class(&db_type).is_some();
                match wb.driver_status(&db_type) {
                    crate::app::DriverStatus::Ready => {
                        if custom {
                            crate::i18n::tr_args(
                                "s0986",
                                &[("db_type", &(db_type)), ("expected", &(expected))],
                            )
                        } else {
                            crate::i18n::tr_args("s0987", &[("db_type", &(db_type))])
                        }
                    }
                    crate::app::DriverStatus::MissingJar => {
                        crate::i18n::tr_args("s0988", &[("db_type", &(db_type))])
                    }
                    crate::app::DriverStatus::MissingClass => crate::i18n::tr_args(
                        "s0989",
                        &[("db_type", &(db_type)), ("expected", &(expected))],
                    ),
                }
            };

            let form = &mut wb.connection_form;
            let preset_idx = form.preset_idx.min(PRESETS.len() - 1);
            let (_, _, template) = PRESETS[preset_idx];
            let has_params = template.contains('{');
            let tab_list = [
                (0usize, crate::i18n::tr("s0264")),
                (1usize, crate::i18n::tr("s0265")),
                (2usize, crate::i18n::tr("s0266")),
            ];
            ui.tabs(&mut form.tab, &tab_list);

            if form.tab == 0 {
                if let Some(profile) = wb.connection_dialog.as_mut() {
                    form_row(ui, &crate::i18n::tr("s0267"), |ui| {
                        ui.text_input(&mut profile.name)
                            .placeholder(crate::i18n::tr("s0268"));
                    });
                    form_row(ui, &crate::i18n::tr("s0269"), |ui| {
                        let mut color_idx = CONN_COLORS
                            .iter()
                            .position(|(_, hex)| hex.eq_ignore_ascii_case(&profile.color))
                            .unwrap_or(0);
                        let opts: Vec<(usize, String)> = CONN_COLORS
                            .iter()
                            .enumerate()
                            .map(|(i, _)| {
                                (
                                    i,
                                    crate::i18n::tr(
                                        [
                                            "s0236", "s0237", "s0238", "s0239", "s0240", "s0241",
                                            "s0242", "s0243",
                                        ][i],
                                    ),
                                )
                            })
                            .collect();
                        if ui.select(&mut color_idx, &opts).w(130).changed() {
                            profile.color = CONN_COLORS[color_idx].1.to_string();
                        }
                        ui.checkbox(&mut profile.pinned, crate::i18n::tr("s0270"))
                            .tooltip(crate::i18n::tr("s0271"));
                    });
                    form_row(ui, &crate::i18n::tr("s0272"), |ui| {
                        ui.text_input(&mut profile.remark)
                            .placeholder(crate::i18n::tr("s0273"));
                    });
                    form_row(ui, &crate::i18n::tr("s0246"), |ui| {
                        ui.text_input(&mut form.group_text)
                            .placeholder(crate::i18n::tr("s0274"));
                        let mut options: Vec<(Vec<String>, String)> =
                            vec![(Vec::new(), crate::i18n::tr("s0275"))];
                        options.extend(group_options.clone());
                        let mut chosen: Vec<String> = Vec::new();
                        if ui.select(&mut chosen, &options).w(116).small().changed()
                            && !chosen.is_empty()
                        {
                            form.group_text = join_group_path(&chosen);
                        }
                    });
                    if has_params {
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            ui.text(crate::i18n::tr("s0276")).w(96).text_sm().muted();
                            if ui.text_input(&mut form.host).w_fill().changed() {
                                profile.url = build_url(template, form);
                            }
                            ui.text(crate::i18n::tr("s0277")).w(36).text_sm().muted();
                            if ui.text_input(&mut form.port).w(84).changed() {
                                profile.url = build_url(template, form);
                            }
                        });
                        form_row(ui, &crate::i18n::tr("s0278"), |ui| {
                            if ui.text_input(&mut form.database).w_fill().changed() {
                                profile.url = build_url(template, form);
                            }
                        });
                    }
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(crate::i18n::tr("s0279")).w(96).text_sm().muted();
                        ui.text_input(&mut profile.user).w_fill();
                        ui.text(crate::i18n::tr("s0280")).w(40).text_sm().muted();
                        ui.text_input(&mut profile.password)
                            .password()
                            .revealable()
                            .w_fill();
                    });
                    form_row(ui, "JDBC URL", |ui| {
                        if ui.text_input(&mut profile.url).mono().w_fill().changed() {
                            let (h, p, d) = parse_url_fields(template, &profile.url);
                            form.host = h;
                            form.port = p;
                            form.database = d;
                        }
                    });
                    form_row(ui, &crate::i18n::tr("s0247"), |ui| {
                        ui.text_input(&mut profile.driver)
                            .mono()
                            .placeholder(crate::i18n::tr("s0281"))
                            .w_fill();
                    });
                    ui.row()
                        .w_fill()
                        .gap(6)
                        .pl(104)
                        .items_center()
                        .children(|ui| {
                            // 与数据库类型选择器保持同一图标来源，避免共享驱动或自定义类型时图标打架。
                            ui.image(db_icons::preset_bitmap(preset_idx)).size(18, 18);
                            ui.text(&driver_hint).text_sm();
                        });
                    ui.row().w_fill().gap(16).pl(104).children(|ui| {
                        ui.checkbox(&mut profile.read_only, crate::i18n::tr("s0282"));
                        ui.checkbox(&mut profile.production, crate::i18n::tr("s0283"));
                        ui.checkbox(&mut profile.tls, crate::i18n::tr("s0284"))
                            .tooltip(crate::i18n::tr("s0285"));
                    });
                }
            } else if form.tab == 1 {
                ui.column().w_fill().gap(8).children(|ui| {
                    ui.text(crate::i18n::tr("s0286")).text_sm().muted();
                    ui.textarea(&mut form.props_text).mono().h(140).w_fill();
                    ui.text(crate::i18n::tr_args(
                        "s0990",
                        &[("driver_count", &(driver_count))],
                    ))
                    .text_sm()
                    .muted();
                });
            } else if let Some(profile) = wb.connection_dialog.as_mut() {
                ui.column().w_fill().gap(8).children(|ui| {
                    ui.text(crate::i18n::tr("s0287")).text_sm().muted();
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(crate::i18n::tr("s0288")).w(96).text_sm().muted();
                        ui.text_input(&mut profile.ssh_host)
                            .placeholder(crate::i18n::tr("s0289"))
                            .w_fill();
                        ui.text(crate::i18n::tr("s0277")).w(36).text_sm().muted();
                        if ui.text_input(&mut ssh_port_text).w(70).changed() {
                            profile.ssh_port = ssh_port_text.parse().unwrap_or(22);
                        }
                    });
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(crate::i18n::tr("s0290")).w(96).text_sm().muted();
                        ui.text_input(&mut profile.ssh_user).w_fill();
                        ui.text(crate::i18n::tr("s0280")).w(40).text_sm().muted();
                        ui.text_input(&mut profile.ssh_password)
                            .password()
                            .revealable()
                            .w_fill();
                    });
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(crate::i18n::tr("s0291")).w(96).text_sm().muted();
                        ui.text_input(&mut profile.ssh_key_path)
                            .placeholder(crate::i18n::tr("s0292"))
                            .w_fill();
                        if ui.button(crate::i18n::tr("s0293")).small().clicked() {
                            ui.show_file_dialog(
                                "ssh_key",
                                FileDialog::open_file().title(crate::i18n::tr("s0294")),
                            );
                        }
                    });
                    if !profile.ssh_key_path.trim().is_empty() && !profile.ssh_password.is_empty() {
                        ui.text(crate::i18n::tr("s0295")).text_sm().muted();
                    }
                    if let Some(paths) = ui.file_dialog_result("ssh_key")
                        && let Some(path) = paths.first()
                    {
                        profile.ssh_key_path = path.to_string_lossy().into_owned();
                    }
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(crate::i18n::tr("s0296")).w(96).text_sm().muted();
                        if ui
                            .text_input(&mut ssh_local_text)
                            .placeholder(crate::i18n::tr("s0297"))
                            .w(120)
                            .changed()
                        {
                            profile.ssh_local_port = ssh_local_text.parse().unwrap_or(0);
                        }
                        ui.text(crate::i18n::tr("s0298")).w(80).text_sm().muted();
                        ui.text_input(&mut profile.ssh_remote_host)
                            .placeholder(crate::i18n::tr("s0299"))
                            .w_fill();
                        ui.text(crate::i18n::tr("s0277")).w(36).text_sm().muted();
                        if ui.text_input(&mut ssh_remote_text).w(70).changed() {
                            profile.ssh_remote_port = ssh_remote_text.parse().unwrap_or(0);
                        }
                    });
                    ui.text(crate::i18n::tr("s0300")).text_sm().muted();
                });
            }

            ui.separator();
            ui.row().w_fill().gap(8).children(|ui| {
                if ui
                    .button(crate::i18n::tr("s0258"))
                    .icon(IconName::Plug)
                    .small()
                    .clicked()
                    && let Some(profile) = wb.connection_dialog.clone()
                {
                    if wb.driver_status(&profile.db_type) != crate::app::DriverStatus::Ready {
                        let msg = crate::i18n::tr_args("s0301", &[("arg0", &(profile.db_type))]);
                        wb.status = msg.clone();
                        wb.toast = Some((msg, true));
                    } else {
                        let test_profile = ConnectionProfile {
                            id: "__test__".into(),
                            group: split_group_path(&wb.connection_form.group_text),
                            url: profile.url.clone(),
                            driver: profile.driver.clone(),
                            user: profile.user.clone(),
                            password: profile.password.clone(),
                            properties: parse_props(&wb.connection_form.props_text),
                            ..profile
                        };
                        send_connect_request(wb, &test_profile, true);
                    }
                }
                ui.spacer();
                if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                    wb.connection_dialog = None;
                    ui.close_dialog("connection");
                }
                if ui
                    .button(if wb.connection_is_new {
                        crate::i18n::tr("s0303")
                    } else {
                        crate::i18n::tr("s0140")
                    })
                    .primary()
                    .small()
                    .clicked()
                {
                    let mut saved = wb.connection_dialog.clone().unwrap();
                    saved.name = saved.name.trim().to_string();
                    if saved.name.is_empty() {
                        wb.toast = Some((crate::i18n::tr("s0304"), true));
                    } else {
                        saved.group = split_group_path(&wb.connection_form.group_text);
                        saved.properties = parse_props(&wb.connection_form.props_text);
                        if saved.db_type.trim().is_empty() {
                            saved.db_type = preset_label_for_driver(&saved.driver)
                                .unwrap_or("")
                                .to_string();
                        }
                        let driver_ready =
                            wb.driver_status(&saved.db_type) == crate::app::DriverStatus::Ready;
                        wb.save_connection(saved);
                        wb.connection_dialog = None;
                        ui.close_dialog("connection");
                        if !driver_ready {
                            wb.toast = Some((crate::i18n::tr("s0305"), true));
                        }
                    }
                }
            });
        });
    });
}

/// "导出配置 / 导入配置" dialog: pick which saved connections to include.
pub fn connection_io_dialog(wb: &mut Workbench, ui: &mut Ui<'_>) {
    if wb.conn_io.dialog.is_none() {
        return;
    }
    if ui.dialog_dismissed("conn-io") {
        wb.conn_io.dialog = None;
        return;
    }
    let Some(mut io) = wb.conn_io.dialog.clone() else {
        return;
    };
    let entries: Vec<(String, String, &'static cpui::Bitmap)> = match io.mode {
        crate::app::ConnIoMode::Export => wb
            .config
            .connections
            .iter()
            .map(|c| {
                let label = if c.group.is_empty() {
                    c.name.clone()
                } else {
                    format!("{} / {}", join_group_path(&c.group), c.name)
                };
                (c.id.clone(), label, db_icons::bitmap_for_profile(c))
            })
            .collect(),
        crate::app::ConnIoMode::Import => io
            .bundle
            .as_ref()
            .map(|b| {
                b.connections
                    .iter()
                    .map(|c| {
                        let suffix = if c.url.is_empty() {
                            String::new()
                        } else {
                            format!("  ({})", c.url)
                        };
                        (
                            c.id.clone(),
                            format!("{}{suffix}", c.name),
                            db_icons::bitmap_for_profile(c),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default(),
    };
    let export = io.mode == crate::app::ConnIoMode::Export;
    let title = if export {
        crate::i18n::tr("s0306")
    } else {
        crate::i18n::tr("s0307")
    };
    let mut submit = false;
    let mut cancel = false;
    ui.dialog("conn-io").title(title).children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            ui.text(if export {
                crate::i18n::tr("s0308")
            } else {
                crate::i18n::tr("s0309")
            })
            .text_sm()
            .muted();
            if entries.is_empty() {
                ui.empty(crate::i18n::tr("s0310"));
            } else {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(crate::i18n::tr_args(
                        "s0871",
                        &[("arg0", &io.selected.len()), ("arg1", &entries.len())],
                    ))
                    .text_sm()
                    .muted();
                    ui.spacer();
                    if ui.button(crate::i18n::tr("s0311")).small().clicked() {
                        io.selected = entries.iter().map(|(id, _, _)| id.clone()).collect();
                    }
                    if ui.button(crate::i18n::tr("s0312")).small().clicked() {
                        io.selected.clear();
                    }
                });
                ui.scroll().h(260).w_fill().children(|ui| {
                    ui.column().w_fill().gap(2).children(|ui| {
                        for (id, label, bitmap) in &entries {
                            let mut checked = io.selected.contains(id);
                            ui.row().w_fill().gap(6).items_center().children(|ui| {
                                ui.image(bitmap).size(16, 16);
                                ui.checkbox(&mut checked, label.as_str());
                            });
                            if checked != io.selected.contains(id) {
                                if checked {
                                    io.selected.insert(id.clone());
                                } else {
                                    io.selected.remove(id);
                                }
                            }
                        }
                    });
                });
            }
            if export {
                ui.separator();
                ui.field(crate::i18n::tr("s0313")).children(|ui| {
                    ui.text_input(&mut io.passphrase)
                        .password()
                        .placeholder(crate::i18n::tr("s0314"));
                });
            }
            ui.separator();
            ui.row().w_fill().gap(8).children(|ui| {
                ui.spacer();
                if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                    cancel = true;
                }
                if ui
                    .button(if export {
                        crate::i18n::tr("s0315")
                    } else {
                        crate::i18n::tr("s0316")
                    })
                    .primary()
                    .small()
                    .disabled(io.selected.is_empty())
                    .clicked()
                {
                    submit = true;
                }
            });
        });
    });
    if cancel {
        wb.conn_io.dialog = None;
        ui.close_dialog("conn-io");
    } else if submit {
        if export {
            // Keep the selection until the save dialog returns; close the picker now.
            wb.conn_io.dialog = Some(io);
            wb.conn_io.pending_save = true;
            ui.close_dialog("conn-io");
        } else {
            wb.conn_io.dialog = Some(io);
            wb.apply_connection_import();
            ui.close_dialog("conn-io");
        }
    } else {
        wb.conn_io.dialog = Some(io);
    }
}

fn parse_props(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let (k, v) = line.split_once('=')?;
            Some((k.trim().to_string(), v.trim().to_string()))
        })
        .collect()
}

fn send_connect_request(wb: &mut Workbench, profile: &ConnectionProfile, test: bool) {
    // The tunnel and parameter building live in Workbench so the tree, the dialog and the
    // post-tunnel retry all go through the same path.
    let session = if test {
        "__test__".to_string()
    } else {
        profile.id.clone()
    };
    wb.start_connection(profile, &session, test);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_url_roundtrip() {
        for (i, (_, _, template)) in PRESETS.iter().enumerate() {
            if !template.contains('{') {
                continue;
            }
            let form = ConnectionForm {
                preset_idx: i,
                host: "db.local".into(),
                port: "1234".into(),
                database: "mydb".into(),
                ..Default::default()
            };
            let url = build_url(template, &form);
            let (h, p, d) = parse_url_fields(template, &url);
            assert_eq!(
                if template.contains("{host}") {
                    h
                } else {
                    String::new()
                },
                if template.contains("{host}") {
                    form.host.clone()
                } else {
                    String::new()
                },
                "preset {i}"
            );
            assert_eq!(
                if template.contains("{port}") {
                    p
                } else {
                    String::new()
                },
                if template.contains("{port}") {
                    form.port.clone()
                } else {
                    String::new()
                },
                "preset {i}"
            );
            assert_eq!(d, form.database, "preset {i}");
        }
    }

    #[test]
    fn gaussdb_and_opengauss_are_separate_presets() {
        let (gauss_idx, gauss_driver, gauss_url) = preset_by_label("GaussDB").unwrap();
        let (open_idx, open_driver, open_url) = preset_by_label("openGauss").unwrap();
        assert_ne!(gauss_idx, open_idx);
        assert_eq!(gauss_driver, "com.huawei.gaussdb.jdbc.Driver");
        assert_eq!(gauss_url, "jdbc:gaussdb://{host}:{port}/{database}");
        assert_eq!(default_port(gauss_idx), "8000");
        assert_eq!(open_driver, "org.opengauss.Driver");
        assert_eq!(open_url, "jdbc:opengauss://{host}:{port}/{database}");
        assert_eq!(default_port(open_idx), "5432");
        assert_eq!(preset_label_for_driver(gauss_driver), Some("GaussDB"));
        assert_eq!(preset_label_for_driver(open_driver), Some("openGauss"));
    }
}
