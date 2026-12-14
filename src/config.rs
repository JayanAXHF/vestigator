use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::errors::Result;
use crate::revision::Method;

fn default_theme() -> String {
    "default".into()
}
fn default_rollover() -> u8 {
    4
}
fn default_question_target() -> u32 {
    50
}
fn default_portside() -> String {
    "portside".into()
}

/// Persisted user settings, stored as `config.toml` in the platform config dir.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Slug of the exam whose syllabus, mocks and mistakes are shown.
    #[serde(default)]
    pub active_exam: Option<String>,
    /// Local hour at which a new study day starts, so late-night work counts for the evening.
    #[serde(default = "default_rollover")]
    pub day_rollover_hour: u8,
    /// Daily question-practice goal.
    #[serde(default = "default_question_target")]
    pub question_target: u32,
    /// Interval ladder used when a chapter is added to revision.
    #[serde(default)]
    pub revision_method: Method,
    /// The portside binary used for timing.
    #[serde(default = "default_portside")]
    pub portside_bin: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            active_exam: None,
            day_rollover_hour: default_rollover(),
            question_target: default_question_target(),
            revision_method: Method::default(),
            portside_bin: default_portside(),
        }
    }
}

impl Config {
    pub fn resolved_theme(&self, config_dir: &Path) -> crate::theme::Theme {
        crate::theme::resolve(&self.theme, config_dir).unwrap_or(crate::theme::DEFAULT)
    }

    /// Best-effort: a missing or malformed file falls back to defaults.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|contents| toml::from_str(&contents).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let contents = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
        std::fs::write(path, contents)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_file_fills_defaults() {
        let c: Config = toml::from_str("question_target = 80").unwrap();
        assert_eq!(c.question_target, 80);
        assert_eq!(c.theme, "default");
        assert_eq!(c.day_rollover_hour, 4);
        assert_eq!(c.portside_bin, "portside");
    }
}
