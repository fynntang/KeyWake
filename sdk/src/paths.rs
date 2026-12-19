//! Per-plugin storage locations. Processes retain the user's permissions.
use std::{
    env,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginPaths {
    pub data: PathBuf,
    pub config: PathBuf,
    pub cache: PathBuf,
}

/// Resolve paths without creating directories or touching a user's files.
pub fn paths() -> Option<PluginPaths> {
    let data = match env::var_os("KEYWAKE_PLUGIN_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => {
            let exe = env::current_exe().ok()?;
            user_root()?.join("KeyWake").join(exe.file_stem()?)
        }
    };
    for_data(data)
}

fn user_root() -> Option<PathBuf> {
    let absolute = |key| {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    #[cfg(windows)]
    let root = absolute("LOCALAPPDATA")?;
    #[cfg(target_os = "macos")]
    let root = absolute("HOME")?.join("Library/Application Support");
    #[cfg(not(any(windows, target_os = "macos")))]
    let root =
        absolute("XDG_DATA_HOME").or_else(|| absolute("HOME").map(|p| p.join(".local/share")))?;
    Some(root)
}

fn for_data(data: PathBuf) -> Option<PluginPaths> {
    if !data.is_absolute() || data.components().any(|part| part == Component::ParentDir) {
        return None;
    }
    let config = data.join("config");
    let cache = data.join("cache");
    if ![&data, &config, &cache]
        .into_iter()
        .all(|path| local_dir(path))
    {
        return None;
    }
    Some(PluginPaths {
        data,
        config,
        cache,
    })
}

fn local_dir(path: &Path) -> bool {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    match path.canonicalize() {
        Ok(target) => {
            target.is_dir()
                && parent
                    .canonicalize()
                    .is_ok_and(|base| target == base.join(name))
        }
        Err(err) => err.kind() == std::io::ErrorKind::NotFound && !path.is_symlink(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_scoped_to_each_plugin_and_do_not_create_data() {
        let root = env::temp_dir().join(format!("keywake-paths-{}", std::process::id()));
        let pad = for_data(root.join("scratchpad")).unwrap();
        let other = for_data(root.join("hello")).unwrap();
        assert_eq!(
            pad.data.join("history.json"),
            root.join("scratchpad/history.json")
        );
        assert_eq!(pad.config, root.join("scratchpad/config"));
        assert_eq!(pad.cache, root.join("scratchpad/cache"));
        assert_ne!(pad.data, other.data);
        assert_ne!(pad.config, other.config);
        assert_ne!(pad.cache, other.cache);
        assert!(!root.exists());
    }

    #[test]
    fn rejects_relative_or_escaping_data_paths() {
        assert!(for_data(PathBuf::from("data/hello")).is_none());
        assert!(for_data(env::temp_dir().join("hello/../other")).is_none());
    }
}
