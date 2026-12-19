//! One versioned JSON object per line. Drafts never go over the pipe.
pub mod preview;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, BufRead, Read, Write};

pub const VERSION: u32 = 1;
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
pub struct InitialSize {
    pub width: u32,
    pub height: u32,
}
impl InitialSize {
    pub fn logical(self, attached: bool) -> (f32, f32) {
        (
            self.width.clamp(if attached { 480 } else { 320 }, 4096) as f32,
            self.height.clamp(220, 4096) as f32,
        )
    }
}
pub const HOSTED: &str = "--keywake-v1";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// Only Allowed grants access. Unknown also covers pending user decisions.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionState {
    #[default]
    Unknown,
    Allowed,
    Denied,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    Permission {
        permission: String,
        scope: String,
        state: PermissionState,
    },
    ReloadOptions,
    Retain(bool),
    End,
    Content(String),
    Header(String),
    Submit,
    Activate,
    Layout,
    Hide,
    Suspend,
    Configure {
        theme: Appearance,
        language: keywake_i18n::Language,
    },
    Background {
        quit_if_clean: bool,
    },
    Focus,
    Minimize,
    Zoom,
    Settings,
    Feedback,
    Detach,
    DetachSized(InitialSize),
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Permission {
        permission: String,
        scope: String,
        request: bool,
    },
    OptionsChanged,
    Recording(bool),
    Parked,
    Header(String),
    HeaderFocus,
    Ready,
    Running,
    Background,
    Suspended,
    Detached,
    Closed,
    Request(Command),
}

#[derive(Serialize, Deserialize)]
struct Frame<T> {
    version: u32,
    message: T,
}

pub fn send<T: Serialize>(mut out: impl Write, message: T) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(&Frame {
        version: VERSION,
        message,
    })?;
    bytes.push(b'\n');
    out.write_all(&bytes)?;
    out.flush()
}

pub fn receive<T: DeserializeOwned>(input: &mut impl BufRead) -> io::Result<T> {
    let mut line = String::new();
    input.take(65536).read_line(&mut line)?;
    if !line.ends_with('\n') {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let frame: Frame<T> = serde_json::from_str(&line)?;
    if frame.version != VERSION {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(frame.message)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_frames_preserve_scope_and_direction() {
        for request in [false, true] {
            let event = Event::Permission {
                permission: "demo.annotate".into(),
                scope: "local".into(),
                request,
            };
            let mut bytes = Vec::new();
            send(&mut bytes, &event).unwrap();
            assert_eq!(receive::<Event>(&mut bytes.as_slice()).unwrap(), event);
            assert!(receive::<Command>(&mut bytes.as_slice()).is_err());
        }
        for state in [
            PermissionState::Unknown,
            PermissionState::Allowed,
            PermissionState::Denied,
            PermissionState::Unavailable,
        ] {
            let cmd = Command::Permission {
                permission: "demo.annotate".into(),
                scope: "local".into(),
                state,
            };
            let mut bytes = Vec::new();
            send(&mut bytes, &cmd).unwrap();
            assert_eq!(receive::<Command>(&mut bytes.as_slice()).unwrap(), cmd);
            assert!(receive::<Event>(&mut bytes.as_slice()).is_err());
        }
    }
    #[test]
    fn dimensions_respect_mode_and_limits() {
        let tiny = InitialSize {
            width: 12,
            height: 8000,
        };
        assert_eq!(tiny.logical(true), (480., 4096.));
        assert_eq!(tiny.logical(false), (320., 4096.));
    }
    #[test]
    fn messages_are_framed_and_version_checked() {
        let mut buf = Vec::new();
        send(&mut buf, Event::Request(Command::Detach)).unwrap();
        send(&mut buf, Event::Detached).unwrap();
        let mut reader = &buf[..];
        assert_eq!(
            receive::<Event>(&mut reader).unwrap(),
            Event::Request(Command::Detach)
        );
        assert_eq!(receive::<Event>(&mut reader).unwrap(), Event::Detached);
        assert!(receive::<Event>(&mut reader).is_err());
        assert!(receive::<Event>(&mut &b"{\"version\":2,\"message\":\"ready\"}\n"[..]).is_err());
    }
}
