use gpui::{
    AssetSource, BoxShadow, Div, Hsla, ParentElement, Result, Rgba, SharedString, Styled, Svg, div,
    point, px, rgb, rgba, svg,
};
use gpui_component::Theme;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use suite_tokens::{App as SuiteApp, Mode as SuiteMode, palette as suite_palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorToken(u8);

pub const BG_DEEPEST: ColorToken = ColorToken(0);
pub const BG_PAGE: ColorToken = ColorToken(1);
pub const BG_CARD: ColorToken = ColorToken(2);
pub const BG_CARD_HOVER: ColorToken = ColorToken(3);
pub const BG_RAISED: ColorToken = ColorToken(4);
pub const BG_RAISED_HOVER: ColorToken = ColorToken(5);
pub const BG_RAISED_ACTIVE: ColorToken = ColorToken(6);

pub const TEXT_PRIMARY: ColorToken = ColorToken(7);
pub const TEXT_SECONDARY: ColorToken = ColorToken(8);
pub const TEXT_MUTED: ColorToken = ColorToken(9);

pub const PRIMARY_BTN_BG: ColorToken = ColorToken(10);
pub const PRIMARY_BTN_HOVER: ColorToken = ColorToken(11);
pub const PRIMARY_BTN_ACTIVE: ColorToken = ColorToken(12);
pub const PRIMARY_BTN_TEXT: ColorToken = ColorToken(13);

pub const ACCENT_STEEL: ColorToken = ColorToken(14);
pub const ACCENT_STAR: ColorToken = ColorToken(15);

pub const SEMANTIC_POSITIVE: ColorToken = ColorToken(16);
pub const SEMANTIC_NEGATIVE: ColorToken = ColorToken(17);

static LIGHT_MODE: AtomicBool = AtomicBool::new(false);

pub fn is_light() -> bool {
    LIGHT_MODE.load(Ordering::Relaxed)
}

#[cfg(windows)]
pub fn detect_system_light_theme() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
        .encode_utf16()
        .collect();
    let value: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    rc == 0 && data != 0
}

#[cfg(not(windows))]
pub fn detect_system_light_theme() -> bool {
    false
}

/// Refreshes cached OS light/dark state; returns `true` if the mode changed.
pub fn refresh_system_theme() -> bool {
    let next = detect_system_light_theme();
    LIGHT_MODE.swap(next, Ordering::Relaxed) != next
}

pub fn active_palette() -> suite_tokens::Palette {
    let mode = if is_light() {
        SuiteMode::Light
    } else {
        SuiteMode::Dark
    };
    suite_palette(SuiteApp::Shelf, mode)
}

fn token_hex(tok: ColorToken, p: &suite_tokens::Palette) -> u32 {
    match tok.0 {
        0 | 1 => p.bg,
        2 | 6 => p.surface,
        3 | 4 => p.surface_2,
        5 => p.surface_3,
        7 => p.text,
        8 => p.text_2,
        9 => p.text_3,
        10 => p.accent_fill,
        11 => p.accent_text,
        12 => p.accent,
        13 => p.on_accent,
        14 => p.accent_text,
        15 => p.signal,
        16 => p.ok,
        17 => p.error,
        _ => p.text,
    }
}

/// Authentic GitHub Linguist color for primary repository language dots.
pub fn language_color(lang: &str) -> Rgba {
    let hex = match lang.trim().to_ascii_lowercase().as_str() {
        "rust" => 0xDEA584,
        "c#" => 0x178600,
        "dart" => 0x00B4AB,
        "c" => 0x788496,
        "c++" => 0xF34B7D,
        "typescript" => 0x3178C6,
        "javascript" => 0xF1E05A,
        "python" => 0x3572A5,
        "go" => 0x00ADD8,
        "shell" | "bash" => 0x89E051,
        "powershell" => 0x4C8DFF,
        "java" => 0xB07219,
        "kotlin" => 0xA97BFF,
        "swift" => 0xF05138,
        "zig" => 0xEC915C,
        _ => return c(ACCENT_STEEL),
    };
    rgb(hex)
}

pub const FONT_UI: &str = suite_tokens::font::SANS;
pub const FONT_MONO: &str = suite_tokens::font::MONO;

pub fn c(tok: ColorToken) -> Rgba {
    let p = active_palette();
    rgb(token_hex(tok, &p))
}

pub fn c_alpha(tok: ColorToken, alpha: f32) -> Rgba {
    let mut r = c(tok);
    r.a = alpha.clamp(0.0, 1.0);
    r
}

pub fn hairline_default() -> Rgba {
    rgb(active_palette().border)
}

pub fn hairline_hover() -> Rgba {
    rgb(active_palette().border_strong)
}

