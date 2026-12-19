use super::*;
enum Step {
    Key(String),
    Index(usize),
    All,
}

fn path(expression: &str) -> Option<Vec<Step>> {
    let mut input = expression.trim();
    if input.len() > 1024 || !input.starts_with('$') {
        return None;
    }
    input = &input[1..];
    let mut steps = vec![];
    while !input.is_empty() {
        if steps.len() >= MAX_DEPTH {
            return None;
        }
        if let Some(rest) = input.strip_prefix('.') {
            let n = rest.find(['.', '[']).unwrap_or(rest.len());
            let key = &rest[..n];
            input = &rest[n..];
            steps.push(if key == "*" {
                Step::All
            } else if !key.is_empty()
                && key
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
            {
                Step::Key(key.to_owned())
            } else {
                return None;
            });
        } else {
            let rest = input.strip_prefix('[')?;
            if rest.starts_with('"') {
                let mut stream = serde_json::Deserializer::from_str(rest).into_iter::<String>();
                steps.push(Step::Key(stream.next()?.ok()?));
                input = rest[stream.byte_offset()..].strip_prefix(']')?;
            } else {
                let (index, tail) = rest.split_once(']')?;
                input = tail;
                steps.push(if matches!(index, "" | "*") {
                    Step::All
                } else if index.bytes().all(|b| b.is_ascii_digit()) {
                    Step::Index(index.parse().ok()?)
                } else {
                    return None;
                });
            }
        }
    }
    Some(steps)
}

/// Projection preserves each wildcard level. Absent fields are skipped,
/// but explicit null values remain in the result.
fn emit(
    doc: &Document,
    node: &Node,
    steps: &[Step],
    out: &mut String,
    first: &mut Option<Range<usize>>,
) -> Result<bool, &'static str> {
    if out.len() > MAX_INPUT {
        return Err("limit");
    }
    let Some((step, more)) = steps.split_first() else {
        first.get_or_insert_with(|| node.span.clone());
        out.push_str(&doc.source[node.span.clone()]);
        return Ok(true);
    };
    match (step, &node.kind) {
        (Step::Index(i), Kind::Array(items)) => match items.get(*i) {
            Some(value) => emit(doc, value, more, out, first),
            None => Ok(false),
        },
        (Step::Key(key), Kind::Object(items)) => match items.iter().find(|(k, _)| k == key) {
            Some((_, value)) => emit(doc, value, more, out, first),
            None => Ok(false),
        },
        (Step::All, Kind::Object(_) | Kind::Array(_)) => {
            out.push('[');
            let mut comma = false;
            let mut visit = |n: &Node| -> Result<(), &'static str> {
                let start = out.len();
                if comma {
                    out.push(',');
                }
                if emit(doc, n, more, out, first)? {
                    comma = true;
                } else {
                    out.truncate(start);
                }
                Ok(())
            };
            match &node.kind {
                Kind::Object(values) => {
                    for (_, v) in values {
                        visit(v)?;
                    }
                }
                Kind::Array(values) => {
                    for v in values {
                        visit(v)?;
                    }
                }
                _ => unreachable!(),
            }
            out.push(']');
            Ok(true)
        }
        _ => Ok(false),
    }
}

impl Document {
    pub fn project(&self, expression: &str) -> Result<String, &'static str> {
        self.project_located(expression).map(|v| v.0)
    }
    pub fn project_located(
        &self,
        expression: &str,
    ) -> Result<(String, Option<Range<usize>>), &'static str> {
        let mut first = None;
        let steps = path(expression).ok_or("bad_path")?;
        if steps.is_empty() {
            return Ok((self.format(true)?, None));
        }
        let mut out = String::new();
        if !emit(self, &self.root, &steps, &mut out, &mut first)? {
            return Err("no_match");
        }
        Ok((
            Self::parse(&out).map_err(|err| err.key)?.format(true)?,
            first,
        ))
    }
}
