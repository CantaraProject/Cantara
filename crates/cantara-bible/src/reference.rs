//! Naming a passage the way a language does, and understanding what somebody
//! types.
//!
//! The names and the signs are those of `bibleref`. Its own references are
//! not used, because it only allows verses the English numbering has: Psalm
//! 51,21 and Malachi 3,24 are not there.

use crate::Bible;
use bibleref::bible::{
    BibleRange, BibleReference, BibleReferenceRepresentation, get_bible_book_by_number,
};
use bibleref::referencing::language::{ReferenceLanguage, get_language_by_code};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

/// The codes of `bibleref`'s languages, by the primary BCP 47 subtag.
const LANGUAGES: &[(&str, &str)] = &[
    ("cs", "cs"),
    ("de", "de"),
    ("en", "en"),
    ("es", "es"),
    ("fr", "fr"),
    ("hu", "hu"),
    ("id", "id"),
    ("it", "it"),
    ("ja", "ja"),
    ("ko", "ko"),
    ("nl", "nl"),
    ("pl", "pl"),
    ("ru", "ru"),
    ("uk", "uk"),
    ("vi", "vi"),
    ("zh-Hans", "zh_sim"),
    ("zh-Hant", "zh_trad"),
];

/// A single psalm. The names of the books are in the plural, which nobody
/// cites a psalm by.
const PSALM: &[(&str, &str)] = &[
    ("cs", "Žalm"),
    ("da", "Salme"),
    ("de", "Psalm"),
    ("en", "Psalm"),
    ("es", "Salmo"),
    ("fr", "Psaume"),
    ("it", "Salmo"),
    ("nb", "Salme"),
    ("nl", "Psalm"),
    ("pl", "Psalm"),
    ("pt", "Salmo"),
    ("ro", "Psalmul"),
    ("ru", "Псалом"),
    ("uk", "Псалом"),
];

/// Languages `bibleref` does not have that put a comma between chapter and
/// verse. All others have a colon.
const COMMA: &[&str] = &["da", "nb", "nn", "no", "sk", "sl", "hr"];

static KNOWN: LazyLock<HashMap<&'static str, ReferenceLanguage>> = LazyLock::new(|| {
    LANGUAGES
        .iter()
        .filter_map(|(ours, theirs)| Some((*ours, get_language_by_code(theirs)?)))
        .collect()
});

/// The names of the books in each of the languages, long and short, as
/// [`folded`] writes them.
static BOOKS: LazyLock<HashMap<&'static str, HashMap<String, u8>>> = LazyLock::new(|| {
    KNOWN
        .iter()
        .map(|(code, language)| {
            let mut books = HashMap::new();
            // The long names first: a short one never takes the place of one.
            for names in [&language.long_names, &language.short_names] {
                for number in 1..=66 {
                    let Some(book) = get_bible_book_by_number(number) else {
                        continue;
                    };
                    for name in names.get(&book).into_iter().flatten() {
                        books.entry(folded(name)).or_insert(number);
                    }
                }
            }
            (*code, books)
        })
        .collect()
});

/// A name of a book without what nobody heeds when typing: capitals, spaces
/// and dots. *1. Mose* and *1mose* are the same.
fn folded(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace() && *c != '.')
        .flat_map(char::to_lowercase)
        .collect()
}

fn primary(language: &str) -> &str {
    let subtag = language.split(['-', '_']).next().unwrap_or(language);
    if subtag != "zh" {
        return subtag;
    }
    let traditional = ["Hant", "TW", "HK", "MO"]
        .iter()
        .any(|mark| language.contains(mark));
    if traditional { "zh-Hant" } else { "zh-Hans" }
}

fn known(language: &str) -> Option<&'static ReferenceLanguage> {
    KNOWN.get(primary(language))
}

/// What a book is called in a language: as `bibleref` has it, else as the
/// text at hand says, else in English.
pub fn book_name(language: &str, book: u8, own_name: Option<&str>) -> String {
    let named = |language: &str| {
        let book = get_bible_book_by_number(book)?;
        known(language)?.long_names.get(&book)?.first().cloned()
    };
    named(language)
        .or_else(|| own_name.map(|name| as_in_a_sentence(name, language)))
        .or_else(|| named("en"))
        .unwrap_or_default()
}

/// A name as files have it, fit for a reference: *1 MOSEBOG* is *1 Mosebog*,
/// and *1Yohana 1* does not end with the number of the first chapter.
fn as_in_a_sentence(name: &str, language: &str) -> String {
    let name = match name.rsplit_once(' ') {
        Some((before, last))
            if name.starts_with(|c: char| c.is_ascii_digit())
                && before.contains(char::is_alphabetic)
                && last.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            before
        }
        _ => name,
    };
    if name.chars().any(char::is_lowercase) || !name.chars().any(char::is_uppercase) {
        return name.to_string();
    }
    let turkish = primary(language) == "tr";
    let mut in_word = false;
    let mut written = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            c if !in_word => written.push(c),
            'I' if turkish => written.push('ı'),
            'İ' if turkish => written.push('i'),
            c => written.extend(c.to_lowercase()),
        }
        in_word = c.is_alphabetic();
    }
    written
}

