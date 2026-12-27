//! Themes at run time, for any app in the suite. A theme starts from one of the
//! two built-in ones (made from `suite-tokens`) and a file changes parts of it:
//!
//! ```toml
//! name = "Harbour"
//! base = "suite-dark"
//!
//! [colors]
//! accent = "#4FA3A5"
//! ```
//!
//! Colors are `0x00RRGGBB`. This crate draws nothing and opens one file at most
//! (see [`shared`]): the app turns the colors into what its drawing layer needs.

pub mod conf;
pub mod shared;

use conf::{Entry, Problem, Value};
pub use suite_tokens::{font, ink_tab, App, Mode};

/// The lowest contrast for text, as in the design system (WCAG AA).
pub const MIN_CONTRAST: f32 = 4.5;
pub const DARK_ID: &str = "suite-dark";
pub const LIGHT_ID: &str = "suite-light";

macro_rules! color_set {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $f:ident),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct $name { $($(#[$fm])* pub $f: u32),* }

        impl $name {
            /// The names that a theme file can use, in file order.
            pub const KEYS: &'static [&'static str] = &[$(stringify!($f)),*];

            pub fn get(&self, key: &str) -> Option<u32> {
                match key { $(stringify!($f) => Some(self.$f),)* _ => None }
            }

            fn slot(&mut self, key: &str) -> Option<&mut u32> {
                match key { $(stringify!($f) => Some(&mut self.$f),)* _ => None }
            }
        }
    };
}

color_set! {
    /// Colors by role. The design system's DESIGN.md says what each is for.
    Colors {
        /// Window and tab strip.
        bg,
        /// Bars, panels, dialogs, menus.
        surface,
        /// Hovered rows, input wells, table headers.
        surface_2,
        /// Pressed.
        surface_3,
        border,
        border_strong,
        text,
        text_2,
        text_3,
        /// Where text is edited or read.
        editor_bg,
        editor_text,
        /// The one active item, the caret dot, primary buttons.
        accent,
        /// Text on `accent`.
        on_accent,
        /// The accent as text: readable on every background.
        accent_text,
        /// Behind the selected row.
        selection,
        ok,
        warn,
        error,
    }
}

color_set! {
    /// Code colors, in the editor and in previews.
    Syntax { comment, keyword, string, constant, entity, variable, tag, inserted, deleted }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub mode: Mode,
    pub colors: Colors,
    pub syntax: Syntax,
    /// Corner radius of tabs and cards, 0 to 16. Buttons use half of it.
    pub radius: i32,
}

impl Theme {
    pub fn builtin(app: App, mode: Mode) -> Theme {
        let p = suite_tokens::palette(app, mode);
        let dark = mode == Mode::Dark;
        let editor_bg = if dark { p.bg } else { p.surface };
        Theme {
            name: if dark { "Suite dark" } else { "Suite light" }.into(),
            mode,
            colors: Colors {
                bg: p.bg,
                surface: p.surface,
                surface_2: p.surface_2,
                surface_3: p.surface_3,
                border: p.border,
                border_strong: p.border_strong,
                text: p.text,
                text_2: p.text_2,
                text_3: p.text_3,
                editor_bg,
                editor_text: p.text,
                accent: p.accent_fill,
                on_accent: p.on_accent,
                accent_text: p.accent_text,
                selection: selection(editor_bg, p.accent_fill),
                ok: p.ok,
                warn: p.warn,
                error: p.error,
            },
            syntax: if dark { SYNTAX_DARK } else { SYNTAX_LIGHT },
            radius: 8,
        }
    }

