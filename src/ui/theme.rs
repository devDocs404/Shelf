use gpui::{
    App, AssetSource, BoxShadow, Div, Hsla, InteractiveElement as _, LineFragment, Result, Rgba,
    SharedString, Stateful, Styled, Svg, font, point, px, rgb, rgba, svg,
};
use gpui_component::Theme;
use shelf::core::model::ThemeMode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::SystemTime;
use suite_theme::{Mode, ink_on, mix, shared};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DesignPalette {
    /// Window background. Everything else sits on top of it.
    pub page: u32,
    /// Raised surface: cards, dialogs, menus, and inputs.
    pub canvas: u32,
    pub surface_soft: u32,
    pub surface_strong: u32,
    /// Selected segment or nav item; always lighter than the track it sits in.
    pub selected: u32,
    pub hairline: u32,
    pub hairline_soft: u32,
    pub border_strong: u32,
    pub ink: u32,
    pub body: u32,
    pub muted: u32,
    pub primary: u32,
    pub primary_active: u32,
    pub primary_disabled: u32,
    pub on_primary: u32,
    pub ink_btn_bg: u32,
    pub ink_btn_text: u32,
    pub error: u32,
    pub error_hover: u32,
    pub on_error: u32,
    pub success: u32,
    /// Amber text and dots that mean "an update is waiting".
    pub update: u32,
    pub star: u32,
}

/// Light palette from `DESIGN.md`: shelf green, amber updates, white cards on a soft page.
pub const LIGHT_PALETTE: DesignPalette = DesignPalette {
    page: 0xF3F5F3,
    canvas: 0xFFFFFF,
    surface_soft: 0xEEF1EE,
    surface_strong: 0xE2E7E3,
    selected: 0xFFFFFF,
    hairline: 0xD3D9D4,
    hairline_soft: 0xE3E7E4,
    border_strong: 0xAEB7B0,
    ink: 0x161A18,
    body: 0x38403B,
    muted: 0x5D6660,
    primary: 0x157A49,
    primary_active: 0x0F6039,
    primary_disabled: 0xA9CDB9,
    on_primary: 0xFFFFFF,
    ink_btn_bg: 0x161A18,
    ink_btn_text: 0xFFFFFF,
    error: 0xC13515,
    error_hover: 0xA32A0E,
    on_error: 0xFFFFFF,
    success: 0x157A49,
    update: 0x8F5600,
    star: 0x161A18,
};

/// Dark companion: each layer gets lighter as it gets closer to you.
pub const DARK_PALETTE: DesignPalette = DesignPalette {
    page: 0x0D100F,
    canvas: 0x1A1F1D,
    surface_soft: 0x232A27,
    surface_strong: 0x303834,
    selected: 0x3A443F,
    hairline: 0x37403B,
    hairline_soft: 0x272E2B,
    border_strong: 0x56615B,
    ink: 0xF2F5F3,
    body: 0xD0D7D3,
    muted: 0x9CA6A0,
    primary: 0x45C98A,
    primary_active: 0x6BDAA4,
    primary_disabled: 0x24503B,
    on_primary: 0x07180F,
    ink_btn_bg: 0xF2F5F3,
    ink_btn_text: 0x0D100F,
    error: 0xF26D5B,
    error_hover: 0xF78E80,
    on_error: 0x240703,
    success: 0x45C98A,
    update: 0xF5B642,
    star: 0xF2F5F3,
};

/// Filled "Update" controls look the same in both themes.
pub const UPDATE_FILL: u32 = 0xF2A922;
pub const UPDATE_FILL_HOVER: u32 = 0xFFBE45;
pub const ON_UPDATE: u32 = 0x1B1300;

/// The Shelf logo looks the same in both themes. Its red is for the logo only.
pub const LOGO_TILE: u32 = 0x1C2220;
pub const LOGO_EDGE: u32 = 0x3A443F;
pub const LOGO_RED: u32 = 0xEF4A36;

