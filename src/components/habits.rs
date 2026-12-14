use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use time::Duration;

use crate::action::{Action, ToastKind};
use crate::clock::weekday_short;

use super::ui::{self, bold};
use super::{AppContext, Component};

const STRIP_DAYS: i64 = 14;

/// Habit tracker: each habit's schedule, a two-week strip, today's count and streak, and a
/// heatmap for the selected habit.
#[derive(Debug, Default)]
pub struct HabitsComponent {
    selected: usize,
    offset: usize,
    pending_archive: Option<i64>,
}

impl Component for HabitsComponent {
    fn handle_key(&mut self, key: KeyEvent, ctx: &AppContext) -> Option<Action> {
        let habits = &ctx.data.habits;
        let pending = self.pending_archive.take();
        if super::step(&mut self.selected, habits.len(), &key) {
            return None;
        }
        if key.code == KeyCode::Char('a') {
            return Some(Action::Prompt("habit  every:daily".into()));
        }
        let h = habits.get(self.selected)?;
        match key.code {
            KeyCode::Char(' ') | KeyCode::Char('+') | KeyCode::Char('=') | KeyCode::Enter => {
                Some(Action::BumpHabit {
                    habit: h.id,
                    delta: 1,
                })
            }
            KeyCode::Char('-') | KeyCode::Backspace => Some(Action::BumpHabit {
                habit: h.id,
                delta: -1,
            }),
            KeyCode::Char('x') => {
                if pending == Some(h.id) {
                    return Some(Action::ArchiveHabit(h.id));
                }
                self.pending_archive = Some(h.id);
                Some(Action::Toast(
                    ToastKind::Info,
                    format!("Press x again to archive {}", h.name),
                ))
            }
            _ => None,
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let d = ctx.data;
        let area = ui::pad(area, 1, 0);
        let due_today: Vec<_> = d
            .habits
            .iter()
            .filter(|h| d.habit_due(h, d.today))
            .collect();
        let met = due_today
            .iter()
            .filter(|h| d.habit_count(h.id, d.today) >= h.target)
            .count();
        let [head, _, list, _, heat] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(9),
        ])
        .areas(area);
        let mut spans = vec![
            Span::styled("Habits", bold(t.text)),
            Span::styled(
                format!("   {met}/{} done today   ", due_today.len()),
                t.dim(),
            ),
        ];
        let frac = if due_today.is_empty() {
            0.0
        } else {
            met as f64 / due_today.len() as f64
        };
        spans.extend(ui::bar(16, frac, t.good, t.surface_alt));
        Paragraph::new(Line::from(spans)).render(head, buf);

        if d.habits.is_empty() {
            Paragraph::new(vec![
                Line::styled("No habits yet. Press a to add one, e.g.", t.dim()),
                Line::default(),
                Line::styled("  :habit Sleep by 11 every:daily", t.base()),
                Line::styled("  :habit Formula sheet every:mon,wed,fri", t.base()),
                Line::styled("  :habit Water target:8", t.base()),
            ])
            .render(list, buf);
            return;
        }
        self.selected = self.selected.min(d.habits.len() - 1);

        // Column header: the strip's weekday initials.
        let strip_start = d.today - Duration::days(STRIP_DAYS - 1);
        let name_w = (list.width as usize)
            .saturating_sub(STRIP_DAYS as usize * 2 + 40)
            .clamp(12, 40);
        let mut header = vec![Span::raw(" ".repeat(name_w + 17))];
        for i in 0..STRIP_DAYS {
            let day = strip_start + Duration::days(i);
            header.push(Span::styled(
                format!("{} ", &weekday_short(day.weekday())[..1]),
                if day == d.today {
                    Style::new().fg(t.accent)
                } else {
                    t.dim()
                },
            ));
        }
        Paragraph::new(Line::from(header)).render(Rect { height: 1, ..list }, buf);
        let rows_area = Rect {
            y: list.y + 1,
            height: list.height.saturating_sub(1),
            ..list
        };
        let height = rows_area.height as usize;
        ui::scroll(&mut self.offset, self.selected, height);
        for (i, h) in d.habits.iter().enumerate().skip(self.offset).take(height) {
            let y = rows_area.y + (i - self.offset) as u16;
            if i == self.selected {
                ui::highlight_row(buf, rows_area, y, t);
            }
            let count = d.habit_count(h.id, d.today);
            let due = d.habit_due(h, d.today);
            let name_style = if !due {
                t.dim()
            } else if count >= h.target {
                Style::new().fg(t.good)
            } else {
                t.base()
            };
            let mut spans = vec![
                Span::styled(ui::fit(&h.name, name_w), name_style),
                Span::styled(ui::fit(&h.rule.to_string(), 14), t.dim()),
                Span::raw("  "),
            ];
            for k in 0..STRIP_DAYS {
                let day = strip_start + Duration::days(k);
                let c = d.habit_count(h.id, day);
                let (sym, color) = if day < h.start || !d.habit_due(h, day) {
                    ("·", t.surface_alt)
                } else if c >= h.target {
                    ("■", t.good)
                } else if c > 0 {
                    ("■", t.warn)
                } else if day == d.today {
                    ("□", t.muted)
                } else {
                    ("■", t.surface_alt)
                };
                spans.push(Span::styled(format!("{sym} "), Style::new().fg(color)));
            }
            let today_txt = if h.target > 1 {
                format!("  {count}/{}", h.target)
            } else if count >= 1 {
                "  ✓".to_string()
            } else {
                "   ".to_string()
            };
            spans.push(Span::styled(
                format!("{today_txt:<7}"),
                Style::new().fg(t.accent),
            ));
            let streak = d.habit_streak(h);
            if streak > 0 {
                spans.push(Span::styled(
                    format!("{streak}d streak"),
                    Style::new().fg(t.warn),
                ));
            }
            Paragraph::new(Line::from(spans)).render(
                Rect::new(rows_area.x + 1, y, rows_area.width.saturating_sub(1), 1),
                buf,
            );
        }

        if let Some(h) = d.habits.get(self.selected) {
            let [label, grid] =
                Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(heat);
            Paragraph::new(Line::from(vec![
                Span::styled(h.name.clone(), bold(t.text)),
                Span::styled("  last months", t.dim()),
            ]))
            .render(label, buf);
            ui::heatmap(buf, grid, t, d.today, |day| {
                if day < h.start || !d.habit_due(h, day) {
                    0
                } else {
                    ui::level(d.habit_count(h.id, day), h.target)
                }
            });
        }
    }

    fn hints(&self, _ctx: &AppContext) -> String {
        "space/+ log  - undo  a add  x archive   :habit <name> every:<daily|weekdays|mon,thu|every:2d> target:<n>".into()
    }
}
