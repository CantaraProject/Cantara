//! A typed model of a PowerPoint deck, and the bridge to
//! [PptxGenJS](https://gitbrent.github.io/PptxGenJS/) that writes the file.
//!
//! # Why a wrapper
//!
//! Writing OOXML from Rust would mean re-implementing a large, fiddly format.
//! PptxGenJS already does it and runs in the same webview Cantara draws its
//! presentation in, so the file can be produced on the client with no server
//! and no extra native dependency.
//!
//! What is *not* delegated is the decision of what goes on a slide. That lives
//! here, in plain Rust data that can be unit-tested without a browser:
//!
//! ```text
//! Cantara slides + design  ──►  PptxDeck  ──►  JSON  ──►  PptxGenJS  ──►  .pptx
//!        (Rust)                  (Rust)                     (JS)
//! ```
//!
//! The JavaScript side is deliberately dumb: it walks the JSON and calls
//! PptxGenJS, without knowing anything about songs, slides or fonts. Every
//! decision worth testing is therefore testable here.
//!
//! # Units
//!
//! PptxGenJS positions everything in inches. A 16:9 deck is 13.333 × 7.5 in,
//! which is what [`PptxDeck::widescreen`] sets up. Font sizes are in points, as
//! in PowerPoint itself.

use serde::Serialize;

/// A colour as PptxGenJS wants it: six hex digits, no leading `#`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct PptxColor(String);

impl PptxColor {
    /// Build a colour from RGB components.
    pub fn rgb(red: u8, green: u8, blue: u8) -> PptxColor {
        PptxColor(format!("{red:02X}{green:02X}{blue:02X}"))
    }

    /// Parse a CSS colour of the form `#rgb`, `#rrggbb` or `rgb(r, g, b)`.
    ///
    /// Falls back to black for anything it cannot read, because a deck with an
    /// odd colour is still useful and a failed export is not.
    pub fn from_css(value: &str) -> PptxColor {
        let trimmed = value.trim();

        if let Some(hex) = trimmed.strip_prefix('#') {
            if hex.len() == 6
                && let Ok(parsed) = u32::from_str_radix(hex, 16)
            {
                return PptxColor::rgb((parsed >> 16) as u8, (parsed >> 8) as u8, parsed as u8);
            }
            if hex.len() == 3 {
                let expand = |c: char| c.to_digit(16).unwrap_or(0) as u8 * 17;
                let mut chars = hex.chars();
                if let (Some(r), Some(g), Some(b)) = (chars.next(), chars.next(), chars.next()) {
                    return PptxColor::rgb(expand(r), expand(g), expand(b));
                }
            }
        }

        if let Some(inner) = trimmed
            .strip_prefix("rgb(")
            .or_else(|| trimmed.strip_prefix("rgba("))
            .and_then(|rest| rest.strip_suffix(')'))
        {
            let parts: Vec<u8> = inner
                .split(',')
                .take(3)
                .filter_map(|part| part.trim().parse::<f32>().ok())
                .map(|value| value.clamp(0.0, 255.0) as u8)
                .collect();
            if parts.len() == 3 {
                return PptxColor::rgb(parts[0], parts[1], parts[2]);
            }
        }

        PptxColor::rgb(0, 0, 0)
    }

    /// The six hex digits, as PptxGenJS expects them.
    #[cfg_attr(
        target_arch = "wasm32",
        allow(
            dead_code,
            reason = "only the PDF export reads it; PptxGenJS gets it as JSON"
        )
    )]
    pub fn hex(&self) -> &str {
        &self.0
    }
}

/// Horizontal alignment of a text box.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PptxAlign {
    Left,
    Center,
    Right,
    Justify,
}

/// Vertical alignment inside a text box.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PptxVAlign {
    Top,
    Middle,
    Bottom,
}

/// A rectangle on a slide, in inches from the top left corner.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct PptxRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A block of text on a slide: paragraphs one below the other.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PptxText {
    pub paragraphs: Vec<PptxParagraph>,
    #[serde(flatten)]
    pub rect: PptxRect,
    pub valign: PptxVAlign,
}

/// Text of one font.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PptxParagraph {
    /// The text. Newlines are line breaks.
    pub text: String,
    /// Font size in points.
    pub font_size: f64,
    /// Font family. PowerPoint substitutes if the machine lacks it.
    pub font_face: String,
    pub color: PptxColor,
    /// Whether the run is bold. Taken from the design's weight — see
    /// [`FontRepresentation::is_bold`] — because PowerPoint has a switch where
    /// a stylesheet has a scale.
    pub bold: bool,
    /// Whether the run is slanted.
    pub italic: bool,
    pub align: PptxAlign,
    /// The height of a line as a multiple of the font size, as in CSS.
    pub line_height: f64,
    /// The distance to the paragraph above, in points.
    pub space_before: f64,
    pub outline: Option<PptxOutline>,
    pub shadow: Option<PptxShadow>,
}

/// A line around the letters.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PptxOutline {
    pub color: PptxColor,
    /// In points.
    pub width: f64,
}

/// The shadow of a text, its lengths in points.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PptxShadow {
    pub color: PptxColor,
    /// From 0 to 1.
    pub opacity: f64,
    pub offset_x: f64,
    pub offset_y: f64,
    pub blur: f64,
}

/// A picture on a slide, as a data URL.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PptxImage {
    /// `data:` URL holding the image.
    pub data: String,
    #[serde(flatten)]
    pub rect: PptxRect,
    /// Whether the picture keeps its proportions and is centred in the
    /// rectangle. Otherwise the rectangle already has them.
    pub contain: bool,
}

/// The picture a design puts behind its slides. It covers the slide.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PptxBackdrop {
    /// `data:` URL holding the image.
    pub data: String,
    /// What shows through it.
    pub color: PptxColor,
    /// How much of the picture is left, from 0 to 1.
    pub opacity: f64,
}

/// A video on a slide, as a data URL.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PptxMedia {
    /// `data:` URL holding the video.
    pub data: String,
    /// What it is, so PowerPoint knows which decoder to reach for.
    pub mime: String,
    #[serde(flatten)]
    pub rect: PptxRect,
}

/// The box a design puts behind the words.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PptxBox {
    #[serde(flatten)]
    pub rect: PptxRect,
    pub color: PptxColor,
    /// How much shows through it, in percent, which is how PowerPoint counts.
    pub transparency: f64,
    /// How round its corners are, in inches.
    pub corner_radius: f64,
}

/// Anything that can sit on a slide.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PptxShape {
    Box(PptxBox),
    Text(PptxText),
    /// A picture slide, a page of a PDF, and a staff.
    Image(PptxImage),
    /// A video, played by PowerPoint itself.
    Media(PptxMedia),
}

/// How big a video may be before it is left out of a deck.
///
/// A `.pptx` carries its video inside itself, and the way one gets there is as
/// base64 inside a JSON document handed to the browser — which makes a
/// hundred-megabyte film something like a hundred and forty megabytes of text
/// to build, hold and parse, twice over. Past this size the deck gets the
/// still frame instead and the export says so.
///
/// 64 MB is roughly a few minutes of ordinary service video, and comfortably
/// more than the clips these decks are usually made of.
///
/// Only where a video can reach a deck at all: the web build has no library on
/// disk to read one from.
#[cfg(not(target_arch = "wasm32"))]
pub const MAX_EMBEDDED_VIDEO_BYTES: u64 = 64 * 1024 * 1024;

/// Whether PowerPoint can play a video of this name at all.
///
/// It is a Microsoft player, not a browser: it reads MP4 and QuickTime and does
/// not read the open formats a web view is happiest with. A `.webm` embedded in
/// a deck is a rectangle with an error in it, so those are exported as their
/// still frame instead — which is what a deck of a video can honestly be
/// without the video.
#[cfg(not(target_arch = "wasm32"))]
pub fn powerpoint_can_play(file_name: &str) -> bool {
    let lower = file_name.to_lowercase();
    [".mp4", ".m4v", ".mov"]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
}

/// One slide.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PptxSlide {
    pub background: PptxColor,
    /// Which of [`PptxDeck::backdrops`] is behind it.
    pub backdrop: Option<usize>,
    pub shapes: Vec<PptxShape>,
}

impl PptxSlide {
    /// An empty slide on the given background.
    pub fn new(background: PptxColor) -> PptxSlide {
        PptxSlide {
            background,
            backdrop: None,
            shapes: Vec::new(),
        }
    }

    /// Add a shape and return the slide, for building in one expression.
    pub fn with(mut self, shape: PptxShape) -> PptxSlide {
        self.shapes.push(shape);
        self
    }
}

/// The height sizes of type are meant for, in inches.
const WIDESCREEN_HEIGHT: f64 = 7.5;

/// A whole deck, ready to be handed to PptxGenJS.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PptxDeck {
    /// Slide width in inches.
    pub width: f64,
    /// Slide height in inches.
    pub height: f64,
    /// Each once, however many slides it is behind: a photo carried by every
    /// slide of a service would make a file of hundreds of megabytes.
    pub backdrops: Vec<PptxBackdrop>,
    pub slides: Vec<PptxSlide>,
}

impl PptxDeck {
    /// A 16:9 deck, the shape PowerPoint has defaulted to since 2013 and the
    /// one a projector expects.
    pub fn widescreen() -> PptxDeck {
        PptxDeck {
            width: 13.333,
            height: WIDESCREEN_HEIGHT,
            backdrops: Vec::new(),
            slides: Vec::new(),
        }
    }

