use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::DefaultTerminal;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use time::Date;

use crate::action::{Action, Mode, ToastKind};
use crate::clock::{self, fmt_day, parse_minutes, parse_relative};
use crate::commands::{self, Command, task_opt};
use crate::components::command_line::CommandLineComponent;
use crate::components::dashboard::DashboardComponent;
use crate::components::exams::ExamsComponent;
use crate::components::habits::HabitsComponent;
use crate::components::help::HelpComponent;
use crate::components::mistakes::MistakesComponent;
use crate::components::mocks::MocksComponent;
use crate::components::planner::PlannerComponent;
use crate::components::presets::PresetsComponent;
use crate::components::questions::QuestionsComponent;
use crate::components::revision::RevisionComponent;
use crate::components::stats::StatsComponent;
use crate::components::syllabus::SyllabusComponent;
use crate::components::{AppContext, Component, status_bar, ui};
use crate::config::Config;
use crate::data::Data;
use crate::db::{Database, MistakeKind, NewTask, RESOURCE_KINDS, Score};
use crate::errors::{Result, bad};
use crate::event::{Event, EventHandler};
use crate::portside::{Launch, Portside, PortsideError};
use crate::recur::Rule;
use crate::revision::Method;
use crate::syllabus::{self, Kind, Priority, Status};
use crate::theme::Theme;

const TICK_RATE: Duration = Duration::from_millis(500);
const TOAST_DURATION: Duration = Duration::from_secs(4);

struct Toast {
    kind: ToastKind,
    message: String,
    shown_at: Instant,
}

pub struct App {
    db: Database,
    config: Config,
    config_dir: PathBuf,
    data_dir: PathBuf,
    theme: Theme,
    portside: Portside,
    data: Data,
    mode: Mode,
    /// Screen to return to when the command line or help closes.
    prev_mode: Mode,

    dashboard: DashboardComponent,
    syllabus: SyllabusComponent,
    planner: PlannerComponent,
    habits: HabitsComponent,
    questions: QuestionsComponent,
    revision: RevisionComponent,
    mocks: MocksComponent,
    mistakes: MistakesComponent,
    stats: StatsComponent,
    help: HelpComponent,
    exams: ExamsComponent,
    presets: PresetsComponent,
    command_line: CommandLineComponent,

    toast: Option<Toast>,
    /// Portside run requested by the last action, performed by the run loop (it needs the
    /// terminal).
    pending_launch: Option<Launch>,
    /// Node key whose summary was last fetched, to refetch only on selection change.
    summary_key: Option<String>,
    /// Fixed "today" for tests and screenshots.
    today_override: Option<Date>,
    should_quit: bool,
}

/// Builds the read-only context from disjoint fields, so a component can be borrowed mutably
/// alongside it.
macro_rules! ctx {
    ($s:ident) => {
        AppContext {
            mode: $s.mode,
            theme: &$s.theme,
            data: &$s.data,
            config: &$s.config,
        }
    };
}

impl App {
    pub fn new(db: Database, config_dir: PathBuf, data_dir: PathBuf) -> Result<Self> {
        let config = Config::load(&config_dir.join("config.toml"));
        let theme = config.resolved_theme(&config_dir);
        let portside = Portside::new(config.portside_bin.clone());
        let mut app = Self {
            db,
            theme,
            portside,
            config,
            config_dir,
            data_dir,
            data: Data::default(),
            mode: Mode::Dashboard,
            prev_mode: Mode::Dashboard,
            dashboard: DashboardComponent,
            syllabus: SyllabusComponent::default(),
            planner: PlannerComponent::default(),
            habits: HabitsComponent::default(),
            questions: QuestionsComponent,
            revision: RevisionComponent::default(),
            mocks: MocksComponent::default(),
            mistakes: MistakesComponent::default(),
            stats: StatsComponent::default(),
            help: HelpComponent::default(),
            exams: ExamsComponent::default(),
            presets: PresetsComponent::default(),
            command_line: CommandLineComponent::default(),
            toast: None,
            pending_launch: None,
            summary_key: None,
            today_override: None,
            should_quit: false,
        };
        app.reload()?;
        app.data.load_time(&app.portside);
        Ok(app)
    }

    fn today(&self) -> Date {
        self.today_override
            .unwrap_or_else(|| clock::today(self.config.day_rollover_hour))
    }

    fn reload(&mut self) -> Result<()> {
        self.data.question_target = i64::from(self.config.question_target);
        let today = self.today();
        self.data
            .load(&self.db, self.config.active_exam.as_deref(), today)?;
        if self.exams.is_open() {
            self.data.load_exam_progress(&self.db)?;
        }
        Ok(())
    }

    /// Reloads after the active exam changed, dropping state that belonged to the old one.
    fn active_exam_changed(&mut self) -> Result<()> {
        self.reload()?;
        self.data.load_time(&self.portside);
        // Chapter keys can repeat across exams, so the same key may need a new summary.
        self.summary_key = None;
        self.syllabus.set_filter(None);
        Ok(())
    }

    pub fn run(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        let events = EventHandler::new(TICK_RATE);
        self.draw(terminal)?;
        while let Some(event) = events.next() {
            let action = match event {
                Event::Tick => Action::Tick,
                Event::Resize => Action::Resize,
                Event::Key(key) => Action::Key(key),
            };
            self.process(action);
            if self.should_quit {
                break;
            }
            if let Some(launch) = self.pending_launch.take() {
                self.run_portside(terminal, &events, launch)?;
            }
            self.draw(terminal)?;
        }
        Ok(())
    }

