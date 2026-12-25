//! The full page for one app: what it is, what it looks like, and what can be done with it.

use super::{
    app::{DetailsTab, ModalState, ShelfApp, Tab},
    card::{render_app_icon, render_personal_badge, render_synced_badge},
    markdown::{PageView, render_markdown},
    modals::{meta_kv, primary_btn, secondary_btn, update_btn},
    motion,
    theme::{
        ACCENT_STAR, BG_CANVAS, BG_PAGE, BG_SURFACE_SOFT, BG_SURFACE_STRONG, BORDER_STRONG,
        ClipLines as _, FONT_MONO, KeyboardFocus as _, PRIMARY, RADIUS_FULL, RADIUS_MD, RADIUS_SM,
        SEMANTIC_NEGATIVE, SEMANTIC_POSITIVE, TEXT_BODY, TEXT_INK, TEXT_MUTED, UPDATE, c, c_alpha,
        elevation_shadow, hairline_default, hairline_soft, language_color, svg_icon,
    },
};
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;
use shelf::{
    core::{
        github::{self, Screenshot},
        markdown::{self, MAX_BLOCKS, MdBlock, MdImage},
        model::{
            AppStatus, CatalogApp, InstalledApp, ReleaseInfo, RepoMetadata, compute_app_status,
            format_bytes, format_compact_count, format_short_date,
        },
    },
    platform,
};
use std::rc::Rc;

const PAGE_MAX_WIDTH: f32 = 1120.0;
const SIDE_COLUMN: f32 = 248.0;
/// Below this the facts move above the text instead of beside it.
const TWO_COLUMN_MIN: f32 = 800.0;

/// A README picture on its way to the gallery.
pub enum Shot {
    Loading,
    Ready(Screenshot),
    Failed,
}

#[derive(Default)]
pub struct ShotGallery {
    pub images: Vec<MdImage>,
    pub shots: Vec<Shot>,
}

impl ShotGallery {
    pub fn ready(&self) -> Vec<&Screenshot> {
        self.shots
            .iter()
            .filter_map(|s| match s {
                Shot::Ready(shot) => Some(shot),
                _ => None,
            })
            .collect()
    }

    fn loading(&self) -> usize {
        self.shots
            .iter()
            .filter(|s| matches!(s, Shot::Loading))
            .count()
    }
}

impl ShelfApp {
    pub fn open_app_page(&mut self, app_id: String) {
        self.close_menus();
        self.details_tab = DetailsTab::Overview;
        self.page_scroll.set_offset(point(px(0.), px(0.)));
        self.shots_scroll.set_offset(point(px(0.), px(0.)));
        self.page_anim_gen = self.page_anim_gen.wrapping_add(1);
        self.page_app = Some(app_id.clone());
        self.page_blocks = Rc::default();
        self.ensure_release_notes_cached(&app_id);
        self.fetch_readme_for_app(app_id);
    }

    /// Returns to the list, which keeps its scroll position.
    pub fn close_app_page(&mut self) -> bool {
        self.details_menu_open = false;
        self.page_app.take().is_some()
    }

    /// Loads the pictures named in an app's README. Does nothing when they are already here.
    pub fn load_screenshots(&mut self, app_id: &str) {
        let Some(app) = self.apps.iter().find(|a| a.id == app_id) else {
            return;
        };
        let Some(readme) = self.readme_cache.get(app_id) else {
            return;
        };
        let images = markdown::collect_screenshots(&readme.content, app.source.repo());
        if self.screenshots.get(app_id).is_some_and(|g| {
            g.images == images && !g.shots.iter().any(|s| matches!(s, Shot::Failed))
        }) {
            return;
        }
        self.screenshots.insert(
            app_id.to_string(),
            ShotGallery {
                shots: images.iter().map(|_| Shot::Loading).collect(),
                images: images.clone(),
            },
        );
        if images.is_empty() {
            return;
        }
        let cache_dir = self.paths.screenshots_dir.clone();
        let tx = self.tx.clone();
        let app_id = app_id.to_string();
        std::thread::spawn(move || {
            let agent = github::icon_probe_agent();
            let jobs: Vec<(usize, MdImage)> = images.into_iter().enumerate().collect();
            super::app::run_bounded_queue(&jobs, 3, |(index, image)| {
                let _ = tx.send(super::app::WorkerEvent::ScreenshotLoaded {
                    app_id: app_id.clone(),
                    url: image.url.clone(),
                    index: *index,
                    result: github::fetch_screenshot(&agent, image, &cache_dir),
                });
            });
        });
    }

