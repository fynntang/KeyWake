//! Create a standalone, movable plugin project. No GPUI or shell dependencies.
use keywake_i18n::Lang;
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

mod bundled {
    include!(concat!(env!("OUT_DIR"), "/bundle.rs"));
}

pub struct Response {
    pub code: i32,
    pub message: String,
}

#[derive(Debug)]
enum Error {
    InvalidId,
    Occupied,
    Write(io::Error),
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Write(error)
    }
}

/// The absence of arguments is the only route to normal GUI startup.
pub fn command(args: impl Iterator<Item = OsString>) -> Option<Response> {
    let args: Vec<_> = args.collect();
    if args.is_empty() {
        return None;
    }
    let strings = keywake_i18n::embedded_messages!();
    let t = |key: &str| strings.get(Lang::current(), key);
    let args: Vec<_> = args.iter().map(|s| s.to_str().unwrap_or("")).collect();
    let response = |code, message: String| Some(Response { code, message });
    let id = match args.as_slice() {
        ["--help" | "-h" | "help"]
        | ["plugin", "--help" | "-h"]
        | ["plugin", "new", "--help" | "-h"] => return response(0, t("help").into()),
        ["plugin", "new", id] => *id,
        _ => return response(2, format!("{}\n{}", t("usage"), t("help"))),
    };
    match env::current_dir()
        .map_err(Error::from)
        .and_then(|base| create(&base, id))
    {
        Ok(path) => response(
            0,
            t("created")
                .replace("{id}", id)
                .replace("{path}", &path.display().to_string()),
        ),
        Err(Error::InvalidId) => response(2, t("invalid_id").into()),
        Err(Error::Occupied) => response(1, t("occupied").into()),
        Err(Error::Write(err)) => response(1, format!("{} ({err})", t("write_error"))),
    }
}

fn create(base: &Path, id: &str) -> Result<PathBuf, Error> {
    if !keywake_catalog::valid_id(id) || id.len() > 64 {
        return Err(Error::InvalidId);
    }
    let dir = base.join(id);
    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let meta = dir.symlink_metadata()?;
            if !meta.is_dir()
                || meta.is_symlink()
                || dir.canonicalize()? != base.canonicalize()?.join(id)
                || fs::read_dir(&dir)?.next().is_some()
            {
                return Err(Error::Occupied);
            }
        }
        Err(err) => return Err(err.into()),
    }
    // Claim a brand new root file before populating subdirectories. Even
    // competing generators cannot truncate the first writer's work.
    let cargo = format!(
        r#"[workspace]
resolver = "3"
exclude = ["vendor/keywake"]

[package]
name = "plugin-{id}"
version = "0.1.0"
edition = "2024"
publish = false

[[bin]]
name = "{id}"
path = "src/main.rs"

[dependencies]
keywake-sdk = {{ path = "vendor/keywake/sdk" }}
{}
"#,
        bundled::KIT_DEP
    );
    write_new(&dir, "Cargo.toml", cargo.as_bytes())?;
    let mut manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../examples/hello/plugin.json"))
            .expect("invalid Hello manifest");
    manifest["id"] = id.into();
    manifest["executable"] = id.into();
    manifest["system"] = false.into();
    manifest["author"] = "".into();
    manifest["feedback"] = serde_json::json!({"page":""});
    manifest["releases"] = serde_json::json!([]);
    write_new(
        &dir,
        "assets/icon.png",
        include_bytes!("../../../examples/hello/assets/icon.png"),
    )?;
    write_new(
        &dir,
        "plugin.json",
        &serde_json::to_vec_pretty(&manifest).unwrap(),
    )?;
    write_new(
        &dir,
        "README.md",
        include_str!("../README.template.md")
            .replace("{id}", id)
            .as_bytes(),
    )?;
    write_new(&dir, ".gitignore", b"/target/\n")?;
    write_new(&dir, "Cargo.lock", include_bytes!("../../../Cargo.lock"))?;
    write_new(&dir, "LICENSE", include_bytes!("../../../LICENSE"))?;
    write_new(
        &dir,
        "src/main.rs",
        include_bytes!("../../../examples/hello/src/main.rs"),
    )?;
    write_new(
        &dir,
        "locales/zh.json",
        include_bytes!("../../../examples/hello/locales/zh.json"),
    )?;
    write_new(
        &dir,
        "locales/en.json",
        include_bytes!("../../../examples/hello/locales/en.json"),
    )?;
    for &(path, bytes) in bundled::SDK_FILES {
        write_new(&dir.join("vendor/keywake"), path, bytes)?;
    }
    Ok(dir)
}

