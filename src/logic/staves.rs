//! Slides with more than one staff, each with the words of another language.
//!
//! The song library writes the words of the first language under every staff of
//! a slide. Here the second staff gets those of the second language, and so on.
//! A staff for which there is no further language goes: it would only repeat
//! the one above it.

use std::ops::Range;

use cantara_songlib::exporter::abc::{AbcSettings, PartPhrases};
use cantara_songlib::slides::{ComplexSlide, Slide, SlideContent, SlideRow, SlideRowKind};
use cantara_songlib::song::{Song, SongPart};

/// Gives every staff of the `slides` of `song` its language.
///
/// `sung_parts` says which part each slide shows, see
/// [`sung_parts::of_slides`](super::sung_parts::of_slides). Where that is not
/// known, the words of the further languages are shown as text.
pub fn give_each_its_language(
    slides: &mut [Slide],
    song: &Song,
    sung_parts: &[Option<usize>],
    show_chords: bool,
) {
    // As the song library makes the first one.
    let abc_settings = AbcSettings {
        include_chords: show_chords,
        ..AbcSettings::default()
    };
    let parts = song.ordered_parts();
    // The part of the slide before, its melody and how many of its lines have
    // been shown.
    let mut current: Option<(usize, Option<PartPhrases>, usize)> = None;

    for (index, slide) in slides.iter_mut().enumerate() {
        let SlideContent::Complex(slide) = &mut slide.slide_content else {
            continue;
        };
        if slide.rows.iter().filter(|row| row.is_notation()).count() < 2 {
            // Every slide of a part has as many staves as the others, or there
            // is no melody at all.
            continue;
        }

        let place = sung_parts.get(index).copied().flatten();
        let Some((place, part)) = place.and_then(|place| Some((place, *parts.get(place)?))) else {
            set_further_staves(slide, |_| None);
            continue;
        };
        if current.as_ref().is_none_or(|(known, ..)| *known != place) {
            current = Some((place, PartPhrases::of(song, part, &abc_settings), 0));
        }
        let Some((_, phrases, shown)) = &mut current else {
            continue;
        };
        let lines = *shown..*shown + slide.line_count;
        *shown = lines.end;
        set_further_staves(slide, |language| {
            staff(song, part, phrases.as_ref()?, lines.clone(), language)
        });
    }
}

/// Replaces every staff but the first by what `staff_in` makes for its
/// language, or takes it away.
fn set_further_staves(slide: &mut ComplexSlide, staff_in: impl Fn(&str) -> Option<SlideRow>) {
    let lyrics: Vec<(usize, Option<String>)> = slide
        .rows
        .iter()
        .enumerate()
        .filter_map(|(place, row)| match &row.kind {
            SlideRowKind::Lyrics { language } => Some((place, language.clone())),
            SlideRowKind::Notation { .. } => None,
        })
        .collect();

    let mut staves = 0;
    let mut repeated = Vec::new();
    let mut rows = Vec::with_capacity(slide.rows.len());
    for (place, mut row) in std::mem::take(&mut slide.rows).into_iter().enumerate() {
        if row.is_notation() {
            let number = staves;
            staves += 1;
            if number > 0 {
                let Some((words, Some(language))) = lyrics.get(number) else {
                    continue;
                };
                let Some(staff) = staff_in(language) else {
                    continue;
                };
                row = staff;
                repeated.push(*words);
            }
        } else if repeated.contains(&place) {
            row = row.also_shown_in_notation();
        }
        rows.push(row);
    }
    slide.rows = rows;
}

/// The melody of these `lines` of a part with the words in `language`.
fn staff(
    song: &Song,
    part: &SongPart,
    phrases: &PartPhrases,
    lines: Range<usize>,
    language: &str,
) -> Option<SlideRow> {
    let (_, content) = part
        .all_lyrics()
        .find(|(known, _)| known.matches(language, song.default_language.as_deref()))?;
    // A blank line is no line of the melody.
    let words: Vec<&str> = content
        .content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let lines = lines.start.min(phrases.len())..lines.end.min(phrases.len());
    let syllables = lines.clone().map(|line| phrases.syllables(line)).sum();
    let abc = phrases.excerpt_with_lyrics(lines, &words.join("\n"))?;
    Some(SlideRow::notation(abc, syllables))
}

