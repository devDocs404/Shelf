use super::{
    close_modal_btn, field_label, helper_caption, input_box, primary_btn, secondary_btn,
    toggle_row_with_hint, wrap_centered_modal,
};
use crate::ui::{
    app::{ModalState, SettingsDraft, SettingsSection, ShelfApp},
    motion,
    theme::{
        BG_CANVAS, BG_SELECTED, BG_SURFACE_SOFT, FONT_MONO, KeyboardFocus as _, PRIMARY,
        RADIUS_FULL, RADIUS_LG, RADIUS_MD, RADIUS_SM, SEMANTIC_NEGATIVE, SEMANTIC_POSITIVE,
        TEXT_INK, TEXT_MUTED, c, c_alpha, elevation_shadow, hairline_default, hairline_soft,
        svg_icon, sync_suite_theme,
    },
};
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;
use shelf::{
    core::{
        model::{MotionMode, ThemeMode, format_bytes},
        self_update, storage,
    },
    platform,
};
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

/// A row of choices where exactly one is picked.
fn segmented<T: Copy + PartialEq + 'static, const N: usize>(
    id: &'static str,
    options: [(T, &'static str); N],
    current: T,
    cx: &mut Context<ShelfApp>,
    pick: impl Fn(&mut ShelfApp, T, &mut Window, &mut Context<ShelfApp>) + Copy + 'static,
) -> Div {
    div()
        .flex_shrink_0()
        .h(px(36.))
        .p(px(3.))
        .rounded(px(RADIUS_FULL))
        .bg(c(BG_SURFACE_SOFT))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.))
        .children(options.map(|(value, label)| {
            let active = current == value;
            div()
                .id(SharedString::from(format!("{id}-{label}")))
                .h(px(30.))
                .px(px(14.))
                .rounded(px(RADIUS_FULL))
                .border_1()
                .border_color(c_alpha(BG_SURFACE_SOFT, 0.0))
                .keyboard_focus(PRIMARY)
                .when(active, |s| s.bg(c(BG_SELECTED)).shadow(elevation_shadow()))
                .flex()
                .items_center()
                .text_size(px(13.))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if active { c(TEXT_INK) } else { c(TEXT_MUTED) })
                .hover(|s| s.text_color(c(TEXT_INK)))
                .cursor_pointer()
                .on_click(cx.listener(move |s, _, window, cx| {
                    pick(s, value, window, cx);
                    cx.notify();
                }))
                .child(label)
        }))
}

