//! Bible passages as elements of the running order, and the translations they
//! are taken from.
//!
//! What a translation is and how a passage is divided is the business of the
//! `cantara-bible` crate. Here is what joins it to the program: the slides, and
//! the files. See `docs/specs/0015-bible-passages.md`.
//!
//! # The slide
//!
//! The song library's slides know nothing of verses and columns. A slide of a
//! passage is one of its text slides whose text begins with [`BIBLE_PREFIX`]
//! and is a [`BibleSlide`] in JSON from there on, as a Markdown slide is one
//! that begins with a mark of its own. Whoever wants the words of any text
//! slide asks [`words_of`].

use crate::logic::library::{LibraryCopy, Origin};
use crate::logic::presentation::{get_markdown_html, html_to_plain_text};
use crate::logic::settings::{
    CssSize, FontRepresentation, PresentationDesign, PresentationDesignTemplate,
};
use crate::logic::sourcefiles::{SourceFile, SourceFileType};
use crate::logic::states::SelectedItemRepresentation;
use cantara_bible::breaking::{self, Stage, Type};
pub use cantara_bible::passage::{Display, Layout, Passage, PassageVerse};
pub use cantara_bible::reference::{self, Stretch};
pub use cantara_bible::slide::{Slide as BibleSlide, SlideVersion, between_verses};
pub use cantara_bible::{Bible, catalogue, formats};
use cantara_songlib::slides::{SingleLanguageMainContentSlide, Slide, SlideContent};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

/// What the text of a slide with Bible verses begins with.
const BIBLE_PREFIX: &str = "<!--bible-->";

// ── Slides ───────────────────────────────────────────────────────────────────

/// The Bible slide a text slide is, if it is one.
pub fn slide_of(main_text: &str) -> Option<BibleSlide> {
    let json = main_text.strip_prefix(BIBLE_PREFIX)?;
    serde_json::from_str(json)
        .map_err(|error| log::warn!("a slide with Bible verses cannot be read: {error}"))
        .ok()
}

/// What there is to read on a text slide, whatever kind of text it holds.
pub fn words_of(main_text: &str) -> String {
    if main_text.starts_with(BIBLE_PREFIX) {
        return slide_of(main_text)
            .map(|slide| slide.plain())
            .unwrap_or_default();
    }
    match get_markdown_html(main_text) {
        Some(html) => html_to_plain_text(html),
        None => main_text.to_string(),
    }
}

fn as_slides(slides: Vec<BibleSlide>) -> Vec<Slide> {
    slides
        .into_iter()
        .filter_map(|slide| {
            let text = format!("{BIBLE_PREFIX}{}", serde_json::to_string(&slide).ok()?);
            // Through serde, because the field is private.
            let content: SingleLanguageMainContentSlide =
                serde_json::from_value(serde_json::json!({ "main_text": text })).ok()?;
            Some(Slide {
                slide_content: SlideContent::SingleLanguageMainContent(content),
                linked_file: None,
            })
        })
        .collect()
}

/// A length in the pixels a slide is laid out with. An em is that of the page.
fn pixels(size: &CssSize, whole: f64) -> f64 {
    match size {
        CssSize::Px(value) => f64::from(*value),
        CssSize::Pt(value) => f64::from(*value) * 96.0 / 72.0,
        CssSize::Em(value) => f64::from(*value) * 16.0,
        CssSize::Percentage(value) => f64::from(*value) / 100.0 * whole,
        CssSize::Null => 0.0,
    }
    .max(0.0)
}

/// The font of each translation: the main one of the design. Below each other,
/// those after the first have the font for their language, or else the
/// design's secondary fonts in turn, if it has any.
pub fn fonts_of<'a>(
    template: &PresentationDesignTemplate,
    layout: Layout,
    languages: impl Iterator<Item = &'a str>,
) -> Vec<FontRepresentation> {
    let secondary = template.secondary_fonts();
    let mut used = 0;
    languages
        .enumerate()
        .map(|(index, language)| {
            if index == 0 || layout == Layout::SideBySide {
                return template.get_default_font();
            }
            template.font_for_language(language).unwrap_or_else(|| {
                let font = secondary.get(used).or(secondary.last());
                used += 1;
                font.cloned().unwrap_or_else(|| template.get_default_font())
            })
        })
        .collect()
}

