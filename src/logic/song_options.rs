//! What one song of the running order shows: which of its parts in which
//! order, in which languages, and whether as text or as notes.
//!
//! The slide settings answer the last two for every song at once, and by name:
//! a layout "notes, German, English" is the same whatever song it meets. Here
//! the song is known, so what is offered is what it has, and the choice holds
//! for this one element. Which parts are sung, and how often, is a question
//! only a single song has at all.

use std::collections::BTreeSet;

use crate::logic::settings::SlideSettings;
use cantara_songlib::exporter::slides::lyrics_for_reading;
use cantara_songlib::slides::{LanguageConfiguration, SlideElement};
use cantara_songlib::song::{
    LyricLanguage, PartOrder, PartOrderName, PartOrderRule, Song, SongPart, SongPartContent,
    SongPartContentType, SongPartId,
};
use serde::{Deserialize, Serialize};

/// The choices made for one song. Everything left empty follows the song and
/// the slide settings.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct SongOptions {
    /// The order the parts are sung in. [`None`] follows the song.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<SongOrder>,

    /// Parts that are left out of the order wherever they come, as `verse.2`.
    ///
    /// Only read: selections saved before the order could be changed have it.
    /// [`Self::arrange`] turns it into an order.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden_parts: BTreeSet<String>,

    /// The languages to show, in this order. Empty follows the slide settings.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,

    /// Text or notes. [`None`] follows the slide settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<SongContent>,

    /// By how many semitones the song is moved. [`None`] follows what the
    /// settings keep for it — see [`crate::logic::transposition`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transpose: Option<i8>,
}

/// The order chosen for one song.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum SongOrder {
    /// One of the orders the song has, by its key — see [`orders_of`]. By key
    /// and not as a list, so that it follows the song when that is changed.
    Named(String),
    /// Every part to sing, as `verse.2`, as often as it is sung.
    Custom(Vec<String>),
}

/// What of a song is put on the slides.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum SongContent {
    Text,
    /// The words with the chords over them.
    TextAndChords,
    Notes,
    /// The chords are above the staff here and not over the words.
    NotesAndChords,
}

impl SongOptions {
    pub fn is_default(&self) -> bool {
        *self == SongOptions::default()
    }

    /// Whether the languages or the content were chosen, which is what a view with
    /// slide settings of its own does not take over.
    pub fn changes_layout(&self) -> bool {
        !self.languages.is_empty() || self.content.is_some()
    }

    /// The same parts in the same key, laid out as the slide settings say.
    pub fn parts_only(&self) -> SongOptions {
        SongOptions {
            order: self.order.clone(),
            hidden_parts: self.hidden_parts.clone(),
            transpose: self.transpose,
            ..SongOptions::default()
        }
    }

    fn changes_order(&self) -> bool {
        self.order.is_some() || !self.hidden_parts.is_empty()
    }

    /// The parts to sing, in order and as often as they are sung.
    ///
    /// The song's own order where the choice would leave none: the song was
    /// changed since, and a song that is in the running order is there to be
    /// seen.
    pub fn sung_parts(&self, song: &Song) -> Vec<SongPartId> {
        let chosen = match &self.order {
            None => Vec::new(),
            Some(SongOrder::Named(_)) => self
                .named_order(song)
                .map(|order| order.to_part_ids(song))
                .unwrap_or_default(),
            Some(SongOrder::Custom(parts)) => parts
                .iter()
                .filter_map(|part| part.parse::<SongPartId>().ok())
                .filter(|id| song.part(id).is_some())
                .collect(),
        };
        let order = if chosen.is_empty() {
            own_order(song)
        } else {
            chosen
        };
        let shown: Vec<SongPartId> = order
            .iter()
            .copied()
            .filter(|id| !self.hidden_parts.contains(&id.to_string()))
            .collect();
        if shown.is_empty() { order } else { shown }
    }

