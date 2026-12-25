//! Home screen: sidebar, top bar, featured shelf, and section headers.

use super::{
    app::{
        HelpSection, HelpState, HelpWorkflowKind, HelpWorkflowScope, ModalState, ShelfApp, SortBy,
        SourceFilter, Tab, WinCtrlAction, mod_key_label,
    },
    card, motion,
    theme::{
        ART_CREAM, ART_INK, BG_CANVAS, BG_PAGE, BG_SELECTED, BG_SURFACE_SOFT, ClipLines as _,
        FONT_MONO, KeyboardFocus as _, LOGO_EDGE, LOGO_RED, LOGO_TILE, ON_UPDATE, PRIMARY,
        RADIUS_FULL, RADIUS_MD, RADIUS_SM, TEXT_INK, TEXT_MUTED, UPDATE, UPDATE_FILL,
        UPDATE_FILL_HOVER, c, c_alpha, elevation_shadow, fit_lines, hairline_default,
        hairline_soft, prefers_dark_text, svg_icon, with_alpha,
    },
};
use gpui::{prelude::*, *};
use gpui_component::{input::Input, tooltip::Tooltip};
use shelf::{
    core::model::{
        AppStatus, CatalogApp, SavedSourceFilter, compute_app_status, format_short_date,
    },
    platform,
};

const SIDEBAR_WIDTH: f32 = 212.0;
const RAIL_WIDTH: f32 = 64.0;
/// Below this window width the sidebar shrinks to icons so the content keeps its room.
const RAIL_BREAKPOINT: f32 = 900.0;
const TOP_BAR_HEIGHT: f32 = 60.0;

pub(super) fn uses_rail(viewport_width: f32) -> bool {
    viewport_width < RAIL_BREAKPOINT
}

pub(super) fn sidebar_width(viewport_width: f32) -> f32 {
    if uses_rail(viewport_width) {
        RAIL_WIDTH
    } else {
        SIDEBAR_WIDTH
    }
}

/// Columns that keep cards between roughly 270px and 420px wide.
pub(super) fn grid_columns(content_width: f32) -> usize {
    match content_width {
        w if w < 540.0 => 1,
        w if w < 960.0 => 2,
        w if w < 1280.0 => 3,
        w if w < 1900.0 => 4,
        w => (w / 380.0) as usize,
    }
}

pub(super) const GRID_ROW: f32 = 180.0;
pub(super) const GRID_GAP: f32 = 16.0;
pub(super) const LIST_ROW: f32 = 68.0;
pub(super) const LIST_GAP: f32 = 8.0;
/// Rows this close to the screen are built too, so fast scrolling never shows a hole.
const OVERSCAN: f32 = 400.0;

/// The rows worth building when the list starts `top` pixels below the top of its scroll area
/// (negative once scrolled). `top` comes from the frame before, so it may be out of date after
/// the list got shorter; the end of the list then stands in.
pub(super) fn rows_to_draw(
    rows: usize,
    stride: f32,
    top: f32,
    area: f32,
) -> std::ops::Range<usize> {
    let top = top.max((area - rows as f32 * stride - OVERSCAN).min(0.0));
    let first = ((-top - OVERSCAN) / stride).floor().max(0.0) as usize;
    let last = ((area - top + OVERSCAN) / stride).ceil().max(0.0) as usize;
    first.min(rows)..last.min(rows)
}

/// The row with the keyboard focus and the ones around it.
pub(super) const FOCUS_ROWS: usize = 3;

/// The row with the keyboard focus stays built, however far it is scrolled away, or the focus
/// would be lost with it. So do its neighbours, so that Tab has somewhere to go.
pub(super) fn rows_with_focus(
    near: std::ops::Range<usize>,
    focused: Option<usize>,
    rows: usize,
) -> Vec<std::ops::Range<usize>> {
    let Some(row) = focused.filter(|row| *row < rows) else {
        return vec![near];
    };
    let around = row.saturating_sub(1)..(row + 2).min(rows);
    if around.end < near.start {
        vec![around, near]
    } else if near.end < around.start {
        vec![near, around]
    } else {
        let joined = near.start.min(around.start)..near.end.max(around.end);
        vec![joined]
    }
}

/// The scroll offset that puts a row fully on screen, moving no further than needed.
pub(super) fn scroll_to_show(offset: f32, row_top: f32, row_height: f32, area: f32) -> f32 {
    let top_visible = GRID_GAP - row_top;
    let bottom_visible = area - row_top - row_height;
    offset.min(bottom_visible).max(top_visible).min(0.0)
}

/// What the empty main area should say, and the one button that gets the user out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EmptyAction {
    ClearSearch,
    SearchAllApps,
    ClearFilters,
    BrowseApps,
    CheckAgain,
    AddApp,
    OpenSettings,
}

pub(super) struct EmptyContext<'a> {
    pub tab: Tab,
    pub query: &'a str,
    pub category: Option<&'a str>,
    pub installed: usize,
    /// Installed apps whose latest version Shelf does not know.
    pub unknown: usize,
    pub only_my_apps: bool,
    pub has_my_apps: bool,
    pub has_hidden_apps: bool,
}