/// The font of a heading: that of the headlines, and bold, to be told from
/// the text where the design has one font for both.
pub fn heading_font(template: &PresentationDesignTemplate) -> FontRepresentation {
    let mut font = template.get_default_headline_font();
    font.weight = font.weight.max(crate::logic::settings::BOLD_WEIGHT);
    font
}

/// The size of a font's letters and the height of its lines, in pixels.
fn measures(font: &FontRepresentation) -> (f64, f64) {
    let size = match font.font_size {
        CssSize::Null => 16.0,
        ref size => pixels(size, 16.0).max(1.0),
    };
    let line_height = if font.line_height > 0.0 {
        font.line_height
    } else {
        1.2
    };
    (size, size * line_height)
}

/// How much text of a passage a design has room for.
fn stage_of(template: &PresentationDesignTemplate, passage: &Passage) -> Stage {
    let (width, height) = crate::logic::states::default_presentation_resolution();
    let (width, height) = (f64::from(width), f64::from(height));
    let (size, line) = measures(&template.get_default_font());
    let relative = |font: &FontRepresentation| {
        let (own_size, own_line) = measures(font);
        Type {
            size: own_size / size,
            line: own_line / line,
        }
    };
    let languages = passage.versions.iter().map(|v| v.language.as_str());
    let types = fonts_of(template, passage.display.layout, languages)
        .iter()
        .map(relative)
        .collect();
    let padding = &template.padding;
    let in_box = template
        .content_box
        .as_ref()
        .map_or(0.0, |content_box| 2.0 * content_box.padding.max(0.0));
    // A percentage of padding is one of the width, above and below as well.
    let across = pixels(&padding.left, width) + pixels(&padding.right, width) + in_box;
    let down = pixels(&padding.top, width) + pixels(&padding.bottom, width) + in_box;
    Stage {
        width: (width - across).max(0.0) / size,
        lines: (height - down).max(0.0) / line,
        types,
        heading: relative(&heading_font(template)),
    }
}

/// The template the words are set by. A stage monitor's design has none; the
/// slides it shows are those of the projection.
fn template_of(design: &PresentationDesign) -> PresentationDesignTemplate {
    design
        .presentation_design_settings
        .template()
        .cloned()
        .unwrap_or_default()
}

/// The slide before a passage that has a title, with the reference below it.
fn title_slide(passage: &Passage) -> Option<Slide> {
    let title = passage.title.trim();
    let meta = passage
        .display
        .reference
        .then(|| passage.name().to_string());
    (!title.is_empty()).then(|| Slide::new_title_slide(title.to_string(), meta))
}

/// The slides of a passage in a design.
pub fn slides(passage: &Passage, design: &PresentationDesign) -> Vec<Slide> {
    let stage = stage_of(&template_of(design), passage);
    title_slide(passage)
        .into_iter()
        .chain(as_slides(breaking::slides(passage, &stage)))
        .collect()
}

/// The slides a view shows in a design of its own, and for each slide of the
/// projection the one it is on. Nothing, if they are the same.
pub fn slides_of_view(
    passage: &Passage,
    projection: &PresentationDesign,
    view: &PresentationDesign,
) -> Option<(Vec<Slide>, Vec<usize>)> {
    view.presentation_design_settings.template()?;
    let there = breaking::slides(passage, &stage_of(&template_of(projection), passage));
    let (slides, map) = breaking::joined(passage, &there, &stage_of(&template_of(view), passage));
    if slides.len() >= there.len() {
        return None;
    }
    // A title is a slide of its own in both.
    let title = title_slide(passage);
    let before = usize::from(title.is_some());
    let map = (0..before)
        .chain(map.into_iter().map(|slide| slide + before))
        .collect();
    Some((title.into_iter().chain(as_slides(slides)).collect(), map))
}

