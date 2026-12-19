use gpui_kit::{
    assets::IconName,
    component::{
        Icon, Sizable,
        button::{Button, ButtonVariants},
        input::{Input, InputEditsEvent, InputEvent, InputState, Textarea, TextareaState},
        menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem},
        scroll::ScrollableElement,
    },
    prelude::*,
    *,
};
use keywake_markdown_core::{self as notes, Book, Error, Store};
use keywake_ui::{self as ui, rgb};
use markdown_parser::mdast::Node;
use std::{path::PathBuf, time::Duration};

mod actions;
mod layout;
mod preview;
#[cfg(all(test, windows, feature = "window-tests"))]
mod tests;

// The SDK loads the default component subset. Bundle exactly the additional
// Lucide glyphs used by this editor, including the checked task indicator.
gpui_kit::assets::icon_assets!(
    EditorIcons,
    [
        ChevronsDownUp,
        FileUp,
        FolderPlus,
        FilePlus,
        Pencil,
        Heading2,
        Bold,
        Italic,
        Strikethrough,
        List,
        ListTodo,
        Quote,
        Link,
        Code,
        Table,
        SquareCheck
    ]
);

fn editor_icon(name: IconName) -> Icon {
    match EditorIcons.load(&name.path()) {
        Ok(Some(bytes)) => Icon::default().data(&bytes),
        _ => Icon::new(name),
    }
}

pub(crate) fn t(key: &str) -> &'static str {
    #[cfg(not(test))]
    let words = keywake_sdk::messages();
    #[cfg(test)]
    let words = {
        use keywake_sdk::Messages;
        static MESSAGES: std::sync::LazyLock<Messages> = std::sync::LazyLock::new(|| {
            Messages::from_json(
                include_str!("../locales/zh.json"),
                include_str!("../locales/en.json"),
            )
            .unwrap()
        });
        &*MESSAGES
    };
    words.text(key)
}

fn message(error: Error) -> &'static str {
    t(match error {
        Error::Conflict => "conflict",
        Error::Damaged => "damage",
        Error::Storage => "storage_error",
        Error::Limit => "limit",
        Error::Folder => "folder_error",
        Error::File => "file_error",
        Error::Exists => "exists",
    })
}

#[derive(Clone, Copy)]
enum Action {
    New(Option<u64>),
    Folder(Option<u64>),
    Rename(u64),
    Delete(u64),
    Export(u64),
    Import(Option<u64>),
    Toolbar,
    Size(i8),
    Preview,
    Sidebar,
    Collapse,
}

struct Dialog {
    action: Action,
    name: Entity<InputState>,
}

struct Fields {
    title: Entity<InputState>,
    body: Entity<TextareaState>,
}

impl Fields {
    fn new(book: &Book, w: &mut Window, cx: &mut Context<Notes>) -> Self {
        let current = book.current();
        let title = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder(t("untitled"))
                .default_value(current.map(|e| e.title.clone()).unwrap_or_default())
        });
        let body = cx.new(|cx| {
            TextareaState::new(w, cx)
                .placeholder(t("edit_prompt"))
                .default_value(current.and_then(|e| e.body.clone()).unwrap_or_default())
        });
        if let Some(id) = book.active {
            cx.subscribe_in(&title, w, move |this, input, event: &InputEvent, w, cx| {
                if this.book.active != Some(id) || input.read(cx).is_composing() {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        if let Some(entry) = this.book.edit(id) {
                            entry.title = input.read(cx).value().to_string();
                            this.schedule(cx);
                        }
                    }
                    InputEvent::PressEnter { .. } => {
                        this.book.preview = false;
                        this.focus(w, cx);
                        this.schedule(cx);
                    }
                    _ => {}
                }
            })
            .detach();
            cx.subscribe(&body, move |this, input, _: &InputEditsEvent, cx| {
                if this.book.active != Some(id) || input.read(cx).is_composing() {
                    return;
                }
                if let Some(entry) = this.book.edit(id) {
                    entry.body = Some(input.read(cx).value().to_string());
                    this.document = None;
                    this.schedule(cx);
                }
            })
            .detach();
        }
        Self { title, body }
    }
}

pub(crate) struct Notes {
    store: Option<Store>,
    book: Book,
    fields: Fields,
    search: Entity<InputState>,
    surface: FocusHandle,
    dialog: Option<Dialog>,
    document: Option<Node>,
    sidebar: bool,
    pending: Option<Task<()>>,
    dirty: bool,
    error: Option<Error>,
    notice: Option<&'static str>,
}

