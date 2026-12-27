use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use time::Duration;
use tui_big_text::{BigText, PixelSize};

use crate::action::Action;
use crate::clock::weekday_short;

use super::ui::{self, bold};
use super::{AppContext, Component};

/// Daily question practice for the active exam: today's count against the target, streak, a week of bars, and a
/// heatmap.
#[derive(Debug, Default)]
pub struct QuestionsComponent;

impl Component for QuestionsComponent {
    fn handle_key(&mut self, key: KeyEvent, _ctx: &AppContext) -> Option<Action> {
        match key.code {
            KeyCode::Char('+') | KeyCode::Char('=') | KeyCode::Char('l') => {
                Some(Action::BumpQuestions(1))
            }
            KeyCode::Char('-') | KeyCode::Char('h') => Some(Action::BumpQuestions(-1)),
            KeyCode::Char(']') | KeyCode::Char('L') => Some(Action::BumpQuestions(10)),
            KeyCode::Char('[') | KeyCode::Char('H') => Some(Action::BumpQuestions(-10)),
            KeyCode::Char('e') | KeyCode::Char('a') | KeyCode::Enter => {
                Some(Action::Prompt("solved ".into()))
            }
            _ => None,
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let d = ctx.data;
        let area = ui::pad(area, 1, 0);
        let target = d.question_target.max(1);
        let today = d.questions_on(d.today);
        let [top, _, tiles, _, week, _, heat] = Layout::vertical([
            Constraint::Length(5),
            Constraint::Length(1),
            Constraint::Length(4),
            Constraint::Length(1),
            Constraint::Length(4),
            Constraint::Length(1),
            Constraint::Length(8),
        ])
        .areas(area);

        let [big, side] =
            Layout::horizontal([Constraint::Length(40), Constraint::Fill(1)]).areas(top);
        let color = if today >= target { t.good } else { t.accent };
        BigText::builder()
            .pixel_size(PixelSize::Quadrant)
            .style(Style::new().fg(color))
            .lines(vec![format!("{today}/{target}").into()])
            .build()
            .render(big, buf);
        let mut spans = vec![Span::styled("today ", t.dim())];
        spans.extend(ui::bar(
            30,
            today as f64 / target as f64,
            color,
            t.surface_alt,
        ));
        Paragraph::new(vec![
            Line::from(vec![
                Span::styled("Questions solved", bold(t.text)),
                Span::styled(
                    d.exam
                        .as_ref()
                        .map(|e| format!("   {}", e.name))
                        .unwrap_or_default(),
                    t.dim(),
                ),
            ]),
            Line::default(),
            Line::from(spans),
            Line::styled(
                if today >= target {
                    "Target met.".to_string()
                } else {
                    format!("{} to go.", target - today)
                },
                t.dim(),
            ),
        ])
        .render(side, buf);

        let last7: Vec<i64> = (0..7)
            .map(|i| d.questions_on(d.today - Duration::days(6 - i)))
            .collect();
        let avg7 = last7.iter().sum::<i64>() as f64 / 7.0;
        let best = d.questions.values().copied().max().unwrap_or(0);
        let tile_w = tiles.width / 4;
        let streak = d.question_streak();
        let stats = [
            (format!("{streak}d"), "target streak", t.warn),
            (format!("{avg7:.0}"), "7-day average", t.accent),
            (best.to_string(), "best day", t.good),
            (d.questions_total.to_string(), "all time", t.text),
        ];
        for (i, (v, c, col)) in stats.iter().enumerate() {
            let r = Rect::new(
                tiles.x + i as u16 * tile_w,
                tiles.y,
                tile_w.saturating_sub(2),
                tiles.height,
            );
            ui::tile(buf, r, t, v, c, *col);
        }

        // Last seven days as labelled bars.
        let max = last7.iter().copied().max().unwrap_or(0).max(target);
        let mut lines = vec![ui::label("last 7 days", t)];
        let mut bars = Vec::new();
        for (i, n) in last7.iter().enumerate() {
            let day = d.today - Duration::days(6 - i as i64);
            let mut spans = vec![Span::styled(
                format!("{} ", weekday_short(day.weekday())),
                t.dim(),
            )];
            let c = if *n >= target { t.good } else { t.accent };
            spans.extend(ui::bar(20, *n as f64 / max as f64, c, t.surface_alt));
            spans.push(Span::styled(format!(" {n}"), t.base()));
            bars.push(Line::from(spans));
        }
        // Two columns of bars to fit in four rows.
        let [l, r] = Layout::horizontal([Constraint::Fill(1), Constraint::Fill(1)]).areas(week);
        lines.extend(bars[..4].iter().cloned());
        Paragraph::new(lines).render(l, buf);
        let mut right = vec![Line::default()];
        right.extend(bars[4..].iter().cloned());
        Paragraph::new(right).render(r, buf);

        let [hl, hg] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(heat);
        Paragraph::new(ui::label("history", t)).render(hl, buf);
        ui::heatmap(buf, hg, t, d.today, |day| {
            ui::level(d.questions_on(day), target)
        });
    }

    fn hints(&self, _ctx: &AppContext) -> String {
        "+/- one  ]/[ ten  e set count   :solved <n>  :target <n>".into()
    }
}
