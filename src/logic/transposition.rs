//! Showing a song in another key than the one it is written in.
//!
//! The song library moves the notes, the chords and the key signature; what is
//! decided here is by how much, and how the key arrived at is spelled. A
//! transposition is never written into the song file. It is chosen for one
//! element of the running order ([`SongOptions::transpose`]) or for a look in
//! the detail view, and may be kept for the song in
//! [`Settings::transpositions`], which both start from.
//!
//! [`SongOptions::transpose`]: crate::logic::song_options::SongOptions::transpose

use cantara_songlib::music::{Key, TransposeDirection};
use cantara_songlib::song::Song;
use cantara_songlib::transpose::transpose_song;

use crate::logic::chord_text::has_chords;
use crate::logic::settings::Settings;
use crate::logic::sourcefiles::SourceFile;
use crate::logic::states::SelectedItemRepresentation;

/// The furthest a song is moved either way. An octave is the same key again.
pub const FURTHEST: i8 = 11;

/// The tonics in the order of the circle of fifths, and where `c` is in it.
const TONICS: [&str; 21] = [
    "fes", "ces", "ges", "des", "as", "es", "bes", "f", "c", "g", "d", "a", "e", "b", "fis", "cis",
    "gis", "dis", "ais", "eis", "bis",
];
const C: i32 = 8;

/// How many sharps (or, below zero, flats) a mode adds to those of its tonic.
fn signs_of_mode(mode: &str) -> i32 {
    match mode {
        "lydian" => 1,
        "mixolydian" => -1,
        "dorian" => -2,
        "minor" => -3,
        "phrygian" => -4,
        "locrian" => -5,
        _ => 0,
    }
}

/// The key a song is written in, where it says so.
fn key_of(song: &Song) -> Option<Key> {
    Key::parse(song.score.key.as_deref()?)
}

/// `key`, moved by `semitones`, in the spelling with the fewest signs.
fn moved(key: &Key, semitones: i8) -> Option<Key> {
    let written = key.to_lilypond();
    let mode = written.split_whitespace().nth(1)?;
    let spelled = |position: i32| {
        let tonic = TONICS.get(usize::try_from(position + C).ok()?)?;
        Key::parse(&format!("{tonic} {mode}"))
    };

    let positions = -C..=(TONICS.len() as i32 - 1 - C);
    let from = positions
        .clone()
        .find(|position| spelled(*position).as_ref() == Some(key))?;
    // A fifth is seven semitones.
    let sound = (from * 7 + i32::from(semitones)).rem_euclid(12);
    positions
        .filter(|position| (position * 7).rem_euclid(12) == sound)
        .min_by_key(|position| (position + signs_of_mode(mode)).abs())
        .and_then(spelled)
}

/// Whether `song` has something that can be moved, notes or chords over its
/// words, in a key that is named.
pub fn is_possible(song: &Song) -> bool {
    (song.has_voice_content() || has_chords(song)) && key_of(song).is_some()
}

/// What the key is called once the song is moved by `semitones` — `Bb`, `F#m`.
pub fn key_name(song: &Song, semitones: i8) -> Option<String> {
    let key = key_of(song)?;
    match semitones {
        0 => Some(key.to_abc()),
        _ => moved(&key, semitones).map(|key| key.to_abc()),
    }
}

/// Moves `song` by `semitones`.
///
/// A song that cannot be moved is left in the key it is in: it is there to be
/// sung, and the key it was written in is better than no slides at all.
pub fn apply(song: &mut Song, semitones: i8) {
    if semitones == 0 {
        return;
    }
    let direction = match semitones > 0 {
        true => TransposeDirection::Up,
        false => TransposeDirection::Down,
    };
    let Some(target) = key_of(song).and_then(|key| moved(&key, semitones)) else {
        log::warn!("{:?} names no key it could be transposed from", song.title);
        return;
    };
    match transpose_song(song, &target.to_lilypond(), direction) {
        Ok(transposed) => *song = transposed,
        Err(error) => log::warn!("{:?} cannot be transposed: {error}", song.title),
    }
}

/// What a song is remembered under: where it lies in its repository, which is
/// the same after a restart and on another computer.
pub fn name_of(file: &SourceFile) -> String {
    file.relative_path
        .clone()
        .unwrap_or_else(|| file.path.to_string_lossy().into_owned())
}

/// How far the song is always moved, as kept in the settings.
pub fn saved(settings: &Settings, file: &SourceFile) -> i8 {
    settings
        .transpositions
        .get(&name_of(file))
        .copied()
        .unwrap_or(0)
        .clamp(-FURTHEST, FURTHEST)
}

