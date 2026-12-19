use super::*;
use keywake_locations::Action;
use std::io::{Cursor, Read};

fn suffix(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

fn image_type(path: &Path) -> bool {
    matches!(
        suffix(path).as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp"
    )
}

#[derive(Debug, PartialEq)]
enum Operation {
    Folder,
    Edit,
    Reveal,
    Document,
}

fn operation(hit: &Hit, reveal: bool) -> Operation {
    if reveal {
        return Operation::Reveal;
    }
    if hit.dir {
        return Operation::Folder;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if hit
            .path
            .metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
        {
            return Operation::Reveal;
        }
    }
    if keywake_locations::editable(&hit.path) {
        Operation::Edit
    } else if image_type(&hit.path)
        || matches!(
            suffix(&hit.path).as_str(),
            "pdf"
                | "docx"
                | "xlsx"
                | "pptx"
                | "odt"
                | "ods"
                | "mp3"
                | "mp4"
                | "wav"
                | "flac"
                | "mov"
        )
    {
        Operation::Document
    } else {
        Operation::Reveal
    }
}

impl Hit {
    fn valid(&self) -> bool {
        local(&self.path) == Some(if self.dir { Kind::Folder } else { Kind::File })
    }

    pub fn open(&self, reveal: bool) -> bool {
        if !self.valid() {
            return false;
        }
        match operation(self, reveal) {
            Operation::Reveal if self.dir => self
                .path
                .parent()
                .is_some_and(|parent| System.open(parent, Action::Folder).is_ok()),
            Operation::Reveal => System.open(&self.path, Action::Reveal).is_ok(),
            Operation::Folder => System.open(&self.path, Action::Folder).is_ok(),
            Operation::Edit => System.open(&self.path, Action::Edit).is_ok(),
            Operation::Document => document(&self.path),
        }
    }

    pub fn preview(&self) -> Preview {
        self.read_preview()
            .unwrap_or_else(|| Preview::Info("—".into()))
    }

    fn read_preview(&self) -> Option<Preview> {
        if !self.valid() {
            return None;
        }
        if self.dir {
            let items: Vec<_> = std::fs::read_dir(&self.path)
                .ok()?
                .take(64)
                .flatten()
                .filter(|entry| entry.metadata().is_ok_and(|m| safe_metadata(&m)))
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            return Some(Preview::Text(if items.is_empty() {
                "—".into()
            } else {
                items.join("\n")
            }));
        }
        let size = self.path.metadata().ok()?.len();
        let info = || Preview::Info(format!("{size} B"));
        if image_type(&self.path) && size <= 16 * 1024 * 1024 {
            return Some(preview_image(&self.path).unwrap_or_else(info));
        }
        if keywake_locations::editable(&self.path)
            || matches!(
                suffix(&self.path).as_str(),
                "html"
                    | "ts"
                    | "js"
                    | "py"
                    | "c"
                    | "cpp"
                    | "h"
                    | "java"
                    | "go"
                    | "sql"
                    | "srt"
                    | "tsv"
            )
        {
            let mut bytes = Vec::new();
            read_only(&self.path)?
                .take(16 * 1024)
                .read_to_end(&mut bytes)
                .ok()?;
            if !bytes.contains(&0) {
                let mut text = String::from_utf8_lossy(&bytes).into_owned();
                if size > bytes.len() as u64 {
                    text.push('…')
                }
                return Some(Preview::Text(text));
            }
        }
        Some(info())
    }
}

fn read_only(path: &Path) -> Option<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use ::windows::Win32::Storage::FileSystem::*;
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL).0);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path).ok()?;
    let meta = file.metadata().ok()?;
    (safe_metadata(&meta) && meta.is_file()).then_some(file)
}

fn preview_image(path: &Path) -> Option<Preview> {
    let mut bytes = Vec::new();
    read_only(path)?
        .take(16 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format()?,
        image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::WebP
            | image::ImageFormat::Gif
    ) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let mut png = Cursor::new(Vec::new());
    image
        .thumbnail(720, 480)
        .write_to(&mut png, image::ImageFormat::Png)
        .ok()?;
    Some(Preview::Image(png.into_inner()))
}

#[cfg(windows)]
fn document(path: &Path) -> bool {
    use ::windows::{
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        core::{HSTRING, w},
    };
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(path.as_os_str()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    result.0 as isize > 32
}

#[cfg(unix)]
fn document(path: &Path) -> bool {
    let program = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "/usr/bin/xdg-open"
    };
    let Ok(mut child) = std::process::Command::new(program)
        .env_remove("BROWSER")
        .arg(path)
        .spawn()
    else {
        return false;
    };
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    true
}

#[test]
fn programs_and_unknown_types_are_revealed_only() {
    for name in [
        "bad.exe",
        "bad.cmd",
        "bad.ps1",
        "bad.bat",
        "bad.lnk",
        "bad.url",
        "bad.desktop",
        "bad.sh",
        "bad.js",
        "bad.app",
        "bad.py",
        "a.pdf.exe",
        "bad",
    ] {
        let hit = Hit {
            path: name.into(),
            dir: false,
        };
        assert_eq!(operation(&hit, false), Operation::Reveal);
    }
}