    pub fn push(&mut self, slide: PptxSlide) {
        self.slides.push(slide);
    }

    pub fn is_empty(&self) -> bool {
        self.slides.is_empty()
    }

    /// The deck as JSON for somebody to look at, without the pictures: they
    /// are megabytes of letters.
    pub fn to_readable_json(&self) -> String {
        let mut deck = self.clone();
        for backdrop in &mut deck.backdrops {
            backdrop.data = "…".to_string();
        }
        for shape in deck.slides.iter_mut().flat_map(|slide| &mut slide.shapes) {
            match shape {
                PptxShape::Image(image) => image.data = "…".to_string(),
                PptxShape::Media(media) => media.data = "…".to_string(),
                PptxShape::Box(_) | PptxShape::Text(_) => {}
            }
        }
        serde_json::to_string(&deck).unwrap_or_default()
    }

    /// The deck as the JSON the JavaScript side consumes.
    #[cfg(test)]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{\"slides\":[]}".to_string())
    }

    /// How large this deck is compared to the one sizes are meant for.
    fn scale(&self) -> f64 {
        self.height / WIDESCREEN_HEIGHT
    }
}

// ---------------------------------------------------------------------------
// Turning Cantara's slides into a deck
// ---------------------------------------------------------------------------

use cantara_songlib::slides::{Slide, SlideContent};

use crate::logic::settings::{
    ContentBox, CssSize, FontRepresentation, HorizontalAlign, PresentationDesign,
    PresentationDesignTemplate, VerticalAlign,
};

/// The slides of one element of the service, and the design it is shown in.
#[derive(Clone, PartialEq, Debug)]
pub struct DeckChapter {
    pub slides: Vec<Slide>,
    pub design: PresentationDesign,
}

/// Build a deck that looks as close to the running presentation as a file
/// allows.
///
/// Every element brings its own design, as it does in the presentation: the
/// background with its picture, the fonts with their sizes, colours, outlines
/// and shadows, the alignment, the padding and the distances. A staff is a
/// picture, which the caller draws; without it the slide keeps its words and
/// is counted in [`PptxConversion::skipped_notation`].
///
/// How much room words take is only known to whoever draws them. The layout
/// estimates it, and leaves the exact place to PowerPoint wherever it can.
pub fn deck_from_chapters(
    chapters: &[DeckChapter],
    pictures: &std::collections::HashMap<String, String>,
    originals: &Originals,
) -> PptxConversion {
    let mut deck = PptxDeck::widescreen();
    if let Some((width, height)) = originals.size {
        deck.width = width / EMU_PER_INCH;
        deck.height = height / EMU_PER_INCH;
    }
    let mut pictures = Pictures {
        there: pictures,
        wanted: Vec::new(),
    };
    let mut taken_over: Vec<OriginalSlide> = Vec::new();
    let mut skipped_notation = 0usize;
    let mut missing_pictures = 0usize;
    let mut skipped_videos = 0usize;

    for chapter in chapters {
        // A hand-written HTML design cannot be translated into shapes, so the
        // deck falls back to Cantara's defaults rather than failing. A monitor
        // design gives up its own template here: exporting one is an odd thing
        // to ask for, but the fonts and colours it answers with are the right
        // ones, and refusing would be worse than obliging.
        let template = chapter
            .design
            .presentation_design_settings
            .template()
            .cloned()
            .unwrap_or_default();
        let background = PptxColor::from_css(&template.get_background_color_as_hex_string());
        let backdrop = backdrop_of(&mut deck, &template, &background, &mut pictures);

        // What happens on a page of a presentation is several slides here and
        // one in a deck, where PowerPoint does it itself. The last of them is
        // the page with everything on it.
        for slide in one_for_each_page(&chapter.slides) {
            let mut pptx_slide = PptxSlide::new(background.clone());

            if let Some(place) = crate::logic::office::place_of(&slide.slide_content) {
                if originals.paths.contains(&place.path) {
                    taken_over.push(OriginalSlide {
                        at: deck.slides.len(),
                        path: place.path,
                        page: place.page,
                    });
                } else {
                    pptx_slide.backdrop = backdrop;
                    match pictures.get(&place.address()) {
                        Some(data) => {
                            let shape = crate::logic::office::deck(&place.path)
                                .map_or(1.0, |original| original.width / original.height);
                            pptx_slide = pptx_slide.with(fitted_picture(&deck, data, shape));
                        }
                        None => missing_pictures += 1,
                    }
                }
                deck.push(pptx_slide);
                continue;
            }
            pptx_slide.backdrop = backdrop;

            match &slide.slide_content {
                // A video reaches the deck the same way a picture does: as a
                // data URL the caller has prepared, looked up here by its
                // path. Which kind it is, is written on it — the caller decides
                // whether the deck gets the film or a still of it, because that
                // decision needs the file's size and PowerPoint's list of
                // formats, and neither is known here.
                SlideContent::Video(video) => match pictures.get(&video.video_path) {
                    Some(data) if data.starts_with("data:video/") => {
                        pptx_slide = pptx_slide.with(media_shape(&deck, data));
                    }
                    // A still of it: everything a deck can honestly show of a
                    // video it cannot play.
                    Some(data) => {
                        pptx_slide = pptx_slide.with(picture_shape(&deck, data));
                    }
                    // Nothing was prepared — the file could not be read, or it
                    // was too large to carry. Counted rather than passed over
                    // in silence, so the export can say what it left out.
                    None => {
                        skipped_videos += 1;
                        continue;
                    }
                },

                // A picture — and a PDF page is one — goes onto the slide as a
                // picture. The caller renders them first and passes them in;
                // getting a PDF page as an image means asking the viewer in the
                // page for it, which is asynchronous and has no place in a pure
                // translation.
                SlideContent::SimplePicture(_) | SlideContent::PdfPage(_) => {
                    match picture_key(&slide.slide_content).and_then(|key| pictures.get(&key)) {
                        Some(data) => pptx_slide = pptx_slide.with(picture_shape(&deck, data)),
                        // Nothing came back for it. The slide is still kept, so
                        // the deck has the same number of slides as the
                        // presentation and the moderator's notes still line up.
                        None => missing_pictures += 1,
                    }
                }

                words => {
                    let blocks = blocks_of(words, &deck, &template, &mut pictures);
                    skipped_notation += usize::from(blocks.staff_missing);
                    let alignment = match words {
                        SlideContent::Title(_) => title_font(&template).horizontal_alignment,
                        _ => template.get_default_font().horizontal_alignment,
                    };
                    pptx_slide = laid_out(pptx_slide, &deck, &template, blocks.blocks, alignment);
                }
            }

            // The meta line of a content slide goes in the bottom corner, as it
            // does on screen.
            if !matches!(slide.slide_content, SlideContent::Title(_))
                && let Some(meta) = meta_text_of_slide(&slide.slide_content)
            {
                pptx_slide = pptx_slide.with(meta_corner_shape(
                    &deck,
                    &meta,
                    &template.get_default_meta_font(),
                ));
            }

            deck.push(pptx_slide);
        }
    }

    PptxConversion {
        deck,
        skipped_notation,
        missing_pictures,
        skipped_videos,
        taken_over,
        pictures: pictures.wanted,
    }
}

/// The pictures the caller has, and a list of those that were asked for.
struct Pictures<'a> {
    there: &'a std::collections::HashMap<String, String>,
    wanted: Vec<String>,
}

impl<'a> Pictures<'a> {
    fn get(&mut self, key: &str) -> Option<&'a String> {
        if !self.wanted.iter().any(|wanted| wanted == key) {
            self.wanted.push(key.to_string());
        }
        self.there.get(key)
    }
}

/// The number of the picture behind the slides of this design, if it has one.
fn backdrop_of(
    deck: &mut PptxDeck,
    template: &PresentationDesignTemplate,
    background: &PptxColor,
    pictures: &mut Pictures,
) -> Option<usize> {
    let path = &template.background_image.as_ref()?.as_source().path;
    let backdrop = PptxBackdrop {
        data: pictures.get(&path.to_string_lossy())?.clone(),
        color: background.clone(),
        // In percent, as the presentation reads it.
        opacity: (1.0 - f64::from(template.background_transparency) / 100.0).clamp(0.0, 1.0),
    };
    if let Some(known) = deck.backdrops.iter().position(|known| *known == backdrop) {
        return Some(known);
    }
    deck.backdrops.push(backdrop);
    Some(deck.backdrops.len() - 1)
}

/// What the words and staves of a slide stand on: the padding of the design
/// taken off the slide.
fn content_area(deck: &PptxDeck, template: &PresentationDesignTemplate) -> PptxRect {
    // More than this leaves no room to put anything.
    let most = |inches: f64, of: f64| inches.clamp(0.0, of * 0.4);
    let inches = |size: &CssSize| match size {
        // Of the width on all four sides, as in CSS.
        CssSize::Percentage(value) => f64::from(*value) / 100.0 * deck.width,
        other => points_of(other) * deck.scale() / 72.0,
    };
    let padding = &template.padding;
    let (left, right) = (
        most(inches(&padding.left), deck.width),
        most(inches(&padding.right), deck.width),
    );
    let (top, bottom) = (
        most(inches(&padding.top), deck.height),
        most(inches(&padding.bottom), deck.height),
    );
    PptxRect {
        x: left,
        y: top,
        w: deck.width - left - right,
        h: deck.height - top - bottom,
    }
}

