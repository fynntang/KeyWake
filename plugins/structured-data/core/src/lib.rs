//! Lossless JSON projection and formatting, with no GPUI dependencies.
pub mod convert;

mod filter;
pub mod generate;
mod parse;
pub mod source;

use std::ops::Range;

pub const MAX_INPUT: usize = 2 * 1024 * 1024;
pub const MAX_LINES: usize = 50_000;
const MAX_NODES: usize = 100_000;
const MAX_DEPTH: usize = 64;

#[derive(Debug)]
pub struct Document {
    pub source: String,
    pub root: Node,
}
#[derive(Debug)]
pub struct Node {
    pub span: Range<usize>,
    pub kind: Kind,
}
#[derive(Debug)]
pub enum Kind {
    Null,
    Bool(bool),
    Number,
    String(String),
    Array(Vec<Node>),
    Object(Vec<(String, Node)>),
}

/// Byte offsets match GPUI's editor. Human-facing positions count Unicode
/// characters, with the first character on a line at column one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Issue {
    pub key: &'static str,
    pub line: usize,
    pub column: usize,
    pub offset: usize,
}

impl Issue {
    fn at(text: &str, mut offset: usize, key: &'static str) -> Self {
        offset = offset.min(text.len());
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        let prefix = &text[..offset];
        let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
        let column = prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        Self {
            key,
            line,
            column,
            offset,
        }
    }
}

pub fn within_limits(text: &str) -> bool {
    text.len() <= MAX_INPUT && text.split('\n').take(MAX_LINES + 1).count() <= MAX_LINES
}

impl Document {
    /// Reflow only punctuation and whitespace. Every quoted string, escape,
    /// object key and numeric literal is copied from its original byte range.
    pub fn format(&self, pretty: bool) -> Result<String, &'static str> {
        let mut out = String::with_capacity(self.source.len());
        let mut level = 0usize;
        let mut quoted = false;
        let mut escaped = false;
        let mut last = None;
        let mut lines = 1;
        for c in self.source.chars() {
            if out.len() > MAX_INPUT || lines > MAX_LINES {
                return Err("limit");
            }
            if quoted {
                out.push(c);
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    quoted = false;
                    last = Some(c);
                }
                continue;
            }
            if c.is_ascii_whitespace() {
                continue;
            }
            let closing = matches!(c, ']' | '}');
            if closing {
                level -= 1;
            }
            if pretty {
                let opens = matches!(last, Some('[' | '{'));
                if last == Some(',') || (opens != closing) {
                    out.push('\n');
                    lines += 1;
                    for _ in 0..level {
                        out.push_str("  ");
                    }
                } else if last == Some(':') {
                    out.push(' ');
                }
            }
            out.push(c);
            if c == '"' {
                quoted = true;
            }
            if matches!(c, '[' | '{') {
                level += 1;
            }
            last = Some(c);
        }
        if out.len() > MAX_INPUT || lines > MAX_LINES {
            Err("limit")
        } else {
            Ok(out)
        }
    }
}

pub fn escaped(text: &str) -> Result<String, &'static str> {
    if !within_limits(text) {
        return Err("limit");
    }
    let value = serde_json::to_string(text).map_err(|_| "convert_failed")?;
    if within_limits(&value) {
        Ok(value)
    } else {
        Err("limit")
    }
}

#[cfg(test)]
mod tests;
