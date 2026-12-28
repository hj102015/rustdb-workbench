use cpui::{FileDialog, IconName, TableColumn, Ui};
use serde_json::json;

use crate::app::{ConnectionForm, Workbench};
use crate::config::{ConnectionProfile, join_group_path, split_group_path};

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
    ("MySQL 8+", "com.mysql.cj.jdbc.Driver",
        "jdbc:mysql://{host}:{port}/{database}?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai"),
    ("MySQL 5.x", "com.mysql.jdbc.Driver",
        "jdbc:mysql://{host}:{port}/{database}?useUnicode=true&characterEncoding=utf8"),
    ("PostgreSQL", "org.postgresql.Driver", "jdbc:postgresql://{host}:{port}/{database}"),
    ("openGauss", "org.opengauss.Driver", "jdbc:opengauss://{host}:{port}/{database}"),
    ("GaussDB", "com.huawei.gaussdb.jdbc.Driver", "jdbc:gaussdb://{host}:{port}/{database}"),
    ("Oracle", "oracle.jdbc.OracleDriver", "jdbc:oracle:thin:@{host}:{port}:{database}"),
    ("SQL Server", "com.microsoft.sqlserver.jdbc.SQLServerDriver",
        "jdbc:sqlserver://{host}:{port};databaseName={database};encrypt=false"),
    ("达梦 Dameng", "dm.jdbc.driver.DmDriver", "jdbc:dm://{host}:{port}/{database}"),
    ("人大金仓 KingbaseES", "com.kingbase8.Driver", "jdbc:kingbase8://{host}:{port}/{database}"),
    ("神通 Oscar", "com.neusoft.solid.driver.Driver", "jdbc:oscar://{host}:{port}/{database}"),
    ("南大通用 GBase 8s", "com.gbase.jdbc.Driver", "jdbc:gbasedbt-sqli://{host}:{port}/{database}"),
    ("南大通用 GBase 8a", "com.gbase.jdbc.Driver", "jdbc:gbase://{host}:{port}/{database}"),
    ("TiDB", "com.mysql.cj.jdbc.Driver", "jdbc:mysql://{host}:{port}/{database}"),
    ("Apache Doris", "com.mysql.cj.jdbc.Driver", "jdbc:mysql://{host}:{port}/{database}"),
    ("MariaDB", "org.mariadb.jdbc.Driver", "jdbc:mariadb://{host}:{port}/{database}"),
    ("ClickHouse", "com.clickhouse.jdbc.ClickHouseDriver", "jdbc:ch://{host}:{port}/{database}"),
    ("OceanBase", "com.alibaba.oceanbase.jdbc.Driver", "jdbc:oceanbase://{host}:{port}/{database}"),
    ("DB2", "com.ibm.db2.jcc.DB2Driver", "jdbc:db2://{host}:{port}/{database}"),
    ("H2", "org.h2.Driver", "jdbc:h2:tcp://{host}:{port}/{database}"),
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
    let cols = [
        TableColumn::new("名称").w(160),
        TableColumn::new("分组").w(140),
        TableColumn::new("驱动类").w(200),
        TableColumn::new("JDBC URL"),
        TableColumn::new("只读").w(56),
        TableColumn::new("状态").w(80),
    ];
    let items = wb.config.connections.clone();
    let mut selected = None;

    ui.column().w_fill().h_fill().gap(8).p(12).children(|ui| {
        ui.row().w_fill().gap(8).children(|ui| {
            ui.heading("连接管理");
            ui.spacer();
            if ui.button("新建分组").icon(IconName::FolderPlus).small().clicked() {
                wb.group_dialog = Some(crate::app::GroupDialog {
                    mode: crate::app::GroupDialogMode::Create,
                    path: String::new(),
                    original: Vec::new(),
                });
                ui.open_dialog("group");
            }
            if ui.button("新建连接").icon(IconName::Plus).primary().small().clicked() {
                wb.begin_new_connection(Vec::new());
                ui.open_dialog("connection");
            }
            if ui.button("导出配置").icon(IconName::Save).small().clicked() {
                wb.begin_connection_export();
                ui.open_dialog("conn-io");
            }
            if ui.button("导入配置").icon(IconName::FileOpen).small().clicked() {
                wb.begin_connection_import();
            }
            if ui.button("导入外部配置…").icon(IconName::FolderOpen).small().clicked() {
                wb.begin_external_connection_import();
            }
        });
        ui.table(&cols, items.len()).h_fill().selected(&mut selected).show(|row, i| {
            let c = &items[i];
            row.text(&c.name);
            row.text(join_group_path(&c.group)).muted();
            row.text(&c.driver).mono();
            row.text(&c.url).mono();
            row.text(if c.read_only { "是" } else { "" });
            row.text(if wb.connected.contains(&c.id) { "已连接" } else { "未连接" });
        });
        if let Some(idx) = selected {
            let c = &items[idx];
            ui.row().w_fill().gap(8).children(|ui| {
                if ui.button("连接").icon(IconName::Plug).small().clicked() {
                    wb.connect_profile(c);
                }
                if wb.connected.contains(&c.id) {
                    if ui.button("断开").small().clicked() {
                        wb.disconnect_profile(&c.id);
                    }
                }
                if ui.button("测试连接").icon(IconName::Plug).small().clicked() {
                    wb.send("ping", json!({ "session": c.id, "timeout": 5 }),
                        crate::model::PendingAction::Ping(c.id.clone()));
                }
                if ui.button("新建查询").icon(IconName::FileCode).small().clicked() {
                    wb.open_sql_tab(Some(c.id.clone()), String::new());
                }
                if ui.button("编辑").icon(IconName::Edit).small().clicked() {
                    wb.begin_connection_dialog(c.clone(), false);
                    ui.open_dialog("connection");
                }
                if ui.button("删除").icon(IconName::Trash).danger().small().clicked() {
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
        let Some(ph_start) = template[t_pos..].find('{') else { break };
        let lit = &template[t_pos..t_pos + ph_start];
        let Some(found) = url[u_pos..].find(lit) else { break };
        u_pos += found + lit.len();
        let ph_start = t_pos + ph_start;
        let Some(ph_end) = template[ph_start..].find('}').map(|i| ph_start + i + 1) else { break };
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

pub fn connection_dialog(wb: &mut Workbench, ui: &mut Ui<'_>) {
    if wb.connection_dialog.is_none() {
        return;
    }
    if ui.dialog_dismissed("connection") {
        wb.connection_dialog = None;
        return;
    }

    let title = if wb.connection_is_new { "新建连接" } else { "编辑连接" };
    let preset_labels: Vec<(usize, String)> = PRESETS
        .iter()
        .enumerate()
        .map(|(i, (label, _, _))| (i, (*label).to_string()))
        .collect();
    let group_options = wb.group_options();
    let driver_count = wb.drivers.len();
    let mut ssh_port_text = wb.connection_dialog.as_ref().map(|p| p.ssh_port.to_string()).unwrap_or_default();
    let mut ssh_local_text = wb.connection_dialog.as_ref().map(|p| p.ssh_local_port.to_string()).unwrap_or_default();
    let mut ssh_remote_text = wb.connection_dialog.as_ref().map(|p| p.ssh_remote_port.to_string()).unwrap_or_default();

    ui.dialog("connection").title(title).children(|ui| {
        ui.column().w_fill().gap(10).children(|ui| {
            // Database type selector
            form_row(ui, "数据库类型", |ui| {
                let form = &mut wb.connection_form;
                if ui.select(&mut form.preset_idx, &preset_labels).w_fill().changed() {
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
                            format!("「{db_type}」驱动已就绪，将使用自定义驱动类 {expected}")
                        } else {
                            format!("「{db_type}」驱动 JAR 已就绪，将自动使用对应类型的驱动")
                        }
                    }
                    crate::app::DriverStatus::MissingJar => format!(
                        "「{db_type}」尚未配置 JAR，请到「设置 / JDBC 驱动管理」添加"
                    ),
                    crate::app::DriverStatus::MissingClass => {
                        format!("「{db_type}」已关联路径但未发现驱动类 {}", expected)
                    }
                }
            };

            let form = &mut wb.connection_form;
            let (_, _, template) = PRESETS[form.preset_idx.min(PRESETS.len() - 1)];
            let has_params = template.contains('{');
            let tab_list = [(0usize, "常规"), (1usize, "高级"), (2usize, "SSH 隧道")];
            ui.tabs(&mut form.tab, &tab_list);

            if form.tab == 0 {
                if let Some(profile) = wb.connection_dialog.as_mut() {
                    form_row(ui, "连接名称", |ui| {
                        ui.text_input(&mut profile.name).placeholder("例如 本地开发 MySQL");
                    });
                    form_row(ui, "颜色 / 置顶", |ui| {
                        let mut color_idx = CONN_COLORS.iter()
                            .position(|(_, hex)| hex.eq_ignore_ascii_case(&profile.color))
                            .unwrap_or(0);
                        let opts: Vec<(usize, String)> = CONN_COLORS.iter()
                            .enumerate().map(|(i, (name, _))| (i, (*name).to_string())).collect();
                        if ui.select(&mut color_idx, &opts).w(130).changed() {
                            profile.color = CONN_COLORS[color_idx].1.to_string();
                        }
                        ui.checkbox(&mut profile.pinned, "置顶").tooltip("在分组内固定排在前面");
                    });
                    form_row(ui, "备注", |ui| {
                        ui.text_input(&mut profile.remark).placeholder("用途、环境说明（可选）");
                    });
                    form_row(ui, "分组", |ui| {
                        ui.text_input(&mut form.group_text)
                            .placeholder("用 / 分隔层级，如 生产 / 华东 / 核心");
                        let mut options: Vec<(Vec<String>, String)> = vec![(Vec::new(), "选择分组…".into())];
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
                            ui.text("主机").w(96).text_sm().muted();
                            if ui.text_input(&mut form.host).w_fill().changed() {
                                profile.url = build_url(template, form);
                            }
                            ui.text("端口").w(36).text_sm().muted();
                            if ui.text_input(&mut form.port).w(84).changed() {
                                profile.url = build_url(template, form);
                            }
                        });
                        form_row(ui, "数据库", |ui| {
                            if ui.text_input(&mut form.database).w_fill().changed() {
                                profile.url = build_url(template, form);
                            }
                        });
                    }
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text("用户名").w(96).text_sm().muted();
                        ui.text_input(&mut profile.user).w_fill();
                        ui.text("密码").w(40).text_sm().muted();
                        ui.text_input(&mut profile.password)
                            .password().revealable().w_fill();
                    });
                    form_row(ui, "JDBC URL", |ui| {
                        if ui.text_input(&mut profile.url).mono().w_fill().changed() {
                            let (h, p, d) = parse_url_fields(template, &profile.url);
                            form.host = h;
                            form.port = p;
                            form.database = d;
                        }
                    });
                    form_row(ui, "驱动类", |ui| {
                        ui.text_input(&mut profile.driver)
                            .mono().placeholder("留空按 JDBC URL 自动匹配").w_fill();
                    });
                    ui.row().w_fill().pl(104).children(|ui| {
                        ui.text(&driver_hint).text_sm();
                    });
                    ui.row().w_fill().gap(16).pl(104).children(|ui| {
                        ui.checkbox(&mut profile.read_only, "只读连接");
                        ui.checkbox(&mut profile.production, "生产环境");
                        ui.checkbox(&mut profile.tls, "启用 TLS")
                            .tooltip("按数据库类型自动附加 SSL JDBC 参数，可在「高级」页覆盖");
                    });
                }
            } else if form.tab == 1 {
                ui.column().w_fill().gap(8).children(|ui| {
                    ui.text("附加 JDBC 属性（每行 key=value，# 开头为注释）")
                        .text_sm().muted();
                    ui.textarea(&mut form.props_text).mono().h(140).w_fill();
                    ui.text(format!(
                        "已加载 {driver_count} 个 JDBC 驱动类；JAR 关联可在「设置 / JDBC 驱动管理」中配置"
                    ))
                    .text_sm()
                    .muted();
                });
            } else if let Some(profile) = wb.connection_dialog.as_mut() {
                ui.column().w_fill().gap(8).children(|ui| {
                    ui.text("填写 SSH 主机即启用隧道；连接时会自动把 JDBC URL 的主机/端口改写到本地隧道端口。")
                        .text_sm().muted();
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text("SSH 主机").w(96).text_sm().muted();
                        ui.text_input(&mut profile.ssh_host).placeholder("留空表示直连").w_fill();
                        ui.text("端口").w(36).text_sm().muted();
                        if ui.text_input(&mut ssh_port_text).w(70).changed() {
                            profile.ssh_port = ssh_port_text.parse().unwrap_or(22);
                        }
                    });
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text("SSH 用户").w(96).text_sm().muted();
                        ui.text_input(&mut profile.ssh_user).w_fill();
                        ui.text("密码").w(40).text_sm().muted();
                        ui.text_input(&mut profile.ssh_password)
                            .password().revealable().w_fill();
                    });
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text("私钥文件").w(96).text_sm().muted();
                        ui.text_input(&mut profile.ssh_key_path).placeholder("留空则使用密码认证").w_fill();
                        if ui.button("浏览…").small().clicked() {
                            ui.show_file_dialog("ssh_key", FileDialog::open_file().title("选择 SSH 私钥"));
                        }
                    });
                    if !profile.ssh_key_path.trim().is_empty() && !profile.ssh_password.is_empty() {
                        ui.text("私钥与密码都填写时，先尝试私钥，失败后再用密码认证。")
                            .text_sm()
                            .muted();
                    }
                    if let Some(paths) = ui.file_dialog_result("ssh_key") {
                        if let Some(path) = paths.first() {
                            profile.ssh_key_path = path.to_string_lossy().into_owned();
                        }
                    }
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text("本地端口").w(96).text_sm().muted();
                        if ui.text_input(&mut ssh_local_text)
                            .placeholder("0 = 自动分配").w(120).changed()
                        {
                            profile.ssh_local_port = ssh_local_text.parse().unwrap_or(0);
                        }
                        ui.text("远程数据库").w(80).text_sm().muted();
                        ui.text_input(&mut profile.ssh_remote_host)
                            .placeholder("SSH 服务器可达的 DB 主机").w_fill();
                        ui.text("端口").w(36).text_sm().muted();
                        if ui.text_input(&mut ssh_remote_text).w(70).changed() {
                            profile.ssh_remote_port = ssh_remote_text.parse().unwrap_or(0);
                        }
                    });
                    ui.text("首次连接将记录 SSH 主机密钥指纹（信任首次），后续指纹变化会拒绝连接。")
                        .text_sm().muted();
                });
            }

            ui.separator();
            ui.row().w_fill().gap(8).children(|ui| {
                if ui.button("测试连接").icon(IconName::Plug).small().clicked() {
                    if let Some(profile) = wb.connection_dialog.clone() {
                        if wb.driver_status(&profile.db_type) != crate::app::DriverStatus::Ready {
                            let msg = format!(
                                "「{}」尚未配置可用的 JDBC 驱动 JAR，请先在「设置 / JDBC 驱动管理」中添加",
                                profile.db_type
                            );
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
                }
                ui.spacer();
                if ui.button("取消").small().clicked() {
                    wb.connection_dialog = None;
                    ui.close_dialog("connection");
                }
                if ui.button(if wb.connection_is_new { "创建" } else { "保存" })
                    .primary().small().clicked()
                {
                    let mut saved = wb.connection_dialog.clone().unwrap();
                    saved.name = saved.name.trim().to_string();
                    if saved.name.is_empty() {
                        wb.toast = Some(("请输入连接名称".into(), true));
                    } else {
                        saved.group = split_group_path(&wb.connection_form.group_text);
                        saved.properties = parse_props(&wb.connection_form.props_text);
                        if saved.db_type.trim().is_empty() {
                            saved.db_type = preset_label_for_driver(&saved.driver)
                                .unwrap_or("")
                                .to_string();
                        }
                        let driver_ready = wb.driver_status(&saved.db_type) == crate::app::DriverStatus::Ready;
                        wb.save_connection(saved);
                        wb.connection_dialog = None;
                        ui.close_dialog("connection");
                        if !driver_ready {
                            wb.toast = Some((
                                format!(
                                    "连接已保存，但尚未配置对应 JAR；请到「设置 / JDBC 驱动管理」添加"
                                ),
                                true,
                            ));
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
    let Some(mut io) = wb.conn_io.dialog.clone() else { return };
    let entries: Vec<(String, String)> = match io.mode {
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
                (c.id.clone(), label)
            })
            .collect(),
        crate::app::ConnIoMode::Import => io
            .bundle
            .as_ref()
            .map(|b| {
                b.connections
                    .iter()
                    .map(|c| {
                        let suffix = if c.url.is_empty() { String::new() } else { format!("  ({})", c.url) };
                        (c.id.clone(), format!("{}{suffix}", c.name))
                    })
                    .collect()
            })
            .unwrap_or_default(),
    };
    let export = io.mode == crate::app::ConnIoMode::Export;
    let title = if export { "导出连接配置" } else { "导入连接配置" };
    let mut submit = false;
    let mut cancel = false;
    ui.dialog("conn-io").title(title).children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            ui.text(if export {
                "选择要写入配置文件的连接（密码将以明文写入，文件权限 600）。"
            } else {
                "选择要导入的连接；ID 相同的连接会被覆盖，其余为新增。"
            })
            .text_sm()
            .muted();
            if entries.is_empty() {
                ui.empty("没有可选择的连接");
            } else {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(format!("已选 {} / {} 个连接", io.selected.len(), entries.len()))
                        .text_sm()
                        .muted();
                    ui.spacer();
                    if ui.button("全选").small().clicked() {
                        io.selected = entries.iter().map(|(id, _)| id.clone()).collect();
                    }
                    if ui.button("全不选").small().clicked() {
                        io.selected.clear();
                    }
                });
                ui.scroll().h(260).w_fill().children(|ui| {
                    ui.column().w_fill().gap(2).children(|ui| {
                        for (id, label) in &entries {
                            let mut checked = io.selected.contains(id);
                            ui.checkbox(&mut checked, label.as_str());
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
                ui.field("加密口令（可选）").children(|ui| {
                    ui.text_input(&mut io.passphrase)
                        .password()
                        .placeholder("留空则明文导出；填写后使用 AES-256-GCM 加密");
                });
            }
            ui.separator();
            ui.row().w_fill().gap(8).children(|ui| {
                ui.spacer();
                if ui.button("取消").small().clicked() {
                    cancel = true;
                }
                if ui
                    .button(if export { "导出…" } else { "导入" })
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

fn parse_props(text: &str) -> Vec<(String, String)> {    text.lines()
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
            assert_eq!(if template.contains("{host}") { h } else { String::new() },
                if template.contains("{host}") { form.host.clone() } else { String::new() }, "preset {i}");
            assert_eq!(if template.contains("{port}") { p } else { String::new() },
                if template.contains("{port}") { form.port.clone() } else { String::new() }, "preset {i}");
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
