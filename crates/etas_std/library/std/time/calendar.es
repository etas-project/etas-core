module std.time;

import std.runtime.time.{Time, TimeError};

public enum CalendarError { InvalidFormat, InvalidDate, InvalidTime, InvalidOffset, OutOfRange, }

public type Date = { private y: u16, private m: u8, private d: u8 };

flow month_length(year: u16, month: u8) -> u8 ![] {
    if month == 2 {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        return if leap { 29 } else { 28 };
    }
    if month == 4 || month == 6 || month == 9 || month == 11 { return 30; }
    return 31;
}

impl Date {
    public flow new(year: u16, month: u8, day: u8) -> Result<Date, CalendarError> ![] {
        if year == 0 || year > 9999 { return Err(CalendarError::OutOfRange); }
        if month == 0 || month > 12 || day == 0 || day > month_length(year, month) {
            return Err(CalendarError::InvalidDate);
        }
        return Ok(Date { y= year, m= month, d= day });
    }
    public flow year(self) -> u16 ![] { return self.y; }
    public flow month(self) -> u8 ![] { return self.m; }
    public flow day(self) -> u8 ![] { return self.d; }
}

public flow from_unix_millis(ms: i128) -> Time ![] { return Time { unix_millis= ms }; }
public flow to_unix_millis(time: Time) -> i128 ![] { return time.unix_millis; }

public flow from_unix_seconds(s: i128) -> Result<Time, TimeError> ![] {
    return match std.math.checked_mul(s, 1000) {
        Ok(ms) => Ok(from_unix_millis(ms)), Err(_) => Err(TimeError::Overflow),
    };
}

public flow to_unix_seconds(time: Time) -> i128 ![] {
    let ms = time.unix_millis;
    let quotient = ms / 1000;
    if ms < 0 && ms % 1000 != 0 { return quotient - 1; }
    return quotient;
}

// Days before January 1, measured from 0001-01-01. All inputs and
// intermediate products here are positive and smaller than 4 million.
flow before_year(year: u16) -> i128 ![] {
    let n = i128 { bits= year.bits } - 1;
    return n * 365 + n / 4 - n / 100 + n / 400;
}

public flow midnight_utc(date: Date) -> Time ![] {
    var day = before_year(date.y) + i128 { bits= date.d.bits } - 1;
    var m: u8 = 1;
    while m < date.m {
        day = day + i128 { bits= month_length(date.y, m).bits };
        m = m + 1;
    }
    return from_unix_millis((day - 719162) * 86400000);
}

public flow date_utc(time: Time) -> Result<Date, CalendarError> ![] {
    let ms = time.unix_millis;
    if ms < -62135596800000 || ms >= 253402300800000 { return Err(CalendarError::OutOfRange); }
    let ordinal = (ms + 62135596800000) / 86400000;
    var low: u16 = 1;
    var high: u16 = 10000;
    while low + 1 < high {
        let mid = (low + high) / 2;
        if before_year(mid) <= ordinal { low = mid; } else { high = mid; }
    }
    var remaining = ordinal - before_year(low);
    var month: u8 = 1;
    while true {
        let length = i128 { bits= month_length(low, month).bits };
        if remaining < length { break; }
        month = month + 1;
        remaining = remaining - length;
    }
    return Date::new(low, month, u8 { bits= remaining.bits } + 1);
}

flow pad(number: u128, width: usize) -> string ![] {
    var text = std.text.from_u128(number);
    while text.length < width { text = "0" + text; }
    return text;
}

public flow format_iso8601(date: Date) -> string ![] {
    return pad(date.y.bits, 4) + "-" + pad(date.m.bits, 2) + "-" + pad(date.d.bits, 2);
}

// At most four digits. 10000 is a sentinel for missing or non-ASCII digits.
flow digits(input: bytes, start: usize, count: usize) -> u16 ![] {
    var number: u16 = 0;
    var i = start;
    while i < start + count {
        let b = match input.get(i) { Some(value) => value, None => { return 10000; } };
        if b < 48 || b > 57 { return 10000; }
        number = number * 10 + (u16 { bits= b.bits } - 48);
        i = i + 1;
    }
    return number;
}

