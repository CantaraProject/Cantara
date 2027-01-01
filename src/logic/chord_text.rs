//! The chords of a song over its words.
//!
//! Where a chord stands is known by the song library, from the notes or, for
//! songs of SongBeamer, from the file; see [`cantara_songlib::chord_text`]. A slide whose division asks for chords has
//! them already. What is here is for the pages that show them whatever the
//! slides show, and for setting the lines.

use cantara_songlib::chord_text::{ChordLine, ChordPiece, TextChord, chords_over_lyrics};
use cantara_songlib::exporter::slides::lyrics_for_reading;
use cantara_songlib::slides::{ComplexSlide, SlideContent, SlideRow};
use cantara_songlib::song::{Song, SongPart, SongPartContent};

use super::states::SlideChapter;

pub use cantara_songlib::chord_text::has_chords_over_lyrics as has_chords;

pub fn chapter_has_chords(chapter: &SlideChapter) -> bool {
    chapter.song.as_ref().is_some_and(|song| has_chords(song))
}

/// The lines of these lyrics with the chords over them. [`None`] where the part
/// has none.
pub fn lines_of(song: &Song, part: &SongPart, lyrics: &SongPartContent) -> Option<Vec<ChordLine>> {
    let mut lines = chords_over_lyrics(song, part, lyrics)?;
    // As many as there are without chords: the text ends in a line break, and
    // not in a blank line.
    lines.truncate(lyrics_for_reading(&lyrics.content).lines().count());
    Some(lines)
}

/// Every slide of a chapter with the chords over its words, whether or not the
/// room sees them. One that shows notes, or has no chords, is as it was.
pub fn slides_with_chords(chapter: &SlideChapter) -> Vec<SlideContent> {
    let song = chapter.song.as_ref().filter(|song| has_chords(song));
    let parts = song.map(|song| song.ordered_parts()).unwrap_or_default();
    // The part the slide before was from, and how many of its lines are over.
    let mut last: Option<(usize, usize)> = None;

    chapter
        .slides
        .iter()
        .enumerate()
        .map(|(index, slide)| {
            let content = &slide.slide_content;
            let rows = rows_of(content);
            let sung = chapter.sung_parts.get(index).copied().flatten();
            let (Some(song), Some(sung), Some(first)) = (song, sung, rows.first()) else {
                return content.clone();
            };
            let Some(part) = parts.get(sung) else {
                return content.clone();
            };

            let begun = last
                .filter(|(part, _)| *part == sung)
                .map_or(0, |(_, lines)| lines);
            last = Some((sung, begun + words_in(&first.content).count()));
            if first.has_chords() || has_notes(content) {
                return content.clone();
            }
            let found = part
                .all_lyrics()
                .filter_map(|(_, lyrics)| lines_of(song, part, lyrics))
                .find_map(|lines| lines_on_slide(&first.content, &lines, begun));
            let Some(lines) = found else {
                return content.clone();
            };

            let line_count = lines.len();
            let mut rows = rows;
            if let Some(first) = rows.first_mut() {
                first.chords = lines.into_iter().map(|line| line.chords).collect();
            }
            SlideContent::Complex(ComplexSlide {
                rows,
                spoiler: spoiler_of(content),
                meta_text: None,
                line_count,
            })
        })
        .collect()
}

/// Gives `lyrics` other words, and leaves the chords that stand over them where
/// they were: over the same letter of the same line.
pub fn change_words(lyrics: &mut SongPartContent, text: &str) {
    if !lyrics.text_chords.is_empty() {
        // Read back from the file, the text begins with its first words.
        let text = text.trim();
        let before: Vec<&str> = lyrics.content.lines().collect();
        let after: Vec<&str> = text.lines().collect();
        let mut chords = vec![Vec::new(); after.len()];
        let changes = similar::capture_diff_slices(similar::Algorithm::Myers, &before, &after);

        for (_, old, new) in changes.iter().map(similar::DiffOp::as_tag_tuple) {
            for (old, new) in old.zip(new) {
                let (Some(own), Some(chords)) = (lyrics.text_chords.get(old), chords.get_mut(new))
                else {
                    continue;
                };
                *chords = own.clone();
                move_chords(chords, before[old], after[new]);
            }
        }
        lyrics.text_chords = chords;
        lyrics.content = text.to_string();
        return;
    }
    lyrics.content = text.to_string();
}

/// Moves chords over `before` to the same letters of `after`. One whose letter
/// is gone stands where the letter was.
fn move_chords(chords: &mut [TextChord], before: &str, after: &str) {
    let before: Vec<char> = before.chars().collect();
    let after: Vec<char> = after.chars().collect();
    let changes = similar::capture_diff_slices(similar::Algorithm::Myers, &before, &after);

    for chord in chords {
        let found = changes
            .iter()
            .map(similar::DiffOp::as_tag_tuple)
            .find(|(_, old, _)| old.contains(&chord.position));
        chord.position = match found {
            Some((_, old, new)) => new.end.min(new.start + chord.position - old.start),
            // After the last word.
            None => after.len(),
        };
    }
}

