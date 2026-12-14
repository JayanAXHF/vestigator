use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use time::{Date, Duration};

use crate::action::{Action, ToastKind};
use crate::clock::{self, fmt_day, weekday_short};
use crate::data::{Data, PLAN_AHEAD, PLAN_BACK};
use crate::db::{Task, TaskStatus};
use crate::theme::Theme;

use super::ui::{self, bold};
use super::{AppContext, Component};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum View {
    #[default]
    Agenda,
    Month,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Section(&'static str),
    Day(Date),
    Task { id: i64, depth: u16 },
    Empty,
}

impl Row {
    fn selectable(self) -> bool {
        matches!(self, Row::Day(_) | Row::Task { .. })
    }
}

/// The planner: a week agenda (with overdue and undated sections) and a month calendar.
#[derive(Debug, Default)]
pub struct PlannerComponent {
    view: View,
    /// Monday of the week shown in the agenda.
    week: Option<Date>,
    /// Cursor day in the month view.
    cursor: Option<Date>,
    selected: usize,
    offset: usize,
    pending_delete: Option<i64>,
}

fn status_mark(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Todo | TaskStatus::Skipped => "☐",
        TaskStatus::Doing => "◐",
        TaskStatus::Done => "☑",
    }
}

/// Top-level tasks of `list` each followed by its subtasks.
fn with_subtasks<'a>(tasks: &'a [Task], top: impl Iterator<Item = &'a Task>) -> Vec<(i64, u16)> {
    let mut out = Vec::new();
    for t in top.filter(|t| t.parent.is_none()) {
        out.push((t.id, 0));
        out.extend(
            tasks
                .iter()
                .filter(|s| s.parent == Some(t.id))
                .map(|s| (s.id, 1)),
        );
    }
    out
}

impl PlannerComponent {
    fn week(&self, today: Date) -> Date {
        self.week.unwrap_or_else(|| clock::week_start(today))
    }

    fn cursor(&self, today: Date) -> Date {
        self.cursor.unwrap_or(today)
    }

    fn rows(&self, d: &Data) -> Vec<Row> {
        let mut rows = Vec::new();
        let week = self.week(d.today);
        let this_week = week == clock::week_start(d.today);
        if this_week && !d.overdue.is_empty() {
            rows.push(Row::Section("overdue"));
            for (id, depth) in with_subtasks(&d.overdue, d.overdue.iter()) {
                rows.push(Row::Task { id, depth });
            }
        }
        for i in 0..7 {
            let day = week + Duration::days(i);
            rows.push(Row::Day(day));
            let tasks = with_subtasks(&d.tasks, d.tasks_on(day));
            if tasks.is_empty() {
                rows.push(Row::Empty);
            }
            rows.extend(tasks.into_iter().map(|(id, depth)| Row::Task { id, depth }));
        }
        let someday: Vec<_> = with_subtasks(&d.tasks, d.tasks.iter().filter(|t| t.day.is_none()));
        if !someday.is_empty() {
            rows.push(Row::Section("someday"));
            rows.extend(
                someday
                    .into_iter()
                    .map(|(id, depth)| Row::Task { id, depth }),
            );
        }
        rows
    }

    fn clamp_selection(&mut self, rows: &[Row]) {
        if rows.is_empty() {
            self.selected = 0;
            return;
        }
        self.selected = self.selected.min(rows.len() - 1);
        if !rows[self.selected].selectable() {
            self.step(rows, 1);
        }
    }

    fn step(&mut self, rows: &[Row], delta: isize) {
        let mut i = self.selected as isize;
        loop {
            i += delta;
            if i < 0 || i >= rows.len() as isize {
                return;
            }
            if rows[i as usize].selectable() {
                self.selected = i as usize;
                return;
            }
        }
    }

