use super::{
    card, modals,
    theme::{
        ACCENT_STEEL, BG_CARD, BG_DEEPEST, BG_PAGE, BG_RAISED, BG_RAISED_ACTIVE, BG_RAISED_HOVER,
        FONT_MONO, FONT_UI, PRIMARY_BTN_ACTIVE, PRIMARY_BTN_BG, PRIMARY_BTN_HOVER,
        PRIMARY_BTN_TEXT, SEMANTIC_NEGATIVE, SEMANTIC_POSITIVE, ShelfAssets, TEXT_MUTED,
        TEXT_PRIMARY, TEXT_SECONDARY, active_palette, c, c_alpha, configure_gpui_theme,
        floating_shadow, hairline_default, hairline_hover, is_light, keycap, parse_hex_rgb,
        refresh_system_theme, svg_icon, top_highlight_shadow,
    },
};
use flume::{Receiver, Sender};
use gpui::{prelude::*, *};
use gpui_component::{
    Root,
    input::{Input, InputEvent, InputState},
};
use shelf::{
    core::{
        catalog::{self, CommunitySubmissionKind},
        github, installer,
        model::{
            AppSource, AppStatus, Catalog, CatalogApp, InstallKind, InstalledApp, ReadmeCacheEntry,
            ReleaseCache, ReleaseInfo, RepoCache, RepoMetadata, ShelfConfig, ShelfState, TaskPhase,
            TaskProgress, compute_app_status, format_bytes, is_update_available, is_valid_app_id,
            normalize_repo_slug, sanitize_path_label, unix_now,
        },
        self_update,
        storage::{self, StoragePaths},
    },
    platform,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

const MAX_CONCURRENT_NET_WORKERS: usize = 4;
const THEME_POLL_INTERVAL: Duration = Duration::from_secs(3);

actions!(shelf, [FocusSearch, EscapeAction, RefreshAll]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Apps,
    Updates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFilter {
    All,
    Community,
    MyApps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    All,
    Installed,
    Updates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailsTab {
    Overview,
    ReleaseNotes,
    Packages,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Status,
    Category,
}

impl SortBy {
    pub fn next(self) -> Self {
        match self {
            Self::Name => Self::Status,
            Self::Status => Self::Category,
            Self::Category => Self::Name,
        }
    }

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
    pub editing_app_id: Option<String>,
    pub repo_input: Entity<InputState>,
    pub name_input: Entity<InputState>,
    pub tagline_input: Entity<InputState>,
    pub category_input: Entity<InputState>,
    pub icon_url_input: Entity<InputState>,
    pub asset_pattern_input: Entity<InputState>,
    pub executable_input: Entity<InputState>,
    pub install_kind: InstallKind,
    pub show_advanced: bool,
    pub accent: String,
    pub probing: bool,
    pub probe_error: Option<String>,
    pub probed_app: Option<CatalogApp>,
    pub probed_release: Option<ReleaseInfo>,
    pub probed_meta: Option<RepoMetadata>,
    pub last_auto_name: String,
    pub last_auto_tagline: String,
    pub last_auto_icon: String,
}

pub struct SettingsDraft {
    pub catalog_url_input: Entity<InputState>,
    pub apps_dir_input: Entity<InputState>,
    pub token_input: Entity<InputState>,
    pub self_repo_input: Entity<InputState>,
    pub enable_community_apps: bool,
    pub check_on_startup: bool,
    pub create_shortcuts: bool,
    pub show_advanced: bool,
    pub token_configured: bool,
    pub clear_token_requested: bool,
}

pub enum ModalState {
    None,
    Details(String),
    AddApp(Box<AddAppDraft>),
    Settings(SettingsDraft),
    ConfirmUninstall(String),
    ConfirmRemovePersonal(String),
}

pub struct ActiveJob {
    pub progress: TaskProgress,
    pub cancel: Arc<AtomicBool>,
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
    AllChecksFinished,
    SingleCheckFinished,
    RemoteCatalogSynced {
        res: Result<Catalog, String>,
        is_default_feed: bool,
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
    pub readme_blocks_cache: BTreeMap<String, Vec<github::MdBlock>>,
    pub release_notes_blocks_cache: BTreeMap<String, Vec<github::MdBlock>>,
    pub readme_errors: BTreeMap<String, String>,
    pub loading_readme_for: Option<String>,
    pub base_catalog: Catalog,
    pub remote_catalog: Option<Catalog>,
    pub apps: Vec<CatalogApp>,
    pub categories: Vec<String>,
    pub accent_cache: BTreeMap<String, Rgba>,
    pub cached_icons: BTreeMap<String, PathBuf>,
    pub icon_discovery_attempted: BTreeSet<String>,
    pub icon_fetches_in_flight: BTreeSet<String>,
    pub managed_disk_bytes: u64,

    pub tab: Tab,
    pub source_filter: SourceFilter,
    pub status_filter: StatusFilter,
    pub category_filter: Option<String>,
    pub sort_by: SortBy,
    pub view_mode: ViewMode,
    pub details_tab: DetailsTab,

    pub search_input: Entity<InputState>,
    pub focus_handle: FocusHandle,

    pub open_menu_app: Option<String>,
    pub modal: ModalState,
    pub uninstall_preview_bytes: Option<(String, u64)>,
    pub pending_remove_after_uninstall: BTreeSet<String>,
    pub active_jobs: BTreeMap<String, ActiveJob>,
    pub checking_updates: bool,
    pub syncing_catalog: bool,
    pub shelf_update: Option<ReleaseInfo>,
    pub shelf_updating: Option<TaskProgress>,
    pub toast: Option<Toast>,

    pub tx: Sender<WorkerEvent>,
    chrome_applied: bool,
    last_theme_check: Option<Instant>,
}

pub fn run(data_dir_override: Option<PathBuf>) -> Result<()> {
    let outcome = std::rc::Rc::new(std::cell::RefCell::new(Ok(())));
    let startup = outcome.clone();

    Application::new().with_assets(ShelfAssets).run(move |cx| {
        gpui_component::init(cx);
        configure_gpui_theme(cx);

        cx.bind_keys([
            KeyBinding::new("ctrl-k", FocusSearch, Some("ShelfRoot")),
            KeyBinding::new("escape", EscapeAction, Some("ShelfRoot")),
            KeyBinding::new("f5", RefreshAll, Some("ShelfRoot")),
        ]);

        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1140.), px(700.)), cx);
        let result = cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Shelf".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(760.), px(520.))),
                window_decorations: Some(WindowDecorations::Client),
                app_id: Some("shelf".into()),
                ..Default::default()
            },
            move |window, cx| {
                let data_override = data_dir_override.clone();
                let view = cx.new(|cx| ShelfApp::new(data_override, window, cx));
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_paths = StoragePaths::resolve(data_dir_override.as_deref(), None);
        let config_load = storage::load_config_safely(&initial_paths);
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
        });
        let remote_catalog = storage::load_cached_remote_catalog(&paths);

        let mut cached_icons = BTreeMap::new();
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search")
                .clean_on_escape()
        });
        cx.subscribe_in(&search_input, window, |_, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();

        let (tx, rx): (Sender<WorkerEvent>, Receiver<WorkerEvent>) = flume::unbounded();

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
            base_catalog,
            remote_catalog,
            apps: Vec::new(),
            categories: Vec::new(),
            accent_cache: BTreeMap::new(),
            cached_icons: BTreeMap::new(),
            icon_discovery_attempted: BTreeSet::new(),
            icon_fetches_in_flight: BTreeSet::new(),
            managed_disk_bytes: 0,
            tab: Tab::Apps,
            source_filter: SourceFilter::All,
            status_filter: StatusFilter::All,
            category_filter: None,
            sort_by: SortBy::Name,
            view_mode: ViewMode::Grid,
            details_tab: DetailsTab::Overview,
            search_input,
            focus_handle: cx.focus_handle(),
            open_menu_app: None,
            modal: ModalState::None,
            uninstall_preview_bytes: None,
            pending_remove_after_uninstall: BTreeSet::new(),
            active_jobs: BTreeMap::new(),
            checking_updates: false,
            syncing_catalog: false,
            shelf_update: None,
            shelf_updating: None,
            toast: None,
            tx,
            chrome_applied: false,
            last_theme_check: None,
        };

        app.rebuild_merged_apps();
        for item in &app.apps {
            if !is_valid_app_id(&item.id) {
                continue;
            }
            let p = app.paths.icons_dir.join(format!("{}.png", item.id));
            if p.exists() {
                cached_icons.insert(item.id.clone(), p);
            }
        }
        app.cached_icons = cached_icons;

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

        app.spawn_disk_usage_refresh();
        app.spawn_icon_fetches();
        window.focus(&app.focus_handle);
        if app.config.check_updates_on_startup {
            app.start_check_all_updates_impl(false, true);
            app.start_check_shelf_update();
        }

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

    fn handle_worker_event(
        &mut self,
        ev: WorkerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            WorkerEvent::ReleaseChecked { app_id, outcome } => match outcome {
                Ok(info) => {
                    self.cache_release(app_id, info);
                }
                Err(err) => self.set_toast(err, true),
            },
            WorkerEvent::RepoMetadataChecked { app_id, outcome } => {
                if let Ok(meta) = outcome {
                    self.repo_cache.entries.insert(app_id, meta);
                }
            }
            WorkerEvent::ReadmeFetched { app_id, outcome } => {
                if self.loading_readme_for.as_deref() == Some(app_id.as_str()) {
                    self.loading_readme_for = None;
                }
                match outcome {
                    Ok(Some(entry)) => {
                        self.readme_errors.remove(&app_id);
                        let _ = storage::save_readme_cache(&self.paths, &app_id, &entry);
                        self.cache_readme(app_id, entry);
                    }
                    Ok(None) => {
                        self.readme_errors.remove(&app_id);
                    }
                    Err(err) => {
                        self.readme_errors.insert(app_id, err);
                    }
                }
            }
            WorkerEvent::AllChecksFinished => {
                self.checking_updates = false;
                let _ = storage::save_release_cache(&self.paths, &self.release_cache);
                let _ = storage::save_repo_cache(&self.paths, &self.repo_cache);
            }
            WorkerEvent::SingleCheckFinished => {
                let _ = storage::save_release_cache(&self.paths, &self.release_cache);
                let _ = storage::save_repo_cache(&self.paths, &self.repo_cache);
            }
            WorkerEvent::RemoteCatalogSynced {
                res,
                is_default_feed,
            } => {
                self.syncing_catalog = false;
                match res {
                    Ok(cat) => {
                        let _ = storage::save_cached_remote_catalog(&self.paths, &cat);
                        self.remote_catalog = Some(cat);
                        self.rebuild_merged_apps();
                        self.spawn_icon_fetches();
                        self.start_check_all_updates_impl(false, false);
                        if !is_default_feed {
                            self.set_toast("Catalog synced", false);
                        }
                    }
                    Err(err) => {
                        // Silently fall back to embedded community.json when default feed returns 404.
                        let is_unpushed_default = is_default_feed && err.contains("HTTP 404");
                        if !is_unpushed_default {
                            self.set_toast(err, true);
                        }
                    }
                }
            }
            WorkerEvent::IconCached {
                app_id,
                path,
                discovered_url,
            } => {
                self.icon_fetches_in_flight.remove(&app_id);
                self.cached_icons.insert(app_id.clone(), path);
                if let Some(url) = discovered_url {
                    if let Some(app) = self.apps.iter_mut().find(|a| a.id == app_id)
                        && app.icon_url.as_deref().is_none_or(|u| u.trim().is_empty())
                    {
                        app.icon_url = Some(url.clone());
                    }
                    if !self.config_load_failed
                        && let Some(custom) =
                            self.config.custom_apps.iter_mut().find(|a| a.id == app_id)
                        && custom
                            .icon_url
                            .as_deref()
                            .is_none_or(|u| u.trim().is_empty())
                    {
                        custom.icon_url = Some(url);
                        let _ = self.persist_config();
                    }
                }
            }
            WorkerEvent::IconFetchFailed { app_id } => {
                self.icon_fetches_in_flight.remove(&app_id);
            }
            WorkerEvent::JobProgress { app_id, progress } => {
                if let Some(job) = self.active_jobs.get_mut(&app_id) {
                    job.progress = progress;
                }
            }
            WorkerEvent::InstallFinished { app_id, result } => {
                self.active_jobs.remove(&app_id);
                match result {
                    Ok(installed) => {
                        let app_name = self.app_name(&app_id);
                        let ver = installed.version.clone();
                        self.state.installed.insert(app_id, installed);
                        if let Err(err) = self.persist_state() {
                            self.set_toast(err, true);
                        } else {
                            self.set_toast(format!("{app_name} {ver} installed"), false);
                        }
                        self.spawn_disk_usage_refresh();
                    }
                    Err(err) => self.set_toast(err, true),
                }
            }
            WorkerEvent::UninstallFinished { app_id, result } => {
                self.active_jobs.remove(&app_id);
                let remove_after = self.pending_remove_after_uninstall.remove(&app_id);
                match result {
                    Ok(()) => {
                        let app_name = self.app_name(&app_id);
                        self.state.installed.remove(&app_id);
                        let state_res = self.persist_state();
                        if remove_after {
                            let prev_custom = self.config.custom_apps.clone();
                            catalog::remove_personal_app(&mut self.config, &app_id);
                            let config_res = self.persist_config();
                            if config_res.is_err() {
                                self.config.custom_apps = prev_custom;
                            } else {
                                if matches!(
                                    &self.modal,
                                    ModalState::Details(id) | ModalState::ConfirmRemovePersonal(id)
                                        if id == &app_id
                                ) {
                                    self.modal = ModalState::None;
                                }
                                self.rebuild_merged_apps();
                            }
                            if let Err(err) = state_res.and(config_res) {
                                self.set_toast(err, true);
                            } else {
                                self.set_toast(
                                    format!("Uninstalled and removed {app_name}"),
                                    false,
                                );
                            }
                        } else if let Err(err) = state_res {
                            self.set_toast(err, true);
                        } else {
                            self.set_toast(format!("Uninstalled {app_name}"), false);
                        }
                        self.spawn_disk_usage_refresh();
                    }
                    Err(err) => self.set_toast(err, true),
                }
            }
            WorkerEvent::RepoProbed(res) => {
                let (name_inp, tag_inp, icon_inp, prev_auto_name, prev_auto_tag, prev_auto_icon) =
                    match &self.modal {
                        ModalState::AddApp(d) => (
                            d.name_input.clone(),
                            d.tagline_input.clone(),
                            d.icon_url_input.clone(),
                            d.last_auto_name.clone(),
                            d.last_auto_tagline.clone(),
                            d.last_auto_icon.clone(),
                        ),
                        _ => return,
                    };
                let mut next_autos = None;
                if let Ok((app, _, _)) = res.as_ref() {
                    let cur_name = name_inp.read(cx).value().trim().to_string();
                    let cur_tag = tag_inp.read(cx).value().trim().to_string();
                    let cur_icon = icon_inp.read(cx).value().trim().to_string();
                    let new_name = app.name.clone();
                    let new_tag = app.tagline.clone();
                    let new_icon = app.icon_url.clone().unwrap_or_default();

                    if cur_name.is_empty() || cur_name == prev_auto_name {
                        name_inp.update(cx, |s, cx| s.set_value(new_name.clone(), window, cx));
                    }
                    if cur_tag.is_empty() || cur_tag == prev_auto_tag {
                        tag_inp.update(cx, |s, cx| s.set_value(new_tag.clone(), window, cx));
                    }
                    if cur_icon.is_empty() || cur_icon == prev_auto_icon {
                        icon_inp.update(cx, |s, cx| s.set_value(new_icon.clone(), window, cx));
                    }
                    next_autos = Some((new_name, new_tag, new_icon));
                }
                if let ModalState::AddApp(draft) = &mut self.modal {
                    draft.probing = false;
                    match *res {
                        Ok((app, release, meta)) => {
                            if let Some((n, t, i)) = next_autos {
                                draft.last_auto_name = n;
                                draft.last_auto_tagline = t;
                                draft.last_auto_icon = i;
                            }
                            draft.probe_error = None;
                            draft.probed_app = Some(app);
                            draft.probed_release = release;
                            draft.probed_meta = Some(meta);
                        }
                        Err(err) => draft.probe_error = Some(err),
                    }
                }
            }
            WorkerEvent::ShelfUpdateChecked(res) => match res {
                Ok(opt) => self.shelf_update = opt,
                Err(err) => self.set_toast(err, true),
            },
            WorkerEvent::ShelfSelfUpdateProgress(p) => {
                self.shelf_updating = Some(p);
            }
            WorkerEvent::ShelfSelfUpdateFinished(res) => {
                self.shelf_updating = None;
                match res {
                    Ok(()) => cx.quit(),
                    Err(err) => self.set_toast(err, true),
                }
            }
            WorkerEvent::DiskUsageUpdated(bytes) => {
                self.managed_disk_bytes = bytes;
            }
            WorkerEvent::UninstallPreviewSize { app_id, bytes } => {
                self.uninstall_preview_bytes = Some((app_id, bytes));
            }
            WorkerEvent::CacheCleared(res) => match res {
                Ok(()) => {
                    self.release_cache = Default::default();
                    self.repo_cache = Default::default();
                    self.readme_cache.clear();
                    self.readme_blocks_cache.clear();
                    self.release_notes_blocks_cache.clear();
                    self.cached_icons.clear();
                    self.icon_discovery_attempted.clear();
                    self.icon_fetches_in_flight.clear();
                    self.remote_catalog = None;
                    self.rebuild_merged_apps();
                    self.set_toast("Cache cleared", false);
                    self.spawn_icon_fetches();
                    self.start_check_all_updates();
                }
                Err(err) => self.set_toast(err, true),
            },
        }
    }

    pub fn persist_config(&self) -> Result<(), String> {
        storage::save_config_guarded(&self.paths, &self.config, self.config_load_failed)
    }

    pub fn persist_state(&self) -> Result<(), String> {
        storage::save_state_guarded(&self.paths, &self.state, self.state_load_failed)
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some(Toast {
            message: msg.into(),
            is_error,
        });
    }

    pub fn cache_readme(&mut self, app_id: String, entry: ReadmeCacheEntry) {
        let blocks = github::parse_markdown_blocks(&entry.content);
        self.readme_blocks_cache.insert(app_id.clone(), blocks);
        self.readme_cache.insert(app_id, entry);
    }

    pub fn cache_release(&mut self, app_id: String, info: ReleaseInfo) {
        let blocks = github::parse_markdown_blocks(info.release_notes.trim());
        self.release_notes_blocks_cache
            .insert(app_id.clone(), blocks);
        self.release_cache.entries.insert(app_id, info);
    }

    pub fn ensure_release_notes_cached(&mut self, app_id: &str) {
        if !self.release_notes_blocks_cache.contains_key(app_id)
            && let Some(rel) = self.release_cache.entries.get(app_id)
        {
            let blocks = github::parse_markdown_blocks(rel.release_notes.trim());
            self.release_notes_blocks_cache
                .insert(app_id.to_string(), blocks);
        }
    }

    pub fn open_details_modal(&mut self, app_id: String) {
        self.open_menu_app = None;
        self.details_tab = DetailsTab::Overview;
        self.modal = ModalState::Details(app_id.clone());
        self.ensure_release_notes_cached(&app_id);
        self.fetch_readme_for_app(app_id);
    }

    pub fn fetch_readme_for_app(&mut self, app_id: String) {
        self.readme_errors.remove(&app_id);

        if !self.readme_cache.contains_key(&app_id)
            && let Some(disk_entry) = storage::load_readme_cache(&self.paths, &app_id)
        {
            self.cache_readme(app_id.clone(), disk_entry);
        }

        let Some(app) = self.apps.iter().find(|a| a.id == app_id) else {
            return;
        };
        let repo = app.source.repo().to_string();
        let cached = self.readme_cache.get(&app_id).cloned();
        if cached.is_none() {
            self.loading_readme_for = Some(app_id.clone());
        }
        let token = self.config.github_token.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res =
                github::fetch_repo_readme(&repo, cached.as_ref(), token.as_deref()).map(|out| {
                    match out {
                        github::ReadmeFetchOutcome::Updated(opt) => opt,
                        github::ReadmeFetchOutcome::NotModified(entry) => Some(entry),
                    }
                });
            let _ = tx.send(WorkerEvent::ReadmeFetched {
                app_id,
                outcome: res,
            });
        });
    }

    pub fn open_uninstall_modal(&mut self, app_id: String) {
        self.open_menu_app = None;
        self.uninstall_preview_bytes = None;

        if let Some(inst) = self.state.installed.get(&app_id)
            && inst.install_kind.is_portable()
            && inst.install_dir.exists()
        {
            let dir = inst.install_dir.clone();
            let id = app_id.clone();
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let bytes = storage::dir_size_bytes(&dir);
                let _ = tx.send(WorkerEvent::UninstallPreviewSize { app_id: id, bytes });
            });
        }

        self.modal = ModalState::ConfirmUninstall(app_id);
    }

    pub fn toggle_card_menu(&mut self, app_id: String) {
        if self.open_menu_app.as_deref() == Some(app_id.as_str()) {
            self.open_menu_app = None;
        } else {
            self.open_menu_app = Some(app_id);
        }
    }

    pub fn app_name(&self, id: &str) -> String {
        self.apps
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| id.to_string())
    }

    pub fn app_accent(&self, app: &CatalogApp) -> Rgba {
        self.accent_cache
            .get(&app.id)
            .copied()
            .unwrap_or_else(|| parse_hex_rgb(&app.accent))
    }

    pub fn rebuild_merged_apps(&mut self) {
        self.apps = catalog::merge_catalogs(
            self.base_catalog.clone(),
            self.remote_catalog.clone(),
            &self.config.custom_apps,
            &self.config.hidden_app_ids,
            self.config.enable_community_apps,
        );
        if !self.config.enable_community_apps {
            self.source_filter = SourceFilter::All;
        }
        let mut cats = BTreeSet::new();
        let mut accents = BTreeMap::new();
        for app in &self.apps {
            if !app.category.trim().is_empty() {
                cats.insert(app.category.clone());
            }
            accents.insert(app.id.clone(), parse_hex_rgb(&app.accent));
        }
        self.categories = cats.into_iter().collect();
        self.accent_cache = accents;
        if let Some(selected_cat) = &self.category_filter
            && !self.categories.contains(selected_cat)
        {
            self.category_filter = None;
        }
    }

    fn spawn_disk_usage_refresh(&self) {
        let dirs: Vec<PathBuf> = self
            .state
            .installed
            .values()
            .filter(|i| i.install_kind.is_portable() && i.install_dir.exists())
            .map(|i| i.install_dir.clone())
            .collect();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let total: u64 = dirs.iter().map(|d| storage::dir_size_bytes(d)).sum();
            let _ = tx.send(WorkerEvent::DiskUsageUpdated(total));
        });
    }

    pub fn spawn_icon_fetches(&mut self) {
        let tasks = plan_icon_fetches(
            &self.apps,
            &self.paths.icons_dir,
            &mut self.icon_fetches_in_flight,
            &mut self.icon_discovery_attempted,
        );
        if tasks.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let api_agent = github::build_api_agent();
            let probe_agent = github::build_icon_probe_agent();
            run_bounded_queue(&tasks, MAX_CONCURRENT_NET_WORKERS, |task| {
                let outcome = match &task.kind {
                    IconFetchKind::DirectUrl(url) => {
                        github::fetch_and_cache_icon_with_agent(&api_agent, url, &task.dest)
                            .ok()
                            .map(|path| (path, None))
                    }
                    IconFetchKind::DiscoverRepo(repo) => github::discover_repo_icon_url_with_agent(
                        &probe_agent,
                        repo,
                    )
                    .and_then(|url| {
                        github::fetch_and_cache_icon_with_agent(&api_agent, &url, &task.dest)
                            .ok()
                            .map(|path| (path, Some(url)))
                    }),
                };
                if let Some((path, discovered_url)) = outcome {
                    let _ = tx.send(WorkerEvent::IconCached {
                        app_id: task.app_id.clone(),
                        path,
                        discovered_url,
                    });
                } else {
                    let _ = tx.send(WorkerEvent::IconFetchFailed {
                        app_id: task.app_id.clone(),
                    });
                }
            });
        });
    }

    pub fn start_check_all_updates(&mut self) {
        self.start_check_all_updates_impl(true, true);
    }

    pub fn start_check_all_updates_impl(&mut self, force: bool, sync_remote: bool) {
        let plan = plan_refresh_work(
            force,
            sync_remote,
            self.config.enable_community_apps,
            self.syncing_catalog,
            self.checking_updates,
            &self.apps,
            &self.release_cache,
            &self.repo_cache,
            unix_now(),
        );

        let release_cache = self.release_cache.clone();
        let repo_cache = self.repo_cache.clone();
        let token = self.config.github_token.clone();
        let tx = self.tx.clone();

        if plan.start_remote_sync {
            let custom_url = self
                .config
                .catalog_url
                .clone()
                .filter(|s| !s.trim().is_empty());
            let is_default_feed = custom_url.is_none();
            let feed_url =
                custom_url.unwrap_or_else(|| catalog::DEFAULT_COMMUNITY_CATALOG_URL.into());

            self.syncing_catalog = true;
            let tok = token.clone();
            let tx_cat = tx.clone();
            std::thread::spawn(move || {
                let res = catalog::fetch_remote_catalog(&feed_url, tok.as_deref());
                let _ = tx_cat.send(WorkerEvent::RemoteCatalogSynced {
                    res,
                    is_default_feed,
                });
            });
        }

        let apps_to_check = plan.apps_to_check;
        if apps_to_check.is_empty() {
            return;
        }

        self.checking_updates = true;
        std::thread::spawn(move || {
            let agent = github::build_api_agent();
            run_bounded_queue(&apps_to_check, MAX_CONCURRENT_NET_WORKERS, |app| {
                let cached_rel = release_cache.entries.get(&app.id);
                let cached_repo = repo_cache.entries.get(&app.id);
                let tok = token.as_deref();
                let rel_res =
                    github::fetch_latest_release_with_agent(&agent, &app.source, cached_rel, tok)
                        .map(|o| o.into_info());
                let _ = tx.send(WorkerEvent::ReleaseChecked {
                    app_id: app.id.clone(),
                    outcome: rel_res,
                });

                let repo_res = github::fetch_repo_metadata_with_agent(
                    &agent,
                    app.source.repo(),
                    cached_repo,
                    tok,
                )
                .map(|o| o.into_meta());
                let _ = tx.send(WorkerEvent::RepoMetadataChecked {
                    app_id: app.id.clone(),
                    outcome: repo_res,
                });
            });
            let _ = tx.send(WorkerEvent::AllChecksFinished);
        });
    }

    pub fn start_check_single_update(&self, app_id: &str) {
        let Some(app) = self.apps.iter().find(|a| a.id == app_id).cloned() else {
            return;
        };
        let cached_rel = self.release_cache.entries.get(&app.id).cloned();
        let cached_repo = self.repo_cache.entries.get(&app.id).cloned();
        let token = self.config.github_token.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let agent = github::build_api_agent();
            let rel_res = github::fetch_latest_release_with_agent(
                &agent,
                &app.source,
                cached_rel.as_ref(),
                token.as_deref(),
            )
            .map(|o| o.into_info());
            let _ = tx.send(WorkerEvent::ReleaseChecked {
                app_id: app.id.clone(),
                outcome: rel_res,
            });
            let repo_res = github::fetch_repo_metadata_with_agent(
                &agent,
                app.source.repo(),
                cached_repo.as_ref(),
                token.as_deref(),
            )
            .map(|o| o.into_meta());
            let _ = tx.send(WorkerEvent::RepoMetadataChecked {
                app_id: app.id,
                outcome: repo_res,
            });
            let _ = tx.send(WorkerEvent::SingleCheckFinished);
        });
    }

    pub fn start_install_or_update(&mut self, app_id: &str) {
        if self.state_load_failed {
            self.set_toast(storage::STATE_WRITE_BLOCKED_MSG, true);
            return;
        }
        if self.active_jobs.contains_key(app_id) {
            return;
        }
        let Some(app) = self.apps.iter().find(|a| a.id == app_id).cloned() else {
            return;
        };
        let Some(release) = self.release_cache.entries.get(app_id).cloned() else {
            self.set_toast(format!("Fetching release metadata for {}", app.name), false);
            self.start_check_single_update(app_id);
            return;
        };

        let cancel = Arc::new(AtomicBool::new(false));
        let initial_progress = TaskProgress {
            phase: TaskPhase::Downloading,
            bytes_done: 0,
            bytes_total: release.selected_asset.as_ref().map(|a| a.size),
            message: format!("Starting {}", app.name),
        };
        self.active_jobs.insert(
            app_id.to_string(),
            ActiveJob {
                progress: initial_progress,
                cancel: cancel.clone(),
            },
        );

        let paths = self.paths.clone();
        let config = self.config.clone();
        let existing = self.state.installed.get(app_id).cloned();
        let tx = self.tx.clone();
        let id = app.id.clone();

        std::thread::spawn(move || {
            let tx_prog = tx.clone();
            let id_prog = id.clone();
            let result = installer::install_or_update_app(
                &paths,
                &config,
                &app,
                &release,
                existing.as_ref(),
                cancel,
                move |progress| {
                    let _ = tx_prog.send(WorkerEvent::JobProgress {
                        app_id: id_prog.clone(),
                        progress,
                    });
                },
            );
            let _ = tx.send(WorkerEvent::InstallFinished { app_id: id, result });
        });
    }

    pub fn start_update_all(&mut self) {
        let ids: Vec<String> = self
            .apps
            .iter()
            .filter(|a| self.is_app_update_available(&a.id))
            .map(|a| a.id.clone())
            .collect();
        for id in ids {
            self.start_install_or_update(&id);
        }
    }

    pub fn cancel_job(&mut self, app_id: &str) {
        if let Some(job) = self.active_jobs.get(app_id) {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn start_uninstall(&mut self, app_id: &str) {
        if self.state_load_failed {
            self.set_toast(storage::STATE_WRITE_BLOCKED_MSG, true);
            return;
        }
        if self.active_jobs.contains_key(app_id) {
            return;
        }
        let Some(installed) = self.state.installed.get(app_id).cloned() else {
            return;
        };
        let app_name = self.app_name(app_id);
        let cancel = Arc::new(AtomicBool::new(false));
        self.active_jobs.insert(
            app_id.to_string(),
            ActiveJob {
                progress: TaskProgress {
                    phase: TaskPhase::Uninstalling,
                    bytes_done: 0,
                    bytes_total: None,
                    message: format!("Uninstalling {app_name}"),
                },
                cancel,
            },
        );

        let tx = self.tx.clone();
        let id = app_id.to_string();
        std::thread::spawn(move || {
            let tx_prog = tx.clone();
            let id_prog = id.clone();
            let result = installer::uninstall_app(&app_name, &installed, move |progress| {
                let _ = tx_prog.send(WorkerEvent::JobProgress {
                    app_id: id_prog.clone(),
                    progress,
                });
            });
            let _ = tx.send(WorkerEvent::UninstallFinished { app_id: id, result });
        });
    }

    pub fn launch_app(&mut self, app_id: &str) {
        let Some(installed) = self.state.installed.get(app_id) else {
            return;
        };
        if let Err(err) =
            platform::launch_executable(&installed.executable_path, &installed.install_dir)
        {
            self.set_toast(err, true);
        }
    }

    pub fn toggle_desktop_shortcut(&mut self, app_id: &str) {
        if self.state_load_failed {
            self.set_toast(storage::STATE_WRITE_BLOCKED_MSG, true);
            return;
        }
        let Some(app) = self.apps.iter().find(|a| a.id == app_id).cloned() else {
            return;
        };
        let Some(installed) = self.state.installed.get_mut(app_id) else {
            return;
        };
        let Some(desk) = platform::desktop_dir() else {
            self.set_toast("Desktop directory unavailable", true);
            return;
        };
        let safe_name = sanitize_path_label(&app.name);
        let lnk = desk.join(format!("{safe_name}.lnk"));
        if lnk.exists() {
            platform::remove_shortcut(&lnk);
            installed.shortcuts.retain(|p| p != &lnk);
            if let Err(err) = self.persist_state() {
                self.set_toast(err, true);
            } else {
                self.set_toast(format!("Removed desktop shortcut for {}", app.name), false);
            }
        } else {
            match platform::create_shortcut(&installed.executable_path, &lnk, &app.tagline) {
                Ok(()) => {
                    installed.shortcuts.push(lnk);
                    if let Err(err) = self.persist_state() {
                        self.set_toast(err, true);
                    } else {
                        self.set_toast(format!("Created desktop shortcut for {}", app.name), false);
                    }
                }
                Err(err) => self.set_toast(err, true),
            }
        }
    }

    pub fn open_remove_personal_modal(&mut self, app_id: String) {
        self.open_menu_app = None;
        if self.active_jobs.contains_key(&app_id) {
            self.set_toast(
                "Cannot remove an app while an operation is in progress",
                true,
            );
            return;
        }
        self.uninstall_preview_bytes = None;
        if let Some(inst) = self.state.installed.get(&app_id)
            && inst.install_kind.is_portable()
            && inst.install_dir.exists()
        {
            let dir = inst.install_dir.clone();
            let id = app_id.clone();
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let bytes = storage::dir_size_bytes(&dir);
                let _ = tx.send(WorkerEvent::UninstallPreviewSize { app_id: id, bytes });
            });
        }
        self.modal = ModalState::ConfirmRemovePersonal(app_id);
    }

    pub fn remove_personal_app_only(&mut self, app_id: &str) {
        if self.config_load_failed {
            self.set_toast(storage::CONFIG_WRITE_BLOCKED_MSG, true);
            return;
        }
        if self.active_jobs.contains_key(app_id) {
            self.set_toast(
                "Cannot remove an app while an operation is in progress",
                true,
            );
            return;
        }
        let was_installed = self.state.installed.contains_key(app_id);
        if was_installed && self.state_load_failed {
            self.set_toast(storage::STATE_WRITE_BLOCKED_MSG, true);
            return;
        }
        let app_name = self.app_name(app_id);
        let prev_custom = self.config.custom_apps.clone();
        let prev_installed = self.state.installed.get(app_id).cloned();

        catalog::remove_personal_app(&mut self.config, app_id);
        if let Err(err) = self.persist_config() {
            self.config.custom_apps = prev_custom;
            self.set_toast(err, true);
            return;
        }
        if was_installed {
            self.state.installed.remove(app_id);
            if let Err(err) = self.persist_state() {
                if let Some(inst) = prev_installed {
                    self.state.installed.insert(app_id.to_string(), inst);
                }
                self.config.custom_apps = prev_custom;
                let _ = self.persist_config();
                self.set_toast(err, true);
                return;
            }
            self.spawn_disk_usage_refresh();
        }
        if matches!(
            &self.modal,
            ModalState::Details(id) | ModalState::ConfirmRemovePersonal(id) if id == app_id
        ) {
            self.modal = ModalState::None;
        }
        self.rebuild_merged_apps();
        self.set_toast(format!("Removed {app_name} from My Apps"), false);
    }

    pub fn uninstall_and_remove_personal_app(&mut self, app_id: &str) {
        if self.config_load_failed {
            self.set_toast(storage::CONFIG_WRITE_BLOCKED_MSG, true);
            return;
        }
        if self.state_load_failed {
            self.set_toast(storage::STATE_WRITE_BLOCKED_MSG, true);
            return;
        }
        if self.active_jobs.contains_key(app_id) {
            self.set_toast(
                "Cannot remove an app while an operation is in progress",
                true,
            );
            return;
        }
        if !self.state.installed.contains_key(app_id) {
            self.remove_personal_app_only(app_id);
            return;
        }
        self.pending_remove_after_uninstall
            .insert(app_id.to_string());
        self.start_uninstall(app_id);
    }

    pub fn hide_community_app(&mut self, app_id: &str) {
        if self.config_load_failed {
            self.set_toast(storage::CONFIG_WRITE_BLOCKED_MSG, true);
            return;
        }
        if self.active_jobs.contains_key(app_id) {
            self.set_toast("Cannot hide an app while an operation is in progress", true);
            return;
        }
        if self.state.installed.contains_key(app_id) {
            self.set_toast("Uninstall this app before hiding it", true);
            return;
        }
        let app_name = self.app_name(app_id);
        let prev_hidden = self.config.hidden_app_ids.clone();
        if !catalog::hide_community_app(&mut self.config, app_id) {
            return;
        }
        if let Err(err) = self.persist_config() {
            self.config.hidden_app_ids = prev_hidden;
            self.set_toast(err, true);
            return;
        }
        if matches!(&self.modal, ModalState::Details(id) if id == app_id) {
            self.modal = ModalState::None;
        }
        self.rebuild_merged_apps();
        self.set_toast(
            format!("Hid {app_name} — restore anytime in Settings"),
            false,
        );
    }

    pub fn restore_community_app(&mut self, app_id: &str) {
        if self.config_load_failed {
            self.set_toast(storage::CONFIG_WRITE_BLOCKED_MSG, true);
            return;
        }
        let prev_hidden = self.config.hidden_app_ids.clone();
        if !catalog::restore_community_app(&mut self.config, app_id) {
            return;
        }
        if let Err(err) = self.persist_config() {
            self.config.hidden_app_ids = prev_hidden;
            self.set_toast(err, true);
            return;
        }
        self.rebuild_merged_apps();
        let name = self.app_name(app_id);
        self.spawn_icon_fetches();
        self.set_toast(format!("Restored {name}"), false);
    }

    pub fn restore_all_community_apps(&mut self) {
        if self.config_load_failed {
            self.set_toast(storage::CONFIG_WRITE_BLOCKED_MSG, true);
            return;
        }
        let prev_hidden = self.config.hidden_app_ids.clone();
        let count = catalog::restore_all_community_apps(&mut self.config);
        if count == 0 {
            return;
        }
        if let Err(err) = self.persist_config() {
            self.config.hidden_app_ids = prev_hidden;
            self.set_toast(err, true);
            return;
        }
        self.rebuild_merged_apps();
        self.spawn_icon_fetches();
        let noun = if count == 1 { "app" } else { "apps" };
        self.set_toast(format!("Restored {count} community {noun}"), false);
    }

    pub fn submit_community_edit(&mut self, app_id: &str) {
        let Some(app) = self.apps.iter().find(|a| a.id == app_id) else {
            return;
        };
        match catalog::build_community_issue_url(app, CommunitySubmissionKind::EditApp)
            .and_then(|url| platform::open_url(&url))
        {
            Ok(()) => self.set_toast(
                "Opened Community edit form on GitHub — maintainer review required",
                false,
            ),
            Err(err) => self.set_toast(err, true),
        }
    }

    pub fn trigger_add_modal_probe(&mut self, cx: &mut Context<Self>) {
        let repo_input = match &self.modal {
            ModalState::AddApp(d) => {
                if d.probing {
                    return;
                }
                d.repo_input.clone()
            }
            _ => return,
        };
        let repo_val = repo_input.read(cx).value().to_string();
        if let ModalState::AddApp(d) = &mut self.modal {
            d.probing = true;
            d.probe_error = None;
        }
        let token = self.config.github_token.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = github::probe_repo(&repo_val, token.as_deref());
            let _ = tx.send(WorkerEvent::RepoProbed(Box::new(res)));
        });
        cx.notify();
    }

    pub fn start_check_shelf_update(&self) {
        let Some(repo) = self
            .config
            .shelf_self_repo
            .clone()
            .filter(|s| !s.trim().is_empty())
        else {
            return;
        };
        let token = self.config.github_token.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = self_update::check_shelf_update(&repo, token.as_deref());
            let _ = tx.send(WorkerEvent::ShelfUpdateChecked(res));
        });
    }

    pub fn start_apply_shelf_update(&mut self) {
        let Some(rel) = self.shelf_update.clone() else {
            return;
        };
        if self.shelf_updating.is_some() {
            return;
        }
        self.shelf_updating = Some(TaskProgress {
            phase: TaskPhase::Downloading,
            bytes_done: 0,
            bytes_total: rel.selected_asset.as_ref().map(|a| a.size),
            message: "Updating Shelf".into(),
        });
        let token = self.config.github_token.clone();
        let data_dir_override = self.data_dir_override.clone();
        let tx = self.tx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        std::thread::spawn(move || {
            let tx_prog = tx.clone();
            let res = self_update::download_and_apply_self_update(
                &rel,
                token.as_deref(),
                data_dir_override.as_deref(),
                cancel,
                move |p| {
                    let _ = tx_prog.send(WorkerEvent::ShelfSelfUpdateProgress(p));
                },
            );
            let _ = tx.send(WorkerEvent::ShelfSelfUpdateFinished(res));
        });
    }

    fn open_add_edit_modal(
        &mut self,
        existing: Option<CatalogApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu_app = None;
        let is_edit = existing.is_some();
        let (
            editing_app_id,
            repo_val,
            name_val,
            tag_val,
            cat_val,
            icon_val,
            asset_val,
            exe_val,
            install_kind,
            accent,
            show_advanced,
            probed_release,
            probed_meta,
        ) = if let Some(app) = existing {
            let AppSource::GithubRelease {
                repo,
                asset_patterns,
                executable,
                install_kind,
                ..
            } = &app.source;
            let assets = asset_patterns.join(", ");
            let exe = executable.clone().unwrap_or_default();
            let adv = !assets.is_empty() || !exe.is_empty() || *install_kind != InstallKind::Auto;
            let rel = self.release_cache.entries.get(&app.id).cloned();
            let meta = self.repo_cache.entries.get(&app.id).cloned();
            (
                Some(app.id),
                repo.clone(),
                app.name,
                app.tagline,
                app.category,
                app.icon_url.unwrap_or_default(),
                assets,
                exe,
                *install_kind,
                app.accent,
                adv,
                rel,
                meta,
            )
        } else {
            (
                None,
                String::new(),
                String::new(),
                String::new(),
                "Utilities".into(),
                String::new(),
                String::new(),
                String::new(),
                InstallKind::Auto,
                "#58A6FF".into(),
                false,
                None,
                None,
            )
        };

        let repo_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(repo_val)
                .placeholder("owner/repo or GitHub URL")
        });
        cx.subscribe_in(&repo_input, window, |this, inp, event, _, cx| match event {
            InputEvent::PressEnter { .. } => {
                this.trigger_add_modal_probe(cx);
            }
            InputEvent::Change => {
                let raw = inp.read(cx).value().to_string();
                let mut changed = false;
                if let ModalState::AddApp(d) = &mut this.modal
                    && d.editing_app_id.is_none()
                    && let Some(probed) = &d.probed_app
                {
                    let same_repo = normalize_repo_slug(&raw)
                        .is_ok_and(|slug| slug.eq_ignore_ascii_case(probed.source.repo()));
                    if !same_repo {
                        d.probed_app = None;
                        d.probed_release = None;
                        d.probed_meta = None;
                        d.probe_error = None;
                        changed = true;
                    }
                }
                if changed {
                    cx.notify();
                }
            }
            _ => {}
        })
        .detach();
        let name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(name_val)
                .placeholder("App name")
        });
        let tagline_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(tag_val)
                .placeholder("Short description")
        });
        let category_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(cat_val)
                .placeholder("Category")
        });
        let icon_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(icon_val)
                .placeholder("Auto-detected from repo or paste PNG/ICO URL")
        });
        let asset_pattern_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(asset_val)
                .placeholder("e.g. *win*x64*.zip")
        });
        let executable_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(exe_val)
                .placeholder("e.g. app.exe")
        });
        if is_edit {
            name_input.update(cx, |s, cx| s.focus(window, cx));
        } else {
            repo_input.update(cx, |s, cx| s.focus(window, cx));
        }

        self.modal = ModalState::AddApp(Box::new(AddAppDraft {
            editing_app_id,
            repo_input,
            name_input,
            tagline_input,
            category_input,
            icon_url_input,
            asset_pattern_input,
            executable_input,
            install_kind,
            show_advanced,
            accent,
            probing: false,
            probe_error: None,
            probed_app: None,
            probed_release,
            probed_meta,
            last_auto_name: String::new(),
            last_auto_tagline: String::new(),
            last_auto_icon: String::new(),
        }));
    }

    pub fn open_add_app_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_add_edit_modal(None, window, cx);
    }

    pub fn open_edit_app_modal(
        &mut self,
        app_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(existing) = self
            .config
            .custom_apps
            .iter()
            .find(|a| a.id == app_id)
            .cloned()
        {
            self.open_add_edit_modal(Some(existing), window, cx);
        }
    }

    pub fn open_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu_app = None;
        let token_configured = self
            .config
            .github_token
            .as_deref()
            .is_some_and(|t| !t.trim().is_empty());

        let catalog_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(self.config.catalog_url.clone().unwrap_or_default())
                .placeholder(catalog::DEFAULT_COMMUNITY_CATALOG_URL)
        });
        let apps_dir_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(self.paths.apps_dir.display().to_string())
                .placeholder("Portable apps folder")
        });
        let token_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(if token_configured {
                    "Enter new token to replace"
                } else {
                    "Optional GitHub token (ghp_...)"
                })
        });
        let self_repo_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(self.config.shelf_self_repo.clone().unwrap_or_default())
                .placeholder("owner/Shelf")
        });

        self.modal = ModalState::Settings(SettingsDraft {
            catalog_url_input,
            apps_dir_input,
            token_input,
            self_repo_input,
            enable_community_apps: self.config.enable_community_apps,
            check_on_startup: self.config.check_updates_on_startup,
            create_shortcuts: self.config.create_start_menu_shortcuts,
            show_advanced: false,
            token_configured,
            clear_token_requested: false,
        });
    }

    pub fn browse_apps_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose install folder for portable apps".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(chosen) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |app, window, cx| {
                if let ModalState::Settings(draft) = &app.modal {
                    let chosen_str = chosen.display().to_string();
                    draft
                        .apps_dir_input
                        .update(cx, |s, cx| s.set_value(chosen_str, window, cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn export_my_apps_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.config.custom_apps.is_empty() {
            self.set_toast("No apps in My Apps to export", true);
            return;
        }
        let start_dir = platform::desktop_dir().unwrap_or_else(|| self.paths.root.clone());
        let apps_snapshot = self.config.custom_apps.clone();
        let rx = cx.prompt_for_new_path(&start_dir, Some("shelf-my-apps.json"));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(dest))) = rx.await else {
                return;
            };
            let count = apps_snapshot.len();
            let res = storage::export_my_apps(&dest, &apps_snapshot);
            let _ = this.update_in(cx, |app, _, cx| {
                match res {
                    Ok(()) => app.set_toast(format!("Exported {count} apps from My Apps"), false),
                    Err(err) => app.set_toast(err, true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn import_my_apps_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import My Apps backup JSON".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(src) = paths.into_iter().next() else {
                return;
            };
            let res = storage::import_my_apps(&src);
            let _ = this.update_in(cx, |app, _, cx| {
                match res {
                    Ok(imported) => {
                        if app.config_load_failed {
                            app.set_toast(storage::CONFIG_WRITE_BLOCKED_MSG, true);
                            cx.notify();
                            return;
                        }
                        let prev_custom_len = app.config.custom_apps.len();
                        let prev_hidden = app.config.hidden_app_ids.clone();
                        let mut added = 0usize;
                        for entry in imported {
                            if catalog::register_custom_app(&mut app.config, entry) {
                                added += 1;
                            }
                        }
                        if let Err(err) = app.persist_config() {
                            app.config.custom_apps.truncate(prev_custom_len);
                            app.config.hidden_app_ids = prev_hidden;
                            app.set_toast(err, true);
                        } else {
                            app.rebuild_merged_apps();
                            app.spawn_icon_fetches();
                            app.start_check_all_updates();
                            app.set_toast(format!("Imported {added} apps into My Apps"), false);
                        }
                    }
                    Err(err) => app.set_toast(err, true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn clear_app_cache(&self) {
        let paths = self.paths.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = storage::clear_cache(&paths);
            let _ = tx.send(WorkerEvent::CacheCleared(res));
        });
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
        self.apps
            .iter()
            .filter(|a| self.is_app_update_available(&a.id))
            .count()
    }

    /// Returns sorted indices into `self.apps` without cloning `CatalogApp` records.
    pub fn filtered_app_indices(&self, cx: &App) -> Vec<usize> {
        let query = self.search_input.read(cx).value().to_ascii_lowercase();
        let mut indices: Vec<usize> = self
            .apps
            .iter()
            .enumerate()
            .filter(|(_, app)| {
                if self.tab == Tab::Updates && !self.is_app_update_available(&app.id) {
                    return false;
                }
                match self.source_filter {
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
                match self.status_filter {
                    StatusFilter::All => {}
                    StatusFilter::Installed => {
                        if !self.state.installed.contains_key(&app.id) {
                            return false;
                        }
                    }
                    StatusFilter::Updates => {
                        if !self.is_app_update_available(&app.id) {
                            return false;
                        }
                    }
                }
                if let Some(cat) = &self.category_filter
                    && &app.category != cat
                {
                    return false;
                }
                if !query.is_empty() {
                    let hay = format!(
                        "{} {} {} {}",
                        app.name, app.tagline, app.author, app.category
                    )
                    .to_ascii_lowercase();
                    if !hay.contains(&query) {
                        return false;
                    }
                }
                true
            })
            .map(|(idx, _)| idx)
            .collect();

        indices.sort_by(|&ia, &ib| {
            let a = &self.apps[ia];
            let b = &self.apps[ib];
            match self.sort_by {
                SortBy::Name => a
                    .name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase()),
                SortBy::Category => a
                    .category
                    .cmp(&b.category)
                    .then_with(|| a.name.cmp(&b.name)),
                SortBy::Status => {
                    let rank = |id: &str| match compute_app_status(
                        self.state.installed.get(id),
                        self.release_cache.entries.get(id),
                    ) {
                        AppStatus::UpdateAvailable { .. } => 0,
                        AppStatus::InstalledUpToDate(_) => 1,
                        AppStatus::NotInstalled => 2,
                    };
                    rank(&a.id)
                        .cmp(&rank(&b.id))
                        .then_with(|| a.name.cmp(&b.name))
                }
            }
        });

        indices
    }

    fn on_focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn on_escape(&mut self, _: &EscapeAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_menu_app.is_some() {
            self.open_menu_app = None;
            cx.notify();
            return;
        }
        if !matches!(self.modal, ModalState::None) {
            self.modal = ModalState::None;
            cx.notify();
            return;
        }
        if !self.search_input.read(cx).value().is_empty() {
            self.search_input
                .update(cx, |s, cx| s.set_value("", window, cx));
            cx.notify();
        }
    }

    fn on_refresh_all(&mut self, _: &RefreshAll, _: &mut Window, cx: &mut Context<Self>) {
        self.start_check_all_updates();
        cx.notify();
    }

    fn render_titlebar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let updates = self.update_count();
        let is_max = window.is_maximized();
        let search_focused = self
            .search_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);

        div()
            .id("shelf-titlebar")
            .h(px(56.))
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .bg(c(BG_DEEPEST))
            .border_b_1()
            .border_color(hairline_default())
            .child(
                // Unified draggable + double-click-to-maximize titlebar region
                div()
                    .id("titlebar-drag-zone")
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .h_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .window_control_area(WindowControlArea::Drag)
                    .on_mouse_down(MouseButton::Left, |ev, window, cx| {
                        if ev.click_count == 2 {
                            platform::toggle_window_maximize(window);
                            cx.stop_propagation();
                        }
                    })
                    .on_mouse_down(MouseButton::Right, |ev, window, cx| {
                        window.show_window_menu(ev.position);
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .h_full()
                            .pl(px(20.))
                            .gap(px(20.))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(svg_icon("shelf-logo", 16., c(TEXT_PRIMARY)))
                                    .child(
                                        div()
                                            .text_size(px(16.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(TEXT_PRIMARY))
                                            .child("Shelf"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .h_full()
                                    .gap(px(4.))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .child(self.render_nav_tab("Apps", Tab::Apps, None, cx))
                                    .child(self.render_nav_tab(
                                        "Updates",
                                        Tab::Updates,
                                        (updates > 0).then_some(updates),
                                        cx,
                                    )),
                            ),
                    )
                    .child(
                        // Center Search Field (36px height, fluid width, never pushes right controls off-screen)
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .px(px(16.))
                            .h_full()
                            .child(
                                div()
                                    .id("titlebar-search-box")
                                    .w_full()
                                    .max_w(px(360.))
                                    .min_w(px(140.))
                                    .h(px(36.))
                                    .px(px(12.))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.))
                                    .rounded(px(8.))
                                    .bg(c(BG_RAISED))
                                    .border_1()
                                    .border_color(if search_focused {
                                        c_alpha(ACCENT_STEEL, 0.55)
                                    } else {
                                        hairline_default()
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .child(svg_icon("search", 16., c(TEXT_MUTED)))
                                    .child(
                                        div().flex_1().min_w_0().child(
                                            Input::new(&self.search_input)
                                                .bordered(false)
                                                .focus_bordered(false)
                                                .appearance(false),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(4.))
                                            .child(keycap("Ctrl"))
                                            .child(keycap("K")),
                                    ),
                            ),
                    ),
            )
            .child(
                // Right Toolbar + Windows Controls
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .h_full()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("btn-add-app")
                            .h(px(32.))
                            .px(px(12.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .rounded(px(8.))
                            .bg(c(BG_RAISED))
                            .border_1()
                            .border_color(hairline_default())
                            .shadow(top_highlight_shadow())
                            .hover(|s| s.bg(c(BG_RAISED_HOVER)).border_color(hairline_hover()))
                            .active(|s| s.bg(c(BG_RAISED_ACTIVE)))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(TEXT_PRIMARY))
                            .on_click(cx.listener(|app, _, window, cx| {
                                app.open_add_app_modal(window, cx);
                                cx.notify();
                            }))
                            .child(svg_icon("plus", 14., c(TEXT_SECONDARY)))
                            .child("Add app"),
                    )
                    .child(
                        div()
                            .id("btn-refresh")
                            .size(px(32.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .bg(c(BG_RAISED))
                            .border_1()
                            .border_color(hairline_default())
                            .shadow(top_highlight_shadow())
                            .hover(|s| s.bg(c(BG_RAISED_HOVER)).border_color(hairline_hover()))
                            .active(|s| s.bg(c(BG_RAISED_ACTIVE)))
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.start_check_all_updates();
                                cx.notify();
                            }))
                            .child(svg_icon(
                                "refresh",
                                14.,
                                if self.checking_updates {
                                    c(ACCENT_STEEL)
                                } else {
                                    c(TEXT_SECONDARY)
                                },
                            )),
                    )
                    .child(
                        div()
                            .id("btn-settings")
                            .size(px(32.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .bg(c(BG_RAISED))
                            .border_1()
                            .border_color(hairline_default())
                            .shadow(top_highlight_shadow())
                            .hover(|s| s.bg(c(BG_RAISED_HOVER)).border_color(hairline_hover()))
                            .active(|s| s.bg(c(BG_RAISED_ACTIVE)))
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, window, cx| {
                                app.open_settings_modal(window, cx);
                                cx.notify();
                            }))
                            .child(svg_icon("settings", 14., c(TEXT_SECONDARY))),
                    )
                    .child(div().w(px(1.)).h(px(20.)).mx(px(4.)).bg(hairline_default()))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .h_full()
                            .child(self.render_win_ctrl(
                                "win-min",
                                "window-minimize",
                                WinCtrlAction::Minimize,
                            ))
                            .child(self.render_win_ctrl(
                                "win-max",
                                if is_max {
                                    "window-restore"
                                } else {
                                    "window-maximize"
                                },
                                WinCtrlAction::Maximize,
                            ))
                            .child(self.render_win_ctrl(
                                "win-close",
                                "window-close",
                                WinCtrlAction::Close,
                            )),
                    ),
            )
    }

    fn render_nav_tab(
        &self,
        label: &'static str,
        tab: Tab,
        badge: Option<usize>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.tab == tab;
        div()
            .id(SharedString::from(format!("tab-{label}")))
            .h_full()
            .px(px(12.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .border_b_2()
            .border_color(if active {
                c(TEXT_PRIMARY)
            } else {
                c_alpha(BG_DEEPEST, 0.0)
            })
            .text_size(px(14.))
            .font_weight(if active {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(if active {
                c(TEXT_PRIMARY)
            } else {
                c(TEXT_SECONDARY)
            })
            .hover(|s| s.text_color(c(TEXT_PRIMARY)))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                app.tab = tab;
                app.open_menu_app = None;
                cx.notify();
            }))
            .child(label)
            .when_some(badge, |el, count| {
                el.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .child(div().size(px(6.)).rounded(px(99.)).bg(c(ACCENT_STEEL)))
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_size(px(12.))
                                .text_color(c(TEXT_SECONDARY))
                                .child(count.to_string()),
                        ),
                )
            })
    }

    fn render_win_ctrl(
        &self,
        id: &'static str,
        icon: &'static str,
        action: WinCtrlAction,
    ) -> impl IntoElement {
        let is_close = action == WinCtrlAction::Close;
        div()
            .id(id)
            .w(px(44.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| {
                if is_close {
                    s.bg(c_alpha(SEMANTIC_NEGATIVE, 0.85))
                } else {
                    s.bg(c(BG_RAISED))
                }
            })
            .active(move |s| {
                if is_close {
                    s.bg(c(SEMANTIC_NEGATIVE))
                } else {
                    s.bg(c(BG_RAISED_ACTIVE))
                }
            })
            .on_click(move |_, window, _| match action {
                WinCtrlAction::Minimize => window.minimize_window(),
                WinCtrlAction::Maximize => platform::toggle_window_maximize(window),
                WinCtrlAction::Close => window.remove_window(),
            })
            .child(svg_icon(icon, 12., c(TEXT_SECONDARY)))
    }

    fn render_filter_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let updates = self.update_count();
        let mut category_pills = Vec::with_capacity(self.categories.len());
        for cat in &self.categories {
            category_pills.push(self.render_category_pill(Some(cat.clone()), cat.clone(), cx));
        }

        div()
            .w_full()
            .min_w_0()
            .px(px(28.))
            .pt(px(16.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .w_full()
                    .min_w_0()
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
                            .flex_wrap()
                            .when(self.config.enable_community_apps, |el| {
                                el.child(
                                    // Source filter: All | Community | My Apps (32px tall, 8px outer radius -> 6px inner)
                                    div()
                                        .h(px(32.))
                                        .p(px(2.))
                                        .rounded(px(8.))
                                        .bg(c(BG_DEEPEST))
                                        .border_1()
                                        .border_color(hairline_default())
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .child(render_ink_tab_pill(
                                            SharedString::from("source-All"),
                                            "All",
                                            self.source_filter == SourceFilter::All,
                                            cx.listener(|app, _, _, cx| {
                                                app.source_filter = SourceFilter::All;
                                                cx.notify();
                                            }),
                                        ))
                                        .child(render_ink_tab_pill(
                                            SharedString::from("source-Community"),
                                            "Community",
                                            self.source_filter == SourceFilter::Community,
                                            cx.listener(|app, _, _, cx| {
                                                app.source_filter = SourceFilter::Community;
                                                cx.notify();
                                            }),
                                        ))
                                        .child(render_ink_tab_pill(
                                            SharedString::from("source-My Apps"),
                                            "My Apps",
                                            self.source_filter == SourceFilter::MyApps,
                                            cx.listener(|app, _, _, cx| {
                                                app.source_filter = SourceFilter::MyApps;
                                                cx.notify();
                                            }),
                                        )),
                                )
                                .child(div().w(px(1.)).h(px(16.)).bg(hairline_default()))
                            })
                            .child(
                                // Status filter: All | Installed | Updates
                                div()
                                    .h(px(32.))
                                    .p(px(2.))
                                    .rounded(px(8.))
                                    .bg(c(BG_DEEPEST))
                                    .border_1()
                                    .border_color(hairline_default())
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .child(render_ink_tab_pill(
                                        SharedString::from("status-All"),
                                        "All",
                                        self.status_filter == StatusFilter::All,
                                        cx.listener(|app, _, _, cx| {
                                            app.status_filter = StatusFilter::All;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(render_ink_tab_pill(
                                        SharedString::from("status-Installed"),
                                        "Installed",
                                        self.status_filter == StatusFilter::Installed,
                                        cx.listener(|app, _, _, cx| {
                                            app.status_filter = StatusFilter::Installed;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(render_ink_tab_pill(
                                        SharedString::from("status-Updates"),
                                        "Updates",
                                        self.status_filter == StatusFilter::Updates,
                                        cx.listener(|app, _, _, cx| {
                                            app.status_filter = StatusFilter::Updates;
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .when(updates > 0, |el| {
                                el.child(
                                    div()
                                        .id("btn-update-all")
                                        .h(px(32.))
                                        .px(px(12.))
                                        .rounded(px(8.))
                                        .bg(c(PRIMARY_BTN_BG))
                                        .hover(|s| s.bg(c(PRIMARY_BTN_HOVER)))
                                        .active(|s| s.bg(c(PRIMARY_BTN_ACTIVE)))
                                        .cursor_pointer()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.))
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(PRIMARY_BTN_TEXT))
                                        .on_click(cx.listener(|app, _, _, cx| {
                                            app.start_update_all();
                                            cx.notify();
                                        }))
                                        .child(svg_icon("arrow-up", 14., c(PRIMARY_BTN_TEXT)))
                                        .child(format!("Update all ({updates})")),
                                )
                            })
                            .child(
                                div()
                                    .id("btn-sort")
                                    .h(px(32.))
                                    .px(px(12.))
                                    .rounded(px(8.))
                                    .bg(c(BG_CARD))
                                    .border_1()
                                    .border_color(hairline_default())
                                    .hover(|s| s.bg(c(BG_RAISED)).border_color(hairline_hover()))
                                    .active(|s| s.bg(c(BG_RAISED_ACTIVE)))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .text_size(px(12.))
                                    .text_color(c(TEXT_SECONDARY))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.sort_by = app.sort_by.next();
                                        cx.notify();
                                    }))
                                    .child(format!("Sort: {}", self.sort_by.label())),
                            )
                            .child(
                                div()
                                    .h(px(32.))
                                    .p(px(2.))
                                    .rounded(px(8.))
                                    .bg(c(BG_DEEPEST))
                                    .border_1()
                                    .border_color(hairline_default())
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .child(self.render_view_toggle(ViewMode::Grid, "grid", cx))
                                    .child(self.render_view_toggle(ViewMode::List, "list", cx)),
                            ),
                    ),
            )
            .when(!self.categories.is_empty(), |el| {
                el.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .gap(px(4.))
                        .child(self.render_category_pill(None, "All categories", cx))
                        .children(category_pills),
                )
            })
    }

    fn render_category_pill(
        &self,
        cat: Option<String>,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.category_filter == cat;
        let label_s: SharedString = label.into();
        let id = SharedString::from(format!("cat-{label_s}"));
        div()
            .id(id)
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .bg(if active {
                c(BG_RAISED)
            } else {
                c_alpha(BG_CARD, 0.0)
            })
            .border_1()
            .border_color(if active {
                hairline_default()
            } else {
                c_alpha(BG_CARD, 0.0)
            })
            .text_size(px(12.))
            .font_weight(if active {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(if active {
                c(TEXT_PRIMARY)
            } else {
                c(TEXT_MUTED)
            })
            .hover(|s| s.bg(c_alpha(BG_RAISED, 0.6)).text_color(c(TEXT_PRIMARY)))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                app.category_filter = cat.clone();
                cx.notify();
            }))
            .child(label_s)
            .into_any_element()
    }

    fn render_view_toggle(
        &self,
        mode: ViewMode,
        icon: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.view_mode == mode;
        div()
            .id(SharedString::from(format!("view-{icon}")))
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .relative()
            .when(active, |s| {
                s.bg(c(BG_RAISED)).shadow(top_highlight_shadow()).child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left(px(suite_tokens::ink_tab::INSET))
                        .right(px(suite_tokens::ink_tab::INSET))
                        .h(px(suite_tokens::ink_tab::THICKNESS))
                        .rounded(px(suite_tokens::ink_tab::RADIUS))
                        .bg(rgb(active_palette().accent)),
                )
            })
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                app.view_mode = mode;
                cx.notify();
            }))
            .child(svg_icon(
                icon,
                14.,
                if active {
                    c(TEXT_PRIMARY)
                } else {
                    c(TEXT_MUTED)
                },
            ))
    }

    fn render_content(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let indices = self.filtered_app_indices(cx);
        let width_px: f32 = window.viewport_size().width.into();
        let cols = if width_px >= 1280.0 {
            4
        } else if width_px >= 920.0 {
            3
        } else {
            2
        };

        if indices.is_empty() {
            let has_hidden_community = self.source_filter == SourceFilter::Community
                && !catalog::hidden_community_apps(
                    &self.base_catalog,
                    self.remote_catalog.as_ref(),
                    &self.config.custom_apps,
                    &self.config.hidden_app_ids,
                )
                .is_empty();
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(svg_icon("shelf-logo", 32., c(TEXT_MUTED)))
                .child(
                    div()
                        .mt(px(4.))
                        .text_size(px(15.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_PRIMARY))
                        .child(if self.tab == Tab::Updates {
                            "All tools are up to date"
                        } else if (!self.config.enable_community_apps
                            || self.source_filter == SourceFilter::MyApps)
                            && self.config.custom_apps.is_empty()
                        {
                            "No personal apps yet"
                        } else if has_hidden_community {
                            "No visible community apps"
                        } else {
                            "No matching tools"
                        }),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(c(TEXT_SECONDARY))
                        .child(if self.tab == Tab::Updates {
                            "Refresh to check GitHub Releases again"
                        } else if (!self.config.enable_community_apps
                            || self.source_filter == SourceFilter::MyApps)
                            && self.config.custom_apps.is_empty()
                        {
                            "Click Add app to track any GitHub repository locally"
                        } else if has_hidden_community {
                            "Restore hidden apps in Settings"
                        } else {
                            "Clear the search filter or add a repository"
                        }),
                )
                .into_any_element();
        }

        let mut body = div()
            .id("apps-scroll-area")
            .flex_1()
            .w_full()
            .min_w_0()
            .overflow_y_scroll()
            .overflow_x_hidden()
            .px(px(28.))
            .pb(px(24.))
            .flex()
            .flex_col()
            .gap(if self.view_mode == ViewMode::Grid {
                px(16.)
            } else {
                px(8.)
            });

        match self.view_mode {
            ViewMode::Grid => {
                for row_indices in indices.chunks(cols) {
                    let mut row = div().w_full().min_w_0().flex().flex_row().gap(px(16.));
                    for &app_idx in row_indices {
                        let app = &self.apps[app_idx];
                        let card_el = card::render_grid_card(self, app, cx);
                        row = row.child(div().flex_1().min_w_0().child(card_el));
                    }
                    for _ in row_indices.len()..cols {
                        row = row.child(div().flex_1().min_w_0());
                    }
                    body = body.child(row);
                }
            }
            ViewMode::List => {
                for &app_idx in &indices {
                    let app = &self.apps[app_idx];
                    let row_el = card::render_list_row(self, app, cx);
                    body = body.child(row_el);
                }
            }
        }

        body.into_any_element()
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let updates = self.update_count();
        let installed_count = self.state.installed.len();

        let (dot_color, status_text) = if self.checking_updates || self.syncing_catalog {
            (c(ACCENT_STEEL), "Checking for updates".to_string())
        } else if !self.active_jobs.is_empty() {
            let n = self.active_jobs.len();
            let noun = if n == 1 { "task" } else { "tasks" };
            (c(ACCENT_STEEL), format!("{n} {noun} running"))
        } else if updates > 0 {
            let noun = if updates == 1 { "update" } else { "updates" };
            (c(ACCENT_STEEL), format!("{updates} {noun} available"))
        } else {
            let n = self.apps.len();
            let noun = if n == 1 { "app" } else { "apps" };
            (c(SEMANTIC_POSITIVE), format!("All {n} {noun} up to date"))
        };

        div()
            .h(px(32.))
            .w_full()
            .px(px(20.))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .bg(c(BG_DEEPEST))
            .border_t_1()
            .border_color(hairline_default())
            .text_size(px(12.))
            .text_color(c(TEXT_MUTED))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(div().size(px(6.)).rounded(px(99.)).bg(dot_color))
                            .child(
                                div()
                                    .text_color(if updates > 0 {
                                        c(TEXT_SECONDARY)
                                    } else {
                                        c(TEXT_MUTED)
                                    })
                                    .child(status_text),
                            ),
                    )
                    .when_some(self.shelf_update.as_ref(), |el, rel| {
                        let ver = rel.version.clone();
                        el.child(
                            div()
                                .id("btn-shelf-self-update")
                                .h(px(22.))
                                .px(px(8.))
                                .rounded(px(4.))
                                .bg(c_alpha(SEMANTIC_POSITIVE, 0.14))
                                .border_1()
                                .border_color(c_alpha(SEMANTIC_POSITIVE, 0.35))
                                .flex()
                                .items_center()
                                .font_family(FONT_MONO)
                                .text_size(px(11.))
                                .text_color(c(SEMANTIC_POSITIVE))
                                .cursor_pointer()
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.start_apply_shelf_update();
                                    cx.notify();
                                }))
                                .child(match &self.shelf_updating {
                                    Some(p) => p.message.clone(),
                                    None => format!("Shelf {ver} available — Update"),
                                }),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.))
                    .font_family(FONT_MONO)
                    .child(format!(
                        "{installed_count} installed · {}",
                        format_bytes(self.managed_disk_bytes)
                    ))
                    .child(div().w(px(1.)).h(px(12.)).bg(hairline_default()))
                    .child(
                        div()
                            .id("status-github")
                            .cursor_pointer()
                            .hover(|s| s.text_color(c(TEXT_PRIMARY)))
                            .on_click(|_, _, _| {
                                let _ = platform::open_url("https://github.com/devDocs404/Shelf");
                            })
                            .child(svg_icon("github", 14., c(TEXT_MUTED))),
                    )
                    .child(format!("Shelf {}", self_update::current_version())),
            )
    }

    fn render_toast(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let toast = self.toast.as_ref()?;
        let dot_col = if toast.is_error {
            c(SEMANTIC_NEGATIVE)
        } else {
            c(SEMANTIC_POSITIVE)
        };
        let border_col = if toast.is_error {
            c_alpha(SEMANTIC_NEGATIVE, 0.35)
        } else {
            hairline_default()
        };

        let box_el = div()
            .absolute()
            .right(px(24.))
            .bottom(px(40.))
            .max_w(px(400.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(8.))
            .bg(c(BG_CARD))
            .border_1()
            .border_color(border_col)
            .shadow(floating_shadow())
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .size(px(6.))
                    .rounded(px(99.))
                    .bg(dot_col)
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(c(TEXT_PRIMARY))
                    .child(toast.message.clone()),
            )
            .child(
                div()
                    .id("toast-close")
                    .size(px(20.))
                    .rounded(px(4.))
                    .hover(|s| s.bg(c(BG_RAISED)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.toast = None;
                        cx.notify();
                    }))
                    .child(svg_icon("x", 12., c(TEXT_MUTED))),
            );

        Some(box_el.into_any_element())
    }
}