/// A passage as an element of the running order.
pub fn item_of(passage: Passage) -> SelectedItemRepresentation {
    let source_file = source_file_of(&passage);
    let mut item = SelectedItemRepresentation::new_with_sourcefile(source_file);
    item.bible = Some(Arc::new(passage));
    item
}

/// The file a passage is said to be of. There is none: it holds its text
/// itself.
pub fn source_file_of(passage: &Passage) -> SourceFile {
    let what: Vec<(&str, &str)> = passage
        .versions
        .iter()
        .map(|version| (version.id.as_str(), version.reference.as_str()))
        .collect();
    SourceFile {
        name: passage.name().replace('\u{a0}', " "),
        path: PathBuf::new(),
        file_type: SourceFileType::Bible,
        // Tells two passages apart, as it does two files of one name.
        md5_hash: Some(format!("{:x}", md5::compute(format!("{what:?}")))),
        relative_path: None,
    }
}

// ── What was chosen last ─────────────────────────────────────────────────────

/// How passages are shown and read, kept in the settings.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct BibleSettings {
    /// The translations chosen last, by their `id`, in their order.
    pub translations: Vec<String>,
    /// How a passage is shown that is added now.
    pub display: Display,
    /// How large the text is where it is read, in percent.
    pub text_size: u16,
    /// Whether several translations stand below each other there.
    pub stacked: bool,
    /// The translations shown beside the one that is read.
    pub beside: Vec<String>,
    /// The book and the chapter read last.
    pub place: (u8, u8),
}

impl Default for BibleSettings {
    fn default() -> Self {
        BibleSettings {
            translations: Vec::new(),
            display: Display::default(),
            text_size: crate::logic::paper::NORMAL,
            stacked: false,
            beside: Vec::new(),
            place: (1, 1),
        }
    }
}

impl BibleSettings {
    /// The translations that are both chosen and there, the first of all if
    /// none is.
    pub fn chosen(&self, modules: &[Module]) -> Vec<Module> {
        let chosen: Vec<Module> = self
            .translations
            .iter()
            .filter_map(|id| modules.iter().find(|module| module.id() == id))
            .cloned()
            .collect();
        if chosen.is_empty() {
            return modules.iter().take(1).cloned().collect();
        }
        chosen
    }

    /// Adds a translation to the chosen ones, or takes it away. The last one
    /// stays.
    pub fn toggle(&mut self, id: &str, modules: &[Module]) {
        let mut chosen: Vec<String> = self
            .chosen(modules)
            .iter()
            .map(|module| module.id().to_string())
            .collect();
        match chosen.iter().position(|known| known == id) {
            Some(_) if chosen.len() == 1 => {}
            Some(index) => {
                chosen.remove(index);
            }
            None => chosen.push(id.to_string()),
        }
        self.translations = chosen;
    }
}

// ── The translations of the library ──────────────────────────────────────────

/// A translation that has been read.
#[derive(Clone)]
pub struct Module {
    pub file: SourceFile,
    pub bible: Arc<Bible>,
}

impl PartialEq for Module {
    /// Not by their text: that is several megabytes, and the file says
    /// whether it is the same.
    fn eq(&self, other: &Self) -> bool {
        self.file == other.file && Arc::ptr_eq(&self.bible, &other.bible)
    }
}

impl Module {
    pub fn id(&self) -> &str {
        &self.bible.translation.id
    }

    pub fn name(&self) -> &str {
        self.bible.translation.long_name()
    }
}

/// What has been read, by path and content. `None` is a file that cannot be.
type Read = HashMap<(PathBuf, Option<String>), Option<Arc<Bible>>>;

