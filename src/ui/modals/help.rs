use super::{close_modal_btn, helper_caption, primary_btn, secondary_btn, wrap_centered_modal};
use crate::ui::{
    app::{
        HelpSection, HelpState, HelpWorkflowKind, HelpWorkflowScope, ModalState, SettingsSection,
        ShelfApp,
    },
    motion,
    theme::{
        BG_CANVAS, BG_SELECTED, BG_SURFACE_SOFT, FONT_MONO, PRIMARY, RADIUS_FULL, RADIUS_LG,
        RADIUS_SM, SEMANTIC_POSITIVE, TEXT_INK, TEXT_MUTED, c, c_alpha, elevation_shadow,
        hairline_default, hairline_soft, svg_icon,
    },
};
use gpui::{prelude::*, *};
use shelf::{
    core::{github::GITHUB_CREATE_TOKEN_URL, self_update},
    platform,
};

const CONTRIBUTING_URL: &str = "https://github.com/devDocs404/Shelf/blob/main/CONTRIBUTING.md";
const MANIFEST_SCHEMA_URL: &str =
    "https://github.com/devDocs404/Shelf/blob/main/catalog/manifest-schema.json";

pub const EXAMPLE_SHELF_MANIFEST_JSON: &str = r##"{
  "schema_version": 1,
  "id": "my-app",
  "name": "MyApp",
  "tagline": "Fast native Windows utility for everyday tasks",
  "category": "Utilities",
  "accent": "#168D53",
  "icon": "assets/icon.png",
  "homepage": "https://github.com/owner/my-app",
  "installer": {
    "asset_patterns": ["*windows*x86_64*setup.exe"],
    "exclude_patterns": ["*arm64*", "*.sha256"],
    "checksum_patterns": ["*.sha256", "*checksums*"],
    "executable": "myapp.exe",
    "install_kind": "nsis_installer",
    "silent_args": ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
  }
}
"##;

