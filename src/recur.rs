//! Repeat rules shared by recurring tasks and habits.

use std::fmt;

use time::{Date, Weekday};

use crate::clock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    Daily,
    Weekdays,
    Weekends,
    /// On these weekdays.
    Days(Vec<Weekday>),
    /// Every `n` days counting from the start date.
    Every(u32),
}

impl Rule {
    /// `daily`, `weekdays`, `weekends`, `mon,wed,fri` (or `weekly:mon,wed`), `every:3d`.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().to_lowercase();
        match s.as_str() {
            "daily" | "everyday" => return Some(Self::Daily),
            "weekdays" => return Some(Self::Weekdays),
            "weekends" => return Some(Self::Weekends),
            _ => {}
        }
        if let Some(n) = s.strip_prefix("every:") {
            let n: u32 = n.trim_end_matches('d').parse().ok()?;
            return (n > 0).then_some(Self::Every(n));
        }
        let list = s.strip_prefix("weekly:").unwrap_or(&s);
        let mut days: Vec<Weekday> = list
            .split(',')
            .map(clock::parse_weekday)
            .collect::<Option<_>>()?;
        days.sort_by_key(|d| d.number_days_from_monday());
        days.dedup();
        (!days.is_empty()).then_some(Self::Days(days))
    }

    pub fn occurs_on(&self, start: Date, day: Date) -> bool {
        if day < start {
            return false;
        }
        let wd = day.weekday();
        match self {
            Self::Daily => true,
            Self::Weekdays => !matches!(wd, Weekday::Saturday | Weekday::Sunday),
            Self::Weekends => matches!(wd, Weekday::Saturday | Weekday::Sunday),
            Self::Days(days) => days.contains(&wd),
            Self::Every(n) => (day - start).whole_days() % i64::from(*n) == 0,
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Daily => f.write_str("daily"),
            Self::Weekdays => f.write_str("weekdays"),
            Self::Weekends => f.write_str("weekends"),
            Self::Days(days) => {
                let names: Vec<String> = days
                    .iter()
                    .map(|d| clock::weekday_short(*d).to_lowercase())
                    .collect();
                f.write_str(&names.join(","))
            }
            Self::Every(n) => write!(f, "every:{n}d"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn parse_round_trips() {
        for s in ["daily", "weekdays", "weekends", "mon,wed,fri", "every:3d"] {
            assert_eq!(Rule::parse(s).unwrap().to_string(), s);
        }
        assert_eq!(
            Rule::parse("weekly:fri,mon").unwrap().to_string(),
            "mon,fri"
        );
        assert!(Rule::parse("every:0").is_none());
        assert!(Rule::parse("blah").is_none());
    }

    #[test]
    fn occurrences() {
        let start = date!(2026 - 12 - 14); // Monday
        let rule = Rule::parse("every:3d").unwrap();
        assert!(rule.occurs_on(start, start));
        assert!(!rule.occurs_on(start, date!(2026 - 12 - 15)));
        assert!(rule.occurs_on(start, date!(2026 - 12 - 17)));
        assert!(!Rule::Daily.occurs_on(start, date!(2026 - 12 - 13)));
        assert!(!Rule::Weekdays.occurs_on(start, date!(2026 - 12 - 19)));
        assert!(Rule::Weekends.occurs_on(start, date!(2026 - 12 - 20)));
    }
}
