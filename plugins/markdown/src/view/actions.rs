use super::*;

impl Notes {
    pub(super) fn act(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() {
            return;
        }
        self.error = None;
        self.notice = None;
        match action {
            Action::New(parent) => {
                self.new_note(parent, t("untitled"), String::new(), w, cx);
                if self.error.is_none() {
                    self.fields.title.update(cx, |s, cx| {
                        s.focus(w, cx);
                        s.set_selected_range(0..s.text().len(), cx);
                    });
                }
                return;
            }
            Action::Folder(_) | Action::Rename(_) | Action::Delete(_) => {
                let title = match action {
                    Action::Rename(id) | Action::Delete(id) => self
                        .book
                        .entry(id)
                        .map(|e| e.title.clone())
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                let name = cx.new(|cx| {
                    InputState::new(w, cx)
                        .placeholder(t("new_folder"))
                        .default_value(title)
                });
                if !matches!(action, Action::Delete(_)) {
                    name.update(cx, |s, cx| {
                        s.focus(w, cx);
                        s.set_selected_range(0..s.text().len(), cx);
                    });
                } else {
                    w.focus(&self.surface, cx);
                }
                self.dialog = Some(Dialog { action, name });
                cx.notify();
                return;
            }
            Action::Import(parent) => {
                self.import(parent, w, cx);
                return;
            }
            Action::Export(id) => {
                self.export(id, w, cx);
                return;
            }
            Action::Toolbar => self.book.toolbar = !self.book.toolbar,
            Action::Size(delta) => {
                self.book.font = self.book.font.saturating_add_signed(delta).clamp(12, 24)
            }
            Action::Preview => {
                self.book.preview = !self.book.preview;
                self.focus(w, cx);
            }
            Action::Sidebar => {
                self.sidebar = !self.sidebar;
                cx.notify();
                return;
            }
            Action::Collapse => {
                let fold = self
                    .book
                    .entries
                    .iter()
                    .any(|e| e.body.is_none() && !e.folded);
                for entry in self.book.entries.iter_mut().filter(|e| e.body.is_none()) {
                    entry.folded = fold;
                }
            }
        }
        self.schedule(cx);
    }

    pub(super) fn cancel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        self.error = None;
        self.focus(w, cx);
        cx.notify();
    }