pub fn top_highlight_shadow() -> Vec<BoxShadow> {
    if is_light() {
        return Vec::new();
    }
    vec![BoxShadow {
        color: Hsla::from(c_alpha(TEXT_PRIMARY, 0.06)),
        offset: point(px(0.), px(1.)),
        blur_radius: px(0.),
        spread_radius: px(0.),
    }]
}

pub fn floating_shadow() -> Vec<BoxShadow> {
    if !is_light() {
        return Vec::new();
    }
    vec![BoxShadow {
        color: Hsla::from(rgba(0x1414131A)),
        offset: point(px(0.), px(4.)),
        blur_radius: px(12.),
        spread_radius: px(0.),
    }]
}

pub fn parse_hex_rgb(hex: &str) -> Rgba {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6
        && let Ok(val) = u32::from_str_radix(clean, 16)
    {
        return rgb(val);
    }
    c(ACCENT_STEEL)
}

pub fn with_alpha(mut color: Rgba, alpha: f32) -> Rgba {
    color.a = alpha.clamp(0.0, 1.0);
    color
}

pub fn overlay_backdrop() -> Rgba {
    rgba(0x00000099)
}

/// Unified 1.5-stroke line icon rendered in the active text role color.
pub fn svg_icon(name: &'static str, size_px: f32, color: Rgba) -> Svg {
    svg()
        .path(name)
        .size(px(size_px))
        .text_color(color)
        .flex_shrink_0()
}

/// Small physical keycap badge (4px radius, hairline border, monospace label).
pub fn keycap(label: &'static str) -> Div {
    div()
        .h(px(20.))
        .px(px(6.))
        .rounded(px(4.))
        .bg(c(BG_DEEPEST))
        .border_1()
        .border_color(hairline_default())
        .flex()
        .items_center()
        .justify_center()
        .font_family(FONT_MONO)
        .text_size(px(11.))
        .text_color(c(TEXT_MUTED))
        .child(label)
}

pub fn configure_gpui_theme(cx: &mut gpui::App) {
    static FONTS_LOADED: OnceLock<()> = OnceLock::new();
    FONTS_LOADED.get_or_init(|| {
        let _ = cx.text_system().add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../../vendor/suite-tokens/fonts/Geist.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!(
                "../../vendor/suite-tokens/fonts/GeistMono.ttf"
            )),
        ]);
    });
    LIGHT_MODE.store(detect_system_light_theme(), Ordering::Relaxed);
    let p = active_palette();

    let theme = Theme::global_mut(cx);
    theme.font_family = FONT_UI.into();
    theme.mono_font_family = FONT_MONO.into();
    theme.colors.background = Hsla::from(rgb(p.bg));
    theme.colors.foreground = Hsla::from(rgb(p.text));
    theme.colors.muted_foreground = Hsla::from(rgb(p.text_3));
    theme.colors.border = Hsla::from(rgb(p.border));
    theme.colors.input = Hsla::from(rgb(p.surface_2));
    theme.colors.caret = Hsla::from(rgb(p.accent));
    theme.colors.selection = Hsla::from(rgba(p.accent_soft_rgba));
    theme.colors.secondary = Hsla::from(rgb(p.surface_2));
    theme.colors.secondary_hover = Hsla::from(rgb(p.surface_3));
    theme.colors.secondary_foreground = Hsla::from(rgb(p.text));
    theme.colors.title_bar = Hsla::from(rgb(p.bg));
    theme.colors.title_bar_border = Hsla::from(rgb(p.border));
    theme.colors.popover = Hsla::from(rgb(p.surface));
    theme.colors.popover_foreground = Hsla::from(rgb(p.text));
    theme.colors.scrollbar_thumb = Hsla::from(rgb(p.surface_3));
    theme.colors.scrollbar_thumb_hover = Hsla::from(rgb(p.border_strong));
}

pub struct ShelfAssets;

impl AssetSource for ShelfAssets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        Ok(icon_bytes(path).map(std::borrow::Cow::Borrowed))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

