//! How a text numbers its verses.
//!
//! In German Bibles, which follow the Hebrew text, the title of a psalm is its
//! first verse, or its first two; in English ones it has no number. Elsewhere
//! chapters begin at another verse: Malachi has three chapters in one and
//! four in the other. The Greek and Latin Bibles, and the Russian one after
//! them, count the psalms themselves differently.
//!
//! No list says which text does what, and texts mix the traditions. So it is
//! found out from each text, place by place, by the number of verses its
//! chapters have. The numbering of the King James Version, which `bibleref`
//! knows, is what all are brought to.

use crate::{Bible, PSALMS};
use bibleref::bible::{get_bible_book_by_number, validate};

/// A place in the numbering of the King James Version: chapter and verse,
/// zero being the title of a psalm. The first and the last one a verse of
/// another text stands for.
pub type Place = (u8, u8);

/// Verses `from..=to` of `chapter` are the ones from `english` on.
struct Moved {
    chapter: u8,
    from: u8,
    to: u8,
    english: Place,
    /// How many more verses of the English numbering each of them holds.
    more: u8,
}

const fn moved(chapter: u8, from: u8, to: u8, english_chapter: u8, english_verse: u8) -> Moved {
    Moved {
        chapter,
        from,
        to,
        english: (english_chapter, english_verse),
        more: 0,
    }
}

/// A place where texts begin a chapter at different verses.
struct Region {
    book: u8,
    /// The chapter whose length tells, and how long it is where the verses
    /// are moved.
    chapter: u8,
    length: u8,
    moved: &'static [Moved],
}

const LAST: u8 = u8::MAX;

