use std::collections::HashSet;

use super::{Preset, PresetResource, Priority, slug};
use crate::db::models::RESOURCE_KINDS;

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
                let at = format!("{}/{}", s.key, c.key);
                check_resources(&at, &c.resources, &mut problems);
                let mut topics = HashSet::new();
                for t in &c.topics {
                    if !topics.insert(slug(t.name())) {
                        problems.push(format!("{at}: duplicate topic {}", t.name()));
                    }
                    check_resources(
                        &format!("{at}/{}", slug(t.name())),
                        t.resources(),
                        &mut problems,
                    );
                }
            }
        }
    }
    problems
}

/// Known kinds, non-empty titles, unique titles per node, and URLs `:res` would accept.
fn check_resources(at: &str, resources: &[PresetResource], problems: &mut Vec<String>) {
    let mut titles = HashSet::new();
    for r in resources {
        if !RESOURCE_KINDS.iter().any(|(k, _)| *k == r.kind) {
            problems.push(format!("{at}: unknown resource kind {:?}", r.kind));
        }
        if r.title.trim().is_empty() {
            problems.push(format!("{at}: resource without a title"));
        } else if !titles.insert(r.title.as_str()) {
            problems.push(format!("{at}: duplicate resource {}", r.title));
        }
        if let Some(url) = &r.url
            && !(url.starts_with("https://") || url.starts_with("http://"))
        {
            problems.push(format!("{at}: resource url {url:?} is not http(s)"));
        }
    }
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
            resource = [{ kind = "podcast", title = "" }]
            topics = [
                "T",
                { name = "U", resource = [
                    { kind = "link", title = "X", url = "ftp://x" },
                    { kind = "link", title = "X" },
                ] },
            ]
            "#,
        )
        .unwrap();
        let problems = validate(&p);
        assert!(problems.iter().any(|p| p.contains("not a slug")));
        assert!(problems.iter().any(|p| p.contains("duplicate chapter")));
        assert!(problems.iter().any(|p| p.contains("not A–D")));
        assert!(problems.iter().any(|p| p.contains("unknown resource kind")));
        assert!(problems.iter().any(|p| p.contains("without a title")));
        assert!(
            problems
                .iter()
                .any(|p| p.contains("Phy/a/u: duplicate resource X"))
        );
        assert!(problems.iter().any(|p| p.contains("not http(s)")));
    }
}
