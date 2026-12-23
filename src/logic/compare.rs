//! Two versions of a text, side by side, and one text made out of both.
//!
//! Used wherever Cantara has two versions of the same element and cannot know
//! which one is meant: a change here and somebody else's on the server, a song
//! that lies in two places and differs, an earlier version from the history.
//! Nothing is ever merged without being asked — where the two differ, somebody
//! says which side is right.

use similar::{ChangeTag, TextDiff};

/// Which side of a difference is wanted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Left,
    Right,
    /// The lines of both, the left ones first: two verses added at the same
    /// place are two verses, not a choice.
    Both,
}

/// A stretch of the two texts.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Hunk {
    /// Lines both have.
    Same(Vec<String>),
    /// Lines that differ. One of the two is empty where the other added
    /// something.
    Different {
        left: Vec<String>,
        right: Vec<String>,
    },
}

/// What two texts have in common and where they part.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Comparison {
    pub hunks: Vec<Hunk>,
}

impl Comparison {
    /// Compares two texts line by line. How their lines end is not a
    /// difference: a file saved on Windows is not another song.
    pub fn of(left: &str, right: &str) -> Self {
        let left: Vec<&str> = left.lines().collect();
        let right: Vec<&str> = right.lines().collect();
        let diff = TextDiff::from_slices(&left, &right);

        let mut hunks: Vec<Hunk> = Vec::new();
        for change in diff.iter_all_changes() {
            let line = change.value().to_string();
            match (change.tag(), hunks.last_mut()) {
                (ChangeTag::Equal, Some(Hunk::Same(lines))) => lines.push(line),
                (ChangeTag::Equal, _) => hunks.push(Hunk::Same(vec![line])),
                (ChangeTag::Delete, Some(Hunk::Different { left, .. })) => left.push(line),
                (ChangeTag::Insert, Some(Hunk::Different { right, .. })) => right.push(line),
                (ChangeTag::Delete, _) => hunks.push(Hunk::Different {
                    left: vec![line],
                    right: Vec::new(),
                }),
                (ChangeTag::Insert, _) => hunks.push(Hunk::Different {
                    left: Vec::new(),
                    right: vec![line],
                }),
            }
        }
        Self { hunks }
    }

    /// How many places the two differ in.
    pub fn differences(&self) -> usize {
        self.hunks
            .iter()
            .filter(|hunk| matches!(hunk, Hunk::Different { .. }))
            .count()
    }

    /// The text that comes out when the differences are settled as `choices`
    /// says, in their order. `None` while one of them is not settled.
    pub fn merged(&self, choices: &[Option<Side>]) -> Option<String> {
        let mut choices = choices.iter().copied();
        let mut lines: Vec<&str> = Vec::new();
        for hunk in &self.hunks {
            match hunk {
                Hunk::Same(same) => lines.extend(same.iter().map(String::as_str)),
                Hunk::Different { left, right } => {
                    let side = choices.next().flatten()?;
                    if side != Side::Right {
                        lines.extend(left.iter().map(String::as_str));
                    }
                    if side != Side::Left {
                        lines.extend(right.iter().map(String::as_str));
                    }
                }
            }
        }
        let mut text = lines.join("\n");
        if !text.is_empty() {
            text.push('\n');
        }
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINE: &str = "#title: Lied\n\nErste Zeile\nZweite Zeile\n\nRefrain\n";
    const THEIRS: &str = "#title: Lied\n\nErste Zeile\nAndere Zeile\n\nRefrain\nNoch einer\n";

    #[test]
    fn test_equal_texts_have_no_differences() {
        assert_eq!(Comparison::of(MINE, MINE).differences(), 0);
        assert_eq!(Comparison::of("", "").differences(), 0);
        assert_eq!(
            Comparison::of(MINE, &MINE.replace('\n', "\r\n")).differences(),
            0
        );
    }

    /// Taking one side everywhere gives exactly that side.
    #[test]
    fn test_either_side_can_be_taken_whole() {
        let comparison = Comparison::of(MINE, THEIRS);

        assert_eq!(comparison.differences(), 2);
        assert_eq!(
            comparison.merged(&[Some(Side::Left); 2]).as_deref(),
            Some(MINE)
        );
        assert_eq!(
            comparison.merged(&[Some(Side::Right); 2]).as_deref(),
            Some(THEIRS)
        );
    }

    #[test]
    fn test_each_difference_is_settled_on_its_own() {
        let comparison = Comparison::of(MINE, THEIRS);

        assert_eq!(
            comparison
                .merged(&[Some(Side::Both), Some(Side::Left)])
                .as_deref(),
            Some("#title: Lied\n\nErste Zeile\nZweite Zeile\nAndere Zeile\n\nRefrain\n")
        );
    }

    /// A text with an open question in it is not one to save.
    #[test]
    fn test_nothing_is_merged_until_everything_is_settled() {
        let comparison = Comparison::of(MINE, THEIRS);

        assert_eq!(comparison.merged(&[]), None);
        assert_eq!(comparison.merged(&[Some(Side::Left), None]), None);
    }
}
