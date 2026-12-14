use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Chart, Dataset, GraphType, Paragraph, Widget};

use crate::action::{Action, ToastKind};
use crate::clock::fmt_day;

use super::ui::{self, bold};
use super::{AppContext, Component};

/// Mock test analyzer: test list, per-subject scores, and the score trajectory against target.
#[derive(Debug, Default)]
pub struct MocksComponent {
    selected: usize,
    offset: usize,
    pending_delete: Option<i64>,
}

impl MocksComponent {
    pub fn selected_id(&self, ctx: &AppContext) -> Option<i64> {
        // Listed newest first.
        let mocks = &ctx.data.mocks;
        mocks.iter().rev().nth(self.selected).map(|m| m.id)
    }
}

impl Component for MocksComponent {
    fn handle_key(&mut self, key: KeyEvent, ctx: &AppContext) -> Option<Action> {
        let pending = self.pending_delete.take();
        if super::step(&mut self.selected, ctx.data.mocks.len(), &key) {
            return None;
        }
        if let KeyCode::Char('a') = key.code {
            return Some(Action::Prompt("mock  on:today".into()));
        }
        let id = self.selected_id(ctx)?;
        let mock = ctx.data.mocks.iter().find(|m| m.id == id)?;
        match key.code {
            KeyCode::Char('s') | KeyCode::Enter => {
                // Suggest the next subject without a score.
                let next = ctx
                    .data
                    .tree
                    .subjects()
                    .map(|s| s.name.clone())
                    .find(|n| !mock.scores.iter().any(|s| &s.subject == n))
                    .unwrap_or_default();
                let next = if next.contains(' ') {
                    format!("\"{next}\"")
                } else {
                    next
                };
                Some(Action::Prompt(format!("score {next} ")))
            }
            KeyCode::Char('m') => Some(Action::Prompt(format!("mistake conceptual mock:{id} "))),
            KeyCode::Char('x') => {
                if pending == Some(id) {
                    return Some(Action::DeleteMock(id));
                }
                self.pending_delete = Some(id);
                Some(Action::Toast(
                    ToastKind::Info,
                    format!("Press x again to delete {}", mock.name),
                ))
            }
            _ => None,
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let d = ctx.data;
        let area = ui::pad(area, 1, 0);
        let mocks = &d.mocks;
        let [head, _, tiles, _, body] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(4),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(area);
        Paragraph::new(Line::styled("Mock tests", bold(t.text))).render(head, buf);

        if mocks.is_empty() {
            Paragraph::new(vec![
                Line::styled(
                    "No mocks logged yet. Press a, then add scores per subject with s:",
                    t.dim(),
                ),
                Line::default(),
                Line::styled(
                    "  :mock \"AITS Full Test 3\" on:2026-12-14 target:200",
                    t.base(),
                ),
                Line::styled("  :score Physics 64/100 att:22 cor:17", t.base()),
            ])
            .render(body, buf);
            return;
        }
        self.selected = self.selected.min(mocks.len() - 1);

        let pcts: Vec<f64> = mocks.iter().filter_map(|m| m.percent()).collect();
        let avg = if pcts.is_empty() {
            0.0
        } else {
            pcts.iter().sum::<f64>() / pcts.len() as f64
        };
        let best = pcts.iter().copied().fold(0.0, f64::max);
        let trend = if pcts.len() >= 2 {
            let n = pcts.len();
            let last = pcts[n - 1];
            let prev = pcts[n.saturating_sub(4)..n - 1].iter().sum::<f64>()
                / (n - 1 - n.saturating_sub(4)) as f64;
            last - prev
        } else {
            0.0
        };
        let acc: Vec<f64> = mocks
            .iter()
            .flat_map(|m| m.scores.iter().filter_map(|s| s.accuracy()))
            .collect();
        let acc = if acc.is_empty() {
            None
        } else {
            Some(acc.iter().sum::<f64>() / acc.len() as f64)
        };
        let tile_w = tiles.width / 5;
        let items = [
            (mocks.len().to_string(), "tests".to_string(), t.text),
            (format!("{avg:.0}%"), "average".to_string(), t.accent),
            (format!("{best:.0}%"), "best".to_string(), t.good),
            (
                format!("{trend:+.0}"),
                "trend vs last 3".to_string(),
                if trend >= 0.0 { t.good } else { t.bad },
            ),
            (
                acc.map_or("—".into(), |a| format!("{:.0}%", a * 100.0)),
                "accuracy".to_string(),
                t.warn,
            ),
        ];
        for (i, (v, c, col)) in items.iter().enumerate() {
            let r = Rect::new(
                tiles.x + i as u16 * tile_w,
                tiles.y,
                tile_w.saturating_sub(2),
                tiles.height,
            );
            ui::tile(buf, r, t, v, c, *col);
        }

        let [left, _, right] = Layout::horizontal([
            Constraint::Percentage(45),
            Constraint::Length(2),
            Constraint::Fill(1),
        ])
        .areas(body);
        let [list, _, detail] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(9),
        ])
        .areas(left);

