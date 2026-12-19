//! Scalar operations shared by the expression parser and element-wise matrix math.
use crate::number::{decimal, limited};
use crate::{Error, Num, Res, charge};
use num_bigint::BigInt;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::{cmp::Ordering, f64::consts, sync::LazyLock};

static PI: LazyLock<Num> = LazyLock::new(|| math_constant(consts::PI));
static E: LazyLock<Num> = LazyLock::new(|| math_constant(consts::E));

fn math_constant(value: f64) -> Num {
    // Callers charge constants like other variable references.
    let mut budget = u64::MAX;
    approx(value, &mut budget).expect("finite mathematical constant")
}

pub(crate) fn constant(name: &str) -> Option<Num> {
    match name {
        "π" | "pi" | "PI" => Some(PI.clone()),
        "e" | "E" => Some(E.clone()),
        _ => None,
    }
}

/// Use a round-trippable decimal representation. Converting bits directly to a
/// rational would expose long chains of binary rounding digits on the sheet.
pub(crate) fn approx(value: f64, budget: &mut u64) -> Res<Num> {
    if value.is_nan() {
        return Err(Error::Domain);
    }
    if !value.is_finite() {
        return Err(Error::Overflow);
    }
    let n = decimal(&value.abs().to_string(), budget)?;
    Ok(if value < 0.0 { -n } else { n })
}

fn real(n: &Num) -> Res<f64> {
    n.to_f64()
        .filter(|x| x.is_finite() && (*x != 0.0 || n.is_zero()))
        .ok_or(Error::Overflow)
}

fn integer(n: &Num) -> Res<&BigInt> {
    n.is_integer().then_some(n.numer()).ok_or(Error::Domain)
}

/// Ratio::cmp recurses on continued fractions. With 4096-bit inputs that can
/// exhaust the stack. Our denominators are positive and BigInt products fit.
pub(crate) fn compare(a: &Num, b: &Num) -> Ordering {
    if a.denom() == b.denom() {
        return a.numer().cmp(b.numer());
    }
    (a.numer() * b.denom()).cmp(&(b.numer() * a.denom()))
}

fn shift(n: &Num, max: u32) -> Res<u32> {
    let amount = integer(n)?;
    if amount.is_negative() {
        return Err(Error::Domain);
    }
    amount.to_u32().filter(|x| *x <= max).ok_or(Error::Overflow)
}

pub(crate) fn binary(lhs: Num, op: &str, rhs: Num, budget: &mut u64) -> Res<Num> {
    let result = match op {
        "+" => lhs + rhs,
        "-" => lhs - rhs,
        "*" => lhs * rhs,
        "/" | "//" | "%" if rhs.is_zero() => return Err(Error::DivisionByZero),
        "/" => lhs / rhs,
        "//" => (lhs / rhs).trunc(),
        "%" => lhs % rhs,
        "**" => return power(&lhs, &rhs, budget),
        "&" => Num::from_integer(integer(&lhs)? & integer(&rhs)?),
        "|" => Num::from_integer(integer(&lhs)? | integer(&rhs)?),
        "^" => Num::from_integer(integer(&lhs)? ^ integer(&rhs)?),
        "<<" => Num::from_integer(integer(&lhs)? << shift(&rhs, 4096)?),
        ">>" => Num::from_integer(integer(&lhs)? >> shift(&rhs, 4096)?),
        // An unsigned shift needs a finite width. Use the low 32 bits.
        ">>>" => {
            let word = integer(&lhs)? & BigInt::from(u32::MAX);
            Num::from_integer(word >> shift(&rhs, 31)?)
        }
        _ => return Err(Error::Invalid),
    };
    limited(result, budget)
}

