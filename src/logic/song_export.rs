//! Exporting one element: a song as sheet music, as a page of words or as
//! text, and any element as the file it is.
//!
//! [`crate::logic::export`] and [`crate::logic::pptx`] export a running order.
//! This is about one element looked at in the detail view, and what one would
//! want of it is something to print or to pass on.
//!
//! A PDF is made in one of two ways. The pages may be drawn in the window by
//! `assets/song_pdf.js`, which works in every build; or LilyPond engraves
//! them, where it is installed.

use crate::components::presentation_components::{ENGRAVE_JS, ENGRAVE_MARKER, abcjs_url};
use crate::logic::detail::part_label;
use crate::logic::export::{ExportError, ExportFormat, file_stem};
use crate::logic::jianpu;
use crate::logic::outgoing_files::OutgoingFile;
use crate::logic::paper::{self, PrintSettings};
use crate::logic::sourcefiles::{SourceFile, read_source_file_bytes};
use cantara_songlib::exporter::abc::{AbcSettings, abc_from_song};
use cantara_songlib::exporter::slides::lyrics_for_reading;
use cantara_songlib::song::Song;
use dioxus::prelude::*;
use serde::Serialize;

const SONG_PDF_JS: &str = include_str!("../../assets/song_pdf.js");

/// What one element can be exported as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ElementExport {
    /// The notes with the words under them, as a staff or as digits.
    PdfNotes,
    /// The words alone.
    PdfText,
    /// The page LilyPond makes of the song.
    PdfLilyPond,
    /// One of the text formats a selection can be exported to as well.
    Document(ExportFormat),
    /// The file itself.
    Source,
}

impl ElementExport {
    /// Everything there is, in the order the dialog lists it.
    pub const ALL: &'static [ElementExport] = &[
        ElementExport::PdfNotes,
        ElementExport::PdfText,
        ElementExport::PdfLilyPond,
        ElementExport::Document(ExportFormat::LilyPond),
        ElementExport::Document(ExportFormat::Abc),
        ElementExport::Document(ExportFormat::PlainText),
        ElementExport::Document(ExportFormat::Markdown),
        ElementExport::Source,
    ];

    /// What can be made of an element: of a `song`, or of a file that is none.
    pub fn offered(song: Option<&Song>, has_lilypond: bool) -> Vec<ElementExport> {
        Self::ALL
            .iter()
            .copied()
            .filter(|export| match (export, song) {
                (ElementExport::Source, _) => true,
                (_, None) => false,
                (
                    ElementExport::PdfNotes | ElementExport::Document(ExportFormat::Abc),
                    Some(song),
                ) => song.has_voice_content(),
                (ElementExport::PdfLilyPond, Some(_)) => has_lilypond,
                (ElementExport::PdfText | ElementExport::Document(_), Some(_)) => true,
            })
            .collect()
    }

    /// Names it in the page, for the tests.
    pub fn id(self) -> &'static str {
        match self {
            ElementExport::PdfNotes => "pdf-notes",
            ElementExport::PdfText => "pdf-text",
            ElementExport::PdfLilyPond => "pdf-lilypond",
            ElementExport::Document(format) => format.id(),
            ElementExport::Source => "source",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            ElementExport::PdfNotes => "detail.export_pdf_notes",
            ElementExport::PdfText => "detail.export_pdf_text",
            ElementExport::PdfLilyPond => "detail.export_pdf_lilypond",
            ElementExport::Document(ExportFormat::Abc) => "detail.export_abc",
            ElementExport::Document(format) => format.label_key(),
            ElementExport::Source => "detail.export_source",
        }
    }

    pub fn description_key(self) -> &'static str {
        match self {
            ElementExport::PdfNotes => "detail.export_pdf_notes_description",
            ElementExport::PdfText => "detail.export_pdf_text_description",
            ElementExport::PdfLilyPond => "detail.export_pdf_lilypond_description",
            ElementExport::Document(ExportFormat::LilyPond) => "detail.export_lilypond_description",
            ElementExport::Document(ExportFormat::Abc) => "detail.export_abc_description",
            ElementExport::Document(_) => "detail.export_text_description",
            ElementExport::Source => "detail.export_source_description",
        }
    }

    /// Whether the notes are in it, and with them the key they are in.
    pub fn has_notes(self) -> bool {
        matches!(
            self,
            ElementExport::PdfNotes
                | ElementExport::PdfLilyPond
                | ElementExport::Document(ExportFormat::LilyPond | ExportFormat::Abc)
        )
    }

    /// Whether it is made for a sheet of paper.
    pub fn has_pages(self) -> bool {
        matches!(
            self,
            ElementExport::PdfNotes | ElementExport::PdfText | ElementExport::PdfLilyPond
        )
    }

    /// What the file is called unless the user says otherwise.
    pub fn file_name(self, file: &SourceFile, song: Option<&Song>) -> String {
        let extension = match self {
            ElementExport::Source => return file.file_name().to_string(),
            ElementExport::Document(format) => format.extension(),
            _ => "pdf",
        };
        let title = song.map_or(file.name.as_str(), |song| song.title.as_str());
        format!("{}.{extension}", file_stem(title))
    }

    /// Makes the file. `song` is the element in the key it is to be written
    /// in; there is none if the element is not a song. With `jianpu`, the
    /// notes drawn here are digits. LilyPond and ABC are read by other
    /// programs, and stay what those understand.
    pub async fn make(
        self,
        file: &SourceFile,
        song: Option<&Song>,
        print: &PrintSettings,
        jianpu: bool,
    ) -> Result<OutgoingFile, ExportError> {
        let bytes = match (self, song) {
            (ElementExport::Source, _) => {
                read_source_file_bytes(file).map_err(|error| ExportError::Unreadable {
                    name: file.name.clone(),
                    reason: error.to_string(),
                })?
            }
            (_, None) => return Err(ExportError::NoSongs),
            (ElementExport::PdfNotes, Some(song)) => {
                draw_pdf(&Sheet::with_notes(song, jianpu)?, print).await?
            }
            (ElementExport::PdfText, Some(song)) => draw_pdf(&Sheet::of_words(song), print).await?,
            (ElementExport::PdfLilyPond, Some(song)) => lilypond::pdf(song, print).await?,
            (ElementExport::Document(format), Some(song)) => format
                .render_with(&[for_document(format, song)], "")?
                .into_iter()
                .next()
                .map(|document| document.content.into_bytes())
                .unwrap_or_default(),
        };
        Ok(OutgoingFile {
            name: self.file_name(file, song),
            bytes,
        })
    }
}

