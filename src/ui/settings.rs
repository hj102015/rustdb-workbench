use cpui::{FileDialog, IconName, TableColumn, Ui};

use crate::app::{DriverStatus, Workbench};
use crate::bridge::discover;
use crate::db_icons;
use crate::ui::connections::{PRESETS, icon_select, preset_by_label};

pub fn render(wb: &mut Workbench, ui: &mut Ui<'_>) {
    ui.scroll().w_fill().h_fill().children(|ui| {
        ui.column().w_fill().gap(14).p(16).children(|ui| {
            ui.heading(crate::i18n::tr("s0051"));
            ui.text(crate::i18n::tr("s0554")).muted();

            // ---- Java path ----
            ui.card().w_fill().children(|ui| {
                ui.column().w_fill().gap(8).p(12).children(|ui| {
                    ui.text(crate::i18n::tr("s0555")).font_medium();
                    ui.text(crate::i18n::tr("s0556")).text_sm().muted();
                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.text_input(&mut wb.settings_form.java_edit)
                            .placeholder(crate::i18n::tr("s0557"));
                        if ui.button(crate::i18n::tr("s0293")).small().clicked() {
                            ui.show_file_dialog(
                                "choose_java",
                                FileDialog::open_file().title(crate::i18n::tr("s0558")),
                            );
                        }
                        if ui.button(crate::i18n::tr("s0559")).small().clicked() {
                            wb.settings_form.java_edit.clear();
                        }
                        if ui
                            .button(crate::i18n::tr("s0101"))
                            .icon(IconName::Check)
                            .small()
                            .clicked()
                        {
                            let path = wb.settings_form.java_edit.trim().to_string();
                            let resolved = discover::resolve_java(&path);
                            wb.toast = Some(match resolved {
                                Some(p) => (
                                    crate::i18n::tr_args(
                                        "s0900",
                                        &[
                                            ("arg0", &p.display()),
                                            ("arg1", &discover::java_version(&p)),
                                        ],
                                    ),
                                    false,
                                ),
                                None => (crate::i18n::tr("s0560"), true),
                            });
                        }
                    });
                    let resolved = discover::resolve_java(&wb.settings_form.java_edit);
                    match resolved {
                        Some(p) => {
                            ui.text(crate::i18n::tr_args(
                                "s0901",
                                &[
                                    ("arg0", &p.display()),
                                    ("arg1", &discover::java_version(&p)),
                                ],
                            ))
                            .text_sm()
                            .muted();
                        }
                        None => {
                            ui.alert(crate::i18n::tr("s0561")).danger();
                        }
                    }
                });
            });

            if let Some(paths) = ui.file_dialog_result("choose_java")
                && let Some(path) = paths.first()
            {
                wb.settings_form.java_edit = path.to_string_lossy().into_owned();
            }

            // ---- JDBC driver manager: database type -> JARs ----
            ui.card().w_fill().children(|ui| {
                ui.column().w_fill().gap(10).p(12).children(|ui| {
                    ui.text(crate::i18n::tr("s0562")).font_medium();
                    ui.text(crate::i18n::tr("s0563")).text_sm().muted();

                    let mut type_keys: Vec<String> = PRESETS[..PRESETS.len() - 1]
                        .iter()
                        .map(|(label, _, _)| (*label).to_string())
                        .collect();
                    if wb
                        .settings_form
                        .driver_bindings
                        .contains_key(crate::config::LEGACY_DRIVER_GROUP)
                    {
                        type_keys.push(crate::config::LEGACY_DRIVER_GROUP.to_string());
                    }
                    let types: Vec<(usize, String)> = type_keys
                        .iter()
                        .enumerate()
                        .map(|(i, key)| {
                            let label = if key == crate::config::LEGACY_DRIVER_GROUP {
                                crate::i18n::tr("s0564").to_string()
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
                        ui.text(crate::i18n::tr("s0263")).w(96).text_sm().muted();
                        if icon_select(
                            ui,
                            &mut selected,
                            &types,
                            |i| db_icons::icon_for_db_type(&type_keys[*i]),
                            &mut wb.icon_select_query,
                            Some(220.0),
                        ) {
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
                        ui.text(crate::i18n::tr("s0247")).w(96).text_sm().muted();
                        ui.text_input(&mut wb.settings_form.driver_class_edit)
                            .mono()
                            .w(360)
                            .placeholder(if preset_default.is_empty() {
                                crate::i18n::tr("s0565")
                            } else {
                                preset_default.to_string()
                            });
                        if preset_default.is_empty() {
                            ui.text(crate::i18n::tr("s0566")).text_sm().muted();
                        } else {
                            ui.text(crate::i18n::tr_args("s0902", &[("arg0", &preset_default)]))
                                .text_sm()
                                .muted();
                        }
                    });
                    ui.text(crate::i18n::tr_args(
                        "s0903",
                        &[(
                            "arg0",
                            &if expected.is_empty() {
                                crate::i18n::tr("s0567")
                            } else {
                                expected.to_string()
                            },
                        )],
                    ))
                    .text_sm()
                    .muted();
                    let status = match wb.driver_status(&db_type) {
                        DriverStatus::Ready => {
                            crate::i18n::tr_args("s0904", &[("arg0", &expected)])
                        }
                        DriverStatus::MissingJar => crate::i18n::tr("s0568"),
                        DriverStatus::MissingClass => {
                            crate::i18n::tr_args("s0905", &[("arg0", &expected)])
                        }
                    };
                    ui.row().w_fill().gap(6).items_center().children(|ui| {
                        ui.image(
                            db_icons::bitmap_for_db_type(&db_type)
                                .unwrap_or(db_icons::generic_bitmap()),
                        )
                        .size(18, 18);
                        ui.text(status).text_sm();
                    });

                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.text_input(&mut wb.settings_form.driver_path_edit)
                            .placeholder(crate::i18n::tr("s0569"));
                        if ui.button(crate::i18n::tr("s0570")).small().clicked() {
                            let path = wb.settings_form.driver_path_edit.trim().to_string();
                            if !path.is_empty() {
                                wb.add_driver_binding(&db_type, path);
                                wb.settings_form.driver_path_edit.clear();
                            }
                        }
                    });
                    ui.row().w_fill().gap(8).children(|ui| {
                        if ui.button(crate::i18n::tr("s0571")).small().clicked() {
                            ui.show_file_dialog(
                                "choose_driver_dir",
                                FileDialog::open_folder().title(crate::i18n::tr("s0572")),
                            );
                        }
                        if ui.button(crate::i18n::tr("s0573")).small().clicked() {
                            ui.show_file_dialog(
                                "choose_driver_jar",
                                FileDialog::open_file().filter(crate::i18n::tr("s0574"), &["jar"]),
                            );
                        }
                        if ui.button(crate::i18n::tr("s0575")).small().clicked() {
                            wb.settings_form.driver_bindings.remove(&db_type);
                        }
                        ui.spacer();
                        if ui
                            .button(crate::i18n::tr("s0576"))
                            .icon(IconName::Refresh)
                            .primary()
                            .small()
                            .clicked()
                        {
                            apply_settings(wb);
                        }
                    });

                    let paths = wb
                        .settings_form
                        .driver_bindings
                        .get(&db_type)
                        .cloned()
                        .unwrap_or_default();
                    if paths.is_empty() {
                        ui.text(crate::i18n::tr("s0577")).text_sm().muted();
                    } else {
                        let mut remove_idx = None;
                        for (idx, path) in paths.iter().enumerate() {
                            ui.row().w_fill().gap(8).items_center().children(|ui| {
                                ui.text(path).mono().text_sm();
                                ui.spacer();
                                if ui.button(crate::i18n::tr("s0578")).small().clicked() {
                                    remove_idx = Some(idx);
                                }
                            });
                        }
                        if let Some(idx) = remove_idx
                            && let Some(list) = wb.settings_form.driver_bindings.get_mut(&db_type)
                            && idx < list.len()
                        {
                            list.remove(idx);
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
                        ui.text(crate::i18n::tr("s0579")).text_sm().muted();
                    }
                });
            });

            if let Some(paths) = ui.file_dialog_result("choose_driver_dir")
                && let Some(path) = paths.first()
            {
                let db_type = wb.settings_form.driver_type.clone();
                wb.add_driver_binding(&db_type, path.to_string_lossy().into_owned());
            }
            if let Some(paths) = ui.file_dialog_result("choose_driver_jar")
                && let Some(path) = paths.first()
            {
                let db_type = wb.settings_form.driver_type.clone();
                wb.add_driver_binding(&db_type, path.to_string_lossy().into_owned());
            }

            // ---- Detected drivers ----
            ui.card().w_fill().children(|ui| {
                ui.column().w_fill().gap(8).p(12).children(|ui| {
                    ui.text(crate::i18n::tr("s0580")).font_medium();
                    let i18n_col_s0263 = crate::i18n::tr("s0263");
                    let i18n_col_s0247 = crate::i18n::tr("s0247");
                    let i18n_col_s0581 = crate::i18n::tr("s0581");
                    let i18n_col_s0582 = crate::i18n::tr("s0582");
                    let i18n_col_s0583 = crate::i18n::tr("s0583");
                    let cols = [
                        TableColumn::new(&i18n_col_s0263).w(140),
                        TableColumn::new(&i18n_col_s0247).w(240),
                        TableColumn::new(&i18n_col_s0581).w(80),
                        TableColumn::new(&i18n_col_s0582).w(70),
                        TableColumn::new(&i18n_col_s0583),
                    ];
                    ui.table(&cols, wb.drivers.len()).h(180).show(|row, i| {
                        let d = &wb.drivers[i];
                        row.text(&d.group);
                        row.text(&d.class_name).mono();
                        row.text(format!("{}.{}", d.jdbc_major, d.jdbc_minor));
                        row.text(if d.jdbc_compliant {
                            crate::i18n::tr("s0254")
                        } else {
                            crate::i18n::tr("s0584")
                        });
                        row.text(&d.jar).muted();
                    });
                });
            });

            // ---- Preferences ----
            ui.card().w_fill().children(|ui| {
                ui.column().w_fill().gap(10).p(12).children(|ui| {
                    ui.text(crate::i18n::tr("s0585")).font_medium();
                    let options = [
                        ("system".to_string(), crate::i18n::tr("s0137")),
                        ("light".to_string(), crate::i18n::tr("s0586")),
                        ("dark".to_string(), crate::i18n::tr("s0587")),
                    ];
                    ui.row().gap(8).children(|ui| {
                        ui.text(crate::i18n::tr("s0588")).w(120);
                        ui.select(&mut wb.settings_form.appearance_edit, &options)
                            .w(180);
                        ui.text(crate::i18n::tr("s0589")).w(80);
                        let palettes: Vec<(String, String)> = crate::palette::PALETTES
                            .iter()
                            .map(|p| (p.id.to_string(), crate::palette::display_name(p.id)))
                            .collect();
                        ui.select(&mut wb.settings_form.palette_edit, &palettes)
                            .w(160);
                    });
                    ui.row().gap(8).children(|ui| {
                        ui.text(crate::i18n::tr("s0590")).w(120);
                        let lang_options: Vec<(String, String)> = crate::i18n::language_options();
                        ui.select(&mut wb.settings_form.language_edit, &lang_options)
                            .w(180);
                    });
                    ui.row().gap(8).children(|ui| {
                        ui.text(crate::i18n::tr("s0591")).w(120);
                        ui.text_input(&mut wb.settings_form.page_size_edit).w(100);
                    });
                    ui.row().gap(8).children(|ui| {
                        ui.text(crate::i18n::tr("s0592")).w(120);
                        ui.text_input(&mut wb.settings_form.timeout_edit).w(100);
                    });
                    ui.checkbox(
                        &mut wb.settings_form.confirm_production_edit,
                        crate::i18n::tr("s0593"),
                    );
                    ui.checkbox(
                        &mut wb.settings_form.save_passwords_edit,
                        crate::i18n::tr("s0594"),
                    );
                    ui.checkbox(
                        &mut wb.settings_form.encrypt_passwords_edit,
                        crate::i18n::tr("s0595"),
                    );
                    ui.checkbox(
                        &mut wb.settings_form.auto_reconnect_edit,
                        crate::i18n::tr("s0596"),
                    );
                    ui.row().gap(8).children(|ui| {
                        ui.text(crate::i18n::tr("s0597")).w(120);
                        ui.text_input(&mut wb.settings_form.sql_library_edit)
                            .placeholder(crate::i18n::tr("s0598"))
                            .w_fill();
                    });
                    ui.row().gap(8).children(|ui| {
                        ui.text(crate::i18n::tr("s0599")).w(120);
                        ui.text_input(&mut wb.settings_form.socks_proxy_host_edit)
                            .placeholder(crate::i18n::tr("s0600"))
                            .w(180);
                        ui.text_input(&mut wb.settings_form.socks_proxy_port_edit)
                            .w(80);
                    });
                    ui.row().gap(8).children(|ui| {
                        ui.text(crate::i18n::tr("s0601")).w(120);
                        ui.text_input(&mut wb.settings_form.http_proxy_host_edit)
                            .placeholder(crate::i18n::tr("s0600"))
                            .w(180);
                        ui.text_input(&mut wb.settings_form.http_proxy_port_edit)
                            .w(80);
                    });
                    ui.text(crate::i18n::tr("s0602")).text_sm().muted();

                    if ui
                        .button(crate::i18n::tr("s0603"))
                        .small()
                        .primary()
                        .clicked()
                    {
                        let old_socks = wb.config.settings.socks_proxy_host.clone();
                        let old_socks_port = wb.config.settings.socks_proxy_port;
                        let old_http = wb.config.settings.http_proxy_host.clone();
                        let old_http_port = wb.config.settings.http_proxy_port;
                        wb.config.settings.appearance = wb.settings_form.appearance_edit.clone();
                        wb.config.settings.theme_palette = wb.settings_form.palette_edit.clone();
                        wb.config.settings.language = wb.settings_form.language_edit.clone();
                        wb.config.settings.page_size = wb
                            .settings_form
                            .page_size_edit
                            .parse()
                            .unwrap_or(500)
                            .clamp(10, 10000);
                        wb.config.settings.query_timeout = wb
                            .settings_form
                            .timeout_edit
                            .parse()
                            .unwrap_or(30)
                            .clamp(1, 3600);
                        wb.config.settings.confirm_production =
                            wb.settings_form.confirm_production_edit;
                        wb.config.settings.save_passwords = wb.settings_form.save_passwords_edit;
                        wb.config.settings.encrypt_passwords =
                            wb.settings_form.encrypt_passwords_edit;
                        wb.config.settings.auto_reconnect = wb.settings_form.auto_reconnect_edit;
                        wb.config.settings.sql_library_dir =
                            wb.settings_form.sql_library_edit.clone();
                        wb.config.settings.socks_proxy_host =
                            wb.settings_form.socks_proxy_host_edit.trim().to_string();
                        wb.config.settings.socks_proxy_port = wb
                            .settings_form
                            .socks_proxy_port_edit
                            .parse()
                            .unwrap_or(1080)
                            .clamp(1, 65535);
                        wb.config.settings.http_proxy_host =
                            wb.settings_form.http_proxy_host_edit.trim().to_string();
                        wb.config.settings.http_proxy_port = wb
                            .settings_form
                            .http_proxy_port_edit
                            .parse()
                            .unwrap_or(0)
                            .clamp(0, 65535);
                        wb.persist();
                        let proxy_changed = old_socks != wb.config.settings.socks_proxy_host
                            || old_socks_port != wb.config.settings.socks_proxy_port
                            || old_http != wb.config.settings.http_proxy_host
                            || old_http_port != wb.config.settings.http_proxy_port;
                        if proxy_changed {
                            wb.restart_bridge();
                        }
                        wb.toast = Some((
                            if proxy_changed {
                                crate::i18n::tr("s0604")
                            } else {
                                crate::i18n::tr("s0605")
                            },
                            false,
                        ));
                    }
                });
            });

            // ---- Keyboard shortcuts ----
            ui.card().w_fill().children(|ui| {
                ui.column().w_fill().gap(8).p(12).children(|ui| {
                    ui.row().w_fill().items_center().children(|ui| {
                        ui.text(crate::i18n::tr("s0606")).font_medium();
                        ui.spacer();
                        if ui.button(crate::i18n::tr("s0607")).small().clicked() {
                            crate::shortcuts::reset_all(wb);
                            wb.toast = Some((crate::i18n::tr("s0608"), false));
                        }
                    });
                    ui.text(crate::i18n::tr("s0609")).text_sm().muted();
                    ui.row()
                        .w_fill()
                        .gap(8)
                        .px(8)
                        .py(4)
                        .items_center()
                        .children(|ui| {
                            ui.text(crate::i18n::tr("s0610")).w(220).text_sm().muted();
                            ui.text(crate::i18n::tr("s0611")).w(90).text_sm().muted();
                            ui.text(crate::i18n::tr("s0606")).w(160).text_sm().muted();
                            ui.text(crate::i18n::tr("s0612")).text_sm().muted();
                        });
                    ui.separator();
                    for &action in crate::shortcuts::Action::ALL {
                        let capturing = wb.shortcut_capture == Some(action);
                        let configured = crate::shortcuts::shortcut(&wb.config.settings, action);
                        let modified = wb.config.settings.keybindings.contains_key(action.id());
                        ui.row()
                            .w_fill()
                            .gap(8)
                            .px(8)
                            .py(3)
                            .items_center()
                            .children(|ui| {
                                ui.text(action.label()).w(220).text_sm();
                                ui.text(action.group()).w(90).text_sm().muted();
                                if capturing {
                                    ui.text(crate::i18n::tr("s0613")).w(160).text_sm();
                                    if ui.button(crate::i18n::tr("s0302")).small().clicked() {
                                        wb.shortcut_capture = None;
                                    }
                                } else {
                                    ui.text(crate::shortcuts::display(&wb.config.settings, action))
                                        .w(160)
                                        .mono()
                                        .text_sm();
                                    if ui.button(crate::i18n::tr("s0614")).small().clicked() {
                                        wb.shortcut_capture = Some(action);
                                    }
                                    if configured.is_some()
                                        && ui
                                            .button(crate::i18n::tr("s0615"))
                                            .small()
                                            .ghost()
                                            .clicked()
                                    {
                                        crate::shortcuts::disable(wb, action);
                                        wb.toast = Some((
                                            crate::i18n::tr_args(
                                                "s0906",
                                                &[("arg0", &action.label())],
                                            ),
                                            false,
                                        ));
                                    }
                                    if modified
                                        && ui
                                            .button(crate::i18n::tr("s0616"))
                                            .small()
                                            .ghost()
                                            .clicked()
                                    {
                                        let message = crate::shortcuts::reset(wb, action);
                                        wb.toast = Some((message, false));
                                    }
                                }
                            });
                    }
                });
            });

            ui.text(crate::i18n::tr_args(
                "s0866",
                &[("arg0", &crate::config::config_path().display())],
            ))
            .text_sm()
            .muted();
            ui.text(crate::i18n::tr_args(
                "s0907",
                &[
                    ("arg0", &wb.info.java_version),
                    ("arg1", &wb.info.java_vendor),
                    ("arg2", &wb.info.os_name),
                    ("arg3", &wb.info.os_arch),
                    ("arg4", &wb.info.bridge_version),
                ],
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
    wb.status = crate::i18n::tr("s0617");
    wb.restart_bridge();
}
