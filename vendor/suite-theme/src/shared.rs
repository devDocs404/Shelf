//! One theme file for every app of the suite: `<config>/suite/theme.toml`, in the
//! theme file format. `[colors]` applies to light and dark, `[light]` and `[dark]`
//! to one of them. Without the file every app keeps its built-in theme.
//!
//! Nothing watches the file: an app compares [`stamp`] when its window gets the focus.

use crate::conf::{self, Entry, Problem};
use crate::{App, Mode, Theme};
use std::path::PathBuf;
use std::time::SystemTime;

/// Where the file is. `SUITE_CONFIG_DIR` replaces the system's config folder.
pub fn path() -> Option<PathBuf> {
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let (parent, folder) = if cfg!(windows) {
        (var("APPDATA"), "devDocs404")
    } else if cfg!(target_os = "macos") {
        (
            var("HOME").map(|h| h.join("Library/Application Support")),
            "devDocs404",
        )
    } else {
        let xdg = var("XDG_CONFIG_HOME").filter(|p| p.is_absolute());
        (
            xdg.or_else(|| var("HOME").map(|h| h.join(".config"))),
            "devdocs404",
        )
    };
    Some(
        var("SUITE_CONFIG_DIR")
            .or(parent)?
            .join(folder)
            .join("suite")
            .join("theme.toml"),
    )
}

/// Changes when the file is written, made or deleted (`None`: there is no file).
pub fn stamp() -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path()?).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The shared file and what is wrong in it, or `None` if there is none to read.
pub fn load(app: App) -> Option<(Shared, Vec<Problem>)> {
    Some(Shared::parse(app, &std::fs::read_to_string(path()?).ok()?))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    entries: Vec<Entry>,
}

impl Shared {
    pub fn parse(app: App, text: &str) -> (Shared, Vec<Problem>) {
        let (entries, mut problems) = conf::parse(text.trim_start_matches('\u{feff}'));
        // The app's mode decides between light and dark, so `base` has no say here.
        let shared = Shared {
            entries: entries
                .into_iter()
                .filter(|e| !(e.section.is_empty() && e.key == "base"))
                .collect(),
        };
        for mode in [Mode::Light, Mode::Dark] {
            Theme::apply(app, mode, "Suite", &shared.of(mode), &mut problems);
        }
        problems.sort_by(|a, b| (a.line, &a.text).cmp(&(b.line, &b.text)));
        problems.dedup();
        (shared, problems)
    }

    /// The entries for one mode: `[colors]`, then what that mode's own section changes.
    fn of(&self, mode: Mode) -> Vec<Entry> {
        let (own, other) = if mode == Mode::Light {
            ("light", "dark")
        } else {
            ("dark", "light")
        };
        let mut entries: Vec<Entry> = self
            .entries
            .iter()
            .filter(|e| e.section != other)
            .cloned()
            .collect();
        entries.sort_by_key(|e| e.section == own);
        for e in entries.iter_mut().filter(|e| e.section == own) {
            e.section = "colors".into();
        }
        entries
    }

    pub fn theme(&self, app: App, mode: Mode) -> Theme {
        Theme::apply(app, mode, "Suite", &self.of(mode), &mut Vec::new()).0
    }

    /// The app's design tokens with this file's colors over them, for an app that
    /// draws from those. The signal color is not part of a theme and stays.
    pub fn palette(&self, app: App, mode: Mode) -> suite_tokens::Palette {
        let mut p = suite_tokens::palette(app, mode);
        let get = |key| self.color(app, mode, key);
        let set = |slot: &mut u32, key| *slot = get(key).unwrap_or(*slot);
        set(&mut p.bg, "bg");
        set(&mut p.surface, "surface");
        set(&mut p.surface_2, "surface_2");
        set(&mut p.surface_3, "surface_3");
        set(&mut p.border, "border");
        set(&mut p.border_strong, "border_strong");
        set(&mut p.text, "text");
        set(&mut p.text_2, "text_2");
        set(&mut p.text_3, "text_3");
        set(&mut p.ok, "ok");
        set(&mut p.warn, "warn");
        set(&mut p.error, "error");
        set(&mut p.accent, "accent");
        set(&mut p.accent_fill, "accent");
        set(&mut p.accent_text, "accent_text");
        set(&mut p.on_accent, "on_accent");
        if let Some(accent) = get("accent") {
            // The same 14% as the tokens' soft accent.
            p.accent_soft_rgba = (accent << 8) | 0x24;
        }
        p
    }