/// How far the words are from the edge of the box behind them, in inches.
fn box_padding(deck: &PptxDeck, content_box: &ContentBox) -> f64 {
    (content_box.padding.max(0.0) * PIXEL * deck.scale() / 72.0).min(deck.height * 0.2)
}

/// Something that takes up room on a slide, one below the other.
enum Block {
    Words(Vec<PptxParagraph>),
    /// A drawn staff, in inches, and the distance to what is above it.
    Staff {
        data: String,
        width: f64,
        height: f64,
        before: f64,
    },
}

struct Blocks {
    blocks: Vec<Block>,
    staff_missing: bool,
}

/// The words and staves of a slide, top to bottom.
fn blocks_of(
    content: &SlideContent,
    deck: &PptxDeck,
    template: &PresentationDesignTemplate,
    pictures: &mut Pictures,
) -> Blocks {
    let scale = deck.scale();
    let distance = points_of(&template.main_content_spoiler_content_padding) * scale;
    let main_font = template.get_default_font();
    let spoiler_font = template.get_default_spoiler_font();
    let below = |text: &str, font: &FontRepresentation, distance: f64| {
        let mut paragraph = paragraph(text, font, scale);
        paragraph.space_before = distance;
        paragraph
    };
    let words = |paragraphs: Vec<PptxParagraph>| Blocks {
        blocks: vec![Block::Words(paragraphs)],
        staff_missing: false,
    };

    match content {
        SlideContent::Title(title) => {
            let mut paragraphs = vec![paragraph(&title.title_text, &title_font(template), scale)];
            if let Some(meta) = non_empty(&title.meta_text) {
                paragraphs.push(below(&meta, &template.get_default_meta_font(), distance));
            }
            words(paragraphs)
        }
        SlideContent::SingleLanguageMainContent(main) => {
            let text = main.clone().main_text();
            if let Some(slide) = crate::logic::bible::slide_of(&text) {
                return words(bible_paragraphs(&slide, template, scale));
            }
            // A Markdown slide keeps its text, but not its headings and lists.
            let text = crate::logic::bible::words_of(&text);
            let mut paragraphs = vec![paragraph(&text, &main_font, scale)];
            if let Some(spoiler) = non_empty(&main.clone().spoiler_text()) {
                paragraphs.push(below(&spoiler, &spoiler_font, distance));
            }
            words(paragraphs)
        }
        SlideContent::MultiLanguageMainContent(multi) => {
            let mut paragraphs: Vec<PptxParagraph> = multi
                .main_text_list
                .iter()
                .map(|text| below(text, &main_font, distance))
                .collect();
            if !multi.spoiler_text_vector.is_empty() {
                let spoiler = multi.spoiler_text_vector.join("\n");
                paragraphs.push(below(&spoiler, &spoiler_font, distance));
            }
            words(paragraphs)
        }
        SlideContent::Complex(complex) => {
            // As in `presentation.css`: 0.6em between two rows and 1.5em more
            // above what comes next.
            let between = 0.6 * 12.0 * scale;
            let area = content_area(deck, template);
            let room = area.w
                - template
                    .content_box
                    .as_ref()
                    .map_or(0.0, |content_box| 2.0 * box_padding(deck, content_box));

            let staves: Vec<Option<Block>> = complex
                .rows
                .iter()
                .filter(|row| row.is_notation())
                .map(|row| staff_block(&row.content, room, between, deck, template, pictures))
                .collect();
            let staff_missing = staves.iter().any(Option::is_none);
            let mut staves = staves.into_iter().flatten();

            let mut blocks: Vec<Block> = Vec::new();
            for row in &complex.rows {
                if row.is_notation() {
                    if !staff_missing {
                        blocks.extend(staves.next());
                    }
                } else if staff_missing || !row.redundant {
                    // Words that are printed under the notes are not shown
                    // twice — unless there are no notes.
                    let language = match &row.kind {
                        cantara_songlib::slides::SlideRowKind::Lyrics { language } => {
                            language.as_deref()
                        }
                        cantara_songlib::slides::SlideRowKind::Notation { .. } => None,
                    };
                    let row = row.content.trim_end_matches('\n');
                    let font = template.font_for_row(language);
                    push_words(&mut blocks, below(row, &font, between));
                }
            }

            let spoiler: Vec<&str> = complex
                .spoiler
                .iter()
                .filter(|row| !row.is_notation())
                .map(|row| row.content.trim_end_matches('\n'))
                .collect();
            if !spoiler.is_empty() {
                push_words(
                    &mut blocks,
                    below(
                        &spoiler.join("\n"),
                        &spoiler_font,
                        between + 1.5 * 12.0 * scale,
                    ),
                );
            }
            Blocks {
                blocks,
                staff_missing,
            }
        }
        // An empty slide is part of the flow — it is what the audience sees
        // between songs — so it becomes an empty slide here too. The others
        // have no words.
        SlideContent::Empty(_)
        | SlideContent::SimplePicture(_)
        | SlideContent::PdfPage(_)
        | SlideContent::Video(_) => Blocks {
            blocks: Vec::new(),
            staff_missing: false,
        },
    }
}

/// The text of a slide with Bible verses. Columns are not kept: translations
/// stand below each other, each in its font.
fn bible_paragraphs(
    slide: &crate::logic::bible::BibleSlide,
    template: &PresentationDesignTemplate,
    scale: f64,
) -> Vec<PptxParagraph> {
    use crate::logic::bible::{fonts_of, heading_font};

    let gap = 0.8 * points_of(&template.get_default_font().font_size) * scale;
    let mut paragraphs = Vec::new();
    let mut add = |text: &str, font: &FontRepresentation, size: f64, space: f64| {
        if text.is_empty() {
            return;
        }
        let mut paragraph = paragraph(text, font, scale * size);
        if !paragraphs.is_empty() {
            paragraph.space_before = space;
        }
        paragraphs.push(paragraph);
    };
    add(&slide.heading, &heading_font(template), slide.scale, 0.0);
    let languages = slide.versions.iter().map(|v| v.language.as_str());
    let fonts = fonts_of(template, slide.layout, languages);
    for (version, font) in slide.versions.iter().zip(&fonts) {
        add(&version.plain(), font, slide.scale, gap);
        let meta_font = template.get_default_meta_font();
        add(&version.caption, &meta_font, 1.0, gap * 0.4);
    }
    paragraphs
}

fn push_words(blocks: &mut Vec<Block>, paragraph: PptxParagraph) {
    match blocks.last_mut() {
        Some(Block::Words(paragraphs)) => paragraphs.push(paragraph),
        _ => blocks.push(Block::Words(vec![paragraph])),
    }
}

/// A staff to be drawn as a picture, with all that decides how it looks. Its
/// JSON is the key of the picture.
#[derive(Clone, PartialEq, Debug, Serialize, serde::Deserialize)]
pub struct StaffDrawing {
    /// The tune, in ABC.
    pub staff: String,
    /// What abcjs is given for the words under the notes.
    pub vocal_font: String,
    pub scale: f64,
    /// The width in pixels of the presentation.
    pub width: f64,
    /// As six hex digits.
    pub color: String,
    /// The shadow as offsets and blur in pixels and a colour for CSS.
    pub shadow: Option<(f64, f64, f64, String)>,
}

impl StaffDrawing {
    pub fn of_key(key: &str) -> Option<StaffDrawing> {
        // Every other key is a path, and none begins like this.
        key.starts_with("{\"staff\"")
            .then(|| serde_json::from_str(key).ok())
            .flatten()
    }
}

/// The drawn staff, or `None` if the caller does not have it (yet).
fn staff_block(
    abc: &str,
    room: f64,
    before: f64,
    deck: &PptxDeck,
    template: &PresentationDesignTemplate,
    pictures: &mut Pictures,
) -> Option<Block> {
    use crate::components::presentation_components::{abcjs_vocal_font, with_staff_separation};

    let notation = &template.notation;
    let font = template.get_default_font();
    let pixels_per_inch = 72.0 / PIXEL / deck.scale();
    let mut width = room * pixels_per_inch * notation.width_percent.clamp(10.0, 100.0) / 100.0;
    if let Some(widest) = notation.widest_staff() {
        width = width.min(widest);
    }
    let shadow = font.shadow.then_some(font.shadow_style).map(|shadow| {
        let color = shadow.color;
        (
            shadow.offset_x,
            shadow.offset_y,
            shadow.blur,
            format!(
                "rgba({}, {}, {}, {})",
                color.r,
                color.g,
                color.b,
                f64::from(color.a) / 255.0
            ),
        )
    });
    let drawing = StaffDrawing {
        staff: with_staff_separation(abc, notation.staff_line_height),
        vocal_font: abcjs_vocal_font(&font, &notation.font_size, notation.usable_scale()),
        scale: notation.usable_scale(),
        width: width.round(),
        color: PptxColor::rgb(font.color.r, font.color.g, font.color.b).0,
        shadow,
    };
    let data = pictures.get(&serde_json::to_string(&drawing).ok()?)?;
    let (pixels, lines) = png_size(data)?;
    let width = width / pixels_per_inch;
    Some(Block::Staff {
        data: data.clone(),
        width,
        height: width * lines / pixels,
        before: before / 72.0,
    })
}

