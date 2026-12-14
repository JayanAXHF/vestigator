//! Timing is delegated to portside, as starboard does it. vestigator never runs a clock itself:
//! it launches `portside --topic … --link-exam <exam slug> --link-path <node key>` (or
//! `--resume <id>`) in the foreground with its own TUI suspended, then reads the time back.
//!
//! - `--print-linked-summary <exam> <path>` gives one node's total, session count and the most
//!   recent unfinished session (to resume).
//! - `--print-linked-report <exam> [--since DATE]` gives per-day seconds per path, which feeds
//!   the dashboard, streaks, heatmaps and subject breakdowns. Older portside builds lack it; then
//!   those views say so and the syllabus falls back to per-node summaries.

use std::collections::{BTreeMap, HashMap};
use std::io::ErrorKind;
use std::process::Command;

use time::Date;

use crate::clock::{fmt_day, parse_day};
use crate::syllabus::Tree;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortsideError {
    NotInstalled,
    /// This portside build does not know the flag.
    Unsupported,
    Failed(String),
}

impl std::fmt::Display for PortsideError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotInstalled => f.write_str("portside is not installed or not on PATH"),
            Self::Unsupported => {
                f.write_str("this portside build has no --print-linked-report; update portside")
            }
            Self::Failed(e) => write!(f, "portside failed: {e}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Summary {
    pub secs: i64,
    pub count: i64,
    pub resumable: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayEntry {
    pub day: Date,
    pub path: String,
    pub secs: i64,
}

/// What to run in the foreground.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    New {
        topic: String,
        exam: String,
        path: String,
    },
    Resume(i64),
}

#[derive(Debug, Clone)]
pub struct Portside {
    pub bin: String,
}

impl Portside {
    pub fn new(bin: impl Into<String>) -> Self {
        Self { bin: bin.into() }
    }

    fn output(&self, args: &[&str]) -> Result<Vec<u8>, PortsideError> {
        let out = Command::new(&self.bin).args(args).output().map_err(|e| {
            if e.kind() == ErrorKind::NotFound {
                PortsideError::NotInstalled
            } else {
                PortsideError::Failed(e.to_string())
            }
        })?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            // clap rejects unknown flags with this wording and exit code 2.
            if err.contains("unexpected argument") || out.status.code() == Some(2) {
                return Err(PortsideError::Unsupported);
            }
            return Err(PortsideError::Failed(err.trim().to_string()));
        }
        Ok(out.stdout)
    }

    pub fn summary(&self, exam: &str, path: &str) -> Result<Summary, PortsideError> {
        let out = self.output(&["--print-linked-summary", exam, path])?;
        parse_summary(&out)
    }

    pub fn report(&self, exam: &str, since: Option<Date>) -> Result<Vec<DayEntry>, PortsideError> {
        let since = since.map(fmt_day);
        let mut args = vec!["--print-linked-report", exam];
        if let Some(s) = &since {
            args.extend(["--since", s.as_str()]);
        }
        let out = self.output(&args)?;
        parse_report(&out)
    }

    pub fn command(&self, launch: &Launch) -> Command {
        let mut cmd = Command::new(&self.bin);
        match launch {
            Launch::New { topic, exam, path } => {
                cmd.args(["--topic", topic, "--link-exam", exam, "--link-path", path]);
            }
            Launch::Resume(id) => {
                cmd.args(["--resume", &id.to_string()]);
            }
        }
        cmd
    }
}

fn parse_summary(out: &[u8]) -> Result<Summary, PortsideError> {
    let json: serde_json::Value = serde_json::from_slice(out)
        .map_err(|e| PortsideError::Failed(format!("invalid summary: {e}")))?;
    Ok(Summary {
        secs: json.get("total_secs").and_then(|v| v.as_i64()).unwrap_or(0),
        count: json
            .get("session_count")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
        resumable: json.get("resumable_id").and_then(|v| v.as_i64()),
    })
}

fn parse_report(out: &[u8]) -> Result<Vec<DayEntry>, PortsideError> {
    let json: serde_json::Value = serde_json::from_slice(out)
        .map_err(|e| PortsideError::Failed(format!("invalid report: {e}")))?;
    let entries = json
        .get("entries")
        .and_then(|v| v.as_array())
        .ok_or_else(|| PortsideError::Failed("report has no entries".into()))?;
    Ok(entries
        .iter()
        .filter_map(|e| {
            Some(DayEntry {
                day: parse_day(e.get("day")?.as_str()?)?,
                path: e.get("path")?.as_str()?.to_string(),
                secs: e.get("secs")?.as_i64()?,
            })
        })
        .collect())
}

