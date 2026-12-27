//! Everything the screens read, loaded from the database (and portside) in one place and
//! reloaded after each change. Small enough to reload wholesale.

use std::collections::HashMap;

use time::{Date, Duration};

use crate::db::{Database, Exam, Habit, Mistake, Mock, Resource, Revision, Task};
use crate::errors::Result;
use crate::portside::{Portside, Summary, TimeData};
use crate::syllabus::Tree;

/// How far back logs are loaded for heatmaps and streaks.
pub const HISTORY_DAYS: i64 = 371;
/// Planner window around today.
pub const PLAN_BACK: i64 = 42;
pub const PLAN_AHEAD: i64 = 70;

/// Syllabus progress of one exam, for the exam switcher.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ExamProgress {
    /// 0..=1.
    pub completion: f64,
    pub done: usize,
    pub total: usize,
}

#[derive(Debug)]
pub struct Data {
    pub today: Date,
    pub exams: Vec<Exam>,
    pub exam: Option<Exam>,
    /// By exam id; loaded only while the exam switcher is open (`load_exam_progress`).
    pub exam_progress: HashMap<i64, ExamProgress>,
    pub tree: Tree,
    pub resources: Vec<Resource>,
    pub time: TimeData,
    /// Per-node portside summaries, filled lazily for the selected node.
    pub summaries: HashMap<String, Summary>,
    pub tasks: Vec<Task>,
    pub overdue: Vec<Task>,
    pub habits: Vec<Habit>,
    pub habit_log: HashMap<(i64, Date), i64>,
    /// The active exam's question counts.
    pub questions: HashMap<Date, i64>,
    pub questions_total: i64,
    pub question_target: i64,
    pub revisions: Vec<Revision>,
    pub mocks: Vec<Mock>,
    pub mistakes: Vec<Mistake>,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            today: Date::MIN,
            exams: Vec::new(),
            exam: None,
            exam_progress: HashMap::new(),
            tree: Tree::default(),
            resources: Vec::new(),
            time: TimeData::default(),
            summaries: HashMap::new(),
            tasks: Vec::new(),
            overdue: Vec::new(),
            habits: Vec::new(),
            habit_log: HashMap::new(),
            questions: HashMap::new(),
            questions_total: 0,
            question_target: 50,
            revisions: Vec::new(),
            mocks: Vec::new(),
            mistakes: Vec::new(),
        }
    }
}

impl Data {
    /// Reloads vestigator's own data. Portside time is loaded separately (`load_time`), since it
    /// spawns a process.
    pub fn load(&mut self, db: &Database, active: Option<&str>, today: Date) -> Result<()> {
        self.today = today;
        self.exams = db.exams()?;
        self.exam = active
            .and_then(|slug| self.exams.iter().find(|e| e.slug == slug))
            .or_else(|| self.exams.first())
            .cloned();
        match &self.exam {
            Some(exam) => {
                db.adopt_questions(exam.id)?;
                self.tree = db.tree(exam.id)?;
                self.resources = db.exam_resources(exam.id)?;
                self.revisions = db.revisions(exam.id)?;
                self.mocks = db.mocks(exam.id)?;
                self.mistakes = db.mistakes(exam.id)?;
            }
            None => {
                self.tree = Tree::default();
                self.resources.clear();
                self.revisions.clear();
                self.mocks.clear();
                self.mistakes.clear();
            }
        }
        self.tasks = db.tasks_between(
            today - Duration::days(PLAN_BACK),
            today + Duration::days(PLAN_AHEAD),
        )?;
        self.overdue = db.overdue(today)?;
        let from = today - Duration::days(HISTORY_DAYS);
        self.habits = db.habits()?;
        self.habit_log = db.habit_log(from, today)?;
        let exam_id = self.exam.as_ref().map(|e| e.id);
        self.questions = db.questions(exam_id, from, today)?;
        self.questions_total = db.questions_total(exam_id)?;
        Ok(())
    }

    /// Reads every exam's tree for its progress. Separate from `load` so that ordinary edits
    /// only read the active exam.
    pub fn load_exam_progress(&mut self, db: &Database) -> Result<()> {
        self.exam_progress.clear();
        for exam in &self.exams {
            let tree = db.tree(exam.id)?;
            let (done, total) = tree.chapter_counts(None);
            self.exam_progress.insert(
                exam.id,
                ExamProgress {
                    completion: tree.overall_completion(),
                    done,
                    total,
                },
            );
        }
        Ok(())
    }

    pub fn load_time(&mut self, portside: &Portside) {
        self.summaries.clear();
        self.time = match &self.exam {
            None => TimeData::default(),
            Some(exam) => match portside.report(&exam.slug, None) {
                Ok(entries) => TimeData::from_entries(entries),
                Err(e) => TimeData::failed(e),
            },
        };
    }

    pub fn exam_slug(&self) -> Option<&str> {
        self.exam.as_ref().map(|e| e.slug.as_str())
    }

    pub fn tasks_on(&self, day: Date) -> impl Iterator<Item = &Task> {
        self.tasks.iter().filter(move |t| t.day == Some(day))
    }

    pub fn task(&self, id: i64) -> Option<&Task> {
        self.tasks
            .iter()
            .chain(self.overdue.iter())
            .find(|t| t.id == id)
    }

    pub fn habit_count(&self, habit: i64, day: Date) -> i64 {
        self.habit_log.get(&(habit, day)).copied().unwrap_or(0)
    }

    pub fn habit_due(&self, h: &Habit, day: Date) -> bool {
        h.rule.occurs_on(h.start, day)
    }

    /// Consecutive scheduled days on which `h` met its target; unscheduled days don't break it.
    pub fn habit_streak(&self, h: &Habit) -> u32 {
        let mut d = self.today;
        if self.habit_count(h.id, d) < h.target {
            d -= Duration::days(1);
        }
        let mut n = 0;
        while d >= h.start && (self.today - d).whole_days() < HISTORY_DAYS {
            if self.habit_due(h, d) {
                if self.habit_count(h.id, d) >= h.target {
                    n += 1;
                } else {
                    break;
                }
            }
            d -= Duration::days(1);
        }
        n
    }

    pub fn questions_on(&self, day: Date) -> i64 {
        self.questions.get(&day).copied().unwrap_or(0)
    }

    /// Consecutive days meeting the question target.
    pub fn question_streak(&self) -> u32 {
        let target = self.question_target.max(1);
        crate::portside::streak(|d| self.questions_on(d) >= target, self.today)
    }

    pub fn revisions_due(&self) -> impl Iterator<Item = &Revision> {
        self.revisions.iter().filter(|r| r.next_due <= self.today)
    }

    pub fn days_left(&self) -> Option<i64> {
        let date = self.exam.as_ref()?.date?;
        Some(crate::clock::days_until(date, self.today))
    }

    /// Display name for a node key, falling back to the key itself.
    pub fn node_name(&self, key: &str) -> String {
        self.tree
            .by_key(key)
            .map(|n| n.name.clone())
            .unwrap_or_else(|| key.to_string())
    }
}
