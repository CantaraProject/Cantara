//! A passage in one or several translations, verse beside verse.
//!
//! It holds its text itself. A running order that is opened on another
//! computer, or after a translation has been removed, shows what it showed
//! before.

use crate::{
    Bible, Verse,
    reference::{self, Stretch},
};
use serde::{Deserialize, Serialize};

/// How several translations share a slide.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    #[default]
    SideBySide,
    Stacked,
}

/// What is shown besides the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Display {
    pub layout: Layout,
    /// The reference below the text, for each translation as it counts.
    pub reference: bool,
    /// The name of the translation there.
    pub translation: bool,
    /// The numbers of the verses.
    pub numbers: bool,
    /// The most verses on a slide. Without it, as many as there is room for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_verses: Option<usize>,
    /// Leaves out the square brackets in the text, which mark words the
    /// translators have added. The words stay.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub without_brackets: bool,
}

impl Display {
    /// The text of a verse as it is shown.
    pub fn shown(&self, text: &str) -> String {
        const BRACKETS: [char; 6] = ['[', ']', '［', '］', '⟦', '⟧'];
        if !self.without_brackets || !text.contains(BRACKETS) {
            return text.to_string();
        }
        let mut shown = String::with_capacity(text.len());
        for c in text.chars().filter(|c| !BRACKETS.contains(c)) {
            // A bracket between two spaces would leave both.
            if c != ' ' || !shown.ends_with(' ') {
                shown.push(c);
            }
        }
        shown.trim().to_string()
    }
}

impl Default for Display {
    fn default() -> Self {
        Display {
            layout: Layout::default(),
            reference: true,
            translation: true,
            numbers: true,
            max_verses: None,
            without_brackets: false,
        }
    }
}

/// One of the translations a passage is shown in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Version {
    /// The translation's own `id`.
    pub id: String,
    pub name: String,
    pub abbreviation: String,
    pub language: String,
    /// The reference in the language and the numbering of the translation.
    pub reference: String,
}

/// A verse of a passage, in the numbering of its translation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassageVerse {
    pub chapter: u8,
    /// Zero is the title of a psalm.
    pub verse: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u8>,
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paragraph: bool,
}

/// Verses that say the same, for each of the versions. One of them may have
/// none, or two where another has one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row(pub Vec<Vec<PassageVerse>>);

/// A passage of the Bible, with its text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passage {
    pub versions: Vec<Version>,
    pub rows: Vec<Row>,
    #[serde(default)]
    pub display: Display,
    /// What a slide of its own before the passage says. Empty, there is none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// What stands above the text on every slide.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub heading: String,
}

