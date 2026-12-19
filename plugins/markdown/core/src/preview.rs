//! Intentionally small, declarative subsets. No HTML engine, external
//! resources, expression evaluation or script execution.
use serde_json::Value;

pub fn bars(source: &str) -> Option<Vec<(String, f64)>> {
    let doc: Value = serde_json::from_str(source).ok()?;
    let series = doc["series"].as_array()?;
    let [series] = series.as_slice() else {
        return None;
    };
    if series["type"] != "bar" {
        return None;
    }
    let labels = doc["xAxis"]["data"].as_array()?;
    let values = series["data"].as_array()?;
    if !(1..=16).contains(&values.len()) || values.len() != labels.len() {
        return None;
    }
    labels
        .iter()
        .zip(values)
        .map(|(label, value)| {
            let n = value.as_f64()?;
            let text = label.as_str()?;
            (n.is_finite() && (0.0..=1e12).contains(&n) && text.len() <= 80)
                .then(|| (text.into(), n))
        })
        .collect()
}

pub fn flow(source: &str) -> Option<Vec<(String, String)>> {
    let mut lines = source
        .split(['\n', ';'])
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let (kind, dir) = lines.next()?.split_once(' ')?;
    if !matches!(kind, "graph" | "flowchart") || !matches!(dir.trim(), "LR" | "TD" | "TB") {
        return None;
    }
    let mut labels = std::collections::HashMap::new();
    let mut edges = vec![];
    for line in lines {
        let mut previous = None;
        let mut count = 0;
        for token in line.split("-->").map(str::trim) {
            let id = token.split(['[', '(', '{']).next()?.trim();
            if id.is_empty()
                || !id
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
                || token.len() > 180
            {
                return None;
            }
            let label = token[id.len()..].trim();
            if !label.is_empty() {
                let close = match label.chars().next()? {
                    '[' => ']',
                    '(' => ')',
                    '{' => '}',
                    _ => return None,
                };
                labels.insert(id, label[1..].strip_suffix(close)?.trim_matches('"'));
            }
            if let Some(from) = previous {
                edges.push((from, id));
            }
            previous = Some(id);
            count += 1;
            if edges.len() > 20 {
                return None;
            }
        }
        if count < 2 {
            return None;
        }
    }
    let name = |s| labels.get(s).copied().unwrap_or(s).to_string();
    (!edges.is_empty()).then(|| edges.into_iter().map(|(a, b)| (name(a), name(b))).collect())
}

/// A typographic convenience for simple expressions, not a TeX evaluator.
pub fn formula(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '^' | '_' => {
                let braced = chars.peek() == Some(&'{');
                if braced {
                    chars.next();
                }
                let digits = if c == '^' {
                    "⁰¹²³⁴⁵⁶⁷⁸⁹"
                } else {
                    "₀₁₂₃₄₅₆₇₈₉"
                };
                loop {
                    let Some(digit) = chars.next().and_then(|v| v.to_digit(10)) else {
                        return text.into();
                    };
                    out.push(digits.chars().nth(digit as usize).unwrap());
                    if !braced {
                        break;
                    }
                    if chars.peek() == Some(&'}') {
                        chars.next();
                        break;
                    }
                }
            }
            '\\' => {
                let name: String =
                    std::iter::from_fn(|| chars.next_if(|x| x.is_ascii_alphabetic())).collect();
                out.push(match name.as_str() {
                    "pi" => 'π',
                    "alpha" => 'α',
                    "beta" => 'β',
                    "times" => '×',
                    "div" => '÷',
                    "cdot" => '·',
                    "pm" => '±',
                    "le" | "leq" => '≤',
                    "ge" | "geq" => '≥',
                    "infty" => '∞',
                    _ => return text.into(),
                });
            }
            _ => out.push(c),
        }
    }
    out
}

pub fn task_marker(text: &str, start: usize) -> Option<usize> {
    let line = text.get(start..)?.lines().next()?;
    let pos = line.find('[')?;
    if line[..pos]
        .contains(|c: char| !matches!(c, ' ' | '\t' | '-' | '*' | '+' | '.' | ')' | '0'..='9'))
    {
        return None;
    }
    matches!(line.get(pos..pos + 3)?, "[ ]" | "[x]" | "[X]").then_some(start + pos + 1)
}