/// A slide without the chords over its words.
pub fn without_chords(content: SlideContent) -> SlideContent {
    match content {
        SlideContent::Complex(mut complex) => {
            for row in &mut complex.rows {
                row.chords.clear();
            }
            SlideContent::Complex(complex)
        }
        other => other,
    }
}

fn has_notes(content: &SlideContent) -> bool {
    matches!(content, SlideContent::Complex(complex) if complex.rows.iter().any(SlideRow::is_notation))
}

/// The words on a slide, a row for each language.
fn rows_of(content: &SlideContent) -> Vec<SlideRow> {
    let row = |text: String| SlideRow::lyrics(None, text);
    match content {
        SlideContent::SingleLanguageMainContent(main) => vec![row(main.clone().main_text())],
        SlideContent::MultiLanguageMainContent(multi) => {
            multi.main_text_list.iter().cloned().map(row).collect()
        }
        SlideContent::Complex(complex) => complex
            .rows
            .iter()
            .filter(|row| !row.is_notation())
            .cloned()
            .collect(),
        _ => Vec::new(),
    }
}

fn spoiler_of(content: &SlideContent) -> Vec<SlideRow> {
    let row = |text: String| SlideRow::lyrics(None, text);
    match content {
        SlideContent::SingleLanguageMainContent(main) => {
            main.clone().spoiler_text().into_iter().map(row).collect()
        }
        SlideContent::MultiLanguageMainContent(multi) => {
            multi.spoiler_text_vector.iter().cloned().map(row).collect()
        }
        SlideContent::Complex(complex) => complex.spoiler.clone(),
        _ => Vec::new(),
    }
}

/// The lines with something in them. Not every layout keeps the blank ones.
fn words_in(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty())
}

/// The lines of `text`, a slide that shows `lines` from the one after `begun`
/// on. [`None`] if it does not: chords over other words would be wrong.
fn lines_on_slide(text: &str, lines: &[ChordLine], begun: usize) -> Option<Vec<ChordLine>> {
    let mut sung = lines
        .iter()
        .filter(|line| !line.text.trim().is_empty())
        .skip(begun);
    let mut is_first = true;
    text.lines()
        .map(|shown| {
            if shown.trim().is_empty() {
                return Some(ChordLine::default());
            }
            let line = sung
                .next()
                .filter(|line| line.text.trim() == shown.trim())?;
            // The chord that began on the slide before is written again.
            Some(match std::mem::take(&mut is_first) {
                true => line.clone().standing_alone(),
                false => line.clone(),
            })
        })
        .collect()
}

/// What stands between two spaces of a line, ready to be set.
#[derive(Clone, PartialEq, Debug)]
pub enum SetWord {
    /// Stays in one line as far as there is room for it.
    Whole(Vec<ChordPiece>),
    /// Chinese or Japanese, where "a word" is a whole line and may go on in
    /// the next line anywhere. Each piece is one letter under its chord and
    /// the text that follows it.
    Loose(Vec<(ChordPiece, String)>),
}

pub fn words_to_set(line: &ChordLine) -> Vec<SetWord> {
    line.words()
        .into_iter()
        .map(|pieces| {
            if !pieces.iter().any(|piece| piece.text.contains(is_unspaced)) {
                return SetWord::Whole(pieces);
            }
            SetWord::Loose(
                pieces
                    .into_iter()
                    .map(|mut piece| {
                        let begins = piece.text.find(is_unspaced).unwrap_or(0);
                        // With the signs around it, which must not begin or
                        // end a line alone.
                        let rest = piece
                            .text
                            .char_indices()
                            .find(|(at, letter)| *at > begins && letter.is_alphanumeric())
                            .map_or(piece.text.len(), |(at, _)| at);
                        let rest = piece.text.split_off(rest);
                        piece.word_continues = false;
                        (piece, rest)
                    })
                    .collect(),
            )
        })
        .collect()
}

