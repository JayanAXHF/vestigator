//! Small drawing helpers shared by every screen, ported from etudier. The visual language: no
//! borders; panels are background fills, selection and subject identity are a one-column `▌`
//! stripe, progress is a thin `━` bar, and activity is a `■` heatmap.

use ratatui::buffer::Buffer;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Widget};
use time::{Date, Duration};

use crate::theme::Theme;

pub fn fill(buf: &mut Buffer, area: Rect, bg: Color) {
    buf.set_style(area, Style::new().bg(bg));
}

/// A one-column accent stripe down the left edge of `area`.
pub fn stripe(buf: &mut Buffer, area: Rect, color: Color) {
    for y in area.top()..area.bottom() {
        if let Some(cell) = buf.cell_mut((area.x, y)) {
            cell.set_symbol("▌").set_fg(color);
        }
    }
}

pub fn pad(area: Rect, h: u16, v: u16) -> Rect {
    area.inner(Margin::new(h.min(area.width / 2), v.min(area.height / 2)))
}

/// A thin progress bar: filled `━` in `color`, the rest a faint `─`.
pub fn bar(width: usize, frac: f64, color: Color, empty: Color) -> Vec<Span<'static>> {
    let frac = if frac.is_finite() {
        frac.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let filled = (frac * width as f64).round() as usize;
    let mut spans = vec![Span::styled("━".repeat(filled), Style::new().fg(color))];
    if filled < width {
        spans.push(Span::styled(
            "─".repeat(width - filled),
            Style::new().fg(empty),
        ));
    }
    spans
}

pub fn truncate(s: &str, width: usize) -> String {
    if s.chars().count() <= width {
        return s.to_string();
    }
    let mut out: String = s.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// `s` truncated or right-padded to exactly `width` columns.
pub fn fit(s: &str, width: usize) -> String {
    let t = truncate(s, width);
    let n = t.chars().count();
    format!("{t}{}", " ".repeat(width.saturating_sub(n)))
}

pub fn bold(color: Color) -> Style {
    Style::new().fg(color).add_modifier(Modifier::BOLD)
}

/// A dim section label, e.g. `TODAY`.
pub fn label(text: &str, theme: &Theme) -> Line<'static> {
    Line::styled(
        text.to_uppercase(),
        Style::new().fg(theme.muted).add_modifier(Modifier::BOLD),
    )
}

/// A raised panel: fill plus a coloured stripe; returns the padded inner area.
pub fn panel(buf: &mut Buffer, area: Rect, theme: &Theme, accent: Option<Color>) -> Rect {
    fill(buf, area, theme.surface);
    if let Some(c) = accent {
        stripe(buf, area, c);
    }
    pad(area, 2, 1)
}

/// A popup panel `width` × `height` (both clamped) centred in `area`, over a blanked margin
/// that sets it off from the screen underneath; returns the padded inner area.
pub fn popup(buf: &mut Buffer, area: Rect, theme: &Theme, width: u16, height: usize) -> Rect {
    let w = area.width.saturating_sub(4).min(width);
    let h = (height.min(u16::MAX as usize) as u16).min(area.height);
    let rect = Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    );
    let outer = rect.outer(Margin::new(2, 1)).intersection(area);
    Clear.render(outer, buf);
    buf.set_style(outer, Style::new().bg(theme.background).fg(theme.text));
    panel(buf, rect, theme, Some(theme.accent))
}

/// Bucket `value` against `max` into heat levels 0..=4 (0 only for zero).
pub fn level(value: i64, max: i64) -> u8 {
    if value <= 0 || max <= 0 {
        return 0;
    }
    let f = value as f64 / max as f64;
    match f {
        f if f >= 1.0 => 4,
        f if f >= 0.66 => 3,
        f if f >= 0.33 => 2,
        _ => 1,
    }
}

/// GitHub-style grid: one row per weekday (Mon at the top), one column per week, the last
/// column holding `end`. Each cell is `■ `; days after `end` are blank.
pub fn heatmap(
    buf: &mut Buffer,
    area: Rect,
    theme: &Theme,
    end: Date,
    level_of: impl Fn(Date) -> u8,
) {
    let label_w = 4u16;
    let weeks = ((area.width.saturating_sub(label_w)) / 2).max(1) as i64;
    let last_monday = crate::clock::week_start(end);
    let first_monday = last_monday - Duration::weeks(weeks - 1);
    let names = ["Mon", "", "Wed", "", "Fri", "", "Sun"];
    let mut lines = Vec::new();
    for (row, name) in names.iter().enumerate().take(area.height as usize) {
        let mut spans = vec![Span::styled(format!("{name:<4}"), theme.dim())];
        for w in 0..weeks {
            let d = first_monday + Duration::days(w * 7 + row as i64);
            if d > end {
                spans.push(Span::raw("  "));
            } else {
                let style = Style::new().fg(theme.heat(level_of(d)));
                let cell = if d == end { "◆ " } else { "■ " };
                spans.push(Span::styled(cell, style));
            }
        }
        lines.push(Line::from(spans));
    }
    Paragraph::new(lines).render(area, buf);
}

/// One-line bars, `▁` to `█`, scaled to the largest value.
pub fn sparkline(values: &[i64], color: Color) -> Span<'static> {
    const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let max = values.iter().copied().max().unwrap_or(0).max(1);
    let s: String = values
        .iter()
        .map(|&v| {
            if v <= 0 {
                ' '
            } else {
                BLOCKS[((v as f64 / max as f64) * 7.0).round() as usize]
            }
        })
        .flat_map(|c| [c, ' '])
        .collect();
    Span::styled(s, Style::new().fg(color))
}

/// A small stat tile: big value, dim caption.
pub fn tile(buf: &mut Buffer, area: Rect, theme: &Theme, value: &str, caption: &str, color: Color) {
    fill(buf, area, theme.surface);
    stripe(buf, area, color);
    let inner = pad(area, 2, 0);
    let mut lines = vec![];
    if inner.height >= 3 {
        lines.push(Line::default());
    }
    lines.push(Line::styled(value.to_string(), bold(color)));
    lines.push(Line::styled(caption.to_string(), theme.dim()));
    Paragraph::new(lines).render(inner, buf);
}

/// Scrolls `offset` so that `selected` is visible in a list `height` rows tall.
pub fn scroll(offset: &mut usize, selected: usize, height: usize) {
    if height == 0 {
        return;
    }
    if selected < *offset {
        *offset = selected;
    } else if selected >= *offset + height {
        *offset = selected + 1 - height;
    }
}

/// Paints a full-width selection background on row `y` of `area`.
pub fn highlight_row(buf: &mut Buffer, area: Rect, y: u16, theme: &Theme) {
    let row = Rect::new(area.x, y, area.width, 1);
    fill(buf, row, theme.surface_alt);
    stripe(buf, row, theme.accent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels() {
        assert_eq!(level(0, 50), 0);
        assert_eq!(level(10, 50), 1);
        assert_eq!(level(20, 50), 2);
        assert_eq!(level(40, 50), 3);
        assert_eq!(level(60, 50), 4);
    }

    #[test]
    fn fit_and_scroll() {
        assert_eq!(fit("abcdef", 4), "abc…");
        assert_eq!(fit("ab", 4), "ab  ");
        let mut off = 0;
        scroll(&mut off, 12, 5);
        assert_eq!(off, 8);
        scroll(&mut off, 3, 5);
        assert_eq!(off, 3);
    }
}