/// The song as the exporter of `format` has to be given it.
///
/// The song library puts the title and the author of a score between quotation
/// marks as they are, so one that has such a mark in it would end the string.
/// A song without notes takes another way through it, which escapes them.
fn for_document(format: ExportFormat, song: &Song) -> Song {
    let mut song = song.clone();
    if format == ExportFormat::LilyPond && song.has_voice_content() {
        let escaped = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"");
        song.title = escaped(&song.title);
        if let Some(author) = song.tag("author").cloned() {
            song.set_tag("author", &escaped(&author));
        }
    }
    song
}

/// What `song_pdf.js` puts on the pages.
#[derive(Serialize, Debug, PartialEq)]
struct Sheet {
    title: String,
    /// Below the title: who wrote it.
    credits: Vec<String>,
    /// The notes with the words under them, as ABC.
    tune: Option<String>,
    blocks: Vec<Block>,
    /// In small print at the end.
    footer: Vec<String>,
}

/// A sheet and the paper it is put on.
#[derive(Serialize)]
struct Page<'a> {
    #[serde(flatten)]
    sheet: &'a Sheet,
    /// Width and height in CSS pixels, of which an inch has 96.
    page: (f64, f64),
    /// How much larger the notes are than usual.
    zoom: f64,
}

/// A verse or a refrain.
#[derive(Serialize, Debug, PartialEq)]
struct Block {
    label: String,
    lines: Vec<String>,
}

