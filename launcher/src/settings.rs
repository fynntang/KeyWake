use super::*;
use crate::management::{Action, Management};
use keywake_catalog::Policy;

impl Launcher {
    pub(super) fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.open_page(keywake_catalog::Destination::General, cx);
    }

    pub(super) fn open_page(&mut self, to: keywake_catalog::Destination, cx: &mut Context<Self>) {
        self.show_page(to, None, cx)
    }
    pub(super) fn show_page(
        &mut self,
        to: keywake_catalog::Destination,
        plugin: Option<(String, bool)>,
        cx: &mut Context<Self>,
    ) {
        self.market.ensure_loaded(&self.root, &self.data_root);
        if let Some(handle) = self.manager {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |root, w, cx| {
                    if let Ok(root) = root.downcast::<gpui_kit::base::Root>()
                        && let Ok(view) = root.read(cx).view().clone().downcast::<Management>()
                    {
                        view.update(cx, |this, cx| {
                            this.navigate(to, w, cx);
                            this.select_plugin(plugin, w, cx);
                        });
                    }
                    w.activate_window();
                });
            });
            return;
        }
        if self.settings {
            return;
        }
        self.settings = true;
        let mut opts = ui::options(cx, management::title(self.lang), 590.);
        opts.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(860.), px(590.)),
            cx,
        )));
        opts.window_min_size = Some(size(px(720.), px(480.)));
        let launcher = cx.weak_entity();
        let task = gpui_kit::open_window(opts, cx, move |w, cx| {
            cx.new(|cx| {
                let mut view = Management::new(launcher, to, w, cx);
                view.select_plugin(plugin, w, cx);
                view
            })
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                match result {
                    Ok((window, _)) => this.manager = Some(window),
                    Err(_) => {
                        this.settings = false;
                        this.status = Some("settings_error");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn update_policy(
        &mut self,
        id: &str,
        policy: Policy,
        cx: &mut Context<Self>,
    ) -> bool {
        let saved = self.preferences.set(id, policy);
        for s in self
            .sessions()
            .filter(|s| s.plugin.id == id && s.plugin.retain)
        {
            s.session.send(Command::Retain(!policy.quit_on_background));
        }
        self.preview = None;
        self.preview_task = None;
        if !saved {
            self.status = Some("storage_error");
        }
        cx.notify();
        saved
    }

    pub(super) fn management_action(&mut self, action: Action, cx: &mut Context<Self>) {
        match action {
            Action::Exit => {
                if self.exiting {
                    return;
                }
                self.exiting = true;
                if self.sessions().next().is_none() {
                    self.shutdown(cx);
                    return;
                }
                let window = self.manager.unwrap_or(self.main_window);
                let lang = self.lang;
                let weak = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, w, cx| {
                        #[cfg(windows)]
                        keywake_platform::panel::activate_panel(ui::native_id(w));
                        w.activate_window();
                        let answer = w.prompt(
                            PromptLevel::Warning,
                            lang.text("exit"),
                            Some(lang.text("exit_warning")),
                            &[lang.text("cancel_exit"), lang.text("exit")],
                            cx,
                        );
                        cx.spawn(async move |cx| {
                            let exit = answer.await == Ok(1);
                            let _ = weak.update(cx, |a, cx| {
                                if exit {
                                    a.shutdown(cx)
                                } else {
                                    a.exiting = false;
                                }
                            });
                        })
                        .detach();
                    });
                });
            }
            Action::Rescan => {
                self.refresh_apps(true);
                (self.plugins, self.errors) = scan(&self.root, self.lang);
                self.read_panel_options();
                self.refresh_grants();
                self.selected = 0;
                self.status = Some(self.plugin_index_status());
                cx.notify();
            }
            Action::Return => {
                let main = self.main_window;
                let launcher = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = main.update(cx, |_, w, cx| {
                        let _ = launcher.update(cx, |this, cx| this.wake(w, cx));
                    });
                });
            }
        }
    }

    pub(super) fn stop_sessions(&self) -> Vec<Session> {
        self.sessions()
            .map(|s| {
                s.session.send(if s.plugin.retain {
                    Command::End
                } else {
                    Command::Close
                });
                s.session.clone()
            })
            .collect()
    }
    pub(super) fn shutdown(&mut self, cx: &mut Context<Self>) {
        let children = self.stop_sessions();
        self.manager = None;
        cx.spawn(async move |_, cx| {
            for _ in 0..100 {
                if children.iter().all(Session::has_exited) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            cx.update(|cx| {
                for window in cx.windows() {
                    let _ = window.update(cx, |_, w, _| w.remove_window());
                }
            });
        })
        .detach();
    }
    pub(super) fn watch_settings(&self, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        let main = self.main_window;
        cx.on_window_closed(move |cx, id| {
            let _ = view.update(cx, |this, cx| {
                if this.manager.is_some_and(|w| w.window_id() == id) {
                    this.manager = None;
                    this.settings = false;
                    let launcher = cx.weak_entity();
                    cx.defer(move |cx| {
                        let _ = main.update(cx, |_, w, cx| {
                            let _ = launcher.update(cx, |this, cx| {
                                this.wake(w, cx);
                            });
                        });
                    });
                }
            });
        })
        .detach();
    }

    pub(super) fn request_preview(&mut self, w: &Window, cx: &Context<Self>) {
        self.preview = None;
        self.preview_task = None;
        let query = self.search.read(cx).value();
        if self.market.removing.is_some()
            || self.content.text.is_some()
            || self.active.is_some()
            || self.locations.count() != 0
            || self.search.read(cx).is_composing()
            || !keywake_protocol::preview::accepts(&query)
        {
            return;
        }
        let Some(item) = self.plugins.iter().find(|p| {
            p.unavailable.is_none() && p.arithmetic_preview && self.preferences.get(&p.id).preview
        }) else {
            return;
        };
        let (id, checked) = (item.id.clone(), item.clone());
        let root = self.root.clone();
        let development = self.dev_enabled;
        let language = self.lang.code();
        self.preview_task = Some(cx.spawn_in(w, async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(140))
                .await;
            let text = query.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    keywake_market::compatibility::check(&checked).ok()?;
                    let _verified = resources::guard(&root, &checked, development)?;
                    keywake_runtime::preview::request(&checked.path, &text, language)
                })
                .await;
            let _ = view.update_in(cx, |this, _, cx| {
                if this.search.read(cx).value() == query && this.preferences.get(&id).preview {
                    this.preview = result.map(|value| (id, value));
                    cx.notify();
                }
            });
        }));
    }
}