pub(super) fn render_help_modal(
    app_state: &ShelfApp,
    state: HelpState,
    cx: &mut Context<ShelfApp>,
) -> AnyElement {
    let (section_title, section_subtitle) = match state.section {
        HelpSection::CatalogWorkflow => (
            "Catalog Workflow",
            "How adding and removing apps works for Self and Community catalogs.",
        ),
        HelpSection::CatalogStandards => (
            "Catalog Standards",
            "Checklist and starter files for Community catalog submissions.",
        ),
        HelpSection::CatalogTiers => (
            "Catalog Tiers",
            "Key differences between private local tracking and the shared catalog.",
        ),
        HelpSection::GitHubAccess => (
            "GitHub Access",
            "Token scope, capabilities, and OS-native encrypted storage.",
        ),
        HelpSection::PrivacyPolicy => (
            "Privacy & Policy",
            "How Shelf handles your data, network requests, and security.",
        ),
    };

    let body = match state.section {
        HelpSection::CatalogWorkflow => render_catalog_workflow(state, cx).into_any_element(),
        HelpSection::CatalogStandards => render_catalog_standards(cx).into_any_element(),
        HelpSection::CatalogTiers => render_catalog_tiers().into_any_element(),
        HelpSection::GitHubAccess => render_github_access(cx).into_any_element(),
        HelpSection::PrivacyPolicy => render_privacy_policy().into_any_element(),
    };

    let dialog = div()
        .id("help-dialog")
        .w(px(860.))
        .h(px(590.))
        .max_w_full()
        .max_h_full()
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
                .flex_1()
                .min_h_0()
                .flex()
                .flex_row()
                .child(
                    // Left sidebar (rounded_tl only; full-width footer sits below)
                    div()
                        .w(px(210.))
                        .flex_shrink_0()
                        .h_full()
                        .p(px(16.))
                        .rounded_tl(px(RADIUS_LG))
                        .bg(c(BG_SURFACE_SOFT))
                        .border_r_1()
                        .border_color(hairline_soft())
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .px(px(12.))
                                .pt(px(4.))
                                .pb(px(14.))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .size(px(26.))
                                        .rounded(px(8.))
                                        .bg(c_alpha(PRIMARY, 0.12))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(svg_icon("help-circle", 14., c(PRIMARY))),
                                )
                                .child(
                                    div()
                                        .text_size(px(17.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(TEXT_INK))
                                        .child("Help & Guide"),
                                ),
                        )
                        .child({
                            let idx = |sec: HelpSection| match sec {
                                HelpSection::CatalogWorkflow => 0.0f32,
                                HelpSection::CatalogStandards => 1.0,
                                HelpSection::CatalogTiers => 2.0,
                                HelpSection::GitHubAccess => 3.0,
                                HelpSection::PrivacyPolicy => 4.0,
                            };
                            let from_y = idx(app_state.prev_help_section) * 42.0;
                            let to_y = idx(state.section) * 42.0;
                            let pill_base = div()
                                .id("help-sidebar-pill")
                                .absolute()
                                .left_0()
                                .right_0()
                                .h(px(38.))
                                .rounded(px(RADIUS_SM))
                                .bg(c(BG_SELECTED))
                                .border_1()
                                .border_color(hairline_soft())
                                .shadow(elevation_shadow());
                            let pill: AnyElement = if app_state.modal_section_anim_gen > 0
                                && app_state.prev_help_section != state.section
                            {
                                pill_base
                                    .with_animation(
                                        ElementId::Name(
                                            format!(
                                                "help-pill-{}",
                                                app_state.modal_section_anim_gen
                                            )
                                            .into(),
                                        ),
                                        motion::timed(280, motion::apple_ease),
                                        move |el, t| el.top(px(motion::lerp(from_y, to_y, t))),
                                    )
                                    .into_any_element()
                            } else {
                                pill_base.top(px(to_y)).into_any_element()
                            };

                            div().relative().flex().flex_col().child(pill).child(
                                div()
                                    .relative()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .child(sidebar_item(
                                        "send",
                                        "Catalog Workflow",
                                        HelpSection::CatalogWorkflow,
                                        state,
                                        cx,
                                    ))
                                    .child(sidebar_item(
                                        "check-circle",
                                        "Catalog Standards",
                                        HelpSection::CatalogStandards,
                                        state,
                                        cx,
                                    ))
                                    .child(sidebar_item(
                                        "globe",
                                        "Catalog Tiers",
                                        HelpSection::CatalogTiers,
                                        state,
                                        cx,
                                    ))
                                    .child(sidebar_item(
                                        "github",
                                        "GitHub Access",
                                        HelpSection::GitHubAccess,
                                        state,
                                        cx,
                                    ))
                                    .child(sidebar_item(
                                        "shield",
                                        "Privacy & Policy",
                                        HelpSection::PrivacyPolicy,
                                        state,
                                        cx,
                                    )),
                            )
                        }),
                )
                .child(
                    // Right content pane
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px(px(24.))
                                .pt(px(16.))
                                .pb(px(12.))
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
                                                .text_size(px(18.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c(TEXT_INK))
                                                .child(section_title),
                                        )
                                        .child(helper_caption(section_subtitle)),
                                )
                                .child(close_modal_btn("close-help", cx)),
                        )
                        .child({
                            let animated_body: AnyElement = if app_state.modal_section_anim_gen > 0
                            {
                                div()
                                    .child(body)
                                    .with_animation(
                                        ElementId::Name(
                                            format!(
                                                "help-body-{}",
                                                app_state.modal_section_anim_gen
                                            )
                                            .into(),
                                        ),
                                        motion::timed(240, motion::apple_ease),
                                        |el, t| el.opacity(t).mt(px((1.0 - t) * 10.0)),
                                    )
                                    .into_any_element()
                            } else {
                                body
                            };
                            div()
                                .id("help-scroll-body")
                                .flex_1()
                                .min_h_0()
                                .min_w_0()
                                .overflow_y_scroll()
                                .p(px(22.))
                                .child(animated_body)
                        }),
                ),
        )
        .child(
            // Full-width bottom footer bar
            div()
                .h(px(58.))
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
                        .font_family(FONT_MONO)
                        .text_size(px(12.))
                        .text_color(c(TEXT_MUTED))
                        .child(format!(
                            "Shelf {} · SMH Labs",
                            self_update::current_version()
                        )),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(compact_btn(
                            "help-footer-close",
                            "Close",
                            cx.listener(|s, _, window, cx| {
                                s.close_modal(window, cx);
                                cx.notify();
                            }),
                        )),
                ),
        );

    wrap_centered_modal("help", app_state.modal_anim_gen, dialog, cx)
}

