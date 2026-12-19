use super::*;
use std::cell::{Cell, RefCell};

#[derive(Default)]
struct Fake {
    seq: Cell<u32>,
    probes: Cell<usize>,
    reads: Cell<usize>,
    data: RefCell<Option<Content>>,
    blocked: Cell<bool>,
}

impl Fake {
    fn set(&self, s: &str) {
        self.write(&Content::Text(s.to_owned())).unwrap();
    }
}

impl Backend for Fake {
    fn sequence(&self) -> Result<u32> {
        self.probes.set(self.probes.get() + 1);
        Ok(self.seq.get())
    }
    fn read(&self) -> Result<Option<Content>> {
        self.reads.set(self.reads.get() + 1);
        Ok(if self.blocked.get() {
            None
        } else {
            self.data.borrow().clone()
        })
    }
    fn write(&self, data: &Content) -> Result<()> {
        self.data.replace(Some(data.clone()));
        self.seq.set(self.seq.get() + 1);
        Ok(())
    }
}

#[test]
fn opt_in_pause_restart_and_privacy_markers_never_import_prior_items() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = History::load(dir.path()).unwrap();
    let b = Fake::default();
    b.set("before");
    assert!(!h.poll(&b).unwrap());
    assert_eq!(b.probes.get(), 0);
    assert!(!dir.path().join("clips.json").exists());
    h.start(&b).unwrap();
    assert!(!h.poll(&b).unwrap());
    assert_eq!(b.reads.get(), 0);
    for (skip, history, cloud) in [
        (true, None, None),
        (false, Some(0), None),
        (false, None, Some(0)),
        (false, Some(2), Some(1)),
    ] {
        b.blocked.set(!permitted(skip, history, cloud));
        b.set("excluded");
        assert!(!h.poll(&b).unwrap());
    }
    assert!(permitted(false, None, None) && permitted(false, Some(1), Some(1)));
    b.blocked.set(false);
    b.set("allowed");
    assert!(h.poll(&b).unwrap());
    h.pause();
    let probes = b.probes.get();
    b.set("private");
    assert!(!h.poll(&b).unwrap());
    assert_eq!(b.probes.get(), probes);
    h.start(&b).unwrap();
    assert!(!h.poll(&b).unwrap());
    let mut other = History::load(dir.path()).unwrap();
    assert!(!other.recording());
    assert_eq!(other.start(&b), Err(Error::InUse));
    assert_eq!(other.items().len(), 1);
    assert!(matches!(&other.items()[0].content, Content::Text(v) if v == "allowed"));
    assert_private(
        dir.path(),
        &[b"allowed", b"excluded", b"private", b"before"],
    );
}

#[test]
fn merge_dedup_search_favorites_and_clear_are_local() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = History::load(dir.path()).unwrap();
    let b = Fake::default();
    h.start(&b).unwrap();
    for s in ["一", "Beta", "一"] {
        b.set(s);
        assert!(h.poll(&b).unwrap());
    }
    assert_eq!(h.items().len(), 2);
    assert!(h.items()[1].matches(Filter::Text, "ETA"));
    h.favorite(1).unwrap();
    assert!(h.items()[0].matches(Filter::Favorites, "一"));
    h.copy(&[2, 1], &b).unwrap();
    assert!(matches!(b.data.borrow().as_ref(),Some(Content::Text(v)) if v=="Beta\r\n一"));
    assert!(!h.poll(&b).unwrap());
    h.clear(false).unwrap();
    assert_eq!(h.items().len(), 1);
    h.delete(&[1]).unwrap();
    assert!(History::load(dir.path()).unwrap().items().is_empty());
}

#[test]
fn limits_preserve_favorites_and_failed_writes_do_not_reset_storage() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = History::load(dir.path()).unwrap();
    let b = Fake::default();
    h.start(&b).unwrap();
    b.set(&"x".repeat(MAX_TEXT + 1));
    assert_eq!(h.poll(&b), Err(Error::TooLarge));
    b.set("pin");
    h.poll(&b).unwrap();
    h.favorite(1).unwrap();
    for n in 0..MAX_COUNT {
        b.set(&n.to_string());
        h.poll(&b).unwrap();
    }
    assert_eq!(h.items().len(), MAX_COUNT);
    assert!(h.items().last().unwrap().favorite);
    assert!(!h.items().iter().any(|c| c.id == 2));
    let file = dir.path().join("clips.json");
    std::fs::write(&file, b"{bad").unwrap();
    assert_eq!(h.clear(true), Err(Error::Damaged));
    assert!(!h.recording() && h.items().is_empty());
    assert_eq!(std::fs::read(&file).unwrap(), b"{bad");
}

