use super::{
    field_label, helper_caption, input_box, meta_kv, modal_header, primary_btn_stateful,
    secondary_btn, secondary_btn_stateful, wrap_centered_modal,
};
use crate::ui::{
    app::{AddAppDraft, ModalState, ShelfApp},
    theme::{
        ACCENT_STEEL, BG_CARD, BG_DEEPEST, BG_RAISED, BG_RAISED_HOVER, SEMANTIC_NEGATIVE,
        SEMANTIC_POSITIVE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, c, c_alpha, floating_shadow,
        hairline_default, hairline_hover, parse_hex_rgb, svg_icon, top_highlight_shadow,
    },
};
use gpui::{prelude::*, *};
use shelf::{
    core::{
        catalog::{self, CommunitySubmissionKind},
        model::{
            AppSource, CatalogApp, InstallKind, format_bytes, format_compact_count,
            normalize_repo_slug, unique_valid_app_id, validate_catalog_app,
        },
        storage,
    },
    platform,
};

const ACCENT_PALETTE: &[&str] = &[
    "#58A6FF", "#38BDF8", "#4CC38A", "#F59E0B", "#A78BFA", "#F472B6", "#E5484D",
];

const INSTALL_KINDS: &[InstallKind] = &[
    InstallKind::Auto,
    InstallKind::PortableExe,
    InstallKind::PortableZip,
    InstallKind::NsisInstaller,
    InstallKind::MsiInstaller,
];

fn parse_asset_patterns(raw: &str) -> Vec<String> {
    raw.split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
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
    let executable = if exe_trimmed.is_empty() {
        None
    } else {
        Some(exe_trimmed.to_string())
    };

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
            asset_patterns: parse_asset_patterns(asset_patterns_raw),
            exclude_patterns,
            checksum_patterns,
            executable,
            install_kind,
            silent_args,
        },
        user_added: true,
    };
    validate_catalog_app(&app)?;
    Ok(app)
}

