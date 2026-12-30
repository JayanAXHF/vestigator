use time::Date;

use crate::recur::Rule;
use crate::revision::Method;

#[derive(Debug, Clone, PartialEq)]
pub struct Exam {
    pub id: i64,
    /// Stable id, sent to portside as `--link-exam`.
    pub slug: String,
    pub name: String,
    pub date: Option<Date>,
    pub preset: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resource {
    pub id: i64,
    pub node_id: i64,
    pub kind: String,
    pub title: String,
    pub url: Option<String>,
}

pub const RESOURCE_KINDS: &[(&str, &str)] = &[
    ("book", "reference book / PDF"),
    ("video", "lecture video"),
    ("notes", "short notes"),
    ("dpp", "practice sheet"),
    ("link", "external link"),
    ("problem", "judge problem / problem list"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskStatus {
    #[default]
    Todo,
    Doing,
    Done,
    /// A skipped occurrence of a recurring task: hidden, but remembered so it isn't recreated.
    Skipped,
}

impl TaskStatus {
    pub fn from_i64(n: i64) -> Self {
        match n {
            1 => Self::Doing,
            2 => Self::Done,
            3 => Self::Skipped,
            _ => Self::Todo,
        }
    }

    pub fn as_i64(self) -> i64 {
        self as i64
    }

    /// to do → doing → done → to do.
    pub fn cycle(self) -> Self {
        match self {
            Self::Todo => Self::Doing,
            Self::Doing => Self::Done,
            Self::Done | Self::Skipped => Self::Todo,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: i64,
    pub title: String,
    pub node_key: Option<String>,
    pub day: Option<Date>,
    /// `09:00-10:30`.
    pub slot: Option<String>,
    pub est_mins: Option<i64>,
    pub status: TaskStatus,
    pub parent: Option<i64>,
    pub series: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewTask {
    pub title: String,
    pub node_key: Option<String>,
    pub day: Option<Date>,
    pub slot: Option<String>,
    pub est_mins: Option<i64>,
    pub repeat: Option<Rule>,
    pub until: Option<Date>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Habit {
    pub id: i64,
    pub name: String,
    pub rule: Rule,
    pub target: i64,
    pub start: Date,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Revision {
    pub id: i64,
    pub node_id: i64,
    pub method: Method,
    /// Reviews completed so far.
    pub step: usize,
    pub next_due: Date,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Score {
    pub subject: String,
    pub obtained: f64,
    pub max: f64,
    pub attempted: Option<i64>,
    pub correct: Option<i64>,
}

impl Score {
    pub fn accuracy(&self) -> Option<f64> {
        match (self.attempted, self.correct) {
            (Some(a), Some(c)) if a > 0 => Some(c as f64 / a as f64),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mock {
    pub id: i64,
    pub name: String,
    pub day: Date,
    pub target: Option<f64>,
    pub scores: Vec<Score>,
}

impl Mock {
    pub fn total(&self) -> (f64, f64) {
        self.scores
            .iter()
            .fold((0.0, 0.0), |(o, m), s| (o + s.obtained, m + s.max))
    }

    pub fn percent(&self) -> Option<f64> {
        let (o, m) = self.total();
        (m > 0.0).then(|| o / m * 100.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MistakeKind {
    Conceptual,
    Calculation,
    Silly,
    Formula,
    Time,
}

impl MistakeKind {
    pub const ALL: [Self; 5] = [
        Self::Conceptual,
        Self::Calculation,
        Self::Silly,
        Self::Formula,
        Self::Time,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Conceptual => "conceptual",
            Self::Calculation => "calculation",
            Self::Silly => "silly",
            Self::Formula => "formula",
            Self::Time => "time",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_lowercase().as_str() {
            "conceptual" | "concept" => Self::Conceptual,
            "calculation" | "calc" | "calculative" => Self::Calculation,
            "silly" => Self::Silly,
            "formula" => Self::Formula,
            "time" | "timing" => Self::Time,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mistake {
    pub id: i64,
    pub node_key: Option<String>,
    pub mock_id: Option<i64>,
    pub kind: MistakeKind,
    pub text: String,
    pub day: Date,
}