impl Render for ShelfApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        if should_poll_theme(
            self.chrome_applied,
            self.last_theme_check,
            now,
            THEME_POLL_INTERVAL,
        ) {
            self.last_theme_check = Some(now);
            let changed = refresh_system_theme();
            if !self.chrome_applied || changed {
                configure_gpui_theme(cx);
                platform::apply_dark_window_chrome(window, is_light(), active_palette());
                self.chrome_applied = true;
            }
        }

        div()
            .id("shelf-root")
            .key_context("ShelfRoot")
            .on_action(cx.listener(Self::on_focus_search))
            .on_action(cx.listener(Self::on_escape))
            .on_action(cx.listener(Self::on_refresh_all))
            .relative()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .font_family(FONT_UI)
            .bg(c(BG_PAGE))
            .text_color(c(TEXT_PRIMARY))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| {
                    if app.open_menu_app.is_some() {
                        app.open_menu_app = None;
                        cx.notify();
                    }
                }),
            )
            .child(self.render_titlebar(window, cx))
            .child(
                div()
                    .id("shelf-body")
                    .track_focus(&self.focus_handle)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(self.render_filter_bar(cx))
                    .child(self.render_content(window, cx))
                    .child(self.render_status_bar(cx)),
            )
            .children(self.render_toast(cx))
            .children(modals::render_modal(self, window, cx))
    }
}

