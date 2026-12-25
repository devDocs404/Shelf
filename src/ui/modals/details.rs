use super::{close_modal_btn, meta_kv, primary_btn, secondary_btn};
use crate::ui::{
    app::{DetailsTab, ShelfApp},
    card::render_app_icon,
    theme::{
        ACCENT_STAR, BG_CANVAS, BG_SURFACE_SOFT, BG_SURFACE_STRONG, FONT_MONO, INK_BTN_BG,
        INK_BTN_HOVER, INK_BTN_TEXT, PRIMARY, RADIUS_FULL, RADIUS_MD, RADIUS_SM, SEMANTIC_NEGATIVE,
        SEMANTIC_POSITIVE, TEXT_BODY, TEXT_INK, TEXT_MUTED, c, c_alpha, elevation_shadow,
        hairline_default, hairline_soft, language_color, overlay_backdrop, svg_icon,
    },
};
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;
use shelf::{
    core::{
        github::MdBlock,
        model::{
            AppStatus, compute_app_status, format_bytes, format_compact_count, format_short_date,
        },
    },
    platform,
};

pub(super) fn render_details_drawer(
    app_state: &ShelfApp,
    app_id: &str,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    let Some(app) = app_state.apps.iter().find(|a| a.id == app_id) else {
        return div().into_any_element();
    };
    let accent = app_state.app_accent(app);
    let installed = app_state.state.installed.get(&app.id);
    let release = app_state.release_cache.entries.get(&app.id);
    let repo_meta = app_state.repo_cache.entries.get(&app.id);
    let readme = app_state.readme_cache.get(&app.id);
    let readme_blocks = app_state
        .readme_blocks_cache
        .get(&app.id)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let release_blocks = app_state
        .release_notes_blocks_cache
        .get(&app.id)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let readme_err = app_state.readme_errors.get(&app.id);
    let loading_readme = app_state.loading_readme_for.as_deref() == Some(app.id.as_str());
    let status = compute_app_status(installed, release);
    let menu_open = app_state.details_menu_open;

    let id_open = app.id.clone();
    let id_action = app.id.clone();
    let id_folder = app.id.clone();
    let id_uninst = app.id.clone();
    let id_edit = app.id.clone();
    let id_remove = app.id.clone();
    let id_suggest = app.id.clone();
    let id_hide = app.id.clone();
    let id_takedown = app.id.clone();
    let id_retry = app.id.clone();
    let is_user_added = app.user_added;
    let is_installed = installed.is_some();
    let is_update = matches!(status, AppStatus::UpdateAvailable { .. });
    let repo_url = format!("https://github.com/{}", app.source.repo());
    let repo_url_btn = repo_url.clone();
    let website_url = repo_meta
        .and_then(|m| m.homepage.clone())
        .or_else(|| app.homepage.clone())
        .filter(|u| !u.trim().is_empty() && u.trim_end_matches('/') != repo_url);
    let is_launching = app_state.launching_apps.contains(&app.id);

    let source_label = if app.user_added {
        "My Apps"
    } else {
        "Community"
    };
    let subtitle = format!("{} · {} · {source_label}", app.author, app.category);
    let summary_text = repo_meta
        .and_then(|m| m.description.as_ref())
        .filter(|d| !d.trim().is_empty())
        .unwrap_or(&app.tagline)
        .clone();

    let topics: Vec<String> = repo_meta
        .map(|m| m.topics.iter().take(6).cloned().collect())
        .unwrap_or_default();

    let (status_dot, status_text, status_fg) = match &status {
        AppStatus::InstalledUpToDate(inst) => (
            c(SEMANTIC_POSITIVE),
            format!("Installed {}", inst.version),
            c(SEMANTIC_POSITIVE),
        ),
        AppStatus::UpdateAvailable {
            installed,
            latest_version,
        } => (
            c(PRIMARY),
            format!("{} → {latest_version}", installed.version),
            c(PRIMARY),
        ),
        AppStatus::NotInstalled => {
            let text = release
                .map(|r| format!("Latest {}", r.version))
                .unwrap_or_else(|| "Not installed".into());
            (c(TEXT_MUTED), text, c(TEXT_MUTED))
        }
    };

    let tab_body = match app_state.details_tab {
        DetailsTab::Overview => {
            let mut col = div().flex().flex_col().gap(px(14.));
            if let Some(err) = readme_err
                && readme.is_none()
            {
                col = col.child(
                    div()
                        .p(px(14.))
                        .rounded(px(RADIUS_SM))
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
                                .min_w_0()
                                .flex_1()
                                .text_size(px(13.))
                                .text_color(c(SEMANTIC_NEGATIVE))
                                .child(err.clone()),
                        )
                        .child(secondary_btn(
                            "retry-readme",
                            "Retry",
                            cx.listener(move |s, _, _, cx| {
                                s.fetch_readme_for_app(id_retry.clone());
                                cx.notify();
                            }),
                        )),
                );
            } else if readme.is_some() {
                if readme_blocks.is_empty() {
                    col = col.child(empty_tab_note("No readable sections found in this README."));
                } else {
                    col = col.child(render_markdown_blocks(readme_blocks));
                }
            } else if loading_readme {
                col = col.child(empty_tab_note("Fetching README from GitHub..."));
            } else {
                col = col.child(empty_tab_note("No README file found for this repository."));
            }
            col.into_any_element()
        }
        DetailsTab::ReleaseNotes => {
            if let Some(rel) = release {
                let mut col = div().flex().flex_col().gap(px(14.));
                let published = rel
                    .published_at
                    .as_deref()
                    .map(format_short_date)
                    .unwrap_or_else(|| "Latest".into());
                col = col.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .pb(px(10.))
                        .border_b_1()
                        .border_color(hairline_soft())
                        .child(
                            div()
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(RADIUS_FULL))
                                .bg(c(BG_SURFACE_SOFT))
                                .border_1()
                                .border_color(hairline_soft())
                                .font_family(FONT_MONO)
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(TEXT_INK))
                                .child(rel.tag_name.clone()),
                        )
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_size(px(12.))
                                .text_color(c(TEXT_MUTED))
                                .child(published),
                        ),
                );
                if release_blocks.is_empty() {
                    col = col.child(empty_tab_note(
                        "No release notes published for this release.",
                    ));
                } else {
                    col = col.child(render_markdown_blocks(release_blocks));
                }
                col.into_any_element()
            } else {
                empty_tab_note("Release information has not been fetched yet.")
            }
        }
        DetailsTab::Packages => render_packages_tab(app, release, installed),
    };

    let more_menu = div()
        .id("details-overflow-menu")
        .w(px(220.))
        .p(px(6.))
        .rounded(px(RADIUS_MD))
        .bg(c(BG_CANVAS))
        .border_1()
        .border_color(hairline_default())
        .shadow(elevation_shadow())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .flex()
        .flex_col()
        .gap(px(2.))
        .when_some(website_url, |el, site| {
            el.child(details_menu_item(
                "globe",
                "Website",
                false,
                cx.listener(move |s, _, _, cx| {
                    s.details_menu_open = false;
                    let _ = platform::open_url(&site);
                    cx.notify();
                }),
            ))
        })
        .when(is_update && is_installed, |el| {
            let id_f = id_folder.clone();
            el.child(details_menu_item(
                "folder",
                "Open folder",
                false,
                cx.listener(move |s, _, _, cx| {
                    s.details_menu_open = false;
                    if let Some(inst) = s.state.installed.get(&id_f) {
                        let _ = platform::open_folder_in_explorer(&inst.install_dir);
                    }
                    cx.notify();
                }),
            ))
        })
        .when(is_user_added, |el| {
            el.child(details_menu_item(
                "edit",
                "Edit app",
                false,
                cx.listener(move |s, _, window, cx| {
                    s.details_menu_open = false;
                    s.open_edit_app_modal(&id_edit, window, cx);
                    cx.notify();
                }),
            ))
        })
        .when(!is_user_added, |el| {
            el.child(details_menu_item(
                "edit",
                "Suggest edit",
                false,
                cx.listener(move |s, _, _, cx| {
                    s.details_menu_open = false;
                    s.submit_community_edit(&id_suggest);
                    cx.notify();
                }),
            ))
        })
        .child(div().h(px(1.)).my(px(4.)).bg(hairline_soft()))
        .when(is_installed, |el| {
            el.child(details_menu_item(
                "trash",
                "Uninstall",
                true,
                cx.listener(move |s, _, _, cx| {
                    s.details_menu_open = false;
                    s.open_uninstall_modal(id_uninst.clone());
                    cx.notify();
                }),
            ))
        })
        .when(is_user_added, |el| {
            el.child(details_menu_item(
                "trash",
                "Remove from My Apps",
                true,
                cx.listener(move |s, _, _, cx| {
                    s.details_menu_open = false;
                    s.open_remove_personal_modal(id_remove.clone());
                    cx.notify();
                }),
            ))
        })
        .when(!is_user_added && !is_installed, |el| {
            el.child(details_menu_item(
                "eye-off",
                "Hide app",
                false,
                cx.listener(move |s, _, _, cx| {
                    s.details_menu_open = false;
                    s.hide_community_app(&id_hide);
                    cx.notify();
                }),
            ))
        })
        .when(!is_user_added, |el| {
            el.child(details_menu_item(
                "flag",
                "Request takedown",
                true,
                cx.listener(move |s, _, window, cx| {
                    s.details_menu_open = false;
                    s.open_takedown_modal(&id_takedown, window, cx);
                    cx.notify();
                }),
            ))
        });

    let drawer = div()
        .id("details-drawer")
        .w(px(600.))
        .max_w_full()
        .h_full()
        .bg(c(BG_CANVAS))
        .border_l_1()
        .border_color(hairline_default())
        .shadow(elevation_shadow())
        .p(px(28.))
        .flex()
        .flex_col()
        .gap(px(20.))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                if s.details_menu_open {
                    s.details_menu_open = false;
                    cx.notify();
                }
            }),
        )
        .child(
            // Clean header
            div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .justify_between()
                        .gap(px(14.))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(14.))
                                .child(render_app_icon(app_state, app, accent, 56.0))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(8.))
                                                .child(
                                                    div()
                                                        .text_size(px(22.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .line_height(px(26.))
                                                        .text_color(c(TEXT_INK))
                                                        .truncate()
                                                        .child(app.name.clone()),
                                                )
                                                .when(app.user_added, |el| {
                                                    el.child(
                                                        crate::ui::card::render_personal_badge(),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .text_color(c(TEXT_MUTED))
                                                .truncate()
                                                .child(subtitle),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(8.))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px(6.))
                                                        .child(
                                                            div()
                                                                .size(px(6.))
                                                                .rounded(px(RADIUS_FULL))
                                                                .bg(status_dot),
                                                        )
                                                        .child(
                                                            div()
                                                                .font_family(FONT_MONO)
                                                                .text_size(px(12.))
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .text_color(status_fg)
                                                                .child(status_text),
                                                        ),
                                                )
                                                .when_some(
                                                    repo_meta.and_then(|m| m.updated_at.as_deref()),
                                                    |el, dt| {
                                                        el.child(
                                                            div()
                                                                .font_family(FONT_MONO)
                                                                .text_size(px(12.))
                                                                .text_color(c(TEXT_MUTED))
                                                                .child(format!(
                                                                    "· Updated {}",
                                                                    format_short_date(dt)
                                                                )),
                                                        )
                                                    },
                                                ),
                                        ),
                                ),
                        )
                        .child(close_modal_btn("close-details", cx)),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(21.))
                        .text_color(c(TEXT_BODY))
                        .child(summary_text),
                )
                .child(
                    // Focused action bar
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.))
                        .child(match &status {
                            AppStatus::UpdateAvailable { .. } => primary_btn(
                                "drawer-update",
                                "Update",
                                cx.listener(move |s, _, _, cx| {
                                    s.start_install_or_update(&id_action);
                                    cx.notify();
                                }),
                            )
                            .into_any_element(),
                            AppStatus::InstalledUpToDate(_) => div()
                                .id("drawer-open-primary")
                                .h(px(40.))
                                .px(px(22.))
                                .rounded(px(RADIUS_SM))
                                .bg(c(INK_BTN_BG))
                                .when(is_launching, |s| s.opacity(0.75))
                                .hover(|s| s.bg(c(INK_BTN_HOVER)))
                                .active(|s| s.opacity(0.85))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(14.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(INK_BTN_TEXT))
                                .on_click(cx.listener(move |s, _, window, cx| {
                                    s.launch_app(&id_open, window, cx);
                                    cx.notify();
                                }))
                                .child(if is_launching { "Opening..." } else { "Open" })
                                .into_any_element(),
                            AppStatus::NotInstalled => primary_btn(
                                "drawer-install",
                                "Install",
                                cx.listener(move |s, _, _, cx| {
                                    s.start_install_or_update(&id_action);
                                    cx.notify();
                                }),
                            )
                            .into_any_element(),
                        })
                        .when(is_update, |el| {
                            let id_o = app.id.clone();
                            el.child(secondary_btn(
                                "drawer-open-secondary",
                                if is_launching { "Opening..." } else { "Open" },
                                cx.listener(move |s, _, window, cx| {
                                    s.launch_app(&id_o, window, cx);
                                    cx.notify();
                                }),
                            ))
                        })
                        .when(!is_update && is_installed, |el| {
                            let id_f = app.id.clone();
                            el.child(secondary_btn(
                                "drawer-folder",
                                "Open folder",
                                cx.listener(move |s, _, _, _| {
                                    if let Some(inst) = s.state.installed.get(&id_f) {
                                        let _ = platform::open_folder_in_explorer(&inst.install_dir);
                                    }
                                }),
                            ))
                        })
                        .child(secondary_btn(
                            "drawer-gh",
                            "GitHub",
                            cx.listener(move |_, _, _, _| {
                                let _ = platform::open_url(&repo_url_btn);
                            }),
                        ))
                        .child(
                            div()
                                .relative()
                                .size(px(40.))
                                .flex_shrink_0()
                                .child(
                                    div()
                                        .id("drawer-more-btn")
                                        .size(px(40.))
                                        .rounded(px(RADIUS_FULL))
                                        .border_1()
                                        .border_color(if menu_open {
                                            c(TEXT_INK)
                                        } else {
                                            hairline_default()
                                        })
                                        .bg(if menu_open {
                                            c(BG_SURFACE_SOFT)
                                        } else {
                                            c(BG_CANVAS)
                                        })
                                        .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                                        .cursor_pointer()
                                        .tooltip(|w, cx| Tooltip::new("More actions").build(w, cx))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            cx.stop_propagation();
                                            s.details_menu_open = !s.details_menu_open;
                                            cx.notify();
                                        }))
                                        .child(svg_icon("more", 16., c(TEXT_INK))),
                                )
                                .when(menu_open, |el| {
                                    el.child(
                                        div().absolute().top(px(44.)).left_0().child(
                                            deferred(
                                                anchored()
                                                    .anchor(Corner::TopLeft)
                                                    .snap_to_window_with_margin(px(12.))
                                                    .child(more_menu.occlude()),
                                            )
                                            .with_priority(25),
                                        ),
                                    )
                                }),
                        ),
                ),
        )
        .when(repo_meta.is_some() || release.is_some(), |el| {
            el.child(render_repo_stat_strip(repo_meta, release))
        })
        .when(!topics.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(topics.into_iter().map(|t| {
                        div()
                            .h(px(26.))
                            .px(px(12.))
                            .rounded(px(RADIUS_FULL))
                            .bg(c(BG_SURFACE_SOFT))
                            .flex()
                            .items_center()
                            .text_size(px(12.))
                            .text_color(c(TEXT_MUTED))
                            .child(t)
                    })),
            )
        })
        .child(
            // Clean underlined tabs
            div()
                .border_b_1()
                .border_color(hairline_soft())
                .flex()
                .flex_row()
                .gap(px(24.))
                .child(details_tab_item(
                    "Overview",
                    DetailsTab::Overview,
                    app_state.details_tab == DetailsTab::Overview,
                    cx,
                ))
                .child(details_tab_item(
                    "Release notes",
                    DetailsTab::ReleaseNotes,
                    app_state.details_tab == DetailsTab::ReleaseNotes,
                    cx,
                ))
                .child(details_tab_item(
                    "Packages",
                    DetailsTab::Packages,
                    app_state.details_tab == DetailsTab::Packages,
                    cx,
                )),
        )
        .child(
            div()
                .id("details-tab-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .pr(px(4.))
                .child(tab_body),
        );

    div()
        .id("modal-backdrop-details")
        .absolute()
        .inset_0()
        .bg(overlay_backdrop())
        .occlude()
        .flex()
        .flex_row()
        .justify_end()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, window, cx| {
                s.close_modal(window, cx);
                cx.notify();
            }),
        )
        .child(drawer)
        .into_any_element()
}

