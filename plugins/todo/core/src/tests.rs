use super::*;
use tempfile::tempdir;

#[test]
fn edits_completion_notes_and_deletion_survive_reopening() {
    let dir = tempdir().unwrap();
    let load = || List::load(dir.path()).unwrap();
    let mut list = load();
    assert!(list.items().is_empty());
    assert!(!dir.path().join("tasks.json").exists());
    assert_eq!(
        list.add("  ", Bucket::Pending, Split::Lines),
        Err(Error::Empty)
    );
    list.add(" 买咖啡 ", Bucket::Pending, Split::Lines).unwrap();
    assert_eq!(load().items()[0].title, "买咖啡");
    list.edit(&load().items()[0], "咖啡豆", "周五\nArabica", None)
        .unwrap();
    let item = load().items()[0].clone();
    assert!(item.matches("咖啡") && item.matches("arabica") && !item.matches("牛奶"));
    list.toggle(&item).unwrap();
    assert!(load().items()[0].done);
    list.toggle(&load().items()[0]).unwrap();
    assert_eq!(load().items(), std::slice::from_ref(&item));
    list.remove(&item).unwrap();
    assert!(load().items().is_empty());
}

#[test]
fn separate_windows_merge_new_items_and_reject_stale_edits() {
    let dir = tempdir().unwrap();
    let mut a = List::load(dir.path()).unwrap();
    let mut b = List::load(dir.path()).unwrap();
    a.add("相同标题", Bucket::Pending, Split::Lines).unwrap();
    let old = a.items()[0].clone();
    b.add("相同标题", Bucket::Pending, Split::Lines).unwrap();
    assert_ne!(old.id, b.items()[0].id);
    b.edit(&old, "新标题", "未完成", None).unwrap();
    assert_eq!(a.remove(&old), Err(Error::Conflict));
    assert_eq!(a.edit(&old, "覆盖", "", None), Err(Error::Conflict));
    assert_eq!(a.items(), b.items());
    assert_eq!(a.items()[1].title, "新标题");
}

#[test]
fn bad_input_and_storage_do_not_replace_the_last_valid_data() {
    let dir = tempdir().unwrap();
    let mut list = List::load(dir.path()).unwrap();
    list.add("保留", Bucket::Pending, Split::Lines).unwrap();
    let path = dir.path().join("tasks.json");
    let before = fs::read(&path).unwrap();
    assert_eq!(
        list.add(&"字".repeat(201), Bucket::Pending, Split::Lines),
        Err(Error::Limit)
    );
    // Newlines denote separate tasks during batch entry, but are invalid inside one title.
    let original = list.items()[0].clone();
    assert_eq!(list.edit(&original, "分\n行", "", None), Err(Error::Limit));
    let lock = File::options()
        .write(true)
        .open(dir.path().join("tasks.lock"))
        .unwrap();
    lock.lock().unwrap();
    assert_eq!(
        list.add("被锁", Bucket::Pending, Split::Lines),
        Err(Error::Storage)
    );
    drop(lock);
    assert_eq!(fs::read(&path).unwrap(), before);
    fs::write(&path, b"damaged").unwrap();
    assert!(matches!(List::load(dir.path()), Err(Error::Damaged)));
    assert_eq!(
        list.add("不覆盖", Bucket::Pending, Split::Lines),
        Err(Error::Damaged)
    );
    assert_eq!(fs::read(&path).unwrap(), b"damaged");
    assert_eq!(list.items()[0].title, "保留");
}

#[test]
fn preview_and_batch_commit_have_the_same_order_and_group() {
    let dir = tempdir().unwrap();
    let mut list = List::load(dir.path()).unwrap();
    list.save_group(None, "项目").unwrap();
    let group = list.groups()[0].clone();
    assert_eq!(list.save_group(None, "项目"), Err(Error::Group));
    let bucket = Bucket::Group(group.id);
    let input = "\r\n校对说明\r\n检查链接\r\n \r\n准备截图\r\n";
    assert_eq!(parse(input, Split::Lines).len(), 3);
    assert_eq!(parse(input, Split::Paragraphs).len(), 2);
    list.add(input, bucket, Split::Paragraphs).unwrap();
    assert_eq!(list.items()[0].title, "校对说明");
    assert_eq!(list.items()[0].note, "检查链接");
    assert_eq!(list.items()[1].title, "准备截图");
    assert!(list.items().iter().all(|item| bucket.contains(item)));
    let first = list.items()[0].clone();
    list.toggle(&first).unwrap();
    assert!(list.items()[0].completed_at.is_some());
    list.save_group(Some(&group), "新名称").unwrap();
    assert_eq!(list.remove_group(&group), Err(Error::Conflict));
    let renamed = list.groups()[0].clone();
    list.remove_group(&renamed).unwrap();
    let reopened = List::load(dir.path()).unwrap();
    assert!(reopened.groups().is_empty());
    assert_eq!(reopened.items().len(), 2);
    assert!(reopened.items().iter().all(|i| i.group.is_none()));
    assert_eq!(
        list.add("旧便签", bucket, Split::Lines),
        Err(Error::Conflict)
    );
}

#[test]
fn invalid_batch_inserts_nothing() {
    let dir = tempdir().unwrap();
    let mut list = List::load(dir.path()).unwrap();
    let text = format!("有效\n{}", "a".repeat(201));
    assert_eq!(
        list.add(&text, Bucket::Pending, Split::Lines),
        Err(Error::Limit)
    );
    assert!(list.items().is_empty());
    assert!(!dir.path().join("tasks.json").exists());
}
