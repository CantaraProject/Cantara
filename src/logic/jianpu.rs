//! Numbered notation (jianpu, 简谱): the notes of a song as the digits of its
//! scale, which is how they are read in China.
//!
//! A tune is handed around as ABC whichever notation it is shown in, and
//! [`MARK`] in it says that `assets/jianpu.js` draws it rather than abcjs. So
//! everything that shows, sends or exports a staff does the same with digits,
//! and to transpose a song is to write another key in front of it. For abcjs
//! and every other reader of ABC the line is a comment.
//!
//! See `docs/specs/0013-jianpu.md`.

use cantara_songlib::exporter::abc::{AbcSettings, abc_from_song};
use cantara_songlib::song::Song;

/// The line that asks for digits. The number after it is the octave that has
/// no dots, 4 being the one of middle C.
const MARK: &str = "%%jianpu ";

const LETTERS: &str = "CDEFGAB";

/// `abc`, a tune taken from `song`, in the notation that is asked for.
pub fn written(abc: &str, song: &Song, jianpu: bool) -> String {
    let octave = if jianpu { octave_of(song) } else { None };
    marked(abc, octave)
}

/// `abc` as digits, with this octave for those without a dot, or as a staff.
pub fn marked(abc: &str, octave: Option<i32>) -> String {
    let staff = match abc.strip_prefix(MARK) {
        Some(rest) => rest.split_once('\n').map_or("", |(_, tune)| tune),
        None => abc,
    };
    match octave {
        Some(octave) => format!("{MARK}{octave}\n{staff}"),
        None => staff.to_string(),
    }
}

/// The octave whose digits have no dots: the one in which the whole song has
/// the fewest of them.
///
/// Of the whole song, or a digit would mean one note on this slide and another
/// on the next. And from its melody rather than from its key, because then it
/// moves with the melody when the song is transposed: another key changes the
/// `1=` and not a single digit or dot.
///
/// [`None`] for a song without notes.
pub fn octave_of(song: &Song) -> Option<i32> {
    if !song.has_voice_content() {
        return None;
    }
    let settings = AbcSettings {
        include_chords: false,
        ..AbcSettings::default()
    };
    octave_of_tune(&abc_from_song(song, &settings).ok()?)
}

fn octave_of_tune(abc: &str) -> Option<i32> {
    let (header, music) = abc.split_once("\nK:")?;
    debug_assert!(!header.contains("\nK:"));
    let (key, music) = music.split_once('\n')?;
    let one = step_of_one(key)?;
    let steps: Vec<i32> = music.lines().flat_map(steps_in).collect();
    let dots = |octave: &i32| -> i32 {
        steps
            .iter()
            .map(|step| (step - one - 7 * octave).div_euclid(7).abs())
            .sum()
    };
    let lowest = steps.iter().min()?;
    let highest = steps.iter().max()?;
    (lowest.div_euclid(7) - 1..=highest.div_euclid(7)).min_by_key(dots)
}

/// Which letter is the 1, counted from C: that of the major key with the same
/// signs. A song in a minor key ends on 6.
fn step_of_one(key: &str) -> Option<i32> {
    let tonic = LETTERS.find(key.trim().chars().next()?)? as i32;
    let mode = key
        .trim()
        .get(1..)?
        .trim_start_matches(['#', 'b'])
        .trim()
        .to_lowercase();
    let from_tonic = match mode.get(..3).unwrap_or(&mode) {
        "m" | "min" | "aeo" => 2,
        "dor" => -1,
        "phr" => -2,
        "lyd" => -3,
        "mix" => -4,
        "loc" => 1,
        _ => 0,
    };
    Some((tonic + from_tonic).rem_euclid(7))
}

