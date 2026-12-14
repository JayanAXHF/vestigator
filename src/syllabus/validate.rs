use std::collections::HashSet;

use super::{Preset, Priority, slug};

/// Structural checks for a preset or imported syllabus: unique keys, non-empty names, known
/// priorities, and keys that are already slugs (so they make stable portside link paths).
pub fn validate(p: &Preset) -> Vec<String> {
    let mut problems = Vec::new();
    if p.id.trim().is_empty() || p.name.trim().is_empty() {
        problems.push("preset needs an id and a name".into());
    }
    let mut subject_keys = HashSet::new();
    for s in &p.subjects {
        if !subject_keys.insert(s.key.as_str()) {
            problems.push(format!("duplicate subject key {}", s.key));
        }
        if s.key.is_empty() || s.key != slug(&s.key) {
            problems.push(format!("subject key {:?} is not a slug", s.key));
        }
        if s.units.is_empty() {
            problems.push(format!("subject {} has no units", s.name));
        }
        let mut chapter_keys = HashSet::new();
        for u in &s.units {
            if u.name.trim().is_empty() {
                problems.push(format!("{}: unit without a name", s.key));
            }
            if u.chapters.is_empty() {
                problems.push(format!("{}: unit {} has no chapters", s.key, u.name));
            }
            for c in &u.chapters {
                if !chapter_keys.insert(c.key.as_str()) {
                    problems.push(format!("{}: duplicate chapter key {}", s.key, c.key));
                }
                if c.key.is_empty() || c.key != slug(&c.key) {
                    problems.push(format!("{}: chapter key {:?} is not a slug", s.key, c.key));
                }
                if c.name.trim().is_empty() {
                    problems.push(format!("{}/{}: chapter without a name", s.key, c.key));
                }
                if let Some(pr) = &c.priority
                    && Priority::parse(pr).is_none()
                {
                    problems.push(format!("{}/{}: priority {pr:?} is not A–D", s.key, c.key));
                }
                let mut topics = HashSet::new();
                for t in &c.topics {
                    if !topics.insert(slug(t)) {
                        problems.push(format!("{}/{}: duplicate topic {t}", s.key, c.key));
                    }
                }
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_bad_keys_and_duplicates() {
        let p = Preset::parse_toml(
            r#"
            id = "t"
            name = "T"
            [[subject]]
            key = "Phy"
            name = "Physics"
            [[subject.unit]]
            name = "U"
            [[subject.unit.chapter]]
            key = "a"
            name = "A"
            priority = "Z"
            [[subject.unit.chapter]]
            key = "a"
            name = "A2"
            "#,
        )
        .unwrap();
        let problems = validate(&p);
        assert!(problems.iter().any(|p| p.contains("not a slug")));
        assert!(problems.iter().any(|p| p.contains("duplicate chapter")));
        assert!(problems.iter().any(|p| p.contains("not A–D")));
    }
}
