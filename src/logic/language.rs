//! Which language the text on a slide is in, and where its words may be
//! divided.
//!
//! A song often states its languages, and then that is the answer. A classic
//! `.song` file, a Markdown text and many downloads say nothing, so for those
//! the language is recognised from the words — of the whole element, because a
//! single line is too short to tell.
//!
//! The words are divided here rather than by the browser. `hyphens: auto` is
//! left to whatever dictionaries the web view of a system came with, which on
//! many is none, and two machines showing the same slide would break its lines
//! in different places.

use std::collections::HashMap;

use cantara_songlib::exporter::slides::lyrics_for_reading;
use cantara_songlib::slides::{Slide, SlideContent, SlideRowKind};
use cantara_songlib::song::Song;
use serde::{Deserialize, Serialize};

/// What a language is called in `locale`, if there is a word for it.
fn name_in(code: &str, locale: &str) -> Option<String> {
    let code = code.trim().to_lowercase();
    let main = code.split(['-', '_']).next().unwrap_or_default();
    let key = format!("language_names.{main}");
    // A key without a text is answered with the key.
    let name = rust_i18n::t!(&key, locale = locale).to_string();
    (!main.is_empty() && !name.ends_with(&key)).then_some(name)
}

/// What the user calls the language with this code. The code, if Cantara has
/// no word for it.
pub fn name_of(code: &str) -> String {
    name_in(code, &rust_i18n::locale()).unwrap_or_else(|| code.to_string())
}

