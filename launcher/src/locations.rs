//! One list shared by keyboard navigation and pointer activation. File I/O
//! stays off the UI thread, including network-drive rejection and PATH checks.
use super::*;
use gpui_kit::prelude::*;
use keywake_locations::{Action, Flavor, Hit, Kind, Provider, Query, Shortcut, text};
use std::sync::Arc;

pub(super) struct Search {
    pub provider: Arc<dyn Provider>,
    pub hits: Vec<Hit>,
    pub lookup: Option<Task<()>>,
    message: Option<&'static str>,
    enter: bool,
    opening: bool,
    error: Option<&'static str>,
    generation: u64,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            provider: Arc::new(keywake_location_platform::System),
            hits: vec![],
            lookup: None,
            message: None,
            enter: false,
            opening: false,
            error: None,
            generation: 0,
        }
    }
}

impl Search {
    pub fn clear(&mut self) {
        self.lookup = None;
        self.hits.clear();
        self.message = None;
        self.enter = false;
        self.error = None;
        self.opening = false;
        self.generation = self.generation.wrapping_add(1);
    }
    pub fn count(&self) -> usize {
        self.hits.len() + usize::from(self.message.is_some())
    }
}

impl Launcher {
    pub(super) fn result_count(&self, cx: &App) -> usize {
        if self.terminal(cx).is_some() || self.url(cx).is_some() {
            return 1;
        }
        if self.content.text.is_some() {
            return self.handlers(cx).len();
        }
        if self.home_visible(cx) {
            return (0..3)
                .map(|i| self.group_tiles(i, self.expanded[i]).0.len())
                .sum();
        }
        if self.preview.is_some()
            || keywake_catalog::destination(&self.search.read(cx).value()).is_some()
        {
            return 1;
        }
        self.locations.count()
            + self.results(cx).len()
            + self.local.count()
            + self.handlers(cx).len()
    }

