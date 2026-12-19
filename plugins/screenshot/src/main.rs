#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod graphics;
#[cfg(any(windows, test))]
mod image;
#[cfg(windows)]
mod native;
#[cfg(any(windows, test))]
use keywake_protocol::{Command, PermissionState};

#[cfg(any(windows, test))]
#[derive(Default)]
struct Access(bool);
#[cfg(any(windows, test))]
impl Access {
    fn accept(&mut self, command: &Command) -> bool {
        match command {
            Command::Permission {
                permission,
                scope,
                state,
            } if permission == "screen.capture" && scope == "interactive" => {
                self.0 = *state == PermissionState::Allowed;
                false
            }
            Command::Activate => self.0,
            _ => false,
        }
    }
}

fn main() {
    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(keywake_protocol::HOSTED))
    {
        native::run();
    }
}

#[test]
fn activation_is_explicit_and_never_replayed() {
    let mut gate = Access::default();
    let change = |scope: &str, state| Command::Permission {
        permission: "screen.capture".into(),
        scope: scope.into(),
        state,
    };
    assert!(!gate.accept(&Command::Activate));
    assert!(!gate.accept(&change("other", PermissionState::Allowed)));
    assert!(!gate.accept(&Command::Activate));
    assert!(!gate.accept(&change("interactive", PermissionState::Allowed)));
    assert!(gate.accept(&Command::Activate));
    assert!(!gate.accept(&change("interactive", PermissionState::Denied)));
    assert!(!gate.accept(&Command::Activate));
}