/// What the language is called by the user, by itself, in English and in
/// German, for finding it by name.
pub fn names_of(code: &str) -> Vec<String> {
    let spoken = rust_i18n::locale();
    // Not in every language there is, which would read all of their texts.
    let mut names: Vec<String> = [&*spoken, code, "en", "de"]
        .into_iter()
        .filter_map(|locale| name_in(code, locale))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The languages of the texts on one slide, in the order the slide has them.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct SlideLanguages(Vec<Option<String>>);

impl SlideLanguages {
    /// The language of the text at `index`, if it is known.
    pub fn of(&self, index: usize) -> Option<&str> {
        self.0.get(index)?.as_deref()
    }
}

/// What a song says about the languages of its lines.
#[derive(Default, Debug)]
pub struct StatedLanguages {
    by_line: HashMap<String, String>,
}

impl StatedLanguages {
    pub fn of_song(song: &Song) -> Self {
        let mut by_line = HashMap::new();
        for part in song.parts() {
            for (language, content) in part.all_lyrics() {
                let Some(code) = language.code().or(song.default_language.as_deref()) else {
                    continue;
                };
                for line in lyrics_for_reading(&content.content).lines() {
                    // A line two languages share — a name, an "Amen" — says
                    // nothing, and the first of them is as good as the other.
                    by_line
                        .entry(line.trim().to_string())
                        .or_insert_with(|| code.to_string());
                }
            }
        }
        StatedLanguages { by_line }
    }

    /// The languages of every slide of one element.
    pub fn of_slides(&self, slides: &[Slide]) -> Vec<SlideLanguages> {
        let texts: Vec<Vec<(Option<String>, String)>> = slides
            .iter()
            .map(|slide| self.texts_of(&slide.slide_content))
            .collect();

        // Everything nobody said the language of, taken together.
        let unstated: Vec<&str> = texts
            .iter()
            .flatten()
            .filter(|(language, _)| language.is_none())
            .map(|(_, text)| text.as_str())
            .collect();
        let recognised = recognise(&unstated.join("\n"));

        texts
            .into_iter()
            .map(|texts| {
                SlideLanguages(
                    texts
                        .into_iter()
                        .map(|(stated, _)| stated.or_else(|| recognised.clone()))
                        .collect(),
                )
            })
            .collect()
    }

    /// The texts of a slide, each with the language stated for it.
    fn texts_of(&self, content: &SlideContent) -> Vec<(Option<String>, String)> {
        let stated = |text: String| {
            let language = text
                .lines()
                .find_map(|line| self.by_line.get(line.trim()))
                .cloned();
            (language, text)
        };

        match content {
            SlideContent::SingleLanguageMainContent(main) => {
                let text = main.clone().main_text();
                // Every translation says what language it is in.
                if let Some(slide) = crate::logic::bible::slide_of(&text) {
                    return slide
                        .versions
                        .iter()
                        .map(|version| {
                            let language = Some(version.language.clone());
                            (language.filter(|code| !code.is_empty()), version.plain())
                        })
                        .collect();
                }
                vec![stated(crate::logic::bible::words_of(&text))]
            }
            SlideContent::MultiLanguageMainContent(multi) => {
                multi.main_text_list.iter().cloned().map(stated).collect()
            }
            // One for every row, the staff included, so that a row and its
            // language have the same place.
            SlideContent::Complex(complex) => complex
                .rows
                .iter()
                .map(|row| match &row.kind {
                    SlideRowKind::Lyrics { language } => (language.clone(), row.content.clone()),
                    SlideRowKind::Notation { .. } => (None, String::new()),
                })
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// The language of `text`, where there is enough of it to be sure.
fn recognise(text: &str) -> Option<String> {
    use whatlang::Lang;

    let found = whatlang::detect(text).filter(|found| found.is_reliable())?;
    // The languages whose words can be divided. For any other the answer
    // would change nothing.
    let code = match found.lang() {
        Lang::Afr => "af",
        Lang::Bel => "be",
        Lang::Bul => "bg",
        Lang::Cat => "ca",
        Lang::Ces => "cs",
        Lang::Dan => "da",
        Lang::Deu => "de",
        Lang::Ell => "el",
        Lang::Eng => "en",
        Lang::Est => "et",
        Lang::Fin => "fi",
        Lang::Fra => "fr",
        Lang::Hrv => "hr",
        Lang::Hun => "hu",
        Lang::Ita => "it",
        Lang::Kat => "ka",
        Lang::Lat => "la",
        Lang::Lit => "lt",
        Lang::Nld => "nl",
        Lang::Nob => "nb",
        Lang::Pol => "pl",
        Lang::Por => "pt",
        Lang::Rus => "ru",
        Lang::Slk => "sk",
        Lang::Slv => "sl",
        Lang::Spa => "es",
        Lang::Srp => "sr",
        Lang::Swe => "sv",
        Lang::Tur => "tr",
        Lang::Ukr => "uk",
        _ => return None,
    };
    Some(code.to_string())
}

/// `code` as the value of a `lang` attribute, if it is one. A song file may
/// say anything there.
pub fn as_html_lang(code: Option<&str>) -> Option<String> {
    let code = code?.trim().replace('_', "-");
    let mut parts = code.split('-');
    let is_language = parts
        .next()
        .is_some_and(|part| matches!(part.len(), 2 | 3) && is_letters(part));
    (is_language && parts.all(|part| part.chars().all(|c| c.is_ascii_alphanumeric())))
        .then_some(code)
}

fn is_letters(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_alphabetic())
}

fn patterns_for(code: &str) -> Option<hypher::Lang> {
    let code = as_html_lang(Some(code))?.to_lowercase();
    let code = match code.split('-').next()? {
        // The two written forms of Norwegian share one set of patterns.
        "nb" | "nn" => "no",
        code => code,
    };
    hypher::Lang::from_iso(code.as_bytes().try_into().ok()?)
}

/// Where a word may be divided and shows nothing unless it is.
const SOFT_HYPHEN: char = '\u{ad}';

/// A word shorter than this stays whole.
const SHORTEST_DIVIDED: usize = 6;

/// No fewer letters than this stand alone before or after a division. The
/// patterns allow two, which is too little to read from the back of a room.
const LETTERS_KEPT_TOGETHER: usize = 3;

/// `text` with every place marked at which one of its words may be divided.
///
/// Unchanged where the language is not known: divided by the rules of another
/// language, a word is harder to read than one that wraps whole.
pub fn hyphenate(text: &str, language: Option<&str>) -> String {
    let Some(patterns) = language.and_then(patterns_for) else {
        return text.to_string();
    };

    let mut marked = String::with_capacity(text.len() + text.len() / 4);
    let mut rest = text;
    while !rest.is_empty() {
        // An apostrophe or a mark the author set belongs to the word, and
        // such a word is left alone.
        let in_word = |c: char| c.is_alphabetic() || matches!(c, SOFT_HYPHEN | '\'' | '’');
        let word_end = rest.find(|c| !in_word(c)).unwrap_or(rest.len());
        let (word, after) = rest.split_at(word_end);
        if word.chars().count() >= SHORTEST_DIVIDED && word.chars().all(char::is_alphabetic) {
            let syllables = hypher::hyphenate_bounded(
                word,
                patterns,
                LETTERS_KEPT_TOGETHER,
                LETTERS_KEPT_TOGETHER,
            );
            for (index, syllable) in syllables.enumerate() {
                if index > 0 {
                    marked.push(SOFT_HYPHEN);
                }
                marked.push_str(syllable);
            }
        } else {
            marked.push_str(word);
        }

        let next_word = after.find(in_word).unwrap_or(after.len());
        let (between, following) = after.split_at(next_word);
        marked.push_str(between);
        rest = following;
    }
    marked
}

/// [`hyphenate`] for HTML: the words between the tags, and nothing in them.
pub fn hyphenate_html(html: &str, language: Option<&str>) -> String {
    if language.and_then(patterns_for).is_none() {
        return html.to_string();
    }

    let mut marked = String::with_capacity(html.len() + html.len() / 4);
    // Program text and preformatted lines keep every character they have.
    let mut verbatim = 0usize;
    let mut rest = html;
    while !rest.is_empty() {
        if rest.starts_with('<') {
            let end = rest.find('>').map_or(rest.len(), |at| at + 1);
            let (tag, after) = rest.split_at(end);
            let name = tag.trim_start_matches(['<', '/']).to_lowercase();
            if name.starts_with("code") || name.starts_with("pre") {
                if tag.starts_with("</") {
                    verbatim = verbatim.saturating_sub(1);
                } else {
                    verbatim += 1;
                }
            }
            marked.push_str(tag);
            rest = after;
        } else if rest.starts_with('&') {
            // An entity: its name is not a word.
            let end = rest
                .find(|c: char| c == ';' || c.is_whitespace() || c == '<')
                .map_or(rest.len(), |at| {
                    if rest[at..].starts_with(';') {
                        at + 1
                    } else {
                        at
                    }
                });
            marked.push_str(&rest[..end]);
            rest = &rest[end..];
        } else {
            let end = rest.find(['<', '&']).unwrap_or(rest.len());
            let (text, after) = rest.split_at(end);
            if verbatim > 0 {
                marked.push_str(text);
            } else {
                marked.push_str(&hyphenate(text, language));
            }
            rest = after;
        }
    }
    marked
}

#[cfg(test)]
mod tests {
    use super::*;
    use cantara_songlib::song::{
        LyricLanguage, SongPart, SongPartContent, SongPartId, SongPartType,
    };

    fn visible(text: &str) -> String {
        text.replace(SOFT_HYPHEN, "|")
    }

    fn content(text: &str) -> Slide {
        Slide::new_content_slide(text.to_string(), None, None)
    }

    #[test]
    fn a_language_has_a_name() {
        assert_eq!(name_in("de", "de").as_deref(), Some("Deutsch"));
        assert_eq!(name_in("DE", "en").as_deref(), Some("German"));
        // YAML has other ideas about an unquoted `no`.
        assert_eq!(name_in("no", "en").as_deref(), Some("Norwegian"));
        assert_eq!(name_in("pt-BR", "en").as_deref(), Some("Portuguese"));
        assert_eq!(name_in("xx", "en"), None);
        assert_eq!(name_in("", "en"), None);
        assert_eq!(name_of("xx"), "xx");
        assert_eq!(names_of("de"), ["Deutsch", "German"]);
    }

    #[test]
    fn a_word_is_divided_by_the_rules_of_its_language() {
        assert_eq!(
            visible(&hyphenate("Barmherzigkeit, Herr!", Some("de"))),
            "Barm|her|zig|keit, Herr!"
        );
        assert_eq!(
            hyphenate("Barmherzigkeit", Some("de-AT")),
            hyphenate("Barmherzigkeit", Some("de"))
        );
        assert_ne!(
            hyphenate("Generation", Some("en")),
            hyphenate("Generation", Some("de"))
        );
    }

    #[test]
    fn nothing_is_divided_where_the_language_is_not_known() {
        for language in [None, Some("xx"), Some("klingon"), Some("")] {
            assert_eq!(hyphenate("Barmherzigkeit", language), "Barmherzigkeit");
        }
    }

    #[test]
    fn the_words_themselves_do_not_change() {
        let text = "Größe und Gerechtigkeit – ’s ist Dankbarkeits-Lied\u{ad}gut\n  (Kehrvers) 12";
        let marked = hyphenate(text, Some("de"));
        assert_ne!(marked, text);
        assert_eq!(
            marked.replace(SOFT_HYPHEN, ""),
            text.replace(SOFT_HYPHEN, "")
        );
    }

    #[test]
    fn tags_entities_and_code_stay_as_they_are() {
        let html = "<p title=\"Barmherzigkeit\">Barmherzigkeit &nbsp;<code>Barmherzigkeit</code> \
                    Gerechtigkeit</p>";
        let marked = visible(&hyphenate_html(html, Some("de")));
        assert!(marked.starts_with("<p title=\"Barmherzigkeit\">Barm|her|zig|keit &nbsp;"));
        assert!(marked.contains("<code>Barmherzigkeit</code>"));
        assert!(marked.contains("Ge|rech|tig|keit</p>") || marked.contains("Gerech|tig|keit</p>"));
        assert_eq!(hyphenate_html(html, None), html);
    }

    #[test]
    fn a_song_that_states_its_languages_is_believed() {
        let mut song = Song::new("Lied");
        song.default_language = Some("de".to_string());
        let mut part = SongPart::new(SongPartId::new(SongPartType::Verse, 1));
        part.add_content(SongPartContent::lyrics(LyricLanguage::Default, "Danke"));
        part.add_content(SongPartContent::lyrics(
            LyricLanguage::specific("en"),
            "Thank you",
        ));
        song.add_part(part).expect("the song has no other part");

        let stated = StatedLanguages::of_song(&song);
        let slides = [
            content("Danke"),
            Slide::new_multi_language_content_slide(
                vec!["Thank you".to_string(), "Danke".to_string()],
                vec![],
                None,
            ),
        ];
        let languages = stated.of_slides(&slides);
        assert_eq!(languages[0].of(0), Some("de"));
        assert_eq!(languages[1].of(0), Some("en"));
        assert_eq!(languages[1].of(1), Some("de"));
        assert_eq!(languages[1].of(2), None);
    }

    #[test]
    fn a_language_nobody_stated_is_recognised_from_the_whole_text() {
        let slides = [
            content("Großer Gott, wir loben dich;\nHerr, wir preisen deine Stärke."),
            content("Vor dir neigt die Erde sich\nund bewundert deine Werke."),
            content("Amen"),
        ];
        let languages = StatedLanguages::default().of_slides(&slides);
        assert!(languages.iter().all(|slide| slide.of(0) == Some("de")));

        let too_short = StatedLanguages::default().of_slides(&[content("Amen")]);
        assert_eq!(too_short[0].of(0), None);
    }

    #[test]
    fn only_a_language_code_becomes_a_lang_attribute() {
        assert_eq!(as_html_lang(Some("de")).as_deref(), Some("de"));
        assert_eq!(as_html_lang(Some("pt_BR")).as_deref(), Some("pt-BR"));
        assert_eq!(as_html_lang(Some("german")), None);
        assert_eq!(as_html_lang(Some("de\" onclick=\"")), None);
        assert_eq!(as_html_lang(None), None);
    }
}
