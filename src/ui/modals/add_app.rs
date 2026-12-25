use super::{
    close_modal_btn, field_label, helper_caption, input_box, primary_btn_stateful, scroll_body,
    secondary_btn, secondary_btn_stateful, wrap_centered_modal,
};
use crate::ui::{
    app::{
        AddAppDraft, AddDetailsSubtab, AddModalTab, HelpSection, HelpState, HelpWorkflowKind,
        HelpWorkflowScope, ModalState, ShelfApp,
    },
    motion,
    theme::{
        ACCENT_STAR, BG_CANVAS, BG_SELECTED, BG_SURFACE_SOFT, FONT_MONO, INK_BTN_BG, INK_BTN_TEXT,
        PRIMARY, RADIUS_FULL, RADIUS_LG, RADIUS_MD, RADIUS_SM, SEMANTIC_NEGATIVE,
        SEMANTIC_POSITIVE, TEXT_INK, TEXT_MUTED, c, c_alpha, elevation_shadow, hairline_default,
        hairline_soft, parse_hex_rgb, svg_icon, with_alpha,
    },
};
use gpui::{prelude::*, *};
use shelf::{
    core::{
        catalog,
        github::{GITHUB_CREATE_TOKEN_URL, validate_https_url},
        model::{
            AppSource, CatalogApp, InstallKind, PlatformSourceConfig, TargetOs, format_bytes,
            format_compact_count, normalize_repo_slug, unique_valid_app_id, validate_catalog_app,
            validate_filename,
        },
        storage,
    },
    platform,
};
use std::collections::{BTreeMap, BTreeSet};

const ACCENT_PALETTE: &[&str] = &[
    "#FF385C", "#222222", "#58A6FF", "#168D53", "#D97706", "#7C3AED", "#0D9488",
];

const STANDARD_CATEGORIES: &[&str] = &[
    "Browser",
    "Capture",
    "Communication",
    "Design",
    "Developer",
    "Editors",
    "Media",
    "Networking",
    "Productivity",
    "Terminal",
    "Utilities",
];