/// Reading a Bible takes a good part of a second, and its text is needed with
/// every change of the passage.
static READ: LazyLock<Mutex<Read>> = LazyLock::new(Mutex::default);

fn read_already(file: &SourceFile) -> Option<Option<Arc<Bible>>> {
    let read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    read.get(&(file.path.clone(), file.md5_hash.clone()))
        .cloned()
}

fn read(file: &SourceFile) -> Option<Arc<Bible>> {
    let name = crate::logic::library_target::file_name_of(file);
    // Not remembered as unreadable: what a server could not send this time may
    // be there the next.
    let bytes = crate::logic::sourcefiles::read_source_file_bytes(file)
        .map_err(|error| log::warn!("{name} cannot be read: {error}"))
        .ok()?;
    let bible = formats::read(&bytes, &name)
        .map_err(|error| log::warn!("{name} cannot be read as a Bible: {error}"))
        .ok()
        .map(Arc::new);
    READ.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert((file.path.clone(), file.md5_hash.clone()), bible.clone());
    bible
}

/// Reads the translations of the library, each only once. Files that cannot
/// be read are left out, and so is a second one of the same translation.
pub async fn modules_of(library: &[SourceFile]) -> Vec<Module> {
    let files: Vec<SourceFile> = library
        .iter()
        .filter(|file| file.file_type == SourceFileType::Bible)
        .cloned()
        .collect();
    let paths: Vec<String> = files
        .iter()
        .map(|file| file.path.to_string_lossy().to_string())
        .collect();
    // Also those that are there, which marks them as used.
    crate::logic::server::ensure_local(&paths).await;

    let new: Vec<SourceFile> = files
        .iter()
        .filter(|file| read_already(file).is_none())
        .cloned()
        .collect();
    if !new.is_empty() {
        #[cfg(not(target_arch = "wasm32"))]
        {
            // On a thread of its own, or the window would stand still.
            let (tell, told) = futures_channel::oneshot::channel();
            let started = std::thread::Builder::new()
                .name("cantara-bible".to_string())
                .spawn(move || {
                    crate::logic::parallel::map_parallel_within(&new, 2, read);
                    let _ = tell.send(());
                });
            if started.is_ok() {
                let _ = told.await;
            }
        }
        #[cfg(target_arch = "wasm32")]
        for file in &new {
            read(file);
            // The page gets to draw in between.
            crate::logic::timer::sleep(std::time::Duration::from_millis(1)).await;
        }
    }

    let mut modules: Vec<Module> = Vec::new();
    for file in files {
        let Some(bible) = read_already(&file).flatten() else {
            continue;
        };
        if modules
            .iter()
            .all(|module| module.id() != bible.translation.id)
        {
            modules.push(Module { file, bible });
        }
    }
    modules.sort_by(|one, other| {
        let key = |module: &Module| {
            let translation = &module.bible.translation;
            (translation.language.clone(), translation.name.clone())
        };
        key(one).cmp(&key(other))
    });
    modules
}

/// A translation that came as a file, made ready to be kept: what it is called
/// then, and its bytes in Cantara's own format, which says of itself what an
/// archive of USFM files does not.
pub fn prepare(file_name: &str, bytes: &[u8]) -> Result<(String, Vec<u8>), formats::FormatError> {
    let bible = formats::read(bytes, file_name)?;
    let kept = formats::write(&bible)?;
    // What a file system does not take in a name.
    let id: String = bible
        .translation
        .id
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let id = id.trim().trim_start_matches('.');
    let id = if id.is_empty() { "Bible" } else { id };
    Ok((format!("{id}.bible.json"), kept))
}

