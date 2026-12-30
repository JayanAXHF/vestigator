use crossterm::event::KeyEvent;

use crate::commands::Command;
use crate::portside::Launch;

/// Which screen (or input) currently owns raw key input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Mode {
    #[default]
    Dashboard,
    Syllabus,
    Planner,
    Habits,
    Questions,
    Revision,
    Mocks,
    Mistakes,
    Stats,
    Help,
    CommandLine,
}

impl Mode {
    /// The screens reachable with number keys, in order.
    pub const SCREENS: [Self; 9] = [
        Self::Dashboard,
        Self::Syllabus,
        Self::Planner,
        Self::Habits,
        Self::Questions,
        Self::Revision,
        Self::Mocks,
        Self::Mistakes,
        Self::Stats,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dashboard => "today",
            Self::Syllabus => "syllabus",
            Self::Planner => "planner",
            Self::Habits => "habits",
            Self::Questions => "questions",
            Self::Revision => "revision",
            Self::Mocks => "mocks",
            Self::Mistakes => "mistakes",
            Self::Stats => "stats",
            Self::Help => "help",
            Self::CommandLine => "command",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

/// The single message type flowing through the event loop, as in portside and etudier: raw
/// events become actions, `App` handles the state-changing ones, components the presentation.
#[derive(Debug, Clone)]
pub enum Action {
    Tick,
    Key(KeyEvent),
    Resize,
    Quit,
    Go(Mode),
    /// Open the exam switcher over the current screen.
    OpenExams,
    /// Open the preset picker over the current screen.
    OpenPresets,

    SubmitCommand(String),
    ExecuteCommand(Command),
    /// Open the command line, pre-filled (used by `a`/`e`-style keys to start a form).
    Prompt(String),
    ExitCommandMode,

    /// Suspend the TUI and run portside in the foreground.
    Launch(Launch),
    /// Start or resume portside on a syllabus node by key.
    Time {
        key: String,
        resume: bool,
    },
    /// Re-read everything from the database (after an edit).
    Reload,

    // Syllabus
    CycleTrack {
        node: i64,
        track: usize,
        back: bool,
    },
    CyclePriority(i64),
    DeleteNode(i64),
    MoveNode {
        node: i64,
        delta: i64,
    },
    AddRevision(i64),
    DeleteResource(i64),

    // Planner
    CycleTask(i64),
    DeleteTask(i64),
    EndSeries {
        task: i64,
    },
    ShiftTask {
        task: i64,
        days: i64,
    },

    // Habits, questions
    BumpHabit {
        habit: i64,
        delta: i64,
    },
    ArchiveHabit(i64),
    BumpQuestions(i64),

    // Revision, mocks, mistakes
    Review(i64),
    DropRevision(i64),
    DeleteMock(i64),
    DeleteMistake(i64),

    Toast(ToastKind, String),
}
