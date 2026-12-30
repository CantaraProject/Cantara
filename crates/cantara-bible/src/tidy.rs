//! What the makers of a file have written between the words.
//!
//! Many files of eBible.org number their verses as English Bibles do, even
//! where the translation does not. Its own number is then written into the
//! text: *[3:20] Euch aber …* in Malachi 4:2. Read as it is, that number would
//! be on a slide, and the passage would be cited as no reader of the
//! translation knows it. So the verse gets its own number back.
//!
//! Others have references and notes among the words, which are left out.

use crate::{PSALMS, Verse};
use std::collections::BTreeMap;

/// As many marks tell that they are the numbers of the translation. A single
/// pair of numbers in brackets can be anything.
const ENOUGH: usize = 100;

/// Brings the verses of a file to the numbers and the words of its
/// translation.
pub(crate) fn tidy(verses: Vec<Verse>) -> Vec<Verse> {
    let marked = verses
        .iter()
        .filter(|verse| next_mark(&verse.text, verse.chapter).is_some())
        .count();
    let verses = if marked >= ENOUGH {
        renumbered(verses)
    } else {
        verses
    };
    verses
        .into_iter()
        .filter_map(|mut verse| {
            verse.text = without_notes(&verse.text);
            (!verse.text.is_empty()).then_some(verse)
        })
        .collect()
}

struct Mark {
    /// Where it is in the text.
    at: std::ops::Range<usize>,
    chapter: u8,
    verse: u8,
}

/// The next number in brackets that can be one of a verse of this chapter or
/// of one beside it: *[32:1]*, *(051-2)*, *(060-2b)*.
fn next_mark(text: &str, near: u8) -> Option<Mark> {
    let mut from = 0;
    while let Some(open) = text[from..].find(['[', '(']) {
        let start = from + open;
        let inside = &text[start + 1..];
        if let Some(close) = inside.find([']', ')'])
            && let Some((chapter, verse)) = numbers(&inside[..close])
            && chapter.abs_diff(near) <= 1
        {
            return Some(Mark {
                at: start..start + 1 + close + 1,
                chapter,
                verse,
            });
        }
        from = start + 1;
    }
    None
}

fn numbers(inside: &str) -> Option<(u8, u8)> {
    let (chapter, verse) = inside.split_once([':', '-'])?;
    // The second half of a verse is still that verse.
    let verse = verse.trim_end_matches(['a', 'b', 'c']);
    let number = |text: &str| -> Option<u8> {
        let digits = text.bytes().all(|byte| byte.is_ascii_digit());
        (digits && !text.is_empty())
            .then(|| text.parse().ok())
            .flatten()
            .filter(|number| *number > 0)
    };
    Some((number(chapter)?, number(verse)?))
}

fn renumbered(verses: Vec<Verse>) -> Vec<Verse> {
    let mut placed: BTreeMap<(u8, u8, u8), Verse> = BTreeMap::new();
    let mut place = |verse: Verse| {
        if verse.text.is_empty() {
            return;
        }
        placed
            .entry((verse.book, verse.chapter, verse.verse))
            // Two halves of one verse.
            .and_modify(|before| {
                before.text = format!("{} {}", before.text, verse.text);
                before.end = before.end.max(verse.end);
            })
            .or_insert(verse);
    };
    for verse in verses {
        let mut rest = verse.text.as_str();
        let mut current = Verse {
            text: String::new(),
            ..verse.clone()
        };
        let mut first = true;
        while let Some(mark) = next_mark(rest, verse.chapter) {
            let before = rest[..mark.at.start].trim();
            if !before.is_empty() {
                current.text = before.to_string();
                place(current.clone());
                first = false;
            }
            current = Verse {
                chapter: mark.chapter,
                verse: mark.verse,
                end: None,
                paragraph: first && verse.paragraph,
                heading: verse.heading.clone().filter(|_| first),
                text: String::new(),
                ..current
            };
            rest = &rest[mark.at.end..];
        }
        current.text = rest.trim().to_string();
        place(current);
    }
    placed.into_values().collect()
}

/// A text without references (*(Lk 4:18)*), the numbers of another Bible
/// (*(H26-34)*) and notes (*{ [\*see Ezra 3,3.] }*).
fn without_notes(text: &str) -> String {
    if !text.contains(['(', '{', '*']) {
        return text.to_string();
    }
    let mut left = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find(['(', '{', '*']) {
        left.push_str(&rest[..open]);
        let from = &rest[open..];
        let end = match from.as_bytes()[0] {
            b'*' => Some(1),
            b'{' => from.find('}').map(|end| end + 1),
            _ => from
                .find(')')
                .filter(|end| is_reference(&from[1..*end]))
                .map(|end| end + 1),
        };
        match end {
            Some(end) => {
                rest = &from[end..];
                // No gap before the sign that follows, nor two of them.
                if rest.starts_with([' ', ',', '.', ';', ':', '!', '?', '।']) || rest.is_empty() {
                    left.truncate(left.trim_end().len());
                }
            }
            None => {
                left.push_str(&from[..1]);
                rest = &from[1..];
            }
        }
    }
    left.push_str(rest);
    left.trim().to_string()
}

