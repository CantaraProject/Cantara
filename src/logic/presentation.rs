//! This module contains functions for creating presentations

use super::{
    settings::{PresentationDesign, Settings},
    sourcefiles::{SourceFile, SourceFileType},
    states::{
        RunningPresentation, RunningPresentationPosition, SelectedItemRepresentation, SlideChapter,
        ViewDivision,
    },
    stream_view::{ViewDefaults, map_slides, slides_nest, stream_slide_settings},
    timer::Timestamp,
    transposition::with_saved,
};

use crate::logic::language::StatedLanguages;
use crate::logic::settings::SlideSettings;
use crate::logic::song_options::SongOptions;
use crate::logic::staves;
use crate::logic::sung_parts;
use crate::logic::tag_mapping::TagMapping;
use cantara_songlib::exporter::slides::slides_from_song;
use cantara_songlib::importer::classic_song::slides_from_classic_song;
use cantara_songlib::slides::{
    SimplePictureSlide, SingleLanguageMainContentSlide, Slide, SlideContent,
};
use cantara_songlib::song::Song;
use dioxus::prelude::*;
use std::{error::Error, path::PathBuf, sync::Arc};
use uuid::Uuid;

/// Prefix marker used to identify slides containing rendered Markdown HTML
/// in the `main_text` field of a `SingleLanguageMainContentSlide`.
pub const MARKDOWN_HTML_PREFIX: &str = "<!--md-->";

/// The files a presentation opened in a tab of its own needs carried over.
///
/// In the browser build that tab is a fresh page with an empty VFS: whatever
/// it is to show from a file has to be handed to it, and this is the list of
/// what. The pictures, videos, PDFs and presentations of the slides, and the
/// background picture of every design the presentation is shown in — the
/// chapters' own and those a view was given. Without the background a design
/// that showed its picture in the editor's preview put nothing behind the text
/// on the wall.
///
/// Every path once, in the order first met.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn paths_for_presentation_tab(presentation: &[SlideChapter]) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    let mut add = |path: String| {
        if !path.is_empty() && !paths.contains(&path) {
            paths.push(path);
        }
    };

    for chapter in presentation {
        for slide in &chapter.slides {
            match slide.slide_content {
                SlideContent::SimplePicture(ref picture) => {
                    let path = get_picture_path(picture);
                    let base_path = path.split('#').next().unwrap_or(&path).to_string();
                    if base_path.to_lowercase().ends_with(".pdf") {
                        add(base_path);
                    } else if let Some(place) = crate::logic::office::Place::of(&path) {
                        add(place.path);
                    } else {
                        add(path);
                    }
                }
                SlideContent::Video(ref video) => add(video.video_path.clone()),
                _ => {}
            }
        }

        for picture in designs_of(chapter).filter_map(background_of) {
            add(picture.to_string_lossy().to_string());
        }
    }

    paths
}

/// Hands the files of [`paths_for_presentation_tab`] to the presentation tab,
/// as the addresses it fetches them from (see `fetch_synced_files`).
///
/// Addresses, because local storage holds five megabytes: a PDF with pictures
/// in it, put there whole, did not fit, and the wall stayed empty.
///
/// One function for the two moments they are handed over — when the
/// presentation is opened and whenever it is updated — so that a design's
/// background reaches the tab both times. The update used to hand over PDFs
/// only, and a chapter added in another design showed its plain colour.
#[cfg(target_arch = "wasm32")]
pub fn hand_files_to_presentation_tab(presentation: &[SlideChapter]) {
    use super::settings::RepositoryType;
    use super::{sync::SYNC_KEY_FILES, web_storage};
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        /// What was handed over last, which nobody asks for any more.
        static HANDED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    let mut made = Vec::new();
    let addresses: HashMap<String, String> = paths_for_presentation_tab(presentation)
        .into_iter()
        .filter_map(|path| {
            // A video is not in the VFS. It has an address already.
            let address = crate::logic::server::media_url(&path).or_else(|| {
                let address = RepositoryType::web_file_address(&path)?;
                made.push(address.clone());
                Some(address)
            })?;
            Some((path, address))
        })
        .collect();
    web_storage::write(SYNC_KEY_FILES, &addresses);
    for old in HANDED.with(|handed| handed.replace(made)) {
        let _ = web_sys::Url::revoke_object_url(&old);
    }
}

/// Extracts the picture path from a [SimplePictureSlide] using serde,
/// since the `picture_path` field is private in the external crate.
pub fn get_picture_path(picture_slide: &SimplePictureSlide) -> String {
    match serde_json::to_value(picture_slide) {
        Ok(v) => v
            .get("picture_path")
            .and_then(|p| p.as_str())
            .map(String::from)
            .unwrap_or_else(|| {
                log::warn!(
                    "get_picture_path: 'picture_path' field missing or not a string in SimplePictureSlide serialization"
                );
                String::new()
            }),
        Err(err) => {
            log::warn!(
                "get_picture_path: failed to serialize SimplePictureSlide: {err}"
            );
            String::new()
        }
    }
}

/// Returns the number of pages in a PDF stored in the web VFS (WASM only).
#[cfg(target_arch = "wasm32")]
fn get_pdf_page_count_from_bytes(bytes: &[u8]) -> Result<usize, Box<dyn Error>> {
    let doc = lopdf::Document::load_mem(bytes)?;
    Ok(doc.get_pages().len())
}

/// This song provides Amazing Grace as a default song which can be used for creating example presentations
const AMAZING_GRACE_SONG: &str = "#title: Amazing Grace
#author: John Newton

Amazing grace
how sweet the sound
that saved a wretch like me.
I once was lost
but now am found,
was blind, but now I see

It was grace that tought
my heart to fear,
and grace my fears relieved:
how precious did that
grace appear the hour
I first believed.

How sweet the name
of Jesus sounds
in a believer's ear.
It soothes his sorrows,
heals the wounds,
and drives away his fear.";

/// Creates slides from markdown content by splitting on `---` separators and
/// rendering each section to HTML using the `markdown` crate.
/// Each slide is stored as a [SingleLanguageMainContentSlide] with the rendered
/// HTML prefixed by [MARKDOWN_HTML_PREFIX] in the `main_text` field.
///
/// The separator is a line containing only `---` (with optional surrounding whitespace),
/// preceded and followed by a newline. Both Unix (`\n`) and Windows (`\r\n`) line endings
/// are supported.
pub fn slides_from_markdown(markdown_content: &str) -> Vec<Slide> {
    // Normalize line endings to \n, then split on lines that are exactly "---"
    let normalized = markdown_content.replace("\r\n", "\n");
    let sections: Vec<&str> = normalized.split("\n---\n").collect();
    let mut slides = Vec::new();

    for section in sections {
        let trimmed = section.trim();
        if trimmed.is_empty() {
            continue;
        }
        let html = markdown::to_html(trimmed);
        let prefixed = format!("{MARKDOWN_HTML_PREFIX}{html}");
        // Construct SingleLanguageMainContentSlide via serde since the fields are private
        if let Ok(slide_content) = serde_json::from_value::<SingleLanguageMainContentSlide>(
            serde_json::json!({"main_text": prefixed}),
        ) {
            slides.push(Slide {
                slide_content: SlideContent::SingleLanguageMainContent(slide_content),
                linked_file: None,
            });
        }
    }

    slides
}

/// Checks whether a slide's main text contains rendered Markdown HTML.
/// Returns the HTML content (without the prefix) if it does.
pub fn get_markdown_html(main_text: &str) -> Option<&str> {
    main_text.strip_prefix(MARKDOWN_HTML_PREFIX)
}

/// HTML as it may be put into a page: what Markdown can say, and nothing that
/// runs.
///
/// Rendered Markdown is safe by itself. But a slide's text says of itself that
/// it is rendered Markdown, by starting with [MARKDOWN_HTML_PREFIX], and a
/// slide's text also comes out of a song file somebody sent, or from whoever
/// controls a shared presentation. So it is cleaned where it is put into the
/// page, wherever it came from.
pub fn clean_html(html: &str) -> String {
    static CLEANER: std::sync::LazyLock<ammonia::Builder<'static>> =
        std::sync::LazyLock::new(|| {
            let mut cleaner = ammonia::Builder::default();
            cleaner
                .link_rel(None)
                // The language of a code block.
                .add_tag_attributes("code", ["class"]);
            cleaner
        });
    CLEANER.clean(html).to_string()
}

/// Renders Markdown source to HTML for reading it as a document.
///
/// Unlike [slides_from_markdown] nothing is split here: a `---` line is a
/// horizontal rule again, because a document is read as a whole and only a
/// presentation needs it cut into slides. Text that already carries the
/// [MARKDOWN_HTML_PREFIX] is only cleaned ([clean_html]), so a slide's stored HTML can be
/// shown without rendering it twice.
pub fn markdown_to_html(source: &str) -> String {
    match get_markdown_html(source) {
        Some(html) => clean_html(html),
        None => markdown::to_html(source),
    }
}

/// Converts HTML to plain text by stripping tags.
/// Block-level elements (p, h1-h6, li, br, div, tr) get newline separators.
pub fn html_to_plain_text(html: &str) -> String {
    let mut result = String::new();
    let mut in_tag = false;
    let mut tag_name = String::new();
    let mut collecting_tag_name = false;

    for ch in html.chars() {
        if ch == '<' {
            in_tag = true;
            collecting_tag_name = true;
            tag_name.clear();
        } else if ch == '>' {
            in_tag = false;
            collecting_tag_name = false;
            // Insert newline before block-level elements
            let lower = tag_name.to_lowercase();
            let block_tags = [
                "p", "/p", "h1", "h2", "h3", "h4", "h5", "h6", "/h1", "/h2", "/h3", "/h4", "/h5",
                "/h6", "br", "br/", "div", "/div", "li", "/li", "tr", "/tr",
            ];
            if block_tags.iter().any(|t| lower == *t)
                && !result.is_empty()
                && !result.ends_with('\n')
            {
                result.push('\n');
            }
        } else if in_tag {
            if collecting_tag_name {
                if ch.is_whitespace() || ch == '/' && !tag_name.is_empty() {
                    collecting_tag_name = false;
                } else {
                    tag_name.push(ch);
                }
            }
        } else {
            result.push(ch);
        }
    }

    // Decode common HTML entities (&amp; must be last to avoid
    // double-decoding sequences like &amp;lt; → &lt; → <)
    result
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .trim()
        .to_string()
}

/// Creates a presentation from a selected_item_representation and a presentation_design
/// Turn the contents of a song file into slides, choosing the importer from the
/// file name.
///
/// Both builds come through here. The song library can read a file by path and
/// would arrive at the same slides, but it hands back finished slides — and a
/// tag mapping has to reach the song while it is still a song. Reading the
/// bytes here also gives the web build, which has no path on disk, the same
/// converter as the desktop.
///
/// The format dispatch itself lives in [`crate::logic::export::song_from_content`]
/// so that the presentation and the export can never disagree about what a
/// `.ccli` or `.sng` file is. `content` is already text: a SongBeamer file's
/// encoding is worked out when it is read, by
/// [`crate::logic::sourcefiles::decode_source_text`].
///
/// Classic `.song` files keep their dedicated converter: that format encodes
/// the presentation order in the file itself, including the `---` spoiler
/// blocks, which cannot be recovered from a parsed `Song`.
/// The `tag_mappings` are the installation's reading rules — see
/// [`crate::logic::tag_mapping`]. They are applied to the parsed song on its
/// way to the slides and never to the file. A classic `.song` has no tags to
/// map, so they do not reach that branch.
///
/// With the slides comes what the song says about its languages, and the song
/// itself for the pages that show it as words or notes.
fn read_song(
    content: &str,
    file_name: &str,
    slide_settings: &SlideSettings,
    backup_title: &str,
    tag_mappings: &[TagMapping],
    options: &SongOptions,
) -> Result<ElementContent, Box<dyn Error>> {
    if file_name.to_lowercase().ends_with(".song") {
        // The slides do not need it read as a song, and a file that cannot be
        // read that way is shown whole.
        let song = crate::logic::export::song_from_content(file_name, content).ok();
        let shortened = song
            .as_ref()
            .map(|song| options.apply_to_classic_text(song, content));
        let content = shortened.as_deref().unwrap_or(content);
        let slides = slides_from_classic_song(
            content,
            &slide_settings.for_songlib(),
            backup_title.to_string(),
        );
        let song = song.map(|mut song| {
            options.apply_to_song(&mut song);
            Arc::new(options.as_sung(&song, slide_settings))
        });
        return Ok(ElementContent {
            sung_parts: song.as_ref().map_or_else(Vec::new, |song| {
                sung_parts::of_classic_slides(song, content, slide_settings, slides.len())
            }),
            slides,
            // This format has no place to state a language in.
            languages: StatedLanguages::default(),
            song,
        });
    }

    let song = crate::logic::export::song_from_content(file_name, content)
        .map_err(|error| format!("{error:?}"))?;
    let mut song = crate::logic::tag_mapping::apply(&song, tag_mappings);
    let slide_settings = options.apply_to_settings(&song, slide_settings);
    options.apply_to_song(&mut song);
    let mut slides = slides_from_song(&song, &slide_settings.for_songlib());
    let sung_parts = sung_parts::of_slides(&song, &slide_settings, slides.len());
    staves::give_each_its_language(&mut slides, &song, &sung_parts, slide_settings.show_chords);
    if slide_settings.jianpu {
        write_as_jianpu(&mut slides, &song);
    }
    Ok(ElementContent {
        sung_parts,
        slides,
        languages: StatedLanguages::of_song(&song),
        song: Some(Arc::new(options.as_sung(&song, &slide_settings))),
    })
}