#[test]
fn files_are_grouped_and_dib_roundtrips_without_opening_files() {
    let mut raw = vec![0; 40];
    raw[0] = 40;
    raw[4] = 2;
    raw[8] = 1;
    raw[12] = 1;
    raw[14] = 32;
    raw.extend([5, 8, 9, 255, 1, 2, 3, 255]);
    let image = Picture::from_dib(&raw).unwrap();
    assert_eq!(image.to_dib().unwrap(), raw);
    assert!(Picture::from_dib(&raw[..46]).is_err());
    raw[7] = 100;
    assert!(Picture::from_dib(&raw).is_err());
    let dir = tempfile::tempdir().unwrap();
    let mut h = History::load(dir.path()).unwrap();
    let b = Fake::default();
    h.start(&b).unwrap();
    for names in [vec!["a", "b"], vec!["b", "c"]] {
        b.write(&Content::Files(
            names.into_iter().map(str::to_owned).collect(),
        ))
        .unwrap();
        h.poll(&b).unwrap();
    }
    h.copy(&[2, 1], &b).unwrap();
    assert!(
        matches!(b.data.borrow().as_ref(),Some(Content::Files(paths)) if paths==&["b","c","a"])
    );
    b.write(&Content::Image(image)).unwrap();
    h.poll(&b).unwrap();
    assert_eq!(h.copy(&[1, 3], &b), Err(Error::Incompatible));
    assert!(History::load(dir.path()).unwrap().items()[0].matches(Filter::Images, "2×1"));
}

#[test]
fn saved_pause_skips_every_intervening_copy_even_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let backend = Fake::default();
    let on = Preferences {
        enabled: true,
        days: 7,
    };
    let off = Preferences {
        enabled: false,
        ..on
    };
    backend.set("before");
    let mut h = History::load(dir.path()).unwrap();
    h.apply(on, Some(&backend)).unwrap();
    assert!(!h.poll(&backend).unwrap());
    assert_eq!(backend.reads.get(), 0);
    backend.set("after");
    h.apply(on, Some(&backend)).unwrap();
    assert!(h.poll(&backend).unwrap());
    h.apply(off, Some(&backend)).unwrap();
    drop(h);
    let probes = backend.probes.get();
    backend.set("during pause");
    let mut h = History::load(dir.path()).unwrap();
    h.apply(off, Some(&backend)).unwrap();
    assert!(!h.poll(&backend).unwrap());
    assert_eq!(backend.probes.get(), probes);
    h.apply(on, Some(&backend)).unwrap();
    assert!(!h.poll(&backend).unwrap());
    assert_eq!(backend.reads.get(), 1);
    assert_eq!(h.items().len(), 1);
}

#[test]
fn legacy_history_expires_favorites_and_inline_images_at_exact_rolling_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let day = 86_400;
    let timestamp = 100 * day;
    let mut raw = vec![0; 44];
    raw[0] = 40;
    raw[4] = 1;
    raw[8] = 1;
    raw[12] = 1;
    raw[14] = 32;
    let image = Picture::from_dib(&raw).unwrap();
    let old = serde_json::json!({"version":1,"next_id":4,"items":[
        {"id":3,"content":{"Text":"recent"},"favorite":false,"time":timestamp-day+1},
        {"id":2,"content":{"Image":&image},"favorite":true,"time":timestamp-3*day},
        {"id":1,"content":{"Text":"expired"},"favorite":true,"time":timestamp-7*day}
    ]});
    let path = dir.path().join("clips.json");
    std::fs::write(&path, old.to_string()).unwrap();
    assert!(legacy(dir.path()).unwrap());
    assert!(matches!(History::load(dir.path()), Err(Error::Damaged)));
    assert_eq!(std::fs::read(&path).unwrap(), old.to_string().as_bytes());
    migrate(dir.path()).unwrap();
    assert!(!legacy(dir.path()).unwrap());
    assert_private(
        dir.path(),
        &[
            b"recent",
            b"expired",
            b"favorite",
            b"iVBORw0KGgo",
            &image.png,
        ],
    );
    let mut h = History::load_at(dir.path(), 7, timestamp).unwrap();
    assert_eq!(h.items().len(), 2);
    assert!(h.items()[1].favorite && h.items()[1].content == Content::Image(image));
    assert_eq!(h.set_days_at(2, timestamp), Err(Error::Invalid));
    h.set_days_at(3, timestamp).unwrap();
    assert_eq!(h.items().len(), 1);
    assert_eq!(storage::read(dir.path()).unwrap().items.len(), 1);
    h.set_days_at(1, timestamp).unwrap();
    assert!(!h.expire_at(timestamp).unwrap());
    assert!(h.expire_at(timestamp + 1).unwrap());
    assert!(
        History::load_at(dir.path(), 30, timestamp + 2)
            .unwrap()
            .items()
            .is_empty()
    );
    assert_eq!(storage::read(dir.path()).unwrap().next_id, 4);
}

