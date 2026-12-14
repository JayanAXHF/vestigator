use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget, Wrap};

use crate::action::{Action, ToastKind};
use crate::clock::fmt_day;
use crate::db::{Mistake, MistakeKind};
use crate::theme::Theme;

use super::ui::{self, bold};
use super::{AppContext, Component};

/// The mistake notebook: a log of errors by type and chapter, with a profile of which kinds
/// dominate.
#[derive(Debug, Default)]
pub struct MistakesComponent {
    selected: usize,
    offset: usize,
    kind: Option<MistakeKind>,
    pending_delete: Option<i64>,
}

fn kind_color(k: MistakeKind, t: &Theme) -> Color {
    match k {
        MistakeKind::Conceptual => t.bad,
        MistakeKind::Calculation => t.warn,
        MistakeKind::Silly => t.subjects[2],
        MistakeKind::Formula => t.accent,
        MistakeKind::Time => t.subjects[1],
    }
}

impl MistakesComponent {
    fn visible<'a>(&self, all: &'a [Mistake]) -> Vec<&'a Mistake> {
        all.iter()
            .filter(|m| self.kind.is_none_or(|k| m.kind == k))
            .collect()
    }
}

impl Component for MistakesComponent {
    fn handle_key(&mut self, key: KeyEvent, ctx: &AppContext) -> Option<Action> {
        let list = self.visible(&ctx.data.mistakes);
        let pending = self.pending_delete.take();
        if super::step(&mut self.selected, list.len(), &key) {
            return None;
        }
        match key.code {
            KeyCode::Char('a') => {
                let kind = self.kind.unwrap_or(MistakeKind::Conceptual).as_str();
                return Some(Action::Prompt(format!("mistake {kind} ")));
            }
            KeyCode::Char('f') => {
                self.kind = match self.kind {
                    None => Some(MistakeKind::ALL[0]),
                    Some(k) => MistakeKind::ALL
                        .iter()
                        .position(|x| *x == k)
                        .and_then(|i| MistakeKind::ALL.get(i + 1).copied()),
                };
                self.selected = 0;
                return None;
            }
            _ => {}
        }
        let m = list.get(self.selected)?;
        match key.code {
            KeyCode::Char('x') => {
                if pending == Some(m.id) {
                    return Some(Action::DeleteMistake(m.id));
                }
                self.pending_delete = Some(m.id);
                Some(Action::Toast(
                    ToastKind::Info,
                    "Press x again to delete".into(),
                ))
            }
            KeyCode::Char('s') => m
                .node_key
                .clone()
                .map(|key| Action::Time { key, resume: false }),
            _ => None,
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let d = ctx.data;
        let area = ui::pad(area, 1, 0);
        let [head, _, profile, _, body] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(MistakeKind::ALL.len() as u16),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(area);
        Paragraph::new(Line::from(vec![
            Span::styled("Mistake notebook", bold(t.text)),
            Span::styled(format!("   {} logged", d.mistakes.len()), t.dim()),
            Span::styled(
                match self.kind {
                    Some(k) => format!("   showing {}", k.as_str()),
                    None => String::new(),
                },
                Style::new().fg(t.warn),
            ),
        ]))
        .render(head, buf);

        // Profile: counts by kind.
        let mut counts: HashMap<MistakeKind, usize> = HashMap::new();
        for m in &d.mistakes {
            *counts.entry(m.kind).or_default() += 1;
        }
        let max = counts.values().copied().max().unwrap_or(0).max(1);
        let lines: Vec<Line> = MistakeKind::ALL
            .iter()
            .map(|k| {
                let n = counts.get(k).copied().unwrap_or(0);
                let mut spans = vec![Span::styled(
                    format!("{:<12}", k.as_str()),
                    if self.kind == Some(*k) {
                        bold(kind_color(*k, t))
                    } else {
                        t.dim()
                    },
                )];
                spans.extend(ui::bar(
                    30,
                    n as f64 / max as f64,
                    kind_color(*k, t),
                    t.surface_alt,
                ));
                spans.push(Span::styled(format!(" {n}"), t.base()));
                Line::from(spans)
            })
            .collect();
        Paragraph::new(lines).render(profile, buf);

        let list = self.visible(&d.mistakes);
        if list.is_empty() {
            Paragraph::new(vec![
                Line::styled(
                    "Nothing here yet. Press a, or m on a chapter or mock:",
                    t.dim(),
                ),
                Line::default(),
                Line::styled(
                    "  :mistake silly dropped a minus sign ch:phy/kinematics",
                    t.base(),
                ),
                Line::styled(
                    "  :mistake conceptual confused emf and potential difference mock:3",
                    t.base(),
                ),
            ])
            .render(body, buf);
            return;
        }
        self.selected = self.selected.min(list.len() - 1);
        let [rows, _, detail] = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(2),
            Constraint::Length(if body.width >= 100 { 44 } else { 0 }),
        ])
        .areas(body);
        let height = rows.height as usize;
        ui::scroll(&mut self.offset, self.selected, height);
        for (i, m) in list.iter().enumerate().skip(self.offset).take(height) {
            let y = rows.y + (i - self.offset) as u16;
            if i == self.selected {
                ui::highlight_row(buf, rows, y, t);
            }
            let chapter = m
                .node_key
                .as_deref()
                .map(|k| d.node_name(k))
                .unwrap_or_default();
            let w = rows.width as usize;
            let spans = vec![
                Span::styled(format!("{}  ", fmt_day(m.day)), t.dim()),
                Span::styled(
                    format!("{:<12}", m.kind.as_str()),
                    Style::new().fg(kind_color(m.kind, t)),
                ),
                Span::styled(ui::fit(&chapter, 22), t.dim()),
                Span::raw("  "),
                Span::styled(
                    ui::truncate(&m.text, w.saturating_sub(12 + 12 + 24 + 3)),
                    t.base(),
                ),
            ];
            Paragraph::new(Line::from(spans)).render(
                Rect::new(rows.x + 1, y, rows.width.saturating_sub(1), 1),
                buf,
            );
        }
        if detail.width > 0
            && let Some(m) = list.get(self.selected)
        {
            let inner = ui::panel(buf, detail, t, Some(kind_color(m.kind, t)));
            let mut lines = vec![
                Line::styled(m.kind.as_str().to_string(), bold(kind_color(m.kind, t))),
                Line::styled(fmt_day(m.day), t.dim()),
                Line::default(),
            ];
            if let Some(k) = &m.node_key {
                lines.push(Line::from(vec![
                    Span::styled("chapter  ", t.dim()),
                    Span::styled(d.node_name(k), t.base()),
                ]));
            }
            if let Some(id) = m.mock_id
                && let Some(mock) = d.mocks.iter().find(|x| x.id == id)
            {
                lines.push(Line::from(vec![
                    Span::styled("mock     ", t.dim()),
                    Span::styled(mock.name.clone(), t.base()),
                ]));
            }
            lines.push(Line::default());
            lines.push(Line::styled(m.text.clone(), t.base()));
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .render(inner, buf);
        }
    }

    fn hints(&self, _ctx: &AppContext) -> String {
        "a add  f filter by kind  s time chapter  x delete".into()
    }
}