pub(super) fn render_settings_modal(
    app_state: &ShelfApp,
    draft: &SettingsDraft,
    window: &mut Window,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    let section = draft.active_section;
    let theme_mode = draft.theme_mode;
    let use_suite_theme = draft.use_suite_theme;
    let enable_community = draft.enable_community_apps;
    let motion_mode = draft.motion_mode;
    let check_startup = draft.check_on_startup;
    let notify_on_updates = draft.notify_on_updates;
    let create_shortcuts = draft.create_shortcuts;
    let token_configured = draft.token_configured;
    let clear_token_requested = draft.clear_token_requested;
    let editing_token = draft.editing_token;

    let apps_dir_focused = draft
        .apps_dir_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let token_focused = draft
        .token_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let catalog_url_focused = draft
        .catalog_url_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let personal_url_focused = draft
        .personal_shelf_url_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let self_repo_focused = draft
        .self_repo_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let current_os = shelf::core::model::TargetOs::current();
    let personal_attached = app_state
        .config
        .personal_shelf_url
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty());
    let personal_total = app_state.personal_synced_apps.len();
    let personal_compat = app_state
        .personal_synced_apps
        .iter()
        .filter(|a| a.supports_os(current_os))
        .count();
    let personal_status_text = if app_state.syncing_personal_shelf {
        "Syncing personal shelf.json...".to_string()
    } else if let Some(err) = &app_state.personal_shelf_error {
        err.clone()
    } else if personal_attached {
        format!(
            "Synced · {personal_total} apps ({personal_compat} for {})",
            current_os.label()
        )
    } else {
        "Attach a GitHub repo, blob URL, raw URL, or Gist containing shelf.json".to_string()
    };
    let (shortcut_title, shortcut_hint) = match current_os {
        shelf::core::model::TargetOs::Windows => (
            "Start Menu shortcuts",
            "Creates Windows Start Menu entries for portable apps",
        ),
        shelf::core::model::TargetOs::Macos => (
            "Applications shortcuts",
            "Creates symlinks in ~/Applications for installed apps",
        ),
        shelf::core::model::TargetOs::Linux => (
            "App menu shortcuts",
            "Creates .desktop entries in ~/.local/share/applications",
        ),
    };
    let mod_key = crate::ui::app::mod_key_label();
    let secret_label = format!("ghp_•••••••• · {}", platform::secret_storage_label());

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
        "Syncing catalog...".to_string()
    } else if app_state.remote_catalog.is_some() {
        format!("{community_count} community · synced · {my_apps_count} personal")
    } else {
        format!("{community_count} community · built-in · {my_apps_count} personal")
    };

    let (token_status_label, token_status_color) = if clear_token_requested {
        ("Will revoke on save", c(SEMANTIC_NEGATIVE))
    } else if token_configured {
        ("Connected", c(SEMANTIC_POSITIVE))
    } else {
        ("Not set", c(TEXT_MUTED))
    };

    let (section_title, section_subtitle) = match section {
        SettingsSection::General => (
            "General",
            "Theme, startup checks, notifications, and install folder.",
        ),
        SettingsSection::Catalog => (
            "Catalog",
            "Community feed, personal Shelf sync, and hidden apps.",
        ),
        SettingsSection::GitHub => ("GitHub", "Personal access token and OS-encrypted storage."),
        SettingsSection::Storage => (
            "Storage",
            "Manage cached icons, metadata, and Shelf updates.",
        ),
        SettingsSection::Shortcuts => (
            "Shortcuts",
            "Keyboard navigation available everywhere in Shelf.",
        ),
    };

    let body = match section {
        SettingsSection::General => div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_INK))
                                    .child("Appearance"),
                            )
                            .child(helper_caption("Choose Shelf's color theme")),
                    )
                    .child(segmented(
                        "settings-theme",
                        [ThemeMode::Light, ThemeMode::Dark, ThemeMode::System]
                            .map(|mode| (mode, mode.label())),
                        theme_mode,
                        cx,
                        |s, mode, window, cx| {
                            if let ModalState::Settings(d) = &mut s.modal {
                                d.theme_mode = mode;
                            }
                            s.apply_theme(mode, window, cx);
                        },
                    )),
            )
            .child(divider())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_INK))
                                    .child("Motion"),
                            )
                            .child(helper_caption(match motion_mode {
                                MotionMode::System if app_state.system_reduced_motion => {
                                    "Off, because animations are off in your system settings"
                                }
                                MotionMode::System => "Follows your system settings",
                                MotionMode::Reduced => "Nothing slides or fades",
                                MotionMode::Full => "Always on, whatever your system settings say",
                            })),
                    )
                    .child(segmented(
                        "settings-motion",
                        [
                            (MotionMode::Full, "Full"),
                            (MotionMode::Reduced, "Reduced"),
                            (MotionMode::System, "System"),
                        ],
                        motion_mode,
                        cx,
                        |s, mode, _, _| {
                            if let ModalState::Settings(d) = &mut s.modal {
                                d.motion_mode = mode;
                            }
                            s.apply_motion_preference(mode);
                        },
                    )),
            )
            .child(divider())
            .child(toggle_row_with_hint(
                "toggle-suite-theme",
                "Use suite theme",
                "Takes colors from the theme file shared by the suite's apps",
                use_suite_theme,
                app_state.toggled_switch_id == Some("toggle-suite-theme"),
                app_state.switch_anim_gen,
                cx.listener(|s, _, window, cx| {
                    let ModalState::Settings(d) = &mut s.modal else {
                        return;
                    };
                    d.use_suite_theme = !d.use_suite_theme;
                    let (on, mode) = (d.use_suite_theme, d.theme_mode);
                    sync_suite_theme(on);
                    s.apply_theme(mode, window, cx);
                    s.record_switch_toggle("toggle-suite-theme");
                    cx.notify();
                }),
            ))
            .child(divider())
            .child(toggle_row_with_hint(
                "toggle-startup",
                "Check for updates on startup",
                "Automatically checks GitHub Releases when Shelf opens",
                check_startup,
                app_state.toggled_switch_id == Some("toggle-startup"),
                app_state.switch_anim_gen,
                cx.listener(|s, _, _, cx| {
                    if let ModalState::Settings(d) = &mut s.modal {
                        d.check_on_startup = !d.check_on_startup;
                    }
                    s.record_switch_toggle("toggle-startup");
                    cx.notify();
                }),
            ))
            .child(divider())
            .child(toggle_row_with_hint(
                "toggle-notify-updates",
                "Desktop notifications",
                "Notify when Shelf or installed apps have updates",
                notify_on_updates,
                app_state.toggled_switch_id == Some("toggle-notify-updates"),
                app_state.switch_anim_gen,
                cx.listener(|s, _, _, cx| {
                    if let ModalState::Settings(d) = &mut s.modal {
                        d.notify_on_updates = !d.notify_on_updates;
                    }
                    s.record_switch_toggle("toggle-notify-updates");
                    cx.notify();
                }),
            ))
            .child(divider())
            .child(toggle_row_with_hint(
                "toggle-shortcuts",
                shortcut_title,
                shortcut_hint,
                create_shortcuts,
                app_state.toggled_switch_id == Some("toggle-shortcuts"),
                app_state.switch_anim_gen,
                cx.listener(|s, _, _, cx| {
                    if let ModalState::Settings(d) = &mut s.modal {
                        d.create_shortcuts = !d.create_shortcuts;
                    }
                    s.record_switch_toggle("toggle-shortcuts");
                    cx.notify();
                }),
            ))
            .child(divider())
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
                            .child(input_box(&draft.apps_dir_input, apps_dir_focused).flex_1())
                            .child(secondary_btn(
                                "settings-browse-dir",
                                "Browse",
                                cx.listener(|s, _, window, cx| {
                                    s.browse_apps_dir(window, cx);
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(12.))
                            .text_size(px(12.))
                            .text_color(c(TEXT_MUTED))
                            .child("Where portable apps are extracted.")
                            .child(
                                div()
                                    .id("settings-open-dir")
                                    .text_color(c(TEXT_INK))
                                    .hover(|s| s.underline())
                                    .cursor_pointer()
                                    .on_click(cx.listener(|s, _, _, _| {
                                        let _ = platform::open_folder_in_explorer(&s.paths.apps_dir);
                                    }))
                                    .child("Open folder"),
                            )
                            .child(
                                div()
                                    .id("settings-reset-dir")
                                    .text_color(c(TEXT_INK))
                                    .hover(|s| s.underline())
                                    .cursor_pointer()
                                    .on_click(cx.listener(|s, _, window, cx| {
                                        let default_apps = s.paths.root.join("apps");
                                        let val = default_apps.display().to_string();
                                        if let ModalState::Settings(d) = &s.modal {
                                            d.apps_dir_input.update(cx, |inp, cx| {
                                                inp.set_value(val, window, cx)
                                            });
                                        }
                                        cx.notify();
                                    }))
                                    .child("Reset"),
                            ),
                    ),
            )
            .into_any_element(),

        SettingsSection::Catalog => div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(toggle_row_with_hint(
                "toggle-community",
                "Community apps",
                match current_os {
                    shelf::core::model::TargetOs::Windows => {
                        "Show and sync open-source Windows apps from the main catalog"
                    }
                    shelf::core::model::TargetOs::Macos => {
                        "Show and sync open-source macOS apps from the main catalog"
                    }
                    shelf::core::model::TargetOs::Linux => {
                        "Show and sync open-source Linux apps from the main catalog"
                    }
                },
                enable_community,
                app_state.toggled_switch_id == Some("toggle-community"),
                app_state.switch_anim_gen,
                cx.listener(|s, _, _, cx| {
                    if let ModalState::Settings(d) = &mut s.modal {
                        d.enable_community_apps = !d.enable_community_apps;
                    }
                    s.record_switch_toggle("toggle-community");
                    cx.notify();
                }),
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(FONT_MONO)
                            .text_size(px(12.))
                            .text_color(c(TEXT_MUTED))
                            .truncate()
                            .child(catalog_status),
                    )
                    .when(enable_community, |el| {
                        el.child(div().flex_shrink_0().child(secondary_btn(
                            "settings-sync-catalog",
                            "Sync now",
                            cx.listener(|s, _, _, cx| {
                                s.start_check_all_updates();
                                cx.notify();
                            }),
                        )))
                    }),
            )
            .child(divider())
            .child(
                div()
                    .p(px(14.))
                    .rounded(px(RADIUS_MD))
                    .bg(c(BG_SURFACE_SOFT))
                    .border_1()
                    .border_color(hairline_soft())
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(field_label("Personal Shelf Sync (GitHub shelf.json)"))
                            .when(personal_attached, |el| {
                                el.child(
                                    div()
                                        .id("settings-detach-personal-shelf")
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(SEMANTIC_NEGATIVE))
                                        .hover(|s| s.underline())
                                        .cursor_pointer()
                                        .on_click(cx.listener(|s, _, window, cx| {
                                            if let ModalState::Settings(d) = &s.modal {
                                                d.personal_shelf_url_input.update(cx, |inp, cx| {
                                                    inp.set_value("", window, cx);
                                                });
                                            }
                                            s.detach_personal_shelf();
                                            cx.notify();
                                        }))
                                        .child("Detach"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.))
                            .child(
                                input_box(&draft.personal_shelf_url_input, personal_url_focused)
                                    .flex_1(),
                            )
                            .child(secondary_btn(
                                "settings-sync-personal-shelf",
                                if app_state.syncing_personal_shelf {
                                    "Syncing..."
                                } else if personal_attached {
                                    "Sync now"
                                } else {
                                    "Validate & Attach"
                                },
                                cx.listener(|s, _, _, cx| {
                                    let url_val = match &s.modal {
                                        ModalState::Settings(d) => d
                                            .personal_shelf_url_input
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .to_string(),
                                        _ => return,
                                    };
                                    if url_val.is_empty() {
                                        s.set_toast(
                                            "Enter a GitHub repository or shelf.json URL",
                                            true,
                                        );
                                    } else {
                                        s.start_sync_personal_shelf(Some(url_val), true);
                                    }
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(if app_state.personal_shelf_error.is_some() {
                                c(SEMANTIC_NEGATIVE)
                            } else {
                                c(TEXT_MUTED)
                            })
                            .child(personal_status_text),
                    ),
            )
            .child(divider())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_INK))
                                    .child("My Apps backup"),
                            )
                            .child(helper_caption(
                                "Export or import your personal app list (no secrets)",
                            )),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .gap(px(8.))
                            .child(compact_secondary_btn(
                                "settings-export",
                                "Export",
                                cx.listener(|s, _, window, cx| {
                                    s.export_my_apps_dialog(window, cx);
                                }),
                            ))
                            .child(compact_secondary_btn(
                                "settings-import",
                                "Import",
                                cx.listener(|s, _, window, cx| {
                                    s.import_my_apps_dialog(window, cx);
                                }),
                            )),
                    ),
            )
            .when(!hidden_apps.is_empty(), |el| {
                el.child(divider()).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(TEXT_INK))
                                        .child(format!("Hidden apps ({hidden_count})")),
                                )
                                .child(
                                    div()
                                        .id("settings-restore-all-hidden")
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(TEXT_INK))
                                        .hover(|s| s.underline())
                                        .cursor_pointer()
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.restore_all_community_apps();
                                            cx.notify();
                                        }))
                                        .child("Restore all"),
                                ),
                        )
                        .children(hidden_apps.into_iter().map(|(id, label)| {
                            let id_restore = id.clone();
                            div()
                                .py(px(6.))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .border_b_1()
                                .border_color(hairline_soft())
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .text_color(c(TEXT_INK))
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("restore-hidden-{id}")))
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(SEMANTIC_POSITIVE))
                                        .hover(|s| s.underline())
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.restore_community_app(&id_restore);
                                            cx.notify();
                                        }))
                                        .child("Restore"),
                                )
                        })),
                )
            })
            .into_any_element(),

        SettingsSection::GitHub => div()
            .flex()
            .flex_col()
            .gap(px(14.))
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
                                    .child(svg_icon("shield", 12., token_status_color))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(token_status_color)
                                            .child(token_status_label),
                                    ),
                            ),
                    )
                    .child(
                        if token_configured && !clear_token_requested && !editing_token {
                            div()
                                .p(px(14.))
                                .rounded(px(RADIUS_MD))
                                .bg(c(BG_SURFACE_SOFT))
                                .border_1()
                                .border_color(hairline_soft())
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(10.))
                                        .child(svg_icon(
                                            "check-circle",
                                            18.,
                                            c(SEMANTIC_POSITIVE),
                                        ))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.))
                                                .child(
                                                    div()
                                                        .text_size(px(14.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(c(TEXT_INK))
                                                        .child("GitHub token connected"),
                                                )
                                                .child(
                                                    div()
                                                        .font_family(FONT_MONO)
                                                        .text_size(px(12.))
                                                        .text_color(c(TEXT_MUTED))
                                                        .truncate()
                                                        .child(secret_label),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(compact_secondary_btn(
                                            "settings-replace-token",
                                            "Replace",
                                            cx.listener(|s, _, window, cx| {
                                                if let ModalState::Settings(d) = &mut s.modal {
                                                    d.editing_token = true;
                                                    d.token_input
                                                        .update(cx, |inp, cx| inp.focus(window, cx));
                                                }
                                                cx.notify();
                                            }),
                                        ))
                                        .child(
                                            div()
                                                .id("settings-clear-token")
                                                .h(px(36.))
                                                .px(px(14.))
                                                .rounded(px(RADIUS_SM))
                                                .border_1()
                                                .border_color(c_alpha(SEMANTIC_NEGATIVE, 0.35))
                                                .hover(|s| s.bg(c_alpha(SEMANTIC_NEGATIVE, 0.08)))
                                                .cursor_pointer()
                                                .flex()
                                                .items_center()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(c(SEMANTIC_NEGATIVE))
                                                .on_click(cx.listener(|s, _, window, cx| {
                                                    if let ModalState::Settings(d) = &mut s.modal {
                                                        d.clear_token_requested = true;
                                                        d.editing_token = false;
                                                        d.token_input.update(cx, |inp, cx| {
                                                            inp.set_value("", window, cx);
                                                        });
                                                    }
                                                    cx.notify();
                                                }))
                                                .child("Revoke"),
                                        ),
                                )
                                .into_any_element()
                        } else if clear_token_requested {
                            div()
                                .p(px(14.))
                                .rounded(px(RADIUS_MD))
                                .bg(c_alpha(SEMANTIC_NEGATIVE, 0.08))
                                .border_1()
                                .border_color(c_alpha(SEMANTIC_NEGATIVE, 0.25))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(
                                            div()
                                                .text_size(px(14.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c(SEMANTIC_NEGATIVE))
                                                .child("GitHub token will be revoked"),
                                        )
                                        .child(helper_caption(
                                            "Click Save settings to remove it from this device.",
                                        )),
                                )
                                .child(div().flex_shrink_0().child(compact_secondary_btn(
                                    "settings-undo-revoke",
                                    "Undo",
                                    cx.listener(|s, _, _, cx| {
                                        if let ModalState::Settings(d) = &mut s.modal {
                                            d.clear_token_requested = false;
                                        }
                                        cx.notify();
                                    }),
                                )))
                                .into_any_element()
                        } else {
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .child(input_box(&draft.token_input, token_focused).flex_1())
                                .when(editing_token, |row| {
                                    row.child(secondary_btn(
                                        "settings-cancel-replace-token",
                                        "Cancel",
                                        cx.listener(|s, _, window, cx| {
                                            if let ModalState::Settings(d) = &mut s.modal {
                                                d.editing_token = false;
                                                d.token_input.update(cx, |inp, cx| {
                                                    inp.set_value("", window, cx);
                                                });
                                            }
                                            cx.notify();
                                        }),
                                    ))
                                })
                                .into_any_element()
                        },
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .flex_wrap()
                            .gap(px(10.))
                            .child(helper_caption(
                                "Needed for private repos, higher rate limits, and in-app Community requests.",
                            ))
                            .child(
                                div()
                                    .id("settings-create-token-link")
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_INK))
                                    .hover(|s| s.underline())
                                    .cursor_pointer()
                                    .on_click(|_, _, _| {
                                        let _ = platform::open_url(
                                            shelf::core::github::GITHUB_CREATE_TOKEN_URL,
                                        );
                                    })
                                    .child("Create token on GitHub")
                                    .child(svg_icon("external-link", 11., c(TEXT_INK))),
                            ),
                    ),
            )
            .child(divider())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(field_label_with_info(
                        "info-catalog-url",
                        "Custom catalog URL",
                        "Override Shelf's default Community catalog with your own HTTPS JSON feed. Leave empty to use the built-in catalog.",
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.))
                            .child(
                                input_box(&draft.catalog_url_input, catalog_url_focused).flex_1(),
                            )
                            .child(secondary_btn(
                                "settings-reset-cat",
                                "Reset",
                                cx.listener(|s, _, window, cx| {
                                    if let ModalState::Settings(d) = &s.modal {
                                        d.catalog_url_input
                                            .update(cx, |inp, cx| inp.set_value("", window, cx));
                                    }
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(helper_caption(
                        "Optional HTTPS JSON feed overriding the built-in Community catalog.",
                    )),
            )
            .child(divider())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(field_label_with_info(
                        "info-self-repo",
                        "Shelf update repository",
                        "GitHub owner/repo checked for Shelf self-updates. Leave empty to use devDocs404/Shelf.",
                    ))
                    .child(input_box(&draft.self_repo_input, self_repo_focused))
                    .child(helper_caption(
                        "Optional owner/repo used to check for Shelf updates.",
                    )),
            )
            .into_any_element(),

        SettingsSection::Storage => div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .p(px(16.))
                    .rounded(px(RADIUS_MD))
                    .bg(c(BG_SURFACE_SOFT))
                    .border_1()
                    .border_color(hairline_soft())
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_baseline()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(c(TEXT_MUTED))
                                    .child("Managed portable apps"),
                            )
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(TEXT_INK))
                                    .child(format_bytes(app_state.managed_disk_bytes)),
                            ),
                    )
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(px(12.))
                            .text_color(c(TEXT_MUTED))
                            .child(app_state.paths.root.display().to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_INK))
                                    .child("Data folder"),
                            )
                            .child(helper_caption(
                                "Contains config, installed state, icons, and caches",
                            )),
                    )
                    .child(div().flex_shrink_0().child(secondary_btn(
                        "settings-open-data",
                        "Open folder",
                        cx.listener(|s, _, _, _| {
                            let _ = platform::open_folder_in_explorer(&s.paths.root);
                        }),
                    ))),
            )
            .child(divider())
            .child(
                div()
                    .p(px(14.))
                    .rounded(px(RADIUS_MD))
                    .bg(c(BG_SURFACE_SOFT))
                    .border_1()
                    .border_color(hairline_soft())
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(field_label("Personal Shelf Sync (GitHub shelf.json)"))
                            .when(personal_attached, |el| {
                                el.child(
                                    div()
                                        .id("settings-detach-personal-shelf")
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(SEMANTIC_NEGATIVE))
                                        .hover(|s| s.underline())
                                        .cursor_pointer()
                                        .on_click(cx.listener(|s, _, window, cx| {
                                            if let ModalState::Settings(d) = &s.modal {
                                                d.personal_shelf_url_input.update(cx, |inp, cx| {
                                                    inp.set_value("", window, cx);
                                                });
                                            }
                                            s.detach_personal_shelf();
                                            cx.notify();
                                        }))
                                        .child("Detach"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.))
                            .child(
                                input_box(&draft.personal_shelf_url_input, personal_url_focused)
                                    .flex_1(),
                            )
                            .child(secondary_btn(
                                "settings-sync-personal-shelf",
                                if app_state.syncing_personal_shelf {
                                    "Syncing..."
                                } else if personal_attached {
                                    "Sync now"
                                } else {
                                    "Validate & Attach"
                                },
                                cx.listener(|s, _, _, cx| {
                                    let url_val = match &s.modal {
                                        ModalState::Settings(d) => d
                                            .personal_shelf_url_input
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .to_string(),
                                        _ => return,
                                    };
                                    if url_val.is_empty() {
                                        s.set_toast(
                                            "Enter a GitHub repository or shelf.json URL",
                                            true,
                                        );
                                    } else {
                                        s.start_sync_personal_shelf(Some(url_val), true);
                                    }
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(if app_state.personal_shelf_error.is_some() {
                                c(SEMANTIC_NEGATIVE)
                            } else {
                                c(TEXT_MUTED)
                            })
                            .child(personal_status_text),
                    ),
            )
            .child(divider())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_INK))
                                    .child("Cache"),
                            )
                            .child(helper_caption(
                                "Clears cached icons, screenshots, release metadata, and READMEs",
                            )),
                    )
                    .child(div().flex_shrink_0().child(secondary_btn(
                        "settings-clear-cache",
                        "Clear cache",
                        cx.listener(|s, _, _, _| {
                            s.clear_app_cache();
                        }),
                    ))),
            )
            .into_any_element(),

        SettingsSection::Shortcuts => {
            let rows: &[(&str, &[&str])] = &[
                ("Find any app or action", &[mod_key, "K"]),
                ("Search apps", &[mod_key, "F"]),
                ("Show downloads", &[mod_key, "J"]),
                ("Add app or request", &[mod_key, "N"]),
                ("Open Settings", &[mod_key, ","]),
                ("Open Help & Guide", &["F1"]),
                ("Refresh & check updates", &["F5"]),
                ("Refresh (alternate)", &[mod_key, "R"]),
                ("Switch to Discover", &[mod_key, "1"]),
                ("Switch to Installed", &[mod_key, "2"]),
                ("Switch to Updates", &[mod_key, "3"]),
                ("Leave an app page", &["Alt", "←"]),
                ("Close, go back or clear search", &["Esc"]),
            ];
            let mut col = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div().pb(px(12.)).child(helper_caption(
                        "Keyboard shortcuts active anywhere in Shelf.",
                    )),
                );
            for (idx, (label, keys)) in rows.iter().enumerate() {
                col = col.child(
                    div()
                        .py(px(8.))
                        .when(idx > 0, |el| el.border_t_1().border_color(hairline_soft()))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(16.))
                        .child(
                            div()
                                .text_size(px(14.))
                                .text_color(c(TEXT_INK))
                                .child(*label),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.))
                                .children(keys.iter().map(|k| {
                                    div()
                                        .h(px(26.))
                                        .px(px(9.))
                                        .rounded(px(6.))
                                        .bg(c(BG_SURFACE_SOFT))
                                        .border_1()
                                        .border_color(hairline_default())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .font_family(FONT_MONO)
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(TEXT_INK))
                                        .child(*k)
                                })),
                        ),
                );
            }
            col.into_any_element()
        }
    };

    let dialog = div()
        .id("settings-dialog")
        .w(px(820.))
        .h(px(600.))
        .max_w_full()
        .max_h_full()
        .rounded(px(RADIUS_LG))
        .bg(c(BG_CANVAS))
        .border_1()
        .border_color(hairline_default())
        .shadow(elevation_shadow())
        .flex()
        .flex_col()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            // Main 2-pane split
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_row()
                .child(
                    // Left sidebar
                    div()
                        .w(px(210.))
                        .flex_shrink_0()
                        .h_full()
                        .p(px(16.))
                        .rounded_tl(px(RADIUS_LG))
                        .bg(c(BG_SURFACE_SOFT))
                        .border_r_1()
                        .border_color(hairline_soft())
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .px(px(12.))
                                .pt(px(4.))
                                .pb(px(14.))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .size(px(26.))
                                        .rounded(px(8.))
                                        .bg(c_alpha(PRIMARY, 0.12))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(svg_icon("settings", 14., c(PRIMARY))),
                                )
                                .child(
                                    div()
                                        .text_size(px(17.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(TEXT_INK))
                                        .child("Settings"),
                                ),
                        )
                        .child({
                            let idx = |sec: SettingsSection| match sec {
                                SettingsSection::General => 0.0f32,
                                SettingsSection::Catalog => 1.0,
                                SettingsSection::GitHub => 2.0,
                                SettingsSection::Storage => 3.0,
                                SettingsSection::Shortcuts => 4.0,
                            };
                            let from_y = idx(app_state.prev_settings_section) * 42.0;
                            let to_y = idx(section) * 42.0;
                            let pill_base = div()
                                .id("settings-sidebar-pill")
                                .absolute()
                                .left_0()
                                .right_0()
                                .h(px(38.))
                                .rounded(px(RADIUS_SM))
                                .bg(c(BG_SELECTED))
                                .border_1()
                                .border_color(hairline_soft())
                                .shadow(elevation_shadow());
                            let pill: AnyElement = if app_state.modal_section_anim_gen > 0
                                && app_state.prev_settings_section != section
                            {
                                pill_base
                                    .with_animation(
                                        ElementId::Name(
                                            format!(
                                                "settings-pill-{}",
                                                app_state.modal_section_anim_gen
                                            )
                                            .into(),
                                        ),
                                        motion::timed(280, motion::apple_ease),
                                        move |el, t| el.top(px(motion::lerp(from_y, to_y, t))),
                                    )
                                    .into_any_element()
                            } else {
                                pill_base.top(px(to_y)).into_any_element()
                            };

                            div().relative().flex().flex_col().child(pill).child(
                                div()
                                    .relative()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .child(sidebar_item(
                                        "sliders",
                                        "General",
                                        SettingsSection::General,
                                        section == SettingsSection::General,
                                        cx,
                                    ))
                                    .child(sidebar_item(
                                        "globe",
                                        "Catalog",
                                        SettingsSection::Catalog,
                                        section == SettingsSection::Catalog,
                                        cx,
                                    ))
                                    .child(sidebar_item(
                                        "github",
                                        "GitHub",
                                        SettingsSection::GitHub,
                                        section == SettingsSection::GitHub,
                                        cx,
                                    ))
                                    .child(sidebar_item(
                                        "hard-drive",
                                        "Storage",
                                        SettingsSection::Storage,
                                        section == SettingsSection::Storage,
                                        cx,
                                    ))
                                    .child(sidebar_item(
                                        "keyboard",
                                        "Shortcuts",
                                        SettingsSection::Shortcuts,
                                        section == SettingsSection::Shortcuts,
                                        cx,
                                    )),
                            )
                        }),
                )
                .child(
                    // Right content pane
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px(px(24.))
                                .pt(px(16.))
                                .pb(px(12.))
                                .border_b_1()
                                .border_color(hairline_soft())
                                .flex()
                                .flex_row()
                                .items_start()
                                .justify_between()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(
                                            div()
                                                .text_size(px(18.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c(TEXT_INK))
                                                .child(section_title),
                                        )
                                        .child(helper_caption(section_subtitle)),
                                )
                                .child(close_modal_btn("close-settings", cx)),
                        )
                        .child({
                            let animated_body: AnyElement = if app_state.modal_section_anim_gen > 0
                            {
                                div()
                                    .child(body)
                                    .with_animation(
                                        ElementId::Name(
                                            format!(
                                                "settings-body-{}",
                                                app_state.modal_section_anim_gen
                                            )
                                            .into(),
                                        ),
                                        motion::timed(240, motion::apple_ease),
                                        |el, t| el.opacity(t).mt(px((1.0 - t) * 10.0)),
                                    )
                                    .into_any_element()
                            } else {
                                body
                            };
                            div()
                                .id("settings-scroll-body")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .p(px(20.))
                                .child(animated_body)
                        }),
                ),
        )
        .child(
            // Fixed footer (transparent so outer dialog corners stay cleanly rounded)
            div()
                .h(px(68.))
                .flex_shrink_0()
                .px(px(24.))
                .border_t_1()
                .border_color(hairline_soft())
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_size(px(12.))
                        .text_color(c(TEXT_MUTED))
                        .child(format!(
                            "Shelf {} · by SMH Labs",
                            self_update::current_version()
                        )),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.))
                        .child(secondary_btn(
                            "settings-cancel",
                            "Cancel",
                            cx.listener(|s, _, window, cx| {
                                s.close_modal(window, cx);
                                cx.notify();
                            }),
                        ))
                        .child(primary_btn(
                            "settings-save",
                            "Save settings",
                            cx.listener(|s, _, window, cx| {
                                if s.config_load_failed {
                                    s.set_toast(storage::CONFIG_WRITE_BLOCKED_MSG, true);
                                    cx.notify();
                                    return;
                                }
                                let ModalState::Settings(d) = &s.modal else {
                                    return;
                                };
                                let cat_url = d.catalog_url_input.read(cx).value().to_string();
                                let personal_url_raw = d
                                    .personal_shelf_url_input
                                    .read(cx)
                                    .value()
                                    .trim()
                                    .to_string();
                                let apps_dir = d.apps_dir_input.read(cx).value().to_string();
                                let new_token = d.token_input.read(cx).value().trim().to_string();
                                let self_repo = d.self_repo_input.read(cx).value().to_string();
                                let enable_community = d.enable_community_apps;
                                let check_on_startup = d.check_on_startup;
                                let notify_on_updates = d.notify_on_updates;
                                let create_shortcuts = d.create_shortcuts;
                                let clear_token_requested = d.clear_token_requested;
                                let next_theme_mode = d.theme_mode;
                                let use_suite_theme = d.use_suite_theme;
                                let motion_mode = d.motion_mode;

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

                                let normalized_personal_url = if personal_url_raw.is_empty() {
                                    None
                                } else {
                                    match shelf::core::catalog::normalize_personal_shelf_url(
                                        &personal_url_raw,
                                    ) {
                                        Ok(norm) => Some(norm.display_url),
                                        Err(err) => {
                                            s.set_toast(err, true);
                                            cx.notify();
                                            return;
                                        }
                                    }
                                };
                                let personal_url_changed =
                                    normalized_personal_url != s.config.personal_shelf_url;

                                let next_paths =
                                    s.paths.with_apps_dir(normalized.apps_dir.as_deref());
                                if let Err(err) = next_paths.ensure_dirs() {
                                    s.set_toast(err, true);
                                    cx.notify();
                                    return;
                                }

                                let mut next_config = s.config.clone();
                                next_config.catalog_url = normalized.catalog_url;
                                next_config.personal_shelf_url = normalized_personal_url.clone();
                                next_config.apps_dir = normalized.apps_dir;
                                next_config.shelf_self_repo = normalized.shelf_self_repo;
                                next_config.enable_community_apps = enable_community;
                                next_config.check_updates_on_startup = check_on_startup;
                                next_config.notify_on_updates = notify_on_updates;
                                next_config.create_start_menu_shortcuts = create_shortcuts;
                                next_config.theme_mode = next_theme_mode;
                                next_config.use_suite_theme = use_suite_theme;
                                next_config.motion_mode = motion_mode;

                                let token_res = if !new_token.is_empty() {
                                    match storage::save_github_token(&next_paths, Some(&new_token))
                                    {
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
                                        if personal_url_changed {
                                            if normalized_personal_url.is_none() {
                                                s.personal_synced_apps.clear();
                                                s.personal_shelf_etag = None;
                                                s.personal_shelf_error = None;
                                                storage::clear_cached_personal_shelf(&s.paths);
                                            } else {
                                                s.personal_shelf_etag = None;
                                                s.personal_shelf_error = None;
                                            }
                                        }
                                        s.modal = ModalState::None;
                                        window.focus(&s.focus_handle);
                                        sync_suite_theme(s.config.use_suite_theme);
                                        s.apply_theme(s.config.theme_mode, window, cx);
                                        s.rebuild_merged_apps();
                                        s.spawn_icon_fetches();
                                        s.start_check_all_updates();
                                        s.start_check_shelf_update();
                                        if personal_url_changed
                                            && let Some(url) = normalized_personal_url
                                        {
                                            s.start_sync_personal_shelf(Some(url), true);
                                        }
                                        s.set_toast("Settings saved", false);
                                    }
                                    Err(err) => s.set_toast(err, true),
                                }
                                cx.notify();
                            }),
                        )),
                ),
        );

    wrap_centered_modal("settings", app_state.modal_anim_gen, dialog, cx)
}