pub(super) fn empty_state(ctx: &EmptyContext) -> (String, &'static str, EmptyAction) {
    if !ctx.query.is_empty() {
        let title = format!("No results for “{}”", ctx.query);
        return match ctx.tab {
            Tab::Apps => (
                title,
                "Check the spelling, or add the app from its GitHub repository.",
                EmptyAction::ClearSearch,
            ),
            Tab::Installed => (
                title,
                "None of your installed apps match.",
                EmptyAction::SearchAllApps,
            ),
            Tab::Updates => (
                title,
                "No waiting update matches.",
                EmptyAction::SearchAllApps,
            ),
        };
    }
    match ctx.tab {
        Tab::Updates if ctx.installed == 0 => (
            "Nothing to update".into(),
            "Updates for apps you install will show up here.",
            EmptyAction::BrowseApps,
        ),
        Tab::Updates if ctx.unknown > 0 => (
            "No updates found".into(),
            "Shelf couldn't get the latest version for every app.",
            EmptyAction::CheckAgain,
        ),
        Tab::Updates => (
            "You're up to date".into(),
            "Every installed app is on its latest version.",
            EmptyAction::CheckAgain,
        ),
        Tab::Installed => (
            "No installed apps yet".into(),
            "Apps you install from Shelf will show up here.",
            EmptyAction::BrowseApps,
        ),
        Tab::Apps if ctx.category.is_some() => (
            format!("No apps in {}", ctx.category.unwrap_or_default()),
            "Try another category.",
            EmptyAction::ClearFilters,
        ),
        Tab::Apps if ctx.only_my_apps && !ctx.has_my_apps => (
            "No personal apps yet".into(),
            "Add any GitHub repository that publishes releases.",
            EmptyAction::AddApp,
        ),
        Tab::Apps if ctx.has_hidden_apps => (
            "Every community app is hidden".into(),
            "You can bring hidden apps back in Settings.",
            EmptyAction::OpenSettings,
        ),
        Tab::Apps => (
            "No apps to show".into(),
            "Clear the filters to see everything.",
            EmptyAction::ClearFilters,
        ),
    }
}

/// Status line for the idle state. Never claims more than Shelf has actually checked.
pub(super) fn idle_status(installed: usize, unknown: usize) -> String {
    match (installed, unknown) {
        (0, _) => "No apps installed".into(),
        (_, 0) if installed == 1 => "Your installed app is up to date".into(),
        (_, 0) => format!("All {installed} installed apps are up to date"),
        (_, 1) => "Update status unknown for 1 app".into(),
        (_, n) => format!("Update status unknown for {n} apps"),
    }
}

/// Newest dated release wins the featured spot; ISO dates sort correctly as text.
fn newest_release<'a>(candidates: impl Iterator<Item = (usize, &'a str)>) -> Option<usize> {
    candidates
        .filter(|(_, date)| !date.is_empty())
        .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(&a.0)))
        .map(|(idx, _)| idx)
}

fn drag_area(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |ev, window, cx| {
            if ev.click_count == 2 {
                platform::toggle_window_maximize(window);
                cx.stop_propagation();
            }
        })
        .on_mouse_down(MouseButton::Right, |ev, window, cx| {
            window.show_window_menu(ev.position);
            cx.stop_propagation();
        })
}

impl ShelfApp {
    /// Installed apps whose latest release is missing or whose last check failed.
    pub(super) fn unknown_update_count(&self) -> usize {
        self.state
            .installed
            .keys()
            .filter(|id| {
                self.failed_checks.contains_key(*id)
                    || !self.release_cache.entries.contains_key(*id)
            })
            .count()
    }

    fn set_category(&mut self, category: Option<String>, cx: &mut Context<Self>) {
        self.switch_tab(Tab::Apps, cx);
        if self.category_filter != category {
            self.category_filter = category;
            self.content_anim_gen = self.content_anim_gen.wrapping_add(1);
        }
    }

    fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.category_filter = None;
        self.source_filter = SourceFilter::All;
        self.sort_by = SortBy::Name;
        self.config.source_filter = SavedSourceFilter::All;
        self.display_menu_open = false;
        self.search_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.content_anim_gen = self.content_anim_gen.wrapping_add(1);
        let _ = self.persist_config();
    }

    pub(super) fn render_sidebar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let rail = uses_rail(window.viewport_size().width.into());
        let updates = self.update_count();
        let installed = self.state.installed.len();

        let mut categories = div()
            .id("sidebar-categories")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(2.));
        if !rail {
            categories = categories.child(
                div()
                    .px(px(10.))
                    .pt(px(18.))
                    .pb(px(6.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(TEXT_MUTED))
                    .child("Categories"),
            );
            for (cat, count) in self.categories.iter().zip(&self.category_counts) {
                let active =
                    self.tab == Tab::Apps && self.category_filter.as_deref() == Some(cat.as_str());
                let target = cat.clone();
                categories = categories.child(
                    div()
                        .id(SharedString::from(format!("side-cat-{cat}")))
                        .h(px(32.))
                        .flex_shrink_0()
                        .px(px(10.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(c_alpha(BG_PAGE, 0.0))
                        .keyboard_focus(PRIMARY)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .when(active, |s| {
                            s.bg(c(BG_SELECTED))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT_INK))
                        })
                        .when(!active, |s| {
                            s.text_color(c(TEXT_MUTED))
                                .hover(|h| h.bg(c(BG_SURFACE_SOFT)).text_color(c(TEXT_INK)))
                        })
                        .on_click(cx.listener(move |app, _, _, cx| {
                            // A second click on the active category goes back to everything.
                            app.set_category((!active).then(|| target.clone()), cx);
                            cx.notify();
                        }))
                        .child(div().flex_1().min_w_0().clip_lines(1).child(cat.clone()))
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_size(px(12.))
                                .text_color(c(TEXT_MUTED))
                                .child(count.to_string()),
                        ),
                );
            }
        }

        let discover_active = self.tab == Tab::Apps && self.category_filter.is_none();
        div()
            .id("sidebar")
            .w(px(if rail { RAIL_WIDTH } else { SIDEBAR_WIDTH }))
            .h_full()
            .flex_shrink_0()
            .bg(c(BG_PAGE))
            .border_r_1()
            .border_color(hairline_soft())
            .flex()
            .flex_col()
            .child(
                drag_area("sidebar-brand")
                    .h(px(TOP_BAR_HEIGHT))
                    .flex_shrink_0()
                    .when(cfg!(target_os = "macos"), |s| s.pt(px(26.)))
                    .when(rail, |s| s.justify_center())
                    .when(!rail, |s| s.pl(px(22.)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(9.))
                    .child(render_logo_mark())
                    .when(!rail, |s| {
                        s.child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_INK))
                                .child("Shelf"),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(12.))
                    .pt(px(4.))
                    .pb(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        render_nav_item(
                            "nav-discover",
                            "compass",
                            "Discover",
                            discover_active,
                            rail,
                        )
                        .when(rail, |s| s.tooltip(nav_tip("Discover", "1")))
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.set_category(None, cx);
                            cx.notify();
                        })),
                    )
                    .child(
                        render_nav_item(
                            "nav-installed",
                            "check-circle",
                            "Installed",
                            self.tab == Tab::Installed,
                            rail,
                        )
                        .when(rail, |s| s.tooltip(nav_tip("Installed", "2")))
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.switch_tab(Tab::Installed, cx);
                            cx.notify();
                        }))
                        .when(installed > 0 && !rail, |s| {
                            s.child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_size(px(12.))
                                    .text_color(c(TEXT_MUTED))
                                    .child(installed.to_string()),
                            )
                        }),
                    )
                    .child(
                        render_nav_item(
                            "nav-updates",
                            "arrow-up",
                            "Updates",
                            self.tab == Tab::Updates,
                            rail,
                        )
                        .relative()
                        .when(rail, |s| s.tooltip(nav_tip("Updates", "3")))
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.switch_tab(Tab::Updates, cx);
                            cx.notify();
                        }))
                        .when(updates > 0, |s| {
                            s.child(
                                div()
                                    .when(rail, |b| b.absolute().top(px(1.)).right(px(1.)))
                                    .h(px(18.))
                                    .min_w(px(18.))
                                    .px(px(5.))
                                    .rounded(px(RADIUS_FULL))
                                    .bg(rgb(UPDATE_FILL))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .font_family(FONT_MONO)
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(ON_UPDATE))
                                    .child(updates.to_string()),
                            )
                        }),
                    )
                    .child(categories)
                    .child(
                        render_nav_item("btn-add-app", "plus", "Add app", false, rail)
                            .when(rail, |s| s.tooltip(nav_tip("Add app or request", "N")))
                            .on_click(cx.listener(|app, _, window, cx| {
                                app.open_add_app_modal(window, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        render_nav_item(
                            "btn-settings",
                            "settings",
                            "Settings",
                            matches!(self.modal, ModalState::Settings(_)),
                            rail,
                        )
                        .when(rail, |s| s.tooltip(nav_tip("Settings", ",")))
                        .on_click(cx.listener(|app, _, window, cx| {
                            app.open_settings_modal(window, cx);
                            cx.notify();
                        })),
                    )
                    .child(
                        render_nav_item(
                            "btn-help",
                            "help-circle",
                            "Help",
                            matches!(self.modal, ModalState::Help(_)),
                            rail,
                        )
                        .when(rail, |s| {
                            s.tooltip(|w, cx| Tooltip::new("Help and guide (F1)").build(w, cx))
                        })
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.open_help_modal(HelpState {
                                section: HelpSection::CatalogWorkflow,
                                workflow_kind: HelpWorkflowKind::Add,
                                workflow_scope: HelpWorkflowScope::Community,
                            });
                            cx.notify();
                        })),
                    ),
            )
    }

    pub(super) fn render_top_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_max = window.is_maximized();
        let is_busy = self.checking_updates || self.syncing_catalog;
        let search = self.search_input.read(cx);
        let search_focused = search.focus_handle(cx).is_focused(window);
        let has_query = !search.value().is_empty();

        let refresh_icon: AnyElement = if is_busy {
            svg_icon("refresh", 15., c(PRIMARY))
                .with_animation("refresh-spin-live", motion::looping(950), |s, t| {
                    s.with_transformation(Transformation::rotate(radians(
                        t * std::f32::consts::TAU,
                    )))
                })
                .into_any_element()
        } else {
            svg_icon("refresh", 15., c(TEXT_MUTED)).into_any_element()
        };

        div()
            .id("top-bar")
            .h(px(TOP_BAR_HEIGHT))
            .w_full()
            .flex_shrink_0()
            .pl(px(28.))
            .flex()
            .flex_row()
            .items_center()
            .child(
                // The search box takes the space that is left, so it can never slide under a button.
                div()
                    .id("search-box")
                    .flex_grow()
                    .flex_shrink()
                    .flex_basis(px(200.))
                    .min_w(px(160.))
                    .max_w(px(440.))
                    .h(px(36.))
                    .pl(px(12.))
                    .pr(px(6.))
                    .rounded(px(RADIUS_SM))
                    .bg(c(BG_CANVAS))
                    .border_1()
                    .border_color(if search_focused {
                        c(PRIMARY)
                    } else {
                        hairline_default()
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .on_click(cx.listener(|app, _, window, cx| {
                        app.search_input.update(cx, |s, cx| s.focus(window, cx));
                    }))
                    .child(svg_icon(
                        "search",
                        14.,
                        if search_focused {
                            c(PRIMARY)
                        } else {
                            c(TEXT_MUTED)
                        },
                    ))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.search_input)
                                .bordered(false)
                                .focus_bordered(false)
                                .appearance(false),
                        ),
                    )
                    .when(has_query, |s| {
                        s.child(
                            div()
                                .id("search-clear")
                                .size(px(24.))
                                .flex_shrink_0()
                                .rounded(px(6.))
                                .hover(|h| h.bg(c(BG_SURFACE_SOFT)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .tooltip(|w, cx| Tooltip::new("Clear search (Esc)").build(w, cx))
                                .on_click(cx.listener(|app, _, window, cx| {
                                    app.search_input
                                        .update(cx, |s, cx| s.set_value("", window, cx));
                                    cx.notify();
                                }))
                                .child(svg_icon("x", 12., c(TEXT_MUTED))),
                        )
                    })
                    .when(!has_query && !search_focused, |s| {
                        s.child(
                            div()
                                .flex_shrink_0()
                                .pr(px(6.))
                                .font_family(FONT_MONO)
                                .text_size(px(11.))
                                .text_color(c(TEXT_MUTED))
                                .child(format!("{}+F", mod_key_label())),
                        )
                    }),
            )
            .child(drag_area("top-bar-drag").flex_1().min_w(px(24.)).h_full())
            .child(
                div()
                    .id("btn-command-menu")
                    .h(px(36.))
                    .px(px(10.))
                    .flex_shrink_0()
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(c_alpha(BG_PAGE, 0.0))
                    .keyboard_focus(PRIMARY)
                    .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .font_family(FONT_MONO)
                    .text_size(px(11.))
                    .text_color(c(TEXT_MUTED))
                    .tooltip(|w, cx| Tooltip::new("Find any app or action").build(w, cx))
                    .on_click(cx.listener(|app, _, window, cx| {
                        app.toggle_command_menu(window, cx);
                    }))
                    .child(format!("{}+K", mod_key_label())),
            )
            .child(self.render_downloads_button(cx))
            .child(
                div()
                    .id("btn-refresh")
                    .size(px(36.))
                    .flex_shrink_0()
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(c_alpha(BG_PAGE, 0.0))
                    .keyboard_focus(PRIMARY)
                    .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .tooltip(move |w, cx| {
                        Tooltip::new(if is_busy {
                            "Checking for updates"
                        } else {
                            "Check for updates (F5)"
                        })
                        .build(w, cx)
                    })
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.start_check_all_updates();
                        cx.notify();
                    }))
                    .child(refresh_icon),
            )
            .when(cfg!(target_os = "macos"), |s| s.pr(px(16.)))
            .when(!cfg!(target_os = "macos"), |s| {
                s.child(
                    div()
                        .ml(px(8.))
                        .flex_shrink_0()
                        .h_full()
                        .flex()
                        .flex_row()
                        .child(self.render_win_ctrl(
                            "win-min",
                            "window-minimize",
                            WinCtrlAction::Minimize,
                            cx,
                        ))
                        .child(self.render_win_ctrl(
                            "win-max",
                            if is_max {
                                "window-restore"
                            } else {
                                "window-maximize"
                            },
                            WinCtrlAction::Maximize,
                            cx,
                        ))
                        .child(self.render_win_ctrl(
                            "win-close",
                            "window-close",
                            WinCtrlAction::Close,
                            cx,
                        )),
                )
            })
    }

    /// The featured shelf only belongs on an unfiltered Discover page with room to spare.
    pub(super) fn featured_app(&self, viewport_height: f32, cx: &App) -> Option<&CatalogApp> {
        if self.tab != Tab::Apps
            || self.category_filter.is_some()
            || self.source_filter != SourceFilter::All
            || viewport_height < 600.0
            || !self.search_input.read(cx).value().trim().is_empty()
        {
            return None;
        }
        newest_release(self.apps.iter().enumerate().filter_map(|(idx, app)| {
            let date = self
                .release_cache
                .entries
                .get(&app.id)?
                .published_at
                .as_deref()?;
            Some((idx, date))
        }))
        .map(|idx| &self.apps[idx])
    }

    pub(super) fn render_featured(
        &self,
        app: &CatalogApp,
        content_width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let accent = self.app_accent(app);
        let fg: Rgba = if prefers_dark_text(accent) {
            rgb(ART_INK)
        } else {
            rgb(0xFFFFFF)
        };
        let on_fg: Rgba = if prefers_dark_text(accent) {
            rgb(0xFFFFFF)
        } else {
            rgb(ART_INK)
        };
        let release = self.release_cache.entries.get(&app.id);
        let status = compute_app_status(self.state.installed.get(&app.id), release);
        let date = release
            .and_then(|r| r.published_at.as_deref())
            .map(format_short_date)
            .unwrap_or_default();
        let version = release.map(|r| r.version.clone()).unwrap_or_default();

        let action_label = match &status {
            AppStatus::NotInstalled => "Install",
            AppStatus::UpdateAvailable { .. } => "Update",
            AppStatus::InstalledUpToDate(_) => "Open",
        };
        let opens = matches!(status, AppStatus::InstalledUpToDate(_));
        let id_action = app.id.clone();
        let id_details = app.id.clone();
        let id_card = app.id.clone();

        let action: AnyElement = if let Some(job) = self.active_jobs.get(&app.id) {
            div()
                .w(px(240.))
                .rounded(px(RADIUS_SM))
                .bg(c(BG_CANVAS))
                .child(card::render_job_bar(&app.id, job, "featured", cx))
                .into_any_element()
        } else {
            div()
                .id("featured-action")
                .h(px(36.))
                .px(px(18.))
                .rounded(px(RADIUS_SM))
                .bg(fg)
                .border_2()
                .border_color(fg)
                .keyboard_focus(PRIMARY)
                .hover(|s| s.opacity(0.88))
                .cursor_pointer()
                .flex()
                .items_center()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(on_fg)
                .on_click(cx.listener(move |s, _, window, cx| {
                    cx.stop_propagation();
                    if opens {
                        s.launch_app(&id_action, window, cx);
                    } else {
                        s.start_install_or_update(&id_action);
                    }
                    cx.notify();
                }))
                .child(action_label)
                .into_any_element()
        };

        let neighbours: Vec<&CatalogApp> = if content_width >= 700.0 {
            self.apps
                .iter()
                .filter(|a| a.id != app.id && self.cached_icons.contains_key(&a.id))
                .take(2)
                .collect()
        } else {
            Vec::new()
        };
        let art_width = match neighbours.len() {
            _ if content_width < 520.0 => 0.0,
            0 => 150.0,
            n => 148.0 + n as f32 * 82.0,
        };
        let text_width = (content_width - 56.0 - 24.0 - art_width).min(420.0);
        let tagline = fit_lines(&app.tagline, 2, text_width, 14.0, cx);

        div()
            .id("featured")
            .relative()
            .w_full()
            .h(px(188.))
            .flex_shrink_0()
            .rounded(px(RADIUS_MD))
            .overflow_hidden()
            .bg(accent)
            .cursor_pointer()
            .on_click(cx.listener(move |s, _, _, cx| {
                s.open_app_page(id_card.clone());
                cx.notify();
            }))
            .child(render_blueprint_grid())
            .child(
                div()
                    .relative()
                    .size_full()
                    .px(px(28.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(24.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(format!("Newest release: {version} on {date}")),
                            )
                            .child(
                                div()
                                    .mt(px(4.))
                                    .text_size(px(30.))
                                    .line_height(px(36.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(fg)
                                    .clip_lines(1)
                                    .child(app.name.clone()),
                            )
                            .child(
                                div()
                                    .mt(px(4.))
                                    .w(px(text_width))
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .text_color(fg)
                                    .clip_lines(2)
                                    .child(tagline),
                            )
                            .child(
                                div()
                                    .mt(px(16.))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(action)
                                    .child(
                                        div()
                                            .id("featured-details")
                                            .h(px(36.))
                                            .px(px(16.))
                                            .rounded(px(RADIUS_SM))
                                            .border_2()
                                            .border_color(with_alpha(fg, 0.55))
                                            .keyboard_focus(PRIMARY)
                                            .hover(move |s| s.border_color(fg))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(fg)
                                            .on_click(cx.listener(move |s, _, _, cx| {
                                                cx.stop_propagation();
                                                s.open_app_page(id_details.clone());
                                                cx.notify();
                                            }))
                                            .child("Details"),
                                    ),
                            ),
                    )
                    .when(content_width >= 520.0, |el| {
                        el.child(
                            // Icons standing on a plank, like the Shelf logo.
                            div()
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_end()
                                        .gap(px(14.))
                                        .child(self.render_shelf_item(app, 104.0))
                                        .children(
                                            neighbours
                                                .iter()
                                                .map(|a| self.render_shelf_item(a, 68.0)),
                                        ),
                                )
                                .child(
                                    div()
                                        .w(px(art_width))
                                        .h(px(16.))
                                        .rounded(px(5.))
                                        .bg(rgb(ART_CREAM))
                                        .border_3()
                                        .border_color(rgb(ART_INK)),
                                ),
                        )
                    }),
            )
    }

    fn render_shelf_item(&self, app: &CatalogApp, size: f32) -> impl IntoElement {
        let radius = size * 0.2;
        div()
            .size(px(size))
            .rounded(px(radius))
            .overflow_hidden()
            .border_3()
            .border_color(rgb(ART_INK))
            .bg(self.app_accent(app))
            .flex()
            .items_center()
            .justify_center()
            .map(|el| match self.cached_icons.get(&app.id) {
                Some(path) => el.child(
                    img(path.clone())
                        .size(px(size - 6.0))
                        .rounded(px(radius - 3.0))
                        .object_fit(ObjectFit::Cover),
                ),
                None => el
                    .text_size(px(size * 0.4))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xFFFFFF))
                    .child(app.name.chars().take(1).collect::<String>()),
            })
    }

    /// Shown on Discover so waiting updates are not hidden behind a badge.
    pub(super) fn render_update_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.tab != Tab::Apps || self.update_count() == 0 {
            return None;
        }
        let names: Vec<&str> = self
            .apps
            .iter()
            .filter(|a| self.is_app_update_available(&a.id))
            .map(|a| a.name.as_str())
            .collect();
        let title = if names.len() == 1 {
            "1 update ready".to_string()
        } else {
            format!("{} updates ready", names.len())
        };
        Some(
            div()
                .id("update-strip")
                .w_full()
                .px(px(16.))
                .py(px(10.))
                .rounded(px(RADIUS_MD))
                .bg(c_alpha(UPDATE, 0.10))
                .border_1()
                .border_color(c_alpha(UPDATE, 0.30))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| {
                    app.switch_tab(Tab::Updates, cx);
                    cx.notify();
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(svg_icon("arrow-up", 16., c(UPDATE)))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_INK))
                        .child(title),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.))
                        .text_color(c(TEXT_MUTED))
                        .clip_lines(1)
                        .child(names.join(", ")),
                )
                .child(self.render_update_all_button(cx))
                .into_any_element(),
        )
    }

    fn render_update_all_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("btn-update-all")
            .h(px(32.))
            .px(px(14.))
            .flex_shrink_0()
            .rounded(px(RADIUS_SM))
            .bg(rgb(UPDATE_FILL))
            .hover(|s| s.bg(rgb(UPDATE_FILL_HOVER)))
            .border_1()
            .border_color(rgb(UPDATE_FILL))
            .keyboard_focus(TEXT_INK)
            .cursor_pointer()
            .flex()
            .items_center()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(ON_UPDATE))
            .on_click(cx.listener(|app, _, _, cx| {
                cx.stop_propagation();
                app.start_update_all();
                cx.notify();
            }))
            .child("Update all")
    }

    /// Section title, count, filters, and the Display menu.
    pub(super) fn render_section_header(
        &self,
        visible_count: usize,
        rail: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on_discover = self.tab == Tab::Apps;
        let title = match self.tab {
            Tab::Installed => "Installed".to_string(),
            Tab::Updates => "Updates".to_string(),
            Tab::Apps => self
                .category_filter
                .clone()
                .unwrap_or_else(|| match self.source_filter {
                    SourceFilter::All => "All apps".into(),
                    SourceFilter::Community => "Community apps".into(),
                    SourceFilter::MyApps => "My apps".into(),
                }),
        };
        let custom_source = on_discover && self.source_filter != SourceFilter::All;
        let has_filter = custom_source
            || self.sort_by != SortBy::Name
            || (on_discover && self.category_filter.is_some());
        let updates = self.update_count();

        div()
            .id("section-header")
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .w_full()
                    .h(px(34.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(TEXT_INK))
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family(FONT_MONO)
                            .text_size(px(13.))
                            .text_color(c(TEXT_MUTED))
                            .child(visible_count.to_string()),
                    )
                    .when(has_filter, |el| {
                        el.child(
                            div()
                                .id("btn-clear-filters")
                                .h(px(28.))
                                .px(px(10.))
                                .flex_shrink_0()
                                .rounded(px(RADIUS_SM))
                                .hover(|s| s.bg(c(BG_SURFACE_SOFT)).text_color(c(TEXT_INK)))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .text_size(px(13.))
                                .text_color(c(TEXT_MUTED))
                                .on_click(cx.listener(|app, _, window, cx| {
                                    app.clear_filters(window, cx);
                                    cx.notify();
                                }))
                                .child("Clear filters"),
                        )
                    })
                    .child(div().flex_1())
                    .when(
                        self.tab == Tab::Updates && updates > 0 && visible_count > 0,
                        |el| el.child(self.render_update_all_button(cx)),
                    )
                    .child(self.render_display_button(cx)),
            )
            .when(rail && on_discover && self.categories.len() > 1, |el| {
                // The narrow sidebar has no room for categories, so they move here.
                let mut chips = div().flex().flex_row().flex_wrap().gap(px(6.));
                chips = chips.child(self.render_category_chip(None, "All", cx));
                for cat in &self.categories {
                    chips =
                        chips.child(self.render_category_chip(Some(cat.clone()), cat.clone(), cx));
                }
                el.child(chips)
            })
    }

    pub(super) fn render_empty_state(
        &self,
        has_hidden_apps: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let query = self.search_input.read(cx).value().trim().to_string();
        let (title, hint, action) = empty_state(&EmptyContext {
            tab: self.tab,
            query: &query,
            category: self.category_filter.as_deref(),
            installed: self.state.installed.len(),
            unknown: self.unknown_update_count(),
            only_my_apps: !self.config.enable_community_apps
                || self.source_filter == SourceFilter::MyApps,
            has_my_apps: self.apps.iter().any(|a| a.user_added),
            has_hidden_apps,
        });
        let label = match action {
            EmptyAction::ClearSearch => "Clear search",
            EmptyAction::SearchAllApps => "Search all apps",
            EmptyAction::ClearFilters => "Show all apps",
            EmptyAction::BrowseApps => "Browse apps",
            EmptyAction::CheckAgain => "Check again",
            EmptyAction::AddApp => "Add app",
            EmptyAction::OpenSettings => "Open Settings",
        };

        div()
            .flex_1()
            .min_h(px(240.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_center()
            .child(
                // An empty plank: the same shelf as the featured banner, with nothing on it.
                div()
                    .w(px(132.))
                    .h(px(12.))
                    .rounded(px(4.))
                    .bg(c(BG_CANVAS))
                    .border_2()
                    .border_color(hairline_default()),
            )
            .child(
                div()
                    .mt(px(20.))
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(TEXT_INK))
                    .child(title),
            )
            .child(
                div()
                    .mt(px(4.))
                    .text_size(px(14.))
                    .text_color(c(TEXT_MUTED))
                    .child(hint),
            )
            .child(
                div()
                    .id("empty-action")
                    .mt(px(16.))
                    .h(px(36.))
                    .px(px(16.))
                    .rounded(px(RADIUS_SM))
                    .bg(c(BG_CANVAS))
                    .border_1()
                    .border_color(hairline_default())
                    .keyboard_focus(PRIMARY)
                    .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(TEXT_INK))
                    .on_click(cx.listener(move |app, _, window, cx| {
                        match action {
                            EmptyAction::ClearSearch => app
                                .search_input
                                .update(cx, |s, cx| s.set_value("", window, cx)),
                            EmptyAction::SearchAllApps | EmptyAction::BrowseApps => {
                                app.switch_tab(Tab::Apps, cx)
                            }
                            EmptyAction::ClearFilters => app.clear_filters(window, cx),
                            EmptyAction::CheckAgain => app.start_check_all_updates(),
                            EmptyAction::AddApp => app.open_add_app_modal(window, cx),
                            EmptyAction::OpenSettings => app.open_settings_modal(window, cx),
                        }
                        cx.notify();
                    }))
                    .child(label),
            )
    }

    fn render_display_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.display_menu_open;
        let anim_gen = self.display_anim_gen;
        div()
            .relative()
            .flex_shrink_0()
            .child(
                div()
                    .id("btn-display-menu")
                    .h(px(32.))
                    .px(px(12.))
                    .rounded(px(RADIUS_SM))
                    .bg(c(BG_CANVAS))
                    .border_1()
                    .border_color(if open { c(PRIMARY) } else { hairline_default() })
                    .keyboard_focus(PRIMARY)
                    .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(TEXT_INK))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|app, _, _, cx| {
                        let open = !app.display_menu_open;
                        app.close_menus();
                        app.display_menu_open = open;
                        if app.display_menu_open {
                            app.display_anim_gen = app.display_anim_gen.wrapping_add(1);
                        }
                        cx.notify();
                    }))
                    .child(if self.sort_by == SortBy::Name {
                        "Display".to_string()
                    } else {
                        format!("Sorted by {}", self.sort_by.label().to_lowercase())
                    })
                    .child(svg_icon("chevron-down", 12., c(TEXT_MUTED))),
            )
            .when(open, |el| {
                el.child(
                    div().absolute().top(px(38.)).right_0().child(
                        deferred(
                            anchored()
                                .anchor(Corner::TopRight)
                                .snap_to_window_with_margin(px(12.))
                                .child(self.render_display_popover(cx).occlude().with_animation(
                                    ElementId::Name(format!("display-pop-{anim_gen}").into()),
                                    motion::timed(200, motion::snappy_ease),
                                    |el, t| el.opacity(t).mt(px((1.0 - t) * -8.0)),
                                )),
                        )
                        .with_priority(10),
                    ),
                )
            })
    }
}

