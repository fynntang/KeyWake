use crate::view::t;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Icon, Sizable,
        slider::{Slider, SliderEvent, SliderState},
    },
    prelude::*,
    *,
};
use keywake_ui::{self as ui, Control};
use std::{collections::HashMap, time::Instant};
use todo_core::{
    Item,
    timer::{MAX_MINUTES, Phase, Timer},
};

#[derive(Default)]
struct Windows(HashMap<u64, AnyWindowHandle>);
impl Global for Windows {}

gpui_kit::assets::icon_assets!(TimerIcons, [Timer, Watch, RotateCcw]);

fn timer_icon(name: IconName) -> Icon {
    match TimerIcons.load(&name.path()) {
        Ok(Some(bytes)) => Icon::default().data(&bytes),
        _ => Icon::new(name),
    }
}

pub(crate) fn open(item: Item, cx: &mut App) {
    if let Some(handle) = cx.default_global::<Windows>().0.get(&item.id).copied()
        && handle.update(cx, |_, w, _| w.activate_window()).is_ok()
    {
        return;
    }
    let mut options = ui::options(cx, t("timer_title"), 406.);
    let bounds = size(px(354.), px(406.));
    options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(None, bounds, cx)));
    options.window_min_size = Some(bounds);
    options.is_resizable = false;
    gpui_kit::open_window(options, cx, move |w, cx| {
        cx.new(|cx| Clock::new(item, w, cx))
    })
    .detach_and_log_err(cx);
}

struct Clock {
    title: String,
    caption: &'static str,
    focus: FocusHandle,
    slider: Entity<SliderState>,
    timer: Timer,
    tick: Option<Task<()>>,
    digital: bool,
}

