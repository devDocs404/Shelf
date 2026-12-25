//! Applies results that background work sends back to the UI.

use super::*;

impl ShelfApp {
    pub(super) fn handle_worker_event(
        &mut self,
        ev: WorkerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            WorkerEvent::ReleaseChecked { app_id, outcome } => match outcome {
                Ok(info) => {
                    self.failed_checks.remove(&app_id);
                    self.cache_release(app_id, info);
                }
                // Reported once when the run ends, not once per app.
                Err(err) => {
                    self.failed_checks.insert(app_id, err);
                }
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
                    // Asked for before the app was pointed at another repository.
                    Ok(Some(entry)) if !self.is_readme_of(&app_id, &entry) => {}
                    Ok(Some(entry)) => {
                        self.readme_errors.remove(&app_id);
                        let _ = storage::save_readme_cache(&self.paths, &app_id, &entry);
                        self.cache_readme(app_id.clone(), entry);
                        if self.page_app.as_deref() == Some(app_id.as_str()) {
                            self.load_screenshots(&app_id);
                        }
                    }
                    Ok(None) => {
                        self.readme_errors.remove(&app_id);
                    }
                    Err(err) => {
                        self.readme_errors.insert(app_id, err);
                    }
                }
            }
            WorkerEvent::ScreenshotLoaded {
                app_id,
                url,
                index,
                result,
            } => self.on_screenshot_loaded(&app_id, &url, index, result),
            WorkerEvent::AllChecksFinished => {
                self.checking_updates = false;
                if !self.syncing_catalog && self.refresh_was_busy {
                    self.refresh_was_busy = false;
                    self.refresh_anim_gen = self.refresh_anim_gen.wrapping_add(1);
                }
                let _ = storage::save_release_cache(&self.paths, &self.release_cache);
                let _ = storage::save_repo_cache(&self.paths, &self.repo_cache);
                self.report_failed_checks();
                self.notify_new_app_updates();
            }
            WorkerEvent::SingleCheckFinished => {
                let _ = storage::save_release_cache(&self.paths, &self.release_cache);
                let _ = storage::save_repo_cache(&self.paths, &self.repo_cache);
                self.report_failed_checks();
                self.notify_new_app_updates();
            }
            WorkerEvent::RemoteCatalogSynced {
                res,
                is_default_feed,
            } => {
                self.syncing_catalog = false;
                if !self.checking_updates && self.refresh_was_busy {
                    self.refresh_was_busy = false;
                    self.refresh_anim_gen = self.refresh_anim_gen.wrapping_add(1);
                }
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
            WorkerEvent::PersonalShelfSynced { res, attach_url } => {
                self.syncing_personal_shelf = false;
                match res {
                    Ok(PersonalShelfFetchOutcome::Updated(data)) => {
                        let effective_url = attach_url
                            .clone()
                            .or_else(|| self.config.personal_shelf_url.clone())
                            .unwrap_or_default();
                        let total = data.apps.len();
                        let compatible = data
                            .apps
                            .iter()
                            .filter(|a| a.supports_os(TargetOs::current()))
                            .count();
                        let meta = PersonalShelfCacheMeta {
                            url: effective_url.clone(),
                            etag: data.etag.clone(),
                            checked_at_unix: unix_now(),
                        };
                        let _ = storage::save_cached_personal_shelf(&self.paths, &data.apps, &meta);
                        self.personal_synced_apps = data.apps;
                        self.personal_shelf_etag = data.etag;
                        self.personal_shelf_error = None;
                        if let Some(url) = attach_url {
                            self.config.personal_shelf_url = Some(url);
                            let _ = self.persist_config();
                            self.set_toast(
                                format!(
                                    "Synced {total} apps ({compatible} for {})",
                                    TargetOs::current().label()
                                ),
                                false,
                            );
                        }
                        self.rebuild_merged_apps();
                        self.spawn_icon_fetches();
                        self.start_check_all_updates_impl(false, false);
                    }
                    Ok(PersonalShelfFetchOutcome::NotModified) => {
                        self.personal_shelf_error = None;
                        if attach_url.is_some() {
                            self.set_toast("Personal shelf.json is up to date", false);
                        }
                    }
                    Err(err) => {
                        self.personal_shelf_error = Some(err.clone());
                        self.set_toast(err, true);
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
            WorkerEvent::IconDamaged { app_id, path } => {
                // GPUI remembers that the picture could not be drawn.
                ImageSource::from(path).remove_asset(cx);
                self.cached_icons.remove(&app_id);
                self.spawn_icon_fetches();
            }
            WorkerEvent::IconFetchFailed { app_id } => {
                self.icon_fetches_in_flight.remove(&app_id);
            }
            WorkerEvent::JobProgress { app_id, progress } => {
                if let Some(job) = self.active_jobs.get_mut(&app_id) {
                    if progress.phase == TaskPhase::Downloading {
                        job.speed.record(Instant::now(), progress.bytes_done);
                    }
                    job.progress = progress;
                }
            }
            WorkerEvent::InstallFinished { app_id, result } => {
                let was_cancelled = self
                    .active_jobs
                    .remove(&app_id)
                    .is_some_and(|job| job.cancel.load(Ordering::Relaxed));
                let app_name = self.app_name(&app_id);
                match result {
                    Ok(installed) => {
                        let ver = installed.version.clone();
                        let outcome = if self.state.installed.contains_key(&app_id) {
                            JobOutcome::Updated(ver.clone())
                        } else {
                            JobOutcome::Installed(ver.clone())
                        };
                        self.record_finished_job(&app_id, &app_name, outcome);
                        self.state.installed.insert(app_id, installed);
                        if let Err(err) = self.persist_state() {
                            self.set_toast(err, true);
                        } else {
                            self.set_toast(format!("{app_name} {ver} installed"), false);
                        }
                        self.spawn_disk_usage_refresh();
                    }
                    // The user asked for this, so it is not an error.
                    Err(err) if was_cancelled && err.contains("cancelled") => {
                        self.record_finished_job(&app_id, &app_name, JobOutcome::Cancelled);
                        self.set_toast(format!("Cancelled {app_name}"), false);
                    }
                    Err(err) => {
                        let outcome = JobOutcome::Failed {
                            reason: err.clone(),
                            retry: true,
                        };
                        self.record_finished_job(&app_id, &app_name, outcome);
                        self.set_toast(err, true);
                    }
                }
            }
            WorkerEvent::UninstallFinished { app_id, result } => {
                self.active_jobs.remove(&app_id);
                let outcome = match &result {
                    Ok(()) => JobOutcome::Removed,
                    Err(err) => JobOutcome::Failed {
                        reason: err.clone(),
                        retry: false,
                    },
                };
                self.record_finished_job(&app_id, &self.app_name(&app_id), outcome);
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
                                    ModalState::ConfirmRemovePersonal(id) if id == &app_id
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
                let (
                    name_inp,
                    tag_inp,
                    icon_inp,
                    asset_inp,
                    exe_inp,
                    prev_auto_name,
                    prev_auto_tag,
                    prev_auto_icon,
                ) = match &self.modal {
                    ModalState::AddApp(d) => (
                        d.name_input.clone(),
                        d.tagline_input.clone(),
                        d.icon_url_input.clone(),
                        d.asset_pattern_input.clone(),
                        d.executable_input.clone(),
                        d.last_auto_name.clone(),
                        d.last_auto_tagline.clone(),
                        d.last_auto_icon.clone(),
                    ),
                    _ => return,
                };
                let mut next_autos = None;
                let mut manifest_fields: Option<(
                    String,
                    String,
                    InstallKind,
                    BTreeMap<TargetOs, PlatformSourceConfig>,
                )> = None;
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

                    let AppSource::GithubRelease {
                        asset_patterns,
                        executable,
                        install_kind,
                        platforms,
                        ..
                    } = &app.source;
                    let has_manifest = !platforms.is_empty()
                        || (install_kind.is_setup_installer()
                            && !asset_patterns.is_empty()
                            && executable.is_some());
                    if has_manifest {
                        let new_cat = app.category.clone();
                        let resolved = app
                            .source
                            .resolve_for_os(TargetOs::current(), false)
                            .unwrap_or_else(|| PlatformSourceConfig {
                                asset_patterns: asset_patterns.clone(),
                                exclude_patterns: Vec::new(),
                                checksum_patterns: Vec::new(),
                                executable: executable.clone(),
                                install_kind: *install_kind,
                                silent_args: None,
                            });
                        let new_assets = resolved.asset_patterns.join(", ");
                        let new_exe = resolved.executable.clone().unwrap_or_default();
                        asset_inp.update(cx, |s, cx| s.set_value(new_assets, window, cx));
                        exe_inp.update(cx, |s, cx| s.set_value(new_exe, window, cx));
                        manifest_fields = Some((
                            new_cat,
                            app.accent.clone(),
                            resolved.install_kind,
                            platforms.clone(),
                        ));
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
                            if let Some((cat, accent, kind, p_cfgs)) = manifest_fields {
                                draft.category = cat;
                                draft.accent = accent;
                                draft.install_kind = kind;
                                draft.packaging_os = TargetOs::current();
                                draft.platform_configs = p_cfgs;
                                draft.probed_from_manifest = true;
                            } else {
                                draft.probed_from_manifest = false;
                            }
                            let asset_missing = release
                                .as_ref()
                                .and_then(|r| r.selected_asset.as_ref())
                                .is_none();
                            if asset_missing {
                                draft.details_subtab = AddDetailsSubtab::Packaging;
                            }
                            draft.probe_error = None;
                            draft.probed_app = Some(app);
                            draft.probed_release = release;
                            draft.probed_meta = Some(meta);
                        }
                        Err(err) => {
                            draft.probed_from_manifest = false;
                            draft.probe_error = Some(err);
                        }
                    }
                }
            }
            WorkerEvent::CommunityRequestSubmitted(res) => match res {
                Ok(issue) => {
                    self.modal = ModalState::None;
                    window.focus(&self.focus_handle);
                    self.set_toast(format!("Request submitted! Issue #{}", issue.number), false);
                }
                Err(err) => {
                    if let ModalState::AddApp(draft) = &mut self.modal {
                        draft.submitting_request = false;
                        draft.request_error = Some(err);
                    } else {
                        self.set_toast(err, true);
                    }
                }
            },
            WorkerEvent::CommunityTakedownSubmitted(res) => match res {
                Ok(issue) => {
                    self.modal = ModalState::None;
                    window.focus(&self.focus_handle);
                    self.set_toast(
                        format!("Takedown submitted! Issue #{}", issue.number),
                        false,
                    );
                }
                Err(err) => {
                    if let ModalState::Takedown(draft) = &mut self.modal {
                        draft.submitting = false;
                        draft.error = Some(err);
                    } else {
                        self.set_toast(err, true);
                    }
                }
            },
            WorkerEvent::DismissToast(id) => {
                if self.toast.as_ref().is_some_and(|t| t.id == id) {
                    self.toast = None;
                }
            }
            WorkerEvent::ShelfUpdateChecked(res) => match res {
                Ok(Some(rel)) => {
                    let version = rel.version.clone();
                    self.shelf_update = Some(rel);
                    if self.notified_shelf_version.as_deref() != Some(version.as_str()) {
                        self.notified_shelf_version = Some(version.clone());
                        self.set_toast(
                            format!("Shelf {version} is available. Update it from the bottom bar."),
                            false,
                        );
                        if self.config.notify_on_updates {
                            platform::send_desktop_notification(
                                "Shelf update available",
                                &format!("Shelf {version} is ready to install."),
                            );
                        }
                    }
                }
                Ok(None) => self.shelf_update = None,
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
                    self.screenshots.clear();
                    self.close_app_page();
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

    pub(super) fn notify_new_app_updates(&mut self) {
        let mut newly_found: Vec<(String, String)> = Vec::new();
        for app in &self.apps {
            let Some(inst) = self.state.installed.get(&app.id) else {
                continue;
            };
            let Some(rel) = self.release_cache.entries.get(&app.id) else {
                continue;
            };
            if is_update_available(&inst.version, &rel.version)
                && self.notified_app_updates.get(&app.id).map(String::as_str)
                    != Some(rel.version.as_str())
            {
                self.notified_app_updates
                    .insert(app.id.clone(), rel.version.clone());
                newly_found.push((app.name.clone(), rel.version.clone()));
            }
        }
        if newly_found.is_empty() {
            return;
        }
        let (title, body) = if newly_found.len() == 1 {
            let (name, ver) = &newly_found[0];
            (
                "App update available".to_string(),
                format!("{name} {ver} is ready to update."),
            )
        } else {
            let count = newly_found.len();
            let names = newly_found
                .iter()
                .take(3)
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            (
                format!("{count} app updates available"),
                format!("{names} have updates ready in Shelf."),
            )
        };
        self.set_toast(body.clone(), false);
        if self.config.notify_on_updates {
            platform::send_desktop_notification(&title, &body);
        }
    }
}
