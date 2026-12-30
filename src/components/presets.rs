use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;

use crate::action::Action;
use crate::commands::Command;
use crate::syllabus;

use super::ui::{self, bold};
use super::{AppContext, Component};

const MAX_WIDTH: u16 = 80;
/// Two lines per preset and a blank one between presets.
const ROW_HEIGHT: usize = 3;

/// One row of the list: a built-in preset, or `custom` for a blank exam.
#[derive(Debug, Clone)]
struct Entry {
    id: String,
    name: String,
    description: String,
    chapters: Option<usize>,
}

/// The preset picker: a popup over the current screen, like the exam switcher. Enter starts an
/// exam from the selected preset; `m` adds it to the active exam.
#[derive(Debug, Default)]
pub struct PresetsComponent {
    open: bool,
    /// Parsed once on open; the presets are compiled in, so they can't change while it is open.
    entries: Vec<Entry>,
    selected: usize,
    offset: usize,
}

impl PresetsComponent {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        let mut entries: Vec<Entry> = syllabus::builtin()
            .0
            .into_iter()
            .map(|p| Entry {
                chapters: Some(p.chapter_count()),
                id: p.id,
                name: p.name,
                description: p.description.unwrap_or_default(),
            })
            .collect();
        entries.push(Entry {
            id: "custom".into(),
            name: "Blank exam".into(),
            description: "No subjects yet; add your own with A or :subject.".into(),
            chapters: None,
        });
        *self = Self {
            open: true,
            entries,
            ..Self::default()
        };
    }

    pub fn close(&mut self) {
        self.open = false;
    }
}

impl Component for PresetsComponent {
    fn handle_key(&mut self, key: KeyEvent, _ctx: &AppContext) -> Option<Action> {
        if super::step(&mut self.selected, self.entries.len(), &key) {
            return None;
        }
        let entry = self.entries.get(self.selected)?;
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                self.close();
                None
            }
            KeyCode::Enter | KeyCode::Char('a') => {
                Some(Action::Prompt(format!("exam new {} ", entry.id)))
            }
            // Without an active exam, the command reports how to make one.
            KeyCode::Char('m') if entry.chapters.is_some() => {
                Some(Action::ExecuteCommand(Command::ExamMerge(entry.id.clone())))
            }
            _ => None,
        }
    }

    /// `area` is the space to centre the popup in.
    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let n = self.entries.len();
        // Padding, the label and a blank line, then the rows.
        let want = 4 + (n * ROW_HEIGHT).saturating_sub(1).max(1);
        let inner = ui::popup(buf, area, t, MAX_WIDTH, want);
        let [head, _, list] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(inner);
        let mut label = ui::label("presets", t);
        // The blank exam isn't a preset.
        label.push_span(Span::styled(format!("   {}", n.saturating_sub(1)), t.dim()));
        label.render(head, buf);

        self.selected = self.selected.min(n.saturating_sub(1));
        // The last row needs no blank line after it.
        let visible = ((list.height as usize + 1) / ROW_HEIGHT).max(1);
        self.offset = self.offset.min(n.saturating_sub(visible));
        ui::scroll(&mut self.offset, self.selected, visible);
        let width = list.width.saturating_sub(3) as usize;
        for (row, (i, entry)) in self
            .entries
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(visible)
            .enumerate()
        {
            let top = list.y + (row * ROW_HEIGHT) as u16;
            let lines = [
                title_line(entry, width, ctx),
                Line::styled(ui::truncate(&entry.description, width), t.dim()),
            ];
            for (y, line) in (top..list.bottom()).zip(lines) {
                if i == self.selected {
                    ui::highlight_row(buf, list, y, t);
                }
                line.render(Rect::new(list.x + 2, y, width as u16, 1), buf);
            }
        }
    }

    fn hints(&self, ctx: &AppContext) -> String {
        let merge = self
            .entries
            .get(self.selected)
            .is_some_and(|e| e.chapters.is_some())
            && ctx.data.exam.is_some();
        if merge {
            "⏎ new exam  m add to this exam  q close".into()
        } else {
            "⏎ new exam  q close".into()
        }
    }
}

/// Name on the left; chapter count and the id used on the command line on the right.
fn title_line(entry: &Entry, width: usize, ctx: &AppContext) -> Line<'static> {
    let t = ctx.theme;
    let chapters = entry
        .chapters
        .map(|c| format!("{c} chapters"))
        .unwrap_or_default();
    let id = format!("{:>13}", entry.id);
    let used = chapters.chars().count() + id.chars().count();
    let name = ui::truncate(&entry.name, width.saturating_sub(used + 2));
    let gap = width.saturating_sub(used + name.chars().count());
    Line::from(vec![
        Span::styled(name, bold(t.text)),
        Span::raw(" ".repeat(gap)),
        Span::styled(chapters, t.dim()),
        Span::styled(id, Style::new().fg(t.accent)),
    ])
}
