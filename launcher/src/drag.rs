use super::{Launcher, ui};
use gpui_kit::{
    App, Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Window, canvas,
    component::{Icon, IconName, Sizable, input::Input},
    div,
    prelude::*,
    px,
};

const MARGIN: f32 = 12.;
const TEXT_INSET: f32 = 4.;

pub(super) struct Press {
    origin: Point<Pixels>,
    in_field: bool,
    moving: bool,
}

impl Press {
    fn can_drag(in_field: bool, empty: bool, composing: bool) -> bool {
        !in_field || (empty && !composing)
    }

    fn moved(&self, position: Point<Pixels>) -> bool {
        (position - self.origin).magnitude() > 5.
    }
}

impl Launcher {
    fn can_drag_search(&self, in_field: bool, cx: &App) -> bool {
        let search = self.search.read(cx);
        Press::can_drag(in_field, search.text().len() == 0, search.is_composing())
    }

    fn search_move(&mut self, event: &MouseMoveEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = self.search_press.as_ref() else {
            return;
        };
        if !event.dragging() || !self.can_drag_search(press.in_field, cx) {
            self.search_press = None;
        } else if press.moving || press.moved(event.position) {
            #[cfg(windows)]
            {
                let delta = event.position - press.origin;
                let scale = w.scale_factor();
                let dx = (f32::from(delta.x) * scale).round() as i32;
                let dy = (f32::from(delta.y) * scale).round() as i32;
                let id = ui::native_id(w);
                self.search_press.as_mut().unwrap().moving = true;
                cx.foreground_executor()
                    .spawn(async move {
                        keywake_platform::move_by(id, dx, dy);
                    })
                    .detach();
            }
            #[cfg(not(windows))]
            {
                self.search_press = None;
                w.start_window_move();
            }
            cx.stop_propagation();
        }
    }

    pub(super) fn search_bar(&self, cx: &Context<Self>) -> Div {
        let label = self.lang.text(if self.content.text.is_some() {
            "filter_action"
        } else {
            "search"
        });
        let weak = cx.weak_entity();
        let show_hint = self.can_drag_search(true, cx);
        let region = |in_field| {
            div()
                .h_full()
                .flex()
                .items_center()
                .capture_any_mouse_down(cx.listener(move |this, event: &MouseDownEvent, w, cx| {
                    this.search_press = None;
                    if event.button != MouseButton::Left || !this.can_drag_search(in_field, cx) {
                        return;
                    }
                    // Let a click focus the same input without starting text selection.
                    w.prevent_default();
                    cx.stop_propagation();
                    this.search.update(cx, |s, cx| s.focus(w, cx));
                    this.clicked = true;
                    cx.notify();
                    this.search_press = Some(Press {
                        origin: event.position,
                        in_field,
                        moving: false,
                    });
                }))
        };
        let on_move = cx.listener(Self::search_move);
        ui::bar()
            .relative()
            .px(px(0.))
            .gap(px(0.))
            .border_color(keywake_ui::rgb(0xf3f5f6))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.search_press = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.search_press = None),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, _| this.search_press = None))
            .child(region(false).w(px(MARGIN)).flex_none())
            .when(self.content.text.is_some(), |d| d.child(self.chip(cx)))
            .child(
                region(true)
                    .relative()
                    .flex_1()
                    .min_w_0()
                    // Paint one passive hint behind the input. Only the caret gap
                    // belongs to the hint, so typing never moves the text origin.
                    .when(show_hint, |field| {
                        field.child(
                            div()
                                .absolute()
                                .left(px(TEXT_INSET + 5.))
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .gap(px(7.))
                                .text_color(ui::rgb(0x718390))
                                .text_size(px(17.))
                                .whitespace_nowrap()
                                .child(Icon::new(IconName::Search).with_size(px(18.)))
                                .child(label),
                        )
                    })
                    .child(
                        div()
                            .w_full()
                            .when(show_hint && !self.clicked, |d| d.opacity(0.))
                            .child(
                                Input::new(&self.search)
                                    .on_paste(move |item, w, cx| {
                                        let Some(text) = item.text() else {
                                            return false;
                                        };
                                        weak.update(cx, |a, cx| {
                                            if a.content.text.is_none()
                                                && keywake_location_platform::terminal::reject_paste(a.terminal(cx).is_some(), &text)
                                            {
                                                a.status = Some("terminal_invalid");
                                                cx.notify();
                                                return true;
                                            }
                                            if !a.home_visible(cx) {
                                                return false;
                                            }
                                            a.accept_text(text, false, w, cx)
                                        })
                                        .unwrap_or(false)
                                    })
                                    .appearance(false)
                                    .aria_label(label)
                                    .px(px(TEXT_INSET))
                                    // The default 32px input reserves 8px on each side vertically.
                                    .h(px(42.))
                                    .line_height(px(26.))
                                    .text_size(px(18.)),
                            ),
                    ),
            )
            .child(region(false).w(px(MARGIN)).flex_none())
            // The first move can already be outside the bar. Observe the captured
            // pointer for this window even when it has crossed into the results.
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        w.on_mouse_event(move |event: &MouseMoveEvent, phase, w, cx| {
                            if phase.capture() {
                                on_move(event, w, cx);
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::point;

    #[test]
    fn only_empty_idle_input_can_initiate_a_move() {
        assert!(Press::can_drag(true, true, false));
        assert!(!Press::can_drag(true, false, false));
        assert!(!Press::can_drag(true, true, true));
        assert!(!Press::can_drag(true, false, true));
        assert!(Press::can_drag(false, false, true));
    }

    #[test]
    fn threshold_is_strict_and_measured_in_logical_pixels() {
        let press = Press {
            origin: point(px(50.), px(30.)),
            in_field: true,
            moving: false,
        };
        assert!(!press.moved(press.origin));
        assert!(!press.moved(point(px(47.), px(34.))));
        assert!(press.moved(point(px(46.), px(34.))));
    }
}
