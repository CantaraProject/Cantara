//! How a song is divided into slides, and what is on them.

use cantara_songlib::slides::{self, LanguageConfiguration, ShowMetaInformation};
use serde::{Deserialize, Serialize};

/// The song library's [`slides::SlideSettings`] and what Cantara decides
/// itself about a slide.
///
/// Written out rather than wrapped around the library's: it is one object in
/// the settings, in a selection and on a server, and it is made and changed in
/// many places. A file written before a field existed gets its default.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct SlideSettings {
    /// Whether a song begins with a slide that shows its title.
    pub title_slide: bool,
    /// Whether the next lines are shown below the current ones.
    pub show_spoiler: bool,
    /// Which slides show the line with the author and so on.
    pub show_meta_information: ShowMetaInformation,
    /// That line, as a Handlebars template.
    pub meta_syntax: String,
    /// Whether a song ends with an empty slide.
    pub empty_last_slide: bool,
    /// After how many lines a verse goes on on another slide.
    pub max_lines: Option<usize>,
    /// The languages, and whether there are notes.
    pub language: LanguageConfiguration,
    /// Whether the chords are shown above the notes.
    pub show_chords: bool,
    /// Whether the chords are shown over the words, where a slide has no notes.
    pub chords_over_text: bool,
    /// Whether the notes are digits (jianpu) rather than a staff. See
    /// [`crate::logic::jianpu`].
    ///
    /// Only written where it is, so that a file nobody needs it in is the same
    /// as before.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub jianpu: bool,

    /// What a later Cantara has to say here. See [`crate::logic::unknown`].
    #[serde(flatten)]
    pub unknown: crate::logic::unknown::Unknown,
}

impl Default for SlideSettings {
    fn default() -> Self {
        // Taken apart by name: a field the library gets has to be thought of
        // here, or this does not compile.
        let slides::SlideSettings {
            title_slide,
            show_spoiler,
            show_meta_information,
            meta_syntax,
            empty_last_slide,
            max_lines,
            language,
            show_chords,
            chords_over_text,
        } = slides::SlideSettings::default();
        SlideSettings {
            title_slide,
            show_spoiler,
            show_meta_information,
            meta_syntax,
            empty_last_slide,
            max_lines,
            language,
            show_chords,
            chords_over_text,
            jianpu: false,
            unknown: Default::default(),
        }
    }
}

impl SlideSettings {
    /// What the song library has to know to make the slides.
    pub fn for_songlib(&self) -> slides::SlideSettings {
        slides::SlideSettings {
            title_slide: self.title_slide,
            show_spoiler: self.show_spoiler,
            show_meta_information: self.show_meta_information,
            meta_syntax: self.meta_syntax.clone(),
            empty_last_slide: self.empty_last_slide,
            max_lines: self.max_lines,
            language: self.language.clone(),
            show_chords: self.show_chords,
            chords_over_text: self.chords_over_text,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings and selections written before are read as they were meant, and
    /// a program from before reads what is written now.
    #[test]
    fn it_is_the_same_file_as_the_song_librarys() {
        let before = serde_json::to_value(slides::SlideSettings::default()).unwrap();
        let read: SlideSettings = serde_json::from_value(before.clone()).unwrap();
        assert_eq!(read, SlideSettings::default());
        assert_eq!(serde_json::to_value(&read).unwrap(), before);
        assert_eq!(read.for_songlib(), slides::SlideSettings::default());

        let digits = SlideSettings {
            jianpu: true,
            ..SlideSettings::default()
        };
        let written = serde_json::to_string(&digits).unwrap();
        assert_eq!(
            serde_json::from_str::<SlideSettings>(&written).unwrap(),
            digits
        );
        assert!(serde_json::from_str::<slides::SlideSettings>(&written).is_ok());
    }
}
