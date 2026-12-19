mod shape;
use crate::{Access, graphics::*, image::Image};
use keywake_i18n::{Messages, set_language};
use keywake_protocol::{Appearance, Command, Event, receive, send};
use shape::*;
use std::{
    io,
    mem::size_of,
    ptr::{null, null_mut},
    sync::{LazyLock, mpsc},
    thread,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

const NAME: *const u16 = w!("KeyWake.Snipping");
const IPC: u32 = WM_APP + 1;
const CLOSE: u32 = WM_APP + 2;
const GREEN: u32 = 0x786509;
fn tr(key: &str) -> &'static str {
    static WORDS: LazyLock<Messages> = LazyLock::new(|| {
        Messages::from_json(
            include_str!("../locales/zh.json"),
            include_str!("../locales/en.json"),
        )
        .unwrap()
    });
    WORDS.text(key)
}
fn send_event(e: Event) {
    let _ = send(io::stdout().lock(), e);
}
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn width(r: RECT) -> i32 {
    r.right - r.left
}
fn height(r: RECT) -> i32 {
    r.bottom - r.top
}
fn inside(p: POINT, r: RECT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}
fn shifted(r: RECT, x: i32, y: i32) -> RECT {
    rect(r.left + x, r.top + y, width(r), height(r))
}
fn cursor() -> Option<POINT> {
    let mut p = POINT::default();
    (unsafe { GetCursorPos(&mut p) } != 0).then_some(p)
}
fn monitor(p: POINT) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut info) } != 0)
        .then_some(info.rcMonitor)
}
fn fit(w: i32, h: i32, max_w: i32, max_h: i32) -> (i32, i32) {
    let s = (max_w as f64 / w as f64)
        .min(max_h as f64 / h as f64)
        .min(1.);
    (
        ((w as f64 * s) as i32).max(1),
        ((h as f64 * s) as i32).max(1),
    )
}
fn preview_space(screen: RECT, selection: RECT, w: i32, h: i32) -> Option<RECT> {
    let x = (selection.left).clamp(screen.left, (screen.right - w).max(screen.left));
    let y = (selection.top).clamp(screen.top, (screen.bottom - h).max(screen.top));
    [
        rect(selection.right + 12, y, w, h),
        rect(selection.left - w - 12, y, w, h),
        rect(x, selection.bottom + 12, w, h),
        rect(x, selection.top - h - 12, w, h),
    ]
    .into_iter()
    .find(|r| {
        r.left >= screen.left
            && r.top >= screen.top
            && r.right <= screen.right
            && r.bottom <= screen.bottom
    })
}

