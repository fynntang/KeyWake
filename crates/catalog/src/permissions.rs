//! Host decisions are separate from plugin configuration. An authenticated record
//! binds a workspace to its full identity and this data root. This protects e.g.
//! against copying an unsigned config or another plugin's grants into a workspace.
//! A native executable with the user's filesystem access is **not** sandboxed.
use crate::workspace;
use hmac::{Hmac, KeyInit, Mac};
use keywake_i18n::Lang;
use serde::{Deserialize, Deserializer};
use sha2::Sha256;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trigger {
    Start,
    Use,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Permission {
    pub id: String,
    pub scope: String,
    pub trigger: Trigger,
    pub purpose: BTreeMap<String, String>,
}

fn token(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-".contains(&c))
        && !s.contains("..")
        && !s.ends_with('.')
}

impl Permission {
    pub fn purpose(&self, lang: Lang) -> &str {
        self.purpose
            .get(lang.code())
            .or_else(|| self.purpose.get("zh"))
            .or_else(|| self.purpose.get("en"))
            .map_or("", String::as_str)
    }

    fn valid(&self) -> bool {
        token(&self.id)
            && token(&self.scope)
            && !self.purpose(Lang::Zh).is_empty()
            && self.purpose.len() <= 16
            && self.purpose.iter().all(|(lang, text)| {
                (1..=32).contains(&lang.len())
                    && lang.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && !text.trim().is_empty()
                    && text.chars().count() <= 240
                    && !text.chars().any(|c| {
                        c.is_control()
                            || matches!(c,
                        '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}')
                    })
            })
    }
}

pub(crate) fn declarations<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<Vec<Permission>, D::Error> {
    let permissions = Vec::<Permission>::deserialize(input)?;
    let mut unique = BTreeSet::new();
    if permissions.len() > 16
        || permissions
            .iter()
            .any(|p| !p.valid() || !unique.insert((&p.id, &p.scope)))
    {
        return Err(serde::de::Error::custom("invalid or duplicate permission"));
    }
    Ok(permissions)
}

const RECORD: &str = ".keywake-permissions";
const KEY: &str = ".keywake-permissions-key";
const MAX_BYTES: u64 = 64 * 1024;
type Decisions = BTreeMap<String, bool>;

fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}

// Never follow a dangling link as if the destination did not exist.
fn bytes(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let metadata = match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(invalid());
        }
    }
    if !metadata.is_file() || metadata.is_symlink() || metadata.len() > limit {
        return Err(invalid());
    }
    let mut data = vec![];
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(invalid());
    }
    Ok(Some(data))
}

fn key(root: &Path, create: bool) -> io::Result<[u8; 32]> {
    let file = root.join(KEY);
    if let Some(bytes) = bytes(&file, 32)? {
        return bytes.try_into().map_err(|_| invalid());
    }
    if !create {
        return Err(invalid());
    }
    let mut key = [0; 32];
    getrandom::fill(&mut key).map_err(|_| io::Error::other("unavailable entropy"))?;
    let mut temp = tempfile::NamedTempFile::new_in(root)?;
    temp.write_all(&key)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(file)?;
    Ok(key)
}

fn mac(key: &[u8; 32], plugin_id: &str, data: &[u8]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("32-byte HMAC key");
    mac.update(b"KeyWake/permissions/v1\0");
    mac.update(plugin_id.as_bytes());
    mac.update(b"\0");
    mac.update(data);
    mac
}

fn load(root: &Path, plugin: &str, dir: &Path) -> io::Result<Decisions> {
    let Some(record) = bytes(&dir.join(RECORD), MAX_BYTES)? else {
        return Ok(Decisions::new());
    };
    if !workspace::owned(dir, plugin) {
        return Err(invalid());
    }
    let (tag, json) = record.split_at_checked(32).ok_or_else(invalid)?;
    mac(&key(root, false)?, plugin, json)
        .verify_slice(tag)
        .map_err(|_| invalid())?;
    Ok(serde_json::from_slice(json)?)
}

fn entry(permission: &Permission) -> io::Result<String> {
    if !permission.valid() {
        return Err(invalid());
    }
    Ok(format!("{}:{}", permission.id, permission.scope))
}

