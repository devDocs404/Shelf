//! The parts around the app list: display menu, status bar, messages and window buttons.

use super::*;

impl ShelfApp {
    pub(in crate::ui) fn render_win_ctrl(
        &self,
        id: &'static str,
        icon: &'static str,
        action: WinCtrlAction,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_close = action == WinCtrlAction::Close;
        let tip = match action {
            WinCtrlAction::Minimize => "Minimize",
            WinCtrlAction::Maximize => {
                if icon == "window-restore" {
                    "Restore"
                } else {
                    "Maximize"
                }
            }
            WinCtrlAction::Close => "Close",
        };
        div()
            .id(id)
            .group(id)
            .w(px(44.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
            .hover(move |s| {
                if is_close {
                    s.bg(rgb(WIN_CLOSE_HOVER))
                } else {
                    s.bg(c(BG_SURFACE_SOFT))
                }
            })
            .active(move |s| {
                if is_close {
                    s.bg(rgb(WIN_CLOSE_ACTIVE))
                } else {
                    s.bg(c(BG_SURFACE_STRONG))
                }
            })
            .on_click(cx.listener(move |app, _, window, _| match action {
                WinCtrlAction::Minimize => window.minimize_window(),
                WinCtrlAction::Maximize => platform::toggle_window_maximize(window),
                WinCtrlAction::Close => {
                    app.capture_window_placement(window);
                    let _ = app.persist_config();
                    window.remove_window();
                }
            }))
            .child(svg_icon(icon, 12., c(TEXT_MUTED)).when(is_close, |el| {
                el.group_hover(id, |s| s.text_color(rgb(0xFFFFFF)))
            }))
    }

    pub(in crate::ui) fn render_category_chip(
        &self,
        cat: Option<String>,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.category_filter == cat;
        let label_s: SharedString = label.into();
        let id = SharedString::from(format!("cat-{label_s}"));
        div()
            .id(id)
            .h(px(30.))
            .px(px(12.))
            .rounded(px(RADIUS_SM))
            .flex()
            .items_center()
            .bg(if active {
                c(BG_SELECTED)
            } else {
                c_alpha(BG_CANVAS, 0.0)
            })
            .text_size(px(13.))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(if active { c(TEXT_INK) } else { c(TEXT_MUTED) })
            .when(!active, |s| {
                s.hover(|h| h.bg(c(BG_SURFACE_SOFT)).text_color(c(TEXT_INK)))
            })
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                if app.category_filter != cat {
                    app.category_filter = cat.clone();
                    app.content_anim_gen = app.content_anim_gen.wrapping_add(1);
                    cx.notify();
                }
            }))
            .child(label_s)
            .into_any_element()
    }

    pub(in crate::ui) fn render_display_popover(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let source_items = [
            (SourceFilter::All, "All"),
            (SourceFilter::Community, "Community"),
            (SourceFilter::MyApps, "My Apps"),
        ];
        let sort_items = [
            (SortBy::Name, "Name"),
            (SortBy::Status, "Installed first"),
            (SortBy::Category, "Category"),
        ];

        div()
            .id("display-popover")
            .w(px(248.))
            .p(px(12.))
            .rounded(px(RADIUS_MD))
            .bg(c(BG_CANVAS))
            .border_1()
            .border_color(hairline_default())
            .shadow(elevation_shadow())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex()
            .flex_col()
            .gap(px(12.))
            .when(
                self.config.enable_community_apps && self.tab == Tab::Apps,
                |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(TEXT_MUTED))
                                    .child("Source"),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(32.))
                                    .p(px(3.))
                                    .rounded(px(RADIUS_FULL))
                                    .bg(c(BG_SURFACE_SOFT))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(2.))
                                    .children(source_items.into_iter().map(|(mode, label)| {
                                        let active = self.source_filter == mode;
                                        div()
                                            .id(SharedString::from(format!("source-opt-{label}")))
                                            .flex_1()
                                            .h_full()
                                            .rounded(px(RADIUS_FULL))
                                            .when(active, |s| {
                                                s.bg(c(BG_SELECTED)).shadow(elevation_shadow())
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .text_size(px(12.))
                                            .font_weight(if active {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .text_color(if active {
                                                c(TEXT_INK)
                                            } else {
                                                c(TEXT_MUTED)
                                            })
                                            .when(!active, |s| {
                                                s.hover(|h| h.text_color(c(TEXT_INK)))
                                            })
                                            .on_click(cx.listener(move |app, _, _, cx| {
                                                if app.source_filter != mode {
                                                    app.source_filter = mode;
                                                    app.config.source_filter = match mode {
                                                        SourceFilter::All => SavedSourceFilter::All,
                                                        SourceFilter::Community => {
                                                            SavedSourceFilter::Community
                                                        }
                                                        SourceFilter::MyApps => {
                                                            SavedSourceFilter::MyApps
                                                        }
                                                    };
                                                    app.content_anim_gen =
                                                        app.content_anim_gen.wrapping_add(1);
                                                    let _ = app.persist_config();
                                                    cx.notify();
                                                }
                                            }))
                                            .child(label)
                                    })),
                            ),
                    )
                },
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .pb(px(2.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(TEXT_MUTED))
                            .child("Sort by"),
                    )
                    .children(sort_items.into_iter().map(|(mode, label)| {
                        let active = self.sort_by == mode;
                        div()
                            .id(SharedString::from(format!("sort-opt-{}", mode.label())))
                            .h(px(32.))
                            .px(px(10.))
                            .rounded(px(RADIUS_SM))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if active { c(TEXT_INK) } else { c(TEXT_MUTED) })
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if app.sort_by != mode {
                                    app.sort_by = mode;
                                    app.content_anim_gen = app.content_anim_gen.wrapping_add(1);
                                }
                                app.display_menu_open = false;
                                cx.notify();
                            }))
                            .child(label)
                            .when(active, |el| {
                                el.child(div().size(px(6.)).rounded(px(RADIUS_FULL)).bg(c(PRIMARY)))
                            })
                    })),
            )
            .child(div().h(px(1.)).bg(hairline_soft()))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(TEXT_MUTED))
                            .child("Layout"),
                    )
                    .child(
                        div()
                            .h(px(32.))
                            .p(px(3.))
                            .rounded(px(RADIUS_FULL))
                            .bg(c(BG_SURFACE_SOFT))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(2.))
                            .child(self.render_layout_segment(ViewMode::Grid, "grid", "Grid", cx))
                            .child(self.render_layout_segment(ViewMode::List, "list", "List", cx)),
                    ),
            )
    }

    pub(super) fn render_layout_segment(
        &self,
        mode: ViewMode,
        icon: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.view_mode == mode;
        div()
            .id(SharedString::from(format!("view-{icon}")))
            .h(px(26.))
            .px(px(10.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.))
            .rounded(px(RADIUS_FULL))
            .when(active, |s| s.bg(c(BG_SELECTED)).shadow(elevation_shadow()))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(if active { c(TEXT_INK) } else { c(TEXT_MUTED) })
            .when(!active, |s| s.hover(|h| h.text_color(c(TEXT_INK))))
            .on_click(cx.listener(move |app, _, _, cx| {
                if app.view_mode != mode {
                    app.view_mode = mode;
                    app.config.view_mode = match mode {
                        ViewMode::Grid => SavedViewMode::Grid,
                        ViewMode::List => SavedViewMode::List,
                    };
                    app.content_anim_gen = app.content_anim_gen.wrapping_add(1);
                    let _ = app.persist_config();
                    cx.notify();
                }
            }))
            .child(svg_icon(
                icon,
                12.,
                if active { c(TEXT_INK) } else { c(TEXT_MUTED) },
            ))
            .child(label)
    }

    pub(super) fn render_content(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(app) = self
            .page_app
            .as_ref()
            .and_then(|id| self.apps.iter().find(|a| a.id == *id))
        {
            let viewport_w: f32 = window.viewport_size().width.into();
            let content_w = viewport_w - home::sidebar_width(viewport_w) - 56.0;
            let height: f32 = window.viewport_size().height.into();
            return self.render_app_page(app, content_w, height, cx);
        }
        let indices = self.filtered_app_indices(cx);
        let query = self
            .search_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let mut orphans = self.orphaned_installed_apps();
        orphans.retain(|(inst, tombstone)| {
            // Security removals are shown on every page; plain delistings only under Installed.
            let is_security = tombstone
                .as_ref()
                .is_some_and(|t| t.severity == RemovalSeverity::Security);
            is_security
                || (self.tab == Tab::Installed
                    && inst
                        .name
                        .as_deref()
                        .unwrap_or(&inst.id)
                        .to_ascii_lowercase()
                        .contains(&query))
        });
        let viewport = window.viewport_size();
        let viewport_w: f32 = viewport.width.into();
        let content_w = viewport_w - home::sidebar_width(viewport_w) - 56.0;
        let cols = home::grid_columns(content_w);
        let visible = indices.len() + orphans.len();

        let featured = self
            .featured_app(viewport.height.into(), cx)
            .map(|app| self.render_featured(app, content_w, cx).into_any_element());
        let update_strip = self.render_update_strip(cx);
        // Parts drawn above the rows, counting the heading.
        let mut above = 1 + usize::from(featured.is_some()) + usize::from(update_strip.is_some());
        let mut body = div()
            .id("apps-scroll-area")
            .flex_1()
            .min_h_0()
            .w_full()
            .min_w_0()
            .overflow_y_scroll()
            .overflow_x_hidden()
            .track_scroll(&self.list_scroll)
            .px(px(28.))
            .pt(px(4.))
            .pb(px(28.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .children(featured)
            .children(update_strip)
            .child(self.render_section_header(visible, home::uses_rail(viewport_w), cx));

        if visible == 0 {
            let has_hidden = self.tab == Tab::Apps
                && !catalog::hidden_community_apps(
                    &self.base_catalog,
                    self.remote_catalog.as_ref(),
                    &self.config.custom_apps,
                    &self.config.hidden_app_ids,
                )
                .is_empty();
            return body
                .child(self.render_empty_state(has_hidden, cx))
                .into_any_element();
        }

        if !orphans.is_empty() {
            let count = orphans.len();
            let mut section = div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_MUTED))
                        .child(format!("Removed from Community  {count}")),
                );
            for (installed, tombstone) in orphans {
                section = section.child(self.render_orphaned_app_row(installed, tombstone, cx));
            }
            body = body.child(section);
            above += 1;
        }

        let (row_height, gap, per_row) = match self.view_mode {
            ViewMode::Grid => (home::GRID_ROW, home::GRID_GAP, cols),
            ViewMode::List => (home::LIST_ROW, home::LIST_GAP, 1),
        };
        let stride = row_height + gap;
        let card_width = (content_w - gap * (per_row as f32 - 1.0)) / per_row as f32;
        let row_count = indices.len().div_ceil(per_row);
        // Measured in the last frame. Only the rows near the screen are built.
        let area_top = self.list_scroll.bounds().top();
        let top: f32 = self
            .list_scroll
            .bounds_for_item(above)
            .map_or(px(0.), |bounds| bounds.top() - area_top)
            .into();
        let scrolled: f32 = self.list_scroll.offset().y.into();
        let mut drawn =
            home::rows_to_draw(row_count, stride, top + scrolled, viewport.height.into());
        drawn.end = drawn.end.min(drawn.start + MAX_DRAWN_ROWS);
        let focused = self.focused_row(window, cx).map(|(_, row)| row);
        let runs = home::rows_with_focus(drawn.clone(), focused, row_count);
        self.drawn_rows.replace(DrawnRows {
            rows: runs.iter().cloned().flatten().collect(),
            total: row_count,
            stride,
            top,
        });

        let anim_gen = self.content_anim_gen;
        let entering = self.list_is_entering(anim_gen);
        let mut render_row = |slot: usize, row_idx: usize| {
            let start = row_idx * per_row;
            let apps = &indices[start..(start + per_row).min(indices.len())];
            let mut row = div()
                .track_focus(&self.row_focus[slot])
                .w_full()
                .h(px(row_height))
                .flex_shrink_0()
                .min_w_0()
                .flex()
                .flex_row()
                .gap(px(gap));
            for &app_idx in apps {
                let app = &self.apps[app_idx];
                let card = match self.view_mode {
                    ViewMode::Grid => card::render_grid_card(self, app, card_width, cx),
                    ViewMode::List => card::render_list_row(self, app, content_w, cx),
                };
                row = row.child(div().flex_1().min_w_0().child(card));
            }
            for _ in apps.len()..per_row {
                row = row.child(div().flex_1().min_w_0());
            }
            if anim_gen == 0 {
                return row.into_any_element();
            }
            // The wrapper stays once a transition is over: taking it away would give every card a
            // new identity and drop the keyboard focus. Rows scrolled into view just appear.
            row.with_animation(
                ElementId::Name(format!("row-wave-{anim_gen}-{row_idx}").into()),
                motion::timed(if entering { 380 } else { 1 }, motion::linear),
                move |el, raw_t| {
                    if !entering {
                        return el;
                    }
                    let t = motion::stagger_t(raw_t, row_idx.saturating_sub(drawn.start), 5);
                    el.opacity(t).mt(px((1.0 - t) * 14.0))
                },
            )
            .into_any_element()
        };
        let mut slot = 0;
        let mut blocks = Vec::new();
        for run in runs {
            let mut block = div()
                .absolute()
                .top(px(run.start as f32 * stride))
                .left_0()
                .right_0()
                .flex()
                .flex_col()
                .gap(px(gap));
            for row_idx in run {
                block = block.child(render_row(slot, row_idx));
                slot += 1;
            }
            blocks.push(block);
        }
        let list = div()
            .relative()
            .w_full()
            .h(px((row_count as f32 * stride - gap).max(0.0)))
            .flex_shrink_0()
            .children(blocks);
        body.child(list).into_any_element()
    }

    /// Whether the list changed so recently that its rows are still sliding in.
    fn list_is_entering(&self, anim_gen: u64) -> bool {
        const ENTRANCE: Duration = Duration::from_millis(600);
        let (seen, mut since) = self.content_anim.get();
        if seen != anim_gen {
            since = Some(Instant::now());
            self.content_anim.set((anim_gen, since));
        }
        since.is_some_and(|start| start.elapsed() < ENTRANCE)
    }

    /// The drawn row holding the keyboard focus: its place among the drawn rows and in the list.
    fn focused_row(&self, window: &Window, cx: &App) -> Option<(usize, usize)> {
        let drawn = self.drawn_rows.borrow();
        drawn
            .rows
            .iter()
            .copied()
            .enumerate()
            .find(|(slot, _)| self.row_focus[*slot].contains_focused(window, cx))
    }

    /// Whether a row next to the focused one is not drawn yet. That only happens when keys arrive
    /// faster than frames, and moving on would jump out of the list.
    pub(super) fn focus_waits_for_rows(&self, window: &Window, cx: &App) -> bool {
        let Some((slot, row)) = self.focused_row(window, cx) else {
            return false;
        };
        let drawn = self.drawn_rows.borrow();
        let above_missing = row > 0 && (slot == 0 || drawn.rows[slot - 1] + 1 != row);
        let below_missing = row + 1 < drawn.total && drawn.rows.get(slot + 1) != Some(&(row + 1));
        above_missing || below_missing
    }

    /// Scrolls the list so the row holding the keyboard focus is on screen.
    pub(super) fn reveal_focused_row(&self, window: &Window, cx: &App) {
        let Some((_, row)) = self.focused_row(window, cx) else {
            return;
        };
        let drawn = self.drawn_rows.borrow();
        let area: f32 = self.list_scroll.bounds().size.height.into();
        let mut offset = self.list_scroll.offset();
        let y = home::scroll_to_show(
            offset.y.into(),
            drawn.top + row as f32 * drawn.stride,
            drawn.stride,
            area,
        );
        offset.y = px(y);
        self.list_scroll.set_offset(offset);
    }

    pub(super) fn render_orphaned_app_row(
        &self,
        installed: InstalledApp,
        tombstone: Option<RemovedApp>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let is_security = tombstone
            .as_ref()
            .is_some_and(|t| t.severity == RemovalSeverity::Security);
        let accent = if is_security {
            c(SEMANTIC_NEGATIVE)
        } else {
            c(TEXT_INK)
        };
        let border_col = if is_security {
            c_alpha(SEMANTIC_NEGATIVE, 0.35)
        } else {
            hairline_default()
        };
        let display_name = installed
            .name
            .clone()
            .unwrap_or_else(|| installed.id.clone());
        let badge_label = if is_security {
            "Removed for security"
        } else {
            "No longer in Community"
        };
        let detail_text = match &tombstone {
            Some(t) => format!(
                "{} ({}). Shelf no longer updates it.",
                t.reason, t.removed_at
            ),
            None => "It still works, but Shelf can't update it.".to_string(),
        };
        let can_promote = !is_security && installed.repo.is_some();
        let id_open = installed.id.clone();
        let id_promote = installed.id.clone();
        let id_uninst = installed.id.clone();

        div()
            .id(SharedString::from(format!("orphan-row-{}", installed.id)))
            .w_full()
            .min_w_0()
            .p(px(16.))
            .rounded(px(RADIUS_MD))
            .bg(c(BG_SURFACE_SOFT))
            .border_1()
            .border_color(border_col)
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
                    .gap(px(12.))
                    .child(svg_icon("alert-triangle", 18., accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(TEXT_INK))
                                            .truncate()
                                            .child(display_name),
                                    )
                                    .child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .text_size(px(12.))
                                            .text_color(c(TEXT_MUTED))
                                            .child(installed.version.clone()),
                                    )
                                    .child(
                                        div()
                                            .h(px(22.))
                                            .px(px(10.))
                                            .rounded(px(RADIUS_FULL))
                                            .bg(c(BG_CANVAS))
                                            .border_1()
                                            .border_color(border_col)
                                            .flex()
                                            .items_center()
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(accent)
                                            .child(badge_label),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(c(TEXT_MUTED))
                                    .truncate()
                                    .child(detail_text),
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
                    .when(!is_security, |el| {
                        el.child(
                            div()
                                .id(SharedString::from(format!("orphan-open-{}", installed.id)))
                                .h(px(34.))
                                .px(px(14.))
                                .rounded(px(RADIUS_SM))
                                .bg(c(BG_CANVAS))
                                .border_1()
                                .border_color(hairline_default())
                                .hover(|s| s.bg(c(BG_SURFACE_STRONG)))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(TEXT_INK))
                                .on_click(cx.listener(move |s, _, window, cx| {
                                    s.launch_app(&id_open, window, cx);
                                    cx.notify();
                                }))
                                .child(if self.launching_apps.contains(&installed.id) {
                                    "Opening..."
                                } else {
                                    "Open"
                                }),
                        )
                    })
                    .when(can_promote, |el| {
                        el.child(
                            div()
                                .id(SharedString::from(format!(
                                    "orphan-promote-{}",
                                    installed.id
                                )))
                                .h(px(34.))
                                .px(px(14.))
                                .rounded(px(RADIUS_SM))
                                .bg(c(BG_CANVAS))
                                .border_1()
                                .border_color(hairline_default())
                                .hover(|s| s.bg(c(BG_SURFACE_STRONG)))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(TEXT_INK))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.promote_orphaned_app_to_personal(&id_promote);
                                    cx.notify();
                                }))
                                .child("Move to My Apps"),
                        )
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "orphan-uninst-{}",
                                installed.id
                            )))
                            .h(px(34.))
                            .px(px(14.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .map(|s| {
                                if is_security {
                                    s.bg(c(SEMANTIC_NEGATIVE))
                                        .border_color(c(SEMANTIC_NEGATIVE))
                                        .text_color(c(ON_NEGATIVE))
                                        .hover(|h| h.bg(c(SEMANTIC_NEGATIVE_HOVER)))
                                } else {
                                    s.bg(c(BG_CANVAS))
                                        .border_color(hairline_default())
                                        .text_color(c(SEMANTIC_NEGATIVE))
                                        .hover(|h| h.bg(c(BG_SURFACE_STRONG)))
                                }
                            })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.open_uninstall_modal(id_uninst.clone());
                                cx.notify();
                            }))
                            .child("Uninstall"),
                    ),
            )
    }

    pub(super) fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let updates = self.update_count();
        let installed_count = self.state.installed.len();

        let (dot_color, status_text) = if self.checking_updates || self.syncing_catalog {
            (c(PRIMARY), "Checking for updates".to_string())
        } else if !self.active_jobs.is_empty() {
            let n = self.active_jobs.len();
            let noun = if n == 1 { "task" } else { "tasks" };
            (c(PRIMARY), format!("{n} {noun} running"))
        } else if updates > 0 {
            let noun = if updates == 1 { "update" } else { "updates" };
            (c(UPDATE), format!("{updates} {noun} available"))
        } else {
            let unknown = self.unknown_update_count();
            let dot = if installed_count == 0 || unknown > 0 {
                c(TEXT_MUTED)
            } else {
                c(SEMANTIC_POSITIVE)
            };
            (dot, home::idle_status(installed_count, unknown))
        };

        div()
            .h(px(28.))
            .w_full()
            .flex_shrink_0()
            .px(px(28.))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .bg(c(BG_PAGE))
            .border_t_1()
            .border_color(hairline_soft())
            .text_size(px(12.))
            .text_color(c(TEXT_MUTED))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .child(div().size(px(5.)).rounded(px(RADIUS_FULL)).bg(dot_color))
                            .child(
                                div()
                                    .text_color(if updates > 0 {
                                        c(TEXT_INK)
                                    } else {
                                        c(TEXT_MUTED)
                                    })
                                    .child(status_text),
                            ),
                    )
                    .when_some(self.shelf_update.as_ref(), |el, rel| {
                        let ver = rel.version.clone();
                        el.child(
                            div()
                                .id("btn-shelf-self-update")
                                .h(px(20.))
                                .px(px(9.))
                                .rounded(px(RADIUS_FULL))
                                .bg(c(PRIMARY))
                                .hover(|s| s.bg(c(PRIMARY_ACTIVE)))
                                .flex()
                                .items_center()
                                .font_family(FONT_MONO)
                                .text_size(px(10.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(ON_PRIMARY))
                                .cursor_pointer()
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.start_apply_shelf_update();
                                    cx.notify();
                                }))
                                .child(match &self.shelf_updating {
                                    Some(p) => p.message.clone(),
                                    None => format!("Update Shelf to {ver}"),
                                }),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .when(self.managed_disk_bytes > 0, |el| {
                        el.child(format!("{} used", format_bytes(self.managed_disk_bytes)))
                            .child(div().w(px(1.)).h(px(10.)).bg(hairline_default()))
                    })
                    .child(
                        div()
                            .id("status-github")
                            .cursor_pointer()
                            .tooltip(|w, cx| Tooltip::new("Open Shelf on GitHub").build(w, cx))
                            .hover(|s| s.text_color(c(TEXT_INK)))
                            .on_click(|_, _, _| {
                                let _ = platform::open_url("https://github.com/devDocs404/Shelf");
                            })
                            .child(svg_icon("github", 13., c(TEXT_MUTED))),
                    )
                    .child(format!(
                        "Shelf {} by SMH Labs",
                        self_update::current_version()
                    )),
            )
    }

    pub(super) fn render_toast(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let toast = self.toast.as_ref()?;
        let dot_col = if toast.is_error {
            c(SEMANTIC_NEGATIVE)
        } else {
            c(SEMANTIC_POSITIVE)
        };
        let border_col = if toast.is_error {
            c_alpha(SEMANTIC_NEGATIVE, 0.35)
        } else {
            hairline_default()
        };

        let box_el = div()
            .absolute()
            .right(px(28.))
            .bottom(px(38.))
            .max_w(px(420.))
            .px(px(16.))
            .py(px(12.))
            .rounded(px(RADIUS_MD))
            .bg(c(BG_CANVAS))
            .border_1()
            .border_color(border_col)
            .shadow(elevation_shadow())
            .occlude()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .size(px(7.))
                    .rounded(px(RADIUS_FULL))
                    .bg(dot_col)
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .min_w_0()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(TEXT_INK))
                    .child(toast.message.clone()),
            )
            .child(
                div()
                    .id("toast-close")
                    .size(px(24.))
                    .flex_shrink_0()
                    .rounded(px(RADIUS_FULL))
                    .hover(|s| s.bg(c(BG_SURFACE_STRONG)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .tooltip(|w, cx| Tooltip::new("Dismiss").build(w, cx))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.toast = None;
                        cx.notify();
                    }))
                    .child(svg_icon("x", 12., c(TEXT_MUTED))),
            );

        let toast_el = box_el.with_animation(
            ElementId::Name(format!("toast-in-{}", toast.id).into()),
            motion::timed(300, motion::apple_ease),
            |el, t| el.opacity(t).bottom(px(18.0 + 20.0 * t)),
        );

        Some(toast_el.into_any_element())
    }
}
