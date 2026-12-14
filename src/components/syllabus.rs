use std::collections::HashSet;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget, Wrap};

use crate::action::{Action, ToastKind};
use crate::clock::fmt_secs;
use crate::syllabus::{Kind, Node, Priority, Status, Track, Tree};
use crate::theme::Theme;

use super::ui::{self, bold};
use super::{AppContext, Component};

/// The syllabus tree: Subject › Unit › Chapter › Topic, with per-chapter priority, three progress
/// tracks, tracked time, and a detail pane. Units and subjects start expanded; chapters start
/// collapsed (their topics hidden).
#[derive(Debug, Default)]
pub struct SyllabusComponent {
    selected: usize,
    selected_id: Option<i64>,
    offset: usize,
    collapsed: HashSet<i64>,
    expanded: HashSet<i64>,
    filter: Option<String>,
    pending_delete: Option<i64>,
}

/// A parsed filter query: `pri:a`, `status:doing`, `todo`, and free words.
#[derive(Debug, Default, PartialEq)]
struct Filter {
    priorities: Vec<Priority>,
    statuses: Vec<Status>,
    words: Vec<String>,
}

impl Filter {
    fn parse(q: &str) -> Self {
        let mut f = Self::default();
        for tok in q.split_whitespace() {
            let tok = tok.to_lowercase();
            if let Some(p) = tok.strip_prefix("pri:").or_else(|| tok.strip_prefix("p:")) {
                f.priorities
                    .extend(p.chars().filter_map(|c| Priority::parse(&c.to_string())));
            } else if let Some(s) = tok
                .strip_prefix("status:")
                .or_else(|| tok.strip_prefix("s:"))
            {
                f.statuses.extend(s.split('|').filter_map(Status::parse));
            } else {
                f.words.push(tok);
            }
        }
        f
    }

    fn matches(&self, tree: &Tree, n: &Node) -> bool {
        if !self.priorities.is_empty() && !n.priority.is_some_and(|p| self.priorities.contains(&p))
        {
            return false;
        }
        if !self.statuses.is_empty() && !self.statuses.contains(&n.status()) {
            return false;
        }
        let hay = format!("{} {}", tree.path_names(n.id).join(" "), n.key).to_lowercase();
        self.words.iter().all(|w| hay.contains(w.as_str()))
    }
}

#[derive(Debug, Clone, Copy)]
struct Row {
    id: i64,
    depth: u16,
}

impl SyllabusComponent {
    pub fn set_filter(&mut self, q: Option<String>) {
        self.filter = q.filter(|q| !q.trim().is_empty());
        self.selected = 0;
        self.selected_id = None;
    }

    pub fn filter(&self) -> Option<&str> {
        self.filter.as_deref()
    }

    pub fn select_id(&mut self, id: i64) {
        self.selected_id = Some(id);
    }

    fn rows(&self, tree: &Tree) -> Vec<Row> {
        let filter = self.filter.as_deref().map(Filter::parse);
        // With a filter, show matching chapters plus their ancestors; everything is expanded.
        let keep: Option<HashSet<i64>> = filter.as_ref().map(|f| {
            let mut keep = HashSet::new();
            for c in tree.all_chapters().filter(|c| f.matches(tree, c)) {
                let mut cur = Some(c);
                while let Some(n) = cur {
                    keep.insert(n.id);
                    cur = n.parent.and_then(|p| tree.get(p));
                }
            }
            keep
        });
        let mut rows = Vec::new();
        let mut stack: Vec<(i64, u16)> = tree.subjects().map(|n| (n.id, 0)).collect();
        stack.reverse();
        while let Some((id, depth)) = stack.pop() {
            let Some(n) = tree.get(id) else { continue };
            if let Some(keep) = &keep
                && n.kind != Kind::Topic
                && !keep.contains(&id)
            {
                continue;
            }
            rows.push(Row { id, depth });
            if self.is_open(n) {
                let kids: Vec<_> = tree.children(Some(id)).map(|c| (c.id, depth + 1)).collect();
                stack.extend(kids.into_iter().rev());
            }
        }
        rows
    }

    fn is_open(&self, n: &Node) -> bool {
        match n.kind {
            Kind::Chapter => self.expanded.contains(&n.id),
            Kind::Topic => false,
            _ => self.filter.is_some() || !self.collapsed.contains(&n.id),
        }
    }

