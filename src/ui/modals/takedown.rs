use super::{
    add_app::smooth_progress_card, close_modal_btn, field_label, helper_caption, input_box,
    primary_btn_stateful, secondary_btn, wrap_centered_modal,
};
use crate::ui::{
    app::{ModalState, ShelfApp, TakedownDraft},
    theme::{
        BG_CANVAS, BG_SURFACE_SOFT, FONT_MONO, INK_BTN_BG, INK_BTN_TEXT, PRIMARY, RADIUS_FULL,
        RADIUS_LG, RADIUS_MD, RADIUS_SM, SEMANTIC_NEGATIVE, TEXT_INK, TEXT_MUTED, c, c_alpha,
        elevation_shadow, hairline_default, hairline_soft, svg_icon,
    },
};
use gpui::{prelude::*, *};
use shelf::{core::github::GITHUB_CREATE_TOKEN_URL, platform};

const REQUESTER_ROLES: &[&str] = &["Community member", "Publisher / Repository owner"];
const TAKEDOWN_REASONS: &[&str] = &[
    "Publisher withdrawal",
    "Security / Malware",
    "Unmaintained / Broken",
    "Copyright / License",
];

pub(super) fn render_takedown_modal(
    app_state: &ShelfApp,
    draft: &TakedownDraft,
    window: &mut Window,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    let has_token = app_state
        .config
        .github_token
        .as_deref()
        .is_some_and(|t| !t.trim().is_empty());
    let show_token_editor = draft.show_inline_token_editor;
    let submitting = draft.submitting;
    let inline_token_non_empty = !draft.inline_token_input.read(cx).value().trim().is_empty();
    let details_non_empty = !draft.details_input.read(cx).value().trim().is_empty();

    let details_focused = draft
        .details_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let inline_token_focused = draft
        .inline_token_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);

    let can_submit = has_token && !show_token_editor && !submitting && details_non_empty;
    let footer_hint = if !has_token || show_token_editor {
        None
    } else if submitting {
        Some("Submitting...")
    } else if !details_non_empty {
        Some("Supporting details are required")
    } else {
        None
    };

    let repo_url = format!("https://github.com/{}", draft.repo);
    let repo_url_click = repo_url.clone();

    let body = if !has_token || show_token_editor {
        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .p(px(18.))
                    .rounded(px(RADIUS_MD))
                    .bg(c(BG_SURFACE_SOFT))
                    .border_1()
                    .border_color(hairline_soft())
                    .flex()
                    .flex_col()
                    .gap(px(12.))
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
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(svg_icon("shield", 16., c(TEXT_INK)))
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(TEXT_INK))
                                            .child(if has_token {
                                                "Update GitHub token"
                                            } else {
                                                "Connect GitHub (one-time)"
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .id("td-create-token-link")
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(PRIMARY))
                                    .hover(|s| s.underline())
                                    .cursor_pointer()
                                    .on_click(|_, _, _| {
                                        let _ = platform::open_url(GITHUB_CREATE_TOKEN_URL);
                                    })
                                    .child("Create token on GitHub")
                                    .child(svg_icon("external-link", 12., c(PRIMARY))),
                            ),
                    )
                    .child(helper_caption(
                        "GitHub requires a classic token with 'public_repo' checked to submit takedown issues from Shelf. Saved encrypted on this PC.",
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                input_box(&draft.inline_token_input, inline_token_focused).flex_1(),
                            )
                            .child(primary_btn_stateful(
                                "td-save-token",
                                "Save token",
                                !inline_token_non_empty,
                                cx.listener(|s, _, window, cx| {
                                    s.save_inline_github_token(window, cx);
                                }),
                            )),
                    )
                    .when(has_token, |el| {
                        el.child(
                            div().flex().justify_end().child(
                                div()
                                    .id("td-cancel-token-edit")
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_MUTED))
                                    .hover(|s| s.text_color(c(TEXT_INK)).underline())
                                    .cursor_pointer()
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        if let ModalState::Takedown(d) = &mut s.modal {
                                            d.show_inline_token_editor = false;
                                        }
                                        cx.notify();
                                    }))
                                    .child("Back to takedown form"),
                            ),
                        )
                    }),
            )
            .when_some(draft.error.as_ref(), |el, err| {
                el.child(
                    div()
                        .p(px(12.))
                        .rounded(px(RADIUS_SM))
                        .bg(c_alpha(SEMANTIC_NEGATIVE, 0.08))
                        .border_1()
                        .border_color(c_alpha(SEMANTIC_NEGATIVE, 0.25))
                        .text_size(px(13.))
                        .text_color(c(SEMANTIC_NEGATIVE))
                        .child(err.clone()),
                )
            })
            .into_any_element()
    } else {
        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                // Compact target app strip
                div()
                    .p(px(12.))
                    .rounded(px(RADIUS_SM))
                    .bg(c(BG_SURFACE_SOFT))
                    .border_1()
                    .border_color(hairline_soft())
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(TEXT_INK))
                                    .truncate()
                                    .child(draft.app_name.clone()),
                            )
                            .child(
                                div()
                                    .px(px(7.))
                                    .py(px(1.))
                                    .rounded(px(RADIUS_FULL))
                                    .bg(c(BG_CANVAS))
                                    .border_1()
                                    .border_color(hairline_default())
                                    .font_family(FONT_MONO)
                                    .text_size(px(11.))
                                    .text_color(c(TEXT_MUTED))
                                    .child(draft.app_id.clone()),
                            ),
                    )
                    .child(
                        div()
                            .id("td-open-repo")
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.))
                            .font_family(FONT_MONO)
                            .text_size(px(11.))
                            .text_color(c(TEXT_MUTED))
                            .hover(|s| s.text_color(c(TEXT_INK)).underline())
                            .cursor_pointer()
                            .on_click(move |_, _, _| {
                                let _ = platform::open_url(&repo_url_click);
                            })
                            .child(draft.repo.clone())
                            .child(svg_icon("external-link", 11., c(TEXT_MUTED))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(field_label("Requester role"))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(8.))
                            .children(REQUESTER_ROLES.iter().map(|&role| {
                                let active = draft.requester_role == role;
                                choice_pill(
                                    SharedString::from(format!("td-role-{role}")),
                                    role,
                                    active,
                                    cx.listener(move |s, _, _, cx| {
                                        if let ModalState::Takedown(d) = &mut s.modal {
                                            d.requester_role = role;
                                        }
                                        cx.notify();
                                    }),
                                )
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(field_label("Reason for takedown"))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(8.))
                            .children(TAKEDOWN_REASONS.iter().map(|&reason| {
                                let active = draft.reason == reason;
                                choice_pill(
                                    SharedString::from(format!("td-reason-{reason}")),
                                    reason,
                                    active,
                                    cx.listener(move |s, _, _, cx| {
                                        if let ModalState::Takedown(d) = &mut s.modal {
                                            d.reason = reason;
                                        }
                                        cx.notify();
                                    }),
                                )
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(field_label("Supporting details"))
                    .child(input_box(&draft.details_input, details_focused)),
            )
            .when_some(draft.error.as_ref(), |el, err| {
                el.child(
                    div()
                        .p(px(12.))
                        .rounded(px(RADIUS_SM))
                        .bg(c_alpha(SEMANTIC_NEGATIVE, 0.08))
                        .border_1()
                        .border_color(c_alpha(SEMANTIC_NEGATIVE, 0.25))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(c(SEMANTIC_NEGATIVE))
                                .child(err.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(14.))
                                .child(
                                    div()
                                        .id("td-err-create-token")
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.))
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(TEXT_INK))
                                        .hover(|s| s.underline())
                                        .cursor_pointer()
                                        .on_click(|_, _, _| {
                                            let _ = platform::open_url(GITHUB_CREATE_TOKEN_URL);
                                        })
                                        .child("Create new token")
                                        .child(svg_icon("external-link", 11., c(TEXT_INK))),
                                )
                                .child(
                                    div()
                                        .id("td-err-update-token")
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(PRIMARY))
                                        .hover(|s| s.underline())
                                        .cursor_pointer()
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            if let ModalState::Takedown(d) = &mut s.modal {
                                                d.show_inline_token_editor = true;
                                            }
                                            cx.notify();
                                        }))
                                        .child("Update token here"),
                                ),
                        ),
                )
            })
            .when(submitting, |el| {
                el.child(smooth_progress_card(
                    "submit-takedown-sweep",
                    "Submitting takedown to GitHub...",
                    None,
                ))
            })
            .into_any_element()
    };

    let dialog = div()
        .id("takedown-dialog")
        .w(px(560.))
        .max_w_full()
        .rounded(px(RADIUS_LG))
        .bg(c(BG_CANVAS))
        .border_1()
        .border_color(hairline_default())
        .shadow(elevation_shadow())
        .flex()
        .flex_col()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .px(px(24.))
                .pt(px(20.))
                .pb(px(16.))
                .border_b_1()
                .border_color(hairline_soft())
                .flex()
                .flex_row()
                .items_start()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(20.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT_INK))
                                .child("Request takedown"),
                        )
                        .child(helper_caption(
                            "Submit a removal request for the shared Community catalog.",
                        )),
                )
                .child(close_modal_btn("close-takedown", cx)),
        )
        .child(body)
        .child(
            div()
                .h(px(64.))
                .flex_shrink_0()
                .px(px(24.))
                .border_t_1()
                .border_color(hairline_soft())
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(c(TEXT_MUTED))
                        .truncate()
                        .child(footer_hint.unwrap_or("")),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(secondary_btn(
                            "takedown-cancel",
                            "Cancel",
                            cx.listener(|s, _, window, cx| {
                                s.close_modal(window, cx);
                                cx.notify();
                            }),
                        ))
                        .child(primary_btn_stateful(
                            "takedown-submit",
                            if submitting {
                                "Submitting..."
                            } else {
                                "Submit takedown"
                            },
                            !can_submit,
                            cx.listener(|s, _, _, cx| {
                                s.trigger_in_app_takedown(cx);
                            }),
                        )),
                ),
        );

    wrap_centered_modal("takedown", dialog, cx)
}

fn choice_pill(
    id: SharedString,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(32.))
        .px(px(12.))
        .rounded(px(RADIUS_FULL))
        .bg(if active {
            c(INK_BTN_BG)
        } else {
            c(BG_SURFACE_SOFT)
        })
        .border_1()
        .border_color(if active {
            c(INK_BTN_BG)
        } else {
            hairline_default()
        })
        .flex()
        .items_center()
        .text_size(px(12.))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if active {
            c(INK_BTN_TEXT)
        } else {
            c(TEXT_INK)
        })
        .when(!active, |s| s.hover(|h| h.border_color(c(TEXT_INK))))
        .cursor_pointer()
        .on_click(on_click)
        .child(label)
}