    fn named_order<'song>(&self, song: &'song Song) -> Option<&'song PartOrder> {
        let Some(SongOrder::Named(key)) = &self.order else {
            return None;
        };
        orders_of(song)
            .into_iter()
            .find(|(known, _)| known == key)
            .map(|(_, order)| order)
    }

    /// The key of the song's order that is sung, as in [`orders_of`]. [`None`]
    /// if it is not one of them.
    pub fn chosen_order(&self, song: &Song) -> Option<String> {
        if !self.hidden_parts.is_empty() || matches!(self.order, Some(SongOrder::Custom(_))) {
            return None;
        }
        let orders = orders_of(song);
        match &self.order {
            Some(SongOrder::Named(key)) if orders.iter().any(|(known, _)| known == key) => {
                Some(key.clone())
            }
            _ => orders.into_iter().next().map(|(key, _)| key),
        }
    }

    /// Sings the song in the order with this key.
    pub fn choose_order(&mut self, song: &Song, key: &str) {
        let is_own = orders_of(song)
            .first()
            .is_none_or(|(first, _)| first == key);
        self.hidden_parts.clear();
        self.order = (!is_own).then(|| SongOrder::Named(key.to_string()));
    }

    /// Sings exactly these parts. Where that is what one of the song's orders
    /// says, that order is chosen.
    pub fn arrange(&mut self, song: &Song, parts: &[SongPartId]) {
        self.hidden_parts.clear();
        if parts == own_order(song) {
            self.order = None;
            return;
        }
        let named = orders_of(song)
            .into_iter()
            .find(|(_, order)| order.to_part_ids(song) == parts);
        self.order = Some(match named {
            Some((key, _)) => SongOrder::Named(key),
            None => SongOrder::Custom(parts.iter().map(|part| part.to_string()).collect()),
        });
    }

    /// The song as it is to be shown.
    ///
    /// A part left out is taken from the order and not from the song: another
    /// verse may be sung to its melody.
    pub fn apply_to_song(&self, song: &mut Song) {
        if self.changes_order() {
            // As it is, where it is one of the song's: its rule says more than
            // the list, and the notes of a song begin with the refrain by it.
            let order = match self.named_order(song) {
                Some(order) if self.hidden_parts.is_empty() => order.clone(),
                _ => PartOrder::new(
                    PartOrderName::Default,
                    PartOrderRule::Custom(self.sung_parts(song)),
                ),
            };
            song.part_orders = vec![order];
        }
        if self.changes_layout() {
            name_unlabelled_lyrics(song);
        }
        crate::logic::transposition::apply(song, self.transpose.unwrap_or(0));
    }

    /// The song with nothing in it but what is sung: the parts in its order
    /// and the languages shown. For reading and playing from, after
    /// [`apply_to_song`](Self::apply_to_song).
    ///
    /// The music of a part that goes stays with those sung to it.
    pub fn as_sung(&self, song: &Song, settings: &SlideSettings) -> Song {
        let languages = self.shown_languages(song, settings);
        let sung: Vec<SongPartId> = parts_of(song).iter().map(|part| part.id()).collect();
        let unsung: Vec<SongPartId> = song
            .parts()
            .iter()
            .map(|part| part.id())
            .filter(|id| !sung.is_empty() && !sung.contains(id))
            .collect();

        let mut as_sung = song.clone();
        for id in &unsung {
            as_sung = crate::logic::detail::editing::remove_part(&as_sung, id);
        }
        for part in as_sung.parts_mut() {
            let is_shown = |content: &SongPartContent| match &content.content_type {
                SongPartContentType::Lyrics { language } => languages
                    .iter()
                    .any(|wanted| language.matches(wanted, song.default_language.as_deref())),
                _ => true,
            };
            // A part that was never translated is sung as it is.
            if part
                .contents
                .iter()
                .any(|content| content.content_type.is_lyrics() && is_shown(content))
            {
                part.contents.retain(is_shown);
            }
        }
        as_sung
    }

    /// The slide settings as they are to be used for this song.
    pub fn apply_to_settings(&self, song: &Song, settings: &SlideSettings) -> SlideSettings {
        let mut settings = settings.clone();
        if !self.changes_layout() {
            // The song library makes no slide without words to divide it by.
            if let LanguageConfiguration::Complex(rows) = &settings.language
                && staves_without_language(rows) > 0
            {
                let languages = self.shown_languages(song, &settings);
                settings.language =
                    LanguageConfiguration::Complex(rows_with(rows.clone(), &languages, true));
            }
            return settings;
        }

        let languages = self.shown_languages(song, &settings);
        let notes = matches!(
            self.shown_content(song, &settings),
            SongContent::Notes | SongContent::NotesAndChords
        );
        if let Some(content) = self.content {
            settings.show_chords = content == SongContent::NotesAndChords;
            settings.chords_over_text = content == SongContent::TextAndChords;
        }

        settings.language = match (settings.language, notes) {
            (LanguageConfiguration::Complex(rows), _) => {
                LanguageConfiguration::Complex(rows_with(rows, &languages, notes))
            }
            (_, true) => LanguageConfiguration::Complex(rows_with(Vec::new(), &languages, notes)),
            (_, false) => match languages.as_slice() {
                [] => LanguageConfiguration::SingleLanguage(None),
                [language] => LanguageConfiguration::SingleLanguage(Some(language.clone())),
                _ => LanguageConfiguration::MultiLanguage(languages),
            },
        };
        settings
    }

    /// The languages the song is shown in, whether chosen here or taken from
    /// the slide settings. Empty for a song that names none.
    pub fn shown_languages(&self, song: &Song, settings: &SlideSettings) -> Vec<String> {
        let available = languages_of(song);
        let known = |wanted: &[String]| -> Vec<String> {
            wanted
                .iter()
                .map(|language| language.trim().to_lowercase())
                .filter(|language| available.contains(language))
                .collect()
        };

        let mut shown = known(&self.languages);
        if shown.is_empty() {
            shown = match &settings.language {
                LanguageConfiguration::SingleLanguage(language) => known(language.as_slice()),
                LanguageConfiguration::MultiLanguage(languages) if languages.is_empty() => {
                    available.clone()
                }
                LanguageConfiguration::MultiLanguage(languages) => known(languages),
                LanguageConfiguration::Complex(rows) => known(
                    &rows
                        .iter()
                        .filter_map(|row| match row {
                            SlideElement::Lyrics(language) => Some(language.clone()),
                            SlideElement::Notation => None,
                        })
                        .collect::<Vec<String>>(),
                ),
            };
        }
        if shown.is_empty() {
            let count = match &settings.language {
                LanguageConfiguration::Complex(rows) => staves_without_language(rows).max(1),
                _ => 1,
            };
            shown = available.into_iter().take(count).collect();
        }
        shown
    }

    /// What the song is shown as, whether chosen here or taken from the slide
    /// settings.
    fn shown_content(&self, song: &Song, settings: &SlideSettings) -> SongContent {
        if !song.has_voice_content() {
            return SongContent::Text;
        }
        self.content
            .unwrap_or_else(|| content_of_settings(settings))
    }

    /// The text of a classic `.song` file in the order chosen.
    ///
    /// That format is made into slides from its own text, because its `---`
    /// blocks do not survive in a [`Song`]. So the blocks are taken out of the
    /// text: each part of the song is one or more blocks, in the order sung.
    /// The tags come first.
    pub fn apply_to_classic_text(&self, song: &Song, text: &str) -> String {
        if !self.changes_order() {
            return text.to_string();
        }
        // Read differently than the library read it. Showing a verse too many
        // is better than losing the wrong one.
        let Some(blocks) = parts_of_blocks(song, text) else {
            return text.to_string();
        };
        let blocks_at = |place: Option<usize>| {
            blocks
                .iter()
                .filter(move |(_, part)| *part == place)
                .map(|(block, _)| block.as_str())
        };
        let own = own_order(song);
        let sung = self.sung_parts(song);
        blocks_at(None)
            .chain(
                sung.iter()
                    .filter_map(|id| own.iter().position(|known| known == id))
                    .flat_map(|place| blocks_at(Some(place))),
            )
            .collect::<Vec<&str>>()
            .join("\n\n")
    }
}