/// The language whose names of the books these are, if most of them are.
pub fn language_of(book_names: &BTreeMap<u8, String>) -> Option<&'static str> {
    let matches = |language: &ReferenceLanguage| {
        book_names
            .iter()
            .filter(|(book, name)| {
                get_bible_book_by_number(**book)
                    .and_then(|book| language.long_names.get(&book))
                    .is_some_and(|names| names.iter().any(|known| known == *name))
            })
            .count()
    };
    LANGUAGES
        .iter()
        .filter_map(|(code, _)| Some((*code, matches(KNOWN.get(code)?))))
        .max_by_key(|(_, count)| *count)
        .filter(|(_, count)| *count > 0 && count * 3 >= book_names.len())
        .map(|(code, _)| code)
}

/// A stretch of a book in the numbering of one translation. The verses may be
/// open: the whole chapter then.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stretch {
    pub book: u8,
    /// Chapter and verse of the beginning, zero being the title of a psalm.
    pub from: (u8, u8),
    /// The last verse, itself included.
    pub to: (u8, u8),
}

impl Stretch {
    /// The stretch with its ends put in order and moved to verses there are.
    /// Nothing, if the chapter it begins in does not exist.
    pub fn within(self, bible: &Bible) -> Option<Stretch> {
        let (from, to) = if self.from <= self.to {
            (self.from, self.to)
        } else {
            (self.to, self.from)
        };
        let first = bible.chapter(self.book, from.0).first()?.verse;
        let last_chapter = bible
            .chapters_of(self.book)
            .into_iter()
            .rfind(|c| *c <= to.0)?;
        let end = |chapter: u8| bible.last_verse(self.book, chapter);
        let to = if last_chapter == to.0 {
            (to.0, to.1.min(end(to.0)))
        } else {
            (last_chapter, end(last_chapter))
        };
        let from = (from.0, from.1.clamp(first, end(from.0)));
        Some(Stretch {
            book: self.book,
            from,
            to: to.max(from),
        })
    }

    /// Whether these are whole chapters.
    fn is_whole(&self, bible: &Bible) -> bool {
        // The title a psalm has without a number does not count as missing.
        self.from.1 <= 1 && self.to.1 >= bible.last_verse(self.book, self.to.0)
    }
}

/// The name of a stretch as the language of the translation writes it:
/// *Johannes 3,16–18*, *John 3:16–18*, *约翰福音3：16–18*.
pub fn cite(bible: &Bible, stretch: &Stretch) -> String {
    let language = primary(&bible.translation.language);
    let language_data = known(language);
    let space = language_data.is_none_or(|data| data.space_separation);
    let sign = language_data
        .and_then(|data| data.chapter_vers_delimiters.first().map(String::as_str))
        .unwrap_or(if COMMA.contains(&language) { "," } else { ":" });

    let name = PSALM
        .iter()
        .find(|(code, _)| stretch.book == crate::PSALMS && *code == language)
        .map(|(_, name)| (*name).to_string())
        .unwrap_or_else(|| bible.book_name(stretch.book));

    let (from, to) = (stretch.from, stretch.to);
    let from_verse = from.1.max(1);
    let numbers = if stretch.is_whole(bible) {
        let one_chapter = bible.chapters_of(stretch.book).len() == 1;
        if one_chapter {
            return name;
        }
        if from.0 == to.0 {
            format!("{}", from.0)
        } else {
            format!("{}–{}", from.0, to.0)
        }
    } else if from.0 != to.0 {
        format!("{}{sign}{from_verse}–{}{sign}{}", from.0, to.0, to.1)
    } else if from_verse >= to.1 {
        format!("{}{sign}{from_verse}", from.0)
    } else {
        format!("{}{sign}{from_verse}–{}", from.0, to.1)
    };
    let between = if space { "\u{a0}" } else { "" };
    format!("{name}{between}{numbers}")
}

/// The sign between chapter and verse in a language.
pub fn sign(language: &str) -> &'static str {
    let language = primary(language);
    known(language)
        .and_then(|data| data.chapter_vers_delimiters.first().map(String::as_str))
        .unwrap_or(if COMMA.contains(&language) { "," } else { ":" })
}