impl Sheet {
    fn heading(song: &Song) -> Sheet {
        let tags = |names: &[&str]| {
            let mut values: Vec<String> = Vec::new();
            for (name, value) in song.tags() {
                let value = value.trim();
                if names.contains(&name.to_lowercase().as_str())
                    && !value.is_empty()
                    && !values.iter().any(|known| known == value)
                {
                    values.push(value.to_string());
                }
            }
            values
        };
        Sheet {
            title: song.title.clone(),
            credits: tags(&["author", "composer", "melody", "translation", "translator"]),
            tune: None,
            blocks: Vec::new(),
            footer: tags(&["copyright"]),
        }
    }

    /// With the notes as a staff, or as digits.
    fn with_notes(song: &Song, jianpu: bool) -> Result<Sheet, ExportError> {
        let abc = abc_from_song(song, &AbcSettings::default()).map_err(|reason| {
            ExportError::SongFailed {
                title: song.title.clone(),
                reason,
            }
        })?;
        Ok(Sheet {
            tune: Some(jianpu::written(&without_heading(&abc), song, jianpu)),
            ..Sheet::heading(song)
        })
    }

    /// Every part once, in the order they are first sung, and every language
    /// of a part below the other.
    fn of_words(song: &Song) -> Sheet {
        let mut seen = Vec::new();
        let mut blocks = Vec::new();
        for part in song.ordered_parts() {
            if seen.contains(&part.id()) {
                continue;
            }
            seen.push(part.id());
            for (_, content) in part.all_lyrics() {
                let lines: Vec<String> = lyrics_for_reading(&content.content)
                    .lines()
                    .map(|line| line.trim().to_string())
                    .filter(|line| !line.is_empty())
                    .collect();
                if !lines.is_empty() {
                    blocks.push(Block {
                        label: part_label(song, part),
                        lines,
                    });
                }
            }
        }
        Sheet {
            blocks,
            ..Sheet::heading(song)
        }
    }
}

/// A tune without its title and author. abcjs writes each in a single line,
/// and a long one runs out of the page.
fn without_heading(abc: &str) -> String {
    abc.lines()
        .filter(|line| !line.starts_with("T:") && !line.starts_with("C:"))
        .collect::<Vec<&str>>()
        .join("\n")
}

/// Has the window draw the pages, and binds them.
async fn draw_pdf(sheet: &Sheet, print: &PrintSettings) -> Result<Vec<u8>, ExportError> {
    use base64::Engine as _;

    let paper = print.paper.points(print.landscape);
    let page = Page {
        sheet,
        page: (paper.0 / 0.75, paper.1 / 0.75),
        zoom: paper::factor(print.notes),
    };
    let json = |value: serde_json::Result<String>| {
        value.map_err(|error| ExportError::Render(error.to_string()))
    };
    // The song last: what is in it must not be taken for a placeholder.
    let script = SONG_PDF_JS
        .replace(ENGRAVE_MARKER, ENGRAVE_JS)
        .replace("__ABCJS_URL__", &json(serde_json::to_string(&abcjs_url()))?)
        .replace("__SHEET__", &json(serde_json::to_string(&page))?);

    let drawn = document::eval(&script)
        .await
        .map_err(|error| ExportError::Render(format!("{error:?}")))?;
    if drawn.get("ok").and_then(|ok| ok.as_bool()) != Some(true) {
        let reason = drawn.get("error").and_then(|error| error.as_str());
        return Err(ExportError::Render(reason.unwrap_or("unknown").to_string()));
    }

    let side = |name: &str| drawn.get(name).and_then(|side| side.as_u64()).unwrap_or(0);
    let mut pages = Vec::new();
    for page in drawn
        .get("pages")
        .and_then(|pages| pages.as_array())
        .into_iter()
        .flatten()
    {
        let picture = base64::engine::general_purpose::STANDARD
            .decode(page.as_str().unwrap_or_default())
            .map_err(|error| ExportError::Render(error.to_string()))?;
        pages.push(picture);
    }
    if pages.is_empty() || pages.iter().any(|page| page.is_empty()) {
        return Err(ExportError::Render("no page was drawn".to_string()));
    }
    Ok(pdf_of_pages(
        &sheet.title,
        &pages,
        side("width"),
        side("height"),
        paper,
    ))
}