#[cfg(test)]
mod tests {
    use crate::logic::presentation::slides_from_song_content;
    use crate::logic::settings::SlideSettings;
    use cantara_songlib::slides::{LanguageConfiguration, SlideContent, SlideElement};

    const LYRICS: [(&str, &str); 3] = [
        ("de", "Ei -- ne Zei -- le\n        zwei -- te Zei -- le"),
        ("en", "On -- ly one line\n        and the next line"),
        ("fr", "U -- ne li -- gne\n        en -- core une li"),
    ];

    /// A song in the first `languages` of [`LYRICS`].
    fn song(languages: usize, notes: bool) -> String {
        let mut song = String::from(
            "version: 0.1\ntitle: Lied\ndefault_language: de\nparts:\n  - type: stanza\n    contents:\n",
        );
        if notes {
            song += "    - type: voice\n      content: |\n        c4 d e f | g a b c\n";
        }
        for (language, text) in &LYRICS[..languages] {
            song += &format!(
                "    - type: lyrics\n      number: 1\n      language: {language}\n      content: |\n        {text}\n"
            );
        }
        song
    }

    /// What is seen of every slide: `♪` and the words below a staff, or the
    /// words alone.
    fn shown(song: &str, rows: &[&str], max_lines: Option<usize>) -> Vec<Vec<String>> {
        let settings = SlideSettings {
            title_slide: false,
            empty_last_slide: false,
            show_spoiler: false,
            max_lines,
            language: LanguageConfiguration::Complex(
                rows.iter().map(|row| SlideElement::parse(row)).collect(),
            ),
            ..SlideSettings::default()
        };
        slides_from_song_content(song, "Lied.song.yml", &settings, "x", &[])
            .unwrap()
            .iter()
            .map(|slide| {
                let SlideContent::Complex(slide) = &slide.slide_content else {
                    panic!("{slide:?}");
                };
                slide
                    .rows_without_repetition()
                    .map(|row| {
                        if !row.is_notation() {
                            return row.content.clone();
                        }
                        let words: Vec<&str> = row
                            .content
                            .lines()
                            .filter_map(|line| line.strip_prefix("w:"))
                            .collect();
                        format!("♪{}", words.join("/"))
                    })
                    .collect()
            })
            .collect()
    }

    const DE: &str = "♪Ei-ne Zei-le/zwei-te Zei-le";
    const EN: &str = "♪On-ly one line/and the next line";

    #[test]
    fn staves_without_a_language_take_those_of_the_song() {
        let two = ["notation", "notation"];
        assert_eq!(shown(&song(3, true), &two, None), [[DE, EN]]);
        assert_eq!(shown(&song(1, true), &two, None), [[DE]]);
        assert_eq!(shown(&song(3, true), &["notation"], None), [[DE]]);
    }

    #[test]
    fn a_song_without_notes_shows_its_words() {
        let two = ["notation", "notation"];
        assert_eq!(
            shown(&song(3, false), &two, None),
            [[
                "Eine Zeile\nzweite Zeile",
                "Only one line\nand the next line"
            ]]
        );
        assert_eq!(
            shown(&song(1, false), &two, None),
            [["Eine Zeile\nzweite Zeile"]]
        );
    }

    #[test]
    fn a_song_that_names_no_language_shows_its_words_once() {
        let unnamed = song(1, true)
            .replace("default_language: de\n", "")
            .replace("      language: de\n", "");
        assert_eq!(shown(&unnamed, &["notation", "notation"], None), [[DE]]);
    }

    #[test]
    fn every_staff_has_the_lines_of_its_slide() {
        assert_eq!(
            shown(&song(2, true), &["notation", "notation"], Some(1)),
            [
                ["♪Ei-ne Zei-le", "♪On-ly one line"],
                ["♪zwei-te Zei-le", "♪and the next line"],
            ]
        );
    }

    #[test]
    fn staves_take_the_languages_named_and_no_others() {
        let song = song(3, true);
        assert_eq!(
            shown(&song, &["notation", "en", "notation", "de"], None),
            [[EN, DE]]
        );
        assert_eq!(shown(&song, &["notation", "notation", "en"], None), [[EN]]);
        assert_eq!(
            shown(&song, &["notation", "de", "en"], None),
            [[DE, "Only one line\nand the next line"]]
        );
    }
}