    /// The task under the cursor in the agenda.
    pub fn selected_task<'a>(&self, d: &'a Data) -> Option<&'a Task> {
        if self.view != View::Agenda {
            return None;
        }
        match self.rows(d).get(self.selected)? {
            Row::Task { id, .. } => d.task(*id),
            _ => None,
        }
    }

    /// The day new tasks go on: the selected row's day (agenda) or the cursor (month).
    fn target_day(&self, d: &Data) -> Option<Date> {
        if self.view == View::Month {
            return Some(self.cursor(d.today));
        }
        let rows = self.rows(d);
        // Walk up from the selection to the nearest day header.
        for row in rows[..=self.selected.min(rows.len().saturating_sub(1))]
            .iter()
            .rev()
        {
            match row {
                Row::Day(day) => return Some(*day),
                Row::Section(_) => return None,
                _ => {}
            }
        }
        Some(d.today)
    }

    fn shift_week(&mut self, today: Date, weeks: i64) {
        let w = self.week(today) + Duration::weeks(weeks);
        let lo = clock::week_start(today - Duration::days(PLAN_BACK));
        let hi = today + Duration::days(PLAN_AHEAD);
        if w >= lo && w <= hi {
            self.week = Some(w);
            self.selected = 0;
        }
    }

    fn move_cursor(&mut self, today: Date, days: i64) {
        let c = self.cursor(today) + Duration::days(days);
        let lo = today - Duration::days(PLAN_BACK);
        let hi = today + Duration::days(PLAN_AHEAD);
        self.cursor = Some(c.clamp(lo, hi));
    }
}

impl Component for PlannerComponent {
    fn handle_key(&mut self, key: KeyEvent, ctx: &AppContext) -> Option<Action> {
        let d = ctx.data;
        let today = d.today;
        let pending = self.pending_delete.take();
        match key.code {
            KeyCode::Char('v') => {
                self.view = match self.view {
                    View::Agenda => {
                        self.cursor = Some(self.target_day(d).unwrap_or(today));
                        View::Month
                    }
                    View::Month => {
                        self.week = Some(clock::week_start(self.cursor(today)));
                        self.selected = 0;
                        View::Agenda
                    }
                };
                return None;
            }
            KeyCode::Char('T') => {
                self.week = None;
                self.cursor = None;
                self.selected = 0;
                return None;
            }
            KeyCode::Char('a') => {
                let due = self.target_day(d).map(|d| format!("due:{} ", fmt_day(d)));
                return Some(Action::Prompt(format!("task {}", due.unwrap_or_default())));
            }
            _ => {}
        }
        if self.view == View::Month {
            match key.code {
                KeyCode::Char('h') | KeyCode::Left => self.move_cursor(today, -1),
                KeyCode::Char('l') | KeyCode::Right => self.move_cursor(today, 1),
                KeyCode::Char('k') | KeyCode::Up => self.move_cursor(today, -7),
                KeyCode::Char('j') | KeyCode::Down => self.move_cursor(today, 7),
                KeyCode::Char('[') => self.move_cursor(today, -28),
                KeyCode::Char(']') => self.move_cursor(today, 28),
                KeyCode::Enter => {
                    self.week = Some(clock::week_start(self.cursor(today)));
                    self.selected = 0;
                    self.view = View::Agenda;
                }
                _ => {}
            }
            return None;
        }

        let rows = self.rows(d);
        self.clamp_selection(&rows);
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.step(&rows, 1),
            KeyCode::Char('k') | KeyCode::Up => self.step(&rows, -1),
            KeyCode::Char('g') => {
                self.selected = 0;
                self.clamp_selection(&rows);
            }
            KeyCode::Char('G') => {
                self.selected = rows.len();
                self.step(&rows, -1);
                if self.selected >= rows.len() {
                    self.selected = rows.len().saturating_sub(1);
                }
            }
            KeyCode::Char('[') | KeyCode::Char('H') => self.shift_week(today, -1),
            KeyCode::Char(']') | KeyCode::Char('L') => self.shift_week(today, 1),
            _ => {}
        }
        let task = self.selected_task(d)?.clone();
        match key.code {
            KeyCode::Char(' ') | KeyCode::Enter => return Some(Action::CycleTask(task.id)),
            KeyCode::Char('b') => return Some(Action::Prompt("sub ".into())),
            KeyCode::Char('e') => return Some(Action::Prompt(format!("rename {}", task.title))),
            KeyCode::Char('>') => {
                return Some(Action::ShiftTask {
                    task: task.id,
                    days: 1,
                });
            }
            KeyCode::Char('<') => {
                return Some(Action::ShiftTask {
                    task: task.id,
                    days: -1,
                });
            }
            KeyCode::Char('s') => {
                let key = task
                    .node_key
                    .clone()
                    .unwrap_or_else(|| format!("task/{}", crate::syllabus::slug(&task.title)));
                return Some(Action::Time { key, resume: false });
            }
            KeyCode::Char('X') if task.series.is_some() => {
                return Some(Action::EndSeries { task: task.id });
            }
            KeyCode::Char('x') => {
                if pending == Some(task.id) {
                    return Some(Action::DeleteTask(task.id));
                }
                self.pending_delete = Some(task.id);
                let what = if task.series.is_some() {
                    "skip this occurrence (X ends the series)"
                } else {
                    "delete it"
                };
                return Some(Action::Toast(
                    ToastKind::Info,
                    format!("Press x again to {what}"),
                ));
            }
            _ => {}
        }
        None
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let area = ui::pad(area, 1, 0);
        match self.view {
            View::Agenda => self.render_agenda(area, buf, ctx),
            View::Month => self.render_month(area, buf, ctx),
        }
    }

    fn hints(&self, _ctx: &AppContext) -> String {
        match self.view {
            View::Agenda => "space status  a add  b subtask  e edit  s time  </> move day  x del  [/] week  T today  v month".into(),
            View::Month => "h/j/k/l move  enter open week  a add  [/] month  T today  v agenda".into(),
        }
    }
}