/// Has the notes on the slides drawn as digits.
fn write_as_jianpu(slides: &mut [Slide], song: &Song) {
    let octave = crate::logic::jianpu::octave_of(song);
    for slide in slides {
        if let SlideContent::Complex(content) = &mut slide.slide_content {
            for row in content.rows.iter_mut().chain(&mut content.spoiler) {
                if row.is_notation() {
                    row.content = crate::logic::jianpu::marked(&row.content, octave);
                }
            }
        }
    }
}

/// What an element of the running order comes to once its file has been read.
#[derive(Default)]
struct ElementContent {
    slides: Vec<Slide>,
    languages: StatedLanguages,
    /// See [`SlideChapter::song`].
    song: Option<Arc<Song>>,
    /// See [`SlideChapter::sung_parts`].
    sung_parts: Vec<Option<usize>>,
}

fn create_presentation_slides(
    selected_item: &SelectedItemRepresentation,
    // What a passage of the Bible is divided by: as much as there is room for.
    design: &PresentationDesign,
    default_song_slide_settings: &SlideSettings,
    tag_mappings: &[TagMapping],
) -> Result<ElementContent, Box<dyn Error>> {
    let mut presentation: Vec<Slide> = vec![];
    let mut languages = StatedLanguages::default();
    let mut song = None;
    let mut parts_of_slides = Vec::new();

    let slide_settings = selected_item
        .slide_settings_option
        .clone()
        .unwrap_or(default_song_slide_settings.clone());

    if selected_item.source_file.file_type == SourceFileType::Song {
        // The song is read here rather than handed to the song library as a
        // path: the web build has no path to hand over, and the tag mappings
        // and the options have to reach the song while it is still a song.
        let content = crate::logic::sourcefiles::read_source_file(&selected_item.source_file)?;
        let read = read_song(
            &content,
            selected_item.source_file.file_name(),
            &slide_settings,
            &selected_item.source_file.name,
            tag_mappings,
            &selected_item.song_options,
        )?;
        presentation.extend(read.slides);
        languages = read.languages;
        song = read.song;
        parts_of_slides = read.sung_parts;
    }

    if selected_item.source_file.file_type == SourceFileType::Bible {
        // A whole translation is not an element; see [`crate::logic::bible`].
        let passage = selected_item
            .bible
            .as_ref()
            .ok_or("a Bible without a passage")?;
        presentation.extend(crate::logic::bible::slides(passage, design));
    }

    if selected_item.source_file.file_type == SourceFileType::Image {
        let path_str = selected_item
            .source_file
            .path
            .to_str()
            .unwrap_or("")
            .to_string();

        // Use serde to construct SimplePictureSlide since its field is private
        let picture_slide: SimplePictureSlide =
            serde_json::from_value(serde_json::json!({"picture_path": path_str}))?;

        presentation.push(Slide {
            slide_content: SlideContent::SimplePicture(picture_slide),
            linked_file: None,
        });
    }

    // A video is one slide however long it is. The service moves on when the
    // person leading it does, not when the file ends — which is also why a
    // video that is over does not advance anything by itself.
    if selected_item.source_file.file_type == SourceFileType::Video {
        let path_str = selected_item
            .source_file
            .path
            .to_str()
            .unwrap_or("")
            .to_string();

        presentation.push(Slide::new_video_slide(
            path_str,
            selected_item.video_settings.autostart,
            selected_item.video_settings.looping,
        ));
    }

    if selected_item.source_file.file_type == SourceFileType::Pdf {
        let path_str = selected_item
            .source_file
            .path
            .to_str()
            .unwrap_or("")
            .to_string();

        // Which pages the user asked for. A pattern that cannot be read is
        // every page — the field says so while it is being typed, and a
        // half-written one must not make the element disappear from the
        // presentation. See [`crate::logic::pdf_pages`].
        let wanted = crate::logic::pdf_pages::PageSelection::parse(&selected_item.pdf_pages)
            .unwrap_or_default();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let page_count = crate::logic::pdf::pages_of(&selected_item.source_file.path)?;
            for page in wanted.pages(page_count) {
                let page_path = format!("{path_str}#page={page}");
                let picture_slide: SimplePictureSlide =
                    serde_json::from_value(serde_json::json!({"picture_path": page_path}))?;
                presentation.push(Slide {
                    slide_content: SlideContent::SimplePicture(picture_slide),
                    linked_file: None,
                });
            }
        }

        #[cfg(target_arch = "wasm32")]
        {
            if let Some(pdf_bytes) =
                crate::logic::settings::RepositoryType::web_read_file(&path_str)
            {
                let page_count = get_pdf_page_count_from_bytes(&pdf_bytes)?;
                for page in wanted.pages(page_count as u32) {
                    let page_path = format!("{path_str}#page={page}");
                    let picture_slide: SimplePictureSlide =
                        serde_json::from_value(serde_json::json!({"picture_path": page_path}))?;
                    presentation.push(Slide {
                        slide_content: SlideContent::SimplePicture(picture_slide),
                        linked_file: None,
                    });
                }
            } else {
                log::warn!("Could not read PDF from web VFS: {path_str}");
            }
        }
    }

    // Every page is a slide, and so is everything that happens on it after the
    // page was turned to. See [`crate::logic::office`].
    if selected_item.source_file.file_type == SourceFileType::Presentation {
        let path = selected_item.source_file.path.to_string_lossy().to_string();
        let deck = crate::logic::office::deck(&path)
            .ok_or_else(|| format!("{path} holds no presentation that can be read"))?;
        let wanted = crate::logic::pdf_pages::PageSelection::parse(&selected_item.pdf_pages)
            .unwrap_or_default();
        for page in wanted.pages(deck.pages.len() as u32) {
            let page = page as usize;
            let Some(last_step) = deck.pages.get(page - 1).map(|page| page.last_step()) else {
                continue;
            };
            for step in 0..=last_step {
                let place = crate::logic::office::Place {
                    path: path.clone(),
                    page,
                    step,
                };
                let picture_slide: SimplePictureSlide =
                    serde_json::from_value(serde_json::json!({"picture_path": place.address()}))?;
                presentation.push(Slide {
                    slide_content: SlideContent::SimplePicture(picture_slide),
                    linked_file: None,
                });
            }
        }
    }

    if selected_item.source_file.file_type == SourceFileType::Markdown {
        // Check for inline markdown content first (spontaneous text)
        if let Some(ref inline_content) = selected_item.inline_markdown {
            let slides = slides_from_markdown(inline_content);
            presentation.extend(slides);
            return Ok(ElementContent {
                slides: presentation,
                languages,
                ..ElementContent::default()
            });
        }

        #[cfg(target_arch = "wasm32")]
        {
            let path_str = selected_item.source_file.path.to_str().unwrap_or("");
            if let Some(content_bytes) =
                crate::logic::settings::RepositoryType::web_read_file(path_str)
            {
                let content = String::from_utf8_lossy(&content_bytes);
                let slides = slides_from_markdown(&content);
                presentation.extend(slides);
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let content = std::fs::read_to_string(&selected_item.source_file.path)?;
            let slides = slides_from_markdown(&content);
            presentation.extend(slides);
        }
    }

    Ok(ElementContent {
        slides: presentation,
        languages,
        song,
        sung_parts: parts_of_slides,
    })
}

/// What the network stream is given for one element of the service: a design
/// of its own where it has one, a second division of the song where it has one,
/// and the map from the projection's slides to that division.
///
/// Nothing at all in the ordinary case. Where the stream is shown the same
/// design and the same division there is no second set to build, no second set
/// to keep in step, and no second reading of the file — the chapter says so by
/// leaving all three empty, and everything downstream falls back to the
/// projection's own slides.
fn view_division_of(
    selected_item: &SelectedItemRepresentation,
    view: &ViewDefaults,
    projection_design: &PresentationDesign,
    projection_slides: &[Slide],
    projection_settings: &SlideSettings,
    tag_mappings: &[TagMapping],
) -> (Option<PresentationDesign>, Option<Vec<Slide>>, Vec<usize>) {
    // A design that happens to be the projection's is not a difference, and
    // recording it as one would put a second preview in the presenter console
    // showing exactly what the first one shows.
    // The element's own choice for its second reading, then the view's. An
    // element names one pair for "what the phones get" rather than one per
    // view: per-view element overrides are the piece that is still to come.
    let design = selected_item
        .stream_design_option
        .clone()
        .or_else(|| view.design.clone())
        .filter(|design| design != projection_design);

    // A passage is divided by the room there is, which is another in a design
    // of another size.
    if let Some(passage) = &selected_item.bible {
        let divided = design.as_ref().and_then(|design| {
            crate::logic::bible::slides_of_view(passage, projection_design, design)
        });
        return match divided {
            Some((slides, map)) => (design, Some(slides), map),
            None => (design, None, Vec::new()),
        };
    }

    // Beyond that, only a song can be divided into slides two ways. A picture is one slide,
    // a document is its pages, a markdown text is its `---` sections — no slide
    // setting moves any of those, and reading the file a second time to be told
    // so again costs a PDF its page count on every rebuild of the running
    // order.
    if selected_item.source_file.file_type != SourceFileType::Song {
        return (design, None, Vec::new());
    }

    let wanted = selected_item
        .stream_slide_settings_option
        .clone()
        .or_else(|| view.slide_settings.clone());

    let Some(wanted) = wanted else {
        return (design, None, Vec::new());
    };

    // The line wrap is not the user's alone to choose — see
    // [`crate::logic::stream_view`] for why.
    let settings = stream_slide_settings(projection_settings, &wanted);

    // The verses sung are the same everywhere, or the views could not be kept
    // in step. The languages and the notes chosen for this song are chosen for
    // the projection: a view with slide settings of its own has said what it
    // shows, and that differs from the projection even where the settings are
    // the same.
    let options = &selected_item.song_options;
    let same_as_projection =
        |settings: &SlideSettings| settings == projection_settings && !options.changes_layout();
    if same_as_projection(&settings) {
        return (design, None, Vec::new());
    }
    let item_of_view = SelectedItemRepresentation {
        song_options: options.parts_only(),
        ..selected_item.clone()
    };

    // The wrap chosen above is the one to try. Whether it really cuts the
    // verses where the projection cuts them depends on how long each verse is —
    // see [`slides_nest`] — so the slides are built and then asked. Where they
    // straddle, the whole verse is the division that always holds, and it is
    // used rather than the wrap the arithmetic promised.
    let whole_verses = SlideSettings {
        max_lines: None,
        ..settings.clone()
    };
    let attempts = match settings.max_lines {
        None => vec![settings],
        Some(_) => vec![settings, whole_verses],
    };

    for attempt in attempts {
        // The fallback can land on the projection's own division, at which
        // point there is nothing left for a second set of slides to say.
        if same_as_projection(&attempt) {
            break;
        }
        match create_presentation_slides(&item_of_view, projection_design, &attempt, tag_mappings) {
            Ok(ElementContent { slides, .. }) if !slides.is_empty() => {
                let map = map_slides(projection_slides, &slides);
                if slides_nest(projection_slides, &slides) {
                    return (design, Some(slides), map);
                }
            }
            // A second reading that fails is not a reason to lose the
            // presentation, and neither is a wrap that does not line up.
            _ => break,
        }
    }

    // The phones fall back to the projection's slides, which is worse than what
    // was asked for and a great deal better than nothing at all.
    (design, None, Vec::new())
}