    /// Suspends the TUI, runs portside in the foreground, then restores the screen and re-reads
    /// tracked time. The event thread is paused meanwhile so it doesn't steal portside's input.
    fn run_portside(
        &mut self,
        terminal: &mut DefaultTerminal,
        events: &EventHandler,
        launch: Launch,
    ) -> Result<()> {
        events.pause();
        ratatui::restore();
        // Start portside on a clean screen, not on whatever the shell showed before.
        crossterm::execute!(
            std::io::stdout(),
            crossterm::terminal::Clear(crossterm::terminal::ClearType::All),
            crossterm::cursor::MoveTo(0, 0)
        )?;
        let status = self.portside.command(&launch).status();
        crossterm::terminal::enable_raw_mode()?;
        crossterm::execute!(std::io::stdout(), crossterm::terminal::EnterAlternateScreen)?;
        terminal.clear()?;
        events.resume();
        let msg = match status {
            Ok(s) if s.success() => (
                ToastKind::Success,
                "Session saved; time refreshed".to_string(),
            ),
            Ok(s) => (ToastKind::Error, format!("portside exited with {s}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                (ToastKind::Error, PortsideError::NotInstalled.to_string())
            }
            Err(e) => (ToastKind::Error, format!("could not run portside: {e}")),
        };
        self.data.load_time(&self.portside);
        self.summary_key = None;
        self.process(Action::Toast(msg.0, msg.1));
        Ok(())
    }

    pub fn process(&mut self, action: Action) {
        let mut queue = VecDeque::from([action]);
        while let Some(action) = queue.pop_front() {
            let result = self.dispatch(action);
            let next = match result {
                Ok(next) => next,
                Err(e) => Some(Action::Toast(ToastKind::Error, e.to_string())),
            };
            if let Some(next) = next {
                queue.push_back(next);
            }
        }
        if self.mode == Mode::Syllabus || self.prev_mode == Mode::Syllabus {
            self.refresh_summary();
        }
    }

    /// Fetches the portside summary for the selected syllabus node when the selection changed.
    /// It supplies the session count, the resumable session, and the total when the per-day
    /// report is unavailable.
    fn refresh_summary(&mut self) {
        if self.data.time.error == Some(PortsideError::NotInstalled) {
            return;
        }
        let Some(exam) = self.data.exam_slug().map(str::to_string) else {
            return;
        };
        let Some(key) = self
            .syllabus
            .selected(&self.data.tree)
            .map(|n| n.key.clone())
        else {
            return;
        };
        // Keyed on the selection alone, so a failing call isn't retried on every tick.
        if self.summary_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.summary_key = Some(key.clone());
        if let Ok(s) = self.portside.summary(&exam, &key) {
            self.data.summaries.insert(key, s);
        }
    }

    fn toast(kind: ToastKind, msg: impl Into<String>) -> Result<Option<Action>> {
        Ok(Some(Action::Toast(kind, msg.into())))
    }

    fn reloaded(&mut self, kind: ToastKind, msg: impl Into<String>) -> Result<Option<Action>> {
        self.reload()?;
        Self::toast(kind, msg)
    }

    fn dispatch(&mut self, action: Action) -> Result<Option<Action>> {
        match action {
            Action::Tick => {
                if self
                    .toast
                    .as_ref()
                    .is_some_and(|t| t.shown_at.elapsed() >= TOAST_DURATION)
                {
                    self.toast = None;
                }
                // Roll over to a new study day while running.
                if self.today() != self.data.today {
                    self.reload()?;
                }
                Ok(None)
            }
            Action::Resize => Ok(None),
            Action::Key(key) => Ok(self.handle_key(key)),
            Action::Quit => {
                self.should_quit = true;
                Ok(None)
            }
            Action::Go(mode) => {
                self.mode = mode;
                Ok(None)
            }
            Action::OpenExams => {
                self.data.load_exam_progress(&self.db)?;
                self.presets.close();
                self.exams.open();
                Ok(None)
            }
            Action::OpenPresets => {
                self.exams.close();
                self.presets.open();
                Ok(None)
            }
            Action::Prompt(prefill) => {
                if self.mode != Mode::CommandLine {
                    self.prev_mode = self.mode;
                }
                self.command_line.open(&prefill);
                self.mode = Mode::CommandLine;
                Ok(None)
            }
            Action::ExitCommandMode => {
                self.mode = self.prev_mode;
                Ok(None)
            }
            Action::SubmitCommand(text) => {
                self.mode = self.prev_mode;
                if text.is_empty() {
                    return Ok(None);
                }
                Ok(Some(Action::ExecuteCommand(commands::parse(&text)?)))
            }
            Action::ExecuteCommand(cmd) => self.execute(cmd),
            Action::Launch(launch) => {
                self.pending_launch = Some(launch);
                Ok(None)
            }
            Action::Time { key, resume } => self.time(&key, resume),
            Action::Reload => {
                self.reload()?;
                self.data.load_time(&self.portside);
                self.summary_key = None;
                Self::toast(ToastKind::Info, "Reloaded")
            }
            Action::Toast(kind, message) => {
                self.toast = Some(Toast {
                    kind,
                    message,
                    shown_at: Instant::now(),
                });
                Ok(None)
            }

            Action::CycleTrack { node, track, back } => {
                let Some(n) = self.data.tree.get(node) else {
                    return Ok(None);
                };
                let mut tracks = n.tracks;
                tracks[track] = if back {
                    tracks[track].prev()
                } else {
                    tracks[track].next()
                };
                self.db.set_tracks(node, tracks)?;
                // Finishing the lectures of a chapter is the natural moment to start revising.
                let started_revision = n.kind == Kind::Chapter
                    && track == 0
                    && tracks[0] == Status::Done
                    && !self.data.revisions.iter().any(|r| r.node_id == node);
                self.reload()?;
                if started_revision {
                    return Self::toast(
                        ToastKind::Info,
                        "Lectures done. Press r to start revising it",
                    );
                }
                Ok(None)
            }
            Action::CyclePriority(node) => {
                let Some(n) = self.data.tree.get(node) else {
                    return Ok(None);
                };
                self.db.set_priority(node, Priority::cycle(n.priority))?;
                self.reload()?;
                Ok(None)
            }
            Action::DeleteNode(node) => {
                let name = self
                    .data
                    .tree
                    .get(node)
                    .map(|n| n.name.clone())
                    .unwrap_or_default();
                self.db.delete_node(node)?;
                self.reloaded(ToastKind::Success, format!("Deleted {name}"))
            }
            Action::MoveNode { node, delta } => {
                self.db.move_node(&self.data.tree, node, delta)?;
                self.reload()?;
                Ok(None)
            }
            Action::AddRevision(node) => {
                let method = self.config.revision_method;
                let due = self.db.add_revision(node, method, self.data.today)?;
                self.reloaded(
                    ToastKind::Success,
                    format!(
                        "On the {} ladder; first review {}",
                        method.label(),
                        fmt_day(due)
                    ),
                )
            }
            Action::DeleteResource(id) => {
                self.db.delete_resource(id)?;
                self.reload()?;
                Ok(None)
            }

            Action::CycleTask(id) => {
                let Some(task) = self.data.task(id) else {
                    return Ok(None);
                };
                self.db.set_task_status(id, task.status.cycle())?;
                self.reload()?;
                Ok(None)
            }
            Action::DeleteTask(id) => {
                let Some(task) = self.data.task(id).cloned() else {
                    return Ok(None);
                };
                self.db.delete_task(&task)?;
                self.reloaded(ToastKind::Success, format!("Removed {}", task.title))
            }
            Action::EndSeries { task } => {
                let Some(task) = self.data.task(task).cloned() else {
                    return Ok(None);
                };
                let Some(series) = task.series else {
                    return Ok(None);
                };
                self.db
                    .end_series(series, task.day.unwrap_or(self.data.today))?;
                self.reloaded(
                    ToastKind::Success,
                    format!("Ended the series {}", task.title),
                )
            }
            Action::ShiftTask { task, days } => {
                let Some(t) = self.data.task(task).cloned() else {
                    return Ok(None);
                };
                let day = t.day.unwrap_or(self.data.today) + time::Duration::days(days);
                self.db.reschedule_task(task, Some(day))?;
                self.reload()?;
                Ok(None)
            }

            Action::BumpHabit { habit, delta } => {
                self.db.bump_habit(habit, self.data.today, delta)?;
                self.reload()?;
                Ok(None)
            }
            Action::ArchiveHabit(id) => {
                self.db.archive_habit(id)?;
                self.reloaded(ToastKind::Success, "Habit archived")
            }
            Action::BumpQuestions(delta) => {
                let n = self.data.questions_on(self.data.today) + delta;
                self.set_questions(n)?;
                self.reload()?;
                Ok(None)
            }

            Action::Review(id) => {
                let Some(rev) = self.data.revisions.iter().find(|r| r.id == id).cloned() else {
                    return Ok(None);
                };
                let name = self
                    .data
                    .tree
                    .get(rev.node_id)
                    .map(|n| n.name.clone())
                    .unwrap_or_default();
                let msg = match self.db.review(&rev, self.data.today)? {
                    Some(next) => format!("{name}: next review {}", fmt_day(next)),
                    None => {
                        // Finishing the ladder masters the revision track.
                        if let Some(n) = self.data.tree.get(rev.node_id) {
                            let mut tracks = n.tracks;
                            tracks[2] = Status::Mastered;
                            self.db.set_tracks(n.id, tracks)?;
                        }
                        format!("{name}: ladder complete, revision mastered")
                    }
                };
                self.reloaded(ToastKind::Success, msg)
            }
            Action::DropRevision(id) => {
                self.db.drop_revision(id)?;
                self.reloaded(ToastKind::Success, "Removed from revision")
            }
            Action::DeleteMock(id) => {
                self.db.delete_mock(id)?;
                self.reloaded(ToastKind::Success, "Mock deleted")
            }
            Action::DeleteMistake(id) => {
                self.db.delete_mistake(id)?;
                self.reloaded(ToastKind::Success, "Mistake deleted")
            }
        }
    }

    fn handle_key(&mut self, key: KeyEvent) -> Option<Action> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Some(Action::Quit);
        }
        if self.mode == Mode::CommandLine {
            return self.command_line.handle_key(key);
        }
        if self.exams.is_open() {
            let ctx = ctx!(self);
            return self.exams.handle_key(key, &ctx);
        }
        if self.presets.is_open() {
            let ctx = ctx!(self);
            return self.presets.handle_key(key, &ctx);
        }
        match key.code {
            KeyCode::Char(':') => return Some(Action::Prompt(String::new())),
            KeyCode::Char('?') => {
                if self.mode == Mode::Help {
                    self.mode = self.prev_mode;
                } else {
                    self.prev_mode = self.mode;
                    self.mode = Mode::Help;
                }
                return None;
            }
            KeyCode::Char(c @ '1'..='9') if !self.screen_uses_digit(c) => {
                return Some(Action::Go(Mode::SCREENS[(c as u8 - b'1') as usize]));
            }
            KeyCode::Tab | KeyCode::BackTab => {
                return Some(Action::Go(self.cycle_screen(key.code == KeyCode::Tab)));
            }
            KeyCode::Char('E') => return Some(Action::OpenExams),
            KeyCode::Char('R') => return Some(Action::Reload),
            KeyCode::Char('q') | KeyCode::Esc => {
                return match self.mode {
                    Mode::Dashboard if key.code == KeyCode::Char('q') => Some(Action::Quit),
                    Mode::Dashboard => None,
                    Mode::Help => {
                        self.mode = self.prev_mode;
                        None
                    }
                    _ => Some(Action::Go(Mode::Dashboard)),
                };
            }
            _ => {}
        }
        let ctx = ctx!(self);
        match self.mode {
            Mode::Dashboard => self.dashboard.handle_key(key, &ctx),
            Mode::Syllabus => self.syllabus.handle_key(key, &ctx),
            Mode::Planner => self.planner.handle_key(key, &ctx),
            Mode::Habits => self.habits.handle_key(key, &ctx),
            Mode::Questions => self.questions.handle_key(key, &ctx),
            Mode::Revision => self.revision.handle_key(key, &ctx),
            Mode::Mocks => self.mocks.handle_key(key, &ctx),
            Mode::Mistakes => self.mistakes.handle_key(key, &ctx),
            Mode::Stats => self.stats.handle_key(key, &ctx),
            Mode::Help => self.help.handle_key(key, &ctx),
            Mode::CommandLine => None,
        }
    }

    /// The syllabus uses 1–3 for its tracks; other digits switch screens.
    fn screen_uses_digit(&self, c: char) -> bool {
        self.mode == Mode::Syllabus && matches!(c, '1'..='3')
    }

    fn cycle_screen(&self, forward: bool) -> Mode {
        let screens = Mode::SCREENS;
        let i = screens.iter().position(|m| *m == self.mode).unwrap_or(0);
        let n = screens.len();
        screens[if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        }]
    }

    fn save_config(&mut self, ok: impl Into<String>) -> Result<Option<Action>> {
        let ok = ok.into();
        self.theme = self.config.resolved_theme(&self.config_dir);
        self.portside = Portside::new(self.config.portside_bin.clone());
        match self.config.save(&self.config_dir.join("config.toml")) {
            Ok(()) => Self::toast(ToastKind::Info, ok),
            Err(e) => Self::toast(ToastKind::Error, format!("{ok} (not saved: {e})")),
        }
    }

    fn exam_id(&self) -> Result<i64> {
        self.data
            .exam
            .as_ref()
            .map(|e| e.id)
            .ok_or_else(|| bad("no exam yet: :exam new <preset|custom> <name> [date]"))
    }

    /// Sets today's question count for the active exam.
    fn set_questions(&self, n: i64) -> Result<()> {
        let exam = self.data.exam.as_ref().map(|e| e.id);
        self.db.set_questions(exam, self.data.today, n.max(0))
    }

    /// The exam with this slug, or the active one.
    fn exam_or_active(&self, slug: Option<&str>) -> Result<i64> {
        match slug {
            None => self.exam_id(),
            Some(slug) => self
                .db
                .exam(slug)?
                .map(|e| e.id)
                .ok_or_else(|| bad(format!("no exam {slug}"))),
        }
    }

    fn date_arg(&self, s: &str) -> Result<Date> {
        parse_relative(s, self.data.today).ok_or_else(|| {
            bad(format!(
                "can't read the date {s:?} (try 2027-01-22, fri, +3d)"
            ))
        })
    }

    fn chapter_key(&self, key: &str) -> Result<String> {
        if self.data.tree.by_key(key).is_some() {
            Ok(key.to_string())
        } else {
            Err(bad(format!("no syllabus node with key {key}")))
        }
    }

    fn time(&mut self, key: &str, resume: bool) -> Result<Option<Action>> {
        let Some(exam) = self.data.exam_slug().map(str::to_string) else {
            return Err(bad("create an exam first"));
        };
        if resume {
            let summary = self
                .portside
                .summary(&exam, key)
                .map_err(|e| bad(e.to_string()))?;
            return match summary.resumable {
                Some(id) => Ok(Some(Action::Launch(Launch::Resume(id)))),
                None => Self::toast(
                    ToastKind::Info,
                    "No unfinished portside session here; s starts one",
                ),
            };
        }
        let topic = match self.data.tree.by_key(key) {
            Some(n) => n.name.clone(),
            None => self
                .data
                .tasks
                .iter()
                .find(|t| format!("task/{}", syllabus::slug(&t.title)) == key)
                .map(|t| t.title.clone())
                .unwrap_or_else(|| key.to_string()),
        };
        Ok(Some(Action::Launch(Launch::New {
            topic,
            exam,
            path: key.to_string(),
        })))
    }

    fn execute(&mut self, cmd: Command) -> Result<Option<Action>> {
        let today = self.data.today;
        // Commands that edit the exam list keep the switcher open; the rest act on the screen
        // underneath.
        if !matches!(
            cmd,
            Command::ExamRename { .. }
                | Command::ExamDate { .. }
                | Command::ExamDelete(_)
                | Command::ExamMerge(_)
                | Command::ExamList
        ) {
            self.exams.close();
        }
        // Merging keeps the preset picker open too, so several presets can go into one exam.
        if !matches!(cmd, Command::ExamMerge(_) | Command::Presets) {
            self.presets.close();
        }
        match cmd {
            Command::Quit => Ok(Some(Action::Quit)),
            Command::Go(Mode::Help) => {
                self.prev_mode = self.mode;
                self.mode = Mode::Help;
                Ok(None)
            }
            Command::Go(mode) => Ok(Some(Action::Go(mode))),
            Command::Refresh => Ok(Some(Action::Reload)),
            Command::Theme(name) => {
                if crate::theme::resolve(&name, &self.config_dir).is_none() {
                    return Err(bad(format!(
                        "unknown theme {name}; available: {}",
                        crate::theme::available_names(&self.config_dir).join(", ")
                    )));
                }
                self.config.theme = name.clone();
                self.save_config(format!("Theme: {name}"))
            }

            Command::Presets => Ok(Some(Action::OpenPresets)),
            Command::ExamNew { preset, name, date } => {
                let preset = match preset {
                    Some(id) => Some(syllabus::find_builtin(&id).ok_or_else(|| {
                        bad(format!("no preset {id}; see :presets, or use custom"))
                    })?),
                    None => None,
                };
                let date = date.map(|d| self.date_arg(&d)).transpose()?;
                let exam = self.db.create_exam(&name, date, preset.as_ref())?;
                self.config.active_exam = Some(exam.slug.clone());
                self.save_config("")?;
                self.active_exam_changed()?;
                self.mode = Mode::Syllabus;
                Self::toast(
                    ToastKind::Success,
                    format!(
                        "Created {} ({}); {} chapters",
                        exam.name,
                        exam.slug,
                        self.data.tree.all_chapters().count()
                    ),
                )
            }
            Command::ExamUse(slug) => {
                if self.db.exam(&slug)?.is_none() {
                    let all: Vec<String> = self.data.exams.iter().map(|e| e.slug.clone()).collect();
                    return Err(bad(format!("no exam {slug}; have: {}", all.join(", "))));
                }
                self.config.active_exam = Some(slug.clone());
                self.save_config("")?;
                self.active_exam_changed()?;
                let name = self.data.exam.as_ref().map_or(slug, |e| e.name.clone());
                Self::toast(ToastKind::Success, format!("Switched to {name}"))
            }
            Command::ExamDate { exam, date } => {
                let id = self.exam_or_active(exam.as_deref())?;
                let date = date.map(|d| self.date_arg(&d)).transpose()?;
                self.db.set_exam_date(id, date)?;
                self.reloaded(
                    ToastKind::Success,
                    date.map_or("Exam date cleared".into(), |d| {
                        format!("Exam on {}", fmt_day(d))
                    }),
                )
            }
            Command::ExamRename { exam, name } => {
                let id = self.exam_or_active(exam.as_deref())?;
                self.db.rename_exam(id, &name)?;
                self.reloaded(
                    ToastKind::Success,
                    format!("Renamed to {name} (portside link id unchanged)"),
                )
            }
            Command::ExamList => Ok(Some(Action::OpenExams)),
            Command::ExamDelete(slug) => {
                let exam = self
                    .db
                    .exam(&slug)?
                    .ok_or_else(|| bad(format!("no exam {slug}")))?;
                let was_active = self.data.exam.as_ref().is_some_and(|e| e.id == exam.id);
                self.db.delete_exam(exam.id)?;
                if self.config.active_exam.as_deref() == Some(slug.as_str()) {
                    self.config.active_exam = None;
                    self.save_config("")?;
                }
                if was_active {
                    self.active_exam_changed()?;
                } else {
                    self.reload()?;
                }
                Self::toast(
                    ToastKind::Success,
                    format!("Deleted {} (portside sessions are kept)", exam.name),
                )
            }
            Command::ExamMerge(id) => {
                let exam_id = self.exam_id()?;
                let preset =
                    syllabus::find_builtin(&id).ok_or_else(|| bad(format!("no preset {id}")))?;
                let n = self.db.merge_preset(exam_id, &preset)?;
                self.reloaded(
                    ToastKind::Success,
                    format!("Added {n} nodes from {}", preset.name),
                )
            }

            Command::Add(name) => {
                let exam = self.exam_id()?;
                let selected = self.syllabus.selected(&self.data.tree).cloned();
                let (parent, kind) = match &selected {
                    None => (None, Kind::Subject),
                    Some(n) if n.kind == Kind::Topic => (
                        n.parent.and_then(|p| self.data.tree.get(p)).cloned(),
                        Kind::Topic,
                    ),
                    Some(n) => (Some(n.clone()), n.kind.child().unwrap_or(Kind::Topic)),
                };
                let id = self.db.add_node(exam, parent.as_ref(), kind, &name)?;
                self.syllabus.select_id(id);
                self.mode = Mode::Syllabus;
                self.reloaded(
                    ToastKind::Success,
                    format!("Added {} {name}", kind.as_str()),
                )
            }
            Command::AddSubject(name) => {
                let exam = self.exam_id()?;
                let id = self.db.add_node(exam, None, Kind::Subject, &name)?;
                self.syllabus.select_id(id);
                self.reloaded(ToastKind::Success, format!("Added subject {name}"))
            }
            Command::Rename(name) => {
                if self.prev_mode == Mode::Planner {
                    let task = self
                        .planner
                        .selected_task(&self.data)
                        .ok_or_else(|| bad("select a task first"))?;
                    self.db.rename_task(task.id, &name)?;
                } else {
                    let node = self
                        .syllabus
                        .selected(&self.data.tree)
                        .ok_or_else(|| bad("select a syllabus node first"))?;
                    self.db.rename_node(node.id, &name)?;
                }
                self.reloaded(ToastKind::Success, format!("Renamed to {name}"))
            }
            Command::Note(text) => {
                let node = self
                    .syllabus
                    .selected(&self.data.tree)
                    .ok_or_else(|| bad("select a syllabus node first"))?;
                // `\n` in the command line becomes a line break.
                let text = text.map(|t| t.replace("\\n", "\n"));
                self.db.set_notes(node.id, text.as_deref())?;
                self.reloaded(ToastKind::Success, "Notes saved")
            }
            Command::Resource { kind, title, url } => {
                if !RESOURCE_KINDS.iter().any(|(k, _)| *k == kind) {
                    let kinds: Vec<&str> = RESOURCE_KINDS.iter().map(|(k, _)| *k).collect();
                    return Err(bad(format!("resource kind is one of {}", kinds.join(", "))));
                }
                let node = self
                    .syllabus
                    .selected(&self.data.tree)
                    .ok_or_else(|| bad("select a syllabus node first"))?;
                self.db
                    .add_resource(node.id, &kind, &title, url.as_deref())?;
                self.reloaded(ToastKind::Success, format!("Attached {title}"))
            }
            Command::Time => {
                let key = self
                    .syllabus
                    .selected(&self.data.tree)
                    .map(|n| n.key.clone())
                    .ok_or_else(|| bad("select a syllabus node first"))?;
                self.time(&key, false)
            }
            Command::Filter(q) => {
                self.syllabus.set_filter(q);
                self.mode = Mode::Syllabus;
                Ok(None)
            }

            Command::Task { title, opts } => {
                let day = match task_opt(&opts, "due") {
                    Some("none" | "someday") => None,
                    Some(d) => Some(self.date_arg(d)?),
                    None => Some(today),
                };
                let est = task_opt(&opts, "est")
                    .map(|e| {
                        parse_minutes(e)
                            .ok_or_else(|| bad(format!("can't read est:{e} (try 45m, 1h30m)")))
                    })
                    .transpose()?;
                let slot = task_opt(&opts, "at").map(parse_slot).transpose()?;
                let repeat = task_opt(&opts, "repeat")
                    .map(|r| Rule::parse(r).ok_or_else(|| bad(format!("can't read repeat:{r}"))))
                    .transpose()?;
                let until = task_opt(&opts, "until")
                    .map(|u| self.date_arg(u))
                    .transpose()?;
                let node_key = task_opt(&opts, "ch")
                    .map(|k| self.chapter_key(k))
                    .transpose()?;
                if repeat.is_some() && day.is_none() {
                    return Err(bad("a repeating task needs a start date"));
                }
                self.db.add_task(
                    &NewTask {
                        title: title.clone(),
                        node_key,
                        day,
                        slot,
                        est_mins: est,
                        repeat: repeat.clone(),
                        until,
                    },
                    today,
                )?;
                let when = match (&repeat, day) {
                    (Some(r), _) => format!("repeating {r}"),
                    (None, Some(d)) if d == today => "today".into(),
                    (None, Some(d)) => fmt_day(d),
                    (None, None) => "someday".into(),
                };
                self.reloaded(ToastKind::Success, format!("Added {title} ({when})"))
            }
            Command::Sub(title) => {
                let parent = self
                    .planner
                    .selected_task(&self.data)
                    .cloned()
                    .ok_or_else(|| bad("select a task in the planner first"))?;
                let parent = match parent.parent.and_then(|p| self.data.task(p)) {
                    Some(top) => top.clone(),
                    None => parent,
                };
                self.db.add_subtask(&parent, &title)?;
                self.reloaded(ToastKind::Success, format!("Added subtask {title}"))
            }

            Command::Habit { name, rule, target } => {
                let rule = match rule {
                    Some(r) => {
                        Rule::parse(&r).ok_or_else(|| bad(format!("can't read every:{r}")))?
                    }
                    None => Rule::Daily,
                };
                self.db
                    .add_habit(&name, &rule, target.unwrap_or(1), today)?;
                self.mode = Mode::Habits;
                self.reloaded(ToastKind::Success, format!("Tracking {name} ({rule})"))
            }
            Command::Solved { n, relative } => {
                let n = if relative {
                    self.data.questions_on(today) + n
                } else {
                    n
                };
                self.set_questions(n)?;
                self.reloaded(ToastKind::Success, format!("{} questions today", n.max(0)))
            }
            Command::QuestionTarget(n) => {
                self.config.question_target = n.max(1);
                self.save_config(format!("Daily question target: {}", n.max(1)))?;
                self.reload()?;
                Ok(None)
            }
            Command::RevMethod(m) => {
                let method = Method::parse(&m).ok_or_else(|| {
                    let all: Vec<&str> = Method::ALL.iter().map(|m| m.label()).collect();
                    bad(format!("method is one of {}", all.join(", ")))
                })?;
                self.config.revision_method = method;
                self.save_config(format!(
                    "New revisions use {} ({:?} days)",
                    method.label(),
                    method.intervals()
                ))
            }

            Command::Mock { name, day, target } => {
                let exam = self.exam_id()?;
                let day = day.map(|d| self.date_arg(&d)).transpose()?.unwrap_or(today);
                self.db.add_mock(exam, &name, day, target)?;
                self.mode = Mode::Mocks;
                self.reloaded(
                    ToastKind::Success,
                    format!("Logged {name}; press s to add scores"),
                )
            }
            Command::Score {
                subject,
                obtained,
                max,
                attempted,
                correct,
            } => {
                let ctx = ctx!(self);
                let mock = self
                    .mocks
                    .selected_id(&ctx)
                    .ok_or_else(|| bad("select a mock first"))?;
                if max <= 0.0 || obtained > max {
                    return Err(bad("score must be <obtained>/<max> with obtained ≤ max"));
                }
                if let (Some(a), Some(c)) = (attempted, correct)
                    && c > a
                {
                    return Err(bad("correct can't exceed attempted"));
                }
                self.db.set_score(
                    mock,
                    &Score {
                        subject: subject.clone(),
                        obtained,
                        max,
                        attempted,
                        correct,
                    },
                )?;
                self.reloaded(ToastKind::Success, format!("{subject}: {obtained}/{max}"))
            }
            Command::Mistake {
                kind,
                text,
                node,
                mock,
            } => {
                let exam = self.exam_id()?;
                let kind = MistakeKind::parse(&kind).ok_or_else(|| {
                    let all: Vec<&str> = MistakeKind::ALL.iter().map(|k| k.as_str()).collect();
                    bad(format!("kind is one of {}", all.join(", ")))
                })?;
                let node = node.map(|k| self.chapter_key(&k)).transpose()?;
                if let Some(m) = mock
                    && !self.data.mocks.iter().any(|x| x.id == m)
                {
                    return Err(bad(format!("no mock with id {m}")));
                }
                self.db
                    .add_mistake(exam, kind, &text, node.as_deref(), mock, today)?;
                self.reloaded(
                    ToastKind::Success,
                    format!("Logged a {} mistake", kind.as_str()),
                )
            }

            Command::Rollover(h) => {
                if h > 23 {
                    return Err(bad("rollover is an hour, 0–23"));
                }
                self.config.day_rollover_hour = h;
                self.save_config(format!("Days now start at {h}:00"))?;
                self.reload()?;
                Ok(None)
            }
            Command::PortsideBin(bin) => {
                self.config.portside_bin = bin.clone();
                self.save_config(format!("Using portside at {bin}"))?;
                self.data.load_time(&self.portside);
                self.summary_key = None;
                Ok(None)
            }
            Command::Export(path) => {
                let path = path.map(PathBuf::from).unwrap_or_else(|| {
                    self.data_dir
                        .join(format!("vestigator-backup-{}.json", fmt_day(today)))
                });
                let json = self.db.export_json()?;
                let text = serde_json::to_string_pretty(&json).map_err(|e| bad(e.to_string()))?;
                std::fs::write(&path, text)?;
                Self::toast(
                    ToastKind::Success,
                    format!("Exported to {}", path.display()),
                )
            }
            Command::Import(path) => {
                let text = std::fs::read_to_string(&path)?;
                let json: serde_json::Value =
                    serde_json::from_str(&text).map_err(|e| bad(format!("{path}: {e}")))?;
                let n = self.db.import_json(&json)?;
                self.reload()?;
                self.data.load_time(&self.portside);
                Self::toast(ToastKind::Success, format!("Restored {n} rows from {path}"))
            }
        }
    }

    fn draw(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        terminal.draw(|frame| self.render_frame(frame))?;
        Ok(())
    }

    /// Draws one whole frame: tabs, the active screen, the status or command line, toasts.
    pub fn render_frame(&mut self, frame: &mut ratatui::Frame) {
        let area = frame.area();
        let theme = self.theme;
        let buf = frame.buffer_mut();
        buf.set_style(area, Style::new().bg(theme.background).fg(theme.text));
        let [tabs, _, main, status] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
        ])
        .areas(area);
        let screen = if self.mode == Mode::CommandLine {
            self.prev_mode
        } else {
            self.mode
        };
        render_tabs(
            tabs,
            buf,
            &theme,
            screen,
            self.data.exam.as_ref().map(|e| e.name.as_str()),
        );

        let ctx = ctx!(self);
        let component: &mut dyn Component = match screen {
            Mode::Dashboard | Mode::CommandLine => &mut self.dashboard,
            Mode::Syllabus => &mut self.syllabus,
            Mode::Planner => &mut self.planner,
            Mode::Habits => &mut self.habits,
            Mode::Questions => &mut self.questions,
            Mode::Revision => &mut self.revision,
            Mode::Mocks => &mut self.mocks,
            Mode::Mistakes => &mut self.mistakes,
            Mode::Stats => &mut self.stats,
            Mode::Help => &mut self.help,
        };
        component.render(main, buf, &ctx);
        let (label, hints) = if self.exams.is_open() {
            self.exams.render(main, buf, &ctx);
            ("exams", self.exams.hints(&ctx))
        } else if self.presets.is_open() {
            self.presets.render(main, buf, &ctx);
            ("presets", self.presets.hints(&ctx))
        } else {
            (screen.label(), component.hints(&ctx))
        };

        if self.mode == Mode::CommandLine {
            self.command_line.render(status, buf, &ctx);
        } else {
            status_bar::render(status, buf, &ctx, label, &hints);
        }
        if let Some(toast) = &self.toast {
            render_toast(buf, area, &theme, toast);
        }
        if self.mode == Mode::CommandLine {
            frame.set_cursor_position(self.command_line.cursor());
        }
    }

    /// Test hook: pins "today" and reloads.
    pub fn set_today(&mut self, day: Date) -> Result<()> {
        self.today_override = Some(day);
        self.reload()
    }

    /// Test hook: uses another portside binary and re-reads time.
    pub fn set_portside_bin(&mut self, bin: &str) {
        self.config.portside_bin = bin.to_string();
        self.portside = Portside::new(bin);
        self.data.load_time(&self.portside);
        self.summary_key = None;
    }

    /// Test hook: replaces tracked time without running portside.
    pub fn set_time(&mut self, time: crate::portside::TimeData) {
        self.data.time = time;
    }

    pub fn exams_open(&self) -> bool {
        self.exams.is_open()
    }

    pub fn presets_open(&self) -> bool {
        self.presets.is_open()
    }

    /// Test hooks.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn data(&self) -> &Data {
        &self.data
    }

    pub fn toast_is_error(&self) -> bool {
        self.toast
            .as_ref()
            .is_some_and(|t| t.kind == ToastKind::Error)
    }

    pub fn clear_toast(&mut self) {
        self.toast = None;
    }

    pub fn toast_message(&self) -> Option<&str> {
        self.toast.as_ref().map(|t| t.message.as_str())
    }

    pub fn take_launch(&mut self) -> Option<Launch> {
        self.pending_launch.take()
    }
}

