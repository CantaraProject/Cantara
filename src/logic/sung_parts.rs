//! Which part of a song each of its slides shows.
//!
//! Slides are cut for a wall and have lost where their words come from. The
//! team view marks the verse that is being sung, in the text and in the notes,
//! and needs to know. So it is worked out where the slides are made — the only
//! place that has the song and the slides together — and travels with the
//! chapter as [`SlideChapter::sung_parts`](super::states::SlideChapter::sung_parts).

use crate::logic::settings::SlideSettings;
use cantara_songlib::exporter::slides::slides_from_song;
use cantara_songlib::importer::classic_song::slides_from_classic_song;
use cantara_songlib::slides::{LanguageConfiguration, ShowMetaInformation, SlideElement};
use cantara_songlib::song::{PartOrder, PartOrderName, PartOrderRule, Song, SongPartId};

use super::song_options::parts_of_blocks;

/// The parts of the `count` slides that `settings` make of `song`.
///
/// Every part is cut into slides by itself, so one that is made into slides
/// alone gives as many as it has among the others. Empty if that does not add
/// up to `count`: a verse that is not marked is better than the wrong one.
pub fn of_slides(song: &Song, settings: &SlideSettings, count: usize) -> Vec<Option<usize>> {
    let bare = bare(settings);
    let mut known: Vec<(SongPartId, usize)> = Vec::new();
    let mut alone = song.clone();

    let slides = song.ordered_parts().into_iter().map(|part| {
        let id = part.id();
        if let Some((_, slides)) = known.iter().find(|(known, _)| *known == id) {
            return *slides;
        }
        alone.part_orders = vec![PartOrder::new(
            PartOrderName::Default,
            PartOrderRule::Custom(vec![id]),
        )];
        let slides = slides_from_song(&alone, &bare.for_songlib()).len();
        known.push((id, slides));
        slides
    });
    let parts = slides
        .enumerate()
        .flat_map(|(index, slides)| std::iter::repeat_n(index, slides))
        .collect();
    framed(parts, settings, count)
}

/// The same for the slides of a classic `.song` file, which are made of the
/// blocks of its text rather than of the song read from it.
pub fn of_classic_slides(
    song: &Song,
    text: &str,
    settings: &SlideSettings,
    count: usize,
) -> Vec<Option<usize>> {
    let Some(blocks) = parts_of_blocks(song, text) else {
        return Vec::new();
    };
    let bare = bare(settings);
    let parts = blocks
        .into_iter()
        .filter_map(|(block, part)| Some((block, part?)))
        .flat_map(|(block, part)| {
            let slides = slides_from_classic_song(&block, &bare.for_songlib(), String::new()).len();
            std::iter::repeat_n(part, slides)
        })
        .collect();
    framed(parts, settings, count)
}

/// The settings with nothing but the words left of them. Notes do not change
/// how many slides there are, and take the longest to make.
fn bare(settings: &SlideSettings) -> SlideSettings {
    let mut bare = SlideSettings {
        title_slide: false,
        empty_last_slide: false,
        show_spoiler: false,
        show_meta_information: ShowMetaInformation::none(),
        ..settings.clone()
    };
    if let LanguageConfiguration::Complex(rows) = &mut bare.language {
        rows.retain(|row| *row != SlideElement::Notation);
    }
    bare
}

/// With the slides around the words, which show no part.
fn framed(parts: Vec<usize>, settings: &SlideSettings, count: usize) -> Vec<Option<usize>> {
    let title = settings.title_slide.then_some(None);
    let end = settings.empty_last_slide.then_some(None);
    let all: Vec<Option<usize>> = title
        .into_iter()
        .chain(parts.into_iter().map(Some))
        .chain(end)
        .collect();
    if all.len() == count { all } else { Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(name: &str) -> (Song, String) {
        let bytes = std::fs::read(format!("testfiles/{name}")).unwrap();
        let text = crate::logic::sourcefiles::decode_source_text(name, bytes).unwrap();
        let song = crate::logic::export::song_from_content(name, &text).unwrap();
        (song, text)
    }

    fn languages() -> Vec<LanguageConfiguration> {
        vec![
            LanguageConfiguration::SingleLanguage(None),
            LanguageConfiguration::MultiLanguage(Vec::new()),
            LanguageConfiguration::Complex(vec![
                SlideElement::Notation,
                SlideElement::Lyrics("de".to_string()),
                SlideElement::Lyrics("en".to_string()),
            ]),
        ]
    }

    #[test]
    fn every_slide_of_a_song_is_known() {
        for name in [
            "Amazing Grace.song.yml",
            "Sei nicht stolz auf das, was du bist.song.yml",
            "Weiß ich den Weg auch nicht.ccli",
            "Grosser Gott wir loben dich.sng",
            "Songbeamer with chords.sng",
        ] {
            let (song, _) = song(name);
            for language in languages() {
                for max_lines in [None, Some(1), Some(2), Some(3)] {
                    let settings = SlideSettings {
                        max_lines,
                        language: language.clone(),
                        ..SlideSettings::default()
                    };
                    let slides = slides_from_song(&song, &settings.for_songlib());
                    let parts = of_slides(&song, &settings, slides.len());
                    assert_eq!(parts.len(), slides.len(), "{name}, {settings:?}");
                    assert_eq!(parts[0], None, "the title");
                    let sung: Vec<usize> = parts.iter().flatten().copied().collect();
                    assert_eq!(sung.first(), Some(&0), "{name}");
                    assert_eq!(sung.last(), Some(&(song.ordered_parts().len() - 1)));
                    assert!(sung.is_sorted());
                }
            }
        }
    }

    #[test]
    fn a_verse_on_two_slides_is_one_part() {
        let (song, _) = song("Amazing Grace.song.yml");
        let settings = SlideSettings {
            max_lines: Some(2),
            ..SlideSettings::default()
        };
        let count = slides_from_song(&song, &settings.for_songlib()).len();
        let parts = of_slides(&song, &settings, count);
        assert_eq!(parts[..5], [None, Some(0), Some(0), Some(1), Some(1)]);
    }

    #[test]
    fn a_classic_song_is_known_as_well() {
        for name in ["Amazing Grace.song", "Alas, and Did My Savior Bleed.song"] {
            let (song, text) = song(name);
            for max_lines in [None, Some(2)] {
                let settings = SlideSettings {
                    max_lines,
                    ..SlideSettings::default()
                };
                let count =
                    slides_from_classic_song(&text, &settings.for_songlib(), String::new()).len();
                let parts = of_classic_slides(&song, &text, &settings, count);
                assert_eq!(parts.len(), count, "{name}");
                assert_eq!(parts[1], Some(0));
                assert_eq!(
                    parts.iter().flatten().last(),
                    Some(&(song.ordered_parts().len() - 1)),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn slides_that_do_not_add_up_are_not_guessed_at() {
        let (song, _) = song("Amazing Grace.song.yml");
        assert!(of_slides(&song, &SlideSettings::default(), 1).is_empty());
    }
}
