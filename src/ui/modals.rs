use super::{
    app::{AddAppDraft, DetailsTab, ModalState, SettingsDraft, ShelfApp, WorkerEvent},
    card::render_app_icon,
    theme::{
        ACCENT_STAR, ACCENT_STEEL, BG_CARD, BG_DEEPEST, BG_RAISED, BG_RAISED_ACTIVE,
        BG_RAISED_HOVER, FONT_MONO, PRIMARY_BTN_ACTIVE, PRIMARY_BTN_BG, PRIMARY_BTN_HOVER,
        PRIMARY_BTN_TEXT, SEMANTIC_NEGATIVE, SEMANTIC_POSITIVE, TEXT_MUTED, TEXT_PRIMARY,
        TEXT_SECONDARY, c, c_alpha, floating_shadow, hairline_default, hairline_hover,
        hairline_subtle, keycap, language_color, overlay_backdrop, parse_hex_rgb, svg_icon,
        top_highlight_shadow, with_alpha,
    },
};
use gpui::{prelude::*, *};
use gpui_component::input::{Input, InputState};
use shelf::{
    core::{
        github::{self, MdBlock},
        model::{
            AppStatus, compute_app_status, format_bytes, format_compact_count, format_short_date,
        },
        storage,
    },
    platform,
};

const ACCENT_PALETTE: &[&str] = &[
    "#58A6FF", "#38BDF8", "#4CC38A", "#F59E0B", "#A78BFA", "#F472B6", "#E5484D",
];

pub fn render_modal(
    app: &ShelfApp,
    _window: &mut Window,
    cx: &mut Context<ShelfApp>,
) -> Option<AnyElement> {
    match &app.modal {
        ModalState::None => None,
        ModalState::Details(id) => Some(render_details_drawer(app, id, cx)),
        ModalState::AddApp(draft) => Some(render_add_app_modal(draft, cx)),
        ModalState::Settings(draft) => Some(render_settings_modal(app, draft, cx)),
        ModalState::ConfirmUninstall(id) => Some(render_confirm_uninstall_modal(app, id, cx)),
    }
}

