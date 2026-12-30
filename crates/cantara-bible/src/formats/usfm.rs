//! USFM, the plain text format most free Bible texts are kept in.
//!
//! Read as one stream of markers and text rather than line by line: a marker
//! means the same wherever its line begins, and texts differ in that.

use crate::builder::{Builder, Into};
use std::iter::Peekable;
use std::str::Chars;

/// Markers whose content is no text to read out: notes, figures, published
/// verse numbers. They have a closing marker.
const LEFT_OUT: &[&str] = &[
    "f", "fe", "ef", "x", "ex", "fig", "va", "vp", "ca", "rq", "pro", "jmp",
];

/// Markers whose line is no text to read out.
const LEFT_OUT_LINES: &[&str] = &[
    "ide", "sts", "rem", "usfm", "toc3", "toca", "mt", "mte", "imt", "is", "ip", "im", "io", "iot",
    "ior", "ie", "ili", "cl", "cp", "cd", "r", "mr", "sr", "sp", "qa", "iex", "ipr", "iq", "ib",
];

pub(super) fn read(text: &str) -> Builder {
    let mut builder = Builder::default();
    let mut names: [String; 2] = Default::default();
    let mut chars = text.chars().peekable();
    // Whether everything up to the next marker of a paragraph is left out.
    let mut skipping = false;

    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let marker = Marker::read(&mut chars);
                if marker.closing {
                    continue;
                }
                if LEFT_OUT.contains(&marker.name.as_str()) {
                    skip_to_closing(&mut chars, &marker.name);
                    continue;
                }
                // The space after an opening marker belongs to it.
                chars.next_if_eq(&' ');

                // `s1` and `q2` are kinds of `s` and `q`.
                let kind = marker.name.trim_end_matches(|c: char| c.is_ascii_digit());
                match kind {
                    "id" => {
                        let line = rest_of_line(&mut chars);
                        let code = line.split_whitespace().next().unwrap_or_default();
                        builder.start_book(book_of_code(code));
                        names = Default::default();
                        skipping = false;
                    }
                    "h" => names[0] = rest_of_line(&mut chars),
                    "toc" if marker.name == "toc2" => names[1] = rest_of_line(&mut chars),
                    "toc" => {
                        rest_of_line(&mut chars);
                    }
                    "c" => {
                        let [heading, table] = &names;
                        let name = if heading.is_empty() { table } else { heading };
                        if builder.book > 0 && !name.is_empty() {
                            builder
                                .book_names
                                .entry(builder.book)
                                .or_insert_with(|| name.clone());
                        }
                        builder.start_chapter(number(&mut chars).unwrap_or(0));
                        skipping = false;
                    }
                    "v" => {
                        let (first, last) = verse_numbers(&mut chars);
                        builder.start_verse(first, last);
                        skipping = false;
                    }
                    "s" | "ms" => {
                        builder.direct(Into::Heading);
                        skipping = false;
                    }
                    "d" => {
                        builder.direct(Into::Title);
                        skipping = false;
                    }
                    "p" | "m" | "pi" | "mi" | "pc" | "pmo" | "pm" | "pmc" | "pmr" | "b" | "po"
                    | "cls" => {
                        builder.start_paragraph();
                        skipping = false;
                    }
                    "q" | "qr" | "qc" | "qm" | "li" | "nb" | "tr" | "qd" | "lh" | "lf" | "lim" => {
                        builder.start_line();
                        skipping = false;
                    }
                    line if LEFT_OUT_LINES.contains(&line) => skipping = true,
                    // Everything else marks words within the text.
                    _ => {}
                }
            }
            // Attributes of a word, up to its closing marker.
            '|' => while chars.next_if(|c| *c != '\\').is_some() {},
            _ if skipping => {}
            '~' => builder.text("\u{a0}"),
            // Where a line may be broken.
            '/' if chars.next_if_eq(&'/').is_some() => {}
            _ => builder.text(c.encode_utf8(&mut [0; 4])),
        }
    }
    builder.finish();
    builder
}

