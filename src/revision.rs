//! Spaced revision ladders, as in chaosprep's targets: each review moves a chapter one rung up
//! and schedules the next one `interval` days later; past the top rung it is finished.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    /// 1, 3, 7, 21, 30 days.
    #[default]
    Standard,
    /// 1, 2, 3, 5, 8, 13 days.
    Fibonacci,
    /// 1, 6, 14, 30, 60 days.
    Supermemo,
}

impl Method {
    pub const ALL: [Self; 3] = [Self::Standard, Self::Fibonacci, Self::Supermemo];

    pub fn intervals(self) -> &'static [i64] {
        match self {
            Self::Standard => &[1, 3, 7, 21, 30],
            Self::Fibonacci => &[1, 2, 3, 5, 8, 13],
            Self::Supermemo => &[1, 6, 14, 30, 60],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Fibonacci => "fibonacci",
            Self::Supermemo => "supermemo",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "standard" | "std" => Some(Self::Standard),
            "fibonacci" | "fib" => Some(Self::Fibonacci),
            "supermemo" | "sm" | "sm2" => Some(Self::Supermemo),
            _ => None,
        }
    }

    /// Days until the review after completing rung `step` (0-based), or `None` when finished.
    pub fn interval_after(self, step: usize) -> Option<i64> {
        self.intervals().get(step).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ladders_end() {
        assert_eq!(Method::Standard.interval_after(0), Some(1));
        assert_eq!(Method::Standard.interval_after(4), Some(30));
        assert_eq!(Method::Standard.interval_after(5), None);
        assert_eq!(Method::Fibonacci.intervals().len(), 6);
        assert_eq!(Method::parse("SM"), Some(Method::Supermemo));
    }
}
