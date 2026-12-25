use gpui::{
    AssetSource, BoxShadow, Hsla, Result, Rgba, SharedString, Styled, Svg, point, px, rgb, rgba,
    svg,
};
use gpui_component::Theme;
use shelf::core::model::ThemeMode;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DesignPalette {
    pub canvas: u32,
    pub surface_soft: u32,
    pub surface_strong: u32,
    pub hairline: u32,
    pub hairline_soft: u32,
    pub border_strong: u32,
    pub ink: u32,
    pub body: u32,
    pub muted: u32,
    pub muted_soft: u32,
    pub primary: u32,
    pub primary_active: u32,
    pub primary_disabled: u32,
    pub on_primary: u32,
    pub ink_btn_bg: u32,
    pub ink_btn_hover: u32,
    pub ink_btn_text: u32,
    pub error: u32,
    pub error_hover: u32,
    pub success: u32,
    pub star: u32,
}

/// Exact `DESIGN.md` light palette — pure white canvas, deep ink, and Rausch accent.
pub const LIGHT_PALETTE: DesignPalette = DesignPalette {
    canvas: 0xFFFFFF,
    surface_soft: 0xF7F7F7,
    surface_strong: 0xF2F2F2,
    hairline: 0xDDDDDD,
    hairline_soft: 0xEBEBEB,
    border_strong: 0xC1C1C1,
    ink: 0x222222,
    body: 0x3F3F3F,
    muted: 0x6A6A6A,
    muted_soft: 0x929292,
    primary: 0xFF385C,
    primary_active: 0xE00B41,
    primary_disabled: 0xFFD1DA,
    on_primary: 0xFFFFFF,
    ink_btn_bg: 0x222222,
    ink_btn_hover: 0x3F3F3F,
    ink_btn_text: 0xFFFFFF,
    error: 0xC13515,
    error_hover: 0xB32505,
    success: 0x1F7A4C,
    star: 0x222222,
};

/// Neutral dark companion palette paired with Rausch accent.
pub const DARK_PALETTE: DesignPalette = DesignPalette {
    canvas: 0x111111,
    surface_soft: 0x1B1B1B,
    surface_strong: 0x262626,
    hairline: 0x323232,
    hairline_soft: 0x242424,
    border_strong: 0x4A4A4A,
    ink: 0xF5F5F5,
    body: 0xD4D4D4,
    muted: 0x9A9A9A,
    muted_soft: 0x707070,
    primary: 0xFF385C,
    primary_active: 0xE00B41,
    primary_disabled: 0x5C2230,
    on_primary: 0xFFFFFF,
    ink_btn_bg: 0xF5F5F5,
    ink_btn_hover: 0xE0E0E0,
    ink_btn_text: 0x111111,
    error: 0xEF4444,
    error_hover: 0xF87171,
    success: 0x4CC38A,
    star: 0xF5F5F5,
};

pub const WIN_CLOSE_HOVER: u32 = 0xE81123;
pub const WIN_CLOSE_ACTIVE: u32 = 0xC50F1F;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorToken(u8);

pub const BG_CANVAS: ColorToken = ColorToken(0);
pub const BG_SURFACE_SOFT: ColorToken = ColorToken(1);
pub const BG_SURFACE_STRONG: ColorToken = ColorToken(2);

pub const TEXT_INK: ColorToken = ColorToken(3);
pub const TEXT_BODY: ColorToken = ColorToken(4);
pub const TEXT_MUTED: ColorToken = ColorToken(5);

pub const PRIMARY: ColorToken = ColorToken(7);
pub const PRIMARY_ACTIVE: ColorToken = ColorToken(8);
pub const PRIMARY_DISABLED: ColorToken = ColorToken(9);
pub const ON_PRIMARY: ColorToken = ColorToken(10);

pub const INK_BTN_BG: ColorToken = ColorToken(11);
pub const INK_BTN_HOVER: ColorToken = ColorToken(12);
pub const INK_BTN_TEXT: ColorToken = ColorToken(13);

pub const ACCENT_STAR: ColorToken = ColorToken(14);
pub const SEMANTIC_POSITIVE: ColorToken = ColorToken(15);
pub const SEMANTIC_NEGATIVE: ColorToken = ColorToken(16);
pub const SEMANTIC_NEGATIVE_HOVER: ColorToken = ColorToken(17);

pub const RADIUS_SM: f32 = 8.0;
pub const RADIUS_MD: f32 = 14.0;
pub const RADIUS_LG: f32 = 20.0;
pub const RADIUS_FULL: f32 = 9999.0;

pub const FONT_UI: &str = suite_tokens::font::SANS;
pub const FONT_MONO: &str = suite_tokens::font::MONO;

static LIGHT_MODE: AtomicBool = AtomicBool::new(true);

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
    let mut data: u32 = 1;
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
    if rc == 0 { data != 0 } else { true }
}

#[cfg(not(windows))]
pub fn detect_system_light_theme() -> bool {
    true
}

