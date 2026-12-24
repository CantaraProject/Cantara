//! Presentations made with other programs: PowerPoint's and OpenDocument's.
//!
//! Such a file is treated the way a PDF is — each of its pages is a slide of
//! the service — with one thing a PDF does not have: something may happen on a
//! page before it is turned. See `docs/specs/0010-office-presentations.md`.
//!
//! # How a page gets onto the screen
//!
//! Drawing is left to a library in the page (`assets/office_viewer.js`), which
//! knows shapes, fonts and tables and nothing of animations. This module reads
//! the animations, and takes every page apart so that what moves can be drawn
//! by itself: [`Deck::layered`] is the same presentation with one slide for
//! each [`Layer`](timeline::Layer). The rest is CSS — see [`timeline`].
//!
//! # A step is a slide
//!
//! Every step of a page is a slide of its own in the running presentation,
//! `service.pptx#page=3&step=2`. Going on to the next effect is therefore
//! nothing else than going on to the next slide, for a remote as much as for
//! the arrow key — and whatever follows the presentation, on the network or
//! through a server, follows its effects without having heard of them.

mod expression;
pub mod merge;
mod odf;
pub mod ooxml;
pub mod package;
pub mod timeline;
mod timing;
pub mod viewer;

use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use timeline::Page;

/// Why a presentation cannot be shown.
#[derive(Debug, thiserror::Error)]
pub enum OfficeError {
    #[error("the file could not be read: {0}")]
    File(#[from] std::io::Error),
    #[error("this is no archive: {0}")]
    Archive(#[from] zip::result::ZipError),
    #[error("{0} is missing from the file")]
    Missing(String),
    #[error("{0} cannot be read")]
    Unreadable(String),
    #[error("{part} cannot be read: {why}")]
    Xml { part: String, why: String },
    #[error("the file holds no presentation")]
    NotAPresentation,
    #[error("the file is larger than a presentation should be")]
    TooLarge,
}

/// A presentation that has been read.
#[derive(Debug, PartialEq)]
pub struct Deck {
    /// Of a slide, in whatever unit the file counts in: only the ratio is used,
    /// and, for a PowerPoint file, the size in EMU.
    pub width: f64,
    pub height: f64,
    /// The pages that are shown. Hidden ones are left out.
    pub pages: Vec<Page>,
    /// The same file with a slide for each layer of each page, in the order of
    /// the pages. This, and never the file itself, is what is drawn.
    pub layered: Arc<[u8]>,
}

impl Deck {
    pub fn read(bytes: &[u8], format: Format) -> Result<Deck, OfficeError> {
        let deck = match format {
            Format::Ooxml => ooxml::read(bytes),
            Format::Odf => odf::read(bytes),
        }?;
        if deck.pages.is_empty() {
            return Err(OfficeError::NotAPresentation);
        }
        Ok(deck)
    }
}

/// The two formats there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Ooxml,
    Odf,
}

/// The endings of the files this module reads.
pub const SUFFIXES: [&str; 7] = [".pptx", ".ppsx", ".pptm", ".ppsm", ".potx", ".odp", ".otp"];

impl Format {
    /// What a file is, by its name. A place in the file may follow it.
    pub fn of(path: &str) -> Option<Format> {
        let name = path.to_lowercase();
        let suffix_of = |name: &str| SUFFIXES.iter().find(|suffix| name.ends_with(*suffix));
        // A name may have a `#` in it too, so the whole is looked at first.
        let suffix = suffix_of(&name).or_else(|| suffix_of(name.rsplit_once('#')?.0))?;
        Some(match *suffix {
            ".odp" | ".otp" => Format::Odf,
            _ => Format::Ooxml,
        })
    }
}

/// A place in a presentation: what a slide of the service refers to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    pub path: String,
    /// Counted from one, as in a PDF, and among the pages that are shown.
    pub page: usize,
    /// How often the operator has gone on since the page was turned to.
    pub step: usize,
}

impl Place {
    /// Reads `file.pptx#page=3&step=1`; `None` for anything that is not a
    /// place in a presentation.
    pub fn of(address: &str) -> Option<Place> {
        Format::of(address)?;
        let (path, fragment) = address.rsplit_once('#')?;
        let number = |name: &str| {
            fragment
                .split('&')
                .find_map(|part| part.strip_prefix(name)?.parse::<usize>().ok())
        };
        Some(Place {
            path: path.to_string(),
            page: number("page=")?.max(1),
            step: number("step=").unwrap_or(0),
        })
    }

    pub fn address(&self) -> String {
        format!("{}#page={}&step={}", self.path, self.page, self.step)
    }

    /// Whether `other` shows the same page, at whatever step.
    pub fn same_page(&self, other: &Place) -> bool {
        self.path == other.path && self.page == other.page
    }
}

/// The address of one layer of a page, for whoever needs it as a picture.
pub fn layer_address(path: &str, page: usize, layer: usize) -> String {
    format!("{path}#page={page}&layer={layer}")
}

/// The addresses of all layers of the page `place` is on. None, if the file
/// cannot be read.
#[cfg(feature = "network")]
pub fn layers_of(place: &Place) -> Vec<String> {
    let layers = deck(&place.path)
        .and_then(|deck| Some(deck.pages.get(place.page.checked_sub(1)?)?.layers.len()))
        .unwrap_or_default();
    (0..layers)
        .map(|layer| layer_address(&place.path, place.page, layer))
        .collect()
}

