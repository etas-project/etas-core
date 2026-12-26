use std::time::{SystemTime, UNIX_EPOCH};

use crate::{HostError, HostErrorCode};

pub(super) fn current_unix_seconds() -> Result<i128, HostError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i128::from(duration.as_secs()))
        .map_err(|error| {
            HostError::new(
                HostErrorCode::ProviderUnavailable,
                "system clock is before UNIX epoch",
            )
            .with_detail("error", error.to_string())
        })
}

pub(super) fn parse_session_timestamp(value: &str) -> Option<i128> {
    let value = value.trim();
    if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        return value.parse::<i128>().ok();
    }
    parse_rfc3339_timestamp(value)
}

pub fn session_timestamp_millis(value: &str) -> Option<u128> {
    let seconds = u128::try_from(parse_session_timestamp(value)?).ok()?;
    seconds
        .checked_mul(1_000)?
        .checked_add(u128::from(fractional_millis(value)))
}

/// Decode a source Time, including timestamps before the Unix epoch.
pub fn session_timestamp_signed_millis(value: &str) -> Option<i128> {
    parse_session_timestamp(value)?
        .checked_mul(1_000)?
        .checked_add(i128::from(fractional_millis(value)))
}

fn fractional_millis(value: &str) -> u16 {
    value
        .split_once('T')
        .and_then(|(_, time)| time.split_once('.'))
        .map_or(0, |(_, fraction)| {
            fraction
                .bytes()
                .take(3)
                .zip([100, 10, 1])
                .take_while(|(byte, _)| byte.is_ascii_digit())
                .map(|(digit, place)| u16::from(digit - b'0') * place)
                .sum()
        })
}

/// Preserve the existing whole-second format where possible. The session
/// protocol also accepts RFC 3339, which can carry subsecond precision.
pub fn session_timestamp_from_millis(millis: i128) -> Option<String> {
    if millis >= 0 && millis % 1_000 == 0 {
        return Some((millis / 1_000).to_string());
    }
    let days = millis.div_euclid(86_400_000);
    let (mut year, mut end) = (0, 10_000);
    if days < days_from_civil(year, 1, 1)? || days >= days_from_civil(end, 1, 1)? {
        return None;
    }
    while year + 1 < end {
        let mid = (year + end) / 2;
        if days_from_civil(mid, 1, 1)? <= days {
            year = mid;
        } else {
            end = mid;
        }
    }
    let mut month = 1;
    let mut day = u32::try_from(days - days_from_civil(year, 1, 1)?).ok()? + 1;
    while day > days_in_month(year, month) {
        day -= days_in_month(year, month);
        month += 1;
    }
    let time = millis.rem_euclid(86_400_000);
    let hour = time / 3_600_000;
    let minute = time / 60_000 % 60;
    let second = time / 1_000 % 60;
    let fraction = time % 1_000;
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{fraction:03}Z"
    ))
}

fn parse_rfc3339_timestamp(value: &str) -> Option<i128> {
    let (timestamp, offset_seconds) = if let Some(timestamp) = value.strip_suffix('Z') {
        (timestamp, 0)
    } else {
        let offset = value.get(value.len().checked_sub(6)?..)?;
        let sign = match offset.as_bytes().first().copied()? {
            b'+' => 1,
            b'-' => -1,
            _ => return None,
        };
        if offset.as_bytes().get(3).copied()? != b':' {
            return None;
        }
        let hours = parse_fixed_u32(offset.get(1..3)?)?;
        let minutes = parse_fixed_u32(offset.get(4..6)?)?;
        if hours > 23 || minutes > 59 {
            return None;
        }
        (
            &value[..value.len() - 6],
            sign * ((hours * 3_600 + minutes * 60) as i128),
        )
    };
    let (date, time) = timestamp.split_once('T')?;
    let (year, month, day) = parse_date(date)?;
    let (hour, minute, second) = parse_time(time)?;
    let days = days_from_civil(year, month, day)?;
    Some(days * 86_400 + i128::from(hour * 3_600 + minute * 60 + second) - offset_seconds)
}

fn parse_date(value: &str) -> Option<(i32, u32, u32)> {
    if value.len() != 10
        || value.as_bytes().get(4) != Some(&b'-')
        || value.as_bytes().get(7) != Some(&b'-')
    {
        return None;
    }
    let year = value.get(0..4)?.parse::<i32>().ok()?;
    let month = parse_fixed_u32(value.get(5..7)?)?;
    let day = parse_fixed_u32(value.get(8..10)?)?;
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    Some((year, month, day))
}

fn parse_time(value: &str) -> Option<(u32, u32, u32)> {
    let value = value.split_once('.').map_or(value, |(seconds, _)| seconds);
    if value.len() != 8
        || value.as_bytes().get(2) != Some(&b':')
        || value.as_bytes().get(5) != Some(&b':')
    {
        return None;
    }
    let hour = parse_fixed_u32(value.get(0..2)?)?;
    let minute = parse_fixed_u32(value.get(3..5)?)?;
    let second = parse_fixed_u32(value.get(6..8)?)?;
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some((hour, minute, second.min(59)))
}

fn parse_fixed_u32(value: &str) -> Option<u32> {
    (!value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| value.parse().ok())
        .flatten()
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_from_civil(year: i32, month: u32, day: u32) -> Option<i128> {
    let year = i128::from(year) - i128::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month = i128::from(month);
    let day = i128::from(day);
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some(era * 146_097 + day_of_era - 719_468)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_milliseconds_round_trip_in_the_session_wire_format() {
        for (millis, expected) in [
            (-62_167_219_200_000, "0000-01-01T00:00:00.000Z"),
            (-1, "1969-12-31T23:59:59.999Z"),
            (0, "0"),
            (1, "1970-01-01T00:00:00.001Z"),
            (1_000, "1"),
            (951_782_400_025, "2000-02-29T00:00:00.025Z"),
            (253_402_300_799_999, "9999-12-31T23:59:59.999Z"),
        ] {
            let text = session_timestamp_from_millis(millis).unwrap();
            assert_eq!(text, expected);
            assert_eq!(session_timestamp_signed_millis(&text), Some(millis));
            assert_eq!(session_timestamp_millis(&text), u128::try_from(millis).ok());
        }
        assert_eq!(
            session_timestamp_signed_millis("1970-01-01T01:00:00.09+01:00"),
            Some(90)
        );
        assert_eq!(session_timestamp_from_millis(i128::MAX), None);
        assert_eq!(session_timestamp_from_millis(i128::MIN), None);
    }
}
