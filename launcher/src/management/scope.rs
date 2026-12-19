use super::*;
use gpui_kit::component::input::{InputEvent, InputState};
use keywake_local::Scope;
use std::path::PathBuf;

pub(super) struct Editor {
    path: Entity<InputState>,
    message: Option<&'static str>,
}

impl Editor {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Management>) -> Self {
        let path = cx.new(|cx| InputState::new(w, cx));
        let mut active = false;
        cx.observe(&path, move |_, field, cx| {
            let state = field.read(cx);
            let editing = state.is_composing() || !state.value().is_empty();
            if active != editing {
                active = editing;
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&path, |this, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.scope.message = None;
                cx.notify();
            }
        })
        .detach();
        Self {
            path,
            message: None,
        }
    }

    pub(super) fn render(&self, app: &Launcher, cx: &Context<Management>) -> Div {
        let t = |key| text(app.lang, key);
        let mut panel = div()
            .mt(px(25.))
            .child(section(t("scope_title")))
            .child(muted().my(px(9.)).child(t("scope_hint")))
            .child(
                row()
                    .gap(px(6.))
                    .child(market::field(&self.path, t("scope_path"), cx))
                    .child(
                        market::action("include-path", t("scope_include"), true, false).on_click(
                            cx.listener(|this, _, w, cx| this.change_scope(false, None, w, cx)),
                        ),
                    )
                    .child(
                        market::action("exclude-path", t("scope_exclude"), false, false).on_click(
                            cx.listener(|this, _, w, cx| this.change_scope(true, None, w, cx)),
                        ),
                    ),
            );
        if let Some(key) = self.message {
            panel = panel.child(
                muted()
                    .mt(px(7.))
                    .text_color(rgb(if key == "scope_saved" {
                        0x087d70
                    } else {
                        0xa53c1e
                    }))
                    .child(t(key)),
            );
        }
        for (exclude, label, paths) in [
            (false, "scope_included", &app.file_scope.include),
            (true, "scope_excluded", &app.file_scope.exclude),
        ] {
            for (i, path) in paths.iter().enumerate() {
                let path = path.clone();
                let value = path.display().to_string();
                panel = panel.child(
                    row()
                        .mt(px(6.))
                        .child(muted().child(t(label)))
                        .child(
                            div()
                                .id(format!("{label}-value-{i}"))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .child(value.clone())
                                .tooltip(move |w, cx| {
                                    component::tooltip::Tooltip::new(value.clone()).build(w, cx)
                                }),
                        )
                        .child(
                            Button::new((label, i))
                                .ghost()
                                .small()
                                .label(t("market_remove"))
                                .accessibility_label(t("market_remove"))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.change_scope(exclude, Some(path.clone()), w, cx)
                                })),
                        ),
                );
            }
        }
        panel
    }
}

fn edit(
    scope: &mut Scope,
    exclude: bool,
    remove: Option<&PathBuf>,
    value: &str,
) -> Result<(), &'static str> {
    let paths = if exclude {
        &mut scope.exclude
    } else {
        &mut scope.include
    };
    if let Some(target) = remove {
        paths.retain(|p| p != target);
        return Ok(());
    }
    let path = PathBuf::from(value.trim().trim_matches('"'));
    if !path.is_absolute() {
        return Err("scope_invalid");
    }
    if paths.contains(&path) {
        return Err("scope_duplicate");
    }
    paths.push(path);
    Ok(())
}

impl Management {
    fn change_scope(
        &mut self,
        exclude: bool,
        remove: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = self.scope.path.read(cx).value();
        let result = self
            .launcher
            .update(cx, |app, cx| {
                let mut scope = app.file_scope.clone();
                edit(&mut scope, exclude, remove.as_ref(), &value)?;
                if app.set_file_scope(scope, cx) {
                    Ok(())
                } else {
                    Err("scope_failed")
                }
            })
            .unwrap_or(Err("unsaved"));
        if result.is_ok() && remove.is_none() {
            self.scope.path.update(cx, |s, cx| s.set_value("", w, cx));
        }
        self.scope.message = Some(result.err().unwrap_or("scope_saved"));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn scope_changes_preserve_other_entries() {
        let path = if cfg!(windows) {
            r"C:\my test"
        } else {
            "/my test"
        };
        let mut scope = Scope {
            include: vec![],
            exclude: vec![],
        };
        assert_eq!(
            edit(&mut scope, false, None, "relative"),
            Err("scope_invalid")
        );
        edit(&mut scope, false, None, &format!("\"{path}\"")).unwrap();
        assert_eq!(edit(&mut scope, false, None, path), Err("scope_duplicate"));
        let sub = PathBuf::from(path).join("skip");
        edit(&mut scope, true, None, sub.to_str().unwrap()).unwrap();
        edit(&mut scope, true, Some(&sub), "").unwrap();
        assert!(scope.exclude.is_empty());
        assert_eq!(scope.include, vec![PathBuf::from(path)]);
    }
}
