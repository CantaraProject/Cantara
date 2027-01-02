//! Reading and writing the files a Bible text comes in.

mod json;
mod osis;
mod usfm;

use crate::{Bible, builder::Builder, catalogue, reference, tidy};
use std::io::{Cursor, Read};
use thiserror::Error;

pub use json::write;

#[derive(Debug, Error)]
pub enum FormatError {
    #[error("the XML cannot be read: {0}")]
    Xml(#[from] quick_xml::Error),
    #[error("the JSON cannot be read: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the archive cannot be read: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("the archive cannot be read: {0}")]
    Io(#[from] std::io::Error),
    #[error("there are no Bible verses in this file")]
    NoVerses,
    #[error("the text is too large")]
    TooLarge,
}

/// The endings of the files a library is searched for. Longer ones than a
/// plain `.xml` or `.json`, which could be anything.
pub const SUFFIXES: &[&str] = &[
    ".bible.json",
    ".osis",
    ".osis.xml",
    ".usfm",
    ".sfm",
    "_usfm.zip",
    ".usfm.zip",
];

/// The most text an archive may hold. A Bible with every word tagged takes
/// some 30 MB; what is far beyond it is not a Bible.
const MOST_BYTES: u64 = 200 * 1024 * 1024;

/// The file name without the ending that marks it as a Bible.
pub fn name_without_suffix(file_name: &str) -> &str {
    let lower = file_name.to_lowercase();
    SUFFIXES
        .iter()
        .filter(|suffix| lower.ends_with(*suffix))
        .max_by_key(|suffix| suffix.len())
        // The endings are plain ASCII, but lower case may have another length.
        .and_then(|suffix| file_name.get(..file_name.len().checked_sub(suffix.len())?))
        .unwrap_or(file_name)
}

/// Reads a Bible text, whatever format it is in.
///
/// The file name stands in for what the file does not say about itself.
pub fn read(bytes: &[u8], file_name: &str) -> Result<Bible, FormatError> {
    if bytes.starts_with(b"PK") {
        let text = usfm_of_zip(bytes)?;
        return finish(usfm::read(&text), None, file_name);
    }
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with('{') {
        let (translation, builder) = json::read(text)?;
        finish(builder, Some(translation), file_name)
    } else if text.starts_with('<') {
        let (translation, builder) = osis::read(text)?;
        finish(builder, Some(translation), file_name)
    } else {
        finish(usfm::read(text), None, file_name)
    }
}

/// The names of the files in an archive; none, if it is not one.
pub fn names_in_archive(bytes: &[u8]) -> Vec<String> {
    let Ok(archive) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return Vec::new();
    };
    archive
        .file_names()
        .filter_map(|name| Some(name.ok()?.into_owned()))
        .collect()
}

/// The books of an archive one after another, in the order of their names,
/// which begin with a number.
fn usfm_of_zip(bytes: &[u8]) -> Result<String, FormatError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut names: Vec<String> = archive
        .file_names()
        .filter_map(|name| Some(name.ok()?.into_owned()))
        .filter(|name| {
            let name = name.to_lowercase();
            name.ends_with(".usfm") || name.ends_with(".sfm")
        })
        .collect();
    names.sort();

    let mut all = Vec::new();
    for name in names {
        let left = MOST_BYTES.saturating_sub(all.len() as u64);
        archive
            .by_name(&name)?
            .take(left + 1)
            .read_to_end(&mut all)?;
        if all.len() as u64 > MOST_BYTES {
            return Err(FormatError::TooLarge);
        }
        all.push(b'\n');
    }
    Ok(String::from_utf8_lossy(&all).into_owned())
}

