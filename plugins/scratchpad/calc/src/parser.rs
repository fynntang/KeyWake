//! Pratt parser. Comments and overloaded operators are decided in context.
//! Only the closed set of calculator operations in values.rs can run.
use crate::{Error, Num, Res, Sheet, Val, identifier_char, matrix, scalar, temporal, values};
use num_traits::Zero;

const MAX_DEPTH: u8 = 40;

fn quote(c: char) -> bool {
    matches!(c, '\'' | '"' | '\x60')
}

/// Full-width punctuation is syntax only outside a string.
pub(super) fn normalize(line: &str) -> String {
    let mut quoted = None;
    let mut escaped = false;
    line.chars()
        .map(|c| {
            if let Some(delimiter) = quoted {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == delimiter {
                    quoted = None;
                }
                return c;
            }
            let c = match c {
                '×' => '*',
                '÷' => '/',
                '−' => '-',
                '！'..='～' if !matches!(c, '＂' | '＇' | '｀') => {
                    (c as u32 - 0xfee0) as u8 as char
                }
                _ => c,
            };
            if quote(c) {
                quoted = Some(c);
            }
            c
        })
        .collect()
}

fn word(s: &str) -> &str {
    &s[..s.find(|c| !identifier_char(c)).unwrap_or(s.len())]
}

/// A vertical operator may carry its own note. Keep a duration on the RHS,
/// however, so a line such as "+ #1d" still advances the preceding date.
pub(super) fn lone_operator(code: &str) -> Option<&'static str> {
    let op = ["+", "-", "*", "/"]
        .into_iter()
        .find(|op| code.starts_with(op))?;
    let tail = code[op.len()..].trim_start();
    let note = tail.starts_with("//")
        || tail.strip_prefix('#').is_some_and(|s| {
            !s.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '(' | '.' | '+' | '-'))
        });
    (tail.is_empty() || note).then_some(op)
}

fn take(s: &mut &str, token: &str) -> bool {
    if let Some(rest) = s.trim_start().strip_prefix(token) {
        *s = rest;
        true
    } else {
        false
    }
}

fn quoted(input: &mut &str, delimiter: char, budget: &mut u64) -> Res<Val> {
    let mut chars = input[1..].chars();
    let mut value = String::new();
    while let Some(c) = chars.next() {
        if c == delimiter {
            *input = chars.as_str();
            return Val::text(value, budget);
        }
        if c == '\\' {
            let next = chars.next().ok_or(Error::Invalid)?;
            value.push(match next {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                '\\' => '\\',
                x if quote(x) => x,
                other => {
                    value.push('\\');
                    value.push(other);
                    continue;
                }
            });
        } else {
            value.push(c);
        }
    }
    Err(Error::Invalid)
}

impl Sheet<'_> {
    pub(super) fn parse(&mut self, code: &str) -> Res<Val> {
        self.parse_at(code, 0)
    }

    fn parse_at(&mut self, code: &str, depth: u8) -> Res<Val> {
        let mut input = code;
        let mut parser = Parser {
            sheet: self,
            error: None,
        };
        let value = parser.expr(&mut input, 1, depth, false)?;
        let rest = input.trim_start();
        let rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
        if !rest.is_empty() && !rest.starts_with('#') && !rest.starts_with("//") {
            return Err(Error::Invalid);
        }
        match parser.error {
            Some(e) => Err(e),
            None => Ok(value),
        }
    }
}

struct Parser<'a, 'b> {
    sheet: &'a mut Sheet<'b>,
    error: Option<Error>,
}

impl Parser<'_, '_> {
    // Finish checking syntax even after arithmetic errors, so "1/0+" stays blank.
    fn checked(&mut self, result: Res<Val>) -> Res<Val> {
        match result {
            Err(Error::Invalid) => Err(Error::Invalid),
            Err(error) => {
                self.error.get_or_insert(error);
                Ok(Val::Num(Num::zero()))
            }
            ok => ok,
        }
    }

