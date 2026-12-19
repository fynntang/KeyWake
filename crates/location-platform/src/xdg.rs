//! Only the quoted, absolute or $HOME-relative values in user-dirs.dirs.
//! Never source the file, expand other variables, or evaluate commands.
use std::path::{Component, Path, PathBuf};

pub(super) fn user_dir(config: &str, name: &str, home: &Path) -> Option<PathBuf> {
    let default = match name {
        "XDG_DESKTOP_DIR" => "Desktop",
        "XDG_DOWNLOAD_DIR" => "Downloads",
        "XDG_DOCUMENTS_DIR" => "Documents",
        _ => return None,
    };
    let value = config.lines().rev().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == name).then_some(value.trim())
    });
    let Some(value) = value else {
        return Some(home.join(default));
    };
    let value = value.strip_prefix('"')?;
    let (base, rest) = if let Some(suffix) = value.strip_prefix("$HOME/") {
        (home, suffix)
    } else {
        (Path::new("/"), value.strip_prefix('/')?)
    };
    let mut path = String::new();
    let mut chars = rest.chars();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => path.push(chars.next()?),
            '$' | '\u{60}' => return None,
            c => path.push(c),
        }
    }
    let tail = chars.as_str().trim_start();
    if (!tail.is_empty() && !tail.starts_with('#'))
        || path.chars().any(char::is_control)
        || Path::new(&path)
            .components()
            .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let target = base.join(path);
    // xdg-user-dirs-update disables a location by pointing it at $HOME.
    (target != home).then_some(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: &str = "XDG_DOWNLOAD_DIR";

    #[test]
    fn redirected_or_missing() {
        let home = Path::new("/home/example");
        let config = r#"
            # XDG_DOWNLOAD_DIR="$HOME/old"
            XDG_DESKTOP_DIR = "$HOME/桌面"
            XDG_DOWNLOAD_DIR="/data/Shared Downloads" # external disk
        "#;
        assert_eq!(
            user_dir(config, KEY, home).unwrap(),
            Path::new("/data/Shared Downloads")
        );
        assert_eq!(
            user_dir(config, "XDG_DESKTOP_DIR", home),
            Some(home.join("桌面"))
        );
        assert_eq!(
            user_dir(config, "XDG_DOCUMENTS_DIR", home),
            Some(home.join("Documents"))
        );
        assert_eq!(user_dir(config, "XDG_OTHER_DIR", home), None);
    }

    #[test]
    fn disabled_is_distinct_from_absent() {
        let home = Path::new("/home/example");
        assert_eq!(user_dir("", KEY, home), Some(home.join("Downloads")));
        for value in ["$HOME/", "$HOME", "", "/home/example/", "$HOME/./"] {
            let config = format!("{KEY}=\"$HOME/Old\"\n{KEY}=\"{value}\"");
            assert_eq!(user_dir(&config, KEY, home), None);
        }
    }

    #[test]
    fn no_shell_syntax_or_ambiguous_paths() {
        let home = Path::new("/h");
        let config = r#"XDG_DOWNLOAD_DIR="$HOME/Books \$5""#;
        assert_eq!(user_dir(config, KEY, home), Some(home.join("Books $5")));
        for value in [
            "relative",
            "//server/share",
            "$HOME//server",
            "$HOME/../data",
            "$HOME/$(id)",
            "$HOME/$USER",
            "$HOME/x\"; command",
            "$HOME/\u{60}cmd\u{60}",
        ] {
            assert_eq!(user_dir(&format!("{KEY}=\"{value}\""), KEY, home), None);
        }
    }
}