/// Whether a letter is of a script that puts no spaces between its words.
fn is_unspaced(letter: char) -> bool {
    matches!(letter,
        '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::fixtures::song_with_chords;
    use crate::logic::settings::SlideSettings;
    use crate::logic::sourcefiles::{SourceFile, SourceFileType};
    use crate::logic::sung_parts;
    use cantara_songlib::exporter::slides::slides_from_song;
    use cantara_songlib::slides::{LanguageConfiguration, SlideElement};
    use cantara_songlib::song::LyricLanguage;
    use std::sync::Arc;

    fn chapter(settings: &SlideSettings) -> SlideChapter {
        chapter_of(song_with_chords(), settings)
    }

    fn chapter_of(song: Song, settings: &SlideSettings) -> SlideChapter {
        let slides = slides_from_song(&song, &settings.for_songlib());
        let file = SourceFile {
            name: "Song".to_string(),
            path: "Song.song.yml".into(),
            file_type: SourceFileType::Song,
            md5_hash: None,
            relative_path: None,
        };
        let mut chapter = SlideChapter::new(slides, file, None, None);
        chapter.sung_parts = sung_parts::of_slides(&song, settings, chapter.slides.len());
        chapter.song = Some(Arc::new(song));
        chapter
    }

    /// The rows of the slides as ChordPro.
    fn written(slides: &[SlideContent]) -> Vec<Vec<String>> {
        slides
            .iter()
            .map(|content| {
                rows_of(content)
                    .iter()
                    .map(|row| {
                        let lines: Vec<String> = row
                            .chord_lines()
                            .iter()
                            .map(ChordLine::to_chordpro)
                            .collect();
                        lines.join(" / ")
                    })
                    .collect()
            })
            .collect()
    }

    fn settings(language: LanguageConfiguration, max_lines: Option<usize>) -> SlideSettings {
        SlideSettings {
            language,
            max_lines,
            title_slide: false,
            empty_last_slide: false,
            ..SlideSettings::default()
        }
    }

    #[test]
    fn a_slide_without_chords_gets_those_of_its_own_lines() {
        let plain = chapter(&settings(LanguageConfiguration::default(), Some(1)));
        assert_eq!(
            written(&slides_with_chords(&plain)),
            [
                ["[C]Eine Zei[G]le"],
                ["[G]geht zu [C]Ende"],
                ["[C]Nun noch ein[G]mal"],
                ["[G]geht zu [C]Ende"],
            ]
        );
    }

    /// The library puts them on the slides, and this puts them there after the
    /// event. Nobody should be able to tell which it was.
    #[test]
    fn it_is_the_same_as_a_slide_made_with_chords() {
        for language in [
            LanguageConfiguration::default(),
            LanguageConfiguration::SingleLanguage(Some("en".to_string())),
            LanguageConfiguration::MultiLanguage(vec!["en".to_string(), "de".to_string()]),
            LanguageConfiguration::Complex(vec![SlideElement::Lyrics("de".to_string())]),
        ] {
            for max_lines in [None, Some(1), Some(2)] {
                let plain = settings(language.clone(), max_lines);
                let with = SlideSettings {
                    chords_over_text: true,
                    ..plain.clone()
                };
                let made: Vec<SlideContent> = chapter(&with)
                    .slides
                    .into_iter()
                    .map(|slide| slide.slide_content)
                    .collect();
                let added = slides_with_chords(&chapter(&plain));
                assert!(written(&made).concat().concat().contains("[C]"));
                assert_eq!(
                    written(&added),
                    written(&made),
                    "{language:?} {max_lines:?}"
                );
                assert_eq!(slides_with_chords(&chapter(&with)), made);

                let taken_off = written(&made.into_iter().map(without_chords).collect::<Vec<_>>());
                assert!(!taken_off.concat().concat().contains('['));
            }
        }
    }

    /// A song of SongBeamer, which has chords and no melody.
    fn from_songbeamer() -> Song {
        let bytes = std::fs::read("testfiles/Songbeamer with chords.sng").unwrap();
        cantara_songlib::importer::songbeamer::import_from_bytes(&bytes).unwrap()
    }

    #[test]
    fn a_songbeamer_song_has_its_chords_everywhere() {
        let song = from_songbeamer();
        assert!(has_chords(&song) && !song.has_voice_content());

        for max_lines in [None, Some(1), Some(3)] {
            let plain = settings(LanguageConfiguration::default(), max_lines);
            let with = SlideSettings {
                chords_over_text: true,
                ..plain.clone()
            };
            let made: Vec<SlideContent> = chapter_of(song.clone(), &with)
                .slides
                .into_iter()
                .map(|slide| slide.slide_content)
                .collect();
            let made = written(&made);
            assert!(made[0][0].starts_with("[F]Großer [C/E]Gott, wir [Dm7]loben [Bb]dich,"));
            let added = slides_with_chords(&chapter_of(song.clone(), &plain));
            // The blank line between two paragraphs may end a slide.
            let words = |slides: Vec<Vec<String>>| -> Vec<String> {
                let slides = slides.concat();
                slides
                    .iter()
                    .map(|slide| slide.trim_end_matches(" / ").to_string())
                    .collect()
            };
            assert_eq!(words(written(&added)), words(made), "{max_lines:?}");
        }

        let chapter = chapter_of(song, &settings(LanguageConfiguration::default(), None));
        let modes = crate::logic::team_view::TeamMode::available_for(&chapter);
        assert!(modes.contains(&crate::logic::team_view::TeamMode::Chords));
        assert!(!modes.contains(&crate::logic::team_view::TeamMode::Notes));
    }

    #[test]
    fn a_songbeamer_song_can_be_played_in_another_key() {
        use crate::logic::transposition;

        let mut song = from_songbeamer();
        assert!(transposition::is_possible(&song));
        transposition::apply(&mut song, 2);
        let part = &song.parts()[0];
        let lyrics = part.lyrics_for(None, None).unwrap();
        assert_eq!(
            lines_of(&song, part, lyrics).unwrap()[0].to_chordpro(),
            "[G]Großer [D/F#]Gott, wir [Em7]loben [C]dich,"
        );
    }

    /// Somebody corrects the words of a song that was taken over from
    /// SongBeamer.
    #[test]
    fn chords_stay_over_their_words_when_these_change() {
        let changed = |text: &str| {
            let mut song = from_songbeamer();
            let id = song.parts()[0].id();
            change_words(&mut song.part_mut(&id).unwrap().contents[0], text);
            let part = song.part(&id).unwrap();
            lines_of(&song, part, &part.contents[0])
                .unwrap_or_default()
                .iter()
                .map(ChordLine::to_chordpro)
                .collect::<Vec<String>>()
        };
        let corrected = changed(
            "\nO Großer Gott, wir loben dich!\nEine neue Zeile\n\
             Herr, wir preisen deine Stärke;\n\nvor dir neigt die Erde sich\n",
        );
        assert_eq!(
            corrected[0],
            "O [F]Großer [C/E]Gott, wir [Dm7]loben [Bb]dich!"
        );
        assert_eq!(corrected[1], "Eine neue Zeile");
        assert_eq!(corrected[2], "[F]Herr, wir [Bm7b5]preisen deine [C]Stärke;");
        assert_eq!(corrected[4], "[F]vor dir [C/E]neigt die [Dm7]Erde [Bb]sich");
        assert_eq!(corrected.len(), 5);
        // A word less at the end, and nothing at all.
        assert_eq!(
            changed("Großer Gott, wir")[0],
            "[F]Großer [C/E]Gott, wir[Dm7][Bb]"
        );
        assert!(changed("").is_empty());

        let mut lyrics = SongPartContent::lyrics(LyricLanguage::Default, "eins");
        change_words(&mut lyrics, "zwei");
        assert_eq!(
            lyrics,
            SongPartContent::lyrics(LyricLanguage::Default, "zwei")
        );
    }

    #[test]
    fn notes_have_the_chords_themselves() {
        let notes = LanguageConfiguration::Complex(vec![
            SlideElement::Notation,
            SlideElement::Lyrics("de".to_string()),
        ]);
        let chapter = chapter(&settings(notes, None));
        let slides: Vec<SlideContent> = chapter
            .slides
            .iter()
            .map(|slide| slide.slide_content.clone())
            .collect();
        assert_eq!(slides_with_chords(&chapter), slides);
    }

    /// The slides are of an older version of the song than the one at hand.
    #[test]
    fn words_that_are_not_in_the_song_get_no_chords() {
        let mut chapter = chapter(&settings(LanguageConfiguration::default(), None));
        let mut song = song_with_chords();
        for part in song.parts_mut() {
            for content in &mut part.contents {
                content.content = content.content.replace("geht", "ging");
            }
        }
        chapter.song = Some(Arc::new(song));
        let slides = written(&slides_with_chords(&chapter));
        assert!(!slides.concat().concat().contains('['), "{slides:?}");
    }

    #[test]
    fn a_line_of_chinese_can_be_divided() {
        let line = |text: &str, chords: &[(usize, &str)]| {
            words_to_set(&ChordLine {
                text: text.to_string(),
                chords: chords
                    .iter()
                    .map(|(position, symbol)| TextChord {
                        position: *position,
                        symbol: symbol.to_string(),
                        held: false,
                    })
                    .collect(),
                sounding: None,
            })
        };
        let words = line("奇异恩典,何等甘甜", &[(0, "C"), (3, "G7")]);
        let [SetWord::Loose(pieces)] = words.as_slice() else {
            panic!("{words:?}");
        };
        let set: Vec<(&str, &str)> = pieces
            .iter()
            .map(|(piece, rest)| (piece.text.as_str(), rest.as_str()))
            .collect();
        assert_eq!(set, [("奇", "异恩"), ("典,", "何等甘甜")]);

        let words = line("Gnade für mich", &[(0, "C"), (3, "G7")]);
        assert!(matches!(&words[0], SetWord::Whole(pieces) if pieces.len() == 2));
        assert!(matches!(&words[1], SetWord::Whole(pieces) if pieces[0].chord.is_none()));
    }
}