        let height = list.height as usize;
        ui::scroll(&mut self.offset, self.selected, height);
        for (i, m) in mocks
            .iter()
            .rev()
            .enumerate()
            .skip(self.offset)
            .take(height)
        {
            let y = list.y + (i - self.offset) as u16;
            if i == self.selected {
                ui::highlight_row(buf, list, y, t);
            }
            let (o, max) = m.total();
            let pct = m.percent();
            let color = match (pct, m.target) {
                (Some(_), Some(target)) if o >= target => t.good,
                (Some(_), Some(_)) => t.warn,
                _ => t.text,
            };
            let w = list.width as usize;
            let spans = vec![
                Span::styled(format!("{}  ", fmt_day(m.day)), t.dim()),
                Span::styled(ui::fit(&m.name, w.saturating_sub(12 + 22 + 2)), t.base()),
                Span::styled(format!("{:>6.0}/{:<5.0}", o, max), Style::new().fg(color)),
                Span::styled(
                    pct.map_or("     ".into(), |p| format!("{p:>4.0}%")),
                    t.dim(),
                ),
            ];
            Paragraph::new(Line::from(spans)).render(
                Rect::new(list.x + 1, y, list.width.saturating_sub(1), 1),
                buf,
            );
        }

        if let Some(id) = self.selected_id(ctx)
            && let Some(m) = mocks.iter().find(|m| m.id == id)
        {
            let inner = ui::panel(buf, detail, t, Some(t.accent));
            let mut lines = vec![Line::from(vec![
                Span::styled(m.name.clone(), bold(t.text)),
                Span::styled(
                    m.target
                        .map_or(String::new(), |g| format!("   target {g:.0}")),
                    t.dim(),
                ),
            ])];
            if m.scores.is_empty() {
                lines.push(Line::styled("No scores yet: press s.", t.dim()));
            }
            for s in &m.scores {
                let frac = if s.max > 0.0 { s.obtained / s.max } else { 0.0 };
                let mut spans = vec![Span::styled(ui::fit(&s.subject, 14), t.base())];
                spans.extend(ui::bar(12, frac, t.accent, t.surface_alt));
                spans.push(Span::styled(
                    format!(" {:.0}/{:.0}", s.obtained, s.max),
                    t.base(),
                ));
                if let Some(a) = s.accuracy() {
                    spans.push(Span::styled(
                        format!(
                            "  {:.0}% acc ({}/{})",
                            a * 100.0,
                            s.correct.unwrap_or(0),
                            s.attempted.unwrap_or(0)
                        ),
                        t.dim(),
                    ));
                }
                lines.push(Line::from(spans));
            }
            let linked = d.mistakes.iter().filter(|x| x.mock_id == Some(id)).count();
            if linked > 0 {
                lines.push(Line::styled(
                    format!("{linked} mistakes logged"),
                    Style::new().fg(t.bad),
                ));
            }
            Paragraph::new(lines).render(inner, buf);
        }

        // Trajectory: percent per test, with each test's target as a second series.
        let points: Vec<(f64, f64)> = mocks
            .iter()
            .enumerate()
            .filter_map(|(i, m)| Some((i as f64, m.percent()?)))
            .collect();
        let targets: Vec<(f64, f64)> = mocks
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                let (_, max) = m.total();
                Some((i as f64, m.target? / max * 100.0)).filter(|(_, p)| p.is_finite())
            })
            .collect();
        let n = mocks.len().max(2) as f64 - 1.0;
        // Target first so the score line draws on top of it.
        let mut datasets = Vec::new();
        if !targets.is_empty() {
            datasets.push(
                Dataset::default()
                    .marker(Marker::Braille)
                    .graph_type(GraphType::Line)
                    .style(Style::new().fg(t.warn))
                    .data(&targets),
            );
        }
        datasets.push(
            Dataset::default()
                .marker(Marker::Braille)
                .graph_type(GraphType::Line)
                .style(Style::new().fg(t.accent))
                .data(&points),
        );
        let [chart_label, chart_area] =
            Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(right);
        Paragraph::new(Line::from(vec![
            ui::label("score %", t).spans[0].clone(),
            Span::styled("   ━ score", Style::new().fg(t.accent)),
            Span::styled("  ━ target", Style::new().fg(t.warn)),
        ]))
        .render(chart_label, buf);
        Chart::new(datasets)
            .x_axis(Axis::default().bounds([0.0, n]).style(t.dim()))
            .y_axis(
                Axis::default()
                    .bounds([0.0, 100.0])
                    .labels(["0", "50", "100"])
                    .style(t.dim()),
            )
            .render(chart_area, buf);
    }

    fn hints(&self, _ctx: &AppContext) -> String {
        "a add mock  s add score  m log mistake  x delete   :score <subject> <got>/<max> att:N cor:N".into()
    }
}
