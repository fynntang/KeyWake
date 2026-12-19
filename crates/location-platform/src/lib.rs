//! OS implementations for local location queries. No UI or plugin dependencies.
use keywake_locations::{Action, Kind, Provider, Shortcut};
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

#[cfg(unix)]
mod unix;
#[cfg(any(test, target_os = "linux"))]
mod xdg;
#[cfg(unix)]
use unix as native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as native;

pub mod terminal;

pub struct System;

impl Provider for System {
    fn known(&self, key: Shortcut) -> Option<PathBuf> {
        native::known(key)
    }
    fn variable(&self, name: &str) -> Option<OsString> {
        native::variable(name)
    }
    fn inspect(&self, path: &Path) -> Kind {
        native::inspect(path)
    }
    fn open(&self, path: &Path, action: Action) -> io::Result<()> {
        native::open(path, action)
    }
}
