//! Calendar arithmetic in Beijing time. Only fixed-length units can be
//! converted to milliseconds without first anchoring a duration to a date.
mod parse;

use crate::{Error, Num, Res, Val};
use num_traits::ToPrimitive;
pub(crate) use parse::{date, duration};
use std::fmt::Write;
use time::{Date, Month, OffsetDateTime, Time, UtcOffset};

const BEIJING: UtcOffset = match UtcOffset::from_hms(8, 0, 0) {
    Ok(offset) => offset,
    Err(_) => unreachable!(),
};
const SECOND: i64 = 1_000;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const WEEK: i64 = 7 * DAY;

#[derive(Clone, Copy, Debug)]
pub struct Units<'a> {
    pub year: &'a str,
    pub month: &'a str,
    pub week: &'a str,
    pub day: &'a str,
    pub hour: &'a str,
    pub minute: &'a str,
    pub second: &'a str,
    pub millisecond: &'a str,
}

pub const ZH: Units<'static> = Units {
    year: "年",
    month: "月",
    week: "周",
    day: "天",
    hour: "小时",
    minute: "分钟",
    second: "秒",
    millisecond: "毫秒",
};

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Duration {
    months: i64,
    ms: i64,
}

fn integer(value: &Num) -> Res<i64> {
    if !value.is_integer() {
        return Err(Error::Domain);
    }
    value.numer().to_i64().ok_or(Error::Overflow)
}

fn milliseconds(date: OffsetDateTime) -> i64 {
    (date.unix_timestamp_nanos() / 1_000_000) as i64
}

pub(crate) fn now() -> i64 {
    milliseconds(OffsetDateTime::now_utc())
}

fn local(ms: i64) -> Res<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .ok()
        .and_then(|d| d.checked_to_offset(BEIJING))
        .filter(|d| (1..=9999).contains(&d.year()))
        .ok_or(Error::Overflow)
}

fn shift(timestamp: i64, by: Duration, subtract: bool) -> Res<i64> {
    let date = local(timestamp)?;
    // Shift by calendar months first. Pin e.g. Jan 31 to the last day in February.
    let index = i64::from(date.year()) * 12 + i64::from(date.month() as u8) - 1;
    let target = combine(index, by.months, subtract)?;
    if !(12..120_000).contains(&target) {
        return Err(Error::Overflow);
    }
    let year = (target / 12) as i32;
    let month = Month::try_from((target % 12 + 1) as u8).map_err(|_| Error::Overflow)?;
    let day = date.day().min(month.length(year));
    let shifted = Date::from_calendar_date(year, month, day).map_err(|_| Error::Overflow)?;
    let ms = combine(milliseconds(date.replace_date(shifted)), by.ms, subtract)?;
    local(ms)?;
    Ok(ms)
}

fn combine(left: i64, right: i64, subtract: bool) -> Res<i64> {
    if subtract {
        left.checked_sub(right)
    } else {
        left.checked_add(right)
    }
    .ok_or(Error::Overflow)
}

pub(crate) fn binary(lhs: Val, op: &str, rhs: Val) -> Res<Val> {
    match (lhs, op, rhs) {
        (Val::Date(a), "-", Val::Date(b)) => Ok(Val::Duration(Duration {
            months: 0,
            ms: combine(a, b, true)?,
        })),
        (Val::Date(a), "+" | "-", Val::Duration(b)) => Ok(Val::Date(shift(a, b, op == "-")?)),
        (Val::Duration(a), "+" | "-", Val::Duration(b)) => Ok(Val::Duration(Duration {
            months: combine(a.months, b.months, op == "-")?,
            ms: combine(a.ms, b.ms, op == "-")?,
        })),
        _ => Err(Error::Domain),
    }
}

fn date_string(ms: i64) -> Res<String> {
    let date = local(ms)?;
    let mut out = format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        date.month() as u8,
        date.day()
    );
    if date.time() != Time::MIDNIGHT {
        let (h, m, s, ms) = date.to_hms_milli();
        let _ = write!(out, " {h:02}:{m:02}:{s:02}");
        if ms != 0 {
            let _ = write!(out, ".{ms:03}");
        }
    }
    Ok(out)
}

impl Duration {
    // Keep signs unambiguous when the calendar and elapsed portions differ.
    fn prefix(self, units: &Units<'_>) -> String {
        let mut out = String::new();
        let months = self.months.unsigned_abs();
        if self.months < 0 {
            out.push('-');
        }
        if months >= 12 {
            let _ = write!(out, "{}{}", months / 12, units.year);
        }
        if !months.is_multiple_of(12) {
            let _ = write!(out, "{}{}", months % 12, units.month);
        }
        if self.ms < 0 {
            out.push('-');
        } else if self.months != 0 {
            out.push('+');
        }
        out
    }

    pub(crate) fn display(&self, units: &Units<'_>) -> String {
        format!("{}{}ms", self.prefix(units), self.ms.unsigned_abs())
    }

    fn breakdown(self, units: &Units<'_>) -> String {
        let mut remainder = self.ms.unsigned_abs();
        let mut parts = Vec::new();
        for (scale, label) in [
            (DAY, units.day),
            (HOUR, units.hour),
            (MINUTE, units.minute),
            (SECOND, units.second),
        ] {
            let n = remainder / scale as u64;
            if n != 0 || !parts.is_empty() || scale == SECOND {
                parts.push(format!("{n}{label}"));
            }
            remainder %= scale as u64;
        }
        if remainder != 0 {
            parts.push(format!("{remainder}{}", units.millisecond));
        }
        self.prefix(units) + &parts.join(" ")
    }
}

pub(crate) fn format(value: &Val, spec: &str, units: &Units<'_>) -> Res<String> {
    let duration = match value {
        Val::Duration(d) => *d,
        Val::Date(ms) => Duration { months: 0, ms: *ms },
        Val::Num(n) => Duration {
            months: 0,
            ms: integer(n)?,
        },
        _ => return Err(Error::Domain),
    };
    let (scale, label) = match spec {
        "@" if duration.months == 0 => return date_string(duration.ms),
        "@" => return Err(Error::Domain),
        "#" => return Ok(duration.breakdown(units)),
        "#w" => (WEEK, units.week),
        "#d" => (DAY, units.day),
        "#h" => (HOUR, units.hour),
        "#m" => (MINUTE, units.minute),
        "#s" => (SECOND, units.second),
        _ => return Err(Error::Invalid),
    };
    // Round exactly to hundredths, even for millisecond counts beyond 2^53.
    let scale = u128::from(scale as u64);
    let hundredths = (u128::from(duration.ms.unsigned_abs()) * 100 + scale / 2) / scale;
    Ok(format!(
        "{}{}.{:02}{label}",
        duration.prefix(units),
        hundredths / 100,
        hundredths % 100
    ))
}
