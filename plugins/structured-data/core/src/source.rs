use crate::{Document, MAX_INPUT, within_limits};
use std::{io::Read, path::Path};
type Result<T> = std::result::Result<T, &'static str>;

pub fn open(path: &Path) -> Result<(String, &'static str)> {
    let meta = path.symlink_metadata().map_err(|_| "open_error")?;
    if !meta.is_file() {
        return Err("open_error");
    }
    if meta.len() > MAX_INPUT as u64 {
        return Err("limit");
    }
    let mut raw = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_INPUT as u64 + 1).read_to_string(&mut raw))
        .map_err(|_| "open_error")?;
    if raw.contains('\0') {
        return Err("open_error");
    }
    if !within_limits(&raw) {
        return Err("limit");
    }
    if raw.starts_with('\u{feff}') {
        raw.remove(0);
    }
    let op = match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "json" => "filter",
        "jsonc" => "jsonc",
        "yaml" | "yml" => "from_yaml",
        "xml" => "from_xml",
        "toml" => "toml",
        "ini" | "cfg" => "ini",
        "proto" | "go" | "java" | "c" | "cpp" => "code",
        _ => "plain",
    };
    Ok((raw, op))
}

// Replace comments with whitespace so that quoted strings, source line numbers,
// and byte offsets remain intact. Do not treat unquoted URL schemes as comments.
fn slash_comments(raw: &str, json: bool) -> Result<String> {
    let mut bytes = raw.as_bytes().to_vec();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' || (!json && matches!(b, b'\'' | b'\x60')) {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b {
                    break;
                }
                if bytes[i] == b'\\' && b != b'\x60' {
                    i += 1
                }
                i += 1;
            }
            if i >= bytes.len() {
                return Err("unsupported");
            }
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            if i > 0 && bytes[i - 1] == b':' {
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1
                }
                continue;
            }
            while i < bytes.len() && !matches!(bytes[i], b'\n' | b'\r') {
                bytes[i] = b' ';
                i += 1;
            }
            continue;
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && &bytes[i..i + 2] != b"*/" {
                i += 1;
            }
            if i + 1 >= bytes.len() {
                return Err("unsupported");
            }
            i += 2;
            for b in &mut bytes[start..i] {
                if !matches!(*b, b'\n' | b'\r') {
                    *b = b' '
                }
            }
            continue;
        }
        i += 1;
    }
    String::from_utf8(bytes).map_err(|_| "unsupported")
}
pub fn jsonc(raw: &str) -> Result<String> {
    let mut bytes = slash_comments(raw, true)?.into_bytes();
    let mut quoted = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if quoted => i += 1,
            b'"' => quoted = !quoted,
            b',' if !quoted => {
                if matches!(
                    bytes[i + 1..].iter().find(|b| !b.is_ascii_whitespace()),
                    Some(b']' | b'}')
                ) {
                    bytes[i] = b' ';
                }
            }
            _ => {}
        }
        i += 1;
    }
    let clean = String::from_utf8(bytes).map_err(|_| "unsupported")?;
    Document::parse(&clean)
        .map_err(|_| "convert_failed")?
        .format(true)
}

fn ini(raw: &str) -> Result<String> {
    let mut result = String::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.starts_with([';', '#']) {
            continue;
        }
        if line.is_empty() || line.starts_with('[') && line.ends_with(']') {
            result.push_str(line)
        } else if let Some((key, value)) = line.split_once('=') {
            result.push_str(key.trim());
            result.push_str(" = ");
            result.push_str(value.trim())
        } else {
            return Err("unsupported");
        }
        result.push('\n')
    }
    Ok(result)
}

fn yaml_comments(raw: &str) -> Result<String> {
    // Never rewrite a block scalar or quoted continuation. Accept a cleaned
    // version only when it parses to exactly the same values.
    let before = crate::convert::transform(raw, "from_yaml")?;
    let mut result = String::new();
    for line in raw.split_inclusive('\n') {
        let mut quote = None;
        let mut esc = false;
        let mut whitespace = true;
        let mut end = line.len();
        for (i, c) in line.char_indices() {
            if esc {
                esc = false;
                continue;
            }
            if let Some(q) = quote {
                if c == q {
                    quote = None;
                } else if q == '"' && c == '\\' {
                    esc = true;
                }
            } else if c == '#' && whitespace {
                end = i;
                break;
            } else if matches!(c, '\'' | '"') {
                quote = Some(c);
            }
            whitespace = c.is_whitespace();
        }
        result.push_str(&line[..end]);
        if end != line.len() && line.ends_with('\n') {
            result.push('\n')
        }
    }
    if crate::convert::transform(&result, "from_yaml").as_ref() != Ok(&before) {
        return Err("unsupported");
    }
    Ok(result)
}

pub fn transform(raw: &str, op: &str) -> Result<String> {
    if !within_limits(raw) {
        return Err("limit");
    }
    let out = match op {
        "ini" => ini(raw)?,
        "code" => slash_comments(raw, false)?,
        "jsonc" => jsonc(raw)?,
        "yaml_clean" => yaml_comments(raw)?,
        "toml" => {
            toml::to_string_pretty(&raw.parse::<toml::Table>().map_err(|_| "convert_failed")?)
                .map_err(|_| "convert_failed")?
        }
        "plain" => return Err("unsupported"),
        _ => return Err("unsupported"),
    };
    if !within_limits(&out) {
        return Err("limit");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn samples() {
        let source = r#"{"url":"https://x//a","str":"\"/*ok*/",/*x*/"v":1234567890123456789,}"#;
        let out = jsonc(source).unwrap();
        assert!(
            out.contains("https://x//a")
                && out.contains("/*ok*/")
                && out.contains("1234567890123456789")
        );
        assert!(jsonc("{/*").is_err());
        assert!(
            transform("x = 'https://t/#ok' # no", "toml")
                .unwrap()
                .contains("#ok")
        );
        assert_eq!(ini("; no\n[x]\na=abc#1\n").unwrap(), "[x]\na = abc#1\n");
        let proto = "message X { /* no */ string url = 1; } // no";
        assert!(!transform(proto, "code").unwrap().contains("no"));
        assert_eq!(
            yaml_comments("a:\n  b: \"#ok\" # note\n").unwrap(),
            "a:\n  b: \"#ok\" \n"
        );
        assert!(yaml_comments("x: |\n  #not a comment\n").is_err());
    }
    #[test]
    fn read_only_open() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sample.JSONC");
        std::fs::write(&file, "{\r\n// x\r\n}").unwrap();
        assert_eq!(open(&file).unwrap(), ("{\r\n// x\r\n}".into(), "jsonc"));
    }
}