/// Applies the selected `ThemeMode`; returns `true` if the resolved light/dark state changed.
pub fn apply_theme_mode(mode: ThemeMode) -> bool {
    let next_light = match mode {
        ThemeMode::Light => true,
        ThemeMode::Dark => false,
        ThemeMode::System => detect_system_light_theme(),
    };
    LIGHT_MODE.swap(next_light, Ordering::Relaxed) != next_light
}

pub fn active_palette() -> DesignPalette {
    if is_light() {
        LIGHT_PALETTE
    } else {
        DARK_PALETTE
    }
}

fn token_hex(tok: ColorToken, p: &DesignPalette) -> u32 {
    match tok.0 {
        0 => p.canvas,
        1 => p.surface_soft,
        2 => p.surface_strong,
        3 => p.ink,
        4 => p.body,
        5 => p.muted,
        6 => p.muted_soft,
        7 => p.primary,
        8 => p.primary_active,
        9 => p.primary_disabled,
        10 => p.on_primary,
        11 => p.ink_btn_bg,
        12 => p.ink_btn_hover,
        13 => p.ink_btn_text,
        14 => p.star,
        15 => p.success,
        16 => p.error,
        17 => p.error_hover,
        _ => p.ink,
    }
}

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
    rgb(active_palette().hairline)
}

pub fn hairline_soft() -> Rgba {
    rgb(active_palette().hairline_soft)
}

