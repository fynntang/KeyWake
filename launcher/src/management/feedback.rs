//! No transport, browser or clipboard work until the visible preview is confirmed.
use super::*;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use keywake_catalog::Feedback;
use keywake_i18n::Messages;
use keywake_market::feedback::{Draft, send};
use std::sync::LazyLock;

fn label(lang: Lang, key: &str) -> &'static str {
    static TEXT: LazyLock<Messages> = LazyLock::new(|| {
        Messages::from_json(
            include_str!("feedback/zh.json"),
            include_str!("feedback/en.json"),
        )
        .expect("invalid feedback translations")
    });
    TEXT.get(lang, key)
}

struct Recipient {
    id: String,
    author: String,
    version: String,
    route: Feedback,
}

impl Recipient {
    fn new(plugin: &Plugin) -> Option<Self> {
        Some(Self {
            id: plugin.id.clone(),
            author: plugin.author.clone(),
            version: plugin.version.clone(),
            route: plugin.feedback.as_ref()?.normalized()?,
        })
    }

    fn url(&self) -> &str {
        self.route.endpoint.as_deref().unwrap_or(&self.route.page)
    }

    fn current(&self, app: &Launcher) -> bool {
        app.plugins.iter().any(|p| {
            p.id == self.id
                && p.author == self.author
                && p.version == self.version
                && p.feedback.as_ref() == Some(&self.route)
        })
    }
}

enum Stage {
    Edit,
    Preview(Entity<TextareaState>),
    Sending,
    Sent,
    Copied,
}

pub(super) struct Form {
    recipient: Recipient,
    title: Entity<InputState>,
    description: Entity<TextareaState>,
    steps: Entity<TextareaState>,
    draft: Draft,
    stage: Stage,
    error: Option<&'static str>,
}

impl Management {
    pub(crate) fn open_feedback(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        let recipient = self.launcher.upgrade().and_then(|app| {
            app.read(cx)
                .plugins
                .iter()
                .find(|p| p.id == id)
                .and_then(Recipient::new)
        });
        self.feedback = recipient.map(|recipient| {
            let title = cx.new(|cx| InputState::new(w, cx));
            title.update(cx, |field, cx| field.focus(w, cx));
            Form {
                draft: Draft::new(&recipient.id, &recipient.version),
                recipient,
                title,
                description: cx.new(|cx| TextareaState::new(w, cx)),
                steps: cx.new(|cx| TextareaState::new(w, cx)),
                stage: Stage::Edit,
                error: None,
            }
        });
        self.page = Page::Feedback(id);
        self.notice = None;
        cx.notify();
    }

    pub(super) fn feedback_escape(&mut self, cx: &mut Context<Self>) {
        let Page::Feedback(id) = &self.page else {
            return;
        };
        if let Some(form) = self.feedback.as_mut()
            && matches!(form.stage, Stage::Preview(_))
        {
            form.draft.cancel();
            form.stage = Stage::Edit;
        } else {
            self.feedback = None;
            self.page = Page::Plugin(id.clone());
        }
        cx.notify();
    }

    fn feedback_current(&self, cx: &App) -> bool {
        let (Page::Feedback(id), Some(form)) = (&self.page, &self.feedback) else {
            return false;
        };
        id == &form.recipient.id
            && self
                .launcher
                .upgrade()
                .is_some_and(|app| form.recipient.current(app.read(cx)))
    }

    fn preview_feedback(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.feedback.as_mut() else {
            return;
        };
        if !matches!(form.stage, Stage::Edit) {
            return;
        }
        if form.title.read(cx).is_composing()
            || form.description.read(cx).is_composing()
            || form.steps.read(cx).is_composing()
        {
            form.error = Some("composing");
        } else {
            let result = form.draft.preview(
                &form.title.read(cx).value(),
                &form.description.read(cx).value(),
                &form.steps.read(cx).value(),
            );
            match result {
                Ok(json) => {
                    let body = json.to_owned();
                    w.focus(&self.focus, cx);
                    form.stage =
                        Stage::Preview(cx.new(|cx| TextareaState::new(w, cx).default_value(body)));
                    form.error = None;
                }
                Err(key) => form.error = Some(key),
            }
        }
        cx.notify();
    }