    /// Read a theme file. `fallback_name` is the file's name without `.toml`.
    /// A bad value keeps the base theme's and is reported; so is hard-to-read text.
    pub fn parse(app: App, fallback_name: &str, text: &str) -> (Theme, Vec<Problem>) {
        let (entries, mut problems) = conf::parse(text);
        let mut mode = Mode::Dark;
        // The base decides what the rest changes, wherever it stands in the file.
        for e in entries
            .iter()
            .filter(|e| e.section.is_empty() && e.key == "base")
        {
            match &e.value {
                Value::Str(s) if s == DARK_ID => mode = Mode::Dark,
                Value::Str(s) if s == LIGHT_ID => mode = Mode::Light,
                _ => problems.push(Problem {
                    line: e.line,
                    text: format!("base must be \"{DARK_ID}\" or \"{LIGHT_ID}\""),
                }),
            }
        }
        let (t, _) = Theme::apply(app, mode, fallback_name, &entries, &mut problems);
        problems.sort_by_key(|p| p.line);
        (t, problems)
    }

    /// The built-in theme changed by `entries`, and which colors they set.
    fn apply<'a>(
        app: App,
        mode: Mode,
        name: &str,
        entries: &'a [Entry],
        problems: &mut Vec<Problem>,
    ) -> (Theme, Vec<(&'a str, usize)>) {
        let mut t = Theme::builtin(app, mode);
        t.name = name.to_string();
        let mut set: Vec<(&str, usize)> = Vec::new();
        for e in entries {
            let mut bad = |text: String| problems.push(Problem { line: e.line, text });
            match (e.section.as_str(), e.key.as_str(), &e.value) {
                ("", "base", _) => {}
                ("", "name", Value::Str(s)) if !s.trim().is_empty() => {
                    t.name = s.trim().to_string()
                }
                ("shape", "radius", Value::Int(n)) if (0..=16).contains(n) => t.radius = *n as i32,
                ("shape", "radius", _) => bad("radius must be a number from 0 to 16".into()),
                (section @ ("colors" | "syntax"), key, v) => {
                    let slot = if section == "colors" {
                        t.colors.slot(key)
                    } else {
                        t.syntax.slot(key)
                    };
                    match (slot, v) {
                        (None, _) => bad(format!("there is no color named {key}")),
                        (Some(slot), Value::Str(s)) if parse_hex(s).is_some() => {
                            *slot = parse_hex(s).unwrap_or(*slot);
                            if section == "colors" {
                                set.push((&e.key, e.line));
                            }
                        }
                        _ => bad(format!("{key} must be a color like \"#E89B12\"")),
                    }
                }
                (_, key, _) => bad(format!("{key} is not a theme setting")),
            }
        }
        t.derive(|k| set.iter().any(|(s, _)| *s == k));
        for (what, fg, bg) in t.text_pairs() {
            let ratio = contrast(fg, bg);
            if ratio < MIN_CONTRAST {
                let line = set.iter().find(|(k, _)| *k == what).map_or(1, |(_, l)| *l);
                problems.push(Problem { line, text: format!("{what} is hard to read on its background ({ratio:.1}:1, aim for {MIN_CONTRAST}:1)") });
            }
        }
        (t, set)
    }

    /// Colors that follow another one, unless the file sets them itself.
    fn derive(&mut self, set: impl Fn(&str) -> bool) {
        let c = &mut self.colors;
        let (page, page_key) = if self.mode == Mode::Dark {
            (c.bg, "bg")
        } else {
            (c.surface, "surface")
        };
        if set(page_key) && !set("editor_bg") {
            c.editor_bg = page;
        }
        if set("text") && !set("editor_text") {
            c.editor_text = c.text;
        }
        if set("accent") {
            if !set("on_accent") {
                c.on_accent = ink_on(c.accent);
            }
            if !set("accent_text") {
                c.accent_text = readable(
                    c.accent,
                    c.text,
                    &[c.bg, c.surface, c.surface_2, c.editor_bg],
                );
            }
        }
        if !set("selection") {
            c.selection = selection(c.editor_bg, c.accent);
        }
    }

    /// Every text role with the background it must be readable on.
    fn text_pairs(&self) -> Vec<(&'static str, u32, u32)> {
        let c = &self.colors;
        vec![
            ("text", c.text, c.surface),
            ("text_2", c.text_2, c.surface),
            ("text_3", c.text_3, c.bg),
            ("editor_text", c.editor_text, c.editor_bg),
            ("editor_text", c.editor_text, c.selection),
            ("accent_text", c.accent_text, c.surface),
            ("on_accent", c.on_accent, c.accent),
        ]
    }

    /// A complete file for this theme, for a user to change.
    pub fn to_file(&self, name: &str) -> String {
        let mut s = format!(
            "# Save this file and every open window changes with it.\n# Delete a line to go back to the base theme's value.\nname = {}\nbase = \"{}\"\n\n[colors]\n",
            Value::Str(name.into()).render(),
            if self.mode == Mode::Dark { DARK_ID } else { LIGHT_ID }
        );
        for k in Colors::KEYS {
            s.push_str(&format!(
                "{k} = \"#{:06X}\"\n",
                self.colors.get(k).unwrap_or(0)
            ));
        }
        s.push_str("\n[syntax]\n");
        for k in Syntax::KEYS {
            s.push_str(&format!(
                "{k} = \"#{:06X}\"\n",
                self.syntax.get(k).unwrap_or(0)
            ));
        }
        s.push_str(&format!("\n[shape]\nradius = {}\n", self.radius));
        s
    }
}

