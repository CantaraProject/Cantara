//! Bible texts for Cantara: reading them, finding a passage in several
//! translations at once, and dividing it into slides.
//!
//! What this crate does not do is know anything about files, screens or the
//! user interface. It is given bytes and gives back values, so that the
//! program, the browser build and the tests use it the same way.
//!
//! # Where the parts come from
//!
//! * The names of the books, the way a language writes a reference and the
//!   number of verses in a chapter come from the `bibleref` crate.
//! * The readers for OSIS, USFM and JSON and the list of freely available
//!   translations were taken over from Logosia by the same author and carried
//!   on here: they also keep the titles of the psalms, headings, paragraphs
//!   and verses that were joined by the translators.
//!
//! # Numbering
//!
//! Translations do not number their verses alike. The numbering of the King
//! James Version is the one everything is compared by; [`versification`] says
//! how a particular text differs from it.

pub mod breaking;
mod builder;
pub mod catalogue;
pub mod formats;
pub mod passage;
pub mod reference;
pub mod slide;
mod tidy;
pub mod versification;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

/// The number of the psalms among the books of the Bible.
pub const PSALMS: u8 = 19;

/// What is known about a translation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Translation {
    /// What tells this translation from others, such as `LUT1912`.
    pub id: String,
    /// The full name, in the language of the translation.
    pub name: String,
    /// The short name shown where there is little room.
    pub abbreviation: String,
    /// The language as a BCP 47 code. Empty if it is not known.
    pub language: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
}

impl Translation {
    /// The short name, or whatever else there is to call it by.
    pub fn short_name(&self) -> &str {
        [&self.abbreviation, &self.id, &self.name]
            .into_iter()
            .find(|name| !name.is_empty())
            .map_or("", String::as_str)
    }

    /// The full name, or whatever else there is to call it by.
    pub fn long_name(&self) -> &str {
        [&self.name, &self.abbreviation, &self.id]
            .into_iter()
            .find(|name| !name.is_empty())
            .map_or("", String::as_str)
    }
}

/// One verse, numbered the way its translation does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verse {
    #[serde(rename = "book_num")]
    pub book: u8,
    pub chapter: u8,
    /// Zero is the title of a psalm in a translation that does not number it.
    pub verse: u8,
    /// The last verse, if the translators have joined several into one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u8>,
    pub text: String,
    /// Whether a paragraph begins here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paragraph: bool,
    /// The heading above this verse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
}

impl Verse {
    /// The last number this verse goes by, usually the only one.
    pub fn last(&self) -> u8 {
        self.end.unwrap_or(self.verse).max(self.verse)
    }
}

/// A translation with its whole text.
#[derive(Clone, Debug, PartialEq)]
pub struct Bible {
    pub translation: Translation,
    /// What the translation itself calls its books.
    pub book_names: BTreeMap<u8, String>,
    verses: Vec<Verse>,
    chapters: HashMap<(u8, u8), Range<usize>>,
    numbering: versification::Numbering,
}

impl Bible {
    /// Puts a text together. Verses of books outside the 66 are left out.
    pub fn new(
        translation: Translation,
        book_names: BTreeMap<u8, String>,
        mut verses: Vec<Verse>,
    ) -> Bible {
        verses.retain(|verse| (1..=66).contains(&verse.book) && verse.chapter > 0);
        verses.sort_by_key(|verse| (verse.book, verse.chapter, verse.verse));

        let mut chapters: HashMap<(u8, u8), Range<usize>> = HashMap::new();
        for (index, verse) in verses.iter().enumerate() {
            chapters
                .entry((verse.book, verse.chapter))
                .and_modify(|range| range.end = index + 1)
                .or_insert(index..index + 1);
        }
        let mut bible = Bible {
            translation,
            book_names,
            verses,
            chapters,
            numbering: versification::Numbering::default(),
        };
        bible.numbering = versification::Numbering::of(&bible);
        bible
    }

    pub fn verses(&self) -> &[Verse] {
        &self.verses
    }

    /// How this translation numbers its verses.
    pub fn numbering(&self) -> &versification::Numbering {
        &self.numbering
    }

    /// The verses of a chapter; none if there is no such chapter.
    pub fn chapter(&self, book: u8, chapter: u8) -> &[Verse] {
        self.chapters
            .get(&(book, chapter))
            .map_or(&[], |range| &self.verses[range.clone()])
    }

    /// The verses of a book, in order.
    pub fn book(&self, book: u8) -> &[Verse] {
        let start = self.verses.partition_point(|verse| verse.book < book);
        let end = self.verses.partition_point(|verse| verse.book <= book);
        &self.verses[start..end]
    }

    /// The books there is a text of. A New Testament has only 27.
    pub fn books(&self) -> Vec<u8> {
        (1..=66)
            .filter(|book| !self.book(*book).is_empty())
            .collect()
    }

    /// The chapters of a book there is a text of.
    pub fn chapters_of(&self, book: u8) -> Vec<u8> {
        let mut chapters: Vec<u8> = self.book(book).iter().map(|verse| verse.chapter).collect();
        chapters.dedup();
        chapters
    }

    /// The highest verse number of a chapter, or zero.
    pub fn last_verse(&self, book: u8, chapter: u8) -> u8 {
        self.chapter(book, chapter).last().map_or(0, Verse::last)
    }

    /// What a book is called: the way its language does, else as the
    /// translation itself says.
    pub fn book_name(&self, book: u8) -> String {
        reference::book_name(
            &self.translation.language,
            book,
            self.book_names.get(&book).map(String::as_str),
        )
    }
}
