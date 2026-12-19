use super::*;
use keywake_catalog::General;
use keywake_platform::tray;

impl Launcher {
    pub(super) fn desktop(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let requested =
            hotkey::parse(&self.general.shortcut).and_then(|key| hotkey::register(key).ok());
        let registration =
            requested.or_else(|| hotkey::register(hotkey::parse(hotkey::FALLBACK)?).ok());
        if let Some((guard, events)) = registration {
            self.listen(guard, events, w, cx);
        }
        let labels = ["app", "open", "settings", "exit"].map(|key| self.lang.text(key));
        if let Some((tray, events)) = tray::install(labels, BRAND_ICON) {
            self.tray = Some(tray);
            self.list_on_taskbar(false, w, cx);
            cx.spawn_in(w, async move |view, cx| {
                while let Ok(event) = events.recv().await {
                    if view
                        .update_in(cx, |this, w, cx| match event {
                            tray::Action::Open => this.wake(w, cx),
                            tray::Action::Settings => this.open_settings(cx),
                            tray::Action::Exit => {
                                this.management_action(management::Action::Exit, cx)
                            }
                            tray::Action::Lost => {
                                this.tray = None;
                                this.list_on_taskbar(true, w, cx);
                                this.wake(w, cx);
                                this.status = Some("tray_error");
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        } else if cfg!(windows) {
            self.status = Some("tray_error");
        }
        let view = cx.weak_entity();
        w.on_window_should_close(cx, move |w, cx| {
            view.update(cx, |this, cx| {
                if this.verifying {
                    return;
                }
                if this.first_dialog.is_some() {
                    this.dismiss_first_permission(w, cx);
                } else if this.active.is_some() {
                    this.act(Control::Close, w, cx);
                } else {
                    this.hide_search(w);
                }
            })
            .is_err()
        });
        #[cfg(windows)]
        self.observe_search_blur(w, cx).detach();
    }

    #[cfg(windows)]
    pub(super) fn observe_search_blur(&self, w: &mut Window, cx: &Context<Self>) -> Subscription {
        cx.observe_window_activation(w, |this, w, cx| {
            if !w.is_window_active()
                && !this.hidden
                && !this.settings
                && !this.access.opening
                && this.access.sheet.is_none()
                && !this.verifying
                && this.active.is_none()
                && this.search_press.is_none()
                && !this.search.read(cx).is_composing()
            {
                // Wait for the actual foreground window. A transient focus
                // change inside the search control is not an application switch.
                cx.defer_in(w, |this, w, cx| {
                    if this.active.is_none()
                        && !this.settings
                        && !this.access.opening
                        && this.access.sheet.is_none()
                        && !this.verifying
                        && !this.hidden
                        && !w.is_window_active()
                        && !keywake_platform::foreground(ui::native_id(w))
                        && !this.search.read(cx).is_composing()
                    {
                        this.hide_search(w);
                    }
                });
            }
        })
    }

    fn listen(
        &mut self,
        guard: hotkey::Hotkey,
        events: async_channel::Receiver<()>,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        self.hotkey = Some(guard);
        cx.spawn_in(w, async move |view, cx| {
            while events.recv().await.is_ok() {
                if view
                    .update_in(cx, |this, w, cx| {
                        if this.active.is_some() {
                            this.return_to_search(w, cx);
                        } else if !this.hidden && w.is_window_active() && this.active.is_none() {
                            this.hide_search(w);
                        } else {
                            this.wake(w, cx);
                            this.match_fresh_copy(w, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn return_to_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.background_plugin(w, cx);
        self.wake(w, cx);
        #[cfg(windows)]
        {
            let id = ui::native_id(w);
            cx.foreground_executor()
                .spawn(async move {
                    keywake_platform::panel::activate_panel(id);
                })
                .detach();
        }
    }
    pub(super) fn hide_search(&mut self, w: &Window) {
        self.first_dialog = None;
        self.verifying = false;
        self.resume_panel = false;
        self.local.clear();
        self.clear_content();
        self.preview_task = None;
        self.locations.clear();
        #[cfg(windows)]
        if self.tray.is_some() {
            self.hidden = true;
            tray::hide(ui::native_id(w));
            return;
        }
        w.minimize_window();
    }

    pub(super) fn wake(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(windows)]
        if self.hidden {
            tray::show(ui::native_id(w));
        }
        self.refresh_apps(false);
        self.hidden = false;
        w.activate_window();
        #[cfg(windows)]
        if self.tray.is_none() {
            let id = ui::native_id(w);
            cx.foreground_executor()
                .spawn(async move {
                    keywake_platform::panel::activate_panel(id);
                })
                .detach();
        }
        if self.restore_search && w.is_maximized() && self.active.is_none() {
            ui::toggle_zoom(w);
        }
        self.reset_query(w, cx);
        self.present(w, cx);
        self.review_pending(cx);
    }

    pub(super) fn list_on_taskbar(&self, listed: bool, w: &Window, cx: &Context<Self>) {
        #[cfg(windows)]
        {
            let id = ui::native_id(w);
            let listed = listed || self.tray.is_none();
            cx.foreground_executor()
                .spawn(async move {
                    keywake_platform::taskbar(id, listed);
                })
                .detach();
        }
        #[cfg(not(windows))]
        let _ = (listed, w, cx);
    }

    pub(super) fn save_general(
        &mut self,
        mut settings: General,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        settings.dev_plugins = self.dev_enabled;
        settings.unpacked.clone_from(&self.general.unpacked);
        let binding = hotkey::parse(&settings.shortcut).ok_or("invalid_shortcut")?;
        settings.shortcut = binding.label.clone();
        let switched = self
            .hotkey
            .as_ref()
            .is_some_and(|h| h.shortcut() == settings.shortcut);
        let replacement = if !switched && self.general.shortcut != settings.shortcut {
            Some(hotkey::register(binding).map_err(|_| "shortcut_taken")?)
        } else {
            None
        };
        settings.save(&self.general)?;
        self.general = settings;
        if let Some((guard, events)) = replacement {
            let main = self.main_window;
            let launcher = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = main.update(cx, |_, w, cx| {
                    let _ = launcher.update(cx, |this, cx| this.listen(guard, events, w, cx));
                });
            });
        }
        ui::apply_theme(self.general.theme, cx);
        ui::configure_language(self.general.language);
        let previous = self.lang;
        self.lang = Lang::current();
        if previous != self.lang {
            self.refresh_apps(true);
        }
        if let Some(tray) = &mut self.tray {
            tray.relabel(["app", "open", "settings", "exit"].map(|key| self.lang.text(key)));
        }
        (self.plugins, self.errors) = scan(&self.root, self.lang);
        self.refresh_grants();
        let sync = Command::Configure {
            theme: self.general.theme,
            language: if self.lang == Lang::Zh {
                keywake_i18n::Language::Zh
            } else {
                keywake_i18n::Language::En
            },
        };
        for session in self
            .active
            .iter_mut()
            .chain(&mut self.background)
            .chain(&mut self.detached)
        {
            if let Some(plugin) = self.plugins.iter().find(|p| p.id == session.plugin.id) {
                session
                    .plugin
                    .header_search
                    .clone_from(&plugin.header_search);
                session.plugin.name.clone_from(&plugin.name);
            }
            session.session.send(sync.clone());
        }
        let lang = self.lang;
        let main = self.main_window;
        let manager = self.manager;
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, w, _| w.set_window_title(lang.text("app")));
            if let Some(handle) = manager {
                let _ = handle.update(cx, |_, w, _| w.set_window_title(management::title(lang)));
            }
        });
        cx.notify();
        Ok(())
    }
}