    pub(super) fn on_screenshot_loaded(
        &mut self,
        app_id: &str,
        url: &str,
        index: usize,
        result: Result<Screenshot, String>,
    ) {
        // The README may have changed while the picture was on its way.
        if let Some(gallery) = self.screenshots.get_mut(app_id)
            && gallery.images.get(index).is_some_and(|i| i.url == url)
        {
            gallery.shots[index] = result.map_or(Shot::Failed, Shot::Ready);
        }
    }

    pub(super) fn render_app_page(
        &self,
        app: &CatalogApp,
        content_width: f32,
        window_height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = content_width.min(PAGE_MAX_WIDTH);
        let view = PageView {
            places: &self.page_blocks,
            scroll: &self.page_scroll,
            width,
            window_height,
        };
        let two_columns = width >= TWO_COLUMN_MIN;
        let release = self.release_cache.entries.get(&app.id);
        let repo_meta = self.repo_cache.entries.get(&app.id);
        let installed = self.state.installed.get(&app.id);
        let facts = collect_facts(release, repo_meta, installed);

        let main = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(self.render_page_tabs(cx))
            .child(self.render_tab_body(app, release, installed, &view, cx));

        let page = div()
            // Not `w_full` with `max_w`: inside this scroll area that shrinks to the text.
            .w(px(width))
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(self.render_page_header(app, repo_meta, release, two_columns, width, cx))
            .children(
                self.active_jobs
                    .get(&app.id)
                    .map(|job| self.render_job_panel(&app.id, job, cx)),
            )
            .children(self.render_gallery(app, width, cx))
            .child(if two_columns {
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(40.))
                    .child(main)
                    .child(render_side_column(app, repo_meta, facts))
            } else {
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(24.))
                    .when(!facts.is_empty(), |el| el.child(render_fact_grid(facts)))
                    .child(main)
            });

        div()
            .id("app-page-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .min_w_0()
            .overflow_y_scroll()
            .overflow_x_hidden()
            .track_scroll(&self.page_scroll)
            .px(px(28.))
            .pt(px(4.))
            .pb(px(40.))
            .child(self.render_back_button(cx))
            .child(page.with_animation(
                ElementId::Name(format!("app-page-in-{}", self.page_anim_gen).into()),
                motion::timed(260, motion::apple_ease),
                |el, t| el.opacity(t).mt(px((1.0 - t) * 12.0)),
            ))
            .into_any_element()
    }

    fn render_back_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let origin = match self.tab {
            Tab::Apps => "Discover",
            Tab::Installed => "Installed",
            Tab::Updates => "Updates",
        };
        div().flex().flex_row().pb(px(16.)).child(
            div()
                .id("page-back")
                .h(px(32.))
                .pl(px(6.))
                .pr(px(12.))
                .ml(px(-6.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(c_alpha(BG_PAGE, 0.0))
                .keyboard_focus(PRIMARY)
                .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(TEXT_BODY))
                .tooltip(|w, cx| Tooltip::new("Back (Esc)").build(w, cx))
                .on_click(cx.listener(|s, _, window, cx| {
                    s.close_app_page();
                    window.focus(&s.focus_handle);
                    cx.notify();
                }))
                .child(svg_icon("chevron-left", 16., c(TEXT_MUTED)))
                .child(origin),
        )
    }

    fn render_page_header(
        &self,
        app: &CatalogApp,
        repo_meta: Option<&RepoMetadata>,
        release: Option<&ReleaseInfo>,
        roomy: bool,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let status = compute_app_status(self.state.installed.get(&app.id), release);
        let source = if app.from_personal_sync {
            "Synced"
        } else if app.user_added {
            "My Apps"
        } else {
            "Community"
        };
        let summary = repo_meta
            .and_then(|m| m.description.as_ref())
            .filter(|d| !d.trim().is_empty())
            .unwrap_or(&app.tagline)
            .clone();
        let (status_color, status_text) = match &status {
            AppStatus::InstalledUpToDate(inst) => {
                (c(SEMANTIC_POSITIVE), format!("Installed {}", inst.version))
            }
            AppStatus::UpdateAvailable {
                installed,
                latest_version,
            } => (
                c(UPDATE),
                format!("Update ready: {} → {latest_version}", installed.version),
            ),
            AppStatus::NotInstalled => (
                c(TEXT_MUTED),
                release
                    .map(|r| format!("Latest {}", r.version))
                    .unwrap_or_else(|| "Not installed".into()),
            ),
        };
        let icon_size = if roomy { 96.0 } else { 72.0 };
        let icon_gap = if roomy { 24.0 } else { 18.0 };
        // Exact widths, not `flex_1` and `max_w`: GPUI measures those boxes at another width first,
        // so wrapped text ran under the buttons or the header reserved room it did not need.
        let text_width = width - icon_size - icon_gap;

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(icon_gap))
            .child(render_app_icon(self, app, self.app_accent(app), icon_size))
            .child(
                div()
                    .w(px(text_width))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(if roomy { 30. } else { 24. }))
                                    .line_height(px(if roomy { 36. } else { 30. }))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(TEXT_INK))
                                    .child(app.name.clone()),
                            )
                            .when(app.from_personal_sync, |el| el.child(render_synced_badge()))
                            .when(app.user_added && !app.from_personal_sync, |el| {
                                el.child(render_personal_badge())
                            }),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(px(13.))
                            .text_color(c(TEXT_MUTED))
                            .child(format!("{} · {} · {source}", app.author, app.category)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(7.))
                            .child(
                                div()
                                    .size(px(6.))
                                    .flex_shrink_0()
                                    .rounded(px(RADIUS_FULL))
                                    .bg(status_color),
                            )
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_size(px(12.))
                                    .text_color(status_color)
                                    .child(status_text),
                            ),
                    )
                    .child(
                        div()
                            .w(px(text_width.min(680.0)))
                            .pt(px(6.))
                            .text_size(px(15.))
                            .line_height(px(23.))
                            .text_color(c(TEXT_BODY))
                            .child(summary),
                    )
                    .child(self.render_page_actions(app, &status, cx).w(px(text_width))),
            )
    }

    fn render_page_actions(
        &self,
        app: &CatalogApp,
        status: &AppStatus<'_>,
        cx: &mut Context<Self>,
    ) -> Div {
        let busy = self.active_jobs.contains_key(&app.id);
        let launching = self.launching_apps.contains(&app.id);
        let open_label = if launching { "Opening" } else { "Open" };
        let installed = !matches!(status, AppStatus::NotInstalled);
        let id = app.id.clone();
        let install = {
            let id = id.clone();
            cx.listener(move |s, _: &ClickEvent, _, cx| {
                s.start_install_or_update(&id);
                cx.notify();
            })
        };
        let open = {
            let id = id.clone();
            cx.listener(move |s, _: &ClickEvent, window, cx| {
                s.launch_app(&id, window, cx);
                cx.notify();
            })
        };
        let repo_url = format!("https://github.com/{}", app.source.repo());

        div()
            .pt(px(12.))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            // While a job runs, the panel below shows it; a second install button would do nothing.
            .when(!busy, |el| match status {
                AppStatus::NotInstalled => {
                    el.child(primary_btn("page-install", "Install", install))
                }
                AppStatus::UpdateAvailable { .. } => el
                    .child(update_btn("page-update", "Update", install))
                    .child(secondary_btn("page-open", open_label, open)),
                AppStatus::InstalledUpToDate(_) => {
                    el.child(primary_btn("page-open", open_label, open))
                }
            })
            .when(installed && !busy, |el| {
                let id = id.clone();
                el.child(secondary_btn(
                    "page-folder",
                    "Open folder",
                    cx.listener(move |s, _, _, _| {
                        if let Some(inst) = s.state.installed.get(&id) {
                            let _ = platform::open_folder_in_explorer(&inst.install_dir);
                        }
                    }),
                ))
            })
            .child(secondary_btn("page-github", "GitHub", move |_, _, _| {
                let _ = platform::open_url(&repo_url);
            }))
            .child(self.render_more_button(app, installed, cx))
    }

    fn render_more_button(&self, app: &CatalogApp, installed: bool, cx: &mut Context<Self>) -> Div {
        let open = self.details_menu_open;
        div()
            .relative()
            .size(px(40.))
            .flex_shrink_0()
            .child(
                div()
                    .id("page-more")
                    .size(px(40.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(if open {
                        c(BORDER_STRONG)
                    } else {
                        hairline_default()
                    })
                    .keyboard_focus(PRIMARY)
                    .bg(if open {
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
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|s, _, _, cx| {
                        let open = !s.details_menu_open;
                        s.close_menus();
                        s.details_menu_open = open;
                        cx.notify();
                    }))
                    .child(svg_icon("more", 16., c(TEXT_INK))),
            )
            .when(open, |el| {
                el.child(
                    div().absolute().top(px(44.)).left_0().child(
                        deferred(
                            anchored()
                                .anchor(Corner::TopLeft)
                                .snap_to_window_with_margin(px(12.))
                                .child(render_page_menu(app, installed, cx).occlude()),
                        )
                        .with_priority(25),
                    ),
                )
            })
    }

    /// `None` when the README has no screenshots, so the page simply leaves the space out.
    fn render_gallery(&self, app: &CatalogApp, width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let gallery = self.screenshots.get(&app.id)?;
        let ready = gallery.ready();
        let loading = gallery.loading();
        if ready.is_empty() && loading == 0 {
            return None;
        }
        let height = if width >= TWO_COLUMN_MIN {
            300.0
        } else {
            220.0
        };
        let gap = 14.0;
        let tile_width = |shot: &Screenshot| {
            (height * shot.width as f32 / shot.height.max(1) as f32).clamp(120.0, width)
        };
        let placeholder = height * 1.5;
        let total: f32 = ready.iter().map(|s| tile_width(s) + gap).sum::<f32>()
            + loading as f32 * (placeholder + gap)
            - gap;

        let mut strip = div()
            .id("page-shots")
            .w_full()
            .overflow_x_scroll()
            .track_scroll(&self.shots_scroll)
            .flex()
            .flex_row()
            .gap(px(gap));
        // The mouse wheel keeps moving the page; the arrows and a sideways swipe move the strip.
        strip.style().restrict_scroll_to_axis = Some(true);
        let strip = strip
            .children(ready.iter().enumerate().map(|(index, shot)| {
                let id = app.id.clone();
                let label = if shot.caption.is_empty() {
                    "View larger".to_string()
                } else {
                    shot.caption.clone()
                };
                div()
                    .id(SharedString::from(format!("page-shot-{index}")))
                    .w(px(tile_width(shot)))
                    .h(px(height))
                    .flex_shrink_0()
                    .rounded(px(RADIUS_MD))
                    .overflow_hidden()
                    .bg(c(BG_SURFACE_SOFT))
                    .border_1()
                    .border_color(hairline_default())
                    .keyboard_focus(PRIMARY)
                    .hover(|s| s.border_color(c(BORDER_STRONG)))
                    .cursor_pointer()
                    .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.close_menus();
                        s.bump_modal_open();
                        s.modal = ModalState::Screenshot {
                            app_id: id.clone(),
                            index,
                        };
                        cx.notify();
                    }))
                    .child(
                        img(shot.path.clone())
                            .size_full()
                            .rounded(px(RADIUS_MD - 1.0))
                            .object_fit(ObjectFit::Contain),
                    )
            }))
            .children((0..loading).map(|_| {
                div()
                    .w(px(placeholder))
                    .h(px(height))
                    .flex_shrink_0()
                    .rounded(px(RADIUS_MD))
                    .bg(c(BG_SURFACE_SOFT))
            }));

        let step = width * 0.8;
        Some(
            div()
                .when_some(self.page_images.as_ref(), |el, (_, images)| {
                    el.image_cache(images.clone())
                })
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(strip)
                .when(total > width + 1.0, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(px(6.))
                            .child(shot_arrow("chevron-left", "Previous screenshots", step, cx))
                            .child(shot_arrow("chevron-right", "More screenshots", -step, cx)),
                    )
                }),
        )
    }

    fn render_page_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .border_b_1()
            .border_color(hairline_soft())
            .flex()
            .flex_row()
            .gap(px(24.))
            .children(
                [
                    ("Overview", DetailsTab::Overview),
                    ("What's new", DetailsTab::ReleaseNotes),
                    ("Files", DetailsTab::Packages),
                ]
                .map(|(label, tab)| {
                    let active = self.details_tab == tab;
                    div()
                        .id(SharedString::from(format!("page-tab-{label}")))
                        .pt(px(6.))
                        .pb(px(10.))
                        .border_b_2()
                        .border_color(if active {
                            c(TEXT_INK)
                        } else {
                            c_alpha(BG_PAGE, 0.0)
                        })
                        .keyboard_focus(PRIMARY)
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
                }),
            )
    }

    fn render_tab_body(
        &self,
        app: &CatalogApp,
        release: Option<&ReleaseInfo>,
        installed: Option<&InstalledApp>,
        view: &PageView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.details_tab {
            DetailsTab::Overview => self.render_overview(app, view, cx),
            DetailsTab::ReleaseNotes => self.render_whats_new(app, release, view),
            DetailsTab::Packages => render_files_tab(app, release, installed),
        }
    }

    fn render_overview(
        &self,
        app: &CatalogApp,
        view: &PageView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.readme_cache.contains_key(&app.id) {
            let blocks = self
                .readme_blocks_cache
                .get(&app.id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let shown = without_repeated_title(blocks, app);
            if shown.is_empty() {
                return empty_tab_note("This README has no text to show.");
            }
            let url = format!("https://github.com/{}#readme", app.source.repo());
            return div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(24.))
                .child(render_markdown("readme", shown, view))
                .when(blocks.len() >= MAX_BLOCKS, |el| {
                    el.child(div().flex().flex_row().child(secondary_btn(
                        "page-read-more",
                        "Read the rest on GitHub",
                        move |_, _, _| {
                            let _ = platform::open_url(&url);
                        },
                    )))
                })
                .into_any_element();
        }
        if let Some(err) = self.readme_errors.get(&app.id) {
            let id = app.id.clone();
            return div()
                .w_full()
                .p(px(14.))
                .rounded(px(RADIUS_SM))
                .bg(c_alpha(SEMANTIC_NEGATIVE, 0.08))
                .border_1()
                .border_color(c_alpha(SEMANTIC_NEGATIVE, 0.25))
                .flex()
                .flex_row()
                .items_center()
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
                    "page-retry-readme",
                    "Retry",
                    cx.listener(move |s, _, _, cx| {
                        s.fetch_readme_for_app(id.clone());
                        cx.notify();
                    }),
                ))
                .into_any_element();
        }
        if self.loading_readme_for.as_deref() == Some(app.id.as_str()) {
            return empty_tab_note("Loading the README");
        }
        empty_tab_note("This app has no README on GitHub.")
    }

    fn render_whats_new(
        &self,
        app: &CatalogApp,
        release: Option<&ReleaseInfo>,
        view: &PageView,
    ) -> AnyElement {
        let Some(release) = release else {
            return empty_tab_note("Release details have not been loaded yet.");
        };
        let blocks = self
            .release_notes_blocks_cache
            .get(&app.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let date = release
            .published_at
            .as_deref()
            .map(format_short_date)
            .unwrap_or_default();
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .font_family(FONT_MONO)
                    .text_size(px(13.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(TEXT_INK))
                            .child(release.tag_name.clone()),
                    )
                    .child(div().text_color(c(TEXT_MUTED)).child(date)),
            )
            .child(if blocks.is_empty() {
                empty_tab_note("The publisher wrote no notes for this version.")
            } else {
                render_markdown("notes", blocks, view).into_any_element()
            })
            .into_any_element()
    }
}

