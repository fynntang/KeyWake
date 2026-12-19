//! A scratchpad evaluation has no IO and no persistent variables. UI and preview
//! each start with a fresh sheet. The clock is sampled once per sheet.
mod matrix;
mod number;
mod parser;
mod scalar;
mod temporal;
#[cfg(test)]
mod tests;
mod values;

use num_rational::BigRational;
use std::collections::HashMap;
pub use temporal::Units;
use values::binary;

type Num = BigRational;
type Res<T> = Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Error {
    Invalid, // unfinished syntax, unknown names and ordinary notes stay blank
    DivisionByZero,
    Domain,
    Overflow,
}

fn charge(budget: &mut u64, cost: u64) -> Res<()> {
    *budget = budget.saturating_sub(cost);
    if *budget == 0 {
        Err(Error::Overflow)
    } else {
        Ok(())
    }
}

#[derive(Clone, Debug)]
enum Val {
    Num(Num),
    Text(String),
    Matrix(matrix::Matrix),
    Date(i64),
    Duration(temporal::Duration),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Calculation {
    Value(String),
    DivisionByZero,
    Domain,
    Overflow,
}

pub fn evaluate(line: &str) -> Option<Calculation> {
    Sheet::new().line(line)
}

pub fn evaluate_sheet(text: &str) -> Vec<Option<Calculation>> {
    evaluate_with_units(text, &temporal::ZH)
}

/// One entry per logical row, including the empty row after a final newline.
pub fn evaluate_with_units(text: &str, units: &Units<'_>) -> Vec<Option<Calculation>> {
    let mut sheet = Sheet {
        units,
        ..Sheet::new()
    };
    text.split('\n').map(|line| sheet.line(line)).collect()
}

struct Sheet<'a> {
    // A broken assignment must keep shadowing any built-in of the same name.
    // It also marks a denominator as a variable rather than a prose annotation.
    vars: HashMap<String, Option<Val>>,
    previous: Option<Val>,
    pending: Option<&'static str>,
    budget: u64,
    now: i64,
    units: &'a Units<'a>,
}

impl Sheet<'_> {
    fn new() -> Self {
        Self {
            vars: HashMap::new(),
            previous: None,
            pending: None,
            budget: 65_536,
            now: temporal::now(),
            units: &temporal::ZH,
        }
    }

    fn line(&mut self, line: &str) -> Option<Calculation> {
        let previous = self.previous.take();
        let pending = self.pending.take();
        if self.budget == 0 {
            return None;
        }
        if line.len() > 4096 {
            let (key, _) = line.split_once(['=', '＝'])?;
            if key.trim().len() <= 4096 {
                let head = parser::normalize(key.trim());
                if let Some((name, _)) = assignment(&head) {
                    let _ = self.bind(name, None);
                }
            }
            return None;
        }
        let text = parser::normalize(line);
        let code = text.trim();
        let first = code.chars().next()?;
        if code.starts_with("//") {
            return None;
        }
        let target = code
            .split_once('=')
            .and_then(|(key, rhs)| assignment(key).map(|(name, op)| (name, op, rhs)));
        let result = if let Some((name, op, rhs)) = target {
            // Updates may reference the old value. Invalidate it on any failure.
            self.parse(rhs).and_then(|rhs| match op {
                "" => Ok(rhs),
                _ => binary(self.lookup(name)?, op, rhs, self),
            })
        } else if let Some(op) = parser::lone_operator(code) {
            if pending.is_none() {
                self.pending = previous.as_ref().map(|_| op);
                self.previous = previous;
            }
            return None;
        } else if let Some(op) = pending {
            let lhs = previous?;
            self.parse(code).and_then(|rhs| binary(lhs, op, rhs, self))
        } else if matches!(first, '*' | '/')
            || (matches!(first, '+' | '-') && code[1..].starts_with(char::is_whitespace))
        {
            let lhs = previous?;
            self.parse(&code[1..])
                .and_then(|rhs| binary(lhs, &code[..1], rhs, self))
        } else {
            self.parse(code)
        };
        let result = result.and_then(|value| {
            let text = value.display(self.units);
            if text.len() > values::TEXT_LIMIT {
                return Err(Error::Overflow);
            }
            Ok((value, text))
        });
        if let Some((name, ..)) = target
            && self
                .bind(name, result.as_ref().ok().map(|(v, _)| v))
                .is_err()
        {
            return Some(Calculation::Overflow);
        }
        Some(match result {
            Ok((value, text)) => {
                self.previous = Some(value);
                Calculation::Value(text)
            }
            Err(Error::Invalid) => return None,
            Err(Error::DivisionByZero) => Calculation::DivisionByZero,
            Err(Error::Domain) => Calculation::Domain,
            Err(Error::Overflow) => Calculation::Overflow,
        })
    }

    fn bind(&mut self, name: &str, value: Option<&Val>) -> Res<()> {
        if let Some(existing) = self.vars.get_mut(name) {
            *existing = value.cloned();
        } else {
            charge(&mut self.budget, 1 + name.len() as u64 / 16)?;
            self.vars.insert(name.to_owned(), value.cloned());
        }
        Ok(())
    }

    fn lookup(&mut self, name: &str) -> Res<Val> {
        if let Some(value) = self.vars.get(name) {
            let value = value.as_ref().ok_or(Error::Invalid)?;
            charge(&mut self.budget, value.cost())?;
            Ok(value.clone())
        } else {
            number::limited(
                scalar::constant(name).ok_or(Error::Invalid)?,
                &mut self.budget,
            )
            .map(Val::Num)
        }
    }
}

fn identifier_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn assignment(head: &str) -> Option<(&str, &'static str)> {
    let head = head.trim();
    let op = [
        ">>>", "<<", ">>", "**", "//", "+", "-", "*", "/", "%", "&", "|", "^", "",
    ]
    .into_iter()
    .find(|op| head.ends_with(op))?;
    let name = head.strip_suffix(op)?.trim_end();
    (name.starts_with(|c: char| c == '_' || c.is_alphabetic()) && name.chars().all(identifier_char))
        .then_some((name, op))
}