fn parse_asset_patterns(raw: &str) -> Vec<String> {
    raw.split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn validate_add_fields(
    is_edit: bool,
    probing: bool,
    has_probed_app: bool,
    repo: &str,
    name: &str,
    category: &str,
    tagline: &str,
    icon_url: &str,
) -> Result<(), &'static str> {
    if probing {
        return Err("Wait for fetch to finish");
    }
    if !is_edit && !has_probed_app {
        return Err("Fetch a repository first");
    }
    if normalize_repo_slug(repo).is_err() {
        return Err("Enter a valid GitHub repo");
    }
    if name.trim().is_empty() {
        return Err("Display name is required");
    }
    if category.trim().is_empty() {
        return Err("Select a category");
    }
    if tagline.trim().is_empty() {
        return Err("Tagline is required");
    }
    let icon_trimmed = icon_url.trim();
    if !icon_trimmed.is_empty() && validate_https_url(icon_trimmed).is_err() {
        return Err("Icon URL must use https://");
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build_draft_app(
    base: Option<&CatalogApp>,
    repo_raw: &str,
    name_raw: &str,
    tagline_raw: &str,
    category_raw: &str,
    icon_url_raw: &str,
    accent: &str,
    asset_patterns_raw: &str,
    executable_raw: &str,
    install_kind: InstallKind,
    packaging_os: TargetOs,
    existing_platforms: &BTreeMap<TargetOs, PlatformSourceConfig>,
) -> Result<CatalogApp, String> {
    let repo = normalize_repo_slug(repo_raw)?;
    let (owner, repo_name) = repo.split_once('/').unwrap_or((&repo, &repo));

    let base_source = base.map(|b| &b.source);
    let (exclude_patterns, checksum_patterns, silent_args) = match base_source {
        Some(AppSource::GithubRelease {
            exclude_patterns,
            checksum_patterns,
            silent_args,
            ..
        }) => (
            exclude_patterns.clone(),
            checksum_patterns.clone(),
            silent_args.clone(),
        ),
        None => (
            Vec::new(),
            vec!["*.sha256".into(), "*checksum*".into()],
            None,
        ),
    };

    let exe_trimmed = executable_raw.trim();
    if !exe_trimmed.is_empty() {
        validate_filename(exe_trimmed)?;
    }
    let executable = if exe_trimmed.is_empty() {
        None
    } else {
        Some(exe_trimmed.to_string())
    };
    let parsed_patterns = parse_asset_patterns(asset_patterns_raw);

    let mut platforms = existing_platforms.clone();
    if !parsed_patterns.is_empty() || executable.is_some() || install_kind != InstallKind::Auto {
        let entry = platforms.entry(packaging_os).or_default();
        entry.asset_patterns = parsed_patterns.clone();
        entry.executable = executable.clone();
        entry.install_kind = install_kind;
    }

    let icon_trimmed = icon_url_raw.trim();
    let icon_url = if icon_trimmed.is_empty() {
        None
    } else {
        Some(icon_trimmed.to_string())
    };

    let name_trimmed = name_raw.trim();
    let name = if !name_trimmed.is_empty() {
        name_trimmed.to_string()
    } else {
        base.map(|b| b.name.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| repo_name.to_string())
    };

    let tagline_trimmed = tagline_raw.trim();
    let tagline = if !tagline_trimmed.is_empty() {
        tagline_trimmed.to_string()
    } else {
        base.map(|b| b.tagline.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "GitHub release application".into())
    };

    let category_trimmed = category_raw.trim();
    let category = if !category_trimmed.is_empty() {
        category_trimmed.to_string()
    } else {
        base.map(|b| b.category.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Utilities".into())
    };

    let id = base
        .map(|b| b.id.clone())
        .unwrap_or_else(|| shelf::core::model::make_safe_app_id(repo_name));
    let author = base
        .filter(|b| b.source.repo().eq_ignore_ascii_case(&repo))
        .map(|b| b.author.clone())
        .unwrap_or_else(|| owner.to_string());
    let homepage = base
        .filter(|b| b.source.repo().eq_ignore_ascii_case(&repo))
        .and_then(|b| b.homepage.clone())
        .or_else(|| Some(format!("https://github.com/{repo}")));

    let app = CatalogApp {
        id,
        name,
        tagline,
        author,
        category,
        accent: accent.to_string(),
        icon_url,
        homepage,
        source: AppSource::GithubRelease {
            repo,
            asset_patterns: parsed_patterns,
            exclude_patterns,
            checksum_patterns,
            executable,
            install_kind,
            silent_args,
            platforms,
        },
        user_added: true,
        from_personal_sync: false,
    };
    validate_catalog_app(&app)?;
    Ok(app)
}

pub(super) fn render_add_app_modal(
    app_state: &ShelfApp,
    draft: &AddAppDraft,
    window: &mut Window,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    let is_edit = draft.editing_app_id.is_some();
    let active_tab = if is_edit {
        AddModalTab::Personal
    } else {
        draft.active_tab
    };
    let details_subtab = draft.details_subtab;
    let probing = draft.probing;
    let probed_release = draft.probed_release.clone();
    let probed_app = draft.probed_app.clone();
    let probed_meta = draft.probed_meta.clone();
    let selected_accent = draft.accent.clone();
    let selected_category = draft.category.clone();
    let category_menu_open = draft.category_menu_open;
    let selected_kind = draft.install_kind;
    let submitting_request = draft.submitting_request;
    let show_token_editor = draft.show_inline_token_editor;
    let has_token = app_state
        .config
        .github_token
        .as_deref()
        .is_some_and(|t| !t.trim().is_empty());
    let inline_token_non_empty = !draft.inline_token_input.read(cx).value().trim().is_empty();

    let matched_asset_missing = probed_app.is_some()
        && probed_release
            .as_ref()
            .and_then(|r| r.selected_asset.as_ref())
            .is_none();
    let stage_two_visible = is_edit || probed_app.is_some();

    let repo_val = draft.repo_input.read(cx).value().to_string();
    let name_val = draft.name_input.read(cx).value().to_string();
    let tag_val = draft.tagline_input.read(cx).value().to_string();
    let icon_val = draft.icon_url_input.read(cx).value().to_string();
    let exe_val = draft.executable_input.read(cx).value().to_string();
    let add_validation = validate_add_fields(
        is_edit,
        probing,
        probed_app.is_some(),
        &repo_val,
        &name_val,
        &selected_category,
        &tag_val,
        &icon_val,
    )
    .and_then(|()| {
        let exe_trimmed = exe_val.trim();
        if !exe_trimmed.is_empty() && validate_filename(exe_trimmed).is_err() {
            Err("Invalid executable filename")
        } else {
            Ok(())
        }
    });
    let can_save = add_validation.is_ok();

    let req_name_val = draft.request_name_input.read(cx).value().to_string();
    let req_repo_val = draft.request_repo_input.read(cx).value().to_string();
    let req_platforms = draft.request_platforms.clone();
    let packaging_os = draft.packaging_os;
    let req_validation = if !has_token {
        Err("GitHub token required")
    } else if submitting_request {
        Err("Submitting...")
    } else if req_name_val.trim().is_empty() {
        Err("App name is required")
    } else if normalize_repo_slug(&req_repo_val).is_err() {
        Err("Enter a valid GitHub repo")
    } else if req_platforms.is_empty() {
        Err("Select at least one platform")
    } else {
        Ok(())
    };

    let mut categories_set = BTreeSet::new();
    for &c_name in STANDARD_CATEGORIES {
        categories_set.insert(c_name.to_string());
    }
    for c_name in &app_state.categories {
        if !c_name.trim().is_empty() {
            categories_set.insert(c_name.clone());
        }
    }
    if !selected_category.trim().is_empty() {
        categories_set.insert(selected_category.clone());
    }
    let category_options: Vec<String> = categories_set.into_iter().collect();

    let repo_focused = draft
        .repo_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let name_focused = draft
        .name_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let tag_focused = draft
        .tagline_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let icon_focused = draft
        .icon_url_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let asset_focused = draft
        .asset_pattern_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let exe_focused = draft
        .executable_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let req_name_focused = draft
        .request_name_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let req_repo_focused = draft
        .request_repo_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let req_notes_focused = draft
        .request_notes_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let inline_token_focused = draft
        .inline_token_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);

    let footer_hint = match active_tab {
        AddModalTab::Personal => {
            if stage_two_visible {
                add_validation.err()
            } else {
                None
            }
        }
        AddModalTab::RequestCommunity => {
            if has_token && !show_token_editor {
                req_validation.err()
            } else {
                None
            }
        }
    };

    let dialog = div()
        .id("add-app-dialog")
        .w(px(560.))
        .max_w_full()
        .max_h_full()
        .rounded(px(RADIUS_LG))
        .bg(c(BG_CANVAS))
        .border_1()
        .border_color(hairline_default())
        .shadow(elevation_shadow())
        .flex()
        .flex_col()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                if let ModalState::AddApp(d) = &mut s.modal
                    && d.category_menu_open
                {
                    d.category_menu_open = false;
                    cx.notify();
                }
            }),
        )
        .child(
            div()
                .flex_shrink_0()
                .px(px(24.))
                .pt(px(20.))
                .pb(px(16.))
                .border_b_1()
                .border_color(hairline_soft())
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(20.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(TEXT_INK))
                                        .child(if is_edit {
                                            "Edit app"
                                        } else if active_tab == AddModalTab::RequestCommunity {
                                            "Request an app"
                                        } else {
                                            "Add app"
                                        }),
                                )
                                .child(helper_caption(if is_edit {
                                    "Changes apply locally on this device only."
                                } else if active_tab == AddModalTab::RequestCommunity {
                                    "Send a request straight to the Community catalog."
                                } else {
                                    "Track any GitHub repository locally in My Apps."
                                })),
                        )
                        .child(close_modal_btn("close-add", cx)),
                )
                .when(!is_edit, |el| {
                    el.child(
                        div()
                            .h(px(38.))
                            .p(px(3.))
                            .rounded(px(RADIUS_FULL))
                            .bg(c(BG_SURFACE_SOFT))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(2.))
                            .child(top_mode_pill(
                                "add-tab-personal",
                                "Add to My Apps",
                                active_tab == AddModalTab::Personal,
                                cx.listener(|s, _, _, cx| {
                                    if let ModalState::AddApp(d) = &mut s.modal {
                                        d.active_tab = AddModalTab::Personal;
                                        d.category_menu_open = false;
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(top_mode_pill(
                                "add-tab-request",
                                "Request for Community",
                                active_tab == AddModalTab::RequestCommunity,
                                cx.listener(|s, _, _, cx| {
                                    if let ModalState::AddApp(d) = &mut s.modal {
                                        d.active_tab = AddModalTab::RequestCommunity;
                                        d.category_menu_open = false;
                                    }
                                    cx.notify();
                                }),
                            )),
                    )
                }),
        )
        .child(scroll_body("add-app-scroll", match active_tab {
            AddModalTab::RequestCommunity => {
                if !has_token || show_token_editor {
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
                                                .id("req-create-token-link")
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
                                                    let _ = platform::open_url(
                                                        GITHUB_CREATE_TOKEN_URL,
                                                    );
                                                })
                                                .child("Create token on GitHub")
                                                .child(svg_icon("external-link", 12., c(PRIMARY))),
                                        ),
                                )
                                .child(helper_caption(
                                    "GitHub requires a classic token with 'public_repo' checked to post requests from Shelf. Paste it below — it is saved encrypted on your PC.",
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            input_box(
                                                &draft.inline_token_input,
                                                inline_token_focused,
                                            )
                                            .flex_1(),
                                        )
                                        .child(primary_btn_stateful(
                                            "req-save-token",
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
                                                .id("req-cancel-token-edit")
                                                .text_size(px(12.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(c(TEXT_MUTED))
                                                .hover(|s| s.text_color(c(TEXT_INK)).underline())
                                                .cursor_pointer()
                                                .on_click(cx.listener(|s, _, _, cx| {
                                                    if let ModalState::AddApp(d) = &mut s.modal {
                                                        d.show_inline_token_editor = false;
                                                    }
                                                    cx.notify();
                                                }))
                                                .child("Back to request form"),
                                        ),
                                    )
                                }),
                        )
                        .when_some(draft.request_error.as_ref(), |el, err| {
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
                        .gap(px(14.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(field_label("App name"))
                                .child(input_box(&draft.request_name_input, req_name_focused)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(field_label("GitHub repository"))
                                .child(input_box(&draft.request_repo_input, req_repo_focused)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(field_label("Target platforms"))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .gap(px(6.))
                                        .children(TargetOs::all().into_iter().map(|os| {
                                            let selected = req_platforms.contains(&os);
                                            div()
                                                .id(SharedString::from(format!(
                                                    "req-os-{}",
                                                    os.label()
                                                )))
                                                .h(px(30.))
                                                .px(px(12.))
                                                .rounded(px(RADIUS_FULL))
                                                .bg(if selected {
                                                    c(INK_BTN_BG)
                                                } else {
                                                    c(BG_CANVAS)
                                                })
                                                .border_1()
                                                .border_color(if selected {
                                                    c(INK_BTN_BG)
                                                } else {
                                                    hairline_default()
                                                })
                                                .text_size(px(12.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(if selected {
                                                    c(INK_BTN_TEXT)
                                                } else {
                                                    c(TEXT_INK)
                                                })
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |s, _, _, cx| {
                                                    if let ModalState::AddApp(d) = &mut s.modal {
                                                        if d.request_platforms.contains(&os) {
                                                            d.request_platforms.remove(&os);
                                                        } else {
                                                            d.request_platforms.insert(os);
                                                        }
                                                    }
                                                    cx.notify();
                                                }))
                                                .flex()
                                                .items_center()
                                                .child(os.label())
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(field_label("Why add this app? (optional)"))
                                .child(input_box(&draft.request_notes_input, req_notes_focused)),
                        )
                        .when_some(draft.request_error.as_ref(), |el, err| {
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
                                                    .id("req-err-create-token")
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
                                                        let _ = platform::open_url(
                                                            GITHUB_CREATE_TOKEN_URL,
                                                        );
                                                    })
                                                    .child("Create new token")
                                                    .child(svg_icon(
                                                        "external-link",
                                                        11.,
                                                        c(TEXT_INK),
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .id("req-err-update-token")
                                                    .text_size(px(12.))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(c(PRIMARY))
                                                    .hover(|s| s.underline())
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|s, _, _, cx| {
                                                        if let ModalState::AddApp(d) = &mut s.modal
                                                        {
                                                            d.show_inline_token_editor = true;
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child("Update token here"),
                                            ),
                                    ),
                            )
                        })
                        .when(submitting_request, |el| {
                            el.child(smooth_progress_card(
                                "submit-req-sweep",
                                "Submitting request to GitHub...",
                                None,
                            ))
                        })
                        .child(
                            div()
                                .id("req-help-link")
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(RADIUS_SM))
                                .bg(c(BG_SURFACE_SOFT))
                                .border_1()
                                .border_color(hairline_default())
                                .hover(|s| s.border_color(c(TEXT_INK)))
                                .cursor_pointer()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.open_help_modal(HelpState {
                                        section: HelpSection::CatalogWorkflow,
                                        workflow_kind: HelpWorkflowKind::Add,
                                        workflow_scope: HelpWorkflowScope::Community,
                                    });
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(svg_icon("info", 14., c(PRIMARY)))
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c(TEXT_INK))
                                                .child("Read submission flow & requirements"),
                                        ),
                                )
                                .child(svg_icon("chevron-right", 14., c(TEXT_MUTED))),
                        )
                        .into_any_element()
                }
            }

            AddModalTab::Personal => div()
                .p(px(24.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(
                    // Stage 1: GitHub Repository lookup
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(field_label("GitHub repository"))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .child(input_box(&draft.repo_input, repo_focused).flex_1())
                                .when(!stage_two_visible, |el| {
                                    el.child(primary_btn_stateful(
                                        "btn-probe-repo",
                                        if probing { "Fetching..." } else { "Fetch" },
                                        probing,
                                        cx.listener(|s, _, _, cx| {
                                            s.trigger_add_modal_probe(cx);
                                        }),
                                    ))
                                })
                                .when(stage_two_visible, |el| {
                                    el.child(secondary_btn_stateful(
                                        "btn-probe-repo",
                                        if probing { "Fetching..." } else { "Refetch" },
                                        probing,
                                        cx.listener(|s, _, _, cx| {
                                            s.trigger_add_modal_probe(cx);
                                        }),
                                    ))
                                }),
                        ),
                )
                .when(probing, |el| {
                    el.child(smooth_progress_card(
                        "probe-progress-sweep",
                        "Fetching repository & latest release...",
                        Some(repo_val.clone()),
                    ))
                })
                .when_some(draft.probe_error.as_ref(), |el, err| {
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
                .when(!stage_two_visible && !probing, |el| {
                    el.child(
                        div()
                            .p(px(18.))
                            .rounded(px(RADIUS_MD))
                            .bg(c(BG_SURFACE_SOFT))
                            .border_1()
                            .border_color(hairline_soft())
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(svg_icon("github", 16., c(TEXT_INK)))
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(TEXT_INK))
                                            .child("Auto-detect from GitHub"),
                                    ),
                            )
                            .child(helper_caption(
                                "Paste any GitHub URL or owner/repo and press Enter. Shelf automatically detects the icon, latest release, and matching package for your OS.",
                            )),
                    )
                    .child(
                        div()
                            .id("add-open-personal-sync")
                            .px(px(14.))
                            .py(px(10.))
                            .rounded(px(RADIUS_SM))
                            .bg(c(BG_CANVAS))
                            .border_1()
                            .border_color(hairline_default())
                            .hover(|s| s.border_color(c(TEXT_INK)))
                            .cursor_pointer()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .on_click(cx.listener(|s, _, window, cx| {
                                s.open_settings_section(
                                    crate::ui::app::SettingsSection::Catalog,
                                    window,
                                    cx,
                                );
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(svg_icon("globe", 14., c(PRIMARY)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(12.))
                                            .line_height(px(18.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(c(TEXT_INK))
                                            .child("Have your own shelf.json on GitHub? Sync My Apps across Windows, macOS & Linux"),
                                    ),
                            )
                            .child(svg_icon("chevron-right", 14., c(TEXT_MUTED))),
                    )
                })
                .when(stage_two_visible && !probing, |el| {
                    el.when_some(probed_app.as_ref(), |sub, pa| {
                        let matched_asset = probed_release
                            .as_ref()
                            .and_then(|r| r.selected_asset.as_ref());
                        let ver = probed_release
                            .as_ref()
                            .map(|r| r.version.clone())
                            .unwrap_or_else(|| "No release".into());
                        let stars = probed_meta
                            .as_ref()
                            .map(|m| format_compact_count(m.stars));
                        let lang = probed_meta.as_ref().and_then(|m| m.language.clone());
                        let accent_col = parse_hex_rgb(&selected_accent);
                        let initials: String = pa
                            .name
                            .chars()
                            .filter(|c| c.is_ascii_alphanumeric())
                            .take(2)
                            .collect::<String>()
                            .to_uppercase();

                        sub.child(
                            div()
                                .p(px(14.))
                                .rounded(px(RADIUS_MD))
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
                                        .gap(px(12.))
                                        .child(
                                            div()
                                                .size(px(40.))
                                                .flex_shrink_0()
                                                .rounded(px(10.))
                                                .bg(with_alpha(accent_col, 0.14))
                                                .border_1()
                                                .border_color(hairline_soft())
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .font_family(FONT_MONO)
                                                .text_size(px(14.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(accent_col)
                                                .child(if initials.is_empty() {
                                                    "S".into()
                                                } else {
                                                    initials
                                                }),
                                        )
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
                                                                .text_size(px(14.))
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(c(TEXT_INK))
                                                                .truncate()
                                                                .child(pa.name.clone()),
                                                        )
                                                        .child(
                                                            div()
                                                                .font_family(FONT_MONO)
                                                                .text_size(px(11.))
                                                                .text_color(c(SEMANTIC_POSITIVE))
                                                                .child(ver),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px(8.))
                                                        .text_size(px(12.))
                                                        .text_color(c(TEXT_MUTED))
                                                        .child(match matched_asset {
                                                            Some(a) => format!(
                                                                "{} · {}",
                                                                a.name,
                                                                format_bytes(a.size)
                                                            ),
                                                            None => "No asset matched".into(),
                                                        })
                                                        .when_some(stars, |meta_el, s| {
                                                            meta_el.child(
                                                                div()
                                                                    .flex()
                                                                    .flex_row()
                                                                    .items_center()
                                                                    .gap(px(3.))
                                                                    .child(svg_icon(
                                                                        "star",
                                                                        11.,
                                                                        c(ACCENT_STAR),
                                                                    ))
                                                                    .child(s),
                                                            )
                                                        })
                                                        .when_some(lang, |meta_el, l| {
                                                            meta_el.child(l)
                                                        }),
                                                ),
                                        ),
                                )
                                .when_some(
                                    probed_release
                                        .as_ref()
                                        .filter(|r| !r.detected_oses.is_empty()),
                                    |b, rel| {
                                        b.child(
                                            div()
                                                .flex_shrink_0()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(4.))
                                                .children(rel.detected_oses.iter().map(|os| {
                                                    div()
                                                        .px(px(6.))
                                                        .py(px(2.))
                                                        .rounded(px(RADIUS_FULL))
                                                        .bg(c(BG_CANVAS))
                                                        .border_1()
                                                        .border_color(hairline_default())
                                                        .font_family(FONT_MONO)
                                                        .text_size(px(10.))
                                                        .text_color(c(TEXT_MUTED))
                                                        .child(os.short_label())
                                                })),
                                        )
                                    },
                                )
                                .when(draft.probed_from_manifest, |b| {
                                    b.child(
                                        div()
                                            .flex_shrink_0()
                                            .px(px(8.))
                                            .py(px(3.))
                                            .rounded(px(RADIUS_FULL))
                                            .bg(c(BG_CANVAS))
                                            .border_1()
                                            .border_color(c_alpha(SEMANTIC_POSITIVE, 0.35))
                                            .font_family(FONT_MONO)
                                            .text_size(px(11.))
                                            .text_color(c(SEMANTIC_POSITIVE))
                                            .child("shelf.json"),
                                    )
                                }),
                        )
                    })
                    .child(
                        div()
                            .border_b_1()
                            .border_color(hairline_soft())
                            .flex()
                            .flex_row()
                            .gap(px(20.))
                            .child(subtab_btn(
                                "add-subtab-basic",
                                "Details",
                                false,
                                details_subtab == AddDetailsSubtab::Basic,
                                cx.listener(|s, _, _, cx| {
                                    if let ModalState::AddApp(d) = &mut s.modal {
                                        d.details_subtab = AddDetailsSubtab::Basic;
                                        d.category_menu_open = false;
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(subtab_btn(
                                "add-subtab-packaging",
                                "Packaging",
                                matched_asset_missing,
                                details_subtab == AddDetailsSubtab::Packaging,
                                cx.listener(|s, _, _, cx| {
                                    if let ModalState::AddApp(d) = &mut s.modal {
                                        d.details_subtab = AddDetailsSubtab::Packaging;
                                        d.category_menu_open = false;
                                    }
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(match details_subtab {
                        AddDetailsSubtab::Basic => div()
                            .flex()
                            .flex_col()
                            .gap(px(14.))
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
                                            .gap(px(6.))
                                            .child(field_label("Display name"))
                                            .child(input_box(&draft.name_input, name_focused)),
                                    )
                                    .child(
                                        div()
                                            .w(px(176.))
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.))
                                            .child(field_label("Category"))
                                            .child(render_category_dropdown(
                                                &selected_category,
                                                &category_options,
                                                category_menu_open,
                                                cx,
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(field_label("Tagline"))
                                    .child(input_box(&draft.tagline_input, tag_focused)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(field_label("Icon URL (optional)"))
                                    .child(input_box(&draft.icon_url_input, icon_focused))
                                    .child(
                                        div()
                                            .pt(px(4.))
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(10.))
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(c(TEXT_MUTED))
                                                    .child("Fallback color"),
                                            )
                                            .children(ACCENT_PALETTE.iter().map(|&hex| {
                                                let col = parse_hex_rgb(hex);
                                                let active =
                                                    selected_accent.eq_ignore_ascii_case(hex);
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "swatch-{hex}"
                                                    )))
                                                    .size(px(22.))
                                                    .rounded(px(RADIUS_FULL))
                                                    .bg(col)
                                                    .border_2()
                                                    .border_color(if active {
                                                        c(TEXT_INK)
                                                    } else {
                                                        rgba(0x00000000)
                                                    })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |s, _, _, cx| {
                                                        if let ModalState::AddApp(d) =
                                                            &mut s.modal
                                                        {
                                                            d.accent = hex.to_string();
                                                        }
                                                        cx.notify();
                                                    }))
                                            })),
                                    ),
                            )
                            .into_any_element(),

                        AddDetailsSubtab::Packaging => div()
                            .flex()
                            .flex_col()
                            .gap(px(14.))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.))
                                    .children(TargetOs::all().into_iter().map(|os| {
                                        let active = packaging_os == os;
                                        div()
                                            .id(SharedString::from(format!(
                                                "pkg-os-{}",
                                                os.label()
                                            )))
                                            .h(px(28.))
                                            .px(px(12.))
                                            .rounded(px(RADIUS_FULL))
                                            .bg(if active {
                                                c(BG_SURFACE_SOFT)
                                            } else {
                                                c(BG_CANVAS)
                                            })
                                            .border_1()
                                            .border_color(if active {
                                                c(TEXT_INK)
                                            } else {
                                                hairline_soft()
                                            })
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
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .on_click(cx.listener(move |s, _, window, cx| {
                                                s.switch_add_packaging_os(os, window, cx);
                                                cx.notify();
                                            }))
                                            .child(os.label())
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(field_label("Install type"))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .flex_wrap()
                                            .gap(px(6.))
                                            .children(
                                                InstallKind::available_for_os(packaging_os)
                                                    .iter()
                                                    .copied()
                                                    .map(|kind| {
                                                let active = selected_kind == kind;
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "install-kind-{}",
                                                        kind.label()
                                                    )))
                                                    .h(px(32.))
                                                    .px(px(14.))
                                                    .rounded(px(RADIUS_FULL))
                                                    .flex()
                                                    .items_center()
                                                    .text_size(px(13.))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .bg(if active {
                                                        c(INK_BTN_BG)
                                                    } else {
                                                        c(BG_CANVAS)
                                                    })
                                                    .border_1()
                                                    .border_color(if active {
                                                        c(INK_BTN_BG)
                                                    } else {
                                                        hairline_default()
                                                    })
                                                    .text_color(if active {
                                                        c(INK_BTN_TEXT)
                                                    } else {
                                                        c(TEXT_INK)
                                                    })
                                                    .hover(|s| {
                                                        if !active {
                                                            s.bg(c(BG_SURFACE_SOFT))
                                                        } else {
                                                            s
                                                        }
                                                    })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |s, _, _, cx| {
                                                        if let ModalState::AddApp(d) =
                                                            &mut s.modal
                                                        {
                                                            d.install_kind = kind;
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child(kind.label())
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(field_label("Asset filename patterns (optional)"))
                                    .child(input_box(&draft.asset_pattern_input, asset_focused))
                                    .child(helper_caption(match packaging_os {
                                        TargetOs::Windows => {
                                            "Comma-separated globs like *win*x64*.zip or *setup.exe."
                                        }
                                        TargetOs::Macos => {
                                            "Comma-separated globs like *macos*universal*.dmg or *.app.tar.gz."
                                        }
                                        TargetOs::Linux => {
                                            "Comma-separated globs like *linux*x86_64*.AppImage or *.tar.gz."
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(field_label("Executable filename (optional)"))
                                    .child(input_box(&draft.executable_input, exe_focused)),
                            )
                            .into_any_element(),
                    })
                })
                .into_any_element(),
        }))
        .child(
            // Fixed footer (transparent so rounded bottom corners stay clean)
            div()
                .flex_shrink_0()
                .px(px(24.))
                .py(px(16.))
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
                        .gap(px(10.))
                        .child(secondary_btn(
                            "add-cancel",
                            "Cancel",
                            cx.listener(|s, _, window, cx| {
                                s.close_modal(window, cx);
                                cx.notify();
                            }),
                        ))
                        .child(if active_tab == AddModalTab::RequestCommunity {
                            if !has_token || show_token_editor {
                                div().into_any_element()
                            } else {
                                primary_btn_stateful(
                                    "add-request-submit",
                                    if submitting_request {
                                        "Submitting..."
                                    } else {
                                        "Submit request"
                                    },
                                    req_validation.is_err(),
                                    cx.listener(|s, _, _, cx| {
                                        s.trigger_in_app_community_request(cx);
                                    }),
                                )
                                .into_any_element()
                            }
                        } else {
                            primary_btn_stateful(
                                "add-confirm",
                                if is_edit {
                                    "Save changes"
                                } else {
                                    "Add to My Apps"
                                },
                                !can_save,
                                cx.listener(|s, _, _, cx| {
                                    save_add_or_edit_modal(s, cx);
                                }),
                            )
                            .into_any_element()
                        }),
                ),
        );

    wrap_centered_modal("add", app_state.modal_anim_gen, dialog, cx)
}

pub(super) fn smooth_progress_card(
    anim_id: &'static str,
    label: &'static str,
    detail: Option<String>,
) -> Div {
    div()
        .p(px(16.))
        .rounded(px(RADIUS_MD))
        .bg(c(BG_SURFACE_SOFT))
        .border_1()
        .border_color(hairline_default())
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .size(px(8.))
                                .rounded(px(RADIUS_FULL))
                                .bg(c(PRIMARY))
                                .with_animation(
                                    SharedString::from(format!("{anim_id}-dot")),
                                    motion::pulsing(900),
                                    |el, delta| el.opacity(0.35 + delta * 0.65),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(TEXT_INK))
                                .child(label),
                        ),
                )
                .when_some(detail, |el, d| {
                    el.child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(px(11.))
                            .text_color(c(TEXT_MUTED))
                            .truncate()
                            .child(d),
                    )
                }),
        )
        .child(
            div()
                .relative()
                .w_full()
                .h(px(4.))
                .rounded(px(RADIUS_FULL))
                .bg(hairline_default())
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .w(relative(0.35))
                        .rounded(px(RADIUS_FULL))
                        .bg(c(PRIMARY))
                        .with_animation(anim_id, motion::pulsing(1200), |el, delta| {
                            el.left(relative(delta * 0.65))
                        }),
                ),
        )
}

fn render_category_dropdown(
    selected: &str,
    options: &[String],
    open: bool,
    cx: &mut Context<ShelfApp>,
) -> Div {
    let display = if selected.trim().is_empty() {
        "Select category"
    } else {
        selected
    };
    let text_col = if selected.trim().is_empty() {
        c(TEXT_MUTED)
    } else {
        c(TEXT_INK)
    };

    div()
        .relative()
        .w_full()
        .child(
            div()
                .id("add-category-trigger")
                .h(px(44.))
                .px(px(14.))
                .rounded(px(RADIUS_SM))
                .bg(c(BG_CANVAS))
                .when(open, |s| s.border_2().border_color(c(TEXT_INK)))
                .when(!open, |s| s.border_1().border_color(hairline_default()))
                .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|s, _, _, cx| {
                    cx.stop_propagation();
                    if let ModalState::AddApp(d) = &mut s.modal {
                        d.category_menu_open = !d.category_menu_open;
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(14.))
                        .text_color(text_col)
                        .truncate()
                        .child(display.to_string()),
                )
                .child(svg_icon("chevron-down", 14., c(TEXT_MUTED))),
        )
        .when(open, |el| {
            let menu = div()
                .id("add-category-menu")
                .w(px(196.))
                .max_h(px(220.))
                .overflow_y_scroll()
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
                .children(options.iter().map(|opt| {
                    let is_active = opt == selected;
                    let opt_val = opt.clone();
                    div()
                        .id(SharedString::from(format!("add-cat-opt-{opt}")))
                        .h(px(34.))
                        .px(px(10.))
                        .rounded(px(RADIUS_SM))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .font_weight(if is_active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if is_active {
                            c(TEXT_INK)
                        } else {
                            c(TEXT_MUTED)
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            if let ModalState::AddApp(d) = &mut s.modal {
                                d.category = opt_val.clone();
                                d.category_menu_open = false;
                            }
                            cx.notify();
                        }))
                        .child(opt.clone())
                        .when(is_active, |row| {
                            row.child(div().size(px(6.)).rounded(px(RADIUS_FULL)).bg(c(PRIMARY)))
                        })
                }));

            el.child(
                div().absolute().top(px(48.)).left_0().child(
                    deferred(
                        anchored()
                            .anchor(Corner::TopLeft)
                            .snap_to_window_with_margin(px(12.))
                            .child(menu.occlude()),
                    )
                    .with_priority(25),
                ),
            )
        })
}

fn top_mode_pill(
    id: &'static str,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_1()
        .h(px(32.))
        .rounded(px(RADIUS_FULL))
        .when(active, |s| s.bg(c(BG_SELECTED)).shadow(elevation_shadow()))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if active { c(TEXT_INK) } else { c(TEXT_MUTED) })
        .hover(|s| s.text_color(c(TEXT_INK)))
        .cursor_pointer()
        .on_click(on_click)
        .child(label)
}

fn subtab_btn(
    id: &'static str,
    label: &'static str,
    alert_dot: bool,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .pb(px(10.))
        .border_b_2()
        .border_color(if active {
            c(TEXT_INK)
        } else {
            rgba(0x00000000)
        })
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .text_size(px(14.))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if active { c(TEXT_INK) } else { c(TEXT_MUTED) })
        .hover(|s| s.text_color(c(TEXT_INK)))
        .cursor_pointer()
        .on_click(on_click)
        .child(label)
        .when(alert_dot, |el| {
            el.child(div().size(px(6.)).rounded(px(RADIUS_FULL)).bg(c(PRIMARY)))
        })
}

fn read_draft_candidate(s: &ShelfApp, cx: &App) -> Result<CatalogApp, String> {
    let ModalState::AddApp(d) = &s.modal else {
        return Err("No active app draft".into());
    };
    let existing = d
        .editing_app_id
        .as_deref()
        .and_then(|id| s.config.custom_apps.iter().find(|a| a.id == id));
    let base = match (d.editing_app_id.is_some(), existing) {
        (true, Some(ex)) => Some(ex),
        _ => d.probed_app.as_ref().or(existing),
    };
    build_draft_app(
        base,
        &d.repo_input.read(cx).value(),
        &d.name_input.read(cx).value(),
        &d.tagline_input.read(cx).value(),
        &d.category,
        &d.icon_url_input.read(cx).value(),
        &d.accent,
        &d.asset_pattern_input.read(cx).value(),
        &d.executable_input.read(cx).value(),
        d.install_kind,
        d.packaging_os,
        &d.platform_configs,
    )
}

fn save_add_or_edit_modal(s: &mut ShelfApp, cx: &mut Context<ShelfApp>) {
    if s.config_load_failed {
        s.set_toast(storage::CONFIG_WRITE_BLOCKED_MSG, true);
        cx.notify();
        return;
    }

    let (editing_id, rel_opt, meta_opt) = match &s.modal {
        ModalState::AddApp(d) => (
            d.editing_app_id.clone(),
            d.probed_release.clone(),
            d.probed_meta.clone(),
        ),
        _ => return,
    };

    if let Some(id) = editing_id {
        let Some(prev_app) = s.config.custom_apps.iter().find(|a| a.id == id).cloned() else {
            s.set_toast("Personal app no longer exists", true);
            cx.notify();
            return;
        };
        let mut updated = match read_draft_candidate(s, cx) {
            Ok(app) => app,
            Err(err) => {
                s.set_toast(err, true);
                cx.notify();
                return;
            }
        };
        updated.id = id.clone();

        let prev_custom = s.config.custom_apps.clone();
        let prev_hidden = s.config.hidden_app_ids.clone();
        catalog::update_custom_app(&mut s.config, updated.clone());
        if let Err(err) = s.persist_config() {
            s.config.custom_apps = prev_custom;
            s.config.hidden_app_ids = prev_hidden;
            s.set_toast(err, true);
            cx.notify();
            return;
        }

        let source_changed = updated.source != prev_app.source;
        let icon_changed = updated.icon_url != prev_app.icon_url;

        if source_changed {
            s.release_cache.entries.remove(&id);
            s.release_notes_blocks_cache.remove(&id);
            if let Some(rel) = rel_opt
                && rel.repo.eq_ignore_ascii_case(updated.source.repo())
            {
                s.cache_release(id.clone(), rel);
            }
            let _ = storage::save_release_cache(&s.paths, &s.release_cache);
            if let Some(meta) = meta_opt
                && meta.repo.eq_ignore_ascii_case(updated.source.repo())
            {
                s.repo_cache.entries.insert(id.clone(), meta);
                let _ = storage::save_repo_cache(&s.paths, &s.repo_cache);
            }
        }
        if icon_changed {
            let icon_path = s.paths.icons_dir.join(format!("{id}.png"));
            let _ = std::fs::remove_file(icon_path);
            s.cached_icons.remove(&id);
            s.icon_discovery_attempted.remove(&id);
            s.icon_fetches_in_flight.remove(&id);
        }

        s.rebuild_merged_apps();
        if icon_changed {
            s.spawn_icon_fetches();
        }
        if source_changed {
            s.start_check_single_update(&id);
            if s.page_app.as_ref() == Some(&id) {
                s.fetch_readme_for_app(id);
            }
        }
        s.modal = ModalState::None;
        s.set_toast(format!("Saved changes to {}", updated.name), false);
        cx.notify();
        return;
    }

    let mut new_app = match read_draft_candidate(s, cx) {
        Ok(app) => app,
        Err(err) => {
            s.set_toast(err, true);
            cx.notify();
            return;
        }
    };
    new_app.id = unique_valid_app_id(&new_app.id, |cand| {
        s.apps.iter().any(|existing| existing.id == cand)
            || s.config
                .custom_apps
                .iter()
                .any(|existing| existing.id == cand)
    });
    if let Err(err) = validate_catalog_app(&new_app) {
        s.set_toast(err, true);
        cx.notify();
        return;
    }

    let prev_hidden = s.config.hidden_app_ids.clone();
    let prev_custom_len = s.config.custom_apps.len();
    catalog::register_custom_app(&mut s.config, new_app.clone());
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
}

#[cfg(test)]
mod tests {
    use super::{build_draft_app, parse_asset_patterns, validate_add_fields};
    use shelf::core::model::{AppSource, CatalogApp, InstallKind, TargetOs};
    use std::collections::BTreeMap;

    fn sample_base() -> CatalogApp {
        CatalogApp {
            id: "my-tool".into(),
            name: "MyTool".into(),
            tagline: "Original tagline".into(),
            author: "owner".into(),
            category: "Utilities".into(),
            accent: "#58A6FF".into(),
            icon_url: Some("https://example.com/old.png".into()),
            homepage: Some("https://example.com".into()),
            source: AppSource::GithubRelease {
                repo: "owner/my-tool".into(),
                asset_patterns: vec!["*old*.zip".into()],
                exclude_patterns: vec!["*arm64*".into()],
                checksum_patterns: vec!["*.sha256".into()],
                executable: Some("old.exe".into()),
                install_kind: InstallKind::Auto,
                silent_args: Some(vec!["/S".into()]),
                platforms: BTreeMap::new(),
            },
            user_added: true,
            from_personal_sync: false,
        }
    }

    #[test]
    fn parse_asset_patterns_splits_and_trims() {
        assert_eq!(
            parse_asset_patterns(" *win*.zip , ; *portable*.exe , "),
            vec!["*win*.zip", "*portable*.exe"]
        );
        assert!(parse_asset_patterns(" , ; ").is_empty());
    }

    #[test]
    fn validate_add_fields_enforces_required_inputs_and_https_icon() {
        assert!(
            validate_add_fields(
                false,
                false,
                true,
                "owner/repo",
                "Tool",
                "Utilities",
                "Fast tool",
                ""
            )
            .is_ok()
        );
        assert_eq!(
            validate_add_fields(
                false,
                false,
                false,
                "owner/repo",
                "Tool",
                "Utilities",
                "Desc",
                ""
            ),
            Err("Fetch a repository first")
        );
        assert_eq!(
            validate_add_fields(
                false,
                true,
                true,
                "owner/repo",
                "Tool",
                "Utilities",
                "Desc",
                ""
            ),
            Err("Wait for fetch to finish")
        );
        assert_eq!(
            validate_add_fields(
                true,
                false,
                false,
                "owner/repo",
                "  ",
                "Utilities",
                "Desc",
                ""
            ),
            Err("Display name is required")
        );
        assert_eq!(
            validate_add_fields(true, false, false, "owner/repo", "Tool", "", "Desc", ""),
            Err("Select a category")
        );
        assert_eq!(
            validate_add_fields(
                true,
                false,
                false,
                "owner/repo",
                "Tool",
                "Utilities",
                "",
                ""
            ),
            Err("Tagline is required")
        );
        assert_eq!(
            validate_add_fields(
                true,
                false,
                false,
                "owner/repo",
                "Tool",
                "Utilities",
                "Desc",
                "http://insecure.example/icon.png"
            ),
            Err("Icon URL must use https://")
        );
    }

    #[test]
    fn build_draft_app_applies_overrides_and_preserves_hidden_source_fields() {
        let base = sample_base();
        let edited = build_draft_app(
            Some(&base),
            "https://github.com/owner/my-tool.git",
            "MyTool Pro",
            "Updated tagline",
            "Productivity",
            "https://example.com/new.png",
            "#4CC38A",
            "*new*.exe",
            "new.exe",
            InstallKind::PortableExe,
            TargetOs::Windows,
            &BTreeMap::new(),
        )
        .unwrap();

        assert_eq!(edited.id, "my-tool");
        assert_eq!(edited.name, "MyTool Pro");
        assert_eq!(edited.tagline, "Updated tagline");
        assert_eq!(edited.category, "Productivity");
        assert_eq!(edited.accent, "#4CC38A");
        assert_eq!(
            edited.icon_url.as_deref(),
            Some("https://example.com/new.png")
        );
        let AppSource::GithubRelease {
            repo,
            asset_patterns,
            exclude_patterns,
            checksum_patterns,
            executable,
            install_kind,
            silent_args,
            platforms,
        } = edited.source;
        assert_eq!(repo, "owner/my-tool");
        assert_eq!(asset_patterns, vec!["*new*.exe"]);
        assert_eq!(exclude_patterns, vec!["*arm64*"]);
        assert_eq!(checksum_patterns, vec!["*.sha256"]);
        assert_eq!(executable.as_deref(), Some("new.exe"));
        assert_eq!(install_kind, InstallKind::PortableExe);
        assert_eq!(silent_args, Some(vec!["/S".into()]));
        assert!(platforms.contains_key(&TargetOs::Windows));

        let invalid = build_draft_app(
            Some(&base),
            "not-a-repo",
            "",
            "",
            "",
            "",
            "#58A6FF",
            "",
            "",
            InstallKind::Auto,
            TargetOs::Windows,
            &BTreeMap::new(),
        );
        assert!(invalid.is_err());
    }
}