pub(crate) fn unary(op: &str, value: Num, budget: &mut u64) -> Res<Num> {
    let result = match op {
        "+" => value,
        "-" => -value,
        "~" => Num::from_integer(!integer(&value)?.clone()),
        "%" => value / BigInt::from(100),
        "‰" => value / BigInt::from(1000),
        "°" => radians(&value),
        "!" => {
            if value.is_negative() {
                return Err(Error::Domain);
            }
            // 537! already exceeds the 4096-bit limit. Check before iterating.
            let n = integer(&value)?
                .to_u32()
                .filter(|n| *n <= 536)
                .ok_or(Error::Overflow)?;
            charge(budget, u64::from(n))?;
            Num::from_integer((2..=n).fold(BigInt::one(), |acc, i| acc * i))
        }
        _ => return Err(Error::Invalid),
    };
    limited(result, budget)
}

/// One side of a reduced ratio grows by at least (bits-1) per power.
/// Check this before allocating potentially unbounded intermediate integers.
fn integer_power(base: &Num, e: i32) -> Res<Num> {
    let bits = base.numer().bits().max(base.denom().bits());
    if (bits - 1) * u64::from(e.unsigned_abs()) >= 4096 {
        return Err(Error::Overflow);
    }
    Ok(base.pow(e))
}

fn power(base: &Num, exponent: &Num, budget: &mut u64) -> Res<Num> {
    if base.is_zero() && exponent.is_negative() {
        return Err(Error::DivisionByZero);
    }
    if exponent.is_integer() {
        let e = exponent.numer().to_i32().ok_or(Error::Overflow)?;
        return limited(integer_power(base, e)?, budget);
    }
    if base.is_negative() {
        return Err(Error::Domain);
    }
    if exponent.numer().is_one() && *exponent.denom() == BigInt::from(2) {
        return sqrt(base, budget);
    }
    let value = real(base)?.powf(real(exponent)?);
    if value == 0.0 && !base.is_zero() {
        return Err(Error::Overflow);
    }
    approx(value, budget)
}

fn sqrt(x: &Num, budget: &mut u64) -> Res<Num> {
    if x.is_negative() {
        return Err(Error::Domain);
    }
    let n = x.numer().sqrt();
    let d = x.denom().sqrt();
    if &n * &n == *x.numer() && &d * &d == *x.denom() {
        return limited(Num::new(n, d), budget);
    }
    approx(real(x)?.sqrt(), budget)
}

fn roundfix(value: &Num, places: &Num, budget: &mut u64) -> Res<Num> {
    let places = integer(places)?.to_i32().ok_or(Error::Overflow)?;
    if places.unsigned_abs() > 1233 {
        return Err(Error::Overflow);
    }
    charge(budget, u64::from(places.unsigned_abs()) / 16)?;
    let scale = BigInt::from(10).pow(places.unsigned_abs());
    let result = if places >= 0 {
        (value * &scale).round() / scale
    } else {
        (value / &scale).round() * scale
    };
    limited(result, budget)
}

fn radians(degrees: &Num) -> Num {
    degrees * &*PI / BigInt::from(180)
}

fn degrees(radians: &Num) -> Num {
    radians * BigInt::from(180) / &*PI
}

/// Detect axis angles using the same exact ratio used by rad() and °.
/// This avoids spurious nonzero sin(π) or a huge finite tan(90°).
fn trig(name: &str, x: &Num) -> Res<f64> {
    let angle = degrees(x) % BigInt::from(360);
    let exact = if angle.is_integer() {
        let degrees = angle.numer().to_i32().ok_or(Error::Overflow)?;
        match (name, degrees.rem_euclid(360)) {
            ("sin" | "tan", 0 | 180) | ("cos", 90 | 270) => Some(0.0),
            ("tan", 90 | 270) => return Err(Error::Domain),
            ("sin", 90) | ("cos", 0) | ("tan", 45 | 225) => Some(1.0),
            ("sin", 270) | ("cos", 180) | ("tan", 135 | 315) => Some(-1.0),
            ("sin", 30 | 150) | ("cos", 60 | 300) => Some(0.5),
            ("sin", 210 | 330) | ("cos", 120 | 240) => Some(-0.5),
            _ => None,
        }
    } else {
        None
    };
    if let Some(value) = exact {
        return Ok(value);
    }
    let x = real(x)?;
    Ok(match name {
        "sin" => x.sin(),
        "cos" => x.cos(),
        _ => x.tan(),
    })
}

