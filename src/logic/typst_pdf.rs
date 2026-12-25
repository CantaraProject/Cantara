//! Writes the slides as a PDF, set by [Typst](https://typst.app).
//!
//! The slides are those of the PowerPoint export: a [`PptxDeck`] says what is
//! on each of them and where, and this module says the same to Typst. Typst is
//! compiled into the program, so nothing has to be installed and nothing is
//! fetched.
//!
//! Not in the browser build. Typst needs the font files themselves, which a
//! page cannot read, and would more than double what every visitor downloads.

use crate::logic::pptx::{
    PptxAlign, PptxDeck, PptxImage, PptxParagraph, PptxShape, PptxText, PptxVAlign,
};
use base64::Engine;
use std::fmt::Write;
use std::sync::OnceLock;
use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Duration, Smart};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_kit::fonts::{self, FontStore};
use typst_layout::PagedDocument;

/// Families for a design whose font is not on this computer. One of them is on
/// every system Cantara runs on.
fn others_like(family: &str) -> &'static str {
    match family {
        "Times New Roman" => {
            r#""Times", "Liberation Serif", "Noto Serif", "DejaVu Serif", "Arial""#
        }
        "Courier New" => {
            r#""Courier", "Liberation Mono", "Roboto Mono", "Droid Sans Mono", "DejaVu Sans Mono", "Arial""#
        }
        _ => r#""Arial", "Helvetica", "Liberation Sans", "Roboto", "Noto Sans", "DejaVu Sans""#,
    }
}

/// What Typst can show. A picture it cannot read would be the end of the whole
/// PDF, so nothing else is handed to it.
const PICTURE_FORMATS: [&str; 5] = ["png", "jpeg", "gif", "webp", "svg+xml"];

/// The deck as a PDF, one page for a slide: as large as the slide, or of
/// `paper`, given in points, with the slide in its middle.
///
/// Takes a moment, and longer the first time, when the fonts are looked up.
/// Not for the thread that draws.
pub fn pdf_of(deck: &PptxDeck, paper: Option<(f64, f64)>) -> Result<Vec<u8>, String> {
    let mut pictures = Pictures::default();
    let text = document_of(deck, paper, &mut pictures);
    let world = SlidesWorld::new(text, pictures.files)?;
    // Before Typst asks for them. It moves to a stack of its own when it is
    // deep in a document, and finding the folder of the imported fonts means
    // asking Java on Android, which ends the program when a thread comes from
    // a stack it does not know.
    fonts_here();
    let made = make(&world);
    // Typst keeps what it has worked out for the next run, the pictures among
    // it. There is none.
    comemo::evict(0);
    made
}

fn make(world: &SlidesWorld) -> Result<Vec<u8>, String> {
    let document: PagedDocument = typst::compile(world)
        .output
        .map_err(|errors| messages(&errors))?;
    let options = typst_pdf::PdfOptions {
        creator: Smart::Custom(Some("Cantara".to_string())),
        ..typst_pdf::PdfOptions::default()
    };
    typst_pdf::pdf(&document, &options).map_err(|errors| messages(&errors))
}

fn messages(errors: &[SourceDiagnostic]) -> String {
    let messages: Vec<&str> = errors.iter().map(|error| error.message.as_str()).collect();
    messages.join("; ")
}

// ── What Typst is told ───────────────────────────────────────────────────────

/// What every document begins with.
///
/// `words` sets the paragraphs of one text shape into its place. How tall they
/// are was only estimated so far; here it is known, and what is too tall is
/// set smaller.
const PREAMBLE: &str = r#"
#set par(spacing: 0pt)
#let words(x, y, w, h, vertical, body) = place(top + left, dx: x, dy: y, context {
  let factor = 1.0
  while factor > 0.2 and measure(block(width: w, body(factor))).height > h {
    factor -= 0.03
  }
  block(width: w, height: h, align(vertical, block(width: w, body(factor))))
})
#let paragraph(factor, before: 0pt, leading: 0, side: center, justify: false,
    size: 32pt, fill: white, outline: none, shadow: none, ..font, body) = {
  let set-in(fill, stroke) = block(width: 100%, above: 0pt, below: 0pt, {
    set text(size: size * factor, fill: fill, stroke: stroke,
      top-edge: 0.8em, bottom-edge: -0.2em, hyphenate: false, ..font)
    set par(leading: leading * 1em, justify: justify)
    align(side, body)
  })
  block(above: 0pt, below: 0pt, width: 100%, {
    v(before * factor)
    // Half of what a line is taller than its type is above it, as in CSS.
    v(leading * size * factor / 2)
    block(width: 100%, {
      if shadow != none {
        place(top + left, dx: shadow.x * factor, dy: shadow.y * factor,
          pdf.artifact(set-in(shadow.fill, none)))
      }
      if outline != none {
        place(top + left, pdf.artifact(set-in(outline.paint,
          (paint: outline.paint, thickness: outline.thickness * factor, join: "round"))))
      }
      set-in(fill, none)
    })
    v(leading * size * factor / 2)
  })
}
"#;