/// A document with one JPEG picture to a page, each `width` by `height` dots,
/// on paper of so many points.
///
/// Written out here because `lopdf` is not built for the browser, and a
/// document of nothing but pictures is five kinds of object.
fn pdf_of_pages(
    title: &str,
    pages: &[Vec<u8>],
    width: u64,
    height: u64,
    paper: (f64, f64),
) -> Vec<u8> {
    let (across, down) = (format!("{:.2}", paper.0), format!("{:.2}", paper.1));

    let mut objects: Vec<Vec<u8>> = Vec::new();
    // Three objects to a page, after the catalogue, the list and the title.
    let first_of = |page: usize| 4 + page * 3;
    let kids: Vec<String> = (0..pages.len())
        .map(|page| format!("{} 0 R", first_of(page)))
        .collect();
    // The title in UTF-16, which is how a PDF takes any letter there is.
    let name: String = title
        .encode_utf16()
        .map(|unit| format!("{unit:04X}"))
        .collect();
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(
        format!(
            "<< /Type /Pages /Count {} /Kids [{}] >>",
            pages.len(),
            kids.join(" ")
        )
        .into_bytes(),
    );
    objects.push(format!("<< /Title <FEFF{name}> /Producer (Cantara) >>").into_bytes());

    for (index, picture) in pages.iter().enumerate() {
        let first = first_of(index);
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {across} {down}] /Contents {} 0 R \
                 /Resources << /XObject << /Page {} 0 R >> >> >>",
                first + 1,
                first + 2
            )
            .into_bytes(),
        );
        let drawing = format!("q {across} 0 0 {down} 0 0 cm /Page Do Q");
        objects.push(
            format!(
                "<< /Length {} >>\nstream\n{drawing}\nendstream",
                drawing.len()
            )
            .into_bytes(),
        );
        let mut image = format!(
            "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} \
             /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            picture.len()
        )
        .into_bytes();
        image.extend_from_slice(picture);
        image.extend_from_slice(b"\nendstream");
        objects.push(image);
    }

    let mut document = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut places = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        places.push(document.len());
        document.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        document.extend_from_slice(object);
        document.extend_from_slice(b"\nendobj\n");
    }
    let table = document.len();
    let count = objects.len() + 1;
    document.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
    for place in places {
        document.extend_from_slice(format!("{place:010} 00000 n \n").as_bytes());
    }
    document.extend_from_slice(
        format!(
            "trailer\n<< /Size {count} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{table}\n%%EOF\n"
        )
        .as_bytes(),
    );
    document
}

/// Engraving with LilyPond, where it is installed.
#[cfg(feature = "desktop")]
pub mod lilypond {
    use super::{ExportError, ExportFormat, PrintSettings, Song, for_document, paper};
    use std::path::PathBuf;

