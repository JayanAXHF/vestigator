//! `:` command parsing. Arguments split on whitespace with `"double quotes"` grouping, and some
//! commands take `key:value` options (`:task Revise optics due:fri est:45m`).

use crate::action::Mode;
use crate::errors::{Result, bad};

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Quit,
    Go(Mode),
    Theme(String),
    Refresh,

    Presets,
    ExamNew {
        preset: Option<String>,
        name: String,
        date: Option<String>,
    },
    ExamUse(String),
    /// `exam` is a slug; `None` means the active exam.
    ExamDate {
        exam: Option<String>,
        date: Option<String>,
    },
    ExamRename {
        exam: Option<String>,
        name: String,
    },
    /// Open the exam switcher.
    ExamList,
    ExamDelete(String),
    /// Add a preset's subjects to the active exam.
    ExamMerge(String),

    /// Add a child of the selected syllabus node (a subject at the top level).
    Add(String),
    AddSubject(String),
    Rename(String),
    Note(Option<String>),
    Resource {
        kind: String,
        title: String,
        url: Option<String>,
    },
    Time,
    /// Filter the syllabus (`None` clears).
    Filter(Option<String>),

    Task {
        title: String,
        opts: Vec<(String, String)>,
    },
    Sub(String),

    Habit {
        name: String,
        rule: Option<String>,
        target: Option<i64>,
    },
    Solved {
        n: i64,
        relative: bool,
    },
    QuestionTarget(u32),

    RevMethod(String),

    Mock {
        name: String,
        day: Option<String>,
        target: Option<f64>,
    },
    Score {
        subject: String,
        obtained: f64,
        max: f64,
        attempted: Option<i64>,
        correct: Option<i64>,
    },

    Mistake {
        kind: String,
        text: String,
        node: Option<String>,
        mock: Option<i64>,
    },

    Rollover(u8),
    PortsideBin(String),
    Export(Option<String>),
    Import(String),
}

/// Splits on whitespace, keeping `"quoted strings"` together (quotes removed).
pub fn tokenize(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut has = false;
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                has = true;
            }
            c if c.is_whitespace() && !quoted => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

/// Separates `key:value` options whose key is in `keys` from the free words.
fn split_opts(args: &[String], keys: &[&str]) -> (Vec<String>, Vec<(String, String)>) {
    let mut words = Vec::new();
    let mut opts = Vec::new();
    for a in args {
        match a.split_once(':') {
            Some((k, v)) if keys.contains(&k) && !v.is_empty() => {
                opts.push((k.to_string(), v.to_string()))
            }
            _ => words.push(a.clone()),
        }
    }
    (words, opts)
}

fn opt<'a>(opts: &'a [(String, String)], key: &str) -> Option<&'a str> {
    opts.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn rest(args: &[String]) -> Result<String> {
    let s = args.join(" ");
    if s.trim().is_empty() {
        Err(bad("missing text"))
    } else {
        Ok(s)
    }
}

fn num<T: std::str::FromStr>(s: &str, what: &str) -> Result<T> {
    s.parse()
        .map_err(|_| bad(format!("{what} must be a number, got {s:?}")))
}

pub const TASK_KEYS: &[&str] = &["due", "est", "at", "repeat", "until", "ch"];