/// No text of the Bible has two numbers with a colon between them.
fn is_reference(inside: &str) -> bool {
    if let Some(hebrew) = inside.strip_prefix('H') {
        return numbers(hebrew).is_some();
    }
    let bytes = inside.as_bytes();
    bytes
        .windows(3)
        .any(|three| three[0].is_ascii_digit() && three[1] == b':' && three[2].is_ascii_digit())
}

/// The psalms whose title is a verse of its own in German Bibles, and those
/// where it takes two.
const ONE_TITLE_VERSE: &[u8] = &[
    3, 4, 5, 6, 7, 8, 9, 12, 13, 18, 19, 20, 21, 22, 30, 31, 34, 36, 38, 39, 40, 41, 42, 44, 45,
    46, 47, 48, 49, 53, 55, 56, 57, 58, 59, 61, 62, 63, 64, 65, 67, 68, 69, 70, 75, 76, 77, 80, 81,
    83, 84, 85, 88, 89, 92, 102, 108, 140, 142,
];
const TWO_TITLE_VERSES: &[u8] = &[51, 52, 54, 60];

/// Counts the titles of the psalms in a text that has them in the first verse
/// and does not count them, although the printed Bible does. Where a title
/// ends is not known, so that verse has the numbers of all it holds.
pub(crate) fn count_titles(verses: Vec<Verse>) -> Vec<Verse> {
    let counted = verses
        .iter()
        .any(|verse| (verse.book, verse.chapter, verse.verse) == (PSALMS, 51, 20));
    if counted {
        return verses;
    }
    let mut placed: Vec<Verse> = Vec::with_capacity(verses.len());
    for mut verse in verses {
        let titles = match verse.chapter {
            _ if verse.book != PSALMS => 0,
            psalm if ONE_TITLE_VERSE.contains(&psalm) => 1,
            psalm if TWO_TITLE_VERSES.contains(&psalm) => 2,
            _ => 0,
        };
        if titles > 0 {
            // The last two verses of Psalm 13 are one there.
            if (verse.chapter, verse.verse) == (13, 6)
                && let Some(before) = placed.last_mut()
            {
                before.text = format!("{} {}", before.text, verse.text);
                continue;
            }
            let last = verse.last() + titles;
            if verse.verse > 1 {
                verse.verse += titles;
            }
            verse.end = Some(last).filter(|last| *last > verse.verse);
        }
        placed.push(verse);
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verse(book: u8, chapter: u8, verse: u8, text: &str) -> Verse {
        Verse {
            book,
            chapter,
            verse,
            text: text.into(),
            ..Verse::default()
        }
    }

    fn of(verses: &[Verse]) -> Vec<(u8, u8, &str)> {
        verses
            .iter()
            .map(|verse| (verse.chapter, verse.verse, verse.text.as_str()))
            .collect()
    }

    #[test]
    fn a_verse_gets_the_number_written_in_it() {
        let read = renumbered(vec![
            verse(39, 3, 18, "Und ihr sollt."),
            verse(39, 4, 1, "[3:19] Denn siehe,"),
            verse(
                19,
                51,
                1,
                "Ein Psalm. (051-2) Als Nathan kam: (051-3) O Gott!",
            ),
            verse(19, 13, 5, "(013-6) Ich aber"),
            verse(19, 13, 6, "(013-6b) ich will singen."),
        ]);
        assert_eq!(
            of(&read),
            [
                (13, 6, "Ich aber ich will singen."),
                (51, 1, "Ein Psalm."),
                (51, 2, "Als Nathan kam:"),
                (51, 3, "O Gott!"),
                (3, 18, "Und ihr sollt."),
                (3, 19, "Denn siehe,"),
            ]
        );
    }

    #[test]
    fn a_few_numbers_in_brackets_are_no_numbering() {
        let read = tidy(vec![verse(1, 3, 1, "(3-2) a")]);
        assert_eq!(of(&read), [(3, 1, "(3-2) a")]);
    }

    #[test]
    fn references_and_notes_are_left_out() {
        for (written, left) in [
            ("वचन (लूका 4:18, यशा. 61:1)।", "वचन।"),
            ("(H26-34) Esse furono", "Esse furono"),
            ("for HERRENS Åsyn*; { [*dvs. alt.] }", "for HERRENS Åsyn;"),
            ("Mennesket* i sit Billede", "Mennesket i sit Billede"),
            ("(Sela.) (12 Mann)", "(Sela.) (12 Mann)"),
            ("offen ( und zu", "offen ( und zu"),
        ] {
            assert_eq!(without_notes(written), left);
        }
    }

    #[test]
    fn the_titles_of_the_psalms_are_counted() {
        let read = count_titles(vec![
            verse(19, 13, 5, "a"),
            verse(19, 13, 6, "b"),
            verse(19, 23, 1, "c"),
            verse(19, 51, 1, "d"),
            verse(19, 51, 2, "e"),
        ]);
        assert_eq!(
            of(&read),
            [(13, 6, "a b"), (23, 1, "c"), (51, 1, "d"), (51, 4, "e")]
        );
        assert_eq!(read[2].end, Some(3));
        assert_eq!(read[3].end, None);
        assert_eq!(
            count_titles(vec![verse(19, 51, 20, "x"), verse(19, 3, 1, "y")])[1].end,
            None
        );
    }
}
