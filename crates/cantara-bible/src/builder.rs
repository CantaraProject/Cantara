//! What the readers of the different formats have in common: collecting text
//! and knowing which verse it belongs to.

use crate::{PSALMS, Verse};
use std::collections::BTreeMap;

/// Where the text being read goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Into {
    /// The verse that is open; nowhere, if none is.
    Verse,
    /// A heading, for the verse that comes next.
    Heading,
    /// The title of a psalm.
    Title,
}

#[derive(Default)]
pub(crate) struct Builder {
    pub book: u8,
    chapter: u8,
    open: Option<Verse>,
    paragraph: bool,
    heading: String,
    title: String,
    into: Option<Into>,
    pub book_names: BTreeMap<u8, String>,
    pub verses: Vec<Verse>,
}

impl Builder {
    pub fn start_book(&mut self, book: u8) {
        self.close_verse();
        self.close_title();
        self.heading.clear();
        self.book = book;
        self.chapter = 0;
    }

    pub fn start_chapter(&mut self, chapter: u8) {
        self.close_verse();
        self.close_title();
        self.chapter = chapter;
        self.paragraph = true;
        self.into = None;
    }

    pub fn start_verse(&mut self, verse: u8, end: Option<u8>) {
        self.close_verse();
        self.close_title();
        self.into = Some(Into::Verse);
        if verse == 0 || self.book == 0 || self.chapter == 0 {
            return;
        }
        let heading = tidy(&std::mem::take(&mut self.heading));
        self.open = Some(Verse {
            book: self.book,
            chapter: self.chapter,
            verse,
            end: end.filter(|end| *end > verse),
            text: String::new(),
            paragraph: std::mem::take(&mut self.paragraph),
            heading: Some(heading).filter(|heading| !heading.is_empty()),
        });
    }

    /// A new paragraph. If a verse is open it goes on in it, and only the
    /// next verse can begin one.
    pub fn start_paragraph(&mut self) {
        self.into = Some(Into::Verse);
        let begun = self
            .open
            .as_ref()
            .is_some_and(|verse| verse.text.trim().is_empty());
        match self.open.as_mut() {
            Some(verse) if begun => verse.paragraph = true,
            Some(verse) => {
                verse.text.push(' ');
                self.paragraph = true;
            }
            None => self.paragraph = true,
        }
    }

    /// A line of a poem: goes on in the verse, and separates words.
    pub fn start_line(&mut self) {
        self.into = Some(Into::Verse);
        self.text(" ");
    }

    pub fn direct(&mut self, into: Into) {
        // Only psalms have titles that belong to the text.
        self.into = Some(if into == Into::Title && self.book != PSALMS {
            Into::Heading
        } else {
            into
        });
        if self.into == Some(Into::Heading) && !self.heading.is_empty() {
            self.heading.push(' ');
        }
    }

    pub fn text(&mut self, text: &str) {
        match self.into {
            Some(Into::Heading) => self.heading.push_str(text),
            Some(Into::Title) => self.title.push_str(text),
            Some(Into::Verse) | None => {
                if let Some(verse) = self.open.as_mut() {
                    verse.text.push_str(text);
                    // It was the verse that went on, not the next that began.
                    self.paragraph &= text.trim().is_empty();
                }
            }
        }
    }

    pub fn close_verse(&mut self) {
        let Some(mut verse) = self.open.take() else {
            return;
        };
        verse.text = tidy(&verse.text);
        // The King James Version prints a pilcrow where a paragraph begins.
        if let Some(rest) = verse.text.strip_prefix('¶') {
            verse.text = rest.trim_start().to_string();
            verse.paragraph = true;
        }
        if verse.text.is_empty() {
            return;
        }
        // `\v 2a` and `\v 2b` are one verse.
        if let Some(before) = self.verses.last_mut()
            && (before.book, before.chapter) == (verse.book, verse.chapter)
            && before.last() == verse.verse
        {
            before.text.push(' ');
            before.text.push_str(&verse.text);
            before.end = Some(verse.last()).filter(|end| *end > before.verse);
            return;
        }
        self.verses.push(verse);
    }

    fn close_title(&mut self) {
        let text = tidy(&std::mem::take(&mut self.title));
        if text.is_empty() || self.chapter == 0 {
            return;
        }
        let first = self
            .verses
            .iter()
            .rev()
            .take_while(|verse| (verse.book, verse.chapter) == (self.book, self.chapter))
            .count()
            == 0;
        // The subscriptions some psalms end with are not titles.
        if first && self.book == PSALMS {
            self.verses.push(Verse {
                book: self.book,
                chapter: self.chapter,
                verse: 0,
                text,
                ..Verse::default()
            });
        }
    }

    pub fn finish(&mut self) {
        self.close_verse();
        self.close_title();
    }
}

/// Every run of white space as one space, except the one that keeps two words
/// on a line.
fn tidy(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() && c != '\u{a0}')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