fn details_tab_item(
    label: &'static str,
    tab: DetailsTab,
    active: bool,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    div()
        .id(SharedString::from(format!("details-tab-{label}")))
        .pb(px(10.))
        .border_b_2()
        .border_color(if active {
            c(TEXT_INK)
        } else {
            rgba(0x00000000)
        })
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
            s.details_tab = tab;
            cx.notify();
        }))
        .child(label)
        .into_any_element()
}

fn details_menu_item(
    icon: &'static str,
    label: &'static str,
    destructive: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let text_col = if destructive {
        c(SEMANTIC_NEGATIVE)
    } else {
        c(TEXT_INK)
    };
    let icon_col = if destructive {
        c(SEMANTIC_NEGATIVE)
    } else {
        c(TEXT_MUTED)
    };

    div()
        .id(SharedString::from(format!("dmi-{label}")))
        .h(px(36.))
        .px(px(10.))
        .rounded(px(RADIUS_SM))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
        .cursor_pointer()
        .text_size(px(14.))
        .text_color(text_col)
        .on_click(on_click)
        .child(svg_icon(icon, 15., icon_col))
        .child(label)
}

fn render_repo_stat_strip(
    repo_meta: Option<&shelf::core::model::RepoMetadata>,
    release: Option<&shelf::core::model::ReleaseInfo>,
) -> Div {
    let stars_val = repo_meta
        .map(|m| format_compact_count(m.stars))
        .unwrap_or_else(|| "—".into());
    let lang_opt = repo_meta.and_then(|m| m.language.clone());
    let license_val = repo_meta
        .and_then(|m| m.license.clone())
        .unwrap_or_else(|| "—".into());

    let (fourth_label, fourth_val) = if let Some(rel) = release
        && rel.total_downloads > 0
    {
        ("Downloads", format_compact_count(rel.total_downloads))
    } else {
        (
            "Forks",
            repo_meta
                .map(|m| format_compact_count(m.forks))
                .unwrap_or_else(|| "—".into()),
        )
    };

    div()
        .w_full()
        .py(px(16.))
        .border_t_1()
        .border_b_1()
        .border_color(hairline_soft())
        .flex()
        .flex_row()
        .gap(px(16.))
        .child(stat_col(
            "Stars",
            stars_val,
            Some(svg_icon("star", 13., c(ACCENT_STAR))),
        ))
        .child(stat_col_language(lang_opt))
        .child(stat_col("License", license_val, None))
        .child(stat_col(fourth_label, fourth_val, None))
}