    fn starts_operand(&self, rest: &str) -> bool {
        let s = rest.trim_start();
        let Some(c) = s.chars().next() else {
            return false;
        };
        if c.is_ascii_digit()
            || matches!(c, '(' | '~' | '[' | '{')
            || (c == '.' && s.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
        {
            return true;
        }
        let name = word(s);
        !name.is_empty()
            && (name == "not"
                || self.sheet.vars.contains_key(name)
                || scalar::constant(name).is_some()
                || s[name.len()..].trim_start().starts_with('('))
    }

    /// Tight // always requires a divisor. For spaced //, inspect only the
    /// first token(s) to recognize prose such as "(预估)" or "20 件起运".
    /// Never evaluate the tail speculatively: that would consume budget and
    /// could sample a random expression twice.
    fn slash_note(&self, tail: &str) -> bool {
        if !tail.starts_with(char::is_whitespace) {
            return false;
        }
        let rhs = tail.trim_start_matches(|c: char| c == '(' || c.is_whitespace());
        if values::radix(rhs).is_some() {
            return false;
        }
        let end = values::decimal_end(rhs);
        if end != 0 {
            let suffix = &rhs[end..];
            if suffix.strip_prefix(['e', 'E']).is_some_and(|s| {
                s.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-'))
            }) {
                return false;
            }
            let label = suffix
                .strip_prefix(['%', '‰', '°'])
                .filter(|s| s.starts_with(char::is_whitespace))
                .unwrap_or(suffix);
            let unit = word(label.trim_start());
            return unit.starts_with(char::is_alphabetic)
                && !unit.starts_with('x')
                && !matches!(unit, "and" | "or" | "not")
                && !self.sheet.vars.contains_key(unit)
                && scalar::constant(unit).is_none();
        }
        let name = word(rhs);
        if name.is_empty()
            || name == "not"
            || self.sheet.vars.contains_key(name)
            || scalar::constant(name).is_some()
        {
            return false;
        }
        let rest = rhs[name.len()..].trim_start();
        // Unknown function calls and expressions are still unfinished math.
        !(name.is_ascii() && rest.starts_with('(')
            || rest.starts_with(['+', '-', '*', '/', '%', '&', '|', '^', '<', '>', '.']))
    }

    /// Long operators precede their prefixes. Return spelling, operation and binding power.
    fn operator(&self, s: &str) -> Option<(&'static str, &'static str, u8)> {
        if let Some(rest) = s.strip_prefix("//") {
            return (!self.slash_note(rest)).then_some(("//", "//", 4));
        }
        if let Some(rest) = s.strip_prefix('%') {
            return Some(("%", "%", if self.starts_operand(rest) { 4 } else { 5 }));
        }
        if s.starts_with('x')
            && !self.sheet.vars.contains_key("x")
            && !self.sheet.vars.contains_key(word(s))
        {
            return Some(("x", "*", 4));
        }
        if s.starts_with("and") && word(s) == "and" {
            return Some(("and", "&", 1));
        }
        if s.starts_with("or") && word(s) == "or" {
            return Some(("or", "|", 1));
        }
        for (token, power) in [
            (">>>", 3),
            (">>", 3),
            ("<<", 3),
            ("**", 7),
            ("+", 2),
            ("-", 2),
            ("*", 4),
            ("/", 4),
            ("@", 1),
            ("&", 1),
            ("|", 1),
            ("^", 1),
            ("!", 5),
            ("‰", 5),
            ("°", 5),
            (".", 8),
            (">", 1),
        ] {
            if s.starts_with(token) {
                return Some((token, token, power));
            }
        }
        None
    }

    fn expr(&mut self, input: &mut &str, min: u8, depth: u8, cell: bool) -> Res<Val> {
        if depth > MAX_DEPTH {
            return Err(Error::Invalid);
        }
        if self.sheet.budget == 0 {
            return Err(Error::Overflow);
        }
        *input = input.trim_start();
        let mut value = self.atom(input, depth)?;
        loop {
            let s = input.trim_start();
            if cell
                && s.len() != input.len()
                && s.starts_with(['-', '+'])
                && !s[1..].starts_with(char::is_whitespace)
            {
                break;
            }
            let Some((token, op, power)) = self.operator(s) else {
                break;
            };
            if power < min || (op == ">" && min > 1) {
                break;
            }
            *input = &s[token.len()..];
            let result = match op {
                "." => {
                    let name = word(input);
                    if name.is_empty() {
                        return Err(Error::Invalid);
                    }
                    *input = &input[name.len()..];
                    let mut args = vec![value];
                    if take(input, "(") {
                        self.arguments(input, depth, &mut args)?;
                    }
                    values::call(name, args, self.sheet)
                }
                ">" => {
                    let rest = input.trim_start();
                    if !rest.starts_with(['@', '#']) {
                        return Err(Error::Invalid);
                    }
                    let end = 1 + rest[1..]
                        .bytes()
                        .take_while(u8::is_ascii_alphabetic)
                        .count();
                    *input = &rest[end..];
                    let text = temporal::format(&value, &rest[..end], self.sheet.units)?;
                    Val::text(text, &mut self.sheet.budget)
                }
                _ if power == 5 => values::unary(op, value, &mut self.sheet.budget),
                _ => {
                    let rhs = self.expr(
                        input,
                        if op == "**" { power } else { power + 1 },
                        depth + 1,
                        cell,
                    )?;
                    values::binary(value, op, rhs, self.sheet)
                }
            };
            value = self.checked(result)?;
        }
        Ok(value)
    }

    fn atom(&mut self, input: &mut &str, depth: u8) -> Res<Val> {
        let c = input.chars().next().ok_or(Error::Invalid)?;
        if c.is_ascii_digit() || c == '.' {
            let n = values::literal(input, &mut self.sheet.budget);
            return self.checked(n.map(Val::Num));
        }
        if quote(c) {
            return quoted(input, c, &mut self.sheet.budget);
        }
        if matches!(c, '+' | '-' | '~')
            || (word(input) == "not" && !self.sheet.vars.contains_key("not"))
        {
            let prefix = if c == 'n' { "~" } else { &input[..1] };
            *input = &input[if c == 'n' { 3 } else { 1 }..];
            let v = self.expr(input, if prefix == "~" { 6 } else { 5 }, depth + 1, false)?;
            let result = values::unary(prefix, v, &mut self.sheet.budget);
            return self.checked(result);
        }
        if take(input, "(") {
            let value = self.expr(input, 1, depth + 1, false)?;
            if !take(input, ")") {
                return Err(Error::Invalid);
            }
            return Ok(value);
        }
        if take(input, "@") {
            crate::charge(&mut self.sheet.budget, 1)?;
            return temporal::date(input, self.sheet.now);
        }
        if take(input, "#") {
            crate::charge(&mut self.sheet.budget, 1)?;
            return temporal::duration(input, |sub| self.sheet.parse_at(sub, depth + 1)?.num());
        }
        if c == '[' || c == '{' {
            *input = &input[1..];
            return self.array(input, c == '[', depth);
        }
        let name = word(input);
        if name.is_empty() {
            return Err(Error::Invalid);
        }
        *input = &input[name.len()..];
        let result = if take(input, "(") {
            let mut args = Vec::new();
            self.arguments(input, depth, &mut args)?;
            values::call(name, args, self.sheet)
        } else {
            self.sheet.lookup(name)
        };
        self.checked(result)
    }

    fn arguments(&mut self, input: &mut &str, depth: u8, args: &mut Vec<Val>) -> Res<()> {
        if take(input, ")") {
            return Ok(());
        }
        loop {
            args.push(self.expr(input, 1, depth + 1, false)?);
            if take(input, ")") {
                return Ok(());
            }
            if !take(input, ",") {
                return Err(Error::Invalid);
            }
        }
    }

    fn array(&mut self, input: &mut &str, column: bool, depth: u8) -> Res<Val> {
        let mut rows = Vec::new();
        let mut row = Vec::new();
        let mut simple = true;
        let mut space = false;
        loop {
            let before = input.trim_start();
            row.push(self.expr(input, 1, depth + 1, true)?);
            let cell = before[..before.len() - input.len()]
                .trim()
                .trim_start_matches(['+', '-']);
            simple &= cell.chars().all(|c| identifier_char(c) || c == '.') && !cell.ends_with('.');
            if take(input, if column { "]" } else { "}" }) {
                rows.push(row);
                break;
            }
            if !column && take(input, ";") {
                rows.push(std::mem::take(&mut row));
            } else if !take(input, ",") {
                if !input.starts_with(char::is_whitespace) {
                    return Err(Error::Invalid);
                }
                space = true;
            }
        }
        if !simple && space {
            return Err(Error::Invalid);
        }
        let result = matrix::literal(rows, column, &mut self.sheet.budget);
        self.checked(result)
    }
}
