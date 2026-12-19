//! The launcher owns the current catalog and in-flight work. Closing Settings
//! during a download must not skip discovery when installation completes.
use super::*;
use keywake_market::{Change, Market, Progress};
use std::{path::Path, sync::Arc};

#[derive(Default)]
pub(super) struct Controller {
    pub(super) icons: std::collections::HashMap<(usize, usize), String>,
    pub(super) catalog: Option<Arc<Market>>,
    pub(super) removing: Option<String>,
    pub(super) progress: Option<&'static str>,
    pub(super) target: Option<(usize, usize)>,
    pub(super) transfer: Option<(u64, Option<u64>)>,
    pub(super) result: Option<Result<&'static str, &'static str>>,
    pub(super) updated: bool,
}

impl Controller {
    pub(super) fn advance(&mut self, step: Progress) {
        self.transfer = None;
        self.progress = Some(match step {
            Progress::Download { received, total } => {
                let expected = self
                    .target
                    .and_then(|(i, j)| self.catalog.as_ref()?.listing(i, j)?.1.package()?.bytes);
                self.transfer = Some((received, expected.or(total)));
                "market_downloading"
            }
            Progress::Verifying => "market_verifying",
            Progress::Installing => "market_installing",
        });
    }

    pub(super) fn ensure_loaded(&mut self, root: &Path, data: &Path) {
        if self.catalog.is_none() {
            self.publish(Market::load(root, data))
        }
    }
    fn publish(&mut self, next: Market) {
        self.icons.clear();
        for (i, source) in next.sources().iter().enumerate() {
            if let Some(index) = &source.index {
                for (j, item) in index.plugins.iter().enumerate() {
                    if let Some(bytes) = &item.preview_png {
                        self.icons.insert((i, j), ui::preview_icon(bytes));
                    }
                }
            }
        }
        self.catalog = Some(Arc::new(next));
    }
}

impl Launcher {
    pub(super) fn market_change(&mut self, change: Change, cx: &mut Context<Self>) {
        let Some(current) = self.market.catalog.clone() else {
            return;
        };
        if self.market.progress.is_some() {
            return;
        }
        let updating = matches!(&change, Change::Update);
        let mut installing = None;
        self.market.target = None;
        self.market.transfer = None;
        let message = match &change {
            Change::Add(_) | Change::Enable(..) | Change::Remove(_) => return,
            Change::Refresh(_) | Change::Update => "market_refreshed",
            Change::Install(i, j) => {
                let Some((_, item)) = current.listing(*i, *j) else {
                    return;
                };
                self.market.target = Some((*i, *j));
                if self.plugins.iter().any(|p| p.id == item.identity)
                    || self
                        .background
                        .iter()
                        .chain(&self.detached)
                        .chain(&self.active)
                        .any(|s| s.plugin.id == item.identity)
                {
                    self.market.result = Some(Err("market_conflict"));
                    cx.notify();
                    return;
                }
                installing = Some(item.identity.clone());
                self.market.advance(
                    if item
                        .package()
                        .is_some_and(|pkg| pkg.location.starts_with("https://"))
                    {
                        Progress::Download {
                            received: 0,
                            total: None,
                        }
                    } else {
                        Progress::Verifying
                    },
                );
                "market_installed"
            }
        };
        self.market.result = None;
        if installing.is_none() {
            self.market.progress = Some("market_reading");
        }
        cx.notify();
        cx.spawn(async move |view, cx| {
            let (tx, rx) = async_channel::unbounded();
            let task = cx.background_executor().spawn(async move {
                current.as_ref().clone().apply(change, |stage| {
                    let _ = tx.try_send(stage);
                })
            });
            while let Ok(stage) = rx.recv().await {
                let _ = view.update(cx, |app, cx| {
                    app.market.advance(stage);
                    cx.notify();
                });
            }
            let result = task.await;
            let _ = view.update(cx, |app, cx| {
                app.market.progress = None;
                app.market.transfer = None;
                app.market.result = Some(result.and_then(|next| {
                    app.market.publish(next);
                    if updating {
                        app.market.updated = true;
                        app.management_action(management::Action::Rescan, cx);
                    }
                    if let Some(id) = installing {
                        // A previous installation with the same ID may have had
                        // permission to receive queries. A new binary never inherits it.
                        let mut policy = app.preferences.get(&id);
                        if policy.preview {
                            policy.preview = false;
                            app.update_policy(&id, policy, cx);
                        }
                        app.management_action(management::Action::Rescan, cx);
                        if !app.plugins.iter().any(|p| p.id == id) {
                            return Err("market_not_indexed");
                        }
                        if id == keywake_catalog::CLIPBOARD {
                            app.request_panel(false, cx);
                        }
                    }
                    Ok(message)
                }));
                cx.notify();
            });
        })
        .detach();
    }
}
