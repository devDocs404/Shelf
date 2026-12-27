mod dialogs;
mod events;
mod installs;
mod keys;
mod layout;
mod library;
mod refresh;

use super::{
    app_page::ShotGallery,
    card,
    command_menu::CommandMenuState,
    home,
    jobs::{FinishedJob, JobOutcome, SpeedMeter},
    markdown::BlockPlaces,
    modals, motion,
    theme::{
        BG_CANVAS, BG_PAGE, BG_SELECTED, BG_SURFACE_SOFT, BG_SURFACE_STRONG, FONT_MONO, FONT_UI,
        ON_NEGATIVE, ON_PRIMARY, PRIMARY, PRIMARY_ACTIVE, RADIUS_FULL, RADIUS_MD, RADIUS_SM,
        SEMANTIC_NEGATIVE, SEMANTIC_NEGATIVE_HOVER, SEMANTIC_POSITIVE, ShelfAssets, TEXT_INK,
        TEXT_MUTED, UPDATE, WIN_CLOSE_ACTIVE, WIN_CLOSE_HOVER, active_palette, apply_theme_mode, c,
        c_alpha, configure_gpui_theme, elevation_shadow, hairline_default, hairline_soft, is_light,
        parse_hex_rgb, set_behind_dialog, set_keyboard_nav, svg_icon, sync_suite_theme,
    },
};
use flume::{Receiver, Sender};
use gpui::{prelude::*, *};
use gpui_component::{
    Root,
    input::{Escape as InputEscape, InputEvent, InputState},
    tooltip::Tooltip,
};
use shelf::{
    core::{
        catalog::{self, CommunitySubmissionKind, PersonalShelfFetchOutcome},
        github::{self, Screenshot},
        installer,
        markdown::{MdBlock, parse_markdown_blocks},
        model::{
            AppSource, Catalog, CatalogApp, InstallKind, InstalledApp, MotionMode,
            PlatformSourceConfig, ReadmeCacheEntry, ReleaseCache, ReleaseInfo, RemovalSeverity,
            RemovedApp, RepoCache, RepoMetadata, SavedSourceFilter, SavedViewMode, ShelfConfig,
            ShelfState, TargetOs, TaskPhase, TaskProgress, ThemeMode, format_bytes,
            is_update_available, is_valid_app_id, normalize_repo_slug, unix_now,
        },
        self_update,
        storage::{self, PersonalShelfCacheMeta, StoragePaths},
    },
    platform,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

pub(super) use refresh::run_bounded_queue;

const MAX_CONCURRENT_NET_WORKERS: usize = 4;
const THEME_POLL_INTERVAL: Duration = Duration::from_secs(3);

pub const fn mod_key_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    }
}

