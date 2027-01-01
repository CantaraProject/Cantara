//! The notes of a song as a page to read from, rather than as slides.

use cantara_songlib::exporter::abc::{AbcSettings, abc_from_song};
use cantara_songlib::song::{Song, SongPart, SongPartId, SongPartType};
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// How the notes of a song are written.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotesLayout {
    /// Every melody once, with all verses under it.
    #[default]
    Whole,
    /// Part after part as it is sung, with every repetition.
    AsSung,
}

impl NotesLayout {
    pub const ALL: [NotesLayout; 2] = [NotesLayout::Whole, NotesLayout::AsSung];

    pub fn label_key(self) -> &'static str {
        match self {
            NotesLayout::Whole => "team.notes_whole",
            NotesLayout::AsSung => "team.notes_as_sung",
        }
    }

    pub fn help_key(self) -> &'static str {
        match self {
            NotesLayout::Whole => "team.notes_whole_help",
            NotesLayout::AsSung => "team.notes_as_sung_help",
        }
    }
}

/// The whole song as one ABC tune, without its title and with every verse
/// numbered as the song numbers it.
///
/// The title stands above the notes as the heading of the page. abcjs writes
/// it in a single line, and a long one runs out of a narrow page.
pub fn staff_of(song: &Song) -> Result<String, String> {
    let abc = abc_from_song(song, &AbcSettings::default())?;
    let numbers = verse_numbers(song);
    Ok(abc
        .lines()
        .filter(|line| !line.starts_with("T:"))
        .map(|line| with_verse_number(line, &numbers))
        .collect::<Vec<String>>()
        .join("\n"))
}

/// The number of the verse behind each line of verse lyrics.
///
/// The song library counts the lines it writes. A second language or a verse
/// left out makes that a different number from the one the verse is called by.
fn verse_numbers(song: &Song) -> Vec<u32> {
    let mut verses: Vec<&SongPart> = song.parts_of_type(SongPartType::Verse).collect();
    verses.sort_by_key(|verse| verse.number);
    verses
        .iter()
        .flat_map(|verse| verse.all_lyrics().map(|_| verse.number))
        .collect()
}

/// `w:2.~Text` with the number the second line of lyrics really has.
fn with_verse_number(line: &str, numbers: &[u32]) -> String {
    let relabelled = || {
        let (counted, text) = line.strip_prefix("w:")?.split_once(".~")?;
        let index = counted.parse::<usize>().ok()?.checked_sub(1)?;
        Some(format!("w:{}.~{text}", numbers.get(index)?))
    };
    relabelled().unwrap_or_else(|| line.to_string())
}

/// One part by itself, with the melody it is sung to: for a page that writes
/// the song out as it is sung, with every repetition.
///
/// [`None`] for a part that has no melody.
pub fn staff_of_part(song: &Song, part: &SongPart) -> Option<Result<String, String>> {
    let sung_to = sung_to(song, part)?;
    let voice = song.voice_for_part(sung_to)?;

    // As the only verse of a song of its own, because the song library sets a
    // refrain or a bridge apart from the verses, even where there are none.
    let mut alone = Song::new(&song.title);
    alone.default_language = song.default_language.clone();
    alone.score = song.score.clone();
    let mut verse = SongPart::new(SongPartId::new(SongPartType::Verse, 1));
    verse.contents = std::iter::once(voice)
        .chain(
            song.chords_for_part(part)
                .or_else(|| song.chords_for_part(sung_to)),
        )
        .chain(
            part.contents
                .iter()
                .filter(|content| content.content_type.is_lyrics()),
        )
        .cloned()
        .collect();
    if let Err(error) = alone.add_part(verse) {
        return Some(Err(error.to_string()));
    }

    let number = (part.part_type == SongPartType::Verse).then_some(part.number);
    Some(abc_from_song(&alone, &AbcSettings::default()).map(|abc| {
        abc.lines()
            .filter(|line| !line.starts_with("T:"))
            .map(|line| match number {
                Some(number) => with_verse_number(line, &vec![number; part.contents.len()]),
                None => without_number(line),
            })
            .collect::<Vec<String>>()
            .join("\n")
    }))
}

/// The part whose melody `part` is sung to, mostly itself.
///
/// A refrain that names none is sung to that of another refrain or else of the
/// verses, as the song library has it in the notes of the whole song.
fn sung_to<'a>(song: &'a Song, part: &'a SongPart) -> Option<&'a SongPart> {
    if song.voice_for_part(part).is_some() {
        return Some(part);
    }
    if !part.part_type.is_chorus_like() {
        return None;
    }
    song.chorus_like_parts()
        .find(|other| other.own_voice().is_some())
        .or_else(|| {
            song.parts_of_type(SongPartType::Verse)
                .find(|verse| song.voice_for_part(verse).is_some())
        })
}

