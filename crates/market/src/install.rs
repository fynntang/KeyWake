//! Verify in a private sibling of the scan roots, then publish by a single
//! same-volume, no-replace rename. No executable in the archive is launched.
mod archive;
pub(crate) mod native;
#[cfg(test)]
mod tests;

use keywake_i18n::Lang;
use sha2::{Digest, Sha256};
use std::{env::consts::EXE_SUFFIX, fs, io, path::Path};

const CONFLICT: &str = "market_conflict";
const WRITE: &str = "market_write";
const MANIFEST: &str = "market_manifest";
const PATH: &str = "market_path";
const LIMITS: &str = "market_limits";
const ZIP: &str = "market_zip";
const BINARY: &str = "market_binary";

type Check = Result<(), &'static str>;

pub(super) fn matches_sha(bytes: &[u8], hex: &str) -> bool {
    hex.len() == 64
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
        && Sha256::digest(bytes)
            .iter()
            .enumerate()
            .all(|(i, byte)| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16) == Ok(*byte))
}

pub(super) fn install(
    root: &Path,
    item: &crate::Listing,
    bytes: &[u8],
    installing: impl FnOnce(),
) -> Check {
    let package = item.package().ok_or("market_platform")?;
    stage_and_publish(
        root,
        &item.identity,
        &package.sha256,
        bytes,
        installing,
        |plugin| {
            if item.version != plugin.version
                || item.author != plugin.author
                || item.feedback != plugin.feedback
            {
                return Err(MANIFEST);
            }
            let manifest = plugin.path.parent().ok_or(MANIFEST)?.join("plugin.json");
            for (file, expected) in [
                (&manifest, &package.manifest_sha256),
                (&plugin.path, &package.executable_sha256),
            ] {
                if !matches_sha(&fs::read(file).map_err(|_| MANIFEST)?, expected) {
                    return Err("market_hash");
                }
            }
            Ok(())
        },
    )
}

fn stage_and_publish(
    root: &Path,
    identity: &str,
    expected_sha256: &str,
    bytes: &[u8],
    installing: impl FnOnce(),
    verify: impl FnOnce(&keywake_catalog::Plugin) -> Check,
) -> Check {
    let [_, _, id] = segments(identity)?;
    let system = keywake_catalog::is_bundled(identity);
    if bytes.len() > 64 * 1024 * 1024 {
        return Err(LIMITS);
    }
    if !matches_sha(bytes, expected_sha256) {
        return Err("market_hash");
    }
    directory(root)?;
    let root = root.canonicalize().map_err(|_| WRITE)?;
    check_destination(&root, identity)?;
    installing();

    let mut builder = tempfile::Builder::new();
    builder.prefix(".keywake-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let stage = builder.tempdir_in(&root).map_err(|_| WRITE)?;
    let source = stage.path().join("plugins").join(identity);
    fs::create_dir_all(&source).map_err(|_| WRITE)?;
    let executable = format!("{id}{EXE_SUFFIX}");
    archive::extract(bytes, &source, &executable)?;
    let plugin = keywake_catalog::load(&source, system, Lang::Zh).map_err(|_| MANIFEST)?;
    if plugin.path != source.join(&executable) {
        return Err(MANIFEST);
    }
    if plugin.feedback.is_none()
        || plugin.author.trim().is_empty()
        || plugin.version.trim().is_empty()
    {
        return Err("market_feedback");
    }
    verify(&plugin)?;
    let manifest = fs::read_to_string(source.join("plugin.json")).map_err(|_| MANIFEST)?;
    let spec =
        serde_json::from_str(manifest.trim_start_matches('\u{feff}')).map_err(|_| MANIFEST)?;
    crate::compatibility::check_platforms(&spec)?;
    native::check(&plugin.path)?;

    // The destination can change while extracting. Never merge with a prior
    // installation, including an empty directory or a broken link.
    let dest = destination(&root, identity, true)?;
    native::publish(&source, &dest).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists || dest.symlink_metadata().is_ok() {
            CONFLICT
        } else {
            WRITE
        }
    })
}

fn directory(path: &Path) -> Check {
    let meta = path.symlink_metadata().map_err(|_| WRITE)?;
    // symlink_metadata does not follow links. This also rejects dangling links.
    if !meta.is_dir() || crate::paths::link(&meta) {
        return Err(PATH);
    }
    Ok(())
}

fn segments(identity: &str) -> Result<[&str; 3], &'static str> {
    let parts: Vec<_> = identity.split('/').collect();
    let [owner, repo, id] = parts.as_slice() else {
        return Err(MANIFEST);
    };
    if !keywake_catalog::valid_segment(owner)
        || !keywake_catalog::valid_segment(repo)
        || !keywake_catalog::valid_id(id)
        || id.len() > 64
    {
        return Err(MANIFEST);
    }

    Ok([owner, repo, id])
}

pub(super) fn check_destination(root: &Path, identity: &str) -> Check {
    destination(root, identity, false).map(|_| ())
}

// Only the fully qualified leaf can claim a plugin identity. Validate every ancestor.
fn destination(
    root: &Path,
    identity: &str,
    create: bool,
) -> Result<std::path::PathBuf, &'static str> {
    let [owner, repo, id] = segments(identity)?;
    let mut base = root.to_owned();
    directory(&base)?;
    for part in ["plugins", owner, repo, id] {
        let child = base.join(part);
        let last = child == root.join("plugins").join(identity);
        let mut found = false;
        for entry in fs::read_dir(&base).map_err(|_| WRITE)? {
            let name = entry.map_err(|_| WRITE)?.file_name();
            if name.to_string_lossy().eq_ignore_ascii_case(part) {
                if last || name != part {
                    return Err(CONFLICT);
                }
                found = true;
            }
        }
        if !found {
            if last || !create {
                return Ok(root.join("plugins").join(identity));
            }
            match fs::create_dir(&child) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err(WRITE),
            }
        }
        directory(&child)?;
        base = child;
    }
    Err(CONFLICT)
}