fn nav_tip(
    label: &'static str,
    key: &'static str,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |w, cx| Tooltip::new(format!("{label} ({}+{key})", mod_key_label())).build(w, cx)
}

fn render_nav_item(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    active: bool,
    rail: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(36.))
        .flex_shrink_0()
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(c_alpha(BG_PAGE, 0.0))
        .keyboard_focus(PRIMARY)
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .text_size(px(14.))
        .when(rail, |s| s.justify_center())
        .when(!rail, |s| s.px(px(10.)).gap(px(10.)))
        .when(active, |s| {
            s.bg(c(BG_SELECTED))
                .shadow(elevation_shadow())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(TEXT_INK))
        })
        .when(!active, |s| {
            s.font_weight(FontWeight::MEDIUM)
                .text_color(c(TEXT_MUTED))
                .hover(|h| h.bg(c(BG_SURFACE_SOFT)).text_color(c(TEXT_INK)))
        })
        .child(svg_icon(
            icon,
            16.,
            if active { c(PRIMARY) } else { c(TEXT_MUTED) },
        ))
        .when(!rail, |s| s.child(div().flex_1().child(label)))
}

/// The Shelf logo from `assets/shelf.svg`, placed on whole pixels so it stays sharp at this size.
fn render_logo_mark() -> impl IntoElement {
    let shape = |x: f32, y: f32, w: f32, h: f32, radius: f32, color: u32| {
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .rounded(px(radius))
            .bg(rgb(color))
    };
    div()
        .relative()
        .size(px(28.))
        .flex_shrink_0()
        .child(shape(0., 0., 28., 28., 7., LOGO_EDGE))
        .child(shape(1., 1., 26., 26., 6., LOGO_TILE))
        .child(shape(5., 6., 3., 12., 1., ART_CREAM))
        .child(shape(9., 9., 3., 9., 1., ART_CREAM))
        .child(shape(13., 8., 10., 10., 5., LOGO_RED))
        .child(shape(4., 19., 20., 3., 1.5, ART_CREAM))
}

