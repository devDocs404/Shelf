//! Opens dialogs and prepares what they show.

use super::*;

impl ShelfApp {
    pub fn switch_add_packaging_os(
        &mut self,
        next_os: TargetOs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ModalState::AddApp(d) = &mut self.modal else {
            return;
        };
        if d.packaging_os == next_os {
            return;
        }
        let prev_os = d.packaging_os;
        let cur_assets: Vec<String> = d
            .asset_pattern_input
            .read(cx)
            .value()
            .split([',', ';'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        let cur_exe = d.executable_input.read(cx).value().trim().to_string();
        let cur_kind = d.install_kind;
        let cur_entry = d.platform_configs.entry(prev_os).or_default();
        cur_entry.asset_patterns = cur_assets;
        cur_entry.executable = (!cur_exe.is_empty()).then_some(cur_exe);
        cur_entry.install_kind = cur_kind;

        let next_cfg = d
            .platform_configs
            .get(&next_os)
            .cloned()
            .unwrap_or_default();
        d.packaging_os = next_os;
        d.install_kind = next_cfg.install_kind;
        let next_assets = next_cfg.asset_patterns.join(", ");
        let next_exe = next_cfg.executable.unwrap_or_default();
        let asset_inp = d.asset_pattern_input.clone();
        let exe_inp = d.executable_input.clone();
        asset_inp.update(cx, |s, cx| s.set_value(next_assets, window, cx));
        exe_inp.update(cx, |s, cx| s.set_value(next_exe, window, cx));
    }

    pub fn save_inline_github_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tok = match &self.modal {
            ModalState::AddApp(d) => d.inline_token_input.read(cx).value().trim().to_string(),
            ModalState::Takedown(d) => d.inline_token_input.read(cx).value().trim().to_string(),
            _ => return,
        };
        if tok.is_empty() {
            match &mut self.modal {
                ModalState::AddApp(d) => {
                    d.request_error = Some("Paste a GitHub token before saving.".into());
                }
                ModalState::Takedown(d) => {
                    d.error = Some("Paste a GitHub token before saving.".into());
                }
                _ => {}
            }
            cx.notify();
            return;
        }
        if let Err(err) = storage::save_github_token(&self.paths, Some(&tok)) {
            match &mut self.modal {
                ModalState::AddApp(d) => d.request_error = Some(err),
                ModalState::Takedown(d) => d.error = Some(err),
                _ => {}
            }
            cx.notify();
            return;
        }
        self.config.github_token = Some(tok);
        match &mut self.modal {
            ModalState::AddApp(d) => {
                d.inline_token_input
                    .update(cx, |inp, cx| inp.set_value("", window, cx));
                d.show_inline_token_editor = false;
                d.request_error = None;
            }
            ModalState::Takedown(d) => {
                d.inline_token_input
                    .update(cx, |inp, cx| inp.set_value("", window, cx));
                d.show_inline_token_editor = false;
                d.error = None;
                d.details_input.update(cx, |inp, cx| inp.focus(window, cx));
            }
            _ => {}
        }
        self.set_toast("GitHub token saved securely", false);
        cx.notify();
    }

    pub fn open_takedown_modal(
        &mut self,
        app_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(app) = self.apps.iter().find(|a| a.id == app_id).cloned() else {
            return;
        };
        self.close_menus();
        self.bump_modal_open();

        let details_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Explain the issue or include link to upstream notice / advisory")
        });
        let inline_token_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Paste classic token (ghp_...)")
        });
        for inp in [&details_input, &inline_token_input] {
            cx.subscribe_in(inp, window, |_, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
        let has_token = self
            .config
            .github_token
            .as_deref()
            .is_some_and(|t| !t.trim().is_empty());
        if has_token {
            details_input.update(cx, |s, cx| s.focus(window, cx));
        } else {
            inline_token_input.update(cx, |s, cx| s.focus(window, cx));
        }

        self.modal = ModalState::Takedown(Box::new(TakedownDraft {
            app_id: app.id,
            app_name: app.name,
            repo: app.source.repo().to_string(),
            requester_role: "Community member",
            reason: "Publisher withdrawal",
            details_input,
            inline_token_input,
            show_inline_token_editor: false,
            submitting: false,
            error: None,
        }));
    }

    pub(super) fn open_add_edit_modal(
        &mut self,
        existing: Option<CatalogApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_menus();
        self.bump_modal_open();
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
            platform_configs,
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
                platforms,
                ..
            } = &app.source;
            let mut p_cfgs = platforms.clone();
            let current_os = TargetOs::current();
            let active_cfg =
                p_cfgs
                    .get(&current_os)
                    .cloned()
                    .unwrap_or_else(|| PlatformSourceConfig {
                        asset_patterns: asset_patterns.clone(),
                        exclude_patterns: Vec::new(),
                        checksum_patterns: Vec::new(),
                        executable: executable.clone(),
                        install_kind: if install_kind.is_valid_for_os(current_os) {
                            *install_kind
                        } else {
                            InstallKind::Auto
                        },
                        silent_args: None,
                    });
            p_cfgs
                .entry(current_os)
                .or_insert_with(|| active_cfg.clone());
            let assets = active_cfg.asset_patterns.join(", ");
            let exe = active_cfg.executable.clone().unwrap_or_default();
            let kind = active_cfg.install_kind;
            let adv = !assets.is_empty() || !exe.is_empty() || kind != InstallKind::Auto;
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
                kind,
                p_cfgs,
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
                BTreeMap::new(),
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
                        d.probed_from_manifest = false;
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
        let icon_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(icon_val)
                .placeholder("Auto-detected from repo or paste HTTPS PNG/ICO URL")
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
        let request_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Obsidian, VLC, LocalSend"));
        let request_repo_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("owner/repo or GitHub URL"));
        let request_notes_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("Optional context for maintainers"));
        let inline_token_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Paste classic token (ghp_...)")
        });
        for inp in [
            &name_input,
            &tagline_input,
            &icon_url_input,
            &asset_pattern_input,
            &executable_input,
            &request_name_input,
            &request_repo_input,
            &request_notes_input,
            &inline_token_input,
        ] {
            cx.subscribe_in(inp, window, |_, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
        if is_edit {
            name_input.update(cx, |s, cx| s.focus(window, cx));
        } else {
            repo_input.update(cx, |s, cx| s.focus(window, cx));
        }

        self.display_menu_open = false;
        let _ = show_advanced;
        self.modal = ModalState::AddApp(Box::new(AddAppDraft {
            active_tab: AddModalTab::Personal,
            details_subtab: AddDetailsSubtab::Basic,
            editing_app_id,
            repo_input,
            name_input,
            tagline_input,
            category: cat_val,
            category_menu_open: false,
            icon_url_input,
            asset_pattern_input,
            executable_input,
            request_name_input,
            request_repo_input,
            request_notes_input,
            inline_token_input,
            show_inline_token_editor: false,
            install_kind,
            packaging_os: TargetOs::current(),
            platform_configs,
            request_platforms: BTreeSet::from([TargetOs::current()]),
            accent,
            probing: false,
            probe_error: None,
            probed_app: None,
            probed_release,
            probed_meta,
            probed_from_manifest: false,
            submitting_request: false,
            request_error: None,
            last_auto_name: String::new(),
            last_auto_tagline: String::new(),
            last_auto_icon: String::new(),
        }));
    }

    pub fn open_add_app_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_add_edit_modal(None, window, cx);
    }

    pub fn open_help_modal(&mut self, state: HelpState) {
        self.close_menus();
        self.bump_modal_open();
        self.prev_help_section = state.section;
        self.modal = ModalState::Help(state);
    }

    pub fn open_settings_section(
        &mut self,
        section: SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings_modal(window, cx);
        if let ModalState::Settings(d) = &mut self.modal {
            d.active_section = section;
        }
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
        self.close_menus();
        self.bump_modal_open();
        self.settings_spin_gen = self.settings_spin_gen.wrapping_add(1);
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
        let personal_shelf_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(self.config.personal_shelf_url.clone().unwrap_or_default())
                .placeholder("owner/repo or https://github.com/user/repo/blob/main/shelf.json")
        });
        let apps_dir_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(self.paths.apps_dir.display().to_string())
                .placeholder("Portable apps folder")
        });
        let token_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Paste classic token (ghp_...)")
        });
        let self_repo_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(self.config.shelf_self_repo.clone().unwrap_or_default())
                .placeholder(self_update::DEFAULT_SHELF_SELF_REPO)
        });

        self.modal = ModalState::Settings(SettingsDraft {
            active_section: SettingsSection::General,
            theme_mode: self.config.theme_mode,
            use_suite_theme: self.config.use_suite_theme,
            motion_mode: self.config.motion_mode,
            catalog_url_input,
            personal_shelf_url_input,
            apps_dir_input,
            token_input,
            self_repo_input,
            enable_community_apps: self.config.enable_community_apps,
            check_on_startup: self.config.check_updates_on_startup,
            notify_on_updates: self.config.notify_on_updates,
            create_shortcuts: self.config.create_start_menu_shortcuts,
            token_configured,
            clear_token_requested: false,
            editing_token: false,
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
}
