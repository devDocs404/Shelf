//! Running installs, updates and removals: speed, progress and results.

use super::{
    app::{ActiveJob, ShelfApp, mod_key_label},
    card::render_app_icon,
    motion,
    theme::{
        BG_CANVAS, BG_PAGE, BG_SURFACE_SOFT, BG_SURFACE_STRONG, ClipLines as _, FONT_MONO,
        KeyboardFocus as _, ON_PRIMARY, PRIMARY, RADIUS_FULL, RADIUS_MD, RADIUS_SM,
        SEMANTIC_NEGATIVE, TEXT_INK, TEXT_MUTED, c, c_alpha, elevation_shadow, hairline_default,
        hairline_soft, svg_icon,
    },
};
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;
use shelf::core::model::{TaskPhase, TaskProgress, format_bytes};
use std::{
    collections::VecDeque,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

const SPEED_WINDOW: Duration = Duration::from_secs(4);

/// Average download speed over the last few seconds.
#[derive(Default)]
pub struct SpeedMeter {
    samples: VecDeque<(Instant, u64)>,
}

impl SpeedMeter {
    pub fn record(&mut self, now: Instant, bytes_done: u64) {
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at) > SPEED_WINDOW)
        {
            self.samples.pop_front();
        }
        self.samples.push_back((now, bytes_done));
    }

    /// `None` until there is enough data for a figure worth showing.
    pub fn bytes_per_second(&self) -> Option<f64> {
        let (first_at, first) = self.samples.front()?;
        let (last_at, last) = self.samples.back()?;
        let elapsed = last_at.duration_since(*first_at).as_secs_f64();
        if elapsed < 0.5 || last <= first {
            return None;
        }
        Some((last - first) as f64 / elapsed)
    }

    pub fn seconds_left(&self, progress: &TaskProgress) -> Option<u64> {
        let left = progress.bytes_total?.checked_sub(progress.bytes_done)?;
        let seconds = left as f64 / self.bytes_per_second()?;
        Some((seconds.ceil() as u64).max(1))
    }
}

pub fn format_seconds_left(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s left"),
        60..3600 => format!("{} min left", seconds.div_ceil(60)),
        _ => "over an hour left".into(),
    }
}

