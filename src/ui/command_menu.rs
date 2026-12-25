//! Ctrl+K: find an app or an action by typing a few letters.

use super::{
    app::{
        HelpSection, HelpState, HelpWorkflowKind, HelpWorkflowScope, ModalState, ShelfApp, Tab,
        mod_key_label,
    },
    card::render_app_icon,
    motion,
    theme::{
        BG_CANVAS, BG_SELECTED, BG_SURFACE_SOFT, ClipLines as _, FONT_MONO, RADIUS_MD, RADIUS_SM,
        TEXT_INK, TEXT_MUTED, c, elevation_shadow, hairline_default, hairline_soft, is_light,
        overlay_backdrop, svg_icon,
    },
};
use gpui::{prelude::*, *};
use gpui_component::input::{Enter, Input, InputEvent, InputState, MoveDown, MoveUp};
use shelf::core::model::ThemeMode;

const MAX_RESULTS: usize = 40;
/// Installed apps offered before anything is typed.
const MAX_SUGGESTED_APPS: usize = 5;

pub struct CommandMenuState {
    pub input: Entity<InputState>,
    pub selected: usize,
    pub scroll: ScrollHandle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    ShowApp(String),
    OpenApp(String),
    UpdateApp(String),
    InstallApp(String),
    UpdateAll,
    GoTo(Tab),
    CheckUpdates,
    AddApp,
    Downloads,
    Settings,
    Help,
    Theme(ThemeMode),
}

struct Entry {
    command: Command,
    label: String,
    /// Extra words that should find this entry without being shown.
    keywords: String,
    hint: String,
    icon: &'static str,
}

impl Entry {
    fn new(command: Command, label: impl Into<String>, icon: &'static str) -> Self {
        Self {
            command,
            label: label.into(),
            keywords: String::new(),
            hint: String::new(),
            icon,
        }
    }

    fn keywords(mut self, words: impl Into<String>) -> Self {
        self.keywords = words.into();
        self
    }

    fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    fn app_id(&self) -> Option<&str> {
        match &self.command {
            Command::ShowApp(id)
            | Command::OpenApp(id)
            | Command::UpdateApp(id)
            | Command::InstallApp(id) => Some(id),
            _ => None,
        }
    }
}

/// How well `label` answers `query`. Every typed word has to match somewhere.
fn match_score(query: &str, label: &str, keywords: &str) -> Option<u32> {
    let label = label.to_lowercase();
    let keywords = keywords.to_lowercase();
    let mut total = 0;
    for (index, word) in query.to_lowercase().split_whitespace().enumerate() {
        total += if index == 0 && label.starts_with(word) {
            8
        } else if label
            .split(|ch: char| !ch.is_alphanumeric())
            .any(|part| part.starts_with(word))
        {
            4
        } else if label.contains(word) {
            2
        } else if keywords.contains(word) {
            1
        } else {
            return None;
        };
    }
    Some(total)
}

fn rank(entries: Vec<Entry>, query: &str) -> Vec<Entry> {
    let mut scored: Vec<(u32, Entry)> = entries
        .into_iter()
        .filter_map(|e| match_score(query, &e.label, &e.keywords).map(|s| (s, e)))
        .collect();
    // Stable, so equally good matches keep their natural order.
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.truncate(MAX_RESULTS);
    scored.into_iter().map(|(_, e)| e).collect()
}

