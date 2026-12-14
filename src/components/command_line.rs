use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

use crate::action::Action;

use super::AppContext;

const HISTORY_CAP: usize = 200;

/// The `:command` input, drawn over the status bar row while active. Same editing model as
/// portside's and etudier's: char-indexed cursor, Up/Down history. It can open pre-filled, which
/// is how single-key "add" actions start a form.
#[derive(Debug, Default)]
pub struct CommandLineComponent {
    history: Vec<String>,
    history_index: usize,
    buffer: String,
    cursor: usize,
    origin: (u16, u16),
    cursor_offset: u16,
}

impl CommandLineComponent {
    pub fn open(&mut self, prefill: &str) {
        self.buffer = prefill.to_string();
        self.cursor = self.buffer.chars().count();
        self.history_index = 0;
    }

    fn byte_index(&self) -> usize {
        self.buffer
            .char_indices()
            .nth(self.cursor)
            .map_or(self.buffer.len(), |(i, _)| i)
    }

    fn recall(&mut self) {
        if self.history_index == 0 {
            self.buffer.clear();
        } else {
            self.buffer = self.history[self.history.len() - self.history_index].clone();
        }
        self.cursor = self.buffer.chars().count();
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Option<Action> {
        use crossterm::event::KeyModifiers;
        match key.code {
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                let i = self.byte_index();
                self.buffer.drain(..i);
                self.cursor = 0;
            }
            KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                let end = self.byte_index();
                let head = &self.buffer[..end];
                let start = head.trim_end().rfind(' ').map_or(0, |i| i + 1);
                let removed = self.buffer[start..end].chars().count();
                self.buffer.drain(start..end);
                self.cursor -= removed;
            }
            KeyCode::Char(c) => {
                let i = self.byte_index();
                self.buffer.insert(i, c);
                self.cursor += 1;
            }
            KeyCode::Backspace => {
                if self.cursor == 0 {
                    if self.buffer.is_empty() {
                        return Some(Action::ExitCommandMode);
                    }
                } else {
                    self.cursor -= 1;
                    let i = self.byte_index();
                    self.buffer.remove(i);
                }
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.buffer.chars().count()),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.buffer.chars().count(),
            KeyCode::Up if self.history_index < self.history.len() => {
                self.history_index += 1;
                self.recall();
            }
            KeyCode::Down if self.history_index > 0 => {
                self.history_index -= 1;
                self.recall();
            }
            KeyCode::Enter => {
                let text = self.buffer.trim().to_string();
                if !text.is_empty() {
                    self.history.push(text.clone());
                    if self.history.len() > HISTORY_CAP {
                        self.history.remove(0);
                    }
                }
                self.open("");
                return Some(Action::SubmitCommand(text));
            }
            KeyCode::Esc => {
                self.open("");
                return Some(Action::ExitCommandMode);
            }
            _ => {}
        }
        None
    }

    pub fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        buf.set_style(area, Style::new().bg(t.surface_alt));
        // Keep the cursor on screen for long input by showing the tail.
        let width = area.width.saturating_sub(3) as usize;
        let skip = self.cursor.saturating_sub(width);
        let shown: String = self.buffer.chars().skip(skip).collect();
        Paragraph::new(Line::from(vec![
            Span::styled(" :", Style::new().fg(t.accent)),
            Span::styled(shown, t.base()),
        ]))
        .render(area, buf);
        self.origin = (area.x, area.y);
        self.cursor_offset = (self.cursor - skip) as u16;
    }

    pub fn cursor(&self) -> (u16, u16) {
        (self.origin.0 + 2 + self.cursor_offset, self.origin.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn prefill_submit_and_history() {
        let mut c = CommandLineComponent::default();
        c.open("task ");
        for ch in "read".chars() {
            c.handle_key(key(KeyCode::Char(ch)));
        }
        let a = c.handle_key(key(KeyCode::Enter));
        assert!(matches!(a, Some(Action::SubmitCommand(s)) if s == "task read"));
        c.handle_key(key(KeyCode::Up));
        assert_eq!(c.buffer, "task read");
        c.handle_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert_eq!(c.buffer, "task ");
    }

    #[test]
    fn backspace_on_empty_exits() {
        let mut c = CommandLineComponent::default();
        assert!(matches!(
            c.handle_key(key(KeyCode::Backspace)),
            Some(Action::ExitCommandMode)
        ));
    }
}
