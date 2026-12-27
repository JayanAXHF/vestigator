use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Margin, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Widget};

use crate::action::{Action, ToastKind};
use crate::clock::{self, fmt_day};
use crate::commands::Command;
use crate::data::{Data, ExamProgress};
use crate::db::Exam;

use super::ui::{self, bold};
use super::{AppContext, Component};

const MAX_WIDTH: u16 = 72;
/// Two lines per exam and a blank one between exams.
const ROW_HEIGHT: usize = 3;
/// Below this content width the date column is dropped, leaving the countdown.
const DATE_MIN_WIDTH: usize = 44;

/// The exam switcher: a popup over the current screen. It is an open flag rather than a `Mode`,
/// so the screen underneath stays current and prompts opened from here return here.
#[derive(Debug, Default)]
pub struct ExamsComponent {
    open: bool,
    /// Kept by id, since changing a date reorders the list.
    selected_id: Option<i64>,
    offset: usize,
    pending_delete: Option<i64>,
}

impl ExamsComponent {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens with the active exam selected.
    pub fn open(&mut self) {
        *self = Self {
            open: true,
            ..Self::default()
        };
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    /// The selected row, falling back to the active exam when the selection is gone.
    fn index(&self, d: &Data) -> usize {
        let find = |id: i64| d.exams.iter().position(|e| e.id == id);
        self.selected_id
            .and_then(find)
            .or_else(|| d.exam.as_ref().and_then(|e| find(e.id)))
            .unwrap_or(0)
    }
}

impl Component for ExamsComponent {
    fn handle_key(&mut self, key: KeyEvent, ctx: &AppContext) -> Option<Action> {
        let d = ctx.data;
        let pending = self.pending_delete.take();
        let mut i = self.index(d);
        if super::step(&mut i, d.exams.len(), &key) {
            self.selected_id = d.exams.get(i).map(|e| e.id);
            return None;
        }
        match key.code {
            KeyCode::Char('E' | 'q') | KeyCode::Esc => {
                self.close();
                return None;
            }
            KeyCode::Char('a') => return Some(Action::Prompt("exam new ".into())),
            _ => {}
        }
        let exam = d.exams.get(i)?;
        self.selected_id = Some(exam.id);
        match key.code {
            KeyCode::Enter => {
                self.close();
                (d.exam_slug() != Some(exam.slug.as_str()))
                    .then(|| Action::ExecuteCommand(Command::ExamUse(exam.slug.clone())))
            }
            KeyCode::Char('e') => Some(Action::Prompt(format!(
                "exam rename exam:{} {}",
                exam.slug, exam.name
            ))),
            KeyCode::Char('d') => Some(Action::Prompt(format!(
                "exam date exam:{} {}",
                exam.slug,
                exam.date.map(fmt_day).unwrap_or_default()
            ))),
            KeyCode::Char('x') => {
                if pending == Some(exam.id) {
                    return Some(Action::ExecuteCommand(Command::ExamDelete(
                        exam.slug.clone(),
                    )));
                }
                self.pending_delete = Some(exam.id);
                Some(Action::Toast(
                    ToastKind::Info,
                    format!(
                        "Press x again to delete {} and its syllabus, questions, mocks and mistakes",
                        exam.name
                    ),
                ))
            }
            _ => None,
        }
    }

    /// `area` is the space to centre the popup in.
    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let d = ctx.data;
        let n = d.exams.len();
        // Padding, the label and a blank line, then the rows.
        let want = 4 + (n * ROW_HEIGHT).saturating_sub(1).max(1);
        let w = area.width.saturating_sub(4).min(MAX_WIDTH);
        let h = (want.min(u16::MAX as usize) as u16).min(area.height);
        let rect = Rect::new(
            area.x + (area.width - w) / 2,
            area.y + (area.height - h) / 2,
            w,
            h,
        );
        // Blank a margin around the panel too, to set it off from the screen underneath.
        let outer = rect.outer(Margin::new(2, 1)).intersection(area);
        Clear.render(outer, buf);
        buf.set_style(outer, Style::new().bg(t.background).fg(t.text));

