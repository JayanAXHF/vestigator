use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

use crate::action::{Action, ToastKind};
use crate::db::Revision;

use super::ui::{self, bold};
use super::{AppContext, Component};

/// The spaced-revision queue: due chapters first, then upcoming ones.
#[derive(Debug, Default)]
pub struct RevisionComponent {
    selected: usize,
    offset: usize,
    pending_drop: Option<i64>,
}

fn when(r: &Revision, today: time::Date) -> (String, bool) {
    let days = (r.next_due - today).whole_days();
    match days {
        0 => ("today".into(), true),
        d if d < 0 => (format!("{}d late", -d), true),
        1 => ("tomorrow".into(), false),
        d => (format!("in {d}d"), false),
    }
}

impl Component for RevisionComponent {
    fn handle_key(&mut self, key: KeyEvent, ctx: &AppContext) -> Option<Action> {
        let revs = &ctx.data.revisions;
        let pending = self.pending_drop.take();
        if super::step(&mut self.selected, revs.len(), &key) {
            return None;
        }
        let r = revs.get(self.selected)?;
        let node = ctx.data.tree.get(r.node_id)?;
        match key.code {
            KeyCode::Enter | KeyCode::Char(' ') => Some(Action::Review(r.id)),
            KeyCode::Char('s') => Some(Action::Time {
                key: node.key.clone(),
                resume: false,
            }),
            KeyCode::Char('x') => {
                if pending == Some(r.id) {
                    return Some(Action::DropRevision(r.id));
                }
                self.pending_drop = Some(r.id);
                Some(Action::Toast(
                    ToastKind::Info,
                    format!("Press x again to stop revising {}", node.name),
                ))
            }
            _ => None,
        }
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let d = ctx.data;
        let area = ui::pad(area, 1, 0);
        let [head, _, list] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(area);
        let due = d.revisions_due().count();
        Paragraph::new(Line::from(vec![
            Span::styled("Revision", bold(t.text)),
            Span::styled(
                format!("   {due} due   {} scheduled   ", d.revisions.len()),
                t.dim(),
            ),
            Span::styled(
                format!("new chapters use {}", ctx.config.revision_method.label()),
                t.dim(),
            ),
        ]))
        .render(head, buf);

        if d.revisions.is_empty() {
            Paragraph::new(vec![
                Line::styled("Nothing on the revision ladder.", t.dim()),
                Line::default(),
                Line::styled("Press r on a chapter in the syllabus once you have studied it.", t.dim()),
                Line::styled("Ladders: standard 1·3·7·21·30 days, fibonacci 1·2·3·5·8·13, supermemo 1·6·14·30·60.", t.dim()),
                Line::styled("Change the default with :method <name>.", t.dim()),
            ])
            .render(list, buf);
            return;
        }
        self.selected = self.selected.min(d.revisions.len() - 1);
        let height = list.height as usize;
        ui::scroll(&mut self.offset, self.selected, height);
        let w = list.width as usize;
        for (i, r) in d
            .revisions
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(height)
        {
            let y = list.y + (i - self.offset) as u16;
            if i == self.selected {
                ui::highlight_row(buf, list, y, t);
            }
            let Some(n) = d.tree.get(r.node_id) else {
                continue;
            };
            let color = t.subject(d.tree.subject_index(n.id));
            let subject = d
                .tree
                .path_names(n.id)
                .first()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let (when, is_due) = when(r, d.today);
            let steps = r.method.intervals().len();
            let mut ladder = String::new();
            for k in 0..steps {
                ladder.push(if k < r.step { '●' } else { '○' });
            }
            let name_w = w.saturating_sub(16 + 12 + steps + 14 + 4);
            let spans = vec![
                Span::styled(ui::fit(&subject, 14), Style::new().fg(color)),
                Span::raw("  "),
                Span::styled(ui::fit(&n.name, name_w), t.base()),
                Span::styled(
                    format!("{:>10}  ", when),
                    Style::new().fg(if is_due { t.warn } else { t.muted }),
                ),
                Span::styled(ladder, Style::new().fg(t.accent)),
                Span::styled(format!("  {}", r.method.label()), t.dim()),
            ];
            Paragraph::new(Line::from(spans)).render(
                Rect::new(list.x + 1, y, list.width.saturating_sub(1), 1),
                buf,
            );
        }
    }

    fn hints(&self, _ctx: &AppContext) -> String {
        "enter reviewed  s time  x drop   :method standard|fibonacci|supermemo".into()
    }
}
