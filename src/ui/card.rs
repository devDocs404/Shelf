use super::{
    app::ShelfApp,
    theme::{
        ACCENT_STEEL, BG_CARD, BG_CARD_HOVER, BG_DEEPEST, BG_RAISED, BG_RAISED_ACTIVE,
        BG_RAISED_HOVER, FONT_MONO, PRIMARY_BTN_ACTIVE, PRIMARY_BTN_BG, PRIMARY_BTN_HOVER,
        PRIMARY_BTN_TEXT, SEMANTIC_NEGATIVE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, c, c_alpha,
        floating_shadow, hairline_default, hairline_hover, svg_icon, top_highlight_shadow,
        with_alpha,
    },
};
use gpui::{prelude::*, *};
use shelf::{
    core::model::{
        AppStatus, CatalogApp, ReleaseInfo, RepoMetadata, compute_app_status, format_bytes,
        format_compact_count,
    },
    platform,
};

pub fn render_grid_card(
    app_state: &ShelfApp,
    app: &CatalogApp,
    cx: &mut Context<ShelfApp>,
) -> Stateful<Div> {
    let accent = app_state.app_accent(app);
    let installed = app_state.state.installed.get(&app.id);
    let release = app_state.release_cache.entries.get(&app.id);
    let repo_meta = app_state.repo_cache.entries.get(&app.id);
    let status = compute_app_status(installed, release);
    let job = app_state.active_jobs.get(&app.id);
    let menu_open = app_state.open_menu_app.as_deref() == Some(app.id.as_str());
    let has_update = matches!(status, AppStatus::UpdateAvailable { .. });

    let app_id_menu = app.id.clone();
    let app_id_details = app.id.clone();

    div()
        .id(SharedString::from(format!("card-{}", app.id)))
        .relative()
        .w_full()
        .p(px(20.))
        .rounded(px(12.))
        .bg(c(BG_CARD))
        .border_1()
        .border_color(if menu_open {
            hairline_hover()
        } else {
            hairline_default()
        })
        .shadow(top_highlight_shadow())
        .hover(|s| s.bg(c(BG_CARD_HOVER)).border_color(hairline_hover()))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            // Header: Recessed Icon Bay + Title/Tagline/Meta + Overflow Trigger
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(12.))
                .child(render_app_icon(app_state, app, accent, 56.0))
                .child(
                    div()
                        .id(SharedString::from(format!("card-info-{}", app.id)))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .cursor_pointer()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.open_details_modal(app_id_details.clone());
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(TEXT_PRIMARY))
                                        .truncate()
                                        .child(app.name.clone()),
                                )
                                .when(has_update, |el| {
                                    el.child(
                                        div()
                                            .size(px(6.))
                                            .rounded(px(99.))
                                            .bg(c(ACCENT_STEEL))
                                            .flex_shrink_0(),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(c(TEXT_SECONDARY))
                                .truncate()
                                .child(app.tagline.clone()),
                        )
                        .child(
                            div()
                                .mt(px(4.))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.))
                                .child(render_author_meta(app, repo_meta))
                                .child(render_version_figure(&status, release)),
                        ),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("menu-btn-{}", app.id)))
                        .size(px(32.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .bg(if menu_open {
                            c(BG_RAISED)
                        } else {
                            c_alpha(BG_RAISED, 0.0)
                        })
                        .border_1()
                        .border_color(hairline_default())
                        .hover(|s| s.bg(c(BG_RAISED)).border_color(hairline_hover()))
                        .active(|s| s.bg(c(BG_RAISED_ACTIVE)))
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.toggle_card_menu(app_id_menu.clone());
                            cx.notify();
                        }))
                        .child(svg_icon("more", 14., c(TEXT_SECONDARY))),
                ),
        )
        .child(render_card_action_area(app, &status, release, job, cx))
        .when(menu_open, |el| {
            el.child(render_overflow_menu(app, &status, cx))
        })
}