impl Notes {
    pub(crate) fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::start(keywake_sdk::paths().map(|p| p.data), w, cx)
    }

    fn start(dir: Option<PathBuf>, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let initial = || Book::welcome(t("welcome"), t("demo"));
        let (store, book, error) = match dir
            .ok_or(Error::Storage)
            .and_then(|dir| Store::open(&dir, initial()))
        {
            Ok((store, book)) => (Some(store), book, None),
            Err(err) => (None, initial(), Some(err)),
        };
        let search = cx.new(|cx| InputState::new(w, cx).placeholder(t("search")));
        cx.subscribe_in(&search, w, |this, field, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) && !field.read(cx).is_composing() {
                this.open_first_match(w, cx);
            }
            cx.notify();
        })
        .detach();
        let fields = Fields::new(&book, w, cx);
        cx.on_release(|this, _| this.finish()).detach();
        cx.on_app_quit(|this, _| {
            this.finish();
            std::future::ready(())
        })
        .detach();
        let this = Self {
            store,
            book,
            fields,
            search,
            surface: cx.focus_handle(),
            dialog: None,
            document: None,
            sidebar: true,
            pending: None,
            dirty: false,
            error,
            notice: None,
        };
        this.focus(w, cx);
        this
    }

    fn open_first_match(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value();
        if let Some((id, _)) = self
            .book
            .rows(&query)
            .into_iter()
            .find(|(id, _)| self.book.entry(*id).is_some_and(|e| e.body.is_some()))
        {
            self.select(id, w, cx);
        }
    }

    pub(crate) fn header_search(
        &mut self,
        event: keywake_sdk::SearchEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use keywake_sdk::SearchEvent;
        match event {
            SearchEvent::Set(query) => {
                // Keep one query across both window modes without focusing the hidden field.
                if !query.is_empty() {
                    self.sidebar = true;
                }
                self.search.update(cx, |s, cx| s.set_value(query, w, cx));
            }
            SearchEvent::Submit => {
                if self.dialog.is_none() {
                    self.open_first_match(w, cx);
                }
            }
            SearchEvent::Detached => {
                self.sidebar = true;
            }
        }
        cx.notify();
    }

    pub(crate) fn focus(&self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = &self.dialog {
            dialog.name.update(cx, |input, cx| input.focus(w, cx));
        } else if self.book.preview || self.book.active.is_none() {
            w.focus(&self.surface, cx);
        } else {
            self.fields.body.update(cx, |input, cx| input.focus(w, cx));
        }
    }

    pub(crate) fn changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |s, cx| s.set_placeholder(t("search"), w, cx));
        self.fields
            .title
            .update(cx, |s, cx| s.set_placeholder(t("untitled"), w, cx));
        self.fields
            .body
            .update(cx, |s, cx| s.set_placeholder(t("edit_prompt"), w, cx));
        cx.notify();
    }

    fn schedule(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        self.dirty = true;
        keywake_sdk::set_has_draft(true);
        self.pending = Some(cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(320))
                .await;
            let _ = view.update(cx, |this, cx| {
                this.save();
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn save(&mut self) {
        if !self.dirty {
            return;
        }
        match self
            .store
            .as_mut()
            .ok_or(Error::Storage)
            .and_then(|s| s.save(&mut self.book))
        {
            Ok(()) => {
                self.error = None;
                self.dirty = false;
                keywake_sdk::set_has_draft(false);
            }
            Err(err) => self.error = Some(err),
        }
    }

    fn finish(&mut self) {
        self.pending = None;
        self.save();
        if self.dirty
            && let Some(store) = &self.store
            && store.recover(&self.book).is_ok()
        {
            self.dirty = false;
        }
    }

    fn rebind(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.document = None;
        self.fields = Fields::new(&self.book, w, cx);
        self.focus(w, cx);
        self.schedule(cx);
    }

    fn select(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        if self.book.entry(id).is_some_and(|e| e.body.is_none()) {
            if let Some(folder) = self.book.edit(id) {
                folder.folded = !folder.folded;
            }
            self.schedule(cx);
        } else if self.book.active != Some(id) {
            self.book.select(id);
            self.rebind(w, cx);
        } else {
            self.focus(w, cx);
        }
    }

    fn new_note(
        &mut self,
        parent: Option<u64>,
        title: &str,
        body: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.book.create(parent, title, Some(body)) {
            Ok(_) => {
                self.search.update(cx, |s, cx| s.set_value("", w, cx));
                if keywake_sdk::header_active() {
                    keywake_sdk::set_header_text("");
                }
                self.book.preview = false;
                self.rebind(w, cx);
            }
            Err(err) => self.error = Some(err),
        }
        cx.notify();
    }
}