pub(super) fn render_add_app_modal(draft: &AddAppDraft, cx: &mut Context<ShelfApp>) -> AnyElement {
    let is_edit = draft.editing_app_id.is_some();
    let probing = draft.probing;
    let probed_release = draft.probed_release.clone();
    let probed_app = draft.probed_app.clone();
    let probed_meta = draft.probed_meta.clone();
    let selected_accent = draft.accent.clone();
    let selected_kind = draft.install_kind;
    let show_advanced = draft.show_advanced;
    let can_save = if is_edit {
        !probing
    } else {
        probed_app.is_some() && !probing
    };
    let can_submit_community = !probing && (is_edit || probed_app.is_some());

    let dialog = div()
        .id("add-app-dialog")
        .w(px(520.))
        .max_w_full()
        .max_h(px(680.))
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
            if is_edit {
                "Edit personal app"
            } else {
                "Add to My Apps"
            },
            "close-add",
            cx,
        ))
        .child(
            div().text_size(px(12.)).text_color(c(TEXT_MUTED)).child(
                if is_edit {
                    "Changes apply locally on this device only"
                } else {
                    "Saved locally on this device — no approval needed. Press Enter to fetch."
                },
            ),
        )
        .child(
            div()
                .id("add-app-scroll")
                .flex_1()
                .overflow_y_scroll()
                .pr(px(4.))
                .flex()
                .flex_col()
                .gap(px(16.))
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
                                .child(primary_btn_stateful(
                                    "btn-probe-repo",
                                    if probing { "Fetching" } else { "Fetch" },
                                    probing,
                                    cx.listener(|s, _, _, cx| {
                                        s.trigger_add_modal_probe(cx);
                                    }),
                                )),
                        )
                        .when(!is_edit && probed_app.is_none() && !probing, |el| {
                            el.child(helper_caption(
                                "Enter a GitHub repo and press Enter or Fetch to enable saving",
                            ))
                        }),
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
                    let matched_asset = probed_release
                        .as_ref()
                        .and_then(|r| r.selected_asset.as_ref());
                    let asset_desc = matched_asset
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
                            .child(meta_kv("Icon", icon_status.0.to_string(), icon_status.1))
                            .when(matched_asset.is_none(), |box_el| {
                                box_el.child(
                                    div()
                                        .pt(px(4.))
                                        .text_size(px(11.))
                                        .text_color(c(TEXT_MUTED))
                                        .child("Expand Advanced below to set an asset filename pattern."),
                                )
                            }),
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
                        .id("add-advanced-toggle")
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(8.))
                        .bg(c(BG_RAISED))
                        .border_1()
                        .border_color(hairline_default())
                        .hover(|s| s.border_color(hairline_hover()))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let ModalState::AddApp(d) = &mut s.modal {
                                d.show_advanced = !d.show_advanced;
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .child(svg_icon(
                                    if show_advanced {
                                        "chevron-down"
                                    } else {
                                        "chevron-right"
                                    },
                                    14.,
                                    c(TEXT_SECONDARY),
                                ))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child("Advanced"),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(TEXT_MUTED))
                                .child("Asset pattern, executable, install type"),
                        ),
                )
                .when(show_advanced, |el| {
                    el.child(
                        div()
                            .p(px(16.))
                            .rounded(px(8.))
                            .bg(c(BG_DEEPEST))
                            .border_1()
                            .border_color(hairline_default())
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(field_label("Asset filename patterns (optional)"))
                                    .child(input_box(&draft.asset_pattern_input))
                                    .child(helper_caption(
                                        "Comma-separated globs like *win*x64*.zip to override auto-matching",
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(field_label("Executable filename (optional)"))
                                    .child(input_box(&draft.executable_input)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(field_label("Install type"))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .flex_wrap()
                                            .gap(px(6.))
                                            .children(INSTALL_KINDS.iter().copied().map(|kind| {
                                                let active = selected_kind == kind;
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "install-kind-{}",
                                                        kind.label()
                                                    )))
                                                    .h(px(28.))
                                                    .px(px(10.))
                                                    .rounded(px(6.))
                                                    .flex()
                                                    .items_center()
                                                    .text_size(px(12.))
                                                    .bg(if active {
                                                        c_alpha(ACCENT_STEEL, 0.16)
                                                    } else {
                                                        c(BG_RAISED)
                                                    })
                                                    .border_1()
                                                    .border_color(if active {
                                                        c(ACCENT_STEEL)
                                                    } else {
                                                        hairline_default()
                                                    })
                                                    .shadow(top_highlight_shadow())
                                                    .text_color(if active {
                                                        c(TEXT_PRIMARY)
                                                    } else {
                                                        c(TEXT_SECONDARY)
                                                    })
                                                    .hover(|s| {
                                                        s.bg(c(BG_RAISED_HOVER))
                                                            .text_color(c(TEXT_PRIMARY))
                                                    })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |s, _, _, cx| {
                                                        if let ModalState::AddApp(d) = &mut s.modal {
                                                            d.install_kind = kind;
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child(kind.label())
                                            })),
                                    ),
                            ),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(secondary_btn_stateful(
                    "add-submit-community",
                    "Submit to Community",
                    !can_submit_community,
                    cx.listener(|s, _, _, cx| {
                        let candidate = match read_draft_candidate(s, cx) {
                            Ok(app) => app,
                            Err(err) => {
                                s.set_toast(err, true);
                                cx.notify();
                                return;
                            }
                        };
                        match catalog::build_community_issue_url(
                            &candidate,
                            CommunitySubmissionKind::NewApp,
                        )
                        .and_then(|url| platform::open_url(&url))
                        {
                            Ok(()) => s.set_toast(
                                "Opened Community submission form on GitHub — maintainer review required",
                                false,
                            ),
                            Err(err) => s.set_toast(err, true),
                        }
                        cx.notify();
                    }),
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.))
                        .child(secondary_btn(
                            "add-cancel",
                            "Cancel",
                            cx.listener(|s, _, _, cx| {
                                s.modal = ModalState::None;
                                cx.notify();
                            }),
                        ))
                        .child(primary_btn_stateful(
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
                        )),
                ),
        );

    wrap_centered_modal("add", dialog, cx)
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
        &d.category_input.read(cx).value(),
        &d.icon_url_input.read(cx).value(),
        &d.accent,
        &d.asset_pattern_input.read(cx).value(),
        &d.executable_input.read(cx).value(),
        d.install_kind,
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
    use super::{build_draft_app, parse_asset_patterns};
    use shelf::core::model::{AppSource, CatalogApp, InstallKind};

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
            },
            user_added: true,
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
    fn build_draft_app_applies_overrides_and_preserves_hidden_source_fields() {
        let base = sample_base();
        let edited = build_draft_app(
            Some(&base),
            "https://github.com/owner/my-tool.git",
            "MyTool Pro",
            "Updated tagline",
            "DevTools",
            "https://example.com/new.png",
            "#4CC38A",
            "*x64*.zip, *win*.exe",
            "mytool.exe",
            InstallKind::PortableZip,
        )
        .unwrap();

        assert_eq!(edited.id, "my-tool");
        assert_eq!(edited.name, "MyTool Pro");
        assert_eq!(edited.tagline, "Updated tagline");
        assert_eq!(edited.category, "DevTools");
        assert_eq!(edited.accent, "#4CC38A");
        assert_eq!(
            edited.icon_url.as_deref(),
            Some("https://example.com/new.png")
        );
        assert!(edited.user_added);

        let AppSource::GithubRelease {
            repo,
            asset_patterns,
            exclude_patterns,
            checksum_patterns,
            executable,
            install_kind,
            silent_args,
        } = edited.source;
        assert_eq!(repo, "owner/my-tool");
        assert_eq!(asset_patterns, vec!["*x64*.zip", "*win*.exe"]);
        assert_eq!(exclude_patterns, vec!["*arm64*"]);
        assert_eq!(checksum_patterns, vec!["*.sha256"]);
        assert_eq!(executable.as_deref(), Some("mytool.exe"));
        assert_eq!(install_kind, InstallKind::PortableZip);
        assert_eq!(silent_args, Some(vec!["/S".into()]));

        // Rejects invalid repo, traversal executable, and insecure icon URL.
        assert!(
            build_draft_app(
                Some(&base),
                "bad-repo",
                "",
                "",
                "",
                "",
                "#58A6FF",
                "",
                "",
                InstallKind::Auto,
            )
            .is_err()
        );
        assert!(
            build_draft_app(
                Some(&base),
                "owner/my-tool",
                "",
                "",
                "",
                "",
                "#58A6FF",
                "",
                "../evil.exe",
                InstallKind::Auto,
            )
            .is_err()
        );
        assert!(
            build_draft_app(
                Some(&base),
                "owner/my-tool",
                "",
                "",
                "",
                "http://insecure.example.com/icon.png",
                "#58A6FF",
                "",
                "",
                InstallKind::Auto,
            )
            .is_err()
        );
    }
}
