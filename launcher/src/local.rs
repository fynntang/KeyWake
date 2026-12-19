//! Local queries never travel over the plugin protocol. All blocking operations
//! run off the GPUI thread and completions belong to one search generation.
use super::*;
use keywake_apps::Application;
use keywake_local::{Hit, Index, Preview, Scope};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
    sync::Arc,
};
mod inventory;
mod rows;

#[derive(Default)]
pub(super) struct Local {
    pub apps: Vec<Application>,
    refresh: inventory::Refresh,
    pub expanded: bool,
    pub total: usize,
    pub matched: Vec<usize>,
    icons: HashMap<String, String>,
    loading: HashSet<String>,
    pub index: Option<Arc<Index>>,
    pub files: Vec<Hit>,
    generation: u64,
    pub lookup: Option<Task<()>>,
    pub pending: bool,
    pub peek: Option<(PathBuf, Preview)>,
    peek_task: Option<Task<()>>,
    opening: bool,
}

pub(super) fn save(path: &Path, bytes: &[u8]) -> bool {
    use std::io::Write;
    let temp = path.with_extension(format!("{}.new", std::process::id()));
    let Ok(mut f) = fs::File::create_new(&temp) else {
        return false;
    };
    let ok = f.write_all(bytes).is_ok();
    drop(f);
    if ok && fs::rename(&temp, path).is_ok() {
        return true;
    }
    let _ = fs::remove_file(temp);
    false
}

fn score(name: &str, q: &str) -> Option<(u8, usize)> {
    let name = name.to_lowercase();
    let Some(pos) = name.find(q) else {
        if !(2..=6).contains(&q.len())
            || !q.bytes().all(|c| c.is_ascii_alphabetic())
            || !name.starts_with(&q[..1])
        {
            return None;
        }
        let mut chars = name.chars();
        return q
            .chars()
            .all(|c| chars.any(|n| n == c))
            .then_some((3, name.len()));
    };
    Some((
        if name == q {
            0
        } else if pos == 0 {
            1
        } else {
            2
        },
        name.len(),
    ))
}

impl Local {
    pub fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.expanded = false;
        self.total = 0;
        self.matched.clear();
        self.files.clear();
        self.lookup = None;
        self.pending = false;
        self.clear_peek();
    }
    pub fn clear_peek(&mut self) {
        self.peek = None;
        self.peek_task = None;
    }
    pub fn count(&self) -> usize {
        self.matched.len() + self.files.len()
    }
    pub fn app(&self, key: &str) -> Option<&Application> {
        let id = key.strip_prefix("app:")?;
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn icon(&self, id: &str) -> &str {
        self.icons
            .get(id)
            .map(String::as_str)
            .unwrap_or("application")
    }
    pub fn find(&mut self, q: &str) {
        let q = q.trim().to_lowercase();
        self.matched.clear();
        if q.is_empty() {
            return;
        }
        let mut rows = self
            .apps
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                Some((
                    score(&a.name, &q).or_else(|| {
                        a.id.starts_with("page:")
                            .then(|| score(&a.source, &q))
                            .flatten()
                    })?,
                    i,
                ))
            })
            .collect::<Vec<_>>();
        rows.sort_unstable();
        self.total = rows.len();
        self.matched.extend(
            rows.into_iter()
                .take(if self.expanded { usize::MAX } else { 16 })
                .map(|(_, i)| i),
        );
    }
}

impl Launcher {
    pub(super) fn init_local(&mut self, cx: &mut Context<Self>) {
        let root = self.data_root.clone();
        self.file_scope = fs::read(root.join("file-scope.json"))
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default();
        self.local.index = Some(Arc::new(Index::new(
            root.join("file-names.json"),
            self.file_scope.clone(),
            !cfg!(test),
        )));
        if cfg!(test) {
            return;
        }
        self.monitor_apps(cx);
    }

    pub(super) fn set_file_scope(&mut self, scope: Scope, cx: &mut Context<Self>) -> bool {
        if scope
            .include
            .iter()
            .chain(&scope.exclude)
            .any(|p| !keywake_local::valid_root(p))
        {
            return false;
        }
        let Ok(bytes) = serde_json::to_vec(&scope) else {
            return false;
        };
        if !save(&self.data_root.join("file-scope.json"), &bytes) {
            return false;
        }
        self.file_scope = scope;
        self.local.clear();
        self.local.index = Some(Arc::new(Index::new(
            self.data_root.join("file-names.json"),
            self.file_scope.clone(),
            !cfg!(test),
        )));
        cx.notify();
        true
    }