/// `"12.0 MB of 30.0 MB · 3.1 MB/s · 6 s left"`, leaving out whatever is not known yet.
pub fn download_details(job: &ActiveJob) -> String {
    let progress = &job.progress;
    let mut parts = vec![match progress.bytes_total {
        Some(total) if total > 0 => format!(
            "{} of {}",
            format_bytes(progress.bytes_done),
            format_bytes(total)
        ),
        _ => format_bytes(progress.bytes_done),
    }];
    if let Some(speed) = job.speed.bytes_per_second() {
        parts.push(format!("{}/s", format_bytes(speed as u64)));
    }
    if let Some(left) = job.speed.seconds_left(progress) {
        parts.push(format_seconds_left(left));
    }
    parts.join(" · ")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepState {
    Waiting,
    Running,
    Done,
}

/// The stages an install goes through, in order. Checking only appears when there is a checksum.
fn install_steps(phase: TaskPhase, has_checksum: bool) -> Vec<(&'static str, StepState)> {
    let current = match phase {
        TaskPhase::Downloading => 0,
        TaskPhase::Verifying => 1,
        TaskPhase::Extracting | TaskPhase::Installing | TaskPhase::Uninstalling => 2,
    };
    [("Download", 0), ("Check", 1), ("Install", 2)]
        .into_iter()
        .filter(|(_, order)| *order != 1 || has_checksum)
        .map(|(label, order)| {
            let state = match order.cmp(&current) {
                std::cmp::Ordering::Less => StepState::Done,
                std::cmp::Ordering::Equal => StepState::Running,
                std::cmp::Ordering::Greater => StepState::Waiting,
            };
            (label, state)
        })
        .collect()
}

impl ShelfApp {
    /// Large live progress on the app page.
    pub(super) fn render_job_panel(
        &self,
        app_id: &str,
        job: &ActiveJob,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cancelling = job.cancel.load(Ordering::Relaxed);
        let phase = job.progress.phase;
        let downloading = phase == TaskPhase::Downloading;
        let removing = phase == TaskPhase::Uninstalling;
        let has_checksum = self
            .release_cache
            .entries
            .get(app_id)
            .is_some_and(|r| r.checksum_asset.is_some());
        let title = if cancelling {
            "Cancelling".to_string()
        } else if downloading {
            match job.progress.bytes_total {
                Some(total) if total > 0 => {
                    format!("Downloading {:.0}%", job.progress.fraction() * 100.0)
                }
                _ => "Downloading".to_string(),
            }
        } else {
            job.progress.message.clone()
        };
        let detail = if downloading && !cancelling {
            download_details(job)
        } else {
            String::new()
        };
        let steps = if removing {
            vec![("Remove", StepState::Running)]
        } else {
            install_steps(phase, has_checksum)
        };
        let id_cancel = app_id.to_string();

        div()
            .w_full()
            .p(px(18.))
            .rounded(px(RADIUS_MD))
            .bg(c(BG_CANVAS))
            .border_1()
            .border_color(hairline_soft())
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .h(px(32.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(TEXT_INK))
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(FONT_MONO)
                            .text_size(px(12.))
                            .text_color(c(TEXT_MUTED))
                            .child(detail),
                    )
                    .when(downloading && !cancelling, |el| {
                        el.child(super::modals::secondary_btn(
                            "page-cancel-job",
                            "Cancel",
                            cx.listener(move |s, _, _, cx| {
                                s.cancel_job(&id_cancel);
                                cx.notify();
                            }),
                        ))
                    }),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .gap(px(8.))
                    .children(steps.into_iter().map(|(label, state)| {
                        let share = if label == "Download" { 3.0 } else { 1.0 };
                        let known = (label == "Download").then(|| job.progress.fraction());
                        render_step(label, state, known, share)
                    })),
            )
    }
}

fn render_step(label: &'static str, state: StepState, known: Option<f32>, share: f32) -> Div {
    let fill = match (state, known) {
        (StepState::Waiting, _) => 0.0,
        (StepState::Running, Some(fraction)) => fraction,
        _ => 1.0,
    };
    let bar = div().h_full().rounded(px(RADIUS_FULL)).bg(c(PRIMARY));
    let bar: AnyElement = if state == StepState::Running && known.is_none() {
        // No percentage exists for this stage, so it pulses instead of inventing one.
        bar.w_full()
            .with_animation(
                SharedString::from(format!("step-pulse-{label}")),
                motion::pulsing(900),
                |el, t| el.opacity(0.4 + 0.5 * t),
            )
            .into_any_element()
    } else {
        bar.w(relative(fill)).into_any_element()
    };
    let mut step = div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .w_full()
                .h(px(6.))
                .rounded(px(RADIUS_FULL))
                .bg(c(BG_SURFACE_STRONG))
                .overflow_hidden()
                .child(bar),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(if state == StepState::Waiting {
                    c(TEXT_MUTED)
                } else {
                    c(TEXT_INK)
                })
                .child(label),
        );
    step.style().flex_grow = Some(share);
    step.style().flex_basis = Some(relative(0.).into());
    step
}

const MAX_FINISHED: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobOutcome {
    Installed(String),
    Updated(String),
    Removed,
    Cancelled,
    /// `retry` is true when trying the install again makes sense.
    Failed {
        reason: String,
        retry: bool,
    },
}

pub struct FinishedJob {
    pub app_id: String,
    pub app_name: String,
    pub outcome: JobOutcome,
    pub at: Instant,
}

fn format_age(age: Duration) -> String {
    match age.as_secs() / 60 {
        0 => "just now".into(),
        minutes @ 1..60 => format!("{minutes} min ago"),
        minutes => format!("{} h ago", minutes / 60),
    }
}