/// The blocks of a classic `.song` file, each with the part it belongs to, as
/// its position in the order sung. A block of tags belongs to none.
///
/// [`None`] if the text does not read as `song`.
pub fn parts_of_blocks(song: &Song, text: &str) -> Option<Vec<(String, Option<usize>)>> {
    let lines_of =
        |text: &str| -> Vec<String> { text.lines().map(|line| line.trim().to_string()).collect() };

    let mut parts = song.ordered_parts().into_iter().enumerate();
    // What is still to come of the part being read, and which one it is.
    let mut rest: Vec<String> = Vec::new();
    let mut current = 0;

    let mut read = Vec::new();
    for block in blocks_of(text) {
        if block.trim_start().starts_with('#') {
            read.push((block, None));
            continue;
        }
        if rest.is_empty() {
            let (index, part) = parts.next()?;
            rest = lines_of(&text_of(part));
            current = index;
        }
        let lines = lines_of(&block);
        if !rest.starts_with(&lines) {
            return None;
        }
        rest.drain(..lines.len());
        read.push((block, Some(current)));
    }
    Some(read)
}

/// What the slide settings show, for a song that has notes.
pub fn content_of_settings(settings: &SlideSettings) -> SongContent {
    match &settings.language {
        LanguageConfiguration::Complex(rows) if rows.contains(&SlideElement::Notation) => {
            if settings.show_chords {
                SongContent::NotesAndChords
            } else {
                SongContent::Notes
            }
        }
        _ if settings.chords_over_text => SongContent::TextAndChords,
        _ => SongContent::Text,
    }
}