/// `w:1.~Text` as `w:Text`.
fn without_number(line: &str) -> String {
    line.strip_prefix("w:")
        .and_then(|words| words.split_once(".~"))
        .filter(|(counted, _)| counted.parse::<usize>().is_ok())
        .map_or_else(|| line.to_string(), |(_, text)| format!("w:{text}"))
}

/// Lines of words under one system of a staff, counted from nought.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct WordLines {
    pub system: usize,
    pub from: usize,
    pub to: usize,
}

/// Where the words of a part stand in `abc`, the notes of the whole song as
/// [`staff_of`] writes them.
///
/// The song library puts all verses under one melody, and the refrain under
/// its own or, if it has none, below the verses. A part that it leaves out has
/// no lines, and neither has a system where a verse has run out of words: its
/// lines cannot be told apart.
pub fn lines_of_part(song: &Song, abc: &str, part: SongPartId) -> Vec<WordLines> {
    lines_in(song, abc, part).unwrap_or_default()
}

fn lines_in(song: &Song, abc: &str, part: SongPartId) -> Option<Vec<WordLines>> {
    let rows = |part: &SongPart| part.all_lyrics().count();

    let mut verses: Vec<&SongPart> = song.parts_of_type(SongPartType::Verse).collect();
    verses.sort_by_key(|verse| verse.number);
    if verses.iter().all(|verse| rows(verse) == 0) {
        verses = song.parts().iter().collect();
    }
    let verse_rows: usize = verses.iter().map(|verse| rows(verse)).sum();

    let refrain = song.chorus_like_parts().find(|part| rows(part) > 0);
    let refrain_apart = song
        .chorus_like_parts()
        .any(|part| part.own_voice().is_some());

    // The section, how many lines it has, and which of them it is.
    let (is_refrain, count, wanted): (bool, usize, Range<usize>) =
        if refrain.is_some_and(|refrain| refrain.id() == part) {
            match refrain_apart {
                true => (true, 1, 0..1),
                false => (false, verse_rows + 1, verse_rows..verse_rows + 1),
            }
        } else {
            let index = verses.iter().position(|verse| verse.id() == part)?;
            let before: usize = verses[..index].iter().map(|verse| rows(verse)).sum();
            let count = verse_rows + usize::from(refrain.is_some() && !refrain_apart);
            (false, count, before..before + rows(verses[index]))
        };
    let refrain_first = song
        .part_orders
        .first()
        .is_some_and(|order| order.is_refrain_first());
    let section = usize::from(refrain_apart && is_refrain != refrain_first);

    Some(
        systems_of(abc)
            .into_iter()
            .enumerate()
            .filter(|(_, (at, lines))| *at == section && *lines == count)
            .map(|(system, _)| WordLines {
                system,
                from: wanted.start,
                to: wanted.end,
            })
            .collect(),
    )
}