/// Faint square grid, like the one behind every Shelf app icon.
fn render_blueprint_grid() -> impl IntoElement {
    const STEP: f32 = 34.0;
    canvas(
        |_, _, _| (),
        |bounds, _, window, _| {
            let line = rgba(0x00000018);
            let (w, h): (f32, f32) = (bounds.size.width.into(), bounds.size.height.into());
            let mut x = STEP;
            while x < w {
                window.paint_quad(fill(
                    Bounds::new(bounds.origin + point(px(x), px(0.)), size(px(1.), px(h))),
                    line,
                ));
                x += STEP;
            }
            let mut y = STEP;
            while y < h {
                window.paint_quad(fill(
                    Bounds::new(bounds.origin + point(px(0.), px(y)), size(px(w), px(1.))),
                    line,
                ));
                y += STEP;
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::{
        EmptyAction, EmptyContext, Tab, empty_state, grid_columns, idle_status, newest_release,
        rows_to_draw, rows_with_focus, scroll_to_show, sidebar_width, uses_rail,
    };

    fn ctx(tab: Tab, query: &'static str) -> EmptyContext<'static> {
        EmptyContext {
            tab,
            query,
            category: None,
            installed: 2,
            unknown: 0,
            only_my_apps: false,
            has_my_apps: false,
            has_hidden_apps: false,
        }
    }

    #[test]
    fn status_never_claims_apps_are_current_without_proof() {
        assert_eq!(idle_status(0, 0), "No apps installed");
        assert_eq!(idle_status(1, 0), "Your installed app is up to date");
        assert_eq!(idle_status(3, 0), "All 3 installed apps are up to date");
        assert_eq!(idle_status(3, 2), "Update status unknown for 2 apps");
    }

    #[test]
    fn empty_search_is_never_reported_as_up_to_date() {
        for tab in [Tab::Apps, Tab::Installed, Tab::Updates] {
            let (title, _, _) = empty_state(&ctx(tab, "zzz"));
            assert_eq!(title, "No results for “zzz”");
        }
        assert_eq!(
            empty_state(&ctx(Tab::Updates, "zzz")).2,
            EmptyAction::SearchAllApps
        );
    }

    #[test]
    fn updates_page_only_says_up_to_date_when_every_app_was_checked() {
        assert_eq!(empty_state(&ctx(Tab::Updates, "")).0, "You're up to date");
        let mut none = ctx(Tab::Updates, "");
        none.installed = 0;
        assert_eq!(empty_state(&none).0, "Nothing to update");
        let mut unknown = ctx(Tab::Updates, "");
        unknown.unknown = 1;
        assert_eq!(empty_state(&unknown).0, "No updates found");
    }

    #[test]
    fn grid_columns_keep_cards_a_sensible_width() {
        let mut last = 0;
        for w in (400..3400).step_by(20) {
            let cols = grid_columns(w as f32);
            assert!(cols >= last, "columns dropped at {w}");
            last = cols;
            let card = (w as f32 - 16.0 * (cols as f32 - 1.0)) / cols as f32;
            assert!((250.0..=540.0).contains(&card), "{card}px card at {w}");
        }
    }

    #[test]
    fn every_row_on_screen_is_drawn_and_little_else() {
        let (rows, stride, area) = (500, 196.0, 700.0);
        for scrolled in (0..98_000).step_by(37) {
            let top = 300.0 - scrolled as f32;
            let drawn = rows_to_draw(rows, stride, top, area);
            assert!(drawn.len() <= 10, "{} rows drawn", drawn.len());
            for row in 0..rows {
                let y = top + row as f32 * stride;
                if y < area && y + stride > 0.0 {
                    assert!(drawn.contains(&row), "row {row} missing at {scrolled}");
                }
            }
        }
        // A search can shorten the list while it is scrolled far down.
        assert_eq!(rows_to_draw(3, stride, -50_000.0, area), 0..3);
        assert_eq!(rows_to_draw(0, stride, 0.0, area), 0..0);
        assert!(rows_to_draw(20, stride, -50_000.0, area).contains(&19));
    }

    #[test]
    fn the_focused_row_and_its_neighbours_are_always_drawn() {
        for start in 0..20 {
            for end in start..=20 {
                for nowhere in [None, Some(20)] {
                    assert_eq!(rows_with_focus(start..end, nowhere, 20), vec![start..end]);
                }
                for focused in 0..20_usize {
                    let runs = rows_with_focus(start..end, Some(focused), 20);
                    let rows: Vec<usize> = runs.into_iter().flatten().collect();
                    assert!(rows.windows(2).all(|pair| pair[0] < pair[1]), "{rows:?}");
                    assert!(rows.len() <= end - start + super::FOCUS_ROWS);
                    assert!((start..end).all(|row| rows.contains(&row)));
                    let around = focused.saturating_sub(1)..(focused + 2).min(20);
                    assert!(around.into_iter().all(|row| rows.contains(&row)));
                }
            }
        }
    }

    #[test]
    fn focused_row_scrolls_into_view_only_when_needed() {
        assert_eq!(scroll_to_show(0.0, 200.0, 100.0, 700.0), 0.0);
        assert_eq!(scroll_to_show(0.0, 900.0, 100.0, 700.0), -300.0);
        assert_eq!(scroll_to_show(-900.0, 200.0, 100.0, 700.0), -184.0);
        assert_eq!(scroll_to_show(-900.0, 0.0, 100.0, 700.0), 0.0);
    }

    #[test]
    fn sidebar_leaves_room_for_the_search_box_at_every_width() {
        for w in (760..2600).step_by(10) {
            let w = w as f32;
            // Left padding + smallest search box + drag gap + refresh + window buttons.
            let needed = 28.0 + 160.0 + 24.0 + 36.0 + 8.0 + 3.0 * 44.0;
            assert!(w - sidebar_width(w) >= needed, "top bar overflows at {w}");
        }
        assert!(uses_rail(760.0));
        assert!(!uses_rail(1140.0));
    }

    #[test]
    fn featured_app_is_the_most_recent_release() {
        let dates = [
            (0, "2026-11-02T10:00:00Z"),
            (1, "2026-12-16T09:00:00Z"),
            (2, ""),
        ];
        assert_eq!(newest_release(dates.into_iter()), Some(1));
        assert_eq!(newest_release([(0, "")].into_iter()), None);
    }
}