impl ShelfApp {
    pub(super) fn record_finished_job(
        &mut self,
        app_id: &str,
        app_name: &str,
        outcome: JobOutcome,
    ) {
        if matches!(outcome, JobOutcome::Failed { .. }) && !self.downloads_open {
            self.unseen_failure = true;
        }
        self.finished_jobs.push_front(FinishedJob {
            app_id: app_id.to_string(),
            app_name: app_name.to_string(),
            outcome,
            at: Instant::now(),
        });
        self.finished_jobs.truncate(MAX_FINISHED);
    }

    pub(super) fn open_downloads(&mut self) {
        self.close_menus();
        self.downloads_open = true;
        self.unseen_failure = false;
        self.menu_anim_gen = self.menu_anim_gen.wrapping_add(1);
    }

    pub(super) fn toggle_downloads(&mut self) {
        if self.downloads_open {
            self.close_menus();
        } else {
            self.open_downloads();
        }
    }

    pub(super) fn render_downloads_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.active_jobs.len();
        let open = self.downloads_open;
        let failed = self.unseen_failure;
        let anim_gen = self.menu_anim_gen;
        div()
            .relative()
            .flex_shrink_0()
            .size(px(36.))
            .child(
                div()
                    .id("btn-downloads")
                    .size(px(36.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(c_alpha(BG_PAGE, 0.0))
                    .keyboard_focus(PRIMARY)
                    .when(open, |s| s.bg(c(BG_SURFACE_SOFT)))
                    .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .tooltip(|w, cx| {
                        Tooltip::new(format!("Downloads ({}+J)", mod_key_label())).build(w, cx)
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.toggle_downloads();
                        cx.notify();
                    }))
                    .child(svg_icon(
                        "download",
                        15.,
                        if running > 0 {
                            c(PRIMARY)
                        } else {
                            c(TEXT_MUTED)
                        },
                    ))
                    .when(running > 0, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top(px(1.))
                                .right(px(1.))
                                .min_w(px(15.))
                                .h(px(15.))
                                .px(px(3.))
                                .rounded(px(RADIUS_FULL))
                                .bg(c(PRIMARY))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(ON_PRIMARY))
                                .child(running.to_string()),
                        )
                    })
                    .when(running == 0 && failed, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top(px(6.))
                                .right(px(6.))
                                .size(px(7.))
                                .rounded(px(RADIUS_FULL))
                                .bg(c(SEMANTIC_NEGATIVE)),
                        )
                    }),
            )
            .when(open, |el| {
                el.child(
                    div().absolute().top(px(42.)).right_0().child(
                        deferred(
                            anchored()
                                .anchor(Corner::TopRight)
                                .snap_to_window_with_margin(px(12.))
                                .child(self.render_downloads_panel(cx).occlude().with_animation(
                                    ElementId::Name(format!("downloads-in-{anim_gen}").into()),
                                    motion::timed(200, motion::snappy_ease),
                                    |el, t| el.opacity(t).mt(px((1.0 - t) * -8.0)),
                                )),
                        )
                        .with_priority(20),
                    ),
                )
            })
    }

    fn render_downloads_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let nothing = self.active_jobs.is_empty() && self.finished_jobs.is_empty();
        let running: Vec<_> = self
            .active_jobs
            .iter()
            .map(|(id, job)| self.render_running_row(id, job, cx))
            .collect();
        let finished: Vec<_> = self
            .finished_jobs
            .iter()
            .enumerate()
            .map(|(index, job)| self.render_finished_row(index, job, cx))
            .collect();
        div()
            .id("downloads-panel")
            .w(px(380.))
            .rounded(px(RADIUS_MD))
            .bg(c(BG_CANVAS))
            .border_1()
            .border_color(hairline_default())
            .shadow(elevation_shadow())
            .overflow_hidden()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .h(px(46.))
                    .pl(px(16.))
                    .pr(px(8.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(hairline_soft())
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(TEXT_INK))
                            .child("Downloads"),
                    )
                    .when(!self.finished_jobs.is_empty(), |el| {
                        el.child(small_btn("downloads-clear".into(), "Clear finished").on_click(
                            cx.listener(|s, _, _, cx| {
                                s.finished_jobs.clear();
                                cx.notify();
                            }),
                        ))
                    }),
            )
            .child(if nothing {
                div()
                    .px(px(16.))
                    .py(px(24.))
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(c(TEXT_MUTED))
                    .child("Nothing here yet. Installs, updates and removals show up while they run, and stay listed until you close Shelf.")
                    .into_any_element()
            } else {
                div()
                    .id("downloads-list")
                    .max_h(px(380.))
                    .overflow_y_scroll()
                    .p(px(6.))
                    .flex()
                    .flex_col()
                    .children(running)
                    .children(finished)
                    .into_any_element()
            })
    }

    /// Icon, name and one line of text, opening the app's page when it still has one.
    fn job_row(
        &self,
        row_id: String,
        app_id: &str,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let app = self.apps.iter().find(|a| a.id == app_id);
        let row = div()
            .id(SharedString::from(row_id))
            .w_full()
            .flex_shrink_0()
            .px(px(10.))
            .py(px(9.))
            .rounded(px(RADIUS_SM))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.));
        match app {
            Some(app) => {
                let id = app.id.clone();
                row.hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.open_app_page(id.clone());
                        cx.notify();
                    }))
                    .child(render_app_icon(self, app, self.app_accent(app), 32.0))
            }
            // Removed apps have no artwork any more; a letter keeps the rows aligned.
            None => row.child(
                div()
                    .size(px(32.))
                    .flex_shrink_0()
                    .rounded(px(RADIUS_SM))
                    .bg(c(BG_SURFACE_STRONG))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(TEXT_MUTED))
                    .child(name.chars().take(1).collect::<String>().to_uppercase()),
            ),
        }
    }

    fn render_running_row(
        &self,
        id: &str,
        job: &ActiveJob,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = self.app_name(id);
        let cancelling = job.cancel.load(Ordering::Relaxed);
        let downloading = job.progress.phase == TaskPhase::Downloading;
        let detail = if cancelling {
            "Cancelling".to_string()
        } else if downloading {
            download_details(job)
        } else {
            job.progress.message.clone()
        };
        let id_cancel = id.to_string();
        self.job_row(format!("running-{id}"), id, &name, cx)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(row_title(name))
                    .child(
                        div()
                            .w_full()
                            .h(px(4.))
                            .rounded(px(RADIUS_FULL))
                            .bg(c(BG_SURFACE_STRONG))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(job.progress.fraction()))
                                    .rounded(px(RADIUS_FULL))
                                    .bg(c(PRIMARY)),
                            ),
                    )
                    .child(row_detail(detail, c(TEXT_MUTED), 1)),
            )
            .when(downloading && !cancelling, |el| {
                el.child(
                    small_btn(format!("downloads-cancel-{id}"), "Cancel").on_click(cx.listener(
                        move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.cancel_job(&id_cancel);
                            cx.notify();
                        },
                    )),
                )
            })
    }

    fn render_finished_row(
        &self,
        index: usize,
        job: &FinishedJob,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let age = format_age(job.at.elapsed());
        let (text, color) = match &job.outcome {
            JobOutcome::Installed(v) => (format!("Installed {v} · {age}"), c(TEXT_MUTED)),
            JobOutcome::Updated(v) => (format!("Updated to {v} · {age}"), c(TEXT_MUTED)),
            JobOutcome::Removed => (format!("Uninstalled · {age}"), c(TEXT_MUTED)),
            JobOutcome::Cancelled => (format!("Cancelled · {age}"), c(TEXT_MUTED)),
            JobOutcome::Failed { reason, .. } => (reason.clone(), c(SEMANTIC_NEGATIVE)),
        };
        let id = job.app_id.clone();
        let busy = self.active_jobs.contains_key(&id);
        let known = self.apps.iter().any(|a| a.id == id);
        let can_retry = matches!(
            job.outcome,
            JobOutcome::Cancelled | JobOutcome::Failed { retry: true, .. }
        );
        let can_open = matches!(
            job.outcome,
            JobOutcome::Installed(_) | JobOutcome::Updated(_)
        ) && self.state.installed.contains_key(&id);
        self.job_row(format!("finished-{index}"), &id, &job.app_name, cx)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(row_title(job.app_name.clone()))
                    .child(row_detail(text, color, 3)),
            )
            .when(can_open && !busy, |el| {
                let id = id.clone();
                el.child(
                    small_btn(format!("downloads-open-{index}"), "Open").on_click(cx.listener(
                        move |s, _, window, cx| {
                            cx.stop_propagation();
                            s.launch_app(&id, window, cx);
                            cx.notify();
                        },
                    )),
                )
            })
            .when(can_retry && known && !busy, |el| {
                el.child(
                    small_btn(format!("downloads-retry-{index}"), "Try again").on_click(
                        cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.start_install_or_update(&id);
                            cx.notify();
                        }),
                    ),
                )
            })
    }
}

