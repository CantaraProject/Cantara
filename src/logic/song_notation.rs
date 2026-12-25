//! The notes of a song as a page to read from, rather than as slides.

use cantara_songlib::exporter::abc::{AbcSettings, abc_from_song};
use cantara_songlib::song::{Song, SongPart, SongPartType};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::song_options::SongOptions;
    use cantara_songlib::slides::SlideSettings;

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
}