/// `09:00`, `9-10:30`, `09:00-10:30` → normalised `HH:MM[-HH:MM]`.
fn parse_slot(s: &str) -> Result<String> {
    let norm = |p: &str| -> Option<String> {
        let (h, m) = p.split_once(':').unwrap_or((p, "0"));
        let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
    };
    let parts: Vec<Option<String>> = s.split('-').map(norm).collect();
    match parts.as_slice() {
        [Some(a)] => Ok(a.clone()),
        [Some(a), Some(b)] if a < b => Ok(format!("{a}-{b}")),
        _ => Err(bad(format!("can't read at:{s} (try 09:00 or 09:00-10:30)"))),
    }
}

fn render_tabs(
    area: Rect,
    buf: &mut ratatui::buffer::Buffer,
    t: &Theme,
    active: Mode,
    exam: Option<&str>,
) {
    let mut spans = vec![Span::styled(
        " vestigator ",
        Style::new()
            .fg(t.surface)
            .bg(t.accent)
            .add_modifier(Modifier::BOLD),
    )];
    if let Some(exam) = exam {
        spans.push(Span::styled(format!(" {exam} "), t.dim()));
    }
    spans.push(Span::raw("  "));
    for (i, m) in Mode::SCREENS.iter().enumerate() {
        let style = if *m == active {
            Style::new()
                .fg(t.text)
                .bg(t.surface_alt)
                .add_modifier(Modifier::BOLD)
        } else {
            t.dim()
        };
        spans.push(Span::styled(format!(" {} {} ", i + 1, m.label()), style));
    }
    Paragraph::new(Line::from(spans)).render(area, buf);
}

