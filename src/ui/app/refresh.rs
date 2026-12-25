//! Checks for updates and fetches icons, READMEs and other metadata in the background.

use super::*;

impl ShelfApp {
    pub fn cache_readme(&mut self, app_id: String, entry: ReadmeCacheEntry) {
        let blocks = parse_markdown_blocks(&entry.content, &entry.repo);
        self.readme_blocks_cache.insert(app_id.clone(), blocks);
        self.readme_cache.insert(app_id, entry);
    }

    pub fn cache_release(&mut self, app_id: String, info: ReleaseInfo) {
        let blocks = parse_markdown_blocks(info.release_notes.trim(), &info.repo);
        self.release_notes_blocks_cache
            .insert(app_id.clone(), blocks);
        self.release_cache.entries.insert(app_id, info);
    }

    pub fn ensure_release_notes_cached(&mut self, app_id: &str) {
        if !self.release_notes_blocks_cache.contains_key(app_id)
            && let Some(rel) = self.release_cache.entries.get(app_id)
        {
            let blocks = parse_markdown_blocks(rel.release_notes.trim(), &rel.repo);
            self.release_notes_blocks_cache
                .insert(app_id.to_string(), blocks);
        }
    }

    pub fn fetch_readme_for_app(&mut self, app_id: String) {
        self.readme_errors.remove(&app_id);

        if !self.readme_cache.contains_key(&app_id)
            && let Some(disk_entry) = storage::load_readme_cache(&self.paths, &app_id)
        {
            self.cache_readme(app_id.clone(), disk_entry);
        }
        // Cached README or not, pictures already on disk can appear right away.
        if self.readme_cache.contains_key(&app_id) {
            self.load_screenshots(&app_id);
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

    pub(super) fn spawn_disk_usage_refresh(&self) {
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
        self.refresh_was_busy = true;
        self.refresh_anim_gen = self.refresh_anim_gen.wrapping_add(1);
        self.start_check_all_updates_impl(true, true);
        self.start_check_shelf_update();
        self.start_sync_personal_shelf(None, true);
    }

    pub fn start_sync_personal_shelf(&mut self, attach_url: Option<String>, force: bool) {
        let target_url = attach_url
            .clone()
            .or_else(|| self.config.personal_shelf_url.clone())
            .filter(|s| !s.trim().is_empty());
        let Some(raw_url) = target_url else {
            return;
        };
        if self.syncing_personal_shelf {
            return;
        }
        let normalized = match catalog::normalize_personal_shelf_url(&raw_url) {
            Ok(n) => n,
            Err(err) => {
                self.personal_shelf_error = Some(err.clone());
                self.set_toast(err, true);
                return;
            }
        };
        self.syncing_personal_shelf = true;
        self.personal_shelf_error = None;
        let etag = if force || attach_url.is_some() {
            None
        } else {
            self.personal_shelf_etag.clone()
        };
        let token = self.config.github_token.clone();
        let tx = self.tx.clone();
        let attach_display = attach_url.map(|_| normalized.display_url.clone());
        std::thread::spawn(move || {
            let res = catalog::fetch_personal_shelf(
                &normalized.display_url,
                etag.as_deref(),
                token.as_deref(),
            );
            let _ = tx.send(WorkerEvent::PersonalShelfSynced {
                res,
                attach_url: attach_display,
            });
        });
    }

    pub fn start_check_all_updates_impl(&mut self, force: bool, sync_remote: bool) {
        let removed_apps =
            catalog::active_removed_apps(&self.base_catalog, self.remote_catalog.as_ref());
        let plan = plan_refresh_work(
            force,
            sync_remote,
            self.config.enable_community_apps,
            self.syncing_catalog,
            self.checking_updates,
            &self.apps,
            &removed_apps,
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
        self.failed_checks.clear();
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

    pub(super) fn report_failed_checks(&mut self) {
        let Some(err) = self.failed_checks.values().next().cloned() else {
            return;
        };
        let msg = match self.failed_checks.len() {
            1 => err,
            n => format!("Couldn't check {n} apps for updates. {err}"),
        };
        self.set_toast(msg, true);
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

    pub fn start_check_shelf_update(&self) {
        let repo =
            self_update::effective_self_repo(self.config.shelf_self_repo.as_deref()).to_string();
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

    pub fn clear_app_cache(&self) {
        let paths = self.paths.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = storage::clear_cache(&paths);
            let _ = tx.send(WorkerEvent::CacheCleared(res));
        });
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

pub(in crate::ui) fn run_bounded_queue<T: Sync, F: Fn(&T) + Sync>(
    items: &[T],
    max_workers: usize,
    work: F,
) {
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
    removed_apps: &[RemovedApp],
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
                if !app.user_added && catalog::is_app_tombstoned(removed_apps, &app.id) {
                    return false;
                }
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
    use super::{IconFetchKind, plan_icon_fetches, plan_refresh_work, run_bounded_queue};
    use shelf::core::model::{
        AppSource, CatalogApp, InstallKind, ReleaseCache, ReleaseInfo, RepoCache, RepoMetadata,
    };
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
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
                platforms: BTreeMap::new(),
            },
            user_added: false,
            from_personal_sync: false,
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
            platform_assets: Vec::new(),
            detected_oses: Vec::new(),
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
            &[],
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
            &[],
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
            &[],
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
            &[],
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
            &[],
            &rel_cache,
            &repo_cache,
            now,
        );
        assert!(!busy.start_remote_sync);
        assert!(busy.apps_to_check.is_empty());

        // Tombstoned Community apps are excluded from update checks even when forced.
        let removed = vec![shelf::core::model::RemovedApp {
            id: "newtool".into(),
            removed_at: "2026-12-25".into(),
            reason: "Withdrawn".into(),
            severity: shelf::core::model::RemovalSeverity::Delisted,
        }];
        let skip_tombstone = plan_refresh_work(
            true,
            false,
            true,
            false,
            false,
            &apps,
            &removed,
            &rel_cache,
            &repo_cache,
            now,
        );
        assert_eq!(skip_tombstone.apps_to_check.len(), 1);
        assert_eq!(skip_tombstone.apps_to_check[0].id, "tool");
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
}