pub fn render_list_row(
    app_state: &ShelfApp,
    app: &CatalogApp,
    cx: &mut Context<ShelfApp>,
) -> Stateful<Div> {
    let accent = app_state.app_accent(app);
    let installed = app_state.state.installed.get(&app.id);
    let release = app_state.release_cache.entries.get(&app.id);
    let repo_meta = app_state.repo_cache.entries.get(&app.id);
    let status = compute_app_status(installed, release);
    let job = app_state.active_jobs.get(&app.id);
    let menu_open = app_state.open_menu_app.as_deref() == Some(app.id.as_str());
    let has_update = matches!(status, AppStatus::UpdateAvailable { .. });

    let app_id_details = app.id.clone();
    let app_id_menu = app.id.clone();

    div()
        .id(SharedString::from(format!("row-{}", app.id)))
        .relative()
        .w_full()
        .h(px(64.))
        .px(px(16.))
        .rounded(px(10.))
        .bg(c(BG_CARD))
        .border_1()
        .border_color(hairline_default())
        .shadow(top_highlight_shadow())
        .hover(|s| s.bg(c(BG_CARD_HOVER)).border_color(hairline_hover()))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .child(
            div()
                .id(SharedString::from(format!("row-info-{}", app.id)))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.))
                .cursor_pointer()
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.open_details_modal(app_id_details.clone());
                    cx.notify();
                }))
                .child(render_app_icon(app_state, app, accent, 40.0))
                .child(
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
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(app.name.clone()),
                                )
                                .when(has_update, |el| {
                                    el.child(
                                        div().size(px(6.)).rounded(px(99.)).bg(c(ACCENT_STEEL)),
                                    )
                                })
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(c(TEXT_MUTED))
                                        .child(app.author.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(TEXT_SECONDARY))
                                .truncate()
                                .child(app.tagline.clone()),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.))
                .child(
                    div()
                        .w(px(72.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap(px(4.))
                        .when_some(repo_meta, |el, meta| {
                            el.child(svg_icon("star", 12., c(TEXT_MUTED))).child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_size(px(12.))
                                    .text_color(c(TEXT_MUTED))
                                    .child(format_compact_count(meta.stars)),
                            )
                        }),
                )
                .child(
                    div()
                        .w(px(96.))
                        .text_size(px(12.))
                        .text_color(c(TEXT_MUTED))
                        .truncate()
                        .child(app.category.clone()),
                )
                .child(
                    div()
                        .w(px(120.))
                        .flex()
                        .justify_end()
                        .child(render_version_figure(&status, release)),
                )
                .child(
                    div()
                        .w(px(184.))
                        .child(render_card_action_area(app, &status, release, job, cx)),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("row-menu-{}", app.id)))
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
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.toggle_card_menu(app_id_menu.clone());
                            cx.notify();
                        }))
                        .child(svg_icon("more", 14., c(TEXT_SECONDARY))),
                ),
        )
        .when(menu_open, |el| {
            el.child(render_overflow_menu(app, &status, cx))
        })
}

fn render_author_meta(app: &CatalogApp, repo_meta: Option<&RepoMetadata>) -> Div {
    let stars = repo_meta.map(|m| format_compact_count(m.stars));
    let lang = repo_meta.and_then(|m| m.language.clone());

    div()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.))
        .text_color(c(TEXT_MUTED))
        .child(div().truncate().child(app.author.clone()))
        .when_some(stars, |el, count| {
            el.child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.))
                    .child(svg_icon("star", 12., c(TEXT_MUTED)))
                    .child(div().font_family(FONT_MONO).child(count)),
            )
        })
        .when_some(lang, |el, l| {
            el.child(div().flex_shrink_0().truncate().child(l))
        })
}