struct Panel {
    hwnd: HWND,
    bounds: RECT,
    image: Image,
    selection: Option<RECT>,
    drag: Option<POINT>,
    shade: Option<Image>,
    mode: Mode,
    adjust: Option<Adjust>,
    points: Vec<POINT>,
    shape: Option<Shape>,
    stroke: Vec<u8>,
    travel: u32,
    hover: POINT,
    scroll: Option<RECT>,
    note: &'static str,
    unit: i32,
    pin: bool,
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

impl Panel {
    fn create(bounds: RECT, image: Image, pin: bool, layered: bool) -> Option<Self> {
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | if layered { WS_EX_LAYERED } else { 0 },
                NAME,
                w!("KeyWake"),
                WS_POPUP,
                bounds.left,
                bounds.top,
                width(bounds),
                height(bounds),
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let unit = (GetDpiForWindow(hwnd) as i32 / 3)
                .max(32)
                .min((width(bounds) / 12).max(1));
            let panel = Self {
                hwnd,
                bounds,
                shade: (!pin).then(|| Image {
                    w: image.w,
                    pixels: image.pixels.iter().map(|p| (p >> 1) & 0x7f7f7f).collect(),
                }),
                mode: Mode::Box,
                adjust: None,
                shape: None,
                stroke: vec![],
                travel: 0,
                points: vec![],
                hover: POINT::default(),
                image,
                selection: None,
                drag: None,
                scroll: None,
                note: "",
                unit,
                pin,
            };
            if layered && !install_layer(hwnd, bounds, &panel.image) {
                return None;
            }
            ShowWindow(hwnd, if pin { SW_SHOWNOACTIVATE } else { SW_SHOW });
            if !pin {
                SetForegroundWindow(hwnd);
                SetTimer(hwnd, 1, 200, None);
            }
            panel.refresh();
            Some(panel)
        }
    }
    fn refresh(&self) {
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
    fn local(&self, p: POINT) -> POINT {
        POINT {
            x: p.x - self.bounds.left,
            y: p.y - self.bounds.top,
        }
    }
    fn tools(&self) -> Vec<(&'static str, RECT)> {
        let u = self.unit;
        let w = width(self.bounds);
        let h = height(self.bounds);
        if self.scroll.is_some() {
            return ["copy", "pin", "cancel"]
                .into_iter()
                .enumerate()
                .map(|(i, key)| (key, rect(i as i32 * w / 3, h - u, w / 3, u)))
                .collect();
        }
        if self.drag.is_some() || (!self.points.is_empty() && self.selection.is_none()) {
            return vec![];
        }
        let Some(r) = self.selection else {
            return ["box", "freehand", "polygon"]
                .into_iter()
                .enumerate()
                .map(|(i, key)| {
                    (
                        key,
                        rect((w - 9 * u) / 2 + i as i32 * 3 * u, u + 6, 3 * u, u),
                    )
                })
                .collect();
        };
        let keys: &[&str] = if self.mode == Mode::Box {
            &["copy", "pin", "scroll", "cancel"]
        } else {
            &["copy", "pin", "cancel"]
        };
        let total = keys.len() as i32 * 3 * u;
        let x = (r.right - total).clamp(0, w - total);
        let y = if r.bottom + u + 9 <= h {
            r.bottom + 9
        } else if r.top >= u + 9 {
            r.top - u - 9
        } else {
            h - u - 9
        };
        keys.iter()
            .enumerate()
            .map(|(i, &key)| (key, rect(x + i as i32 * 3 * u, y, 3 * u, u)))
            .collect()
    }
    fn paint(&mut self, dark: bool) {
        let mut ps = PAINTSTRUCT::default();
        let dc = unsafe { BeginPaint(self.hwnd, &mut ps) };
        if !self.pin
            || unsafe { GetWindowLongW(self.hwnd, GWL_EXSTYLE) } as u32 & WS_EX_LAYERED == 0
        {
            self.render(dc, dark);
        }
        unsafe {
            EndPaint(self.hwnd, &ps);
        }
    }
    fn render(&mut self, dc: HDC, dark: bool) {
        let u = self.unit;
        let (w, h) = (width(self.bounds), height(self.bounds));
        let area = rect(0, 0, w, h);
        let (bg, fg) = if dark {
            (0x30271f, 0xffffff)
        } else {
            (0xfbfaf8, 0x30271f)
        };
        let font = unsafe {
            CreateFontW(
                -u * 4 / 9,
                0,
                0,
                0,
                500,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                w!("Microsoft YaHei UI"),
            )
        };
        let old = unsafe { SelectObject(dc, font) };
        if self.scroll.is_some() {
            fill(dc, area, bg);
            let (iw, ih) = fit(
                self.image.w as i32,
                self.image.h() as i32,
                w - 8,
                h - 2 * u - 8,
            );
            draw(dc, &self.image, rect((w - iw) / 2, (h - ih) / 2, iw, ih));
        } else if self.pin {
            draw(dc, &self.image, area);
        } else {
            self.draw_selection(dc, area);
        }
        if !self.pin {
            if !self.note.is_empty() || self.selection.is_none() {
                let pill = rect(0, 0, w, u);
                fill(dc, pill, bg);
                label(
                    dc,
                    pill,
                    tr(if self.note.is_empty() {
                        match self.mode {
                            Mode::Box => "select",
                            Mode::Freehand => "draw",
                            Mode::Polygon => "vertices",
                        }
                    } else {
                        self.note
                    }),
                    fg,
                );
            }
            for (key, r) in self.tools() {
                fill(
                    dc,
                    r,
                    if key == "copy" || key == self.mode.key() {
                        GREEN
                    } else {
                        bg
                    },
                );
                label(
                    dc,
                    r,
                    tr(key),
                    if key == "copy" || key == self.mode.key() {
                        0xffffff
                    } else {
                        fg
                    },
                );
            }
        }
        unsafe {
            SelectObject(dc, old);
            DeleteObject(font);
        }
    }
    fn result(&self) -> Option<Image> {
        if self.scroll.is_some() {
            return Some(self.image.clone());
        }
        let r = self.selection.unwrap();
        if self.mode != Mode::Box {
            return Some(self.shape.as_ref()?.crop(&self.image));
        }
        Some(
            self.image
                .crop(r.left as _, r.top as _, width(r) as _, height(r) as _),
        )
    }
    fn start_scroll(&mut self) {
        let r = self.selection.unwrap();
        if self.mode != Mode::Box {
            return;
        }
        if height(r) < 48 {
            self.note = "small";
            return;
        }
        let area = shifted(r, self.bounds.left, self.bounds.top);
        let Some(bounds) = preview_space(self.bounds, area, 11 * self.unit, 8 * self.unit) else {
            self.note = "space";
            return;
        };
        if unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                bounds.left,
                bounds.top,
                width(bounds),
                height(bounds),
                0,
            )
        } == 0
        {
            self.note = "failed";
            return;
        }
        self.image = self.result().expect("rectangle");
        self.shade = None;
        self.scroll = Some(area);
        self.bounds = bounds;
        self.note = "active";
    }
    fn sample(&mut self) {
        if self.note != "active" {
            return;
        }
        let Some(area) = self.scroll else {
            return;
        };
        if !cursor().is_some_and(|p| inside(p, area)) {
            return;
        }
        let result = grab(area)
            .ok_or("failed")
            .and_then(|shot| self.image.append(&shot));
        match result {
            Ok(false) => return,
            Ok(true) => {}
            Err(key) => self.note = key,
        }
        self.refresh();
    }
}
fn begin() -> Option<Panel> {
    let r = monitor(cursor()?)?;
    Panel::create(r, grab(r)?, false, false)
}
fn act(panel: &mut Panel, what: &str, pins: &mut Vec<Panel>) -> bool {
    match what {
        "box" => panel.choose(Mode::Box),
        "freehand" => panel.choose(Mode::Freehand),
        "polygon" => panel.choose(Mode::Polygon),
        "scroll" => panel.start_scroll(),
        "copy" => {
            if panel
                .result()
                .is_some_and(|image| copy(panel.hwnd, &image, panel.mode != Mode::Box))
            {
                return true;
            } else {
                panel.note = "busy";
            }
        }
        "pin" => {
            let Some(image) = panel.result() else {
                panel.note = "failed";
                panel.refresh();
                return false;
            };
            let area = panel.scroll.unwrap_or_else(|| {
                shifted(
                    panel.selection.unwrap(),
                    panel.bounds.left,
                    panel.bounds.top,
                )
            });
            let Some(screen) = monitor(POINT {
                x: area.left,
                y: area.top,
            }) else {
                return false;
            };
            let (w, h) = fit(
                image.w as i32,
                image.h() as i32,
                width(screen),
                height(screen),
            );
            let r = rect(
                area.left.min(screen.right - w),
                area.top.min(screen.bottom - h),
                w,
                h,
            );
            if let Some(pin) = Panel::create(r, image, true, panel.mode != Mode::Box) {
                pins.push(pin);
                return true;
            }
            panel.note = "failed";
        }
        _ => return true,
    }
    panel.refresh();
    false
}

