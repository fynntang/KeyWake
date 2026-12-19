//! Platform operations only. Native handles never escape into business logic.
pub mod console;
pub mod copy_text;
pub mod hotkey;
pub mod tray;
pub use console::report;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
#[cfg(not(windows))]
mod portable;
#[cfg(not(windows))]
pub use portable::*;

pub const BAR_HEIGHT: f32 = 56.;

#[cfg(windows)]
pub mod panel;