/// The width and height of a PNG in a data URL. Both are at the very start of
/// the file.
fn png_size(data: &str) -> Option<(f64, f64)> {
    use base64::Engine;

    let start = data.strip_prefix("data:image/png;base64,")?.get(..32)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(start)
        .ok()?;
    let number = |at: usize| {
        let bytes: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
        Some(f64::from(u32::from_be_bytes(bytes))).filter(|number| *number > 0.0)
    };
    Some((number(16)?, number(20)?))
}

/// Puts the blocks onto the slide, where the design wants them.
fn laid_out(
    mut slide: PptxSlide,
    deck: &PptxDeck,
    template: &PresentationDesignTemplate,
    mut blocks: Vec<Block>,
    alignment: HorizontalAlign,
) -> PptxSlide {
    if blocks.is_empty() {
        return slide;
    }
    let mut area = content_area(deck, template);
    let content_box = template.content_box.as_ref();
    let inset = content_box.map_or(0.0, |content_box| box_padding(deck, content_box));
    area.x += inset;
    area.y += inset;
    area.w -= 2.0 * inset;
    area.h -= 2.0 * inset;

    // What does not fit is made smaller until it does. Smaller type also wraps
    // less often, so the first guess is not the last.
    let height = |blocks: &[Block]| -> f64 {
        blocks
            .iter()
            .enumerate()
            .map(|(place, block)| block.height(area.w, place == 0))
            .sum()
    };
    for _ in 0..8 {
        let needed = height(&blocks);
        if needed <= area.h {
            break;
        }
        let factor = (area.h / needed).sqrt().min(0.98);
        blocks.iter_mut().for_each(|block| block.shrink(factor));
    }

    let needed = height(&blocks).min(area.h);
    let top = area.y
        + match template.vertical_alignment {
            VerticalAlign::Top => 0.0,
            VerticalAlign::Middle => (area.h - needed) / 2.0,
            VerticalAlign::Bottom => area.h - needed,
        };
    let left_of = |width: f64, alignment: HorizontalAlign| match alignment {
        HorizontalAlign::Centered => area.x + (area.w - width) / 2.0,
        HorizontalAlign::Right => area.x + area.w - width,
        _ => area.x,
    };

    if let Some(content_box) = content_box {
        let staff = blocks
            .iter()
            .any(|block| matches!(block, Block::Staff { .. }));
        let width = if content_box.full_width || staff {
            area.w
        } else {
            blocks
                .iter()
                .map(|block| block.width(area.w))
                .fold(0.0, f64::max)
        };
        slide = slide.with(PptxShape::Box(PptxBox {
            rect: PptxRect {
                x: left_of(width, alignment) - inset,
                y: top - inset,
                w: width + 2.0 * inset,
                h: needed + 2.0 * inset,
            },
            color: PptxColor::rgb(
                content_box.color.r,
                content_box.color.g,
                content_box.color.b,
            ),
            transparency: 100.0 - content_box.opacity_percent(),
            corner_radius: content_box.corner_radius.max(0.0) * PIXEL * deck.scale() / 72.0,
        }));
    } else if let [Block::Words(_)] = blocks.as_slice() {
        // Nothing has to line up with the words, so whoever draws them, and
        // knows how tall they are, places them.
        for block in blocks {
            if let Block::Words(paragraphs) = block {
                slide = slide.with(PptxShape::Text(PptxText {
                    paragraphs,
                    rect: area,
                    valign: match template.vertical_alignment {
                        VerticalAlign::Top => PptxVAlign::Top,
                        VerticalAlign::Middle => PptxVAlign::Middle,
                        VerticalAlign::Bottom => PptxVAlign::Bottom,
                    },
                }));
            }
        }
        return slide;
    }

    let mut y = top;
    let bottom = area.y + area.h;
    for (place, block) in blocks.into_iter().enumerate() {
        let before = if place == 0 { 0.0 } else { block.before() };
        let h = (block.height(area.w, true)).min((bottom - y - before).max(0.1));
        y += before;
        match block {
            Block::Words(mut paragraphs) => {
                if let Some(first) = paragraphs.first_mut() {
                    first.space_before = 0.0;
                }
                slide = slide.with(PptxShape::Text(PptxText {
                    paragraphs,
                    rect: PptxRect {
                        x: area.x,
                        y,
                        w: area.w,
                        h,
                    },
                    valign: PptxVAlign::Middle,
                }));
            }
            Block::Staff { data, width, .. } => {
                let place = match template.notation.horizontal_alignment {
                    HorizontalAlign::Left => HorizontalAlign::Left,
                    HorizontalAlign::Right => HorizontalAlign::Right,
                    _ => HorizontalAlign::Centered,
                };
                slide = slide.with(PptxShape::Image(PptxImage {
                    data,
                    rect: PptxRect {
                        x: left_of(width, place),
                        y,
                        w: width,
                        h,
                    },
                    contain: false,
                }));
            }
        }
        y += h;
    }
    slide
}

impl Block {
    /// The distance to the block above, in inches.
    fn before(&self) -> f64 {
        match self {
            Block::Words(paragraphs) => paragraphs
                .first()
                .map_or(0.0, |paragraph| paragraph.space_before / 72.0),
            Block::Staff { before, .. } => *before,
        }
    }

    /// How tall it is likely to be in a column of this width, in inches,
    /// including the distance to the block above unless it is the first.
    fn height(&self, width: f64, first: bool) -> f64 {
        let own = match self {
            Block::Words(paragraphs) => {
                let points: f64 = paragraphs
                    .iter()
                    .map(|paragraph| paragraph.space_before + paragraph.height(width * 72.0))
                    .sum();
                points / 72.0 - self.before()
            }
            Block::Staff { height, .. } => *height,
        };
        if first { own } else { own + self.before() }
    }

    /// How wide it is likely to be, in inches.
    fn width(&self, most: f64) -> f64 {
        match self {
            Block::Words(paragraphs) => {
                paragraphs
                    .iter()
                    .flat_map(|paragraph| {
                        paragraph
                            .text
                            .split('\n')
                            .map(|line| paragraph.width_of(line))
                    })
                    .fold(0.0, f64::max)
                    .min(most * 72.0)
                    / 72.0
            }
            Block::Staff { width, .. } => *width,
        }
    }

    fn shrink(&mut self, factor: f64) {
        match self {
            Block::Words(paragraphs) => {
                for paragraph in paragraphs {
                    paragraph.font_size *= factor;
                    paragraph.space_before *= factor;
                }
            }
            Block::Staff {
                width,
                height,
                before,
                ..
            } => {
                *width *= factor;
                *height *= factor;
                *before *= factor;
            }
        }
    }
}

impl PptxParagraph {
    /// How long a line of this font is likely to be, in points. Rather a
    /// little too long than too short, so that nothing overlaps.
    fn width_of(&self, line: &str) -> f64 {
        let ems: f64 = line
            .chars()
            .map(|letter| match letter {
                'i' | 'j' | 'l' | 'I' | '.' | ',' | ';' | ':' | '\'' | '!' | '|' | ' ' => 0.30,
                'f' | 't' | 'r' | '(' | ')' | '-' => 0.38,
                'm' | 'w' | 'M' | 'W' => 0.90,
                // Chinese, Japanese and Korean writing.
                '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{d7ff}' | '\u{f900}'..='\u{ffef}' => 1.0,
                letter if letter.is_uppercase() => 0.70,
                _ => 0.57,
            })
            .sum();
        ems * self.font_size * if self.bold { 1.07 } else { 1.0 }
    }

    /// How tall it is likely to be in a column of this width, in points.
    fn height(&self, width: f64) -> f64 {
        let lines: f64 = self
            .text
            .split('\n')
            .map(|line| (self.width_of(line) / width).ceil().max(1.0))
            .sum();
        lines * self.font_size * self.line_height
    }
}

/// A pixel of the presentation in points: a slide is 1280 of them wide.
const PIXEL: f64 = 0.75;

/// A text in the font of a design.
fn paragraph(text: &str, font: &FontRepresentation, scale: f64) -> PptxParagraph {
    let shadow = font.shadow_style;
    PptxParagraph {
        text: text.to_string(),
        font_size: font_size_in_points(&font.font_size) * scale,
        font_face: font_face(font),
        color: PptxColor::rgb(font.color.r, font.color.g, font.color.b),
        bold: font.is_bold(),
        italic: font.italic,
        align: match font.horizontal_alignment {
            HorizontalAlign::Left => PptxAlign::Left,
            HorizontalAlign::Right => PptxAlign::Right,
            HorizontalAlign::Centered => PptxAlign::Center,
            HorizontalAlign::Justify | HorizontalAlign::JustifyWithHyphenation => {
                PptxAlign::Justify
            }
        },
        line_height: if font.line_height.is_finite() {
            font.line_height.clamp(0.5, 4.0)
        } else {
            1.2
        },
        space_before: 0.0,
        outline: font.outline.map(|outline| PptxOutline {
            color: PptxColor::rgb(outline.color.r, outline.color.g, outline.color.b),
            width: outline.width.max(0.0) * PIXEL * scale,
        }),
        shadow: font.shadow.then(|| PptxShadow {
            color: PptxColor::rgb(shadow.color.r, shadow.color.g, shadow.color.b),
            opacity: f64::from(shadow.color.a) / 255.0,
            offset_x: shadow.offset_x * PIXEL * scale,
            offset_y: shadow.offset_y * PIXEL * scale,
            blur: shadow.blur.max(0.0) * PIXEL * scale,
        }),
    }
}

