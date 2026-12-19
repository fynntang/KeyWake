//! Local data conversions only. No scripting, network access or entity loader.
use crate::{
    Document, Kind, MAX_DEPTH as DEPTH, MAX_INPUT as LIMIT, MAX_NODES as NODES, Node, within_limits,
};
use granit_parser::{Event, Parser, ScalarStyle, StrInput};
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashSet};

const FAIL: &str = "convert_failed";
type Result<T> = std::result::Result<T, &'static str>;

pub fn transform(source: &str, operation: &str) -> Result<String> {
    if !within_limits(source) || source.trim().is_empty() {
        return Err(FAIL);
    }
    let input = source.trim().trim_start_matches('\u{feff}');
    let mut out = Output::default();
    match operation {
        "from_url" | "from_xml" => {
            let value = if operation == "from_url" {
                params(input)?
            } else {
                xml(input)?
            };
            out.add(&serde_json::to_string(&value).map_err(|_| FAIL)?)?;
        }
        "from_yaml" => yaml(source, &mut out)?,
        "to_xml" | "to_ts" => {
            let doc = Document::parse(input).map_err(|_| FAIL)?;
            if operation == "to_ts" {
                out.add("export type Root = ")?;
                typescript(&doc.root, 0, &mut out)?;
                out.add(";")?;
            } else {
                let (name, node) = match &doc.root.kind {
                    Kind::Object(pairs) if pairs.len() == 1 && valid_tag(&pairs[0].0) => {
                        (pairs[0].0.as_str(), &pairs[0].1)
                    }
                    _ => ("root", &doc.root),
                };
                element(name, node, &doc.source, 0, &mut out)?;
            }
        }
        _ => return Err(FAIL),
    }
    if !within_limits(&out.0) {
        return Err(FAIL);
    }
    Ok(out.0)
}

// Bound the output while rendering. A very long XML element name could
// otherwise be repeated for every entry of a short JSON array.
#[derive(Default)]
struct Output(String);
impl Output {
    fn add(&mut self, part: &str) -> Result<()> {
        if part.len() > LIMIT - self.0.len() {
            return Err(FAIL);
        }
        self.0.push_str(part);
        Ok(())
    }
    fn line(&mut self, depth: usize) -> Result<()> {
        self.add("\n")?;
        self.add(&"  ".repeat(depth))
    }
    fn string(&mut self, s: &str) -> Result<()> {
        self.add(&serde_json::to_string(s).map_err(|_| FAIL)?)
    }
}

fn append(object: &mut Map<String, Value>, key: &str, value: Value) {
    match object.get_mut(key) {
        None => {
            object.insert(key.to_string(), value);
        }
        Some(Value::Array(items)) => items.push(value),
        Some(first) => *first = Value::Array(vec![first.take(), value]),
    }
}

fn decode(s: &str) -> Result<String> {
    let bytes = s.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'%'
            && !bytes
                .get(i + 1..i + 3)
                .is_some_and(|v| v.iter().all(u8::is_ascii_hexdigit))
        {
            return Err(FAIL);
        }
    }
    percent_encoding::percent_decode_str(&s.replace('+', " "))
        .decode_utf8()
        .map(|s| s.into_owned())
        .map_err(|_| FAIL)
}

fn params(input: &str) -> Result<Value> {
    let raw = input.split('#').next().ok_or(FAIL)?;
    let query = match raw.split_once('?') {
        Some((prefix, params)) if !prefix.contains('=') => params,
        _ if raw.contains('=') => raw,
        _ => return Err(FAIL),
    };
    let mut map = Map::new();
    for (n, pair) in query.split('&').filter(|p| !p.is_empty()).enumerate() {
        if n >= NODES {
            return Err(FAIL);
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        append(&mut map, &decode(key)?, Value::String(decode(value)?));
    }
    if map.is_empty() {
        return Err(FAIL);
    }
    Ok(Value::Object(map))
}

fn xml(input: &str) -> Result<Value> {
    let doc = roxmltree::Document::parse_with_options(
        input,
        roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: NODES as u32,
            entity_resolver: None,
        },
    )
    .map_err(|_| FAIL)?;
    let root = doc.root_element();
    let mut value = Map::new();
    value.insert(root.tag_name().name().into(), xml_value(root, 1)?);
    Ok(Value::Object(value))
}