/// Whether a chapter is built with a view for the network stream.
///
/// The only thing that separates the three places a chapter is built. A
/// preview of one element, shown beside the settings that made it, has no
/// stream to serve: what the stream would do with the same element is
/// previewed in the presenter console, next to the slide it would differ from.
enum StreamView<'a> {
    Build(&'a [ViewDefaults]),
    Skip,
}

/// The design and the division an element is actually shown with: its own
/// where it names one, and the service's general choice where it does not.
///
/// One rule, in one place, because the panels in the presentation options
/// *describe* this rule to the user — see
/// [`crate::components::selection_components`] — and a description that has
/// drifted from what the program does is worse than none.
fn used_design_and_settings(
    selected_item: &SelectedItemRepresentation,
    default_presentation_design: &PresentationDesign,
    default_slide_settings: &SlideSettings,
) -> (PresentationDesign, SlideSettings) {
    (
        selected_item
            .presentation_design_option
            .clone()
            .unwrap_or_else(|| default_presentation_design.clone()),
        selected_item
            .slide_settings_option
            .clone()
            .unwrap_or_else(|| default_slide_settings.clone()),
    )
}

/// The chapter an element and its slides come to, once everything about it has
/// been decided.
///
/// Separate from [`chapter_for`] only so that a preview, which shows an
/// element that cannot be read as an element with no slides rather than
/// dropping it, does not have to write the chapter out a second time.
fn assemble_chapter(
    selected_item: &SelectedItemRepresentation,
    used_presentation_design: PresentationDesign,
    used_slide_settings: SlideSettings,
    content: ElementContent,
    tag_mappings: &[TagMapping],
    stream: StreamView<'_>,
) -> SlideChapter {
    let ElementContent {
        slides,
        languages,
        song,
        sung_parts,
    } = content;
    // One division per view that is shown something other than the projection.
    // A view that asked for nothing gets no entry at all, which is what keeps
    // the ordinary service free of second sets of slides.
    let mut view_slides: std::collections::HashMap<Uuid, ViewDivision> =
        std::collections::HashMap::new();
    if let StreamView::Build(views) = stream {
        for view in views {
            let (design, slides_of_view, map) = view_division_of(
                selected_item,
                view,
                &used_presentation_design,
                &slides,
                &used_slide_settings,
                tag_mappings,
            );
            if design.is_none() && slides_of_view.is_none() {
                continue;
            }
            view_slides.insert(
                view.id,
                ViewDivision {
                    design: design.map(PresentationDesign::without_unknown),
                    slides: slides_of_view.unwrap_or_default(),
                    map,
                },
            );
        }
    }

    SlideChapter {
        id: Uuid::new_v4(),
        languages: languages.of_slides(&slides),
        slides,
        song,
        sung_parts,
        source_file: selected_item.source_file.clone(),
        presentation_design_option: Some(used_presentation_design.without_unknown()),
        slide_settings_option: Some(SlideSettings {
            unknown: Default::default(),
            ..used_slide_settings
        }),
        view_slides,
        timer_settings_option: selected_item.timer_settings_option.clone(),
        transition_option: selected_item.transition_effect,
        inline_markdown: selected_item.inline_markdown.clone(),
    }
}

/// One element of the service, as a chapter of the presentation.
///
/// An element whose slides cannot be made is an error here and is left out of
/// the presentation by both callers that run one. A preview says the same
/// thing differently — see [`preview_chapter`].
fn chapter_for(
    selected_item: &SelectedItemRepresentation,
    default_presentation_design: &PresentationDesign,
    default_slide_settings: &SlideSettings,
    tag_mappings: &[TagMapping],
    stream: StreamView<'_>,
) -> Result<SlideChapter, Box<dyn Error>> {
    let (used_presentation_design, used_slide_settings) = used_design_and_settings(
        selected_item,
        default_presentation_design,
        default_slide_settings,
    );
    let content = create_presentation_slides(
        selected_item,
        &used_presentation_design,
        &used_slide_settings,
        tag_mappings,
    )?;

    Ok(assemble_chapter(
        selected_item,
        used_presentation_design,
        used_slide_settings,
        content,
        tag_mappings,
        stream,
    ))
}

/// The same chapter, for a preview of a single element.
///
/// An element that cannot be read keeps its place here and shows nothing,
/// rather than disappearing: the preview sits beside the settings for *this*
/// element, and an empty frame beside them is the honest answer to settings
/// that produce no slides.
fn preview_chapter(
    selected_item: &SelectedItemRepresentation,
    default_presentation_design: &PresentationDesign,
    default_slide_settings: &SlideSettings,
    tag_mappings: &[TagMapping],
) -> SlideChapter {
    let (used_presentation_design, used_slide_settings) = used_design_and_settings(
        selected_item,
        default_presentation_design,
        default_slide_settings,
    );
    let content = create_presentation_slides(
        selected_item,
        &used_presentation_design,
        &used_slide_settings,
        tag_mappings,
    )
    .unwrap_or_default();

    assemble_chapter(
        selected_item,
        used_presentation_design,
        used_slide_settings,
        content,
        tag_mappings,
        StreamView::Skip,
    )
}

/// The running order with what the settings keep filled in, wherever nothing
/// else was chosen for an element: the key a song is saved in, and the design
/// its kind of element is shown with.
///
/// For building slides from, not for keeping: written back, an element would
/// no longer follow the settings.
pub fn with_settings(
    items: &[SelectedItemRepresentation],
    settings: &Settings,
) -> Vec<SelectedItemRepresentation> {
    let mut items = with_saved(items, settings);
    for item in &mut items {
        if item.presentation_design_option.is_none() {
            item.presentation_design_option = settings.design_of_type(item.source_file.file_type);
        }
    }
    items
}

/// Everything a presentation is built from, detached from the signals it was
/// read from, so that it can be built on another thread.
#[derive(Clone, PartialEq)]
pub struct PresentationPlan {
    pub items: Vec<SelectedItemRepresentation>,
    pub design: PresentationDesign,
    pub slide_settings: SlideSettings,
    pub views: Vec<ViewDefaults>,
    pub tag_mappings: Vec<TagMapping>,
}

impl PresentationPlan {
    /// The selection as the settings have it shown — see [`with_settings`].
    pub fn of(items: &[SelectedItemRepresentation], settings: &Settings) -> Self {
        PresentationPlan {
            items: with_settings(items, settings),
            design: settings.default_presentation_design(),
            slide_settings: settings.default_song_slide_settings(),
            views: ViewDefaults::all(settings),
            tag_mappings: settings.tag_mappings.clone(),
        }
    }

    pub fn chapters(&self) -> Vec<SlideChapter> {
        build_chapters(
            &self.items,
            &self.design,
            &self.slide_settings,
            &self.views,
            &self.tag_mappings,
        )
    }

    /// `None` if there is nothing to show.
    pub fn build(&self) -> Option<RunningPresentation> {
        Some(self.chapters())
            .filter(|chapters| !chapters.is_empty())
            .map(RunningPresentation::new)
    }
}

/// The elements as chapters. Several are read at a time: most of the work is
/// waiting for files, and one large document should not hold up the rest.
fn build_chapters(
    selected_items: &[SelectedItemRepresentation],
    default_presentation_design: &PresentationDesign,
    default_slide_settings: &SlideSettings,
    view_defaults: &[ViewDefaults],
    tag_mappings: &[TagMapping],
) -> Vec<SlideChapter> {
    crate::logic::parallel::map_parallel(selected_items, |selected_item| {
        chapter_for(
            selected_item,
            default_presentation_design,
            default_slide_settings,
            tag_mappings,
            StreamView::Build(view_defaults),
        )
        .map_err(|error| {
            // Skipped, and the rest of the service is built around it. A
            // damaged handout must not cost the four songs on either side
            // of it — see the tests below.
            //
            // Said out loud, at least in the log. It used to be passed
            // over in silence, and silence is the worst of the available
            // behaviours: the element the operator put in the order is
            // simply not there on Sunday, with nothing anywhere to say
            // why, and the natural conclusion is that they forgot to add
            // it.
            //
            // A log line is not enough — this belongs in front of the
            // person building the order, at the moment they build it, and
            // that is still open. It is recorded as such in
            // `docs/specs/0004-testing-playwright.md`. What is fixed here
            // is that the information now exists somewhere.
            log::error!(
                "{} could not be read and is not in the presentation: {error}",
                selected_item.source_file.path.display()
            );
        })
        .ok()
    })
    .into_iter()
    .flatten()
    .collect()
}

/// Builds a [RunningPresentation] from the selected items without writing to
/// any signal.
pub fn build_presentation(
    selected_items: &[SelectedItemRepresentation],
    default_presentation_design: &PresentationDesign,
    default_slide_settings: &SlideSettings,
    view_defaults: &[ViewDefaults],
    tag_mappings: &[TagMapping],
) -> Option<RunningPresentation> {
    PresentationPlan {
        items: selected_items.to_vec(),
        design: default_presentation_design.clone(),
        slide_settings: default_slide_settings.clone(),
        views: view_defaults.to_vec(),
        tag_mappings: tag_mappings.to_vec(),
    }
    .build()
}

/// Reads the pictures the first slide needs before there is a window to wait
/// for them: a design's background is otherwise read and encoded while the
/// slide is being drawn, which for a photograph is a second in which nothing
/// else is.
#[cfg(not(target_arch = "wasm32"))]
pub fn read_pictures_ahead(presentation: &[SlideChapter]) {
    let mut pictures: Vec<PathBuf> = Vec::new();
    for design in presentation.iter().flat_map(designs_of) {
        if let Some(picture) = background_of(design)
            && !pictures.contains(&picture)
        {
            pictures.push(picture);
        }
    }
    crate::logic::parallel::map_parallel(&pictures, |picture| {
        crate::logic::images::image_data_url(picture);
    });
}

/// The designs a chapter is shown in: its own and those of the views.
fn designs_of(chapter: &SlideChapter) -> impl Iterator<Item = &PresentationDesign> {
    chapter.presentation_design_option.iter().chain(
        chapter
            .view_slides
            .values()
            .filter_map(|view| view.design.as_ref()),
    )
}

fn background_of(design: &PresentationDesign) -> Option<PathBuf> {
    let template = design.presentation_design_settings.template()?;
    Some(template.background_image.as_ref()?.as_source().path.clone())
}

/// Creates a preview presentation from a single selected item with its settings.
/// Falls back to defaults when the item has no custom design or slide settings.
pub fn create_single_item_presentation(
    selected_item: &SelectedItemRepresentation,
    default_presentation_design: &PresentationDesign,
    default_slide_settings: &SlideSettings,
    tag_mappings: &[TagMapping],
) -> RunningPresentation {
    let chapter = preview_chapter(
        selected_item,
        default_presentation_design,
        default_slide_settings,
        tag_mappings,
    );

    RunningPresentation::new(vec![chapter])
}

/// The slides of the example song, built with the given slide settings.
///
/// The same pipeline a real presentation uses, so an example shows the actual
/// slide types — title slide, content with spoiler, empty last slide — rather
/// than an approximation. Every preview of a design is built from these: the
/// cards in the list of designs and the design editor's live preview, which
/// used to carry a sample song of its own.
pub fn amazing_grace_slides(slide_settings: &SlideSettings) -> Vec<Slide> {
    slides_from_classic_song(
        AMAZING_GRACE_SONG,
        &slide_settings.for_songlib(),
        "Amazing Grace".to_string(),
    )
}

/// The element the example slides pretend to come from.
///
/// A chapter needs one, and a monitor design's preview needs a chapter because
/// its layouts show the slides *around* the current one. Nothing reads the
/// path — the slides are already built — but the name is shown by the slide
/// list, so it is the song's.
pub fn amazing_grace_source_file() -> SourceFile {
    SourceFile {
        name: "Amazing Grace (Example)".to_string(),
        path: PathBuf::new(),
        file_type: SourceFileType::Song,
        md5_hash: None,
        relative_path: None,
    }
}

/// Creates an example presentation with the song Amazing Grace and a given presentation design
pub fn create_amazing_grace_presentation(
    presentation_design: &PresentationDesign,
    slide_settings: &SlideSettings,
) -> RunningPresentation {
    let slide_chapter = SlideChapter::new(
        amazing_grace_slides(slide_settings),
        amazing_grace_source_file(),
        Some(presentation_design.clone()),
        Some(slide_settings.clone()),
    );

    RunningPresentation::new(vec![slide_chapter])
}