/// A length in points. An em is that of the page.
fn points_of(size: &CssSize) -> f64 {
    match size {
        CssSize::Px(value) => f64::from(*value) * PIXEL,
        CssSize::Pt(value) => f64::from(*value),
        CssSize::Em(value) => f64::from(*value) * 12.0,
        CssSize::Percentage(value) => f64::from(*value) / 100.0 * 12.0,
        CssSize::Null => 0.0,
    }
    .max(0.0)
}

const EMU_PER_INCH: f64 = 914_400.0;

/// The PowerPoint files of a service whose slides go into a deck as they are,
/// with their animations — see [`crate::logic::office::merge`].
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Originals {
    /// The size their slides have, in EMU, which becomes that of the deck.
    size: Option<(f64, f64)>,
    paths: std::collections::HashSet<String>,
}

impl Originals {
    /// Those among `slides` for which it is possible.
    ///
    /// All slides of a deck are of one size. The first file decides which, and
    /// the slides of one that has another are exported as pictures — as are
    /// those of an OpenDocument file, which is another format altogether.
    pub fn among<'a>(slides: impl IntoIterator<Item = &'a Slide>) -> Originals {
        use crate::logic::office::{Format, file, merge::size_if_insertable, place_of};

        let mut originals = Originals::default();
        let mut seen = std::collections::HashSet::new();
        for slide in slides {
            let Some(place) = place_of(&slide.slide_content) else {
                continue;
            };
            if !seen.insert(place.path.clone()) || Format::of(&place.path) != Some(Format::Ooxml) {
                continue;
            }
            let Some(size) = file(&place.path).and_then(|bytes| size_if_insertable(&bytes)) else {
                continue;
            };
            if *originals.size.get_or_insert(size) == size {
                originals.paths.insert(place.path);
            }
        }
        originals
    }
}

/// A slide of the deck that is an empty stand-in for one of a PowerPoint file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OriginalSlide {
    /// Which slide of the deck, counted from zero.
    pub at: usize,
    pub path: String,
    /// Which slide of the file, counted from one among those that are shown.
    pub page: usize,
}

/// The finished deck with the originals where their stand-ins were.
pub fn with_originals(deck: Vec<u8>, taken_over: &[OriginalSlide]) -> Result<Vec<u8>, String> {
    use crate::logic::office::{file, merge};
    use std::collections::BTreeMap;

    if taken_over.is_empty() {
        return Ok(deck);
    }
    let mut files: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    for slide in taken_over {
        if !files.contains_key(slide.path.as_str()) {
            let bytes = file(&slide.path).ok_or_else(|| slide.path.clone())?;
            files.insert(&slide.path, bytes);
        }
    }
    let inserts: Vec<merge::Insert> = files
        .iter()
        .map(|(path, bytes)| merge::Insert {
            from: bytes,
            slides: taken_over
                .iter()
                .filter(|slide| slide.path == *path)
                .map(|slide| (slide.at, slide.page))
                .collect(),
        })
        .collect();
    merge::merge(&deck, &inserts).map_err(|error| error.to_string())
}

/// The slides without the steps in between: the last one of every page.
fn one_for_each_page(slides: &[Slide]) -> impl Iterator<Item = &Slide> {
    crate::logic::office::pages_among(slides)
        .into_iter()
        .filter_map(|page| slides.get(page.end - 1))
}

/// What a slide's picture is called, if it has one.
///
/// The same string the caller renders and hands back in `pictures`: for a PDF
/// the document and the page, for anything else the path of the file.
pub fn picture_key(content: &SlideContent) -> Option<String> {
    match content {
        SlideContent::PdfPage(page) => Some(format!("{}#page={}", page.pdf_path, page.page_number)),
        SlideContent::SimplePicture(picture) => {
            Some(crate::logic::presentation::get_picture_path(picture))
        }
        // A video is prepared the same way, keyed by its path. What the caller
        // puts there — the film or a still of it — is its decision; see the
        // `SlideContent::Video` arm of [`deck_from_slides`].
        SlideContent::Video(video) => Some(video.video_path.clone()),
        _ => None,
    }
}

/// A picture filling the slide, keeping its proportions.
///
/// PowerPoint has no `object-fit`, so the rectangle is the whole slide and
/// whoever writes the file, and can measure the picture, fits it in.
fn picture_shape(deck: &PptxDeck, data: &str) -> PptxShape {
    PptxShape::Image(PptxImage {
        data: data.to_string(),
        rect: PptxRect {
            x: 0.0,
            y: 0.0,
            w: deck.width,
            h: deck.height,
        },
        contain: true,
    })
}

/// A video filling the slide.
fn media_shape(deck: &PptxDeck, data: &str) -> PptxShape {
    PptxShape::Media(PptxMedia {
        data: data.to_string(),
        // What is in front of the base64 in the data URL, which is what the
        // caller wrote there from the file's name.
        mime: data
            .strip_prefix("data:")
            .and_then(|rest| rest.split(';').next())
            .unwrap_or("video/mp4")
            .to_string(),
        rect: PptxRect {
            x: 0.0,
            y: 0.0,
            w: deck.width,
            h: deck.height,
        },
    })
}

/// A picture whose sides have this ratio, as large as the slide allows.
fn fitted_picture(deck: &PptxDeck, data: &str, shape: f64) -> PptxShape {
    let w = deck.width.min(deck.height * shape);
    let h = w / shape;
    PptxShape::Image(PptxImage {
        data: data.to_string(),
        rect: PptxRect {
            x: (deck.width - w) / 2.0,
            y: (deck.height - h) / 2.0,
            w,
            h,
        },
        contain: false,
    })
}

/// The result of converting a presentation.
#[derive(Clone, PartialEq, Debug)]
pub struct PptxConversion {
    pub deck: PptxDeck,
    /// How many slides had notation that could not be carried over.
    pub skipped_notation: usize,
    /// How many slides should have carried a picture and could not — a file
    /// that would not open, or a PDF page that would not render.
    pub missing_pictures: usize,
    /// How many video slides the deck could carry neither as a film nor as a
    /// still of one.
    ///
    /// A video is embedded when PowerPoint can play the format and the file is
    /// small enough to travel inside a `.pptx`, and exported as a frame of
    /// itself otherwise — see `video_for_deck` in the export. This counts what
    /// was left of that: a file that could not be read, or one from which no
    /// frame could be taken either.
    pub skipped_videos: usize,
    /// The slides that are put in as they are once the deck is written; see
    /// [`with_originals`].
    pub taken_over: Vec<OriginalSlide>,
    /// Every picture the deck shows, or would show if the caller had it, each
    /// named once. The caller renders them and asks for the deck again.
    pub pictures: Vec<String>,
}

/// The headline font as a title slide actually shows it.
///
/// The bold of a title slide lives beside the headline font rather than in it:
/// [`PresentationDesignTemplate::title_bold`] is a switch of its own, and the
/// on-screen title turns the weight up by it (see `TitleSlideComponent`).
/// Taking only the font here would export a design with the switch on in
/// regular type, so the deck and the screen would disagree about the one line
/// everybody reads first.
fn title_font(template: &PresentationDesignTemplate) -> FontRepresentation {
    let mut font = template.get_default_headline_font();
    if template.title_bold {
        font.weight = font.weight.max(crate::logic::settings::BOLD_WEIGHT);
    }
    font
}

/// The meta line, in the bottom right corner.
fn meta_corner_shape(deck: &PptxDeck, text: &str, font: &FontRepresentation) -> PptxShape {
    let mut paragraph = paragraph(text, font, deck.scale());
    paragraph.align = PptxAlign::Right;
    PptxShape::Text(PptxText {
        paragraphs: vec![paragraph],
        rect: PptxRect {
            x: deck.width * 0.5,
            y: deck.height - 0.7,
            w: deck.width * 0.5 - 0.4,
            h: 0.5,
        },
        valign: PptxVAlign::Bottom,
    })
}

/// The font family name, or a sensible default when the design leaves it open.
fn font_face(font: &FontRepresentation) -> String {
    use crate::logic::css::GenericFontFamily;

    let Some(family) = &font.font_family else {
        return "Arial".to_string();
    };
    match &family.family {
        Some(name) if !name.trim().is_empty() => name.clone(),
        // A kind of font rather than a font, which a file has no word for.
        _ => match family.genereric_family {
            GenericFontFamily::Serif => "Times New Roman",
            GenericFontFamily::Monospace => "Courier New",
            _ => "Arial",
        }
        .to_string(),
    }
}

/// A size in points, which is what PowerPoint measures type in.
fn font_size_in_points(size: &CssSize) -> f64 {
    let points = match size {
        CssSize::Px(value) => *value as f64 * 0.75,
        CssSize::Pt(value) => *value as f64,
        CssSize::Em(value) => *value as f64 * 12.0,
        CssSize::Percentage(value) => *value as f64 / 100.0 * 12.0,
        CssSize::Null => 0.0,
    };
    points.clamp(8.0, 200.0)
}