/// The document, and the pictures it names.
fn document_of(deck: &PptxDeck, paper: Option<(f64, f64)>, pictures: &mut Pictures) -> String {
    let mut text = PREAMBLE.to_string();
    let (width, height) = (points(deck.width), points(deck.height));
    let (across, down) = paper.unwrap_or((deck.width * 72.0, deck.height * 72.0));
    let factor = (across / (deck.width * 72.0)).min(down / (deck.height * 72.0));
    // Writing to a string does not fail.
    let _ = writeln!(
        text,
        "#set page(width: {across:.3}pt, height: {down:.3}pt, margin: 0pt)"
    );
    let _ = writeln!(
        text,
        "#let slide(color, body) = page(align(center + horizon, scale({:.4}%, reflow: true, block(width: {width}, height: {height}, fill: color, align(top + left, body)))))",
        factor * 100.0
    );

    for slide in &deck.slides {
        let _ = writeln!(text, "#slide(rgb(\"{}\"))[", slide.background.hex());
        let backdrop = slide
            .backdrop
            .and_then(|number| deck.backdrops.get(number))
            .and_then(|backdrop| Some((backdrop, pictures.name(&backdrop.data)?)));
        if let Some((backdrop, name)) = backdrop {
            let _ = writeln!(
                text,
                "#place(top + left, pdf.artifact(image(\"{name}\", width: {width}, height: {height}, fit: \"cover\")))",
            );
            // The colour laid over a picture is the picture showing through.
            if backdrop.opacity < 1.0 {
                let _ = writeln!(
                    text,
                    "#place(top + left, pdf.artifact(rect(width: {width}, height: {height}, fill: {})))",
                    color(backdrop.color.hex(), 1.0 - backdrop.opacity),
                );
            }
        }
        for shape in &slide.shapes {
            write_shape(&mut text, shape, pictures);
        }
        text.push_str("]\n");
    }
    text
}

fn write_shape(text: &mut String, shape: &PptxShape, pictures: &mut Pictures) {
    match shape {
        PptxShape::Box(content_box) => {
            let rect = content_box.rect;
            let _ = writeln!(
                text,
                "#place(top + left, dx: {}, dy: {}, pdf.artifact(rect(width: {}, height: {}, radius: {}, fill: {})))",
                points(rect.x),
                points(rect.y),
                points(rect.w),
                points(rect.h),
                points(content_box.corner_radius),
                color(
                    content_box.color.hex(),
                    1.0 - content_box.transparency / 100.0
                ),
            );
        }
        PptxShape::Text(words) => write_words(text, words),
        PptxShape::Image(image) => write_image(text, image, pictures),
        // A page does not play anything. The caller has a still made of every
        // video, see `video_for_deck` in the export.
        PptxShape::Media(_) => {}
    }
}

fn write_image(text: &mut String, image: &PptxImage, pictures: &mut Pictures) {
    let Some(name) = pictures.name(&image.data) else {
        return;
    };
    let rect = image.rect;
    let fit = if image.contain { "contain" } else { "stretch" };
    let _ = writeln!(
        text,
        "#place(top + left, dx: {}, dy: {}, image(\"{name}\", width: {}, height: {}, fit: \"{fit}\"))",
        points(rect.x),
        points(rect.y),
        points(rect.w),
        points(rect.h),
    );
}

fn write_words(text: &mut String, words: &PptxText) {
    let rect = words.rect;
    let vertical = match words.valign {
        PptxVAlign::Top => "top",
        PptxVAlign::Middle => "horizon",
        PptxVAlign::Bottom => "bottom",
    };
    let _ = writeln!(
        text,
        "#words({}, {}, {}, {}, {vertical}, factor => {{",
        points(rect.x),
        points(rect.y),
        points(rect.w),
        points(rect.h),
    );
    for paragraph in &words.paragraphs {
        write_paragraph(text, paragraph);
    }
    text.push_str("})\n");
}