/// Missing is undecided. An error must never be interpreted as a grant.
pub fn read(
    data_root: &Path,
    plugin_id: &str,
    permission: &Permission,
) -> io::Result<Option<bool>> {
    let name = entry(permission)?;
    let leaf = workspace::path(data_root, plugin_id).ok_or_else(invalid)?;
    if !workspace::safe_root(data_root) {
        return Err(invalid());
    }
    let mut path = PathBuf::from(data_root);
    for segment in leaf.strip_prefix(data_root).map_err(|_| invalid())? {
        path.push(segment);
        match path.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
            Ok(_) if !workspace::plain_dir(&path) => return Err(invalid()),
            _ => {}
        }
    }
    Ok(load(data_root, plugin_id, &leaf)?.get(&name).copied())
}

/// Called by the host only after an explicit decision about a declared permission.
/// Serialize read/modify/write operations in the single running launcher.
pub fn write(
    data_root: &Path,
    plugin_id: &str,
    permission: &Permission,
    allowed: bool,
) -> io::Result<()> {
    save(data_root, plugin_id, permission, Some(allowed))
}

/// Revocation is undecided, but must never consume a new prompt at background startup.
pub fn revoked(data_root: &Path, plugin_id: &str, permission: &Permission) -> io::Result<bool> {
    if read(data_root, plugin_id, permission)?.is_some() {
        return Ok(false);
    }
    let leaf = workspace::path(data_root, plugin_id).ok_or_else(invalid)?;
    Ok(load(data_root, plugin_id, &leaf)?.contains_key(&format!("!{}", entry(permission)?)))
}