/// Updates a running presentation in-place by regenerating slide chapters
/// from the current selection, while preserving the viewing position.
///
/// Chapters are always fully regenerated from the selected items (so changes
/// to settings like style or max lines per slide take effect). The current
/// viewing position is restored by matching the old chapter's UUID to the
/// new chapter set. If the current chapter was removed, the position falls
/// back to the first chapter or `None` if no chapters remain.
/// The pure computation of [`update_presentation`]: takes in `new_chapters` and
/// works out the new position, preserving all other fields from `old_rp`
/// (black screen state, resolution, scroll position).
fn with_new_chapters(
    old_rp: RunningPresentation,
    mut new_chapters: Vec<SlideChapter>,
) -> RunningPresentation {
    // Remember current position for restoration
    let old_position = old_rp.position.clone();
    let old_chapter_id = old_position
        .as_ref()
        .and_then(|pos| old_rp.presentation.get(pos.chapter()).map(|ch| ch.id));
    let old_chapter_slide = old_position
        .as_ref()
        .map(|pos| pos.chapter_slide())
        .unwrap_or(0);

    // Generate new chapters from current selection.
    // Each chapter gets a fresh UUID — we do NOT reuse old UUIDs because the
    // user may have changed settings (style, max lines, etc.) and the slides
    // are fully regenerated. The old UUID is only used to find which new
    // chapter corresponds to the one the user was viewing.

    // Build a fingerprint → queue mapping for position tracking.
    //
    // The fingerprint is (source_file.path, source_file.md5_hash, inline_markdown).
    // Using all three fields correctly distinguishes items that share the same path
    // but have different content (e.g. two inline-text items, or a file whose hash
    // changed). For truly identical items (same fingerprint) we use FIFO order, which
    // is the best possible behaviour when the items are indistinguishable.
    //
    // This replaces the old Vec<(PathBuf, Uuid)> + linear-scan approach, which
    // matched only by path and could carry the wrong UUID to the wrong chapter
    // when the same path appeared more than once and the selection was reordered.
    type ChapterKey = (std::path::PathBuf, Option<String>, Option<String>);
    let mut old_key_ids: std::collections::HashMap<ChapterKey, std::collections::VecDeque<Uuid>> =
        std::collections::HashMap::new();
    for ch in &old_rp.presentation {
        let key: ChapterKey = (
            ch.source_file.path.clone(),
            ch.source_file.md5_hash.clone(),
            ch.inline_markdown.clone(),
        );
        old_key_ids.entry(key).or_default().push_back(ch.id);
    }

    for chapter in &mut new_chapters {
        // Carry the old UUID for this content fingerprint (FIFO within
        // identical fingerprints) so we can restore the viewing position.
        // Temporary: a fresh UUID is assigned once the position-restore step
        // below has found the chapter again.
        let key: ChapterKey = (
            chapter.source_file.path.clone(),
            chapter.source_file.md5_hash.clone(),
            chapter.inline_markdown.clone(),
        );
        if let Some(carried_id) = old_key_ids.get_mut(&key).and_then(|q| q.pop_front()) {
            chapter.id = carried_id;
        }
    }

    // Determine new position
    let new_position = if new_chapters.is_empty() {
        None
    } else if let Some(target_id) = old_chapter_id {
        // Try to find the old chapter in the new set by its carried UUID
        if let Some(new_ch_idx) = new_chapters.iter().position(|ch| ch.id == target_id) {
            let slide_count = new_chapters[new_ch_idx].slides.len();
            if slide_count == 0 {
                // Chapter exists but has no slides — fall back to first chapter
                RunningPresentationPosition::new(&new_chapters)
            } else {
                let clamped_slide = old_chapter_slide.min(slide_count - 1);
                // The running number the slide now has, worked out where every
                // other running number is — see [`crate::logic::states::slides_before`].
                let total = crate::logic::states::slides_before(
                    &new_chapters,
                    new_ch_idx,
                    crate::logic::states::Division::Projection,
                ) + clamped_slide;
                Some(RunningPresentationPosition::from_raw(
                    new_ch_idx,
                    clamped_slide,
                    total,
                ))
            }
        } else {
            // Current chapter was deleted; fall back to first chapter
            RunningPresentationPosition::new(&new_chapters)
        }
    } else {
        RunningPresentationPosition::new(&new_chapters)
    };

    // Whether the presentation is still in the chapter it was in, which is
    // what decides the chapter clock: a running order edited during a sermon
    // must not restart the sermon's timer, and one that moved the service to a
    // different element must.
    //
    // Read back off the result rather than tracked through the branches above,
    // so that the answer cannot drift from the position actually chosen. It
    // has to be asked before the UUIDs are replaced below — that is the last
    // moment the carried identity still means anything.
    let stayed_in_chapter = match (old_chapter_id, &new_position) {
        (Some(target_id), Some(position)) => new_chapters
            .get(position.chapter())
            .is_some_and(|chapter| chapter.id == target_id),
        _ => false,
    };

    // Now assign fresh UUIDs to all chapters so they don't carry stale old IDs
    for ch in &mut new_chapters {
        ch.id = Uuid::new_v4();
    }

    RunningPresentation {
        chapter_entered_at: match (stayed_in_chapter, &new_position) {
            // Same chapter, still running: the clock goes on.
            (true, _) => old_rp.chapter_entered_at,
            // A different chapter is now up, so it was entered just now.
            (false, Some(_)) => Some(Timestamp::now()),
            // Nothing is up, so nothing is being timed.
            (false, None) => None,
        },
        presentation: new_chapters,
        position: new_position,
        // Preserve fields that are unrelated to content regeneration
        is_black_screen: old_rp.is_black_screen,
        presentation_resolution: old_rp.presentation_resolution,
        markdown_scroll_position: old_rp.markdown_scroll_position,
        presentation_layout: old_rp.presentation_layout,
        // Rebuilding the slides is not a reason to stop a video that is
        // playing: the running order is updated while the service runs, and
        // the element that is up may well be untouched by the change.
        video: old_rp.video,
    }
}

/// Takes the chapters built from the current selection into the presentation
/// that is running.
///
/// They are built beforehand, which may take a while. The position is the one
/// the presentation has now, not the one it had when the building began.
pub fn update_presentation(
    chapters: Vec<SlideChapter>,
    running_presentations: &mut Signal<Vec<RunningPresentation>>,
) {
    // Must have a running presentation to update
    let Some(old_rp) = running_presentations.peek().first().cloned() else {
        return;
    };

    let updated = with_new_chapters(old_rp, chapters);

    // Update the running presentation in-place (preserves window state)
    if let Some(first) = running_presentations.write().first_mut() {
        first.presentation = updated.presentation;
        first.position = updated.position;
        // Which chapter is up may have changed, and with it when that chapter
        // was entered. `with_new_chapters` has already decided whether
        // the clock carries on or starts again — this only has to not throw
        // that answer away.
        first.chapter_entered_at = updated.chapter_entered_at;
        // Keep: is_black_screen, presentation_resolution, markdown_scroll_position
    }

    // On the web the presentation is in another tab, and it is the console
    // that tells it of a change. The console is not drawn while the selection
    // is, so the change is sent from here, as the newest state there is.
    #[cfg(target_arch = "wasm32")]
    {
        use super::sync::{SYNC_KEY_POSITION_FROM_CONSOLE, Side, SyncedState};
        use super::web_storage;
        use crate::components::presentation_components::newest_synced_state;

        if let Some(rp) = running_presentations.peek().first() {
            // The files go first: the synced tab fetches them when it
            // sees the new state, and a state that arrived before its
            // files was drawn without them.
            hand_files_to_presentation_tab(&rp.presentation);
            let state =
                SyncedState::after(newest_synced_state().as_ref(), Side::Console, rp.clone());
            web_storage::write(SYNC_KEY_POSITION_FROM_CONSOLE, &state);
        }
    }
}

/// The slides of [`read_song`] alone.
#[cfg(any(test, feature = "test-harness"))]
pub fn slides_from_song_content(
    content: &str,
    file_name: &str,
    slide_settings: &SlideSettings,
    backup_title: &str,
    tag_mappings: &[TagMapping],
) -> Result<Vec<Slide>, Box<dyn Error>> {
    read_song(
        content,
        file_name,
        slide_settings,
        backup_title,
        tag_mappings,
        &SongOptions::default(),
    )
    .map(|read| read.slides)
}

#[cfg(test)]
mod tests {
    use crate::logic::states::Division;
    /// The view these tests give a division of its own.
    ///
    /// A fixed identity, so a test can ask about the same view it built for.
    fn phones() -> Uuid {
        Uuid::from_u128(0x0000_0000_0000_0000_0000_0000_0000_0002)
    }

    use std::{path::PathBuf, str::FromStr};

    use crate::logic::{
        sourcefiles::{SourceFile, SourceFileType},
        states::SelectedItemRepresentation,
    };

    use super::*;

    /// An update as the program makes it: built, then taken in.
    fn apply_presentation_update(
        old_rp: RunningPresentation,
        items: &[SelectedItemRepresentation],
        design: &PresentationDesign,
        slide_settings: &SlideSettings,
        views: &[ViewDefaults],
        tag_mappings: &[TagMapping],
    ) -> RunningPresentation {
        with_new_chapters(
            old_rp,
            build_chapters(items, design, slide_settings, views, tag_mappings),
        )
    }

    use cantara_songlib::slides::LanguageConfiguration;

    /// The slides alone, which is what most of these tests are about.
    fn create_presentation_slides(
        selected_item: &SelectedItemRepresentation,
        slide_settings: &SlideSettings,
        tag_mappings: &[TagMapping],
    ) -> Result<Vec<Slide>, Box<dyn Error>> {
        super::create_presentation_slides(
            selected_item,
            &PresentationDesign::default(),
            slide_settings,
            tag_mappings,
        )
        .map(|content| content.slides)
    }

    // ── What a damaged file does to a service ──────────────────────────
    //
    // Stage 3 of `docs/specs/0004-testing-playwright.md`. A running order is
    // built from files the operator points at, and one of them can be
    // anything: a PDF that was cut off by a failed download, a note somebody
    // saved with the wrong extension, a file of nought bytes left by a program
    // that crashed while writing it. None of those is exotic. All of them are
    // in `fixtures/damaged/`.
    //
    // What matters is not that a damaged file is read — it cannot be — but
    // what its presence does to *the rest of the service*.

    /// Every damaged file in the folder, as (name, entry).
    fn damaged_elements() -> Vec<(String, SelectedItemRepresentation)> {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures")
            .join("damaged");

        let mut found: Vec<(String, SelectedItemRepresentation)> = std::fs::read_dir(&folder)
            .expect("the damaged fixtures are in the repository")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .map(|path| {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let item = SelectedItemRepresentation::new_with_sourcefile(SourceFile {
                    name: name.clone(),
                    path,
                    file_type: SourceFileType::Pdf,
                    md5_hash: None,
                    relative_path: None,
                });
                (name, item)
            })
            .collect();

        found.sort_by(|(a, _), (b, _)| a.cmp(b));
        assert!(
            !found.is_empty(),
            "there are no damaged fixtures to test with"
        );
        found
    }

    /// A song that reads, for the running order to be built around.
    fn a_song_that_works() -> SelectedItemRepresentation {
        SelectedItemRepresentation::new_with_sourcefile(SourceFile {
            name: "Amazing Grace".to_string(),
            path: PathBuf::from("testfiles/Amazing Grace.song"),
            file_type: SourceFileType::Song,
            md5_hash: None,
            relative_path: None,
        })
    }

    /// A damaged PDF does not stop the running order being built.
    ///
    /// **The property that matters during a service.** The reading is a PDF
    /// somebody downloaded this morning and it arrived truncated; the four
    /// songs around it are fine. If the whole order refuses to build, the
    /// service has nothing at all — which is a far worse Sunday than one
    /// missing handout.
    #[test]
    fn a_damaged_pdf_does_not_take_the_rest_of_the_service_with_it() {
        for (name, damaged) in damaged_elements() {
            let order = vec![a_song_that_works(), damaged, a_song_that_works()];

            let running = build_presentation(
                &order,
                &PresentationDesign::default(),
                &SlideSettings::default(),
                &[],
                &[],
            )
            .unwrap_or_else(|| panic!("{name} took the whole running order with it"));

            assert_eq!(
                running.presentation.len(),
                2,
                "{name}: the songs around the damaged file did not both survive"
            );
        }
    }