impl ShelfApp {
    pub(super) fn toggle_command_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.modal {
            ModalState::CommandMenu(_) => {
                self.close_modal(window, cx);
                cx.notify();
                return;
            }
            // Forms may hold unsaved text, so the menu never replaces them.
            ModalState::None | ModalState::Screenshot { .. } => {}
            _ => return,
        }
        self.close_menus();
        self.bump_modal_open();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search apps and actions"));
        cx.subscribe_in(&input, window, |s, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                if let ModalState::CommandMenu(menu) = &mut s.modal {
                    menu.selected = 0;
                    menu.scroll.set_offset(point(px(0.), px(0.)));
                }
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |s, cx| s.focus(window, cx));
        self.modal = ModalState::CommandMenu(CommandMenuState {
            input,
            selected: 0,
            scroll: ScrollHandle::new(),
        });
        cx.notify();
    }

    /// Everything the menu offers right now. Opening an app comes first, so that pressing Enter by
    /// accident never installs or updates anything.
    fn command_entries(&self, query: &str) -> Vec<Entry> {
        let key = mod_key_label();
        let updates = self.update_count();
        let mut entries = Vec::new();
        for app in &self.apps {
            let id = app.id.clone();
            let words = format!("{} {} {}", app.category, app.author, app.tagline);
            if !query.is_empty() {
                entries.push(
                    Entry::new(Command::ShowApp(id.clone()), app.name.clone(), "info")
                        .keywords(words)
                        .hint("App page"),
                );
            }
            if self.active_jobs.contains_key(&id) {
                continue;
            }
            if self.state.installed.contains_key(&id) {
                entries.push(
                    Entry::new(
                        Command::OpenApp(id.clone()),
                        format!("Open {}", app.name),
                        "play",
                    )
                    .keywords("launch run start"),
                );
                if self.is_app_update_available(&id) && !query.is_empty() {
                    entries.push(Entry::new(
                        Command::UpdateApp(id),
                        format!("Update {}", app.name),
                        "arrow-up",
                    ));
                }
            } else if !query.is_empty() {
                entries.push(Entry::new(
                    Command::InstallApp(id),
                    format!("Install {}", app.name),
                    "download",
                ));
            }
        }
        if query.is_empty() {
            entries.truncate(MAX_SUGGESTED_APPS);
        }
        if updates > 0 {
            entries.push(
                Entry::new(
                    Command::UpdateAll,
                    if updates == 1 {
                        "Update 1 app".to_string()
                    } else {
                        format!("Update all {updates} apps")
                    },
                    "arrow-up",
                )
                .keywords("upgrade everything all"),
            );
        }
        entries.extend([
            Entry::new(Command::GoTo(Tab::Apps), "Go to Discover", "compass")
                .keywords("home apps browse all")
                .hint(format!("{key}+1")),
            Entry::new(
                Command::GoTo(Tab::Installed),
                "Go to Installed",
                "check-circle",
            )
            .keywords("my library")
            .hint(format!("{key}+2")),
            Entry::new(Command::GoTo(Tab::Updates), "Go to Updates", "arrow-up")
                .hint(format!("{key}+3")),
            Entry::new(Command::CheckUpdates, "Check for updates", "refresh")
                .keywords("refresh reload sync")
                .hint("F5"),
            Entry::new(Command::Downloads, "Show downloads", "download")
                .keywords("progress activity history")
                .hint(format!("{key}+J")),
            Entry::new(Command::AddApp, "Add app", "plus")
                .keywords("new github repository request")
                .hint(format!("{key}+N")),
            Entry::new(Command::Settings, "Open Settings", "settings")
                .keywords("preferences options token folder motion")
                .hint(format!("{key}+,")),
            Entry::new(Command::Help, "Open Help", "help-circle")
                .keywords("guide support")
                .hint("F1"),
            if is_light() {
                Entry::new(Command::Theme(ThemeMode::Dark), "Use dark theme", "moon")
                    .keywords("appearance night mode")
            } else {
                Entry::new(Command::Theme(ThemeMode::Light), "Use light theme", "sun")
                    .keywords("appearance day mode")
            },
        ]);
        entries
    }

    fn command_results(&self, cx: &App) -> Vec<Entry> {
        let ModalState::CommandMenu(menu) = &self.modal else {
            return Vec::new();
        };
        let query = menu.input.read(cx).value().trim().to_string();
        rank(self.command_entries(&query), &query)
    }

    fn move_command_selection(&mut self, step: isize, cx: &mut Context<Self>) {
        let count = self.command_results(cx).len();
        if let ModalState::CommandMenu(menu) = &mut self.modal
            && count > 0
        {
            menu.selected = (menu.selected as isize + step).rem_euclid(count as isize) as usize;
            menu.scroll.scroll_to_item(menu.selected);
            cx.notify();
        }
    }

    fn run_command_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.command_results(cx).into_iter().nth(index) else {
            return;
        };
        self.close_modal(window, cx);
        match entry.command {
            Command::ShowApp(id) => self.open_app_page(id),
            Command::OpenApp(id) => self.launch_app(&id, window, cx),
            Command::UpdateApp(id) | Command::InstallApp(id) => self.start_install_or_update(&id),
            Command::UpdateAll => self.start_update_all(),
            Command::GoTo(tab) => self.switch_tab(tab, cx),
            Command::CheckUpdates => self.start_check_all_updates(),
            Command::AddApp => self.open_add_app_modal(window, cx),
            Command::Downloads => self.open_downloads(),
            Command::Settings => self.open_settings_modal(window, cx),
            Command::Help => self.open_help_modal(HelpState {
                section: HelpSection::CatalogWorkflow,
                workflow_kind: HelpWorkflowKind::Add,
                workflow_scope: HelpWorkflowScope::Community,
            }),
            Command::Theme(mode) => {
                self.config.theme_mode = mode;
                self.apply_theme(mode, window, cx);
                if let Err(err) = self.persist_config() {
                    self.set_toast(err, true);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn render_command_menu(
        &self,
        menu: &CommandMenuState,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entries = self.command_results(cx);
        let empty = entries.is_empty();
        let viewport_h: f32 = window.viewport_size().height.into();
        let list_height = (viewport_h - 200.0).clamp(160.0, 420.0);

        let rows: Vec<_> = entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| self.render_command_row(index, entry, menu.selected, cx))
            .collect();

        let panel = div()
            .id("command-menu")
            .w(px(580.))
            .max_w_full()
            .rounded(px(RADIUS_MD))
            .bg(c(BG_CANVAS))
            .border_1()
            .border_color(hairline_default())
            .shadow(elevation_shadow())
            .overflow_hidden()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // The text box would swallow these keys, so they are taken before it sees them.
            .capture_action(cx.listener(|s, _: &MoveUp, _, cx| {
                cx.stop_propagation();
                s.move_command_selection(-1, cx);
            }))
            .capture_action(cx.listener(|s, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                s.move_command_selection(1, cx);
            }))
            .capture_action(cx.listener(|s, _: &Enter, window, cx| {
                cx.stop_propagation();
                if let ModalState::CommandMenu(menu) = &s.modal {
                    s.run_command_at(menu.selected, window, cx);
                }
            }))
            .child(
                div()
                    .h(px(52.))
                    .flex_shrink_0()
                    .px(px(16.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .border_b_1()
                    .border_color(hairline_soft())
                    .child(svg_icon("search", 16., c(TEXT_MUTED)))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&menu.input)
                                .bordered(false)
                                .focus_bordered(false)
                                .appearance(false),
                        ),
                    ),
            )
            .child(if empty {
                div()
                    .px(px(20.))
                    .py(px(28.))
                    .text_size(px(14.))
                    .text_color(c(TEXT_MUTED))
                    .child("Nothing matches. Try an app name or an action such as “update”.")
                    .into_any_element()
            } else {
                div()
                    .id("command-results")
                    .max_h(px(list_height))
                    .overflow_y_scroll()
                    .track_scroll(&menu.scroll)
                    .p(px(6.))
                    .flex()
                    .flex_col()
                    .children(rows)
                    .into_any_element()
            });

        div()
            .id("command-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(overlay_backdrop())
            .px(px(24.))
            .pt(px((viewport_h * 0.14).min(120.0)))
            .flex()
            .flex_col()
            .items_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, window, cx| {
                    s.close_modal(window, cx);
                    cx.notify();
                }),
            )
            .child(panel)
            // Opened many times a day from the keyboard, so it only fades, and quickly.
            .with_animation(
                ElementId::Name(format!("command-in-{}", self.modal_anim_gen).into()),
                motion::timed(90, motion::linear),
                |el, t| el.opacity(t),
            )
            .into_any_element()
    }

    fn render_command_row(
        &self,
        index: usize,
        entry: Entry,
        selected: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = index == selected;
        let app = entry
            .app_id()
            .and_then(|id| self.apps.iter().find(|a| a.id == id));
        let icon: AnyElement = match app {
            Some(app) => render_app_icon(self, app, self.app_accent(app), 24.0).into_any_element(),
            None => div()
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon(
                    entry.icon,
                    16.,
                    if active { c(TEXT_INK) } else { c(TEXT_MUTED) },
                ))
                .into_any_element(),
        };
        div()
            .id(SharedString::from(format!("command-{index}")))
            .h(px(42.))
            .flex_shrink_0()
            .px(px(10.))
            .rounded(px(RADIUS_SM))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.))
            .cursor_pointer()
            .map(|el| {
                if active {
                    el.bg(c(BG_SELECTED))
                } else {
                    el.hover(|s| s.bg(c(BG_SURFACE_SOFT)))
                }
            })
            .on_click(cx.listener(move |s, _, window, cx| s.run_command_at(index, window, cx)))
            .child(icon)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(14.))
                    .text_color(c(TEXT_INK))
                    .clip_lines(1)
                    .child(entry.label),
            )
            .when(!entry.hint.is_empty(), |el| {
                el.child(
                    div()
                        .flex_shrink_0()
                        .font_family(FONT_MONO)
                        .text_size(px(11.))
                        .text_color(c(TEXT_MUTED))
                        .child(entry.hint),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, Entry, MAX_RESULTS, match_score, rank};

    #[test]
    fn better_matches_come_first() {
        let entry =
            |label: &str, words: &str| Entry::new(Command::Help, label, "info").keywords(words);
        let labels = |query: &str| -> Vec<String> {
            rank(
                vec![
                    entry("Clip", "clipboard notes"),
                    entry("Open Notepad", "launch"),
                    entry("Notepad", "text editor"),
                    entry("Keynote", ""),
                ],
                query,
            )
            .into_iter()
            .map(|e| e.label)
            .collect()
        };
        assert_eq!(
            labels("note"),
            ["Notepad", "Open Notepad", "Keynote", "Clip"]
        );
        assert_eq!(labels("OPEN note"), ["Open Notepad"]);
        assert_eq!(labels("launch note"), ["Open Notepad"]);
        assert_eq!(labels("").len(), 4);
        assert!(labels("zzz").is_empty());
    }

    #[test]
    fn every_word_has_to_match() {
        assert!(match_score("open zzz", "Open Notepad", "").is_none());
        assert!(match_score("pad open", "Open Notepad", "").is_some());
    }

    #[test]
    fn long_lists_are_capped() {
        let many = (0..200)
            .map(|i| Entry::new(Command::Help, format!("App {i}"), "info"))
            .collect();
        assert_eq!(rank(many, "app").len(), MAX_RESULTS);
    }
}