        let inner = ui::panel(buf, rect, t, Some(t.accent));
        let [head, _, list] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(inner);
        let mut label = ui::label("exams", t);
        if n > 0 {
            label.push_span(Span::styled(format!("   {n}"), t.dim()));
        }
        label.render(head, buf);
        if n == 0 {
            Paragraph::new(Line::styled(
                "No exams yet. Press a to create one.",
                t.dim(),
            ))
            .render(list, buf);
            return;
        }

        let selected = self.index(d);
        // The last row needs no blank line after it.
        let visible = ((list.height as usize + 1) / ROW_HEIGHT).max(1);
        // Don't leave blank rows at the end after the list shrinks or the terminal grows.
        self.offset = self.offset.min(n.saturating_sub(visible));
        ui::scroll(&mut self.offset, selected, visible);
        for (row, (i, exam)) in d
            .exams
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(visible)
            .enumerate()
        {
            let top = list.y + (row * ROW_HEIGHT) as u16;
            let is_selected = i == selected;
            let width = list.width.saturating_sub(3);
            let lines = [
                title_line(exam, width as usize, ctx),
                progress_line(exam, width as usize, is_selected, ctx),
            ];
            for (y, line) in (top..list.bottom()).zip(lines) {
                if is_selected {
                    ui::highlight_row(buf, list, y, t);
                }
                line.render(Rect::new(list.x + 2, y, width, 1), buf);
            }
        }
    }

    fn hints(&self, _ctx: &AppContext) -> String {
        "⏎ switch  a add  e rename  d date  x delete  q close".into()
    }
}

/// Name and active mark on the left; date and countdown on the right.
fn title_line(exam: &Exam, width: usize, ctx: &AppContext) -> Line<'static> {
    let t = ctx.theme;
    let d = ctx.data;
    let active = d.exam.as_ref().is_some_and(|e| e.id == exam.id);
    let (date, countdown, color) = match exam.date {
        None => ("no date".to_string(), String::new(), t.muted),
        Some(date) => {
            let days = clock::days_until(date, d.today);
            let (text, color) = match days {
                ..0 => ("passed".to_string(), t.muted),
                0..=30 => (format!("D-{days}"), t.warn),
                _ => (format!("D-{days}"), t.accent),
            };
            let month = super::planner::month_short(date);
            (
                format!("{} {month} {}", date.day(), date.year()),
                text,
                color,
            )
        }
    };
    let date = if width >= DATE_MIN_WIDTH {
        format!("{date:>13}")
    } else {
        String::new()
    };
    let countdown = format!("{countdown:>8}");
    let mark = if active { "  ● active" } else { "" };
    let used = date.chars().count() + countdown.chars().count() + mark.chars().count();
    let name = ui::truncate(&exam.name, width.saturating_sub(used + 1));
    let gap = width.saturating_sub(used + name.chars().count());
    Line::from(vec![
        Span::styled(name, bold(t.text)),
        Span::styled(mark, Style::new().fg(t.good)),
        Span::raw(" ".repeat(gap)),
        Span::styled(date, t.dim()),
        Span::styled(countdown, Style::new().fg(color)),
    ])
}

fn progress_line(exam: &Exam, width: usize, selected: bool, ctx: &AppContext) -> Line<'static> {
    let t = ctx.theme;
    let ExamProgress {
        completion,
        done,
        total,
    } = ctx
        .data
        .exam_progress
        .get(&exam.id)
        .copied()
        .unwrap_or_default();
    let percent = format!(" {:>3.0}%", completion * 100.0);
    let counts = format!("{:>9} chapters", format!("{done}/{total}"));
    let bar_w = width.saturating_sub(percent.chars().count() + counts.chars().count());
    // The usual empty colour is the selected row's own background.
    let empty = if selected { t.muted } else { t.surface_alt };
    let mut spans = ui::bar(bar_w, completion, t.accent, empty);
    spans.push(Span::styled(percent, t.base()));
    spans.push(Span::styled(counts, t.dim()));
    Line::from(spans)
}