impl PlannerComponent {
    fn render_agenda(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let d = ctx.data;
        let week = self.week(d.today);
        let [head, _, body] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(area);

        let week_tasks: Vec<&Task> = (0..7)
            .flat_map(|i| d.tasks_on(week + Duration::days(i)))
            .collect();
        let done = week_tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Done)
            .count();
        let planned: i64 = week_tasks.iter().filter_map(|t| t.est_mins).sum();
        let mut spans = vec![
            Span::styled(
                format!("Week of {} {}", week.day(), month_short(week)),
                bold(t.text),
            ),
            Span::styled(format!("   {done}/{} done   ", week_tasks.len()), t.dim()),
        ];
        let frac = if week_tasks.is_empty() {
            0.0
        } else {
            done as f64 / week_tasks.len() as f64
        };
        spans.extend(ui::bar(16, frac, t.good, t.surface_alt));
        if planned > 0 {
            spans.push(Span::styled(
                format!("   {} planned", clock::fmt_secs(planned * 60)),
                t.dim(),
            ));
        }
        Paragraph::new(Line::from(spans)).render(head, buf);

        let rows = self.rows(d);
        self.clamp_selection(&rows);
        let height = body.height as usize;
        ui::scroll(&mut self.offset, self.selected, height);
        for (i, row) in rows.iter().enumerate().skip(self.offset).take(height) {
            let y = body.y + (i - self.offset) as u16;
            let rect = Rect::new(body.x + 1, y, body.width.saturating_sub(1), 1);
            if i == self.selected {
                ui::highlight_row(buf, body, y, t);
            }
            let line = match *row {
                Row::Section(name) => Line::styled(
                    name.to_uppercase(),
                    Style::new()
                        .fg(if name == "overdue" { t.bad } else { t.muted })
                        .add_modifier(Modifier::BOLD),
                ),
                Row::Day(day) => {
                    let is_today = day == d.today;
                    let mut spans = vec![Span::styled(
                        format!(
                            "{} {} {}",
                            weekday_short(day.weekday()),
                            day.day(),
                            month_short(day)
                        ),
                        if is_today {
                            bold(t.accent)
                        } else {
                            bold(t.text)
                        },
                    )];
                    if is_today {
                        spans.push(Span::styled("  today", Style::new().fg(t.accent)));
                    }
                    let n = d.tasks_on(day).filter(|t| t.parent.is_none()).count();
                    if n > 0 {
                        let done = d
                            .tasks_on(day)
                            .filter(|t| t.parent.is_none() && t.status == TaskStatus::Done)
                            .count();
                        spans.push(Span::styled(format!("   {done}/{n}"), t.dim()));
                    }
                    Line::from(spans)
                }
                Row::Empty => Line::styled("    nothing planned", t.dim()),
                Row::Task { id, depth } => match d.task(id) {
                    Some(task) => task_line(task, depth, rect.width as usize, ctx),
                    None => Line::default(),
                },
            };
            Paragraph::new(line).render(rect, buf);
        }
    }

    fn render_month(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let d = ctx.data;
        let cursor = self.cursor(d.today);
        let first = cursor.replace_day(1).unwrap_or(cursor);
        let grid_start = clock::week_start(first);
        let [head, _, names, grid] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(area);
        Paragraph::new(Line::styled(
            format!("{} {}", month_long(cursor), cursor.year()),
            bold(t.text),
        ))
        .render(head, buf);

        let col_w = (grid.width / 7).max(6);
        let row_h = (grid.height / 6).clamp(2, 5);
        for i in 0..7 {
            let day = grid_start + Duration::days(i);
            Paragraph::new(Line::styled(weekday_short(day.weekday()), t.dim())).render(
                Rect::new(names.x + i as u16 * col_w, names.y, col_w, 1),
                buf,
            );
        }
        for w in 0..6 {
            for i in 0..7 {
                let day = grid_start + Duration::days(w * 7 + i);
                let rect = Rect::new(
                    grid.x + i as u16 * col_w,
                    grid.y + w as u16 * row_h,
                    col_w.saturating_sub(1),
                    row_h.saturating_sub(1).max(1),
                );
                if rect.bottom() > grid.bottom() {
                    continue;
                }
                let in_month = day.month() == cursor.month();
                let bg = if day == cursor {
                    t.surface_alt
                } else {
                    t.surface
                };
                ui::fill(buf, rect, bg);
                if day == cursor {
                    ui::stripe(buf, rect, t.accent);
                }
                let tasks: Vec<&Task> = d.tasks_on(day).filter(|t| t.parent.is_none()).collect();
                let done = tasks
                    .iter()
                    .filter(|t| t.status == TaskStatus::Done)
                    .count();
                let num_style = if day == d.today {
                    bold(t.accent)
                } else if in_month {
                    t.base()
                } else {
                    t.dim()
                };
                let mut lines = vec![Line::styled(format!("{:>2}", day.day()), num_style)];
                if !tasks.is_empty() {
                    let color = if done == tasks.len() { t.good } else { t.warn };
                    lines.push(Line::styled(
                        format!("{done}/{}", tasks.len()),
                        Style::new().fg(color),
                    ));
                }
                if let Some(first) = tasks.first()
                    && row_h > 3
                {
                    lines.push(Line::styled(
                        ui::truncate(&first.title, rect.width.saturating_sub(2) as usize),
                        t.dim(),
                    ));
                }
                Paragraph::new(lines).render(ui::pad(rect, 1, 0), buf);
            }
        }
    }
}