actions!(
    shelf,
    [
        ToggleCommandMenu,
        ToggleDownloads,
        FocusSearch,
        FocusNext,
        FocusPrevious,
        EscapeAction,
        GoBack,
        PreviousItem,
        NextItem,
        RefreshAll,
        OpenAddApp,
        OpenSettings,
        OpenHelp,
        SwitchTabApps,
        SwitchTabInstalled,
        SwitchTabUpdates,
        QuitApp,
        CloseWindow,
    ]
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Apps,
    Installed,
    Updates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFilter {
    All,
    Community,
    MyApps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailsTab {
    Overview,
    ReleaseNotes,
    Packages,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Catalog,
    GitHub,
    Storage,
    Shortcuts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpSection {
    CatalogWorkflow,
    CatalogStandards,
    CatalogTiers,
    GitHubAccess,
    PrivacyPolicy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpWorkflowKind {
    Add,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpWorkflowScope {
    SelfApps,
    Community,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelpState {
    pub section: HelpSection,
    pub workflow_kind: HelpWorkflowKind,
    pub workflow_scope: HelpWorkflowScope,
}

#[derive(Clone)]
pub struct TakedownDraft {
    pub app_id: String,
    pub app_name: String,
    pub repo: String,
    pub requester_role: &'static str,
    pub reason: &'static str,
    pub details_input: Entity<InputState>,
    pub inline_token_input: Entity<InputState>,
    pub show_inline_token_editor: bool,
    pub submitting: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddModalTab {
    Personal,
    RequestCommunity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddDetailsSubtab {
    Basic,
    Packaging,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Status,
    Category,
}

impl SortBy {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Status => "Status",
            Self::Category => "Category",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Grid,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinCtrlAction {
    Minimize,
    Maximize,
    Close,
}

#[derive(Clone)]
pub struct AddAppDraft {
    pub active_tab: AddModalTab,
    pub details_subtab: AddDetailsSubtab,
    pub editing_app_id: Option<String>,
    pub repo_input: Entity<InputState>,
    pub name_input: Entity<InputState>,
    pub tagline_input: Entity<InputState>,
    pub category: String,
    pub category_menu_open: bool,
    pub icon_url_input: Entity<InputState>,
    pub asset_pattern_input: Entity<InputState>,
    pub executable_input: Entity<InputState>,
    pub request_name_input: Entity<InputState>,
    pub request_repo_input: Entity<InputState>,
    pub request_notes_input: Entity<InputState>,
    pub inline_token_input: Entity<InputState>,
    pub show_inline_token_editor: bool,
    pub install_kind: InstallKind,
    pub packaging_os: TargetOs,
    pub platform_configs: BTreeMap<TargetOs, PlatformSourceConfig>,
    pub request_platforms: BTreeSet<TargetOs>,
    pub accent: String,
    pub probing: bool,
    pub probe_error: Option<String>,
    pub probed_app: Option<CatalogApp>,
    pub probed_release: Option<ReleaseInfo>,
    pub probed_meta: Option<RepoMetadata>,
    pub probed_from_manifest: bool,
    pub submitting_request: bool,
    pub request_error: Option<String>,
    pub last_auto_name: String,
    pub last_auto_tagline: String,
    pub last_auto_icon: String,
}

pub struct SettingsDraft {
    pub active_section: SettingsSection,
    pub theme_mode: ThemeMode,
    pub use_suite_theme: bool,
    pub catalog_url_input: Entity<InputState>,
    pub personal_shelf_url_input: Entity<InputState>,
    pub apps_dir_input: Entity<InputState>,
    pub token_input: Entity<InputState>,
    pub self_repo_input: Entity<InputState>,
    pub enable_community_apps: bool,
    pub check_on_startup: bool,
    pub notify_on_updates: bool,
    pub create_shortcuts: bool,
    pub motion_mode: MotionMode,
    pub token_configured: bool,
    pub clear_token_requested: bool,
    pub editing_token: bool,
}

pub enum ModalState {
    None,
    AddApp(Box<AddAppDraft>),
    Settings(SettingsDraft),
    Help(HelpState),
    Takedown(Box<TakedownDraft>),
    ConfirmUninstall(String),
    ConfirmRemovePersonal(String),
    CommandMenu(CommandMenuState),
    /// `index` counts the pictures that finished loading.
    Screenshot {
        app_id: String,
        index: usize,
    },
}

pub struct ActiveJob {
    pub progress: TaskProgress,
    pub cancel: Arc<AtomicBool>,
    pub speed: SpeedMeter,
}

pub type ProbeOutcome = Result<(CatalogApp, Option<ReleaseInfo>, RepoMetadata), String>;

pub enum WorkerEvent {
    ReleaseChecked {
        app_id: String,
        outcome: Result<ReleaseInfo, String>,
    },
    RepoMetadataChecked {
        app_id: String,
        outcome: Result<RepoMetadata, String>,
    },
    ReadmeFetched {
        app_id: String,
        outcome: Result<Option<ReadmeCacheEntry>, String>,
    },
    ScreenshotLoaded {
        app_id: String,
        url: String,
        index: usize,
        result: Result<Screenshot, String>,
    },
    AllChecksFinished,
    SingleCheckFinished,
    RemoteCatalogSynced {
        res: Result<Catalog, String>,
        is_default_feed: bool,
    },
    IconDamaged {
        app_id: String,
        path: PathBuf,
    },
    PersonalShelfSynced {
        res: Result<PersonalShelfFetchOutcome, String>,
        attach_url: Option<String>,
    },
    IconCached {
        app_id: String,
        path: PathBuf,
        discovered_url: Option<String>,
    },
    IconFetchFailed {
        app_id: String,
    },
    JobProgress {
        app_id: String,
        progress: TaskProgress,
    },
    InstallFinished {
        app_id: String,
        result: Result<InstalledApp, String>,
    },
    UninstallFinished {
        app_id: String,
        result: Result<(), String>,
    },
    RepoProbed(Box<ProbeOutcome>),
    CommunityRequestSubmitted(Result<github::CreatedIssue, String>),
    CommunityTakedownSubmitted(Result<github::CreatedIssue, String>),
    DismissToast(u64),
    ShelfUpdateChecked(Result<Option<ReleaseInfo>, String>),
    ShelfSelfUpdateProgress(TaskProgress),
    ShelfSelfUpdateFinished(Result<(), String>),
    DiskUsageUpdated(u64),
    UninstallPreviewSize {
        app_id: String,
        bytes: u64,
    },
    CacheCleared(Result<(), String>),
}

#[derive(Clone)]
pub struct Toast {
    pub id: u64,
    pub message: String,
    pub is_error: bool,
}

pub struct ShelfApp {
    pub data_dir_override: Option<PathBuf>,
    pub paths: StoragePaths,
    pub config: ShelfConfig,
    pub config_load_failed: bool,
    pub state: ShelfState,
    pub state_load_failed: bool,
    pub release_cache: ReleaseCache,
    pub repo_cache: RepoCache,
    pub readme_cache: BTreeMap<String, ReadmeCacheEntry>,
    pub readme_blocks_cache: BTreeMap<String, Vec<MdBlock>>,
    pub release_notes_blocks_cache: BTreeMap<String, Vec<MdBlock>>,
    pub readme_errors: BTreeMap<String, String>,
    pub loading_readme_for: Option<String>,
    pub screenshots: BTreeMap<String, ShotGallery>,
    /// Decoded screenshots of the open app page. Leaving the page frees them.
    pub page_images: Option<(String, Entity<RetainAllImageCache>)>,
    pub base_catalog: Catalog,
    pub remote_catalog: Option<Catalog>,
    pub personal_synced_apps: Vec<CatalogApp>,
    pub personal_shelf_etag: Option<String>,
    pub syncing_personal_shelf: bool,
    pub personal_shelf_error: Option<String>,
    pub apps: Vec<CatalogApp>,
    pub categories: Vec<String>,
    /// How many apps each entry of `categories` holds.
    pub category_counts: Vec<usize>,
    /// Per app, in `apps` order: what search looks through and its place by name.
    list_index: Vec<ListEntry>,
    pub accent_cache: BTreeMap<String, Rgba>,
    pub cached_icons: BTreeMap<String, PathBuf>,
    pub icon_discovery_attempted: BTreeSet<String>,
    pub icon_fetches_in_flight: BTreeSet<String>,
    pub managed_disk_bytes: u64,

    pub tab: Tab,
    pub source_filter: SourceFilter,
    pub category_filter: Option<String>,
    pub sort_by: SortBy,
    pub view_mode: ViewMode,
    pub details_tab: DetailsTab,
    /// The app whose page covers the list, if any.
    pub page_app: Option<String>,
    pub page_anim_gen: u64,
    pub page_scroll: ScrollHandle,
    pub page_blocks: Rc<RefCell<BlockPlaces>>,
    pub shots_scroll: ScrollHandle,
    pub list_scroll: ScrollHandle,
    /// Where the rows drawn in the last frame sit, so the keyboard can bring one into view.
    drawn_rows: RefCell<DrawnRows>,
    /// One handle per drawn row, in the order of `drawn_rows`.
    row_focus: Vec<FocusHandle>,
    /// The last list transition and when it began.
    content_anim: Cell<(u64, Option<Instant>)>,

    pub search_input: Entity<InputState>,
    pub focus_handle: FocusHandle,

    pub open_menu_app: Option<String>,
    pub display_menu_open: bool,
    /// Apps whose latest check failed, with the reason.
    pub failed_checks: BTreeMap<String, String>,
    pub display_anim_gen: u64,
    pub content_anim_gen: u64,
    pub menu_anim_gen: u64,
    pub modal_anim_gen: u64,
    pub modal_section_anim_gen: u64,
    pub prev_settings_section: SettingsSection,
    pub prev_help_section: HelpSection,
    pub refresh_was_busy: bool,
    pub refresh_anim_gen: u64,
    pub settings_spin_gen: u64,
    pub toggled_switch_id: Option<&'static str>,
    pub switch_anim_gen: u64,
    pub details_menu_open: bool,
    pub launching_apps: BTreeSet<String>,
    pub modal: ModalState,
    pub uninstall_preview_bytes: Option<(String, u64)>,
    pub pending_remove_after_uninstall: BTreeSet<String>,
    pub active_jobs: BTreeMap<String, ActiveJob>,
    /// Newest first, kept until Shelf closes.
    pub finished_jobs: VecDeque<FinishedJob>,
    pub downloads_open: bool,
    pub unseen_failure: bool,
    pub system_reduced_motion: bool,
    pub checking_updates: bool,
    pub syncing_catalog: bool,
    pub shelf_update: Option<ReleaseInfo>,
    pub shelf_updating: Option<TaskProgress>,
    pub notified_shelf_version: Option<String>,
    pub notified_app_updates: BTreeMap<String, String>,
    pub toast: Option<Toast>,
    pub next_toast_id: u64,

    pub tx: Sender<WorkerEvent>,
    chrome_applied: bool,
    last_theme_check: Option<Instant>,
}

struct ListEntry {
    /// Name, tagline, author and category in lower case.
    haystack: String,
    name_rank: usize,
}

#[derive(Debug, Clone, Default)]
struct DrawnRows {
    /// From top to bottom, with a gap if the focused row was scrolled far away.
    rows: Vec<usize>,
    total: usize,
    stride: f32,
    /// Distance from the top of the scroll area to the first row, before scrolling.
    top: f32,
}

/// More than a tall 4K screen shows at once.
const MAX_DRAWN_ROWS: usize = 96;

pub fn run(data_dir_override: Option<PathBuf>) -> Result<()> {
    let outcome = std::rc::Rc::new(std::cell::RefCell::new(Ok(())));
    let startup = outcome.clone();

    Application::new().with_assets(ShelfAssets).run(move |cx| {
        gpui_component::init(cx);
        configure_gpui_theme(cx, ThemeMode::System);

        cx.bind_keys([
            KeyBinding::new("secondary-k", ToggleCommandMenu, Some("ShelfRoot")),
            KeyBinding::new("secondary-j", ToggleDownloads, Some("ShelfRoot")),
            KeyBinding::new("secondary-f", FocusSearch, Some("ShelfRoot")),
            KeyBinding::new("escape", EscapeAction, Some("ShelfRoot")),
            KeyBinding::new("alt-left", GoBack, Some("ShelfRoot")),
            KeyBinding::new("left", PreviousItem, Some("ShelfRoot")),
            KeyBinding::new("right", NextItem, Some("ShelfRoot")),
            KeyBinding::new("tab", FocusNext, Some("ShelfRoot")),
            KeyBinding::new("shift-tab", FocusPrevious, Some("ShelfRoot")),
            KeyBinding::new("f5", RefreshAll, Some("ShelfRoot")),
            KeyBinding::new("secondary-r", RefreshAll, Some("ShelfRoot")),
            KeyBinding::new("secondary-n", OpenAddApp, Some("ShelfRoot")),
            KeyBinding::new("secondary-,", OpenSettings, Some("ShelfRoot")),
            KeyBinding::new("f1", OpenHelp, Some("ShelfRoot")),
            KeyBinding::new("secondary-1", SwitchTabApps, Some("ShelfRoot")),
            KeyBinding::new("secondary-2", SwitchTabInstalled, Some("ShelfRoot")),
            KeyBinding::new("secondary-3", SwitchTabUpdates, Some("ShelfRoot")),
            KeyBinding::new("secondary-q", QuitApp, Some("ShelfRoot")),
            KeyBinding::new("secondary-w", CloseWindow, Some("ShelfRoot")),
        ]);

        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let startup_paths = StoragePaths::resolve(data_dir_override.as_deref(), None);
        let config_load = storage::load_config_safely(&startup_paths);
        let saved_placement = config_load.value.window_placement.clamped();
        let rect = Bounds::centered(
            None,
            size(
                px(saved_placement.width as f32),
                px(saved_placement.height as f32),
            ),
            cx,
        );
        let initial_window_bounds = if saved_placement.maximized {
            WindowBounds::Maximized(rect)
        } else {
            WindowBounds::Windowed(rect)
        };
        let result = cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Shelf".into()),
                    appears_transparent: true,
                    traffic_light_position: if cfg!(target_os = "macos") {
                        Some(point(px(14.), px(22.)))
                    } else {
                        None
                    },
                }),
                window_bounds: Some(initial_window_bounds),
                window_min_size: Some(size(px(760.), px(520.))),
                window_decorations: if cfg!(target_os = "macos") {
                    None
                } else {
                    Some(WindowDecorations::Client)
                },
                app_id: Some("shelf".into()),
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| {
                    ShelfApp::new(data_dir_override, startup_paths, config_load, window, cx)
                });
                cx.new(|cx| Root::new(view, window, cx))
            },
        );

        match result {
            Ok(_) => cx.activate(true),
            Err(err) => {
                *startup.borrow_mut() = Err(err);
                cx.quit();
            }
        }
    });

    outcome.replace(Ok(()))
}

impl ShelfApp {
    fn new(
        data_dir_override: Option<PathBuf>,
        initial_paths: StoragePaths,
        config_load: storage::LoadOutcome<ShelfConfig>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let config_load_failed = config_load.load_error.is_some();
        let config = config_load.value;
        let paths = initial_paths.with_apps_dir(config.apps_dir.as_deref());
        let _ = paths.ensure_dirs();
        storage::cleanup_orphaned_staging(&paths);

        let state_load = storage::load_state_safely(&paths);
        let state_load_failed = state_load.load_error.is_some();
        let state = state_load.value;
        let release_cache = storage::load_release_cache(&paths);
        let repo_cache = storage::load_repo_cache(&paths);
        let base_catalog = catalog::load_embedded_catalog().unwrap_or(Catalog {
            version: 1,
            name: "Community".into(),
            apps: Vec::new(),
            removed_apps: Vec::new(),
        });
        let remote_catalog = storage::load_cached_remote_catalog(&paths);
        let (personal_synced_apps, personal_meta) = if config
            .personal_shelf_url
            .as_deref()
            .is_some_and(|u| !u.trim().is_empty())
        {
            storage::load_cached_personal_shelf(&paths)
        } else {
            (Vec::new(), None)
        };
        let personal_shelf_etag = personal_meta.and_then(|m| m.etag);

        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search apps..."));
        cx.subscribe_in(
            &search_input,
            window,
            |app, input, event, _, cx| match event {
                InputEvent::Change => {
                    // Results live in the list, so searching from an app page returns there.
                    if !input.read(cx).value().trim().is_empty() {
                        app.close_app_page();
                    }
                    // A new search shows its best matches, not wherever the old list was scrolled.
                    app.list_scroll.set_offset(point(px(0.), px(0.)));
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
                _ => {}
            },
        )
        .detach();

        let (tx, rx): (Sender<WorkerEvent>, Receiver<WorkerEvent>) = flume::unbounded();

        let initial_source_filter = match config.source_filter {
            SavedSourceFilter::All => SourceFilter::All,
            SavedSourceFilter::Community => SourceFilter::Community,
            SavedSourceFilter::MyApps => SourceFilter::MyApps,
        };
        let initial_view_mode = match config.view_mode {
            SavedViewMode::Grid => ViewMode::Grid,
            SavedViewMode::List => ViewMode::List,
        };

        let mut app = Self {
            data_dir_override,
            paths,
            config,
            config_load_failed,
            state,
            state_load_failed,
            release_cache,
            repo_cache,
            readme_cache: BTreeMap::new(),
            readme_blocks_cache: BTreeMap::new(),
            release_notes_blocks_cache: BTreeMap::new(),
            readme_errors: BTreeMap::new(),
            loading_readme_for: None,
            screenshots: BTreeMap::new(),
            page_images: None,
            base_catalog,
            remote_catalog,
            personal_synced_apps,
            personal_shelf_etag,
            syncing_personal_shelf: false,
            personal_shelf_error: None,
            apps: Vec::new(),
            categories: Vec::new(),
            category_counts: Vec::new(),
            list_index: Vec::new(),
            accent_cache: BTreeMap::new(),
            cached_icons: BTreeMap::new(),
            icon_discovery_attempted: BTreeSet::new(),
            icon_fetches_in_flight: BTreeSet::new(),
            managed_disk_bytes: 0,
            tab: Tab::Apps,
            source_filter: initial_source_filter,
            category_filter: None,
            sort_by: SortBy::Name,
            view_mode: initial_view_mode,
            details_tab: DetailsTab::Overview,
            page_app: None,
            page_anim_gen: 0,
            page_scroll: ScrollHandle::new(),
            page_blocks: Rc::default(),
            shots_scroll: ScrollHandle::new(),
            list_scroll: ScrollHandle::new(),
            drawn_rows: RefCell::default(),
            row_focus: (0..MAX_DRAWN_ROWS + home::FOCUS_ROWS)
                .map(|_| cx.focus_handle())
                .collect(),
            content_anim: Cell::default(),
            search_input,
            focus_handle: cx.focus_handle(),
            open_menu_app: None,
            display_menu_open: false,
            failed_checks: BTreeMap::new(),
            display_anim_gen: 0,
            content_anim_gen: 0,
            menu_anim_gen: 0,
            modal_anim_gen: 0,
            modal_section_anim_gen: 0,
            prev_settings_section: SettingsSection::General,
            prev_help_section: HelpSection::CatalogWorkflow,
            refresh_was_busy: false,
            refresh_anim_gen: 0,
            settings_spin_gen: 0,
            toggled_switch_id: None,
            switch_anim_gen: 0,
            details_menu_open: false,
            launching_apps: BTreeSet::new(),
            modal: ModalState::None,
            uninstall_preview_bytes: None,
            pending_remove_after_uninstall: BTreeSet::new(),
            active_jobs: BTreeMap::new(),
            finished_jobs: VecDeque::new(),
            downloads_open: false,
            unseen_failure: false,
            system_reduced_motion: platform::prefers_reduced_motion(),
            checking_updates: false,
            syncing_catalog: false,
            shelf_update: None,
            shelf_updating: None,
            notified_shelf_version: None,
            notified_app_updates: BTreeMap::new(),
            toast: None,
            next_toast_id: 0,
            tx,
            chrome_applied: false,
            last_theme_check: None,
        };

        app.rebuild_merged_apps();
        // One directory listing instead of one lookup per app.
        for entry in std::fs::read_dir(&app.paths.icons_dir)
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "png")
                && let Some(id) = path.file_stem().and_then(|stem| stem.to_str())
                && is_valid_app_id(id)
            {
                app.cached_icons.insert(id.to_string(), path);
            }
        }

        app.spawn_icon_check();

        let mut startup_warnings = Vec::new();
        if config_load.load_error.is_some() {
            let backup_note = config_load
                .backup_path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .map(|n| format!(" (backup: {n})"))
                .unwrap_or_default();
            startup_warnings.push(format!(
                "Could not read config.json{backup_note}; saves are paused"
            ));
        }
        if state_load.load_error.is_some() {
            let backup_note = state_load
                .backup_path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .map(|n| format!(" (backup: {n})"))
                .unwrap_or_default();
            startup_warnings.push(format!(
                "Could not read state.json{backup_note}; install changes are paused"
            ));
        }
        if !startup_warnings.is_empty() {
            app.set_toast(startup_warnings.join(" · "), true);
        }

        sync_suite_theme(app.config.use_suite_theme);
        configure_gpui_theme(cx, app.config.theme_mode);
        if super::theme::sync_system_appearance(window, app.config.theme_mode) {
            configure_gpui_theme(cx, app.config.theme_mode);
        }
        let p = active_palette();
        platform::apply_dark_window_chrome(window, is_light(), p.page, p.ink, p.hairline_soft);
        app.chrome_applied = true;

        cx.observe_window_appearance(window, |app, window, cx| {
            if app.config.theme_mode == ThemeMode::System
                && super::theme::sync_system_appearance(window, ThemeMode::System)
            {
                configure_gpui_theme(cx, ThemeMode::System);
                let p = active_palette();
                platform::apply_dark_window_chrome(
                    window,
                    is_light(),
                    p.page,
                    p.ink,
                    p.hairline_soft,
                );
                cx.notify();
            }
        })
        .detach();

        // The shared theme file may have been edited while another window had the focus.
        cx.observe_window_activation(window, |app, window, cx| {
            if window.is_window_active() && sync_suite_theme(app.config.use_suite_theme) {
                app.apply_theme(app.config.theme_mode, window, cx);
                cx.notify();
            }
        })
        .detach();

        app.apply_motion_preference(app.config.motion_mode);
        // Reading the preference is instant on Windows; elsewhere it starts a helper program.
        if cfg!(windows) {
            cx.observe_window_activation(window, |app, window, cx| {
                let system = platform::prefers_reduced_motion();
                if window.is_window_active() && system != app.system_reduced_motion {
                    app.system_reduced_motion = system;
                    app.apply_motion_preference(app.config.motion_mode);
                    cx.notify();
                }
            })
            .detach();
        }
        app.spawn_disk_usage_refresh();
        app.spawn_icon_fetches();
        window.focus(&app.focus_handle);
        if app.config.check_updates_on_startup {
            app.start_check_all_updates_impl(false, true);
            app.start_check_shelf_update();
            app.start_sync_personal_shelf(None, false);
        }

        // Persist maximize/restore changes immediately; save full bounds cleanly on close.
        // A focused card can vanish (dialog opens, Install turns into progress). Without this,
        // every keyboard shortcut would stop working until the next click.
        cx.on_focus_lost(window, |app, window, cx| {
            window.focus(&app.focus_handle);
            cx.notify();
        })
        .detach();
        cx.observe_window_bounds(window, |app, window, _| {
            let prev_max = app.config.window_placement.maximized;
            if app.capture_window_placement(window)
                && app.config.window_placement.maximized != prev_max
            {
                let _ = app.persist_config();
            }
        })
        .detach();
        let view_weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = view_weak.update(cx, |app, _| {
                app.capture_window_placement(window);
                let _ = app.persist_config();
            });
            true
        });

        // Periodic background update check (every 15 minutes) for Shelf and installed apps.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(15 * 60))
                    .await;
                let alive = this.update(cx, |app, _| {
                    app.start_check_all_updates_impl(false, true);
                    app.start_check_shelf_update();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        // Pure event-driven async listener: 0 idle CPU wakeups, instant UI updates.
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(first) = rx.recv_async().await {
                let mut batch = vec![first];
                while let Ok(ev) = rx.try_recv() {
                    batch.push(ev);
                }
                let alive = this.update_in(cx, |app, window, cx| {
                    for ev in batch {
                        app.handle_worker_event(ev, window, cx);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        app
    }

    pub fn persist_config(&self) -> Result<(), String> {
        storage::save_config_guarded(&self.paths, &self.config, self.config_load_failed)
    }

    pub fn capture_window_placement(&mut self, window: &Window) -> bool {
        let is_max = window.is_maximized();
        let prev = self.config.window_placement;
        let next = if is_max {
            shelf::core::model::WindowPlacement {
                maximized: true,
                ..prev
            }
        } else {
            let sz = window.window_bounds().get_bounds().size;
            let w: f32 = sz.width.into();
            let h: f32 = sz.height.into();
            shelf::core::model::WindowPlacement {
                width: w.round().max(1.0) as u32,
                height: h.round().max(1.0) as u32,
                maximized: false,
            }
            .clamped()
        };
        if next != prev {
            self.config.window_placement = next;
            true
        } else {
            false
        }
    }

    pub fn persist_state(&self) -> Result<(), String> {
        storage::save_state_guarded(&self.paths, &self.state, self.state_load_failed)
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.next_toast_id = self.next_toast_id.wrapping_add(1);
        let id = self.next_toast_id;
        self.toast = Some(Toast {
            id,
            message: msg.into(),
            is_error,
        });
        let tx = self.tx.clone();
        let delay = Duration::from_millis(if is_error { 5500 } else { 3500 });
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            let _ = tx.send(WorkerEvent::DismissToast(id));
        });
    }

    pub fn apply_theme(&mut self, mode: ThemeMode, window: &mut Window, cx: &mut Context<Self>) {
        configure_gpui_theme(cx, mode);
        let p = active_palette();
        platform::apply_dark_window_chrome(window, is_light(), p.page, p.ink, p.hairline_soft);
        self.chrome_applied = true;
    }

    pub fn close_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_settings = matches!(self.modal, ModalState::Settings(_));
        self.details_menu_open = false;
        self.modal = ModalState::None;
        window.focus(&self.focus_handle);
        if was_settings {
            sync_suite_theme(self.config.use_suite_theme);
            self.apply_theme(self.config.theme_mode, window, cx);
            self.apply_motion_preference(self.config.motion_mode);
        }
    }

    pub fn apply_motion_preference(&self, mode: MotionMode) {
        motion::set_reduced(match mode {
            MotionMode::System => self.system_reduced_motion,
            MotionMode::Reduced => true,
            MotionMode::Full => false,
        });
    }

    pub fn bump_modal_open(&mut self) {
        self.modal_anim_gen = self.modal_anim_gen.wrapping_add(1);
        self.toggled_switch_id = None;
        self.prev_settings_section = SettingsSection::General;
        self.prev_help_section = HelpSection::CatalogWorkflow;
    }

    pub fn record_switch_toggle(&mut self, id: &'static str) {
        self.toggled_switch_id = Some(id);
        self.switch_anim_gen = self.switch_anim_gen.wrapping_add(1);
    }

    pub fn close_menus(&mut self) -> bool {
        let was_open = self.open_menu_app.is_some()
            || self.display_menu_open
            || self.details_menu_open
            || self.downloads_open;
        self.open_menu_app = None;
        self.display_menu_open = false;
        self.details_menu_open = false;
        self.downloads_open = false;
        was_open
    }

    pub fn toggle_card_menu(&mut self, app_id: String) {
        self.display_menu_open = false;
        if self.open_menu_app.as_deref() == Some(app_id.as_str()) {
            self.open_menu_app = None;
        } else {
            self.open_menu_app = Some(app_id);
            self.menu_anim_gen = self.menu_anim_gen.wrapping_add(1);
        }
    }

    pub fn app_name(&self, id: &str) -> String {
        self.apps
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.name.clone())
            .or_else(|| self.state.installed.get(id).and_then(|i| i.name.clone()))
            .unwrap_or_else(|| id.to_string())
    }

    pub fn orphaned_installed_apps(&self) -> Vec<(InstalledApp, Option<RemovedApp>)> {
        // Asked for on every frame, and almost always empty.
        if self
            .state
            .installed
            .keys()
            .all(|id| self.accent_cache.contains_key(id))
        {
            return Vec::new();
        }
        let removed =
            catalog::active_removed_apps(&self.base_catalog, self.remote_catalog.as_ref());
        catalog::orphaned_installed_apps(&self.apps, &self.state.installed, &removed)
    }

    pub fn app_accent(&self, app: &CatalogApp) -> Rgba {
        self.accent_cache
            .get(&app.id)
            .copied()
            .unwrap_or_else(|| parse_hex_rgb(&app.accent))
    }

    pub fn rebuild_merged_apps(&mut self) {
        self.apps = catalog::merge_catalogs_for_os(
            self.base_catalog.clone(),
            self.remote_catalog.clone(),
            &self.personal_synced_apps,
            &self.config.custom_apps,
            &self.config.hidden_app_ids,
            self.config.enable_community_apps,
            TargetOs::current(),
            true,
        );
        if !self.config.enable_community_apps {
            self.source_filter = SourceFilter::All;
        }
        let mut cats: BTreeMap<String, usize> = BTreeMap::new();
        let mut accents = BTreeMap::new();
        for app in &self.apps {
            if !app.category.trim().is_empty() {
                *cats.entry(app.category.clone()).or_default() += 1;
            }
            accents.insert(app.id.clone(), parse_hex_rgb(&app.accent));
        }
        (self.categories, self.category_counts) = cats.into_iter().unzip();
        self.list_index = build_list_index(&self.apps);
        self.accent_cache = accents;
        if let Some(selected_cat) = &self.category_filter
            && !self.categories.contains(selected_cat)
        {
            self.category_filter = None;
        }
        if let Some(open) = &self.page_app
            && !self.apps.iter().any(|a| a.id == *open)
        {
            self.close_app_page();
        }
    }

    pub fn is_app_update_available(&self, app_id: &str) -> bool {
        let Some(inst) = self.state.installed.get(app_id) else {
            return false;
        };
        let Some(rel) = self.release_cache.entries.get(app_id) else {
            return false;
        };
        is_update_available(&inst.version, &rel.version)
    }

    pub fn update_count(&self) -> usize {
        self.state
            .installed
            .keys()
            .filter(|id| self.accent_cache.contains_key(*id) && self.is_app_update_available(id))
            .count()
    }

    /// Returns sorted indices into `self.apps` without cloning `CatalogApp` records.
    pub fn filtered_app_indices(&self, cx: &App) -> Vec<usize> {
        let query = self
            .search_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let mut indices: Vec<usize> = self
            .apps
            .iter()
            .enumerate()
            .filter(|(idx, app)| {
                if self.tab == Tab::Installed && !self.state.installed.contains_key(&app.id) {
                    return false;
                }
                if self.tab == Tab::Updates && !self.is_app_update_available(&app.id) {
                    return false;
                }
                // Source and category are Discover filters; they must never hide an
                // installed app or a waiting update.
                match self.source_filter {
                    _ if self.tab != Tab::Apps => {}
                    SourceFilter::All => {}
                    SourceFilter::Community => {
                        if app.user_added {
                            return false;
                        }
                    }
                    SourceFilter::MyApps => {
                        if !app.user_added {
                            return false;
                        }
                    }
                }
                if self.tab == Tab::Apps
                    && let Some(cat) = &self.category_filter
                    && &app.category != cat
                {
                    return false;
                }
                query.is_empty() || self.list_index[*idx].haystack.contains(&query)
            })
            .map(|(idx, _)| idx)
            .collect();

        let by_name = |idx: usize| self.list_index[idx].name_rank;
        match self.sort_by {
            SortBy::Name => indices.sort_unstable_by_key(|&idx| by_name(idx)),
            SortBy::Category => indices.sort_unstable_by(|&a, &b| {
                self.apps[a]
                    .category
                    .cmp(&self.apps[b].category)
                    .then_with(|| by_name(a).cmp(&by_name(b)))
            }),
            SortBy::Status => indices.sort_by_cached_key(|&idx| {
                let id = &self.apps[idx].id;
                let rank = if self.is_app_update_available(id) {
                    0
                } else if self.state.installed.contains_key(id) {
                    1
                } else {
                    2
                };
                (rank, by_name(idx))
            }),
        }

        indices
    }
}

impl Render for ShelfApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.config.theme_mode == ThemeMode::System {
            let now = Instant::now();
            if should_poll_theme(
                self.chrome_applied,
                self.last_theme_check,
                now,
                THEME_POLL_INTERVAL,
            ) {
                self.last_theme_check = Some(now);
                let changed = apply_theme_mode(self.config.theme_mode);
                if !self.chrome_applied || changed {
                    self.apply_theme(self.config.theme_mode, window, cx);
                }
            }
        }

        if self.page_images.as_ref().map(|(id, _)| id) != self.page_app.as_ref() {
            self.page_images = self
                .page_app
                .clone()
                .map(|id| (id, RetainAllImageCache::new(cx)));
        }

        let dialog_open = !matches!(self.modal, ModalState::None);
        set_behind_dialog(dialog_open);
        if dialog_open && self.search_input.focus_handle(cx).is_focused(window) {
            // Typing must not reach the search box behind the dialog.
            window.focus(&self.focus_handle);
        }
        if window.focused(cx).is_none() {
            window.focus(&self.focus_handle);
        }

        let sidebar = self.render_sidebar(window, cx).into_any_element();
        let top_bar = self.render_top_bar(window, cx).into_any_element();
        let content = self.render_content(window, cx);
        let status_bar = self.render_status_bar(cx).into_any_element();
        // Everything built from here on is the dialog itself, which the keyboard may reach.
        set_behind_dialog(false);
        let dialog = modals::render_modal(self, window, cx);

        div()
            .id("shelf-root")
            .track_focus(&self.focus_handle)
            .key_context("ShelfRoot")
            .on_action(cx.listener(|app, _: &FocusNext, window, cx| {
                app.move_focus(Window::focus_next, window, cx);
            }))
            .on_action(cx.listener(|app, _: &FocusPrevious, window, cx| {
                app.move_focus(Window::focus_prev, window, cx);
            }))
            .capture_any_mouse_down(cx.listener(|_, _, _, cx| {
                if set_keyboard_nav(false) {
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|app, _: &ToggleCommandMenu, window, cx| {
                app.toggle_command_menu(window, cx);
            }))
            .on_action(cx.listener(|app, _: &ToggleDownloads, _, cx| {
                if matches!(app.modal, ModalState::None) {
                    app.toggle_downloads();
                    cx.notify();
                }
            }))
            .on_action(cx.listener(Self::on_focus_search))
            .on_action(cx.listener(Self::on_escape))
            .on_action(cx.listener(|app, _: &InputEscape, window, cx| {
                app.on_escape(&EscapeAction, window, cx);
            }))
            .on_action(cx.listener(Self::on_go_back))
            .on_action(cx.listener(|app, _: &PreviousItem, _, cx| app.on_step(-1, cx)))
            .on_action(cx.listener(|app, _: &NextItem, _, cx| app.on_step(1, cx)))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|app, _, window, cx| app.on_go_back(&GoBack, window, cx)),
            )
            .on_action(cx.listener(Self::on_refresh_all))
            .on_action(cx.listener(Self::on_open_add_app))
            .on_action(cx.listener(Self::on_open_settings))
            .on_action(cx.listener(Self::on_open_help))
            .on_action(cx.listener(Self::on_switch_tab_apps))
            .on_action(cx.listener(Self::on_switch_tab_installed))
            .on_action(cx.listener(Self::on_switch_tab_updates))
            .on_action(cx.listener(|app, _: &QuitApp, window, cx| {
                app.capture_window_placement(window);
                let _ = app.persist_config();
                cx.quit();
            }))
            .on_action(cx.listener(|app, _: &CloseWindow, window, _| {
                app.capture_window_placement(window);
                let _ = app.persist_config();
                window.remove_window();
            }))
            .relative()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_row()
            .font_family(FONT_UI)
            .bg(c(BG_PAGE))
            .text_color(c(TEXT_INK))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| {
                    if app.close_menus() {
                        cx.notify();
                    }
                }),
            )
            .child(sidebar)
            .child(
                div()
                    .id("shelf-body")
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(top_bar)
                    .child(content)
                    .child(status_bar),
            )
            .children(dialog)
            .children(self.render_toast(cx))
    }
}

