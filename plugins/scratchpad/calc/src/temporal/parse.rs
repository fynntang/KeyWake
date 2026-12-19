use super::*;

fn digits<'a>(input: &mut &'a str) -> Res<&'a str> {
    let rest = input.trim_start_matches(|c: char| c.is_ascii_digit());
    let token = &input[..input.len() - rest.len()];
    if token.is_empty() {
        return Err(Error::Invalid);
    }
    *input = rest;
    Ok(token)
}

fn field(text: &str) -> Res<u8> {
    if text.len() > 2 {
        return Err(Error::Invalid);
    }
    text.parse().map_err(|_| Error::Invalid)
}

fn date_field(input: &mut &str) -> Res<Option<u8>> {
    // A minus sign can also start the next operation, as in @2025-@2024.
    if let Some(rest) = input.strip_prefix('-')
        && rest.starts_with(|c: char| c.is_ascii_digit())
    {
        *input = rest;
        return field(digits(input)?).map(Some);
    }
    Ok(None)
}

/// Shared clock suffix, after hours, for elapsed and wall clock times.
fn clock(input: &mut &str) -> Res<(u8, u8, u16)> {
    *input = input.strip_prefix(':').ok_or(Error::Invalid)?;
    let minute = field(digits(input)?)?;
    let mut second = 0;
    let mut ms = 0;
    if let Some(rest) = input.strip_prefix(':') {
        *input = rest;
        second = field(digits(input)?)?;
        if let Some(rest) = input.strip_prefix('.')
            && rest.starts_with(|c: char| c.is_ascii_digit())
        {
            *input = rest;
            let fraction = digits(input)?;
            if fraction.len() > 3 {
                return Err(Error::Domain);
            }
            ms = fraction.parse::<u16>().map_err(|_| Error::Invalid)?
                * 10_u16.pow(3 - fraction.len() as u32);
        }
    }
    if minute >= 60 || second >= 60 {
        return Err(Error::Domain);
    }
    Ok((minute, second, ms))
}

pub(crate) fn date(input: &mut &str, now: i64) -> Res<Val> {
    if let Some(rest) = input.strip_prefix("now") {
        *input = rest;
        return Ok(Val::Date(now));
    }
    if let Some(rest) = input.strip_prefix("today") {
        *input = rest;
        return Ok(Val::Date(milliseconds(
            local(now)?.replace_time(Time::MIDNIGHT),
        )));
    }
    let first = digits(input)?;
    let (year, month, day) = match first.len() {
        4 => {
            let year = first.parse::<i32>().map_err(|_| Error::Invalid)?;
            if year == 0 {
                return Err(Error::Domain);
            }
            (
                year,
                date_field(input)?.unwrap_or(1),
                date_field(input)?.unwrap_or(1),
            )
        }
        1 | 2 => (
            local(now)?.year(),
            field(first)?,
            date_field(input)?.ok_or(Error::Invalid)?,
        ),
        _ => return Err(Error::Invalid),
    };
    let month = Month::try_from(month).map_err(|_| Error::Domain)?;
    let date = Date::from_calendar_date(year, month, day).map_err(|_| Error::Domain)?;
    let mut time = Time::MIDNIGHT;
    let rest = input.trim_start();
    if rest.len() < input.len() && rest.starts_with(|c: char| c.is_ascii_digit()) {
        *input = rest;
        let h = field(digits(input)?)?;
        let (m, s, ms) = clock(input)?;
        time = Time::from_hms_milli(h, m, s, ms).map_err(|_| Error::Domain)?;
    }
    Ok(Val::Date(milliseconds(OffsetDateTime::new_in_offset(
        date, time, BEIJING,
    ))))
}

/// Return only the expression body. Nested functions and strings may both
/// contain parentheses. Evaluation itself stays in the bounded sheet parser.
fn grouped<'a>(input: &mut &'a str) -> Res<&'a str> {
    let rest = input.strip_prefix('(').ok_or(Error::Invalid)?;
    let mut depth = 1;
    let mut quote = None;
    let mut chars = rest.char_indices();
    while let Some((i, ch)) = chars.next() {
        match (quote, ch) {
            (Some(_), '\\') => {
                chars.next();
            }
            (Some(end), c) if end == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quote = Some(ch),
            (None, '(') => depth += 1,
            (None, ')') => {
                depth -= 1;
                if depth == 0 {
                    *input = &rest[i + 1..];
                    return Ok(&rest[..i]);
                }
            }
            _ => {}
        }
    }
    Err(Error::Invalid)
}

fn unit(input: &mut &str) -> Res<(bool, i64)> {
    let rest = input.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let name = &input[..input.len() - rest.len()];
    *input = rest;
    Ok(match name {
        "y" | "year" | "years" => (true, 12),
        "m" | "month" | "months" => (true, 1),
        "w" | "week" | "weeks" => (false, WEEK),
        "d" | "day" | "days" => (false, DAY),
        "h" | "hour" | "hours" => (false, HOUR),
        "mm" | "minute" | "minutes" => (false, MINUTE),
        "s" | "second" | "seconds" => (false, SECOND),
        "ms" | "millisecond" | "milliseconds" => (false, 1),
        _ => return Err(Error::Invalid),
    })
}

pub(crate) fn duration(input: &mut &str, mut expr: impl FnMut(&str) -> Res<Num>) -> Res<Val> {
    let mut duration = Duration::default();
    let mut first = true;
    loop {
        let amount = if input.starts_with('(') {
            grouped(input)?
        } else {
            let start = *input;
            if first && let Some(rest) = input.strip_prefix(['-', '+']) {
                *input = rest;
            }
            if !input.starts_with('.') {
                digits(input)?;
            }
            if first && input.starts_with(':') {
                let hours = start[..start.len() - input.len()]
                    .parse::<i64>()
                    .map_err(|_| Error::Overflow)?;
                let (m, s, ms) = clock(input)?;
                let tail = i64::from(m) * MINUTE + i64::from(s) * SECOND + i64::from(ms);
                duration.ms = combine(
                    hours.checked_mul(HOUR).ok_or(Error::Overflow)?,
                    tail,
                    start.starts_with('-'),
                )?;
                break;
            }
            if let Some(rest) = input.strip_prefix('.') {
                *input = rest;
                digits(input)?;
            }
            &start[..start.len() - input.len()]
        };
        let (calendar, factor) = unit(input)?;
        let value = expr(amount)? * num_bigint::BigInt::from(factor);
        let field = if calendar {
            &mut duration.months
        } else {
            &mut duration.ms
        };
        *field = field.checked_add(integer(&value)?).ok_or(Error::Overflow)?;
        if !input.starts_with(|c: char| c.is_ascii_digit() || c == '(') {
            break;
        }
        first = false;
    }
    Ok(Val::Duration(duration))
}
