use super::{Launcher, Management, Page, muted, row, section, text};
use gpui_kit::{
    component::{
        button::{Button, ButtonCustomVariant, ButtonVariants},
        input::{Input, InputEvent, InputState},
        switch::Switch,
    },
    prelude::*,
    *,
};
use keywake_i18n::Language;
use keywake_protocol::Appearance;
use keywake_ui::rgb;

#[derive(Clone, Copy)]
enum Change {
    Theme(Appearance),
    Language(Language),
    Fields,
}

pub(super) struct Fields {
    shortcut: Entity<InputState>,
    folder: Entity<InputState>,
}

impl Management {
    pub(super) fn open_general(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fields.is_none() {
            let Ok(values) = self.launcher.read_with(cx, |app, _| app.general.clone()) else {
                return;
            };
            let shortcut = cx.new(|cx| InputState::new(window, cx).default_value(values.shortcut));
            let folder = cx.new(|cx| {
                InputState::new(window, cx).default_value(values.data_dir.display().to_string())
            });
            for field in [&shortcut, &folder] {
                cx.subscribe_in(
                    field,
                    window,
                    |this, _, event: &InputEvent, w, cx| match event {
                        InputEvent::PressEnter { .. } => this.save(Change::Fields, w, cx),
                        InputEvent::Change => {
                            this.notice = None;
                            cx.notify();
                        }
                        _ => {}
                    },
                )
                .detach();
            }
            self.fields = Some(Fields { shortcut, folder });
        }
        self.page = Page::General;
        self.notice = None;
        cx.notify();
    }

    fn save(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        let Some(fields) = &self.fields else {
            return;
        };
        self.notice = Some(
            self.launcher
                .update(cx, |app, cx| {
                    let mut settings = app.general.clone();
                    // Changing display preferences must not commit unfinished text edits.
                    match change {
                        Change::Theme(theme) => settings.theme = theme,
                        Change::Language(language) => settings.language = language,
                        Change::Fields => {
                            settings.shortcut = fields.shortcut.read(cx).value().trim().into();
                            settings.data_dir = fields.folder.read(cx).value().trim().into();
                        }
                    }
                    if let Err(key) = app.save_general(settings, cx) {
                        return key;
                    }
                    match change {
                        Change::Theme(_) => return "theme_saved",
                        Change::Language(_) => return "language_saved",
                        Change::Fields => {}
                    }
                    fields.shortcut.update(cx, |state, cx| {
                        state.set_value(app.general.shortcut.clone(), window, cx)
                    });
                    fields.folder.update(cx, |state, cx| {
                        state.set_value(app.general.data_dir.display().to_string(), window, cx)
                    });
                    if app.general.data_dir != app.data_root {
                        "restart"
                    } else {
                        "saved"
                    }
                })
                .unwrap_or("unsaved"),
        );
        cx.notify();
    }
}

impl Fields {
    #[cfg(all(test, windows, feature = "window-tests"))]
    pub(super) fn demo(&self, w: &mut Window, cx: &mut Context<Management>) {
        self.folder
            .update(cx, |s, cx| s.set_value(r"C:\KeyWake\data", w, cx));
    }

