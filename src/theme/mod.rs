mod builtin;

use ratatui::style::{Color, Modifier, Style};
use serde::{Deserialize, Serialize};

pub use builtin::{DEFAULT, NAMES};

/// A palette applied across every component. As in etudier, the UI draws no box borders:
/// structure comes from the `surface` fills, whitespace, and thin accent stripes.
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
pub struct Theme {
    /// Whole-screen background. `Color::Reset` keeps the terminal's own background.
    pub background: Color,
    /// Fill for raised panels.
    pub surface: Color,
    /// A second, subtler fill (selected rows, inputs, the status bar).
    pub surface_alt: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub good: Color,
    pub bad: Color,
    pub warn: Color,
    /// Subject tints, assigned by subject order and cycled past eight.
    pub subjects: [Color; 8],
    /// Heatmap levels, empty to full.
    pub heat_ramp: [Color; 5],
}

impl Theme {
    pub fn subject(&self, index: usize) -> Color {
        self.subjects[index % self.subjects.len()]
    }

    pub fn heat(&self, level: u8) -> Color {
        self.heat_ramp[(level as usize).min(self.heat_ramp.len() - 1)]
    }

    pub fn base(&self) -> Style {
        Style::new().fg(self.text)
    }

    pub fn dim(&self) -> Style {
        Style::new().fg(self.muted)
    }

    pub fn heading(&self) -> Style {
        Style::new().fg(self.accent).add_modifier(Modifier::BOLD)
    }
}

/// Built-ins first, then `<config_dir>/themes/<name>.toml`.
pub fn resolve(name: &str, config_dir: &std::path::Path) -> Option<Theme> {
    builtin::by_name(name).or_else(|| load_user_theme(config_dir, name))
}

fn load_user_theme(config_dir: &std::path::Path, name: &str) -> Option<Theme> {
    let path = config_dir.join("themes").join(format!("{name}.toml"));
    let contents = std::fs::read_to_string(path).ok()?;
    toml::from_str(&contents).ok()
}

pub fn available_names(config_dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = NAMES.iter().map(|s| s.to_string()).collect();
    if let Ok(entries) = std::fs::read_dir(config_dir.join("themes")) {
        for entry in entries.flatten() {
            if let Some(stem) = entry.path().file_stem().and_then(|s| s.to_str()) {
                names.push(stem.to_string());
            }
        }
    }
    names
}

/// Writes a starter `<config_dir>/themes/<name>.toml` copied from `DEFAULT`. Never clobbers.
pub fn scaffold(config_dir: &std::path::Path, name: &str) -> std::io::Result<std::path::PathBuf> {
    let dir = config_dir.join("themes");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{name}.toml"));
    if path.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} already exists", path.display()),
        ));
    }
    let contents = toml::to_string_pretty(&DEFAULT)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    std::fs::write(&path, contents)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heat_and_subjects_clamp() {
        assert_eq!(DEFAULT.heat(200), DEFAULT.heat_ramp[4]);
        assert_eq!(DEFAULT.subject(9), DEFAULT.subjects[1]);
    }

    #[test]
    fn scaffold_round_trips_and_refuses_overwrite() {
        let dir = std::env::temp_dir().join(format!("vestigator-theme-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        scaffold(&dir, "mine").unwrap();
        assert!(resolve("mine", &dir).is_some());
        assert!(scaffold(&dir, "mine").is_err());
        assert!(available_names(&dir).contains(&"mine".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
