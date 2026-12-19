use super::{close_modal_btn, danger_btn, meta_kv, primary_btn, secondary_btn};
use crate::ui::{
    app::{DetailsTab, ModalState, ShelfApp},
    card::render_app_icon,
    theme::{
        ACCENT_STAR, ACCENT_STEEL, BG_CARD, BG_DEEPEST, BG_RAISED, FONT_MONO, SEMANTIC_NEGATIVE,
        SEMANTIC_POSITIVE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, c, c_alpha, floating_shadow,
        hairline_default, keycap, language_color, overlay_backdrop, svg_icon, top_highlight_shadow,
        with_alpha,
    },
};
use gpui::{prelude::*, *};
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

    let id_open = app.id.clone();
    let id_action = app.id.clone();
    let id_folder = app.id.clone();
    let id_uninst = app.id.clone();
    let id_edit = app.id.clone();
    let id_remove = app.id.clone();
    let id_suggest = app.id.clone();
    let id_hide = app.id.clone();
    let id_retry = app.id.clone();
    let is_user_added = app.user_added;
    let is_installed = installed.is_some();
    let repo_url = format!("https://github.com/{}", app.source.repo());
    let readme_url = format!("{repo_url}#readme");
    let website_url = repo_meta
        .and_then(|m| m.homepage.clone())
        .or_else(|| app.homepage.clone())
        .filter(|u| !u.trim().is_empty() && u.trim_end_matches('/') != repo_url);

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

    let (status_dot, status_text, status_bg, status_border, status_fg) = match &status {
        AppStatus::InstalledUpToDate(inst) => (
            c(SEMANTIC_POSITIVE),
            format!("Installed {}", inst.version),
            c_alpha(SEMANTIC_POSITIVE, 0.12),
            c_alpha(SEMANTIC_POSITIVE, 0.30),
            c(SEMANTIC_POSITIVE),
        ),
        AppStatus::UpdateAvailable {
            installed,
            latest_version,
        } => (
            c(ACCENT_STEEL),
            format!("{} -> {latest_version}", installed.version),
            c_alpha(ACCENT_STEEL, 0.12),
            c_alpha(ACCENT_STEEL, 0.35),
            c(ACCENT_STEEL),
        ),
        AppStatus::NotInstalled => {
            let text = release
                .map(|r| format!("Latest {}", r.version))
                .unwrap_or_else(|| "Not installed".into());
            (
                c(TEXT_MUTED),
                text,
                c(BG_RAISED),
                hairline_default(),
                c(TEXT_SECONDARY),
            )
        }
    };

    let tab_body = match app_state.details_tab {
        DetailsTab::Overview => {
            let mut col = div().flex().flex_col().gap(px(12.));
            if let Some(err) = readme_err
                && readme.is_none()
            {
                col = col.child(
                    div()
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(c_alpha(SEMANTIC_NEGATIVE, 0.10))
                        .border_1()
                        .border_color(c_alpha(SEMANTIC_NEGATIVE, 0.30))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .text_size(px(12.))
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
                    col = col.child(empty_tab_note("No readable sections found in this README"));
                } else {
                    col = col.child(render_markdown_blocks(readme_blocks, accent));
                }
                col = col.child(
                    div()
                        .pt(px(8.))
                        .border_t_1()
                        .border_color(hairline_default())
                        .flex()
                        .flex_row()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_size(px(11.))
                                .text_color(c(TEXT_MUTED))
                                .child(app.source.repo().to_string()),
                        )
                        .child(secondary_btn(
                            "open-full-readme",
                            "Open README on GitHub",
                            cx.listener(move |_, _, _, _| {
                                let _ = platform::open_url(&readme_url);
                            }),
                        )),
                );
            } else if loading_readme {
                col = col.child(empty_tab_note("Fetching README from GitHub"));
            } else {
                col = col.child(empty_tab_note("No README file found for this repository"));
            }
            col.into_any_element()
        }
        DetailsTab::ReleaseNotes => {
            if let Some(rel) = release {
                let mut col = div().flex().flex_col().gap(px(12.));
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
                        .pb(px(8.))
                        .border_b_1()
                        .border_color(hairline_default())
                        .child(
                            div()
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .bg(c_alpha(ACCENT_STEEL, 0.14))
                                .border_1()
                                .border_color(c_alpha(ACCENT_STEEL, 0.30))
                                .font_family(FONT_MONO)
                                .text_size(px(12.))
                                .text_color(c(ACCENT_STEEL))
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
                        "No release notes published for this release",
                    ));
                } else {
                    col = col.child(render_markdown_blocks(release_blocks, accent));
                }
                col.into_any_element()
            } else {
                empty_tab_note("Release information has not been fetched yet")
            }
        }
        DetailsTab::Packages => render_packages_tab(app, release, installed),
    };

    let drawer = div()
        .id("details-drawer")
        .w(px(580.))
        .max_w_full()
        .h_full()
        .bg(c(BG_CARD))
        .border_l_1()
        .border_color(hairline_default())
        .shadow(floating_shadow())
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .rounded(px(12.))
                .overflow_hidden()
                .bg(c(BG_DEEPEST))
                .border_1()
                .border_color(with_alpha(accent, 0.24))
                .flex()
                .flex_col()
                .child(div().h(px(2.)).w_full().bg(accent))
                .child(
                    div()
                        .p(px(16.))
                        .bg(with_alpha(accent, 0.07))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_start()
                                .justify_between()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(12.))
                                        .child(render_app_icon(app_state, app, accent, 64.0))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.))
                                                .child(
                                                    div()
                                                        .text_size(px(18.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(c(TEXT_PRIMARY))
                                                        .truncate()
                                                        .child(app.name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(12.))
                                                        .text_color(c(TEXT_SECONDARY))
                                                        .truncate()
                                                        .child(subtitle),
                                                )
                                                .child(
                                                    div()
                                                        .mt(px(4.))
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px(8.))
                                                        .child(
                                                            div()
                                                                .h(px(22.))
                                                                .px(px(8.))
                                                                .rounded(px(6.))
                                                                .bg(status_bg)
                                                                .border_1()
                                                                .border_color(status_border)
                                                                .flex()
                                                                .flex_row()
                                                                .items_center()
                                                                .gap(px(6.))
                                                                .child(
                                                                    div()
                                                                        .size(px(6.))
                                                                        .rounded(px(99.))
                                                                        .bg(status_dot),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .font_family(FONT_MONO)
                                                                        .text_size(px(11.))
                                                                        .text_color(status_fg)
                                                                        .child(status_text),
                                                                ),
                                                        )
                                                        .when_some(
                                                            repo_meta.and_then(|m| {
                                                                m.updated_at.as_deref()
                                                            }),
                                                            |el, dt| {
                                                                el.child(
                                                                    div()
                                                                        .font_family(FONT_MONO)
                                                                        .text_size(px(11.))
                                                                        .text_color(c(TEXT_MUTED))
                                                                        .child(format!(
                                                                            "Updated {}",
                                                                            format_short_date(dt)
                                                                        )),
                                                                )
                                                            },
                                                        ),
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
                                        .child(keycap("Esc"))
                                        .child(close_modal_btn("close-details", cx)),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(19.))
                                .text_color(c(TEXT_SECONDARY))
                                .child(summary_text),
                        )
                        .child(
                            div()
                                .pt(px(4.))
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.))
                                .when(!matches!(status, AppStatus::NotInstalled), |el| {
                                    el.child(primary_btn(
                                        "drawer-open",
                                        "Open",
                                        cx.listener(move |s, _, _, cx| {
                                            s.launch_app(&id_open);
                                            cx.notify();
                                        }),
                                    ))
                                })
                                .when(
                                    matches!(
                                        status,
                                        AppStatus::NotInstalled | AppStatus::UpdateAvailable { .. }
                                    ),
                                    |el| {
                                        let lbl = if matches!(
                                            status,
                                            AppStatus::UpdateAvailable { .. }
                                        ) {
                                            "Update"
                                        } else {
                                            "Install"
                                        };
                                        el.child(primary_btn(
                                            "drawer-install",
                                            lbl,
                                            cx.listener(move |s, _, _, cx| {
                                                s.start_install_or_update(&id_action);
                                                cx.notify();
                                            }),
                                        ))
                                    },
                                )
                                .when_some(installed, |el, _| {
                                    el.child(secondary_btn(
                                        "drawer-folder",
                                        "Open folder",
                                        cx.listener(move |s, _, _, _| {
                                            if let Some(inst) = s.state.installed.get(&id_folder) {
                                                let _ = platform::open_folder_in_explorer(
                                                    &inst.install_dir,
                                                );
                                            }
                                        }),
                                    ))
                                    .child(danger_btn(
                                        "drawer-uninstall",
                                        "Uninstall",
                                        cx.listener(move |s, _, _, cx| {
                                            s.open_uninstall_modal(id_uninst.clone());
                                            cx.notify();
                                        }),
                                    ))
                                })
                                .when_some(website_url, |el, site| {
                                    el.child(secondary_btn(
                                        "drawer-website",
                                        "Website",
                                        cx.listener(move |_, _, _, _| {
                                            let _ = platform::open_url(&site);
                                        }),
                                    ))
                                })
                                .when(is_user_added, |el| {
                                    el.child(secondary_btn(
                                        "drawer-edit",
                                        "Edit",
                                        cx.listener(move |s, _, window, cx| {
                                            s.open_edit_app_modal(&id_edit, window, cx);
                                            cx.notify();
                                        }),
                                    ))
                                    .child(danger_btn(
                                        "drawer-remove",
                                        "Remove",
                                        cx.listener(move |s, _, _, cx| {
                                            s.open_remove_personal_modal(id_remove.clone());
                                            cx.notify();
                                        }),
                                    ))
                                })
                                .when(!is_user_added, |el| {
                                    el.child(secondary_btn(
                                        "drawer-suggest-edit",
                                        "Suggest edit",
                                        cx.listener(move |s, _, _, cx| {
                                            s.submit_community_edit(&id_suggest);
                                            cx.notify();
                                        }),
                                    ))
                                    .when(
                                        !is_installed,
                                        |sub| {
                                            sub.child(secondary_btn(
                                                "drawer-hide",
                                                "Hide",
                                                cx.listener(move |s, _, _, cx| {
                                                    s.hide_community_app(&id_hide);
                                                    cx.notify();
                                                }),
                                            ))
                                        },
                                    )
                                })
                                .child(secondary_btn(
                                    "drawer-gh",
                                    "GitHub",
                                    cx.listener(move |_, _, _, _| {
                                        let _ = platform::open_url(&repo_url);
                                    }),
                                )),
                        ),
                ),
        )
        .when(repo_meta.is_some() || release.is_some(), |el| {
            el.child(render_repo_stat_tiles(repo_meta, release))
        })
        .when(!topics.is_empty(), |el| {
            el.child(div().flex().flex_row().flex_wrap().gap(px(8.)).children(
                topics.into_iter().map(|t| {
                    div()
                        .h(px(24.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .bg(with_alpha(accent, 0.10))
                        .border_1()
                        .border_color(with_alpha(accent, 0.25))
                        .flex()
                        .items_center()
                        .font_family(FONT_MONO)
                        .text_size(px(11.))
                        .text_color(c(TEXT_PRIMARY))
                        .child(t)
                }),
            ))
        })
        .child(
            div().flex().flex_row().child(
                div()
                    .h(px(32.))
                    .p(px(2.))
                    .rounded(px(8.))
                    .bg(c(BG_DEEPEST))
                    .border_1()
                    .border_color(hairline_default())
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(details_tab_pill(
                        "Overview",
                        DetailsTab::Overview,
                        app_state.details_tab == DetailsTab::Overview,
                        cx,
                    ))
                    .child(details_tab_pill(
                        "Release notes",
                        DetailsTab::ReleaseNotes,
                        app_state.details_tab == DetailsTab::ReleaseNotes,
                        cx,
                    ))
                    .child(details_tab_pill(
                        "Packages",
                        DetailsTab::Packages,
                        app_state.details_tab == DetailsTab::Packages,
                        cx,
                    )),
            ),
        )
        .child(
            div()
                .id("details-tab-scroll")
                .flex_1()
                .overflow_y_scroll()
                .p(px(16.))
                .rounded(px(8.))
                .bg(c(BG_DEEPEST))
                .border_1()
                .border_color(hairline_default())
                .child(tab_body),
        );

    div()
        .id("modal-backdrop-details")
        .absolute()
        .inset_0()
        .bg(overlay_backdrop())
        .flex()
        .flex_row()
        .justify_end()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, _, cx| {
                s.modal = ModalState::None;
                cx.notify();
            }),
        )
        .child(drawer)
        .into_any_element()
}

