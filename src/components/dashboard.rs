use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use time::Duration;
use tui_big_text::{BigText, PixelSize};

use crate::action::{Action, Mode};
use crate::clock::{self, fmt_secs};
use crate::db::TaskStatus;

use super::stats::hours_level;
use super::ui::{self, bold};
use super::{AppContext, Component};

/// Today at a glance: the countdown, headline numbers, today's tasks, habits and revisions, and
/// a study heatmap.
#[derive(Debug, Default)]
pub struct DashboardComponent;

impl Component for DashboardComponent {
    fn handle_key(&mut self, key: KeyEvent, _ctx: &AppContext) -> Option<Action> {
        match key.code {
            KeyCode::Char('t') => Some(Action::Go(Mode::Planner)),
            KeyCode::Char('a') => Some(Action::Prompt("task due:today ".into())),
            KeyCode::Char('h') => Some(Action::Go(Mode::Habits)),
            KeyCode::Char('r') => Some(Action::Go(Mode::Revision)),
            KeyCode::Char('+') => Some(Action::BumpQuestions(1)),
            _ => None,
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let d = ctx.data;
        let area = ui::pad(area, 1, 0);
        let [top, _, tiles, _, cols, _, heat] = Layout::vertical([
            Constraint::Length(5),
            Constraint::Length(1),
            Constraint::Length(4),
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(8),
        ])
        .areas(area);

        // Countdown.
        let [big, side] =
            Layout::horizontal([Constraint::Length(36), Constraint::Fill(1)]).areas(top);
        match (&d.exam, d.days_left()) {
            (Some(exam), Some(days)) => {
                let color = if days <= 30 { t.warn } else { t.accent };
                BigText::builder()
                    .pixel_size(PixelSize::Quadrant)
                    .style(Style::new().fg(color))
                    .lines(vec![format!("D-{}", days.max(0)).into()])
                    .build()
                    .render(big, buf);
                let date = exam.date.unwrap_or(d.today);
                let sundays = clock::sundays_until(date, d.today);
                let mut lines = vec![
                    Line::styled(exam.name.clone(), bold(t.text)),
                    Line::styled(
                        format!(
                            "{} {} {}  ·  {sundays} Sundays and {} sleeps left",
                            date.day(),
                            super::planner::month_short(date),
                            date.year(),
                            days.max(0)
                        ),
                        t.dim(),
                    ),
                ];
                if d.time.has_report() && days > 0 {
                    // chaosprep's "reality check": what two idle hours a day cost.
                    lines.push(Line::styled(
                        format!("Losing 2h a day costs {}h before the exam.", days * 2),
                        Style::new().fg(t.muted).add_modifier(Modifier::ITALIC),
                    ));
                }
                Paragraph::new(lines).render(ui::pad(side, 0, 1), buf);
            }
            (Some(exam), None) => {
                Paragraph::new(vec![
                    Line::styled(exam.name.clone(), bold(t.text)),
                    Line::styled(
                        "Set the exam date with :exam date YYYY-MM-DD for a countdown.",
                        t.dim(),
                    ),
                ])
                .render(ui::pad(top, 0, 1), buf);
            }
            (None, _) => {
                Paragraph::new(vec![
                    Line::styled("Welcome to vestigator", bold(t.text)),
                    Line::styled(
                        "Start with :exam new jee \"JEE 2027\" 2027-01-22 (see :presets), or :exam new custom \"My exam\".",
                        t.dim(),
                    ),
                    Line::styled("Press ? for keys. 1–9 switch screens; : opens the command line.", t.dim()),
                ])
                .render(ui::pad(top, 0, 1), buf);
            }
        }

        // Tiles.
        let q = d.questions_on(d.today);
        let target = d.question_target.max(1);
        let (done, total) = d.tree.chapter_counts(None);
        let today_tasks: Vec<_> = d.tasks_on(d.today).filter(|t| t.parent.is_none()).collect();
        let tasks_done = today_tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Done)
            .count();
        let time_tile = if d.time.has_report() {
            (
                fmt_secs(d.time.day(d.today)),
                format!("studied · {}d streak", d.time.streak(d.today)),
            )
        } else {
            ("—".into(), "studied (needs portside)".into())
        };
        let items = [
            (time_tile.0, time_tile.1, t.accent),
            (
                format!("{tasks_done}/{}", today_tasks.len()),
                "tasks today".to_string(),
                t.good,
            ),
            (
                format!("{q}/{target}"),
                "questions".to_string(),
                if q >= target { t.good } else { t.warn },
            ),
            (
                format!("{:.0}%", d.tree.overall_completion() * 100.0),
                format!("syllabus · {done}/{total} ch"),
                t.subjects[2],
            ),
            (
                d.revisions_due().count().to_string(),
                "revisions due".to_string(),
                t.warn,
            ),
        ];
        let tile_w = tiles.width / items.len() as u16;
        for (i, (v, c, col)) in items.iter().enumerate() {
            let r = Rect::new(
                tiles.x + i as u16 * tile_w,
                tiles.y,
                tile_w.saturating_sub(2),
                tiles.height,
            );
            ui::tile(buf, r, t, v, c, *col);
        }

        // Columns.
        let [c1, _, c2, _, c3] = Layout::horizontal([
            Constraint::Fill(3),
            Constraint::Length(2),
            Constraint::Fill(2),
            Constraint::Length(2),
            Constraint::Fill(2),
        ])
        .areas(cols);

        let mut lines = vec![ui::label("today's tasks", t)];
        if !d.overdue.is_empty() {
            lines.push(Line::styled(
                format!("{} overdue", d.overdue.len()),
                Style::new().fg(t.bad),
            ));
        }
        if today_tasks.is_empty() {
            lines.push(Line::styled("Nothing planned. a adds a task.", t.dim()));
        }
        let w = c1.width as usize;
        for task in &today_tasks {
            let (mark, color) = match task.status {
                TaskStatus::Done => ("☑", t.good),
                TaskStatus::Doing => ("◐", t.warn),
                _ => ("☐", t.muted),
            };
            let mut spans = vec![Span::styled(format!("{mark} "), Style::new().fg(color))];
            if let Some(slot) = &task.slot {
                spans.push(Span::styled(format!("{slot} "), t.dim()));
            }
            let style = if task.status == TaskStatus::Done {
                Style::new().fg(t.muted).add_modifier(Modifier::CROSSED_OUT)
            } else {
                t.base()
            };
            spans.push(Span::styled(
                ui::truncate(&task.title, w.saturating_sub(16)),
                style,
            ));
            lines.push(Line::from(spans));
        }
        Paragraph::new(lines).render(c1, buf);

        let mut lines = vec![ui::label("habits", t)];
        let due: Vec<_> = d
            .habits
            .iter()
            .filter(|h| d.habit_due(h, d.today))
            .collect();
        if due.is_empty() {
            lines.push(Line::styled("No habits due today.", t.dim()));
        }
        for h in due {
            let c = d.habit_count(h.id, d.today);
            let ok = c >= h.target;
            let mut spans = vec![
                Span::styled(
                    if ok { "● " } else { "○ " },
                    Style::new().fg(if ok { t.good } else { t.muted }),
                ),
                Span::styled(
                    ui::truncate(&h.name, c2.width.saturating_sub(12) as usize),
                    t.base(),
                ),
            ];
            if h.target > 1 {
                spans.push(Span::styled(format!(" {c}/{}", h.target), t.dim()));
            }
            let streak = d.habit_streak(h);
            if streak > 1 {
                spans.push(Span::styled(format!(" {streak}d"), Style::new().fg(t.warn)));
            }
            lines.push(Line::from(spans));
        }
        Paragraph::new(lines).render(c2, buf);

        let mut lines = vec![ui::label("revise today", t)];
        let due: Vec<_> = d.revisions_due().collect();
        if due.is_empty() {
            lines.push(Line::styled("Nothing due.", t.dim()));
        }
        for r in due {
            if let Some(n) = d.tree.get(r.node_id) {
                let color = t.subject(d.tree.subject_index(n.id));
                lines.push(Line::from(vec![
                    Span::styled("▌", Style::new().fg(color)),
                    Span::styled(
                        ui::truncate(&n.name, c3.width.saturating_sub(3) as usize),
                        t.base(),
                    ),
                ]));
            }
        }
        let recent = d
            .mistakes
            .iter()
            .filter(|m| (d.today - m.day).whole_days() < 7)
            .count();
        if recent > 0 {
            lines.push(Line::default());
            lines.push(Line::styled(
                format!("{recent} mistakes logged this week"),
                Style::new().fg(t.bad),
            ));
        }
        Paragraph::new(lines).render(c3, buf);

        // Heatmap: study time when portside reports it, otherwise questions.
        let [hl, hg] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(heat);
        if d.time.has_report() {
            let total = d.time.range(d.today - Duration::days(29), d.today);
            Paragraph::new(Line::from(vec![
                ui::label("study time", t).spans[0].clone(),
                Span::styled(
                    format!("   {} in the last 30 days", fmt_secs(total)),
                    t.dim(),
                ),
            ]))
            .render(hl, buf);
            ui::heatmap(buf, hg, t, d.today, |day| hours_level(d.time.day(day)));
        } else {
            Paragraph::new(ui::label("questions", t)).render(hl, buf);
            ui::heatmap(buf, hg, t, d.today, |day| {
                ui::level(d.questions_on(day), target)
            });
        }
    }

    fn hints(&self, _ctx: &AppContext) -> String {
        "a add task  + question  t planner  h habits  r revision  E exams  ? help  : command".into()
    }
}
