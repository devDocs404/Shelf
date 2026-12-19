mod add_app;
mod details;
mod settings;

use super::{
    app::{ModalState, ShelfApp},
    theme::{
        ACCENT_STEEL, BG_CARD, BG_DEEPEST, BG_RAISED, BG_RAISED_ACTIVE, BG_RAISED_HOVER, FONT_MONO,
        PRIMARY_BTN_ACTIVE, PRIMARY_BTN_BG, PRIMARY_BTN_HOVER, PRIMARY_BTN_TEXT, SEMANTIC_NEGATIVE,
        TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, c, c_alpha, floating_shadow, hairline_default,
        hairline_hover, keycap, overlay_backdrop, svg_icon, top_highlight_shadow,
    },
};
use gpui::{prelude::*, *};
use gpui_component::input::{Input, InputState};
use shelf::core::model::format_bytes;

pub fn render_modal(
    app: &ShelfApp,
    _window: &mut Window,
    cx: &mut Context<ShelfApp>,
) -> Option<AnyElement> {
    match &app.modal {
        ModalState::None => None,
        ModalState::Details(id) => Some(details::render_details_drawer(app, id, cx)),
        ModalState::AddApp(draft) => Some(add_app::render_add_app_modal(draft, cx)),
        ModalState::Settings(draft) => Some(settings::render_settings_modal(app, draft, cx)),
        ModalState::ConfirmUninstall(id) => Some(render_confirm_uninstall_modal(app, id, cx)),
        ModalState::ConfirmRemovePersonal(id) => {
            Some(render_confirm_remove_personal_modal(app, id, cx))
        }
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
        .rounded(px(16.))
        .bg(c(BG_CARD))
        .border_1()
        .border_color(hairline_default())
        .shadow(floating_shadow())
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
                .text_size(px(13.))
                .text_color(c(TEXT_SECONDARY))
                .child(body_text),
        )
        .when(!path_text.is_empty(), |el| {
            el.child(
                div()
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(c(BG_DEEPEST))
                    .border_1()
                    .border_color(hairline_default())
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
                    "remove-personal-cancel",
                    "Cancel",
                    cx.listener(|s, _, _, cx| {
                        s.modal = ModalState::None;
                        cx.notify();
                    }),
                ))
                .when(is_installed, |el| {
                    el.child(secondary_btn(
                        "remove-personal-list-only",
                        "Remove from list only",
                        cx.listener(move |s, _, _, cx| {
                            s.modal = ModalState::None;
                            s.remove_personal_app_only(&id_remove_only);
                            cx.notify();
                        }),
                    ))
                    .child(danger_btn(
                        "remove-personal-uninstall",
                        "Uninstall & remove",
                        cx.listener(move |s, _, _, cx| {
                            s.modal = ModalState::None;
                            s.uninstall_and_remove_personal_app(&id_uninstall_remove);
                            cx.notify();
                        }),
                    ))
                })
                .when(!is_installed, |el| {
                    let id_rm = app_id.to_string();
                    el.child(danger_btn(
                        "remove-personal-confirm",
                        "Remove from My Apps",
                        cx.listener(move |s, _, _, cx| {
                            s.modal = ModalState::None;
                            s.remove_personal_app_only(&id_rm);
                            cx.notify();
                        }),
                    ))
                }),
        );

    wrap_centered_modal("remove-personal", dialog, cx)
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
        .child(modal_header(
            format!("Uninstall {name}"),
            "close-uninst",
            cx,
        ))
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
                    .border_color(hairline_default())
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

pub(super) fn wrap_centered_modal<E: IntoElement + Styled + 'static>(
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
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, _, cx| {
                s.modal = ModalState::None;
                cx.notify();
            }),
        )
        .child(dialog)
        .into_any_element()
}

pub(super) fn helper_caption(text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(12.))
        .text_color(c(TEXT_MUTED))
        .child(text)
}

pub(super) fn toggle_row_with_hint(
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
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(c(TEXT_PRIMARY))
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(TEXT_MUTED))
                        .child(hint),
                ),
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
                .child(div().size(px(14.)).rounded(px(99.)).bg(if checked {
                    c(ACCENT_STEEL)
                } else {
                    c(TEXT_MUTED)
                })),
        )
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

pub(super) fn close_modal_btn(id: &'static str, cx: &mut Context<ShelfApp>) -> impl IntoElement {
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

pub(super) fn field_label(label: &'static str) -> impl IntoElement {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_SECONDARY))
        .child(label)
}

pub(super) fn input_box(state: &Entity<InputState>) -> Div {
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

pub(super) fn meta_kv(k: &'static str, v: String, val_color: Rgba) -> impl IntoElement {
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

pub(super) fn primary_btn(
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
        .h(px(36.))
        .px(px(16.))
        .rounded(px(8.))
        .bg(c(PRIMARY_BTN_BG))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(PRIMARY_BTN_TEXT))
        .child(label);
    if disabled {
        base.opacity(0.45).cursor_default()
    } else {
        base.hover(|s| s.bg(c(PRIMARY_BTN_HOVER)))
            .active(|s| s.bg(c(PRIMARY_BTN_ACTIVE)))
            .cursor_pointer()
            .on_click(on_click)
    }
}

pub(super) fn secondary_btn(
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
        .h(px(36.))
        .px(px(16.))
        .rounded(px(8.))
        .bg(c(BG_RAISED))
        .border_1()
        .border_color(hairline_default())
        .shadow(top_highlight_shadow())
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_PRIMARY))
        .child(label);
    if disabled {
        base.opacity(0.45).cursor_default()
    } else {
        base.hover(|s| s.bg(c(BG_RAISED_HOVER)).border_color(hairline_hover()))
            .active(|s| s.bg(c(BG_RAISED_ACTIVE)))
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