/// Outline and plank colors, used by the featured shelf. The cream is also in the logo.
pub const ART_INK: u32 = 0x141414;
pub const ART_CREAM: u32 = 0xF4EFE3;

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
pub const INK_BTN_TEXT: ColorToken = ColorToken(13);

pub const ACCENT_STAR: ColorToken = ColorToken(14);
pub const SEMANTIC_POSITIVE: ColorToken = ColorToken(15);
pub const SEMANTIC_NEGATIVE: ColorToken = ColorToken(16);
pub const SEMANTIC_NEGATIVE_HOVER: ColorToken = ColorToken(17);
pub const ON_NEGATIVE: ColorToken = ColorToken(18);

pub const BG_PAGE: ColorToken = ColorToken(19);
pub const BG_SELECTED: ColorToken = ColorToken(20);
pub const UPDATE: ColorToken = ColorToken(21);
pub const BORDER_STRONG: ColorToken = ColorToken(22);

pub const RADIUS_SM: f32 = 8.0;
pub const RADIUS_MD: f32 = 14.0;
pub const RADIUS_LG: f32 = 20.0;
pub const RADIUS_FULL: f32 = 9999.0;

pub const FONT_UI: &str = suite_tokens::font::SANS;
pub const FONT_MONO: &str = suite_tokens::font::MONO;

static LIGHT_MODE: AtomicBool = AtomicBool::new(true);
/// True after Tab is pressed, false again after any mouse press.
static KEYBOARD_NAV: AtomicBool = AtomicBool::new(false);
static BEHIND_DIALOG: AtomicBool = AtomicBool::new(false);

/// Shortens text to `lines` lines with an ellipsis.
///
/// Only for text that fills its column: a box sized by its own text would shrink to nothing.
/// Use this instead of GPUI's `truncate`: that one turns wrapping off, and GPUI 0.2 then keeps
/// its first unshortened layout, which cuts the text mid-letter with no ellipsis.
pub trait ClipLines: Styled + Sized {
    fn clip_lines(self, lines: usize) -> Self {
        self.text_ellipsis().line_clamp(lines)
    }
}

impl<T: Styled> ClipLines for T {}

/// Shortens body text to `lines` lines of `width`, ending in an ellipsis if anything was cut.
///
/// GPUI 0.2 shortens to the total length of the lines and forgets the space lost where a line
/// breaks early, so its last line can run past the edge. Needed whenever `lines` is over one.
pub fn fit_lines(text: &str, lines: usize, width: f32, size: f32, cx: &App) -> SharedString {
    let mut wrapper = cx.text_system().line_wrapper(font(FONT_UI), px(size));
    let last_line = match lines.checked_sub(2) {
        None => Some(0),
        Some(breaks) => wrapper
            .wrap_line(&[LineFragment::text(text)], px(width))
            .nth(breaks)
            .map(|b| b.ix),
    };
    let Some(start) = last_line else {
        return text.to_string().into();
    };
    // Letters drawn together can be a little wider than their separate widths added up.
    let room = px(width - 2.0);
    let whole: SharedString = text[start..].to_string().into();
    let cut = wrapper.truncate_line(whole.clone(), room, "…", &mut Vec::new());
    if cut == whole {
        return text.to_string().into();
    }
    let kept = cut.trim_end_matches('…').trim_end();
    format!("{}{kept}…", &text[..start]).into()
}

/// Returns whether the value changed, so the caller knows to repaint.
pub fn set_keyboard_nav(on: bool) -> bool {
    KEYBOARD_NAV.swap(on, Ordering::Relaxed) != on
}

/// While true, controls being built sit behind a dialog and stay out of the Tab order.
pub fn set_behind_dialog(behind: bool) {
    BEHIND_DIALOG.store(behind, Ordering::Relaxed);
}

/// Makes a control reachable with Tab and outlines it only while the keyboard is in use.
pub trait KeyboardFocus: Sized {
    fn keyboard_focus(self, ring: ColorToken) -> Self;
}