struct Marker {
    name: String,
    closing: bool,
}

impl Marker {
    /// Reads a marker whose backslash has been read. Exactly the marker: what
    /// follows it may be the full stop of the sentence.
    fn read(chars: &mut Peekable<Chars<'_>>) -> Marker {
        // Marks one inside another.
        chars.next_if_eq(&'+');
        let mut name = String::new();
        while let Some(c) = chars.next_if(|c| c.is_ascii_alphanumeric()) {
            name.push(c);
        }
        // Milestones, `\zaln-s` and `\ts\*`.
        if name.starts_with('z') || matches!(chars.peek(), Some('-')) && name == "qt" {
            while chars
                .next_if(|c| *c == '-' || c.is_ascii_alphanumeric())
                .is_some()
            {}
        }
        let closing = chars.next_if_eq(&'*').is_some();
        Marker { name, closing }
    }
}

/// Reads on until after `\name*`, or to the next verse if it was forgotten.
fn skip_to_closing(chars: &mut Peekable<Chars<'_>>, name: &str) {
    while let Some(c) = chars.peek() {
        if *c != '\\' {
            chars.next();
            continue;
        }
        let mut ahead = chars.clone();
        ahead.next();
        let marker = Marker::read(&mut ahead);
        if !marker.closing && matches!(marker.name.as_str(), "v" | "c" | "id") {
            return;
        }
        *chars = ahead;
        if marker.closing && marker.name == name {
            return;
        }
    }
}

fn rest_of_line(chars: &mut Peekable<Chars<'_>>) -> String {
    let mut line = String::new();
    while let Some(c) = chars.next_if(|c| *c != '\n' && *c != '\\') {
        line.push(c);
    }
    line.trim().to_string()
}

fn number(chars: &mut Peekable<Chars<'_>>) -> Option<u8> {
    let mut digits = String::new();
    while let Some(c) = chars.next_if(char::is_ascii_digit) {
        digits.push(c);
    }
    digits.parse().ok()
}

/// `3`, `3a`, `3-4`, `3a-4b`.
fn verse_numbers(chars: &mut Peekable<Chars<'_>>) -> (u8, Option<u8>) {
    let first = number(chars).unwrap_or(0);
    chars.next_if(char::is_ascii_lowercase);
    // A right-to-left text marks which way the dash goes.
    chars.next_if(|c| matches!(c, '\u{200f}' | '\u{200e}'));
    let mut last = None;
    if chars.next_if(|c| matches!(c, '-' | '–' | ',')).is_some() {
        chars.next_if(|c| matches!(c, '\u{200f}' | '\u{200e}'));
        last = number(chars);
        chars.next_if(char::is_ascii_lowercase);
    }
    (first, last)
}

