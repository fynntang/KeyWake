//! Only the foreground session follows launcher bounds. Background sessions
//! keep their GPUI state and receive no focus or layout commands.
use super::*;

impl Launcher {
    #[cfg(all(test, windows, feature = "window-tests"))]
    pub(super) fn plugin_directory(&self, id: &str) -> PathBuf {
        keywake_catalog::workspace::path(&self.data_root, id).unwrap()
    }
    pub(super) fn plugin_status(&self, id: &str) -> &'static str {
        if let Some(active) = self.active.as_ref().filter(|a| a.plugin.id == id) {
            if active.ready { "running" } else { "starting" }
        } else if let Some(a) = self.background.iter().find(|a| a.plugin.id == id) {
            if a.ready { "background" } else { "starting" }
        } else if let Some(p) = self.detached.iter().find(|a| a.plugin.id == id) {
            if p.parked { "background" } else { "detached" }
        } else {
            "stopped"
        }
    }

    pub(super) fn sessions(&self) -> impl Iterator<Item = &Attached> {
        self.active
            .iter()
            .chain(&self.background)
            .chain(&self.detached)
    }
    pub(super) fn end_plugin(&mut self, id: &str, cx: &mut Context<Self>) {
        for s in self.sessions().filter(|s| s.plugin.id == id) {
            s.session.send(if s.plugin.retain {
                Command::End
            } else {
                Command::Close
            });
        }
        cx.notify();
    }
    pub(super) fn preload(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !NATIVE_DOCK {
            return;
        }
        if !self.panel_revoked && self.panel_consent.is_none() && self.panel_options.is_some() {
            self.needs_permission = true;
            cx.notify();
        } else {
            self.request_panel(false, cx);
        }
        for plugin in self.plugins.clone() {
            let policy = self.preferences.for_plugin(&plugin);
            if plugin.system
                && plugin.id != keywake_catalog::CLIPBOARD
                && plugin.unavailable.is_none()
                && plugin.background
                && policy.preload
                && !policy.auto_detach
                && !policy.quit_on_background
                && let Some(session) = self.start(plugin, w, cx)
            {
                self.background.push(session);
            }
        }
    }

    pub(super) fn background_plugin(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(active) = self.active.take() {
            let policy = self.preferences.for_plugin(&active.plugin);
            if NATIVE_DOCK
                && active.plugin.background
                && active.ready
                && !active.detaching
                && !policy.quit_on_background
            {
                active.session.send(Command::Background {
                    quit_if_clean: false,
                });
                self.background.push(active);
            } else {
                active.session.send(Command::Close);
            }
            self.finish(Some(Event::Closed), w, cx);
        }
    }

    pub(super) fn open(&mut self, plugin: Plugin, w: &mut Window, cx: &mut Context<Self>) {
        if self.exiting
            || self.active.is_some()
            || self.market.removing.as_ref() == Some(&plugin.id)
        {
            return;
        }
        self.status = None;
        #[cfg(windows)]
        if plugin.id == crate::capture::ID {
            self.open_capture(plugin, 0, w, cx);
            return;
        }
        if plugin.builtin_panel() && self.panel_revoked && self.first_dialog.is_none() {
            self.reset_query(w, cx);
            self.resume_panel = true;
            self.needs_permission = true;
            self.show_first_permission(w, cx);
            if self.first_dialog.is_some() {
                return;
            }
            self.resume_panel = false;
        }
        if let Some(panel) = self
            .detached
            .iter()
            .find(|s| s.plugin.id == plugin.id && s.plugin.retain)
        {
            panel.session.send(Command::Activate);
            self.reset_query(w, cx);
            self.hide_search(w);
            cx.notify();
            return;
        }
        if cfg!(windows) && plugin.builtin_panel() {
            self.request_panel(true, cx);
            return;
        }
        if plugin.standalone {
            if let Some(panel) = self.detached.iter().find(|p| p.plugin.id == plugin.id) {
                panel.session.send(Command::Activate);
            } else if let Some(panel) = self.start(plugin, w, cx) {
                self.detached.push(panel);
            } else {
                cx.notify();
                return;
            }
            self.reset_query(w, cx);
            self.hide_search(w);
            cx.notify();
            return;
        }
        let ready = if let Some(idx) = self
            .background
            .iter()
            .position(|a| a.plugin.path == plugin.path)
        {
            let mut session = self.background.remove(idx);
            session.plugin = plugin;
            Some(session)
        } else {
            self.start(plugin, w, cx)
        };
        let Some(active) = ready else {
            cx.notify();
            return;
        };
        self.search_width.get_or_insert(w.viewport_size().width);
        active.manual.set(false);
        let config = keywake_catalog::workspace::path(&self.data_root, &active.plugin.id)
            .map(|p| p.join("config"));
        let preferred = config
            .as_ref()
            .and_then(|dir| keywake_options::window_size(dir, true))
            .map(|(width, height)| (width as f32, height as f32))
            .or_else(|| active.plugin.attached_size.map(|s| s.logical(true)));
        #[cfg(windows)]
        if let Some(config) = config {
            let manual = active.manual.clone();
            keywake_platform::panel::watch_resize(ui::native_id(w), move |size| {
                manual.set(true);
                let _ = keywake_options::save_window_size(&config, true, size);
            });
        }
        #[cfg(windows)]
        {
            let png = active
                .plugin
                .path
                .parent()
                .map(|dir| ui::window_icon(dir, &active.plugin.icon_spec).1)
                .unwrap_or_default();
            self.task_icons = Some(keywake_platform::icon::WindowIcons::new(
                ui::native_id(w),
                png,
            ));
        }
        self.active = Some(active);
        self.restore_search = false;
        self.list_on_taskbar(true, w, cx);
        self.reset_query(w, cx);
        #[cfg(windows)]
        keywake_platform::attached_transitions(ui::native_id(w), true);
        if !w.is_maximized() {
            let (width, height) = preferred.unwrap_or((w.viewport_size().width.into(), 420.));
            #[cfg(windows)]
            {
                let id = ui::native_id(w);
                let generation = self.active.as_ref().unwrap().generation;
                cx.spawn(async move |view, cx| {
                    if view
                        .read_with(cx, |a, _| {
                            a.active
                                .as_ref()
                                .is_some_and(|s| s.generation == generation && !s.detaching)
                        })
                        .unwrap_or(false)
                    {
                        keywake_platform::panel::fit_window(id, width, height);
                    }
                })
                .detach();
            }
            #[cfg(not(windows))]
            w.resize(size(px(width), px(height)));
        }
        if self.active.as_ref().is_some_and(|a| a.ready) {
            self.open_ready(w, cx);
        } else {
            self.present(w, cx);
        }
    }

    fn open_ready(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = &mut self.active else {
            return;
        };
        active.ready = true;
        if !self.home.used(&active.plugin.id) {
            self.status = Some("storage_error");
        }
        if self.preferences.for_plugin(&active.plugin).auto_detach {
            active.manual.set(false);
            self.detach(w);
            return;
        }
        if !NATIVE_DOCK {
            w.minimize_window();
        }
        self.present(w, cx);
    }

    pub(super) fn start(
        &mut self,
        plugin: Plugin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Attached> {
        let owner = if plugin.standalone {
            0
        } else {
            ui::native_id(w)
        };
        self.start_mode(
            plugin,
            w,
            cx,
            keywake_runtime::WindowLaunch::Foreground(owner),
        )
    }
    pub(super) fn start_mode(
        &mut self,
        plugin: Plugin,
        w: &mut Window,
        cx: &mut Context<Self>,
        launch: keywake_runtime::WindowLaunch,
    ) -> Option<Attached> {
        if cfg!(windows)
            && plugin.id == keywake_catalog::CLIPBOARD
            && !matches!(launch, keywake_runtime::WindowLaunch::OfficialPanel { .. })
        {
            return None;
        }
        if plugin.unavailable.is_some() || keywake_market::compatibility::check(&plugin).is_err() {
            self.status = Some("failed");
            return None;
        }
        let Some(_verified) = resources::guard(&self.root, &plugin, self.dev_enabled) else {
            self.status = Some("market_hash");
            return None;
        };
        let Ok(space) = keywake_catalog::workspace::prepare(&self.data_root, &plugin.id) else {
            self.status = Some("storage_error");
            return None;
        };
        let Ok((session, events)) = Session::start_in(
            &plugin.path,
            launch,
            &plugin.icon_spec,
            &self.data_root,
            &space,
            self.general.theme,
            self.lang.code(),
        ) else {
            self.status = Some("failed");
            return None;
        };
        self.initialize_grants(&plugin, &session);
        if plugin.retain {
            session.send(Command::Retain(
                !self.preferences.for_plugin(&plugin).quit_on_background,
            ));
        }
        self.generation += 1;
        let generation = self.generation;
        cx.spawn_in(w, async move |view, cx| {
            loop {
                let event = events.recv().await.ok();
                if view
                    .update_in(cx, |this, w, cx| this.receive(generation, event, w, cx))
                    .ok()
                    != Some(true)
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn_in(w, async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(10))
                .await;
            let _ = view.update_in(cx, |this, w, cx| {
                if this
                    .active
                    .as_ref()
                    .is_some_and(|a| a.generation == generation && !a.ready)
                {
                    this.finish(None, w, cx);
                }
                this.detached
                    .retain(|a| a.generation != generation || a.ready);
                this.background
                    .retain(|a| a.generation != generation || a.ready);
            });
        })
        .detach();
        let header = if NATIVE_DOCK && !plugin.standalone && plugin.header_search.is_some() {
            let input = cx.new(|cx| InputState::new(w, cx));
            cx.subscribe(&input, move |this, field, event: &InputEvent, cx| {
                let Some(a) = this
                    .active
                    .as_ref()
                    .filter(|a| a.generation == generation && !a.detaching && a.ready)
                else {
                    return;
                };
                let state = field.read(cx);
                if state.is_composing() {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        let text = state.value();
                        if text.len() <= 8192 {
                            a.session.send(Command::Header(text.to_string()));
                        } else {
                            a.session.send(Command::Header(String::new()));
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } if state.value().len() <= 8192 => {
                        a.session.send(Command::Submit)
                    }
                    _ => {}
                }
            })
            .detach();
            Some(input)
        } else {
            None
        };
        Some(Attached {
            parked: false,
            manual: Default::default(),
            header,
            session,
            plugin,
            generation,
            ready: false,
            detaching: false,
            suspending: false,
        })
    }

    fn receive(
        &mut self,
        generation: u64,
        event: Option<Event>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(Event::Permission {
            permission,
            scope,
            request,
        }) = &event
        {
            self.permission_event(generation, permission, scope, *request, w, cx);
            return true;
        }
        if matches!(event, Some(Event::Ready | Event::Detached | Event::Parked)) {
            self.on_permission_start(generation, w, cx);
        } else if matches!(event, None | Some(Event::Closed)) {
            self.access.retire(generation);
            cx.notify();
        }
        if let Some(index) = self
            .detached
            .iter()
            .position(|a| a.generation == generation)
        {
            if self.detached[index].plugin.builtin_panel() {
                match event {
                    Some(Event::OptionsChanged) => {
                        self.read_panel_options();
                        cx.notify();
                        return true;
                    }
                    Some(Event::Recording(enabled)) => {
                        self.panel_recording = enabled;
                        self.read_panel_options();
                        cx.notify();
                        return true;
                    }
                    None | Some(Event::Closed) => {
                        self.panel_recording = false;
                    }
                    _ => {}
                }
            }
            if event == Some(Event::Parked) {
                self.detached[index].ready = true;
                self.detached[index].parked = true;
                cx.notify();
                return true;
            }
            if event == Some(Event::Detached) {
                let p = &mut self.detached[index];
                p.ready = true;
                p.parked = false;
                self.home.used(&p.plugin.id);
                cx.notify();
            }
            if matches!(event, Some(Event::Request(Command::Settings))) {
                self.show_page(
                    keywake_catalog::Destination::Installed,
                    Some((self.detached[index].plugin.id.clone(), false)),
                    cx,
                );
            }
            if matches!(event, Some(Event::Request(Command::Feedback))) {
                self.show_page(
                    keywake_catalog::Destination::Installed,
                    Some((self.detached[index].plugin.id.clone(), true)),
                    cx,
                );
            }
            if matches!(event, None | Some(Event::Closed)) {
                let removed = self.detached.remove(index);
                if !removed.ready && !removed.parked {
                    self.wake(w, cx);
                    self.status = Some("failed");
                }
                cx.notify();
                return false;
            }
            return true;
        }
        if let Some(index) = self
            .background
            .iter()
            .position(|a| a.generation == generation)
        {
            match event {
                Some(Event::Ready) => {
                    self.background[index].ready = true;
                    cx.notify();
                }
                None | Some(Event::Closed | Event::Detached) => {
                    self.background.remove(index);
                    if event.is_none() {
                        self.status = Some("failed");
                    }
                    cx.notify();
                    return false;
                }
                _ => {}
            }
            return true;
        }
        if !self
            .active
            .as_ref()
            .is_some_and(|a| a.generation == generation)
        {
            return false;
        }
        match event {
            Some(Event::HeaderFocus | Event::Header(_)) => {
                if let Some(input) = self
                    .active
                    .as_ref()
                    .filter(|a| a.ready && !a.detaching)
                    .and_then(|a| a.header.as_ref())
                {
                    input.update(cx, |state, cx| match event {
                        Some(Event::HeaderFocus) => {
                            w.activate_window();
                            state.focus(w, cx);
                        }
                        Some(Event::Header(text))
                            if text.len() <= 8192
                                && !state.is_composing()
                                && state.value() != text =>
                        {
                            state.set_value(text, w, cx)
                        }
                        _ => {}
                    });
                    cx.notify();
                }
            }
            Some(Event::Running | Event::Background) => cx.notify(),
            Some(Event::Detached) => {
                if let Some(active) = self.active.take() {
                    self.detached.push(Attached {
                        header: None,
                        ..active
                    });
                }
                self.finish(event, w, cx);
            }
            Some(Event::Suspended) => {
                if self.active.as_ref().is_some_and(|a| a.suspending) {
                    w.minimize_window();
                }
            }
            Some(Event::Ready) => self.open_ready(w, cx),
            Some(Event::Request(action)) => match action {
                Command::Detach => self.detach(w),
                Command::Feedback => {
                    if let Some(a) = &self.active {
                        self.show_page(
                            keywake_catalog::Destination::Installed,
                            Some((a.plugin.id.clone(), true)),
                            cx,
                        )
                    }
                }
                Command::Settings => self.act(Control::Settings, w, cx),
                Command::Close => self.act(Control::Close, w, cx),
                Command::Minimize | Command::Zoom => self.command(action),
                _ => {}
            },
            _ => {
                self.finish(event, w, cx);
                return false;
            }
        }
        true
    }
}