impl Passage {
    /// Takes a passage out of the translations. The stretch is in the
    /// numbering of the first; the others are asked for the same text,
    /// wherever they have it. Those that do not have it are left out.
    ///
    /// Nothing, if there is no such passage in the first.
    pub fn of(bibles: &[&Bible], stretch: Stretch, display: Display) -> Option<Passage> {
        let (first, _) = bibles.split_first()?;
        let stretch = stretch.within(first)?;
        let numbering = first.numbering();
        let wanted: Vec<(Position, Position)> = verses_of(first, &stretch)
            .map(|verse| place_of(numbering, verse))
            .collect();
        let start = wanted.iter().map(|(from, _)| *from).min()?;
        let end = wanted.iter().map(|(_, to)| *to).max()?;

        let mut versions = Vec::new();
        // Every verse with the version it is of and where it belongs.
        let mut found: Vec<(Position, Position, usize, PassageVerse)> = Vec::new();
        for (index, bible) in bibles.iter().enumerate() {
            let verses: Vec<&Verse> = if index == 0 {
                verses_of(bible, &stretch).collect()
            } else {
                bible
                    .book(stretch.book)
                    .iter()
                    .filter(|verse| {
                        let (from, to) = place_of(bible.numbering(), verse);
                        from <= end && to >= start
                    })
                    .collect()
            };
            let (Some(from), Some(to)) = (verses.first(), verses.last()) else {
                continue;
            };
            versions.push(Version {
                id: bible.translation.id.clone(),
                name: bible.translation.long_name().to_string(),
                abbreviation: bible.translation.short_name().to_string(),
                language: bible.translation.language.clone(),
                reference: reference::cite(
                    bible,
                    &Stretch {
                        book: stretch.book,
                        from: (from.chapter, from.verse),
                        to: (to.chapter, to.last()),
                    },
                ),
            });
            for verse in verses {
                let (from, to) = place_of(bible.numbering(), verse);
                found.push((
                    from,
                    to,
                    versions.len() - 1,
                    PassageVerse {
                        chapter: verse.chapter,
                        verse: verse.verse,
                        end: verse.end,
                        text: verse.text.clone(),
                        paragraph: verse.paragraph,
                    },
                ));
            }
        }

        // What overlaps is one row. The sort keeps the order within a version.
        found.sort_by_key(|(from, _, _, _)| *from);
        let mut rows: Vec<(Position, Row)> = Vec::new();
        for (from, to, version, verse) in found {
            if rows.last().is_none_or(|(end, _)| from > *end) {
                rows.push((to, Row(vec![Vec::new(); versions.len()])));
            }
            if let Some((end, row)) = rows.last_mut() {
                *end = to.max(*end);
                row.0[version].push(verse);
            }
        }
        Some(Passage {
            versions,
            rows: rows.into_iter().map(|(_, row)| row).collect(),
            display,
            ..Passage::default()
        })
    }

    /// The reference as the first translation has it: what the passage is
    /// called.
    pub fn name(&self) -> &str {
        self.versions
            .first()
            .map_or("", |version| version.reference.as_str())
    }

    /// Whether the verses are of more than one chapter, in a version.
    pub(crate) fn crosses_chapters(&self, version: usize) -> bool {
        let mut chapters = self
            .rows
            .iter()
            .flat_map(|row| row.0.get(version).into_iter().flatten())
            .map(|verse| verse.chapter);
        let first = chapters.next();
        chapters.any(|chapter| Some(chapter) != first)
    }
}

/// Chapter and verse as one number, in order.
type Position = u32;

fn place_of(numbering: &crate::versification::Numbering, verse: &Verse) -> (Position, Position) {
    let position = |(chapter, verse): (u8, u8)| u32::from(chapter) * 1000 + u32::from(verse);
    let (from, _) = numbering.english(verse.book, verse.chapter, verse.verse);
    let (_, to) = numbering.english(verse.book, verse.chapter, verse.last());
    (position(from), position(to))
}