/// The number of a book by its three letters; zero for the apocrypha,
/// glossaries and so on.
fn book_of_code(code: &str) -> u8 {
    const CODES: [&str; 66] = [
        "GEN", "EXO", "LEV", "NUM", "DEU", "JOS", "JDG", "RUT", "1SA", "2SA", "1KI", "2KI", "1CH",
        "2CH", "EZR", "NEH", "EST", "JOB", "PSA", "PRO", "ECC", "SNG", "ISA", "JER", "LAM", "EZK",
        "DAN", "HOS", "JOL", "AMO", "OBA", "JON", "MIC", "NAM", "HAB", "ZEP", "HAG", "ZEC", "MAL",
        "MAT", "MRK", "LUK", "JHN", "ACT", "ROM", "1CO", "2CO", "GAL", "EPH", "PHP", "COL", "1TH",
        "2TH", "1TI", "2TI", "TIT", "PHM", "HEB", "JAS", "1PE", "2PE", "1JN", "2JN", "3JN", "JUD",
        "REV",
    ];
    CODES
        .iter()
        .position(|known| known.eq_ignore_ascii_case(code))
        .map_or(0, |index| index as u8 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Verse;

    fn verses(text: &str) -> Vec<Verse> {
        read(text).verses
    }

    fn body(text: &str) -> String {
        let verses = verses(&format!("\\id JHN\n\\c 1\n\\v 1 {text}"));
        assert_eq!(verses.len(), 1, "{text}");
        verses[0].text.clone()
    }

    #[test]
    fn words_lose_their_attributes_and_keep_their_punctuation() {
        assert_eq!(
            body(r#"\w For|strong="G1063"\w* \w God|strong="G2316"\w*, he \add gave\add*."#),
            "For God, he gave."
        );
    }

    #[test]
    fn notes_and_figures_are_left_out() {
        assert_eq!(
            body("the third day\\f + \\fr 1.13 \\ft Heb. And\\f*."),
            "the third day."
        );
        assert_eq!(
            body("起初神创造天地\\f + \\ft 或作\\f*。"),
            "起初神创造天地。"
        );
        assert_eq!(
            body("A text \\fig caption|src=\"x.png\"\\fig* goes on\\x - \\xt Rom 5\\x*"),
            "A text goes on"
        );
    }

    #[test]
    fn a_note_that_never_ends_only_costs_its_own_verse() {
        let read = verses("\\id JHN\n\\c 1\n\\v 1 One\\f + \\ft open\n\\v 2 Two");
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].text, "One");
        assert_eq!(read[1].text, "Two");
    }

    #[test]
    fn psalms_keep_their_titles() {
        // Not numbered, as in English.
        let read =
            verses("\\id PSA\n\\c 3\n\\d A Psalm of David.\n\\q1\n\\v 1 LORD, how\n\\q2 many");
        assert_eq!(read[0].verse, 0);
        assert_eq!(read[0].text, "A Psalm of David.");
        assert_eq!(read[1].text, "LORD, how many");
        // Numbered, as in German.
        let read = verses("\\id PSA\n\\c 3\n\\d\n\\v 1 Ein Psalm Davids.\n\\p\n\\v 2 Ach Herr");
        assert_eq!((read[0].verse, read.len()), (1, 2));
        assert!(read[1].paragraph);
    }

    #[test]
    fn headings_go_with_the_verse_below_them() {
        let read = verses(
            "\\id JHN\n\\h Johannes\n\\toc1 Evangelium\n\\mt1 Titel\n\\c 3\n\\s1 Nikodemus\n\\r (Mt 1)\n\\p\n\\v 1 Es war\n\\s1 Mehr\n\\p aber\n\\v 2 Der kam",
        );
        assert_eq!(read[0].heading.as_deref(), Some("Nikodemus"));
        assert_eq!(read[0].text, "Es war aber");
        assert_eq!(read[1].heading.as_deref(), Some("Mehr"));
        assert_eq!(read[1].text, "Der kam");
    }

    #[test]
    fn joined_and_divided_verses() {
        let read = verses("\\id JHN\n\\c 1\n\\v 1-2 A\n\\v 3a B\n\\v 3b C\n\\v 4 D");
        assert_eq!(read.len(), 3);
        assert_eq!((read[0].verse, read[0].end), (1, Some(2)));
        assert_eq!(read[1].text, "B C");
        assert_eq!(read[2].verse, 4);
    }

    #[test]
    fn books_follow_each_other_and_unknown_ones_are_left_out() {
        let read = read(
            "\\id GEN\n\\h Genesis\n\\c 1\n\\v 1 A\n\\id TOB\n\\c 1\n\\v 1 X\n\\id EXO\n\\c 1\n\\v 1 B",
        );
        assert_eq!(read.verses.len(), 2);
        assert_eq!(read.verses[1].book, 2);
        assert_eq!(read.book_names[&1], "Genesis");
    }

    #[test]
    fn a_pilcrow_begins_a_paragraph() {
        let read = verses("\\id GEN\n\\c 1\n\\v 1 A\n\\v 2 ¶ B");
        assert_eq!(read[1].text, "B");
        assert!(read[1].paragraph);
    }
}
