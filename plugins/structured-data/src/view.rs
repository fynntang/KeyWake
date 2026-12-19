use crate::analysis::{Analysis, Token};
use gpui_kit::{
    component::{
        ActiveTheme, IconName, Sizable,
        button::{Button, ButtonVariants},
        input::{
            Editor as Code, EditorState, FoldRange, Input, InputEditsEvent, InputEvent, InputState,
            TextDecoration, TextDecorationCollection,
        },
        menu::{DropdownMenu, PopupMenuItem},
    },
    prelude::*,
    *,
};
use keywake_json_core::Document;
use keywake_ui::{self as ui, rgb};
use std::{ops::Range, time::Duration};

mod layout;
#[cfg(all(test, windows, feature = "window-tests"))]
mod tests;

pub(crate) fn t(key: &str) -> &'static str {
    #[cfg(not(test))]
    let words = keywake_sdk::messages();
    #[cfg(test)]
    let words = {
        use keywake_sdk::Messages;
        static M: std::sync::LazyLock<Messages> = std::sync::LazyLock::new(|| {
            Messages::from_json(
                include_str!("../locales/zh.json"),
                include_str!("../locales/en.json"),
            )
            .unwrap()
        });
        &*M
    };
    words.text(key)
}

struct Pane {
    text: Entity<EditorState>,
    syntax: TextDecorationCollection,
}
impl Pane {
    fn new(index: usize, value: String, w: &mut Window, cx: &mut Context<Editor>) -> Self {
        let text = cx.new(|cx| {
            EditorState::new(w, cx)
                .language("json")
                .line_number(true)
                .folding(true)
                .smart_indent(true)
                .soft_wrap(false)
                .placeholder(t(["left_hint", "result_hint"][index]))
                .default_value(value)
        });
        let syntax = text.update(cx, |s, cx| s.create_decorations_collection(vec![], cx));
        if index == 0 {
            cx.subscribe_in(&text, w, move |this, input, _: &InputEditsEvent, w, cx| {
                if !input.read(cx).is_composing() {
                    this.notice = None;
                    this.analyze(w, cx);
                }
            })
            .detach();
        }
        Self { text, syntax }
    }
}