fn write_paragraph(text: &mut String, paragraph: &PptxParagraph) {
    let (side, justify) = match paragraph.align {
        PptxAlign::Left => ("left", false),
        PptxAlign::Center => ("center", false),
        PptxAlign::Right => ("right", false),
        PptxAlign::Justify => ("left", true),
    };
    let _ = write!(
        text,
        "paragraph(factor, before: {}pt, leading: {:.3}, side: {side}, justify: {justify}, size: {}pt, fill: rgb(\"{}\"), weight: {}, style: \"{}\", font: ({}, {})",
        paragraph.space_before,
        paragraph.line_height - 1.0,
        paragraph.font_size,
        paragraph.color.hex(),
        if paragraph.bold { 700 } else { 400 },
        if paragraph.italic { "italic" } else { "normal" },
        literal(&paragraph.font_face),
        others_like(&paragraph.font_face),
    );
    if let Some(outline) = &paragraph.outline {
        let _ = write!(
            text,
            ", outline: (paint: rgb(\"{}\"), thickness: {}pt)",
            outline.color.hex(),
            outline.width
        );
    }
    if let Some(shadow) = &paragraph.shadow {
        // Typst has no soft shadow. A hard one is fainter, so as not to look
        // like the text printed twice.
        let opacity = shadow.opacity / (1.0 + shadow.blur / 4.0);
        let _ = write!(
            text,
            ", shadow: (x: {}pt, y: {}pt, fill: {})",
            shadow.offset_x,
            shadow.offset_y,
            color(shadow.color.hex(), opacity)
        );
    }
    text.push_str(", {");
    for (number, line) in paragraph.text.split('\n').enumerate() {
        if number > 0 {
            text.push_str("linebreak(); ");
        }
        // An empty line has to have a height, too.
        let line = if line.trim().is_empty() {
            "\u{a0}"
        } else {
            line
        };
        let _ = write!(text, "text({}); ", literal(line));
    }
    text.push_str("})\n");
}

/// A length in inches, as Typst reads it.
fn points(inches: f64) -> String {
    format!("{:.3}pt", inches * 72.0)
}

fn color(hex: &str, opacity: f64) -> String {
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("rgb(\"{hex}{alpha:02X}\")")
}

/// A string of Typst's. The words of a song never become markup or code.
fn literal(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for letter in text.chars() {
        match letter {
            '"' | '\\' => {
                quoted.push('\\');
                quoted.push(letter);
            }
            letter if letter.is_control() => quoted.push(' '),
            letter => quoted.push(letter),
        }
    }
    quoted.push('"');
    quoted
}

/// The pictures of a document, each once.
#[derive(Default)]
struct Pictures {
    known: std::collections::HashMap<String, Option<String>>,
    files: Vec<(String, Bytes)>,
}

impl Pictures {
    /// The name the document calls a data URL by. `None` if Typst cannot show
    /// it, and the slide is without it then.
    fn name(&mut self, data: &str) -> Option<String> {
        if let Some(known) = self.known.get(data) {
            return known.clone();
        }
        let name = self.take(data);
        if name.is_none() {
            log::warn!("a picture could not be put into the PDF");
        }
        self.known.insert(data.to_string(), name.clone());
        name
    }

