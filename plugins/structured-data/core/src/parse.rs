use super::*;
use std::collections::HashSet;

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    count: usize,
}

impl Document {
    pub fn parse(text: &str) -> Result<Self, Issue> {
        if !within_limits(text) {
            return Err(Issue::at(text, 0, "limit"));
        }
        let mut parser = Parser {
            text,
            pos: 0,
            count: 0,
        };
        parser.ws();
        if parser.peek().is_none() {
            return Err(parser.err("empty"));
        }
        let root = parser.value(0)?;
        parser.ws();
        if parser.peek().is_some() {
            return Err(parser.err("trailing"));
        }
        Ok(Self {
            source: text.to_string(),
            root,
        })
    }
}

impl Parser<'_> {
    fn err(&self, key: &'static str) -> Issue {
        Issue::at(self.text, self.pos, key)
    }
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }
    fn take(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }
    fn value(&mut self, depth: usize) -> Result<Node, Issue> {
        self.ws();
        let start = self.pos;
        self.count += 1;
        if depth > MAX_DEPTH || self.count > MAX_NODES {
            return Err(self.err("limit"));
        }
        let kind = match self.peek() {
            Some(b'{') => {
                self.pos += 1;
                self.ws();
                let mut entries = vec![];
                let mut keys = HashSet::new();
                if !self.take(b'}') {
                    loop {
                        self.ws();
                        let offset = self.pos;
                        if self.peek() != Some(b'"') {
                            return Err(self.err("key"));
                        }
                        let name = self.string()?;
                        if !keys.insert(name.clone()) {
                            return Err(Issue::at(self.text, offset, "duplicate"));
                        }
                        self.ws();
                        if !self.take(b':') {
                            return Err(self.err("colon"));
                        }
                        entries.push((name, self.value(depth + 1)?));
                        self.ws();
                        if self.take(b'}') {
                            break;
                        }
                        if !self.take(b',') {
                            return Err(self.err("separator"));
                        }
                    }
                }
                Kind::Object(entries)
            }
            Some(b'[') => {
                self.pos += 1;
                self.ws();
                let mut entries = vec![];
                if !self.take(b']') {
                    loop {
                        entries.push(self.value(depth + 1)?);
                        self.ws();
                        if self.take(b']') {
                            break;
                        }
                        if !self.take(b',') {
                            return Err(self.err("separator"));
                        }
                    }
                }
                Kind::Array(entries)
            }
            Some(b'"') => Kind::String(self.string()?),
            Some(b'-' | b'0'..=b'9') => {
                self.number()?;
                Kind::Number
            }
            Some(b'n') => {
                self.literal(b"null")?;
                Kind::Null
            }
            Some(b't') => {
                self.literal(b"true")?;
                Kind::Bool(true)
            }
            Some(b'f') => {
                self.literal(b"false")?;
                Kind::Bool(false)
            }
            _ => return Err(self.err("value")),
        };
        Ok(Node {
            span: start..self.pos,
            kind,
        })
    }
    fn literal(&mut self, text: &[u8]) -> Result<(), Issue> {
        for &byte in text {
            if !self.take(byte) {
                return Err(self.err("value"));
            }
        }
        Ok(())
    }
    fn string(&mut self) -> Result<String, Issue> {
        let start = self.pos;
        self.pos += 1;
        while let Some(c) = self.peek() {
            if c < 32 {
                return Err(self.err("string"));
            }
            self.pos += 1;
            if c == b'"' {
                let raw = &self.text[start..self.pos];
                return serde_json::from_str(raw).map_err(|err| {
                    Issue::at(self.text, start + err.column().saturating_sub(1), "string")
                });
            }
            if c == b'\\' {
                if self.peek().is_none_or(|x| x < 32) {
                    return Err(self.err("string"));
                }
                self.pos += 1;
            }
        }
        Err(self.err("string"))
    }
    fn digits(&mut self) -> Result<(), Issue> {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if start == self.pos {
            Err(self.err("number"))
        } else {
            Ok(())
        }
    }
    fn number(&mut self) -> Result<(), Issue> {
        self.take(b'-');
        if self.take(b'0') {
            if self.peek().is_some_and(|c| c.is_ascii_digit()) {
                return Err(self.err("number"));
            }
        } else {
            self.digits()?;
        }
        if self.take(b'.') {
            self.digits()?;
        }
        if self.take(b'e') || self.take(b'E') {
            if !self.take(b'+') {
                self.take(b'-');
            }
            let exponent = self.pos;
            self.digits()?;
            if self.pos - exponent > 1024 {
                return Err(self.err("limit"));
            }
        }
        Ok(())
    }
}