pub fn parse(input: &str) -> Result<Command> {
    let tokens = tokenize(input.trim());
    let Some((head, args)) = tokens.split_first() else {
        return Err(bad("empty command"));
    };
    let arg = |i: usize| args.get(i).map(String::as_str);
    Ok(match head.as_str() {
        "q" | "quit" | "exit" => Command::Quit,
        "today" | "dash" | "dashboard" | "home" => Command::Go(Mode::Dashboard),
        "syllabus" | "syl" => Command::Go(Mode::Syllabus),
        "plan" | "planner" | "todo" | "todos" => Command::Go(Mode::Planner),
        "habits" => Command::Go(Mode::Habits),
        "questions" | "qs" => Command::Go(Mode::Questions),
        "revision" | "revise" => Command::Go(Mode::Revision),
        "mocks" => Command::Go(Mode::Mocks),
        "mistakes" | "errors" => Command::Go(Mode::Mistakes),
        "stats" => Command::Go(Mode::Stats),
        "help" | "h" | "?" => Command::Go(Mode::Help),
        "theme" => Command::Theme(arg(0).ok_or_else(|| bad("usage: theme <name>"))?.into()),
        "refresh" | "reload" => Command::Refresh,
        "presets" => Command::Presets,
        "exam" => match arg(0) {
            Some("new") => {
                let preset =
                    arg(1).ok_or_else(|| bad("usage: exam new <preset|custom> <name> [date]"))?;
                let name =
                    arg(2).ok_or_else(|| bad("usage: exam new <preset|custom> <name> [date]"))?;
                Command::ExamNew {
                    preset: (preset != "custom").then(|| preset.to_string()),
                    name: name.to_string(),
                    date: arg(3).map(str::to_string),
                }
            }
            Some("use") => {
                Command::ExamUse(arg(1).ok_or_else(|| bad("usage: exam use <slug>"))?.into())
            }
            Some("date") => {
                let (words, opts) = split_opts(&args[1..], &["exam"]);
                Command::ExamDate {
                    exam: opt(&opts, "exam").map(str::to_string),
                    date: words.into_iter().next().filter(|d| d != "none"),
                }
            }
            Some("rename") => {
                let (words, opts) = split_opts(&args[1..], &["exam"]);
                Command::ExamRename {
                    exam: opt(&opts, "exam").map(str::to_string),
                    name: rest(&words)?,
                }
            }
            Some("rm" | "delete") => {
                Command::ExamDelete(arg(1).ok_or_else(|| bad("usage: exam rm <slug>"))?.into())
            }
            Some("merge" | "add") => Command::ExamMerge(
                arg(1)
                    .ok_or_else(|| bad("usage: exam merge <preset>"))?
                    .into(),
            ),
            None | Some("list" | "ls") => Command::ExamList,
            Some(other) => return Err(bad(format!("unknown exam subcommand {other}"))),
        },
        "add" | "a" => Command::Add(rest(args)?),
        "subject" => Command::AddSubject(rest(args)?),
        "rename" | "mv" => Command::Rename(rest(args)?),
        "note" | "notes" => Command::Note(rest(args).ok()),
        "res" | "resource" => {
            let kind = arg(0).ok_or_else(|| {
                bad("usage: res <book|video|notes|dpp|link|problem> <title> [url]")
            })?;
            let mut words = args[1..].to_vec();
            let url = match words.last() {
                Some(w) if w.starts_with("http://") || w.starts_with("https://") => words.pop(),
                _ => None,
            };
            Command::Resource {
                kind: kind.to_string(),
                title: rest(&words)?,
                url,
            }
        }
        "time" | "timer" | "start" => Command::Time,
        "filter" | "f" => Command::Filter(rest(args).ok()),
        "task" | "t" => {
            let (words, opts) = split_opts(args, TASK_KEYS);
            Command::Task {
                title: rest(&words)?,
                opts,
            }
        }
        "sub" | "subtask" => Command::Sub(rest(args)?),
        "habit" => {
            let (words, opts) = split_opts(args, &["every", "target"]);
            Command::Habit {
                name: rest(&words)?,
                rule: opt(&opts, "every").map(str::to_string),
                target: opt(&opts, "target").map(|t| num(t, "target")).transpose()?,
            }
        }
        "solved" | "qn" => {
            let a = arg(0).ok_or_else(|| bad("usage: solved <n> | +n | -n"))?;
            let relative = a.starts_with('+') || a.starts_with('-');
            Command::Solved {
                n: num(a.trim_start_matches('+'), "count")?,
                relative,
            }
        }
        "target" => Command::QuestionTarget(num(
            arg(0).ok_or_else(|| bad("usage: target <n>"))?,
            "target",
        )?),
        "method" => Command::RevMethod(
            arg(0)
                .ok_or_else(|| bad("usage: method standard|fibonacci|supermemo"))?
                .into(),
        ),
        "mock" => {
            let (words, opts) = split_opts(args, &["on", "target"]);
            Command::Mock {
                name: rest(&words)?,
                day: opt(&opts, "on").map(str::to_string),
                target: opt(&opts, "target").map(|t| num(t, "target")).transpose()?,
            }
        }
        "score" => {
            let usage = "usage: score <subject> <obtained>/<max> [att:N] [cor:N]";
            let (words, opts) = split_opts(args, &["att", "cor"]);
            let (frac, subject) = words.split_last().ok_or_else(|| bad(usage))?;
            let (o, m) = frac.split_once('/').ok_or_else(|| bad(usage))?;
            Command::Score {
                subject: rest(subject).map_err(|_| bad(usage))?,
                obtained: num(o, "obtained")?,
                max: num(m, "max")?,
                attempted: opt(&opts, "att").map(|v| num(v, "att")).transpose()?,
                correct: opt(&opts, "cor").map(|v| num(v, "cor")).transpose()?,
            }
        }
        "mistake" | "err" => {
            let usage = "usage: mistake <conceptual|calculation|silly|formula|time> <what happened> [ch:key] [mock:id]";
            let kind = arg(0).ok_or_else(|| bad(usage))?;
            let (words, opts) = split_opts(&args[1..], &["ch", "mock"]);
            Command::Mistake {
                kind: kind.to_string(),
                text: rest(&words).map_err(|_| bad(usage))?,
                node: opt(&opts, "ch").map(str::to_string),
                mock: opt(&opts, "mock").map(|m| num(m, "mock")).transpose()?,
            }
        }
        "rollover" => Command::Rollover(num(
            arg(0).ok_or_else(|| bad("usage: rollover <hour 0-23>"))?,
            "hour",
        )?),
        "portside" => Command::PortsideBin(rest(args)?),
        "export" => Command::Export(arg(0).map(str::to_string)),
        "import" => Command::Import(
            arg(0)
                .ok_or_else(|| bad("usage: import <backup.json>"))?
                .into(),
        ),
        other => return Err(bad(format!("unknown command: {other}"))),
    })
}

