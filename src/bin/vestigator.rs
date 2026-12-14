use std::path::PathBuf;

use clap::Parser;
use vestigator::app::App;
use vestigator::db::Database;
use vestigator::errors::{AppError, Result};
use vestigator::syllabus::{self, Preset};

/// An all-in-one study tracker: syllabus, planner, habits, questions, revision, mocks and
/// mistakes, with timing done by portside.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Validate the built-in syllabus presets (or the given TOML files), print a summary, exit.
    #[arg(long, value_name = "FILE", num_args = 0..)]
    check: Option<Vec<PathBuf>>,

    /// Write a starter theme to <config_dir>/themes/<NAME>.toml and exit.
    #[arg(long, value_name = "NAME")]
    init_theme: Option<String>,

    /// Use this database file instead of the default in the data directory.
    #[arg(long, value_name = "PATH")]
    db: Option<PathBuf>,
}

fn main() -> Result<()> {
    vestigator::clock::init_local_offset();
    let cli = Cli::parse();
    let dirs = directories::ProjectDirs::from("", "", "vestigator").ok_or(AppError::NoDataDir)?;
    let config_dir = dirs.config_dir().to_path_buf();
    let data_dir = dirs.data_dir().to_path_buf();

    if let Some(name) = cli.init_theme.as_deref() {
        let path = vestigator::theme::scaffold(&config_dir, name)?;
        println!("Wrote {}", path.display());
        return Ok(());
    }
    if let Some(files) = cli.check {
        return check(&files);
    }

    let db_path = cli.db.unwrap_or_else(|| data_dir.join("vestigator.db"));
    let db = Database::open(&db_path)?;

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        ratatui::restore();
        default_hook(info);
    }));

    let mut app = App::new(db, config_dir, data_dir)?;
    let mut terminal = ratatui::init();
    let result = app.run(&mut terminal);
    ratatui::restore();
    result
}

fn check(files: &[PathBuf]) -> Result<()> {
    let (presets, mut errors) = if files.is_empty() {
        syllabus::builtin()
    } else {
        let mut presets = Vec::new();
        let mut errors = Vec::new();
        for f in files {
            match std::fs::read_to_string(f)
                .map_err(|e| e.to_string())
                .and_then(|s| Preset::parse_toml(&s))
            {
                Ok(p) => presets.push(p),
                Err(e) => errors.push(format!("{}: {e}", f.display())),
            }
        }
        (presets, errors)
    };
    for p in &presets {
        println!(
            "{:<14} {:<40} {:>3} chapters",
            p.id,
            p.name,
            p.chapter_count()
        );
        for s in &p.subjects {
            let chapters: usize = s.units.iter().map(|u| u.chapters.len()).sum();
            let a = s
                .units
                .iter()
                .flat_map(|u| &u.chapters)
                .filter(|c| c.priority.as_deref() == Some("A"))
                .count();
            println!(
                "    {:<10} {:<28} {:>2} units {:>3} chapters  {a:>2} priority A",
                s.key,
                s.name,
                s.units.len(),
                chapters
            );
        }
        for problem in syllabus::validate::validate(p) {
            errors.push(format!("{}: {problem}", p.id));
        }
    }
    for e in &errors {
        println!("problem: {e}");
    }
    if errors.is_empty() {
        println!("ok");
        Ok(())
    } else {
        Err(AppError::Syllabus(format!("{} problems", errors.len())))
    }
}