/// Reads what somebody has typed: *Joh 3,16-18*, *1. Mose 1*, *Psalm 51:3 –
/// 52:2*, in any language `bibleref` knows or by the name the text itself
/// has. Capitals do not matter. The numbers are those of the text.
pub fn parse(typed: &str, bible: &Bible) -> Option<Stretch> {
    let typed = typed.trim();
    let name_end = typed
        .char_indices()
        .filter(|(_, c)| c.is_alphabetic())
        .map(|(index, c)| index + c.len_utf8())
        .next_back()?;
    let (name, rest) = typed.split_at(name_end);
    let numbers = rest.trim_start_matches('.');

    let stretch = match (book_of(name.trim(), bible), places(numbers)) {
        (Some(book), Some((from, to))) => Stretch { book, from, to },
        // Letters among the numbers, as in Korean.
        _ => by_bibleref(typed)?,
    };
    stretch.within(bible)
}

fn book_of(name: &str, bible: &Bible) -> Option<u8> {
    let name = folded(name);
    // The singular of the psalms is ours.
    if PSALM.iter().any(|(_, psalm)| folded(psalm) == name) {
        return Some(crate::PSALMS);
    }
    // Not with `bibleref::parse`, which takes *Rom* and refuses *rom*. What is
    // short for two books is that of the language at hand.
    let own_language = primary(&bible.translation.language);
    let book = std::iter::once(own_language)
        .chain(LANGUAGES.iter().map(|(code, _)| *code))
        .find_map(|code| BOOKS.get(code)?.get(&name));
    if let Some(book) = book {
        return Some(*book);
    }
    if name.chars().count() < 2 {
        return None;
    }
    let mut own = bible.book_names.iter();
    own.find(|(_, own)| folded(own).starts_with(&name))
        .map(|(book, _)| *book)
}

/// `3`, `3,16`, `3,16-18`, `3,16-4,2`, `3-4`; nothing at all is the first
/// chapter.
fn places(numbers: &str) -> Option<((u8, u8), (u8, u8))> {
    let place = |text: &str| -> Option<(u8, Option<u8>)> {
        let mut parts = text.split([',', ':', '.', '：', '，']).map(str::trim);
        let chapter = parts.next()?.parse().ok()?;
        let verse = parts.next().map(|verse| verse.parse().ok());
        match (verse, parts.next()) {
            (Some(None), _) | (_, Some(_)) => None,
            (verse, None) => Some((chapter, verse.flatten())),
        }
    };
    if numbers.trim().is_empty() {
        return Some(((1, 0), (1, u8::MAX)));
    }
    let mut ends = numbers.splitn(2, ['-', '–', '—']);
    let from = place(ends.next()?.trim())?;
    let to = match ends.next() {
        Some(text) => place(text.trim())?,
        None => from,
    };
    Some(match (from, to) {
        // `3,16-18`: the second number is a verse.
        ((chapter, Some(verse)), (last, None)) => ((chapter, verse), (chapter, last)),
        ((chapter, verse), (last, last_verse)) => (
            (chapter, verse.unwrap_or(0)),
            (last, last_verse.unwrap_or(u8::MAX)),
        ),
    })
}

fn by_bibleref(typed: &str) -> Option<Stretch> {
    let place = |reference: &BibleReference, end: bool| match reference {
        BibleReference::BibleBook(book) => {
            (book.book().number(), (1, if end { u8::MAX } else { 0 }))
        }
        BibleReference::BibleChapter(chapter) => (
            chapter.book().number(),
            (chapter.chapter(), if end { u8::MAX } else { 0 }),
        ),
        BibleReference::BibleVerse(verse) => {
            (verse.book().number(), (verse.chapter(), verse.verse()))
        }
    };
    let (start, end): (BibleReference, BibleReference) = match bibleref::parse(typed).ok()? {
        BibleReferenceRepresentation::Single(reference) => (reference.clone(), reference),
        BibleReferenceRepresentation::Range(range) => ends(&range),
    };
    let ((book, from), (last_book, to)) = (place(&start, false), place(&end, true));
    (book == last_book).then_some(Stretch { book, from, to })
}

