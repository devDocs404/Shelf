//! Installs, updates, removes and opens apps.

use super::*;

impl ShelfApp {
    pub fn open_uninstall_modal(&mut self, app_id: String) {
        self.close_menus();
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

        self.modal = ModalState::ConfirmUninstall(app_id);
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
                speed: SpeedMeter::default(),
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
                speed: SpeedMeter::default(),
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

    pub fn launch_app(&mut self, app_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(installed) = self.state.installed.get(app_id) else {
            return;
        };
        let app_name = self.app_name(app_id);
        match platform::launch_executable(&installed.executable_path, &installed.install_dir) {
            Ok(_) => {
                let id_owned = app_id.to_string();
                self.launching_apps.insert(id_owned.clone());
                self.set_toast(format!("Opening {app_name}..."), false);
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(1600))
                        .await;
                    let _ = this.update_in(cx, |app, _, cx| {
                        app.launching_apps.remove(&id_owned);
                        cx.notify();
                    });
                })
                .detach();
            }
            Err(err) => {
                self.set_toast(err, true);
            }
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
        let shortcut_path = platform::desktop_shortcut_path(&desk, &app.name);
        if shortcut_path.exists() || shortcut_path.symlink_metadata().is_ok() {
            platform::remove_shortcut(&shortcut_path);
            installed.shortcuts.retain(|p| p != &shortcut_path);
            if let Err(err) = self.persist_state() {
                self.set_toast(err, true);
            } else {
                self.set_toast(format!("Removed desktop shortcut for {}", app.name), false);
            }
        } else {
            let icon_path = self.paths.icons_dir.join(format!("{}.png", app.id));
            let icon_opt = icon_path.exists().then_some(icon_path.as_path());
            match platform::create_app_shortcut(
                &installed.executable_path,
                &shortcut_path,
                &app.name,
                &app.tagline,
                icon_opt,
                &app.category,
            ) {
                Ok(()) => {
                    installed.shortcuts.push(shortcut_path);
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
}