// GitHub's syntax colors, as the Markdown preview always had.
const SYNTAX_DARK: Syntax = Syntax {
    comment: 0x9198A1,
    keyword: 0xFF7B72,
    string: 0xA5D6FF,
    constant: 0x79C0FF,
    entity: 0xD2A8FF,
    variable: 0xFFA657,
    tag: 0x7EE787,
    inserted: 0xAFF5B4,
    deleted: 0xFFDCD7,
};
const SYNTAX_LIGHT: Syntax = Syntax {
    comment: 0x59636E,
    keyword: 0xCF222E,
    string: 0x0A3069,
    constant: 0x0550AE,
    entity: 0x6639BA,
    variable: 0x953800,
    tag: 0x116329,
    inserted: 0x116329,
    deleted: 0x82071E,
};

fn selection(bg: u32, accent: u32) -> u32 {
    mix(bg, accent, 0.18)
}

/// `#RGB` or `#RRGGBB`.
pub fn parse_hex(s: &str) -> Option<u32> {
    let h = s.trim().strip_prefix('#')?;
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    match h.len() {
        6 => Some(n),
        3 => Some(((n >> 8) & 15) * 0x110000 + ((n >> 4) & 15) * 0x1100 + (n & 15) * 0x11),
        _ => None,
    }
}

/// `a` with `t` (0 to 1) of `b` over it.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |shift: u32| {
        let (x, y) = (((a >> shift) & 0xFF) as f32, ((b >> shift) & 0xFF) as f32);
        ((x + (y - x) * t).round() as u32) << shift
    };
    ch(0) | ch(8) | ch(16)
}