impl KeyboardFocus for Stateful<Div> {
    fn keyboard_focus(self, ring: ColorToken) -> Self {
        if BEHIND_DIALOG.load(Ordering::Relaxed) {
            return self;
        }
        let el = self.tab_index(0);
        if KEYBOARD_NAV.load(Ordering::Relaxed) {
            el.focus(|s| s.border_color(c(ring)))
        } else {
            el
        }
    }
}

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

#[cfg(target_os = "macos")]
pub fn detect_system_light_theme() -> bool {
    std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .map(|out| {
            let stdout = String::from_utf8_lossy(&out.stdout);
            !stdout.trim().eq_ignore_ascii_case("dark")
        })
        .unwrap_or(true)
}

#[cfg(target_os = "linux")]
pub fn detect_system_light_theme() -> bool {
    !std::env::var("GTK_THEME").is_ok_and(|theme| theme.to_ascii_lowercase().contains("dark"))
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn detect_system_light_theme() -> bool {
    true
}

/// Syncs `LIGHT_MODE` from GPUI's live native window appearance when `mode == ThemeMode::System`.
pub fn sync_system_appearance(window: &gpui::Window, mode: ThemeMode) -> bool {
    let next_light = match mode {
        ThemeMode::Light => true,
        ThemeMode::Dark => false,
        ThemeMode::System => matches!(
            window.appearance(),
            gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
        ),
    };
    LIGHT_MODE.swap(next_light, Ordering::Relaxed) != next_light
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
    let light = is_light();
    let suite = SUITE.read().ok().and_then(|s| s.1);
    match suite {
        Some(p) => p[usize::from(!light)],
        None if light => LIGHT_PALETTE,
        None => DARK_PALETTE,
    }
}

/// The shared theme file as last read: its stamp, and the light and dark palettes made from it.
type Suite = (Option<(SystemTime, u64)>, Option<[DesignPalette; 2]>);
static SUITE: RwLock<Suite> = RwLock::new((None, None));

/// Reads the suite's theme file again if it, or the setting, changed. True if colors may differ.
pub fn sync_suite_theme(on: bool) -> bool {
    let stamp = if on { shared::stamp() } else { None };
    let Ok(mut suite) = SUITE.write() else {
        return false;
    };
    if suite.0 == stamp {
        return false;
    }
    let file = stamp.and_then(|_| shared::load(suite_tokens::App::Shelf));
    *suite = (
        stamp,
        file.map(|(file, _)| {
            [
                over(LIGHT_PALETTE, &file, Mode::Light),
                over(DARK_PALETTE, &file, Mode::Dark),
            ]
        }),
    );
    true
}

/// Shelf's palette with the colors the shared file names.
fn over(mut p: DesignPalette, file: &shared::Shared, mode: Mode) -> DesignPalette {
    let get = |key| file.color(suite_tokens::App::Shelf, mode, key);
    let set = |slot: &mut u32, key| *slot = get(key).unwrap_or(*slot);
    set(&mut p.page, "bg");
    set(&mut p.canvas, "surface");
    set(&mut p.surface_soft, "surface_2");
    set(&mut p.surface_strong, "surface_3");
    set(&mut p.selected, if mode == Mode::Light { "surface" } else { "surface_3" });
    set(&mut p.hairline, "border");
    set(&mut p.hairline_soft, "border");
    set(&mut p.border_strong, "border_strong");
    set(&mut p.ink, "text");
    set(&mut p.body, "text_2");
    set(&mut p.muted, "text_3");
    set(&mut p.ink_btn_bg, "text");
    set(&mut p.ink_btn_text, "bg");
    set(&mut p.star, "text");
    set(&mut p.success, "ok");
    set(&mut p.update, "warn");
    if let Some(accent) = get("accent_text") {
        // Shelf uses its green for text and for fills, so take the readable shade.
        p.primary = accent;
        p.primary_active = mix(accent, p.ink, 0.2);
        p.primary_disabled = mix(p.canvas, accent, 0.4);
        p.on_primary = ink_on(accent);
    }
    if let Some(error) = get("error") {
        p.error = error;
        p.error_hover = mix(error, p.ink, 0.2);
        p.on_error = ink_on(error);
    }
    p
}

fn token_hex(tok: ColorToken, p: &DesignPalette) -> u32 {
    match tok.0 {
        0 => p.canvas,
        1 => p.surface_soft,
        2 => p.surface_strong,
        3 => p.ink,
        4 => p.body,
        5 => p.muted,
        7 => p.primary,
        8 => p.primary_active,
        9 => p.primary_disabled,
        10 => p.on_primary,
        11 => p.ink_btn_bg,
        13 => p.ink_btn_text,
        14 => p.star,
        15 => p.success,
        16 => p.error,
        17 => p.error_hover,
        18 => p.on_error,
        19 => p.page,
        20 => p.selected,
        21 => p.update,
        22 => p.border_strong,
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

/// A fixed colour with transparency, for surfaces that look the same in both themes.
pub fn c_alpha_hex(hex: u32, alpha: f32) -> Rgba {
    with_alpha(rgb(hex), alpha)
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

fn relative_luminance(color: Rgba) -> f32 {
    let channel = |v: f32| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

/// Whether near-black text reads better than white on an app's own accent color.
pub fn prefers_dark_text(background: Rgba) -> bool {
    let lum = relative_luminance(background);
    let ink = relative_luminance(rgb(ART_INK));
    (lum + 0.05) / (ink + 0.05) > 1.05 / (lum + 0.05)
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
    let own_green = [LIGHT_PALETTE.primary, DARK_PALETTE.primary].contains(&p.primary);
    theme.colors.selection = Hsla::from(rgba(if own_green {
        0x2FA36B40
    } else {
        (p.primary << 8) | 0x40
    }));
    theme.colors.secondary = Hsla::from(rgb(p.surface_soft));
    theme.colors.secondary_hover = Hsla::from(rgb(p.surface_strong));
    theme.colors.secondary_foreground = Hsla::from(rgb(p.ink));
    theme.colors.title_bar = Hsla::from(rgb(p.page));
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
        "chevron-left" => outline!(r#"<polyline points="15 18 9 12 15 6"/>"#),
        "check" => outline!(r#"<path d="m5 12.5 4.5 4.5L19 7.5"/>"#),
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
        "check-circle" => outline!(r#"<circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/>"#),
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
    use super::{
        DARK_PALETTE, DesignPalette, LIGHT_PALETTE, ON_UPDATE, UPDATE_FILL, apply_theme_mode,
        is_light, parse_hex_rgb, prefers_dark_text, relative_luminance,
    };
    use gpui::rgb;
    use shelf::core::model::ThemeMode;

    fn contrast(a: u32, b: u32) -> f32 {
        let (a, b) = (relative_luminance(rgb(a)), relative_luminance(rgb(b)));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn palettes_keep_text_readable_on_every_surface() {
        let check = |p: DesignPalette| {
            for bg in [p.page, p.canvas, p.surface_soft] {
                assert!(contrast(p.ink, bg) >= 7.0);
                assert!(contrast(p.body, bg) >= 7.0);
                for fg in [p.muted, p.primary, p.update, p.error] {
                    assert!(contrast(fg, bg) >= 4.5, "{fg:06X} on {bg:06X}");
                }
            }
            assert!(contrast(p.on_primary, p.primary) >= 4.5);
            assert!(contrast(p.on_error, p.error) >= 4.5);
            assert!(contrast(p.ink_btn_text, p.ink_btn_bg) >= 7.0);
        };
        check(LIGHT_PALETTE);
        check(DARK_PALETTE);
        assert!(contrast(ON_UPDATE, UPDATE_FILL) >= 7.0);
    }

    #[test]
    fn accent_text_color_follows_background_brightness() {
        assert!(prefers_dark_text(parse_hex_rgb("#E89B12")));
        assert!(!prefers_dark_text(parse_hex_rgb("#5D459B")));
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
