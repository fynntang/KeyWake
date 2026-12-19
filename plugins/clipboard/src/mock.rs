//! Integration fixture for a private test desktop. Never links the native backend.
#![cfg_attr(windows, windows_subsystem = "windows")]
// Only this standalone example shadows the production identity backend.
// Even an accidental click in the isolated fixture cannot invoke Hello.
#[cfg(not(test))]
extern crate self as keywake_identity;
#[cfg(not(test))]
pub enum Error {
    Canceled,
    Failed,
    Unavailable,
}
#[cfg(not(test))]
pub fn verify(_: isize, _: &str) -> Result<(), Error> {
    Err(Error::Canceled)
}
#[cfg(not(test))]
pub struct LockMonitor;
#[cfg(not(test))]
impl LockMonitor {
    pub fn new(_: isize) -> Option<Self> {
        Some(Self)
    }
    pub fn take_locked(&self) -> bool {
        false
    }
}
#[cfg(not(test))]
mod view;
#[cfg(all(windows, not(test)))]
mod native {
    use keywake_clipboard_core::{Backend, Content, Result};
    pub struct Windows(pub isize);
    impl Backend for Windows {
        fn sequence(&self) -> Result<u32> {
            assert_ne!(self.0, 0);
            Ok(sequence())
        }
        fn read(&self) -> Result<Option<Content>> {
            Ok(Some(Content::Text(format!(
                "Synthetic clip {}",
                sequence()
            ))))
        }
        fn write(&self, _: &Content) -> Result<()> {
            panic!("no clipboard writes in tests")
        }
    }
    fn sequence() -> u32 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as u32
    }
}
#[cfg(not(test))]
fn main() {
    assert!(std::env::var_os("KEYWAKE_PRIVATE_DESKTOP").is_some());
    keywake_sdk::run_localized(
        || view::t("title"),
        |w, cx| {
            let board = view::Board::new(w, cx);
            cx.spawn(async move |view, cx| {
                let data = keywake_sdk::paths().unwrap().data;
                for (flag, enabled) in [("pause.flag", false), ("resume.flag", true)] {
                    while !data.join(flag).is_file() {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(150))
                            .await;
                    }
                    if view
                        .update(cx, |board, cx| {
                            if board.recording() != enabled {
                                board.toggle(cx);
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
            cx.spawn_in(w, async move |_, cx| {
                for _ in 0..120 {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(50))
                        .await;
                    if cx
                        .update(|w, _| unsafe {
                            windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(
                                keywake_ui::native_id(w) as _,
                            ) != 0
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
                cx.update(|w, cx| {
                    let _ = w.draw(cx);
                    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../target/window-tests");
                    std::fs::create_dir_all(&dir).unwrap();
                    w.render_to_image()
                        .unwrap()
                        .save(dir.join("consent-panel.png"))
                        .unwrap();
                })
                .unwrap();
            })
            .detach();
            board
        },
        view::Board::focus,
        view::Board::changed,
    );
}
#[cfg(test)]
fn main() {}