    fn toggle(&mut self, n: &Node, open: Option<bool>) {
        let set = if n.kind == Kind::Chapter {
            &mut self.expanded
        } else {
            &mut self.collapsed
        };
        // For chapters membership means open; for the rest it means closed.
        let member = set.contains(&n.id);
        let currently_open = if n.kind == Kind::Chapter {
            member
        } else {
            !member
        };
        let want = open.unwrap_or(!currently_open);
        if want == currently_open {
            return;
        }
        if member {
            set.remove(&n.id);
        } else {
            set.insert(n.id);
        }
    }

    /// Resolves the selection against the current rows (it is kept by id across reloads).
    fn sync(&mut self, rows: &[Row]) {
        if let Some(id) = self.selected_id
            && let Some(i) = rows.iter().position(|r| r.id == id)
        {
            self.selected = i;
        }
        self.selected = self.selected.min(rows.len().saturating_sub(1));
        self.selected_id = rows.get(self.selected).map(|r| r.id);
    }

    pub fn selected<'a>(&mut self, tree: &'a Tree) -> Option<&'a Node> {
        let rows = self.rows(tree);
        self.sync(&rows);
        self.selected_id.and_then(|id| tree.get(id))
    }

    fn move_to(&mut self, rows: &[Row], i: usize) {
        self.selected = i.min(rows.len().saturating_sub(1));
        self.selected_id = rows.get(self.selected).map(|r| r.id);
    }
}

fn priority_color(p: Option<Priority>, t: &Theme) -> Color {
    match p {
        Some(Priority::A) => t.bad,
        Some(Priority::B) => t.warn,
        Some(Priority::C) => t.accent,
        Some(Priority::D) | None => t.muted,
    }
}

fn status_color(s: Status, t: &Theme) -> Color {
    match s {
        Status::Todo => t.muted,
        Status::Doing => t.warn,
        Status::Done => t.accent,
        Status::Mastered => t.good,
    }
}