/// Recessed machined bay framing either real app artwork or a clean flat monogram emblem.
pub fn render_app_icon(app_state: &ShelfApp, app: &CatalogApp, accent: Rgba, size_px: f32) -> Div {
    let outer_radius = if size_px >= 50.0 { 10.0 } else { 8.0 };
    let pad = 4.0;
    let inner_size = size_px - (pad * 2.0);
    let inner_radius = (outer_radius - pad).max(4.0);

    if let Some(icon_path) = app_state.cached_icons.get(&app.id) {
        return div()
            .size(px(size_px))
            .p(px(pad))
            .flex_shrink_0()
            .rounded(px(outer_radius))
            .bg(c(BG_DEEPEST))
            .border_1()
            .border_color(hairline_default())
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .size(px(inner_size))
                    .rounded(px(inner_radius))
                    .overflow_hidden()
                    .child(
                        img(icon_path.clone())
                            .size(px(inner_size))
                            .object_fit(ObjectFit::Cover),
                    ),
            );
    }

    let initials: String = app
        .name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(2)
        .collect::<String>()
        .to_uppercase();

    div()
        .size(px(size_px))
        .p(px(pad))
        .flex_shrink_0()
        .rounded(px(outer_radius))
        .bg(c(BG_DEEPEST))
        .border_1()
        .border_color(hairline_default())
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(px(inner_size))
                .rounded(px(inner_radius))
                .bg(with_alpha(accent, 0.14))
                .border_1()
                .border_color(with_alpha(accent, 0.28))
                .flex()
                .items_center()
                .justify_center()
                .font_family(FONT_MONO)
                .text_size(px(if size_px >= 50.0 { 15.0 } else { 12.0 }))
                .font_weight(FontWeight::MEDIUM)
                .text_color(accent)
                .child(if initials.is_empty() {
                    "S".into()
                } else {
                    initials
                }),
        )
}

fn render_version_figure(status: &AppStatus<'_>, release: Option<&ReleaseInfo>) -> Div {
    let (text, color) = match status {
        AppStatus::InstalledUpToDate(inst) => (inst.version.clone(), c(TEXT_SECONDARY)),
        AppStatus::UpdateAvailable {
            installed,
            latest_version,
        } => (
            format!("{} → {}", installed.version, latest_version),
            c(ACCENT_STEEL),
        ),
        AppStatus::NotInstalled => {
            let v = release
                .map(|r| r.version.clone())
                .unwrap_or_else(|| "—".into());
            (v, c(TEXT_MUTED))
        }
    };

    div()
        .flex_shrink_0()
        .font_family(FONT_MONO)
        .text_size(px(12.))
        .text_color(color)
        .child(text)
}