fn ends(range: &BibleRange) -> (BibleReference, BibleReference) {
    (range.start(), range.end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::versification::tests::{bible_with, hebrew};

    fn in_language(mut bible: Bible, language: &str) -> Bible {
        bible.translation.language = language.to_string();
        bible
    }

    fn cited(bible: &Bible, typed: &str) -> String {
        let stretch = parse(typed, bible).unwrap_or_else(|| panic!("{typed}"));
        cite(bible, &stretch).replace('\u{a0}', " ")
    }

    #[test]
    fn each_language_writes_it_its_own_way() {
        let english = in_language(bible_with(&[]), "en");
        let german = in_language(hebrew(), "de");
        let chinese = in_language(bible_with(&[]), "zh-Hans");
        assert_eq!(cited(&english, "John 3:16-18"), "John 3:16–18");
        assert_eq!(cited(&german, "Joh 3,16-18"), "Johannes 3,16–18");
        assert_eq!(cited(&german, "John 3:16"), "Johannes 3,16");
        assert_eq!(cited(&chinese, "约翰福音3：16-18"), "约翰福音3：16–18");
        assert_eq!(
            cited(&in_language(bible_with(&[]), "da"), "John 3:16"),
            "John 3,16"
        );
        assert_eq!(
            cited(&in_language(bible_with(&[]), "sv"), "John 3:16"),
            "John 3:16"
        );
    }

    #[test]
    fn whole_chapters_and_ranges_over_chapters() {
        let german = in_language(hebrew(), "de");
        assert_eq!(cited(&german, "Psalm 23"), "Psalm 23");
        assert_eq!(cited(&german, "Psalm 23,1-6"), "Psalm 23");
        assert_eq!(cited(&german, "1. Mose 1,31 - 2,3"), "1. Mose 1,31–2,3");
        assert_eq!(cited(&german, "1. Mose 1-2"), "1. Mose 1–2");
        assert_eq!(cited(&german, "Judas"), "Judas");
        assert_eq!(cited(&german, "Judas 1,3"), "Judas 1,3");
    }

    #[test]
    fn capitals_do_not_matter() {
        let german = in_language(hebrew(), "de");
        let english = in_language(bible_with(&[]), "en");
        for typed in ["rom3", "Rom3", "ROM 3", "röm 3", "RÖM. 3", "römer 3"] {
            assert_eq!(cited(&german, typed), "Römer 3", "{typed}");
            assert_eq!(cited(&english, typed), "Romans 3", "{typed}");
        }
        assert_eq!(cited(&german, "joh 3,16"), "Johannes 3,16");
        assert_eq!(cited(&german, "1. mose 1,1"), "1. Mose 1,1");
        assert_eq!(cited(&german, "1mose 1,1"), "1. Mose 1,1");
        assert_eq!(cited(&german, "1KOR 13"), "1. Korinther 13");
        assert_eq!(cited(&german, "PSALM 23"), "Psalm 23");
        assert_eq!(cited(&english, "1 cor 13"), "1 Corinthians 13");
    }

    /// Every name is understood in its own language, however it is written.
    #[test]
    fn every_name_of_a_book_is_understood() {
        for (code, _) in LANGUAGES {
            let bible = in_language(bible_with(&[]), code);
            for book in 1..=66 {
                let name = book_name(code, book, None);
                for typed in [name.clone(), name.to_lowercase(), name.to_uppercase()] {
                    assert_eq!(book_of(&typed, &bible), Some(book), "{code}: {typed}");
                }
            }
        }
    }

    /// `bibleref` refuses these, because they are not in its numbering.
    #[test]
    fn verses_the_english_numbering_does_not_have() {
        let german = in_language(hebrew(), "de");
        assert_eq!(cited(&german, "Ps 51,21"), "Psalm 51,21");
        assert_eq!(cited(&german, "Maleachi 3,24"), "Maleachi 3,24");
        assert_eq!(cited(&german, "Joel 4,1"), "Joel 4,1");
    }

    #[test]
    fn what_does_not_exist_is_moved_or_refused() {
        let english = in_language(bible_with(&[]), "en");
        assert_eq!(cited(&english, "John 3:30-99"), "John 3:30–36");
        assert_eq!(cited(&english, "John 3:18-16"), "John 3:16–18");
        for nonsense in ["", "John 99", "John x 3", "Nobody 3:1", "16"] {
            assert_eq!(parse(nonsense, &english), None, "{nonsense}");
        }
    }

    #[test]
    fn a_text_in_an_unknown_language_goes_by_its_own_names() {
        let mut swedish = in_language(bible_with(&[]), "sv");
        swedish.book_names.insert(43, "Johannesevangeliet".into());
        swedish.book_names.insert(19, "Psaltaren".into());
        assert_eq!(
            cited(&swedish, "Johannesev 3:16"),
            "Johannesevangeliet 3:16"
        );
        assert_eq!(cited(&swedish, "Psaltaren 23"), "Psaltaren 23");
    }

    #[test]
    fn names_in_capitals_are_set_as_others() {
        for (name, language, set) in [
            ("1 MOSEBOG", "da", "1 Mosebog"),
            ("YARATILIŞ", "tr", "Yaratılış"),
            ("1Yohana 1", "sw", "1Yohana"),
            ("От Иоанна", "ru", "От Иоанна"),
            ("創世記", "ja", "創世記"),
        ] {
            assert_eq!(as_in_a_sentence(name, language), set);
        }
    }

    #[test]
    fn every_language_has_a_name_for_every_book() {
        for (code, _) in LANGUAGES {
            assert!(known(code).is_some(), "{code}");
            for book in 1..=66 {
                assert!(!book_name(code, book, None).is_empty(), "{code} {book}");
            }
        }
    }
}