impl Component for SyllabusComponent {
    fn handle_key(&mut self, key: KeyEvent, ctx: &AppContext) -> Option<Action> {
        let tree = &ctx.data.tree;
        let rows = self.rows(tree);
        self.sync(&rows);
        let node = self.selected_id.and_then(|id| tree.get(id)).cloned();
        let pending = self.pending_delete.take();

        let mut sel = self.selected;
        if super::step(&mut sel, rows.len(), &key) {
            self.move_to(&rows, sel);
            return None;
        }
        let prompt = |s: String| Some(Action::Prompt(s));
        match key.code {
            KeyCode::Char('/') => {
                return prompt(format!(
                    "filter {}",
                    self.filter.clone().unwrap_or_default()
                ));
            }
            KeyCode::Char('c') if self.filter.is_some() => {
                self.set_filter(None);
                return None;
            }
            KeyCode::Char('A') => return prompt("subject ".into()),
            KeyCode::Char('z') => {
                self.expanded.clear();
                self.collapsed = tree
                    .nodes
                    .iter()
                    .filter(|n| n.kind == Kind::Unit)
                    .map(|n| n.id)
                    .collect();
                // Keep the selection on a visible row: climb to its subject or unit.
                if let Some(n) = &node
                    && matches!(n.kind, Kind::Chapter | Kind::Topic)
                    && let Some(u) = tree.ancestor_of_kind(n.id, Kind::Unit)
                {
                    self.selected_id = Some(u.id);
                }
                return None;
            }
            KeyCode::Char('Z') => {
                self.collapsed.clear();
                return None;
            }
            _ => {}
        }
        let Some(node) = node else {
            return match key.code {
                KeyCode::Char('a') => prompt("subject ".into()),
                _ => None,
            };
        };
        let chapter_like = matches!(node.kind, Kind::Chapter | Kind::Topic);
        match key.code {
            KeyCode::Enter => self.toggle(&node, None),
            KeyCode::Char('l') | KeyCode::Right => {
                if self.is_open(&node) || node.kind == Kind::Topic {
                    if let Some(i) = rows.iter().position(|r| r.id == node.id) {
                        self.move_to(&rows, i + 1);
                    }
                } else {
                    self.toggle(&node, Some(true));
                }
            }
            KeyCode::Char('h') | KeyCode::Left => {
                if self.is_open(&node) && node.kind != Kind::Topic {
                    self.toggle(&node, Some(false));
                } else if let Some(p) = node.parent {
                    self.selected_id = Some(p);
                    if let Some(parent) = tree.get(p) {
                        self.toggle(parent, Some(false));
                    }
                }
            }
            KeyCode::Char(c @ ('1' | '2' | '3')) if node.kind == Kind::Chapter => {
                return Some(Action::CycleTrack {
                    node: node.id,
                    track: (c as u8 - b'1') as usize,
                    back: false,
                });
            }
            KeyCode::Char(c @ ('!' | '@' | '#')) if node.kind == Kind::Chapter => {
                let track = match c {
                    '!' => 0,
                    '@' => 1,
                    _ => 2,
                };
                return Some(Action::CycleTrack {
                    node: node.id,
                    track,
                    back: true,
                });
            }
            KeyCode::Char(' ') if node.kind == Kind::Topic => {
                return Some(Action::CycleTrack {
                    node: node.id,
                    track: 0,
                    back: false,
                });
            }
            KeyCode::Char(' ') => self.toggle(&node, None),
            KeyCode::Char('p') if node.kind == Kind::Chapter => {
                return Some(Action::CyclePriority(node.id));
            }
            KeyCode::Char('s') => {
                return Some(Action::Time {
                    key: node.key.clone(),
                    resume: false,
                });
            }
            KeyCode::Char('S') => {
                return Some(Action::Time {
                    key: node.key.clone(),
                    resume: true,
                });
            }
            KeyCode::Char('r') if chapter_like => return Some(Action::AddRevision(node.id)),
            KeyCode::Char('m') if chapter_like => {
                return prompt(format!("mistake conceptual ch:{} ", node.key));
            }
            KeyCode::Char('t') => return prompt(format!("task ch:{} {} ", node.key, node.name)),
            // On a topic this adds a sibling topic; App resolves the parent.
            KeyCode::Char('a') => return prompt("add ".into()),
            KeyCode::Char('e') => return prompt(format!("rename {}", node.name)),
            KeyCode::Char('n') => {
                return prompt(format!("note {}", node.notes.clone().unwrap_or_default()));
            }
            KeyCode::Char('o') => return prompt("res link ".into()),
            KeyCode::Char('J') => {
                return Some(Action::MoveNode {
                    node: node.id,
                    delta: 1,
                });
            }
            KeyCode::Char('K') => {
                return Some(Action::MoveNode {
                    node: node.id,
                    delta: -1,
                });
            }
            KeyCode::Char('x') => {
                if pending == Some(node.id) {
                    return Some(Action::DeleteNode(node.id));
                }
                self.pending_delete = Some(node.id);
                let below = tree.descendants(node.id).len() - 1;
                let extra = if below > 0 {
                    format!(" and {below} below it")
                } else {
                    String::new()
                };
                return Some(Action::Toast(
                    ToastKind::Info,
                    format!("Press x again to delete {}{extra}", node.name),
                ));
            }
            _ => {}
        }
        None
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let d = ctx.data;
        let tree = &d.tree;
        let area = ui::pad(area, 1, 0);

        let Some(exam) = &d.exam else {
            render_empty(area, buf, t);
            return;
        };

        let [head, _, body] = Layout::vertical([
            Constraint::Length(2),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(area);

        // Header: exam, overall progress, filter.
        let (done, total) = tree.chapter_counts(None);
        let overall = tree.overall_completion();
        let mut line = vec![
            Span::styled(exam.name.clone(), bold(t.text)),
            Span::styled(format!("   {done}/{total} chapters done   "), t.dim()),
        ];
        line.extend(ui::bar(24, overall, t.accent, t.surface_alt));
        line.push(Span::styled(format!(" {:.0}%", overall * 100.0), t.base()));
        let mut lines = vec![Line::from(line)];
        lines.push(match &self.filter {
            Some(f) => Line::from(vec![
                Span::styled("filter ", t.dim()),
                Span::styled(f.clone(), Style::new().fg(t.warn)),
                Span::styled("   c clears", t.dim()),
            ]),
            None => Line::styled(
                "L lectures · P practice · R revision    ○ to do  ◔ doing  ◑ done  ● mastered",
                t.dim(),
            ),
        });
        Paragraph::new(lines).render(head, buf);

        let show_detail = body.width >= 100;
        let [list_area, _, detail_area] = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(if show_detail { 2 } else { 0 }),
            Constraint::Length(if show_detail { 46 } else { 0 }),
        ])
        .areas(body);

        let rows = self.rows(tree);
        self.sync(&rows);
        if rows.is_empty() {
            let msg = if self.filter.is_some() {
                "Nothing matches the filter."
            } else {
                "This exam has no subjects yet. Press a to add one, or :exam merge <preset>."
            };
            Paragraph::new(Line::styled(msg, t.dim())).render(list_area, buf);
            return;
        }
        let height = list_area.height as usize;
        ui::scroll(&mut self.offset, self.selected, height);
        let w = list_area.width as usize;
        for (i, row) in rows.iter().enumerate().skip(self.offset).take(height) {
            let y = list_area.y + (i - self.offset) as u16;
            let Some(n) = tree.get(row.id) else { continue };
            let selected = i == self.selected;
            if selected {
                ui::highlight_row(buf, list_area, y, t);
            }
            let line = self.row_line(n, row.depth, w, ctx);
            Paragraph::new(line).render(Rect::new(list_area.x + 1, y, list_area.width - 1, 1), buf);
            if n.kind == Kind::Subject && !selected {
                ui::stripe(
                    buf,
                    Rect::new(list_area.x, y, 1, 1),
                    t.subject(tree.subject_index(n.id)),
                );
            }
        }

        if show_detail && let Some(id) = self.selected_id {
            render_detail(detail_area, buf, ctx, id);
        }
    }

