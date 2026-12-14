use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Subject,
    Unit,
    Chapter,
    Topic,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Subject => "subject",
            Self::Unit => "unit",
            Self::Chapter => "chapter",
            Self::Topic => "topic",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "subject" => Self::Subject,
            "unit" => Self::Unit,
            "chapter" => Self::Chapter,
            "topic" => Self::Topic,
            _ => return None,
        })
    }

    /// The kind a new child of this kind gets.
    pub fn child(self) -> Option<Self> {
        match self {
            Self::Subject => Some(Self::Unit),
            Self::Unit => Some(Self::Chapter),
            Self::Chapter => Some(Self::Topic),
            Self::Topic => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub enum Status {
    #[default]
    Todo,
    Doing,
    Done,
    Mastered,
}

impl Status {
    pub const ALL: [Self; 4] = [Self::Todo, Self::Doing, Self::Done, Self::Mastered];

    pub fn from_u8(n: u8) -> Self {
        Self::ALL[(n as usize).min(3)]
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % 4]
    }

    pub fn prev(self) -> Self {
        Self::ALL[(self as usize + 3) % 4]
    }

    pub fn frac(self) -> f64 {
        self as u8 as f64 / 3.0
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Todo => "to do",
            Self::Doing => "doing",
            Self::Done => "done",
            Self::Mastered => "mastered",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "todo" | "to-do" => Self::Todo,
            "doing" | "wip" => Self::Doing,
            "done" => Self::Done,
            "mastered" | "master" => Self::Mastered,
            _ => return None,
        })
    }

    /// One-cell pip: ` ` empty, `◔` started, `◑` done, `●` mastered.
    pub fn pip(self) -> &'static str {
        match self {
            Self::Todo => "○",
            Self::Doing => "◔",
            Self::Done => "◑",
            Self::Mastered => "●",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Track {
    Lectures,
    Practice,
    Revision,
}

impl Track {
    pub const ALL: [Self; 3] = [Self::Lectures, Self::Practice, Self::Revision];

    pub fn label(self) -> &'static str {
        match self {
            Self::Lectures => "lectures",
            Self::Practice => "practice",
            Self::Revision => "revision",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Lectures => "L",
            Self::Practice => "P",
            Self::Revision => "R",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    A,
    B,
    C,
    D,
}

impl Priority {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_uppercase().as_str() {
            "A" => Self::A,
            "B" => Self::B,
            "C" => Self::C,
            "D" => Self::D,
            _ => return None,
        })
    }

    pub fn letter(self) -> char {
        match self {
            Self::A => 'A',
            Self::B => 'B',
            Self::C => 'C',
            Self::D => 'D',
        }
    }

    pub fn meaning(self) -> &'static str {
        match self {
            Self::A => "high weightage, must do",
            Self::B => "medium",
            Self::C => "low",
            Self::D => "bonus / reference",
        }
    }

    /// A → B → C → D → none → A.
    pub fn cycle(p: Option<Self>) -> Option<Self> {
        match p {
            None => Some(Self::A),
            Some(Self::A) => Some(Self::B),
            Some(Self::B) => Some(Self::C),
            Some(Self::C) => Some(Self::D),
            Some(Self::D) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: i64,
    pub parent: Option<i64>,
    pub kind: Kind,
    /// Stable link path, e.g. `phy/kinematics`.
    pub key: String,
    pub name: String,
    pub priority: Option<Priority>,
    pub notes: Option<String>,
    /// Lectures, practice, revision. Topics use only the first slot.
    pub tracks: [Status; 3],
    pub ord: i64,
}

impl Node {
    /// Overall status. A chapter is mastered when every track is, done when every track is at
    /// least done, untouched when every track is, and in progress otherwise.
    pub fn status(&self) -> Status {
        match self.kind {
            Kind::Chapter => {
                let t = self.tracks;
                if t.iter().all(|s| *s == Status::Mastered) {
                    Status::Mastered
                } else if t.iter().all(|s| *s >= Status::Done) {
                    Status::Done
                } else if t.iter().all(|s| *s == Status::Todo) {
                    Status::Todo
                } else {
                    Status::Doing
                }
            }
            _ => self.tracks[0],
        }
    }
}

/// The nodes of one exam's syllabus, indexed for tree walks.
#[derive(Debug, Clone, Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
    by_id: HashMap<i64, usize>,
    children: HashMap<Option<i64>, Vec<usize>>,
}

impl Tree {
    pub fn new(nodes: Vec<Node>) -> Self {
        let by_id = nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
        let mut children: HashMap<Option<i64>, Vec<usize>> = HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            children.entry(n.parent).or_default().push(i);
        }
        for list in children.values_mut() {
            list.sort_by_key(|&i| (nodes[i].ord, nodes[i].id));
        }
        Self {
            nodes,
            by_id,
            children,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn get(&self, id: i64) -> Option<&Node> {
        self.by_id.get(&id).map(|&i| &self.nodes[i])
    }

    pub fn by_key(&self, key: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.key == key)
    }

    pub fn children(&self, parent: Option<i64>) -> impl Iterator<Item = &Node> {
        self.children
            .get(&parent)
            .into_iter()
            .flatten()
            .map(|&i| &self.nodes[i])
    }

    pub fn subjects(&self) -> impl Iterator<Item = &Node> {
        self.children(None)
    }

