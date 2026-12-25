use super::{
    app::ShelfApp,
    theme::{
        ACCENT_STAR, BG_CANVAS, BG_SURFACE_SOFT, BG_SURFACE_STRONG, FONT_MONO, INK_BTN_BG,
        INK_BTN_HOVER, INK_BTN_TEXT, ON_PRIMARY, PRIMARY, PRIMARY_ACTIVE, RADIUS_FULL, RADIUS_MD,
        RADIUS_SM, SEMANTIC_NEGATIVE, TEXT_INK, TEXT_MUTED, c, c_alpha, elevation_shadow,
        hairline_default, hairline_soft, svg_icon, with_alpha,
    },
};
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;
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
    let is_launching = app_state.launching_apps.contains(&app.id);

    let app_id_details = app.id.clone();

    div()
        .id(SharedString::from(format!("card-{}", app.id)))
        .relative()
        .w_full()
        .p(px(20.))
        .rounded(px(RADIUS_MD))
        .bg(c(BG_CANVAS))
        .border_1()
        .border_color(if menu_open {
            hairline_default()
        } else {
            hairline_soft()
        })
        .when(menu_open, |s| s.shadow(elevation_shadow()))
        .hover(|s| s.border_color(hairline_default()).shadow(elevation_shadow()))
        .cursor_pointer()
        .on_click(cx.listener(move |s, _, _, cx| {
            s.open_details_modal(app_id_details.clone());
            cx.notify();
        }))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            // Header: Icon + Title/Author + Overflow Menu Trigger
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(14.))
                .child(render_app_icon(app_state, app, accent, 52.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(16.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .line_height(px(20.))
                                        .text_color(c(TEXT_INK))
                                        .truncate()
                                        .child(app.name.clone()),
                                )
                                .when(app.user_added, |el| el.child(render_personal_badge()))
                                .when(has_update, |el| {
                                    el.child(
                                        div()
                                            .size(px(6.))
                                            .rounded(px(RADIUS_FULL))
                                            .bg(c(PRIMARY))
                                            .flex_shrink_0(),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(c(TEXT_MUTED))
                                .truncate()
                                .child(format!("{} · {}", app.author, app.category)),
                        ),
                )
                .child(render_menu_trigger(
                    app,
                    &status,
                    menu_open,
                    format!("menu-btn-{}", app.id),
                    cx,
                )),
        )
        .child(
            div()
                .h(px(40.))
                .overflow_hidden()
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(c(TEXT_MUTED))
                .child(app.tagline.clone()),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(render_author_meta(repo_meta))
                .child(render_version_figure(&status, release)),
        )
        .child(render_card_action_area(
            app,
            &status,
            job,
            is_launching,
            cx,
        ))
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
    let is_launching = app_state.launching_apps.contains(&app.id);

    let app_id_details = app.id.clone();

    div()
        .id(SharedString::from(format!("row-{}", app.id)))
        .relative()
        .w_full()
        .h(px(72.))
        .px(px(18.))
        .rounded(px(RADIUS_MD))
        .bg(c(BG_CANVAS))
        .border_1()
        .border_color(if menu_open {
            hairline_default()
        } else {
            hairline_soft()
        })
        .when(menu_open, |s| s.shadow(elevation_shadow()))
        .hover(|s| s.border_color(hairline_default()).shadow(elevation_shadow()))
        .cursor_pointer()
        .on_click(cx.listener(move |s, _, _, cx| {
            s.open_details_modal(app_id_details.clone());
            cx.notify();
        }))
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
                .flex_row()
                .items_center()
                .gap(px(14.))
                .child(render_app_icon(app_state, app, accent, 44.0))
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
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(TEXT_INK))
                                        .truncate()
                                        .child(app.name.clone()),
                                )
                                .when(app.user_added, |el| el.child(render_personal_badge()))
                                .when(has_update, |el| {
                                    el.child(
                                        div()
                                            .size(px(6.))
                                            .rounded(px(RADIUS_FULL))
                                            .bg(c(PRIMARY))
                                            .flex_shrink_0(),
                                    )
                                })
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(c(TEXT_MUTED))
                                        .truncate()
                                        .child(app.author.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(c(TEXT_MUTED))
                                .truncate()
                                .child(app.tagline.clone()),
                        ),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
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
                            el.child(svg_icon("star", 12., c(ACCENT_STAR))).child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_size(px(12.))
                                    .text_color(c(TEXT_INK))
                                    .child(format_compact_count(meta.stars)),
                            )
                        }),
                )
                .child(
                    div()
                        .w(px(96.))
                        .text_size(px(13.))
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
                        .w(px(68.))
                        .flex()
                        .justify_end()
                        .font_family(FONT_MONO)
                        .text_size(px(12.))
                        .text_color(c(TEXT_MUTED))
                        .child(
                            release
                                .and_then(|r| r.selected_asset.as_ref())
                                .filter(|a| a.size > 0)
                                .map(|a| format_bytes(a.size))
                                .unwrap_or_default(),
                        ),
                )
                .child(
                    div()
                        .w(if has_update { px(176.) } else { px(140.) })
                        .child(render_card_action_area(
                            app,
                            &status,
                            job,
                            is_launching,
                            cx,
                        )),
                )
                .child(render_menu_trigger(
                    app,
                    &status,
                    menu_open,
                    format!("row-menu-{}", app.id),
                    cx,
                )),
        )
}