    fn hints(&self, ctx: &AppContext) -> String {
        if ctx.data.exam.is_none() {
            return ":exam new <preset> <name> [date]   :presets".into();
        }
        "1/2/3 tracks  p priority  s time  S resume  r revise  t task  m mistake  a add  e rename  x del  / filter".into()
    }
}

impl SyllabusComponent {
    fn row_line(&self, n: &Node, depth: u16, width: usize, ctx: &AppContext) -> Line<'static> {
        let t = ctx.theme;
        let d = ctx.data;
        let tree = &d.tree;
        let indent = "  ".repeat(depth as usize);
        let has_kids = tree.children(Some(n.id)).next().is_some();
        let marker = if !has_kids {
            "  "
        } else if self.is_open(n) {
            "▾ "
        } else {
            "▸ "
        };
        let secs = if d.time.has_report() {
            d.time.node_total(tree, n.id)
        } else {
            d.summaries.get(&n.key).map_or(0, |s| s.secs)
        };
        let time = if secs > 0 {
            fmt_secs(secs)
        } else {
            String::new()
        };

        // Right-hand columns differ per kind; build them first to know the name width.
        let mut right: Vec<Span<'static>> = Vec::new();
        match n.kind {
            Kind::Subject | Kind::Unit => {
                let (done, total) = tree.chapter_counts(Some(n.id));
                let frac = tree.completion(n.id);
                let color = if n.kind == Kind::Subject {
                    t.subject(tree.subject_index(n.id))
                } else {
                    t.muted
                };
                right.push(Span::styled(format!("{done:>3}/{total:<3} "), t.dim()));
                right.extend(ui::bar(12, frac, color, t.surface_alt));
                right.push(Span::styled(format!(" {:>3.0}%", frac * 100.0), t.dim()));
            }
            Kind::Chapter => {
                for (i, track) in Track::ALL.iter().enumerate() {
                    let s = n.tracks[i];
                    right.push(Span::styled(track.short().to_string(), t.dim()));
                    right.push(Span::styled(
                        format!("{} ", s.pip()),
                        Style::new().fg(status_color(s, t)),
                    ));
                }
                let frac = tree.completion(n.id);
                right.extend(ui::bar(8, frac, status_color(n.status(), t), t.surface_alt));
                right.push(Span::styled(format!(" {:>3.0}%", frac * 100.0), t.dim()));
            }
            Kind::Topic => {
                right.push(Span::styled(
                    n.tracks[0].label().to_string(),
                    Style::new().fg(status_color(n.tracks[0], t)),
                ));
            }
        }
        right.insert(
            0,
            Span::styled(format!("{time:>8}  "), Style::new().fg(t.accent)),
        );
        let right_w: usize = right.iter().map(|s| s.content.chars().count()).sum();

