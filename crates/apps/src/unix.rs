use super::{Application, record};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub type Target = PathBuf;

pub fn collect() -> Vec<(Application, Target)> {
    let mut out = Vec::new();
    #[cfg(target_os = "macos")]
    {
        let mut roots = vec![
            PathBuf::from("/Applications"),
            PathBuf::from("/System/Applications"),
        ];
        if let Some(home) = std::env::var_os("HOME") {
            roots.push(PathBuf::from(home).join("Applications"));
        }
        for path in roots {
            scan(&path, 0, &mut out);
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut roots = Vec::new();
        if let Some(user) = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        {
            roots.push(user);
        }
        let system = std::env::var_os("XDG_DATA_DIRS")
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        roots.extend(std::env::split_paths(&system).filter(|p| p.is_absolute()));
        let mut seen = std::collections::HashSet::new();
        for root in roots {
            let Ok(dir) = root.join("applications").read_dir() else {
                continue;
            };
            for file in dir.flatten() {
                let path = file.path();
                if path.extension().is_none_or(|e| e != "desktop") || !seen.insert(file.file_name())
                {
                    continue;
                }
                if let Some(name) = desktop_name(&path) {
                    out.push((
                        record(name, "Desktop".into(), &path.to_string_lossy()),
                        path,
                    ));
                }
            }
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn scan(path: &Path, depth: u8, out: &mut Vec<(Application, Target)>) {
    let Ok(dir) = path.read_dir() else { return };
    for file in dir.flatten() {
        if !file.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let p = file.path();
        if p.extension().is_some_and(|e| e == "app") {
            if let Some(name) = p.file_stem() {
                out.push((
                    record(
                        name.to_string_lossy().into_owned(),
                        "macOS".into(),
                        &p.to_string_lossy(),
                    ),
                    p,
                ));
            }
        } else if depth < 2 {
            scan(&p, depth + 1, out)
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn desktop_name(path: &Path) -> Option<String> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    file.take(256 * 1024).read_to_string(&mut text).ok()?;
    let mut lines = text
        .lines()
        .skip_while(|s| s.trim() != "[Desktop Entry]")
        .skip(1)
        .take_while(|s| !s.starts_with('['));
    let mut name = None;
    let mut application = false;
    for line in &mut lines {
        match line.trim() {
            "Hidden=true" | "NoDisplay=true" => return None,
            "Type=Application" => application = true,
            s if s.starts_with("Name=") => name = Some(s[5..].to_string()),
            _ => {}
        }
    }
    name.filter(|s| application && !s.is_empty())
}

pub fn launch(path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("/usr/bin/open");
    #[cfg(not(target_os = "macos"))]
    let mut cmd = Command::new("/usr/bin/gio");
    #[cfg(not(target_os = "macos"))]
    cmd.arg("launch");
    cmd.arg(path).status().is_ok_and(|s| s.success())
}

pub fn icon(_: &Path) -> Option<Vec<u8>> {
    None
}