fn render_card_action_area(
    app: &CatalogApp,
    status: &AppStatus<'_>,
    release: Option<&ReleaseInfo>,
    job: Option<&super::app::ActiveJob>,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    if let Some(active) = job {
        let frac = active.progress.fraction();
        let app_id = app.id.clone();
        return div()
            .h(px(36.))
            .w_full()
            .relative()
            .overflow_hidden()
            .rounded(px(8.))
            .bg(c(BG_DEEPEST))
            .border_1()
            .border_color(hairline_default())
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px(px(12.))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(relative(frac))
                    .bg(c_alpha(ACCENT_STEEL, 0.20))
                    .border_r_2()
                    .border_color(c(ACCENT_STEEL)),
            )
            .child(
                div()
                    .relative()
                    .font_family(FONT_MONO)
                    .text_size(px(12.))
                    .text_color(c(TEXT_PRIMARY))
                    .truncate()
                    .child(active.progress.message.clone()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("cancel-{}", app.id)))
                    .relative()
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .hover(|s| s.bg(c(BG_RAISED)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.cancel_job(&app_id);
                        cx.notify();
                    }))
                    .child(svg_icon("x", 12., c(TEXT_SECONDARY))),
            )
            .into_any_element();
    }

    match status {
        AppStatus::InstalledUpToDate(_) => {
            let app_id = app.id.clone();
            div()
                .id(SharedString::from(format!("open-{}", app.id)))
                .h(px(36.))
                .w_full()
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
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.launch_app(&app_id);
                    cx.notify();
                }))
                .child("Open")
                .into_any_element()
        }
        AppStatus::UpdateAvailable { latest_version, .. } => {
            let id_update = app.id.clone();
            let id_open = app.id.clone();
            div()
                .h(px(36.))
                .w_full()
                .flex()
                .flex_row()
                .gap(px(8.))
                .child(
                    div()
                        .id(SharedString::from(format!("update-{}", app.id)))
                        .flex_1()
                        .h_full()
                        .rounded(px(8.))
                        .bg(c(PRIMARY_BTN_BG))
                        .hover(|s| s.bg(c(PRIMARY_BTN_HOVER)))
                        .active(|s| s.bg(c(PRIMARY_BTN_ACTIVE)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(PRIMARY_BTN_TEXT))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.start_install_or_update(&id_update);
                            cx.notify();
                        }))
                        .child(svg_icon("arrow-up", 14., c(PRIMARY_BTN_TEXT)))
                        .child(format!("Update {latest_version}")),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("open-upd-{}", app.id)))
                        .px(px(14.))
                        .h_full()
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
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.launch_app(&id_open);
                            cx.notify();
                        }))
                        .child("Open"),
                )
                .into_any_element()
        }
        AppStatus::NotInstalled => {
            let id_install = app.id.clone();
            let size_label = release
                .and_then(|r| r.selected_asset.as_ref())
                .filter(|a| a.size > 0)
                .map(|a| format_bytes(a.size));

            div()
                .h(px(36.))
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.))
                .when_some(size_label, |el, sz| {
                    el.child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(px(12.))
                            .text_color(c(TEXT_MUTED))
                            .flex_shrink_0()
                            .child(sz),
                    )
                })
                .child(
                    div()
                        .id(SharedString::from(format!("install-{}", app.id)))
                        .flex_1()
                        .h_full()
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
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.start_install_or_update(&id_install);
                            cx.notify();
                        }))
                        .child("Install"),
                )
                .into_any_element()
        }
    }
}