    /// A damaged PDF contributes no slides rather than an empty one.
    ///
    /// The alternative would be worse than leaving it out: a blank slide in
    /// the middle of a service looks exactly like a working element that has
    /// gone wrong, and the operator presses on past it wondering what happened.
    #[test]
    fn a_damaged_pdf_contributes_nothing_rather_than_a_blank_slide() {
        for (name, damaged) in damaged_elements() {
            let running = build_presentation(
                &[damaged],
                &PresentationDesign::default(),
                &SlideSettings::default(),
                &[],
                &[],
            );

            assert!(
                running.is_none(),
                "{name} produced a running order out of a file that cannot be read"
            );
        }
    }

    /// A file that is not there at all behaves the same way.
    ///
    /// A saved running order names files by path, and between saving it and
    /// opening it on Sunday a folder can be moved or a stick unplugged. The
    /// missing file is a damaged file as far as this is concerned, and it must
    /// not be a different code path — a service is not the place to find out
    /// that "unreadable" and "absent" were handled separately.
    #[test]
    fn a_file_that_is_no_longer_there_is_skipped_like_a_damaged_one() {
        let missing = SelectedItemRepresentation::new_with_sourcefile(SourceFile {
            name: "Gone".to_string(),
            path: PathBuf::from("/srv/no-such-folder/Gone.pdf"),
            file_type: SourceFileType::Pdf,
            md5_hash: None,
            relative_path: None,
        });

        let running = build_presentation(
            &[a_song_that_works(), missing],
            &PresentationDesign::default(),
            &SlideSettings::default(),
            &[],
            &[],
        )
        .expect("the song still builds");

        assert_eq!(running.presentation.len(), 1);
    }

    /// A damaged song file is skipped the same way a damaged PDF is.
    ///
    /// The same property one type over, because the two go down different
    /// branches of `create_presentation_slides` and only one of them was ever
    /// exercised by a test.
    #[test]
    fn a_damaged_song_file_is_skipped_too() {
        let broken = SelectedItemRepresentation::new_with_sourcefile(SourceFile {
            name: "Broken".to_string(),
            path: PathBuf::from("fixtures/damaged/NotReallyA.pdf"),
            file_type: SourceFileType::Song,
            md5_hash: None,
            relative_path: None,
        });

        let running = build_presentation(
            &[a_song_that_works(), broken],
            &PresentationDesign::default(),
            &SlideSettings::default(),
            &[],
            &[],
        )
        .expect("the song that reads still builds");

        // A `.pdf` read as a song goes to the importer chosen by its name,
        // which has none for that extension. What it must not do is take the
        // song with it.
        assert!(
            !running.presentation.is_empty(),
            "a file that is not a song took the running order with it"
        );
    }

    /// A SongBeamer file becomes slides, umlauts and all.
    ///
    /// The fixture is Windows-1252 without a byte order mark, the way older
    /// SongBeamer versions wrote it — the case a plain UTF-8 read refuses.
    #[test]
    fn a_songbeamer_song_is_presented() {
        let sng = SelectedItemRepresentation::new_with_sourcefile(SourceFile {
            name: "Grosser Gott wir loben dich".to_string(),
            path: PathBuf::from("testfiles/Grosser Gott wir loben dich.sng"),
            file_type: SourceFileType::Song,
            md5_hash: None,
            relative_path: None,
        });

        let slides = create_presentation_slides(&sng, &SlideSettings::default(), &[])
            .expect("a .sng file reads");

        let text = format!("{slides:?}");
        assert!(text.contains("Herr, wir preisen deine Stärke."), "{text}");
        assert!(text.contains("Cherubim und Serafim"), "{text}");
    }

    /// What tells the notes where a syllable belongs is nothing to be read, also
    /// where it stands in the middle of a word.
    #[test]
    fn no_slide_shows_a_lilypond_command() {
        let song = r"version: 0.1
title: Darum
parts:
  - type: stanza
    number: 1
    contents:
      - type: lyrics
        language: de
        content: |
          \set ignoreMelismata = ##t Da -- \unset ignoreMelismata rum sin -- gen
";
        let settings = SlideSettings::default();
        let slides = slides_from_song_content(song, "Darum.song.yml", &settings, "x", &[]).unwrap();
        let shown = serde_json::to_string(&slides).unwrap();

        assert!(shown.contains("Darum singen"), "{shown}");
        assert!(!shown.contains("ignoreMelismata"), "{shown}");
    }

    /// with `cargo test dump_complex_slide -- --nocapture --ignored`.
    #[test]
    #[ignore = "diagnostic output, not an assertion"]
    fn dump_complex_slide() {
        use cantara_songlib::slides::{
            LanguageConfiguration, ShowMetaInformation, SlideElement, SlideRowKind,
        };

        let content = std::fs::read_to_string("testfiles/Amazing Grace.song.yml").unwrap();
        let settings = SlideSettings {
            show_chords: true,
            chords_over_text: false,
            jianpu: false,
            title_slide: false,
            empty_last_slide: false,
            show_spoiler: true,
            max_lines: Some(2),
            meta_syntax: String::new(),
            show_meta_information: ShowMetaInformation::none(),
            language: LanguageConfiguration::Complex(vec![
                SlideElement::Notation,
                SlideElement::Lyrics("en".to_string()),
            ]),
            unknown: Default::default(),
        };

        let slides =
            slides_from_song_content(&content, "Amazing Grace.song.yml", &settings, "x", &[])
                .unwrap();

        for (index, slide) in slides.iter().enumerate() {
            if let SlideContent::Complex(complex) = &slide.slide_content {
                println!("--- slide {index} ({} lines)", complex.line_count);
                for row in &complex.rows {
                    match &row.kind {
                        SlideRowKind::Notation { syllables } => {
                            println!("  [notation, {syllables} syllables]");
                            for line in row.content.lines() {
                                println!("    {line}");
                            }
                        }
                        SlideRowKind::Lyrics { language } => println!(
                            "  [{}{}] {}",
                            language.clone().unwrap_or("-".into()),
                            if row.redundant { ", repeat" } else { "" },
                            row.content.replace('\n', " / ")
                        ),
                    }
                }
            }
        }
    }

    /// The point of the whole tag mapping: a template asking for a name this
    /// collection does not use still fills.
    ///
    /// `Amazing Grace.song.yml` records `author` and has no `composer`, so
    /// `{{composer}}` renders empty — until a mapping says the one may be read
    /// as the other.
    #[test]
    fn a_tag_mapping_fills_a_template_the_song_cannot() {
        use crate::logic::tag_mapping::TagMapping;
        use cantara_songlib::slides::ShowMetaInformation;

        let content = std::fs::read_to_string("testfiles/Amazing Grace.song.yml").unwrap();
        let settings = SlideSettings {
            meta_syntax: "{{composer}}".to_string(),
            show_meta_information: ShowMetaInformation::title_first_slide_last_slide(),
            ..SlideSettings::default()
        };

        let without =
            slides_from_song_content(&content, "Amazing Grace.song.yml", &settings, "x", &[])
                .unwrap();
        assert!(
            !serde_json::to_string(&without)
                .unwrap()
                .contains("John Newton"),
            "the song has no composer, so nothing should have been rendered"
        );

        let with = slides_from_song_content(
            &content,
            "Amazing Grace.song.yml",
            &settings,
            "x",
            &[TagMapping::new("author", "composer")],
        )
        .unwrap();
        assert!(
            serde_json::to_string(&with)
                .unwrap()
                .contains("John Newton"),
            "the mapping did not reach the slides"
        );

        // And the file it was read from says what it always said.
        assert_eq!(
            content,
            std::fs::read_to_string("testfiles/Amazing Grace.song.yml").unwrap()
        );
    }

    /// The meta information template configured in the slide settings has to
    /// reach the finished slides — it was never rendered before, and the
    /// settings were never persisted either.
    #[test]
    fn test_meta_information_reaches_the_slides() {
        use cantara_songlib::slides::ShowMetaInformation;

        let content = std::fs::read_to_string("testfiles/Amazing Grace.song.yml").unwrap();
        let settings = SlideSettings {
            show_chords: true,
            chords_over_text: false,
            jianpu: false,
            title_slide: true,
            empty_last_slide: false,
            show_spoiler: false,
            max_lines: None,
            meta_syntax: "{{title}} ({{author}})".to_string(),
            show_meta_information: ShowMetaInformation::title_first_slide_last_slide(),
            language: LanguageConfiguration::SingleLanguage(None),
            unknown: Default::default(),
        };

        let slides =
            slides_from_song_content(&content, "Amazing Grace.song.yml", &settings, "x", &[])
                .unwrap();

        let carrying = slides.iter().filter(|slide| slide.has_meta_text()).count();
        assert!(carrying > 0, "no slide carries the meta information");

        let rendered = serde_json::to_string(&slides).unwrap();
        assert!(
            rendered.contains("Amazing Grace (John Newton)"),
            "the template was not rendered into the slides"
        );

        // And with the metadata switched off, no slide carries one.
        let settings = SlideSettings {
            show_meta_information: ShowMetaInformation::none(),
            ..settings
        };
        let slides =
            slides_from_song_content(&content, "Amazing Grace.song.yml", &settings, "x", &[])
                .unwrap();
        assert_eq!(
            slides.iter().filter(|slide| slide.has_meta_text()).count(),
            0
        );
    }

    /// "On every slide" reaches the slides in between, not only the ones at
    /// either end — the middle verse of a three-verse hymn is exactly where the
    /// older settings could not put a copyright line.
    #[test]
    fn test_meta_information_on_every_slide() {
        use cantara_songlib::slides::ShowMetaInformation;

        let content = std::fs::read_to_string("testfiles/Amazing Grace.song.yml").unwrap();
        let settings = SlideSettings {
            show_chords: true,
            chords_over_text: false,
            jianpu: false,
            title_slide: false,
            empty_last_slide: false,
            show_spoiler: false,
            max_lines: None,
            meta_syntax: "{{title}} ({{author}})".to_string(),
            show_meta_information: ShowMetaInformation::all_slides(),
            language: LanguageConfiguration::SingleLanguage(None),
            unknown: Default::default(),
        };

        let slides =
            slides_from_song_content(&content, "Amazing Grace.song.yml", &settings, "x", &[])
                .unwrap();

        assert!(slides.len() > 2, "a hymn with a middle to speak of");
        assert!(
            slides.iter().all(|slide| slide.has_meta_text()),
            "a slide was left without the meta information"
        );
    }

    /// Switching the layout in the settings has to change the kind of slide
    /// that comes out.
    #[test]
    fn test_the_layout_setting_changes_the_slides() {
        use cantara_songlib::slides::{ShowMetaInformation, SlideElement};

        let content = std::fs::read_to_string("testfiles/Amazing Grace.song.yml").unwrap();
        let base = SlideSettings {
            show_chords: true,
            chords_over_text: false,
            jianpu: false,
            title_slide: false,
            empty_last_slide: false,
            show_spoiler: false,
            max_lines: None,
            meta_syntax: String::new(),
            show_meta_information: ShowMetaInformation::none(),
            language: LanguageConfiguration::SingleLanguage(None),
            unknown: Default::default(),
        };

        let simple =
            slides_from_song_content(&content, "Amazing Grace.song.yml", &base, "x", &[]).unwrap();
        assert!(
            simple
                .iter()
                .all(|slide| !matches!(slide.slide_content, SlideContent::Complex(_)))
        );

        let complex_settings = SlideSettings {
            language: LanguageConfiguration::Complex(vec![
                SlideElement::Notation,
                SlideElement::Lyrics("en".to_string()),
            ]),
            ..base
        };
        let complex = slides_from_song_content(
            &content,
            "Amazing Grace.song.yml",
            &complex_settings,
            "x",
            &[],
        )
        .unwrap();
        assert!(
            complex
                .iter()
                .any(|slide| matches!(slide.slide_content, SlideContent::Complex(_))),
            "the complex layout produced no complex slides"
        );
    }

