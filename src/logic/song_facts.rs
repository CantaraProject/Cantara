//! What the library has to know of a song besides its name: whether it has
//! notes, and whether one file says all that another does.
//!
//! The same song often lies there twice, as the classic `.song` it once was
//! and as the `.song.yml` it became. As long as the newer file holds
//! everything the older one does, the older one is of no use to anybody; see
//! [`crate::logic::library::identify`]. As soon as they differ, the difference
//! may be a correction somebody made, and both are shown.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use cantara_songlib::exporter::slides::lyrics_for_reading;
use cantara_songlib::song::{Song, SongPartType};

use super::export::song_from_content;
use super::sourcefiles::{SourceFile, SourceFileType, read_source_file};

/// The words of a part in one language, line by line.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Words {
    /// `None` where neither the text nor the song says which it is.
    language: Option<String>,
    lines: Vec<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct SongFacts {
    pub has_notes: bool,
    title: String,
    /// Without the `uuid`, which a server puts there and nobody else, and the
    /// title, which the classic importer repeats among the tags.
    tags: BTreeMap<String, String>,
    /// The parts as they are sung, one after the other.
    parts: Vec<(SongPartType, Vec<Words>)>,
}

/// The classic importer knows only a chorus, the YAML one a refrain. They are
/// the same.
fn as_classic(part_type: SongPartType) -> SongPartType {
    match part_type {
        SongPartType::Refrain => SongPartType::Chorus,
        other => other,
    }
}

impl SongFacts {
    pub fn of(song: &Song) -> SongFacts {
        let words = |content: &str| {
            lyrics_for_reading(content)
                .lines()
                .map(|line| line.trim().to_string())
                .filter(|line| !line.is_empty())
                .collect()
        };
        SongFacts {
            has_notes: song.has_voice_content(),
            title: song.title.trim().to_string(),
            tags: song
                .tags()
                .iter()
                .map(|(key, value)| (key.trim().to_lowercase(), value.trim().to_string()))
                .filter(|(key, value)| key != "uuid" && key != "title" && !value.is_empty())
                .collect(),
            parts: song
                .ordered_parts()
                .into_iter()
                .map(|part| {
                    let texts = part
                        .all_lyrics()
                        .map(|(language, content)| Words {
                            language: language
                                .code()
                                .or(song.default_language.as_deref())
                                .map(str::to_lowercase),
                            lines: words(&content.content),
                        })
                        .collect();
                    (as_classic(part.part_type), texts)
                })
                .collect(),
        }
    }

    /// Whether this song holds everything `other` does: the same title, all of
    /// its tags, and the same parts with the same words. It may have more to
    /// it than that — the notes, further tags, or in which language the words
    /// are.
    pub fn covers(&self, other: &SongFacts) -> bool {
        let same_words = |mine: &Words, theirs: &Words| {
            mine.lines == theirs.lines
                && (theirs.language.is_none() || mine.language == theirs.language)
        };
        (self.has_notes || !other.has_notes)
            && self.title == other.title
            && other
                .tags
                .iter()
                .all(|(key, value)| self.tags.get(key) == Some(value))
            && self.parts.len() == other.parts.len()
            && self.parts.iter().zip(&other.parts).all(
                |((mine, my_words), (theirs, their_words))| {
                    mine == theirs
                        && my_words.len() == their_words.len()
                        && my_words
                            .iter()
                            .zip(their_words)
                            .all(|(mine, theirs)| same_words(mine, theirs))
                },
            )
    }
}

/// What is known of the songs read so far, by their name and the hash of their
/// content. The library is looked through again after every change, and most
/// of it is what it was.
type Known = HashMap<(String, String), Option<Arc<SongFacts>>>;
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