    pub(super) fn request_locations(&mut self, w: &Window, cx: &Context<Self>) {
        self.locations.clear();
        let input = self.search.read(cx);
        if self.active.is_some() || input.is_composing() {
            return;
        }
        let query = input.value();
        let Some(request) = Query::parse(&query, Flavor::current()) else {
            return;
        };
        let os = self.locations.provider.clone();
        let generation = self.locations.generation;
        self.locations.message = Some("loading");
        self.locations.lookup = Some(cx.spawn_in(w, async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(45))
                .await;
            let key = request.shortcut();
            let hits = cx
                .background_executor()
                .spawn(async move { request.resolve(os.as_ref()) })
                .await;
            let _ = view.update_in(cx, |app, w, cx| {
                let input = app.search.read(cx);
                if app.locations.generation != generation
                    || input.value() != query
                    || input.is_composing()
                    || app.active.is_some()
                    || app.hidden
                {
                    return;
                }
                let state = &mut app.locations;
                state.message = hits.is_empty().then_some(match key {
                    Some(Shortcut::Path) => "empty",
                    Some(_) => "unavailable",
                    None => "blocked",
                });
                state.hits = hits;
                // Keep an already-selected plugin selected when PATH expands.
                if app.selected > 0 {
                    app.selected += state.count().saturating_sub(1);
                    app.scroll.scroll_to_item(app.selected);
                }
                let enter = std::mem::take(&mut state.enter);
                state.lookup = None;
                app.present(w, cx);
                if enter && app.selected == 0 && w.is_window_active() {
                    app.open_location(0, w, cx);
                }
            });
        }));
    }

    pub(super) fn open_location(&mut self, index: usize, _w: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.locations;
        if self.hidden || state.opening || self.search.read(cx).is_composing() {
            return;
        }
        if state.lookup.is_some() {
            state.enter = true;
            return;
        }
        let Some(hit) = state
            .hits
            .get(index)
            .filter(|item| item.action.is_some())
            .cloned()
        else {
            return;
        };
        state.opening = true;
        state.error = None;
        let generation = state.generation;
        let os = state.provider.clone();
        let window = self.main_window;
        cx.spawn(async move |view, cx| {
            let opened = cx
                .background_executor()
                .spawn(async move { hit.activate(os.as_ref()) })
                .await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |app, cx| {
                    if app.locations.generation != generation {
                        return;
                    }
                    app.locations.opening = false;
                    match opened {
                        Ok(()) => {
                            if !app.hidden {
                                app.hide_search(w);
                            }
                        }
                        Err(e) => {
                            app.locations.error =
                                Some(if e.kind() == std::io::ErrorKind::NotFound {
                                    "changed"
                                } else {
                                    "failed"
                                })
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn location_footer(&self) -> Div {
        let s = &self.locations;
        div()
            .min_w_0()
            .truncate()
            .when(s.error.is_some(), |d| d.text_color(ui::rgb(0xa53c1e)))
            .child(text(
                self.lang,
                s.error
                    .unwrap_or(if s.opening { "opening" } else { "keys" }),
            ))
    }

    pub(super) fn location_rows(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let t = |k| text(self.lang, k);
        if let Some(msg) = self.locations.message {
            return vec![
                div()
                    .h(px(64.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .text_color(ui::rgb(0x5f7183))
                    .child(t(msg))
                    .into_any_element(),
            ];
        }
        self.locations
            .hits
            .iter()
            .enumerate()
            .map(|(i, hit)| {
                let (icon, title, badge) = match hit.action {
                    Some(Action::Folder) => {
                        let label = hit.shortcut.map(Shortcut::key).unwrap_or("folder");
                        (label, label, "directory")
                    }
                    Some(Action::Edit) => (
                        "file",
                        if hit.shortcut == Some(Shortcut::Hosts) {
                            "hosts"
                        } else {
                            "file"
                        },
                        "text",
                    ),
                    Some(Action::Reveal) => ("reveal", "reveal", "locate"),
                    None => (
                        "folder",
                        if hit.kind == Kind::Blocked {
                            "blocked"
                        } else {
                            "missing"
                        },
                        "",
                    ),
                };
                let icon = if title == "hosts" { "hosts" } else { icon };
                let mut name = t(title).to_owned();
                if hit.shortcut == Some(Shortcut::Path) {
                    name = format!(
                        "{}  ·  {}",
                        t(title),
                        hit.path
                            .file_name()
                            .unwrap_or_else(|| hit.path.as_os_str())
                            .to_string_lossy()
                    );
                }
                let enabled = hit.action.is_some();
                div()
                    .id(("location", i))
                    .role(Role::Button)
                    .aria_label(format!("{} {}", name, hit.path.display()))
                    .h(px(64.))
                    .w_full()
                    .flex()
                    .items_center()
                    .px(px(14.))
                    .gap(px(12.))
                    .rounded_lg()
                    .when(self.selected == i, |d| d.bg(ui::rgb(0xeaf7f3)))
                    .when(enabled, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(ui::rgb(0xe2f2ed)))
                            .on_click(
                                cx.listener(move |this, _, w, cx| this.open_location(i, w, cx)),
                            )
                    })
                    .child(ui::location_icon(icon, 36.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(10.))
                                    .items_center()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_size(px(15.))
                                            .child(name),
                                    )
                                    .when(enabled, |d| {
                                        d.child(
                                            div()
                                                .flex_none()
                                                .text_size(px(11.))
                                                .text_color(ui::rgb(0x087d70))
                                                .child(t(badge)),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(ui::rgb(0x5f7183))
                                    .child(hit.path.display().to_string()),
                            ),
                    )
                    .when(enabled && self.selected == i, |d| {
                        d.child(div().text_color(ui::rgb(0x087d70)).child("↵"))
                    })
                    .into_any_element()
            })
            .collect()
    }
}