fn xml_value(node: roxmltree::Node<'_, '_>, depth: usize) -> Result<Value> {
    if depth > DEPTH || node.tag_name().namespace().is_some() {
        return Err(FAIL);
    }
    let mut object = Map::new();
    for attr in node.attributes() {
        if attr.namespace().is_some() {
            return Err(FAIL);
        }
        object.insert(
            format!("@{}", attr.name()),
            Value::String(attr.value().into()),
        );
    }
    let mut text = String::new();
    let mut children = false;
    for child in node.children() {
        if child.is_text() {
            text.push_str(child.text().unwrap_or_default());
        }
        if child.is_element() {
            children = true;
            append(
                &mut object,
                child.tag_name().name(),
                xml_value(child, depth + 1)?,
            );
        }
    }
    if object.is_empty() {
        return Ok(Value::String(text));
    }
    // Grouping siblings loses the ordering of mixed text and child nodes.
    if children && !text.trim().is_empty() {
        return Err(FAIL);
    }
    if !children && !text.is_empty() {
        object.insert("#text".into(), Value::String(text));
    }
    Ok(Value::Object(object))
}

// Consume YAML events directly. In particular, numeric lexemes are never
// routed through f64, and aliases, tags and merge directives are not resolved.
type Events<'a> = Parser<'a, StrInput<'a>>;
fn next<'a>(events: &mut Events<'a>) -> Result<Event<'a>> {
    events.next().ok_or(FAIL)?.map(|(e, _)| e).map_err(|_| FAIL)
}
fn yaml(input: &str, out: &mut Output) -> Result<()> {
    let mut events = Parser::new_from_str_with_options(
        input,
        granit_parser::options! {
            emit_comments:false,flow_nesting_limit:DEPTH,block_nesting_limit:DEPTH,
        },
    );
    if !matches!(next(&mut events)?, Event::StreamStart)
        || !matches!(next(&mut events)?, Event::DocumentStart(..))
    {
        return Err(FAIL);
    }
    let root = next(&mut events)?;
    let mut left = NODES;
    yaml_value(root, &mut events, 1, &mut left, out)?;
    if !matches!(next(&mut events)?, Event::DocumentEnd)
        || !matches!(next(&mut events)?, Event::StreamEnd)
    {
        return Err(FAIL);
    }
    Ok(())
}
fn yaml_value<'a>(
    event: Event<'a>,
    events: &mut Events<'a>,
    depth: usize,
    left: &mut usize,
    out: &mut Output,
) -> Result<()> {
    if depth > DEPTH || *left == 0 {
        return Err(FAIL);
    }
    *left -= 1;
    match event {
        Event::MappingStart(_, 0, None) => {
            out.add("{")?;
            let mut keys = HashSet::new();
            loop {
                let key = next(events)?;
                if matches!(key, Event::MappingEnd) {
                    break;
                }
                let Event::Scalar(key, _, 0, None) = key else {
                    return Err(FAIL);
                };
                if key == "<<" || keys.contains(&key) {
                    return Err(FAIL);
                }
                if !keys.is_empty() {
                    out.add(",")?;
                }
                out.string(&key)?;
                out.add(":")?;
                keys.insert(key);
                yaml_value(next(events)?, events, depth + 1, left, out)?;
            }
            out.add("}")
        }
        Event::SequenceStart(_, 0, None) => {
            out.add("[")?;
            let mut first = true;
            loop {
                let item = next(events)?;
                if matches!(item, Event::SequenceEnd) {
                    break;
                }
                if !first {
                    out.add(",")?;
                }
                first = false;
                yaml_value(item, events, depth + 1, left, out)?;
            }
            out.add("]")
        }
        Event::Scalar(value, ScalarStyle::Plain, 0, None) => match value.as_ref() {
            "" | "~" | "null" | "Null" | "NULL" => out.add("null"),
            "true" | "True" | "TRUE" => out.add("true"),
            "false" | "False" | "FALSE" => out.add("false"),
            text if matches!(text.as_bytes().first(), Some(b'-' | b'0'..=b'9'))
                && serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok() =>
            {
                out.add(text)
            }
            text => out.string(text),
        },
        Event::Scalar(value, _, 0, None) => out.string(&value),
        _ => Err(FAIL),
    }
}

fn valid_tag(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c == '_' || c.is_alphabetic())
        && chars.all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn xml_escape(s: &str, out: &mut Output) -> Result<()> {
    let mut start = 0;
    for (i, c) in s.char_indices() {
        let escaped = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&apos;",
            '\r' => "&#13;",
            '\n' => "&#10;",
            '\t' => "&#9;",
            '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => return Err(FAIL),
            _ => continue,
        };
        out.add(&s[start..i])?;
        out.add(escaped)?;
        start = i + c.len_utf8();
    }
    out.add(&s[start..])
}

