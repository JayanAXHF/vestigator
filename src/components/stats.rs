use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Bar, BarChart, BarGroup, Paragraph, Widget, Wrap};
use time::{Date, Duration};

use crate::action::Action;
use crate::clock::{fmt_secs, weekday_short};
use crate::portside::PortsideError;

use super::ui::{self, bold};
use super::{AppContext, Component};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Range {
    Today,
    #[default]
    Week,
    Month,
    All,
}

impl Range {
    fn label(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Week => "last 7 days",
            Self::Month => "last 30 days",
            Self::All => "all time",
        }
    }

    fn from(self, today: Date) -> Date {
        match self {
            Self::Today => today,
            Self::Week => today - Duration::days(6),
            Self::Month => today - Duration::days(29),
            Self::All => Date::MIN,
        }
    }
}

/// Study-time analytics from portside's per-day report.
#[derive(Debug, Default)]
pub struct StatsComponent {
    range: Range,
}

impl Component for StatsComponent {
    fn handle_key(&mut self, key: KeyEvent, _ctx: &AppContext) -> Option<Action> {
        self.range = match key.code {
            KeyCode::Char('d') => Range::Today,
            KeyCode::Char('w') => Range::Week,
            KeyCode::Char('m') => Range::Month,
            KeyCode::Char('a') => Range::All,
            KeyCode::Char('r') => return Some(Action::Reload),
            _ => return None,
        };
        None
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let d = ctx.data;
        let area = ui::pad(area, 1, 0);
        let time = &d.time;
        if let Some(err) = &time.error {
            let mut lines = vec![
                Line::styled("Study time comes from portside", bold(t.text)),
                Line::default(),
                Line::styled(err.to_string(), Style::new().fg(t.warn)),
                Line::default(),
            ];
            match err {
                PortsideError::NotInstalled => lines.push(Line::styled(
                    "Install it with `cargo install portside-tui`, or point vestigator at it with :portside <path>.",
                    t.dim(),
                )),
                PortsideError::Unsupported => lines.push(Line::styled(
                    "Per-day stats need a portside build with --print-linked-report. Per-chapter totals in the syllabus still work.",
                    t.dim(),
                )),
                PortsideError::Failed(_) => {}
            }
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .render(area, buf);
            return;
        }
        if d.exam.is_none() {
            Paragraph::new(Line::styled("Create an exam first (:exam new).", t.dim()))
                .render(area, buf);
            return;
        }

        let today = d.today;
        let [tiles, _, mid, _, heat] = Layout::vertical([
            Constraint::Length(4),
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(8),
        ])
        .areas(area);

        let week = time.range(today - Duration::days(6), today);
        let studied30 = (0..30)
            .filter(|i| time.day(today - Duration::days(*i)) > 0)
            .count();
        let best = time.by_day.values().copied().max().unwrap_or(0);
        let items = [
            (fmt_secs(time.day(today)), "today".to_string(), t.accent),
            (fmt_secs(week), "last 7 days".to_string(), t.text),
            (fmt_secs(week / 7), "daily average".to_string(), t.text),
            (
                format!("{}d", time.streak(today)),
                "study streak".to_string(),
                t.warn,
            ),
            (
                format!("{:.0}%", studied30 as f64 / 30.0 * 100.0),
                "consistency".to_string(),
                t.good,
            ),
            (fmt_secs(best), "best day".to_string(), t.subjects[2]),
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

        let [bars_area, _, subjects_area] = Layout::horizontal([
            Constraint::Percentage(50),
            Constraint::Length(2),
            Constraint::Fill(1),
        ])
        .areas(mid);

        // Last 14 days, minutes per day.
        let [bl, bc] =
            Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(bars_area);
        Paragraph::new(ui::label("last 14 days", t)).render(bl, buf);
        let bars: Vec<Bar> = (0..14)
            .rev()
            .map(|i| {
                let day = today - Duration::days(i);
                let mins = (time.day(day) / 60) as u64;
                Bar::default()
                    .value(mins)
                    .text_value(bar_text(mins))
                    .label(Line::from(weekday_short(day.weekday())[..2].to_string()))
                    .style(Style::new().fg(if day == today { t.accent } else { t.heat(3) }))
            })
            .collect();
        let bar_w = ((bc.width / 14).saturating_sub(1)).max(1);
        BarChart::default()
            .data(BarGroup::default().bars(&bars))
            .bar_width(bar_w)
            .bar_gap(1)
            .value_style(Style::new().fg(t.text).bg(t.heat(3)))
            .label_style(t.dim())
            .render(bc, buf);

        // Subjects and top chapters for the selected range.
        let from = self.range.from(today);
        let by_subject = time.by_subject(from, today);
        let total: i64 = by_subject.values().sum();
        let mut lines = vec![Line::from(vec![
            Span::styled(
                format!("BY SUBJECT · {}", self.range.label().to_uppercase()),
                bold(t.muted),
            ),
            Span::styled(format!("   {}", fmt_secs(total)), t.base()),
        ])];
        let mut subjects: Vec<(String, usize, i64)> = d
            .tree
            .subjects()
            .enumerate()
            .map(|(i, s)| {
                (
                    s.name.clone(),
                    i,
                    by_subject.get(&s.key).copied().unwrap_or(0),
                )
            })
            .collect();
        let known: Vec<String> = d.tree.subjects().map(|s| s.key.clone()).collect();
        let other: i64 = by_subject
            .iter()
            .filter(|(k, _)| !known.contains(k))
            .map(|(_, v)| v)
            .sum();
        if other > 0 {
            subjects.push(("Tasks & other".into(), usize::MAX, other));
        }
        let max = subjects.iter().map(|s| s.2).max().unwrap_or(0).max(1);
        for (name, idx, secs) in &subjects {
            let color = if *idx == usize::MAX {
                t.muted
            } else {
                t.subject(*idx)
            };
            let mut spans = vec![Span::styled(ui::fit(name, 16), Style::new().fg(color))];
            spans.extend(ui::bar(20, *secs as f64 / max as f64, color, t.surface_alt));
            spans.push(Span::styled(format!(" {:>8}", fmt_secs(*secs)), t.base()));
            if total > 0 {
                spans.push(Span::styled(
                    format!(" {:>3.0}%", *secs as f64 / total as f64 * 100.0),
                    t.dim(),
                ));
            }
            lines.push(Line::from(spans));
        }
        lines.push(Line::default());
        lines.push(ui::label("top chapters", t));
        let mut per_path: std::collections::HashMap<&str, i64> = std::collections::HashMap::new();
        for e in time
            .entries
            .iter()
            .filter(|e| e.day >= from && e.day <= today)
        {
            *per_path.entry(e.path.as_str()).or_insert(0) += e.secs;
        }
        let mut top: Vec<_> = per_path.into_iter().collect();
        top.sort_by_key(|(_, s)| -s);
        for (path, secs) in top.into_iter().take(8) {
            let color = d
                .tree
                .by_key(path)
                .map(|n| t.subject(d.tree.subject_index(n.id)))
                .unwrap_or(t.muted);
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{:>8}  ", fmt_secs(secs)),
                    Style::new().fg(t.accent),
                ),
                Span::styled(d.node_name(path), Style::new().fg(color)),
            ]));
        }
        Paragraph::new(lines).render(subjects_area, buf);

        let [hl, hg] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(heat);
        Paragraph::new(Line::from(vec![
            ui::label("study heatmap", t).spans[0].clone(),
            Span::styled("   ■ <1h  ■ 1–2h  ■ 2–4h  ■ 4h+", t.dim()),
        ]))
        .render(hl, buf);
        ui::heatmap(buf, hg, t, today, |day| hours_level(time.day(day)));
    }

    fn hints(&self, _ctx: &AppContext) -> String {
        "d today  w week  m month  a all time  r refresh".into()
    }
}

/// Three-character bar value: minutes under an hour, else hours with one decimal.
fn bar_text(mins: u64) -> String {
    match mins {
        0 => String::new(),
        m if m < 60 => format!("{m}m"),
        m if m < 600 => format!("{:.1}", m as f64 / 60.0),
        m => format!("{}h", m / 60),
    }
}

/// Heat level for a day's study time: none, under 1h, 1–2h, 2–4h, 4h+.
pub fn hours_level(secs: i64) -> u8 {
    match secs {
        s if s <= 0 => 0,
        s if s < 3600 => 1,
        s if s < 7200 => 2,
        s if s < 14400 => 3,
        _ => 4,
    }
}