    /// The notes on the slides are digits if the slide settings say so, in the
    /// key the song is moved to and with the same octave without dots on every
    /// slide. Nothing else about the slides is another.
    #[test]
    fn notes_are_written_as_digits_if_wanted() {
        use cantara_songlib::slides::SlideElement;

        let mut item = SelectedItemRepresentation::for_test(
            "Amazing Grace",
            "testfiles/Amazing Grace.song.yml",
            SourceFileType::Song,
        );
        let staff = SlideSettings {
            language: LanguageConfiguration::Complex(vec![
                SlideElement::Notation,
                SlideElement::Lyrics("en".to_string()),
            ]),
            max_lines: Some(1),
            ..SlideSettings::default()
        };
        let digits = SlideSettings {
            jianpu: true,
            ..staff.clone()
        };
        let notes = |item: &SelectedItemRepresentation, settings: &SlideSettings| -> Vec<String> {
            create_presentation_slides(item, settings, &[])
                .unwrap()
                .iter()
                .filter_map(|slide| match &slide.slide_content {
                    SlideContent::Complex(content) => Some(content.rows.clone()),
                    _ => None,
                })
                .flatten()
                .filter(|row| row.is_notation())
                .map(|row| row.content)
                .collect()
        };

        let before = notes(&item, &staff);
        assert!(before.len() > 4);
        assert!(before.iter().all(|abc| abc.starts_with("X:1")));
        let after = notes(&item, &digits);
        assert_eq!(after.len(), before.len());
        for (before, after) in before.iter().zip(&after) {
            assert_eq!(after, &format!("%%jianpu 4\n{before}"));
        }

        // From F to B flat above, and with it the octave without dots.
        item.song_options.transpose = Some(5);
        let moved = notes(&item, &digits);
        assert!(moved.iter().all(|abc| abc.starts_with("%%jianpu 4\n")));
        assert!(moved.iter().all(|abc| abc.contains("K:Bb")));
        item.song_options.transpose = Some(-7);
        let moved = notes(&item, &digits);
        assert!(moved.iter().all(|abc| abc.starts_with("%%jianpu 3\n")));
    }

    #[test]
    fn test_presentation_creation_from_amazing_grace() {
        let select_item = SelectedItemRepresentation::for_test(
            "Amazing Grace",
            "testfiles/Amazing Grace.song",
            SourceFileType::Song,
        );
        assert!(create_presentation_slides(&select_item, &SlideSettings::default(), &[]).is_ok());
    }

    /// An element is shown with its own design, or that of its kind, or the
    /// general one.
    #[test]
    fn a_kind_of_element_has_a_design_of_its_own() {
        let named = |name: &str| PresentationDesign {
            name: name.to_string(),
            ..PresentationDesign::default()
        };
        let mut settings = Settings {
            presentation_designs: vec![named("General"), named("Pictures")],
            ..Settings::default()
        };
        settings.set_design_of_type(SourceFileType::Image, Some(1));

        let picture =
            SelectedItemRepresentation::for_test("Picture", "picture.png", SourceFileType::Image);
        let mut chosen = picture.clone();
        chosen.presentation_design_option = Some(named("Chosen"));

        let chapters =
            PresentationPlan::of(&[amazing_grace(), picture, chosen], &settings).chapters();
        let names: Vec<String> = chapters
            .into_iter()
            .filter_map(|chapter| chapter.presentation_design_option)
            .map(|design| design.name)
            .collect();
        assert_eq!(names, ["General", "Pictures", "Chosen"]);
    }

    /// A song the projection divides two lines at a time and the stream four.
    /// Both sets are generated, and every projection slide is mapped to the
    /// stream slide that holds it — that mapping is what keeps a phone in step
    /// with a wall the two do not change together with.
    #[test]
    fn a_stream_division_is_built_and_mapped() {
        let item = amazing_grace();
        let projection = SlideSettings {
            max_lines: Some(2),
            ..SlideSettings::default()
        };
        let stream = SlideSettings {
            max_lines: Some(4),
            ..SlideSettings::default()
        };

        let rp = build_presentation(
            &[item],
            &PresentationDesign::default(),
            &projection,
            &[ViewDefaults {
                id: phones(),
                design: None,
                slide_settings: Some(stream),
            }],
            &[],
        )
        .expect("a presentation");
        let chapter = &rp.presentation[0];

        let view = chapter
            .view_slides
            .get(&phones())
            .expect("the view was given a division of its own");
        let stream_slides = &view.slides;
        assert!(
            stream_slides.len() < chapter.slides.len(),
            "four lines at a time is fewer slides than two: {} against {}",
            stream_slides.len(),
            chapter.slides.len()
        );
        assert_eq!(
            view.map.len(),
            chapter.slides.len(),
            "every slide of the projection is mapped"
        );
        assert!(
            view.map.iter().all(|&index| index < stream_slides.len()),
            "and mapped to a slide that exists: {:?}",
            view.map
        );
        assert!(
            view.map.windows(2).all(|pair| pair[0] <= pair[1]),
            "and never backwards: {:?}",
            view.map
        );
        assert!(chapter.differs_in(Division::View(phones())));
    }

    /// A service that asks for the same division gets no second set of slides
    /// — and, more to the point, the song is not read and converted twice to
    /// arrive at the same answer.
    #[test]
    fn the_same_division_builds_no_second_set() {
        let settings = SlideSettings {
            max_lines: Some(2),
            ..SlideSettings::default()
        };

        let rp = build_presentation(
            &[amazing_grace()],
            &PresentationDesign::default(),
            &settings,
            &[ViewDefaults {
                id: phones(),
                design: None,
                slide_settings: Some(settings.clone()),
            }],
            &[],
        )
        .expect("a presentation");

        assert!(!rp.presentation[0].differs_in(Division::View(phones())));
        assert!(!rp.presentation[0].differs_in(Division::View(phones())));
    }

    /// An element may single itself out, and what it says wins over the
    /// service's general choice.
    #[test]
    fn an_elements_own_choice_beats_the_general_one() {
        let mut item = amazing_grace();
        item.stream_slide_settings_option = Some(SlideSettings {
            max_lines: None,
            ..SlideSettings::default()
        });

        let rp = build_presentation(
            &[item],
            &PresentationDesign::default(),
            &SlideSettings {
                max_lines: Some(2),
                ..SlideSettings::default()
            },
            &[ViewDefaults {
                id: phones(),
                design: None,
                slide_settings: Some(SlideSettings {
                    max_lines: Some(4),
                    ..SlideSettings::default()
                }),
            }],
            &[],
        )
        .expect("a presentation");

        let chapter = &rp.presentation[0];
        let stream_slides = &chapter
            .view_slides
            .get(&phones())
            .expect("a division of its own")
            .slides;
        assert!(
            stream_slides.len() < chapter.slides.len(),
            "whole verses, not four lines at a time"
        );
        assert_eq!(
            chapter.view_slides[&phones()].map.len(),
            chapter.slides.len()
        );
    }

    /// The verses are left out everywhere; the languages and notes chosen for
    /// the projection do not reach a view that has slide settings of its own.
    #[test]
    fn a_view_shares_the_verses_but_not_the_languages() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Zwei.song.yml");
        std::fs::write(
            &path,
            "version: 0.1\ntitle: Zwei\ndefault_language: en\nparts:\n\
             - type: verse\n  number: 1\n  contents:\n\
             \x20 - {type: lyrics, number: 1, language: en, content: One}\n\
             \x20 - {type: lyrics, number: 1, language: de, content: Eins}\n\
             - type: verse\n  number: 2\n  contents:\n\
             \x20 - {type: lyrics, number: 1, language: en, content: Two}\n\
             \x20 - {type: lyrics, number: 1, language: de, content: Zwei}\n",
        )
        .unwrap();

        let settings = SlideSettings::default();
        let mut item = SelectedItemRepresentation::for_test(
            "Zwei",
            path.to_str().unwrap(),
            SourceFileType::Song,
        );
        let view = [ViewDefaults {
            id: phones(),
            design: None,
            slide_settings: Some(settings.clone()),
        }];
        let build = |item: &SelectedItemRepresentation| {
            build_presentation(
                std::slice::from_ref(item),
                &PresentationDesign::default(),
                &settings,
                &view,
                &[],
            )
            .expect("a presentation")
            .presentation
            .remove(0)
        };

        let whole = build(&item).slides.len();
        item.song_options.hidden_parts.insert("verse.2".to_string());
        let shortened = build(&item);
        assert_eq!(shortened.slides.len(), whole - 1);
        assert!(!shortened.differs_in(Division::View(phones())));

