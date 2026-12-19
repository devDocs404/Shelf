use super::{
    field_label, input_box, meta_kv, modal_header, primary_btn, secondary_btn, wrap_centered_modal,
};
use crate::ui::{
    app::{AddAppDraft, ModalState, ShelfApp, WorkerEvent},
    theme::{
        BG_CARD, BG_DEEPEST, SEMANTIC_NEGATIVE, SEMANTIC_POSITIVE, TEXT_MUTED, TEXT_PRIMARY,
        TEXT_SECONDARY, c, c_alpha, floating_shadow, hairline_default, parse_hex_rgb,
    },
};
use gpui::{prelude::*, *};
use shelf::core::{
    github,
    model::{format_bytes, format_compact_count},
    storage,
};

const ACCENT_PALETTE: &[&str] = &[
    "#58A6FF", "#38BDF8", "#4CC38A", "#F59E0B", "#A78BFA", "#F472B6", "#E5484D",
];

pub(super) fn render_add_app_modal(draft: &AddAppDraft, cx: &mut Context<ShelfApp>) -> AnyElement {
    let probing = draft.probing;
    let probed_release = draft.probed_release.clone();
    let probed_app = draft.probed_app.clone();
    let probed_meta = draft.probed_meta.clone();
    let selected_accent = draft.accent.clone();

    let dialog = div()
        .id("add-app-dialog")
        .w(px(500.))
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
        .child(modal_header("Add to My Apps", "close-add", cx))
        .child(
            div().text_size(px(12.)).text_color(c(TEXT_MUTED)).child(
                "Saved locally on this device only — never shared with the Community catalog",
            ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("GitHub repository"))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.))
                        .child(input_box(&draft.repo_input).flex_1())
                        .child(primary_btn(
                            "btn-probe-repo",
                            if probing { "Fetching" } else { "Fetch" },
                            cx.listener(|s, _, _, cx| {
                                let repo_val = match &mut s.modal {
                                    ModalState::AddApp(d) => {
                                        if d.probing {
                                            return;
                                        }
                                        d.probing = true;
                                        d.probe_error = None;
                                        d.repo_input.read(cx).value().to_string()
                                    }
                                    _ => return,
                                };
                                let token = s.config.github_token.clone();
                                let tx = s.tx.clone();
                                std::thread::spawn(move || {
                                    let res = github::probe_repo(&repo_val, token.as_deref());
                                    let _ = tx.send(WorkerEvent::RepoProbed(Box::new(res)));
                                });
                                cx.notify();
                            }),
                        )),
                ),
        )
        .when_some(draft.probe_error.as_ref(), |el, err| {
            el.child(
                div()
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(c_alpha(SEMANTIC_NEGATIVE, 0.12))
                    .border_1()
                    .border_color(c_alpha(SEMANTIC_NEGATIVE, 0.35))
                    .text_size(px(12.))
                    .text_color(c(SEMANTIC_NEGATIVE))
                    .child(err.clone()),
            )
        })
        .when_some(probed_app.as_ref(), |el, pa| {
            let asset_desc = probed_release
                .as_ref()
                .and_then(|r| r.selected_asset.as_ref())
                .map(|a| format!("{} ({})", a.name, format_bytes(a.size)))
                .unwrap_or_else(|| "No Windows asset matched".into());
            let ver = probed_release
                .as_ref()
                .map(|r| r.version.clone())
                .unwrap_or_else(|| "None".into());
            let stars_lang = probed_meta
                .as_ref()
                .map(|m| {
                    let s = format_compact_count(m.stars);
                    match &m.language {
                        Some(l) => format!("{s} stars · {l}"),
                        None => format!("{s} stars"),
                    }
                })
                .unwrap_or_else(|| "—".into());
            let icon_status = if pa.icon_url.is_some() {
                ("Auto-detected", c(SEMANTIC_POSITIVE))
            } else {
                ("Monogram fallback", c(TEXT_MUTED))
            };
            el.child(
                div()
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(c(BG_DEEPEST))
                    .border_1()
                    .border_color(hairline_default())
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .child(meta_kv(
                        "Detected",
                        format!("{} by {}", pa.name, pa.author),
                        c(TEXT_PRIMARY),
                    ))
                    .child(meta_kv("Repository stats", stars_lang, c(TEXT_SECONDARY)))
                    .child(meta_kv("Latest version", ver, c(SEMANTIC_POSITIVE)))
                    .child(meta_kv("Asset", asset_desc, c(TEXT_SECONDARY)))
                    .child(meta_kv("Icon", icon_status.0.to_string(), icon_status.1)),
            )
        })
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(field_label("Display name"))
                        .child(input_box(&draft.name_input)),
                )
                .child(
                    div()
                        .w(px(152.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(field_label("Category"))
                        .child(input_box(&draft.category_input)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Tagline"))
                .child(input_box(&draft.tagline_input)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Icon URL (optional)"))
                .child(input_box(&draft.icon_url_input)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Icon accent"))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.))
                        .children(ACCENT_PALETTE.iter().map(|&hex| {
                            let col = parse_hex_rgb(hex);
                            let active = selected_accent.eq_ignore_ascii_case(hex);
                            div()
                                .id(SharedString::from(format!("swatch-{hex}")))
                                .size(px(24.))
                                .rounded(px(6.))
                                .bg(col)
                                .border_2()
                                .border_color(if active {
                                    c(TEXT_PRIMARY)
                                } else {
                                    c_alpha(BG_CARD, 0.0)
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if let ModalState::AddApp(d) = &mut s.modal {
                                        d.accent = hex.to_string();
                                    }
                                    cx.notify();
                                }))
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap(px(8.))
                .child(secondary_btn(
                    "add-cancel",
                    "Cancel",
                    cx.listener(|s, _, _, cx| {
                        s.modal = ModalState::None;
                        cx.notify();
                    }),
                ))
                .child(primary_btn(
                    "add-confirm",
                    "Add to My Apps",
                    cx.listener(|s, _, _, cx| {
                        if s.config_load_failed {
                            s.set_toast(storage::CONFIG_WRITE_BLOCKED_MSG, true);
                            cx.notify();
                            return;
                        }
                        let (mut new_app, rel_opt, meta_opt) = match &s.modal {
                            ModalState::AddApp(d) => {
                                let Some(mut app) = d.probed_app.clone() else {
                                    return;
                                };
                                let name_ov = d.name_input.read(cx).value().trim().to_string();
                                if !name_ov.is_empty() {
                                    app.name = name_ov;
                                }
                                let tag_ov = d.tagline_input.read(cx).value().trim().to_string();
                                if !tag_ov.is_empty() {
                                    app.tagline = tag_ov;
                                }
                                let cat_ov = d.category_input.read(cx).value().trim().to_string();
                                if !cat_ov.is_empty() {
                                    app.category = cat_ov;
                                }
                                let icon_ov = d.icon_url_input.read(cx).value().trim().to_string();
                                app.icon_url = if icon_ov.is_empty() {
                                    None
                                } else {
                                    Some(icon_ov)
                                };
                                app.accent = d.accent.clone();
                                app.user_added = true;
                                (app, d.probed_release.clone(), d.probed_meta.clone())
                            }
                            _ => return,
                        };

                        new_app.id = shelf::core::model::unique_valid_app_id(&new_app.id, |cand| {
                            s.apps.iter().any(|existing| existing.id == cand)
                                || s.config
                                    .custom_apps
                                    .iter()
                                    .any(|existing| existing.id == cand)
                        });
                        if let Err(err) = shelf::core::model::validate_catalog_app(&new_app) {
                            s.set_toast(err, true);
                            cx.notify();
                            return;
                        }

                        let prev_hidden = s.config.hidden_app_ids.clone();
                        let prev_custom_len = s.config.custom_apps.len();
                        shelf::core::catalog::register_custom_app(&mut s.config, new_app.clone());
                        if let Err(err) = s.persist_config() {
                            s.config.custom_apps.truncate(prev_custom_len);
                            s.config.hidden_app_ids = prev_hidden;
                            s.set_toast(err, true);
                            cx.notify();
                            return;
                        }
                        if let Some(rel) = rel_opt {
                            s.cache_release(new_app.id.clone(), rel);
                            let _ = storage::save_release_cache(&s.paths, &s.release_cache);
                        }
                        if let Some(meta) = meta_opt {
                            s.repo_cache.entries.insert(new_app.id.clone(), meta);
                            let _ = storage::save_repo_cache(&s.paths, &s.repo_cache);
                        }
                        s.rebuild_merged_apps();
                        s.spawn_icon_fetches();
                        s.modal = ModalState::None;
                        s.set_toast(format!("Added {} to My Apps", new_app.name), false);
                        cx.notify();
                    }),
                )),
        );

    wrap_centered_modal("add", dialog, cx)
}