        let mut left: Vec<Span<'static>> = vec![Span::raw(indent), Span::styled(marker, t.dim())];
        match n.kind {
            Kind::Chapter => {
                let (letter, color) = match n.priority {
                    Some(p) => (p.letter().to_string(), priority_color(Some(p), t)),
                    None => ("·".into(), t.muted),
                };
                left.push(Span::styled(format!("{letter} "), bold(color)));
            }
            Kind::Topic => {
                left.push(Span::styled(
                    format!("{} ", n.tracks[0].pip()),
                    Style::new().fg(status_color(n.tracks[0], t)),
                ));
            }
            _ => {}
        }
        let used: usize = left.iter().map(|s| s.content.chars().count()).sum();
        let name_w = width.saturating_sub(used + right_w + 3);
        let name_style = match n.kind {
            Kind::Subject => bold(t.subject(tree.subject_index(n.id))),
            Kind::Unit => Style::new().fg(t.muted).add_modifier(Modifier::BOLD),
            Kind::Chapter if n.status() == Status::Mastered => Style::new().fg(t.good),
            Kind::Topic => t.dim(),
            Kind::Chapter => t.base(),
        };
        left.push(Span::styled(ui::fit(&n.name, name_w), name_style));
        left.push(Span::raw(" "));
        left.extend(right);
        Line::from(left)
    }
}

fn render_empty(area: Rect, buf: &mut Buffer, t: &Theme) {
    let presets = crate::syllabus::builtin().0;
    let mut lines = vec![
        Line::styled("No exam yet", bold(t.text)),
        Line::default(),
        Line::styled("Create one from a preset, or start a blank one:", t.dim()),
        Line::default(),
    ];
    for p in &presets {
        lines.push(Line::from(vec![
            Span::styled(
                format!("  :exam new {} \"{}\" <YYYY-MM-DD>", p.id, p.name),
                t.base(),
            ),
            Span::styled(format!("   {} chapters", p.chapter_count()), t.dim()),
        ]));
    }
    lines.push(Line::styled(
        "  :exam new custom \"My exam\" 2027-03-01",
        t.base(),
    ));
    let inner = ui::pad(area, 2, 1);
    Paragraph::new(lines).render(inner, buf);
}

