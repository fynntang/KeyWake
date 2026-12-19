use jiff::{civil::date, tz::TimeZone};
use scratchpad_history::{History, same_day, timestamp};
use std::{fs, thread};
use tempfile::tempdir;

#[test]
fn snapshots_keep_notes_variables_and_blank_lines() {
    let dir = tempdir().unwrap();
    let (mut history, failed) = History::load(dir.path());
    assert!(!failed && history.entries().is_empty());
    let text = "采购计划\n单价 = 8.5\n\n单价 × 3\n12+";
    let results = vec![None, Some("8.5".into()), None, Some("25.5".into()), None];
    assert!(history.save(text, results.clone()));
    assert!(history.save("1+2", vec![Some("3".into())]));
    assert!(history.save(text, results.clone()));
    let (restored, failed) = History::load(dir.path());
    assert!(!failed);
    assert_eq!(restored.entries().len(), 2);
    let latest = &restored.entries()[0];
    assert_eq!(latest.text, text);
    assert_eq!(latest.results, results);
    assert_eq!(latest.label().len(), 16);
    assert_eq!(restored.entries()[1].text, "1+2");
}

#[test]
fn limits_and_drafts() {
    let dir = tempdir().unwrap();
    let (mut history, _) = History::load(dir.path());
    assert!(!history.save("", vec![None]));
    assert!(history.save(" ", vec![None]));
    assert!(history.save("3+", vec![None]));
    assert!(history.save("仅备注\n待填金额", vec![None, None]));
    let (restored, failed) = History::load(dir.path());
    assert!(!failed);
    assert_eq!(restored.entries()[0].text, "仅备注\n待填金额");
    assert_eq!(restored.entries()[1].results, vec![None]);
    assert!(!history.save("3+4\n5+6", vec![Some("7".into())]));
    assert!(!history.save("1\n", vec![Some("1".into())]));
    assert!(history.save("1\n", vec![Some("1".into()), None]));
    assert!(!history.save("1", vec![Some("1".repeat(128 * 1024))]));
    assert!(!history.save(&"1".repeat(128 * 1024), vec![Some("1".into())]));
    for i in 1..=55 {
        assert!(history.save(&i.to_string(), vec![Some(i.to_string())]));
    }
    assert_eq!(history.entries().len(), 50);
    assert_eq!(history.entries()[0].text, "55");
    assert_eq!(history.entries()[49].text, "6");
}

#[test]
fn concurrent_writers_reload_before_saving_and_after_clear() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    let (mut stale, _) = History::load(dir);
    assert!(stale.save("1+1", vec![Some("2".into())]));
    thread::scope(|scope| {
        for i in 1..=8 {
            let (mut writer, failed) = History::load(dir);
            assert!(!failed);
            scope.spawn(move || assert!(writer.save(&i.to_string(), vec![Some(i.to_string())])));
        }
    });
    let (mut merged, failed) = History::load(dir);
    assert!(!failed);
    assert_eq!(merged.entries().len(), 9);
    assert!(merged.clear());
    assert!(stale.save("3+4", vec![Some("7".into())]));
    assert_eq!(History::load(dir).0.entries().len(), 1);
}

#[test]
fn damaged_history_is_never_overwritten_even_by_an_older_instance() {
    let dir = tempdir().unwrap();
    let (mut writer, _) = History::load(dir.path());
    let file = dir.path().join("history.json");
    for bad in ["[", r#"[{"text":"1","results":[],"saved_at":1}]"#] {
        fs::write(&file, bad).unwrap();
        let (mut other, failed) = History::load(dir.path());
        assert!(failed);
        assert!(!writer.save("1", vec![Some("1".into())]));
        assert!(!writer.autosave("a", "2", vec![None], timestamp()));
        assert!(!other.clear());
        assert_eq!(fs::read_to_string(&file).unwrap(), bad);
    }
}

fn midnight() -> u64 {
    TimeZone::system()
        .to_timestamp(date(2024, 1, 16).at(0, 0, 0, 0))
        .unwrap()
        .as_second() as u64
}

#[test]
fn daily_revisions_use_the_local_edit_time_and_keep_same_second_order() {
    let dir = tempdir().unwrap();
    let mut writer = History::writer(dir.path());
    let cut = midnight();
    assert!(!same_day(cut - 1, cut));
    assert!(same_day(cut, cut + 60));
    assert!(!same_day(u64::MAX, cut));
    // An older day's pending edit is flushed after today's edit.
    assert!(writer.autosave("a", "100×2", vec![Some("200".into())], cut));
    assert!(writer.autosave("a", "100×", vec![None], cut - 1));
    assert!(writer.autosave("b", "100×2", vec![Some("200".into())], cut));
    assert!(writer.autosave("a", "200×2", vec![Some("400".into())], cut));
    assert!(writer.autosave("c", "备注", vec![None], cut - 2));

    let (restored, failed) = History::load(dir.path());
    assert!(!failed);
    let entries = restored.entries();
    assert_eq!(entries.len(), 4);
    assert!(entries.iter().all(|entry| entry.automatic()));
    assert_eq!(entries[0].text, "200×2");
    assert_eq!(entries[0].results, [Some("400".into())]);
    assert_eq!(entries[0].saved_at, cut);
    assert_eq!(entries[0].day(), "2024-01-16");
    assert_eq!(entries[0].clock(), "00:00");
    assert_eq!(entries[1].text, "100×2");
    assert_eq!(entries[1].day(), entries[0].day());
    assert_eq!(entries[2].text, "100×");
    assert_eq!(entries[2].label(), "2024-01-15 23:59");
    assert_eq!(entries[3].text, "备注");
    assert_eq!(entries[3].day(), entries[2].day());
}

