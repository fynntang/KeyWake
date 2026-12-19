use scratchpad_history::{Draft, Save};
use std::{fs, path::Path, process::Command};
use tempfile::tempdir;

fn saved(dir: &Path) -> String {
    Draft::open(dir).1.unwrap()
}

#[test]
fn reopen_process() {
    let Some(dir) = std::env::var_os("SCRATCHPAD_CHILD_DIR") else {
        return;
    };
    let dir = Path::new(&dir);
    let (mut draft, initial) = Draft::open(dir);
    assert_eq!(
        initial.unwrap(),
        std::env::var("SCRATCHPAD_INITIAL").unwrap()
    );
    let text = std::env::var("SCRATCHPAD_REPLACE").unwrap();
    assert_eq!(draft.save(&text).unwrap(), Save::Current);
}

#[test]
fn process_restart_preserves_exact_text_and_clear() {
    let dir = tempdir().unwrap();
    let mut expected = "";
    for next in [
        "100×2",
        "100×",
        "备注\n单价=56\n\n单价×3 # 税前\n",
        "",
        "   \n\n",
    ] {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "reopen_process"])
            .env("SCRATCHPAD_CHILD_DIR", dir.path())
            .env("SCRATCHPAD_INITIAL", expected)
            .env("SCRATCHPAD_REPLACE", next)
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(saved(dir.path()), next);
        expected = next;
    }
    assert!(!dir.path().join("history.json").exists());
}

#[test]
fn stale_detached_window_cannot_replace_or_revive_current_sheet() {
    let root = tempdir().unwrap();
    let dir = root.path().join("scratchpad");
    let (mut first, _) = Draft::open(&dir);
    let (mut stale, _) = Draft::open(&dir);
    assert!(!dir.exists());
    first.save("9").unwrap();
    let (mut other, _) = Draft::open(&dir);
    assert_eq!(other.page(), first.page());
    first.save("99").unwrap();
    assert_eq!(other.save("9+").unwrap(), Save::Conflict);
    assert_ne!(first.page(), other.page());
    first.begin_page();
    first.save("").unwrap();
    assert_eq!(stale.save("3").unwrap(), Save::Conflict);
    assert_eq!(stale.save("3+").unwrap(), Save::Conflict);
    assert_eq!(saved(&dir), "");
    let copies = fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|file| {
            file.file_name()
                .to_string_lossy()
                .starts_with("draft-conflict-")
        })
        .collect::<Vec<_>>();
    assert_eq!(copies.len(), 2);
    let copies: Vec<_> = copies
        .iter()
        .filter(|file| {
            fs::read_to_string(file.path())
                .unwrap()
                .contains(stale.page())
        })
        .collect();
    assert_eq!(copies.len(), 1);
    let content: serde_json::Value =
        serde_json::from_slice(&fs::read(copies[0].path()).unwrap()).unwrap();
    assert_eq!(content["text"], "3+");
}

#[test]
fn preserve_unreadable_input_before_writing_and_offer_recovery() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("draft.json");
    fs::write(&path, b"{broken").unwrap();
    let (mut draft, text) = Draft::open(dir.path());
    assert!(text.is_err());
    assert_eq!(fs::read(&path).unwrap(), b"{broken");
    assert_eq!(draft.save("99+").unwrap(), Save::DamagedOriginalPreserved);
    let backup = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .find(|file| {
            file.file_name()
                .to_string_lossy()
                .starts_with("draft-damaged-")
        })
        .unwrap();
    assert_eq!(fs::read(backup.path()).unwrap(), b"{broken");
    assert!(draft.save(&"x".repeat(4 * 1024 * 1024)).is_err());
    assert_eq!(saved(dir.path()), "99+");
    let recovery = draft.rescue("1+\n").unwrap();
    assert_eq!(fs::read_to_string(recovery).unwrap(), "1+\n");
}

#[test]
fn a_suspended_writer_cannot_block_closing_or_truncate_the_other_draft() {
    let root = tempdir().unwrap();
    let (mut draft, _) = Draft::open(root.path());
    draft.save("100×").unwrap();
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(root.path().join("draft.lock"))
        .unwrap();
    lock.lock().unwrap();
    assert!(draft.save("100×2").is_err());
    assert_eq!(saved(root.path()), "100×");
    drop(lock);
    assert_eq!(draft.save("100×2").unwrap(), Save::Current);
}