fn verses_of<'a>(bible: &'a Bible, stretch: &Stretch) -> impl Iterator<Item = &'a Verse> {
    let (from, to) = (stretch.from, stretch.to);
    bible.book(stretch.book).iter().filter(move |verse| {
        (verse.chapter, verse.last()) >= from && (verse.chapter, verse.verse) <= to
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::parse;
    use crate::versification::tests::{bible_with, hebrew};

    fn named(mut bible: Bible, id: &str, language: &str) -> Bible {
        bible.translation.id = id.into();
        bible.translation.language = language.into();
        bible
    }

    fn numbers(passage: &Passage, version: usize) -> Vec<Vec<(u8, u8)>> {
        passage
            .rows
            .iter()
            .map(|row| {
                row.0[version]
                    .iter()
                    .map(|v| (v.chapter, v.verse))
                    .collect()
            })
            .collect()
    }

    fn passage(bibles: &[&Bible], typed: &str) -> Passage {
        let stretch = parse(typed, bibles[0]).unwrap();
        Passage::of(bibles, stretch, Display::default()).unwrap()
    }

    #[test]
    fn square_brackets_are_left_out_where_wanted() {
        let text = "Und [es] war [ sehr ] gut (wirklich). ［A］ ⟦B⟧ [C]";
        let mut display = Display::default();
        assert_eq!(display.shown(text), text);
        display.without_brackets = true;
        assert_eq!(display.shown(text), "Und es war sehr gut (wirklich). A B C");
    }

    #[test]
    fn a_psalm_is_found_where_each_translation_has_it() {
        let german = named(hebrew(), "LUT", "de");
        let english = named(bible_with(&[]), "KJV", "en");
        let both = passage(&[&german, &english], "Psalm 51,3-4");
        assert_eq!(both.versions[0].reference, "Psalm\u{a0}51,3–4");
        assert_eq!(both.versions[1].reference, "Psalm\u{a0}51:1–2");
        assert_eq!(numbers(&both, 0), [[(51, 3)], [(51, 4)]]);
        assert_eq!(numbers(&both, 1), [[(51, 1)], [(51, 2)]]);

        let other_way = passage(&[&english, &german], "Psalm 51:1-2");
        assert_eq!(numbers(&other_way, 1), [[(51, 3)], [(51, 4)]]);
        assert_eq!(other_way.versions[1].reference, "Psalm\u{a0}51,3–4");
    }

    #[test]
    fn a_title_without_a_partner_stands_beside_nothing() {
        let german = named(hebrew(), "LUT", "de");
        let english = named(bible_with(&[]), "KJV", "en");
        let both = passage(&[&german, &english], "Psalm 51,1-3");
        assert_eq!(numbers(&both, 0), [vec![(51, 1), (51, 2)], vec![(51, 3)]]);
        assert_eq!(numbers(&both, 1), [vec![], vec![(51, 1)]]);
    }

    #[test]
    fn a_passage_may_be_in_another_chapter() {
        let german = named(hebrew(), "LUT", "de");
        let english = named(bible_with(&[]), "KJV", "en");
        let both = passage(&[&german, &english], "Maleachi 3,18-20");
        assert_eq!(numbers(&both, 1), [[(3, 18)], [(4, 1)], [(4, 2)]]);
        assert_eq!(both.versions[1].reference, "Malachi\u{a0}3:18–4:2");
        assert!(both.crosses_chapters(1) && !both.crosses_chapters(0));
    }

    #[test]
    fn verses_that_were_joined_share_a_row() {
        let english = named(bible_with(&[]), "KJV", "en");
        let mut verses: Vec<Verse> = english.verses().to_vec();
        verses.retain(|v| (v.book, v.chapter, v.verse) != (43, 3, 17));
        for verse in &mut verses {
            if (verse.book, verse.chapter, verse.verse) == (43, 3, 16) {
                verse.end = Some(17);
            }
        }
        let joined = named(
            Bible::new(Default::default(), Default::default(), verses),
            "NEW",
            "en",
        );
        let both = passage(&[&english, &joined], "John 3:16-18");
        assert_eq!(numbers(&both, 0), [vec![(3, 16), (3, 17)], vec![(3, 18)]]);
        assert_eq!(numbers(&both, 1), [vec![(3, 16)], vec![(3, 18)]]);
        // Asked for its second half, it is there as a whole.
        let second = passage(&[&joined], "John 3:17");
        assert_eq!(second.versions[0].reference, "John\u{a0}3:16–17");
    }

    #[test]
    fn a_translation_without_the_book_is_left_out() {
        let english = named(bible_with(&[]), "KJV", "en");
        let testament: Vec<Verse> = english
            .verses()
            .iter()
            .filter(|v| v.book > 39)
            .cloned()
            .collect();
        let testament = named(
            Bible::new(Default::default(), Default::default(), testament),
            "NT",
            "en",
        );
        let found = passage(&[&english, &testament], "Genesis 1:1");
        assert_eq!(found.versions.len(), 1);
        assert_eq!(found.rows[0].0.len(), 1);
    }
}