fn render_overflow_menu(
    app: &CatalogApp,
    status: &AppStatus<'_>,
    cx: &mut Context<ShelfApp>,
) -> Stateful<Div> {
    let is_installed = !matches!(status, AppStatus::NotInstalled);
    let is_update = matches!(status, AppStatus::UpdateAvailable { .. });
    let is_user_added = app.user_added;

    let id_open = app.id.clone();
    let id_install = app.id.clone();
    let id_check = app.id.clone();
    let id_details = app.id.clone();
    let id_edit = app.id.clone();
    let id_suggest = app.id.clone();
    let id_folder = app.id.clone();
    let id_shortcut = app.id.clone();
    let id_uninst = app.id.clone();
    let id_remove = app.id.clone();
    let id_hide = app.id.clone();
    let repo_url = format!("https://github.com/{}", app.source.repo());

    div()
        .id(SharedString::from(format!("overflow-{}", app.id)))
        .absolute()
        .top(px(44.))
        .right(px(16.))
        .w(px(212.))
        .p(px(4.))
        .rounded(px(10.))
        .bg(c(BG_CARD))
        .border_1()
        .border_color(hairline_hover())
        .shadow(floating_shadow())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .flex()
        .flex_col()
        .gap(px(2.))
        .when(is_installed, |el| {
            el.child(menu_item(
                "play",
                "Open",
                false,
                cx.listener(move |s, _, _, cx| {
                    s.open_menu_app = None;
                    s.launch_app(&id_open);
                    cx.notify();
                }),
            ))
        })
        .when(!is_installed || is_update, |el| {
            let lbl = if is_update { "Update now" } else { "Install" };
            el.child(menu_item(
                "download",
                lbl,
                false,
                cx.listener(move |s, _, _, cx| {
                    s.open_menu_app = None;
                    s.start_install_or_update(&id_install);
                    cx.notify();
                }),
            ))
        })
        .child(menu_item(
            "refresh",
            "Check for update",
            false,
            cx.listener(move |s, _, _, cx| {
                s.open_menu_app = None;
                s.start_check_single_update(&id_check);
                cx.notify();
            }),
        ))
        .child(menu_item(
            "info",
            "Details",
            false,
            cx.listener(move |s, _, _, cx| {
                s.open_details_modal(id_details.clone());
                cx.notify();
            }),
        ))
        .when(is_installed, |el| {
            el.child(menu_item(
                "folder",
                "Open folder",
                false,
                cx.listener(move |s, _, _, cx| {
                    s.open_menu_app = None;
                    if let Some(inst) = s.state.installed.get(&id_folder) {
                        let _ = platform::open_folder_in_explorer(&inst.install_dir);
                    }
                    cx.notify();
                }),
            ))
            .child(menu_item(
                "shortcut",
                "Toggle desktop shortcut",
                false,
                cx.listener(move |s, _, _, cx| {
                    s.open_menu_app = None;
                    s.toggle_desktop_shortcut(&id_shortcut);
                    cx.notify();
                }),
            ))
        })
        .when(is_user_added, |el| {
            el.child(menu_item(
                "edit",
                "Edit app",
                false,
                cx.listener(move |s, _, window, cx| {
                    s.open_edit_app_modal(&id_edit, window, cx);
                    cx.notify();
                }),
            ))
        })
        .when(!is_user_added, |el| {
            el.child(menu_item(
                "edit",
                "Suggest edit",
                false,
                cx.listener(move |s, _, _, cx| {
                    s.open_menu_app = None;
                    s.submit_community_edit(&id_suggest);
                    cx.notify();
                }),
            ))
        })
        .child(menu_item(
            "external-link",
            "View on GitHub",
            false,
            cx.listener(move |s, _, _, cx| {
                s.open_menu_app = None;
                let _ = platform::open_url(&repo_url);
                cx.notify();
            }),
        ))
        .child(div().h(px(1.)).my(px(4.)).bg(hairline_default()))
        .when(is_installed, |el| {
            el.child(menu_item(
                "trash",
                "Uninstall",
                true,
                cx.listener(move |s, _, _, cx| {
                    s.open_uninstall_modal(id_uninst.clone());
                    cx.notify();
                }),
            ))
        })
        .when(is_user_added, |el| {
            el.child(menu_item(
                "trash",
                "Remove from My Apps",
                true,
                cx.listener(move |s, _, _, cx| {
                    s.open_remove_personal_modal(id_remove.clone());
                    cx.notify();
                }),
            ))
        })
        .when(!is_user_added && !is_installed, |el| {
            el.child(menu_item(
                "eye-off",
                "Hide app",
                false,
                cx.listener(move |s, _, _, cx| {
                    s.open_menu_app = None;
                    s.hide_community_app(&id_hide);
                    cx.notify();
                }),
            ))
        })
}

fn menu_item(
    icon: &'static str,
    label: &'static str,
    destructive: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let text_col = if destructive {
        c(SEMANTIC_NEGATIVE)
    } else {
        c(TEXT_PRIMARY)
    };
    let icon_col = if destructive {
        c(SEMANTIC_NEGATIVE)
    } else {
        c(TEXT_SECONDARY)
    };

    div()
        .id(SharedString::from(format!("mi-{label}")))
        .h(px(32.))
        .px(px(8.))
        .rounded(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .hover(|s| s.bg(c(BG_RAISED)))
        .active(|s| s.bg(c(BG_RAISED_ACTIVE)))
        .cursor_pointer()
        .text_size(px(13.))
        .text_color(text_col)
        .on_click(on_click)
        .child(
            div()
                .w(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon(icon, 16., icon_col)),
        )
        .child(label)
}
