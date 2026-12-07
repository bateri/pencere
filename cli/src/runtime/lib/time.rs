//! `time`: the clock, the timers that wake the loop, and dates as text.

use std::rc::Rc;
use std::time::Duration;

use mlua::{Function, Lua, Table, UserData, UserDataMethods};

use crate::runtime::core::Core;
use crate::runtime::failure::Failure;

fn seconds(value: f64, what: &str) -> mlua::Result<Duration> {
    Duration::try_from_secs_f64(value)
        .map_err(|_| crate::runtime::fault(format!("{what}: {value} is not a number of seconds")))
}

fn far_off(what: &str, span: Duration) -> mlua::Error {
    crate::runtime::fault(format!(
        "{what}: {} seconds is further off than the clock can say",
        span.as_secs_f64()
    ))
}

/// `time.now`, `time.monotonic`, `time.after`, `time.every`, `time.parse`, `time.iso`, `time.offset`:
/// functions of the table the prelude is given (the timers they return are the loop's).
pub(super) fn natives(lua: &Lua, core: &Rc<Core>, native: &Table) -> mlua::Result<()> {
    let at = Rc::clone(&core.world);
    native.set("now", lua.create_function(move |_, ()| Ok(at.now()))?)?;
    let at = Rc::clone(&core.world);
    native.set(
        "monotonic",
        lua.create_function(move |_, ()| Ok(at.monotonic()))?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "after",
        lua.create_function(move |_, (after, func): (f64, Function)| {
            let after = seconds(after, "time.after")?;
            let id = hold
                .add_timer(after, None, func)
                .ok_or_else(|| far_off("time.after", after))?;
            Ok(TimerHandle {
                id,
                every: false,
                core: hold.weak(),
            })
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "every",
        lua.create_function(move |_, (every, func): (f64, Function)| {
            let every = seconds(every, "time.every")?;
            if every.is_zero() {
                return Err(crate::runtime::fault(
                    "time.every: the time between two runs is more than 0 seconds",
                ));
            }
            let id = hold
                .add_timer(every, Some(every), func)
                .ok_or_else(|| far_off("time.every", every))?;
            Ok(TimerHandle {
                id,
                every: true,
                core: hold.weak(),
            })
        })?,
    )?;
    native.set(
        "parse",
        lua.create_function(|_, text: mlua::String| {
            let text = text
                .to_str()
                .map_err(|_| invalid("time.parse: the text is not UTF-8".to_owned(), None))?;
            parse(&text).map_err(|(why, at)| invalid(format!("time.parse: {why}"), Some(at)))
        })?,
    )?;
    native.set(
        "iso",
        lua.create_function(|_, (seconds, options): (f64, Option<Table>)| {
            let mut utc = true;
            let mut fractions = 0u32;
            if let Some(options) = options {
                crate::runtime::options::check("time.iso", &options)?;
                utc = options.get::<Option<bool>>("utc")?.unwrap_or(true);
                if let Some(count) = options.get::<Option<f64>>("fractions")? {
                    if count.fract() != 0.0 || !(0.0..=9.0).contains(&count) {
                        return Err(crate::runtime::fault(
                            "time.iso: fractions is a number of digits, from 0 to 9",
                        ));
                    }
                    fractions = count as u32;
                }
            }
            let offset = if utc { 0 } else { offset_at(seconds) };
            iso(seconds, offset, utc, fractions)
                .map_err(|why| invalid(format!("time.iso: {why}"), None))
        })?,
    )?;
    let at = Rc::clone(&core.world);
    native.set(
        "offset",
        lua.create_function(move |_, seconds: Option<f64>| {
            let seconds = seconds.unwrap_or_else(|| at.now());
            if !seconds.is_finite() {
                return Err(invalid(
                    "time.offset: the time is not a number of seconds".to_owned(),
                    None,
                ));
            }
            Ok(offset_at(seconds))
        })?,
    )?;
    Ok(())
}

fn invalid(message: String, at: Option<usize>) -> mlua::Error {
    let failure = Failure::new("invalid", message);
    match at {
        Some(at) => failure.at(at),
        None => failure,
    }
    .raise()
}

// ---- dates as text -------------------------------------------------------------------------------

/// Days from 1970-01-01 to a day of the calendar (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The day of the calendar that is `days` from 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = if month_part < 10 {
        month_part + 3
    } else {
        month_part - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in(year: i64, month: i64) -> i64 {
    match month {
        2 if leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The first and the last second `time.iso` can write: years 0000 to 9999.
const FIRST: f64 = -62_167_219_200.0;
const LAST: f64 = 253_402_300_800.0;

/// A reader of a date, over the bytes of the text; places are bytes counted from 1.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

type Said = (String, usize);

impl Reader<'_> {
    fn fail<T>(&self, why: &str) -> Result<T, Said> {
        Err((why.to_owned(), self.at + 1))
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    /// Exactly `count` digits.
    fn digits(&mut self, count: usize, what: &str) -> Result<i64, Said> {
        let mut value = 0i64;
        for _ in 0..count {
            match self.peek() {
                Some(byte) if byte.is_ascii_digit() => {
                    value = value * 10 + i64::from(byte - b'0');
                    self.at += 1;
                }
                _ => return self.fail(&format!("expected the {what}")),
            }
        }
        Ok(value)
    }

    fn zone_name(&mut self) -> bool {
        let from = self.at;
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'-')
        {
            self.at += 1;
        }
        self.at > from
    }
}

/// `time.parse`: RFC 3339 and ISO 8601 with their compact and date-only forms, `T` or a space between the
/// day and the time, and a zone (`Z`, `+03:00`, `+0300`, `+03`, also set off by a space and followed by its
/// name, as `date` and `docker ps` write it). A date without a time is midnight; a time without a zone is UTC.
fn parse(text: &str) -> Result<f64, Said> {
    let trimmed = text.trim();
    let mut read = Reader {
        bytes: trimmed.as_bytes(),
        at: 0,
    };
    let year = read.digits(4, "year (four digits)")?;
    let extended = read.eat(b'-');
    let month = read.digits(2, "month (two digits)")?;
    if extended && !read.eat(b'-') {
        return read.fail("expected `-` between the month and the day");
    }
    let day = read.digits(2, "day (two digits)")?;
    if !(1..=12).contains(&month) || day < 1 || day > days_in(year, month) {
        return Err((format!("{year:04}-{month:02}-{day:02} is not a day"), 1));
    }
    let mut seconds = days_from_civil(year, month, day) as f64 * 86_400.0;
    if read.peek().is_none() {
        return Ok(seconds);
    }
    if !(read.eat(b'T') || read.eat(b't') || read.eat(b' ')) {
        return read.fail("expected `T` or a space before the time");
    }
    let hour = read.digits(2, "hour (two digits)")?;
    let (mut minute, mut second, mut fraction) = (0, 0, 0.0);
    if read.eat(b':') {
        minute = read.digits(2, "minute (two digits)")?;
        if read.eat(b':') {
            second = read.digits(2, "second (two digits)")?;
        }
    } else if read.peek().is_some_and(|byte| byte.is_ascii_digit()) {
        minute = read.digits(2, "minute (two digits)")?;
        if read.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            second = read.digits(2, "second (two digits)")?;
        }
    }
    if read.eat(b'.') || read.eat(b',') {
        let from = read.at;
        let mut scale = 0.1;
        while let Some(byte) = read.peek().filter(u8::is_ascii_digit) {
            fraction += f64::from(byte - b'0') * scale;
            scale /= 10.0;
            read.at += 1;
        }
        if read.at == from {
            return read.fail("expected the digits of a fraction of a second");
        }
    }
    if hour > 23 || minute > 59 || second > 60 {
        return Err((
            format!("{hour:02}:{minute:02}:{second:02} is not a time"),
            1,
        ));
    }
    seconds += (hour * 3600 + minute * 60 + second) as f64 + fraction;
    // The zone: none is UTC.
    let before_space = read.at;
    read.eat(b' ');
    let mut offset = 0i64;
    let mut zone = true;
    match read.peek() {
        Some(b'Z' | b'z') => read.at += 1,
        Some(sign @ (b'+' | b'-')) => {
            read.at += 1;
            let hours = read.digits(2, "hours of the zone (two digits)")?;
            let colon = read.eat(b':');
            let minutes = if colon || read.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                read.digits(2, "minutes of the zone (two digits)")?
            } else {
                0
            };
            if hours > 23 || minutes > 59 {
                return Err(("the zone is more than a day".to_owned(), read.at));
            }
            offset = (hours * 3600 + minutes * 60) * if sign == b'-' { -1 } else { 1 };
        }
        Some(b'U' | b'G')
            if trimmed[read.at..].starts_with("UTC") || trimmed[read.at..].starts_with("GMT") =>
        {
            read.at += 3;
        }
        _ => {
            // Nothing that is a zone: the space was not part of the date.
            read.at = before_space;
            zone = false;
        }
    }
    // What `date` and `docker ps` put after the offset: the name of the zone.
    if zone && read.at != trimmed.len() && read.peek() == Some(b' ') {
        read.at += 1;
        if !read.zone_name() {
            return read.fail("expected the name of the zone");
        }
    }
    if read.at != trimmed.len() {
        return read.fail("expected the end of the date");
    }
    Ok(seconds - offset as f64)
}

/// The offset of the machine's time zone from UTC at `seconds`, in seconds east of it (0 where the
/// system cannot say).
fn offset_at(seconds: f64) -> i64 {
    if !seconds.is_finite() {
        return 0;
    }
    // SAFETY: `localtime_r` fills what is ours.
    unsafe {
        let when = seconds.floor().clamp(-9.0e15, 9.0e15) as libc::time_t;
        let mut parts: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&when, &raw mut parts).is_null() {
            return 0;
        }
        let offset: i64 = parts.tm_gmtoff;
        offset
    }
}

