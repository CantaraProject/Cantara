//! The JSON formats: a list of verses, which Cantara writes itself, and
//! verses nested in chapters and books.
//!
//! ```json
//! { "format": "cantara.bible", "version": 1,
//!   "translation": { "id": "LUT1912", "name": "Lutherbibel 1912", "language": "de" },
//!   "book_names": { "43": "Johannes" },
//!   "verses": [ { "book_num": 43, "chapter": 3, "verse": 16, "text": "Also hat Gott …" } ] }
//! ```
//!
//! ```json
//! { "43": { "3": { "16": "For God so loved …" } } }
//! ```

use super::FormatError;
use crate::{Bible, Translation, Verse, builder::Builder};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize)]
struct Written<'a> {
    format: &'static str,
    version: u32,
    translation: &'a Translation,
    book_names: &'a BTreeMap<u8, String>,
    verses: &'a [Verse],
}

#[derive(Deserialize)]
struct Listed {
    #[serde(default)]
    translation: Translation,
    #[serde(default)]
    book_names: BTreeMap<u8, String>,
    verses: Vec<Verse>,
}

type Nested = BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>>;

/// The whole text as a `.bible.json` file.
pub fn write(bible: &Bible) -> Result<Vec<u8>, FormatError> {
    Ok(serde_json::to_vec(&Written {
        format: "cantara.bible",
        version: 1,
        translation: &bible.translation,
        book_names: &bible.book_names,
        verses: bible.verses(),
    })?)
}

pub(super) fn read(text: &str) -> Result<(Translation, Builder), FormatError> {
    let listed = match serde_json::from_str::<Listed>(text) {
        Ok(listed) => listed,
        // Why it is not a list of verses is the better answer for a file that
        // is neither.
        Err(error) => Listed {
            translation: Translation::default(),
            book_names: BTreeMap::new(),
            verses: nested(serde_json::from_str(text).map_err(|_| error)?),
        },
    };
    let mut builder = Builder::default();
    builder.book_names = listed.book_names;
    builder.verses = listed.verses;
    Ok((listed.translation, builder))
}

fn nested(books: Nested) -> Vec<Verse> {
    let mut verses = Vec::new();
    for (book, chapters) in books {
        for (chapter, texts) in chapters {
            for (verse, text) in texts {
                if let (Ok(book), Ok(chapter), Ok(verse)) =
                    (book.parse(), chapter.parse(), verse.parse())
                {
                    verses.push(Verse {
                        book,
                        chapter,
                        verse,
                        text,
                        ..Verse::default()
                    });
                }
            }
        }
    }
    verses
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_forms_are_read() {
        let (translation, builder) = read(
            r#"{"translation":{"id":"KJV","name":"King James Version","language":"en"},
                "verses":[{"book_num":1,"chapter":1,"verse":1,"text":"In the beginning"}]}"#,
        )
        .unwrap();
        assert_eq!(translation.id, "KJV");
        assert_eq!(builder.verses[0].text, "In the beginning");

        let (_, builder) = read(r#"{"43":{"3":{"16":"For God","17":"For God sent"}}}"#).unwrap();
        assert_eq!(builder.verses.len(), 2);
        assert_eq!(builder.verses[1].verse, 17);
    }
}