fn render_catalog_workflow(state: HelpState, cx: &mut Context<ShelfApp>) -> impl IntoElement {
    let steps: &[(&str, &str, &str, &str)] = match (state.workflow_scope, state.workflow_kind) {
        (HelpWorkflowScope::SelfApps, HelpWorkflowKind::Add) => &[
            (
                "1",
                "plus",
                "Paste a GitHub repository",
                "Open Add app → Add to My Apps and enter any public or private owner/repo slug or URL.",
            ),
            (
                "2",
                "search",
                "Auto-detect release & package",
                "Shelf fetches the repository icon, latest release metadata, and matching package for Windows, macOS, or Linux.",
            ),
            (
                "3",
                "sliders",
                "Adjust details if needed",
                "Edit the display name, category, tagline, or custom asset pattern before saving.",
            ),
            (
                "4",
                "check-circle",
                "Saved locally — no review",
                "Appears immediately under My Apps for one-click install and update checks on this device only.",
            ),
        ],
        (HelpWorkflowScope::Community, HelpWorkflowKind::Add) => &[
            (
                "1",
                "send",
                "Submit a request or PR",
                "Use Add app → Request for Community inside Shelf, or open a publisher PR with a root shelf.json manifest.",
            ),
            (
                "2",
                "code",
                "Automated CI validation",
                "GitHub Actions verifies public repo, SPDX license, schema, PNG icon dimensions, installer asset, and SHA-256 checksums.",
            ),
            (
                "3",
                "shield",
                "Maintainer confirmation",
                "SMH Labs maintainers (@devDocs404) inspect installer safety, silent install/uninstall, and confirm directly on the issue.",
            ),
            (
                "4",
                "globe",
                "Live catalog sync",
                "Merged into catalog/community.json and synced automatically to all Shelf users.",
            ),
        ],
        (HelpWorkflowScope::SelfApps, HelpWorkflowKind::Remove) => &[
            (
                "1",
                "more",
                "Open the app menu",
                "Click ··· on any personal app card or on its page and choose Remove.",
            ),
            (
                "2",
                "trash",
                "Choose list-only or uninstall",
                "Decide whether to remove the entry from My Apps only or delete its installed files and shortcuts too.",
            ),
            (
                "3",
                "check-circle",
                "Updated locally",
                "Changes apply only to your local Shelf configuration — GitHub repositories and the Community catalog are untouched.",
            ),
        ],
        (HelpWorkflowScope::Community, HelpWorkflowKind::Remove) => &[
            (
                "1",
                "flag",
                "Submit takedown in-app",
                "Click ··· → Request takedown on any Community app inside Shelf (or Hide app to hide it only on this PC).",
            ),
            (
                "2",
                "shield",
                "Verification & review",
                "Maintainers verify repository ownership for publisher withdrawals and review security or malware reports immediately.",
            ),
            (
                "3",
                "eye-off",
                "Delisted or security flag",
                "Approved entries move to removed_apps[]: delisted apps remain uninstallable or movable to My Apps; security removals warn users.",
            ),
        ],
    };

    let last_idx = steps.len().saturating_sub(1);

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(
            // Compact dual segmented switchers: Self/Community & Add/Remove
            div()
                .pb(px(14.))
                .border_b_1()
                .border_color(hairline_soft())
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .h(px(34.))
                        .p(px(3.))
                        .rounded(px(RADIUS_FULL))
                        .bg(c(BG_SURFACE_SOFT))
                        .border_1()
                        .border_color(hairline_soft())
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2.))
                        .child(seg_pill(
                            "wf-scope-self",
                            "Self",
                            state.workflow_scope == HelpWorkflowScope::SelfApps,
                            cx.listener(move |s, _, _, cx| {
                                s.modal_section_anim_gen = s.modal_section_anim_gen.wrapping_add(1);
                                s.modal = ModalState::Help(HelpState {
                                    workflow_scope: HelpWorkflowScope::SelfApps,
                                    ..state
                                });
                                cx.notify();
                            }),
                        ))
                        .child(seg_pill(
                            "wf-scope-community",
                            "Community",
                            state.workflow_scope == HelpWorkflowScope::Community,
                            cx.listener(move |s, _, _, cx| {
                                s.modal_section_anim_gen = s.modal_section_anim_gen.wrapping_add(1);
                                s.modal = ModalState::Help(HelpState {
                                    workflow_scope: HelpWorkflowScope::Community,
                                    ..state
                                });
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    div()
                        .h(px(34.))
                        .p(px(3.))
                        .rounded(px(RADIUS_FULL))
                        .bg(c(BG_SURFACE_SOFT))
                        .border_1()
                        .border_color(hairline_soft())
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2.))
                        .child(seg_pill(
                            "wf-kind-add",
                            "Add",
                            state.workflow_kind == HelpWorkflowKind::Add,
                            cx.listener(move |s, _, _, cx| {
                                s.modal_section_anim_gen = s.modal_section_anim_gen.wrapping_add(1);
                                s.modal = ModalState::Help(HelpState {
                                    workflow_kind: HelpWorkflowKind::Add,
                                    ..state
                                });
                                cx.notify();
                            }),
                        ))
                        .child(seg_pill(
                            "wf-kind-remove",
                            "Remove",
                            state.workflow_kind == HelpWorkflowKind::Remove,
                            cx.listener(move |s, _, _, cx| {
                                s.modal_section_anim_gen = s.modal_section_anim_gen.wrapping_add(1);
                                s.modal = ModalState::Help(HelpState {
                                    workflow_kind: HelpWorkflowKind::Remove,
                                    ..state
                                });
                                cx.notify();
                            }),
                        )),
                ),
        )
        .child(
            // Clean vertical timeline process flow
            div()
                .flex()
                .flex_col()
                .children(
                    steps
                        .iter()
                        .enumerate()
                        .map(|(idx, (num, icon, title, desc))| {
                            let is_last = idx == last_idx;
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(14.))
                                .child(
                                    div()
                                        .w(px(28.))
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .child(
                                            div()
                                                .size(px(26.))
                                                .flex_shrink_0()
                                                .rounded(px(RADIUS_FULL))
                                                .bg(c_alpha(PRIMARY, 0.12))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .font_family(FONT_MONO)
                                                .text_size(px(11.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c(PRIMARY))
                                                .child(*num),
                                        )
                                        .when(!is_last, |col| {
                                            col.child(
                                                div()
                                                    .flex_1()
                                                    .w(px(1.))
                                                    .my(px(4.))
                                                    .bg(hairline_default()),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .when(!is_last, |el| el.pb(px(18.)))
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(7.))
                                                .child(
                                                    div()
                                                        .text_size(px(14.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(c(TEXT_INK))
                                                        .child(*title),
                                                )
                                                .child(svg_icon(icon, 13., c(TEXT_MUTED))),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .line_height(px(19.))
                                                .text_color(c(TEXT_MUTED))
                                                .child(*desc),
                                        ),
                                )
                        }),
                ),
        )
}

fn render_catalog_standards(cx: &mut Context<ShelfApp>) -> impl IntoElement {
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "github",
            "Open-Source Repository",
            "Public GitHub repo with SPDX license and README.md.",
            "SPDX",
        ),
        (
            "code",
            "Root Manifest",
            "Valid shelf.json at repo root matching the manifest schema.",
            "shelf.json",
        ),
        (
            "grid",
            "Standardized App Icon",
            "Square PNG (128–512px, ≤ 512 KB) served over HTTPS.",
            "PNG ≤ 512 KB",
        ),
        (
            "download",
            "Cross-Platform Packages",
            "Windows NSIS/MSI, macOS DMG/App/PKG, or Linux AppImage/Tarball/DEB/RPM.",
            "Win / Mac / Linux",
        ),
        (
            "shield",
            "Integrity Checksum",
            "Companion SHA-256 checksum file on every GitHub Release.",
            "*.sha256",
        ),
        (
            "check-circle",
            "Clean Metadata",
            "Lowercase ID, plain tagline, zero secrets or local paths.",
            "No secrets",
        ),
    ];

    div()
        .flex()
        .flex_col()
        .child(
            // Compact single-line starter files & docs strip
            div()
                .pb(px(12.))
                .border_b_1()
                .border_color(hairline_soft())
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .id("std-download-shelf-json")
                        .h(px(30.))
                        .px(px(11.))
                        .rounded(px(RADIUS_FULL))
                        .bg(c_alpha(PRIMARY, 0.10))
                        .border_1()
                        .border_color(c_alpha(PRIMARY, 0.25))
                        .hover(|s| s.border_color(c(PRIMARY)))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(PRIMARY))
                        .on_click(cx.listener(|s, _, window, cx| {
                            s.download_example_shelf_manifest(window, cx);
                        }))
                        .child(svg_icon("download", 12., c(PRIMARY)))
                        .child("Download shelf.json"),
                )
                .child(
                    div()
                        .id("std-open-manifest-schema")
                        .h(px(30.))
                        .px(px(11.))
                        .rounded(px(RADIUS_FULL))
                        .bg(c(BG_SURFACE_SOFT))
                        .border_1()
                        .border_color(hairline_default())
                        .hover(|s| s.border_color(c(TEXT_INK)))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_INK))
                        .on_click(|_, _, _| {
                            let _ = platform::open_url(MANIFEST_SCHEMA_URL);
                        })
                        .child(svg_icon("code", 12., c(TEXT_INK)))
                        .child("Manifest schema")
                        .child(svg_icon("external-link", 11., c(TEXT_MUTED))),
                )
                .child(
                    div()
                        .id("std-open-contributing")
                        .h(px(30.))
                        .px(px(11.))
                        .rounded(px(RADIUS_FULL))
                        .bg(c(BG_SURFACE_SOFT))
                        .border_1()
                        .border_color(hairline_default())
                        .hover(|s| s.border_color(c(TEXT_INK)))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_INK))
                        .on_click(|_, _, _| {
                            let _ = platform::open_url(CONTRIBUTING_URL);
                        })
                        .child(svg_icon("info", 12., c(TEXT_INK)))
                        .child("CONTRIBUTING.md")
                        .child(svg_icon("external-link", 11., c(TEXT_MUTED))),
                ),
        )
        .children(
            rows.iter()
                .enumerate()
                .map(|(idx, (icon, title, desc, spec))| {
                    compact_list_row(
                        idx > 0,
                        icon,
                        c_alpha(SEMANTIC_POSITIVE, 0.10),
                        c(SEMANTIC_POSITIVE),
                        title,
                        desc,
                        Some(spec),
                    )
                }),
        )
}

