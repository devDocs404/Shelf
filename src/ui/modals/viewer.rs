//! Full-size screenshot viewer.

use crate::ui::{
    app::{ModalState, ShelfApp},
    motion,
    theme::{ART_INK, KeyboardFocus as _, RADIUS_FULL, RADIUS_SM, c_alpha_hex, svg_icon},
};
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;

impl ShelfApp {
    /// Moves the open viewer by `step` pictures, stopping at either end.
    pub(in crate::ui) fn step_screenshot(&mut self, step: isize) -> bool {
        let ModalState::Screenshot { app_id, index } = &mut self.modal else {
            return false;
        };
        let count = self
            .screenshots
            .get(app_id)
            .map_or(0, |gallery| gallery.ready().len());
        *index = index
            .saturating_add_signed(step)
            .min(count.saturating_sub(1));
        true
    }
}

pub(super) fn render_screenshot_viewer(
    app: &ShelfApp,
    app_id: &str,
    index: usize,
    window: &Window,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    let ready = app
        .screenshots
        .get(app_id)
        .map(|gallery| gallery.ready())
        .unwrap_or_default();
    let Some(shot) = ready.get(index) else {
        return div().into_any_element();
    };
    let viewport = window.viewport_size();
    let room_w = (f32::from(viewport.width) - 160.0).max(200.0);
    let room_h = (f32::from(viewport.height) - 130.0).max(160.0);
    // Never enlarged past its own pixels: a blown-up screenshot only looks blurry.
    let scale = (room_w / shot.width.max(1) as f32)
        .min(room_h / shot.height.max(1) as f32)
        .min(1.0);
    let caption = if ready.len() > 1 {
        let place = format!("{} of {}", index + 1, ready.len());
        if shot.caption.is_empty() {
            place
        } else {
            format!("{}  ·  {place}", shot.caption)
        }
    } else {
        shot.caption.clone()
    };

    div()
        .when_some(app.page_images.as_ref(), |el, (_, images)| {
            el.image_cache(images.clone())
        })
        .id("shot-viewer")
        .absolute()
        .inset_0()
        .occlude()
        .bg(c_alpha_hex(ART_INK, 0.92))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(16.))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, window, cx| {
                s.close_modal(window, cx);
                cx.notify();
            }),
        )
        .child(
            div()
                .id("shot-image")
                .w(px(shot.width as f32 * scale))
                .h(px(shot.height as f32 * scale))
                .rounded(px(RADIUS_SM))
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    img(shot.path.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                ),
        )
        .when(!caption.is_empty(), |el| {
            el.child(
                div()
                    .max_w(px(room_w))
                    .text_size(px(13.))
                    .text_color(rgb(0xFFFFFF))
                    .child(caption),
            )
        })
        .child(
            div()
                .absolute()
                .top(px(16.))
                .right(px(16.))
                .child(viewer_btn(
                    "shot-close",
                    "x",
                    "Close (Esc)",
                    |s, window, cx| {
                        s.close_modal(window, cx);
                    },
                    cx,
                )),
        )
        .when(index > 0, |el| {
            el.child(div().absolute().left(px(20.)).child(viewer_btn(
                "shot-prev",
                "chevron-left",
                "Previous (Left)",
                |s, _, _| {
                    s.step_screenshot(-1);
                },
                cx,
            )))
        })
        .when(index + 1 < ready.len(), |el| {
            el.child(div().absolute().right(px(20.)).child(viewer_btn(
                "shot-next",
                "chevron-right",
                "Next (Right)",
                |s, _, _| {
                    s.step_screenshot(1);
                },
                cx,
            )))
        })
        .with_animation(
            ElementId::Name(format!("shot-viewer-in-{}", app.modal_anim_gen).into()),
            motion::timed(180, motion::smooth_step),
            |el, t| el.opacity(t),
        )
        .into_any_element()
}

fn viewer_btn(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    act: fn(&mut ShelfApp, &mut Window, &mut Context<ShelfApp>),
    cx: &mut Context<ShelfApp>,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(44.))
        .rounded(px(RADIUS_FULL))
        .border_2()
        .border_color(c_alpha_hex(0xFFFFFF, 0.0))
        .keyboard_focus(crate::ui::theme::PRIMARY)
        .bg(c_alpha_hex(0xFFFFFF, 0.14))
        .hover(|s| s.bg(c_alpha_hex(0xFFFFFF, 0.28)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |s, _, window, cx| {
            act(s, window, cx);
            cx.notify();
        }))
        .child(svg_icon(icon, 18., rgb(0xFFFFFF)))
}