fn inverse_trig(name: &str, x: &Num, budget: &mut u64) -> Res<Num> {
    if name != "atan" && x.abs() > Num::one() {
        return Err(Error::Domain);
    }
    // Return exact fractions of the sheet's π for common angles, so that
    // deg(asin(1)) is 90 and tan(acos(0)) is correctly rejected.
    let twice = x * BigInt::from(2);
    if twice.is_integer()
        && let Some(n) = twice.numer().to_i32()
    {
        let angle = match (name, n) {
            ("asin", -2 | 2) => Some(45 * n),
            ("asin", -1..=1) => Some(30 * n),
            ("acos", -2 | 2) => Some(90 - 45 * n),
            ("acos", -1..=1) => Some(90 - 30 * n),
            ("atan", -2 | 0 | 2) => Some(45 * n / 2),
            _ => None,
        };
        if let Some(angle) = angle {
            return limited(radians(&Num::from_integer(angle.into())), budget);
        }
    }
    let x = real(x)?;
    let value = match name {
        "asin" => x.asin(),
        "acos" => x.acos(),
        _ => x.atan(),
    };
    approx(value, budget)
}

pub(crate) fn call(name: &str, args: &[Num], budget: &mut u64) -> Res<Num> {
    let value = match (name, args) {
        ("min", _) => args
            .iter()
            .min_by(|a, b| compare(a, b))
            .ok_or(Error::Invalid)?
            .clone(),
        ("max", _) => args
            .iter()
            .max_by(|a, b| compare(a, b))
            .ok_or(Error::Invalid)?
            .clone(),
        ("clamp", [_, lo, hi]) if compare(lo, hi).is_gt() => return Err(Error::Domain),
        ("clamp", [x, lo, _]) if compare(x, lo).is_lt() => lo.clone(),
        ("clamp", [x, _, hi]) if compare(x, hi).is_gt() => hi.clone(),
        ("clamp", [x, _, _]) => x.clone(),
        ("pow", [x, y]) => return power(x, y, budget),
        ("sqrt", [x]) => return sqrt(x, budget),
        ("abs", [x]) => x.abs(),
        ("round", [x]) => x.round(),
        ("roundfix", [x, n]) => return roundfix(x, n, budget),
        ("floor", [x]) => x.floor(),
        ("ceil", [x]) => x.ceil(),
        ("rad", [x]) => radians(x),
        ("deg", [x]) => degrees(x),
        ("random", []) => return approx(rand::random::<f64>(), budget),
        ("log", [base, x]) => {
            if !base.is_positive() || base.is_one() || !x.is_positive() {
                return Err(Error::Domain);
            }
            let result = real(x)?.log(real(base)?);
            // A floating log can be a tiny bit off an integer. Verify the
            // candidate with exact arithmetic, without snapping nearby inputs.
            if let Some(e) = result.round().to_i32()
                && integer_power(base, e).is_ok_and(|n| compare(&n, x).is_eq())
            {
                return limited(Num::from_integer(e.into()), budget);
            }
            return approx(result, budget);
        }
        ("sin" | "cos" | "tan", [x]) => return approx(trig(name, x)?, budget),
        ("asin" | "acos" | "atan", [x]) => return inverse_trig(name, x, budget),
        ("lg" | "lb" | "ln", [x]) if !x.is_positive() => return Err(Error::Domain),
        (_, [x]) => {
            let result = match name {
                "lg" => real(x)?.log10(),
                "lb" => real(x)?.log2(),
                "ln" => real(x)?.ln(),
                "exp" => real(x)?.exp(),
                "sinh" => real(x)?.sinh(),
                "cosh" => real(x)?.cosh(),
                "tanh" => real(x)?.tanh(),
                _ => return Err(Error::Invalid),
            };
            if name == "exp" && result == 0.0 {
                return Err(Error::Overflow);
            }
            return approx(result, budget);
        }
        _ => return Err(Error::Invalid),
    };
    limited(value, budget)
}
