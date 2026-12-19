use super::DEFAULT_WIDTH;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const FILE: &str = "results.conf";
pub(super) const MIN_WIDTH: f32 = 112.;

#[cfg(not(test))]
fn directory() -> Option<PathBuf> {
    keywake_sdk::paths().map(|paths| paths.config)
}

#[cfg(test)]
fn directory() -> Option<PathBuf> {
    // A test window must never read or write the installed plugin's preferences.
    thread_local! {
        static DIR: PathBuf = {
            let run = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap();
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/window-tests")
                .join(format!(
                    "scratchpad-{}-{:?}-{}",
                    std::process::id(),
                    std::thread::current().id(),
                    run.as_nanos()
                ))
        };
    }
    Some(DIR.with(Clone::clone))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Panel {
    width: f32,
    collapsed: bool,
}

impl Panel {
    pub(super) fn load() -> Self {
        let text = directory().and_then(|dir| fs::read_to_string(dir.join(FILE)).ok());
        text.as_deref().and_then(Self::decode).unwrap_or(Self {
            width: DEFAULT_WIDTH,
            collapsed: false,
        })
    }

    fn decode(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let width = lines.next()?.strip_prefix("width=")?.parse::<f32>().ok()?;
        let collapsed = lines.next()?.strip_prefix("collapsed=")?.parse().ok()?;
        (width.is_finite() && width >= MIN_WIDTH).then_some(Self { width, collapsed })
    }

    pub(super) fn visible_width(self) -> f32 {
        if self.collapsed { 0. } else { self.width }
    }

    // Only commit a finished gesture. Widths crossed while collapsing don't
    // replace the last width chosen by the user.
    pub(super) fn finish(&mut self, width: f32) -> io::Result<()> {
        if self.visible_width() == width {
            return Ok(());
        }
        self.collapsed = width == 0.;
        if !self.collapsed {
            self.width = width;
        }
        let dir = directory().ok_or(io::ErrorKind::NotFound)?;
        self.write(&dir)
    }

    pub(super) fn reopen(&mut self) -> io::Result<()> {
        self.finish(self.width)
    }

    fn write(self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let temp = dir.join(format!("results-{}.tmp", std::process::id()));
        fs::write(
            &temp,
            format!("width={}\ncollapsed={}\n", self.width, self.collapsed),
        )?;
        fs::rename(temp, dir.join(FILE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapsed_panel_retains_previous_width_across_restarts() {
        let mut panel = Panel::load();
        panel.finish(247.5).unwrap();
        assert_eq!(Panel::load().visible_width(), 247.5);
        panel.finish(0.).unwrap();
        let mut reopened = Panel::load();
        assert_eq!(reopened.visible_width(), 0.);
        reopened.reopen().unwrap();
        assert_eq!(Panel::load().visible_width(), 247.5);
    }

    #[test]
    fn invalid_widths_and_flags_are_rejected() {
        for invalid in ["NaN", "inf", "-100", "0", "110"] {
            assert!(Panel::decode(&format!("width={invalid}\ncollapsed=false")).is_none());
        }
        assert!(Panel::decode("width=210\ncollapsed=?").is_none());
    }
}