/// Drops a README's opening heading when it only repeats the name already shown above it.
fn without_repeated_title<'a>(blocks: &'a [MdBlock], app: &CatalogApp) -> &'a [MdBlock] {
    let repo_name = app.source.repo().rsplit('/').next().unwrap_or_default();
    match blocks {
        [MdBlock::Heading { level: 1, text }, rest @ ..]
            if text.text.eq_ignore_ascii_case(&app.name)
                || text.text.eq_ignore_ascii_case(repo_name) =>
        {
            rest
        }
        _ => blocks,
    }
}

fn shot_arrow(
    icon: &'static str,
    label: &'static str,
    distance: f32,
    cx: &mut Context<ShelfApp>,
) -> impl IntoElement {
    div()
        .id(label)
        .size(px(32.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(hairline_default())
        .keyboard_focus(PRIMARY)
        .bg(c(BG_CANVAS))
        .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
        .on_click(cx.listener(move |s, _, _, cx| {
            let limit: f32 = s.shots_scroll.max_offset().width.into();
            let current: f32 = s.shots_scroll.offset().x.into();
            let x = (current + distance).clamp(-limit, 0.0);
            s.shots_scroll.set_offset(point(px(x), px(0.)));
            cx.notify();
        }))
        .child(svg_icon(icon, 15., c(TEXT_INK)))
}

struct Fact {
    label: &'static str,
    value: String,
    icon: Option<(&'static str, Rgba)>,
}

/// Only facts that are actually known; nothing is shown as a dash.
fn collect_facts(
    release: Option<&ReleaseInfo>,
    repo: Option<&RepoMetadata>,
    installed: Option<&InstalledApp>,
) -> Vec<Fact> {
    let mut facts = Vec::new();
    let mut add = |label, value: String, icon| {
        facts.push(Fact { label, value, icon });
    };
    if let Some(release) = release {
        add("Latest version", release.version.clone(), None);
        if let Some(inst) = installed
            && inst.version != release.version
        {
            add("Your version", inst.version.clone(), None);
        }
        if let Some(date) = release.published_at.as_deref() {
            add("Released", format_short_date(date), None);
        }
        if let Some(asset) = release.selected_asset.as_ref() {
            if asset.size > 0 {
                add("Download size", format_bytes(asset.size), None);
            }
            if release.checksum_asset.is_some() {
                add(
                    "Checksum",
                    "Checked on install".into(),
                    Some(("shield", c(SEMANTIC_POSITIVE))),
                );
            } else {
                add(
                    "Checksum",
                    "Not provided".into(),
                    Some(("alert-triangle", c(UPDATE))),
                );
            }
        }
        if release.total_downloads > 0 {
            add(
                "Downloads",
                format_compact_count(release.total_downloads),
                None,
            );
        }
    }
    if let Some(repo) = repo {
        add(
            "Stars",
            format_compact_count(repo.stars),
            Some(("star", c(ACCENT_STAR))),
        );
        if let Some(language) = repo.language.clone() {
            let color = language_color(&language);
            add("Language", language, Some(("dot", color)));
        }
        if let Some(license) = repo.license.clone() {
            add("License", license, None);
        }
    }
    facts
}

fn render_fact(fact: Fact) -> Div {
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(TEXT_MUTED))
                .child(fact.label),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .children(fact.icon.map(|(name, color)| {
                    if name == "dot" {
                        div()
                            .size(px(8.))
                            .flex_shrink_0()
                            .rounded(px(RADIUS_FULL))
                            .bg(color)
                            .into_any_element()
                    } else {
                        svg_icon(name, 13., color).into_any_element()
                    }
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_INK))
                        .child(fact.value),
                ),
        )
}

fn render_side_column(app: &CatalogApp, repo: Option<&RepoMetadata>, facts: Vec<Fact>) -> Div {
    let topics: Vec<String> = repo
        .map(|m| m.topics.iter().take(8).cloned().collect())
        .unwrap_or_default();
    div()
        .w(px(SIDE_COLUMN))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(14.))
        .children(facts.into_iter().map(render_fact))
        .children(website(app, repo).map(|url| {
            let shown = url
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/')
                .to_string();
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(TEXT_MUTED))
                        .child("Website"),
                )
                .child(
                    div()
                        .id("page-website")
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_INK))
                        .hover(|s| s.text_color(c(PRIMARY)))
                        .cursor_pointer()
                        .on_click(move |_, _, _| {
                            let _ = platform::open_url(&url);
                        })
                        .child(div().flex_1().min_w_0().clip_lines(1).child(shown))
                        .child(svg_icon("external-link", 13., c(TEXT_MUTED))),
                )
        }))
        .when(!topics.is_empty(), |el| {
            el.child(div().flex().flex_row().flex_wrap().gap(px(6.)).children(
                topics.into_iter().map(|topic| {
                    div()
                        .px(px(9.))
                        .py(px(3.))
                        .rounded(px(RADIUS_SM))
                        .bg(c(BG_SURFACE_SOFT))
                        .text_size(px(12.))
                        .text_color(c(TEXT_MUTED))
                        .child(topic)
                }),
            ))
        })
}

