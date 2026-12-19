//! Interactive user presence checks. This does not release or protect encryption keys.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Canceled,
    Failed,
}

#[cfg(windows)]
mod desktop;
#[cfg(windows)]
pub use desktop::{LockMonitor, verify};

#[cfg(not(windows))]
pub fn verify(_: isize, _: &str) -> Result<(), Error> {
    Err(Error::Unavailable)
}

#[cfg(not(windows))]
pub struct LockMonitor;

#[cfg(not(windows))]
impl LockMonitor {
    pub fn new(_: isize) -> Option<Self> {
        None
    }

    pub fn take_locked(&self) -> bool {
        true
    }
}