fn details_tab_pill(
    label: &'static str,
    tab: DetailsTab,
    active: bool,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    div()
        .id(SharedString::from(format!("details-tab-{label}")))
        .h(px(26.))
        .px(px(12.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .when(active, |s| {
            s.bg(c(BG_RAISED)).shadow(top_highlight_shadow())
        })
        .text_size(px(12.))
        .font_weight(if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(if active {
            c(TEXT_PRIMARY)
        } else {
            c(TEXT_SECONDARY)
        })
        .hover(|s| s.text_color(c(TEXT_PRIMARY)))
        .cursor_pointer()
        .on_click(cx.listener(move |s, _, _, cx| {
            s.details_tab = tab;
            cx.notify();
        }))
        .child(label)
        .into_any_element()
}

fn render_repo_stat_tiles(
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

    let (fourth_label, fourth_val, fourth_icon, fourth_color) = if let Some(rel) = release
        && rel.total_downloads > 0
    {
        (
            "Downloads",
            format_compact_count(rel.total_downloads),
            "download",
            c(SEMANTIC_POSITIVE),
        )
    } else {
        (
            "Forks",
            repo_meta
                .map(|m| format_compact_count(m.forks))
                .unwrap_or_else(|| "—".into()),
            "git-fork",
            c(ACCENT_STEEL),
        )
    };

    div()
        .w_full()
        .flex()
        .flex_row()
        .gap(px(8.))
        .child(stat_tile_icon("Stars", stars_val, "star", c(ACCENT_STAR)))
        .child(stat_tile_language(lang_opt))
        .child(stat_tile_icon(
            "License",
            license_val,
            "scale",
            c(TEXT_SECONDARY),
        ))
        .child(stat_tile_icon(
            fourth_label,
            fourth_val,
            fourth_icon,
            fourth_color,
        ))
}

fn stat_tile_icon(label: &'static str, value: String, icon: &'static str, icon_color: Rgba) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .p(px(12.))
        .rounded(px(8.))
        .bg(c(BG_DEEPEST))
        .border_1()
        .border_color(hairline_default())
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .child(svg_icon(icon, 12., icon_color))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(TEXT_MUTED))
                        .child(label),
                ),
        )
        .child(
            div()
                .font_family(FONT_MONO)
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(TEXT_PRIMARY))
                .truncate()
                .child(value),
        )
}

