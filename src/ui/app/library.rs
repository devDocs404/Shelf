//! Changes to the list of apps: personal entries, hidden apps and community requests.

use super::*;

impl ShelfApp {
    pub fn detach_personal_shelf(&mut self) {
        self.config.personal_shelf_url = None;
        self.personal_synced_apps.clear();
        self.personal_shelf_etag = None;
        self.personal_shelf_error = None;
        storage::clear_cached_personal_shelf(&self.paths);
        let _ = self.persist_config();
        self.rebuild_merged_apps();
        self.set_toast("Detached personal shelf.json", false);
    }

    pub fn open_remove_personal_modal(&mut self, app_id: String) {
        self.close_menus();
        if self.active_jobs.contains_key(&app_id) {
            self.set_toast(
                "Cannot remove an app while an operation is in progress",
                true,
            );
            return;
        }
        self.uninstall_preview_bytes = None;
        self.bump_modal_open();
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
            ModalState::ConfirmRemovePersonal(id) if id == app_id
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

    pub fn trigger_in_app_community_request(&mut self, cx: &mut Context<Self>) {
        let (name, repo, notes, target_oses) = match &self.modal {
            ModalState::AddApp(d) => {
                if d.submitting_request {
                    return;
                }
                (
                    d.request_name_input.read(cx).value().to_string(),
                    d.request_repo_input.read(cx).value().to_string(),
                    d.request_notes_input.read(cx).value().to_string(),
                    d.request_platforms.iter().copied().collect::<Vec<_>>(),
                )
            }
            _ => return,
        };
        if target_oses.is_empty() {
            if let ModalState::AddApp(d) = &mut self.modal {
                d.request_error = Some("Select at least one target platform.".into());
            }
            cx.notify();
            return;
        }
        let slug = match normalize_repo_slug(&repo) {
            Ok(s) => s,
            Err(err) => {
                if let ModalState::AddApp(d) = &mut self.modal {
                    d.request_error = Some(err);
                }
                cx.notify();
                return;
            }
        };
        // Check duplicates against active Community catalog.
        let active_cat = self.remote_catalog.as_ref().unwrap_or(&self.base_catalog);
        if active_cat
            .apps
            .iter()
            .any(|a| a.source.repo().eq_ignore_ascii_case(&slug))
        {
            if let ModalState::AddApp(d) = &mut self.modal {
                d.request_error = Some(format!("{slug} is already in the Community catalog."));
            }
            cx.notify();
            return;
        }
        if let Some(tomb) = active_cat.removed_apps.iter().find(|r| {
            r.severity == RemovalSeverity::Security
                && r.id
                    .eq_ignore_ascii_case(&shelf::core::model::make_safe_app_id(
                        slug.split('/').nth(1).unwrap_or(&slug),
                    ))
        }) {
            if let ModalState::AddApp(d) = &mut self.modal {
                d.request_error = Some(format!(
                    "This app was previously removed for security reasons: {}",
                    tomb.reason
                ));
            }
            cx.notify();
            return;
        }
        let Some(token) = self
            .config
            .github_token
            .clone()
            .filter(|t| !t.trim().is_empty())
        else {
            if let ModalState::AddApp(d) = &mut self.modal {
                d.request_error = Some(
                    "Add a GitHub token in Settings -> GitHub to submit requests from Shelf."
                        .into(),
                );
            }
            cx.notify();
            return;
        };
        if let ModalState::AddApp(d) = &mut self.modal {
            d.submitting_request = true;
            d.request_error = None;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res =
                github::preflight_community_request(&slug, &target_oses, &token).and_then(|pf| {
                    github::create_community_app_request(
                        &name,
                        &slug,
                        &notes,
                        &target_oses,
                        Some(&pf),
                        &token,
                    )
                });
            let _ = tx.send(WorkerEvent::CommunityRequestSubmitted(res));
        });
        cx.notify();
    }

    pub fn trigger_in_app_takedown(&mut self, cx: &mut Context<Self>) {
        let (app_id, app_name, repo, role, reason, details) = match &self.modal {
            ModalState::Takedown(d) => {
                if d.submitting {
                    return;
                }
                (
                    d.app_id.clone(),
                    d.app_name.clone(),
                    d.repo.clone(),
                    d.requester_role,
                    d.reason,
                    d.details_input.read(cx).value().to_string(),
                )
            }
            _ => return,
        };
        let Some(token) = self
            .config
            .github_token
            .clone()
            .filter(|t| !t.trim().is_empty())
        else {
            if let ModalState::Takedown(d) = &mut self.modal {
                d.error = Some(
                    "Add a GitHub token to submit takedown requests directly from Shelf.".into(),
                );
            }
            cx.notify();
            return;
        };
        if let ModalState::Takedown(d) = &mut self.modal {
            d.submitting = true;
            d.error = None;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = github::create_community_takedown_request(
                &app_id, &app_name, &repo, role, reason, &details, &token,
            );
            let _ = tx.send(WorkerEvent::CommunityTakedownSubmitted(res));
        });
        cx.notify();
    }

    pub fn promote_orphaned_app_to_personal(&mut self, app_id: &str) {
        if self.config_load_failed {
            self.set_toast(storage::CONFIG_WRITE_BLOCKED_MSG, true);
            return;
        }
        let Some(installed) = self.state.installed.get(app_id).cloned() else {
            return;
        };
        let prev_custom = self.config.custom_apps.clone();
        let prev_hidden = self.config.hidden_app_ids.clone();
        let promoted = match catalog::promote_installed_to_personal(&mut self.config, &installed) {
            Ok(app) => app,
            Err(err) => {
                self.set_toast(err, true);
                return;
            }
        };
        if let Err(err) = self.persist_config() {
            self.config.custom_apps = prev_custom;
            self.config.hidden_app_ids = prev_hidden;
            self.set_toast(err, true);
            return;
        }
        let promoted_id = promoted.id.clone();
        let promoted_name = promoted.name;
        self.rebuild_merged_apps();
        self.spawn_icon_fetches();
        self.start_check_single_update(&promoted_id);
        self.set_toast(format!("Moved {promoted_name} to My Apps"), false);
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
            d.category_menu_open = false;
        }
        let token = self.config.github_token.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = github::probe_repo(&repo_val, token.as_deref());
            let _ = tx.send(WorkerEvent::RepoProbed(Box::new(res)));
        });
        cx.notify();
    }

    pub fn download_example_shelf_manifest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start_dir = platform::desktop_dir().unwrap_or_else(|| self.paths.root.clone());
        let rx = cx.prompt_for_new_path(&start_dir, Some("shelf.json"));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(dest))) = rx.await else {
                return;
            };
            let res = std::fs::write(&dest, modals::EXAMPLE_SHELF_MANIFEST_JSON)
                .map_err(|e| format!("Failed saving shelf.json: {e}"));
            let _ = this.update_in(cx, |app, _, cx| {
                match res {
                    Ok(()) => app.set_toast("Saved example shelf.json", false),
                    Err(err) => app.set_toast(err, true),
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
}
