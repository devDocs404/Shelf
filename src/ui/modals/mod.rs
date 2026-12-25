mod add_app;
mod help;
mod settings;
mod takedown;
mod viewer;

pub use help::EXAMPLE_SHELF_MANIFEST_JSON;

use super::{
    app::{ModalState, ShelfApp},
    motion,
    theme::{
        BG_CANVAS, BG_SURFACE_SOFT, BG_SURFACE_STRONG, BORDER_STRONG, FONT_MONO, INK_BTN_BG,
        KeyboardFocus as _, ON_NEGATIVE, ON_PRIMARY, ON_UPDATE, PRIMARY, PRIMARY_ACTIVE,
        PRIMARY_DISABLED, RADIUS_FULL, RADIUS_LG, RADIUS_SM, SEMANTIC_NEGATIVE,
        SEMANTIC_NEGATIVE_HOVER, TEXT_INK, TEXT_MUTED, UPDATE_FILL, UPDATE_FILL_HOVER, c, c_alpha,
        elevation_shadow, hairline_default, hairline_soft, overlay_backdrop, svg_icon,
    },
};
use gpui::{prelude::*, *};
use gpui_component::{
    input::{Input, InputState},
    tooltip::Tooltip,
};
use shelf::core::model::format_bytes;

pub fn render_modal(
    app: &ShelfApp,
    window: &mut Window,
    cx: &mut Context<ShelfApp>,
) -> Option<AnyElement> {
    match &app.modal {
        ModalState::None => None,
        ModalState::AddApp(draft) => Some(add_app::render_add_app_modal(app, draft, window, cx)),
        ModalState::Settings(draft) => {
            Some(settings::render_settings_modal(app, draft, window, cx))
        }
        ModalState::Help(state) => Some(help::render_help_modal(app, *state, cx)),
        ModalState::Takedown(draft) => {
            Some(takedown::render_takedown_modal(app, draft, window, cx))
        }
        ModalState::ConfirmUninstall(id) => Some(render_confirm_uninstall_modal(app, id, cx)),
        ModalState::ConfirmRemovePersonal(id) => {
            Some(render_confirm_remove_personal_modal(app, id, cx))
        }
        ModalState::CommandMenu(menu) => Some(app.render_command_menu(menu, window, cx)),
        ModalState::Screenshot { app_id, index } => Some(viewer::render_screenshot_viewer(
            app, app_id, *index, window, cx,
        )),
    }
}

