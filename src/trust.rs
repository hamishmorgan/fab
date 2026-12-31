//! The trust record: the trust level of each path. See `charter/trust-levels.md`.

use anyhow::{Result, bail};

/// A trust level. A higher level needs more approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// A change merges without the owner after the checks and the review pass.
    Standard,
    /// Only the owner approves a change.
    Protected,
}

/// A parsed trust record: a list of rules, each a path pattern and a level.
#[derive(Debug)]
pub struct Record {
    rules: Vec<(String, Level)>,
}

impl Record {
    /// Parses the text of a trust record. A line is a pattern and a level. Empty lines, and lines
    /// that start with `#`, are not rules.
    pub fn parse(text: &str) -> Result<Record> {
        let mut rules = Vec::new();
        for (number, line) in text.lines().enumerate() {
            let mut words = line.split_whitespace();
            let Some(pattern) = words.next() else {
                continue;
            };
            if pattern.starts_with('#') {
                continue;
            }
            let level = match words.next() {
                Some("standard") => Level::Standard,
                Some("protected") => Level::Protected,
                Some(other) => bail!("line {}: unknown trust level {other}", number + 1),
                None => bail!("line {}: the rule has no trust level", number + 1),
            };
            rules.push((pattern.to_string(), level));
        }
        Ok(Record { rules })
    }

    /// The level of a change: the highest level of its paths. A path that no rule matches is
    /// standard. The paths of a change include the old path of each renamed file, so that a rename
    /// out of a protected path is protected.
    pub fn level<'a>(&self, paths: impl IntoIterator<Item = &'a str>) -> Level {
        let mut highest = Level::Standard;
        for path in paths {
            for (pattern, level) in &self.rules {
                if *level > highest && matches(pattern, path) {
                    highest = *level;
                }
            }
        }
        highest
    }
}

/// Whether `path` matches `pattern`, in which `*` matches any text, also `/`. Other characters
/// match only themselves.
fn matches(pattern: &str, path: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = path.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> Record {
        Record::parse(
            "# A comment\ncharter/*   protected\nreview/*  protected\ndocs/*  standard\n\n",
        )
        .unwrap()
    }

    fn level(paths: &[&str]) -> Level {
        record().level(paths.iter().copied())
    }

    #[test]
    fn a_path_has_the_highest_level_of_the_rules_that_match_it() {
        assert_eq!(level(&["README.md"]), Level::Standard);
        assert_eq!(level(&["charter/purpose.md"]), Level::Protected);
        assert_eq!(level(&["charter/a/b.md"]), Level::Protected);
        assert_eq!(level(&["docs/x.md"]), Level::Standard);
    }

    #[test]
    fn a_change_has_the_highest_level_of_its_paths() {
        assert_eq!(level(&["docs/x.md", "review/review.sh"]), Level::Protected);
        assert_eq!(level(&["review/review.sh", "docs/x.md"]), Level::Protected);
        assert_eq!(level(&["README.md", "charter/README.md"]), Level::Protected);
        assert_eq!(level(&[]), Level::Standard);
    }

    #[test]
    fn a_pattern_is_not_a_prefix_or_a_regular_expression() {
        assert_eq!(level(&["xcharter/a.md"]), Level::Standard);
        assert_eq!(level(&["charter"]), Level::Standard);
        let dots = Record::parse("a.md protected").unwrap();
        assert_eq!(dots.level(["a.md"]), Level::Protected);
        assert_eq!(dots.level(["axmd"]), Level::Standard);
    }

    #[test]
    fn a_star_can_be_anywhere_in_a_pattern() {
        let record =
            Record::parse("*.lock protected\nsrc/*/gate.* protected\ntrust protected").unwrap();
        assert_eq!(record.level(["flake.lock"]), Level::Protected);
        assert_eq!(record.level(["flake.lock.md"]), Level::Standard);
        assert_eq!(record.level(["src/a/b/gate.rs"]), Level::Protected);
        assert_eq!(record.level(["src/gate.rs"]), Level::Standard);
        assert_eq!(record.level(["trust"]), Level::Protected);
        assert_eq!(record.level(["trusted"]), Level::Standard);
    }

    #[test]
    fn a_rule_needs_a_known_level() {
        assert!(Record::parse("charter/* secret").is_err());
        assert!(Record::parse("charter/*").is_err());
    }

    #[test]
    fn the_trust_record_of_the_fab_parses() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/trust")).unwrap();
        let record = Record::parse(&text).unwrap();
        assert_eq!(record.level(["charter/purpose.md"]), Level::Protected);
        assert_eq!(record.level(["trust"]), Level::Protected);
        assert_eq!(record.level(["src/gate.rs"]), Level::Protected);
        assert_eq!(record.level(["src/task.rs"]), Level::Protected);
        assert_eq!(record.level(["README.md", "tests/cli.rs"]), Level::Standard);
    }
}
