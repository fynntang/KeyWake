//! One serial inventory worker per launcher. Typing only searches its snapshot.
use super::*;
use std::time::{Duration, Instant};

const EXPIRED: Duration = Duration::from_secs(30);
const PERIOD: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(super) struct Refresh {
    request: Option<async_channel::Sender<()>>,
    watch: Option<keywake_apps::Watch>,
    updated: Option<Instant>,
    pub(super) epoch: u64,
}

impl Launcher {
    pub(crate) fn refresh_apps(&self, force: bool) {
        let refresh = &self.local.refresh;
        if let Some(tx) = &refresh.request
            && (force || refresh.updated.is_none_or(|t| t.elapsed() >= EXPIRED))
        {
            let _ = tx.try_send(());
        }
    }

    pub(super) fn monitor_apps(&mut self, cx: &Context<Self>) {
        let main = self.main_window;
        // Subscribe off the UI thread. An unavailable watcher still leaves
        // wake, manual and periodic refresh working.
        cx.spawn(async move |view, cx| {
            let Some((watch, events)) = cx
                .background_executor()
                .spawn(async { keywake_apps::watch() })
                .await
            else {
                return;
            };
            let _ = view.update(cx, |a, cx| {
                a.local.refresh.watch = Some(watch);
                a.listen_inventory(events, cx);
            });
        })
        .detach();
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(PERIOD).await;
                if view.read_with(cx, |a, _| a.refresh_apps(false)).is_err() {
                    return;
                }
            }
        })
        .detach();
        self.start_inventory(main, Arc::new(keywake_apps::discover), cx);
    }

    pub(crate) fn listen_inventory(&self, events: async_channel::Receiver<()>, cx: &Context<Self>) {
        cx.spawn(async move |view, cx| {
            while events.recv().await.is_ok() {
                cx.background_executor()
                    .timer(Duration::from_millis(650))
                    .await;
                while events.try_recv().is_ok() {}
                if view.read_with(cx, |a, _| a.refresh_apps(true)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    pub(crate) fn start_inventory(
        &mut self,
        main: AnyWindowHandle,
        discover: Arc<dyn Fn() -> Vec<Application> + Send + Sync>,
        cx: &Context<Self>,
    ) {
        let (tx, rx) = async_channel::bounded(1);
        self.local.refresh.request = Some(tx);
        let cache = self.data_root.join("applications.json");
        cx.spawn(async move |view, cx| {
            let mut cached = true;
            loop {
                let path = cache.clone();
                let collect = discover.clone();
                let en = match view.read_with(cx, |a, _| matches!(a.lang, Lang::En)) {
                    Ok(v) => v,
                    Err(_) => return,
                };
                let apps = cx
                    .background_executor()
                    .spawn(async move {
                        let mut apps: Vec<Application> = if cached {
                            fs::metadata(&path)
                                .ok()
                                .filter(|m| m.len() < 8_000_000 && m.is_file())
                                .and_then(|_| fs::read(&path).ok())
                                .and_then(|b| serde_json::from_slice(&b).ok())
                                .unwrap_or_default()
                        } else {
                            let apps = collect();
                            if let Ok(bytes) = serde_json::to_vec(&apps)
                                && fs::read(&path).ok().as_ref() != Some(&bytes)
                            {
                                save(&path, &bytes);
                            }
                            apps
                        };
                        apps.retain(|a| {
                            a.id.len() == 32 && a.id.bytes().all(|b| b.is_ascii_hexdigit())
                        });
                        if !cfg!(test) {
                            apps.extend(keywake_apps::pages::entries(en));
                        }
                        apps
                    })
                    .await;
                if (cached || rx.is_empty())
                    && main
                        .update(cx, |_, w, cx| {
                            view.update(cx, |a, cx| {
                                if !cached {
                                    a.local.refresh.updated = Some(Instant::now());
                                }
                                a.inventory_arrived(apps, w, cx);
                            })
                        })
                        .is_err()
                {
                    return;
                }
                if cached {
                    cached = false;
                    continue;
                }
                if rx.recv().await.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn inventory_arrived(
        &mut self,
        apps: Vec<Application>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Cache IDs refer to the current process's Shell targets. Drop imagery
        // even for an unchanged name: installers often replace icons in place.
        self.local.refresh.epoch = self.local.refresh.epoch.wrapping_add(1);
        self.local.icons.clear();
        self.local.loading.clear();
        if self.search.read(cx).is_composing() {
            self.next_apps = Some(apps);
            return;
        }
        let home = self.home_visible(cx);
        let selected_tile = home
            .then(|| {
                [0, 1, 2]
                    .into_iter()
                    .flat_map(|g| self.group_tiles(g, self.expanded[g]).0)
                    .nth(self.selected)
                    .map(|t| t.id)
            })
            .flatten();
        let start = self.locations.count();
        let old_count = self.local.matched.len();
        let id = self
            .selected
            .checked_sub(start)
            .and_then(|i| self.local.matched.get(i))
            .map(|i| self.local.apps[*i].id.clone());
        self.local.apps = apps;
        self.next_apps = None;
        if let Some(id) = selected_tile {
            self.selected = [0, 1, 2]
                .into_iter()
                .flat_map(|g| self.group_tiles(g, self.expanded[g]).0)
                .position(|t| t.id == id)
                .unwrap_or(0);
        } else if !home
            && self.content.text.is_none()
            && self.active.is_none()
            && self.preview.is_none()
        {
            let q = self.search.read(cx).value();
            self.local.find(&q);
            if let Some(id) = id {
                self.selected = self
                    .local
                    .matched
                    .iter()
                    .position(|i| self.local.apps[*i].id == id)
                    .map_or(0, |i| start + i);
            } else if self.selected >= start + old_count
                && (self.clicked || self.selected > 0 || self.local.peek.is_some())
            {
                self.selected = self.selected - old_count + self.local.matched.len();
            }
        }
        if self.active.is_none()
            && !self.hidden
            && !self.settings
            && self.content.editor.is_none()
            && w.is_window_active()
        {
            self.present(w, cx);
        } else {
            cx.notify();
        }
    }
}