    /// Where the program is, if it is on this computer.
    pub fn program() -> Option<PathBuf> {
        let name = format!("lilypond{}", std::env::consts::EXE_SUFFIX);
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path)
            // A program started from the macOS Finder is not told of these.
            .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from))
            .map(|folder| folder.join(&name))
            .find(|candidate| candidate.is_file())
    }

    /// Whether the music of a song is more than music.
    ///
    /// A LilyPond file is a program: `#` and `$` begin Scheme, which may run
    /// any command, and some commands read or write other files. Songs come from
    /// repositories on the network, and the song library passes notes and
    /// words on as they are. What is harmless of it and in use — true, false
    /// and numbers — is let through.
    pub(super) fn is_a_program(song: &Song) -> bool {
        // Without notes the words are printed as quoted text.
        if !song.has_voice_content() {
            return false;
        }
        let score = [&song.score.key, &song.score.time];
        let labels = song.parts().iter().filter_map(|part| part.label.as_ref());
        let contents = song
            .parts()
            .iter()
            .flat_map(|part| part.contents.iter().map(|content| &content.content));
        score
            .into_iter()
            .flatten()
            .chain(labels)
            .chain(contents)
            .any(|text| commands(text))
    }

    fn commands(text: &str) -> bool {
        let touches_files = [
            "\\include",
            "\\bookOutput",
            "-file",
            "\\epsfile",
            "\\image",
            "\\postscript",
        ]
        .iter()
        .any(|command| text.contains(command));
        let evaluates = text.match_indices(['#', '$']).any(|(at, sign)| {
            let rest = &text[at + 1..];
            let value: &str = rest
                .split(|letter: char| letter.is_whitespace() || letter == '}')
                .next()
                .unwrap_or_default();
            // The second sign of `##t` is looked at on its own as well.
            let of_a_pair = text[..at].ends_with('#') && matches!(value, "t" | "f");
            let harmless = matches!(value, "#t" | "#f")
                || of_a_pair
                || value
                    .strip_prefix('-')
                    .unwrap_or(value)
                    .parse::<f64>()
                    .is_ok();
            sign == "$" || !harmless
        });
        touches_files || evaluates
    }

    /// The source for another paper and other notes than the exporter's own.
    pub(super) fn printed(source: &str, print: &PrintSettings) -> String {
        // What LilyPond takes when it is not told, which the exporter leaves
        // to it.
        const USUAL_STAFF: f64 = 20.0;

        let mut lines: Vec<String> = Vec::new();
        for line in source.lines() {
            if line.trim().starts_with("#(set-paper-size ") {
                // By its name, not by the word behind it: that one turns the
                // page in the printer, and it is shown lying on its side.
                let turned = if print.landscape { "landscape" } else { "" };
                lines.push(format!(
                    "  #(set-paper-size \"{}{turned}\")",
                    print.paper.id()
                ));
                continue;
            }
            lines.push(line.to_string());
            if line.starts_with("\\version") && print.notes != paper::NORMAL {
                let size = USUAL_STAFF * paper::factor(print.notes);
                lines.push(format!("#(set-global-staff-size {size:.2})"));
            }
        }
        lines.join("\n")
    }

    pub(super) async fn pdf(song: &Song, print: &PrintSettings) -> Result<Vec<u8>, ExportError> {
        let failed = |reason: String| ExportError::SongFailed {
            title: song.title.clone(),
            reason,
        };
        let program = program().ok_or_else(|| failed("LilyPond was not found".to_string()))?;
        if is_a_program(song) {
            return Err(failed(
                "its notes contain LilyPond commands that could run programs or read files"
                    .to_string(),
            ));
        }
        let source = ExportFormat::LilyPond
            .render_with(&[for_document(ExportFormat::LilyPond, song)], "")?
            .into_iter()
            .next()
            .map(|document| printed(&document.content, print))
            .unwrap_or_default();

        // It takes seconds, and the window is drawn on this thread.
        let (tell, told) = futures_channel::oneshot::channel();
        std::thread::Builder::new()
            .name("cantara-lilypond".to_string())
            .spawn(move || {
                // The dialog may have been closed in the meantime.
                let _ = tell.send(cantara_songlib::exporter::lilypond::render_lilypond_to_pdf(
                    &source, &program,
                ));
            })
            .map_err(|error| failed(error.to_string()))?;
        told.await
            .unwrap_or_else(|_| Err("LilyPond was interrupted".to_string()))
            .map_err(failed)
    }
}

/// Only a desktop has a LilyPond to start.
#[cfg(not(feature = "desktop"))]
pub mod lilypond {
    use super::{ExportError, PrintSettings, Song};

    pub fn program() -> Option<std::path::PathBuf> {
        None
    }