/// The systems of a tune: which section each belongs to and how many lines of
/// words it has. The song library sets sections apart with an empty comment.
fn systems_of(abc: &str) -> Vec<(usize, usize)> {
    let mut systems = Vec::new();
    let mut section = 0;
    let music = abc
        .lines()
        .skip_while(|line| !line.starts_with("V:"))
        .skip(1);
    for line in music {
        if line.trim() == "%" {
            section += 1;
        } else if line.starts_with("w:") {
            if let Some((_, words)) = systems.last_mut() {
                *words += 1;
            }
        } else if !line.starts_with('%') && !line.trim().is_empty() {
            systems.push((section, 0));
        }
    }
    systems
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::settings::SlideSettings;
    use crate::logic::song_options::SongOptions;

    fn grace() -> Song {
        let name = "Amazing Grace.song.yml";
        let content = std::fs::read_to_string(format!("testfiles/{name}")).unwrap();
        crate::logic::export::song_from_content(name, &content).unwrap()
    }

    fn labels(abc: &str) -> Vec<&str> {
        abc.lines()
            .filter_map(|line| line.strip_prefix("w:")?.split_once(".~"))
            .map(|(label, _)| label)
            .collect()
    }

    #[test]
    fn the_title_is_left_to_the_page() {
        let abc = staff_of(&grace()).unwrap();
        assert!(!abc.contains("T:"));
        assert!(abc.starts_with("X:1"));
        assert_eq!(labels(&abc).first(), Some(&"1"));
    }

    #[test]
    fn a_verse_keeps_its_number_when_the_one_before_it_is_left_out() {
        let options = SongOptions {
            hidden_parts: ["verse.1".to_string()].into(),
            ..SongOptions::default()
        };
        let mut song = grace();
        options.apply_to_song(&mut song);
        let song = options.as_sung(&song, &SlideSettings::default());

        let abc = staff_of(&song).expect("the melody of the first verse is still there");
        assert_eq!(labels(&abc).first(), Some(&"2"));
        assert!(!labels(&abc).contains(&"1"));
    }

    fn with_refrain() -> Song {
        let name = "Sei nicht stolz auf das, was du bist.song.yml";
        let content = std::fs::read_to_string(format!("testfiles/{name}")).unwrap();
        crate::logic::export::song_from_content(name, &content).unwrap()
    }

    /// The words of the lines a part was found in, as they stand in the tune.
    fn words_at(abc: &str, lines: &[WordLines]) -> String {
        let mut systems: Vec<Vec<&str>> = Vec::new();
        for line in abc
            .lines()
            .skip_while(|line| !line.starts_with("V:"))
            .skip(1)
        {
            match line.strip_prefix("w:") {
                Some(words) => systems.last_mut().unwrap().push(words),
                None if !line.starts_with('%') => systems.push(Vec::new()),
                None => {}
            }
        }
        lines
            .iter()
            .flat_map(|line| systems[line.system][line.from..line.to].to_vec())
            .collect::<Vec<&str>>()
            .join(" ")
    }

    #[test]
    fn the_words_of_a_verse_are_found_under_the_notes() {
        let song = grace();
        let abc = staff_of(&song).unwrap();
        for (index, begins) in ["1.~A-ma", "2.~Twas", "3.~Through"].iter().enumerate() {
            let lines = lines_of_part(&song, &abc, song.ordered_parts()[index].id());
            assert_eq!(lines.len(), systems_of(&abc).len(), "{abc}");
            assert!(words_at(&abc, &lines).starts_with(begins), "{lines:?}");
        }
    }

    #[test]
    fn a_verse_and_the_refrain_are_told_apart() {
        let song = with_refrain();
        let abc = staff_of(&song).unwrap();
        let parts = song.ordered_parts();
        let refrain = parts
            .iter()
            .find(|part| part.part_type.is_chorus_like())
            .unwrap();
        let verse = parts
            .iter()
            .find(|part| part.part_type == SongPartType::Verse)
            .unwrap();
        let of = |part: &SongPart| words_at(&abc, &lines_of_part(&song, &abc, part.id()));
        let first = |part: &SongPart| {
            let (_, words) = part.all_lyrics().next().unwrap();
            words.content.split_whitespace().next().unwrap().to_string()
        };
        assert!(of(verse).contains(&first(verse)), "{abc}");
        assert!(of(refrain).contains(&first(refrain)), "{abc}");
        assert_ne!(of(verse), of(refrain));
    }

    #[test]
    fn every_part_has_a_staff_of_its_own_as_it_is_sung() {
        let song = grace();
        let second = staff_of_part(&song, song.ordered_parts()[1])
            .unwrap()
            .unwrap();
        assert_eq!(labels(&second), ["2"]);
        assert!(!second.contains("A-ma"));

        let song = with_refrain();
        for part in song.ordered_parts() {
            let abc = staff_of_part(&song, part).unwrap().unwrap();
            assert_eq!(
                labels(&abc).is_empty(),
                part.part_type != SongPartType::Verse,
                "only a verse has a number: {abc}"
            );
            assert!(systems_of(&abc).iter().all(|(section, _)| *section == 0));
            assert!(!abc.contains("Refrain"), "{abc}");
        }
    }

    #[test]
    fn a_refrain_without_a_melody_has_that_of_the_verses() {
        let mut song = grace();
        let words = |text: &str| {
            cantara_songlib::song::SongPartContent::lyrics(
                cantara_songlib::song::LyricLanguage::Default,
                text,
            )
        };
        for (part_type, text) in [
            (SongPartType::Refrain, "Praise him"),
            (SongPartType::Bridge, "Spoken"),
        ] {
            let id = song.add_part_of_type(part_type, None);
            song.part_mut(&id).unwrap().add_content(words(text));
        }
        let of = |part_type| {
            let part = song.parts_of_type(part_type).next().unwrap();
            staff_of_part(&song, part).map(Result::unwrap)
        };
        assert!(staff_of(&song).unwrap().contains("R.~Praise"));
        let refrain = of(SongPartType::Refrain).expect("notes as in the compact ones");
        assert!(refrain.contains("w:Praise him"), "{refrain}");
        assert!(refrain.contains("F2 (A/ F/)"), "{refrain}");
        assert_eq!(of(SongPartType::Bridge), None, "nobody wrote one down");
    }
}