fn render_confirm_remove_personal_modal(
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
    let id_remove_only = app_id.to_string();
    let id_uninstall_remove = app_id.to_string();
    let is_installed = inst.is_some();

    let body_text = if is_installed {
        format!(
            "{name}{size_text} is currently installed. Uninstall its files too, or remove it from My Apps only."
        )
    } else {
        format!("Remove {name} from My Apps on this device. Community apps are unaffected.")
    };

    let dialog = div()
        .id("remove-personal-dialog")
        .w(px(460.))
        .max_w_full()
        .p(px(24.))
        .rounded(px(RADIUS_LG))
        .bg(c(BG_CANVAS))
        .border_1()
        .border_color(hairline_default())
        .shadow(elevation_shadow())
        .flex()
        .flex_col()
        .gap(px(16.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(modal_header(
            format!("Remove {name}"),
            "close-remove-personal",
            cx,
        ))
        .child(
            div()
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(c(TEXT_MUTED))
                .child(body_text),
        )
        .when(!path_text.is_empty(), |el| {
            el.child(
                div()
                    .p(px(12.))
                    .rounded(px(RADIUS_SM))
                    .bg(c(BG_SURFACE_SOFT))
                    .border_1()
                    .border_color(hairline_soft())
                    .font_family(FONT_MONO)
                    .text_size(px(12.))
                    .text_color(c(TEXT_MUTED))
                    .child(path_text),
            )
        })
        .child(
            div()
                .pt(px(4.))
                .flex()
                .flex_row()
                .justify_end()
                .gap(px(8.))
                .child(secondary_btn(
                    "remove-personal-cancel",
                    "Cancel",
                    cx.listener(|s, _, window, cx| {
                        s.modal = ModalState::None;
                        window.focus(&s.focus_handle);
                        cx.notify();
                    }),
                ))
                .when(is_installed, |el| {
                    el.child(secondary_btn(
                        "remove-personal-list-only",
                        "Remove from list",
                        cx.listener(move |s, _, window, cx| {
                            s.modal = ModalState::None;
                            window.focus(&s.focus_handle);
                            s.remove_personal_app_only(&id_remove_only);
                            cx.notify();
                        }),
                    ))
                    .child(danger_btn(
                        "remove-personal-uninstall",
                        "Uninstall & remove",
                        cx.listener(move |s, _, window, cx| {
                            s.modal = ModalState::None;
                            window.focus(&s.focus_handle);
                            s.uninstall_and_remove_personal_app(&id_uninstall_remove);
                            cx.notify();
                        }),
                    ))
                })
                .when(!is_installed, |el| {
                    let id_rm = app_id.to_string();
                    el.child(danger_btn(
                        "remove-personal-confirm",
                        "Remove",
                        cx.listener(move |s, _, window, cx| {
                            s.modal = ModalState::None;
                            window.focus(&s.focus_handle);
                            s.remove_personal_app_only(&id_rm);
                            cx.notify();
                        }),
                    ))
                }),
        );

    wrap_centered_modal("remove-personal", app_state.modal_anim_gen, dialog, cx)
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
        .w(px(440.))
        .max_w_full()
        .p(px(24.))
        .rounded(px(RADIUS_LG))
        .bg(c(BG_CANVAS))
        .border_1()
        .border_color(hairline_default())
        .shadow(elevation_shadow())
        .flex()
        .flex_col()
        .gap(px(16.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(modal_header(
            format!("Uninstall {name}"),
            "close-uninst",
            cx,
        ))
        .child(
            div()
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(c(TEXT_MUTED))
                .child(format!(
                    "Remove {name}{size_text} and its Shelf shortcuts from this device."
                )),
        )
        .when(!path_text.is_empty(), |el| {
            el.child(
                div()
                    .p(px(12.))
                    .rounded(px(RADIUS_SM))
                    .bg(c(BG_SURFACE_SOFT))
                    .border_1()
                    .border_color(hairline_soft())
                    .font_family(FONT_MONO)
                    .text_size(px(12.))
                    .text_color(c(TEXT_MUTED))
                    .child(path_text),
            )
        })
        .child(
            div()
                .pt(px(4.))
                .flex()
                .flex_row()
                .justify_end()
                .gap(px(8.))
                .child(secondary_btn(
                    "uninst-cancel",
                    "Cancel",
                    cx.listener(|s, _, window, cx| {
                        s.modal = ModalState::None;
                        window.focus(&s.focus_handle);
                        cx.notify();
                    }),
                ))
                .child(danger_btn(
                    "uninst-confirm",
                    "Uninstall",
                    cx.listener(move |s, _, window, cx| {
                        s.modal = ModalState::None;
                        window.focus(&s.focus_handle);
                        s.start_uninstall(&id_confirm);
                        cx.notify();
                    }),
                )),
        );

    wrap_centered_modal("uninstall", app_state.modal_anim_gen, dialog, cx)
}

pub(super) fn wrap_centered_modal<E: IntoElement + Styled + 'static>(
    name: &'static str,
    modal_anim_gen: u64,
    dialog: E,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    let scrim_target = overlay_backdrop();
    let scrim_start = rgba(0x00000000);
    let animated_dialog = div()
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .child(dialog)
        .with_animation(
            ElementId::Name(format!("modal-dialog-{name}-{modal_anim_gen}").into()),
            motion::timed(320, motion::apple_ease),
            |el, t| el.opacity(t).mt(px((1.0 - t) * 18.0)),
        );

    div()
        .id(SharedString::from(format!("modal-backdrop-{name}")))
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, window, cx| {
                s.close_modal(window, cx);
                cx.notify();
            }),
        )
        .child(animated_dialog)
        .with_animation(
            ElementId::Name(format!("modal-scrim-{name}-{modal_anim_gen}").into()),
            motion::timed(220, motion::smooth_step),
            move |el, t| el.bg(motion::lerp_color(scrim_start, scrim_target, t)),
        )
        .into_any_element()
}

/// Middle section of a dialog: shrinks and scrolls so the header and footer always stay on screen.
pub(super) fn scroll_body(id: &'static str, body: AnyElement) -> impl IntoElement {
    div().id(id).min_h_0().overflow_y_scroll().child(body)
}

pub(super) fn helper_caption(text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(c(TEXT_MUTED))
        .child(text)
}

pub(super) fn toggle_row_with_hint(
    id: &'static str,
    label: &'static str,
    hint: &'static str,
    checked: bool,
    is_recently_toggled: bool,
    switch_anim_gen: u64,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let target_x = if checked { 23.0f32 } else { 3.0f32 };
    let from_x = if checked { 3.0f32 } else { 23.0f32 };
    let bg_off = hairline_default();
    let bg_on = c(INK_BTN_BG);

    let knob_base = div()
        .absolute()
        .top(px(3.))
        .size(px(18.))
        .rounded(px(RADIUS_FULL))
        .bg(c(BG_CANVAS))
        .shadow(elevation_shadow());

    let animate = is_recently_toggled && switch_anim_gen > 0;
    let knob: AnyElement = if animate {
        knob_base
            .with_animation(
                ElementId::Name(format!("switch-knob-{id}-{switch_anim_gen}").into()),
                motion::timed(220, motion::snappy_ease),
                move |el, t| el.left(px(motion::lerp(from_x, target_x, t))),
            )
            .into_any_element()
    } else {
        knob_base.left(px(target_x)).into_any_element()
    };

    let track_base = div()
        .flex_shrink_0()
        .relative()
        .w(px(44.))
        .h(px(24.))
        .rounded(px(RADIUS_FULL))
        .child(knob);

    let track: AnyElement = if animate {
        let a = if checked { bg_off } else { bg_on };
        let b = if checked { bg_on } else { bg_off };
        track_base
            .with_animation(
                ElementId::Name(format!("switch-track-{id}-{switch_anim_gen}").into()),
                motion::timed(220, motion::snappy_ease),
                move |el, t| el.bg(motion::lerp_color(a, b, t)),
            )
            .into_any_element()
    } else {
        track_base
            .bg(if checked { bg_on } else { bg_off })
            .into_any_element()
    };

    div()
        .id(id)
        .py(px(4.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_INK))
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(c(TEXT_MUTED))
                        .child(hint),
                ),
        )
        .child(track)
}