fn render_ink_tab_pill(
    id: SharedString,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .relative()
        .when(active, |s| {
            s.bg(c(BG_RAISED)).shadow(top_highlight_shadow()).child(
                div()
                    .absolute()
                    .bottom_0()
                    .left(px(suite_tokens::ink_tab::INSET))
                    .right(px(suite_tokens::ink_tab::INSET))
                    .h(px(suite_tokens::ink_tab::THICKNESS))
                    .rounded(px(suite_tokens::ink_tab::RADIUS))
                    .bg(rgb(active_palette().accent)),
            )
        })
        .text_size(px(12.))
        .font_weight(if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(if active {
            c(TEXT_PRIMARY)
        } else {
            c(TEXT_SECONDARY)
        })
        .hover(|s| s.text_color(c(TEXT_PRIMARY)))
        .cursor_pointer()
        .on_click(on_click)
        .child(label)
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

#[derive(Debug, PartialEq, Eq)]
enum IconFetchKind {
    DirectUrl(String),
    DiscoverRepo(String),
}

#[derive(Debug, PartialEq, Eq)]
struct IconFetchTask {
    app_id: String,
    dest: PathBuf,
    kind: IconFetchKind,
}

fn plan_icon_fetches(
    apps: &[CatalogApp],
    icons_dir: &Path,
    in_flight: &mut BTreeSet<String>,
    discovery_attempted: &mut BTreeSet<String>,
) -> Vec<IconFetchTask> {
    let mut tasks = Vec::new();
    for app in apps {
        if !is_valid_app_id(&app.id) || in_flight.contains(&app.id) {
            continue;
        }
        let dest = icons_dir.join(format!("{}.png", app.id));
        if dest.exists() {
            continue;
        }
        if let Some(url) = app
            .icon_url
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
        {
            in_flight.insert(app.id.clone());
            tasks.push(IconFetchTask {
                app_id: app.id.clone(),
                dest,
                kind: IconFetchKind::DirectUrl(url.to_string()),
            });
        } else if discovery_attempted.insert(app.id.clone()) {
            in_flight.insert(app.id.clone());
            tasks.push(IconFetchTask {
                app_id: app.id.clone(),
                dest,
                kind: IconFetchKind::DiscoverRepo(app.source.repo().to_string()),
            });
        }
    }
    tasks
}

fn run_bounded_queue<T: Sync, F: Fn(&T) + Sync>(items: &[T], max_workers: usize, work: F) {
    if items.is_empty() {
        return;
    }
    let next = AtomicUsize::new(0);
    let workers = items.len().min(max_workers.max(1));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let idx = next.fetch_add(1, Ordering::Relaxed);
                    if idx >= items.len() {
                        break;
                    }
                    work(&items[idx]);
                }
            });
        }
    });
}

