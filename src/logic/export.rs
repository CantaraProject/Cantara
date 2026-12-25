//! Exporting the current selection to a file.
//!
//! # Adding a format
//!
//! Add a variant to [`ExportFormat`], then follow the compiler: every match in
//! this module is exhaustive, so nothing can be half-added. The only other
//! step is a label in `locales/app.yml` under `selection.export_format_*`.
//!
//! Formats fall into two shapes, which [`ExportFormat::one_file_per_song`]
//! distinguishes:
//!
//! * **One document for the whole selection** — the text formats. Several songs
//!   are joined into a single file.
//! * **One file per song** — sheet music. A LilyPond file defines variables at
//!   the top level, so concatenating two songs would leave the second song's
//!   definitions overriding the first and both scores would print the same
//!   music. These formats write into a directory instead.

use cantara_songlib::exporter::abc::{AbcSettings, abc_from_song};
use cantara_songlib::exporter::lilypond::{LilypondSettings, lilypond_from_song};
use cantara_songlib::exporter::text::{TextFormat, TextSettings, text_from_song, text_from_songs};
use cantara_songlib::importer::{ccli, classic_song, cssf, song_yml, songbeamer};
use cantara_songlib::song::Song;

/// What the user is exporting, before they say in which format.
///
/// The dialog asks this first, because it is the question the user actually
/// has: sheet music and a running order have nothing to do with each other,
/// and offering LilyPond next to `.cantara.zip` in one list only invites the
/// wrong one to be picked. Every [`ExportFormat`] belongs to exactly one of
/// these — `ExportCategory::of` is what says which. It exists only under
/// `cfg(test)`, which is why it is named here rather than linked: the dialog
/// never asks, because it offers the formats of the category the user already
/// picked. What it is for is the test that holds the two lists to each other.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExportCategory {
    /// The running order itself, as a file that can be opened again. Not an
    /// [`ExportFormat`] at all — see [`crate::logic::selection_io`].
    Selection,
    /// The words of the songs, as text.
    Markup,
    /// The music, as something an engraver reads.
    Notation,
    /// A PowerPoint deck.
    Powerpoint,
    /// The same slides on paper.
    #[cfg(not(target_arch = "wasm32"))]
    Pdf,
}

impl ExportCategory {
    /// Every category, in the order the dialog lists them.
    pub const ALL: &'static [ExportCategory] = &[
        ExportCategory::Selection,
        ExportCategory::Markup,
        ExportCategory::Notation,
        ExportCategory::Powerpoint,
        #[cfg(not(target_arch = "wasm32"))]
        ExportCategory::Pdf,
    ];

    /// Names it in the page, for the tests.
    pub fn id(self) -> &'static str {
        match self {
            ExportCategory::Selection => "selection",
            ExportCategory::Markup => "markup",
            ExportCategory::Notation => "notation",
            ExportCategory::Powerpoint => "powerpoint",
            #[cfg(not(target_arch = "wasm32"))]
            ExportCategory::Pdf => "pdf",
        }
    }

    /// The translation key of the category's label.
    pub fn label_key(self) -> &'static str {
        match self {
            ExportCategory::Selection => "selection.export_category_selection",
            ExportCategory::Markup => "selection.export_category_markup",
            ExportCategory::Notation => "selection.export_category_notation",
            ExportCategory::Powerpoint => "selection.export_category_powerpoint",
            #[cfg(not(target_arch = "wasm32"))]
            ExportCategory::Pdf => "selection.export_category_pdf",
        }
    }

    /// A sentence saying what this category produces.
    pub fn description_key(self) -> &'static str {
        match self {
            ExportCategory::Selection => "selection.export_category_selection_description",
            ExportCategory::Markup => "selection.export_category_markup_description",
            ExportCategory::Notation => "selection.export_category_notation_description",
            ExportCategory::Powerpoint => "selection.export_category_powerpoint_description",
            #[cfg(not(target_arch = "wasm32"))]
            ExportCategory::Pdf => "selection.export_category_pdf_description",
        }
    }

    /// The formats this category offers, in the order the menu offers them.
    ///
    /// Empty for [`ExportCategory::Selection`], whose formats are not document
    /// formats and live in [`crate::logic::selection_io`].
    pub fn formats(self) -> &'static [ExportFormat] {
        match self {
            ExportCategory::Selection => &[],
            ExportCategory::Markup => &[
                ExportFormat::PlainText,
                ExportFormat::Telegram,
                ExportFormat::Markdown,
                ExportFormat::Handlebars,
            ],
            ExportCategory::Notation => &[ExportFormat::LilyPond, ExportFormat::Abc],
            ExportCategory::Powerpoint => &[ExportFormat::Pptx],
            #[cfg(not(target_arch = "wasm32"))]
            ExportCategory::Pdf => &[ExportFormat::Pdf],
        }
    }

    /// The one this format belongs to.
    ///
    /// The dialog never asks — it offers the formats of the category the user
    /// picked, so it knows the answer already. What this is for is the test
    /// that holds the two lists to each other: a format added to
    /// [`ExportFormat::ALL`] and forgotten here cannot be reached from the
    /// dialog at all, and that is what fails the build rather than shipping.
    #[cfg(test)]
    pub fn of(format: ExportFormat) -> ExportCategory {
        match format {
            ExportFormat::PlainText
            | ExportFormat::Telegram
            | ExportFormat::Markdown
            | ExportFormat::Handlebars => ExportCategory::Markup,
            ExportFormat::LilyPond | ExportFormat::Abc => ExportCategory::Notation,
            ExportFormat::Pptx => ExportCategory::Powerpoint,
            #[cfg(not(target_arch = "wasm32"))]
            ExportFormat::Pdf => ExportCategory::Pdf,
        }
    }

    /// The format this category starts on.
    pub fn first_format(self) -> Option<ExportFormat> {
        self.formats().first().copied()
    }

    /// Whether the category offers a choice of format at all.
    ///
    /// PowerPoint is one thing, and so is PDF, so its list would be a list of one.
    pub fn has_format_choice(self) -> bool {
        self.formats().len() > 1
    }
}