/// `time.iso`: `2026-10-25T10:57:05Z`, or with the offset of `offset` seconds (`+03:00`), and `fractions`
/// digits of a second.
fn iso(seconds: f64, offset: i64, utc: bool, fractions: u32) -> Result<String, String> {
    if !seconds.is_finite() || seconds < FIRST || seconds >= LAST {
        return Err("the time is not in the years 0000 to 9999".to_owned());
    }
    let scale = 10i128.pow(fractions);
    let scaled = (seconds * scale as f64).round() as i128 + i128::from(offset) * scale;
    let whole = scaled.div_euclid(scale);
    let fraction = scaled.rem_euclid(scale);
    let days = whole.div_euclid(86_400) as i64;
    let in_day = whole.rem_euclid(86_400) as i64;
    let (year, month, day) = civil_from_days(days);
    if !(0..=9999).contains(&year) {
        return Err("the time is not in the years 0000 to 9999".to_owned());
    }
    let mut text = format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        in_day / 3600,
        in_day % 3600 / 60,
        in_day % 60
    );
    if fractions > 0 {
        text.push_str(&format!(".{fraction:0width$}", width = fractions as usize));
    }
    if utc {
        text.push('Z');
    } else {
        let sign = if offset < 0 { '-' } else { '+' };
        let magnitude = offset.abs();
        text.push_str(&format!(
            "{sign}{:02}:{:02}",
            magnitude / 3600,
            magnitude % 3600 / 60
        ));
    }
    Ok(text)
}

