pub mod command_line;
pub mod dashboard;
pub mod exams;
pub mod habits;
pub mod help;
pub mod mistakes;
pub mod mocks;
pub mod planner;
pub mod presets;
pub mod questions;
pub mod revision;
pub mod stats;
pub mod status_bar;
pub mod syllabus;
pub mod ui;

use crossterm::event::KeyEvent;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::action::{Action, Mode};
use crate::config::Config;
use crate::data::Data;
use crate::theme::Theme;

/// Read-only snapshot of app state handed to every component, as in portside and etudier.
pub struct AppContext<'a> {
    pub mode: Mode,
    pub theme: &'a Theme,
    pub data: &'a Data,
    pub config: &'a Config,
}

/// A screen. Presentation state (selection, scroll, filters) lives on the component; data lives
/// on `App` and is read through `AppContext`. Keys come back as `Action`s for `App` to apply.
pub trait Component {
    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext);

    #[allow(unused_variables)]
    fn handle_key(&mut self, key: KeyEvent, ctx: &AppContext) -> Option<Action> {
        None
    }

    /// Key hints for the status bar.
    #[allow(unused_variables)]
    fn hints(&self, ctx: &AppContext) -> String {
        String::new()
    }
}

/// `j`/`k`-style list movement shared by the list screens.
pub(crate) fn step(selected: &mut usize, len: usize, key: &KeyEvent) -> bool {
    use crossterm::event::KeyCode;
    if len == 0 {
        *selected = 0;
        return false;
    }
    match key.code {
        KeyCode::Char('j') | KeyCode::Down => *selected = (*selected + 1).min(len - 1),
        KeyCode::Char('k') | KeyCode::Up => *selected = selected.saturating_sub(1),
        KeyCode::Char('g') | KeyCode::Home => *selected = 0,
        KeyCode::Char('G') | KeyCode::End => *selected = len - 1,
        KeyCode::PageDown => *selected = (*selected + 10).min(len - 1),
        KeyCode::PageUp => *selected = selected.saturating_sub(10),
        _ => return false,
    }
    true
}