fn render_catalog_tiers() -> impl IntoElement {
    let rows: &[(&str, &str, &str)] = &[
        (
            "Visibility",
            "Private to this device",
            "Shared with all Shelf users",
        ),
        (
            "Approval",
            "None — instant add",
            "CI checks & @devDocs404 review",
        ),
        (
            "Repositories",
            "Public or private repos",
            "Public open-source repos only",
        ),
        (
            "Packaging",
            "Portable .zip/.exe, NSIS, MSI",
            "NSIS or MSI x64 + checksums",
        ),
        (
            "Sync & Backup",
            "Manual JSON export/import",
            "Auto-synced catalog updates",
        ),
    ];

    div()
        .flex()
        .flex_col()
        .child(
            // Header row
            div()
                .pb(px(10.))
                .border_b_1()
                .border_color(hairline_default())
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.))
                .child(
                    div()
                        .w(px(130.))
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_MUTED))
                        .child("Feature"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_INK))
                        .child("Self (My Apps)"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(PRIMARY))
                        .child("Community"),
                ),
        )
        .children(rows.iter().enumerate().map(|(idx, (feat, self_val, comm_val))| {
            div()
                .py(px(13.))
                .when(idx > 0, |el| el.border_t_1().border_color(hairline_soft()))
                .flex()
                .flex_row()
                .items_start()
                .gap(px(12.))
                .child(
                    div()
                        .w(px(130.))
                        .flex_shrink_0()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_MUTED))
                        .child(*feat),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(c(TEXT_INK))
                        .child(*self_val),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(c(TEXT_INK))
                        .child(*comm_val),
                )
        }))
        .child(
            div()
                .pt(px(14.))
                .border_t_1()
                .border_color(hairline_soft())
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(c(TEXT_MUTED))
                .child(
                    "Mix both freely — hide any Community app locally in Settings, or promote a delisted installed app into My Apps.",
                ),
        )
}