    pub(super) fn local_icons(&mut self, cx: &Context<Self>) {
        let home = self.home_visible(cx);
        let local = &mut self.local;
        let needed = if home {
            [false, true]
                .into_iter()
                .flat_map(|p| self.home.ids(p))
                .filter_map(|key| local.app(key))
                .collect::<Vec<_>>()
        } else {
            local.matched.iter().map(|i| &local.apps[*i]).collect()
        };
        let jobs = needed
            .into_iter()
            .filter(|a| !local.icons.contains_key(&a.id) && !local.loading.contains(&a.id))
            .take(16)
            .cloned()
            .collect::<Vec<_>>();
        if jobs.is_empty() {
            return;
        }
        let epoch = local.refresh.epoch;
        for job in &jobs {
            local.loading.insert(job.id.clone());
        }
        cx.spawn(async move |view, cx| {
            for app in jobs {
                let id = app.id.clone();
                let key = cx
                    .background_executor()
                    .spawn(async move {
                        app.icon()
                            .map(|bytes| ui::preview_icon(&bytes))
                            .unwrap_or_else(|| "application".into())
                    })
                    .await;
                if view
                    .update(cx, |a, cx| {
                        if a.local.refresh.epoch != epoch {
                            return;
                        }
                        a.local.loading.remove(&id);
                        a.local.icons.insert(id, key);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn request_local(&mut self, w: &Window, cx: &Context<Self>) {
        self.local.clear();
        self.apply_apps();
        self.clicked = false;
        let state = self.search.read(cx);
        let q = state.value().trim().to_owned();
        if q.is_empty() || self.terminal(cx).is_some() {
            return;
        }
        if self.active.is_some()
            || state.is_composing()
            || self.hidden
            || q.len() > 512
            || keywake_catalog::destination(&q).is_some()
            || q.contains(['/', '\\', ':', '%', '$'])
            || q.starts_with('~')
        {
            return;
        }
        self.local.find(&q);
        let Some(index) = self.local.index.clone() else {
            return;
        };
        let version = self.local.generation;
        self.local.lookup = Some(cx.spawn_in(w, async move |view, cx| {
            for delay in [100, 750] {
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
                let idx = index.clone();
                let text = q.clone();
                let files = cx
                    .background_executor()
                    .spawn(async move { idx.search(&text) })
                    .await;
                if files.is_empty() && delay == 100 {
                    continue;
                }
                let _ = view.update_in(cx, |a, w, cx| {
                    if a.local.generation != version
                        || a.hidden
                        || a.active.is_some()
                        || a.search.read(cx).is_composing()
                    {
                        return;
                    }
                    a.local.lookup = None;
                    if a.selected > 0
                        && a.selected
                            >= a.locations.count() + a.local.matched.len() + a.results(cx).len()
                    {
                        a.selected += files.len();
                    }
                    a.local.files = files;
                    let enter = std::mem::take(&mut a.local.pending);
                    if a.preview.is_none() {
                        a.present(w, cx);
                    }
                    if enter && w.is_window_active() && a.preview.is_none() {
                        a.activate_result(w, cx);
                    }
                });
                break;
            }
        }));
    }
    pub(super) fn apply_apps(&mut self) {
        if let Some(apps) = self.next_apps.take() {
            self.local.apps = apps
        }
    }
    pub(super) fn selected_file(&self, cx: &App) -> Option<&Hit> {
        if self.preview.is_some() {
            return None;
        }
        self.local.files.get(self.selected.checked_sub(
            self.locations.count() + self.results(cx).len() + self.local.matched.len(),
        )?)
    }
    pub(super) fn peek_file(&mut self, hit: Hit, w: &Window, cx: &Context<Self>) {
        let version = self.local.generation;
        self.local.peek_task = Some(cx.spawn_in(w, async move |view, cx| {
            let path = hit.path.clone();
            let preview = cx
                .background_executor()
                .spawn(async move { hit.preview() })
                .await;
            let _ = view.update_in(cx, |a, w, cx| {
                if version == a.local.generation && !a.hidden && a.active.is_none() {
                    a.local.peek = Some((path, preview));
                    a.present(w, cx);
                }
            });
        }));
    }

    pub(super) fn activate_local(&mut self, reveal: bool, w: &Window, cx: &Context<Self>) {
        let Some(i) = self.selected.checked_sub(self.locations.count()) else {
            return;
        };
        if let Some(idx) = self.local.matched.get(i) {
            self.launch_local(Some(self.local.apps[*idx].clone()), None, false, w, cx);
        } else if let Some(hit) = self.selected_file(cx).cloned() {
            self.launch_local(None, Some(hit), reveal, w, cx);
        } else if self.local.lookup.is_some() && !reveal {
            self.local.pending = true;
        }
    }
    pub(super) fn launch_local(
        &mut self,
        app: Option<Application>,
        file: Option<Hit>,
        reveal: bool,
        w: &Window,
        cx: &Context<Self>,
    ) {
        if self.hidden || self.local.opening || self.active.is_some() {
            return;
        }
        self.local.opening = true;
        let key = app.as_ref().map(|a| format!("app:{}", a.id));
        let generation = self.local.generation;
        cx.spawn_in(w, async move |view, cx| {
            let ok = cx
                .background_executor()
                .spawn(async move {
                    if let Some(a) = app {
                        if a.id.starts_with("page:") {
                            keywake_apps::pages::launch(&a.id)
                        } else {
                            a.launch()
                        }
                    } else {
                        file.is_some_and(|f| f.open(reveal))
                    }
                })
                .await;
            let _ = view.update_in(cx, |a, w, cx| {
                a.local.opening = false;
                if ok && let Some(key) = key {
                    a.home.used(&key);
                }
                if generation == a.local.generation && !a.hidden {
                    if ok {
                        a.hide_search(w)
                    } else {
                        a.status = Some("local_error");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[core::prelude::v1::test]
    fn rank() {
        assert!(score("Zed", "zed") < score("Zed beta", "zed"));
        assert!(score("待办任务", "任务").is_some());
        assert!(score("Other", "zed").is_none());
    }
}