fn stat_tile_language(language: Option<String>) -> Div {
    let dot_color = language
        .as_deref()
        .map(language_color)
        .unwrap_or_else(|| c(TEXT_MUTED));
    let val = language.unwrap_or_else(|| "—".into());

    div()
        .flex_1()
        .min_w_0()
        .p(px(12.))
        .rounded(px(8.))
        .bg(c(BG_DEEPEST))
        .border_1()
        .border_color(hairline_default())
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .child(svg_icon("code", 12., c(TEXT_MUTED)))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(TEXT_MUTED))
                        .child("Language"),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .size(px(8.))
                        .rounded(px(99.))
                        .bg(dot_color)
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_PRIMARY))
                        .truncate()
                        .child(val),
                ),
        )
}

fn render_markdown_blocks(blocks: &[MdBlock], accent: Rgba) -> AnyElement {
    let mut col = div().flex().flex_col().gap(px(10.));
    for block in blocks {
        match block {
            MdBlock::Heading { level, text } => {
                if *level <= 1 {
                    col = col.child(
                        div()
                            .pt(px(4.))
                            .pb(px(8.))
                            .border_b_1()
                            .border_color(hairline_default())
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(div().w(px(3.)).h(px(16.)).rounded(px(2.)).bg(accent))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(text.clone()),
                            ),
                    );
                } else {
                    let sz = if *level == 2 { 14. } else { 13. };
                    col = col.child(
                        div()
                            .pt(px(6.))
                            .text_size(px(sz))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child(text.clone()),
                    );
                }
            }
            MdBlock::Paragraph(text) => {
                col = col.child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(c(TEXT_SECONDARY))
                        .child(text.clone()),
                );
            }
            MdBlock::Bullet(text) => {
                col = col.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(8.))
                        .pl(px(4.))
                        .child(
                            div()
                                .mt(px(7.))
                                .size(px(5.))
                                .rounded(px(99.))
                                .bg(with_alpha(accent, 0.80))
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.))
                                .line_height(px(20.))
                                .text_color(c(TEXT_SECONDARY))
                                .child(text.clone()),
                        ),
                );
            }
            MdBlock::Blockquote(text) => {
                col = col.child(
                    div()
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .bg(with_alpha(accent, 0.06))
                        .border_l_2()
                        .border_color(with_alpha(accent, 0.65))
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .text_color(c(TEXT_SECONDARY))
                        .child(text.clone()),
                );
            }
            MdBlock::CodeBlock(code) => {
                col = col.child(
                    div()
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(c(BG_CARD))
                        .border_1()
                        .border_color(hairline_default())
                        .border_l_2()
                        .border_color(c_alpha(ACCENT_STEEL, 0.55))
                        .font_family(FONT_MONO)
                        .text_size(px(12.))
                        .text_color(c(TEXT_PRIMARY))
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
        .text_size(px(12.))
        .child(meta_kv(
            "Repository",
            app.source.repo().to_string(),
            c(TEXT_PRIMARY),
        ));

    if let Some(rel) = release {
        col = col
            .child(meta_kv(
                "Latest release",
                format!("{} ({})", rel.version, rel.detected_kind.label()),
                c(ACCENT_STEEL),
            ))
            .when_some(rel.selected_asset.as_ref(), |el, asset| {
                el.child(meta_kv(
                    "Recommended asset",
                    format!("{} · {}", asset.name, format_bytes(asset.size)),
                    c(TEXT_SECONDARY),
                ))
            });

        if rel.checksum_asset.is_some() {
            col = col.child(
                div()
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .bg(c_alpha(SEMANTIC_POSITIVE, 0.10))
                    .border_1()
                    .border_color(c_alpha(SEMANTIC_POSITIVE, 0.28))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(svg_icon("shield", 14., c(SEMANTIC_POSITIVE)))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c(SEMANTIC_POSITIVE))
                            .child("SHA-256 checksum published and verified on install"),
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
                c(TEXT_SECONDARY),
            ));
    }

    if let Some(rel) = release
        && !rel.windows_assets.is_empty()
    {
        col = col.child(
            div()
                .pt(px(8.))
                .border_t_1()
                .border_color(hairline_default())
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(TEXT_PRIMARY))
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
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .bg(if is_sel {
                        c_alpha(ACCENT_STEEL, 0.08)
                    } else {
                        c(BG_CARD)
                    })
                    .border_1()
                    .border_color(if is_sel {
                        c_alpha(ACCENT_STEEL, 0.45)
                    } else {
                        hairline_default()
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
                                        c(TEXT_PRIMARY)
                                    } else {
                                        c(TEXT_SECONDARY)
                                    })
                                    .truncate()
                                    .child(asset.name.clone()),
                            )
                            .when(is_sel, |el| {
                                el.child(
                                    div()
                                        .flex_shrink_0()
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .bg(c_alpha(ACCENT_STEEL, 0.16))
                                        .font_family(FONT_MONO)
                                        .text_size(px(10.))
                                        .text_color(c(ACCENT_STEEL))
                                        .child("Recommended"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family(FONT_MONO)
                            .text_size(px(11.))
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
        .text_size(px(13.))
        .text_color(c(TEXT_MUTED))
        .child(msg)
        .into_any_element()
}