fn xml_scalar(node: &Node, source: &str, out: &mut Output) -> Result<()> {
    match &node.kind {
        Kind::String(s) => xml_escape(s, out),
        Kind::Number | Kind::Bool(_) => out.add(&source[node.span.clone()]),
        Kind::Null => Ok(()),
        _ => Err(FAIL),
    }
}

fn element(name: &str, node: &Node, source: &str, depth: usize, out: &mut Output) -> Result<()> {
    if depth > DEPTH || !valid_tag(name) {
        return Err(FAIL);
    }
    out.add("<")?;
    out.add(name)?;
    if let Kind::Object(pairs) = &node.kind {
        for (key, value) in pairs {
            if let Some(key) = key.strip_prefix('@') {
                if !valid_tag(key) || key == "xmlns" {
                    return Err(FAIL);
                }
                out.add(" ")?;
                out.add(key)?;
                out.add("=\"")?;
                xml_scalar(value, source, out)?;
                out.add("\"")?;
            }
        }
    }
    if matches!(node.kind, Kind::Null) {
        return out.add("/>");
    }
    out.add(">")?;
    let mut children = false;
    match &node.kind {
        Kind::Object(pairs) => {
            if let Some((_, text)) = pairs.iter().find(|(key, _)| key == "#text") {
                if pairs
                    .iter()
                    .any(|(k, _)| k != "#text" && !k.starts_with('@'))
                {
                    return Err(FAIL);
                }
                xml_scalar(text, source, out)?;
            } else {
                for (key, value) in pairs.iter().filter(|(k, _)| !k.starts_with('@')) {
                    let values = match &value.kind {
                        Kind::Array(a) if !a.is_empty() => a.as_slice(),
                        _ => std::slice::from_ref(value),
                    };
                    for item in values {
                        out.line(depth + 1)?;
                        element(key, item, source, depth + 1, out)?;
                        children = true;
                    }
                }
            }
        }
        Kind::Array(items) => {
            for item in items {
                out.line(depth + 1)?;
                element("item", item, source, depth + 1, out)?;
                children = true;
            }
        }
        _ => xml_scalar(node, source, out)?,
    }
    if children {
        out.line(depth)?;
    }
    out.add("</")?;
    out.add(name)?;
    out.add(">")
}