fn sidebar_item(
    icon: &'static str,
    label: &'static str,
    target: SettingsSection,
    active: bool,
    cx: &mut Context<ShelfApp>,
) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("settings-nav-{label}")))
        .h(px(38.))
        .px(px(12.))
        .rounded(px(10.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .text_size(px(14.))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if active { c(TEXT_INK) } else { c(TEXT_MUTED) })
        .hover(|s| s.text_color(c(TEXT_INK)))
        .cursor_pointer()
        .on_click(cx.listener(move |s, _, _, cx| {
            if let ModalState::Settings(d) = &mut s.modal {
                let prev = d.active_section;
                if prev != target {
                    s.prev_settings_section = prev;
                    d.active_section = target;
                    s.modal_section_anim_gen = s.modal_section_anim_gen.wrapping_add(1);
                }
            }
            cx.notify();
        }))
        .child(svg_icon(
            icon,
            15.,
            if active { c(PRIMARY) } else { c(TEXT_MUTED) },
        ))
        .child(label)
}

fn divider() -> Div {
    div().h(px(1.)).w_full().bg(hairline_soft())
}

fn field_label_with_info(
    id: &'static str,
    label: &'static str,
    tip: &'static str,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(field_label(label))
        .child(
            div()
                .id(id)
                .size(px(20.))
                .rounded(px(RADIUS_FULL))
                .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .tooltip(move |w, cx| {
                    Tooltip::element(move |_, _| {
                        div()
                            .max_w(px(260.))
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .child(tip)
                    })
                    .build(w, cx)
                })
                .child(svg_icon("info", 13., c(TEXT_MUTED))),
        )
}

fn compact_secondary_btn(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(36.))
        .px(px(14.))
        .rounded(px(RADIUS_SM))
        .bg(c(BG_CANVAS))
        .border_1()
        .border_color(hairline_default())
        .hover(|s| s.bg(c(BG_SURFACE_SOFT)).border_color(c(TEXT_INK)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_INK))
        .on_click(on_click)
        .child(label)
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