/// Tracked time for the active exam, indexed for the views that need it.
#[derive(Debug, Clone, Default)]
pub struct TimeData {
    pub entries: Vec<DayEntry>,
    pub by_path: HashMap<String, i64>,
    pub by_day: BTreeMap<Date, i64>,
    /// Why per-day data is missing, if it is.
    pub error: Option<PortsideError>,
}

impl TimeData {
    pub fn from_entries(entries: Vec<DayEntry>) -> Self {
        let mut by_path = HashMap::new();
        let mut by_day = BTreeMap::new();
        for e in &entries {
            *by_path.entry(e.path.clone()).or_insert(0) += e.secs;
            *by_day.entry(e.day).or_insert(0) += e.secs;
        }
        Self {
            entries,
            by_path,
            by_day,
            error: None,
        }
    }

    pub fn failed(error: PortsideError) -> Self {
        Self {
            error: Some(error),
            ..Self::default()
        }
    }

    pub fn has_report(&self) -> bool {
        self.error.is_none()
    }

    pub fn day(&self, d: Date) -> i64 {
        self.by_day.get(&d).copied().unwrap_or(0)
    }

    pub fn range(&self, from: Date, to: Date) -> i64 {
        self.by_day.range(from..=to).map(|(_, s)| s).sum()
    }

    /// Time on `id` and everything under it.
    pub fn node_total(&self, tree: &Tree, id: i64) -> i64 {
        tree.descendants(id)
            .iter()
            .map(|n| self.by_path.get(&n.key).copied().unwrap_or(0))
            .sum()
    }

    /// Per-subject seconds in `[from, to]`, by subject key (the first path segment).
    pub fn by_subject(&self, from: Date, to: Date) -> HashMap<String, i64> {
        let mut out = HashMap::new();
        for e in self.entries.iter().filter(|e| e.day >= from && e.day <= to) {
            let subject = e.path.split('/').next().unwrap_or(&e.path).to_string();
            *out.entry(subject).or_insert(0) += e.secs;
        }
        out
    }

    /// Consecutive days with any tracked time, ending today (or yesterday, if today is empty).
    pub fn streak(&self, today: Date) -> u32 {
        streak(|d| self.day(d) > 0, today)
    }
}

/// Consecutive days satisfying `hit`, counting back from `today`, or from yesterday when today
/// has not been hit yet (so a streak isn't shown as broken first thing in the morning).
pub fn streak(hit: impl Fn(Date) -> bool, today: Date) -> u32 {
    let mut d = if hit(today) {
        today
    } else {
        match today.previous_day() {
            Some(d) => d,
            None => return 0,
        }
    };
    let mut n = 0;
    while hit(d) {
        n += 1;
        match d.previous_day() {
            Some(p) => d = p,
            None => break,
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn parses_portside_json() {
        let s =
            parse_summary(br#"{"total_secs":120,"session_count":2,"resumable_id":null}"#).unwrap();
        assert_eq!(
            s,
            Summary {
                secs: 120,
                count: 2,
                resumable: None
            }
        );
        let r = parse_report(
            br#"{"entries":[{"day":"2026-12-14","path":"phy/kinematics","secs":600},
                            {"day":"2026-12-15","path":"chem/mole","secs":60}]}"#,
        )
        .unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].day, date!(2026 - 12 - 14));
        assert!(parse_report(b"nope").is_err());
    }

    #[test]
    fn rollups_and_streaks() {
        let d = date!(2026 - 12 - 15);
        let t = TimeData::from_entries(vec![
            DayEntry {
                day: d,
                path: "phy/kin".into(),
                secs: 100,
            },
            DayEntry {
                day: d,
                path: "phy/kin/proj".into(),
                secs: 50,
            },
            DayEntry {
                day: d.previous_day().unwrap(),
                path: "chem/mole".into(),
                secs: 30,
            },
        ]);
        assert_eq!(t.day(d), 150);
        assert_eq!(t.streak(d), 2);
        assert_eq!(t.by_subject(d, d)["phy"], 150);
        let tree =
            crate::syllabus::tests_support::tree_with_keys(&["phy", "phy/kin", "phy/kin/proj"]);
        assert_eq!(t.node_total(&tree, 1), 150);
        // An empty today keeps yesterday's streak alive.
        assert_eq!(t.streak(d.next_day().unwrap()), 2);
    }
}