fn render_detail(area: Rect, buf: &mut Buffer, ctx: &AppContext, id: i64) {
    let t = ctx.theme;
    let d = ctx.data;
    let tree = &d.tree;
    let Some(n) = tree.get(id) else { return };
    let color = t.subject(tree.subject_index(id));
    let inner = ui::panel(buf, area, t, Some(color));
    let mut lines = Vec::new();

    let path = tree.path_names(id);
    if path.len() > 1 {
        lines.push(Line::styled(
            path[..path.len() - 1].join(" › "),
            Style::new().fg(color),
        ));
    }
    lines.push(Line::styled(n.name.clone(), bold(t.text)));
    lines.push(Line::styled(n.key.clone(), t.dim()));
    lines.push(Line::default());

    match n.kind {
        Kind::Chapter => {
            if let Some(p) = n.priority {
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("Priority {}", p.letter()),
                        bold(priority_color(Some(p), t)),
                    ),
                    Span::styled(format!("  {}", p.meaning()), t.dim()),
                ]));
            }
            lines.push(Line::from(vec![
                Span::styled("Status   ", t.dim()),
                Span::styled(
                    n.status().label(),
                    Style::new().fg(status_color(n.status(), t)),
                ),
            ]));
            lines.push(Line::default());
            for (i, track) in Track::ALL.iter().enumerate() {
                let s = n.tracks[i];
                let mut spans = vec![Span::styled(
                    format!("{} {:<9}", i + 1, track.label()),
                    t.dim(),
                )];
                spans.extend(ui::bar(12, s.frac(), status_color(s, t), t.surface_alt));
                spans.push(Span::styled(
                    format!("  {}", s.label()),
                    Style::new().fg(status_color(s, t)),
                ));
                lines.push(Line::from(spans));
            }
            let topics: Vec<&Node> = tree.children(Some(id)).collect();
            if !topics.is_empty() {
                let done = topics
                    .iter()
                    .filter(|t| t.tracks[0] >= Status::Done)
                    .count();
                lines.push(Line::default());
                lines.push(Line::styled(
                    format!("Topics   {done}/{} done", topics.len()),
                    t.dim(),
                ));
            }
        }
        Kind::Topic => {
            lines.push(Line::from(vec![
                Span::styled("Status   ", t.dim()),
                Span::styled(
                    n.tracks[0].label(),
                    Style::new().fg(status_color(n.tracks[0], t)),
                ),
                Span::styled("   space cycles", t.dim()),
            ]));
        }
        Kind::Subject | Kind::Unit => {
            let (done, total) = tree.chapter_counts(Some(id));
            let frac = tree.completion(id);
            let mut spans = vec![Span::styled("Progress ", t.dim())];
            spans.extend(ui::bar(16, frac, color, t.surface_alt));
            spans.push(Span::styled(format!(" {:.0}%", frac * 100.0), t.base()));
            lines.push(Line::from(spans));
            lines.push(Line::styled(
                format!("Chapters {done}/{total} done"),
                t.dim(),
            ));
            let chapters = tree.chapters_under(id);
            for p in [Priority::A, Priority::B, Priority::C, Priority::D] {
                let of: Vec<_> = chapters.iter().filter(|c| c.priority == Some(p)).collect();
                if of.is_empty() {
                    continue;
                }
                let done = of.iter().filter(|c| c.status() >= Status::Done).count();
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("  {} ", p.letter()),
                        bold(priority_color(Some(p), t)),
                    ),
                    Span::styled(format!("{done}/{} done", of.len()), t.dim()),
                ]));
            }
        }
    }

    // Time from portside.
    lines.push(Line::default());
    let summary = d.summaries.get(&n.key);
    let secs = if d.time.has_report() {
        Some(d.time.node_total(tree, id))
    } else {
        summary.map(|s| s.secs)
    };
    let mut time = vec![Span::styled("Time     ", t.dim())];
    match secs {
        Some(s) => time.push(Span::styled(fmt_secs(s), bold(t.accent))),
        None => time.push(Span::styled("—", t.dim())),
    }
    if let Some(s) = summary {
        time.push(Span::styled(
            format!(
                "  {} session{}",
                s.count,
                if s.count == 1 { "" } else { "s" }
            ),
            t.dim(),
        ));
    }
    lines.push(Line::from(time));
    if let Some(s) = summary
        && s.resumable.is_some()
    {
        lines.push(Line::styled(
            "         unfinished session: S resumes",
            Style::new().fg(t.warn),
        ));
    }

    if let Some(r) = d.revisions.iter().find(|r| r.node_id == id) {
        lines.push(Line::from(vec![
            Span::styled("Revise   ", t.dim()),
            Span::styled(
                format!(
                    "{} · step {}/{}",
                    crate::clock::fmt_day(r.next_due),
                    r.step + 1,
                    r.method.intervals().len()
                ),
                Style::new().fg(if r.next_due <= d.today {
                    t.warn
                } else {
                    t.text
                }),
            ),
        ]));
    }
    let mistakes = d
        .mistakes
        .iter()
        .filter(|m| m.node_key.as_deref() == Some(n.key.as_str()))
        .count();
    if mistakes > 0 {
        lines.push(Line::from(vec![
            Span::styled("Mistakes ", t.dim()),
            Span::styled(mistakes.to_string(), Style::new().fg(t.bad)),
        ]));
    }

    let resources: Vec<_> = d.resources.iter().filter(|r| r.node_id == id).collect();
    if !resources.is_empty() {
        lines.push(Line::default());
        lines.push(ui::label("resources", t));
        for r in resources {
            let mut spans = vec![
                Span::styled(format!("{:<6}", r.kind), Style::new().fg(t.accent)),
                Span::styled(r.title.clone(), t.base()),
            ];
            if let Some(url) = &r.url {
                spans.push(Span::styled(format!("  {url}"), t.dim()));
            }
            lines.push(Line::from(spans));
        }
    }
    if let Some(notes) = &n.notes {
        lines.push(Line::default());
        lines.push(ui::label("notes", t));
        lines.extend(notes.lines().map(|l| Line::styled(l.to_string(), t.base())));
    }
    Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .render(inner, buf);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_parses_tokens() {
        let f = Filter::parse("pri:ab status:doing|todo optics");
        assert_eq!(f.priorities, vec![Priority::A, Priority::B]);
        assert_eq!(f.statuses, vec![Status::Doing, Status::Todo]);
        assert_eq!(f.words, vec!["optics"]);
    }

    #[test]
    fn rows_respect_collapse_and_filter() {
        let tree = crate::syllabus::tree::tests::sample();
        let mut c = SyllabusComponent::default();
        // Subjects and units open, chapters closed: phy, unit, kin, nlm, chem.
        assert_eq!(c.rows(&tree).len(), 5);
        c.expanded.insert(3);
        assert_eq!(c.rows(&tree).len(), 6);
        c.collapsed.insert(1);
        assert_eq!(c.rows(&tree).len(), 2);
        c.set_filter(Some("nlm".into()));
        let ids: Vec<i64> = c.rows(&tree).iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![1, 2, 4]);
    }
}