    pub(super) fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.as_ref() else {
            return;
        };
        if dialog.name.read(cx).is_composing() {
            return;
        }
        let title = dialog.name.read(cx).value();
        let title = title.trim();
        let mut rebind = false;
        let result = match dialog.action {
            Action::Delete(id) => {
                rebind = self.book.active == Some(id);
                self.book.delete(id)
            }
            Action::Folder(parent) => self.book.create(parent, title, None).map(|_| ()),
            Action::Rename(id) if !title.is_empty() && title.chars().count() <= 160 => {
                if let Some(entry) = self.book.edit(id) {
                    entry.title = title.into();
                }
                if self.book.active == Some(id) {
                    self.fields
                        .title
                        .update(cx, |s, cx| s.set_value(title.to_string(), w, cx));
                }
                Ok(())
            }
            _ => Err(Error::Limit),
        };
        match result {
            Err(err) => self.error = Some(err),
            Ok(()) => {
                self.dialog = None;
                self.error = None;
                if rebind {
                    self.rebind(w, cx)
                } else {
                    self.focus(w, cx);
                    self.schedule(cx);
                }
            }
        }
        cx.notify();
    }

    fn import(&mut self, parent: Option<u64>, w: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("import").into()),
        });
        cx.spawn_in(w, async move |view, cx| {
            let file = match picked.await {
                Ok(Ok(Some(paths))) => paths
                    .into_iter()
                    .next()
                    .ok_or(Error::File)
                    .and_then(|p| notes::import(&p)),
                Ok(Ok(None)) => return,
                _ => Err(Error::File),
            };
            let _ = view.update_in(cx, |this, w, cx| match file {
                Ok((title, source)) => this.new_note(parent, &title, source, w, cx),
                Err(err) => {
                    this.error = Some(err);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn export(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.book.entry(id) else {
            return;
        };
        if let Some(text) = entry.body.clone() {
            let suggested = format!("{}.md", notes::file_name(&entry.title));
            let base = std::env::current_dir().unwrap_or_default();
            let picked = cx.prompt_for_new_path(&base, Some(&suggested));
            cx.spawn_in(w, async move |view, cx| {
                let result = match picked.await {
                    Ok(Ok(Some(path))) => notes::export_note(&path, &text),
                    Ok(Ok(None)) => return,
                    _ => Err(Error::File),
                };
                let _ = view.update(cx, |this, cx| this.exported(result, cx));
            })
            .detach();
        } else {
            let book = self.book.clone();
            let picked = cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(t("export_folder").into()),
            });
            cx.spawn_in(w, async move |view, cx| {
                let result = match picked.await {
                    Ok(Ok(Some(paths))) => {
                        let Some(path) = paths.into_iter().next() else {
                            return;
                        };
                        cx.background_executor()
                            .spawn(async move { notes::export_folder(&path, &book, id) })
                            .await
                    }
                    Ok(Ok(None)) => return,
                    _ => Err(Error::File),
                };
                let _ = view.update(cx, |this, cx| this.exported(result, cx));
            })
            .detach();
        }
    }

    fn exported(&mut self, result: Result<(), Error>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => self.notice = Some("exported"),
            Err(err) => self.error = Some(err),
        }
        cx.notify();
    }

    pub(super) fn insert(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.fields.body.read(cx).is_composing() || self.book.active.is_none() {
            return;
        }
        self.book.preview = false;
        self.fields.body.update(cx, |input, cx| {
            let range = input.selected_range();
            let raw = input.value();
            let Some(selection) = raw.get(range.clone()) else {
                return;
            };
            let text = if selection.is_empty() {
                t("snippet")
            } else {
                selection
            };
            let (before, after) = match key {
                "heading" => ("## ", ""),
                "bold" => ("**", "**"),
                "italic" => ("*", "*"),
                "strike" => ("~~", "~~"),
                "quote" => ("> ", ""),
                "todo" => ("- [ ] ", ""),
                "list" => ("- ", ""),
                "code" => ("```\n", "\n```\n"),
                "link" => ("[", "](https://)"),
                "table" => ("| ", " |"),
                _ => return,
            };
            let lines = matches!(
                key,
                "heading" | "quote" | "todo" | "list" | "code" | "table"
            );
            let nl = if lines && range.start > 0 && !raw[..range.start].ends_with('\n') {
                "\n"
            } else {
                ""
            };
            let start = range.start + nl.len() + before.len();
            let mut insert = format!("{nl}{before}{text}{after}");
            if key == "table" {
                insert.push_str(&format!(" {} |\n| --- | --- |\n|  |  |\n", t("column")));
            }
            input.replace(insert, w, cx);
            input.set_selected_range(start..start + text.len(), cx);
            input.focus(w, cx);
        });
        cx.notify();
    }

    pub(super) fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if self
            .dialog
            .as_ref()
            .is_some_and(|d| d.name.read(cx).is_composing())
            || self.fields.title.read(cx).is_composing()
            || self.fields.body.read(cx).is_composing()
            || self.search.read(cx).is_composing()
            || event.is_held
        {
            return;
        }
        if self.dialog.is_some() {
            match key {
                "enter" => self.submit(w, cx),
                "escape" => self.cancel(w, cx),
                _ => return,
            }
        } else if mods == Modifiers::secondary_key(cx) {
            match key {
                "f" => {
                    self.sidebar = true;
                    if keywake_sdk::header_active() {
                        keywake_sdk::focus_header();
                    } else {
                        self.search.update(cx, |s, cx| {
                            s.focus(w, cx);
                            s.set_selected_range(0..s.text().len(), cx);
                        });
                    }
                }
                "n" => self.act(
                    Action::New(self.book.current().and_then(|e| e.parent)),
                    w,
                    cx,
                ),
                "o" => self.act(Action::Import(None), w, cx),
                "s" => self.save(),
                "e" => self.act(Action::Preview, w, cx),
                "b" => self.insert("bold", w, cx),
                "i" => self.insert("italic", w, cx),
                "k" => self.insert("link", w, cx),
                _ => return,
            }
        } else if key == "/" && mods.alt && (mods.control || mods.platform) {
            self.act(Action::Preview, w, cx);
        } else if key == "s"
            && mods.shift
            && (mods.control || mods.platform)
            && let Some(id) = self.book.active
        {
            self.act(Action::Export(id), w, cx);
        } else {
            return;
        }
        cx.notify();
        cx.stop_propagation();
    }
}