fn render_menu_trigger(
    app: &CatalogApp,
    status: &AppStatus<'_>,
    menu_open: bool,
    button_id: String,
    cx: &mut Context<ShelfApp>,
) -> Div {
    let app_id_menu = app.id.clone();

    div()
        .relative()
        .flex_shrink_0()
        .size(px(32.))
        .child(
            div()
                .id(SharedString::from(button_id))
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_FULL))
                .bg(if menu_open {
                    c(BG_SURFACE_STRONG)
                } else {
                    c_alpha(BG_SURFACE_STRONG, 0.0)
                })
                .hover(|s| s.bg(c(BG_SURFACE_STRONG)))
                .cursor_pointer()
                .tooltip(|w, cx| Tooltip::new("More actions").build(w, cx))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.toggle_card_menu(app_id_menu.clone());
                    cx.notify();
                }))
                .child(svg_icon(
                    "more",
                    16.,
                    if menu_open {
                        c(TEXT_INK)
                    } else {
                        c(TEXT_MUTED)
                    },
                )),
        )
        .when(menu_open, |el| {
            el.child(
                div().absolute().top(px(36.)).right_0().child(
                    deferred(
                        anchored()
                            .anchor(Corner::TopRight)
                            .snap_to_window_with_margin(px(12.))
                            .child(render_overflow_menu(app, status, cx).occlude()),
                    )
                    .with_priority(10),
                ),
            )
        })
}

fn render_author_meta(repo_meta: Option<&RepoMetadata>) -> Div {
    let stars = repo_meta.map(|m| format_compact_count(m.stars));
    let lang = repo_meta.and_then(|m| m.language.clone());

    div()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .text_size(px(13.))
        .text_color(c(TEXT_MUTED))
        .when_some(stars, |el, count| {
            el.child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.))
                    .child(svg_icon("star", 12., c(ACCENT_STAR)))
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(px(12.))
                            .text_color(c(TEXT_INK))
                            .child(count),
                    ),
            )
        })
        .when_some(lang, |el, l| {
            el.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(12.))
                    .text_color(c(TEXT_MUTED))
                    .truncate()
                    .child(l),
            )
        })
}

