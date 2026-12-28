use cpui::{FileDialog, IconName, TableColumn, Ui};

use crate::app::{DriverStatus, Workbench};
use crate::bridge::discover;
use crate::ui::connections::{PRESETS, preset_by_label};

pub fn render(wb: &mut Workbench, ui: &mut Ui<'_>) {
    ui.scroll().w_fill().h_fill().children(|ui| {
        ui.column().w_fill().gap(14).p(16).children(|ui| {
            ui.heading("设置");
            ui.text("Java 运行时与 JDBC 驱动路径只需配置一次；点击「保存并重启 JDBC 桥接」会立即生效，无需重启工具。")
                .muted();

            // ---- Java path ----
            ui.card().w_fill().children(|ui| {
                ui.column().w_fill().gap(8).p(12).children(|ui| {
                    ui.text("Java 路径").font_medium();
                    ui.text("填写 java 可执行文件（如 C:\\Java\\jdk-8\\bin\\java.exe 或 /usr/lib/jvm/.../bin/java），或填写 JDK 主目录；留空则自动检测 JAVA_HOME / PATH。")
                        .text_sm()
                        .muted();
                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.text_input(&mut wb.settings_form.java_edit).placeholder("留空自动检测，或填写 java 路径");
                        if ui.button("浏览…").small().clicked() {
                            ui.show_file_dialog("choose_java", FileDialog::open_file().title("选择 java 可执行文件"));
                        }
                        if ui.button("自动检测").small().clicked() {
                            wb.settings_form.java_edit.clear();
                        }
                        if ui.button("测试").icon(IconName::Check).small().clicked() {
                            let path = wb.settings_form.java_edit.trim().to_string();
                            let resolved = discover::resolve_java(&path);
                            wb.toast = Some(match resolved {
                                Some(p) => (format!("Java 可用: {} ({})", p.display(), discover::java_version(&p)), false),
                                None => ("未找到可用的 Java，请检查路径".into(), true),
                            });
                        }
                    });
                    let resolved = discover::resolve_java(&wb.settings_form.java_edit);
                    match resolved {
                        Some(p) => {
                            ui.text(format!("当前解析: {}  |  {}", p.display(), discover::java_version(&p)))
                                .text_sm()
                                .muted();
                        }
                        None => { ui.alert("当前解析: 未找到 Java 运行时").danger(); }
                    }
                });
            });

            if let Some(paths) = ui.file_dialog_result("choose_java") {
                if let Some(path) = paths.first() {
                    wb.settings_form.java_edit = path.to_string_lossy().into_owned();
                }
            }

            // ---- JDBC driver manager: database type -> JARs ----
            ui.card().w_fill().children(|ui| {
                ui.column().w_fill().gap(10).p(12).children(|ui| {
                    ui.text("JDBC 驱动管理").font_medium();
                    ui.text("先选择数据库类型，再为该类型添加 JAR 或目录（可添加多个，目录会递归扫描）。驱动类默认使用内置值，可改成厂商 JAR 中的类名；典型场景是 JAR 中没有 META-INF/services 描述或类名与内置不一致。")
                        .text_sm()
                        .muted();

                    let mut type_keys: Vec<String> = PRESETS[..PRESETS.len() - 1]
                        .iter()
                        .map(|(label, _, _)| (*label).to_string())
                        .collect();
                    if wb
                        .settings_form.driver_bindings
                        .contains_key(crate::config::LEGACY_DRIVER_GROUP)
                    {
                        type_keys.push(crate::config::LEGACY_DRIVER_GROUP.to_string());
                    }
                    let types: Vec<(usize, String)> = type_keys
                        .iter()
                        .enumerate()
                        .map(|(i, key)| {
                            let label = if key == crate::config::LEGACY_DRIVER_GROUP {
                                "旧版全局驱动（兼容）".to_string()
                            } else {
                                key.clone()
                            };
                            (i, label)
                        })
                        .collect();
                    let mut selected = type_keys
                        .iter()
                        .position(|key| *key == wb.settings_form.driver_type)
                        .unwrap_or(0);
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text("数据库类型").w(96).text_sm().muted();
                        if ui.select(&mut selected, &types).w(220).changed() {
                            wb.select_driver_type(type_keys[selected].clone());
                        }
                    });
                    let db_type = wb.settings_form.driver_type.clone();
                    let preset_default = preset_by_label(&db_type)
                        .map(|(_, class, _)| class)
                        .unwrap_or("");
                    let edited_class = wb.settings_form.driver_class_edit.trim().to_string();
                    let expected = if edited_class.is_empty() {
                        preset_default.to_string()
                    } else {
                        edited_class.clone()
                    };
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text("驱动类").w(96).text_sm().muted();
                        ui.text_input(&mut wb.settings_form.driver_class_edit)
                            .mono()
                            .w(360)
                            .placeholder(if preset_default.is_empty() {
                                "驱动类全名，例如 com.vendor.Driver"
                            } else {
                                preset_default
                            });
                        if preset_default.is_empty() {
                            ui.text("留空则按 JDBC URL 自动匹配").text_sm().muted();
                        } else {
                            ui.text(format!("留空则使用内置默认 {}", preset_default))
                                .text_sm()
                                .muted();
                        }
                    });
                    ui.text(format!(
                        "预期驱动类: {}",
                        if expected.is_empty() { "（自定义）" } else { expected.as_str() }
                    ))
                    .text_sm()
                    .muted();
                    let status = match wb.driver_status(&db_type) {
                        DriverStatus::Ready => format!("驱动已就绪：{}", expected),
                        DriverStatus::MissingJar => "尚未关联 JAR：创建该类型连接时会提醒配置".into(),
                        DriverStatus::MissingClass => {
                            format!("已关联路径，但未发现驱动类 {}（可在此修改驱动类）", expected)
                        }
                    };
                    ui.text(status).text_sm();

                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.text_input(&mut wb.settings_form.driver_path_edit)
                            .placeholder("输入 .jar 文件或目录路径，点击添加");
                        if ui.button("添加路径").small().clicked() {
                            let path = wb.settings_form.driver_path_edit.trim().to_string();
                            if !path.is_empty() {
                                wb.add_driver_binding(&db_type, path);
                                wb.settings_form.driver_path_edit.clear();
                            }
                        }
                    });
                    ui.row().w_fill().gap(8).children(|ui| {
                        if ui.button("添加目录…").small().clicked() {
                            ui.show_file_dialog("choose_driver_dir", FileDialog::open_folder().title("选择 JDBC 驱动目录"));
                        }
                        if ui.button("添加 JAR…").small().clicked() {
                            ui.show_file_dialog("choose_driver_jar",
                                FileDialog::open_file().filter("JDBC 驱动", &["jar"]));
                        }
                        if ui.button("清空当前类型").small().clicked() {
                            wb.settings_form.driver_bindings.remove(&db_type);
                        }
                        ui.spacer();
                        if ui.button("保存并重启 JDBC 桥接").icon(IconName::Refresh).primary().small().clicked() {
                            apply_settings(wb);
                        }
                    });

                    let paths = wb.settings_form.driver_bindings.get(&db_type).cloned().unwrap_or_default();
                    if paths.is_empty() {
                        ui.text("当前类型尚未关联 JAR 或目录").text_sm().muted();
                    } else {
                        let mut remove_idx = None;
                        for (idx, path) in paths.iter().enumerate() {
                            ui.row().w_fill().gap(8).items_center().children(|ui| {
                                ui.text(path).mono().text_sm();
                                ui.spacer();
                                if ui.button("移除").small().clicked() {
                                    remove_idx = Some(idx);
                                }
                            });
                        }
                        if let Some(idx) = remove_idx {
                            if let Some(list) = wb.settings_form.driver_bindings.get_mut(&db_type) {
                                if idx < list.len() {
                                    list.remove(idx);
                                }
                            }
                        }
                    }
                    if wb.settings_form.driver_bindings.get(&db_type)
                        != wb.config.settings.driver_bindings.get(&db_type)
                        || wb.settings_form.driver_class_edit.trim()
                            != wb
                                .config
                                .settings
                                .driver_classes
                                .get(&db_type)
                                .map(|s| s.trim())
                                .unwrap_or("")
                    {
                        ui.text("驱动关联有未保存的变更，请点击「保存并重启 JDBC 桥接」")
                            .text_sm()
                            .muted();
                    }
                });
            });

            if let Some(paths) = ui.file_dialog_result("choose_driver_dir") {
                if let Some(path) = paths.first() {
                    let db_type = wb.settings_form.driver_type.clone();
                    wb.add_driver_binding(&db_type, path.to_string_lossy().into_owned());
                }
            }
            if let Some(paths) = ui.file_dialog_result("choose_driver_jar") {
                if let Some(path) = paths.first() {
                    let db_type = wb.settings_form.driver_type.clone();
                    wb.add_driver_binding(&db_type, path.to_string_lossy().into_owned());
                }
            }

            // ---- Detected drivers ----
            ui.card().w_fill().children(|ui| {
                ui.column().w_fill().gap(8).p(12).children(|ui| {
                    ui.text("已加载的 JDBC 驱动").font_medium();
                    let cols = [
                        TableColumn::new("数据库类型").w(140),
                        TableColumn::new("驱动类").w(240),
                        TableColumn::new("JDBC 版本").w(80),
                        TableColumn::new("规范兼容").w(70),
                        TableColumn::new("来源 JAR"),
                    ];
                    ui.table(&cols, wb.drivers.len()).h(180).show(|row, i| {
                        let d = &wb.drivers[i];
                        row.text(&d.group);
                        row.text(&d.class_name).mono();
                        row.text(format!("{}.{}", d.jdbc_major, d.jdbc_minor));
                        row.text(if d.jdbc_compliant { "是" } else { "否" });
                        row.text(&d.jar).muted();
                    });
                });
            });

            // ---- Preferences ----
            ui.card().w_fill().children(|ui| {
                ui.column().w_fill().gap(10).p(12).children(|ui| {
                    ui.text("通用偏好").font_medium();
                    let options = [
                        ("system".to_string(), "跟随系统"),
                        ("light".to_string(), "浅色"),
                        ("dark".to_string(), "深色"),
                    ];
                    ui.row().gap(8).children(|ui| {
                        ui.text("外观").w(120);
                        ui.select(&mut wb.settings_form.appearance_edit, &options).w(180);
                        ui.text("主题色板").w(80);
                        let palettes: Vec<(String, String)> = crate::palette::PALETTES
                            .iter().map(|p| (p.id.to_string(), p.name.to_string())).collect();
                        ui.select(&mut wb.settings_form.palette_edit, &palettes).w(160);
                    });
                    ui.row().gap(8).children(|ui| {
                        ui.text("数据网格每页行数").w(120);
                        ui.text_input(&mut wb.settings_form.page_size_edit).w(100);
                    });
                    ui.row().gap(8).children(|ui| {
                        ui.text("查询超时（秒）").w(120);
                        ui.text_input(&mut wb.settings_form.timeout_edit).w(100);
                    });
                    ui.checkbox(
                        &mut wb.settings_form.confirm_production_edit,
                        "生产连接执行写入 / 危险 SQL 前二次确认",
                    );
                    ui.checkbox(
                        &mut wb.settings_form.save_passwords_edit,
                        "记住密码（关闭后不保存密码）",
                    );
                    ui.checkbox(
                        &mut wb.settings_form.encrypt_passwords_edit,
                        "用本机密钥加密保存密码（AES-256-GCM，密钥文件仅当前用户可读）",
                    );
                    ui.checkbox(
                        &mut wb.settings_form.auto_reconnect_edit,
                        "断线自动重连并重试失败的请求（不含显式事务）",
                    );
                    ui.row().gap(8).children(|ui| {
                        ui.text("SQL 文件库目录").w(120);
                        ui.text_input(&mut wb.settings_form.sql_library_edit)
                            .placeholder("可选：存放 .sql 脚本的目录").w_fill();
                    });
                    ui.row().gap(8).children(|ui| {
                        ui.text("SOCKS5 代理").w(120);
                        ui.text_input(&mut wb.settings_form.socks_proxy_host_edit)
                            .placeholder("主机，留空关闭").w(180);
                        ui.text_input(&mut wb.settings_form.socks_proxy_port_edit).w(80);
                    });
                    ui.row().gap(8).children(|ui| {
                        ui.text("HTTP 代理").w(120);
                        ui.text_input(&mut wb.settings_form.http_proxy_host_edit)
                            .placeholder("主机，留空关闭").w(180);
                        ui.text_input(&mut wb.settings_form.http_proxy_port_edit).w(80);
                    });
                    ui.text("代理在创建 Java 桥接进程时生效，修改后会自动重启桥接。TLS 请在每个连接的「启用 TLS」中设置。")
                        .text_sm().muted();

                    if ui.button("保存偏好").small().primary().clicked() {
                        let old_socks = wb.config.settings.socks_proxy_host.clone();
                        let old_socks_port = wb.config.settings.socks_proxy_port;
                        let old_http = wb.config.settings.http_proxy_host.clone();
                        let old_http_port = wb.config.settings.http_proxy_port;
                        wb.config.settings.appearance = wb.settings_form.appearance_edit.clone();
                        wb.config.settings.theme_palette = wb.settings_form.palette_edit.clone();
                        wb.config.settings.page_size = wb.settings_form.page_size_edit.parse().unwrap_or(500).clamp(10, 10000);
                        wb.config.settings.query_timeout = wb.settings_form.timeout_edit.parse().unwrap_or(30).clamp(1, 3600);
                        wb.config.settings.confirm_production = wb.settings_form.confirm_production_edit;
                        wb.config.settings.save_passwords = wb.settings_form.save_passwords_edit;
                        wb.config.settings.encrypt_passwords = wb.settings_form.encrypt_passwords_edit;
                        wb.config.settings.auto_reconnect = wb.settings_form.auto_reconnect_edit;
                        wb.config.settings.sql_library_dir = wb.settings_form.sql_library_edit.clone();
                        wb.config.settings.socks_proxy_host = wb.settings_form.socks_proxy_host_edit.trim().to_string();
                        wb.config.settings.socks_proxy_port = wb.settings_form.socks_proxy_port_edit.parse().unwrap_or(1080).clamp(1, 65535);
                        wb.config.settings.http_proxy_host = wb.settings_form.http_proxy_host_edit.trim().to_string();
                        wb.config.settings.http_proxy_port = wb.settings_form.http_proxy_port_edit.parse().unwrap_or(0).clamp(0, 65535);
                        wb.persist();
                        let proxy_changed = old_socks != wb.config.settings.socks_proxy_host
                            || old_socks_port != wb.config.settings.socks_proxy_port
                            || old_http != wb.config.settings.http_proxy_host
                            || old_http_port != wb.config.settings.http_proxy_port;
                        if proxy_changed {
                            wb.restart_bridge();
                        }
                        wb.toast = Some((if proxy_changed {
                            "偏好已保存，代理变更已重启 JDBC 桥接"
                        } else {
                            "偏好已保存"
                        }.into(), false));
                    }
                });
            });

            // ---- Keyboard shortcuts ----
            ui.card().w_fill().children(|ui| {
                ui.column().w_fill().gap(8).p(12).children(|ui| {
                    ui.row().w_fill().items_center().children(|ui| {
                        ui.text("快捷键").font_medium();
                        ui.spacer();
                        if ui.button("全部恢复默认").small().clicked() {
                            crate::shortcuts::reset_all(wb);
                            wb.toast = Some(("已恢复全部默认快捷键".into(), false));
                        }
                    });
                    ui.text("点击「修改…」后按下组合键（需含 Ctrl / Alt / Shift，或 F1–F12），Esc 取消录制；也可「禁用」单项或「恢复默认」。修改立即生效并保存到配置文件。Ctrl/Cmd+S 保留给「保存数据 / 结构改动」，Ctrl/Cmd+A/C/X/V/Z 保留给文本编辑，这两类按键不可绑定；恢复默认时会自动解除与之撞键的其它动作。")
                        .text_sm().muted();
                    ui.row().w_fill().gap(8).px(8).py(4).items_center().children(|ui| {
                        ui.text("功能").w(220).text_sm().muted();
                        ui.text("分类").w(90).text_sm().muted();
                        ui.text("快捷键").w(160).text_sm().muted();
                        ui.text("操作").text_sm().muted();
                    });
                    ui.separator();
                    for &action in crate::shortcuts::Action::ALL {
                        let capturing = wb.shortcut_capture == Some(action);
                        let configured = crate::shortcuts::shortcut(&wb.config.settings, action);
                        let modified = wb.config.settings.keybindings.contains_key(action.id());
                        ui.row().w_fill().gap(8).px(8).py(3).items_center().children(|ui| {
                            ui.text(action.label()).w(220).text_sm();
                            ui.text(action.group()).w(90).text_sm().muted();
                            if capturing {
                                ui.text("请按下组合键…（Esc 取消）").w(160).text_sm();
                                if ui.button("取消").small().clicked() {
                                    wb.shortcut_capture = None;
                                }
                            } else {
                                ui.text(crate::shortcuts::display(&wb.config.settings, action))
                                    .w(160).mono().text_sm();
                                if ui.button("修改…").small().clicked() {
                                    wb.shortcut_capture = Some(action);
                                }
                                if configured.is_some() {
                                    if ui.button("禁用").small().ghost().clicked() {
                                        crate::shortcuts::disable(wb, action);
                                        wb.toast = Some((format!("已禁用「{}」的快捷键", action.label()), false));
                                    }
                                }
                                if modified {
                                    if ui.button("恢复默认").small().ghost().clicked() {
                                        let message = crate::shortcuts::reset(wb, action);
                                        wb.toast = Some((message, false));
                                    }
                                }
                            }
                        });
                    }
                });
            });

            ui.text(format!("配置文件: {}", crate::config::config_path().display()))
                .text_sm()
                .muted();
            ui.text(format!(
                "运行环境: Java {} ({}) · {} / {} · 桥接 {}",
                wb.info.java_version,
                wb.info.java_vendor,
                wb.info.os_name,
                wb.info.os_arch,
                wb.info.bridge_version
            ))
            .text_sm()
            .muted();
        });
    });
}

fn apply_settings(wb: &mut Workbench) {
    wb.store_driver_class_edit();
    wb.config.settings.java_path = wb.settings_form.java_edit.trim().to_string();
    wb.config.settings.driver_bindings = wb.settings_form.driver_bindings.clone();
    wb.config.settings.driver_classes = wb.settings_form.driver_classes.clone();
    wb.persist();
    // Restart right here: CPUI only runs `App::update` on wake events, so a deferred restart
    // never happened and the newly added JARs stayed invisible until the tool was restarted.
    wb.status = "正在应用 Java / JDBC 驱动设置…".into();
    wb.restart_bridge();
}