        item.song_options.languages = vec!["de".to_string()];
        let german = build(&item);
        assert_ne!(german.slides, shortened.slides);
        assert_eq!(german.view_slides[&phones()].slides, shortened.slides);
    }

    /// Both ways a song is made into slides follow the order chosen for it, and
    /// know which part each slide shows.
    #[test]
    fn a_song_is_shown_in_the_order_put_together_for_it() {
        for name in ["Amazing Grace.song", "Amazing Grace.song.yml"] {
            let mut item = SelectedItemRepresentation::for_test(
                "Amazing Grace",
                &format!("testfiles/{name}"),
                SourceFileType::Song,
            );
            let order = ["verse.2", "verse.1", "verse.2"].map(String::from);
            item.song_options.order =
                Some(crate::logic::song_options::SongOrder::Custom(order.into()));
            let chapter = build_presentation(
                &[item],
                &PresentationDesign::default(),
                &SlideSettings::default(),
                &[],
                &[],
            )
            .expect("a presentation")
            .presentation
            .remove(0);

            let slides_of = |part: usize| -> Vec<SlideContent> {
                chapter
                    .slides
                    .iter()
                    .zip(&chapter.sung_parts)
                    .filter(|(_, sung)| **sung == Some(part))
                    .map(|(slide, _)| slide.slide_content.clone())
                    .collect()
            };
            assert_eq!(chapter.sung_parts.len(), chapter.slides.len(), "{name}");
            assert!(!slides_of(0).is_empty(), "{name}");
            assert!(!slides_of(1).is_empty(), "{name}");
            assert_eq!(slides_of(0).len(), slides_of(2).len(), "{name}");
            assert_ne!(slides_of(0), slides_of(1), "{name}");
            assert!(slides_of(3).is_empty(), "{name}");
        }
    }

    /// The wrap the service asked for is reconciled against the projection's on
    /// the way in, and where the reconciled wrap still does not line up — the
    /// song library balances the parts of a verse, so the arithmetic alone
    /// cannot promise it — the whole verse is used instead. Either way a stream
    /// slide can never hold part of a projected one.
    #[test]
    fn a_wrap_that_does_not_divide_is_reconciled_before_it_is_used() {
        let three_lines_at_a_time = SlideSettings {
            max_lines: Some(3),
            ..SlideSettings::default()
        };

        let rp = build_presentation(
            &[amazing_grace()],
            &PresentationDesign::default(),
            &SlideSettings {
                max_lines: Some(2),
                ..SlideSettings::default()
            },
            &[ViewDefaults {
                id: phones(),
                design: None,
                slide_settings: Some(three_lines_at_a_time),
            }],
            &[],
        )
        .expect("a presentation");
        let chapter = &rp.presentation[0];

        // Three is not a multiple of two, so four is what was used — and the
        // proof is that every projection slide still lands inside exactly one
        // stream slide, which is what a straddle would break.
        let view = chapter
            .view_slides
            .get(&phones())
            .expect("a division of its own");
        let stream_slides = &view.slides;
        for (slide, &mapped) in chapter.slides.iter().zip(&view.map) {
            let shown = slide_text(slide);
            if shown.is_empty() {
                continue;
            }
            let holding = slide_text(&stream_slides[mapped]);
            assert!(
                shown.iter().all(|line| holding.contains(line)),
                "the projection showed {shown:?}, the phones {holding:?}"
            );
        }
    }

    fn amazing_grace() -> SelectedItemRepresentation {
        SelectedItemRepresentation::for_test(
            "Amazing Grace",
            "testfiles/Amazing Grace.song",
            SourceFileType::Song,
        )
    }

    /// The words a slide shows, for comparing one against another.
    fn slide_text(slide: &Slide) -> Vec<String> {
        let text = match &slide.slide_content {
            SlideContent::SingleLanguageMainContent(main) => main.clone().main_text(),
            SlideContent::Title(title) => title.title_text.clone(),
            _ => String::new(),
        };
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// A video is one slide however long it is: the service moves on when the
    /// person leading it does, not when the file ends. And the way it is to be
    /// played travels with the slide, because the projection, the console and
    /// every phone have to agree on it.
    #[test]
    fn test_a_video_becomes_one_slide_carrying_its_settings() {
        use crate::logic::states::VideoSettings;

        let mut select_item = SelectedItemRepresentation::new_with_sourcefile(SourceFile {
            name: "Intro".to_string(),
            path: PathBuf::from_str("testfiles/Intro.mp4").unwrap(),
            file_type: SourceFileType::Video,
            md5_hash: None,
            relative_path: None,
        });
        select_item.video_settings = VideoSettings {
            autostart: false,
            looping: true,
        };

        let slides = create_presentation_slides(&select_item, &SlideSettings::default(), &[])
            .expect("a video makes slides");

        assert_eq!(slides.len(), 1, "a video is one slide, whatever its length");
        match &slides[0].slide_content {
            SlideContent::Video(video) => {
                assert!(video.video_path.ends_with("Intro.mp4"));
                assert!(!video.autostart);
                assert!(video.looping);
            }
            other => panic!("expected a video slide, got {other:?}"),
        }
    }

    /// The ordinary case, and the one an operator gets without touching
    /// anything: it starts by itself and does not repeat.
    #[test]
    fn test_a_video_starts_by_itself_and_does_not_repeat_by_default() {
        let select_item = SelectedItemRepresentation::new_with_sourcefile(SourceFile {
            name: "Intro".to_string(),
            path: PathBuf::from_str("testfiles/Intro.mp4").unwrap(),
            file_type: SourceFileType::Video,
            md5_hash: None,
            relative_path: None,
        });

        let slides = create_presentation_slides(&select_item, &SlideSettings::default(), &[])
            .expect("a video makes slides");

        match &slides[0].slide_content {
            SlideContent::Video(video) => {
                assert!(
                    video.autostart,
                    "a video on the wall waiting to be started is a pause"
                );
                assert!(!video.looping);
            }
            other => panic!("expected a video slide, got {other:?}"),
        }
    }

    #[test]
    fn test_presentation_creation_from_pdf() {
        let select_item = SelectedItemRepresentation::for_test(
            "Example",
            "testfiles/Example.pdf",
            SourceFileType::Pdf,
        );
        let result = create_presentation_slides(&select_item, &SlideSettings::default(), &[]);
        assert!(result.is_ok());
        let slides = result.unwrap();
        // Example.pdf has 1 page, so 1 slide
        assert_eq!(slides.len(), 1);
        assert!(matches!(
            slides[0].slide_content,
            SlideContent::SimplePicture(_)
        ));
        // Verify the page fragment is encoded in the path
        if let SlideContent::SimplePicture(ref ps) = slides[0].slide_content {
            let path = get_picture_path(ps);
            assert!(path.ends_with("#page=1"));
        }
    }

    #[test]
    fn test_presentation_creation_from_multipage_pdf() {
        let select_item = SelectedItemRepresentation::for_test(
            "MultiPage",
            "testfiles/MultiPage.pdf",
            SourceFileType::Pdf,
        );
        let result = create_presentation_slides(&select_item, &SlideSettings::default(), &[]);
        assert!(result.is_ok());
        let slides = result.unwrap();
        // MultiPage.pdf has 3 pages, so 3 slides
        assert_eq!(slides.len(), 3);
        for (i, slide) in slides.iter().enumerate() {
            assert!(matches!(
                slide.slide_content,
                SlideContent::SimplePicture(_)
            ));
            if let SlideContent::SimplePicture(ref ps) = slide.slide_content {
                let path = get_picture_path(ps);
                assert!(path.ends_with(&format!("#page={}", i + 1)));
            }
        }
    }

    /// "Next" has to play the next effect before it turns the page, and all of
    /// Cantara goes from slide to slide: so every effect is one.
    #[test]
    fn every_effect_of_a_presentation_is_a_slide() {
        let steps_of = |file: &str, pages: &str| -> Vec<(usize, usize)> {
            let mut item = SelectedItemRepresentation::for_test(
                "Deck",
                &format!("testfiles/{file}"),
                SourceFileType::Presentation,
            );
            item.pdf_pages = pages.to_string();
            create_presentation_slides(&item, &SlideSettings::default(), &[])
                .expect("the presentation is read")
                .iter()
                .map(|slide| {
                    let place = crate::logic::office::place_of(&slide.slide_content)
                        .expect("a page of a presentation");
                    assert!(place.path.ends_with(file));
                    (place.page, place.step)
                })
                .collect()
        };

        let whole = vec![
            (1, 0),
            (2, 0),
            (2, 1),
            (2, 2),
            (2, 3),
            (3, 0),
            (3, 1),
            (3, 2),
            (3, 3),
            (4, 0),
        ];
        for file in ["Animated.pptx", "Animated.odp"] {
            assert_eq!(steps_of(file, ""), whole, "{file}");
            assert_eq!(steps_of(file, "1+4"), vec![(1, 0), (4, 0)], "{file}");
        }
        for file in ["Paragraphs.pptx", "Paragraphs.odp"] {
            assert_eq!(steps_of(file, "").len(), 6 + 4, "{file}");
        }
    }

    /// The pattern has to reach the slides — the parser being right about
    /// `1+3` is worth nothing if the presentation still shows all three pages.
    #[test]
    fn a_page_pattern_leaves_the_other_pages_out() {
        let multipage = |pattern: &str| SelectedItemRepresentation {
            source_file: SourceFile {
                name: "MultiPage".to_string(),
                path: PathBuf::from_str("testfiles/MultiPage.pdf").unwrap(),
                file_type: SourceFileType::Pdf,
                md5_hash: None,
                relative_path: None,
            },
            presentation_design_option: None,
            slide_settings_option: None,
            stream_design_option: None,
            stream_slide_settings_option: None,
            inline_markdown: None,
            timer_settings_option: None,
            transition_effect: Default::default(),
            pdf_pages: pattern.to_string(),
            video_settings: Default::default(),
            song_options: Default::default(),
            bible: None,
            unknown: Default::default(),
        };

        let pages_of = |pattern: &str| -> Vec<String> {
            create_presentation_slides(&multipage(pattern), &SlideSettings::default(), &[])
                .expect("the PDF is read")
                .iter()
                .filter_map(|slide| match slide.slide_content {
                    SlideContent::SimplePicture(ref picture) => {
                        let path = get_picture_path(picture);
                        path.rsplit_once("#page=").map(|(_, page)| page.to_string())
                    }
                    _ => None,
                })
                .collect()
        };

        assert_eq!(pages_of("2"), vec!["2"]);
        assert_eq!(pages_of("1+3"), vec!["1", "3"]);
        assert_eq!(pages_of("2-3"), vec!["2", "3"]);

        // Empty is the whole document, and so is a pattern that cannot be
        // read: a half-written one must not make the element vanish.
        assert_eq!(pages_of(""), vec!["1", "2", "3"]);
        assert_eq!(pages_of("2-"), vec!["1", "2", "3"]);
    }

    #[test]
    fn test_presentation_creation_from_image() {
        let select_item = SelectedItemRepresentation::for_test(
            "test_image",
            "testfiles/test.png",
            SourceFileType::Image,
        );
        let result = create_presentation_slides(&select_item, &SlideSettings::default(), &[]);
        assert!(result.is_ok());
        let slides = result.unwrap();
        assert_eq!(slides.len(), 1);
        assert!(matches!(
            slides[0].slide_content,
            SlideContent::SimplePicture(_)
        ));
    }

    #[test]
    fn test_presentation_creation_from_markdown() {
        let select_item = SelectedItemRepresentation::for_test(
            "example",
            "testfiles/example.md",
            SourceFileType::Markdown,
        );
        let result = create_presentation_slides(&select_item, &SlideSettings::default(), &[]);
        assert!(result.is_ok());
        let slides = result.unwrap();
        // example.md has 3 sections separated by ---
        assert_eq!(slides.len(), 3);
        for slide in &slides {
            assert!(matches!(
                slide.slide_content,
                SlideContent::SingleLanguageMainContent(_)
            ));
        }
    }

    #[test]
    fn test_slides_from_markdown() {
        let md = "# Hello\n\nWorld\n\n---\n\n## Slide 2\n\n- a\n- b";
        let slides = slides_from_markdown(md);
        assert_eq!(slides.len(), 2);

        // Check that slides contain the markdown prefix
        if let SlideContent::SingleLanguageMainContent(ref s) = slides[0].slide_content {
            let text = s.clone().main_text();
            assert!(text.starts_with(MARKDOWN_HTML_PREFIX));
            let html = get_markdown_html(&text).unwrap();
            assert!(html.contains("<h1>"));
            assert!(html.contains("Hello"));
        } else {
            panic!("Expected SingleLanguageMainContent");
        }

        if let SlideContent::SingleLanguageMainContent(ref s) = slides[1].slide_content {
            let text = s.clone().main_text();
            let html = get_markdown_html(&text).unwrap();
            assert!(html.contains("<h2>"));
            assert!(html.contains("<li>"));
        } else {
            panic!("Expected SingleLanguageMainContent");
        }
    }

    #[test]
    fn test_slides_from_markdown_empty_sections() {
        let md = "# Only slide\n\n---\n\n---\n\n";
        let slides = slides_from_markdown(md);
        // Empty sections should be skipped
        assert_eq!(slides.len(), 1);
    }

    #[test]
    fn test_get_markdown_html() {
        let with_prefix = format!("{MARKDOWN_HTML_PREFIX}<h1>Hello</h1>");
        assert_eq!(get_markdown_html(&with_prefix), Some("<h1>Hello</h1>"));

        let without_prefix = "Just plain text";
        assert_eq!(get_markdown_html(without_prefix), None);
    }

    /// A document is read whole: `---` stays a rule instead of cutting the
    /// text in two, and already rendered HTML is not run through the renderer
    /// a second time.
    #[test]
    fn test_markdown_to_html_renders_a_document() {
        let html = markdown_to_html("# Hello\n\n> quoted\n\n---\n\n## World");
        assert!(html.contains("<h1>Hello</h1>"));
        assert!(html.contains("<blockquote>"));
        assert!(html.contains("<hr />"));
        assert!(html.contains("<h2>World</h2>"));

        let already_rendered = format!("{MARKDOWN_HTML_PREFIX}<h1>Hello</h1>");
        assert_eq!(markdown_to_html(&already_rendered), "<h1>Hello</h1>");
    }

    /// A text can claim to be rendered Markdown and be anything.
    #[test]
    fn html_that_runs_is_taken_out() {
        for bad in [
            "<img src=x onerror=alert(1)>",
            "<script>alert(1)</script>",
            "<svg onload=alert(1)></svg>",
            "<iframe src=\"file:///etc/passwd\"></iframe>",
            "<a href=\"javascript:alert(1)\">x</a>",
            "<p style=\"position:fixed\" onclick=\"alert(1)\">x</p>",
        ] {
            let html = markdown_to_html(&format!("{MARKDOWN_HTML_PREFIX}{bad}"));
            for part in ["alert", "file:", "<script", "<svg", "<iframe", "style="] {
                assert!(!html.contains(part), "{bad} became {html}");
            }
        }
    }

    /// Cleaning leaves what Markdown says as it is.
    #[test]
    fn rendered_markdown_survives_cleaning() {
        let html = markdown::to_html(
            "# A\n\n> b *c* **d**\n\n3. e\n4. [f](https://example.org \"g\")\n\n```rust\nh\n```\n\n![i](j.png)",
        );
        let cleaned = clean_html(&html);
        for part in [
            "<h1>A</h1>",
            "<blockquote>",
            "<em>c</em>",
            "<strong>d</strong>",
            "<ol start=\"3\">",
            "href=\"https://example.org\"",
            "class=\"language-rust\"",
            "src=\"j.png\"",
        ] {
            assert!(cleaned.contains(part), "{part} is missing in {cleaned}");
        }
    }

    #[test]
    fn test_slides_from_markdown_windows_line_endings() {
        let md = "# Hello\r\n\r\n---\r\n\r\n## World";
        let slides = slides_from_markdown(md);
        assert_eq!(slides.len(), 2);
    }

    #[test]
    fn test_html_to_plain_text() {
        assert_eq!(
            html_to_plain_text("<h1>Title</h1><p>Hello world</p>"),
            "Title\nHello world"
        );
        assert_eq!(
            html_to_plain_text("<ul><li>one</li><li>two</li></ul>"),
            "one\ntwo"
        );
        assert_eq!(html_to_plain_text("<p>a &amp; b &lt; c</p>"), "a & b < c");
        // &amp;lt; should decode to &lt; (not <)
        assert_eq!(html_to_plain_text("&amp;lt;"), "&lt;");
        assert_eq!(html_to_plain_text("plain text"), "plain text");
    }

    // -------------------------------------------------------------------------
    // Helpers for update_presentation tests
    // -------------------------------------------------------------------------

    fn inline_md_item(path: &str, markdown: &str) -> SelectedItemRepresentation {
        {
            let mut item =
                SelectedItemRepresentation::for_test(path, path, SourceFileType::Markdown);
            item.inline_markdown = Some(markdown.to_string());
            item
        }
    }

    /// Build a `RunningPresentation` from inline-markdown items (no disk I/O).
    fn build_rp(items: &[SelectedItemRepresentation]) -> RunningPresentation {
        let design = PresentationDesign::default();
        let settings = SlideSettings::default();
        let rp = build_presentation(items, &design, &settings, &[], &[]);
        rp.expect("build_presentation should succeed for inline markdown items")
    }

    // -------------------------------------------------------------------------
    // update_presentation tests
    // -------------------------------------------------------------------------

    /// (1) When the same chapters are regenerated the position (chapter index
    /// and slide-within-chapter) is preserved exactly.
    #[test]
    fn test_update_preserves_position_on_regeneration() {
        // Chapter 0: 2 slides, Chapter 1: 3 slides
        let item_a = inline_md_item("a.md", "# S1\n\n---\n\n# S2");
        let item_b = inline_md_item("b.md", "# S1\n\n---\n\n# S2\n\n---\n\n# S3");
        let items = [item_a, item_b];

        let mut rp = build_rp(&items);
        // Navigate to chapter 1, slide 1  (slide_total = 2 + 1 = 3)
        rp.jump_to(1, 1);
        assert_eq!(rp.position.as_ref().unwrap().chapter(), 1);
        assert_eq!(rp.position.as_ref().unwrap().chapter_slide(), 1);

        let updated = apply_presentation_update(
            rp,
            &items,
            &PresentationDesign::default(),
            &SlideSettings::default(),
            &[],
            &[],
        );

        let pos = updated
            .position
            .expect("position should survive regeneration");
        assert_eq!(pos.chapter(), 1, "chapter index should be preserved");
        assert_eq!(
            pos.chapter_slide(),
            1,
            "slide-within-chapter should be preserved"
        );
        // slide_total = chapter-0 slides (2) + chapter_slide (1)
        assert_eq!(
            pos.slide_total(),
            3,
            "slide_total should be recomputed correctly"
        );
    }

    /// (2) When the chapter is regenerated with fewer slides than the current
    /// slide index, the position is clamped to the last available slide.
    #[test]
    fn test_update_clamps_slide_index_when_fewer_slides() {
        // Chapter 0: starts with 3 slides; user is on slide 2
        let item_3slides = inline_md_item("a.md", "# S1\n\n---\n\n# S2\n\n---\n\n# S3");
        let items_initial = [item_3slides];

        let mut rp = build_rp(&items_initial);
        rp.jump_to(0, 2); // last slide
        assert_eq!(rp.position.as_ref().unwrap().chapter_slide(), 2);

        // Regenerate with only 1 slide for the same chapter
        let item_1slide = inline_md_item("a.md", "# Only");
        let items_updated = [item_1slide];

        let updated = apply_presentation_update(
            rp,
            &items_updated,
            &PresentationDesign::default(),
            &SlideSettings::default(),
            &[],
            &[],
        );

        let pos = updated.position.expect("position should still exist");
        assert_eq!(pos.chapter(), 0, "still in chapter 0");
        assert_eq!(pos.chapter_slide(), 0, "clamped to slide 0 (only slide)");
        assert_eq!(pos.slide_total(), 0);
    }

    /// (2b) Two items share the same path but have different inline content.
    /// After the selection is reordered the position must follow the correct
    /// item (the one the user was actually viewing), not slide to the other.
    #[test]
    fn test_update_preserves_position_when_duplicate_paths_reordered() {
        // Both items share path "shared.md" but have different content (1 vs 2 slides).
        let item_one = inline_md_item("shared.md", "# Solo");
        let item_two = inline_md_item("shared.md", "# First\n\n---\n\n# Second");

        let items_initial = [item_one.clone(), item_two.clone()];
        let mut rp = build_rp(&items_initial);
        // Navigate to chapter 1 (item_two), slide 1
        rp.jump_to(1, 1);
        assert_eq!(rp.position.as_ref().unwrap().chapter(), 1);
        assert_eq!(rp.position.as_ref().unwrap().chapter_slide(), 1);

        // Regenerate with the order swapped: [item_two, item_one]
        let items_swapped = [item_two, item_one];
        let updated = apply_presentation_update(
            rp,
            &items_swapped,
            &PresentationDesign::default(),
            &SlideSettings::default(),
            &[],
            &[],
        );

        let pos = updated.position.expect("position should survive reorder");
        // item_two is now chapter 0; user should still be on its slide 1
        assert_eq!(
            pos.chapter(),
            0,
            "position should follow item_two to its new index"
        );
        assert_eq!(
            pos.chapter_slide(),
            1,
            "slide within item_two should be preserved"
        );
        assert_eq!(
            pos.slide_total(),
            1,
            "slide_total = 0 slides before + slide 1"
        );
    }

    /// (3) When the currently active chapter is removed from the selection
    /// the position falls back to the first chapter.
    #[test]
    fn test_update_falls_back_to_first_chapter_when_current_removed() {
        // Two chapters; user is on chapter 1
        let item_a = inline_md_item("a.md", "# SlideA");
        let item_b = inline_md_item("b.md", "# SlideB");
        let items_initial = [item_a.clone(), item_b];

        let mut rp = build_rp(&items_initial);
        rp.jump_to(1, 0);
        assert_eq!(rp.position.as_ref().unwrap().chapter(), 1);

        // Regenerate with only chapter A (chapter B is gone)
        let items_updated = [item_a];

        let updated = apply_presentation_update(
            rp,
            &items_updated,
            &PresentationDesign::default(),
            &SlideSettings::default(),
            &[],
            &[],
        );

        let pos = updated
            .position
            .expect("position should fall back, not be None");
        assert_eq!(pos.chapter(), 0, "should fall back to first chapter");
        assert_eq!(pos.chapter_slide(), 0);
    }

    // -------------------------------------------------------------------------
    // The chapter clock across a rebuild
    // -------------------------------------------------------------------------

    /// The running order is edited while the service runs — someone adds a
    /// song further down the list while the sermon is up. The sermon has not
    /// started again, and the monitor showing the preacher how long they have
    /// been going must not say it has.
    ///
    /// This is the case the whole `chapter_entered_at` design is for, and the
    /// one that a rebuild resetting the field would break silently: nothing
    /// else about the presentation would look wrong.
    #[test]
    fn editing_the_running_order_does_not_restart_the_current_chapters_clock() {
        let item_a = inline_md_item("a.md", "# S1\n\n---\n\n# S2");
        let item_b = inline_md_item("b.md", "# S1\n\n---\n\n# S2\n\n---\n\n# S3");
        let items = [item_a.clone(), item_b.clone()];

        let mut rp = build_rp(&items);
        rp.jump_to(1, 1);
        // A time the program would never write, so that "the clock carried on"
        // and "the clock restarted" are distinguishable. Two readings of a
        // millisecond clock in one test are usually the same number.
        let preaching_since = Some(crate::logic::timer::Timestamp::from_milliseconds(0));
        rp.chapter_entered_at = preaching_since;

        // The same two elements, plus a third added at the end.
        let items_with_addition = [item_a, item_b, inline_md_item("c.md", "# Added")];

        let updated = apply_presentation_update(
            rp,
            &items_with_addition,
            &PresentationDesign::default(),
            &SlideSettings::default(),
            &[],
            &[],
        );

        assert_eq!(
            updated.position.as_ref().map(|position| position.chapter()),
            Some(1),
            "the same element should still be up"
        );
        assert_eq!(
            updated.chapter_entered_at, preaching_since,
            "the clock restarted because the running order was edited"
        );
    }

    /// The other half: when the rebuild does move the service to a different
    /// element — the one that was up has been deleted — that element is up
    /// from now, and its clock says so rather than carrying the deleted one's.
    #[test]
    fn losing_the_current_chapter_starts_the_replacements_clock() {
        let item_a = inline_md_item("a.md", "# S1\n\n---\n\n# S2");
        let item_b = inline_md_item("b.md", "# S1");
        let items = [item_a.clone(), item_b];

        let mut rp = build_rp(&items);
        rp.jump_to(1, 0);
        let deleted_chapters_clock = Some(crate::logic::timer::Timestamp::from_milliseconds(0));
        rp.chapter_entered_at = deleted_chapters_clock;

        // The element that was up is removed from the running order.
        let items_updated = [item_a];

        let updated = apply_presentation_update(
            rp,
            &items_updated,
            &PresentationDesign::default(),
            &SlideSettings::default(),
            &[],
            &[],
        );

        assert!(
            updated.chapter_entered_at.is_some(),
            "something is up, so something is being timed"
        );
        assert_ne!(
            updated.chapter_entered_at, deleted_chapters_clock,
            "the fallback chapter inherited the clock of the one that was deleted"
        );
    }

    /// Everything is removed from the running order. Nothing is up, so
    /// nothing is being timed — a clock left running here would be counting
    /// an empty screen.
    #[test]
    fn emptying_the_running_order_stops_the_clock() {
        let items = [inline_md_item("a.md", "# S1")];
        let rp = build_rp(&items);
        assert!(rp.chapter_entered_at.is_some());

        let updated = apply_presentation_update(
            rp,
            &[],
            &PresentationDesign::default(),
            &SlideSettings::default(),
            &[],
            &[],
        );

        assert_eq!(updated.position, None);
        assert_eq!(updated.chapter_entered_at, None);
    }

    // ── What a presentation tab is handed ──────────────────────────────

    fn design_with_background(path: &str) -> PresentationDesign {
        let mut design = PresentationDesign::default();
        design
            .presentation_design_settings
            .template_mut()
            .expect("the default design is a template")
            .background_image = crate::logic::sourcefiles::ImageSourceFile::new(SourceFile {
            name: "Background".to_string(),
            path: PathBuf::from(path),
            file_type: SourceFileType::Image,
            md5_hash: None,
            relative_path: None,
        });
        design
    }

    /// The browser's presentation tab starts with an empty VFS. A design's
    /// background picture that was not handed over was not shown there, while
    /// the editor's preview — in the tab that had the picture — showed it.
    #[test]
    fn a_presentation_tab_is_handed_every_designs_background_once() {
        let slide_settings = SlideSettings::default();
        let mut first = create_amazing_grace_presentation(
            &design_with_background("web-server://library/Wall.png"),
            &slide_settings,
        )
        .presentation
        .remove(0);
        first.view_slides.insert(
            phones(),
            ViewDivision {
                design: Some(design_with_background("web-server://library/Phones.jpg")),
                ..ViewDivision::default()
            },
        );
        // The same design again, and one without a picture.
        let second = create_amazing_grace_presentation(
            &design_with_background("web-server://library/Wall.png"),
            &slide_settings,
        )
        .presentation
        .remove(0);
        let third =
            create_amazing_grace_presentation(&PresentationDesign::default(), &slide_settings)
                .presentation
                .remove(0);

        assert_eq!(
            paths_for_presentation_tab(&[first, second, third]),
            vec![
                "web-server://library/Wall.png".to_string(),
                "web-server://library/Phones.jpg".to_string(),
            ]
        );
    }

    /// Nor does it have the pictures and videos that are slides themselves.
    #[test]
    fn a_presentation_tab_is_handed_what_its_slides_show() {
        let mut chapter = create_amazing_grace_presentation(
            &PresentationDesign::default(),
            &SlideSettings::default(),
        )
        .presentation
        .remove(0);
        chapter.slides = ["a/Photo.jpg", "a/Notes.pdf#page=1", "a/Notes.pdf#page=2"]
            .into_iter()
            .map(|path| Slide {
                slide_content: SlideContent::SimplePicture(
                    serde_json::from_value(serde_json::json!({ "picture_path": path }))
                        .expect("a picture slide"),
                ),
                linked_file: None,
            })
            .chain([Slide::new_video_slide(
                "a/Clip.mp4".to_string(),
                false,
                false,
            )])
            .collect();

        assert_eq!(
            paths_for_presentation_tab(&[chapter]),
            ["a/Photo.jpg", "a/Notes.pdf", "a/Clip.mp4"]
        );
    }
}
