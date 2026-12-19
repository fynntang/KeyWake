use crate::{Error, Res};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{One, Signed, Zero};

/// Limits apply to every reduced intermediate, including variable references.
/// Charge larger values more to bound repeated squaring and long division.
pub(super) fn limited(value: BigRational, budget: &mut u64) -> Res<BigRational> {
    let bits = value.numer().bits().max(value.denom().bits());
    *budget = budget.saturating_sub(1 + bits / 64);
    if bits > 4096 || *budget == 0 {
        return Err(Error::Overflow);
    }
    Ok(value)
}

pub(super) fn decimal(token: &str, budget: &mut u64) -> Res<BigRational> {
    if token.is_empty() || token.ends_with('.') || token.matches('.').count() > 1 {
        return Err(Error::Invalid);
    }
    let places = token
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    let num = token
        .replace('.', "")
        .parse::<BigInt>()
        .map_err(|_| Error::Invalid)?;
    let den = BigInt::from(10).pow(places as u32);
    limited(BigRational::new(num, den), budget)
}

/// A reduced fraction terminates in base 10 exactly when d = 2^a * 5^b.
fn exact_places(den: &BigInt) -> Option<u32> {
    let twos = den.trailing_zeros()? as u32;
    let mut odd = den >> twos;
    let mut fives = 0;
    while !odd.is_one() {
        if !(&odd % 5u32).is_zero() {
            return None;
        }
        odd /= 5u32;
        fives += 1;
    }
    Some(twos.max(fives))
}

/// Rounding happens only here, never for variables or continuations.
pub(super) fn display(value: &BigRational) -> String {
    if value.is_integer() {
        return value.numer().to_string();
    }
    let num = value.numer().abs();
    let den = value.denom();
    let places = exact_places(den).unwrap_or_else(|| {
        // Keep twelve digits after any initial zeros in a recurring fraction.
        let mut scaled = &num * 10u32;
        let mut places = 12;
        while &scaled < den {
            scaled *= 10u32;
            places += 1;
        }
        places
    });
    let digits = (num * BigInt::from(10).pow(places) + den / 2u32) / den;
    let places = places as usize;
    let mut text = format!("{digits:0width$}", width = places + 1);
    text.insert(text.len() - places, '.');
    if value.is_negative() {
        text.insert(0, '-');
    }
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}