    fn confirm_feedback(&mut self, preview: EntityId, cx: &mut Context<Self>) {
        // A stale button must not confirm a subsequent preview, even for the
        // same plugin. The body and recipient are fixed before any I/O.
        if !self.feedback_current(cx) {
            cx.notify();
            return;
        }
        let Some(form) = self.feedback.as_mut() else {
            return;
        };
        let Stage::Preview(body) = &form.stage else {
            return;
        };
        if body.entity_id() != preview || form.draft.json() != Some(body.read(cx).value().as_ref())
        {
            return;
        }
        let Some(report) = form.draft.confirm() else {
            return;
        };
        if let Some(endpoint) = form.recipient.route.endpoint.clone() {
            let token = form.title.entity_id();
            form.stage = Stage::Sending;
            cx.spawn(async move |view, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move { send(&endpoint, &report) })
                    .await;
                let _ = view.update(cx, |this, cx| {
                    if let Some(form) = this.feedback.as_mut()
                        && form.title.entity_id() == token
                    {
                        match result {
                            Ok(()) => form.stage = Stage::Sent,
                            Err(key) => {
                                form.stage = Stage::Edit;
                                form.error = Some(key);
                            }
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        } else {
            form.stage = Stage::Copied;
            cx.write_to_clipboard(ClipboardItem::new_string(report.json().to_owned()));
            cx.open_url(&form.recipient.route.page);
        }
        cx.notify();
    }

    #[cfg(all(test, windows, feature = "window-tests"))]
    pub(crate) fn test_feedback_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let form = self.feedback.as_ref().expect("configured plugin feedback");
        form.title
            .update(cx, |s, cx| s.set_value("测试报告", w, cx));
        form.description
            .update(cx, |s, cx| s.set_value("检查同名插件的反馈地址。", w, cx));
        form.steps
            .update(cx, |s, cx| s.set_value("打开插件详情，预览报告。", w, cx));
        self.preview_feedback(w, cx);
        assert!(self.feedback_current(cx));
        assert!(
            self.feedback
                .as_ref()
                .unwrap()
                .draft
                .json()
                .unwrap()
                .contains("测试报告")
        );
    }
}

// Keep every character visible even for a long hostname or URL in the
// narrowest settings window. Line breaks affect display only.
fn wrap(value: &str) -> String {
    let mut columns = 0;
    let mut output = String::new();
    for ch in value.chars() {
        let width = if ch.is_ascii() { 1 } else { 2 };
        if columns + width > 54 {
            output.push('\n');
            columns = 0;
        }
        columns += width;
        output.push(ch);
    }
    output
}

impl Management {
    pub(super) fn feedback_page(&self, app: &Launcher, cx: &Context<Self>) -> Div {
        let t = |key| label(app.lang, key);
        let Page::Feedback(id) = &self.page else {
            return div();
        };
        let button = |key: &'static str| {
            Button::new(key)
                .small()
                .h(px(32.))
                .label(t(key))
                .accessibility_label(t(key))
        };
        let back = |key| {
            button(key)
                .ghost()
                .on_click(cx.listener(|this, _, _, cx| this.feedback_escape(cx)))
        };
        let mut panel = div().min_w_0().child(
            row()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(16.))
                        .child(t("heading")),
                )
                .child(muted().flex_1().min_w_0().child(wrap(id))),
        );
        let Some(form) = &self.feedback else {
            return panel.child(muted().mt(px(15.)).child(t("unavailable")));
        };
        let to = &form.recipient;
        if &to.id != id || !to.current(app) {
            return panel.child(
                muted()
                    .mt(px(15.))
                    .text_color(rgb(0xa53c1e))
                    .child(t("changed")),
            );
        }
        let direct = to.route.endpoint.is_some();
        let domain = to
            .url()
            .trim_start_matches("https://")
            .split('/')
            .next()
            .unwrap_or_default();
        panel = panel
            .child(muted().mt(px(6.)).child(wrap(&format!(
                "{}  {}  ·  v{}",
                t("author"),
                to.author,
                to.version
            ))))
            .child(
                muted()
                    .text_color(rgb(0x006c60))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(wrap(&format!(
                        "{}  {domain}",
                        t(if direct { "endpoint" } else { "page" })
                    ))),
            )
            .child(muted().mb(px(12.)).child(wrap(to.url())));
        let actions = row().mt(px(12.)).justify_end();
        match &form.stage {
            Stage::Edit => {
                let field = |key, control: AnyElement| {
                    row()
                        .items_start()
                        .mb(px(9.))
                        .child(muted().pt(px(6.)).flex_none().w(px(106.)).child(t(key)))
                        .child(div().flex_1().min_w_0().child(control))
                };
                panel
                    .child(field(
                        "title",
                        Input::new(&form.title)
                            .aria_label(t("title"))
                            .tab_index(1)
                            .into_any_element(),
                    ))
                    .child(field(
                        "description",
                        Textarea::new(&form.description)
                            .aria_label(t("description"))
                            .tab_index(2)
                            .h(px(78.))
                            .into_any_element(),
                    ))
                    .child(field(
                        "steps",
                        Textarea::new(&form.steps)
                            .aria_label(t("steps"))
                            .tab_index(3)
                            .h(px(57.))
                            .into_any_element(),
                    ))
                    .child(muted().child(t("privacy")))
                    .when_some(form.error, |d, key| {
                        d.child(muted().mt(px(5.)).text_color(rgb(0xa53c1e)).child(t(key)))
                    })
                    .child(
                        actions.child(back("cancel")).child(
                            button("preview").primary().on_click(
                                cx.listener(|this, _, w, cx| this.preview_feedback(w, cx)),
                            ),
                        ),
                    )
            }
            Stage::Preview(body) => {
                let token = body.entity_id();
                panel
                    .child(muted().mb(px(6.)).child(t(if direct {
                        "direct_review"
                    } else {
                        "page_review"
                    })))
                    .child(
                        Textarea::new(body)
                            .readonly(true)
                            .aria_label(t("preview"))
                            .h(px(191.))
                            .text_size(px(13.))
                            .line_height(px(18.)),
                    )
                    .child(
                        actions.child(back("edit")).child(
                            button(if direct { "send" } else { "copy_open" })
                                .primary()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.confirm_feedback(token, cx)
                                })),
                        ),
                    )
            }
            Stage::Sending => panel.child(muted().child(t("sending"))),
            Stage::Sent => panel
                .child(muted().child(t("sent")))
                .child(actions.child(back("done"))),
            Stage::Copied => {
                let token = form.title.entity_id();
                panel.child(muted().child(t("copied"))).child(
                    actions
                        .child(back("done"))
                        .child(button("reopen").primary().on_click(cx.listener(
                            move |this, _, _, cx| {
                                if this.feedback_current(cx)
                                    && let Some(form) = &this.feedback
                                    && form.title.entity_id() == token
                                    && matches!(form.stage, Stage::Copied)
                                {
                                    cx.open_url(&form.recipient.route.page);
                                }
                            },
                        ))),
                )
            }
        }
    }
}