fn build_list_index(apps: &[CatalogApp]) -> Vec<ListEntry> {
    let names: Vec<String> = apps.iter().map(|a| a.name.to_ascii_lowercase()).collect();
    let mut order: Vec<usize> = (0..apps.len()).collect();
    order.sort_by(|&a, &b| names[a].cmp(&names[b]));
    let mut ranks = vec![0; apps.len()];
    for (rank, idx) in order.into_iter().enumerate() {
        ranks[idx] = rank;
    }
    apps.iter()
        .zip(ranks)
        .map(|(app, name_rank)| ListEntry {
            haystack: format!(
                "{} {} {} {}",
                app.name, app.tagline, app.author, app.category
            )
            .to_ascii_lowercase(),
            name_rank,
        })
        .collect()
}

fn should_poll_theme(
    chrome_applied: bool,
    last_check: Option<Instant>,
    now: Instant,
    interval: Duration,
) -> bool {
    if !chrome_applied {
        return true;
    }
    match last_check {
        None => true,
        Some(prev) => now.saturating_duration_since(prev) >= interval,
    }
}

#[cfg(test)]
mod tests {
    use super::{build_list_index, should_poll_theme};
    use shelf::core::model::CatalogApp;
    use std::time::{Duration, Instant};

    #[test]
    fn list_index_ranks_names_without_caring_about_case() {
        let app = |id: &str, name: &str| -> CatalogApp {
            serde_json::from_value(serde_json::json!({
                "id": id, "name": name, "tagline": "Edits Text", "author": "Dev",
                "category": "Editors", "accent": "#58A6FF",
                "source": { "type": "github_release", "repo": "dev/tool" }
            }))
            .unwrap()
        };
        let index = build_list_index(&[app("a", "zed"), app("b", "Atom"), app("c", "atom")]);
        let ranks: Vec<usize> = index.iter().map(|e| e.name_rank).collect();
        assert_eq!(ranks, [2, 0, 1]);
        assert_eq!(index[0].haystack, "zed edits text dev editors");
    }

    #[test]
    fn theme_polling_is_throttled_after_initial_apply() {
        let t0 = Instant::now();
        let interval = Duration::from_secs(3);

        assert!(should_poll_theme(false, None, t0, interval));
        assert!(should_poll_theme(false, Some(t0), t0, interval));
        assert!(should_poll_theme(true, None, t0, interval));
        assert!(!should_poll_theme(
            true,
            Some(t0),
            t0 + Duration::from_millis(2999),
            interval
        ));
        assert!(should_poll_theme(true, Some(t0), t0 + interval, interval));
    }
}
