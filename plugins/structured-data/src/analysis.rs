use keywake_json_core::{self as json, Document, Issue, Kind};
use std::ops::Range;

#[derive(Clone, Copy)]
pub enum Token {
    Field,
    String,
    Number,
    Literal,
}
pub type Spans = Vec<(Range<usize>, Token)>;

/// Lex incomplete lines without building widget trees. Coloring has a
/// separate cap from validation so large files can still be processed.
pub fn tokens(source: &str) -> Spans {
    let mut spans = vec![];
    if source.len() > json::MAX_INPUT {
        return spans;
    }
    let mut chars = source.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        if spans.len() >= 12_000 {
            break;
        }
        let token = match ch {
            '"' => {
                while let Some((_, c)) = chars.next() {
                    if c == '\\' {
                        chars.next();
                    } else if c == '"' || c == '\n' {
                        break;
                    }
                }
                let end = chars.peek().map_or(source.len(), |p| p.0);
                if source[end..].trim_start().starts_with(':') {
                    Token::Field
                } else {
                    Token::String
                }
            }
            '-' | '0'..='9' => {
                while chars
                    .next_if(|(_, c)| matches!(c, '0'..='9' | 'e' | 'E' | '-' | '+' | '.'))
                    .is_some()
                {}
                Token::Number
            }
            't' | 'n' | 'f' => {
                while chars.next_if(|(_, c)| c.is_ascii_alphabetic()).is_some() {}
                Token::Literal
            }
            _ => continue,
        };
        spans.push((start..chars.peek().map_or(source.len(), |p| p.0), token));
    }
    spans
}

#[derive(Default)]
pub struct Analysis {
    pub folds: Vec<(usize, usize)>,
    pub error: Option<Issue>,
    pub valid: bool,
    pub first: Option<Range<usize>>,
    pub output: String,
    pub problem: Option<&'static str>,
    pub spans: [Spans; 2],
}

impl Analysis {
    pub fn run(left: &str, op: &str, expression: &str) -> Self {
        let mut state = Self::default();
        if left.is_empty() {
            return state;
        }
        if !json::within_limits(left) {
            state.problem = Some("limit");
            return state;
        }
        state.folds = folds(left);
        let value = match op {
            "ini" | "toml" | "jsonc" | "code" | "plain" | "yaml_clean" => {
                json::source::transform(left, op)
            }
            "escape" => json::escaped(left),
            "from_xml" | "from_url" | "from_yaml" => {
                json::convert::transform(left, op).and_then(|raw| {
                    Document::parse(&raw)
                        .map_err(|_| "convert_failed")?
                        .format(true)
                })
            }
            _ => {
                let Some(doc) = state.parse(left) else {
                    return state;
                };
                match op {
                    "min_escape" => doc.format(false).and_then(|v| json::escaped(&v)),
                    "to_go" | "to_java" => json::generate::generate(&doc, op == "to_java"),
                    "filter" => doc.project_located(expression).map(|(out, first)| {
                        state.first = first;
                        out
                    }),
                    "unescape" => match doc.root.kind {
                        Kind::String(s) => Ok(s),
                        _ => Err("convert_failed"),
                    },
                    "to_ts" | "to_xml" => json::convert::transform(left, op),
                    _ => Err("convert_failed"),
                }
            }
        };
        match value {
            Ok(text) if json::within_limits(&text) => {
                if matches!(
                    op,
                    "filter"
                        | "min_escape"
                        | "escape"
                        | "from_xml"
                        | "from_url"
                        | "from_yaml"
                        | "jsonc"
                ) {
                    state.spans[1] = tokens(&text);
                }
                state.output = text;
            }
            Ok(_) => state.problem = Some("limit"),
            Err(err) => state.problem = Some(err),
        }
        state
    }

    fn parse(&mut self, source: &str) -> Option<Document> {
        self.spans[0] = tokens(source);
        match Document::parse(source) {
            Ok(doc) => {
                self.valid = true;
                Some(doc)
            }
            Err(error) => {
                if error.key != "empty" {
                    self.error = Some(error);
                }
                None
            }
        }
    }
}

/// Fold indentation blocks without modifying the document. Explicit section
/// headers delimit INI/TOML even when their entries are not indented.
fn folds(source: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut stack = Vec::new();
    let mut previous = None;
    let mut section = None;
    for (i, line) in source.lines().enumerate() {
        let body = line.trim_start();
        if body.is_empty() {
            continue;
        }
        let level = line.len() - body.len();
        if body.starts_with('[')
            && body.trim_end().ends_with(']')
            && body.len() > 2
            && let Some(start) = section.replace(i)
            && i > start + 1
        {
            out.push((start, i - 1))
        }
        while stack.last().is_some_and(|&(indent, _)| indent >= level) {
            let (_, start) = stack.pop().unwrap();
            out.push((start, i - 1));
        }
        if let Some((indent, start)) = previous
            && level > indent
        {
            stack.push((indent, start));
        }
        previous = Some((level, i));
    }
    if let Some((_, last)) = previous {
        for (_, start) in stack {
            out.push((start, last))
        }
        if let Some(start) = section
            && last > start
        {
            out.push((start, last))
        }
    }
    out.sort_unstable();
    out.dedup_by_key(|v| v.0);
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_tools() {
        let result = Analysis::run("{\n  \"v\": 123456789012345678912\n}", "min_escape", "");
        assert_eq!(result.output, r#""{\"v\":123456789012345678912}""#);
        assert_eq!(result.folds, vec![(0, 1)]);
        assert_eq!(folds("a:\n  b:\n    c: 1\nd: 2"), vec![(0, 2), (1, 2)]);
    }
    #[test]
    fn projection_and_url_conversion() {
        let result = Analysis::run(
            r#"{"teams":[{"name":"甲"},{"name":"乙"}]}"#,
            "filter",
            "$.teams[*].name",
        );
        assert!(result.error.is_none());
        assert_eq!(result.output, "[\n  \"甲\",\n  \"乙\"\n]");
        let out = Analysis::run("url?a=1&a=2", "from_url", "");
        assert!(out.output.contains("\"a\""));
    }
    #[test]
    fn colors_use_valid_utf8_byte_ranges_on_partial_input() {
        let raw = r#"{"中文": "字\"符", "unfinished":"#;
        for (range, _) in tokens(raw) {
            assert!(raw.get(range).is_some());
        }
        assert!(matches!(tokens(raw)[0].1, Token::Field));
    }
}