fn non_empty(value: &Option<String>) -> Option<String> {
    value
        .as_ref()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// The meta line of a slide. `SingleLanguageMainContentSlide` keeps the field
/// private, so it is read through serde — the same workaround the presentation
/// renderer uses.
fn meta_text_of_slide(content: &SlideContent) -> Option<String> {
    let text = match content {
        SlideContent::Title(title) => title.meta_text.clone(),
        SlideContent::MultiLanguageMainContent(multi) => multi.meta_text.clone(),
        SlideContent::Complex(complex) => complex.meta_text.clone(),
        SlideContent::SingleLanguageMainContent(_) => {
            serde_json::to_value(content).ok().and_then(|value| {
                value
                    .as_object()
                    .and_then(|map| map.values().next())
                    .and_then(|inner| inner.get("meta_text"))
                    .and_then(|meta| meta.as_str())
                    .map(String::from)
            })
        }
        _ => None,
    };
    text.filter(|text| !text.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use crate::logic::settings::SlideSettings;
    use cantara_songlib::slides::Slide;

    /// A deck of one element.
    fn deck_from_slides(
        slides: &[Slide],
        design: &PresentationDesign,
        pictures: &HashMap<String, String>,
        originals: &Originals,
    ) -> PptxConversion {
        let chapter = DeckChapter {
            slides: slides.to_vec(),
            design: design.clone(),
        };
        deck_from_chapters(&[chapter], pictures, originals)
    }

    fn pictures_needed(slides: &[Slide], originals: &Originals) -> Vec<String> {
        deck_from_slides(
            slides,
            &PresentationDesign::default(),
            &HashMap::new(),
            originals,
        )
        .pictures
    }

    fn slides_of(path: &str, settings: &SlideSettings) -> Vec<Slide> {
        let content = std::fs::read_to_string(path).unwrap();
        let file_name = std::path::Path::new(path)
            .file_name()
            .unwrap()
            .to_str()
            .unwrap();
        crate::logic::presentation::slides_from_song_content(
            &content,
            file_name,
            settings,
            "fallback",
            &[],
        )
        .unwrap()
    }

    /// The deck has to keep one PowerPoint slide per presentation slide, so
    /// the exported file runs the same way the presentation does.
    #[test]
    fn test_one_pptx_slide_per_presentation_slide() {
        let slides = slides_of(
            "testfiles/Amazing Grace.song.yml",
            &SlideSettings::default(),
        );
        let conversion = deck_from_slides(
            &slides,
            &PresentationDesign::default(),
            &HashMap::new(),
            &Originals::default(),
        );

        assert_eq!(conversion.deck.slides.len(), slides.len());
        assert_eq!(conversion.skipped_notation, 0);
    }

    /// The lyrics have to make it into a text shape, otherwise the deck is
    /// empty boxes.
    #[test]
    fn test_lyrics_reach_the_deck() {
        let slides = slides_of(
            "testfiles/Amazing Grace.song.yml",
            &SlideSettings::default(),
        );
        let conversion = deck_from_slides(
            &slides,
            &PresentationDesign::default(),
            &HashMap::new(),
            &Originals::default(),
        );
        let json = conversion.deck.to_json();

        assert!(json.contains("Amazing Grace"), "the title is missing");
        assert!(
            json.contains("Amazing grace, How sweet the sound"),
            "the lyrics are missing"
        );
    }

    /// Every shape has to sit inside the slide; PowerPoint would otherwise
    /// place it off the canvas.
    #[test]
    fn test_every_shape_is_inside_the_slide() {
        let slides = slides_of(
            "testfiles/Amazing Grace.song.yml",
            &SlideSettings::default(),
        );
        let mut template = PresentationDesignTemplate::default();
        template.content_box = Some(crate::logic::settings::ContentBox::default());
        let design = PresentationDesign {
            presentation_design_settings:
                crate::logic::settings::PresentationDesignSettings::Template(template),
            ..PresentationDesign::default()
        };
        let deck = deck_from_slides(&slides, &design, &HashMap::new(), &Originals::default()).deck;

        for (index, slide) in deck.slides.iter().enumerate() {
            for shape in &slide.shapes {
                let rect = match shape {
                    PptxShape::Box(content_box) => content_box.rect,
                    PptxShape::Text(text) => text.rect,
                    PptxShape::Image(image) => image.rect,
                    PptxShape::Media(media) => media.rect,
                };
                assert!(rect.x >= 0.0, "slide {index}: x {} < 0", rect.x);
                assert!(rect.y >= 0.0, "slide {index}: y {} < 0", rect.y);
                assert!(
                    rect.x + rect.w <= deck.width + 0.001,
                    "slide {index}: runs past the right edge"
                );
                assert!(
                    rect.y + rect.h <= deck.height + 0.001,
                    "slide {index}: runs past the bottom edge"
                );
            }
        }
    }

    /// The design's colours and fonts have to carry over.
    #[test]
    fn test_design_carries_over() {
        let slides = slides_of(
            "testfiles/Amazing Grace.song.yml",
            &SlideSettings::default(),
        );
        let deck = deck_from_slides(
            &slides,
            &PresentationDesign::default(),
            &HashMap::new(),
            &Originals::default(),
        )
        .deck;

        let first_text = deck
            .slides
            .iter()
            .flat_map(|slide| &slide.shapes)
            .find_map(|shape| match shape {
                PptxShape::Text(text) => text.paragraphs.first(),
                _ => None,
            })
            .expect("a text shape");

        // Cantara's default design is white type on black.
        assert_eq!(first_text.color.hex(), "FFFFFF");
        assert_eq!(deck.slides[0].background.hex(), "000000");
        assert!(first_text.font_size >= 8.0 && first_text.font_size <= 200.0);
        assert!(!first_text.font_face.is_empty());
        // The default design sets neither.
        assert!(!first_text.bold);
        assert!(!first_text.italic);
    }

    /// A design set in bold italic has to export as bold italic. Both used to
    /// be dropped on the way out: every run was written `bold: false` and
    /// there was no italic at all, so a deck exported from a heavy design came
    /// back in regular type.
    #[test]
    fn test_the_designs_type_style_survives_the_export() {
        let mut design = PresentationDesign::default();
        let template = design
            .presentation_design_settings
            .template_mut()
            .expect("the default design carries a template");
        for font in &mut template.fonts {
            font.set_bold(true);
            font.italic = true;
        }

        let slides = slides_of(
            "testfiles/Amazing Grace.song.yml",
            &SlideSettings::default(),
        );
        let deck = deck_from_slides(&slides, &design, &HashMap::new(), &Originals::default()).deck;

        let texts: Vec<&PptxParagraph> = deck
            .slides
            .iter()
            .flat_map(|slide| &slide.shapes)
            .filter_map(|shape| match shape {
                PptxShape::Text(text) => Some(&text.paragraphs),
                _ => None,
            })
            .flatten()
            .collect();

        assert!(!texts.is_empty(), "the deck has no text at all");
        for text in texts {
            assert!(text.bold, "{:?} came out in regular weight", text.text);
            assert!(text.italic, "{:?} came out upright", text.text);
        }
    }

    /// The title slide's bold is a switch beside the headline font, not a
    /// weight in it. It used to be read off the font alone on the way out, so
    /// a design with the switch on and a regular headline font exported a
    /// title in regular type while the screen showed it heavy.
    #[test]
    fn test_the_title_bold_switch_survives_the_export() {
        let mut design = PresentationDesign::default();
        let template = design
            .presentation_design_settings
            .template_mut()
            .expect("the default design carries a template");
        template.title_bold = true;
        for font in &mut template.fonts {
            font.set_bold(false);
        }

        let slides = vec![Slide::new_title_slide("Amazing Grace".to_string(), None)];
        let deck = deck_from_slides(&slides, &design, &HashMap::new(), &Originals::default()).deck;

        let PptxShape::Text(title) = &deck.slides[0].shapes[0] else {
            panic!("the title is a text shape");
        };
        let title = &title.paragraphs[0];
        assert_eq!(title.text, "Amazing Grace");
        assert!(
            title.bold,
            "the title slide's bold switch was dropped on the way out"
        );
    }

    #[test]
    fn test_the_box_of_a_design_lies_under_the_words() {
        let mut template = PresentationDesignTemplate::default();
        template.content_box = Some(crate::logic::settings::ContentBox::default());
        let design = PresentationDesign {
            presentation_design_settings:
                crate::logic::settings::PresentationDesignSettings::Template(template),
            ..PresentationDesign::default()
        };
        let slides = [
            Slide::new_content_slide("Words".to_string(), None, None),
            Slide::new_empty_slide(false),
        ];

        let deck = deck_from_slides(
            &slides,
            &design,
            &std::collections::HashMap::new(),
            &Originals::default(),
        )
        .deck;
        let shapes = &deck.slides[0].shapes;
        assert!(matches!(shapes[0], PptxShape::Box(_)));
        assert!(matches!(shapes[1], PptxShape::Text(_)));
        assert!(deck.slides[1].shapes.is_empty());
    }

    /// Without a drawing of the staff the slide keeps its words, and the caller
    /// is told how many staves are missing.
    #[test]
    fn test_notation_is_reported_and_lyrics_kept() {
        use cantara_songlib::slides::{LanguageConfiguration, SlideElement};

        let settings = SlideSettings {
            language: LanguageConfiguration::Complex(vec![
                SlideElement::Notation,
                SlideElement::Lyrics("en".to_string()),
            ]),
            title_slide: false,
            empty_last_slide: false,
            ..SlideSettings::default()
        };
        let slides = slides_of("testfiles/Amazing Grace.song.yml", &settings);
        let conversion = deck_from_slides(
            &slides,
            &PresentationDesign::default(),
            &HashMap::new(),
            &Originals::default(),
        );

        assert!(
            conversion.skipped_notation > 0,
            "the skipped staves were not reported"
        );
        assert!(
            conversion.deck.to_json().contains("Amazing grace"),
            "the lyrics were dropped along with the notation"
        );
        // And no staff leaked in as raw ABC.
        assert!(!conversion.deck.to_json().contains("X:1"));
    }

    fn notation_slides() -> Vec<Slide> {
        use cantara_songlib::slides::{LanguageConfiguration, SlideElement};

        let settings = SlideSettings {
            language: LanguageConfiguration::Complex(vec![
                SlideElement::Notation,
                SlideElement::Lyrics("en".to_string()),
            ]),
            title_slide: false,
            empty_last_slide: false,
            ..SlideSettings::default()
        };
        slides_of("testfiles/Amazing Grace.song.yml", &settings)
    }

    /// The beginning of a PNG of this size, which is all that is read of it.
    fn png(width: u32, height: u32) -> String {
        use base64::Engine;

        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0]);
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        format!("data:image/png;base64,{encoded}")
    }

    /// The staff of a slide goes into the deck as a picture in its own
    /// proportions, and the words that stand under its notes are not repeated.
    #[test]
    fn a_drawn_staff_reaches_the_deck() {
        let slides = notation_slides();
        let design = PresentationDesign::default();
        let wanted = pictures_needed(&slides, &Originals::default());
        assert!(!wanted.is_empty());
        let drawing = StaffDrawing::of_key(&wanted[0]).expect("a staff is asked for");
        assert!(drawing.staff.contains("X:1"));
        // The slide less the padding of 20 pixels on both sides.
        assert_eq!(drawing.width, 1240.0);

        let drawn = wanted
            .iter()
            .map(|key| (key.clone(), png(2480, 400)))
            .collect();
        let conversion = deck_from_slides(&slides, &design, &drawn, &Originals::default());

        assert_eq!(conversion.skipped_notation, 0);
        let staff = conversion.deck.slides[0]
            .shapes
            .iter()
            .find_map(|shape| match shape {
                PptxShape::Image(image) => Some(image.rect),
                _ => None,
            })
            .expect("the staff is on the slide");
        assert!((staff.w / staff.h - 6.2).abs() < 0.01, "{staff:?}");
        for slide in &conversion.deck.slides {
            let mut below = 0.0;
            for shape in &slide.shapes {
                let rect = match shape {
                    PptxShape::Text(text) if text.valign == PptxVAlign::Middle => text.rect,
                    PptxShape::Image(image) => image.rect,
                    _ => continue,
                };
                assert!(rect.y >= below - 1e-9, "one block lies on another");
                below = rect.y + rect.h;
            }
            assert!(below <= conversion.deck.height);
        }
    }

    /// An element with a design of its own keeps it, next to one that has
    /// none.
    #[test]
    fn every_element_is_exported_in_its_own_design() {
        let mut red = PresentationDesign::default();
        red.presentation_design_settings
            .template_mut()
            .expect("the default design carries a template")
            .background_color = rgb::RGB8::new(255, 0, 0);
        let slides = vec![Slide::new_content_slide("Words".to_string(), None, None)];
        let chapters = [PresentationDesign::default(), red].map(|design| DeckChapter {
            slides: slides.clone(),
            design,
        });

        let deck = deck_from_chapters(&chapters, &HashMap::new(), &Originals::default()).deck;

        assert_eq!(deck.slides[0].background.hex(), "000000");
        assert_eq!(deck.slides[1].background.hex(), "FF0000");
    }

    /// What a design says beyond the font: the picture behind the slides, the
    /// alignment both ways, the padding, the distance, outline and shadow.
    #[test]
    fn the_rest_of_the_design_survives_the_export() {
        use crate::logic::settings::{FontOutline, VerticalAlign};

        let mut design = PresentationDesign::default();
        let template = design
            .presentation_design_settings
            .template_mut()
            .expect("the default design carries a template");
        template.background_image = serde_json::from_value(serde_json::json!({
            "name": "wall", "path": "/pictures/wall.jpg", "file_type": "Image", "md5_hash": null
        }))
        .ok();
        assert!(template.background_image.is_some());
        template.background_transparency = 30;
        template.vertical_alignment = VerticalAlign::Bottom;
        template.padding.left = CssSize::Px(96.0);
        template.main_content_spoiler_content_padding = CssSize::Px(40.0);
        template.fonts[0].horizontal_alignment = HorizontalAlign::Left;
        template.fonts[0].line_height = 1.5;
        template.fonts[0].shadow = true;
        template.fonts[0].outline = Some(FontOutline::default());
        let slides = vec![
            Slide::new_content_slide("Now".to_string(), Some("Next".to_string()), None),
            Slide::new_content_slide("Then".to_string(), None, None),
        ];
        let pictures = HashMap::from([(
            "/pictures/wall.jpg".to_string(),
            "data:image/jpeg;base64,AAAA".to_string(),
        )]);

        let conversion = deck_from_slides(&slides, &design, &pictures, &Originals::default());
        let deck = conversion.deck;

        assert_eq!(conversion.pictures, ["/pictures/wall.jpg"]);
        assert_eq!(deck.backdrops.len(), 1, "carried once for all slides");
        assert!((deck.backdrops[0].opacity - 0.7).abs() < 1e-9);
        assert_eq!(deck.slides[1].backdrop, Some(0));
        let PptxShape::Text(text) = &deck.slides[0].shapes[0] else {
            panic!("the words are a text shape");
        };
        assert_eq!(text.valign, PptxVAlign::Bottom);
        assert_eq!(text.rect.x, 1.0);
        let [now, next] = text.paragraphs.as_slice() else {
            panic!("the words and what comes next");
        };
        assert_eq!(now.align, PptxAlign::Left);
        assert_eq!(now.line_height, 1.5);
        assert!(now.shadow.is_some() && now.outline.is_some());
        assert_eq!(next.space_before, 30.0);
    }

    /// More than a slide has room for is set smaller, not cut off.
    #[test]
    fn a_long_text_is_set_smaller() {
        let long = vec!["How sweet the sound that saved a wretch like me"; 40].join("\n");
        let slides = vec![Slide::new_content_slide(long, None, None)];
        let deck = deck_from_slides(
            &slides,
            &PresentationDesign::default(),
            &HashMap::new(),
            &Originals::default(),
        )
        .deck;
        let PptxShape::Text(text) = &deck.slides[0].shapes[0] else {
            panic!("the words are a text shape");
        };
        let paragraph = &text.paragraphs[0];
        assert!(paragraph.height(text.rect.w * 72.0) <= text.rect.h * 72.0 * 1.01);
    }

    #[test]
    fn test_colour_from_css() {
        assert_eq!(PptxColor::from_css("#ffffff").hex(), "FFFFFF");
        assert_eq!(PptxColor::from_css("#000000").hex(), "000000");
        assert_eq!(PptxColor::from_css("#F0A").hex(), "FF00AA");
        assert_eq!(PptxColor::from_css("rgb(255, 128, 0)").hex(), "FF8000");
        assert_eq!(
            PptxColor::from_css("rgba(255, 128, 0, 0.5)").hex(),
            "FF8000"
        );
        assert_eq!(PptxColor::from_css("  #12ab34  ").hex(), "12AB34");
    }

    /// An unreadable colour must not fail the export.
    #[test]
    fn test_unknown_colour_falls_back_to_black() {
        assert_eq!(PptxColor::from_css("chartreuse").hex(), "000000");
        assert_eq!(PptxColor::from_css("").hex(), "000000");
        assert_eq!(PptxColor::from_css("#12").hex(), "000000");
    }

    #[test]
    fn test_widescreen_is_16_by_9() {
        let deck = PptxDeck::widescreen();
        let ratio = deck.width / deck.height;
        assert!((ratio - 16.0 / 9.0).abs() < 0.01, "ratio was {ratio}");
    }

    /// The JSON is the contract with the JavaScript side, so its shape is
    /// pinned here.
    #[test]
    fn test_json_shape() {
        let mut deck = PptxDeck::widescreen();
        deck.push(
            PptxSlide::new(PptxColor::rgb(0, 0, 0)).with(PptxShape::Text(PptxText {
                paragraphs: vec![PptxParagraph {
                    text: "Amazing Grace".to_string(),
                    font_size: 40.0,
                    font_face: "Arial".to_string(),
                    color: PptxColor::rgb(255, 255, 255),
                    bold: true,
                    italic: false,
                    align: PptxAlign::Center,
                    line_height: 1.2,
                    space_before: 0.0,
                    outline: None,
                    shadow: None,
                }],
                rect: PptxRect {
                    x: 0.5,
                    y: 1.0,
                    w: 12.0,
                    h: 2.0,
                },
                valign: PptxVAlign::Middle,
            })),
        );

        let json: serde_json::Value = serde_json::from_str(&deck.to_json()).unwrap();

        assert_eq!(json["width"], 13.333);
        let shape = &json["slides"][0]["shapes"][0];
        assert_eq!(shape["kind"], "text");
        let paragraph = &shape["paragraphs"][0];
        assert_eq!(paragraph["text"], "Amazing Grace");
        // The rectangle is flattened, so PptxGenJS can take the fields directly.
        assert_eq!(shape["x"], 0.5);
        assert_eq!(shape["w"], 12.0);
        assert_eq!(paragraph["font_size"], 40.0);
        assert_eq!(paragraph["color"], "FFFFFF");
        assert_eq!(paragraph["align"], "center");
        assert_eq!(shape["valign"], "middle");
        assert_eq!(json["slides"][0]["background"], "000000");
    }

    #[test]
    fn test_empty_deck() {
        let deck = PptxDeck::widescreen();
        assert!(deck.is_empty());
        let json: serde_json::Value = serde_json::from_str(&deck.to_json()).unwrap();
        assert_eq!(json["slides"].as_array().unwrap().len(), 0);
    }

    /// A picture slide used to come out blank. It carries its picture now, and
    /// a page of a PDF is a picture like any other.
    #[test]
    fn a_picture_slide_carries_its_picture() {
        let slides = vec![Slide::new_pdf_page_slide("handout.pdf".to_string(), 2)];
        let mut pictures = HashMap::new();
        pictures.insert(
            "handout.pdf#page=2".to_string(),
            "data:image/png;base64,AAAA".to_string(),
        );

        let conversion = deck_from_slides(
            &slides,
            &PresentationDesign::default(),
            &pictures,
            &Originals::default(),
        );

        assert_eq!(conversion.missing_pictures, 0);
        let shapes = &conversion.deck.slides[0].shapes;
        let picture = shapes
            .iter()
            .find_map(|shape| match shape {
                PptxShape::Image(image) => Some(image),
                _ => None,
            })
            .expect("the slide carries its picture");
        assert_eq!(picture.data, "data:image/png;base64,AAAA");
        // The whole slide, so PowerPoint fits the page into it.
        assert_eq!(picture.rect.x, 0.0);
        assert_eq!(picture.rect.w, conversion.deck.width);
    }

    /// A picture that could not be rendered leaves the slide in place — the
    /// deck has to have as many slides as the presentation — and is counted, so
    /// the user is told rather than finding a blank slide later.
    #[test]
    fn a_picture_that_is_not_there_is_counted() {
        let slides = vec![Slide::new_pdf_page_slide("handout.pdf".to_string(), 2)];

        let conversion = deck_from_slides(
            &slides,
            &PresentationDesign::default(),
            &HashMap::new(),
            &Originals::default(),
        );

        assert_eq!(conversion.deck.slides.len(), 1, "the slide is still there");
        assert_eq!(conversion.missing_pictures, 1);
    }

    /// The caller has to know what to render, and a page shown twice is
    /// rendered once.
    #[test]
    fn the_pictures_a_deck_needs_are_named_once_each() {
        let slides = vec![
            Slide::new_pdf_page_slide("handout.pdf".to_string(), 1),
            Slide::new_content_slide("Amazing grace".to_string(), None, None),
            Slide::new_pdf_page_slide("handout.pdf".to_string(), 2),
            Slide::new_pdf_page_slide("handout.pdf".to_string(), 1),
        ];

        assert_eq!(
            pictures_needed(&slides, &Originals::default()),
            vec!["handout.pdf#page=1", "handout.pdf#page=2"]
        );
    }

    /// A slide made of text needs no picture.
    #[test]
    fn a_text_slide_needs_no_picture() {
        let slides = vec![
            Slide::new_content_slide("Amazing grace".to_string(), None, None),
            Slide::new_title_slide("Amazing Grace".to_string(), None),
        ];

        assert!(pictures_needed(&slides, &Originals::default()).is_empty());
    }

    /// PowerPoint is a Microsoft player, not a browser: it reads MP4 and
    /// QuickTime and does not read the formats a web view is happiest with.
    /// Embedding a `.webm` would put a rectangle with an error in it on the
    /// slide, which is worse than a still of the video.
    #[test]
    fn test_which_formats_powerpoint_can_play() {
        for playable in ["intro.mp4", "Intro.MP4", "clip.m4v", "scene.mov"] {
            assert!(powerpoint_can_play(playable), "{playable}");
        }
        for not in ["intro.webm", "intro.ogv", "intro.mkv", "intro.avi", "intro"] {
            assert!(!powerpoint_can_play(not), "{not}");
        }
    }

    /// A video the caller prepared as a film is played by the deck; one it
    /// prepared as a still is shown as a picture. Which of the two it is, is
    /// written on the data URL, so the two cannot be confused.
    #[test]
    fn test_a_video_becomes_a_film_or_a_still_depending_on_what_was_prepared() {
        use cantara_songlib::slides::Slide;
        use std::collections::HashMap;

        let design = PresentationDesign::default();
        let slides = vec![Slide::new_video_slide(
            "/library/intro.mp4".to_string(),
            true,
            false,
        )];

        // Prepared as a film.
        let mut prepared = HashMap::new();
        prepared.insert(
            "/library/intro.mp4".to_string(),
            "data:video/mp4;base64,AAAA".to_string(),
        );
        let conversion = deck_from_slides(&slides, &design, &prepared, &Originals::default());
        assert!(matches!(
            conversion.deck.slides[0].shapes[0],
            PptxShape::Media(_)
        ));
        assert_eq!(conversion.skipped_videos, 0);

        // Prepared as a still.
        let mut prepared = HashMap::new();
        prepared.insert(
            "/library/intro.mp4".to_string(),
            "data:image/png;base64,AAAA".to_string(),
        );
        let conversion = deck_from_slides(&slides, &design, &prepared, &Originals::default());
        assert!(matches!(
            conversion.deck.slides[0].shapes[0],
            PptxShape::Image(_)
        ));
    }

    /// Nothing prepared at all — the file could not be read, or was too large
    /// to carry. The deck is still written, and says what it left out.
    #[test]
    fn test_a_video_that_could_not_be_prepared_is_counted_not_dropped_silently() {
        use cantara_songlib::slides::Slide;
        use std::collections::HashMap;

        let slides = vec![Slide::new_video_slide(
            "/library/intro.mp4".to_string(),
            true,
            false,
        )];

        let conversion = deck_from_slides(
            &slides,
            &PresentationDesign::default(),
            &HashMap::new(),
            &Originals::default(),
        );

        assert_eq!(conversion.skipped_videos, 1);
        assert!(conversion.deck.is_empty(), "no slide was written for it");
    }

    /// The MIME type travels with the film so PowerPoint knows what it has.
    #[test]
    fn test_the_media_shape_carries_the_type_from_the_data_url() {
        let deck = PptxDeck::widescreen();

        match media_shape(&deck, "data:video/quicktime;base64,AAAA") {
            PptxShape::Media(media) => assert_eq!(media.mime, "video/quicktime"),
            other => panic!("expected media, got {other:?}"),
        }
    }

    /// The slides of a service with the pages of a presentation in it, step by
    /// step, as they are made for the wall.
    fn service_with(path: &str) -> Vec<Slide> {
        let deck = crate::logic::office::deck(path).expect("the fixture is readable");
        let mut slides = vec![Slide::new_empty_slide(false)];
        for (index, page) in deck.pages.iter().enumerate() {
            for step in 0..=page.last_step() {
                let place = crate::logic::office::Place {
                    path: path.to_string(),
                    page: index + 1,
                    step,
                };
                slides.push(Slide {
                    slide_content: SlideContent::SimplePicture(
                        serde_json::from_value(
                            serde_json::json!({ "picture_path": place.address() }),
                        )
                        .expect("a picture slide is its path"),
                    ),
                    linked_file: None,
                });
            }
        }
        slides.push(Slide::new_empty_slide(false));
        slides
    }

    /// A PowerPoint file goes into the deck as it is: one slide for a page,
    /// nothing drawn of it, and the deck in its size.
    #[test]
    fn the_slides_of_a_powerpoint_file_are_taken_over() {
        let slides = service_with("testfiles/Animated.pptx");
        assert!(slides.len() > 6, "the steps are slides of their own");
        let originals = Originals::among(&slides);
        assert!(pictures_needed(&slides, &originals).is_empty());

        let conversion = deck_from_slides(
            &slides,
            &PresentationDesign::default(),
            &HashMap::new(),
            &originals,
        );
        assert_eq!(conversion.deck.slides.len(), 6);
        assert_eq!(conversion.missing_pictures, 0);
        let places: Vec<(usize, usize)> = conversion
            .taken_over
            .iter()
            .map(|slide| (slide.at, slide.page))
            .collect();
        assert_eq!(places, [(1, 1), (2, 2), (3, 3), (4, 4)]);
        let original = crate::logic::office::deck("testfiles/Animated.pptx").expect("readable");
        assert!((conversion.deck.width * EMU_PER_INCH - original.width).abs() < 1.0);
        assert!((conversion.deck.height * EMU_PER_INCH - original.height).abs() < 1.0);
    }

    /// What cannot be taken over is a picture of the page with everything on
    /// it, in its own proportions.
    #[test]
    fn the_slides_of_an_opendocument_file_become_pictures() {
        let slides = service_with("testfiles/Animated.odp");
        let originals = Originals::among(&slides);
        let needed = pictures_needed(&slides, &originals);
        assert_eq!(needed.len(), 4, "{needed:?}");
        assert!(needed[1].ends_with("#page=2&step=3"), "{needed:?}");

        let pictures = needed
            .into_iter()
            .map(|key| (key, "data:image/png;base64,AA==".to_string()))
            .collect();
        let conversion = deck_from_slides(
            &slides,
            &PresentationDesign::default(),
            &pictures,
            &originals,
        );
        assert_eq!(conversion.deck.slides.len(), 6);
        assert!(conversion.taken_over.is_empty());
        assert_eq!(conversion.missing_pictures, 0);
        let PptxShape::Image(picture) = &conversion.deck.slides[1].shapes[0] else {
            panic!("a page is a picture");
        };
        let original = crate::logic::office::deck("testfiles/Animated.odp").expect("readable");
        let shape = picture.rect.w / picture.rect.h;
        assert!((shape - original.width / original.height).abs() < 1e-6);
    }
}