pub fn icon_bytes(path: &str) -> Option<&'static [u8]> {
    macro_rules! outline {
        ($content:literal) => {
            concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">"#,
                $content,
                "</svg>"
            )
            .as_bytes()
        };
    }

    let normalized = path
        .strip_prefix("icons/")
        .unwrap_or(path)
        .strip_suffix(".svg")
        .unwrap_or(path);

    Some(match normalized {
        "shelf-logo" => outline!(
            r#"<rect x="4" y="5" width="7" height="6" rx="1.5"/><rect x="13" y="3" width="7" height="6" rx="1.5"/><path d="M15.5 6.5 16.5 5.5 17.5 6.5"/><line x1="3" y1="13" x2="21" y2="13"/><rect x="4.5" y="15.5" width="4" height="3.5" rx="0.8"/><rect x="10" y="15.5" width="4" height="3.5" rx="0.8"/><rect x="15.5" y="15.5" width="4" height="3.5" rx="0.8"/><line x1="3" y1="21" x2="21" y2="21"/>"#
        ),
        "search" => outline!(r#"<circle cx="11" cy="11" r="7"/><path d="m21 21-4.3-4.3"/>"#),
        "refresh" => outline!(
            r#"<path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/>"#
        ),
        "settings" => outline!(
            r#"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>"#
        ),
        "plus" => outline!(r#"<path d="M12 5v14M5 12h14"/>"#),
        "more" => outline!(
            r#"<circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/>"#
        ),
        "grid" => outline!(
            r#"<rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><rect x="14" y="14" width="7" height="7" rx="1"/>"#
        ),
        "list" => outline!(r#"<path d="M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01"/>"#),
        "download" => outline!(
            r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/>"#
        ),
        "trash" => outline!(
            r#"<polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>"#
        ),
        "folder" => outline!(
            r#"<path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/>"#
        ),
        "external-link" => outline!(
            r#"<path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/><polyline points="15 3 21 3 21 9"/><line x1="10" y1="14" x2="21" y2="3"/>"#
        ),
        "arrow-up" => outline!(
            r#"<circle cx="12" cy="12" r="10"/><polyline points="16 12 12 8 8 12"/><line x1="12" y1="16" x2="12" y2="8"/>"#
        ),
        "x" => outline!(
            r#"<line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/>"#
        ),
        "play" => outline!(r#"<polygon points="6 4 20 12 6 20 6 4"/>"#),
        "github" => outline!(
            r#"<path d="M15 22v-4a4.8 4.8 0 0 0-1-3.5c3 0 6-2 6-5.5.08-1.25-.27-2.48-1-3.5.28-1.15.28-2.35 0-3.5 0 0-1 0-3 1.5-2.64-.5-5.36-.5-8 0C6 2 5 2 5 2c-.3 1.15-.3 2.35 0 3.5A5.403 5.403 0 0 0 4 9c0 3.5 3 5.5 6 5.5-.39.49-.68 1.05-.85 1.65-.17.6-.22 1.23-.15 1.85v4"/><path d="M9 18c-4.51 2-5-2-7-2"/>"#
        ),
        "shortcut" => outline!(
            r#"<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>"#
        ),
        "info" => outline!(
            r#"<circle cx="12" cy="12" r="10"/><line x1="12" y1="16" x2="12" y2="12"/><line x1="12" y1="8" x2="12.01" y2="8"/>"#
        ),
        "star" => outline!(
            r#"<polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/>"#
        ),
        "git-fork" => outline!(
            r#"<circle cx="12" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><circle cx="18" cy="6" r="3"/><path d="M18 9v2c0 .6-.4 1-1 1H7c-.6 0-1-.4-1-1V9"/><path d="M12 12v3"/>"#
        ),
        "scale" => outline!(
            r#"<path d="m16 16 3-8 3 8c-.87.65-1.92 1-3 1s-2.13-.35-3-1Z"/><path d="m2 16 3-8 3 8c-.87.65-1.92 1-3 1s-2.13-.35-3-1Z"/><path d="M7 21h10"/><path d="M12 3v18"/><path d="M3 7h2c2 0 5-1 7-2 2 1 5 2 7 2h2"/>"#
        ),
        "code" => {
            outline!(r#"<polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/>"#)
        }
        "chevron-right" => outline!(r#"<polyline points="9 18 15 12 9 6"/>"#),
        "chevron-down" => outline!(r#"<polyline points="6 9 12 15 18 9"/>"#),
        "shield" => outline!(r#"<path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/>"#),
        "edit" => outline!(
            r#"<path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 1 1 3 3L7 19l-4 1 1-4 12.5-12.5z"/>"#
        ),
        "eye-off" => outline!(
            r#"<path d="M17.94 17.94A10.07 10.07 0 0 1 12 20c-7 0-11-8-11-8a18.45 18.45 0 0 1 5.06-5.94"/><path d="M9.9 4.24A9.12 9.12 0 0 1 12 4c7 0 11 8 11 8a18.5 18.5 0 0 1-2.16 3.19"/><line x1="1" y1="1" x2="23" y2="23"/>"#
        ),
        "window-minimize" => outline!(r#"<line x1="5" y1="12" x2="19" y2="12"/>"#),
        "window-maximize" => outline!(r#"<rect x="5" y="5" width="14" height="14" rx="1"/>"#),
        "window-restore" => outline!(
            r#"<rect x="8" y="4" width="12" height="12" rx="1"/><path d="M4 8v11a1 1 0 0 0 1 1h11"/>"#
        ),
        "window-close" => outline!(
            r#"<line x1="6" y1="6" x2="18" y2="18"/><line x1="18" y1="6" x2="6" y2="18"/>"#
        ),
        _ => return None,
    })
}