pub fn revoke(data_root: &Path, plugin_id: &str, permission: &Permission) -> io::Result<()> {
    save(data_root, plugin_id, permission, None)
}
fn save(
    data_root: &Path,
    plugin_id: &str,
    permission: &Permission,
    allowed: Option<bool>,
) -> io::Result<()> {
    static WRITER: Mutex<()> = Mutex::new(());
    let _guard = WRITER.lock().map_err(|_| invalid())?;
    let name = entry(permission)?;
    let leaf = workspace::prepare(data_root, plugin_id)?;
    if !workspace::owned(&leaf, plugin_id) {
        return Err(invalid());
    }
    let mut values = load(data_root, plugin_id, &leaf)?;
    let flag = format!("!{name}");
    if let Some(on) = allowed {
        values.remove(&flag);
        values.insert(name, on);
    } else {
        values.remove(&name);
        values.insert(flag, true);
    }
    let json = serde_json::to_vec(&values)?;
    if json.len() + 32 > MAX_BYTES as usize {
        return Err(invalid());
    }
    let tag = mac(&key(data_root, true)?, plugin_id, &json)
        .finalize()
        .into_bytes();
    let mut temp = tempfile::NamedTempFile::new_in(&leaf)?;
    temp.write_all(&tag)?;
    temp.write_all(&json)?;
    temp.as_file().sync_all()?;
    temp.persist(leaf.join(RECORD))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const A: &str = "alpha/demo/counter";
    const B: &str = "beta/demo/counter";
    #[test]
    fn revoke_differs_from_explicit_denial() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let p = permission();
        write(root, A, &p, true).unwrap();
        revoke(root, A, &p).unwrap();
        assert_eq!(read(root, A, &p).unwrap(), None);
        assert!(revoked(root, A, &p).unwrap());
        assert!(!revoked(root, B, &p).unwrap());
        write(root, A, &p, false).unwrap();
        assert_eq!(read(root, A, &p).unwrap(), Some(false));
        assert!(!revoked(root, A, &p).unwrap());
    }
    fn declaration() -> Value {
        json!({"id":"demo.annotate","scope":"local","trigger":"use","purpose":{"en":"Add annotation"}})
    }
    fn permission() -> Permission {
        serde_json::from_value(declaration()).unwrap()
    }
    fn manifest(value: Value) -> Result<crate::Manifest, serde_json::Error> {
        let mut fixture: Value =
            serde_json::from_str(include_str!("../../../examples/hello/plugin.json")).unwrap();
        fixture["permissions"] = value;
        serde_json::from_value(fixture)
    }

    #[test]
    fn optional_strict_limited_and_localized() {
        let mut fixture: Value =
            serde_json::from_str(include_str!("../../../examples/hello/plugin.json")).unwrap();
        fixture.as_object_mut().unwrap().remove("permissions");
        let legacy: crate::Manifest = serde_json::from_value(fixture).unwrap();
        assert!(legacy.permissions.is_empty());
        let p = declaration();
        let mut q = p.clone();
        q["scope"] = json!("other");
        q["trigger"] = json!("start");
        q["purpose"]["zh"] = json!("标记");
        let accepted = manifest(json!([p, q])).unwrap().permissions;
        assert_eq!(accepted[0].purpose(Lang::Zh), "Add annotation");
        assert_eq!(accepted[1].purpose(Lang::Zh), "标记");
        assert_eq!(accepted[1].trigger, Trigger::Start);
        assert!(manifest(json!([p, p])).is_err());
        for (field, value) in [
            ("trigger", json!("always")),
            ("scope", json!("../local")),
            ("id", json!("demo..test")),
            ("id", json!("a".repeat(65))),
            ("purpose", json!({"zh":"  "})),
            ("purpose", json!({"zh":"a\nb"})),
            ("purpose", json!({"zh":"\u{202e}"})),
            ("purpose", json!({"en":"x".repeat(241)})),
            ("allowed", json!(true)),
        ] {
            let mut bad = declaration();
            bad[field] = value;
            assert!(manifest(json!([bad])).is_err(), "{field}");
        }
        let mut items = vec![];
        for n in 0..17 {
            let mut it = declaration();
            it["scope"] = json!(format!("scope{n}"));
            items.push(it);
        }
        assert!(manifest(json!(items)).is_err());
        items.pop();
        assert!(manifest(json!(items)).is_ok());
    }

    #[test]
    fn identity_scope_capability_and_revocation_are_independent() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let p = permission();
        let mut more = p.clone();
        more.scope = "other".into();
        assert_eq!(read(root, A, &p).unwrap(), None);
        assert_eq!(fs::read_dir(root).unwrap().count(), 0);
        write(root, A, &p, true).unwrap();
        assert_eq!(read(root, B, &p).unwrap(), None);
        assert_eq!(read(root, A, &more).unwrap(), None);
        write(root, B, &p, true).unwrap();
        write(root, A, &more, false).unwrap();
        assert_eq!(read(root, A, &p).unwrap(), Some(true));
        assert_eq!(read(root, A, &more).unwrap(), Some(false));
        write(root, A, &p, false).unwrap();
        assert_eq!(read(root, A, &p).unwrap(), Some(false));
        assert_eq!(read(root, B, &p).unwrap(), Some(true));
        more.id = "different".into();
        assert_eq!(read(root, A, &more).unwrap(), None);
        for bad in ["counter", "alpha/../counter", "alpha/other/extra/counter"] {
            assert!(write(root, bad, &p, true).is_err());
            assert!(read(root, bad, &p).is_err());
        }
    }

    #[test]
    fn removed_workspace_leaves_no_grant_for_reinstall() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let p = permission();
        write(root, A, &p, true).unwrap();
        write(root, B, &p, false).unwrap();
        let leaf = workspace::path(root, A).unwrap();
        assert!(workspace::owned(&leaf, A));
        fs::rename(leaf, root.join("quarantine")).unwrap();
        workspace::prepare(root, A).unwrap();
        assert_eq!(read(root, A, &p).unwrap(), None);
        assert_eq!(read(root, B, &p).unwrap(), Some(false));
    }

    #[test]
    fn copied_corrupt_and_unsigned_records_cannot_grant() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let p = permission();
        write(root, A, &p, true).unwrap();
        let a = workspace::path(root, A).unwrap().join(RECORD);
        let b = workspace::prepare(root, B).unwrap().join(RECORD);
        fs::copy(&a, &b).unwrap();
        assert!(read(root, B, &p).is_err());
        for data in [
            br#"{"demo.annotate:local":true}"#.to_vec(),
            vec![0; 128],
            vec![0; 65537],
        ] {
            fs::write(&b, &data).unwrap();
            assert!(read(root, B, &p).is_err());
            assert!(write(root, B, &p, true).is_err());
            assert_eq!(fs::read(&b).unwrap(), data);
        }
        fs::remove_file(root.join(KEY)).unwrap();
        assert!(read(root, A, &p).is_err());
        assert!(write(root, A, &p, true).is_err());
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn refuses_symlinked_records_even_when_dangling() {
        #[cfg(unix)]
        use std::os::unix::fs::symlink;
        #[cfg(windows)]
        use std::os::windows::fs::symlink_file as symlink;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let target = root.join("outside");
        let file = workspace::prepare(root, A).unwrap().join(RECORD);
        if let Err(e) = symlink(&target, file) {
            if cfg!(windows) && e.raw_os_error() == Some(1314) {
                return; // Developer mode or symlink creation privilege is required.
            }
            panic!("{e}");
        }
        assert!(read(root, A, &permission()).is_err());
        assert!(write(root, A, &permission(), true).is_err());
        assert!(!target.exists());
    }
}