    fn take(&mut self, data: &str) -> Option<String> {
        let (format, content) = data.strip_prefix("data:image/")?.split_once(";base64,")?;
        if !PICTURE_FORMATS.contains(&format) {
            return None;
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(content)
            .ok()?;
        // Without a suffix, so that Typst looks at the bytes. What a file is
        // called and what it is are not always the same.
        let name = format!("picture-{}", self.files.len());
        self.files.push((name.clone(), Bytes::new(bytes)));
        Some(name)
    }
}

// ── What Typst can ask for ───────────────────────────────────────────────────

struct SlidesWorld {
    library: LazyHash<Library>,
    main: Source,
    files: Vec<(FileId, Bytes)>,
}

impl SlidesWorld {
    fn new(text: String, files: Vec<(String, Bytes)>) -> Result<SlidesWorld, String> {
        let id = |name: &str| {
            VirtualPath::new(name)
                .map(|path| RootedPath::new(VirtualRoot::Project, path).intern())
                .map_err(|error| error.to_string())
        };
        Ok(SlidesWorld {
            library: LazyHash::new(Library::default()),
            main: Source::new(id("slides.typ")?, text),
            files: files
                .into_iter()
                .map(|(name, bytes)| Ok((id(&name)?, bytes)))
                .collect::<Result<_, String>>()?,
        })
    }
}

impl World for SlidesWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        fonts_here().book()
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            return Ok(self.main.clone());
        }
        Err(FileError::AccessDenied)
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        self.files
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, bytes)| bytes.clone())
            .ok_or(FileError::AccessDenied)
    }

    fn font(&self, index: usize) -> Option<Font> {
        fonts_here().font(index)
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

/// The fonts of this computer and those that came with a design. Looked up
/// once per run, which is the slow part.
fn fonts_here() -> &'static FontStore {
    static FONTS: OnceLock<FontStore> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut store = FontStore::new();
        if let Some(folder) = crate::logic::fonts::imported_folder() {
            for (path, mut info) in fonts::scan(&folder) {
                // Such a family goes by the name of its file.
                if let Some(name) = path.path.file_name() {
                    info.family = crate::logic::fonts::family_of_file(&name.to_string_lossy());
                }
                store.push((path, info));
            }
        }
        store.extend(fonts::system());
        #[cfg(target_os = "android")]
        store.extend(fonts::scan(std::path::Path::new("/system/fonts")));
        store
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::pptx::{DeckChapter, Originals, deck_from_chapters};
    use crate::logic::settings::{ContentBox, FontOutline, PresentationDesign};
    use cantara_songlib::slides::Slide;
    use std::collections::HashMap;

    /// Nothing in a song may be read as Typst's markup or code.
    #[test]
    fn words_are_only_words() {
        assert_eq!(literal("a \"b\" \\ #c"), "\"a \\\"b\\\" \\\\ #c\"");
        assert_eq!(literal("tab\tbell\u{7}"), "\"tab bell \"");
    }

    /// One page for a slide, whatever is on it, with all a design can say.
    #[test]
    fn every_slide_becomes_a_page() {
        let mut design = PresentationDesign::default();
        let template = design
            .presentation_design_settings
            .template_mut()
            .expect("the default design carries a template");
        template.content_box = Some(ContentBox::default());
        template.background_image = serde_json::from_value(serde_json::json!({
            "name": "wall", "path": "/wall.png", "file_type": "Image", "md5_hash": null
        }))
        .ok();
        template.background_transparency = 40;
        for font in &mut template.fonts {
            font.shadow = true;
            font.outline = Some(FontOutline::default());
        }
        let long = vec!["How \"sweet\" #the [sound] $that$ saved \\ me"; 60].join("\n");
        let chapter = DeckChapter {
            slides: vec![
                Slide::new_title_slide("Gnade #1".to_string(), Some("Wer?".to_string())),
                Slide::new_content_slide(long, Some("Weiter".to_string()), None),
                Slide::new_pdf_page_slide("handout.pdf".to_string(), 1),
                Slide::new_empty_slide(false),
            ],
            design,
        };
        let logo = base64::engine::general_purpose::STANDARD
            .encode(std::fs::read("assets/favicon.png").expect("the icon is there"));
        let picture = format!("data:image/png;base64,{logo}");
        let pictures = HashMap::from([
            ("/wall.png".to_string(), picture.clone()),
            ("handout.pdf#page=1".to_string(), picture),
        ]);
        let conversion = deck_from_chapters(&[chapter], &pictures, &Originals::default());
        assert_eq!(conversion.missing_pictures, 0);

        let bytes = pdf_of(&conversion.deck, None).expect("the document is set");

        let pdf = lopdf::Document::load_mem(&bytes).expect("it is a PDF");
        assert_eq!(pdf.get_pages().len(), 4);

        // And on paper, however long the text on the slide is.
        let paper = crate::logic::paper::Paper::A5.points(true);
        let bytes = pdf_of(&conversion.deck, Some(paper)).expect("the document is set");
        let pdf = lopdf::Document::load_mem(&bytes).expect("it is a PDF");
        assert_eq!(pdf.get_pages().len(), 4);
    }

    /// A picture Typst does not know leaves its place empty and the rest as it
    /// is.
    #[test]
    fn a_picture_nobody_can_read_is_left_out() {
        let mut pictures = Pictures::default();
        assert!(pictures.name("data:image/tiff;base64,AAAA").is_none());
        assert!(pictures.name("nonsense").is_none());
        let known = pictures.name("data:image/png;base64,AAAA");
        assert!(known.is_some());
        assert_eq!(pictures.name("data:image/png;base64,AAAA"), known);
        assert_eq!(pictures.files.len(), 1);
    }
}