/// Option value lookup for `Command::Task` options.
pub fn task_opt<'a>(opts: &'a [(String, String)], key: &str) -> Option<&'a str> {
    opt(opts, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_quotes() {
        assert_eq!(
            tokenize(r#"exam new jee "JEE 2027" 2027-01-22"#),
            vec!["exam", "new", "jee", "JEE 2027", "2027-01-22"]
        );
        assert_eq!(tokenize(r#"a "" b"#), vec!["a", "", "b"]);
    }

    #[test]
    fn parses_tasks_with_options() {
        let c = parse("task Revise ratio 3:2 due:fri est:45m repeat:weekdays").unwrap();
        let Command::Task { title, opts } = c else {
            panic!()
        };
        assert_eq!(title, "Revise ratio 3:2");
        assert_eq!(task_opt(&opts, "due"), Some("fri"));
        assert_eq!(task_opt(&opts, "repeat"), Some("weekdays"));
    }

    #[test]
    fn exam_rename_and_date_targets() {
        let rename = |exam: Option<&str>, name: &str| Command::ExamRename {
            exam: exam.map(Into::into),
            name: name.into(),
        };
        let date = |exam: Option<&str>, date: Option<&str>| Command::ExamDate {
            exam: exam.map(Into::into),
            date: date.map(Into::into),
        };
        for (input, want) in [
            ("exam rename Final boards", rename(None, "Final boards")),
            (
                "exam rename exam:boards Final boards",
                rename(Some("boards"), "Final boards"),
            ),
            ("exam date +3d", date(None, Some("+3d"))),
            ("exam date none", date(None, None)),
            (
                "exam date exam:boards fri",
                date(Some("boards"), Some("fri")),
            ),
            ("exam date exam:boards", date(Some("boards"), None)),
        ] {
            assert_eq!(parse(input).unwrap(), want, "{input}");
        }
        assert!(parse("exam rename exam:boards").is_err());
    }

    #[test]
    fn parses_scores_mistakes_exams() {
        assert_eq!(
            parse("score Physics 64/100 att:22 cor:17").unwrap(),
            Command::Score {
                subject: "Physics".into(),
                obtained: 64.0,
                max: 100.0,
                attempted: Some(22),
                correct: Some(17)
            }
        );
        assert!(matches!(
            parse("mistake silly dropped a sign ch:phy/kinematics").unwrap(),
            Command::Mistake { node: Some(n), .. } if n == "phy/kinematics"
        ));
        assert!(matches!(
            parse(r#"exam new custom "Boards" "#).unwrap(),
            Command::ExamNew { preset: None, .. }
        ));
        assert_eq!(
            parse("solved +5").unwrap(),
            Command::Solved {
                n: 5,
                relative: true
            }
        );
        assert_eq!(
            parse("solved -3").unwrap(),
            Command::Solved {
                n: -3,
                relative: true
            }
        );
        assert!(parse("bogus").is_err());
        assert!(parse("score Physics 64").is_err());
    }
}