/// The same for a file that is about to be put into a library and may be
/// something else. `None` is a file that is no translation, by its name and by
/// what is in it.
///
/// A library knows a translation by its ending, and tools that make one often
/// call it just `.json`, `.xml` or `.zip`.
pub fn prepare_if_bible(
    file_name: &str,
    bytes: &[u8],
) -> Result<Option<(String, Vec<u8>)>, formats::FormatError> {
    if SourceFileType::of(file_name) == Some(SourceFileType::Bible) {
        return prepare(file_name, bytes).map(Some);
    }
    let lower = file_name.to_lowercase();
    let may_be = if lower.ends_with(".zip") {
        // An archive of a whole library can have a translation among its songs.
        let kinds: Vec<SourceFileType> = formats::names_in_archive(bytes)
            .iter()
            .filter_map(|name| SourceFileType::of(name))
            .collect();
        !kinds.is_empty() && kinds.iter().all(|kind| *kind == SourceFileType::Bible)
    } else {
        lower.ends_with(".json") || lower.ends_with(".xml")
    };
    Ok(may_be.then(|| prepare(file_name, bytes).ok()).flatten())
}

/// The translations kept on this device, outside of every repository.
pub mod own {
    use super::*;

    /// Where they come from, as the library knows them.
    fn origin() -> Origin {
        Origin {
            repository: String::new(),
            key: "bibles".to_string(),
            cloud: false,
            writable: true,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn folder() -> Option<PathBuf> {
        Some(crate::logic::settings::get_settings_folder()?.join("bibles"))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub async fn copies() -> Vec<LibraryCopy> {
        let Some(folder) = folder() else {
            return Vec::new();
        };
        // Counted by nobody: they are few.
        let progress = crate::logic::library_progress::Progress::default();
        crate::logic::sourcefiles::get_source_files_in_background(folder, &progress)
            .await
            .into_iter()
            .filter(|file| file.file_type == SourceFileType::Bible)
            .map(|file| LibraryCopy::new(file, origin()))
            .collect()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub async fn keep(name: &str, bytes: Vec<u8>) -> std::io::Result<()> {
        let folder = folder().ok_or(std::io::ErrorKind::NotFound)?;
        std::fs::create_dir_all(&folder)?;
        crate::logic::atomic_file::write(&folder.join(name), &bytes)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub async fn remove(file: &SourceFile) -> std::io::Result<()> {
        std::fs::remove_file(&file.path)
    }

    /// Whether a file is one of these, and can be removed here.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn is_own(file: &SourceFile) -> bool {
        folder().is_some_and(|folder| file.path.starts_with(folder))
    }

    // A browser has no folder. Its database keeps them, and they lie in
    // memory like all other files while the page is open.

    #[cfg(target_arch = "wasm32")]
    const PREFIX: &str = "bible://";

    #[cfg(target_arch = "wasm32")]
    pub async fn copies() -> Vec<LibraryCopy> {
        use crate::logic::settings::RepositoryType;
        let mut kept: Vec<(String, Vec<u8>)> = crate::logic::web_database::all(PREFIX)
            .await
            .into_iter()
            .collect();
        kept.sort();
        kept.into_iter()
            .map(|(name, bytes)| {
                let path = format!("{PREFIX}{name}");
                let file = SourceFile {
                    name: SourceFileType::display_name(&name),
                    path: PathBuf::from(&path),
                    file_type: SourceFileType::Bible,
                    md5_hash: Some(format!("{:x}", md5::compute(&bytes))),
                    relative_path: Some(name),
                };
                RepositoryType::store_web_file(&path, bytes);
                LibraryCopy::new(file, origin())
            })
            .collect()
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn keep(name: &str, bytes: Vec<u8>) -> std::io::Result<()> {
        crate::logic::web_database::put(&format!("{PREFIX}{name}"), &bytes).await;
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn remove(file: &SourceFile) -> std::io::Result<()> {
        crate::logic::web_database::forget(&file.path.to_string_lossy()).await;
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn is_own(file: &SourceFile) -> bool {
        file.path.to_string_lossy().starts_with(PREFIX)
    }
}

/// Fetches a translation of the [catalogue]. Not in a browser: eBible.org
/// lets no page of another site read its files, so there the file is saved
/// and then added like any other.
#[cfg(not(target_arch = "wasm32"))]
pub async fn download(entry: &catalogue::Entry) -> Result<Vec<u8>, reqwest::Error> {
    let answer = crate::logic::settings::http_client_builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()?
        .get(entry.address())
        .send()
        .await?
        .error_for_status()?;
    Ok(answer.bytes().await?.to_vec())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A passage of `count` verses in as many translations as there are
    /// texts.
    pub(crate) fn passage(texts: &[(&str, &str)], count: u8) -> Passage {
        let bibles: Vec<Bible> = texts
            .iter()
            .map(|(language, text)| {
                // One more than is taken: all of a chapter is cited without
                // its verses.
                let verses = (1..=count + 1)
                    .map(|verse| {
                        format!(
                            r#"{{"book_num":43,"chapter":3,"verse":{verse},"text":"{text}"}}"#
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                let file = format!(
                    r#"{{"translation":{{"id":"{language}","name":"Name {language}","language":"{language}"}},"verses":[{verses}]}}"#
                );
                formats::read(file.as_bytes(), "a.bible.json").unwrap()
            })
            .collect();
        let all: Vec<&Bible> = bibles.iter().collect();
        let stretch = Stretch {
            book: 43,
            from: (3, 1),
            to: (3, count),
        };
        Passage::of(&all, stretch, Display::default()).unwrap()
    }

    #[test]
    fn the_endings_are_those_of_the_crate() {
        for suffix in formats::SUFFIXES {
            let name = format!("KJV{suffix}");
            assert_eq!(SourceFileType::of(&name), Some(SourceFileType::Bible));
            assert_eq!(SourceFileType::display_name(&name), "KJV");
        }
        assert_eq!(SourceFileType::of("other.json"), None);
        assert_eq!(SourceFileType::of("other.zip"), None);
    }

    #[test]
    fn the_words_of_a_slide_are_found_whatever_it_is() {
        let slides = slides(
            &passage(&[("de", "Es war ein Mensch.")], 2),
            &PresentationDesign::default(),
        );
        let SlideContent::SingleLanguageMainContent(main) = &slides[0].slide_content else {
            panic!("no text slide");
        };
        let words = words_of(&main.clone().main_text());
        assert!(words.starts_with("¹Es war ein Mensch. ²Es"), "{words}");
        assert!(words.contains("Johannes\u{a0}3"), "{words}");
        assert_eq!(words_of("plain"), "plain");
        assert_eq!(words_of("<!--md--><p>a</p>").trim(), "a");
        assert_eq!(words_of("<!--bible-->broken"), "");
    }

    #[test]
    fn a_smaller_type_takes_fewer_slides_in_a_view() {
        let passage = passage(
            &[(
                "de",
                "Es war ein Mensch unter den Pharisäern mit Namen Nikodemus.",
            )],
            40,
        );
        let wall = PresentationDesign::default();
        let mut phone = wall.clone();
        let template = phone.presentation_design_settings.template_mut().unwrap();
        template.fonts[0].font_size = CssSize::Pt(20.0);
        let projection = slides(&passage, &wall);
        let (view, map) = slides_of_view(&passage, &wall, &phone).unwrap();
        assert!(projection.len() > view.len());
        assert_eq!(map.len(), projection.len());
        assert_eq!(map.last(), Some(&(view.len() - 1)));
        assert!(map.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(slides_of_view(&passage, &wall, &wall).is_none());
    }

    #[test]
    fn a_title_is_a_slide_of_its_own_in_every_view() {
        let mut passage = passage(&[("de", "Es war ein Mensch unter den Pharisäern.")], 40);
        let wall = PresentationDesign::default();
        let mut phone = wall.clone();
        let template = phone.presentation_design_settings.template_mut().unwrap();
        template.fonts[0].font_size = CssSize::Pt(20.0);
        let without = slides(&passage, &wall).len();
        passage.title = "Nikodemus".into();

        let projection = slides(&passage, &wall);
        assert_eq!(projection.len(), without + 1);
        let SlideContent::Title(title) = &projection[0].slide_content else {
            panic!("no title slide");
        };
        assert_eq!(title.title_text, "Nikodemus");
        assert_eq!(title.meta_text.as_deref(), Some(passage.name()));

        let (view, map) = slides_of_view(&passage, &wall, &phone).unwrap();
        assert_eq!(map.len(), projection.len());
        assert_eq!(map[..2], [0, 1]);
        assert_eq!(map.last(), Some(&(view.len() - 1)));
    }

    #[test]
    fn translations_below_each_other_have_the_secondary_fonts() {
        let mut template = PresentationDesignTemplate::default();
        let sizes = |template: &PresentationDesignTemplate, layout| -> Vec<CssSize> {
            fonts_of(template, layout, ["de", "en", "fr"].into_iter())
                .into_iter()
                .map(|font| font.font_size)
                .collect()
        };
        let main = template.fonts[0].font_size.clone();
        // The spoiler and the meta line are no secondary fonts.
        assert_eq!(sizes(&template, Layout::Stacked), vec![main.clone(); 3]);

        for (size, language) in [(11.0, None), (12.0, Some("en"))] {
            template.fonts.push(FontRepresentation {
                font_size: CssSize::Pt(size),
                language: language.map(str::to_string),
                ..FontRepresentation::default()
            });
        }
        assert_eq!(
            sizes(&template, Layout::Stacked),
            [main.clone(), CssSize::Pt(12.0), CssSize::Pt(11.0)]
        );
        assert_eq!(sizes(&template, Layout::SideBySide), vec![main; 3]);
    }

    #[test]
    fn a_translation_is_kept_under_a_name_every_system_takes() {
        let file = r#"{"translation":{"id":"A/B: c","name":"N","language":"en"},"verses":[{"book_num":1,"chapter":1,"verse":1,"text":"x"}]}"#;
        let (name, bytes) = prepare("x.bible.json", file.as_bytes()).unwrap();
        assert_eq!(name, "A-B- c.bible.json");
        assert_eq!(SourceFileType::of(&name), Some(SourceFileType::Bible));
        assert_eq!(
            formats::read(&bytes, &name).unwrap().translation.id,
            "A/B: c"
        );
    }

    #[test]
    fn a_translation_is_known_by_its_content_where_its_name_says_nothing() {
        let json = br#"{"translation":{"id":"ONE"},"verses":[{"book_num":1,"chapter":1,"verse":1,"text":"x"}]}"#;
        let xml = br#"<osis><osisText osisIDWork="TWO"><div type="book" osisID="Gen"><chapter osisID="Gen.1"><verse osisID="Gen.1.1">x</verse></chapter></div></osisText></osis>"#;
        let name_of =
            |name: &str, bytes: &[u8]| prepare_if_bible(name, bytes).unwrap().map(|(name, _)| name);
        assert_eq!(name_of("x.json", json).as_deref(), Some("ONE.bible.json"));
        assert!(name_of("Two.xml", xml).is_some());
        assert_eq!(name_of("x.json", b"{}"), None);
        assert_eq!(name_of("a.song", json), None);
        assert_eq!(name_of("songs.zip", b"PK nothing"), None);
        assert!(prepare_if_bible("x.bible.json", b"{}").is_err());
    }

    /// Whether the catalogue is still right.
    #[tokio::test]
    #[ignore = "fetches every translation from eBible.org"]
    async fn every_translation_of_the_catalogue_can_be_fetched() {
        for entry in catalogue::ENTRIES {
            let file = download(entry).await.expect(entry.id);
            let name = format!("{}_usfm.zip", entry.slug);
            let (name, kept) = prepare(&name, &file).expect(entry.id);
            let bible = formats::read(&kept, &name).unwrap();
            assert_eq!(bible.translation.id, entry.id);
            assert_eq!(bible.books().len(), 66, "{}", entry.id);
        }
    }
}
