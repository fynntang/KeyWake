//! All operands are rechecked absolute paths. Never ask the desktop to run
//! the default handler for a file, even if the file looks like plain text.
use keywake_locations::Action;
use std::{
    io,
    path::Path,
    process::{Command, Stdio},
};

pub(super) fn open(path: &Path, action: Action) -> io::Result<()> {
    let mut command = command(path, action)?;
    command
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // ShowItems is a short-lived D-Bus call. Report a missing file manager
    // instead of reporting success simply because gdbus was installed.
    #[cfg(target_os = "linux")]
    if action == Action::Reveal {
        return command
            .status()?
            .success()
            .then_some(())
            .ok_or_else(|| io::ErrorKind::NotFound.into());
    }
    let mut child = command.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(target_os = "macos")]
fn command(path: &Path, action: Action) -> io::Result<Command> {
    let mut open = Command::new("/usr/bin/open");
    match action {
        Action::Folder => {
            // Never send an application bundle to Launch Services to open.
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
            {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            open.args(["-a", "/System/Library/CoreServices/Finder.app"]);
        }
        Action::Edit => {
            open.arg("-e");
        } // TextEdit, independent of file associations.
        Action::Reveal => {
            open.arg("-R");
        }
    }
    open.arg(path);
    Ok(open)
}

#[cfg(target_os = "linux")]
fn command(path: &Path, action: Action) -> io::Result<Command> {
    use std::os::unix::fs::PermissionsExt;
    let mut command = match action {
        Action::Folder => {
            let mut cmd = Command::new("/usr/bin/xdg-open");
            cmd.env_remove("BROWSER").arg(path);
            cmd
        }
        Action::Edit => {
            let editor = [
                "/usr/bin/gnome-text-editor",
                "/usr/bin/gedit",
                "/usr/bin/kate",
                "/usr/bin/kwrite",
                "/usr/bin/mousepad",
                "/usr/bin/pluma",
                "/usr/bin/xed",
            ]
            .into_iter()
            .find(|p| {
                Path::new(p)
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            })
            .ok_or(io::ErrorKind::NotFound)?;
            let mut cmd = Command::new(editor);
            cmd.arg(path);
            cmd
        }
        Action::Reveal => {
            let mut cmd = Command::new("/usr/bin/gdbus");
            cmd.args([
                "call",
                "--session",
                "--timeout",
                "3",
                "--dest",
                "org.freedesktop.FileManager1",
                "--object-path",
                "/org/freedesktop/FileManager1",
                "--method",
                "org.freedesktop.FileManager1.ShowItems",
            ])
            .arg(format!("['{}']", file_uri(path)))
            .arg("");
            cmd
        }
    };
    command.env("PATH", "/usr/bin:/bin");
    Ok(command)
}

#[cfg(target_os = "linux")]
fn file_uri(path: &Path) -> String {
    use std::{fmt::Write, os::unix::ffi::OsStrExt};
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(char::from(b));
        } else {
            write!(out, "%{b:02X}").unwrap();
        }
    }
    out
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn command(_: &Path, _: Action) -> io::Result<Command> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn reveal_escapes_uri_and_gvariant_delimiters() {
    assert_eq!(
        file_uri(Path::new("/a/中 '%#].desktop")),
        "file:///a/%E4%B8%AD%20%27%25%23%5D.desktop"
    );
}