fn render_details_drawer(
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
    let readme_err = app_state.readme_errors.get(&app.id);
    let loading_readme = app_state.loading_readme_for.as_deref() == Some(app.id.as_str());
    let status = compute_app_status(installed, release);

    let id_open = app.id.clone();
    let id_action = app.id.clone();
    let id_folder = app.id.clone();
    let id_uninst = app.id.clone();
    let id_retry = app.id.clone();
    let repo_url = format!("https://github.com/{}", app.source.repo());
    let readme_url = format!("{repo_url}#readme");
    let website_url = repo_meta
        .and_then(|m| m.homepage.clone())
        .or_else(|| app.homepage.clone())
        .filter(|u| !u.trim().is_empty() && u.trim_end_matches('/') != repo_url);

    let source_label = if app.user_added { "My Apps" } else { "Community" };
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
                hairline_subtle(),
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
            } else if let Some(entry) = readme {
                let blocks = github::parse_markdown_blocks(&entry.content);
                if blocks.is_empty() {
                    col = col.child(empty_tab_note("No readable sections found in this README"));
                } else {
                    col = col.child(render_markdown_blocks(&blocks, accent));
                }
                col = col.child(
                    div()
                        .pt(px(8.))
                        .border_t_1()
                        .border_color(hairline_subtle())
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
                        .border_color(hairline_subtle())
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
                let blocks = github::parse_markdown_blocks(rel.release_notes.trim());
                if blocks.is_empty() {
                    col = col.child(empty_tab_note("No release notes published for this release"));
                } else {
                    col = col.child(render_markdown_blocks(&blocks, accent));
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
            // App-accented hero card (2px accent top rail + subtle 8% accent tint + 64px recessed icon + actions)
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
                                        let lbl =
                                            if matches!(status, AppStatus::UpdateAvailable { .. }) {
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
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(8.))
                    .children(topics.into_iter().map(|t| {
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
                    })),
            )
        })
        .child(
            // Segmented tab control: Overview | Release notes | Packages
            div()
                .flex()
                .flex_row()
                .child(
                    div()
                        .h(px(32.))
                        .p(px(2.))
                        .rounded(px(8.))
                        .bg(c(BG_DEEPEST))
                        .border_1()
                        .border_color(hairline_subtle())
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
                .border_color(hairline_subtle())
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
        .on_mouse_down(MouseButton::Left, cx.listener(|s, _, _, cx| {
            s.modal = ModalState::None;
            cx.notify();
        }))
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
        .when(active, |s| s.bg(c(BG_RAISED)).shadow(top_highlight_shadow()))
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
        .child(stat_tile_icon(
            "Stars",
            stars_val,
            "star",
            c(ACCENT_STAR),
        ))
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

fn stat_tile_icon(
    label: &'static str,
    value: String,
    icon: &'static str,
    icon_color: Rgba,
) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .p(px(12.))
        .rounded(px(8.))
        .bg(c(BG_DEEPEST))
        .border_1()
        .border_color(hairline_subtle())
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
        .border_color(hairline_subtle())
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
                .child(div().size(px(8.)).rounded(px(99.)).bg(dot_color).flex_shrink_0())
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
                            .border_color(hairline_subtle())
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
                        .border_color(hairline_subtle())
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
                .border_color(hairline_subtle())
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
                right.push_str(&format!(" · {} dl", format_compact_count(asset.download_count)));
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
                        hairline_subtle()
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

fn render_add_app_modal(draft: &AddAppDraft, cx: &mut Context<ShelfApp>) -> AnyElement {
    let probing = draft.probing;
    let probed_release = draft.probed_release.clone();
    let probed_app = draft.probed_app.clone();
    let probed_meta = draft.probed_meta.clone();
    let selected_accent = draft.accent.clone();

    let dialog = div()
        .id("add-app-dialog")
        .w(px(500.))
        .max_w_full()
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
        .child(modal_header("Add to My Apps", "close-add", cx))
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(TEXT_MUTED))
                .child("Saved locally on this device only — never shared with the Community catalog"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("GitHub repository"))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.))
                        .child(input_box(&draft.repo_input).flex_1())
                        .child(primary_btn(
                            "btn-probe-repo",
                            if probing { "Fetching" } else { "Fetch" },
                            cx.listener(|s, _, _, cx| {
                                let repo_val = match &mut s.modal {
                                    ModalState::AddApp(d) => {
                                        if d.probing {
                                            return;
                                        }
                                        d.probing = true;
                                        d.probe_error = None;
                                        d.repo_input.read(cx).value().to_string()
                                    }
                                    _ => return,
                                };
                                let token = s.config.github_token.clone();
                                let tx = s.tx.clone();
                                std::thread::spawn(move || {
                                    let res = github::probe_repo(&repo_val, token.as_deref());
                                    let _ = tx.send(WorkerEvent::RepoProbed(Box::new(res)));
                                });
                                cx.notify();
                            }),
                        )),
                ),
        )
        .when_some(draft.probe_error.as_ref(), |el, err| {
            el.child(
                div()
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(c_alpha(SEMANTIC_NEGATIVE, 0.12))
                    .border_1()
                    .border_color(c_alpha(SEMANTIC_NEGATIVE, 0.35))
                    .text_size(px(12.))
                    .text_color(c(SEMANTIC_NEGATIVE))
                    .child(err.clone()),
            )
        })
        .when_some(probed_app.as_ref(), |el, pa| {
            let asset_desc = probed_release
                .as_ref()
                .and_then(|r| r.selected_asset.as_ref())
                .map(|a| format!("{} ({})", a.name, format_bytes(a.size)))
                .unwrap_or_else(|| "No Windows asset matched".into());
            let ver = probed_release
                .as_ref()
                .map(|r| r.version.clone())
                .unwrap_or_else(|| "None".into());
            let stars_lang = probed_meta
                .as_ref()
                .map(|m| {
                    let s = format_compact_count(m.stars);
                    match &m.language {
                        Some(l) => format!("{s} stars · {l}"),
                        None => format!("{s} stars"),
                    }
                })
                .unwrap_or_else(|| "—".into());
            let icon_status = if pa.icon_url.is_some() {
                ("Auto-detected", c(SEMANTIC_POSITIVE))
            } else {
                ("Monogram fallback", c(TEXT_MUTED))
            };
            el.child(
                div()
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(c(BG_DEEPEST))
                    .border_1()
                    .border_color(hairline_subtle())
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .child(meta_kv(
                        "Detected",
                        format!("{} by {}", pa.name, pa.author),
                        c(TEXT_PRIMARY),
                    ))
                    .child(meta_kv("Repository stats", stars_lang, c(TEXT_SECONDARY)))
                    .child(meta_kv("Latest version", ver, c(SEMANTIC_POSITIVE)))
                    .child(meta_kv("Asset", asset_desc, c(TEXT_SECONDARY)))
                    .child(meta_kv("Icon", icon_status.0.to_string(), icon_status.1)),
            )
        })
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(field_label("Display name"))
                        .child(input_box(&draft.name_input)),
                )
                .child(
                    div()
                        .w(px(152.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(field_label("Category"))
                        .child(input_box(&draft.category_input)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Tagline"))
                .child(input_box(&draft.tagline_input)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Icon URL (optional)"))
                .child(input_box(&draft.icon_url_input)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Icon accent"))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.))
                        .children(ACCENT_PALETTE.iter().map(|&hex| {
                            let col = parse_hex_rgb(hex);
                            let active = selected_accent.eq_ignore_ascii_case(hex);
                            div()
                                .id(SharedString::from(format!("swatch-{hex}")))
                                .size(px(24.))
                                .rounded(px(6.))
                                .bg(col)
                                .border_2()
                                .border_color(if active {
                                    c(TEXT_PRIMARY)
                                } else {
                                    c_alpha(BG_CARD, 0.0)
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if let ModalState::AddApp(d) = &mut s.modal {
                                        d.accent = hex.to_string();
                                    }
                                    cx.notify();
                                }))
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap(px(8.))
                .child(secondary_btn(
                    "add-cancel",
                    "Cancel",
                    cx.listener(|s, _, _, cx| {
                        s.modal = ModalState::None;
                        cx.notify();
                    }),
                ))
                .child(primary_btn(
                    "add-confirm",
                    "Add to My Apps",
                    cx.listener(|s, _, _, cx| {
                        let (mut new_app, rel_opt, meta_opt) = match &s.modal {
                            ModalState::AddApp(d) => {
                                let Some(mut app) = d.probed_app.clone() else {
                                    return;
                                };
                                let name_ov = d.name_input.read(cx).value().trim().to_string();
                                if !name_ov.is_empty() {
                                    app.name = name_ov;
                                }
                                let tag_ov = d.tagline_input.read(cx).value().trim().to_string();
                                if !tag_ov.is_empty() {
                                    app.tagline = tag_ov;
                                }
                                let cat_ov = d.category_input.read(cx).value().trim().to_string();
                                if !cat_ov.is_empty() {
                                    app.category = cat_ov;
                                }
                                let icon_ov = d.icon_url_input.read(cx).value().trim().to_string();
                                app.icon_url = if icon_ov.is_empty() {
                                    None
                                } else {
                                    Some(icon_ov)
                                };
                                app.accent = d.accent.clone();
                                app.user_added = true;
                                (app, d.probed_release.clone(), d.probed_meta.clone())
                            }
                            _ => return,
                        };

                        while s.apps.iter().any(|existing| existing.id == new_app.id) {
                            new_app.id.push_str("-custom");
                        }

                        if let Some(rel) = rel_opt {
                            s.release_cache.entries.insert(new_app.id.clone(), rel);
                            let _ = storage::save_release_cache(&s.paths, &s.release_cache);
                        }
                        if let Some(meta) = meta_opt {
                            s.repo_cache.entries.insert(new_app.id.clone(), meta);
                            let _ = storage::save_repo_cache(&s.paths, &s.repo_cache);
                        }
                        s.config.custom_apps.push(new_app.clone());
                        let _ = storage::save_config(&s.paths, &s.config);
                        s.rebuild_merged_apps();
                        s.spawn_icon_fetches();
                        s.modal = ModalState::None;
                        s.set_toast(format!("Added {} to My Apps", new_app.name), false);
                        cx.notify();
                    }),
                )),
        );

    wrap_centered_modal("add", dialog, cx)
}

fn render_settings_modal(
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
                // --- GENERAL ---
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
                        .border_color(hairline_subtle())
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
                        .child(div().h(px(1.)).bg(hairline_subtle()))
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
                        .border_color(hairline_subtle())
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
                        .child(div().h(px(1.)).bg(hairline_subtle()))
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
                        ),
                )
                .child(
                    div()
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(c(BG_DEEPEST))
                        .border_1()
                        .border_color(hairline_subtle())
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
                // --- COLLAPSIBLE ADVANCED SECTION ---
                .child(
                    div()
                        .id("settings-advanced-toggle")
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(8.))
                        .bg(c(BG_RAISED))
                        .border_1()
                        .border_color(hairline_subtle())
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
                            .border_color(hairline_subtle())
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
                                    .border_color(hairline_subtle())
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
                        let ModalState::Settings(d) = &s.modal else {
                            return;
                        };
                        let cat_url = d.catalog_url_input.read(cx).value().trim().to_string();
                        let apps_dir = d.apps_dir_input.read(cx).value().trim().to_string();
                        let new_token = d.token_input.read(cx).value().trim().to_string();
                        let self_repo = d.self_repo_input.read(cx).value().trim().to_string();

                        s.config.catalog_url = (!cat_url.is_empty()).then_some(cat_url);
                        s.config.apps_dir =
                            (!apps_dir.is_empty()).then(|| std::path::PathBuf::from(apps_dir));
                        s.config.shelf_self_repo = (!self_repo.is_empty()).then_some(self_repo);
                        s.config.enable_community_apps = d.enable_community_apps;
                        s.config.check_updates_on_startup = d.check_on_startup;
                        s.config.create_start_menu_shortcuts = d.create_shortcuts;

                        let token_res = if !new_token.is_empty() {
                            match storage::save_github_token(&s.paths, Some(&new_token)) {
                                Ok(()) => {
                                    s.config.github_token = Some(new_token);
                                    Ok(())
                                }
                                Err(e) => Err(e),
                            }
                        } else if d.clear_token_requested {
                            match storage::save_github_token(&s.paths, None) {
                                Ok(()) => {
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

                        s.paths = s.paths.with_apps_dir(s.config.apps_dir.as_deref());
                        let _ = s.paths.ensure_dirs();

                        match storage::save_config(&s.paths, &s.config) {
                            Ok(()) => {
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

fn render_confirm_uninstall_modal(
    app_state: &ShelfApp,
    app_id: &str,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    let name = app_state.app_name(app_id);
    let inst = app_state.state.installed.get(app_id);
    let size_text = app_state
        .uninstall_preview_bytes
        .as_ref()
        .filter(|(id, bytes)| id == app_id && *bytes > 0)
        .map(|(_, bytes)| format!(" ({})", format_bytes(*bytes)))
        .unwrap_or_default();
    let path_text = inst
        .map(|i| i.install_dir.display().to_string())
        .unwrap_or_default();
    let id_confirm = app_id.to_string();

    let dialog = div()
        .id("uninstall-dialog")
        .w(px(420.))
        .max_w_full()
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
        .child(modal_header(format!("Uninstall {name}"), "close-uninst", cx))
        .child(
            div()
                .text_size(px(13.))
                .text_color(c(TEXT_SECONDARY))
                .child(format!(
                    "Remove {name}{size_text} and its Shelf shortcuts from this device"
                )),
        )
        .when(!path_text.is_empty(), |el| {
            el.child(
                div()
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(c(BG_DEEPEST))
                    .border_1()
                    .border_color(hairline_subtle())
                    .font_family(FONT_MONO)
                    .text_size(px(12.))
                    .text_color(c(TEXT_MUTED))
                    .child(path_text),
            )
        })
        .child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap(px(8.))
                .child(secondary_btn(
                    "uninst-cancel",
                    "Cancel",
                    cx.listener(|s, _, _, cx| {
                        s.modal = ModalState::None;
                        cx.notify();
                    }),
                ))
                .child(danger_btn(
                    "uninst-confirm",
                    "Uninstall",
                    cx.listener(move |s, _, _, cx| {
                        s.modal = ModalState::None;
                        s.start_uninstall(&id_confirm);
                        cx.notify();
                    }),
                )),
        );

    wrap_centered_modal("uninstall", dialog, cx)
}

fn wrap_centered_modal<E: IntoElement + Styled + 'static>(
    name: &'static str,
    dialog: E,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    div()
        .id(SharedString::from(format!("modal-backdrop-{name}")))
        .absolute()
        .inset_0()
        .bg(overlay_backdrop())
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.))
        .on_mouse_down(MouseButton::Left, cx.listener(|s, _, _, cx| {
            s.modal = ModalState::None;
            cx.notify();
        }))
        .child(dialog)
        .into_any_element()
}

fn helper_caption(text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(12.))
        .text_color(c(TEXT_MUTED))
        .child(text)
}

fn toggle_row_with_hint(
    id: &'static str,
    label: &'static str,
    hint: &'static str,
    checked: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(13.)).text_color(c(TEXT_PRIMARY)).child(label))
                .child(div().text_size(px(12.)).text_color(c(TEXT_MUTED)).child(hint)),
        )
        .child(
            div()
                .flex_shrink_0()
                .w(px(36.))
                .h(px(20.))
                .p(px(2.))
                .rounded(px(99.))
                .bg(if checked {
                    c_alpha(ACCENT_STEEL, 0.35)
                } else {
                    c(BG_RAISED)
                })
                .border_1()
                .border_color(if checked {
                    c(ACCENT_STEEL)
                } else {
                    hairline_default()
                })
                .flex()
                .flex_row()
                .justify_end()
                .when(!checked, |el| el.justify_start())
                .child(
                    div()
                        .size(px(14.))
                        .rounded(px(99.))
                        .bg(if checked {
                            c(ACCENT_STEEL)
                        } else {
                            c(TEXT_MUTED)
                        }),
                ),
        )
}

fn modal_header(
    title: impl Into<SharedString>,
    close_id: &'static str,
    cx: &mut Context<ShelfApp>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(TEXT_PRIMARY))
                .child(title.into()),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(keycap("Esc"))
                .child(close_modal_btn(close_id, cx)),
        )
}

fn close_modal_btn(id: &'static str, cx: &mut Context<ShelfApp>) -> impl IntoElement {
    div()
        .id(id)
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(c(BG_RAISED))
        .border_1()
        .border_color(hairline_default())
        .hover(|s| s.bg(c(BG_RAISED_HOVER)).border_color(hairline_hover()))
        .active(|s| s.bg(c(BG_RAISED_ACTIVE)))
        .cursor_pointer()
        .on_click(cx.listener(|s, _, _, cx| {
            s.modal = ModalState::None;
            cx.notify();
        }))
        .child(svg_icon("x", 14., c(TEXT_SECONDARY)))
}

fn field_label(label: &'static str) -> impl IntoElement {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_SECONDARY))
        .child(label)
}

fn input_box(state: &Entity<InputState>) -> Div {
    div()
        .h(px(36.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .bg(c(BG_RAISED))
        .border_1()
        .border_color(hairline_default())
        .child(
            div().w_full().min_w_0().child(
                Input::new(state)
                    .bordered(false)
                    .focus_bordered(false)
                    .appearance(false),
            ),
        )
}

fn meta_kv(k: &'static str, v: String, val_color: Rgba) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .justify_between()
        .gap(px(12.))
        .child(div().text_color(c(TEXT_MUTED)).flex_shrink_0().child(k))
        .child(
            div()
                .font_family(FONT_MONO)
                .text_color(val_color)
                .truncate()
                .child(v),
        )
}

fn primary_btn(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(36.))
        .px(px(16.))
        .rounded(px(8.))
        .bg(c(PRIMARY_BTN_BG))
        .hover(|s| s.bg(c(PRIMARY_BTN_HOVER)))
        .active(|s| s.bg(c(PRIMARY_BTN_ACTIVE)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(PRIMARY_BTN_TEXT))
        .on_click(on_click)
        .child(label)
}

fn secondary_btn(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(36.))
        .px(px(16.))
        .rounded(px(8.))
        .bg(c(BG_RAISED))
        .border_1()
        .border_color(hairline_default())
        .shadow(top_highlight_shadow())
        .hover(|s| s.bg(c(BG_RAISED_HOVER)).border_color(hairline_hover()))
        .active(|s| s.bg(c(BG_RAISED_ACTIVE)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_PRIMARY))
        .on_click(on_click)
        .child(label)
}

fn danger_btn(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(36.))
        .px(px(16.))
        .rounded(px(8.))
        .bg(c_alpha(SEMANTIC_NEGATIVE, 0.14))
        .border_1()
        .border_color(c_alpha(SEMANTIC_NEGATIVE, 0.40))
        .hover(|s| s.bg(c_alpha(SEMANTIC_NEGATIVE, 0.24)))
        .active(|s| s.bg(c_alpha(SEMANTIC_NEGATIVE, 0.18)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(SEMANTIC_NEGATIVE))
        .on_click(on_click)
        .child(label)
}