/// A timer the app started.
struct TimerHandle {
    id: u64,
    /// Whether it runs again and again: it cannot be given no time between its runs.
    every: bool,
    core: std::rc::Weak<Core>,
}

impl UserData for TimerHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // timer:cancel(): whether it was still waiting.
        methods.add_method("cancel", |_, this, ()| {
            Ok(this
                .core
                .upgrade()
                .is_some_and(|core| core.cancel_timer(this.id)))
        });
        // timer:stop(): the same as `cancel`.
        methods.add_method("stop", |_, this, ()| {
            Ok(this
                .core
                .upgrade()
                .is_some_and(|core| core.cancel_timer(this.id)))
        });
        // timer:reset([seconds]): waits again from now, for the time it had or for `seconds` (the time between
        // its runs, for a timer that runs again); whether it was waiting. One that has run or was stopped
        // is not started again.
        methods.add_method("reset", |_, this, wait: Option<f64>| {
            let delay = match wait {
                Some(wait) => {
                    let delay = seconds(wait, "timer:reset")?;
                    if this.every && delay.is_zero() {
                        return Err(crate::runtime::fault(
                            "timer:reset: the time between two runs is more than 0 seconds",
                        ));
                    }
                    Some(delay)
                }
                None => None,
            };
            let Some(core) = this.core.upgrade() else {
                return Ok(false);
            };
            core.reset_timer(this.id, delay)
                .ok_or_else(|| far_off("timer:reset", delay.unwrap_or_default()))
        });
        methods.add_method("active", |_, this, ()| {
            Ok(this
                .core
                .upgrade()
                .is_some_and(|core| core.has_timer(this.id)))
        });
    }
}