/// Single `DESIGN.md` elevation tier used on hovered cards, the search pill, menus, and modals.
pub fn elevation_shadow() -> Vec<BoxShadow> {
    if is_light() {
        vec![
            BoxShadow {
                color: Hsla::from(rgba(0x00000005)),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(1.),
            },
            BoxShadow {
                color: Hsla::from(rgba(0x0000000A)),
                offset: point(px(0.), px(2.)),
                blur_radius: px(6.),
                spread_radius: px(0.),
            },
            BoxShadow {
                color: Hsla::from(rgba(0x0000001A)),
                offset: point(px(0.), px(4.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
            },
        ]
    } else {
        vec![
            BoxShadow {
                color: Hsla::from(rgba(0x00000040)),
                offset: point(px(0.), px(2.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
            },
            BoxShadow {
                color: Hsla::from(rgba(0x00000066)),
                offset: point(px(0.), px(6.)),
                blur_radius: px(16.),
                spread_radius: px(0.),
            },
        ]
    }
}

/// Global modal backdrop scrim (`#000000` at 50% opacity per `DESIGN.md`).
pub fn overlay_backdrop() -> Rgba {
    rgba(0x00000080)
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
        "javascript" => 0xD9B926,
        "python" => 0x3572A5,
        "go" => 0x00ADD8,
        "shell" | "bash" => 0x57AB3A,
        "powershell" => 0x3A6FD8,
        "java" => 0xB07219,
        "kotlin" => 0x8F63E0,
        "swift" => 0xE04E35,
        "zig" => 0xD97D45,
        _ => return c(TEXT_MUTED),
    };
    rgb(hex)
}

pub fn parse_hex_rgb(hex: &str) -> Rgba {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6
        && let Ok(val) = u32::from_str_radix(clean, 16)
    {
        return rgb(val);
    }
    c(TEXT_INK)
}

pub fn with_alpha(mut color: Rgba, alpha: f32) -> Rgba {
    color.a = alpha.clamp(0.0, 1.0);
    color
}

/// Unified 1.5-stroke line icon rendered in the active text role color.
pub fn svg_icon(name: &'static str, size_px: f32, color: Rgba) -> Svg {
    svg()
        .path(name)
        .size(px(size_px))
        .text_color(color)
        .flex_shrink_0()
}

pub fn configure_gpui_theme(cx: &mut gpui::App, mode: ThemeMode) {
    static FONTS_LOADED: OnceLock<()> = OnceLock::new();
    FONTS_LOADED.get_or_init(|| {
        let _ = cx.text_system().add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../../vendor/suite-tokens/fonts/Geist.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!(
                "../../vendor/suite-tokens/fonts/GeistMono.ttf"
            )),
        ]);
    });
    let _ = apply_theme_mode(mode);
    let p = active_palette();

    let theme = Theme::global_mut(cx);
    theme.font_family = FONT_UI.into();
    theme.mono_font_family = FONT_MONO.into();
    theme.colors.background = Hsla::from(rgb(p.canvas));
    theme.colors.foreground = Hsla::from(rgb(p.ink));
    theme.colors.muted_foreground = Hsla::from(rgb(p.muted));
    theme.colors.border = Hsla::from(rgb(p.hairline));
    theme.colors.input = Hsla::from(rgb(p.canvas));
    theme.colors.caret = Hsla::from(rgb(p.ink));
    theme.colors.selection = Hsla::from(rgba(0xFF385C24));
    theme.colors.secondary = Hsla::from(rgb(p.surface_soft));
    theme.colors.secondary_hover = Hsla::from(rgb(p.surface_strong));
    theme.colors.secondary_foreground = Hsla::from(rgb(p.ink));
    theme.colors.title_bar = Hsla::from(rgb(p.canvas));
    theme.colors.title_bar_border = Hsla::from(rgb(p.hairline_soft));
    theme.colors.popover = Hsla::from(rgb(p.canvas));
    theme.colors.popover_foreground = Hsla::from(rgb(p.ink));
    theme.colors.scrollbar_thumb = Hsla::from(rgb(p.hairline));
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
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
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
        "sliders" => outline!(
            r#"<line x1="4" y1="21" x2="4" y2="14"/><line x1="4" y1="10" x2="4" y2="3"/><line x1="12" y1="21" x2="12" y2="12"/><line x1="12" y1="8" x2="12" y2="3"/><line x1="20" y1="21" x2="20" y2="16"/><line x1="20" y1="12" x2="20" y2="3"/><line x1="1" y1="14" x2="7" y2="14"/><line x1="9" y1="8" x2="15" y2="8"/><line x1="17" y1="16" x2="23" y2="16"/>"#
        ),
        "database" => outline!(
            r#"<ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M21 12c0 1.66-4 3-9 3s-9-1.34-9-3"/><path d="M3 5v14c0 1.66 4 3 9 3s9-1.34 9-3V5"/>"#
        ),
        "hard-drive" => outline!(
            r#"<line x1="22" y1="12" x2="2" y2="12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/><line x1="6" y1="16" x2="6.01" y2="16"/><line x1="10" y1="16" x2="10.01" y2="16"/>"#
        ),
        "sun" => outline!(
            r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/>"#
        ),
        "moon" => outline!(r#"<path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/>"#),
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
        "help-circle" => outline!(
            r#"<circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><line x1="12" y1="17" x2="12.01" y2="17"/>"#
        ),
        "send" => outline!(
            r#"<line x1="22" y1="2" x2="11" y2="13"/><polygon points="22 2 15 22 11 13 2 9 22 2"/>"#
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
        "flag" => outline!(
            r#"<path d="M4 15s1-1 4-1 5 2 8 2 4-1 4-1V3s-1 1-4 1-5-2-8-2-4 1-4 1z"/><line x1="4" y1="22" x2="4" y2="15"/>"#
        ),
        "alert-triangle" => outline!(
            r#"<path d="M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"/><line x1="12" y1="9" x2="12" y2="13"/><line x1="12" y1="17" x2="12.01" y2="17"/>"#
        ),
        "globe" => outline!(
            r#"<circle cx="12" cy="12" r="10"/><line x1="2" y1="12" x2="22" y2="12"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/>"#
        ),
        "keyboard" => outline!(
            r#"<rect x="2" y="4" width="20" height="16" rx="2"/><path d="M6 8h.001M10 8h.001M14 8h.001M18 8h.001M8 12h.001M12 12h.001M16 12h.001M7 16h10"/>"#
        ),
        "check-circle" => outline!(
            r#"<circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/>"#
        ),
        "compass" => outline!(
            r#"<circle cx="12" cy="12" r="10"/><polygon points="16.24 7.76 14.12 14.12 7.76 16.24 9.88 9.88 16.24 7.76"/>"#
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

#[cfg(test)]
mod tests {
    use super::{DARK_PALETTE, LIGHT_PALETTE, apply_theme_mode, is_light};
    use shelf::core::model::ThemeMode;

    #[test]
    fn design_md_light_palette_matches_exact_hex_tokens() {
        assert_eq!(LIGHT_PALETTE.canvas, 0xFFFFFF);
        assert_eq!(LIGHT_PALETTE.surface_soft, 0xF7F7F7);
        assert_eq!(LIGHT_PALETTE.surface_strong, 0xF2F2F2);
        assert_eq!(LIGHT_PALETTE.ink, 0x222222);
        assert_eq!(LIGHT_PALETTE.body, 0x3F3F3F);
        assert_eq!(LIGHT_PALETTE.muted, 0x6A6A6A);
        assert_eq!(LIGHT_PALETTE.primary, 0xFF385C);
        assert_eq!(LIGHT_PALETTE.primary_active, 0xE00B41);
        assert_eq!(LIGHT_PALETTE.primary_disabled, 0xFFD1DA);
        assert_eq!(LIGHT_PALETTE.hairline, 0xDDDDDD);
        assert_eq!(LIGHT_PALETTE.hairline_soft, 0xEBEBEB);
        assert_eq!(LIGHT_PALETTE.error, 0xC13515);
        assert_eq!(LIGHT_PALETTE.star, 0x222222);
        assert_eq!(DARK_PALETTE.primary, 0xFF385C);
    }

    #[test]
    fn apply_theme_mode_switches_light_and_dark_state() {
        let _ = apply_theme_mode(ThemeMode::Light);
        assert!(is_light());
        assert!(apply_theme_mode(ThemeMode::Dark));
        assert!(!is_light());
        assert!(!apply_theme_mode(ThemeMode::Dark));
        assert!(apply_theme_mode(ThemeMode::Light));
        assert!(is_light());
    }
}