    /// The color this file gives `key` (a [`crate::Colors`] name), set directly or
    /// following one that is. `None`: the app keeps the color it has.
    pub fn color(&self, app: App, mode: Mode, key: &str) -> Option<u32> {
        let entries = self.of(mode);
        let (theme, set) = Theme::apply(app, mode, "Suite", &entries, &mut Vec::new());
        let color = theme.colors.get(key)?;
        (set.iter().any(|(k, _)| *k == key)
            || Theme::builtin(app, mode).colors.get(key) != Some(color))
        .then_some(color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_mode_takes_the_common_colors_and_its_own() {
        // `[dark]` stands first: its own section still wins over `[colors]`.
        let (s, p) = Shared::parse(App::Shelf, "\u{feff}base = \"suite-light\"\n[dark]\nbg = \"#000000\"\n[colors]\nbg = \"#FFFFFF\"\nerror = \"#C23B2A\"\n");
        assert_eq!(
            p.iter()
                .filter(|p| !p.text.contains("hard to read"))
                .count(),
            0,
            "{p:?}"
        );
        assert_eq!(s.theme(App::Shelf, Mode::Dark).colors.bg, 0x000000);
        assert_eq!(s.theme(App::Shelf, Mode::Light).colors.bg, 0xFFFFFF);
        assert_eq!(s.theme(App::Shelf, Mode::Light).colors.error, 0xC23B2A);
    }

    #[test]
    fn only_what_the_file_changes_replaces_an_app_color() {
        let (s, _) = Shared::parse(App::Clip, "[light]\nsurface = \"#FDF6E3\"\n");
        assert_eq!(s.color(App::Clip, Mode::Light, "surface"), Some(0xFDF6E3));
        assert_eq!(s.color(App::Clip, Mode::Light, "accent"), None);
        assert_eq!(s.color(App::Clip, Mode::Dark, "surface"), None);
        assert_eq!(
            s.palette(App::Clip, Mode::Dark),
            suite_tokens::palette(App::Clip, Mode::Dark)
        );
        assert_eq!(s.palette(App::Clip, Mode::Light).surface, 0xFDF6E3);
        // Each app keeps its own accent until the file names one.
        assert_eq!(
            s.theme(App::Clip, Mode::Dark).colors.accent,
            Theme::builtin(App::Clip, Mode::Dark).colors.accent
        );
        let (s, _) = Shared::parse(App::Clip, "[colors]\naccent = \"#FFFF00\"\n");
        assert_eq!(s.color(App::Clip, Mode::Dark, "accent"), Some(0xFFFF00));
        assert_eq!(s.theme(App::Clip, Mode::Dark).colors.on_accent, 0x141413);
    }

    #[test]
    fn the_file_is_found_and_a_change_is_noticed() {
        // The only test that touches the environment.
        let dir = std::env::temp_dir().join(format!("suite-theme-{}", std::process::id()));
        std::env::set_var("SUITE_CONFIG_DIR", &dir);
        let file = path().unwrap();
        assert!(file.starts_with(&dir) && file.ends_with("suite/theme.toml"));
        assert_eq!((load(App::Clip), stamp()), (None, None));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "[colors]\nbg = \"#101010\"\n").unwrap();
        let before = stamp();
        assert_eq!(
            load(App::Clip)
                .unwrap()
                .0
                .theme(App::Clip, Mode::Dark)
                .colors
                .bg,
            0x101010
        );
        std::fs::write(&file, "[colors]\nbg = \"#1010\"\n").unwrap();
        assert_ne!(stamp(), before);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