impl Clock {
    fn new(item: Item, window: &mut Window, cx: &mut Context<Self>) -> Self {
        ui::configure_surface(window, cx);
        let id = item.id;
        cx.default_global::<Windows>()
            .0
            .insert(id, window.window_handle());
        cx.on_release(move |_, cx| {
            cx.default_global::<Windows>().0.remove(&id);
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let timer = Timer::default();
        let slider = cx.new(|_| {
            SliderState::new()
                .min(1.)
                .max(MAX_MINUTES as f32)
                .step(1.)
                .default_value(timer.minutes() as f32)
        });
        cx.subscribe(&slider, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(value) = event {
                this.timer
                    .set_minutes(value.start().round() as u32, Instant::now());
                cx.notify();
            }
        })
        .detach();
        Self {
            title: item.title,
            caption: t("timer_title"),
            focus,
            timer,
            slider,
            tick: None,
            digital: false,
        }
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.timer.toggle(now);
        self.tick = self.timer.next_tick(now).map(|mut delay| {
            cx.spawn(async move |view, cx| {
                loop {
                    cx.background_executor().timer(delay).await;
                    let Ok(Some(next)) = view.update(cx, |this, cx| {
                        cx.notify();
                        this.timer.next_tick(Instant::now())
                    }) else {
                        break;
                    };
                    delay = next;
                }
            })
        });
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.tick = None;
        self.timer.reset();
        cx.notify();
    }

    fn bar(&self, w: &Window, cx: &Context<Self>) -> Div {
        let bar = ui::bar().h(px(46.)).px(px(10.)).border_b_0().child(
            ui::drag()
                .flex_1()
                .justify_start()
                .pl(px(6.))
                .gap(px(7.))
                .child(timer_icon(IconName::Timer).with_size(px(17.)))
                .child(t("timer_title")),
        );
        #[cfg(windows)]
        let bar = bar.child(ui::control(
            Control::Pin,
            keywake_platform::is_pinned(ui::native_id(w)),
            cx.listener(|_, _, w, cx| {
                let id = ui::native_id(w);
                keywake_platform::pin(id, !keywake_platform::is_pinned(id));
                cx.notify();
            }),
        ));
        #[cfg(not(windows))]
        let _ = (w, cx);
        bar.child(ui::control(Control::Minimize, false, |_, w, _| {
            w.minimize_window()
        }))
        .child(ui::control(Control::Close, false, |_, w, _| {
            w.remove_window()
        }))
    }

    fn face(&self, now: Instant, palette: Colors) -> Div {
        let left = self.timer.seconds(now);
        let ratio = left as f32 / (self.timer.minutes() * 60) as f32;
        let mut scale = row().w_full();
        if self.digital {
            scale = scale.gap(px(3.)).items_end().children((0..40).map(|i| {
                let color = if (i as f32) < ratio * 40. {
                    palette.ink
                } else {
                    palette.track
                };
                div()
                    .flex_1()
                    .h(px(if i % 5 == 0 { 15. } else { 10. }))
                    .bg(rgb(color))
            }));
        } else {
            scale = scale.h(px(7.)).bg(rgb(palette.track)).rounded_full().child(
                div()
                    .h_full()
                    .w(relative(ratio))
                    .rounded_full()
                    .bg(rgb(palette.ink)),
            );
        }
        let state = match self.timer.phase(now) {
            Phase::Ready => "timer_ready",
            Phase::Running => "timer_running",
            Phase::Paused => "timer_paused",
            Phase::Finished => "timer_finished",
        };
        div()
            .w_full()
            .h(px(180.))
            .flex_none()
            .flex()
            .flex_col()
            .justify_between()
            .bg(rgb(palette.face))
            .rounded(px(if self.digital { 9. } else { 20. }))
            .text_color(rgb(palette.ink))
            .px(px(18.))
            .py(px(15.))
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(63.))
                    .line_height(px(70.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(self.digital, |label| {
                        label.font_family(if cfg!(windows) {
                            "Consolas"
                        } else {
                            "monospace"
                        })
                    })
                    .child(format!("{:02}:{:02}", left / 60, left % 60)),
            )
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(13.))
                    .child(t(state)),
            )
            .child(scale)
    }

    fn duration(&self, phase: Phase) -> Div {
        let locked = matches!(phase, Phase::Paused | Phase::Running);
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .w_full()
            .child(
                row()
                    .justify_between()
                    .text_size(px(13.))
                    .child(t("timer_duration"))
                    .child(t("timer_minutes").replace("{n}", &self.timer.minutes().to_string())),
            )
            .child(row().h(px(20.)).w_full().when_else(
                locked,
                |d| {
                    d.text_size(px(12.))
                        .text_color(ui::rgb(0x637385))
                        .child(t("timer_locked"))
                },
                |d| {
                    d.child(
                        Slider::new(&self.slider)
                            .horizontal()
                            .w_full()
                            .accessibility_label(t("timer_duration")),
                    )
                },
            ))
    }

    fn styles(&self, palette: Colors, cx: &Context<Self>) -> Div {
        row()
            .w_full()
            .gap(px(6.))
            .text_size(px(13.))
            .child(div().flex_1().child(t("timer_style")))
            .children(
                [(false, "timer_tomato"), (true, "timer_lcd")].map(|(digital, label)| {
                    let active = self.digital == digital;
                    row()
                        .id(label)
                        .role(Role::Button)
                        .aria_label(t(label))
                        .cursor_pointer()
                        .justify_center()
                        .gap(px(5.))
                        .w(px(96.))
                        .h(px(30.))
                        .rounded(px(9.))
                        .when(active, |d| {
                            d.bg(rgb(palette.face)).text_color(rgb(palette.ink))
                        })
                        .when(!active, |d| d.hover(|s| s.bg(ui::rgb(0xf3f5f6))))
                        .child(
                            timer_icon(if digital {
                                IconName::Watch
                            } else {
                                IconName::Timer
                            })
                            .with_size(px(15.)),
                        )
                        .child(t(label))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.digital = digital;
                            cx.notify();
                        }))
                }),
            )
    }

    fn actions(&self, phase: Phase, palette: Colors, cx: &Context<Self>) -> Div {
        let (icon, label) = match phase {
            Phase::Ready => (IconName::Play, "timer_start"),
            Phase::Running => (IconName::Pause, "timer_pause"),
            Phase::Paused => (IconName::Play, "timer_resume"),
            Phase::Finished => (IconName::Play, "timer_again"),
        };
        let button = |id: &'static str| {
            row()
                .id(id)
                .role(Role::Button)
                .aria_label(t(id))
                .justify_center()
                .h(px(40.))
                .gap(px(7.))
                .rounded(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
        };
        row()
            .gap(px(10.))
            .w_full()
            .child(
                button(label)
                    .flex_1()
                    .cursor_pointer()
                    .bg(rgb(palette.ink))
                    .text_color(rgb(palette.face))
                    .hover(|s| s.opacity(0.9))
                    .child(Icon::new(icon).with_size(px(16.)))
                    .child(t(label))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle(cx))),
            )
            .child(
                button("timer_reset")
                    .w(px(108.))
                    .bg(ui::rgb(0xf3f5f6))
                    .child(timer_icon(IconName::RotateCcw).with_size(px(15.)))
                    .child(t("timer_reset"))
                    .when_else(
                        phase == Phase::Ready,
                        |d| d.opacity(0.5),
                        |d| {
                            d.cursor_pointer()
                                .hover(|s| s.bg(ui::rgb(0xe5ebef)))
                                .on_click(cx.listener(|this, _, _, cx| this.reset(cx)))
                        },
                    ),
            )
    }
}

fn row() -> Div {
    div().flex().items_center()
}

#[derive(Clone, Copy)]
struct Colors {
    face: u32,
    ink: u32,
    track: u32,
}

impl Render for Clock {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let phase = self.timer.phase(now);
        let caption = t(if phase == Phase::Finished {
            "timer_finished"
        } else {
            "timer_title"
        });
        if self.caption != caption {
            self.caption = caption;
            w.set_window_title(caption);
        }
        let (face, ink, track) = match (self.digital, cx.theme().is_dark()) {
            (false, false) => (0xffeae3, 0xb23927, 0xf6c3b6),
            (false, true) => (0x482b2b, 0xffab97, 0x76443e),
            (true, false) => (0xd9e6bf, 0x254930, 0xadc299),
            (true, true) => (0x233932, 0xb6e697, 0x415a40),
        };
        let colors = Colors { face, ink, track };
        ui::frame()
            .bg(ui::rgb(0xffffff))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if !event.is_held && matches!(event.keystroke.key.as_str(), "space" | "enter") {
                    this.toggle(cx);
                    cx.stop_propagation();
                }
            }))
            .child(self.bar(w, cx))
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .px(px(16.))
                    .pb(px(16.))
                    .child(self.face(now, colors))
                    .child(self.duration(phase))
                    .child(self.styles(colors, cx))
                    .child(self.actions(phase, colors, cx)),
            )
    }
}
