use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

use crate::clock::fmt_secs;

use super::AppContext;

/// Bottom row: a coloured mode pill, the active screen's hints, and on the right today's tracked
/// time and the exam countdown.
pub fn render(area: Rect, buf: &mut Buffer, ctx: &AppContext, mode_label: &str, hints: &str) {
    let t = ctx.theme;
    let d = ctx.data;
    buf.set_style(area, Style::new().bg(t.surface));
    let mut right = Vec::new();
    if d.time.has_report() {
        right.push(Span::styled(
            format!("{} today", fmt_secs(d.time.day(d.today))),
            t.dim(),
        ));
    }
    if let Some(days) = d.days_left() {
        if !right.is_empty() {
            right.push(Span::styled("  ·  ", t.dim()));
        }
        let color = if days <= 30 { t.warn } else { t.accent };
        right.push(Span::styled(format!("D-{days}"), Style::new().fg(color)));
    }
    right.push(Span::raw(" "));
    let right_w: usize = right.iter().map(|s| s.content.chars().count()).sum();
    let [left_area, right_area] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(right_w as u16)]).areas(area);
    Paragraph::new(Line::from(vec![
        Span::styled(
            format!(" {} ", mode_label.to_uppercase()),
            Style::new()
                .bg(t.accent)
                .fg(t.surface)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(hints.to_string(), t.dim()),
    ]))
    .render(left_area, buf);
    Paragraph::new(Line::from(right)).render(right_area, buf);
}