/// A format the selection can be exported to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExportFormat {
    /// The lyrics as they are sung, without any markup.
    PlainText,
    /// Telegram's markup: the title in bold.
    Telegram,
    /// Markdown: the title as a heading, the author in italics.
    Markdown,
    /// LilyPond sheet music, one `.ly` file per song.
    LilyPond,
    /// ABC notation, one `.abc` file per song.
    Abc,
    /// A Handlebars template the user supplies, rendered by the song library.
    /// Carries the template so the dialog can offer a text field for it.
    Handlebars,
    /// A PowerPoint deck built from the presentation slides.
    Pptx,
    /// A PDF of the presentation slides — see `crate::logic::typst_pdf`.
    #[cfg(not(target_arch = "wasm32"))]
    Pdf,
}

impl ExportFormat {
    /// Every format, in the order the menu offers them.
    pub const ALL: &'static [ExportFormat] = &[
        ExportFormat::PlainText,
        ExportFormat::Telegram,
        ExportFormat::Markdown,
        ExportFormat::LilyPond,
        ExportFormat::Abc,
        ExportFormat::Handlebars,
        ExportFormat::Pptx,
        #[cfg(not(target_arch = "wasm32"))]
        ExportFormat::Pdf,
    ];

    /// The value used in the menu's `<select>`, and what settings persist.
    pub fn id(self) -> &'static str {
        match self {
            ExportFormat::PlainText => "text",
            ExportFormat::Telegram => "telegram",
            ExportFormat::Markdown => "markdown",
            ExportFormat::LilyPond => "lilypond",
            ExportFormat::Abc => "abc",
            ExportFormat::Handlebars => "handlebars",
            ExportFormat::Pptx => "pptx",
            #[cfg(not(target_arch = "wasm32"))]
            ExportFormat::Pdf => "pdf",
        }
    }

    /// Whether the format needs a template from the user.
    pub fn needs_template(self) -> bool {
        matches!(self, ExportFormat::Handlebars)
    }

    /// Whether it has pages of a size that can be chosen.
    pub fn is_on_paper(self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        return self == ExportFormat::Pdf;
        #[cfg(target_arch = "wasm32")]
        false
    }

    /// Whether the file is made of the slides as they are shown, rather than
    /// of the songs as text.
    pub fn is_of_slides(self) -> bool {
        match self {
            ExportFormat::Pptx => true,
            #[cfg(not(target_arch = "wasm32"))]
            ExportFormat::Pdf => true,
            ExportFormat::PlainText
            | ExportFormat::Telegram
            | ExportFormat::Markdown
            | ExportFormat::LilyPond
            | ExportFormat::Abc
            | ExportFormat::Handlebars => false,
        }
    }

    /// A starting point for the template of [`ExportFormat::Handlebars`].
    pub fn default_template() -> &'static str {
        "{{title}}{{#if author}} — {{author}}{{/if}}\n\n\
         {{#each parts}}\
         [{{label}}]\n{{text}}\n\n\
         {{/each}}"
    }

    /// The translation key of the format's label.
    pub fn label_key(self) -> &'static str {
        match self {
            ExportFormat::PlainText => "selection.export_format_text",
            ExportFormat::Telegram => "selection.export_format_telegram",
            ExportFormat::Markdown => "selection.export_format_markdown",
            ExportFormat::LilyPond => "selection.export_format_lilypond",
            ExportFormat::Abc => "selection.export_format_abc",
            ExportFormat::Handlebars => "selection.export_format_handlebars",
            ExportFormat::Pptx => "selection.export_format_pptx",
            #[cfg(not(target_arch = "wasm32"))]
            ExportFormat::Pdf => "selection.export_format_pdf",
        }
    }

    /// The file extension, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::PlainText | ExportFormat::Telegram => "txt",
            ExportFormat::Markdown => "md",
            ExportFormat::LilyPond => "ly",
            ExportFormat::Abc => "abc",
            ExportFormat::Handlebars => "txt",
            ExportFormat::Pptx => "pptx",
            #[cfg(not(target_arch = "wasm32"))]
            ExportFormat::Pdf => "pdf",
        }
    }

    /// Whether every song becomes a file of its own rather than all of them
    /// sharing one document. See the module documentation for why.
    pub fn one_file_per_song(self) -> bool {
        match self {
            ExportFormat::PlainText
            | ExportFormat::Telegram
            | ExportFormat::Markdown
            | ExportFormat::Handlebars
            | ExportFormat::Pptx => false,
            #[cfg(not(target_arch = "wasm32"))]
            ExportFormat::Pdf => false,
            ExportFormat::LilyPond | ExportFormat::Abc => true,
        }
    }

    /// Look a format up by the id its menu entry carries.
    pub fn from_id(id: &str) -> Option<ExportFormat> {
        ExportFormat::ALL
            .iter()
            .copied()
            .find(|format| format.id() == id)
    }

    /// Render one song, using `template` for the formats that need one.
    fn render_one_with(self, song: &Song, template: &str) -> Result<String, ExportError> {
        let text = |format: TextFormat| {
            text_from_song(song, &TextSettings::with_format(format))
                .map_err(|error| ExportError::Render(error.to_string()))
        };

        match self {
            ExportFormat::PlainText => text(TextFormat::Plain),
            ExportFormat::Telegram => text(TextFormat::Telegram),
            ExportFormat::Markdown => text(TextFormat::Markdown),
            ExportFormat::Handlebars => text(TextFormat::Custom(template.to_string())),
            // Built from the presentation slides, not here.
            ExportFormat::Pptx => Err(of_slides()),
            #[cfg(not(target_arch = "wasm32"))]
            ExportFormat::Pdf => Err(of_slides()),
            ExportFormat::LilyPond => lilypond_from_song(song, &LilypondSettings::default())
                .map_err(|error| ExportError::SongFailed {
                    title: song.title.clone(),
                    reason: error,
                }),
            ExportFormat::Abc => abc_from_song(song, &AbcSettings::default()).map_err(|error| {
                ExportError::SongFailed {
                    title: song.title.clone(),
                    reason: error,
                }
            }),
        }
    }

    /// Render the whole selection.
    ///
    /// Returns one entry per file to write: a single document for the text
    /// formats, one per song for the sheet-music formats. The application
    /// always goes through [`render_with`](Self::render_with); this is the
    /// shorthand the tests use for the formats that need no template.
    #[cfg(test)]
    pub fn render(self, songs: &[Song]) -> Result<Vec<ExportedFile>, ExportError> {
        self.render_with(songs, "")
    }

    /// Render the whole selection, using `template` for the formats that need
    /// one — currently only [`ExportFormat::Handlebars`].
    pub fn render_with(
        self,
        songs: &[Song],
        template: &str,
    ) -> Result<Vec<ExportedFile>, ExportError> {
        if songs.is_empty() {
            return Err(ExportError::NoSongs);
        }

        if self.one_file_per_song() {
            return songs
                .iter()
                .map(|song| {
                    Ok(ExportedFile {
                        name: file_stem(&song.title),
                        content: self.render_one_with(song, template)?,
                    })
                })
                .collect();
        }

        let format = match self {
            ExportFormat::PlainText => TextFormat::Plain,
            ExportFormat::Telegram => TextFormat::Telegram,
            ExportFormat::Markdown => TextFormat::Markdown,
            ExportFormat::Handlebars => TextFormat::Custom(template.to_string()),
            // Unreachable for the sheet-music formats, which took the branch
            // above; the match is written out so a new format cannot slip past.
            ExportFormat::LilyPond | ExportFormat::Abc => {
                return Err(ExportError::Render(
                    "sheet music cannot be joined into one document".to_string(),
                ));
            }
            // Assembled from the presentation slides; `PptxDeck` handles it,
            // not this text pipeline.
            ExportFormat::Pptx => return Err(of_slides()),
            #[cfg(not(target_arch = "wasm32"))]
            ExportFormat::Pdf => return Err(of_slides()),
        };

        let content = text_from_songs(songs, &TextSettings::with_format(format))
            .map_err(|error| ExportError::Render(error.to_string()))?;

        Ok(vec![ExportedFile {
            name: default_document_name(songs),
            content,
        }])
    }
}