fn assert_private(dir: &Path, needles: &[&[u8]]) {
    for file in dir.read_dir().unwrap() {
        let file = file.unwrap();
        assert!(matches!(
            file.file_name().to_str(),
            Some("clips.json" | "clips.lock" | "record.lock")
        ));
        // Windows refuses reads of the exclusively held recording lock.
        // These files contain no bytes, even while the recorder is active.
        if file.file_name() != "clips.json" {
            assert_eq!(file.metadata().unwrap().len(), 0);
            continue;
        }
        let data = std::fs::read(file.path()).unwrap();
        for needle in needles {
            assert!(!data.windows(needle.len()).any(|v| v == *needle));
        }
    }
}

#[test]
fn disk_contains_only_encrypted_records_and_damage_is_not_treated_as_empty() {
    use sha2::{Digest, Sha256};
    const TEXT: &str = "Synthetic test token 420b0e362096";
    const FILE: &str = "synthetic-private-example.txt";
    let dir = tempfile::tempdir().unwrap();
    let mut history = History::load(dir.path()).unwrap();
    let b = Fake::default();
    history.start(&b).unwrap();
    b.set(TEXT);
    history.poll(&b).unwrap();
    b.write(&Content::Files(vec![FILE.to_owned()])).unwrap();
    history.poll(&b).unwrap();
    history.favorite(1).unwrap();
    assert_private(
        dir.path(),
        &[TEXT.as_bytes(), FILE.as_bytes(), b"favorite", b"next_id"],
    );
    let file = dir.path().join("clips.json");
    let bytes = std::fs::read(&file).unwrap();
    let fresh = History::load(dir.path()).unwrap();
    assert!(fresh.items()[1].favorite);
    assert!(fresh.items()[0].matches(Filter::Files, FILE));
    // Preserve a valid outer checksum to exercise the system DPAPI check too.
    let mut corrupted = bytes.clone();
    corrupted[40] ^= 0x80;
    let digest = Sha256::digest(&corrupted[40..]);
    corrupted[8..40].copy_from_slice(&digest);
    for damaged in [
        corrupted,
        bytes[..bytes.len() - 1].to_vec(),
        [bytes.as_slice(), b"x"].concat(),
    ] {
        std::fs::write(&file, &damaged).unwrap();
        assert!(matches!(History::load(dir.path()), Err(Error::Damaged)));
        assert_eq!(history.refresh(), Err(Error::Damaged));
        assert!(history.items().is_empty() && !history.recording());
        let probes = b.probes.get();
        assert_eq!(history.start(&b), Err(Error::Damaged));
        assert_eq!(b.probes.get(), probes);
        assert_eq!(std::fs::read(&file).unwrap(), damaged);
    }
}

#[test]
fn blocked_migration_keeps_original_and_rejects_link_aliases() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("clips.json");
    let old = br#"{"version":1,"next_id":1,"items":[]}"#;
    std::fs::write(&file, old).unwrap();
    // Deny delete sharing to force an atomic replace failure after encryption.
    let held = File::options()
        .read(true)
        .share_mode(1)
        .open(&file)
        .unwrap();
    assert_eq!(migrate(dir.path()), Err(Error::Storage));
    assert_eq!(std::fs::read(&file).unwrap(), old);
    drop(held);
    let outside = tempfile::tempdir().unwrap();
    let alias = outside.path().join("also.json");
    std::fs::hard_link(&file, &alias).unwrap();
    assert_eq!(legacy(dir.path()), Err(Error::Storage));
    assert_eq!(migrate(dir.path()), Err(Error::Storage));
    assert_eq!(std::fs::read(&alias).unwrap(), old);
    std::fs::remove_file(&alias).unwrap();
    std::fs::write(&file, b"{bad").unwrap();
    assert_eq!(migrate(dir.path()), Err(Error::Damaged));
    assert_eq!(std::fs::read(&file).unwrap(), b"{bad");
    assert_private(dir.path(), &[b"next_id"]);
}
