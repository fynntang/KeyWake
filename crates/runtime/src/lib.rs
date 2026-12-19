//! The launcher retains a command channel and reaps each child after a graceful exit.
pub mod preview;
use async_channel::Receiver;
use keywake_protocol::{Command, Event, HOSTED, receive, send};
use std::{
    io::{self, BufReader},
    path::Path,
    process::{Command as Process, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

#[derive(Clone)]
pub struct Session {
    pub pid: u32,
    commands: mpsc::Sender<Command>,
    exited: Arc<AtomicBool>,
}
pub enum WindowLaunch {
    Foreground(isize),
    OfficialPanel { hidden: bool },
}

impl Session {
    pub fn start_in(
        exe: &Path,
        launch: WindowLaunch,
        icon: &str,
        data: &Path,
        plugin_dir: &Path,
        theme: keywake_protocol::Appearance,
        lang: &str,
    ) -> io::Result<(Self, Receiver<Event>)> {
        if !plugin_dir.starts_with(data)
            || plugin_dir
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut process = Process::new(exe);
        process.env_remove("KEYWAKE_BACKGROUND_START");
        process.env_remove("KEYWAKE_OFFICIAL_PANEL");
        let owner = match launch {
            WindowLaunch::Foreground(owner) => owner,
            WindowLaunch::OfficialPanel { hidden } => {
                process.env("KEYWAKE_OFFICIAL_PANEL", "1");
                if hidden {
                    process.env("KEYWAKE_BACKGROUND_START", "1");
                }
                0
            }
        };
        let mut child = process
            .env("KEYWAKE_LANG", lang)
            .env("KEYWAKE_PLUGIN_DATA_DIR", plugin_dir)
            .env("KEYWAKE_DATA_DIR", data)
            .env(
                "KEYWAKE_THEME",
                match theme {
                    keywake_protocol::Appearance::Dark => "dark",
                    keywake_protocol::Appearance::Light => "light",
                    _ => "system",
                },
            )
            .arg(HOSTED)
            .arg(owner.to_string())
            .arg(icon)
            .current_dir(exe.parent().unwrap_or(Path::new(".")))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let pid = child.id();
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (commands, rx) = mpsc::channel();
        let (tx, events) = async_channel::bounded(16);
        let exited = Arc::new(AtomicBool::new(false));
        let done = exited.clone();
        thread::spawn(move || {
            while let Ok(message) = rx.recv() {
                if send(&mut input, &message).is_err()
                    || matches!(message, Command::Close | Command::End)
                {
                    break;
                }
            }
            drop(input);
        });
        thread::spawn(move || {
            let _ = child.wait();
            done.store(true, Ordering::Release);
        });
        thread::spawn(move || {
            while let Ok(event) = receive::<Event>(&mut output) {
                let _ = tx.send_blocking(event.clone());
                if event == Event::Closed {
                    break;
                }
            }
        });
        Ok((
            Self {
                pid,
                commands,
                exited,
            },
            events,
        ))
    }

    pub fn has_exited(&self) -> bool {
        self.exited.load(Ordering::Acquire)
    }
    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}