    pub(super) fn render(&self, app: &Launcher, cx: &Context<Management>) -> Div {
        let lang = app.lang;
        let t = |key| text(lang, key);
        let setting = |title: &'static str, hint: &'static str, control: AnyElement| {
            row()
                .justify_between()
                .py(px(14.))
                .gap(px(20.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::MEDIUM).child(title))
                        .when(!hint.is_empty(), |d| {
                            d.child(muted().mt(px(4.)).child(hint))
                        }),
                )
                .child(control)
        };
        let choices = |options: [(&'static str, Change); 3]| {
            let mut group = row()
                .gap(px(2.))
                .w(px(276.))
                .p(px(3.))
                .rounded(px(9.))
                .bg(rgb(0xf0f4f6));
            for (key, change) in options {
                let selected = match change {
                    Change::Theme(v) => v == app.general.theme,
                    Change::Language(v) => v == app.general.language,
                    Change::Fields => false,
                };
                group = group.child(
                    div()
                        .id(key)
                        .role(Role::Button)
                        .aria_label(t(key))
                        .aria_selected(selected)
                        .flex_1()
                        .h(px(30.))
                        .flex()
                        .justify_center()
                        .items_center()
                        .rounded(px(7.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(rgb(0x5f7183))
                        .when(selected, |d| {
                            d.bg(rgb(0xdff3ee))
                                .text_color(rgb(0x006c60))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!selected, |d| d.hover(|s| s.bg(rgb(0xe1f1ed))))
                        .child(t(key))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if !selected {
                                this.save(change, w, cx)
                            }
                        })),
                );
            }
            group.into_any_element()
        };
        let field = |input: &Entity<InputState>, label: &'static str| {
            div()
                .w(px(276.))
                .child(Input::new(input).aria_label(label))
                .into_any_element()
        };
        div()
            .child(section(t("appearance")))
            .child(setting(
                t("theme"),
                "",
                choices([
                    ("system_theme", Change::Theme(Appearance::System)),
                    ("light", Change::Theme(Appearance::Light)),
                    ("dark", Change::Theme(Appearance::Dark)),
                ]),
            ))
            .child(setting(
                lang.text("language"),
                "",
                choices([
                    ("system_language", Change::Language(Language::System)),
                    ("zh", Change::Language(Language::Zh)),
                    ("en", Change::Language(Language::En)),
                ]),
            ))
            .child(section(t("launch_data")).mt(px(14.)))
            .child(setting(
                t("match_copy"),
                t("match_copy_hint"),
                Switch::new("match-copy")
                    .checked(app.match_copy)
                    .color(rgb(0x087d70))
                    .accessibility_label(t("match_copy"))
                    .on_change(cx.listener(|this, value: &bool, _, cx| {
                        let saved = this
                            .launcher
                            .update(cx, |app, cx| app.set_match_copy(*value, cx))
                            .unwrap_or(false);
                        this.notice = Some(if saved { "saved" } else { "unsaved" });
                        cx.notify();
                    }))
                    .into_any_element(),
            ))
            .child(setting(
                lang.text("shortcut"),
                t("shortcut_hint"),
                field(&self.shortcut, lang.text("shortcut")),
            ))
            .when(
                app.hotkey
                    .as_ref()
                    .is_none_or(|h| h.shortcut() != app.general.shortcut),
                |d| {
                    d.child(
                        muted()
                            .text_color(rgb(0xa53c1e))
                            .child(super::shortcut(app)),
                    )
                },
            )
            .child(setting(
                t("folder"),
                t("folder_hint"),
                field(&self.folder, t("folder")),
            ))
            .when(app.general.data_dir != app.data_root, |d| {
                d.child(muted().truncate().child(format!(
                    "{}   {}",
                    t("current"),
                    app.data_root.display()
                )))
            })
            .child(
                row()
                    .mt(px(12.))
                    .gap(px(24.))
                    .child(muted().flex_1().min_w_0().child(t(if app.tray.is_some() {
                        "tray"
                    } else {
                        "no_tray"
                    })))
                    .child(
                        Button::new("save-general")
                            .custom(
                                ButtonCustomVariant::new(cx)
                                    .color(rgb(0x087d70).into())
                                    .foreground(rgb(0xffffff).into())
                                    .hover(rgb(0x066f62).into())
                                    .active(rgb(0x05594d).into()),
                            )
                            .bg(rgb(0x087d70))
                            .h(px(32.))
                            .px(px(16.))
                            .accessibility_label(t("save"))
                            .label(t("save"))
                            .on_click(
                                cx.listener(|this, _, w, cx| this.save(Change::Fields, w, cx)),
                            ),
                    ),
            )
    }
}