/// The facts about the song in `file`. `None` if it cannot be read, or is no
/// song.
pub fn of_file(file: &SourceFile) -> Option<Arc<SongFacts>> {
    if file.file_type != SourceFileType::Song {
        return None;
    }
    let key = file
        .md5_hash
        .clone()
        .map(|hash| (file.file_name().to_string(), hash));
    if let Some(key) = &key
        && let Ok(known) = KNOWN.lock()
        && let Some(facts) = known.as_ref().and_then(|known| known.get(key))
    {
        return facts.clone();
    }

    let content = read_source_file(file).ok()?;
    let facts = song_from_content(file.file_name(), &content)
        .ok()
        .map(|song| Arc::new(SongFacts::of(&song)));
    if let Some(key) = key
        && let Ok(mut known) = KNOWN.lock()
    {
        known
            .get_or_insert_with(HashMap::new)
            .insert(key, facts.clone());
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;
    use cantara_songlib::exporter::song_yml::song_yml_from_song;

    const CLASSIC: &str = "#title: Lob\n#author: Somebody\n\nLobe den Herren\nden mächtigen König\n\nRefrain:\nKommet zuhauf\n\nDer alles so herrlich\nregieret\n";

    fn facts(name: &str, content: &str) -> SongFacts {
        SongFacts::of(&song_from_content(name, content).unwrap())
    }

    fn as_yml(classic: &str) -> String {
        song_yml_from_song(&song_from_content("Lob.song", classic).unwrap()).unwrap()
    }

    /// What is converted has to be recognised as the same, for every classic
    /// song there is to try it with.
    #[test]
    fn a_converted_song_covers_the_one_it_was() {
        let mut classics = vec![CLASSIC.to_string()];
        for entry in std::fs::read_dir("testfiles").unwrap().flatten() {
            if entry.path().extension().is_some_and(|it| it == "song") {
                classics.push(std::fs::read_to_string(entry.path()).unwrap());
            }
        }
        assert!(classics.len() > 2);
        for classic in classics {
            let yml = as_yml(&classic);
            let converted = facts("Lob.song.yml", &yml);
            let original = facts("Lob.song", &classic);
            assert!(converted.covers(&original), "{converted:#?}\n{original:#?}");
        }
    }

    #[test]
    fn more_to_a_song_is_no_difference() {
        let yml = as_yml(CLASSIC);
        let original = facts("Lob.song", CLASSIC);
        let with_uuid = CLASSIC.replace("#author", "#uuid: 0b7f\n#author");
        assert!(facts("Lob.song.yml", &yml).covers(&facts("Lob.song", &with_uuid)));

        let hyphens = yml.replace("Lobe den", "Lo -- be den");
        assert_ne!(hyphens, yml);
        assert!(facts("Lob.song.yml", &hyphens).covers(&original));

        // One that was written by hand need not repeat the title.
        let by_hand = "version: 0.1\ntitle: Lob\ntags:\n  key: G\nparts:\n  - type: stanza\n    number: 1\n    contents:\n      - type: lyrics\n        content: Lobe den Herren\n";
        let classic = "#title: Lob\n\nLobe den Herren\n";
        assert!(facts("Lob.song.yml", by_hand).covers(&facts("Lob.song", classic)));
    }

    #[test]
    fn a_refrain_is_a_chorus() {
        let yml = as_yml(CLASSIC).replace("type: chorus", "type: refrain");
        assert!(yml.contains("refrain"), "{yml}");
        assert!(facts("Lob.song.yml", &yml).covers(&facts("Lob.song", CLASSIC)));
    }

    #[test]
    fn whatever_the_other_has_and_this_has_not_is_a_difference() {
        let converted = facts("Lob.song.yml", &as_yml(CLASSIC));
        for (from, to) in [
            ("mächtigen", "maechtigen"),
            ("Somebody", "Somebody else"),
            ("#title: Lob", "#title: Lobpreis"),
            ("#author", "#key: G\n#author"),
            ("Der alles", "Noch eine\n\nDer alles"),
        ] {
            let changed = CLASSIC.replace(from, to);
            assert_ne!(changed, CLASSIC);
            assert!(
                !converted.covers(&facts("Lob.song", &changed)),
                "{from} → {to}"
            );
        }
    }
}