/// Keeps how far the song is to be moved from now on. Nothing is kept for a
/// song in its own key.
pub fn save(settings: &mut Settings, file: &SourceFile, semitones: i8) {
    match semitones {
        0 => settings.transpositions.remove(&name_of(file)),
        _ => settings.transpositions.insert(name_of(file), semitones),
    };
}

/// The running order with what is kept in the settings filled in, wherever
/// nothing else was chosen for an element.
///
/// For building slides from, not for keeping: written back, a song would no
/// longer follow the settings.
pub fn with_saved(
    items: &[SelectedItemRepresentation],
    settings: &Settings,
) -> Vec<SelectedItemRepresentation> {
    items
        .iter()
        .cloned()
        .map(|mut item| {
            let saved = saved(settings, &item.source_file);
            if item.song_options.transpose.is_none() && saved != 0 {
                item.song_options.transpose = Some(saved);
            }
            item
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::sourcefiles::SourceFileType;

    fn song() -> Song {
        let name = "Amazing Grace.song.yml";
        let content = std::fs::read_to_string(format!("testfiles/{name}")).unwrap();
        crate::logic::export::song_from_content(name, &content).unwrap()
    }

    fn file(relative_path: &str) -> SourceFile {
        SourceFile {
            name: "Song".to_string(),
            path: format!("/library/{relative_path}").into(),
            file_type: SourceFileType::Song,
            md5_hash: None,
            relative_path: Some(relative_path.to_string()),
        }
    }

    fn named(key: &str, semitones: i8) -> String {
        moved(&Key::parse(key).unwrap(), semitones)
            .unwrap()
            .to_abc()
    }

    #[test]
    fn a_key_is_spelled_with_few_signs() {
        assert_eq!(named("c major", 1), "Db");
        assert_eq!(named("c major", 2), "D");
        assert_eq!(named("c major", -2), "Bb");
        assert_eq!(named("g minor", 2), "Am");
        assert_eq!(named("g minor", 1), "G#m");
        assert_eq!(named("bes major", -1), "A");
        assert_eq!(named("ees major", 4), "G");
        assert_eq!(named("d dorian", 2), "Edor");
    }

    /// In every key and every mode, and by exactly as far as was asked.
    #[test]
    fn every_key_can_be_moved_everywhere() {
        for tonic in TONICS {
            for mode in ["major", "minor", "dorian", "mixolydian"] {
                let key = Key::parse(&format!("{tonic} {mode}")).unwrap();
                for semitones in -FURTHEST..=FURTHEST {
                    let there = moved(&key, semitones).expect("a key to move to");
                    let back = moved(&there, -semitones).expect("a way back");
                    // The way back may be spelled more simply than the start.
                    assert_eq!(back, moved(&key, 0).unwrap(), "{key} by {semitones}");
                }
            }
        }
    }

    #[test]
    fn the_notes_the_key_and_nothing_else_are_moved() {
        use cantara_songlib::exporter::abc::{AbcSettings, abc_from_song};
        let abc = |song: &Song| abc_from_song(song, &AbcSettings::default()).unwrap();
        let written = song();
        assert!(is_possible(&written));

        let mut higher = written.clone();
        apply(&mut higher, 2);
        assert_eq!(key_name(&higher, 0), key_name(&written, 2));
        assert_ne!(abc(&higher), abc(&written));
        assert_eq!(higher.parts().len(), written.parts().len());
        assert_eq!(higher.title, written.title);

        // And back to where it was, which it only is if the octave is right.
        apply(&mut higher, -2);
        assert_eq!(abc(&higher), abc(&written));
    }

    #[test]
    fn a_song_without_a_key_stays_as_it_is() {
        let mut song = song();
        song.score.key = None;
        let before = song.clone();
        assert!(!is_possible(&song));
        apply(&mut song, 3);
        assert_eq!(song.parts().len(), before.parts().len());
        assert_eq!(key_name(&song, 3), None);
    }

    #[test]
    fn what_is_kept_is_used_where_nothing_else_was_chosen() {
        let mut settings = Settings::default();
        let song = file("Lieder/Song.song.yml");
        save(&mut settings, &song, -3);
        assert_eq!(saved(&settings, &song), -3);
        assert_eq!(saved(&settings, &file("Another.song.yml")), 0);

        let follows = SelectedItemRepresentation::new_with_sourcefile(song.clone());
        let mut chosen = follows.clone();
        chosen.song_options.transpose = Some(0);
        let items = with_saved(&[follows, chosen], &settings);
        assert_eq!(items[0].song_options.transpose, Some(-3));
        assert_eq!(items[1].song_options.transpose, Some(0));

        save(&mut settings, &song, 0);
        assert!(settings.transpositions.is_empty());
    }
}