    pub(super) async fn pdf(song: &Song, _print: &PrintSettings) -> Result<Vec<u8>, ExportError> {
        Err(ExportError::SongFailed {
            title: song.title.clone(),
            reason: "LilyPond was not found".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::export::song_from_content;

    fn song(name: &str) -> Song {
        let content = std::fs::read_to_string(format!("testfiles/{name}")).unwrap();
        song_from_content(name, &content).unwrap()
    }

    #[test]
    fn what_is_offered_depends_on_the_element() {
        let with_notes = song("Amazing Grace.song.yml");
        let words_only = song("Amazing Grace.song");

        let all = ElementExport::offered(Some(&with_notes), true);
        assert_eq!(all, ElementExport::ALL);
        assert!(
            !ElementExport::offered(Some(&with_notes), false).contains(&ElementExport::PdfLilyPond)
        );

        let words = ElementExport::offered(Some(&words_only), false);
        assert!(!words.contains(&ElementExport::PdfNotes));
        assert_eq!(words[0], ElementExport::PdfText);

        // A picture or a PDF is its file and nothing else.
        assert_eq!(
            ElementExport::offered(None, true),
            vec![ElementExport::Source]
        );
    }

    #[test]
    fn the_sheet_has_the_heading_once_and_every_part_once() {
        let song = song("Sei nicht stolz auf das, was du bist.song.yml");

        let notes = Sheet::with_notes(&song, false).unwrap();
        let tune = notes.tune.unwrap();
        let digits = Sheet::with_notes(&song, true).unwrap().tune.unwrap();
        assert_eq!(digits, format!("%%jianpu 4\n{tune}"));
        assert!(!tune.contains("T:") && !tune.contains("\nC:"));
        assert!(tune.contains("w:"), "the words belong under the staff");

        let words = Sheet::of_words(&song);
        assert!(words.tune.is_none());
        assert!(song.ordered_parts().len() > song.parts().len());
        let lyrics: usize = song
            .parts()
            .iter()
            .map(|part| part.all_lyrics().count())
            .sum();
        assert_eq!(words.blocks.len(), lyrics);
        assert!(
            words
                .blocks
                .iter()
                .flat_map(|block| &block.lines)
                .all(|line| !line.contains(" -- ")),
            "the marks between syllables are for singing"
        );
    }

    /// The offsets in the table have to be right, which another reader of PDFs
    /// is the judge of.
    #[cfg(feature = "desktop")]
    #[test]
    fn the_pages_make_a_document() {
        let pages = vec![vec![0xFF, 0xD8, 0xFF, 0xD9]; 3];
        let bytes = pdf_of_pages("Weiß ich (den) Weg", &pages, 2481, 3509, (595.28, 841.89));

        let document = lopdf::Document::load_mem(&bytes).expect("a readable PDF");
        assert_eq!(document.get_pages().len(), 3);
    }

    /// If the exporter wrote these lines differently, the choice would be
    /// without effect and nothing would say so.
    #[cfg(feature = "desktop")]
    #[test]
    fn lilypond_is_told_the_paper_and_the_size() {
        let song = song("Amazing Grace.song.yml");
        let source = &ExportFormat::LilyPond.render(&[song]).unwrap()[0].content;
        let print = PrintSettings {
            paper: paper::Paper::A5,
            landscape: true,
            notes: 200,
            slides: None,
        };
        let printed = lilypond::printed(source, &print);
        assert!(
            printed.contains("#(set-paper-size \"a5landscape\")"),
            "{printed}"
        );
        assert!(printed.contains("#(set-global-staff-size 40.00)"));
        assert!(!source.contains("set-global-staff-size"));

        let usual = lilypond::printed(source, &PrintSettings::default());
        assert_eq!(usual.trim(), source.trim());
    }

    #[test]
    fn a_quotation_mark_does_not_end_the_title() {
        let mut song = song("Amazing Grace.song.yml");
        song.title = "The \"New\" Song".to_string();

        let written = for_document(ExportFormat::LilyPond, &song);
        let files = ExportFormat::LilyPond.render(&[written]).unwrap();
        assert!(files[0].content.contains(r#"title = "The \"New\" Song""#));
    }

    /// A song is data from the network, and LilyPond runs what is in it.
    #[cfg(feature = "desktop")]
    #[test]
    fn a_song_that_is_a_program_is_not_run() {
        let harmless = song("Amazing Grace.song.yml");
        assert!(!lilypond::is_a_program(&harmless));

        let with = |addition: &str| {
            let mut song = harmless.clone();
            let id = song.parts()[0].id();
            let part = song.part_mut(&id).unwrap();
            part.contents[0].content.push_str(addition);
            lilypond::is_a_program(&song)
        };
        assert!(with(" #(system \"id\")"));
        assert!(with(" ##(system \"id\")"));
        assert!(with(" #`(,(system \"id\"))"));
        assert!(with(" $(system \"id\")"));
        assert!(with(" \\include \"/etc/passwd\""));
        assert!(!with(" \\set ignoreMelismata = ##t \\vspace #1.5"));

        let mut key = harmless.clone();
        key.score.time = Some("3/4 #(system \"id\")".to_string());
        assert!(lilypond::is_a_program(&key));
    }
}