/// Why a deck cannot be had from the text pipeline.
fn of_slides() -> ExportError {
    ExportError::Render("this format is built from the slides, not from songs".to_string())
}

/// One file the export produced.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ExportedFile {
    /// The file name without its extension.
    pub name: String,
    pub content: String,
}

/// What can go wrong while exporting.
///
/// Each variant carries what a message needs, so the wording — and its
/// translation — stays in the UI rather than in here.
#[derive(Debug)]
pub enum ExportError {
    /// The selection holds no songs, only pictures or PDFs.
    NoSongs,
    /// A file could not be read.
    Unreadable { name: String, reason: String },
    /// A file is not in a song format this build understands.
    UnsupportedFormat { name: String },
    /// A song could not be parsed.
    Unparsable { name: String, reason: String },
    /// One song could not be rendered — a CCLI export has no melody, for
    /// instance, so it cannot become sheet music.
    SongFailed { title: String, reason: String },
    /// Rendering the document failed.
    Render(String),
    /// Writing the file failed.
    ///
    /// Only a build that writes to a path of its own can fail this way; the
    /// web and mobile builds hand the file to the platform instead.
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    Write { path: String, reason: String },
}

/// Parse a song from the contents of a file, choosing the importer by name.
///
/// This is the one place that maps a file name onto a song importer for
/// content the app already holds in memory. The presentation pipeline uses it
/// too, so the export and the slides can never disagree about what a `.ccli`
/// file is.
pub fn song_from_content(file_name: &str, content: &str) -> Result<Song, ExportError> {
    let lower = file_name.to_lowercase();

    let parsed = if lower.ends_with(".song.yml") || lower.ends_with(".song.yaml") {
        song_yml::import_from_yml_string(content)
    } else if lower.ends_with(".ccli") {
        ccli::import_from_ccli_string(content)
    } else if lower.ends_with(".sng") {
        // The text has been decoded already (see
        // `crate::logic::sourcefiles::decode_source_text`).
        songbeamer::import_from_sng_string(content)
    } else if lower.ends_with(".cssf") {
        cssf::import_input_string(content.to_string(), file_name.to_string())
    } else if lower.ends_with(".song") {
        classic_song::import_song(content)
    } else {
        return Err(ExportError::UnsupportedFormat {
            name: file_name.to_string(),
        });
    };

    let mut song = parsed.map_err(|error| ExportError::Unparsable {
        name: file_name.to_string(),
        reason: error.to_string(),
    })?;

    // Formats that carry no title of their own are named after the file.
    if song.title.trim().is_empty() {
        let base = file_name.rsplit('/').next().unwrap_or(file_name);
        song.title = crate::logic::sourcefiles::SourceFileType::display_name(base);
    }

    Ok(song)
}