/// The languages a song has lyrics in: its own first, then the others.
pub fn languages_of(song: &Song) -> Vec<String> {
    // As the file has them, which is also how the song library picks one when
    // none is asked for.
    let mut languages: Vec<String> = Vec::new();
    for (language, _) in song.parts().iter().flat_map(|part| part.all_lyrics()) {
        if let Some(code) = language.code()
            && !languages.iter().any(|known| known == code)
        {
            languages.push(code.to_string());
        }
    }
    if let Some(own) = song.default_language.as_deref() {
        let own = own.trim().to_lowercase();
        let unlabelled = song.parts().iter().any(|part| {
            part.all_lyrics()
                .any(|(language, _)| *language == LyricLanguage::Default)
        });
        if unlabelled || languages.contains(&own) {
            languages.retain(|language| *language != own);
            languages.insert(0, own);
        }
    }
    languages
}

/// Whether any part of the song has chords that would be shown with its notes.
pub fn has_chords(song: &Song) -> bool {
    song.parts()
        .iter()
        .any(|part| song.voice_for_part(part).is_some() && song.chords_for_part(part).is_some())
}

fn own_order(song: &Song) -> Vec<SongPartId> {
    song.ordered_parts().iter().map(|part| part.id()).collect()
}

/// The orders a song has, each with the key it is chosen by. The first is the
/// song's own. Of two with the same key only the first can be chosen.
pub fn orders_of(song: &Song) -> Vec<(String, &PartOrder)> {
    let mut orders: Vec<(String, &PartOrder)> = Vec::new();
    for order in &song.part_orders {
        let key = match (&order.name, order.rule()) {
            (PartOrderName::Custom(name), _) => name.as_str(),
            // As `.song.yml` calls them, which can have both without a name.
            (_, PartOrderRule::VerseRefrainBridgeRefrain) => "verse-refrain-verse",
            (_, PartOrderRule::RefrainVerseBridgeRefrain) => "refrain-verse-refrain",
            (_, PartOrderRule::Custom(_)) => "default",
        };
        if !orders.iter().any(|(known, _)| known == key) {
            orders.push((key.to_string(), order));
        }
    }
    orders
}

/// Every part that is sung, once, in the order it first comes.
pub fn parts_of(song: &Song) -> Vec<&SongPart> {
    let mut parts: Vec<&SongPart> = Vec::new();
    for part in song.ordered_parts() {
        if !parts.iter().any(|known| known.id() == part.id()) {
            parts.push(part);
        }
    }
    parts
}

/// How a part begins, to tell the verses apart by more than their numbers.
pub fn first_line_of(song: &Song, part: &SongPart, language: Option<&str>) -> String {
    part.lyrics_for(language, song.default_language.as_deref())
        .and_then(|content| {
            lyrics_for_reading(&content.content)
                .lines()
                .find(|line| !line.trim().is_empty())
                .map(|line| line.trim().to_string())
        })
        .unwrap_or_default()
}

/// How many staves there are in a layout that names no language. Each of them
/// shows one of the song's, in the order the song has them.
fn staves_without_language(rows: &[SlideElement]) -> usize {
    if rows.iter().all(|row| *row == SlideElement::Notation) {
        rows.len()
    } else {
        0
    }
}

/// The rows of a slide with these languages in them, with or without notes.
///
/// The rows the slide settings name keep their places: the languages go where
/// the first of theirs was, and the staff stays above or below the text.
fn rows_with(rows: Vec<SlideElement>, languages: &[String], notes: bool) -> Vec<SlideElement> {
    // A song that names no language has its lyrics shown for whatever language
    // is asked for first.
    let mut lyrics: Vec<SlideElement> = if languages.is_empty() {
        vec![SlideElement::Lyrics(String::new())]
    } else {
        languages
            .iter()
            .cloned()
            .map(SlideElement::Lyrics)
            .collect()
    };

    let mut next = Vec::new();
    for row in rows {
        match row {
            SlideElement::Notation if notes => next.push(SlideElement::Notation),
            SlideElement::Notation => {}
            SlideElement::Lyrics(_) => next.append(&mut lyrics),
        }
    }
    next.append(&mut lyrics);
    if notes && !next.contains(&SlideElement::Notation) {
        next.insert(0, SlideElement::Notation);
    }
    next
}

