use super::{
    danger_btn, field_label, helper_caption, input_box, modal_header, primary_btn, secondary_btn,
    toggle_row_with_hint, wrap_centered_modal,
};
use crate::ui::{
    app::{ModalState, SettingsDraft, ShelfApp},
    theme::{
        BG_CARD, BG_DEEPEST, BG_RAISED, FONT_MONO, SEMANTIC_NEGATIVE, SEMANTIC_POSITIVE,
        TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, c, floating_shadow, hairline_default,
        hairline_hover, svg_icon,
    },
};
use gpui::{prelude::*, *};
use shelf::{core::storage, platform};
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
struct NormalizedSettings {
    catalog_url: Option<String>,
    apps_dir: Option<PathBuf>,
    shelf_self_repo: Option<String>,
}

fn normalize_settings_inputs(
    root: &Path,
    catalog_url_raw: &str,
    apps_dir_raw: &str,
    self_repo_raw: &str,
) -> Result<NormalizedSettings, String> {
    let cat_url = catalog_url_raw.trim();
    let catalog_url = if cat_url.is_empty() {
        None
    } else {
        shelf::core::github::validate_https_url(cat_url)?;
        Some(cat_url.to_string())
    };

    let apps_dir_trimmed = apps_dir_raw.trim();
    let apps_dir = if apps_dir_trimmed.is_empty() {
        None
    } else {
        let candidate = PathBuf::from(apps_dir_trimmed);
        if candidate == root.join("apps") {
            None
        } else {
            Some(candidate)
        }
    };

    let self_repo_trimmed = self_repo_raw.trim();
    let shelf_self_repo = if self_repo_trimmed.is_empty() {
        None
    } else {
        Some(shelf::core::model::normalize_repo_slug(self_repo_trimmed)?)
    };

    Ok(NormalizedSettings {
        catalog_url,
        apps_dir,
        shelf_self_repo,
    })
}

