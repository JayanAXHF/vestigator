//! Wall-clock helpers. Persisted days are `YYYY-MM-DD` strings in local time. A "study day" starts
//! at `rollover_hour` (default 4am), so a 1am session still counts toward the previous evening.
//! The local UTC offset is captured once at startup, before any thread is spawned, because `time`
//! refuses to read it from a multi-threaded process on Unix.

use std::sync::OnceLock;

use time::{Date, Duration, OffsetDateTime, UtcOffset, Weekday};

static LOCAL_OFFSET: OnceLock<UtcOffset> = OnceLock::new();

/// Call once from `main` before spawning threads. Later calls are ignored.
pub fn init_local_offset() {
    let offset = UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC);
    let _ = LOCAL_OFFSET.set(offset);
}

pub fn offset() -> UtcOffset {
    *LOCAL_OFFSET.get().unwrap_or(&UtcOffset::UTC)
}

pub fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc().to_offset(offset())
}

/// The study day containing `at`, with days rolling over at `rollover_hour` local time.
pub fn study_day(at: OffsetDateTime, rollover_hour: u8) -> Date {
    (at.to_offset(offset()) - Duration::hours(i64::from(rollover_hour.min(23)))).date()
}

pub fn today(rollover_hour: u8) -> Date {
    study_day(now(), rollover_hour)
}

pub fn fmt_day(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())
}

pub fn parse_day(s: &str) -> Option<Date> {
    let mut it = s.trim().splitn(3, '-');
    let y: i32 = it.next()?.parse().ok()?;
    let m: u8 = it.next()?.parse().ok()?;
    let d: u8 = it.next()?.parse().ok()?;
    Date::from_calendar_date(y, m.try_into().ok()?, d).ok()
}

/// Parses user date input relative to `today`: `today`, `tomorrow`/`tmr`, `yesterday`, a weekday
/// name (the next one, today excluded), `+3d`, or `YYYY-MM-DD`.
pub fn parse_relative(s: &str, today: Date) -> Option<Date> {
    let s = s.trim().to_lowercase();
    match s.as_str() {
        "today" | "tod" => return Some(today),
        "tomorrow" | "tmr" | "tom" => return today.next_day(),
        "yesterday" | "yday" => return today.previous_day(),
        _ => {}
    }
    if let Some(n) = s.strip_prefix('+').and_then(|r| r.strip_suffix('d')) {
        return Some(today + Duration::days(n.parse().ok()?));
    }
    if let Some(wd) = parse_weekday(&s) {
        let mut d = today.next_day()?;
        while d.weekday() != wd {
            d = d.next_day()?;
        }
        return Some(d);
    }
    parse_day(&s)
}

pub fn parse_weekday(s: &str) -> Option<Weekday> {
    Some(match s.get(..3)? {
        "mon" => Weekday::Monday,
        "tue" => Weekday::Tuesday,
        "wed" => Weekday::Wednesday,
        "thu" => Weekday::Thursday,
        "fri" => Weekday::Friday,
        "sat" => Weekday::Saturday,
        "sun" => Weekday::Sunday,
        _ => return None,
    })
}

pub fn weekday_short(w: Weekday) -> &'static str {
    match w {
        Weekday::Monday => "Mon",
        Weekday::Tuesday => "Tue",
        Weekday::Wednesday => "Wed",
        Weekday::Thursday => "Thu",
        Weekday::Friday => "Fri",
        Weekday::Saturday => "Sat",
        Weekday::Sunday => "Sun",
    }
}

/// Monday of the week containing `d`.
pub fn week_start(d: Date) -> Date {
    d - Duration::days(i64::from(d.weekday().number_days_from_monday()))
}

/// `2h 14m`, `45m`, or `0m`.
pub fn fmt_secs(secs: i64) -> String {
    let mins = secs.max(0) / 60;
    let (h, m) = (mins / 60, mins % 60);
    if h > 0 {
        format!("{h}h {m:02}m")
    } else {
        format!("{m}m")
    }
}

/// Parses `45m`, `1h30m`, `2h`, or a bare number of minutes into minutes.
pub fn parse_minutes(s: &str) -> Option<i64> {
    let s = s.trim().to_lowercase();
    if let Ok(n) = s.parse::<i64>() {
        return Some(n);
    }
    let mut total = 0;
    let mut num = String::new();
    for c in s.chars() {
        match c {
            '0'..='9' => num.push(c),
            'h' => total += num.drain(..).as_str().parse::<i64>().ok()? * 60,
            'm' => total += num.drain(..).as_str().parse::<i64>().ok()?,
            _ => return None,
        }
    }
    num.is_empty().then_some(total)
}

/// Days remaining until `target` (0 on the day itself, negative after).
pub fn days_until(target: Date, today: Date) -> i64 {
    (target - today).whole_days()
}

/// Sundays strictly after `today` up to and including `target`.
pub fn sundays_until(target: Date, today: Date) -> i64 {
    let days = days_until(target, today);
    if days <= 0 {
        return 0;
    }
    let to_first = i64::from(7 - today.weekday().number_days_from_sunday()) % 7;
    let to_first = if to_first == 0 { 7 } else { to_first };
    if to_first > days {
        0
    } else {
        1 + (days - to_first) / 7
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::{date, datetime};

    #[test]
    fn rollover_counts_late_night_toward_previous_day() {
        let late = datetime!(2026-12-15 01:30 UTC);
        assert_eq!(study_day(late, 4), date!(2026 - 12 - 14));
        assert_eq!(study_day(late, 0), date!(2026 - 12 - 15));
    }

    #[test]
    fn relative_dates() {
        let today = date!(2026 - 12 - 15); // a Tuesday
        assert_eq!(
            parse_relative("tomorrow", today),
            Some(date!(2026 - 12 - 16))
        );
        assert_eq!(parse_relative("+3d", today), Some(date!(2026 - 12 - 18)));
        assert_eq!(parse_relative("tue", today), Some(date!(2026 - 12 - 22)));
        assert_eq!(
            parse_relative("2027-01-22", today),
            Some(date!(2027 - 01 - 22))
        );
        assert_eq!(parse_relative("nope", today), None);
    }

    #[test]
    fn minutes_and_formatting() {
        assert_eq!(parse_minutes("45m"), Some(45));
        assert_eq!(parse_minutes("1h30m"), Some(90));
        assert_eq!(parse_minutes("90"), Some(90));
        assert_eq!(parse_minutes("1x"), None);
        assert_eq!(fmt_secs(8040), "2h 14m");
        assert_eq!(fmt_secs(59), "0m");
    }

    #[test]
    fn sundays() {
        let tue = date!(2026 - 12 - 15);
        assert_eq!(sundays_until(date!(2026 - 12 - 19), tue), 0);
        assert_eq!(sundays_until(date!(2026 - 12 - 20), tue), 1);
        assert_eq!(sundays_until(date!(2027 - 01 - 03), tue), 3);
        let sun = date!(2026 - 12 - 20);
        assert_eq!(sundays_until(date!(2026 - 12 - 27), sun), 1);
    }
}
