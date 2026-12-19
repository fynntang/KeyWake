//! The native child belongs to the foreground task, outside GPUI updates.
use crate::sites::Site;
use async_channel::Sender;
use std::path::Path;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub dark: bool,
}

pub enum Event {
    FirstOpen,
    Sync,
    Open(Site, u64),
    Loaded(Site, u64, bool),
    Timeout(Site, u64),
}

#[cfg(all(windows, not(test)))]
mod windows;
#[cfg(all(windows, not(test)))]
pub use windows::Browser;

// Tests never construct WebView2 or navigate, even with window-tests enabled.
#[cfg(any(test, not(windows)))]
pub struct Browser(Site, u64, Sender<Event>, std::cell::Cell<bool>);

#[cfg(any(test, not(windows)))]
impl Browser {
    pub fn new(_: isize, _: &Path, site: Site, token: u64, events: Sender<Event>) -> Option<Self> {
        cfg!(test).then_some(Self(site, token, events, std::cell::Cell::new(false)))
    }

    pub fn load(&self) -> bool {
        !self.3.replace(true)
    }

    pub fn show(&self, area: Option<Area>) -> bool {
        // The offline double only completes after first paint. Sogou simulates a stall.
        if area.is_some() && self.3.replace(false) && self.0 != Site::Sogou {
            return self.2.try_send(Event::Loaded(self.0, self.1, true)).is_ok();
        }
        true
    }
}