pub(super) fn render_settings_modal(
    app_state: &ShelfApp,
    draft: &SettingsDraft,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    let enable_community = draft.enable_community_apps;
    let check_startup = draft.check_on_startup;
    let create_shortcuts = draft.create_shortcuts;
    let show_advanced = draft.show_advanced;
    let token_configured = draft.token_configured;
    let clear_token_requested = draft.clear_token_requested;

    let community_count = app_state.apps.iter().filter(|a| !a.user_added).count();
    let my_apps_count = app_state.config.custom_apps.len();
    let hidden_apps = shelf::core::catalog::hidden_community_apps(
        &app_state.base_catalog,
        app_state.remote_catalog.as_ref(),
        &app_state.config.custom_apps,
        &app_state.config.hidden_app_ids,
    );
    let hidden_count = hidden_apps.len();
    let catalog_status = if !enable_community {
        "Community apps disabled".to_string()
    } else if app_state.syncing_catalog {
        "Syncing Community catalog".to_string()
    } else if app_state.remote_catalog.is_some() {
        format!("{community_count} community apps · synced")
    } else {
        format!("{community_count} community apps · built-in catalog")
    };

    let token_status_text = if clear_token_requested {
        ("Will remove saved token on save", c(SEMANTIC_NEGATIVE))
    } else if token_configured {
        ("Encrypted with Windows DPAPI", c(SEMANTIC_POSITIVE))
    } else {
        ("Not set", c(TEXT_MUTED))
    };

    let dialog = div()
        .id("settings-dialog")
        .w(px(560.))
        .max_w_full()
        .max_h(px(680.))
        .p(px(24.))
        .rounded(px(16.))
        .bg(c(BG_CARD))
        .border_1()
        .border_color(hairline_default())
        .shadow(floating_shadow())
        .flex()
        .flex_col()
        .gap(px(16.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(modal_header("Settings", "close-settings", cx))
        .child(
            div()
                .id("settings-scroll-body")
                .flex_1()
                .overflow_y_scroll()
                .pr(px(4.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(field_label("Install folder"))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(8.))
                                .child(input_box(&draft.apps_dir_input).flex_1())
                                .child(secondary_btn(
                                    "settings-browse-dir",
                                    "Browse",
                                    cx.listener(|s, _, window, cx| {
                                        s.browse_apps_dir(window, cx);
                                    }),
                                ))
                                .child(secondary_btn(
                                    "settings-open-dir",
                                    "Open",
                                    cx.listener(|s, _, _, _| {
                                        let _ = platform::open_folder_in_explorer(&s.paths.apps_dir);
                                    }),
                                ))
                                .child(secondary_btn(
                                    "settings-reset-dir",
                                    "Reset",
                                    cx.listener(|s, _, window, cx| {
                                        let default_apps = s.paths.root.join("apps");
                                        let val = default_apps.display().to_string();
                                        if let ModalState::Settings(d) = &s.modal {
                                            d.apps_dir_input
                                                .update(cx, |inp, cx| inp.set_value(val, window, cx));
                                        }
                                        cx.notify();
                                    }),
                                )),
                        )
                        .child(helper_caption("Where Shelf installs portable apps")),
                )
                .child(
                    div()
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(c(BG_DEEPEST))
                        .border_1()
                        .border_color(hairline_default())
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(toggle_row_with_hint(
                            "toggle-startup",
                            "Check for updates on startup",
                            "Checks GitHub Releases automatically when Shelf opens",
                            check_startup,
                            cx.listener(|s, _, _, cx| {
                                if let ModalState::Settings(d) = &mut s.modal {
                                    d.check_on_startup = !d.check_on_startup;
                                }
                                cx.notify();
                            }),
                        ))
                        .child(div().h(px(1.)).bg(hairline_default()))
                        .child(toggle_row_with_hint(
                            "toggle-shortcuts",
                            "Start Menu shortcuts",
                            "Creates Windows Start Menu entries for portable apps",
                            create_shortcuts,
                            cx.listener(|s, _, _, cx| {
                                if let ModalState::Settings(d) = &mut s.modal {
                                    d.create_shortcuts = !d.create_shortcuts;
                                }
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    div()
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(c(BG_DEEPEST))
                        .border_1()
                        .border_color(hairline_default())
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(toggle_row_with_hint(
                            "toggle-community",
                            "Enable Community apps",
                            "Show and sync open-source Windows apps from the main Community catalog",
                            enable_community,
                            cx.listener(|s, _, _, cx| {
                                if let ModalState::Settings(d) = &mut s.modal {
                                    d.enable_community_apps = !d.enable_community_apps;
                                }
                                cx.notify();
                            }),
                        ))
                        .child(div().h(px(1.)).bg(hairline_default()))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .font_family(FONT_MONO)
                                        .text_size(px(12.))
                                        .text_color(c(TEXT_MUTED))
                                        .child(format!(
                                            "{catalog_status} · {my_apps_count} in My Apps"
                                        )),
                                )
                                .when(enable_community, |el| {
                                    el.child(secondary_btn(
                                        "settings-sync-catalog",
                                        "Sync now",
                                        cx.listener(|s, _, _, cx| {
                                            s.start_check_all_updates();
                                            cx.notify();
                                        }),
                                    ))
                                }),
                        )
                        .when(!hidden_apps.is_empty(), |el| {
                            el.child(div().h(px(1.)).bg(hairline_default()))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(12.))
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(c(TEXT_SECONDARY))
                                                .child(format!(
                                                    "Hidden community apps ({hidden_count})"
                                                )),
                                        )
                                        .child(secondary_btn(
                                            "settings-restore-all-hidden",
                                            "Restore all",
                                            cx.listener(|s, _, _, cx| {
                                                s.restore_all_community_apps();
                                                cx.notify();
                                            }),
                                        )),
                                )
                                .child(
                                    div().flex().flex_row().flex_wrap().gap(px(6.)).children(
                                        hidden_apps.into_iter().map(|(id, label)| {
                                            let id_restore = id.clone();
                                            div()
                                                .id(SharedString::from(format!(
                                                    "restore-hidden-{id}"
                                                )))
                                                .h(px(28.))
                                                .px(px(10.))
                                                .rounded(px(6.))
                                                .bg(c(BG_RAISED))
                                                .border_1()
                                                .border_color(hairline_default())
                                                .hover(|s| s.border_color(hairline_hover()))
                                                .cursor_pointer()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.))
                                                .text_size(px(12.))
                                                .on_click(cx.listener(move |s, _, _, cx| {
                                                    s.restore_community_app(&id_restore);
                                                    cx.notify();
                                                }))
                                                .child(
                                                    div()
                                                        .text_color(c(TEXT_PRIMARY))
                                                        .child(label),
                                                )
                                                .child(
                                                    div()
                                                        .text_color(c(SEMANTIC_POSITIVE))
                                                        .child("Restore"),
                                                )
                                        }),
                                    ),
                                )
                        }),
                )
                .child(
                    div()
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(c(BG_DEEPEST))
                        .border_1()
                        .border_color(hairline_default())
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.))
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(c(TEXT_PRIMARY))
                                                .child("My Apps backup"),
                                        )
                                        .child(helper_caption(
                                            "Exports your personal app list only — never tokens or secrets",
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(8.))
                                        .child(secondary_btn(
                                            "settings-export",
                                            "Export",
                                            cx.listener(|s, _, window, cx| {
                                                s.export_my_apps_dialog(window, cx);
                                            }),
                                        ))
                                        .child(secondary_btn(
                                            "settings-import",
                                            "Import",
                                            cx.listener(|s, _, window, cx| {
                                                s.import_my_apps_dialog(window, cx);
                                            }),
                                        )),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("settings-advanced-toggle")
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(8.))
                        .bg(c(BG_RAISED))
                        .border_1()
                        .border_color(hairline_default())
                        .hover(|s| s.border_color(hairline_hover()))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let ModalState::Settings(d) = &mut s.modal {
                                d.show_advanced = !d.show_advanced;
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .child(svg_icon(
                                    if show_advanced {
                                        "chevron-down"
                                    } else {
                                        "chevron-right"
                                    },
                                    14.,
                                    c(TEXT_SECONDARY),
                                ))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child("Advanced"),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(TEXT_MUTED))
                                .child("GitHub token, catalog feed, cache"),
                        ),
                )
                .when(show_advanced, |el| {
                    el.child(
                        div()
                            .p(px(16.))
                            .rounded(px(8.))
                            .bg(c(BG_DEEPEST))
                            .border_1()
                            .border_color(hairline_default())
                            .flex()
                            .flex_col()
                            .gap(px(16.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .child(field_label("GitHub token (optional)"))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(4.))
                                                    .child(svg_icon(
                                                        "shield",
                                                        12.,
                                                        token_status_text.1,
                                                    ))
                                                    .child(
                                                        div()
                                                            .text_size(px(11.))
                                                            .text_color(token_status_text.1)
                                                            .child(token_status_text.0),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap(px(8.))
                                            .child(input_box(&draft.token_input).flex_1())
                                            .when(
                                                token_configured && !clear_token_requested,
                                                |row| {
                                                    row.child(danger_btn(
                                                        "settings-clear-token",
                                                        "Remove",
                                                        cx.listener(|s, _, window, cx| {
                                                            if let ModalState::Settings(d) =
                                                                &mut s.modal
                                                            {
                                                                d.clear_token_requested = true;
                                                                d.token_input.update(
                                                                    cx,
                                                                    |inp, cx| {
                                                                        inp.set_value(
                                                                            "", window, cx,
                                                                        );
                                                                    },
                                                                );
                                                            }
                                                            cx.notify();
                                                        }),
                                                    ))
                                                },
                                            ),
                                    )
                                    .child(helper_caption(
                                        "Not required for public apps. Add a token only if you track private repositories or hit GitHub's 60 requests per hour limit. Stored encrypted with Windows DPAPI.",
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(field_label("Custom catalog URL"))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap(px(8.))
                                            .child(input_box(&draft.catalog_url_input).flex_1())
                                            .child(secondary_btn(
                                                "settings-reset-cat",
                                                "Reset",
                                                cx.listener(|s, _, window, cx| {
                                                    if let ModalState::Settings(d) = &s.modal {
                                                        d.catalog_url_input.update(
                                                            cx,
                                                            |inp, cx| {
                                                                inp.set_value("", window, cx);
                                                            },
                                                        );
                                                    }
                                                    cx.notify();
                                                }),
                                            )),
                                    )
                                    .child(helper_caption(
                                        "Optional HTTPS feed URL overriding the built-in Community catalog",
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(field_label("Self-update repository"))
                                    .child(input_box(&draft.self_repo_input))
                                    .child(helper_caption(
                                        "Optional owner/repo used to check for Shelf updates",
                                    )),
                            )
                            .child(
                                div()
                                    .pt(px(8.))
                                    .border_t_1()
                                    .border_color(hairline_default())
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .font_family(FONT_MONO)
                                            .text_size(px(11.))
                                            .text_color(c(TEXT_MUTED))
                                            .truncate()
                                            .child(format!("Data: {}", app_state.paths.root.display())),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap(px(8.))
                                            .child(secondary_btn(
                                                "settings-open-data",
                                                "Data folder",
                                                cx.listener(|s, _, _, _| {
                                                    let _ = platform::open_folder_in_explorer(
                                                        &s.paths.root,
                                                    );
                                                }),
                                            ))
                                            .child(secondary_btn(
                                                "settings-clear-cache",
                                                "Clear cache",
                                                cx.listener(|s, _, _, _| {
                                                    s.clear_app_cache();
                                                }),
                                            )),
                                    ),
                            ),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap(px(8.))
                .child(secondary_btn(
                    "settings-cancel",
                    "Cancel",
                    cx.listener(|s, _, _, cx| {
                        s.modal = ModalState::None;
                        cx.notify();
                    }),
                ))
                .child(primary_btn(
                    "settings-save",
                    "Save settings",
                    cx.listener(|s, _, _, cx| {
                        if s.config_load_failed {
                            s.set_toast(storage::CONFIG_WRITE_BLOCKED_MSG, true);
                            cx.notify();
                            return;
                        }
                        let ModalState::Settings(d) = &s.modal else {
                            return;
                        };
                        let cat_url = d.catalog_url_input.read(cx).value().to_string();
                        let apps_dir = d.apps_dir_input.read(cx).value().to_string();
                        let new_token = d.token_input.read(cx).value().trim().to_string();
                        let self_repo = d.self_repo_input.read(cx).value().to_string();
                        let enable_community = d.enable_community_apps;
                        let check_on_startup = d.check_on_startup;
                        let create_shortcuts = d.create_shortcuts;
                        let clear_token_requested = d.clear_token_requested;

                        let normalized = match normalize_settings_inputs(
                            &s.paths.root,
                            &cat_url,
                            &apps_dir,
                            &self_repo,
                        ) {
                            Ok(vals) => vals,
                            Err(err) => {
                                s.set_toast(err, true);
                                cx.notify();
                                return;
                            }
                        };

                        let next_paths = s.paths.with_apps_dir(normalized.apps_dir.as_deref());
                        if let Err(err) = next_paths.ensure_dirs() {
                            s.set_toast(err, true);
                            cx.notify();
                            return;
                        }

                        let mut next_config = s.config.clone();
                        next_config.catalog_url = normalized.catalog_url;
                        next_config.apps_dir = normalized.apps_dir;
                        next_config.shelf_self_repo = normalized.shelf_self_repo;
                        next_config.enable_community_apps = enable_community;
                        next_config.check_updates_on_startup = check_on_startup;
                        next_config.create_start_menu_shortcuts = create_shortcuts;

                        let token_res = if !new_token.is_empty() {
                            match storage::save_github_token(&next_paths, Some(&new_token)) {
                                Ok(()) => {
                                    next_config.github_token = Some(new_token.clone());
                                    s.config.github_token = Some(new_token);
                                    Ok(())
                                }
                                Err(e) => Err(e),
                            }
                        } else if clear_token_requested {
                            match storage::save_github_token(&next_paths, None) {
                                Ok(()) => {
                                    next_config.github_token = None;
                                    s.config.github_token = None;
                                    Ok(())
                                }
                                Err(e) => Err(e),
                            }
                        } else {
                            Ok(())
                        };

                        if let Err(err) = token_res {
                            s.set_toast(err, true);
                            cx.notify();
                            return;
                        }

                        match storage::save_config_guarded(
                            &next_paths,
                            &next_config,
                            s.config_load_failed,
                        ) {
                            Ok(()) => {
                                s.config = next_config;
                                s.paths = next_paths;
                                s.modal = ModalState::None;
                                s.rebuild_merged_apps();
                                s.spawn_icon_fetches();
                                s.start_check_all_updates();
                                s.start_check_shelf_update();
                                s.set_toast("Settings saved", false);
                            }
                            Err(err) => s.set_toast(err, true),
                        }
                        cx.notify();
                    }),
                )),
        );

    wrap_centered_modal("settings", dialog, cx)
}

#[cfg(test)]
mod tests {
    use super::normalize_settings_inputs;
    use std::path::{Path, PathBuf};

    #[test]
    fn normalize_settings_inputs_validates_urls_repos_and_default_apps_dir() {
        let root = Path::new(r"C:\ShelfData");
        let default_apps = root.join("apps");

        let normalized = normalize_settings_inputs(
            root,
            " https://example.com/catalog.json ",
            &default_apps.display().to_string(),
            "https://github.com/devDocs404/Shelf.git",
        )
        .unwrap();
        assert_eq!(
            normalized.catalog_url.as_deref(),
            Some("https://example.com/catalog.json")
        );
        assert_eq!(normalized.apps_dir, None);
        assert_eq!(
            normalized.shelf_self_repo.as_deref(),
            Some("devDocs404/Shelf")
        );

        let custom = normalize_settings_inputs(root, "", r"D:\PortableApps", "").unwrap();
        assert_eq!(custom.apps_dir, Some(PathBuf::from(r"D:\PortableApps")));

        assert!(normalize_settings_inputs(root, "http://example.com/cat.json", "", "").is_err());
        assert!(normalize_settings_inputs(root, "", "", "not-a-repo").is_err());
    }
}