fn render_fact_grid(facts: Vec<Fact>) -> Div {
    div()
        .w_full()
        .py(px(16.))
        .border_t_1()
        .border_b_1()
        .border_color(hairline_soft())
        .flex()
        .flex_row()
        .flex_wrap()
        .gap_x(px(20.))
        .gap_y(px(14.))
        .children(
            facts
                .into_iter()
                .map(|fact| render_fact(fact).w(px(132.)).flex_shrink_0()),
        )
}

fn website(app: &CatalogApp, repo: Option<&RepoMetadata>) -> Option<String> {
    let repo_url = format!("https://github.com/{}", app.source.repo());
    repo.and_then(|m| m.homepage.clone())
        .or_else(|| app.homepage.clone())
        .filter(|u| {
            !u.trim().is_empty() && !u.trim_end_matches('/').eq_ignore_ascii_case(&repo_url)
        })
}

fn render_page_menu(
    app: &CatalogApp,
    installed: bool,
    cx: &mut Context<ShelfApp>,
) -> Stateful<Div> {
    let editable = app.user_added && !app.from_personal_sync;
    let community = !app.user_added;
    let id = &app.id;
    // Every entry closes the menu first, then does its one thing.
    let item = |icon,
                label,
                destructive,
                act: fn(&mut ShelfApp, &str, &mut Window, &mut Context<ShelfApp>)| {
        let id = id.clone();
        menu_item(
            icon,
            label,
            destructive,
            cx.listener(move |s, _, window, cx| {
                s.details_menu_open = false;
                act(s, &id, window, cx);
                cx.notify();
            }),
        )
    };
    let mut safe = Vec::new();
    let mut risky = Vec::new();
    safe.push(item("refresh", "Check for update", false, |s, id, _, _| {
        s.start_check_single_update(id);
    }));
    if installed {
        safe.push(item(
            "shortcut",
            "Toggle desktop shortcut",
            false,
            |s, id, _, _| {
                s.toggle_desktop_shortcut(id);
            },
        ));
    }
    if editable {
        safe.push(item("edit", "Edit app", false, |s, id, window, cx| {
            s.open_edit_app_modal(id, window, cx);
        }));
    }
    if community {
        safe.push(item("edit", "Suggest edit", false, |s, id, _, _| {
            s.submit_community_edit(id);
        }));
        if !installed {
            safe.push(item("eye-off", "Hide app", false, |s, id, _, _| {
                s.hide_community_app(id);
            }));
        }
        risky.push(item(
            "flag",
            "Request takedown",
            true,
            |s, id, window, cx| {
                s.open_takedown_modal(id, window, cx);
            },
        ));
    }
    if editable {
        risky.push(item("trash", "Remove from My Apps", true, |s, id, _, _| {
            s.open_remove_personal_modal(id.to_string());
        }));
    }
    if installed {
        risky.push(item("trash", "Uninstall", true, |s, id, _, _| {
            s.open_uninstall_modal(id.to_string());
        }));
    }

    div()
        .id("page-menu")
        .w(px(230.))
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
        .children(safe)
        .when(!risky.is_empty(), |el| {
            el.child(div().h(px(1.)).my(px(4.)).bg(hairline_soft()))
                .children(risky)
        })
}

