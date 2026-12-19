use super::*;
use std::fs;

fn initial() -> Book {
    Book::welcome("主页", "开始记录")
}

#[test]
fn search_opens_collapsed_ancestors_and_nonempty_folders_are_protected() {
    let mut b = initial();
    let outer = b.create(None, "文档", None).unwrap();
    let inner = b.create(Some(outer), "会议", None).unwrap();
    let note = b
        .create(Some(inner), "日程", Some("讨论 Rust 实现".into()))
        .unwrap();
    b.edit(outer).unwrap().folded = true;
    assert_eq!(b.rows("").len(), 2);
    assert_eq!(b.rows("rust"), vec![(note, 0)]);
    assert_eq!(b.rows("日程"), vec![(note, 0)]);
    b.select(note);
    assert_eq!(b.rows("").last(), Some(&(note, 2)));
    assert_eq!(b.delete(inner), Err(Error::Folder));
    b.delete(note).unwrap();
    b.delete(inner).unwrap();
    assert_eq!(b.active, Some(1));
}

#[test]
fn restore_selection_merge_independent_changes_and_protect_conflicts() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let (mut a, mut one) = Store::open(dir, initial()).unwrap();
    let id = one.create(None, "第二篇", Some(String::new())).unwrap();
    a.save(&mut one).unwrap();
    let (mut b, mut two) = Store::open(dir, initial()).unwrap();
    assert_eq!(two.active, Some(id));
    two.select(1);
    two.edit(1).unwrap().title = "新标题".into();
    one.edit(id).unwrap().body = Some("正文".into());
    a.save(&mut one).unwrap();
    b.save(&mut two).unwrap();
    assert_eq!(two.entry(id).unwrap().body.as_deref(), Some("正文"));
    let (mut c, mut three) = Store::open(dir, initial()).unwrap();
    two.edit(1).unwrap().body = Some("较新".into());
    b.save(&mut two).unwrap();
    three.edit(1).unwrap().body = Some("另一个窗口".into());
    assert_eq!(c.save(&mut three), Err(Error::Conflict));
    c.recover(&three).unwrap();
    assert_eq!(Store::open(dir, initial()).unwrap().1, two);
    fs::write(dir.join("notes.json"), "broken").unwrap();
    assert!(matches!(Store::open(dir, initial()), Err(Error::Damaged)));
}

#[test]
fn files_round_trip_utf8_and_refuse_overwriting_or_escaping() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("项目.md");
    let src = "# 标题\n\n- [ ] abc\n<script>literal</script>\n";
    export_note(&path, src).unwrap();
    assert_eq!(export_note(&path, "overwrite"), Err(Error::Exists));
    assert_eq!(
        import(&path).unwrap(),
        ("项目".to_string(), src.to_string())
    );
    assert!(export_note(&path.with_extension("exe"), "").is_err());
    assert_eq!(file_name("../nested\\escape"), "_nested_escape");
    let mut b = initial();
    let folder = b.create(None, "../root", None).unwrap();
    b.create(Some(folder), "../x", Some(src.into())).unwrap();
    export_folder(temp.path(), &b, folder).unwrap();
    assert!(export_folder(temp.path(), &b, folder).is_err());
}

#[test]
fn static_extensions_accept_only_their_supported_subset() {
    assert_eq!(preview::task_marker("- [x] 试试", 0), Some(3));
    assert_eq!(preview::task_marker("正文 [x]", 0), None);
    let edges = preview::flow("flowchart LR\nA[一] --> B(二)\nB --> C[三]").unwrap();
    assert_eq!(edges[1], ("二".into(), "三".into()));
    assert!(preview::flow("flowchart LR\nclick A callback").is_none());
    let bars =
        preview::bars(r#"{"xAxis":{"data":["A","B"]},"series":[{"type":"bar","data":[3,4]}]}"#)
            .unwrap();
    assert_eq!(bars[0], ("A".into(), 3.0));
    assert!(preview::bars("{series:alert()}").is_none());
    assert_eq!(preview::formula("E=mc^2"), "E=mc²");
    assert_eq!(preview::formula(r"\frac{1}{2}"), r"\frac{1}{2}");
}