flow date_prefix(input: bytes) -> Result<Date, CalendarError> ![] {
    let y = digits(input, 0, 4);
    let m = digits(input, 5, 2);
    let d = digits(input, 8, 2);
    if y == 10000 || m == 10000 || d == 10000 || input.get(4) != Some(45) || input.get(7) != Some(45) {
        return Err(CalendarError::InvalidFormat);
    }
    return Date::new(y, u8 { bits= m.bits }, u8 { bits= d.bits });
}

public flow parse_iso8601(text: string) -> Result<Date, CalendarError> ![] {
    if text.length != 10 { return Err(CalendarError::InvalidFormat); }
    return date_prefix(text.utf8);
}

flow offset_minutes(input: bytes, i: usize) -> Result<i128, CalendarError> ![] {
    if input.length == i + 1 && input.get(i) == Some(90) { return Ok(0); }
    let negative = input.get(i) == Some(45);
    if input.length != i + 6 || (!negative && input.get(i) != Some(43)) || input.get(i + 3) != Some(58) {
        return Err(CalendarError::InvalidFormat);
    }
    let hour = digits(input, i + 1, 2);
    let minute = digits(input, i + 4, 2);
    if hour == 10000 || minute == 10000 { return Err(CalendarError::InvalidFormat); }
    if hour > 23 || minute > 59 || (negative && hour == 0 && minute == 0) {
        return Err(CalendarError::InvalidOffset);
    }
    let total = i128 { bits= hour.bits } * 60 + i128 { bits= minute.bits };
    return Ok(if negative { 0 - total } else { total });
}

public flow parse_rfc3339(text: string) -> Result<Time, CalendarError> ![] {
    let input = text.utf8;
    if input.length < 20 || input.get(10) != Some(84) || input.get(13) != Some(58) || input.get(16) != Some(58) {
        return Err(CalendarError::InvalidFormat);
    }
    let date = match date_prefix(input) { Ok(value) => value, Err(error) => { return Err(error); } };
    let h = digits(input, 11, 2);
    let m = digits(input, 14, 2);
    let s = digits(input, 17, 2);
    if h == 10000 || m == 10000 || s == 10000 { return Err(CalendarError::InvalidFormat); }
    if h > 23 || m > 59 || s > 59 { return Err(CalendarError::InvalidTime); }
    var i: usize = 19;
    var fraction: i128 = 0;
    if input.get(i) == Some(46) {
        i = i + 1;
        var multiplier: i128 = 100;
        while i < 23 {
            let digit = digits(input, i, 1);
            if digit == 10000 { break; }
            fraction = fraction + i128 { bits= digit.bits } * multiplier;
            multiplier = multiplier / 10;
            i = i + 1;
        }
        if i == 20 { return Err(CalendarError::InvalidFormat); }
    }
    let offset = match offset_minutes(input, i) { Ok(value) => value, Err(error) => { return Err(error); } };
    let minutes = i128 { bits= h.bits } * 60 + i128 { bits= m.bits } - offset;
    let ms = midnight_utc(date).unix_millis + minutes * 60000 + i128 { bits= s.bits } * 1000 + fraction;
    if ms < -62135596800000 || ms >= 253402300800000 { return Err(CalendarError::OutOfRange); }
    return Ok(from_unix_millis(ms));
}

public flow format_rfc3339(time: Time) -> Result<string, CalendarError> ![] {
    let date = match date_utc(time) { Ok(value) => value, Err(error) => { return Err(error); } };
    let ms = (time.unix_millis - midnight_utc(date).unix_millis).bits;
    return Ok(format_iso8601(date) + "T" + pad(ms / 3600000, 2) + ":" + pad(ms / 60000 % 60, 2) +
        ":" + pad(ms / 1000 % 60, 2) + "." + pad(ms % 1000, 3) + "Z");
}