#[rustfmt::skip]
const REGIONS: &[Region] = &[
    Region { book: 1, chapter: 31, length: 54, moved: &[moved(32, 1, 1, 31, 55), moved(32, 2, LAST, 32, 1)] },
    Region { book: 2, chapter: 7, length: 29, moved: &[moved(7, 26, LAST, 8, 1), moved(8, 1, LAST, 8, 5)] },
    Region { book: 2, chapter: 21, length: 37, moved: &[moved(21, 37, LAST, 22, 1), moved(22, 1, LAST, 22, 2)] },
    Region { book: 3, chapter: 5, length: 26, moved: &[moved(5, 20, LAST, 6, 1), moved(6, 1, LAST, 6, 8)] },
    Region { book: 4, chapter: 16, length: 35, moved: &[moved(17, 1, 15, 16, 36), moved(17, 16, LAST, 17, 1)] },
    Region { book: 4, chapter: 29, length: 39, moved: &[moved(30, 1, 1, 29, 40), moved(30, 2, LAST, 30, 1)] },
    Region { book: 5, chapter: 12, length: 31, moved: &[moved(13, 1, 1, 12, 32), moved(13, 2, LAST, 13, 1)] },
    Region { book: 5, chapter: 22, length: 29, moved: &[moved(23, 1, 1, 22, 30), moved(23, 2, LAST, 23, 1)] },
    Region { book: 5, chapter: 28, length: 69, moved: &[moved(28, 69, LAST, 29, 1), moved(29, 1, LAST, 29, 2)] },
    Region { book: 9, chapter: 21, length: 16, moved: &[moved(21, 1, 1, 20, 42), moved(21, 2, LAST, 21, 1)] },
    Region { book: 9, chapter: 23, length: 28, moved: &[moved(24, 1, 1, 23, 29), moved(24, 2, LAST, 24, 1)] },
    Region { book: 10, chapter: 18, length: 32, moved: &[moved(19, 1, 1, 18, 33), moved(19, 2, LAST, 19, 1)] },
    Region { book: 11, chapter: 4, length: 20, moved: &[moved(5, 1, 14, 4, 21), moved(5, 15, LAST, 5, 1)] },
    Region { book: 11, chapter: 22, length: 54, moved: &[moved(22, 44, 44, 22, 43), moved(22, 45, LAST, 22, 44)] },
    Region { book: 12, chapter: 11, length: 20, moved: &[moved(12, 1, 1, 11, 21), moved(12, 2, LAST, 12, 1)] },
    Region { book: 13, chapter: 5, length: 41, moved: &[moved(5, 27, LAST, 6, 1), moved(6, 1, LAST, 6, 16)] },
    Region { book: 13, chapter: 12, length: 41, moved: &[moved(12, 5, 5, 12, 4), moved(12, 6, LAST, 12, 5)] },
    Region { book: 14, chapter: 1, length: 18, moved: &[moved(1, 18, LAST, 2, 1), moved(2, 1, LAST, 2, 2)] },
    Region { book: 14, chapter: 13, length: 23, moved: &[moved(13, 23, LAST, 14, 1), moved(14, 1, LAST, 14, 2)] },
    Region { book: 16, chapter: 3, length: 38, moved: &[moved(3, 33, LAST, 4, 1), moved(4, 1, LAST, 4, 7)] },
    Region { book: 16, chapter: 9, length: 37, moved: &[moved(10, 1, 1, 9, 38), moved(10, 2, LAST, 10, 1)] },
    Region { book: 18, chapter: 40, length: 32, moved: &[moved(40, 25, LAST, 41, 1), moved(41, 1, LAST, 41, 9)] },
    Region { book: 21, chapter: 4, length: 17, moved: &[moved(4, 17, LAST, 5, 1), moved(5, 1, LAST, 5, 2)] },
    Region { book: 22, chapter: 6, length: 12, moved: &[moved(7, 1, 1, 6, 13), moved(7, 2, LAST, 7, 1)] },
    Region { book: 23, chapter: 8, length: 23, moved: &[moved(8, 23, LAST, 9, 1), moved(9, 1, LAST, 9, 2)] },
    // The end of 63:19 is the beginning of the next chapter in English.
    Region { book: 23, chapter: 64, length: 11, moved: &[moved(64, 1, LAST, 64, 2)] },
    Region { book: 24, chapter: 8, length: 23, moved: &[moved(8, 23, LAST, 9, 1), moved(9, 1, LAST, 9, 2)] },
    Region { book: 26, chapter: 20, length: 44, moved: &[moved(21, 1, 5, 20, 45), moved(21, 6, LAST, 21, 1)] },
    Region { book: 27, chapter: 3, length: 33, moved: &[moved(3, 31, LAST, 4, 1), moved(4, 1, LAST, 4, 4)] },
    Region { book: 27, chapter: 5, length: 30, moved: &[moved(6, 1, 1, 5, 31), moved(6, 2, LAST, 6, 1)] },
    Region { book: 28, chapter: 1, length: 9, moved: &[moved(2, 1, 2, 1, 10), moved(2, 3, LAST, 2, 1)] },
    Region { book: 28, chapter: 11, length: 11, moved: &[moved(12, 1, 1, 11, 12), moved(12, 2, LAST, 12, 1)] },
    Region { book: 28, chapter: 13, length: 15, moved: &[moved(14, 1, 1, 13, 16), moved(14, 2, LAST, 14, 1)] },
    Region { book: 29, chapter: 2, length: 27, moved: &[moved(3, 1, LAST, 2, 28), moved(4, 1, LAST, 3, 1)] },
    Region { book: 32, chapter: 1, length: 16, moved: &[moved(2, 1, 1, 1, 17), moved(2, 2, LAST, 2, 1)] },
    Region { book: 33, chapter: 4, length: 14, moved: &[moved(4, 14, LAST, 5, 1), moved(5, 1, LAST, 5, 2)] },
    Region { book: 34, chapter: 1, length: 14, moved: &[moved(2, 1, 1, 1, 15), moved(2, 2, LAST, 2, 1)] },
    Region { book: 38, chapter: 1, length: 17, moved: &[moved(2, 1, 4, 1, 18), moved(2, 5, LAST, 2, 1)] },
    Region { book: 39, chapter: 3, length: 24, moved: &[moved(3, 19, LAST, 4, 1)] },
    // The greeting of all the saints is part of the verse before it.
    Region { book: 47, chapter: 13, length: 13, moved: &[
        Moved { chapter: 13, from: 12, to: 12, english: (13, 12), more: 1 },
        moved(13, 13, LAST, 13, 14),
    ] },
];

/// How one text numbers its verses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Numbering {
    /// Which of the [`REGIONS`] are moved in this text.
    regions: Vec<usize>,
    /// Whether the psalms are counted as in the Greek and Latin Bibles.
    greek_psalms: bool,
    /// How many verses the title of each psalm takes, by the text's own
    /// number of the psalm.
    titles: Vec<u8>,
}

