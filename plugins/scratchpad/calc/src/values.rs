//! Typed operations shared by the expression parser and vertical continuations.
use crate::{Error, Num, Res, Sheet, Units, Val, charge, matrix, number, scalar, temporal};
use base64::{Engine, engine::general_purpose::STANDARD};
use num_bigint::BigInt;
use num_traits::Signed;

pub(super) const TEXT_LIMIT: usize = 16 * 1024;

impl Val {
    pub(super) fn display(&self, units: &Units<'_>) -> String {
        match self {
            Self::Num(n) => number::display(n),
            Self::Text(s) => s.clone(),
            Self::Matrix(m) => m.display(),
            Self::Date(t) => t.to_string(),
            Self::Duration(d) => d.display(units),
        }
    }

    pub(super) fn cost(&self) -> u64 {
        match self {
            Self::Num(n) => 1 + n.numer().bits().max(n.denom().bits()) / 64,
            Self::Text(s) => 1 + s.len() as u64 / 16,
            Self::Matrix(m) => m.cost().max(1),
            _ => 1,
        }
    }

    pub(super) fn text(value: String, budget: &mut u64) -> Res<Self> {
        if value.len() > TEXT_LIMIT {
            return Err(Error::Overflow);
        }
        // Native clipboard text is NUL terminated. Never silently drop a suffix.
        if value.contains('\0') {
            return Err(Error::Domain);
        }
        charge(budget, 1 + value.len() as u64 / 16)?;
        Ok(Self::Text(value))
    }

    pub(super) fn num(self) -> Res<Num> {
        match self {
            Self::Num(n) => Ok(n),
            Self::Date(t) => Ok(Num::from_integer(t.into())),
            _ => Err(Error::Domain),
        }
    }
}

pub(super) fn binary(lhs: Val, op: &str, rhs: Val, sheet: &mut Sheet<'_>) -> Res<Val> {
    match (lhs, rhs) {
        (a @ Val::Text(_), b) | (a, b @ Val::Text(_)) if op == "+" => Val::text(
            a.display(sheet.units) + &b.display(sheet.units),
            &mut sheet.budget,
        ),
        (Val::Num(a), Val::Num(b)) => scalar::binary(a, op, b, &mut sheet.budget).map(Val::Num),
        (a @ Val::Matrix(_), b) | (a, b @ Val::Matrix(_)) => {
            matrix::binary(a, op, b, &mut sheet.budget)
        }
        (a, b) => temporal::binary(a, op, b),
    }
}

pub(super) fn unary(op: &str, value: Val, budget: &mut u64) -> Res<Val> {
    match value {
        Val::Matrix(m) => matrix::unary(op, m, budget),
        Val::Num(n) => scalar::unary(op, n, budget).map(Val::Num),
        _ => Err(Error::Domain),
    }
}

pub(super) fn radix(text: &str) -> Option<u32> {
    match text.get(..2)? {
        "0b" | "0B" => Some(2),
        "0o" | "0O" => Some(8),
        "0x" | "0X" => Some(16),
        _ => None,
    }
}

pub(super) fn decimal_end(input: &str) -> usize {
    let integer = input.bytes().take_while(u8::is_ascii_digit).count();
    let mut end = integer;
    if input[integer..].starts_with('.') {
        let fraction = input[integer + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        if fraction > 0 {
            end += 1 + fraction;
        }
    }
    end
}

/// Numeric literals and num(text) deliberately share this non-evaluating parser.
pub(super) fn literal(input: &mut &str, budget: &mut u64) -> Res<Num> {
    if let Some(base) = radix(input) {
        let end = input[2..]
            .find(|c: char| !c.is_digit(base))
            .unwrap_or(input.len() - 2)
            + 2;
        let n = BigInt::parse_bytes(&input.as_bytes()[2..end], base).ok_or(Error::Invalid)?;
        *input = &input[end..];
        return number::limited(Num::from_integer(n), budget);
    }
    let end = decimal_end(input);
    let token = &input[..end];
    *input = &input[end..];
    let mut n = number::decimal(token, budget)?;
    if let Some(rest) = input.strip_prefix(['e', 'E']) {
        let digits = rest.strip_prefix(['+', '-']).unwrap_or(rest);
        if !digits.starts_with(|c: char| c.is_ascii_digit()) {
            return Err(Error::Invalid);
        }
        let end = rest.len() - digits.len() + digits.bytes().take_while(u8::is_ascii_digit).count();
        *input = &rest[end..];
        let exponent = rest[..end].parse::<i32>().map_err(|_| Error::Overflow)?;
        if exponent.unsigned_abs() > 1233 {
            return Err(Error::Overflow);
        }
        n = number::limited(n * Num::from_integer(10.into()).pow(exponent), budget)?;
    }
    Ok(n)
}

fn numeric(text: &str, budget: &mut u64) -> Res<Num> {
    let s = text.trim();
    let mut input = s.strip_prefix(['-', '+']).unwrap_or(s);
    let value = literal(&mut input, budget).map_err(|error| {
        if error == Error::Invalid {
            Error::Domain
        } else {
            error
        }
    })?;
    if !input.is_empty() {
        return Err(Error::Domain);
    }
    Ok(if s.starts_with('-') { -value } else { value })
}

pub(super) fn call(name: &str, mut args: Vec<Val>, sheet: &mut Sheet<'_>) -> Res<Val> {
    let budget = &mut sheet.budget;
    if args.len() == 1 {
        let value = &args[0];
        match name {
            "str" => return Val::text(value.display(sheet.units), budget),
            "num" => {
                return match args.pop().unwrap() {
                    Val::Text(s) => numeric(&s, budget),
                    other => other.num(),
                }
                .map(Val::Num);
            }
            "hex" | "bin" | "oct" => {
                let n = args.pop().unwrap().num()?;
                if !n.is_integer() {
                    return Err(Error::Domain);
                }
                let sign = if n.is_negative() { "-" } else { "" };
                let n = n.numer().abs();
                let text = match name {
                    "hex" => format!("{sign}0x{n:X}"),
                    "bin" => format!("{sign}0b{n:b}"),
                    _ => format!("{sign}0o{n:o}"),
                };
                return Val::text(text, budget);
            }
            "LEN" | "len" | "length" => {
                let length = match value {
                    Val::Text(text) => text.chars().count(),
                    Val::Num(n) => number::display(n).chars().count(),
                    _ => return Err(Error::Domain),
                };
                return number::limited(Num::from_integer(length.into()), budget).map(Val::Num);
            }
            "upper" | "lower" | "base64" | "unbase64" => {
                let Val::Text(text) = value else {
                    return Err(Error::Domain);
                };
                let text = match name {
                    "upper" => text.to_uppercase(),
                    "lower" => text.to_lowercase(),
                    "base64" => STANDARD.encode(text),
                    _ => String::from_utf8(STANDARD.decode(text).map_err(|_| Error::Domain)?)
                        .map_err(|_| Error::Domain)?,
                };
                return Val::text(text, budget);
            }
            _ => {}
        }
    }
    if matrix::is_function(name)
        || (name == "random" && !args.is_empty())
        || args.iter().any(|v| matches!(v, Val::Matrix(_)))
    {
        return matrix::call(name, args, budget);
    }
    let args = args.into_iter().map(Val::num).collect::<Res<Vec<_>>>()?;
    scalar::call(name, &args, budget).map(Val::Num)
}