fn mouse(panel: &mut Panel, msg: &MSG, pins: &mut Vec<Panel>) -> bool {
    let mut p = panel.local(msg.pt);
    let (w, h) = (width(panel.bounds), height(panel.bounds));
    p.x = p.x.clamp(0, w);
    p.y = p.y.clamp(0, h);
    panel.hover = p;
    match msg.message {
        WM_LBUTTONDOWN => {
            if let Some((what, _)) = panel.tools().into_iter().find(|(_, r)| inside(p, *r)) {
                return act(panel, what, pins);
            }
            if panel.scroll.is_some() {
                return false;
            }
            panel.note = "";
            if panel.mode != Mode::Box && panel.selection.is_some() {
                panel.choose(panel.mode);
            }
            match panel.mode {
                Mode::Polygon => {
                    let hit_radius = (panel.unit / 4).max(8);
                    if panel.points.len() >= 3
                        && (panel.points[0].x - p.x).abs() <= hit_radius
                        && (panel.points[0].y - p.y).abs() <= hit_radius
                    {
                        panel.finish_shape();
                    } else {
                        panel.add_vertex(p);
                        panel.refresh();
                    }
                    return false;
                }
                Mode::Box => {
                    panel.adjust = panel
                        .selection
                        .and_then(|r| Adjust::hit(r, p, (panel.unit / 5).max(5)));
                    if panel.adjust.is_none() {
                        panel.selection = None;
                    }
                }
                Mode::Freehand => panel.add_vertex(p),
            }
            panel.drag = Some(p);
            unsafe {
                SetCapture(panel.hwnd);
            }
            panel.refresh();
        }
        WM_MOUSEMOVE | WM_LBUTTONUP => {
            if let Some(start) = panel.drag {
                if panel.mode == Mode::Freehand {
                    panel.add_vertex(p);
                    if msg.message == WM_LBUTTONUP {
                        panel.finish_shape();
                    }
                } else if let Some(adjust) = panel.adjust {
                    panel.selection = Some(adjust.moved(p.x - start.x, p.y - start.y, w, h));
                } else {
                    let (width, height) = ((start.x - p.x).abs(), (start.y - p.y).abs());
                    panel.selection = (width >= 3 && height >= 3).then_some(rect(
                        start.x.min(p.x),
                        start.y.min(p.y),
                        width,
                        height,
                    ));
                }
                panel.refresh();
            } else if panel.mode == Mode::Polygon
                && panel.selection.is_none()
                && !panel.points.is_empty()
            {
                panel.refresh();
            }
            if msg.message == WM_LBUTTONUP {
                panel.drag = None;
                panel.adjust = None;
                unsafe {
                    ReleaseCapture();
                }
            }
        }
        _ => {}
    }
    false
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_CLOSE {
            PostMessageW(hwnd, CLOSE, 0, 0);
            return 0;
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

fn register() -> bool {
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: NAME,
            hCursor: LoadCursorW(null_mut(), IDC_CROSS),
            ..Default::default()
        };
        RegisterClassW(&class) != 0
    }
}
fn canceled(msg: &MSG) -> bool {
    matches!(msg.message, CLOSE | WM_RBUTTONDOWN)
        || msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize
}
pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if !register() {
            return;
        }
        let mut msg = MSG::default();
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        let tid = GetCurrentThreadId();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut input = io::stdin().lock();
            loop {
                let command = receive::<Command>(&mut input).unwrap_or(Command::End);
                let done = matches!(command, Command::End | Command::Close);
                if tx.send(command).is_err() || PostThreadMessageW(tid, IPC, 0, 0) == 0 || done {
                    break;
                }
            }
        });
        let mut access = Access::default();
        let mut overlay: Option<Panel> = None;
        let mut pins = Vec::<Panel>::new();
        let mut dark = false;
        send_event(Event::Detached);
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == IPC {
                while let Ok(cmd) = rx.try_recv() {
                    if access.accept(&cmd) {
                        if overlay.take().is_some() {
                            ReleaseCapture();
                        }
                        overlay = begin();
                        if overlay.is_none() {
                            let words: Vec<_> = tr("failed").encode_utf16().chain([0]).collect();
                            MessageBoxW(
                                null_mut(),
                                words.as_ptr(),
                                w!("KeyWake"),
                                MB_OK | MB_ICONERROR,
                            );
                            send_event(Event::Parked);
                        } else {
                            send_event(Event::Detached);
                        }
                    }
                    match cmd {
                        Command::End | Command::Close => {
                            send_event(Event::Closed);
                            return;
                        }
                        Command::Configure { theme, language } => {
                            set_language(language);
                            dark = theme == Appearance::Dark;
                            if let Some(panel) = &overlay {
                                panel.refresh();
                            }
                        }
                        Command::Hide
                        | Command::Suspend
                        | Command::Background { .. }
                        | Command::Permission { .. }
                            if !access.0 || !matches!(cmd, Command::Permission { .. }) =>
                        {
                            if !access.0 {
                                pins.clear();
                            }
                            if overlay.take().is_some() {
                                send_event(Event::Parked);
                            }
                        }
                        _ => {}
                    }
                }
                continue;
            }
            let close = canceled(&msg);
            if let Some(i) = pins.iter().position(|pin| pin.hwnd == msg.hwnd) {
                let panel = &mut pins[i];
                if close {
                    pins.remove(i);
                    continue;
                }
                match msg.message {
                    WM_PAINT => {
                        panel.paint(dark);
                        continue;
                    }
                    WM_LBUTTONDOWN => {
                        panel.drag = Some(panel.local(msg.pt));
                        SetCapture(panel.hwnd);
                    }
                    WM_MOUSEMOVE => {
                        if let Some(offset) = panel.drag {
                            let r = &mut panel.bounds;
                            *r = rect(
                                msg.pt.x - offset.x,
                                msg.pt.y - offset.y,
                                width(*r),
                                height(*r),
                            );
                            SetWindowPos(
                                panel.hwnd,
                                HWND_TOPMOST,
                                r.left,
                                r.top,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOACTIVATE,
                            );
                        }
                    }
                    WM_LBUTTONUP => {
                        panel.drag = None;
                        ReleaseCapture();
                    }
                    _ => {}
                }
            } else if let Some(panel) = overlay.as_mut().filter(|p| p.hwnd == msg.hwnd) {
                let done = close
                    || match msg.message {
                        WM_PAINT => {
                            panel.paint(dark);
                            continue;
                        }
                        WM_TIMER => {
                            if GetForegroundWindow() != panel.hwnd {
                                if panel.scroll.is_some() {
                                    if panel.note == "active" {
                                        panel.note = "stopped";
                                        panel.refresh();
                                    }
                                    false
                                } else {
                                    true
                                }
                            } else {
                                panel.sample();
                                false
                            }
                        }
                        _ => mouse(panel, &msg, &mut pins),
                    };
                if done {
                    overlay = None;
                    send_event(Event::Parked);
                    continue;
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[test]
fn preview_never_intersects_capture_on_negative_monitor() {
    let screen = rect(-1920, 0, 1920, 1080);
    let area = rect(-1800, 150, 1000, 800);
    let preview = preview_space(screen, area, 360, 260).unwrap();
    assert!(preview.left > area.right && preview.right <= 0);
    assert!(preview_space(screen, screen, 360, 260).is_none());
}

#[cfg(test)]
mod tests;