#[derive(Debug, Default)]
struct RefreshPlan {
    start_remote_sync: bool,
    apps_to_check: Vec<CatalogApp>,
}

#[allow(clippy::too_many_arguments)]
fn plan_refresh_work(
    force: bool,
    sync_remote: bool,
    enable_community_apps: bool,
    syncing_catalog: bool,
    checking_updates: bool,
    apps: &[CatalogApp],
    release_cache: &ReleaseCache,
    repo_cache: &RepoCache,
    now: u64,
) -> RefreshPlan {
    const STARTUP_FRESHNESS_SECS: u64 = 15 * 60;
    let start_remote_sync = sync_remote && enable_community_apps && !syncing_catalog;
    let apps_to_check = if checking_updates {
        Vec::new()
    } else {
        apps.iter()
            .filter(|app| {
                if force {
                    return true;
                }
                let rel_fresh = release_cache.entries.get(&app.id).is_some_and(|r| {
                    now.saturating_sub(r.checked_at_unix) < STARTUP_FRESHNESS_SECS
                });
                let repo_fresh = repo_cache.entries.get(&app.id).is_some_and(|m| {
                    now.saturating_sub(m.checked_at_unix) < STARTUP_FRESHNESS_SECS
                });
                !(rel_fresh && repo_fresh)
            })
            .cloned()
            .collect()
    };
    RefreshPlan {
        start_remote_sync,
        apps_to_check,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        IconFetchKind, plan_icon_fetches, plan_refresh_work, run_bounded_queue, should_poll_theme,
    };
    use shelf::core::model::{
        AppSource, CatalogApp, InstallKind, ReleaseCache, ReleaseInfo, RepoCache, RepoMetadata,
    };
    use std::{
        collections::BTreeSet,
        sync::atomic::{AtomicUsize, Ordering},
        time::{Duration, Instant},
    };

    fn sample_app(id: &str) -> CatalogApp {
        CatalogApp {
            id: id.into(),
            name: id.into(),
            tagline: "desc".into(),
            author: "owner".into(),
            category: "Utilities".into(),
            accent: "#58A6FF".into(),
            icon_url: None,
            homepage: None,
            source: AppSource::GithubRelease {
                repo: format!("owner/{id}"),
                asset_patterns: vec![],
                exclude_patterns: vec![],
                checksum_patterns: vec![],
                executable: None,
                install_kind: InstallKind::Auto,
                silent_args: None,
            },
            user_added: false,
        }
    }

    fn fresh_release(id: &str, now: u64) -> ReleaseInfo {
        ReleaseInfo {
            repo: format!("owner/{id}"),
            tag_name: "v1.0.0".into(),
            version: "1.0.0".into(),
            published_at: None,
            release_notes: String::new(),
            html_url: String::new(),
            selected_asset: None,
            checksum_asset: None,
            detected_kind: InstallKind::Auto,
            total_downloads: 0,
            windows_assets: Vec::new(),
            etag: None,
            checked_at_unix: now,
        }
    }

    fn fresh_repo(id: &str, now: u64) -> RepoMetadata {
        RepoMetadata {
            repo: format!("owner/{id}"),
            checked_at_unix: now,
            ..Default::default()
        }
    }

    #[test]
    fn remote_catalog_sync_does_not_retrigger_itself() {
        let now = 10_000;
        let app = sample_app("tool");
        let mut rel_cache = ReleaseCache::default();
        let mut repo_cache = RepoCache::default();
        rel_cache
            .entries
            .insert("tool".into(), fresh_release("tool", now));
        repo_cache
            .entries
            .insert("tool".into(), fresh_repo("tool", now));

        // Startup with fresh cache syncs remote catalog once and skips app checks.
        let startup = plan_refresh_work(
            false,
            true,
            true,
            false,
            false,
            std::slice::from_ref(&app),
            &rel_cache,
            &repo_cache,
            now,
        );
        assert!(startup.start_remote_sync);
        assert!(startup.apps_to_check.is_empty());

        // Follow-up after RemoteCatalogSynced must never schedule another remote catalog sync.
        let after_sync = plan_refresh_work(
            false,
            false,
            true,
            false,
            false,
            std::slice::from_ref(&app),
            &rel_cache,
            &repo_cache,
            now,
        );
        assert!(!after_sync.start_remote_sync);
        assert!(after_sync.apps_to_check.is_empty());

        // Duplicate sync while in-flight is suppressed.
        let inflight = plan_refresh_work(
            true,
            true,
            true,
            true,
            false,
            std::slice::from_ref(&app),
            &rel_cache,
            &repo_cache,
            now,
        );
        assert!(!inflight.start_remote_sync);

        // New uncached app discovered by remote sync is checked without re-syncing catalog.
        let new_app = sample_app("newtool");
        let apps = vec![app, new_app];
        let after_new = plan_refresh_work(
            false,
            false,
            true,
            false,
            false,
            &apps,
            &rel_cache,
            &repo_cache,
            now,
        );
        assert!(!after_new.start_remote_sync);
        assert_eq!(after_new.apps_to_check.len(), 1);
        assert_eq!(after_new.apps_to_check[0].id, "newtool");

        // No app checks are scheduled while checking_updates is already true.
        let busy = plan_refresh_work(
            true,
            false,
            true,
            false,
            true,
            &apps,
            &rel_cache,
            &repo_cache,
            now,
        );
        assert!(!busy.start_remote_sync);
        assert!(busy.apps_to_check.is_empty());
    }

    #[test]
    fn bounded_queue_caps_parallel_workers_and_processes_all_items() {
        let items: Vec<usize> = (0..16).collect();
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let processed = AtomicUsize::new(0);
        let visited: Vec<AtomicUsize> = (0..items.len()).map(|_| AtomicUsize::new(0)).collect();

        run_bounded_queue(&items, 4, |&item| {
            let cur = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(cur, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(5));
            visited[item].fetch_add(1, Ordering::SeqCst);
            processed.fetch_add(1, Ordering::SeqCst);
            active.fetch_sub(1, Ordering::SeqCst);
        });

        assert_eq!(processed.load(Ordering::SeqCst), items.len());
        assert!(peak.load(Ordering::SeqCst) <= 4);
        assert!(visited.iter().all(|v| v.load(Ordering::SeqCst) == 1));
    }

    #[test]
    fn plan_icon_fetches_deduplicates_in_flight_and_discovery() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut direct = sample_app("direct-app");
        direct.icon_url = Some("https://example.com/icon.png".into());
        let discover = sample_app("discover-app");
        let apps = vec![direct, discover];
        let mut in_flight = BTreeSet::new();
        let mut discovered = BTreeSet::new();

        let first = plan_icon_fetches(&apps, tmp.path(), &mut in_flight, &mut discovered);
        assert_eq!(first.len(), 2);
        assert!(matches!(first[0].kind, IconFetchKind::DirectUrl(_)));
        assert!(matches!(first[1].kind, IconFetchKind::DiscoverRepo(_)));

        // Second call while both are in-flight schedules zero duplicate tasks.
        let second = plan_icon_fetches(&apps, tmp.path(), &mut in_flight, &mut discovered);
        assert!(second.is_empty());

        // Completing both clears in-flight: direct URL may retry, discovery stays suppressed.
        in_flight.clear();
        let retry = plan_icon_fetches(&apps, tmp.path(), &mut in_flight, &mut discovered);
        assert_eq!(retry.len(), 1);
        assert_eq!(retry[0].app_id, "direct-app");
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