/// The notes of a line, in steps above the C of octave nought.
fn steps_in(line: &str) -> Vec<i32> {
    let is_field = line.chars().nth(1) == Some(':') && line.starts_with(char::is_alphabetic);
    if is_field || line.starts_with('%') {
        return Vec::new();
    }
    let mut steps: Vec<i32> = Vec::new();
    // Every other piece is between quotation marks: a chord or a label.
    for music in line.split('"').step_by(2) {
        for letter in music.chars() {
            match (letter, steps.last_mut()) {
                ('\'', Some(step)) => *step += 7,
                (',', Some(step)) => *step -= 7,
                _ => {
                    let octave = if letter.is_ascii_lowercase() { 5 } else { 4 };
                    if let Some(step) = LETTERS.find(letter.to_ascii_uppercase()) {
                        steps.push(7 * octave + step as i32);
                    }
                }
            }
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::song_notation::staff_of;
    use crate::logic::transposition;

    fn song(name: &str) -> Song {
        let content = std::fs::read_to_string(format!("testfiles/{name}")).unwrap();
        crate::logic::export::song_from_content(name, &content).unwrap()
    }

    const SONGS: [&str; 2] = [
        "Amazing Grace.song.yml",
        "Sei nicht stolz auf das, was du bist.song.yml",
    ];

    #[test]
    fn the_one_is_that_of_the_major_key() {
        for (key, one) in [
            ("C", 'C'),
            ("Bb", 'B'),
            ("F#", 'F'),
            ("Dm", 'F'),
            ("F#m", 'A'),
            ("Ddor", 'C'),
            ("Ephr", 'C'),
            ("Flyd", 'C'),
            ("Gmix", 'C'),
            ("Bloc", 'C'),
        ] {
            let step = step_of_one(key).unwrap() as usize;
            assert_eq!(LETTERS.chars().nth(step), Some(one), "{key}");
        }
    }

    #[test]
    fn only_notes_are_counted() {
        assert_eq!(
            steps_in("\"^Refrain\" \"Bm\"C, z2 (^c' _B/) |"),
            [21, 42, 34]
        );
        assert!(steps_in("w:A-ma-zing").is_empty());
        assert!(steps_in("% unaligned B").is_empty());
    }

    #[test]
    fn the_octave_is_the_one_with_the_fewest_dots() {
        let of = |key: &str, music: &str| octave_of_tune(&format!("X:1\nK:{key}\nV:1\n{music}\n"));
        // From the 5 below the 1 to the one above it.
        assert_eq!(of("F", "C F A c"), Some(4));
        // From 5 to 5 again: an octave lower than the B in the middle.
        assert_eq!(of("Bb", "F F G B c d f D"), Some(3));
        assert_eq!(of("C", "C,, D,, E,,"), Some(2));
        assert_eq!(of("C", "z4"), None);
    }

    /// What makes this notation worth having: the digits are the same in every
    /// key. They are if the melody and the octave without dots move together.
    #[test]
    fn a_transposed_song_has_the_same_digits_and_dots() {
        let digits = |song: &Song| -> Vec<i32> {
            let abc = staff_of(song).unwrap();
            let (key, music) = abc
                .split_once("\nK:")
                .and_then(|(_, rest)| rest.split_once('\n'))
                .unwrap();
            let one = step_of_one(key).unwrap() + 7 * octave_of(song).unwrap();
            music
                .lines()
                .flat_map(steps_in)
                .map(|step| step - one)
                .collect()
        };
        for name in SONGS {
            let written = song(name);
            let expected = digits(&written);
            assert!(!expected.is_empty());
            for semitones in -transposition::FURTHEST..=transposition::FURTHEST {
                let mut moved = written.clone();
                transposition::apply(&mut moved, semitones);
                assert_eq!(digits(&moved), expected, "{name} by {semitones}");
            }
        }
    }

    #[test]
    fn the_mark_is_put_there_once_and_can_be_taken_away() {
        let song = song(SONGS[0]);
        let staff = staff_of(&song).unwrap();
        let digits = written(&staff, &song, true);
        assert_eq!(digits, format!("%%jianpu 4\n{staff}"));
        assert_eq!(written(&digits, &song, true), digits);
        assert_eq!(written(&digits, &song, false), staff);
        assert_eq!(written(&staff, &song, false), staff);
    }
}
