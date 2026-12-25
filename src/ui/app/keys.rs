//! Keyboard shortcuts and moving between tabs.

use super::*;

impl ShelfApp {
    pub(in crate::ui) fn switch_tab(&mut self, target: Tab, _cx: &mut Context<Self>) {
        self.close_menus();
        self.close_app_page();
        if self.tab != target {
            self.tab = target;
            // Categories belong to Discover; carrying one over could hide installed apps.
            self.category_filter = None;
            self.content_anim_gen = self.content_anim_gen.wrapping_add(1);
        }
    }

    pub(super) fn on_focus_search(
        &mut self,
        _: &FocusSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_menus();
        if matches!(self.modal, ModalState::None) {
            self.search_input.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    pub(super) fn move_focus(
        &mut self,
        step: fn(&mut Window),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        set_keyboard_nav(true);
        let in_list = self.page_app.is_none() && matches!(self.modal, ModalState::None);
        if in_list && self.focus_waits_for_rows(window, cx) {
            self.reveal_focused_row(window, cx);
            cx.notify();
            return;
        }
        step(window);
        // The search box is always in the Tab order, so step over it behind a dialog.
        if !matches!(self.modal, ModalState::None)
            && self.search_input.focus_handle(cx).is_focused(window)
        {
            step(window);
        }
        if self.page_app.is_none() {
            self.reveal_focused_row(window, cx);
        }
        cx.notify();
    }

    pub(super) fn on_escape(
        &mut self,
        _: &EscapeAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_menus() {
            cx.notify();
            return;
        }
        if !matches!(self.modal, ModalState::None) {
            self.close_modal(window, cx);
            cx.notify();
            return;
        }
        if self.close_app_page() {
            window.focus(&self.focus_handle);
            cx.notify();
            return;
        }
        if !self.search_input.read(cx).value().is_empty() {
            self.search_input
                .update(cx, |s, cx| s.set_value("", window, cx));
        }
        window.focus(&self.focus_handle);
        cx.notify();
    }

    pub(super) fn on_go_back(&mut self, _: &GoBack, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.modal, ModalState::None) && self.close_app_page() {
            window.focus(&self.focus_handle);
            cx.notify();
        }
    }

    pub(super) fn on_step(&mut self, step: isize, cx: &mut Context<Self>) {
        if self.step_screenshot(step) {
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    pub(super) fn on_refresh_all(
        &mut self,
        _: &RefreshAll,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_check_all_updates();
        cx.notify();
    }

    pub(super) fn on_open_add_app(
        &mut self,
        _: &OpenAddApp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.modal, ModalState::AddApp(_)) {
            self.open_add_app_modal(window, cx);
            cx.notify();
        }
    }

    pub(super) fn on_open_settings(
        &mut self,
        _: &OpenSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.modal, ModalState::Settings(_)) {
            self.open_settings_modal(window, cx);
            cx.notify();
        }
    }

    pub(super) fn on_open_help(&mut self, _: &OpenHelp, _: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.modal, ModalState::Help(_)) {
            self.open_help_modal(HelpState {
                section: HelpSection::CatalogWorkflow,
                workflow_kind: HelpWorkflowKind::Add,
                workflow_scope: HelpWorkflowScope::Community,
            });
            cx.notify();
        }
    }

    pub(super) fn on_switch_tab_apps(
        &mut self,
        _: &SwitchTabApps,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_tab(Tab::Apps, cx);
        cx.notify();
    }

    pub(super) fn on_switch_tab_installed(
        &mut self,
        _: &SwitchTabInstalled,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_tab(Tab::Installed, cx);
        cx.notify();
    }

    pub(super) fn on_switch_tab_updates(
        &mut self,
        _: &SwitchTabUpdates,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_tab(Tab::Updates, cx);
        cx.notify();
    }
}