fn typescript(node: &Node, depth: usize, out: &mut Output) -> Result<()> {
    if depth > DEPTH {
        return Err(FAIL);
    }
    match &node.kind {
        Kind::Null => out.add("null"),
        Kind::Bool(_) => out.add("boolean"),
        Kind::Number => out.add("number"),
        Kind::String(_) => out.add("string"),
        Kind::Array(items) => {
            if items.is_empty() {
                return out.add("unknown[]");
            }
            let mut union = BTreeSet::new();
            let mut total = 0;
            for item in items {
                let mut ty = Output::default();
                typescript(item, depth + 1, &mut ty)?;
                let len = ty.0.len();
                if union.insert(ty.0) {
                    total += len;
                    if total > LIMIT {
                        return Err(FAIL);
                    }
                }
            }
            out.add("Array<")?;
            for (i, ty) in union.iter().enumerate() {
                if i > 0 {
                    out.add(" | ")?;
                }
                out.add(ty)?;
            }
            out.add(">")
        }
        Kind::Object(pairs) => {
            if pairs.is_empty() {
                return out.add("Record<string, never>");
            }
            out.add("{")?;
            for (name, child) in pairs {
                out.line(depth + 1)?;
                out.string(name)?;
                out.add(": ")?;
                typescript(child, depth + 1, out)?;
                out.add(";")?;
            }
            out.line(depth)?;
            out.add("}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(text: &str, op: &str) -> Value {
        serde_json::from_str(&transform(text, op).unwrap()).unwrap()
    }

    #[test]
    fn query_preserves_repeats_utf8_blank_fields_and_raw_strings() {
        assert_eq!(
            read(
                "https://example.org/search?q=%E6%9C%AC%E5%9C%B0+%2B&a=1&a=02&b=&token=x%3Dy#tail",
                "from_url"
            ),
            json!({"q":"本地 +","a":["1","02"],"b":"","token":"x=y"})
        );
        assert_eq!(
            read("id=99999999999999999999999&ok=true", "from_url"),
            json!({"id":"99999999999999999999999","ok":"true"})
        );
        assert_eq!(
            read("?q=path?name&flag", "from_url"),
            json!({"q":"path?name","flag":""})
        );
        for bad in ["a=%", "a=%GG", "a=%ff", "plain words"] {
            assert_eq!(transform(bad, "from_url"), Err(FAIL));
        }
    }

    #[test]
    fn xml_groups_repeated_children_and_exports_escaped_text() {
        let source =
            r#"<root id="A&amp;B"><n>01</n><n>02</n><title lang="zh">书 &lt;1&gt;</title></root>"#;
        let expected =
            json!({"root":{"@id":"A&B","n":["01","02"],"title":{"@lang":"zh","#text":"书 <1>"}}});
        assert_eq!(read(source, "from_xml"), expected);
        let back = transform(&expected.to_string(), "to_xml").unwrap();
        assert!(back.contains(r#"id="A&amp;B""#));
        assert_eq!(read(&back, "from_xml"), expected);
        let number = "123456789012345678901234567890.0012345678900";
        assert_eq!(
            transform(&format!("{{\"size\":{number}}}"), "to_xml").unwrap(),
            format!("<size>{number}</size>")
        );
        for bad in [
            r#"{"bad key":"a"}"#,
            r#"{"a":"\u0001"}"#,
            r#"{"a":"1","a":"2"}"#,
        ] {
            assert_eq!(transform(bad, "to_xml"), Err(FAIL));
        }
    }

    #[test]
    fn xml_rejects_dtd_undefined_entities_mixed_content_and_namespaces() {
        for bad in [
            r#"<!DOCTYPE t [<!ENTITY item SYSTEM "https://example.org/">]><t>&item;</t>"#,
            "<!DOCTYPE t><t/>",
            "<t>&unknown;</t>",
            "<t>a<b/>c</t>",
            "<t xmlns='urn:something'/>",
        ] {
            assert_eq!(transform(bad, "from_xml"), Err(FAIL));
        }
    }

    #[test]
    fn yaml_preserves_exact_numbers_strings_blocks_and_structures() {
        let output=transform("source: 测试 # comment\nitems:\n  - [true, null, '003', \"false\"]\n  - {n: 12345678901234567890123456789.00400e3}\ntext: |\n  hello\n  world\n","from_yaml").unwrap();
        assert!(output.contains("12345678901234567890123456789.00400e3"));
        let value: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(value["source"], "测试");
        assert_eq!(value["items"][0], json!([true, null, "003", "false"]));
        assert_eq!(value["text"], "hello\nworld\n");
    }

    #[test]
    fn yaml_refuses_tags_aliases_duplicate_keys_and_multiple_documents() {
        for bad in [
            "x: !include ./sample.yaml",
            "x: &a [1]\ny: *a",
            "a: 1\na: 2",
            "a: 1\n---\nb: 2",
            "x: !!str 2",
            "a: [1,2",
        ] {
            assert_eq!(transform(bad, "from_yaml"), Err(FAIL), "{bad}");
        }
    }

    #[test]
    fn typescript_quotes_keys_deduplicates_union_members_and_never_runs_source() {
        let ts = transform(
            r#"{"new key":[12,1,null,true,"value"],"q\"":[],"data":{"empty":null}}"#,
            "to_ts",
        )
        .unwrap();
        assert!(ts.starts_with("export type Root = {"));
        assert!(ts.contains(r#""new key": Array<boolean | null | number | string>"#));
        assert!(ts.contains(r#""q\"": unknown[]"#));
        assert!(ts.contains(r#""empty": null"#));
        assert_eq!(transform("alert(0)", "to_ts"), Err(FAIL));
        assert_eq!(transform("{}", "run"), Err(FAIL));
    }

    #[test]
    fn conversion_resource_limits_apply_to_inputs_depth_and_expanded_output() {
        assert_eq!(transform(&"a".repeat(LIMIT + 1), "from_url"), Err(FAIL));
        let xml = format!(
            "{}text{}",
            "<n>".repeat(DEPTH + 1),
            "</n>".repeat(DEPTH + 1)
        );
        assert_eq!(transform(&xml, "from_xml"), Err(FAIL));
        let yaml = format!("a: {}1{}", "[".repeat(DEPTH + 1), "]".repeat(DEPTH + 1));
        assert_eq!(transform(&yaml, "from_yaml"), Err(FAIL));
        let many = format!(
            "{{\"top\":{{\"{}\":[{}0]}}}}",
            "x".repeat(2048),
            "0,".repeat(600)
        );
        assert_eq!(transform(&many, "to_xml"), Err(FAIL));
    }
}