/// The inverse of [`layer_address`]: path, page and layer.
#[cfg(any(test, feature = "network"))]
pub fn layer_of(address: &str) -> Option<(String, usize, usize)> {
    let (_, layer) = address.rsplit_once("&layer=")?;
    let place = Place::of(address)?;
    Some((place.path, place.page, layer.parse().ok()?))
}

/// What says that a file is still the one that was read.
type Stamp = (Option<std::time::SystemTime>, u64);

/// The presentations that have been read. Taking one apart is quick, but the
/// slides of it are asked for on every step.
#[derive(Default)]
struct Known {
    decks: HashMap<String, Remembered>,
    /// Counts up with every use, so that the one not used for longest can be
    /// told.
    uses: u64,
}

struct Remembered {
    stamp: Stamp,
    /// `None` for a file that cannot be shown, so that it is not tried again.
    deck: Option<Arc<Deck>>,
    used: u64,
}

/// How many bytes of presentations are kept. More than any service has, and
/// less than a library that was looked through from end to end would come to.
const MOST_KEPT: usize = 512 * 1024 * 1024;

impl Known {
    fn get(&mut self, path: &str, stamp: Stamp) -> Option<Option<Arc<Deck>>> {
        self.uses += 1;
        let known = self
            .decks
            .get_mut(path)
            .filter(|known| known.stamp == stamp)?;
        known.used = self.uses;
        Some(known.deck.clone())
    }

    fn keep(&mut self, path: &str, stamp: Stamp, deck: Option<Arc<Deck>>, most: usize) {
        self.uses += 1;
        let used = self.uses;
        self.decks
            .insert(path.to_string(), Remembered { stamp, deck, used });
        let size = |known: &Remembered| known.deck.as_ref().map_or(0, |deck| deck.layered.len());
        while self.decks.values().map(size).sum::<usize>() > most {
            let oldest = self
                .decks
                .iter()
                .filter(|(_, known)| size(known) > 0 && known.used != used)
                .min_by_key(|(_, known)| known.used)
                .map(|(path, _)| path.clone());
            let Some(oldest) = oldest else { break };
            self.decks.remove(&oldest);
        }
    }
}

static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(|| Mutex::new(Known::default()));

/// The presentation at `path`, read if it has not been, or has changed since.
/// `None`, with a line in the log, for one that cannot be shown.
pub fn deck(path: &str) -> Option<Arc<Deck>> {
    let stamp = stamp_of(path)?;
    let known = KNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(path, stamp);
    if let Some(deck) = known {
        return deck;
    }
    let deck = read(path).map(Arc::new);
    KNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .keep(path, stamp, deck.clone(), MOST_KEPT);
    deck
}

/// What [`deck`] does, without keeping it: for going through a library.
pub fn read(path: &str) -> Option<Deck> {
    let format = Format::of(path)?;
    match bytes_of(path)
        .map_err(OfficeError::File)
        .and_then(|bytes| Deck::read(&bytes, format))
    {
        Ok(deck) => Some(deck),
        Err(why) => {
            log::warn!("The presentation {path} cannot be shown: {why}");
            None
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn stamp_of(path: &str) -> Option<Stamp> {
    let facts = std::fs::metadata(Path::new(path)).ok()?;
    Some((facts.modified().ok(), facts.len()))
}

#[cfg(not(target_arch = "wasm32"))]
fn bytes_of(path: &str) -> std::io::Result<Vec<u8>> {
    std::fs::read(Path::new(path))
}

/// In a browser a file is in the program's own memory, where nothing says when
/// it was changed; there is not enough of it to be worth asking for more than
/// its length.
#[cfg(target_arch = "wasm32")]
fn stamp_of(path: &str) -> Option<Stamp> {
    let length = crate::logic::settings::RepositoryType::web_file_length(path)?;
    Some((None, length as u64))
}

#[cfg(target_arch = "wasm32")]
fn bytes_of(path: &str) -> std::io::Result<Vec<u8>> {
    crate::logic::settings::RepositoryType::web_read_file(path)
        .ok_or_else(|| std::io::ErrorKind::NotFound.into())
}

/// The file itself, for the export.
pub fn file(path: &str) -> Option<Vec<u8>> {
    bytes_of(path)
        .inspect_err(|why| log::warn!("{path} cannot be read: {why}"))
        .ok()
}

/// The address of a slide, if it shows a place in a presentation.
pub fn place_of(content: &cantara_songlib::slides::SlideContent) -> Option<Place> {
    match content {
        cantara_songlib::slides::SlideContent::SimplePicture(picture) => {
            Place::of(&crate::logic::presentation::get_picture_path(picture))
        }
        _ => None,
    }
}

/// The slides of a chapter as somebody counts them who sees them: every step
/// of a page is a slide, but not one that is turned to. Each range is what
/// belongs to one page.
pub fn pages_among(slides: &[cantara_songlib::slides::Slide]) -> Vec<std::ops::Range<usize>> {
    let mut pages: Vec<std::ops::Range<usize>> = Vec::with_capacity(slides.len());
    let mut before: Option<Place> = None;
    for (index, slide) in slides.iter().enumerate() {
        let place = place_of(&slide.slide_content);
        let goes_on = matches!(
            (&before, &place),
            (Some(before), Some(place)) if place.same_page(before) && place.step == before.step + 1
        );
        match pages.last_mut() {
            Some(page) if goes_on => page.end = index + 1,
            _ => pages.push(index..index + 1),
        }
        before = place;
    }
    pages
}

#[cfg(test)]
mod tests;