    /// Position of the subject that `id` sits under, for its colour.
    pub fn subject_index(&self, id: i64) -> usize {
        let subject = self.ancestor_of_kind(id, Kind::Subject);
        subject
            .and_then(|s| self.subjects().position(|n| n.id == s.id))
            .unwrap_or(0)
    }

    pub fn ancestor_of_kind(&self, id: i64, kind: Kind) -> Option<&Node> {
        let mut cur = self.get(id);
        while let Some(n) = cur {
            if n.kind == kind {
                return Some(n);
            }
            cur = n.parent.and_then(|p| self.get(p));
        }
        None
    }

    /// Names from the subject down to `id`.
    pub fn path_names(&self, id: i64) -> Vec<&str> {
        let mut out = Vec::new();
        let mut cur = self.get(id);
        while let Some(n) = cur {
            out.push(n.name.as_str());
            cur = n.parent.and_then(|p| self.get(p));
        }
        out.reverse();
        out
    }

    /// `id` and every node below it, depth-first.
    pub fn descendants(&self, id: i64) -> Vec<&Node> {
        let mut out = Vec::new();
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            if let Some(n) = self.get(cur) {
                out.push(n);
            }
            let kids: Vec<i64> = self.children(Some(cur)).map(|n| n.id).collect();
            stack.extend(kids.into_iter().rev());
        }
        out
    }

    pub fn chapters_under(&self, id: i64) -> Vec<&Node> {
        self.descendants(id)
            .into_iter()
            .filter(|n| n.kind == Kind::Chapter)
            .collect()
    }

    pub fn all_chapters(&self) -> impl Iterator<Item = &Node> {
        self.nodes.iter().filter(|n| n.kind == Kind::Chapter)
    }

    /// Completion in 0..=1. A chapter averages its tracks; a topic is its status; a unit or
    /// subject averages the chapters under it.
    pub fn completion(&self, id: i64) -> f64 {
        let Some(n) = self.get(id) else { return 0.0 };
        match n.kind {
            Kind::Chapter => n.tracks.iter().map(|s| s.frac()).sum::<f64>() / 3.0,
            Kind::Topic => n.tracks[0].frac(),
            Kind::Subject | Kind::Unit => {
                let chapters = self.chapters_under(id);
                if chapters.is_empty() {
                    return 0.0;
                }
                chapters.iter().map(|c| self.completion(c.id)).sum::<f64>() / chapters.len() as f64
            }
        }
    }

    pub fn overall_completion(&self) -> f64 {
        let chapters: Vec<_> = self.all_chapters().collect();
        if chapters.is_empty() {
            return 0.0;
        }
        chapters.iter().map(|c| self.completion(c.id)).sum::<f64>() / chapters.len() as f64
    }

    /// Chapters done or mastered, and the total, under `id` (or the whole tree).
    pub fn chapter_counts(&self, id: Option<i64>) -> (usize, usize) {
        let chapters: Vec<&Node> = match id {
            Some(id) => self.chapters_under(id),
            None => self.all_chapters().collect(),
        };
        let done = chapters
            .iter()
            .filter(|c| c.status() >= Status::Done)
            .count();
        (done, chapters.len())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn node(id: i64, parent: Option<i64>, kind: Kind, key: &str) -> Node {
        Node {
            id,
            parent,
            kind,
            key: key.into(),
            name: key.into(),
            priority: None,
            notes: None,
            tracks: [Status::Todo; 3],
            ord: id,
        }
    }

    pub fn sample() -> Tree {
        let mut c1 = node(3, Some(2), Kind::Chapter, "phy/kin");
        c1.tracks = [Status::Mastered, Status::Done, Status::Todo];
        let mut c2 = node(4, Some(2), Kind::Chapter, "phy/nlm");
        c2.tracks = [Status::Mastered; 3];
        Tree::new(vec![
            node(1, None, Kind::Subject, "phy"),
            node(2, Some(1), Kind::Unit, "phy/~mech"),
            c1,
            c2,
            node(5, Some(3), Kind::Topic, "phy/kin/projectile"),
            node(6, None, Kind::Subject, "chem"),
        ])
    }

    #[test]
    fn statuses_roll_up() {
        let t = sample();
        assert_eq!(t.get(3).unwrap().status(), Status::Doing);
        assert_eq!(t.get(4).unwrap().status(), Status::Mastered);
        assert!((t.completion(3) - 5.0 / 9.0).abs() < 1e-9);
        assert!((t.completion(1) - (5.0 / 9.0 + 1.0) / 2.0).abs() < 1e-9);
        assert_eq!(t.completion(6), 0.0);
        assert_eq!(t.chapter_counts(None), (1, 2));
    }

    #[test]
    fn walks() {
        let t = sample();
        assert_eq!(t.subject_index(5), 0);
        assert_eq!(t.subject_index(6), 1);
        assert_eq!(
            t.path_names(5),
            vec!["phy", "phy/~mech", "phy/kin", "phy/kin/projectile"]
        );
        let ids: Vec<i64> = t.descendants(1).iter().map(|n| n.id).collect();
        assert_eq!(ids, vec![1, 2, 3, 5, 4]);
    }

    #[test]
    fn cycles() {
        assert_eq!(Status::Mastered.next(), Status::Todo);
        assert_eq!(Status::Todo.prev(), Status::Mastered);
        assert_eq!(Priority::cycle(Some(Priority::D)), None);
    }
}