fn render_github_access(cx: &mut Context<ShelfApp>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .child(list_row(
            false,
            "github",
            c_alpha(PRIMARY, 0.12),
            c(PRIMARY),
            "Classic Token Scope",
            "GitHub requires a classic token with public_repo to open Community requests and takedowns on devDocs404/Shelf. Fine-grained tokens cannot open issues on repos you do not own.",
            Some("public_repo"),
        ))
        .child(list_row(
            true,
            "check-circle",
            c_alpha(SEMANTIC_POSITIVE, 0.10),
            c(SEMANTIC_POSITIVE),
            "What It Unlocks",
            "In-app Community requests and takedown reports, private personal app repositories, and higher API rate limits.",
            Some("5,000 req/hr"),
        ))
        .child(list_row(
            true,
            "shield",
            c_alpha(SEMANTIC_POSITIVE, 0.10),
            c(SEMANTIC_POSITIVE),
            "OS-Native Secure Storage",
            "Stored in Windows DPAPI, macOS Keychain, or Linux Secret Service before saving. Replace or revoke anytime in Settings.",
            Some("Local only"),
        ))
        .child(
            div()
                .pt(px(18.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(primary_btn(
                    "help-create-token",
                    "Create token on GitHub",
                    |_, _, _| {
                        let _ = platform::open_url(GITHUB_CREATE_TOKEN_URL);
                    },
                ))
                .child(secondary_btn(
                    "help-open-github-settings",
                    "Open GitHub Settings",
                    cx.listener(|s, _, window, cx| {
                        s.open_settings_section(SettingsSection::GitHub, window, cx);
                        cx.notify();
                    }),
                )),
        )
}

fn render_privacy_policy() -> impl IntoElement {
    let rows: &[(&str, &str, &str)] = &[
        (
            "eye-off",
            "No telemetry or tracking",
            "Shelf collects zero analytics, crash reports, device identifiers, or usage metrics.",
        ),
        (
            "globe",
            "Direct connections only",
            "Network requests go strictly to GitHub (api.github.com, raw.githubusercontent.com, release downloads) and your custom catalog URL if configured.",
        ),
        (
            "shield",
            "Local data & OS keychain",
            "Settings, installed app records, icons, and caches stay on your device. GitHub tokens use Windows DPAPI, macOS Keychain, or Linux Secret Service and are omitted from backups.",
        ),
        (
            "check-circle",
            "HTTPS & checksum verification",
            "Only HTTPS URLs are allowed. Releases with companion SHA-256 checksum files are verified before installation.",
        ),
        (
            "code",
            "Open-source accountability",
            "Built by SMH Labs and maintained publicly at github.com/devDocs404/Shelf.",
        ),
    ];

    div()
        .flex()
        .flex_col()
        .children(rows.iter().enumerate().map(|(idx, (icon, title, desc))| {
            list_row(
                idx > 0,
                icon,
                c(BG_SURFACE_SOFT),
                c(TEXT_INK),
                title,
                desc,
                None,
            )
        }))
}

#[allow(clippy::too_many_arguments)]
fn list_row(
    with_border_top: bool,
    icon: &'static str,
    badge_bg: Rgba,
    icon_col: Rgba,
    title: &'static str,
    desc: &'static str,
    spec: Option<&'static str>,
) -> impl IntoElement {
    list_row_padded(
        12.,
        with_border_top,
        icon,
        badge_bg,
        icon_col,
        title,
        desc,
        spec,
    )
}

#[allow(clippy::too_many_arguments)]
fn compact_list_row(
    with_border_top: bool,
    icon: &'static str,
    badge_bg: Rgba,
    icon_col: Rgba,
    title: &'static str,
    desc: &'static str,
    spec: Option<&'static str>,
) -> impl IntoElement {
    list_row_padded(
        9.,
        with_border_top,
        icon,
        badge_bg,
        icon_col,
        title,
        desc,
        spec,
    )
}

#[allow(clippy::too_many_arguments)]
fn list_row_padded(
    pad_y: f32,
    with_border_top: bool,
    icon: &'static str,
    badge_bg: Rgba,
    icon_col: Rgba,
    title: &'static str,
    desc: &'static str,
    spec: Option<&'static str>,
) -> impl IntoElement {
    div()
        .py(px(pad_y))
        .when(with_border_top, |el| {
            el.border_t_1().border_color(hairline_soft())
        })
        .flex()
        .flex_row()
        .items_start()
        .gap(px(12.))
        .child(
            div()
                .size(px(28.))
                .flex_shrink_0()
                .rounded(px(8.))
                .bg(badge_bg)
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon(icon, 14., icon_col)),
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
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_INK))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(c(TEXT_MUTED))
                        .child(desc),
                ),
        )
        .when_some(spec, |el, s| {
            el.child(
                div()
                    .flex_shrink_0()
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(px(RADIUS_FULL))
                    .bg(c(BG_SURFACE_SOFT))
                    .border_1()
                    .border_color(hairline_default())
                    .font_family(FONT_MONO)
                    .text_size(px(11.))
                    .text_color(c(TEXT_MUTED))
                    .child(s),
            )
        })
}

