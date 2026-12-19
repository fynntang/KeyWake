use super::*;

fn row() -> Div {
    div().flex().items_center().gap(px(5.))
}

fn text(key: &'static str) -> Button {
    Button::new(key)
        .small()
        .ghost()
        .label(t(key))
        .accessibility_label(t(key))
}

fn arrow(key: &'static str, name: IconName) -> Button {
    Button::new(key)
        .small()
        .ghost()
        .icon(name)
        .tooltip(t(key))
        .accessibility_label(t(key))
}

fn muted() -> Div {
    div().text_size(px(12.)).text_color(rgb(0x637385))
}

impl Editor {
    pub(super) fn sample(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.operation = "filter";
        self.replace(
            0,
            Document::parse(r#"{"teams":[{"name":"Lin","score":18},{"name":"Alex","score":21}]}"#)
                .unwrap()
                .format(true)
                .unwrap(),
            w,
            cx,
        );
        self.path
            .update(cx, |s, cx| s.set_value("$.teams[*].name", w, cx));
        self.run("filter", w, cx);
    }

    pub(super) fn edit(&mut self, action: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.notice = None;
        match action {
            "open" => self.open(w, cx),
            "sample" if self.panes[0].text.read(cx).text().len() == 0 => self.sample(w, cx),
            "pretty" | "compact" => self.format(0, action == "pretty", w, cx),
            "fold" | "unfold" => self.panes[0].text.update(cx, |s, cx| {
                if action == "unfold" {
                    s.unfold_all(cx);
                } else if s.fold_candidates().is_empty() {
                    self.notice = Some("no_fold");
                } else {
                    s.fold_all(cx);
                }
            }),
            _ => {}
        }
        cx.notify();
    }

    fn result_controls(&self, narrow: bool, cx: &Context<Self>) -> Div {
        row()
            .flex_none()
            .h(px(34.))
            .w_full()
            .px(px(6.))
            .bg(rgb(0xf7f9fa))
            .border_b_1()
            .border_color(rgb(0xe5ebef))
            .child(muted().min_w_0().flex_1().truncate().child(t("result")))
            .when(!self.busy && !self.view.output.is_empty(), |d| {
                d.when_some(self.view.first.clone(), |d, range| {
                    d.child(arrow("locate", IconName::Search).on_click(cx.listener(
                        move |this, _, w, cx| {
                            this.focus(w, cx);
                            this.select_range(0, range.clone(), cx);
                        },
                    )))
                })
                .child(
                    (if narrow {
                        arrow("copy", IconName::Copy)
                    } else {
                        text("copy")
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(this.view.output.clone()));
                        this.notice = Some("copied");
                        cx.notify();
                    })),
                )
                .child(
                    (if narrow {
                        arrow("use_output", IconName::ChevronLeft)
                    } else {
                        text("use_output")
                    })
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.replace(0, this.view.output.clone(), w, cx);
                    })),
                )
            })
            .child(
                arrow("collapse", IconName::ChevronRight)
                    .on_click(cx.listener(|this, _, w, cx| this.collapse(w, cx))),
            )
    }

    fn panel(&self, i: usize, narrow: bool, cx: &Context<Self>) -> Stateful<Div> {
        let read_only = i == 1;
        let title = if read_only { "result" } else { "source" };
        let code = Code::new(&self.panes[i].text)
            .appearance(false)
            .bordered(false)
            .readonly(read_only)
            .h(relative(1.))
            .aria_label(t(title))
            .font_family(if cfg!(windows) {
                "Consolas"
            } else {
                "monospace"
            })
            .text_size(px(14.))
            .line_height(px(22.))
            .text_color(rgb(0x223142));
        let mut panel = div()
            .id(("json-pane", i))
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .when(i == 0 && self.show_result, |d| {
                d.border_r_1().border_color(rgb(0xe5ebef))
            })
            .when(read_only, |d| d.child(self.result_controls(narrow, cx)))
            .child(div().flex_1().min_h_0().pt(px(5.)).child(code));
        if !self.busy
            && i == 0
            && let Some(error) = self.view.error
        {
            let loc = t("position")
                .replace("{line}", &error.line.to_string())
                .replace("{col}", &error.column.to_string());
            let label = format!("{loc}  ·  {}", t(error.key));
            let problem = div()
                .id(("problem", i))
                .relative()
                .w_full()
                .px(px(9.))
                .py(px(4.))
                .role(Role::Button)
                .aria_label(label.clone())
                .text_size(px(12.))
                .text_color(rgb(0xa63230))
                .bg(ui::rgba(0xe8545a12))
                .cursor_pointer()
                .child(div().truncate().child(label.clone()))
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.select_range(i, error.offset..error.offset, cx);
                    this.panes[i].text.update(cx, |s, cx| s.focus(w, cx));
                }));
            panel = panel.child(ui::with_hint(problem, label));
        }
        panel
    }

    fn query_bar(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let weak = cx.weak_entity();
        let operation = self.operation;
        let empty = self.panes[0].text.read(cx).text().len() == 0;
        let mut actions = vec!["pretty", "compact", "fold", "unfold", "open"];
        if empty {
            actions.push("sample");
        }
        let secondary = actions.split_off(if narrow { 1 } else { 5 });
        let has_more = !secondary.is_empty();
        let target = weak.clone();
        let more = arrow("more", IconName::Ellipsis).dropdown_menu(move |mut menu, _, _| {
            for &key in &secondary {
                let target = target.clone();
                menu = menu.item(PopupMenuItem::new(t(key)).on_click(move |_, w, cx| {
                    let _ = target.update(cx, |this, cx| this.edit(key, w, cx));
                }));
            }
            menu
        });
        let menu = Button::new("operation")
            .small()
            .label(t(if narrow && operation != "filter" {
                "convert"
            } else {
                operation
            }))
            .tooltip(t(operation))
            .icon(IconName::ChevronDown)
            .dropdown_menu(move |mut menu, _, _| {
                for op in [
                    "filter",
                    "jsonc",
                    "min_escape",
                    "to_go",
                    "to_java",
                    "from_url",
                    "from_xml",
                    "from_yaml",
                    "escape",
                    "unescape",
                    "to_xml",
                    "to_ts",
                    "yaml_clean",
                    "toml",
                    "ini",
                    "code",
                    "plain",
                ] {
                    let weak = weak.clone();
                    menu = menu.item(PopupMenuItem::new(t(op)).checked(operation == op).on_click(
                        move |_, w, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.run(op, w, cx);
                            });
                        },
                    ));
                }
                menu
            });
        row()
            .h(px(41.))
            .w_full()
            .px(px(9.))
            .children(actions.into_iter().map(|key| {
                text(key).on_click(cx.listener(move |this, _, w, cx| this.edit(key, w, cx)))
            }))
            .when(has_more, |d| d.child(more))
            .child(
                div()
                    .flex_none()
                    .h(px(17.))
                    .w(px(1.))
                    .mx(px(3.))
                    .bg(rgb(0xe5ebef)),
            )
            .child(menu)
            .when(operation == "filter", |bar| {
                let target = cx.weak_entity();
                bar.child(
                    Button::new("examples")
                        .small()
                        .ghost()
                        .tooltip(t("examples"))
                        .when(!narrow, |b| b.label(t("examples")))
                        .icon(IconName::ChevronDown)
                        .dropdown_menu(move |mut menu, _, _| {
                            for expr in [
                                "$",
                                "$.teams[0]",
                                "$.teams[*].name",
                                "$.users[*].name",
                                r#"$["a.b"]"#,
                            ] {
                                let target = target.clone();
                                menu = menu.item(PopupMenuItem::new(expr).on_click(
                                    move |_, w, cx| {
                                        let _ = target.update(cx, |this, cx| {
                                            this.path.update(cx, |s, cx| s.set_value(expr, w, cx));
                                            this.run("filter", w, cx);
                                        });
                                    },
                                ));
                            }
                            menu
                        }),
                )
            })
            .child(div().flex_1().min_w_0().when_else(
                operation == "filter",
                |d| d.child(Input::new(&self.path).small().cleanable(true)),
                |d| {
                    d.child(muted().truncate().child(t(if narrow {
                        operation
                    } else {
                        "input_only"
                    })))
                },
            ))
            .when(operation != "plain", |d| {
                d.child(
                    (if self.show_result {
                        arrow("run", IconName::RefreshCw)
                    } else {
                        text("show_result")
                    })
                    .on_click(cx.listener(|this, _, w, cx| this.run(this.operation, w, cx))),
                )
            })
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if event.is_held
            || self.panes[..1]
                .iter()
                .any(|p| p.text.read(cx).is_composing())
            || self.path.read(cx).is_composing()
        {
            return;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let main = Modifiers::secondary_key(cx);
        if mods == main && key == "enter" {
            self.run(self.operation, w, cx);
        } else if mods.shift && (mods.platform || mods.control) && matches!(key, "f" | "m") {
            self.format(0, key == "f", w, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }
}

impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = f32::from(w.viewport_size().width) < 840.;
        let message = self
            .notice
            .or(if !self.busy { self.view.problem } else { None });
        ui::frame()
            .flex_1()
            .min_h_0()
            .bg(rgb(0xffffff))
            .capture_key_down(cx.listener(Self::key))
            .when_some(self.incoming.as_ref(), |d, (value, _)| {
                d.child(
                    row()
                        .flex_none()
                        .px(px(10.))
                        .h(px(36.))
                        .bg(rgb(0xe8f6f2))
                        .child(muted().flex_1().min_w_0().truncate().child(format!(
                                "{} {}",
                                t("incoming"),
                                value
                                    .chars()
                                    .take(80)
                                    .collect::<String>()
                                    .replace(['\r', '\n'], " ")
                            )))
                        .child(
                            text("import_left")
                                .on_click(cx.listener(|this, _, w, cx| this.import(w, cx))),
                        )
                        .child(
                            text("dismiss_import").on_click(cx.listener(|this, _, _, cx| {
                                this.incoming = None;
                                cx.notify()
                            })),
                        ),
                )
            })
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.panel(0, narrow, cx))
                    .when(self.show_result, |d| d.child(self.panel(1, narrow, cx))),
            )
            .when_some(message, |d, key| {
                d.child(
                    muted()
                        .px(px(11.))
                        .py(px(3.))
                        .text_color(rgb(if key == "copied" { 0x007263 } else { 0xa63230 }))
                        .child(t(key)),
                )
            })
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(0xe5ebef))
                    .child(self.query_bar(narrow, cx)),
            )
    }
}