/// Clean rounded icon plate framing real artwork or a subtle tinted monogram.
pub fn render_app_icon(app_state: &ShelfApp, app: &CatalogApp, accent: Rgba, size_px: f32) -> Div {
    let outer_radius = if size_px >= 50.0 { 12.0 } else { 10.0 };

    if let Some(icon_path) = app_state.cached_icons.get(&app.id) {
        return div()
            .size(px(size_px))
            .flex_shrink_0()
            .rounded(px(outer_radius))
            .overflow_hidden()
            .bg(c(BG_SURFACE_SOFT))
            .border_1()
            .border_color(hairline_soft())
            .flex()
            .items_center()
            .justify_center()
            .child(
                img(icon_path.clone())
                    .size(px(size_px))
                    .object_fit(ObjectFit::Cover),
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
        .flex_shrink_0()
        .rounded(px(outer_radius))
        .bg(with_alpha(accent, 0.12))
        .border_1()
        .border_color(hairline_soft())
        .flex()
        .items_center()
        .justify_center()
        .font_family(FONT_MONO)
        .text_size(px(if size_px >= 50.0 { 16.0 } else { 13.0 }))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(accent)
        .child(if initials.is_empty() {
            "S".into()
        } else {
            initials
        })
}

pub(super) fn render_personal_badge() -> Div {
    div()
        .h(px(18.))
        .px(px(7.))
        .rounded(px(RADIUS_FULL))
        .bg(c_alpha(PRIMARY, 0.10))
        .border_1()
        .border_color(c_alpha(PRIMARY, 0.22))
        .flex()
        .items_center()
        .text_size(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(PRIMARY))
        .flex_shrink_0()
        .child("Personal")
}

fn render_version_figure(status: &AppStatus<'_>, release: Option<&ReleaseInfo>) -> Div {
    let (text, color) = match status {
        AppStatus::InstalledUpToDate(inst) => (inst.version.clone(), c(TEXT_MUTED)),
        AppStatus::UpdateAvailable {
            installed,
            latest_version,
        } => (
            format!("{} → {}", installed.version, latest_version),
            c(PRIMARY),
        ),
        AppStatus::NotInstalled => {
            let v = release
                .map(|r| {
                    let size_suffix = r
                        .selected_asset
                        .as_ref()
                        .filter(|a| a.size > 0)
                        .map(|a| format!(" · {}", format_bytes(a.size)))
                        .unwrap_or_default();
                    format!("{}{size_suffix}", r.version)
                })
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
    job: Option<&super::app::ActiveJob>,
    is_launching: bool,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    if let Some(active) = job {
        let frac = active.progress.fraction();
        let app_id = app.id.clone();
        return div()
            .h(px(40.))
            .w_full()
            .relative()
            .overflow_hidden()
            .rounded(px(RADIUS_SM))
            .bg(c(BG_SURFACE_SOFT))
            .border_1()
            .border_color(hairline_default())
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px(px(12.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(relative(frac))
                    .bg(c_alpha(PRIMARY, 0.16))
                    .border_r_2()
                    .border_color(c(PRIMARY)),
            )
            .child(
                div()
                    .relative()
                    .font_family(FONT_MONO)
                    .text_size(px(12.))
                    .text_color(c(TEXT_INK))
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
                    .rounded(px(RADIUS_FULL))
                    .hover(|s| s.bg(c(BG_SURFACE_STRONG)))
                    .cursor_pointer()
                    .tooltip(|w, cx| Tooltip::new("Cancel").build(w, cx))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.cancel_job(&app_id);
                        cx.notify();
                    }))
                    .child(svg_icon("x", 12., c(TEXT_INK))),
            )
            .into_any_element();
    }

    match status {
        AppStatus::InstalledUpToDate(_) => {
            let app_id = app.id.clone();
            div()
                .id(SharedString::from(format!("open-{}", app.id)))
                .h(px(40.))
                .w_full()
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
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |s, _, window, cx| {
                    cx.stop_propagation();
                    s.launch_app(&app_id, window, cx);
                    cx.notify();
                }))
                .child(if is_launching { "Opening..." } else { "Open" })
                .into_any_element()
        }
        AppStatus::UpdateAvailable { latest_version, .. } => {
            let id_update = app.id.clone();
            let id_open = app.id.clone();
            div()
                .h(px(40.))
                .w_full()
                .flex()
                .flex_row()
                .gap(px(8.))
                .child(
                    div()
                        .id(SharedString::from(format!("update-{}", app.id)))
                        .flex_1()
                        .h_full()
                        .rounded(px(RADIUS_SM))
                        .bg(c(PRIMARY))
                        .hover(|s| s.bg(c(PRIMARY_ACTIVE)))
                        .active(|s| s.opacity(0.85))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(ON_PRIMARY))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.start_install_or_update(&id_update);
                            cx.notify();
                        }))
                        .child(svg_icon("arrow-up", 14., c(ON_PRIMARY)))
                        .child(format!("Update {latest_version}")),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("open-upd-{}", app.id)))
                        .px(px(14.))
                        .h_full()
                        .rounded(px(RADIUS_SM))
                        .bg(c(BG_CANVAS))
                        .border_1()
                        .border_color(hairline_default())
                        .when(is_launching, |s| s.opacity(0.75))
                        .hover(|s| s.bg(c(BG_SURFACE_SOFT)).border_color(c(TEXT_INK)))
                        .active(|s| s.opacity(0.85))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_INK))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |s, _, window, cx| {
                            cx.stop_propagation();
                            s.launch_app(&id_open, window, cx);
                            cx.notify();
                        }))
                        .child(if is_launching { "Opening..." } else { "Open" }),
                )
                .into_any_element()
        }
        AppStatus::NotInstalled => {
            let id_install = app.id.clone();
            div()
                .id(SharedString::from(format!("install-{}", app.id)))
                .h(px(40.))
                .w_full()
                .rounded(px(RADIUS_SM))
                .bg(c(BG_SURFACE_SOFT))
                .border_1()
                .border_color(hairline_soft())
                .hover(|s| s.bg(c(BG_SURFACE_STRONG)).border_color(hairline_default()))
                .active(|s| s.opacity(0.85))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(TEXT_INK))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.start_install_or_update(&id_install);
                    cx.notify();
                }))
                .child("Install")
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
    let is_user_added = app.user_added;

    let id_check = app.id.clone();
    let id_details = app.id.clone();
    let id_edit = app.id.clone();
    let id_suggest = app.id.clone();
    let id_folder = app.id.clone();
    let id_shortcut = app.id.clone();
    let id_uninst = app.id.clone();
    let id_remove = app.id.clone();
    let id_hide = app.id.clone();
    let id_takedown = app.id.clone();
    let repo_url = format!("https://github.com/{}", app.source.repo());

    div()
        .id(SharedString::from(format!("overflow-{}", app.id)))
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
        .child(menu_item(
            "info",
            "Details",
            false,
            cx.listener(move |s, _, _, cx| {
                s.open_details_modal(id_details.clone());
                cx.notify();
            }),
        ))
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
        .child(div().h(px(1.)).my(px(4.)).bg(hairline_soft()))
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
        .when(!is_user_added, |el| {
            el.child(menu_item(
                "flag",
                "Request takedown",
                true,
                cx.listener(move |s, _, window, cx| {
                    s.open_menu_app = None;
                    s.open_takedown_modal(&id_takedown, window, cx);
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
        c(TEXT_INK)
    };
    let icon_col = if destructive {
        c(SEMANTIC_NEGATIVE)
    } else {
        c(TEXT_MUTED)
    };

    div()
        .id(SharedString::from(format!("mi-{label}")))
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
        .child(
            div()
                .w(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon(icon, 15., icon_col)),
        )
        .child(label)
}