fn seg_pill(
    id: &'static str,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(26.))
        .px(px(12.))
        .rounded(px(RADIUS_FULL))
        .when(active, |s| s.bg(c(BG_SELECTED)).shadow(elevation_shadow()))
        .flex()
        .items_center()
        .text_size(px(12.))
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

fn sidebar_item(
    icon: &'static str,
    label: &'static str,
    target: HelpSection,
    state: HelpState,
    cx: &mut Context<ShelfApp>,
) -> impl IntoElement {
    let active = state.section == target;
    div()
        .id(SharedString::from(format!("help-nav-{label}")))
        .h(px(38.))
        .px(px(12.))
        .rounded(px(10.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .text_size(px(13.))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if active { c(TEXT_INK) } else { c(TEXT_MUTED) })
        .hover(|s| s.text_color(c(TEXT_INK)))
        .cursor_pointer()
        .on_click(cx.listener(move |s, _, _, cx| {
            if state.section != target {
                s.prev_help_section = state.section;
                s.modal_section_anim_gen = s.modal_section_anim_gen.wrapping_add(1);
                s.modal = ModalState::Help(HelpState {
                    section: target,
                    ..state
                });
            }
            cx.notify();
        }))
        .child(svg_icon(
            icon,
            15.,
            if active { c(PRIMARY) } else { c(TEXT_MUTED) },
        ))
        .child(label)
}

fn compact_btn(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(34.))
        .px(px(14.))
        .rounded(px(RADIUS_SM))
        .bg(c(BG_CANVAS))
        .border_1()
        .border_color(hairline_default())
        .hover(|s| s.bg(c(BG_SURFACE_SOFT)).border_color(c(TEXT_INK)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_INK))
        .on_click(on_click)
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::EXAMPLE_SHELF_MANIFEST_JSON;
    use shelf::core::model::{ShelfManifest, validate_shelf_manifest};

    #[test]
    fn example_shelf_manifest_is_schema_valid() {
        let manifest: ShelfManifest = serde_json::from_str(EXAMPLE_SHELF_MANIFEST_JSON).unwrap();
        assert!(validate_shelf_manifest(&manifest).is_ok());
    }
}