fn row_title(name: String) -> Div {
    div()
        .w_full()
        .text_size(px(13.))
        .line_height(px(18.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(TEXT_INK))
        .clip_lines(1)
        .child(name)
}

fn row_detail(text: String, color: Rgba, lines: usize) -> Div {
    div()
        .w_full()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(color)
        .clip_lines(lines)
        .child(text)
}

fn small_btn(id: String, label: &'static str) -> Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .h(px(28.))
        .px(px(10.))
        .flex_shrink_0()
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(c_alpha(BG_CANVAS, 0.0))
        .keyboard_focus(PRIMARY)
        .hover(|s| s.bg(c(BG_SURFACE_STRONG)))
        .cursor_pointer()
        .flex()
        .items_center()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_INK))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::{SpeedMeter, StepState, format_age, format_seconds_left, install_steps};
    use shelf::core::model::{TaskPhase, TaskProgress};
    use std::time::{Duration, Instant};

    fn progress(done: u64, total: Option<u64>) -> TaskProgress {
        TaskProgress {
            phase: TaskPhase::Downloading,
            bytes_done: done,
            bytes_total: total,
            message: String::new(),
        }
    }

    #[test]
    fn speed_uses_recent_samples_and_stays_quiet_until_it_knows() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut meter = SpeedMeter::default();
        assert_eq!(meter.bytes_per_second(), None);
        meter.record(at(0), 0);
        meter.record(at(100), 5_000);
        assert_eq!(meter.bytes_per_second(), None);
        meter.record(at(1000), 1_000_000);
        assert_eq!(meter.bytes_per_second(), Some(1_000_000.0));
        assert_eq!(
            meter.seconds_left(&progress(1_000_000, Some(3_500_000))),
            Some(3)
        );
        assert_eq!(meter.seconds_left(&progress(1_000_000, None)), None);

        // The slow start has left the window; only the fast stretch counts.
        meter.record(at(10_000), 2_000_000);
        meter.record(at(11_000), 6_000_000);
        assert_eq!(meter.bytes_per_second(), Some(4_000_000.0));
    }

    #[test]
    fn time_left_reads_naturally() {
        assert_eq!(format_seconds_left(1), "1 s left");
        assert_eq!(format_seconds_left(61), "2 min left");
        assert_eq!(format_seconds_left(9_000), "over an hour left");
        assert_eq!(format_age(Duration::from_secs(59)), "just now");
        assert_eq!(format_age(Duration::from_secs(61)), "1 min ago");
        assert_eq!(format_age(Duration::from_secs(7_300)), "2 h ago");
    }

    #[test]
    fn checking_step_only_appears_with_a_checksum() {
        let labels = |phase, sum| -> Vec<_> { install_steps(phase, sum) };
        assert_eq!(
            labels(TaskPhase::Extracting, true),
            vec![
                ("Download", StepState::Done),
                ("Check", StepState::Done),
                ("Install", StepState::Running)
            ]
        );
        assert_eq!(
            labels(TaskPhase::Downloading, false),
            vec![
                ("Download", StepState::Running),
                ("Install", StepState::Waiting)
            ]
        );
    }
}
