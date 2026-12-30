use crossterm::event::KeyEvent;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

use crate::action::Action;

use super::ui::{self, bold};
use super::{AppContext, Component};

/// Key and command reference.
#[derive(Debug, Default)]
pub struct HelpComponent {
    scroll: u16,
}

const KEYS: &[(&str, &[(&str, &str)])] = &[
    (
        "everywhere",
        &[
            ("1–9", "switch screen (4–9 in the syllabus)"),
            ("Tab S-Tab", "next / previous screen"),
            ("E", "switch, add, edit or delete exams"),
            (":", "command line"),
            ("?", "this help"),
            ("R", "reload (re-read portside time)"),
            ("q", "back to today; quit from today"),
        ],
    ),
    (
        "syllabus",
        &[
            ("j k g G", "move"),
            ("h l ⏎ ␣", "collapse / expand"),
            ("1 2 3", "cycle lectures / practice / revision (! @ # back)"),
            ("space", "topic status"),
            ("p", "priority A–D"),
            ("s / S", "time with portside / resume"),
            ("r", "add to revision"),
            ("t m", "task / mistake for this chapter"),
            ("a A e x", "add child / subject, rename, delete"),
            ("n o", "notes, resource"),
            ("J K", "reorder"),
            ("/ c z Z", "filter, clear, fold all, unfold all"),
        ],
    ),
    (
        "planner",
        &[
            ("space", "to do → doing → done"),
            ("a b e", "add task / subtask, edit"),
            ("< >", "move a day"),
            ("s", "time with portside"),
            ("x X", "delete (skip occurrence) / end series"),
            ("[ ] T v", "week, today, month view"),
        ],
    ),
    (
        "others",
        &[
            ("habits", "space/+ log, - undo, a add, x archive"),
            ("questions", "+/- one, ]/[ ten, e set"),
            ("revision", "enter reviewed, s time, x drop"),
            ("mocks", "a add, s score, m mistake, x delete"),
            ("mistakes", "a add, f filter kind, x delete"),
            ("stats", "d w m a range"),
        ],
    ),
];

const COMMANDS: &[(&str, &str)] = &[
    (
        "exam new <preset|custom> <name> [date]",
        "create an exam (see :presets)",
    ),
    (
        "presets",
        "pick a preset: start an exam or add it to this one",
    ),
    (
        "exam use|date|rename|merge|rm …",
        "switch, set date, rename, add a preset, delete; alone, opens E",
    ),
    (
        "subject <name> / add <name>",
        "add a subject / a child of the selection",
    ),
    (
        "rename <name>  note <text>",
        "rename the selection, set its notes",
    ),
    (
        "res <book|video|notes|dpp|link|problem> <title> [url]",
        "attach a resource",
    ),
    ("filter pri:a status:doing <words>", "filter the syllabus"),
    (
        "task <title> due: est: at: repeat: until: ch:",
        "add a task",
    ),
    ("  repeat:", "daily, weekdays, weekends, mon,thu, every:3d"),
    ("sub <title>", "subtask of the selected task"),
    ("habit <name> every:<rule> target:<n>", "add a habit"),
    (
        "solved <n|+n|-n>  target <n>",
        "this exam's questions today / daily goal (all exams)",
    ),
    (
        "method standard|fibonacci|supermemo",
        "revision ladder for new chapters",
    ),
    ("mock <name> on:<date> target:<marks>", "log a mock test"),
    (
        "score <subject> <got>/<max> att:N cor:N",
        "score for the selected mock",
    ),
    (
        "mistake <kind> <text> ch:<key> mock:<id>",
        "kinds: conceptual calculation silly formula time",
    ),
    ("theme <name>  rollover <hour>  portside <bin>", "settings"),
    ("export [file]  import <file>", "JSON backup / restore"),
];

impl Component for HelpComponent {
    fn handle_key(&mut self, key: KeyEvent, _ctx: &AppContext) -> Option<Action> {
        use crossterm::event::KeyCode;
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.scroll = self.scroll.saturating_add(1),
            KeyCode::Char('k') | KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Char('g') => self.scroll = 0,
            _ => {}
        }
        None
    }

    fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let t = ctx.theme;
        let area = ui::pad(area, 2, 0);
        let [left, _, right] = Layout::horizontal([
            Constraint::Percentage(45),
            Constraint::Length(3),
            Constraint::Fill(1),
        ])
        .areas(area);
        let mut lines = Vec::new();
        for (section, keys) in KEYS {
            lines.push(ui::label(section, t));
            for (k, what) in *keys {
                lines.push(Line::from(vec![
                    Span::styled(format!("  {k:<12}"), Style::new().fg(t.accent)),
                    Span::styled(what.to_string(), t.base()),
                ]));
            }
            lines.push(Line::default());
        }
        Paragraph::new(lines)
            .scroll((self.scroll, 0))
            .render(left, buf);

        let mut lines = vec![ui::label("commands", t)];
        for (cmd, what) in COMMANDS {
            lines.push(Line::styled(format!(":{cmd}"), Style::new().fg(t.accent)));
            lines.push(Line::styled(format!("    {what}"), t.dim()));
        }
        lines.push(Line::default());
        lines.push(Line::styled(
            "Dates: today, tomorrow, fri, +3d, 2027-01-22",
            t.dim(),
        ));
        lines.push(Line::styled(
            "Timing runs in portside; vestigator links each session to the chapter.",
            t.dim(),
        ));
        lines.push(Line::default());
        lines.push(Line::styled("vestigator", bold(t.text)));
        Paragraph::new(lines)
            .scroll((self.scroll, 0))
            .render(right, buf);
    }

    fn hints(&self, _ctx: &AppContext) -> String {
        "j/k scroll  q back".into()
    }
}