#[test]
fn automatic_writes_keep_whitespace_notes_and_unfinished_expressions() {
    let dir = tempdir().unwrap();
    let mut writer = History::writer(dir.path());
    let at = midnight();
    for text in [" ", "\n\n", "备注", "价格 = 42\n\n价格 ×\n"] {
        let rows = vec![None; text.split('\n').count()];
        assert!(writer.autosave("a", text, rows.clone(), at));
        let (read, failed) = History::load(dir.path());
        assert!(!failed);
        assert_eq!(read.entries().len(), 1);
        assert_eq!(read.entries()[0].text, text);
        assert_eq!(read.entries()[0].results, rows);
    }
    let file = dir.path().join("history.json");
    let before = fs::read(&file).unwrap();
    assert!(!writer.autosave("a", "", vec![None], at));
    assert!(!writer.autosave("", "text", vec![None], at));
    assert!(!writer.autosave("a", "a\n", vec![None], at));
    assert!(!writer.autosave("a", "a", vec![None], u64::MAX));
    // JSON escaping can exceed the byte limit even for small raw text.
    assert!(!writer.autosave("a", &"\0".repeat(23_000), vec![None], at));
    assert!(!writer.autosave("a", "a", vec![Some("x".repeat(128 * 1024))], at));
    assert_eq!(fs::read(file).unwrap(), before);
}

#[test]
fn manual_snapshots_remain_separate_from_automatic_and_previous_days() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("history.json");
    let old = r#"[{"text":"1+1","results":["2"],"saved_at":1}]"#;
    fs::write(&file, old).unwrap();
    let (mut writer, failed) = History::load(dir.path());
    assert!(!failed);
    assert!(!writer.entries()[0].automatic());
    assert_eq!(fs::read_to_string(&file).unwrap(), old);
    assert!(writer.autosave("a", "1+1", vec![Some("2".into())], timestamp()));
    assert!(writer.save("1+1", vec![Some("2".into())]));
    assert!(writer.save("1+1", vec![Some("2".into())]));
    let (read, failed) = History::load(dir.path());
    assert!(!failed);
    assert_eq!(read.entries().len(), 3);
    assert!(!read.entries()[0].automatic());
    assert!(read.entries()[1].automatic());
    assert_eq!(read.entries()[2].saved_at, 1);
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(json.as_array().unwrap().len(), 3);
    assert!(json[0].get("page").is_none());
    assert_eq!(json[1]["page"], "a");
    assert_eq!(
        json[2],
        serde_json::from_str::<serde_json::Value>(old).unwrap()[0]
    );
    assert!(writer.clear());
    assert!(History::load(dir.path()).0.entries().is_empty());
}

#[test]
fn stale_writer_cannot_replace_a_later_edit_or_revive_removed_pages() {
    let dir = tempdir().unwrap();
    let mut first = History::writer(dir.path());
    let mut second = History::writer(dir.path());
    let t = midnight();
    assert!(first.autosave("p", "first", vec![None], t));
    assert!(second.autosave("p", "latest", vec![None], t + 2));
    assert!(first.autosave("p", "late flush", vec![None], t + 1));
    assert_eq!(first.entries()[0].text, "latest");
    assert_eq!(History::load(dir.path()).0.entries()[0].text, "latest");
    assert!(second.clear());
    assert!(first.autosave("q", "new", vec![None], t + 3));
    assert_eq!(first.entries().len(), 1);
    assert_eq!(first.entries()[0].text, "new");
}

#[test]
fn mixed_history_keeps_the_latest_fifty_entries_by_edit_time() {
    let dir = tempdir().unwrap();
    let mut writer = History::writer(dir.path());
    assert!(writer.save("snapshot", vec![None]));
    for i in (1..=52).rev() {
        assert!(writer.autosave(&i.to_string(), "a", vec![None], midnight() + i));
    }
    let (read, failed) = History::load(dir.path());
    assert!(!failed);
    assert_eq!(read.entries().len(), 50);
    assert_eq!(read.entries()[0].text, "snapshot");
    assert_eq!(read.entries()[1].saved_at, midnight() + 52);
    assert_eq!(read.entries()[49].saved_at, midnight() + 4);
}

#[test]
fn busy_history_lock_does_not_overwrite_previous_file() {
    let dir = tempdir().unwrap();
    let mut writer = History::writer(dir.path());
    assert!(writer.save("old", vec![None]));
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(dir.path().join("history.lock"))
        .unwrap();
    lock.lock().unwrap();
    assert!(!writer.autosave("a", "new", vec![None], timestamp()));
    assert_eq!(History::load(dir.path()).0.entries()[0].text, "old");
    drop(lock);
    assert!(writer.autosave("a", "new", vec![None], timestamp()));
    assert_eq!(writer.entries().len(), 2);
}

#[test]
fn manual_snapshots_keep_distinct_results_of_the_same_expression() {
    let dir = tempdir().unwrap();
    let mut writer = History::writer(dir.path());
    for n in ["0.4", "0.7", "0.7"] {
        assert!(writer.save("random()", vec![Some(n.into())]));
    }
    assert_eq!(writer.entries().len(), 2);
    assert_eq!(writer.entries()[1].results[0].as_deref(), Some("0.4"));
}
