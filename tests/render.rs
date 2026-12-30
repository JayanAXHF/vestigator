//! Renders every screen with a fixed date and sample data, and snapshots the text. Run with
//! `INSTA_UPDATE=always` (or `cargo insta review`) after an intentional UI change.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use time::macros::date;
use time::{Date, Duration};
use vestigator::action::{Action, Mode};
use vestigator::app::App;
use vestigator::db::Database;
use vestigator::portside::{DayEntry, TimeData};

const TODAY: Date = date!(2026 - 12 - 15);

fn app() -> App {
    let db = Database::open_in_memory().unwrap();
    let dir = std::env::temp_dir().join(format!("vestigator-render-{}", std::process::id()));
    let mut app = App::new(db, dir.join("config"), dir.join("data")).unwrap();
    app.set_portside_bin("vestigator-test-no-such-portside");
    app.set_today(TODAY).unwrap();
    for c in [
        r#"exam new jee "JEE 2027" 2027-01-22"#,
        "task Kinematics DPP 3 ch:phy/kinematics est:1h at:9-10",
        "task Mock analysis est:45m",
        "task Formula sheet repeat:weekdays",
        "task Revise optics due:tomorrow",
        "task Organic named reactions due:2026-12-12",
        "habit Sleep by 11",
        "habit Water target:8",
        "habit Formula sheet every:mon,wed,fri",
        "solved 35",
        r#"mock "AITS 3" on:2026-12-07 target:200"#,
        "score Physics 64/100 att:22 cor:17",
        "score Chemistry 71/100 att:24 cor:19",
        "score Mathematics 48/100 att:20 cor:13",
        r#"mock "AITS 4" on:2026-12-14 target:200"#,
        "score Physics 72/100 att:23 cor:19",
        "score Chemistry 66/100 att:22 cor:17",
        "score Mathematics 61/100 att:21 cor:16",
        "mistake silly dropped a minus sign in relative velocity ch:phy/kinematics",
        "mistake conceptual mixed up SN1 and SN2 conditions ch:chem/haloalkanes-and-haloarenes",
        "mistake calculation ratio arithmetic in binomial ch:math/binomial-theorem",
    ] {
        app.process(Action::SubmitCommand(c.into()));
        assert!(!app.toast_is_error(), "{c}: {:?}", app.toast_message());
    }
    // Progress on a few chapters, a revision, and some habit history.
    app.process(Action::Go(Mode::Syllabus));
    for k in "jj111j12j3".chars() {
        key(&mut app, KeyCode::Char(k));
    }
    key(&mut app, KeyCode::Char('r'));
    for _ in 0..3 {
        app.process(Action::BumpHabit { habit: 1, delta: 1 });
    }
    app.process(Action::BumpHabit { habit: 2, delta: 5 });
    let mut entries = Vec::new();
    let paths = [
        "phy/kinematics",
        "chem/atomic-structure",
        "math/limits",
        "phy/laws-of-motion",
    ];
    for i in 0..60i64 {
        if i % 6 == 3 {
            continue;
        }
        entries.push(DayEntry {
            day: TODAY - Duration::days(i),
            path: paths[(i % 4) as usize].into(),
            secs: 1800 + (i * 937 % 12000),
        });
    }
    app.set_time(TimeData::from_entries(entries));
    app
}

fn key(app: &mut App, c: KeyCode) {
    app.process(Action::Key(KeyEvent::new(c, KeyModifiers::NONE)));
}

fn screen(app: &mut App, mode: Mode) -> String {
    app.process(Action::Go(mode));
    draw(app, 130, 40)
}

fn draw(app: &mut App, width: u16, height: u16) -> String {
    app.clear_toast();
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|f| app.render_frame(f)).unwrap();
    let buf = term.backend().buffer();
    let mut out = String::new();
    for y in 0..buf.area.height {
        let line: String = (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect();
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

#[test]
fn screens() {
    let mut app = app();
    for mode in Mode::SCREENS.into_iter().chain([Mode::Help]) {
        let text = screen(&mut app, mode);
        insta::assert_snapshot!(format!("screen_{}", mode.label()), text);
    }
}

#[test]
fn exam_switcher() {
    let mut app = app();
    for c in [
        r#"exam new custom "Olympiad""#,
        r#"exam new cbse-12-pcm "Boards" 2027-03-01"#,
        r#"exam new custom "Class test" 2026-12-01"#,
        "exam use jee-2027",
    ] {
        app.process(Action::SubmitCommand(c.into()));
        assert!(!app.toast_is_error(), "{c}: {:?}", app.toast_message());
    }
    app.process(Action::Go(Mode::Dashboard));
    key(&mut app, KeyCode::Char('E'));
    insta::assert_snapshot!("exams", draw(&mut app, 130, 40));
    insta::assert_snapshot!("exams_small", draw(&mut app, 50, 12));
    for (w, h) in [(1, 1), (5, 4), (12, 6), (30, 8)] {
        draw(&mut app, w, h);
    }
}

#[test]
fn exam_switcher_empty() {
    let db = Database::open_in_memory().unwrap();
    let dir = std::env::temp_dir().join(format!("vestigator-render-empty-{}", std::process::id()));
    let mut app = App::new(db, dir.join("config"), dir.join("data")).unwrap();
    app.set_portside_bin("vestigator-test-no-such-portside");
    app.set_today(TODAY).unwrap();
    key(&mut app, KeyCode::Char('E'));
    insta::assert_snapshot!("exams_empty", draw(&mut app, 100, 24));
}

#[test]
fn preset_picker() {
    let mut app = app();
    app.process(Action::Go(Mode::Dashboard));
    app.process(Action::SubmitCommand("presets".into()));
    key(&mut app, KeyCode::Char('j'));
    insta::assert_snapshot!("presets", draw(&mut app, 130, 40));
    // Scrolled to the blank exam at the bottom of a short terminal.
    key(&mut app, KeyCode::Char('G'));
    insta::assert_snapshot!("presets_small", draw(&mut app, 50, 12));
    for (w, h) in [(1, 1), (5, 4), (12, 6), (30, 8)] {
        draw(&mut app, w, h);
    }
}