fn stat_col(label: &'static str, value: String, prefix_icon: Option<Svg>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .when_some(prefix_icon, |el, icon| el.child(icon))
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_INK))
                        .truncate()
                        .child(value),
                ),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(TEXT_MUTED))
                .child(label),
        )
}

fn stat_col_language(language: Option<String>) -> Div {
    let dot_color = language
        .as_deref()
        .map(language_color)
        .unwrap_or_else(|| c(TEXT_MUTED));
    let val = language.unwrap_or_else(|| "—".into());

    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .size(px(8.))
                        .rounded(px(RADIUS_FULL))
                        .bg(dot_color)
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_INK))
                        .truncate()
                        .child(val),
                ),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(TEXT_MUTED))
                .child("Language"),
        )
}

fn render_markdown_blocks(blocks: &[MdBlock]) -> AnyElement {
    let mut col = div().flex().flex_col().gap(px(12.));
    for block in blocks {
        match block {
            MdBlock::Heading { level, text } => {
                if *level <= 1 {
                    col = col.child(
                        div()
                            .pt(px(6.))
                            .pb(px(8.))
                            .border_b_1()
                            .border_color(hairline_soft())
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(TEXT_INK))
                            .child(text.clone()),
                    );
                } else {
                    let sz = if *level == 2 { 15. } else { 14. };
                    col = col.child(
                        div()
                            .pt(px(6.))
                            .text_size(px(sz))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(TEXT_INK))
                            .child(text.clone()),
                    );
                }
            }
            MdBlock::Paragraph(text) => {
                col = col.child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(22.))
                        .text_color(c(TEXT_BODY))
                        .child(text.clone()),
                );
            }
            MdBlock::Bullet(text) => {
                col = col.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(10.))
                        .pl(px(4.))
                        .child(
                            div()
                                .mt(px(8.))
                                .size(px(5.))
                                .rounded(px(RADIUS_FULL))
                                .bg(c(TEXT_MUTED))
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(14.))
                                .line_height(px(22.))
                                .text_color(c(TEXT_BODY))
                                .child(text.clone()),
                        ),
                );
            }
            MdBlock::Blockquote(text) => {
                col = col.child(
                    div()
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(RADIUS_SM))
                        .bg(c(BG_SURFACE_SOFT))
                        .border_l_2()
                        .border_color(c(PRIMARY))
                        .text_size(px(14.))
                        .line_height(px(21.))
                        .text_color(c(TEXT_BODY))
                        .child(text.clone()),
                );
            }
            MdBlock::CodeBlock(code) => {
                col = col.child(
                    div()
                        .p(px(14.))
                        .rounded(px(10.))
                        .bg(c(BG_SURFACE_SOFT))
                        .border_1()
                        .border_color(hairline_soft())
                        .font_family(FONT_MONO)
                        .text_size(px(12.))
                        .line_height(px(19.))
                        .text_color(c(TEXT_INK))
                        .child(code.clone()),
                );
            }
        }
    }
    col.into_any_element()
}