pub(crate) struct Editor {
    incoming: Option<(String, &'static str)>,
    panes: [Pane; 2],
    path: Entity<InputState>,
    show_result: bool,
    operation: &'static str,
    view: Analysis,
    task: Option<Task<()>>,
    busy: bool,
    notice: Option<&'static str>,
}

impl Editor {
    #[cfg(all(feature = "window-tests", not(test)))]
    #[allow(dead_code)]
    pub(crate) fn probe(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = Self::new(w, cx);
        cx.spawn_in(w,async move|view,cx|{
            let mut previous=false;
            let mut count=0;
            loop{
                cx.background_executor().timer(Duration::from_millis(50)).await;
                if view.update_in(cx,|s,w,cx|{
                    const EXPECTED:&str="{\r\n  \"items\": [{\"name\":\"中文\\nvalue\",\"id\":9007199254740993}]\r\n}";
                    let visible=w.is_visible() && s.panes[0].text.read(cx).value().as_ref()==EXPECTED;
                    if visible&&!previous{
                        count+=1;
                        let path=keywake_sdk::paths().unwrap().cache;
                        std::fs::create_dir_all(&path).unwrap();
                        std::fs::write(path.join(format!("verified-{count}")),b"ok").unwrap();
                    }
                    previous=visible;
                }).is_err(){break}
            }
        }).detach();
        editor
    }
    pub(crate) fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let panes = [
            Pane::new(0, String::new(), w, cx),
            Pane::new(1, String::new(), w, cx),
        ];
        let path = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder(t("filter_hint"))
                .default_value("$")
                .validate(|s, _| s.len() <= 1024)
        });
        cx.subscribe_in(&path, w, |this, input, e: &InputEvent, w, cx| {
            if matches!(e, InputEvent::Change | InputEvent::PressEnter { .. })
                && input.read(cx).focus_handle(cx).is_focused(w)
                && !input.read(cx).is_composing()
            {
                this.run("filter", w, cx);
            }
        })
        .detach();
        let mut this = Self {
            incoming: None,
            panes,
            path,
            show_result: false,
            operation: "filter",
            view: Analysis::default(),
            task: None,
            busy: false,
            notice: None,
        };
        this.focus(w, cx);
        this.analyze(w, cx);
        this
    }

    pub(crate) fn receive(&mut self, content: String, w: &mut Window, cx: &mut Context<Self>) {
        self.stage(content, "filter", w, cx);
    }
    fn open(&self, w: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("open").into()),
        });
        cx.spawn_in(w, async move |view, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let file = cx
                .background_executor()
                .spawn(async move { keywake_json_core::source::open(&path) })
                .await;
            let _ = view.update_in(cx, |this, w, cx| match file {
                Ok((source, op)) => this.stage(source, op, w, cx),
                Err(key) => {
                    this.notice = Some(key);
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn stage(&mut self, content: String, op: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        self.incoming = Some((content, op));
        if self.panes[..1]
            .iter()
            .all(|p| p.text.read(cx).text().len() == 0)
        {
            self.import(w, cx);
        }
        cx.notify();
    }
    fn import(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((value, op)) = self.incoming.take() {
            self.focus(w, cx);
            self.show_result = false;
            self.operation = op;
            self.path.update(cx, |s, cx| s.set_value("$", w, cx));
            self.replace(0, value, w, cx);
            self.analyze(w, cx);
        }
    }

    pub(crate) fn focus(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.panes[0].text.update(cx, |s, cx| s.focus(w, cx));
    }

    pub(crate) fn changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for (i, key) in ["left_hint", "result_hint"].iter().enumerate() {
            self.panes[i]
                .text
                .update(cx, |s, cx| s.set_placeholder(t(key), w, cx));
        }
        self.color(cx);
        cx.notify();
    }

    fn run(&mut self, op: &'static str, w: &Window, cx: &mut Context<Self>) {
        self.operation = op;
        self.show_result = op != "plain";
        self.notice = None;
        self.analyze(w, cx);
    }

    fn collapse(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.show_result = false;
        self.focus(w, cx);
        cx.notify();
    }

    fn analyze(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.busy = true;
        self.task = Some(cx.spawn_in(w, async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(160))
                .await;
            let Ok((a, op, expr)) = view.update(cx, |this, cx| {
                (
                    this.panes[0].text.read(cx).value(),
                    this.operation,
                    this.path.read(cx).value(),
                )
            }) else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { Analysis::run(&a, op, &expr) })
                .await;
            let _ = view.update_in(cx, |this, w, cx| {
                this.busy = false;
                this.view = result;
                let ranges = this
                    .view
                    .folds
                    .iter()
                    .map(|&(start, end)| FoldRange::new(start, end))
                    .collect();
                this.panes[0]
                    .text
                    .update(cx, |s, cx| s.apply_highlighter_fold_candidates(ranges, cx));
                {
                    let output = this.view.output.clone();
                    this.panes[1]
                        .text
                        .update(cx, |s, cx| s.set_value(output, w, cx));
                }
                this.color(cx);
                cx.notify();
            });
        }));
        keywake_sdk::set_has_draft(
            self.panes[..1]
                .iter()
                .any(|p| p.text.read(cx).text().len() > 0),
        );
        cx.notify();
    }

    fn color(&self, cx: &mut Context<Self>) {
        let dark = cx.theme().is_dark();
        for (i, pane) in self.panes.iter().enumerate() {
            let colors = self.view.spans[i]
                .iter()
                .map(|(range, token)| {
                    let color = match (token, dark) {
                        (Token::Field, false) => 0x995012,
                        (Token::Field, true) => 0xffbc84,
                        (Token::String, false) => 0x1b5ea5,
                        (Token::String, true) => 0x86caff,
                        (Token::Number, false) => 0x007364,
                        (Token::Number, true) => 0x6de2c7,
                        (Token::Literal, false) => 0x8247b2,
                        (Token::Literal, true) => 0xd9acff,
                    };
                    TextDecoration::new(
                        range.clone(),
                        HighlightStyle {
                            color: Some(gpui_kit::rgb(color).into()),
                            ..Default::default()
                        },
                    )
                })
                .collect();
            pane.syntax.set(colors, cx);
        }
    }
    fn select_range(&self, i: usize, range: Range<usize>, cx: &mut Context<Self>) {
        self.panes[i].text.update(cx, |s, cx| {
            s.set_selected_range_with_direction(range, true, cx)
        });
    }

    fn replace(&self, side: usize, value: String, w: &mut Window, cx: &mut Context<Self>) {
        self.panes[side].text.update(cx, |s, cx| {
            s.replace_all(value, w, cx);
            s.focus(w, cx);
        });
    }

    fn format(&mut self, side: usize, pretty: bool, w: &mut Window, cx: &mut Context<Self>) {
        let source = self.panes[side].text.read(cx).value();
        match Document::parse(&source) {
            Ok(doc) => match doc.format(pretty) {
                Ok(text) => self.replace(side, text, w, cx),
                Err(key) => self.notice = Some(key),
            },
            Err(err) => {
                self.notice = Some(err.key);
                self.select_range(side, err.offset..err.offset, cx);
            }
        }
        cx.notify();
    }
}