fn task_line(task: &Task, depth: u16, width: usize, ctx: &AppContext) -> Line<'static> {
    let t: &Theme = ctx.theme;
    let d = ctx.data;
    let done = task.status == TaskStatus::Done;
    let mark_color = match task.status {
        TaskStatus::Done => t.good,
        TaskStatus::Doing => t.warn,
        _ => t.muted,
    };
    let mut right: Vec<Span<'static>> = Vec::new();
    if let Some(key) = &task.node_key {
        let color = d
            .tree
            .by_key(key)
            .map(|n| t.subject(d.tree.subject_index(n.id)))
            .unwrap_or(t.muted);
        right.push(Span::styled(
            ui::truncate(&d.node_name(key), 22),
            Style::new().fg(color),
        ));
        right.push(Span::raw("  "));
    }
    if let Some(slot) = &task.slot {
        right.push(Span::styled(format!("{slot}  "), t.dim()));
    }
    if let Some(m) = task.est_mins {
        right.push(Span::styled(
            format!("~{}  ", clock::fmt_secs(m * 60)),
            t.dim(),
        ));
    }
    if task.series.is_some() {
        right.push(Span::styled("↻ ", Style::new().fg(t.accent)));
    }
    if let Some(day) = task.day
        && day < d.today
    {
        right.push(Span::styled(
            format!("{} ", fmt_day(day)),
            Style::new().fg(t.bad),
        ));
    }
    let right_w: usize = right.iter().map(|s| s.content.chars().count()).sum();
    let indent = "  ".repeat(depth as usize + 1);
    let title_w = width.saturating_sub(indent.len() + 2 + right_w + 1);
    let title_style = if done {
        Style::new().fg(t.muted).add_modifier(Modifier::CROSSED_OUT)
    } else {
        t.base()
    };
    let mut spans = vec![
        Span::raw(indent),
        Span::styled(
            format!("{} ", status_mark(task.status)),
            Style::new().fg(mark_color),
        ),
        Span::styled(ui::fit(&task.title, title_w), title_style),
        Span::raw(" "),
    ];
    spans.extend(right);
    Line::from(spans)
}

pub fn month_short(d: Date) -> &'static str {
    &month_long(d)[..3]
}

pub fn month_long(d: Date) -> &'static str {
    match d.month() {
        time::Month::January => "January",
        time::Month::February => "February",
        time::Month::March => "March",
        time::Month::April => "April",
        time::Month::May => "May",
        time::Month::June => "June",
        time::Month::July => "July",
        time::Month::August => "August",
        time::Month::September => "September",
        time::Month::October => "October",
        time::Month::November => "November",
        time::Month::December => "December",
    }
}