fn render_packages_tab(
    app: &shelf::core::model::CatalogApp,
    release: Option<&shelf::core::model::ReleaseInfo>,
    installed: Option<&shelf::core::model::InstalledApp>,
) -> AnyElement {
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .text_size(px(13.))
        .child(meta_kv(
            "Repository",
            app.source.repo().to_string(),
            c(TEXT_INK),
        ));

    if let Some(rel) = release {
        col = col
            .child(meta_kv(
                "Latest release",
                format!("{} ({})", rel.version, rel.detected_kind.label()),
                c(TEXT_INK),
            ))
            .when_some(rel.selected_asset.as_ref(), |el, asset| {
                el.child(meta_kv(
                    "Recommended asset",
                    format!("{} · {}", asset.name, format_bytes(asset.size)),
                    c(TEXT_MUTED),
                ))
            });

        if rel.checksum_asset.is_some() {
            col = col.child(
                div()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(RADIUS_SM))
                    .bg(c_alpha(SEMANTIC_POSITIVE, 0.08))
                    .border_1()
                    .border_color(c_alpha(SEMANTIC_POSITIVE, 0.25))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(svg_icon("shield", 15., c(SEMANTIC_POSITIVE)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(SEMANTIC_POSITIVE))
                            .child("SHA-256 checksum verified on install"),
                    ),
            );
        }
    }

    if let Some(inst) = installed {
        col = col
            .child(meta_kv(
                "Installed version",
                inst.version.clone(),
                c(SEMANTIC_POSITIVE),
            ))
            .child(meta_kv(
                "Install folder",
                inst.install_dir.display().to_string(),
                c(TEXT_MUTED),
            ));
    }

    if let Some(rel) = release
        && !rel.windows_assets.is_empty()
    {
        col = col.child(
            div()
                .pt(px(12.))
                .border_t_1()
                .border_color(hairline_soft())
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(TEXT_INK))
                .child("Detected Windows packages"),
        );

        let selected_name = rel.selected_asset.as_ref().map(|a| a.name.as_str());
        for asset in &rel.windows_assets {
            let is_sel = selected_name == Some(asset.name.as_str());
            let mut right = format_bytes(asset.size);
            if asset.download_count > 0 {
                right.push_str(&format!(
                    " · {} dl",
                    format_compact_count(asset.download_count)
                ));
            }
            col = col.child(
                div()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(10.))
                    .bg(if is_sel {
                        c(BG_SURFACE_SOFT)
                    } else {
                        c(BG_CANVAS)
                    })
                    .border_1()
                    .border_color(if is_sel {
                        hairline_default()
                    } else {
                        hairline_soft()
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .min_w_0()
                                    .font_family(FONT_MONO)
                                    .text_size(px(12.))
                                    .text_color(if is_sel {
                                        c(TEXT_INK)
                                    } else {
                                        c(TEXT_MUTED)
                                    })
                                    .truncate()
                                    .child(asset.name.clone()),
                            )
                            .when(is_sel, |el| {
                                el.child(
                                    div()
                                        .flex_shrink_0()
                                        .px(px(8.))
                                        .py(px(2.))
                                        .rounded(px(RADIUS_FULL))
                                        .bg(c(BG_SURFACE_STRONG))
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(TEXT_INK))
                                        .child("Recommended"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family(FONT_MONO)
                            .text_size(px(12.))
                            .text_color(c(TEXT_MUTED))
                            .child(right),
                    ),
            );
        }
    }

    col.into_any_element()
}

fn empty_tab_note(msg: &'static str) -> AnyElement {
    div()
        .text_size(px(14.))
        .text_color(c(TEXT_MUTED))
        .child(msg)
        .into_any_element()
}