/// The name of a document holding the whole selection.
fn default_document_name(songs: &[Song]) -> String {
    match songs {
        [song] => file_stem(&song.title),
        _ => "cantara-export".to_string(),
    }
}

/// Turn a song title into something safe to use as a file name.
pub(crate) fn file_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\n' | '\r' | '\t' => '-',
            other => other,
        })
        .collect();

    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        "song".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dialog lists categories and offers what is in them, so a format
    /// that is in none of them cannot be reached at all — and one in two would
    /// be offered twice.
    #[test]
    fn every_format_is_in_exactly_one_category() {
        for format in ExportFormat::ALL {
            let categories: Vec<ExportCategory> = ExportCategory::ALL
                .iter()
                .copied()
                .filter(|category| category.formats().contains(format))
                .collect();

            assert_eq!(
                categories.len(),
                1,
                "{} is in {:?}",
                format.id(),
                categories
            );
            assert_eq!(categories[0], ExportCategory::of(*format));
        }
    }

    /// Every category the dialog lists has to lead somewhere: either to a
    /// document format or, for the running order, to its own formats.
    #[test]
    fn every_category_leads_somewhere() {
        for category in ExportCategory::ALL {
            match category {
                ExportCategory::Selection => assert!(category.formats().is_empty()),
                _ => assert!(
                    category.first_format().is_some(),
                    "{category:?} offers nothing"
                ),
            }
        }
    }

    fn song(title: &str) -> Song {
        let mut song = Song::new(title);
        let id = song.add_part_of_type(cantara_songlib::song::SongPartType::Verse, None);
        song.part_mut(&id)
            .unwrap()
            .add_content(cantara_songlib::song::SongPartContent::lyrics(
                cantara_songlib::song::LyricLanguage::Default,
                "one two three",
            ));
        song.add_guessed_part_order();
        song
    }

    /// The songs Cantara ships as test data are lyrics-only classic files.
    /// Since song library 0.2.2 those export as a LilyPond text document rather
    /// than failing, so the words are still typeset — just without staves.
    #[test]
    fn test_lilypond_of_a_lyrics_only_song_typesets_the_words() {
        let content = std::fs::read_to_string("testfiles/Amazing Grace.song").unwrap();
        let song = song_from_content("Amazing Grace.song", &content).unwrap();

        let files = ExportFormat::LilyPond.render(&[song]).expect("render");

        assert_eq!(files.len(), 1);
        let document = &files[0].content;
        assert!(document.contains("title = \"Amazing Grace\""));
        assert!(
            document.contains("Amazing grace"),
            "the lyrics are missing from the score"
        );
    }

    /// A song that does carry a melody exports fine.
    #[test]
    fn test_lilypond_of_a_song_with_a_melody() {
        let content = std::fs::read_to_string("testfiles/Amazing Grace.song.yml").unwrap();
        let song = song_from_content("Amazing Grace.song.yml", &content).unwrap();

        let files = ExportFormat::LilyPond.render(&[song]).expect("render");
        assert_eq!(files.len(), 1);
        assert!(files[0].content.contains("\\score"));
        assert_eq!(files[0].name, "Amazing Grace");
    }

    /// Prints what the export dialog's preview would show for each format.
    #[test]
    #[ignore = "diagnostic output, not an assertion"]
    fn dump_export_previews() {
        for (file, label) in [
            ("testfiles/Amazing Grace.song", "classic, no melody"),
            ("testfiles/Amazing Grace.song.yml", "yaml, with melody"),
        ] {
            let content = std::fs::read_to_string(file).unwrap();
            let name = std::path::Path::new(file)
                .file_name()
                .unwrap()
                .to_str()
                .unwrap();
            let song = song_from_content(name, &content).unwrap();

            for format in ExportFormat::ALL {
                let first_line = match format.render(std::slice::from_ref(&song)) {
                    Ok(files) => format!(
                        "{} file(s), first line: {}",
                        files.len(),
                        files[0].content.lines().next().unwrap_or("")
                    ),
                    Err(error) => format!("ERROR {error:?}"),
                };
                println!("  {label:<20} {:<10} {first_line}", format.id());
            }
        }
    }

    #[test]
    fn test_every_format_has_a_distinct_id_and_a_label() {
        let mut ids: Vec<&str> = ExportFormat::ALL.iter().map(|f| f.id()).collect();
        ids.sort_unstable();
        let count = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), count, "two formats share an id");

        for format in ExportFormat::ALL {
            assert!(!format.label_key().is_empty());
            assert!(!format.extension().is_empty());
            assert_eq!(ExportFormat::from_id(format.id()), Some(*format));
        }
    }

    #[test]
    fn test_text_formats_produce_one_document() {
        let songs = [song("First"), song("Second")];

        for format in [
            ExportFormat::PlainText,
            ExportFormat::Telegram,
            ExportFormat::Markdown,
        ] {
            let files = format.render(&songs).expect("render");
            assert_eq!(files.len(), 1, "{format:?} should join the songs");
            assert!(files[0].content.contains("First"));
            assert!(files[0].content.contains("Second"));
            assert_eq!(files[0].name, "cantara-export");
        }
    }

    /// Sheet music cannot share a file: LilyPond variables are global, so the
    /// second song would override the first.
    #[test]
    fn test_sheet_music_produces_one_file_per_song() {
        let songs = [song("First"), song("Second")];

        let files = ExportFormat::LilyPond.render(&songs).expect("render");

        assert_eq!(files.len(), 2, "the songs have to land in separate files");
        assert_eq!(files[0].name, "First");
        assert_eq!(files[1].name, "Second");
    }

    #[test]
    fn test_a_single_document_is_named_after_the_song() {
        let files = ExportFormat::Markdown
            .render(&[song("Amazing Grace")])
            .unwrap();
        assert_eq!(files[0].name, "Amazing Grace");
    }

    #[test]
    fn test_no_songs_is_reported() {
        assert!(matches!(
            ExportFormat::PlainText.render(&[]),
            Err(ExportError::NoSongs)
        ));
    }

    #[test]
    fn test_file_names_are_made_safe() {
        assert_eq!(file_stem("AC/DC: Live?"), "AC-DC- Live-");
        assert_eq!(file_stem("   "), "song");
        assert_eq!(file_stem("..."), "song");
        assert_eq!(file_stem("Normal Title"), "Normal Title");
    }

    #[test]
    fn test_song_from_content_dispatches_on_the_file_name() {
        let classic = song_from_content("A Song.song", "#title: Classic\n\nline one\n").unwrap();
        assert_eq!(classic.title, "Classic");

        let ccli = song_from_content(
            "Some.ccli",
            "CCLI Title\n\nVerse 1\nline one\n\nCCLI Song # 7\nWriter\n",
        )
        .unwrap();
        assert_eq!(ccli.title, "CCLI Title");
        assert_eq!(ccli.tag("ccli_song_number").unwrap(), "7");

        let yaml = song_from_content(
            "Some.song.yml",
            "version: 0.1\ntitle: Yaml Song\nparts:\n- type: verse\n  contents:\n  - type: lyrics\n    number: 1\n    content: hi\n",
        )
        .unwrap();
        assert_eq!(yaml.title, "Yaml Song");

        let sng = song_from_content(
            "Some.SNG",
            "#Title=Sng Song\n#Author=Someone\n---\nVerse 1\nline one\n",
        )
        .unwrap();
        assert_eq!(sng.title, "Sng Song");
        assert_eq!(sng.tag("author").unwrap(), "Someone");

        assert!(matches!(
            song_from_content("notes.txt", "whatever"),
            Err(ExportError::UnsupportedFormat { .. })
        ));
    }

    /// A `.yml` file that is not a song file must not be taken for one.
    #[test]
    fn test_plain_yml_is_not_a_song() {
        assert!(matches!(
            song_from_content("config.yml", "a: b"),
            Err(ExportError::UnsupportedFormat { .. })
        ));
    }
}