fn menu_item(
    icon: &'static str,
    label: &'static str,
    destructive: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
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
        .id(SharedString::from(format!("page-menu-{label}")))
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

fn render_files_tab(
    app: &CatalogApp,
    release: Option<&ReleaseInfo>,
    installed: Option<&InstalledApp>,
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
                    "File for this device",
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
                            .child("Shelf checks this download against the publisher's SHA-256 checksum before installing it."),
                    ),
            );
        } else if rel.selected_asset.is_some() {
            col = col.child(
                div()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(RADIUS_SM))
                    .bg(c_alpha(UPDATE, 0.10))
                    .border_1()
                    .border_color(c_alpha(UPDATE, 0.30))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(svg_icon("alert-triangle", 15., c(UPDATE)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .text_color(c(TEXT_INK))
                            .child(
                                "Not verified. The publisher hasn't provided a checksum, so Shelf can't confirm this file is unaltered.",
                            ),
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
        && !rel.platform_assets.is_empty()
    {
        col = col.child(
            div()
                .pt(px(12.))
                .border_t_1()
                .border_color(hairline_soft())
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(TEXT_INK))
                .child(format!(
                    "All {} files",
                    shelf::core::model::TargetOs::current().label()
                )),
        );

        let selected_name = rel.selected_asset.as_ref().map(|a| a.name.as_str());
        for asset in &rel.platform_assets {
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
                                    .text_color(if is_sel { c(TEXT_INK) } else { c(TEXT_MUTED) })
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