pub(super) fn modal_header(
    title: impl Into<SharedString>,
    close_id: &'static str,
    cx: &mut Context<ShelfApp>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .text_size(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(TEXT_INK))
                .child(title.into()),
        )
        .child(close_modal_btn(close_id, cx))
}

pub(super) fn close_modal_btn(id: &'static str, cx: &mut Context<ShelfApp>) -> impl IntoElement {
    div()
        .id(id)
        .size(px(32.))
        .flex_shrink_0()
        .border_1()
        .border_color(c_alpha(BG_CANVAS, 0.0))
        .keyboard_focus(PRIMARY)
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_SM))
        .hover(|s| s.bg(c(BG_SURFACE_STRONG)))
        .cursor_pointer()
        .tooltip(|w, cx| Tooltip::new("Close (Esc)").build(w, cx))
        .on_click(cx.listener(|s, _, window, cx| {
            s.close_modal(window, cx);
            cx.notify();
        }))
        .child(svg_icon("x", 16., c(TEXT_INK)))
}

pub(super) fn field_label(label: &'static str) -> impl IntoElement {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_INK))
        .child(label)
}

pub(super) fn input_box(state: &Entity<InputState>, focused: bool) -> Div {
    div()
        .h(px(44.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded(px(RADIUS_SM))
        .bg(c(BG_CANVAS))
        .border_1()
        .border_color(if focused {
            c(PRIMARY)
        } else {
            hairline_default()
        })
        .child(
            div().w_full().min_w_0().child(
                Input::new(state)
                    .bordered(false)
                    .focus_bordered(false)
                    .appearance(false),
            ),
        )
}

pub(in crate::ui) fn meta_kv(k: &'static str, v: String, val_color: Rgba) -> impl IntoElement {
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

pub(in crate::ui) fn primary_btn(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    primary_btn_stateful(id, label, false, on_click)
}

pub(super) fn primary_btn_stateful(
    id: &'static str,
    label: &'static str,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let base = div()
        .id(id)
        .h(px(40.))
        .px(px(20.))
        .rounded(px(RADIUS_SM))
        .bg(if disabled {
            c(PRIMARY_DISABLED)
        } else {
            c(PRIMARY)
        })
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(ON_PRIMARY))
        .child(label);
    if disabled {
        base.cursor_default()
    } else {
        base.border_2()
            .border_color(c(PRIMARY))
            .keyboard_focus(TEXT_INK)
            .hover(|s| s.bg(c(PRIMARY_ACTIVE)))
            .cursor_pointer()
            .on_click(on_click)
    }
}

/// Amber button for installing a waiting update.
pub(in crate::ui) fn update_btn(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(40.))
        .px(px(20.))
        .rounded(px(RADIUS_SM))
        .bg(rgb(UPDATE_FILL))
        .border_2()
        .border_color(rgb(UPDATE_FILL))
        .keyboard_focus(TEXT_INK)
        .hover(|s| s.bg(rgb(UPDATE_FILL_HOVER)))
        .cursor_pointer()
        .flex()
        .items_center()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(ON_UPDATE))
        .on_click(on_click)
        .child(label)
}

pub(in crate::ui) fn secondary_btn(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    secondary_btn_stateful(id, label, false, on_click)
}

pub(super) fn secondary_btn_stateful(
    id: &'static str,
    label: &'static str,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let base = div()
        .id(id)
        .h(px(40.))
        .px(px(18.))
        .rounded(px(RADIUS_SM))
        .bg(c(BG_CANVAS))
        .border_1()
        .border_color(hairline_default())
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_INK))
        .child(label);
    if disabled {
        base.opacity(0.45).cursor_default()
    } else {
        base.keyboard_focus(PRIMARY)
            .hover(|s| s.bg(c(BG_SURFACE_SOFT)).border_color(c(BORDER_STRONG)))
            .cursor_pointer()
            .on_click(on_click)
    }
}

pub(super) fn danger_btn(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(40.))
        .px(px(20.))
        .rounded(px(RADIUS_SM))
        .bg(c(SEMANTIC_NEGATIVE))
        .border_2()
        .border_color(c(SEMANTIC_NEGATIVE))
        .keyboard_focus(TEXT_INK)
        .hover(|s| s.bg(c(SEMANTIC_NEGATIVE_HOVER)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(ON_NEGATIVE))
        .on_click(on_click)
        .child(label)
}