/// Lyrics without a language get the song's own, so that they are found when
/// that language is asked for by name.
fn name_unlabelled_lyrics(song: &mut Song) {
    let Some(own) = song.default_language.clone() else {
        return;
    };
    let named = LyricLanguage::specific(&own);
    for part in song.parts_mut() {
        if part.lyrics_in(&named).is_some() {
            continue;
        }
        for content in &mut part.contents {
            if let SongPartContentType::Lyrics { language } = &mut content.content_type
                && *language == LyricLanguage::Default
            {
                *language = named.clone();
            }
        }
    }
}

/// The text of a part of a classic song, which has one language at most.
fn text_of(part: &SongPart) -> String {
    part.all_lyrics()
        .next()
        .map(|(_, content)| content.content.clone())
        .unwrap_or_default()
}

/// The blocks of a text, which are what blank lines separate.
fn blocks_of(text: &str) -> Vec<String> {
    let mut blocks: Vec<Vec<&str>> = vec![Vec::new()];
    for line in text.lines() {
        if line.trim().is_empty() {
            blocks.push(Vec::new());
        } else if let Some(block) = blocks.last_mut() {
            block.push(line);
        }
    }
    blocks
        .into_iter()
        .filter(|block| !block.is_empty())
        .map(|block| block.join("\n"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::export::song_from_content;
    use cantara_songlib::exporter::slides::slides_from_song;
    use cantara_songlib::slides::{Slide, SlideContent, SlideRowKind};
    use cantara_songlib::song::SongPartType;

    fn hiding(parts: &[&str]) -> SongOptions {
        SongOptions {
            hidden_parts: parts.iter().map(|part| part.to_string()).collect(),
            ..SongOptions::default()
        }
    }

    /// German without a label, English with one, notes and chords on the first
    /// verse only.
    fn bilingual() -> Song {
        let mut song = Song::new("Zwei");
        song.default_language = Some("de".to_string());
        for number in ["eins", "zwei"] {
            let id = song.add_part_of_type(SongPartType::Verse, None);
            let part = song.part_mut(&id).unwrap();
            part.add_content(cantara_songlib::song::SongPartContent::lyrics(
                LyricLanguage::Default,
                format!("Deutsch {number}"),
            ));
            part.add_content(cantara_songlib::song::SongPartContent::lyrics(
                LyricLanguage::specific("en"),
                format!("English {number}"),
            ));
        }
        let first: SongPartId = "verse.1".parse().unwrap();
        let part = song.part_mut(&first).unwrap();
        for (kind, content) in [
            (SongPartContentType::LeadVoice, "c4 d e f"),
            (SongPartContentType::Chords, "c1"),
        ] {
            part.add_content(cantara_songlib::song::SongPartContent::new(kind, content));
        }
        song.part_mut(&"verse.2".parse().unwrap())
            .unwrap()
            .is_repetition_of = Some(first);
        song
    }

    fn bare() -> SlideSettings {
        SlideSettings {
            title_slide: false,
            empty_last_slide: false,
            show_spoiler: false,
            ..SlideSettings::default()
        }
    }

    fn slides(song: &Song, options: &SongOptions, settings: &SlideSettings) -> Vec<Slide> {
        let settings = options.apply_to_settings(song, settings);
        let mut song = song.clone();
        options.apply_to_song(&mut song);
        slides_from_song(&song, &settings.for_songlib())
    }

    /// The rows of a slide: `notes`, or the text.
    fn rows(slide: &Slide) -> Vec<String> {
        match &slide.slide_content {
            SlideContent::Complex(complex) => complex
                .rows
                .iter()
                .map(|row| match row.kind {
                    SlideRowKind::Notation { .. } => "notes".to_string(),
                    SlideRowKind::Lyrics { .. } => row.content.clone(),
                })
                .collect(),
            SlideContent::MultiLanguageMainContent(multi) => multi.main_text_list.clone(),
            SlideContent::SingleLanguageMainContent(main) => vec![main.clone().main_text()],
            other => panic!("not a content slide: {other:?}"),
        }
    }

    #[test]
    fn nothing_chosen_changes_nothing() {
        let song = bilingual();
        let mut same = song.clone();
        SongOptions::default().apply_to_song(&mut same);
        assert_eq!(same, song);
        assert_eq!(
            SongOptions::default().apply_to_settings(&song, &bare()),
            bare()
        );
    }

    #[test]
    fn a_verse_left_out_still_lends_its_melody() {
        let mut options = hiding(&["verse.1"]);
        options.content = Some(SongContent::Notes);
        let slides = slides(&bilingual(), &options, &bare());
        assert_eq!(slides.len(), 1);
        assert_eq!(rows(&slides[0]), ["notes", "Deutsch zwei"]);
    }

    #[test]
    fn leaving_out_every_part_shows_them_all() {
        let slides = slides(&bilingual(), &hiding(&["verse.1", "verse.2"]), &bare());
        assert_eq!(slides.len(), 2);
    }

    #[test]
    fn the_languages_come_in_the_order_chosen() {
        let song = bilingual();
        assert_eq!(languages_of(&song), ["de", "en"]);
        for (chosen, shown) in [
            (vec!["en"], vec!["English eins"]),
            (vec!["de"], vec!["Deutsch eins"]),
            (vec!["en", "de"], vec!["English eins", "Deutsch eins"]),
            // Not one of the song's.
            (vec!["fr"], vec!["Deutsch eins"]),
        ] {
            let options = SongOptions {
                languages: chosen.iter().map(|code| code.to_string()).collect(),
                ..SongOptions::default()
            };
            assert_eq!(rows(&slides(&song, &options, &bare())[0]), shown);
        }
    }

    #[test]
    fn notes_and_chords_are_chosen_apart() {
        let song = bilingual();
        assert!(has_chords(&song));
        let abc = |content| {
            let options = SongOptions {
                content: Some(content),
                ..SongOptions::default()
            };
            let slides = slides(&song, &options, &bare());
            let SlideContent::Complex(complex) = &slides[0].slide_content else {
                panic!("notes need rows");
            };
            complex.rows[0].content.clone()
        };
        assert!(!abc(SongContent::Notes).contains("\"C\""));
        assert!(abc(SongContent::NotesAndChords).contains("\"C\""));
    }

    #[test]
    fn chords_can_be_over_the_words_instead() {
        let song = bilingual();
        let over = |options: &SongOptions, settings: &SlideSettings| -> Vec<bool> {
            slides(&song, options, settings)
                .iter()
                .map(|slide| match &slide.slide_content {
                    SlideContent::Complex(complex) => {
                        assert!(!complex.rows.iter().any(|row| row.is_notation()));
                        complex.rows[0].has_chords()
                    }
                    _ => false,
                })
                .collect()
        };
        let choosing = |content| SongOptions {
            content: Some(content),
            ..SongOptions::default()
        };
        let by_default = SlideSettings {
            chords_over_text: true,
            ..bare()
        };
        let staff = SlideSettings {
            language: LanguageConfiguration::Complex(vec![
                SlideElement::Notation,
                SlideElement::Lyrics("de".to_string()),
            ]),
            ..bare()
        };

        // The second verse is sung to the melody and the chords of the first.
        for settings in [&bare(), &by_default, &staff] {
            let chosen = choosing(SongContent::TextAndChords);
            assert_eq!(over(&chosen, settings), [true, true]);
            assert_eq!(over(&choosing(SongContent::Text), settings), [false, false]);
        }
        assert_eq!(over(&SongOptions::default(), &by_default), [true, true]);

        assert_eq!(content_of_settings(&bare()), SongContent::Text);
        assert_eq!(content_of_settings(&by_default), SongContent::TextAndChords);
        assert_eq!(content_of_settings(&staff), SongContent::NotesAndChords);

        // One language chosen changes nothing about the chords.
        let english = SongOptions {
            languages: vec!["en".to_string()],
            ..SongOptions::default()
        };
        assert_eq!(over(&english, &by_default), [true, true]);
    }

    #[test]
    fn a_layout_of_rows_keeps_its_order() {
        let song = bilingual();
        let settings = SlideSettings {
            language: LanguageConfiguration::Complex(vec![
                SlideElement::Lyrics("de".to_string()),
                SlideElement::Notation,
            ]),
            ..bare()
        };
        let english = SongOptions {
            languages: vec!["en".to_string()],
            ..SongOptions::default()
        };
        assert_eq!(
            rows(&slides(&song, &english, &settings)[0]),
            ["English eins", "notes"]
        );
        let text = SongOptions {
            content: Some(SongContent::Text),
            ..SongOptions::default()
        };
        assert_eq!(rows(&slides(&song, &text, &settings)[0]), ["Deutsch eins"]);
    }

    /// Asked for notes, a song without a stated language still shows its text.
    #[test]
    fn a_song_without_a_language_can_have_notes() {
        let mut song = Song::new("Eins");
        let id = song.add_part_of_type(SongPartType::Verse, None);
        let part = song.part_mut(&id).unwrap();
        part.add_content(cantara_songlib::song::SongPartContent::lyrics(
            LyricLanguage::Default,
            "La la",
        ));
        part.add_content(cantara_songlib::song::SongPartContent::new(
            SongPartContentType::LeadVoice,
            "c4 d",
        ));
        let options = SongOptions {
            content: Some(SongContent::Notes),
            ..SongOptions::default()
        };
        assert_eq!(
            rows(&slides(&song, &options, &bare())[0]),
            ["notes", "La la"]
        );
    }

    const CLASSIC: &str = "#title: Lied\n\nVers eins\n---\nfirst\n\nRefrain\n\nVers zwei a\n\nVers zwei b\n\nRefrain\n";

    #[test]
    fn a_classic_song_loses_the_blocks_of_the_part() {
        let song = song_from_content("Lied.song", CLASSIC).unwrap();
        assert_eq!(
            hiding(&["verse.2"]).apply_to_classic_text(&song, CLASSIC),
            "#title: Lied\n\nVers eins\n---\nfirst\n\nRefrain\n\nRefrain"
        );
        assert_eq!(
            hiding(&["chorus.1"]).apply_to_classic_text(&song, CLASSIC),
            "#title: Lied\n\nVers eins\n---\nfirst\n\nVers zwei a\n\nVers zwei b"
        );
    }

    fn singing(parts: &[&str]) -> SongOptions {
        SongOptions {
            order: Some(SongOrder::Custom(
                parts.iter().map(|part| part.to_string()).collect(),
            )),
            ..SongOptions::default()
        }
    }

    #[test]
    fn a_classic_song_is_put_in_any_order() {
        let song = song_from_content("Lied.song", CLASSIC).unwrap();
        assert_eq!(
            singing(&["chorus.1", "verse.2", "verse.1", "verse.1"])
                .apply_to_classic_text(&song, CLASSIC),
            "#title: Lied\n\nRefrain\n\nVers zwei a\n\nVers zwei b\n\n\
             Vers eins\n---\nfirst\n\nVers eins\n---\nfirst"
        );
    }

    #[test]
    fn a_part_is_shown_as_often_as_it_is_sung() {
        let options = singing(&["verse.2", "verse.1", "verse.2", "bridge.7"]);
        let shown: Vec<Vec<String>> = slides(&bilingual(), &options, &bare())
            .iter()
            .map(rows)
            .collect();
        assert_eq!(
            shown,
            [["Deutsch zwei"], ["Deutsch eins"], ["Deutsch zwei"]]
        );

        // Nothing of it is in the song any more.
        let slides = slides(&bilingual(), &singing(&["bridge.7"]), &bare());
        assert_eq!(slides.len(), 2);
    }

    /// The song's own order, one with a name, and one that is a rule.
    fn with_orders() -> Song {
        let mut song = bilingual();
        let id = song.add_part_of_type(SongPartType::Refrain, None);
        song.part_mut(&id)
            .unwrap()
            .add_content(cantara_songlib::song::SongPartContent::lyrics(
                LyricLanguage::Default,
                "Refrain",
            ));
        let first: SongPartId = "verse.1".parse().unwrap();
        song.part_orders = vec![
            PartOrder::new(
                PartOrderName::Default,
                PartOrderRule::VerseRefrainBridgeRefrain,
            ),
            PartOrder::new(
                PartOrderName::Custom("Kurz".to_string()),
                PartOrderRule::Custom(vec![first, id]),
            ),
            PartOrder::new(
                PartOrderName::Default,
                PartOrderRule::RefrainVerseBridgeRefrain,
            ),
        ];
        song
    }

    #[test]
    fn an_order_of_the_song_is_chosen_by_its_key() {
        let song = with_orders();
        let keys: Vec<String> = orders_of(&song).into_iter().map(|(key, _)| key).collect();
        assert_eq!(
            keys,
            ["verse-refrain-verse", "Kurz", "refrain-verse-refrain"]
        );

        let mut options = SongOptions::default();
        assert_eq!(options.chosen_order(&song).as_ref(), Some(&keys[0]));
        assert_eq!(options.sung_parts(&song).len(), 4);

        options.choose_order(&song, "Kurz");
        assert_eq!(options.chosen_order(&song).as_deref(), Some("Kurz"));
        assert_eq!(options.sung_parts(&song).len(), 2);

        options.choose_order(&song, "refrain-verse-refrain");
        let mut sung = song.clone();
        options.apply_to_song(&mut sung);
        assert!(sung.part_orders[0].is_refrain_first());

        options.choose_order(&song, &keys[0]);
        assert!(options.is_default());

        // The song has lost the order since.
        options.order = Some(SongOrder::Named("Lang".to_string()));
        assert_eq!(options.chosen_order(&song).as_ref(), Some(&keys[0]));
        assert_eq!(options.sung_parts(&song), own_order(&song));
    }

    #[test]
    fn an_arrangement_the_song_has_is_that_order() {
        let song = with_orders();
        let mut options = hiding(&["verse.2"]);
        assert_eq!(options.chosen_order(&song), None);

        let mut parts = options.sung_parts(&song);
        parts.push(parts[0]);
        options.arrange(&song, &parts);
        assert!(options.hidden_parts.is_empty());
        assert_eq!(options.chosen_order(&song), None);
        assert_eq!(options.sung_parts(&song), parts);

        options.arrange(&song, &own_order(&song));
        assert!(options.is_default());

        let short = orders_of(&song)[1].1.to_part_ids(&song);
        options.arrange(&song, &short);
        assert_eq!(options.order, Some(SongOrder::Named("Kurz".to_string())));
    }

    #[test]
    fn a_choice_is_written_only_where_it_was_made() {
        assert_eq!(
            serde_json::to_string(&SongOptions::default()).unwrap(),
            "{}"
        );
        let options = SongOptions {
            content: Some(SongContent::NotesAndChords),
            ..hiding(&["verse.2"])
        };
        let written = serde_json::to_string(&options).unwrap();
        assert_eq!(
            written,
            r#"{"hidden_parts":["verse.2"],"content":"notes_and_chords"}"#
        );
        assert_eq!(
            serde_json::from_str::<SongOptions>(&written).unwrap(),
            options
        );
        assert_eq!(
            serde_json::to_string(&singing(&["verse.2", "verse.2"])).unwrap(),
            r#"{"order":{"custom":["verse.2","verse.2"]}}"#
        );
    }

    /// What is read and played from has what is on the slides, and nothing
    /// that is not.
    #[test]
    fn the_song_as_sung_has_what_was_chosen_and_nothing_else() {
        let as_sung = |options: &SongOptions, settings: &SlideSettings| {
            let mut song = bilingual();
            options.apply_to_song(&mut song);
            options.as_sung(&song, settings)
        };
        let lyrics = |song: &Song| -> Vec<String> {
            song.parts()
                .iter()
                .flat_map(|part| part.all_lyrics())
                .map(|(_, content)| content.content.clone())
                .collect()
        };

        let second = as_sung(&hiding(&["verse.1"]), &bare());
        assert_eq!(lyrics(&second), ["Deutsch zwei"]);
        let part = &second.parts()[0];
        assert!(part.is_repetition_of.is_none());
        assert_eq!(part.own_voice().unwrap().content, "c4 d e f");
        assert_eq!(part.own_chords().unwrap().content, "c1");

        let both = SongOptions {
            languages: vec!["en".to_string(), "de".to_string()],
            ..hiding(&["verse.2"])
        };
        assert_eq!(
            lyrics(&as_sung(&both, &bare())),
            ["Deutsch eins", "English eins"]
        );
    }

    /// A classic song and one without a language are not emptied by the
    /// question which languages are shown.
    #[test]
    fn a_song_that_names_no_language_keeps_its_words() {
        let content = std::fs::read_to_string("testfiles/Amazing Grace.song").unwrap();
        let song = song_from_content("Amazing Grace.song", &content).unwrap();
        let sung = SongOptions::default().as_sung(&song, &bare());
        assert_eq!(sung.parts().len(), parts_of(&song).len());
        assert!(sung.has_lyrics_content());
    }
}