fn render_toast(buf: &mut ratatui::buffer::Buffer, area: Rect, theme: &Theme, toast: &Toast) {
    let (icon, color) = match toast.kind {
        ToastKind::Info => ("•", theme.accent),
        ToastKind::Success => ("✓", theme.good),
        ToastKind::Error => ("✗", theme.bad),
    };
    let max_w = area.width.saturating_sub(4).min(90);
    let text = ui::truncate(
        &format!(" {icon}  {} ", toast.message),
        max_w.saturating_sub(3) as usize,
    );
    let w = (text.chars().count() as u16 + 3).min(max_w);
    let rect = Rect::new(area.right().saturating_sub(w + 2), area.y + 2, w, 3);
    ui::fill(buf, rect, theme.surface_alt);
    ui::stripe(buf, rect, color);
    Paragraph::new(Line::styled(text, Style::new().fg(theme.text))).render(
        Rect::new(rect.x + 1, rect.y + 1, rect.width.saturating_sub(1), 1),
        buf,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let db = Database::open_in_memory().unwrap();
        let dir = std::env::temp_dir().join(format!(
            "vestigator-app-{}-{}",
            std::process::id(),
            fastid()
        ));
        let mut app = App::new(db, dir.join("config"), dir.join("data")).unwrap();
        app.set_portside_bin("vestigator-test-no-such-portside");
        app
    }

    fn fastid() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        N.fetch_add(1, Ordering::SeqCst)
    }

    fn cmd(app: &mut App, s: &str) {
        app.process(Action::SubmitCommand(s.into()));
    }

    fn key(app: &mut App, c: KeyCode) {
        app.process(Action::Key(KeyEvent::new(c, KeyModifiers::NONE)));
    }

    #[test]
    fn exam_from_preset_then_track_progress() {
        let mut a = app();
        cmd(&mut a, r#"exam new jee "JEE 2027" 2027-01-22"#);
        assert_eq!(a.mode(), Mode::Syllabus, "{:?}", a.toast_message());
        assert!(a.data().tree.all_chapters().count() > 50);
        // Move to the first chapter (subject, unit, chapter) and cycle lectures.
        key(&mut a, KeyCode::Char('j'));
        key(&mut a, KeyCode::Char('j'));
        key(&mut a, KeyCode::Char('1'));
        let ch = a
            .data()
            .tree
            .all_chapters()
            .find(|c| c.tracks[0] == Status::Doing)
            .cloned();
        assert!(ch.is_some());
        // s queues a portside launch linked to the chapter.
        key(&mut a, KeyCode::Char('s'));
        match a.take_launch() {
            Some(Launch::New { exam, path, .. }) => {
                assert_eq!(exam, "jee-2027");
                assert_eq!(path, ch.unwrap().key);
            }
            other => panic!("expected a launch, got {other:?}"),
        }
    }

    #[test]
    fn tasks_habits_questions_via_commands() {
        let mut a = app();
        cmd(&mut a, "task Read NCERT est:45m at:9-10:30");
        assert_eq!(
            a.data().tasks_on(a.data().today).count(),
            1,
            "{:?}",
            a.toast_message()
        );
        let t = a.data().tasks_on(a.data().today).next().unwrap().clone();
        assert_eq!(t.slot.as_deref(), Some("09:00-10:30"));
        assert_eq!(t.est_mins, Some(45));
        cmd(&mut a, "habit Sleep by 11 every:daily");
        assert_eq!(a.data().habits.len(), 1);
        cmd(&mut a, "solved 30");
        cmd(&mut a, "solved +5");
        assert_eq!(a.data().questions_on(a.data().today), 35);
        cmd(&mut a, "task bad at:25:00");
        assert!(a.toast_message().unwrap().contains("at:25:00"));
    }

    #[test]
    fn errors_surface_as_toasts() {
        let mut a = app();
        cmd(&mut a, "mock Full test 1");
        assert!(a.toast_message().unwrap().contains("no exam"));
        cmd(&mut a, "frobnicate");
        assert!(a.toast_message().unwrap().contains("unknown command"));
    }

    #[test]
    fn mocks_scores_and_mistakes() {
        let mut a = app();
        cmd(&mut a, r#"exam new custom "Boards""#);
        cmd(&mut a, r#"mock "Pre-board 1" target:400"#);
        assert_eq!(a.mode(), Mode::Mocks);
        cmd(&mut a, "score Maths 72/80 att:30 cor:27");
        let m = &a.data().mocks[0];
        assert_eq!(m.scores.len(), 1, "{:?}", a.toast_message());
        let id = m.id;
        cmd(&mut a, &format!("mistake silly wrote 7 for 1 mock:{id}"));
        assert_eq!(a.data().mistakes.len(), 1);
        cmd(&mut a, "score Maths 90/80");
        assert!(a.toast_message().unwrap().contains("obtained"));
    }

    /// Three exams, listed as jee (active, first), boards, olympiad (undated).
    fn three_exams() -> App {
        let mut a = app();
        cmd(&mut a, r#"exam new custom "Olympiad""#);
        cmd(&mut a, r#"exam new custom "Boards" 2099-03-01"#);
        cmd(&mut a, r#"exam new jee "JEE" 2099-01-22"#);
        assert_eq!(a.data().exam_slug(), Some("jee"));
        a
    }

    fn typed(a: &mut App, s: &str) {
        for c in s.chars() {
            key(a, KeyCode::Char(c));
        }
    }

    #[test]
    fn switcher_switches_and_keeps_the_screen() {
        let mut a = three_exams();
        cmd(&mut a, "filter optics");
        a.process(Action::Go(Mode::Mocks));
        typed(&mut a, "Ej");
        assert!(a.exams_open());
        key(&mut a, KeyCode::Enter);
        assert!(!a.exams_open());
        assert_eq!(a.data().exam_slug(), Some("boards"));
        assert_eq!(a.config.active_exam.as_deref(), Some("boards"));
        assert_eq!(a.mode(), Mode::Mocks);
        assert_eq!(a.syllabus.filter(), None);

        // Leaving without choosing changes nothing, whichever key closes it.
        for close in [KeyCode::Esc, KeyCode::Char('q'), KeyCode::Char('E')] {
            typed(&mut a, "EG");
            key(&mut a, close);
            assert!(!a.exams_open());
            assert_eq!(a.data().exam_slug(), Some("boards"));
            assert_eq!(a.mode(), Mode::Mocks);
        }
    }

    #[test]
    fn questions_are_counted_per_exam() {
        let mut a = app();
        let today = a.data().today;
        // Counted before any exam exists, then taken over by the first one.
        cmd(&mut a, "solved 7");
        assert_eq!(a.data().questions_on(today), 7);
        cmd(&mut a, "exam new custom One");
        assert_eq!(a.data().questions_on(today), 7);

        cmd(&mut a, "exam new custom Two");
        assert_eq!(a.data().questions_on(today), 0);
        cmd(&mut a, "solved 3");
        a.process(Action::BumpQuestions(10));
        assert_eq!(a.data().questions_on(today), 13);
        cmd(&mut a, "exam use one");
        cmd(&mut a, "solved +1");
        assert_eq!(a.data().questions_on(today), 8);
        assert_eq!(a.data().questions_total, 8);
        cmd(&mut a, "exam use two");
        assert_eq!(a.data().questions_on(today), 13);
    }

    #[test]
    fn switcher_edits_the_highlighted_exam() {
        let mut a = three_exams();
        typed(&mut a, "Eje");
        assert_eq!(a.mode(), Mode::CommandLine);
        typed(&mut a, " 2");
        key(&mut a, KeyCode::Enter);
        assert!(a.exams_open());
        assert_eq!(a.data().exams[1].name, "Boards 2");
        assert_eq!(a.data().exam.as_ref().unwrap().name, "JEE");

        // An earlier date moves it to the top; the selection follows it.
        typed(&mut a, "d");
        key(&mut a, KeyCode::Enter);
        a.process(Action::Prompt("exam date exam:boards 2098-01-01".into()));
        key(&mut a, KeyCode::Enter);
        assert!(a.exams_open());
        assert_eq!(a.data().exams[0].slug, "boards");
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.data().exam_slug(), Some("boards"));

        cmd(&mut a, "exam rename exam:nope X");
        assert!(a.toast_message().unwrap().contains("no exam nope"));
    }

    #[test]
    fn switcher_deletes_after_confirmation() {
        let mut a = three_exams();
        typed(&mut a, "Ex");
        assert_eq!(a.data().exams.len(), 3);
        // Moving away cancels the confirmation.
        typed(&mut a, "jkx");
        assert_eq!(a.data().exams.len(), 3);
        typed(&mut a, "x");
        assert_eq!(a.data().exams.len(), 2);
        assert_eq!(a.data().exam_slug(), Some("boards"));
        typed(&mut a, "xxxx");
        assert!(a.data().exams.is_empty() && a.data().exam.is_none());
        // Every key is safe on the empty list, and `a` still starts an exam.
        typed(&mut a, "jkGgxed");
        key(&mut a, KeyCode::Enter);
        assert!(a.exams_open());
        typed(&mut a, "a");
        assert_eq!(a.mode(), Mode::CommandLine);
        typed(&mut a, "custom New");
        key(&mut a, KeyCode::Enter);
        assert!(!a.exams_open());
        assert_eq!(a.data().exam_slug(), Some("new"));
    }

    #[test]
    fn presets_create_and_merge() {
        let mut a = app();
        cmd(&mut a, "presets");
        assert!(a.presets_open());
        // Without an exam there is nothing to merge into.
        typed(&mut a, "m");
        assert!(a.toast_is_error());
        assert!(a.presets_open());

        // Enter prompts for the name; leaving the prompt comes back to the list.
        key(&mut a, KeyCode::Enter);
        assert_eq!(a.mode(), Mode::CommandLine);
        key(&mut a, KeyCode::Esc);
        assert!(a.presets_open());
        assert_ne!(a.mode(), Mode::CommandLine);

        // The last row is a blank exam.
        typed(&mut a, "G");
        key(&mut a, KeyCode::Enter);
        typed(&mut a, "Mine");
        key(&mut a, KeyCode::Enter);
        assert!(!a.presets_open());
        assert_eq!(a.data().exam_slug(), Some("mine"));
        assert_eq!(a.mode(), Mode::Syllabus);
        assert!(a.data().tree.children(None).next().is_none());

        // `m` adds the highlighted preset to the active exam and stays open for another.
        typed(&mut a, ":");
        typed(&mut a, "presets");
        key(&mut a, KeyCode::Enter);
        typed(&mut a, "Gm");
        assert!(a.data().tree.children(None).next().is_none());
        typed(&mut a, "km");
        assert!(!a.toast_is_error(), "{:?}", a.toast_message());
        assert!(a.presets_open());
        assert!(a.data().tree.children(None).next().is_some());

        // The two popups replace each other.
        typed(&mut a, "q");
        assert!(!a.presets_open());
        typed(&mut a, "E");
        cmd(&mut a, "presets");
        assert!(a.presets_open() && !a.exams_open());
    }

    #[test]
    fn slots() {
        assert_eq!(parse_slot("9").unwrap(), "09:00");
        assert_eq!(parse_slot("09:00-10:30").unwrap(), "09:00-10:30");
        assert!(parse_slot("10-9").is_err());
    }
}