impl Numbering {
    pub(crate) fn of(bible: &Bible) -> Numbering {
        let regions = REGIONS
            .iter()
            .enumerate()
            .filter(|(_, region)| {
                let found = bible.last_verse(region.book, region.chapter);
                let english = verses_of(region.book, region.chapter);
                found > 0 && found.abs_diff(region.length) < found.abs_diff(english)
            })
            .map(|(index, _)| index)
            .collect();

        // Psalms 9 and 10 are one there, twice as long as the ninth is here.
        let greek_psalms = bible.last_verse(PSALMS, 9) >= 38;
        let mut titles: Vec<u8> = (0..=150)
            .map(|psalm| {
                let found = bible.last_verse(PSALMS, psalm);
                let expected = match english_psalm(psalm, greek_psalms) {
                    Some(parts) => parts.length,
                    None => return 0,
                };
                found.saturating_sub(expected).min(2)
            })
            .collect();
        // Where titles are counted, the last two verses of Psalm 13 are one,
        // which makes it as long as without.
        let thirteen = if greek_psalms { 12 } else { 13 };
        if titles[3] == 1 && titles[4] == 1 && bible.last_verse(PSALMS, thirteen) == 6 {
            titles[usize::from(thirteen)] = 1;
        }

        Numbering {
            regions,
            greek_psalms,
            titles,
        }
    }

    /// The verses a verse of this text stands for in the numbering of the
    /// King James Version.
    pub fn english(&self, book: u8, chapter: u8, verse: u8) -> (Place, Place) {
        if book == PSALMS {
            return self.english_psalm(chapter, verse);
        }
        for moved in self
            .regions
            .iter()
            .filter_map(|index| REGIONS.get(*index))
            .filter(|region| region.book == book)
            .flat_map(|region| region.moved)
        {
            if moved.chapter == chapter && (moved.from..=moved.to).contains(&verse) {
                let place = (moved.english.0, moved.english.1 + (verse - moved.from));
                return (place, (place.0, place.1 + moved.more));
            }
        }
        ((chapter, verse), (chapter, verse))
    }

    fn english_psalm(&self, psalm: u8, verse: u8) -> (Place, Place) {
        let title = self.titles.get(usize::from(psalm)).copied().unwrap_or(0);
        let Some(parts) = english_psalm(psalm, self.greek_psalms) else {
            return ((psalm, verse), (psalm, verse));
        };
        let without_title = verse.saturating_sub(title);
        let place = if without_title == 0 {
            (parts.first.0, 0)
        } else if without_title <= parts.verses_in_first {
            (parts.first.0, parts.first.1 + without_title)
        } else {
            (parts.first.0 + 1, without_title - parts.verses_in_first)
        };
        // Psalm 13:6 is 13:5-6 there.
        let last = if place == (13, 5) && title == 1 {
            (13, 6)
        } else {
            place
        };
        (place, last)
    }
}

/// Where a psalm begins in the English numbering.
struct PsalmParts {
    /// The psalm, and the verses of it that belong to the one before.
    first: Place,
    /// How many verses belong to this English psalm; the rest is the next.
    verses_in_first: u8,
    /// How many verses there are in all, without a title.
    length: u8,
}

fn english_psalm(psalm: u8, greek: bool) -> Option<PsalmParts> {
    let whole = |psalm: u8| PsalmParts {
        first: (psalm, 0),
        verses_in_first: LAST,
        length: verses_of(PSALMS, psalm),
    };
    let part = |psalm: u8, skipped: u8, length: u8| PsalmParts {
        first: (psalm, skipped),
        verses_in_first: LAST,
        length,
    };
    let two = |psalm: u8| PsalmParts {
        first: (psalm, 0),
        verses_in_first: verses_of(PSALMS, psalm),
        length: verses_of(PSALMS, psalm) + verses_of(PSALMS, psalm + 1),
    };
    Some(match (psalm, greek) {
        (0 | 151.., _) => return None,
        (_, false) | (1..=8 | 148..=150, true) => whole(psalm),
        (9, true) => two(9),
        (10..=112, true) => whole(psalm + 1),
        (113, true) => two(114),
        (114, true) => part(116, 0, 9),
        (115, true) => part(116, 9, 10),
        (116..=145, true) => whole(psalm + 1),
        (146, true) => part(147, 0, 11),
        (147, true) => part(147, 11, 9),
    })
}

