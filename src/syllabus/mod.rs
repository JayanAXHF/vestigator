//! Syllabus presets (TOML, embedded at build time) and the in-memory tree the UI walks.
//!
//! A syllabus is Subject › Unit › Chapter › Topic. Chapters carry a priority (A–D) and three
//! progress tracks (lectures, practice, revision), as in chaosprep. Topics are a checklist under
//! a chapter with a single status. Every node has a stable `key` (`phy/kinematics`), which is
//! what vestigator hands portside as `--link-path`, so renaming never orphans tracked time.

pub(crate) mod tree;
pub mod validate;

use serde::{Deserialize, Serialize};

pub use tree::{Kind, Node, Priority, Status, Track, Tree};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded.rs"));
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    /// Short id used on the command line: `:exam new jee …`.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(rename = "subject", default)]
    pub subjects: Vec<PresetSubject>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetSubject {
    pub key: String,
    pub name: String,
    #[serde(rename = "unit", default)]
    pub units: Vec<PresetUnit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetUnit {
    pub name: String,
    #[serde(rename = "chapter", default)]
    pub chapters: Vec<PresetChapter>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetChapter {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub topics: Vec<PresetTopic>,
    #[serde(rename = "resource", default)]
    pub resources: Vec<PresetResource>,
}

/// A topic is a bare name, or a table with its own resources:
/// `{ name = "…", resource = [{ kind = "problem", title = "…", url = "…" }] }`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PresetTopic {
    Name(String),
    Full {
        name: String,
        #[serde(rename = "resource", default)]
        resources: Vec<PresetResource>,
    },
}

impl PresetTopic {
    pub fn name(&self) -> &str {
        match self {
            Self::Name(name) | Self::Full { name, .. } => name,
        }
    }

    pub fn resources(&self) -> &[PresetResource] {
        match self {
            Self::Name(_) => &[],
            Self::Full { resources, .. } => resources,
        }
    }
}

/// A resource attached to a chapter or topic when the preset is installed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetResource {
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub url: Option<String>,
}

impl Preset {
    pub fn parse_toml(src: &str) -> Result<Self, String> {
        toml::from_str(src).map_err(|e| e.to_string())
    }

    pub fn chapter_count(&self) -> usize {
        self.subjects
            .iter()
            .flat_map(|s| &s.units)
            .map(|u| u.chapters.len())
            .sum()
    }
}

/// Every embedded preset, with parse errors reported per file.
pub fn builtin() -> (Vec<Preset>, Vec<String>) {
    let mut presets = Vec::new();
    let mut errors = Vec::new();
    for (name, src) in embedded::EMBEDDED {
        match Preset::parse_toml(src) {
            Ok(p) => presets.push(p),
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    (presets, errors)
}

pub fn find_builtin(id: &str) -> Option<Preset> {
    builtin().0.into_iter().find(|p| p.id == id)
}

/// Lowercase, alphanumerics and dashes: `Laws of Motion` → `laws-of-motion`.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Laws of Motion"), "laws-of-motion");
        assert_eq!(slug("  p-Block (Group 13) "), "p-block-group-13");
    }

    #[test]
    fn builtin_presets_parse_and_validate() {
        let (presets, errors) = builtin();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!presets.is_empty());
        for p in &presets {
            let problems = validate::validate(p);
            assert!(problems.is_empty(), "{}: {problems:?}", p.id);
        }
    }

    #[test]
    fn dsa_preset_is_well_formed() {
        let p = find_builtin("dsa").expect("dsa preset");
        for s in &p.subjects {
            for c in s.units.iter().flat_map(|u| &u.chapters) {
                let all = c
                    .resources
                    .iter()
                    .chain(c.topics.iter().flat_map(|t| t.resources()));
                for r in all.clone() {
                    let url = r.url.as_deref().unwrap_or_default();
                    assert!(url.starts_with("https://"), "{}/{}: {url:?}", s.key, c.key);
                }
                // The research tier may have reading only; every other chapter has
                // something to learn from and something to solve.
                if s.key == "beyond" {
                    continue;
                }
                let has =
                    |kinds: &[&str]| c.resources.iter().any(|r| kinds.contains(&r.kind.as_str()));
                assert!(
                    has(&["notes", "book", "video", "link"]),
                    "{}/{}: nothing to read",
                    s.key,
                    c.key
                );
                assert!(has(&["problem"]), "{}/{}: no problems", s.key, c.key);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;

    /// A chain tree: each key is the child of the previous one, ids from 1.
    pub fn tree_with_keys(keys: &[&str]) -> Tree {
        let kinds = [Kind::Subject, Kind::Chapter, Kind::Topic, Kind::Topic];
        Tree::new(
            keys.iter()
                .enumerate()
                .map(|(i, k)| Node {
                    id: i as i64 + 1,
                    parent: (i > 0).then_some(i as i64),
                    kind: kinds[i.min(3)],
                    key: k.to_string(),
                    name: k.to_string(),
                    priority: None,
                    notes: None,
                    tracks: [Status::Todo; 3],
                    ord: 0,
                })
                .collect(),
        )
    }
}