fn finish(
    builder: Builder,
    translation: Option<crate::Translation>,
    file_name: &str,
) -> Result<Bible, FormatError> {
    if builder.verses.is_empty() {
        return Err(FormatError::NoVerses);
    }
    let mut translation = catalogue::Entry::of_file(file_name)
        .map(catalogue::Entry::translation)
        .or(translation)
        .unwrap_or_default();
    let stem = name_without_suffix(file_name);
    if translation.long_name().is_empty() {
        translation.name = stem.to_string();
    }
    if translation.id.is_empty() {
        translation.id = translation.short_name().to_string();
    }
    if translation.language.is_empty() {
        translation.language = reference::language_of(&builder.book_names)
            .or_else(|| language_of_file(stem))
            .unwrap_or_default()
            .to_string();
    }
    let mut verses = tidy::tidy(builder.verses);
    if translation.id == "LUT1912" {
        verses = tidy::count_titles(verses);
    }
    let bible = Bible::new(translation, builder.book_names, verses);
    if bible.verses().is_empty() {
        return Err(FormatError::NoVerses);
    }
    Ok(bible)
}

/// eBible.org names its files by the three letters of the language. Those of
/// the languages `bibleref` cannot tell by the names of the books.
fn language_of_file(stem: &str) -> Option<&'static str> {
    const LANGUAGES: &[(&str, &str)] = &[
        ("arb", "ar"),
        ("dan", "da"),
        ("ell", "el"),
        ("fin", "fi"),
        ("heb", "he"),
        ("hin", "hi"),
        ("nob", "nb"),
        ("nor", "nb"),
        ("por", "pt"),
        ("ron", "ro"),
        ("swe", "sv"),
        ("swh", "sw"),
        ("tam", "ta"),
        ("tgl", "tl"),
        ("tur", "tr"),
    ];
    LANGUAGES
        .iter()
        .find(|(prefix, _)| stem.starts_with(prefix))
        .map(|(_, language)| *language)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(text.as_bytes()).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn an_archive_of_books_is_one_bible() {
        let bytes = zip_of(&[
            (
                "73-JHN.usfm",
                "\\id JHN\n\\c 1\n\\v 1 Im Anfang war das Wort",
            ),
            ("02-GEN.usfm", "\\id GEN\n\\c 1\n\\v 1 Am Anfang schuf Gott"),
            ("copr.htm", "<html></html>"),
        ]);
        let bible = read(&bytes, "deu1912_usfm.zip").unwrap();
        assert_eq!(bible.books(), vec![1, 43]);
        assert_eq!(bible.translation.id, "LUT1912");
        assert_eq!(bible.translation.language, "de");
    }

    #[test]
    fn the_language_is_told_by_the_names_of_the_books() {
        let text = "\\id GEN\n\\h Genèse\n\\c 1\n\\v 1 Au\n\\id EXO\n\\h Exode\n\\c 1\n\\v 1 Voici";
        let bible = read(text.as_bytes(), "Ma Bible.usfm").unwrap();
        assert_eq!(bible.translation.language, "fr");
        assert_eq!(bible.translation.name, "Ma Bible");
        assert_eq!(bible.translation.id, "Ma Bible");
    }

    #[test]
    fn what_is_written_is_read_back_the_same() {
        let text = "\\id PSA\n\\h Psalter\n\\c 3\n\\s Morgenlied\n\\d Ein Psalm\n\\p\n\\v 1-2 Ach Herr\n\\v 3 Aber du";
        let bible = read(text.as_bytes(), "a.usfm").unwrap();
        let again = read(&write(&bible).unwrap(), "b.bible.json").unwrap();
        assert_eq!(again, bible);
    }

    #[test]
    fn a_file_without_verses_is_refused() {
        for text in [
            "",
            "{}",
            "<osis/>",
            "hello",
            "<html><body>403</body></html>",
        ] {
            assert!(read(text.as_bytes(), "a.osis").is_err(), "{text}");
        }
        assert!(read(b"PK nothing", "a_usfm.zip").is_err());
    }

    #[test]
    fn the_longest_ending_is_taken_off() {
        assert_eq!(name_without_suffix("KJV.osis.xml"), "KJV");
        assert_eq!(name_without_suffix("deu1912_usfm.zip"), "deu1912");
        assert_eq!(name_without_suffix("Luther.BIBLE.JSON"), "Luther");
        assert_eq!(name_without_suffix("other.txt"), "other.txt");
    }
}