/// The number of verses of a chapter in the English numbering; zero if there
/// is no such chapter.
pub fn verses_of(book: u8, chapter: u8) -> u8 {
    get_bible_book_by_number(book)
        .and_then(|book| validate::get_number_of_verses(&book, &chapter).ok())
        .unwrap_or(0)
}

/// The number of chapters of a book in the English numbering.
pub fn chapters_of(book: u8) -> u8 {
    get_bible_book_by_number(book)
        .map(|book| validate::get_number_of_chapters(&book))
        .unwrap_or(0)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Translation, Verse};
    use std::collections::{BTreeMap, HashSet};

    /// A text whose chapters are as long as in English, except for some.
    pub(crate) fn bible_with(lengths: &[(u8, u8, u8)]) -> Bible {
        let mut verses = Vec::new();
        for book in 1..=66 {
            let mut chapters: BTreeMap<u8, u8> = (1..=chapters_of(book))
                .map(|chapter| (chapter, verses_of(book, chapter)))
                .collect();
            for (_, chapter, length) in lengths.iter().filter(|(b, _, _)| *b == book) {
                chapters.insert(*chapter, *length);
            }
            for (chapter, length) in chapters {
                verses.extend((1..=length).map(|verse| Verse {
                    book,
                    chapter,
                    verse,
                    text: format!("{book} {chapter} {verse}."),
                    ..Verse::default()
                }));
            }
        }
        Bible::new(Translation::default(), BTreeMap::new(), verses)
    }

    /// The psalms whose title is one verse in the Hebrew numbering, and those
    /// where it is two.
    const ONE: &[u8] = &[
        3, 4, 5, 6, 7, 8, 9, 12, 18, 19, 20, 21, 22, 30, 31, 34, 36, 38, 39, 40, 41, 42, 44, 45,
        46, 47, 48, 49, 53, 55, 56, 57, 58, 59, 61, 62, 63, 64, 65, 67, 68, 69, 70, 75, 76, 77, 80,
        81, 83, 84, 85, 88, 89, 92, 102, 108, 140, 142,
    ];
    const TWO: &[u8] = &[51, 52, 54, 60];

    /// The numbering of the Hebrew text, which the German Bibles have.
    pub(crate) fn hebrew() -> Bible {
        let mut lengths: Vec<(u8, u8, u8)> = Vec::new();
        for psalm in ONE {
            lengths.push((PSALMS, *psalm, verses_of(PSALMS, *psalm) + 1));
        }
        for psalm in TWO {
            lengths.push((PSALMS, *psalm, verses_of(PSALMS, *psalm) + 2));
        }
        lengths.extend([
            (1, 31, 54),
            (1, 32, 33),
            (2, 7, 29),
            (2, 8, 28),
            (2, 21, 37),
            (2, 22, 30),
            (3, 5, 26),
            (3, 6, 23),
            (4, 16, 35),
            (4, 17, 28),
            (4, 29, 39),
            (4, 30, 17),
            (5, 12, 31),
            (5, 13, 19),
            (5, 22, 29),
            (5, 23, 26),
            (5, 28, 69),
            (5, 29, 28),
            (9, 21, 16),
            (9, 23, 28),
            (9, 24, 23),
            (10, 18, 32),
            (10, 19, 44),
            (11, 4, 20),
            (11, 5, 32),
            (11, 22, 54),
            (12, 11, 20),
            (12, 12, 22),
            (13, 5, 41),
            (13, 6, 66),
            (13, 12, 41),
            (14, 1, 18),
            (14, 2, 17),
            (14, 13, 23),
            (14, 14, 14),
            (16, 3, 38),
            (16, 4, 17),
            (16, 9, 37),
            (16, 10, 40),
            (18, 40, 32),
            (18, 41, 26),
            (21, 4, 17),
            (21, 5, 19),
            (22, 6, 12),
            (22, 7, 14),
            (23, 8, 23),
            (23, 9, 20),
            (23, 64, 11),
            (24, 8, 23),
            (24, 9, 25),
            (26, 20, 44),
            (26, 21, 37),
            (27, 3, 33),
            (27, 4, 34),
            (27, 5, 30),
            (27, 6, 29),
            (28, 1, 9),
            (28, 2, 25),
            (28, 11, 11),
            (28, 12, 15),
            (28, 13, 15),
            (28, 14, 10),
            (29, 2, 27),
            (29, 3, 5),
            (29, 4, 21),
            (32, 1, 16),
            (32, 2, 11),
            (33, 4, 14),
            (33, 5, 14),
            (34, 1, 14),
            (34, 2, 14),
            (38, 1, 17),
            (38, 2, 17),
            (39, 3, 24),
            (39, 4, 0),
            (47, 13, 13),
        ]);
        bible_with(&lengths)
    }

    fn english(bible: &Bible, book: u8, chapter: u8, verse: u8) -> Place {
        bible.numbering().english(book, chapter, verse).0
    }

    #[test]
    fn an_english_text_is_left_as_it_is() {
        let bible = bible_with(&[]);
        assert!(bible.numbering().regions.is_empty());
        for verse in bible.verses() {
            let place = (verse.chapter, verse.verse);
            assert_eq!(
                bible
                    .numbering()
                    .english(verse.book, verse.chapter, verse.verse),
                (place, place)
            );
        }
    }

    /// No verse gets lost and none is made up, whatever place it moves to.
    #[test]
    fn every_verse_of_the_hebrew_numbering_has_its_place() {
        let bible = hebrew();
        assert_eq!(bible.numbering().regions.len(), REGIONS.len());
        for book in 1..=66 {
            let mut reached = HashSet::new();
            for verse in bible.book(book) {
                let (first, last) = bible.numbering().english(book, verse.chapter, verse.verse);
                assert_eq!(first.0, last.0);
                reached.extend((first.1..=last.1).map(|v| (first.0, v)));
            }
            for chapter in 1..=chapters_of(book) {
                for verse in 1..=verses_of(book, chapter) {
                    let whole = reached.remove(&(chapter, verse));
                    // The end of Isaiah 63:19 in Hebrew.
                    assert!(
                        whole || (book, chapter, verse) == (23, 64, 1),
                        "{book} {chapter}:{verse}"
                    );
                }
            }
            reached.retain(|(_, verse)| *verse > 0);
            assert!(reached.is_empty(), "{book}: {reached:?}");
        }
    }

    #[test]
    fn the_places_people_know() {
        let bible = hebrew();
        assert_eq!(english(&bible, PSALMS, 51, 1), (51, 0));
        assert_eq!(english(&bible, PSALMS, 51, 2), (51, 0));
        assert_eq!(english(&bible, PSALMS, 51, 12), (51, 10));
        assert_eq!(english(&bible, PSALMS, 23, 1), (23, 1));
        assert_eq!(english(&bible, PSALMS, 8, 2), (8, 1));
        assert_eq!(english(&bible, 23, 9, 5), (9, 6));
        assert_eq!(english(&bible, 33, 5, 1), (5, 2));
        assert_eq!(english(&bible, 39, 3, 20), (4, 2));
        assert_eq!(english(&bible, 29, 3, 1), (2, 28));
        assert_eq!(english(&bible, 47, 13, 13), (13, 14));
        assert_eq!(bible.numbering().english(PSALMS, 13, 6), ((13, 5), (13, 6)));
    }

    /// As in the Russian Synodal Bible.
    #[test]
    fn psalms_counted_the_greek_way() {
        let mut lengths = vec![(PSALMS, 9, 39), (PSALMS, 113, 26), (PSALMS, 114, 9)];
        lengths.extend([(PSALMS, 115, 10), (PSALMS, 146, 11), (PSALMS, 147, 9)]);
        for psalm in (10..=112).chain(116..=145) {
            lengths.push((PSALMS, psalm, verses_of(PSALMS, psalm + 1)));
        }
        lengths.push((PSALMS, 50, 21));
        let bible = bible_with(&lengths);
        assert_eq!(english(&bible, PSALMS, 22, 1), (23, 1));
        assert_eq!(english(&bible, PSALMS, 50, 12), (51, 10));
        assert_eq!(english(&bible, PSALMS, 9, 1), (9, 0));
        assert_eq!(english(&bible, PSALMS, 9, 22), (10, 1));
        assert_eq!(english(&bible, PSALMS, 113, 9), (115, 1));
        assert_eq!(english(&bible, PSALMS, 115, 1), (116, 10));
        assert_eq!(english(&bible, PSALMS, 147, 1), (147, 12));
        assert_eq!(english(&bible, PSALMS, 118, 105), (119, 105));
        assert_eq!(english(&bible, PSALMS, 150, 6), (150, 6));
    }
}