/// The WCAG contrast ratio, 1 to 21.
pub fn contrast(a: u32, b: u32) -> f32 {
    let lum = |c: u32| {
        let ch = |shift: u32| {
            let v = ((c >> shift) & 0xFF) as f32 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The suite's ink or white, whichever reads better on `bg`.
pub fn ink_on(bg: u32) -> u32 {
    if contrast(0x141413, bg) >= contrast(0xFFFFFF, bg) {
        0x141413
    } else {
        0xFFFFFF
    }
}

/// `color`, moved toward `text` only as far as it takes to read on all of `on`.
fn readable(color: u32, text: u32, on: &[u32]) -> u32 {
    (0..=20)
        .map(|i| mix(color, text, i as f32 / 20.0))
        .find(|&c| on.iter().all(|&b| contrast(c, b) >= MIN_CONTRAST))
        .unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_themes_are_readable() {
        for mode in [Mode::Dark, Mode::Light] {
            let t = Theme::builtin(App::Notepad, mode);
            for (what, fg, bg) in t.text_pairs() {
                assert!(
                    contrast(fg, bg) >= MIN_CONTRAST,
                    "{} {what} {:.2}",
                    t.name,
                    contrast(fg, bg)
                );
            }
            for k in Syntax::KEYS {
                for bg in [t.colors.editor_bg, t.colors.surface_2] {
                    assert!(
                        contrast(t.syntax.get(k).unwrap(), bg) >= MIN_CONTRAST,
                        "{} {k}",
                        t.name
                    );
                }
            }
        }
    }

    #[test]
    fn a_file_changes_only_what_it_names() {
        let (t, p) = Theme::parse(App::Notepad, "f", "base = \"suite-dark\"\nname = \"Harbour\"\n[colors]\nerror = \"#f88\"\n[shape]\nradius = 2\n");
        assert_eq!(p, []);
        let mut want = Theme::builtin(App::Notepad, Mode::Dark);
        want.name = "Harbour".into();
        want.colors.error = 0xFF8888;
        want.radius = 2;
        assert_eq!(t, want);
    }

    #[test]
    fn shades_follow_the_accent_and_stay_readable() {
        for accent in ["#4FA3A5", "#000000", "#FFFFFF", "#2E63D6", "#FFFF00"] {
            for base in [DARK_ID, LIGHT_ID] {
                let (t, p) = Theme::parse(
                    App::Notepad,
                    "f",
                    &format!("base = \"{base}\"\n[colors]\naccent = \"{accent}\"\n"),
                );
                assert_eq!(p, [], "{accent} on {base}");
                assert_eq!(Some(t.colors.accent), parse_hex(accent));
            }
        }
    }

    #[test]
    fn the_editor_follows_the_page_color_unless_it_is_set() {
        let (t, _) = Theme::parse(App::Notepad, "f", "[colors]\nbg = \"#101010\"\n");
        assert_eq!(t.colors.editor_bg, 0x101010);
        let (t, _) = Theme::parse(
            App::Notepad,
            "f",
            "[colors]\nbg = \"#101010\"\neditor_bg = \"#202020\"\n",
        );
        assert_eq!(t.colors.editor_bg, 0x202020);
    }

    #[test]
    fn bad_values_keep_the_base_and_name_the_line() {
        let (t, p) = Theme::parse(App::Notepad, "f", "base = \"neon\"\n[colors]\nbg = \"red\"\nbgg = \"#111111\"\ntext = 5\n[shape]\nradius = 99\n[x]\ny = 1\n");
        let mut want = Theme::builtin(App::Notepad, Mode::Dark);
        want.name = "f".into();
        assert_eq!(t, want);
        assert_eq!(
            p.iter().map(|p| p.line).collect::<Vec<_>>(),
            [1, 3, 4, 5, 7, 9]
        );
    }

    #[test]
    fn hard_to_read_text_is_reported_but_used() {
        let (t, p) = Theme::parse(
            App::Notepad,
            "f",
            "[colors]\ntext = \"#333333\"\neditor_text = \"#EEEEEE\"\n",
        );
        assert_eq!(t.colors.text, 0x333333);
        assert!(
            p.iter()
                .any(|p| p.line == 2 && p.text.starts_with("text is hard to read")),
            "{p:?}"
        );
    }

    #[test]
    fn a_written_theme_reads_back_the_same() {
        for mode in [Mode::Dark, Mode::Light] {
            let mut t = Theme::builtin(App::Notepad, mode);
            t.name = "My \"theme\"".into();
            assert_eq!(
                Theme::parse(App::Notepad, "f", &t.to_file(&t.name)),
                (t, vec![])
            );
        }
    }

    #[test]
    fn contrast_matches_wcag() {
        assert!((contrast(0, 0xFFFFFF) - 21.0).abs() < 0.01);
        assert!((contrast(0x777777, 0xFFFFFF) - 4.48).abs() < 0.01);
    }
}
