//! SQLite persistence. Days are stored as `YYYY-MM-DD` text; syllabus nodes for every exam live
//! in one `nodes` table keyed by `(exam_id, key)`.

pub mod models;

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params};
use time::{Date, Duration};

use crate::clock::{fmt_day, parse_day};
use crate::errors::{Result, bad};
use crate::recur::Rule;
use crate::revision::Method;
use crate::syllabus::{Kind, Node, Preset, PresetResource, Priority, Status, Tree, slug};

pub use models::*;

pub struct Database {
    conn: Connection,
}

fn day_col(row: &Row, i: usize) -> rusqlite::Result<Date> {
    let s: String = row.get(i)?;
    Ok(parse_day(&s).unwrap_or(Date::MIN))
}

fn opt_day_col(row: &Row, i: usize) -> rusqlite::Result<Option<Date>> {
    let s: Option<String> = row.get(i)?;
    Ok(s.as_deref().and_then(parse_day))
}

/// Tables in dependency order, for backup and restore.
const TABLES: &[&str] = &[
    "exams",
    "nodes",
    "resources",
    "series",
    "tasks",
    "habits",
    "habit_log",
    "question_log",
    "revisions",
    "mocks",
    "mock_scores",
    "mistakes",
];

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::migrate(&conn)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::migrate(&conn)?;
        Ok(Self { conn })
    }

    fn migrate(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS exams (
                id     INTEGER PRIMARY KEY,
                slug   TEXT NOT NULL UNIQUE,
                name   TEXT NOT NULL,
                date   TEXT,
                preset TEXT
            );
            CREATE TABLE IF NOT EXISTS nodes (
                id       INTEGER PRIMARY KEY,
                exam_id  INTEGER NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
                parent   INTEGER REFERENCES nodes(id) ON DELETE CASCADE,
                kind     TEXT NOT NULL,
                key      TEXT NOT NULL,
                name     TEXT NOT NULL,
                priority TEXT,
                notes    TEXT,
                lec      INTEGER NOT NULL DEFAULT 0,
                prac     INTEGER NOT NULL DEFAULT 0,
                rev      INTEGER NOT NULL DEFAULT 0,
                ord      INTEGER NOT NULL DEFAULT 0,
                UNIQUE (exam_id, key)
            );
            CREATE TABLE IF NOT EXISTS resources (
                id      INTEGER PRIMARY KEY,
                node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
                kind    TEXT NOT NULL,
                title   TEXT NOT NULL,
                url     TEXT
            );
            CREATE TABLE IF NOT EXISTS series (
                id       INTEGER PRIMARY KEY,
                title    TEXT NOT NULL,
                rule     TEXT NOT NULL,
                start    TEXT NOT NULL,
                until    TEXT,
                node_key TEXT,
                slot     TEXT,
                est_mins INTEGER
            );
            CREATE TABLE IF NOT EXISTS tasks (
                id       INTEGER PRIMARY KEY,
                title    TEXT NOT NULL,
                node_key TEXT,
                day      TEXT,
                slot     TEXT,
                est_mins INTEGER,
                status   INTEGER NOT NULL DEFAULT 0,
                parent   INTEGER REFERENCES tasks(id) ON DELETE CASCADE,
                series   INTEGER REFERENCES series(id) ON DELETE CASCADE,
                UNIQUE (series, day)
            );
            CREATE INDEX IF NOT EXISTS idx_tasks_day ON tasks(day);
            CREATE TABLE IF NOT EXISTS habits (
                id       INTEGER PRIMARY KEY,
                name     TEXT NOT NULL,
                rule     TEXT NOT NULL,
                target   INTEGER NOT NULL DEFAULT 1,
                start    TEXT NOT NULL,
                archived INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS habit_log (
                habit_id INTEGER NOT NULL REFERENCES habits(id) ON DELETE CASCADE,
                day      TEXT NOT NULL,
                count    INTEGER NOT NULL,
                PRIMARY KEY (habit_id, day)
            );
            CREATE TABLE IF NOT EXISTS question_log (
                exam_id INTEGER REFERENCES exams(id) ON DELETE CASCADE,
                day     TEXT NOT NULL,
                count   INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS revisions (
                id       INTEGER PRIMARY KEY,
                node_id  INTEGER NOT NULL UNIQUE REFERENCES nodes(id) ON DELETE CASCADE,
                method   TEXT NOT NULL,
                step     INTEGER NOT NULL DEFAULT 0,
                next_due TEXT NOT NULL,
                done     INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS mocks (
                id      INTEGER PRIMARY KEY,
                exam_id INTEGER NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
                name    TEXT NOT NULL,
                day     TEXT NOT NULL,
                target  REAL
            );
            CREATE TABLE IF NOT EXISTS mock_scores (
                mock_id   INTEGER NOT NULL REFERENCES mocks(id) ON DELETE CASCADE,
                subject   TEXT NOT NULL,
                obtained  REAL NOT NULL,
                max       REAL NOT NULL,
                attempted INTEGER,
                correct   INTEGER,
                PRIMARY KEY (mock_id, subject)
            );
            CREATE TABLE IF NOT EXISTS mistakes (
                id       INTEGER PRIMARY KEY,
                exam_id  INTEGER NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
                node_key TEXT,
                mock_id  INTEGER REFERENCES mocks(id) ON DELETE SET NULL,
                kind     TEXT NOT NULL,
                text     TEXT NOT NULL,
                day      TEXT NOT NULL
            );",
        )?;
        Self::migrate_question_log(conn)
    }

    /// Question counts used to be global, one row per day. Rebuilds that table with an exam
    /// column; the old rows stay unassigned until `adopt_questions`.
    fn migrate_question_log(conn: &Connection) -> Result<()> {
        let per_exam: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('question_log') WHERE name = 'exam_id')",
            [],
            |r| r.get(0),
        )?;
        let tx = conn.unchecked_transaction()?;
        if !per_exam {
            tx.execute_batch(
                "ALTER TABLE question_log RENAME TO question_log_old;
                CREATE TABLE question_log (
                    exam_id INTEGER REFERENCES exams(id) ON DELETE CASCADE,
                    day     TEXT NOT NULL,
                    count   INTEGER NOT NULL
                );
                INSERT INTO question_log (day, count) SELECT day, count FROM question_log_old;
                DROP TABLE question_log_old;",
            )?;
        }
        // Not a primary key: NULLs would count as distinct.
        tx.execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_question_log
             ON question_log (COALESCE(exam_id, 0), day);",
        )?;
        tx.commit()?;
        Ok(())
    }

    // ---------------------------------------------------------------- exams

    pub fn exams(&self) -> Result<Vec<Exam>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, slug, name, date, preset FROM exams ORDER BY date IS NULL, date, id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Exam {
                id: r.get(0)?,
                slug: r.get(1)?,
                name: r.get(2)?,
                date: opt_day_col(r, 3)?,
                preset: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn exam(&self, slug: &str) -> Result<Option<Exam>> {
        Ok(self.exams()?.into_iter().find(|e| e.slug == slug))
    }

    /// Creates an exam with a unique slug derived from `name`, optionally filled from a preset.
    pub fn create_exam(
        &mut self,
        name: &str,
        date: Option<Date>,
        preset: Option<&Preset>,
    ) -> Result<Exam> {
        let base = slug(name);
        let base = if base.is_empty() {
            "exam".to_string()
        } else {
            base
        };
        let mut candidate = base.clone();
        let mut n = 2;
        while self.exam(&candidate)?.is_some() {
            candidate = format!("{base}-{n}");
            n += 1;
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO exams (slug, name, date, preset) VALUES (?1, ?2, ?3, ?4)",
            params![
                candidate,
                name,
                date.map(fmt_day),
                preset.map(|p| p.id.clone())
            ],
        )?;
        let exam_id = tx.last_insert_rowid();
        if let Some(p) = preset {
            insert_preset(&tx, exam_id, p)?;
        }
        tx.commit()?;
        Ok(Exam {
            id: exam_id,
            slug: candidate,
            name: name.to_string(),
            date,
            preset: preset.map(|p| p.id.clone()),
        })
    }

    /// Adds a preset's subjects to an existing exam, skipping subjects whose key already exists.
    pub fn merge_preset(&mut self, exam_id: i64, preset: &Preset) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let n = insert_preset(&tx, exam_id, preset)?;
        tx.commit()?;
        Ok(n)
    }

    pub fn set_exam_date(&self, exam_id: i64, date: Option<Date>) -> Result<()> {
        self.conn.execute(
            "UPDATE exams SET date = ?2 WHERE id = ?1",
            params![exam_id, date.map(fmt_day)],
        )?;
        Ok(())
    }

    pub fn rename_exam(&self, exam_id: i64, name: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE exams SET name = ?2 WHERE id = ?1",
            params![exam_id, name],
        )?;
        Ok(())
    }

    pub fn delete_exam(&self, exam_id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM exams WHERE id = ?1", params![exam_id])?;
        Ok(())
    }

    // ---------------------------------------------------------------- syllabus

    pub fn tree(&self, exam_id: i64) -> Result<Tree> {
        let mut stmt = self.conn.prepare(
            "SELECT id, parent, kind, key, name, priority, notes, lec, prac, rev, ord
             FROM nodes WHERE exam_id = ?1",
        )?;
        let rows = stmt.query_map(params![exam_id], |r| {
            let kind: String = r.get(2)?;
            let priority: Option<String> = r.get(5)?;
            Ok(Node {
                id: r.get(0)?,
                parent: r.get(1)?,
                kind: Kind::parse(&kind).unwrap_or(Kind::Topic),
                key: r.get(3)?,
                name: r.get(4)?,
                priority: priority.as_deref().and_then(Priority::parse),
                notes: r.get(6)?,
                tracks: [
                    Status::from_u8(r.get(7)?),
                    Status::from_u8(r.get(8)?),
                    Status::from_u8(r.get(9)?),
                ],
                ord: r.get(10)?,
            })
        })?;
        Ok(Tree::new(rows.collect::<rusqlite::Result<_>>()?))
    }

    /// Adds a node under `parent` (a subject when `None`), deriving a unique key from its name.
    pub fn add_node(
        &self,
        exam_id: i64,
        parent: Option<&Node>,
        kind: Kind,
        name: &str,
    ) -> Result<i64> {
        let stem = slug(name);
        if stem.is_empty() {
            return Err(bad("name needs at least one letter or digit"));
        }
        // Units are organisational only, so their key is marked with `~` to keep it out of the
        // chapter namespace: `phy/~mechanics` vs `phy/kinematics`.
        let base = match (parent, kind) {
            (None, _) => stem,
            (Some(p), Kind::Chapter) => {
                let subject_key = p.key.split('/').next().unwrap_or(&p.key);
                format!("{subject_key}/{stem}")
            }
            (Some(p), Kind::Unit) => format!("{}/~{stem}", p.key),
            (Some(p), _) => format!("{}/{stem}", p.key),
        };
        let mut key = base.clone();
        let mut n = 2;
        while self.node_key_exists(exam_id, &key)? {
            key = format!("{base}-{n}");
            n += 1;
        }
        let ord: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(ord), -1) + 1 FROM nodes WHERE exam_id = ?1 AND parent IS ?2",
            params![exam_id, parent.map(|p| p.id)],
            |r| r.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO nodes (exam_id, parent, kind, key, name, ord) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![exam_id, parent.map(|p| p.id), kind.as_str(), key, name, ord],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    fn node_key_exists(&self, exam_id: i64, key: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM nodes WHERE exam_id = ?1 AND key = ?2",
                params![exam_id, key],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    pub fn rename_node(&self, id: i64, name: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE nodes SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        Ok(())
    }

    pub fn delete_node(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM nodes WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn set_tracks(&self, id: i64, tracks: [Status; 3]) -> Result<()> {
        self.conn.execute(
            "UPDATE nodes SET lec = ?2, prac = ?3, rev = ?4 WHERE id = ?1",
            params![id, tracks[0].as_u8(), tracks[1].as_u8(), tracks[2].as_u8()],
        )?;
        Ok(())
    }

    pub fn set_priority(&self, id: i64, p: Option<Priority>) -> Result<()> {
        self.conn.execute(
            "UPDATE nodes SET priority = ?2 WHERE id = ?1",
            params![id, p.map(|p| p.letter().to_string())],
        )?;
        Ok(())
    }

    pub fn set_notes(&self, id: i64, notes: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE nodes SET notes = ?2 WHERE id = ?1",
            params![id, notes],
        )?;
        Ok(())
    }

    /// Swaps `id` with its neighbour in sibling order (`delta` = -1 up, +1 down).
    pub fn move_node(&self, tree: &Tree, id: i64, delta: i64) -> Result<()> {
        let Some(node) = tree.get(id) else {
            return Ok(());
        };
        let siblings: Vec<&Node> = tree.children(node.parent).collect();
        let Some(pos) = siblings.iter().position(|n| n.id == id) else {
            return Ok(());
        };
        let other = pos as i64 + delta;
        if other < 0 || other >= siblings.len() as i64 {
            return Ok(());
        }
        let other = siblings[other as usize];
        for (i, n) in siblings.iter().enumerate() {
            self.conn.execute(
                "UPDATE nodes SET ord = ?2 WHERE id = ?1",
                params![n.id, i as i64],
            )?;
        }
        self.conn.execute(
            "UPDATE nodes SET ord = ?2 WHERE id = ?1",
            params![id, pos as i64 + delta],
        )?;
        self.conn.execute(
            "UPDATE nodes SET ord = ?2 WHERE id = ?1",
            params![other.id, pos as i64],
        )?;
        Ok(())
    }

    pub fn resources(&self, node_id: i64) -> Result<Vec<Resource>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, node_id, kind, title, url FROM resources WHERE node_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![node_id], |r| {
            Ok(Resource {
                id: r.get(0)?,
                node_id: r.get(1)?,
                kind: r.get(2)?,
                title: r.get(3)?,
                url: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every resource attached to any node of `exam_id`.
    pub fn exam_resources(&self, exam_id: i64) -> Result<Vec<Resource>> {
        let mut stmt = self.conn.prepare(
            "SELECT r.id, r.node_id, r.kind, r.title, r.url FROM resources r
             JOIN nodes n ON n.id = r.node_id WHERE n.exam_id = ?1 ORDER BY r.id",
        )?;
        let rows = stmt.query_map(params![exam_id], |r| {
            Ok(Resource {
                id: r.get(0)?,
                node_id: r.get(1)?,
                kind: r.get(2)?,
                title: r.get(3)?,
                url: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_resource(
        &self,
        node_id: i64,
        kind: &str,
        title: &str,
        url: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO resources (node_id, kind, title, url) VALUES (?1, ?2, ?3, ?4)",
            params![node_id, kind, title, url],
        )?;
        Ok(())
    }

    pub fn delete_resource(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM resources WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------------------------------------------------------------- planner

    pub fn add_task(&self, t: &NewTask, today: Date) -> Result<i64> {
        if let Some(rule) = &t.repeat {
            let start = t.day.unwrap_or(today);
            self.conn.execute(
                "INSERT INTO series (title, rule, start, until, node_key, slot, est_mins)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    t.title,
                    rule.to_string(),
                    fmt_day(start),
                    t.until.map(fmt_day),
                    t.node_key,
                    t.slot,
                    t.est_mins
                ],
            )?;
            let id = self.conn.last_insert_rowid();
            self.materialize(start)?;
            return Ok(id);
        }
        self.conn.execute(
            "INSERT INTO tasks (title, node_key, day, slot, est_mins) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![t.title, t.node_key, t.day.map(fmt_day), t.slot, t.est_mins],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn add_subtask(&self, parent: &Task, title: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO tasks (title, node_key, day, parent) VALUES (?1, ?2, ?3, ?4)",
            params![title, parent.node_key, parent.day.map(fmt_day), parent.id],
        )?;
        Ok(())
    }

    /// Creates the occurrence row of every series that falls on `day` and has none yet.
    pub fn materialize(&self, day: Date) -> Result<()> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, rule, start, until, node_key, slot, est_mins FROM series",
        )?;
        let series = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    day_col(r, 3)?,
                    opt_day_col(r, 4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<i64>>(7)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, title, rule, start, until, node_key, slot, est) in series {
            let Some(rule) = Rule::parse(&rule) else {
                continue;
            };
            if until.is_some_and(|u| day > u) || !rule.occurs_on(start, day) {
                continue;
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO tasks (title, node_key, day, slot, est_mins, series)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![title, node_key, fmt_day(day), slot, est, id],
            )?;
        }
        Ok(())
    }

    /// Tasks due in `[from, to]` plus undated ones, recurring occurrences included, top-level and
    /// subtasks alike. Ordered by day, slot, then creation.
    pub fn tasks_between(&self, from: Date, to: Date) -> Result<Vec<Task>> {
        let mut d = from;
        while d <= to {
            self.materialize(d)?;
            d = d.next_day().unwrap_or(Date::MAX);
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, title, node_key, day, slot, est_mins, status, parent, series FROM tasks
             WHERE status != 3 AND (day IS NULL OR (day >= ?1 AND day <= ?2))
             ORDER BY day IS NULL, day, slot IS NULL, slot, id",
        )?;
        let rows = stmt.query_map(params![fmt_day(from), fmt_day(to)], task_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Unfinished tasks dated before `day` (the backlog).
    pub fn overdue(&self, day: Date) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, node_key, day, slot, est_mins, status, parent, series FROM tasks
             WHERE status IN (0, 1) AND day < ?1 ORDER BY day, id",
        )?;
        let rows = stmt.query_map(params![fmt_day(day)], task_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_task_status(&self, id: i64, status: TaskStatus) -> Result<()> {
        self.conn.execute(
            "UPDATE tasks SET status = ?2 WHERE id = ?1",
            params![id, status.as_i64()],
        )?;
        Ok(())
    }

    pub fn reschedule_task(&self, id: i64, day: Option<Date>) -> Result<()> {
        self.conn.execute(
            "UPDATE tasks SET day = ?2, series = NULL WHERE id = ?1",
            params![id, day.map(fmt_day)],
        )?;
        Ok(())
    }

    pub fn rename_task(&self, id: i64, title: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE tasks SET title = ?2 WHERE id = ?1",
            params![id, title],
        )?;
        Ok(())
    }

    /// Deletes a one-off task, or skips a recurring occurrence so it is not recreated.
    pub fn delete_task(&self, task: &Task) -> Result<()> {
        if task.series.is_some() && task.parent.is_none() {
            self.set_task_status(task.id, TaskStatus::Skipped)
        } else {
            self.conn
                .execute("DELETE FROM tasks WHERE id = ?1", params![task.id])?;
            Ok(())
        }
    }

    /// Ends a series: no occurrences after `from - 1`, and unfinished future ones are removed.
    pub fn end_series(&self, series: i64, from: Date) -> Result<()> {
        let last = from.previous_day().unwrap_or(from);
        self.conn.execute(
            "UPDATE series SET until = ?2 WHERE id = ?1",
            params![series, fmt_day(last)],
        )?;
        self.conn.execute(
            "DELETE FROM tasks WHERE series = ?1 AND day >= ?2 AND status != 2",
            params![series, fmt_day(from)],
        )?;
        Ok(())
    }

    pub fn series_rule(&self, series: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT rule FROM series WHERE id = ?1",
                params![series],
                |r| r.get(0),
            )
            .optional()?)
    }

    // ---------------------------------------------------------------- habits

    pub fn habits(&self) -> Result<Vec<Habit>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, rule, target, start FROM habits WHERE archived = 0 ORDER BY id",
        )?;
        let rows = stmt.query_map([], |r| {
            let rule: String = r.get(2)?;
            Ok(Habit {
                id: r.get(0)?,
                name: r.get(1)?,
                rule: Rule::parse(&rule).unwrap_or(Rule::Daily),
                target: r.get(3)?,
                start: day_col(r, 4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_habit(&self, name: &str, rule: &Rule, target: i64, start: Date) -> Result<()> {
        self.conn.execute(
            "INSERT INTO habits (name, rule, target, start) VALUES (?1, ?2, ?3, ?4)",
            params![name, rule.to_string(), target.max(1), fmt_day(start)],
        )?;
        Ok(())
    }

    pub fn archive_habit(&self, id: i64) -> Result<()> {
        self.conn
            .execute("UPDATE habits SET archived = 1 WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Log counts in `[from, to]`, keyed by `(habit, day)`.
    pub fn habit_log(&self, from: Date, to: Date) -> Result<HashMap<(i64, Date), i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT habit_id, day, count FROM habit_log WHERE day >= ?1 AND day <= ?2")?;
        let rows = stmt.query_map(params![fmt_day(from), fmt_day(to)], |r| {
            Ok(((r.get(0)?, day_col(r, 1)?), r.get(2)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn bump_habit(&self, id: i64, day: Date, delta: i64) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO habit_log (habit_id, day, count) VALUES (?1, ?2, MAX(?3, 0))
             ON CONFLICT (habit_id, day) DO UPDATE SET count = MAX(count + ?3, 0)",
            params![id, fmt_day(day), delta],
        )?;
        Ok(self.conn.query_row(
            "SELECT count FROM habit_log WHERE habit_id = ?1 AND day = ?2",
            params![id, fmt_day(day)],
            |r| r.get(0),
        )?)
    }

    // ---------------------------------------------------------------- questions

    /// Sets the count for `day`. `exam` is `None` only while there are no exams.
    pub fn set_questions(&self, exam: Option<i64>, day: Date, count: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO question_log (exam_id, day, count) VALUES (?1, ?2, ?3)
             ON CONFLICT (COALESCE(exam_id, 0), day) DO UPDATE SET count = ?3",
            params![exam, fmt_day(day), count],
        )?;
        Ok(())
    }

    /// Gives counts that belong to no exam to `exam`: those logged before counts were kept per
    /// exam, restored from such a backup, or logged before the first exam existed.
    pub fn adopt_questions(&self, exam: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE question_log SET exam_id = ?1 WHERE exam_id IS NULL",
            params![exam],
        )?;
        Ok(())
    }

    pub fn questions(&self, exam: Option<i64>, from: Date, to: Date) -> Result<HashMap<Date, i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT day, count FROM question_log
             WHERE exam_id IS ?1 AND day >= ?2 AND day <= ?3",
        )?;
        let rows = stmt.query_map(params![exam, fmt_day(from), fmt_day(to)], |r| {
            Ok((day_col(r, 0)?, r.get(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn questions_total(&self, exam: Option<i64>) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(SUM(count), 0) FROM question_log WHERE exam_id IS ?1",
            params![exam],
            |r| r.get(0),
        )?)
    }

    // ---------------------------------------------------------------- revision

    /// Puts a node on the revision ladder: first review `intervals[0]` days after `today`.
    /// Re-adding a finished or existing node restarts it.
    pub fn add_revision(&self, node_id: i64, method: Method, today: Date) -> Result<Date> {
        let due = today + Duration::days(method.interval_after(0).unwrap_or(1));
        self.conn.execute(
            "INSERT INTO revisions (node_id, method, step, next_due, done) VALUES (?1, ?2, 0, ?3, 0)
             ON CONFLICT (node_id) DO UPDATE SET method = ?2, step = 0, next_due = ?3, done = 0",
            params![node_id, method.label(), fmt_day(due)],
        )?;
        Ok(due)
    }

    pub fn revisions(&self, exam_id: i64) -> Result<Vec<Revision>> {
        let mut stmt = self.conn.prepare(
            "SELECT r.id, r.node_id, r.method, r.step, r.next_due FROM revisions r
             JOIN nodes n ON n.id = r.node_id
             WHERE n.exam_id = ?1 AND r.done = 0 ORDER BY r.next_due, r.id",
        )?;
        let rows = stmt.query_map(params![exam_id], |r| {
            let method: String = r.get(2)?;
            Ok(Revision {
                id: r.get(0)?,
                node_id: r.get(1)?,
                method: Method::parse(&method).unwrap_or_default(),
                step: r.get::<_, i64>(3)? as usize,
                next_due: day_col(r, 4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Records a review done `today`. Returns the next due date, or `None` when the ladder ends.
    pub fn review(&self, rev: &Revision, today: Date) -> Result<Option<Date>> {
        let step = rev.step + 1;
        match rev.method.interval_after(step) {
            Some(days) => {
                let due = today + Duration::days(days);
                self.conn.execute(
                    "UPDATE revisions SET step = ?2, next_due = ?3 WHERE id = ?1",
                    params![rev.id, step as i64, fmt_day(due)],
                )?;
                Ok(Some(due))
            }
            None => {
                self.conn.execute(
                    "UPDATE revisions SET step = ?2, done = 1 WHERE id = ?1",
                    params![rev.id, step as i64],
                )?;
                Ok(None)
            }
        }
    }

    pub fn drop_revision(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM revisions WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------------------------------------------------------------- mocks

    pub fn mocks(&self, exam_id: i64) -> Result<Vec<Mock>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, day, target FROM mocks WHERE exam_id = ?1 ORDER BY day, id",
        )?;
        let mut mocks = stmt
            .query_map(params![exam_id], |r| {
                Ok(Mock {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    day: day_col(r, 2)?,
                    target: r.get(3)?,
                    scores: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut stmt = self.conn.prepare(
            "SELECT subject, obtained, max, attempted, correct FROM mock_scores
             WHERE mock_id = ?1 ORDER BY rowid",
        )?;
        for m in &mut mocks {
            m.scores = stmt
                .query_map(params![m.id], |r| {
                    Ok(Score {
                        subject: r.get(0)?,
                        obtained: r.get(1)?,
                        max: r.get(2)?,
                        attempted: r.get(3)?,
                        correct: r.get(4)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
        }
        Ok(mocks)
    }

    pub fn add_mock(
        &self,
        exam_id: i64,
        name: &str,
        day: Date,
        target: Option<f64>,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO mocks (exam_id, name, day, target) VALUES (?1, ?2, ?3, ?4)",
            params![exam_id, name, fmt_day(day), target],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn delete_mock(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM mocks WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn set_score(&self, mock_id: i64, s: &Score) -> Result<()> {
        self.conn.execute(
            "INSERT INTO mock_scores (mock_id, subject, obtained, max, attempted, correct)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (mock_id, subject) DO UPDATE SET
               obtained = ?3, max = ?4, attempted = ?5, correct = ?6",
            params![
                mock_id,
                s.subject,
                s.obtained,
                s.max,
                s.attempted,
                s.correct
            ],
        )?;
        Ok(())
    }

    // ---------------------------------------------------------------- mistakes

    pub fn mistakes(&self, exam_id: i64) -> Result<Vec<Mistake>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, node_key, mock_id, kind, text, day FROM mistakes
             WHERE exam_id = ?1 ORDER BY day DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![exam_id], |r| {
            let kind: String = r.get(3)?;
            Ok(Mistake {
                id: r.get(0)?,
                node_key: r.get(1)?,
                mock_id: r.get(2)?,
                kind: MistakeKind::parse(&kind).unwrap_or(MistakeKind::Conceptual),
                text: r.get(4)?,
                day: day_col(r, 5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_mistake(
        &self,
        exam_id: i64,
        kind: MistakeKind,
        text: &str,
        node_key: Option<&str>,
        mock_id: Option<i64>,
        day: Date,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO mistakes (exam_id, node_key, mock_id, kind, text, day)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                exam_id,
                node_key,
                mock_id,
                kind.as_str(),
                text,
                fmt_day(day)
            ],
        )?;
        Ok(())
    }

    pub fn delete_mistake(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM mistakes WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------------------------------------------------------------- backup

    /// Every table as `{ table: [ {column: value} ] }`.
    pub fn export_json(&self) -> Result<serde_json::Value> {
        let mut out = serde_json::Map::new();
        out.insert("vestigator_backup".into(), 1.into());
        for table in TABLES {
            let mut stmt = self.conn.prepare(&format!("SELECT * FROM {table}"))?;
            let cols: Vec<String> = stmt.column_names().iter().map(|c| c.to_string()).collect();
            let rows = stmt
                .query_map([], |r| {
                    let mut obj = serde_json::Map::new();
                    for (i, c) in cols.iter().enumerate() {
                        let v = match r.get_ref(i)? {
                            rusqlite::types::ValueRef::Null => serde_json::Value::Null,
                            rusqlite::types::ValueRef::Integer(n) => n.into(),
                            rusqlite::types::ValueRef::Real(f) => f.into(),
                            rusqlite::types::ValueRef::Text(t) => {
                                String::from_utf8_lossy(t).into_owned().into()
                            }
                            rusqlite::types::ValueRef::Blob(_) => serde_json::Value::Null,
                        };
                        obj.insert(c.clone(), v);
                    }
                    Ok(serde_json::Value::Object(obj))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            out.insert(table.to_string(), rows.into());
        }
        Ok(serde_json::Value::Object(out))
    }

    /// Replaces all data with a backup written by `export_json`. All-or-nothing.
    pub fn import_json(&mut self, backup: &serde_json::Value) -> Result<usize> {
        if backup.get("vestigator_backup").is_none() {
            return Err(bad("not a vestigator backup"));
        }
        let tx = self.conn.transaction()?;
        for table in TABLES.iter().rev() {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        let mut count = 0;
        for table in TABLES {
            let Some(rows) = backup.get(*table).and_then(|v| v.as_array()) else {
                continue;
            };
            for row in rows {
                let Some(obj) = row.as_object() else { continue };
                let cols: Vec<&String> = obj.keys().collect();
                if cols
                    .iter()
                    .any(|c| !c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))
                {
                    return Err(bad(format!("bad column name in {table}")));
                }
                let sql = format!(
                    "INSERT INTO {table} ({}) VALUES ({})",
                    cols.iter()
                        .map(|c| c.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    (1..=cols.len())
                        .map(|i| format!("?{i}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                let values: Vec<rusqlite::types::Value> = cols
                    .iter()
                    .map(|c| match &obj[*c] {
                        serde_json::Value::Null => rusqlite::types::Value::Null,
                        serde_json::Value::Bool(b) => rusqlite::types::Value::Integer(*b as i64),
                        serde_json::Value::Number(n) => match n.as_i64() {
                            Some(i) => rusqlite::types::Value::Integer(i),
                            None => rusqlite::types::Value::Real(n.as_f64().unwrap_or(0.0)),
                        },
                        serde_json::Value::String(s) => rusqlite::types::Value::Text(s.clone()),
                        other => rusqlite::types::Value::Text(other.to_string()),
                    })
                    .collect();
                tx.execute(&sql, rusqlite::params_from_iter(values))?;
                count += 1;
            }
        }
        tx.commit()?;
        Ok(count)
    }
}

fn task_row(r: &Row) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get(0)?,
        title: r.get(1)?,
        node_key: r.get(2)?,
        day: opt_day_col(r, 3)?,
        slot: r.get(4)?,
        est_mins: r.get(5)?,
        status: TaskStatus::from_i64(r.get(6)?),
        parent: r.get(7)?,
        series: r.get(8)?,
    })
}

/// Inserts a preset's tree under `exam_id`. Subjects whose key already exists are skipped.
fn insert_preset(tx: &rusqlite::Transaction, exam_id: i64, p: &Preset) -> Result<usize> {
    let mut inserted = 0;
    let mut subject_ord: i64 = tx.query_row(
        "SELECT COALESCE(MAX(ord), -1) + 1 FROM nodes WHERE exam_id = ?1 AND parent IS NULL",
        params![exam_id],
        |r| r.get(0),
    )?;
    let mut insert = |parent: Option<i64>,
                      kind: Kind,
                      key: &str,
                      name: &str,
                      priority: Option<&str>,
                      ord: i64|
     -> Result<i64> {
        tx.execute(
            "INSERT INTO nodes (exam_id, parent, kind, key, name, priority, ord)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                exam_id,
                parent,
                kind.as_str(),
                key,
                name,
                priority
                    .and_then(Priority::parse)
                    .map(|p| p.letter().to_string()),
                ord
            ],
        )?;
        inserted += 1;
        Ok(tx.last_insert_rowid())
    };
    for s in &p.subjects {
        let exists = tx
            .query_row(
                "SELECT 1 FROM nodes WHERE exam_id = ?1 AND key = ?2",
                params![exam_id, s.key],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if exists {
            continue;
        }
        let sid = insert(None, Kind::Subject, &s.key, &s.name, None, subject_ord)?;
        subject_ord += 1;
        for (ui, u) in s.units.iter().enumerate() {
            let ukey = format!("{}/~{}", s.key, slug(&u.name));
            let uid = insert(Some(sid), Kind::Unit, &ukey, &u.name, None, ui as i64)?;
            for (ci, c) in u.chapters.iter().enumerate() {
                let ckey = format!("{}/{}", s.key, c.key);
                let cid = insert(
                    Some(uid),
                    Kind::Chapter,
                    &ckey,
                    &c.name,
                    c.priority.as_deref(),
                    ci as i64,
                )?;
                insert_resources(tx, cid, &c.resources)?;
                for (ti, t) in c.topics.iter().enumerate() {
                    let tkey = format!("{ckey}/{}", slug(t.name()));
                    let tid = insert(Some(cid), Kind::Topic, &tkey, t.name(), None, ti as i64)?;
                    insert_resources(tx, tid, t.resources())?;
                }
            }
        }
    }
    Ok(inserted)
}

fn insert_resources(
    tx: &rusqlite::Transaction,
    node_id: i64,
    resources: &[PresetResource],
) -> Result<()> {
    for r in resources {
        tx.execute(
            "INSERT INTO resources (node_id, kind, title, url) VALUES (?1, ?2, ?3, ?4)",
            params![node_id, r.kind, r.title, r.url],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    const PRESET: &str = r#"
        id = "mini"
        name = "Mini"
        [[subject]]
        key = "phy"
        name = "Physics"
        [[subject.unit]]
        name = "Mechanics"
        [[subject.unit.chapter]]
        key = "kinematics"
        name = "Kinematics"
        priority = "A"
        resource = [{ kind = "notes", title = "Kinematics notes", url = "https://example.com/k" }]
        topics = [
            "Projectile motion",
            { name = "Relative velocity", resource = [{ kind = "problem", title = "River crossing" }] },
        ]
        [[subject.unit.chapter]]
        key = "nlm"
        name = "Laws of Motion"
    "#;

    fn db_with_exam() -> (Database, Exam) {
        let mut db = Database::open_in_memory().unwrap();
        let p = Preset::parse_toml(PRESET).unwrap();
        let exam = db
            .create_exam("JEE 2027", Some(date!(2027 - 01 - 22)), Some(&p))
            .unwrap();
        (db, exam)
    }

    #[test]
    fn preset_installs_a_keyed_tree() {
        let (mut db, exam) = db_with_exam();
        assert_eq!(exam.slug, "jee-2027");
        let tree = db.tree(exam.id).unwrap();
        let kin = tree.by_key("phy/kinematics").unwrap();
        assert_eq!(kin.priority, Some(Priority::A));
        assert_eq!(tree.children(Some(kin.id)).count(), 2);
        assert!(tree.by_key("phy/kinematics/projectile-motion").is_some());
        assert!(tree.by_key("phy/~mechanics").is_some());
        // Chapter and topic resources land on their own nodes.
        let res = db.resources(kin.id).unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].kind, "notes");
        assert_eq!(res[0].url.as_deref(), Some("https://example.com/k"));
        let rel = tree.by_key("phy/kinematics/relative-velocity").unwrap();
        let res = db.resources(rel.id).unwrap();
        assert_eq!(
            (res[0].kind.as_str(), res[0].url.as_deref()),
            ("problem", None)
        );
        // Merging the same preset again adds nothing, resources included.
        let p = Preset::parse_toml(PRESET).unwrap();
        assert_eq!(db.merge_preset(exam.id, &p).unwrap(), 0);
        assert_eq!(db.exam_resources(exam.id).unwrap().len(), 2);
        // A second exam with the same name gets a distinct slug.
        let again = db.create_exam("JEE 2027", None, None).unwrap();
        assert_eq!(again.slug, "jee-2027-2");
    }

    #[test]
    fn nodes_add_rename_track_delete() {
        let (db, exam) = db_with_exam();
        let tree = db.tree(exam.id).unwrap();
        let unit = tree.by_key("phy/~mechanics").unwrap().clone();
        let id = db
            .add_node(exam.id, Some(&unit), Kind::Chapter, "Work, Energy & Power")
            .unwrap();
        let tree = db.tree(exam.id).unwrap();
        assert_eq!(tree.get(id).unwrap().key, "phy/work-energy-power");
        db.set_tracks(id, [Status::Done, Status::Doing, Status::Todo])
            .unwrap();
        db.rename_node(id, "WEP").unwrap();
        let tree = db.tree(exam.id).unwrap();
        let n = tree.get(id).unwrap();
        assert_eq!((n.name.as_str(), n.status()), ("WEP", Status::Doing));
        db.delete_node(tree.by_key("phy").unwrap().id).unwrap();
        assert!(db.tree(exam.id).unwrap().is_empty());
    }

    #[test]
    fn recurring_tasks_materialize_and_skip() {
        let db = Database::open_in_memory().unwrap();
        let mon = date!(2026 - 12 - 14);
        db.add_task(
            &NewTask {
                title: "Daily PYQs".into(),
                node_key: None,
                day: Some(mon),
                slot: None,
                est_mins: Some(60),
                repeat: Some(Rule::Weekdays),
                until: None,
            },
            mon,
        )
        .unwrap();
        let week = db.tasks_between(mon, mon + Duration::days(6)).unwrap();
        assert_eq!(week.len(), 5);
        db.delete_task(&week[0]).unwrap();
        let week = db.tasks_between(mon, mon + Duration::days(6)).unwrap();
        assert_eq!(week.len(), 4, "a skipped occurrence is not recreated");
        db.end_series(week[0].series.unwrap(), mon + Duration::days(3))
            .unwrap();
        let week = db.tasks_between(mon, mon + Duration::days(13)).unwrap();
        assert_eq!(week.len(), 2);
    }

    #[test]
    fn habits_questions_revisions() {
        let (db, exam) = db_with_exam();
        let d = date!(2026 - 12 - 15);
        db.add_habit("Sleep by 11", &Rule::Daily, 1, d).unwrap();
        let h = db.habits().unwrap()[0].clone();
        assert_eq!(db.bump_habit(h.id, d, 1).unwrap(), 1);
        assert_eq!(db.bump_habit(h.id, d, -5).unwrap(), 0);

        db.set_questions(Some(exam.id), d, 40).unwrap();
        db.set_questions(Some(exam.id), d, 42).unwrap();
        assert_eq!(db.questions(Some(exam.id), d, d).unwrap()[&d], 42);
        assert!(db.questions(None, d, d).unwrap().is_empty());

        let kin = db
            .tree(exam.id)
            .unwrap()
            .by_key("phy/kinematics")
            .unwrap()
            .id;
        assert_eq!(
            db.add_revision(kin, Method::Standard, d).unwrap(),
            date!(2026 - 12 - 16)
        );
        let mut rev = db.revisions(exam.id).unwrap()[0].clone();
        for _ in 0..4 {
            assert!(db.review(&rev, d).unwrap().is_some());
            rev = db.revisions(exam.id).unwrap()[0].clone();
        }
        assert_eq!(db.review(&rev, d).unwrap(), None);
        assert!(db.revisions(exam.id).unwrap().is_empty());
    }

    #[test]
    fn global_question_counts_migrate_to_an_exam() {
        let (mut db, exam) = db_with_exam();
        let d = date!(2026 - 12 - 15);
        db.conn
            .execute_batch(
                "DROP TABLE question_log;
                 CREATE TABLE question_log (day TEXT PRIMARY KEY, count INTEGER NOT NULL);
                 INSERT INTO question_log VALUES ('2026-12-14', 30), ('2026-12-15', 12);",
            )
            .unwrap();
        let old_backup = db.export_json().unwrap();
        // Migrating again must change nothing.
        Database::migrate(&db.conn).unwrap();
        Database::migrate(&db.conn).unwrap();
        assert_eq!(db.questions_total(None).unwrap(), 42);

        let other = db.create_exam("Other", None, None).unwrap();
        db.adopt_questions(exam.id).unwrap();
        assert_eq!(db.questions_total(None).unwrap(), 0);
        assert_eq!(db.questions(Some(exam.id), d, d).unwrap()[&d], 12);
        db.set_questions(Some(other.id), d, 5).unwrap();
        db.adopt_questions(other.id).unwrap();
        assert_eq!(db.questions_total(Some(exam.id)).unwrap(), 42);
        db.delete_exam(other.id).unwrap();
        assert_eq!(db.questions_total(Some(other.id)).unwrap(), 0);
        assert_eq!(db.questions_total(Some(exam.id)).unwrap(), 42);

        // A backup from before the change restores as unassigned counts.
        db.import_json(&old_backup).unwrap();
        assert_eq!(db.questions_total(None).unwrap(), 42);
    }

    #[test]
    fn mocks_and_backup_round_trip() {
        let (db, exam) = db_with_exam();
        let d = date!(2026 - 12 - 15);
        let id = db.add_mock(exam.id, "AITS 3", d, Some(200.0)).unwrap();
        db.set_score(
            id,
            &Score {
                subject: "Physics".into(),
                obtained: 64.0,
                max: 100.0,
                attempted: Some(22),
                correct: Some(17),
            },
        )
        .unwrap();
        db.add_mistake(
            exam.id,
            MistakeKind::Silly,
            "sign error",
            Some("phy/kinematics"),
            Some(id),
            d,
        )
        .unwrap();
        let mocks = db.mocks(exam.id).unwrap();
        assert_eq!(mocks[0].percent(), Some(64.0));

        let backup = db.export_json().unwrap();
        let mut fresh = Database::open_in_memory().unwrap();
        fresh.import_json(&backup).unwrap();
        assert_eq!(fresh.mocks(exam.id).unwrap(), mocks);
        assert_eq!(fresh.mistakes(exam.id).unwrap().len(), 1);
        assert_eq!(
            fresh.tree(exam.id).unwrap().nodes.len(),
            db.tree(exam.id).unwrap().nodes.len()
        );
    }
}
