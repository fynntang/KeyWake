use super::*;

#[test]
fn validation_counts_unicode_columns_and_rejects_duplicates() {
    let err = Document::parse("{\n  \"中文\": }").unwrap_err();
    assert_eq!((err.line, err.column, err.key), (2, 9, "value"));
    assert_eq!(
        Document::parse(r#"{"a":1,"\u0061":2}"#).unwrap_err().key,
        "duplicate"
    );
    for bad in [
        "",
        "[1,]",
        "+1",
        "01",
        ".0",
        "-",
        "1e",
        "1.",
        "{} {}",
        r#""\uD800""#,
        "true // comment",
    ] {
        assert!(Document::parse(bad).is_err(), "{bad}");
    }
    let deep = format!("{}null{}", "[".repeat(90), "]".repeat(90));
    assert_eq!(Document::parse(&deep).unwrap_err().key, "limit");
}

#[test]
fn formatting_preserves_raw_escapes_and_numeric_spelling() {
    let text = r#"{"\u4e2d": [ 1.2300e+222 , "a, \"b\": c",{} , [] ] }"#;
    let doc = Document::parse(text).unwrap();
    let pretty = doc.format(true).unwrap();
    assert!(pretty.contains("\n    1.2300e+222,"));
    assert_eq!(
        Document::parse(&pretty).unwrap().format(false).unwrap(),
        r#"{"\u4e2d":[1.2300e+222,"a, \"b\": c",{},[]]}"#
    );
}

#[test]
fn nested_projection_is_not_a_script() {
    let doc =
        Document::parse(r#"{"a.b":[{"name":"甲"},{"name":null},{}],"other":[{"name":"乙"}]}"#)
            .unwrap();
    let output = doc.project("$.*[*].name").unwrap();
    assert_eq!(
        Document::parse(&output).unwrap().format(false).unwrap(),
        r#"[["甲",null],["乙"]]"#
    );
    assert_eq!(doc.project(r#"$["a.b"][0].name"#).unwrap(), r#""甲""#);
    for expr in [
        "$.map()",
        "this",
        "$[alert(1)]",
        "$.constructor()",
        "$..name",
        "$[0:3]",
    ] {
        assert_eq!(doc.project(expr), Err("bad_path"));
    }
    assert_eq!(doc.project("$.missing"), Err("no_match"));
}

#[test]
fn first_match_and_large_numbers() {
    let raw = r#"{"users":[{},{"name":1234567890123456789123456}]}"#;
    let (out, first) = Document::parse(raw)
        .unwrap()
        .project_located("$.users[*].name")
        .unwrap();
    assert_eq!(&raw[first.unwrap()], "1234567890123456789123456");
    assert!(out.contains("1234567890123456789123456"));
    let many = format!("[{}]", vec!["1"; 50001].join(","));
    assert_eq!(Document::parse(&many).unwrap().project("$"), Err("limit"));
}