fn write_new(root: &Path, file: &str, bytes: &[u8]) -> io::Result<()> {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::File::create_new(path)?.write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_arguments_selects_gui_and_help_never_creates_files() {
        assert!(command(std::iter::empty()).is_none());
        for args in [vec!["--help"], vec!["plugin", "new", "--help"]] {
            let r = command(args.into_iter().map(Into::into)).unwrap();
            assert_eq!(r.code, 0);
            assert!(r.message.contains("plugin new"));
        }
        assert_eq!(
            command(["plugin", "new"].into_iter().map(Into::into))
                .unwrap()
                .code,
            2
        );
    }

    #[test]
    fn ids_are_confined_to_one_portable_directory() {
        let base = env::temp_dir().join(format!("kw-invalid-{}", std::process::id()));
        for id in [
            "",
            "bad.name",
            ".",
            "..",
            "--bad",
            "../escape",
            r"foo\bar",
            "CON",
            "con",
            "lpt1",
            "a b",
            "c:",
            &"a".repeat(65),
        ] {
            assert!(matches!(create(&base, id), Err(Error::InvalidId)), "{id}");
        }
        assert!(!base.exists());
    }

    #[test]
    fn standalone_project_is_portable_and_never_clobbers_files() {
        let base = env::temp_dir().join(format!(
            "kw-scaffold-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&base).unwrap();
        let source = base.join("source");
        fs::create_dir_all(source.join("my-tool")).unwrap();
        let dir = create(&source, "my-tool").unwrap();
        for name in [
            "LICENSE",
            "Cargo.lock",
            "README.md",
            "src/main.rs",
            "locales/en.json",
            "locales/zh.json",
            "vendor/keywake/Cargo.toml",
            "vendor/keywake/sdk/src/lib.rs",
            "vendor/keywake/crates/ui/src/lib.rs",
        ] {
            assert!(dir.join(name).is_file(), "{name}");
        }
        let cargo = fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert!(
            cargo.contains("vendor/keywake/sdk") && !cargo.contains(env!("CARGO_MANIFEST_DIR"))
        );
        let readme = fs::read_to_string(dir.join("README.md")).unwrap();
        let location = "dev-plugins/local/my-tool/my-tool";
        assert!(readme.contains("this.0 += 1"));
        assert!(readme.contains("target/release/my-tool.exe"));
        assert!(readme.contains("chmod +x target/run/my-tool/my-tool"));
        for lang in [Lang::Zh, Lang::En] {
            let strings = keywake_i18n::embedded_messages!();
            let hint = strings.get(lang, "created").replace("{id}", "my-tool");
            assert!(hint.contains("target/run/my-tool") && !hint.contains("plugins/local"));
        }
        assert!(!readme.contains("{id}"));
        let installed = base.join(location);
        fs::create_dir_all(installed.join("locales")).unwrap();
        fs::create_dir_all(installed.join("assets")).unwrap();
        for file in [
            "plugin.json",
            "locales/zh.json",
            "locales/en.json",
            "assets/icon.png",
        ] {
            fs::copy(dir.join(file), installed.join(file)).unwrap();
        }
        fs::write(
            installed.join(format!("my-tool{}", env::consts::EXE_SUFFIX)),
            b"test fixture",
        )
        .unwrap();
        let (plugins, errors) = keywake_catalog::development(&base, Lang::Zh);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].id, "dev-local/my-tool/my-tool");
        assert!(!plugins[0].system && plugins[0].matches("my-tool"));
        fs::write(dir.join("README.md"), b"keep").unwrap();
        assert!(matches!(create(&source, "my-tool"), Err(Error::Occupied)));
        assert_eq!(fs::read(dir.join("README.md")).unwrap(), b"keep");
        fs::remove_dir_all(base).unwrap();
    }
}
