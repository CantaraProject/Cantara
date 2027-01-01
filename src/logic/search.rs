//! Finding an element of the library.
//!
//! Two things are searched, and they are searched differently: the *name* of an
//! element fuzzily, its *text* by words. Why, and what a song's text actually
//! is, is written at [`search_source_files`] and [`index_text`].
//!
//! The text of every element is held in an index that
//! [`refresh_search_cache`] fills after the library has been scanned, so that
//! typing never waits for a file to be read or a PDF to be parsed. While it is
//! being filled, a search finds the names, and the texts that are in it so far.

use crate::logic::hymnals::{self, Reference};
use crate::logic::library_progress::Progress;
use crate::logic::parallel::map_beside_the_window;
use crate::logic::song_directory::{self, Hymnary};
use crate::logic::sourcefiles::{SourceFile, SourceFileType, read_source_file};
use cantara_songlib::exporter::text::{TextSettings, text_from_song};
use fuzzy_matcher::FuzzyMatcher;
use fuzzy_matcher::skim::SkimMatcherV2;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

// What the index holds of every element, keyed by file path. Shared rather than
// copied out: a search looks at all of them with every letter.
static INDEX: OnceLock<Mutex<HashMap<PathBuf, Arc<Indexed>>>> = OnceLock::new();

// How many times the index has begun to be filled. Only the latest fills it.
static FILLINGS: AtomicU64 = AtomicU64::new(0);

// How many are at it now.
static FILLING: AtomicUsize = AtomicUsize::new(0);

// Dedicated cache for per-page PDF text, keyed by "{path}#page={N}" strings.
static PDF_PAGE_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn index() -> &'static Mutex<HashMap<PathBuf, Arc<Indexed>>> {
    INDEX.get_or_init(|| Mutex::new(HashMap::new()))
}

/// A named stretch of an element's text: a verse of a song, whatever stands
/// under a heading of a markdown document, a page of a PDF.
///
/// What a result list needs in order to say *where* it found something. A line
/// of lyrics on its own is not an answer to "which song was that" — the reader
/// wants to know it is the second verse, and the mockup this was built from
/// says so in the corner of every hit.
#[derive(Clone, PartialEq, Debug)]
pub struct Section {
    /// Where it begins in the indexed text, counted in `char`s.
    pub start: usize,
    /// What to call it, as a user would say it.
    ///
    /// Translated when the index is built rather than when a result is drawn,
    /// which is why changing the program's language shows through here only
    /// after the next scan of the library.
    pub label: String,
}

/// The section `position` falls in: the last one that begins at or before it.
fn label_at(sections: &[Section], position: usize) -> Option<String> {
    sections
        .iter()
        .rev()
        .find(|section| section.start <= position)
        .map(|section| section.label.clone())
}

fn pdf_page_cache() -> &'static Mutex<HashMap<String, String>> {
    PDF_PAGE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Drops everything the index holds.
///
/// Only the tests need this: in the app [`refresh_search_cache`] brings the
/// index up to date whenever the library is scanned, but the tests
/// share one process and have to start from a known state.
#[cfg(test)]
pub fn invalidate_search_cache() {
    if let Ok(mut map) = index().lock() {
        map.clear();
    }
    if let Some(m) = PDF_PAGE_CACHE.get()
        && let Ok(mut map) = m.lock()
    {
        map.clear();
    }
}

/// How many pages a PDF has, for the detail view's paging.
#[cfg(not(target_arch = "wasm32"))]
pub fn pdf_page_count(path: &std::path::Path) -> Option<u32> {
    lopdf::Document::load(path)
        .ok()
        .map(|doc| doc.get_pages().len() as u32)
}

/// The web build has no file system to read the document from.
#[cfg(target_arch = "wasm32")]
pub fn pdf_page_count(_path: &std::path::Path) -> Option<u32> {
    None
}

/// The text of one page of a PDF, if the index already holds it.
///
/// Desktop only — the web build has no path to look the document up by and
/// goes through `extract_pdf_page_text_from_bytes` instead — a `wasm32`-only
/// function, so it is named here rather than linked.
///
/// Never parses the document: this is called while a presentation is running,
/// where a pause of a second would be on the screen for everyone to see.
/// [`refresh_search_cache`] is what fills the page index.
#[cfg(not(target_arch = "wasm32"))]
pub fn extract_pdf_page_text(path: &std::path::Path, page_number: u32) -> Option<String> {
    let cache_key = format!("{}#page={}", path.display(), page_number);
    if let Ok(map) = pdf_page_cache().lock() {
        map.get(&cache_key).cloned()
    } else {
        None
    }
}

/// Extracts plain text from a specific page of a PDF stored in the web VFS (WASM only).
/// `path_key` is the VFS path used for caching; results are stored in `PDF_PAGE_CACHE`.
#[cfg(target_arch = "wasm32")]
pub fn extract_pdf_page_text_from_bytes(
    bytes: &[u8],
    page_number: u32,
    path_key: &str,
) -> Option<String> {
    let cache_key = format!("{path_key}#page={page_number}");
    if let Ok(map) = pdf_page_cache().lock()
        && let Some(cached) = map.get(&cache_key)
    {
        return Some(cached.clone());
    }
    let doc = lopdf::Document::load_mem(bytes).ok()?;
    let text = doc.extract_text(&[page_number]).ok()?;
    if let Ok(mut map) = pdf_page_cache().lock() {
        map.insert(cache_key, text.clone());
    }
    Some(text)
}

/// What the index holds of one element.
#[derive(Default)]
struct Indexed {
    text: String,
    /// The text as the search matches against it, see [`fold`].
    folded: String,
    sections: Vec<Section>,
    /// The hymnals a song says it is in. As the song has them: what a hymnal is
    /// called is looked up when somebody searches, so that a newer list of
    /// hymnals needs no new scan.
    references: Vec<Reference>,
}

impl Indexed {
    fn new(text: String, sections: Vec<Section>, references: Vec<Reference>) -> Indexed {
        Indexed {
            folded: fold(&text),
            text,
            sections,
            references,
        }
    }
}

/// What a file contributes to the index.
///
/// A song is *not* indexed as it lies on disk. Its file is a score: YAML keys,
/// Lilypond note groups, ABC headers — none of which anyone searches for, all
/// of which produce hits that look like noise ("d4" matches half the library).
/// The song library can write a song out as plain text, and that is what goes
/// into the index instead: the title and the verses in singing order, which is
/// exactly what a user has in mind when they remember a line and want the song.
///
/// Anything that cannot be parsed as a song falls back to its raw contents —
/// a broken file is still better searched than not searched at all.
///
/// A PDF contributes nothing here: it is the one format whose text has to be
/// parsed out of it, which is far too slow to do while someone is typing, and
/// [`index_pdf`] does it during the scan instead.
fn index_text(file: &SourceFile) -> Option<Indexed> {
    match file.file_type {
        SourceFileType::Song => {
            let content = read_source_file(file).ok()?;
            // A file that will not parse is still indexed, as itself. There is
            // nothing to say about where in it a hit sits, though — its blocks
            // are YAML keys rather than verses.
            let song = crate::logic::export::song_from_content(file.file_name(), &content).ok();
            let references = song
                .as_ref()
                .map(hymnals::references_of)
                .unwrap_or_default();
            let (text, sections) = song
                .as_ref()
                .and_then(lyrics_of)
                .unwrap_or((content, Vec::new()));
            Some(Indexed::new(text, sections, references))
        }
        SourceFileType::Markdown => {
            let content = read_source_file(file).ok()?;
            let sections = markdown_sections(&content);
            Some(Indexed::new(content, sections, Vec::new()))
        }
        SourceFileType::Presentation => {
            // Not kept: a library is gone through once, and few of its
            // presentations are shown.
            let deck = crate::logic::office::read(&file.path.to_string_lossy())?;
            let mut text = String::new();
            let mut sections = Vec::new();
            for (index, page) in deck.pages.iter().enumerate() {
                sections.push(Section {
                    start: text.chars().count(),
                    label: rust_i18n::t!("search.page", number => index + 1).to_string(),
                });
                text.push_str(&page.text);
                text.push('\n');
            }
            Some(Indexed::new(text, sections, Vec::new()))
        }
        _ => None,
    }
}

/// What one file of the library contributes to the two indexes: the text the
/// search matches against, and — for a PDF — the text of each of its pages,
/// keyed as [`PDF_PAGE_CACHE`] holds them.
type IndexedFile = (Option<Indexed>, Vec<(String, String)>);

/// What one PDF contributes to both indexes: the text of each of its pages,
/// keyed as the page index holds them, and all of it as one text for the
/// search.
///
/// The document is parsed *once* for both. It used to be loaded and walked
/// twice per scan — once to fill the page index the presenter console reads
/// from, once more for the search index — which on a library of scanned
/// scores is the single most expensive thing the program does.
#[cfg(not(target_arch = "wasm32"))]
fn index_pdf(path: &std::path::Path) -> IndexedFile {
    let Ok(document) = lopdf::Document::load(path) else {
        return (None, Vec::new());
    };

    let path_str = path.display().to_string();
    let mut pages: Vec<(String, String)> = Vec::new();
    // Which page each stretch of the joined text came from, so a hit can say
    // where in the document it is. Built here because this is the only place
    // that still knows: once the pages are joined the boundaries are gone.
    let mut sections: Vec<Section> = Vec::new();
    let mut offset = 0;
    for number in document.get_pages().keys().copied() {
        match document.extract_text(&[number]) {
            Ok(text) => {
                sections.push(Section {
                    start: offset,
                    label: rust_i18n::t!("search.page", number => number).to_string(),
                });
                // …plus the newline the pages are joined with.
                offset += text.chars().count() + 1;
                pages.push((format!("{path_str}#page={number}"), text));
            }
            Err(error) => {
                log::debug!("Text extraction failed for page {number} of {path_str}: {error}")
            }
        }
    }

    if pages.is_empty() {
        return (None, pages);
    }
    let text = pages
        .iter()
        .map(|(_, text)| text.as_str())
        .collect::<Vec<&str>>()
        .join("\n");
    (Some(Indexed::new(text, sections, Vec::new())), pages)
}

/// The lyrics of a song file, as plain text, and which verse each passage of
/// them belongs to.
fn lyrics_of(song: &cantara_songlib::song::Song) -> Option<(String, Vec<Section>)> {
    let text = text_from_song(song, &TextSettings::default()).ok()?;
    let sections = song_sections(song, &text);
    Some((text, sections))
}

/// Which verse each passage of a song's exported text belongs to.
///
/// [`text_from_song`] writes the title, then every part that has lyrics in
/// singing order, separated by blank lines — so the blocks of the text and the
/// parts line up one for one. That is checked rather than assumed: a part whose
/// own lyrics contain a blank line would shift every block after it, and a
/// verse labelled "Refrain" is worse than a verse labelled nothing at all.
///
/// A refrain sung after each verse is several blocks and gets a section each,
/// because the reader is being told where in the *song as it is sung* the line
/// sits.
fn song_sections(song: &cantara_songlib::song::Song, text: &str) -> Vec<Section> {
    let parts: Vec<&cantara_songlib::song::SongPart> = song
        .ordered_parts()
        .into_iter()
        .filter(|part| {
            part.lyrics_for(None, song.default_language.as_deref())
                .is_some()
        })
        .collect();

    let blocks = blocks_of(text);
    // The first block is the title, which is not a part; anything else means
    // the text is not shaped the way this expects.
    if blocks.len() != parts.len() + 1 {
        return Vec::new();
    }

    blocks
        .into_iter()
        .skip(1)
        .zip(parts)
        .map(|((start, _), part)| Section {
            start,
            label: crate::logic::detail::part_label(song, part),
        })
        .collect()
}

/// Where each block of a text begins and ends, in `char`s.
///
/// A block is what a blank line separates: a verse of a song, a paragraph of a
/// document. This is what a passage is cut along, so that a hit is shown as the
/// verse it belongs to rather than as forty characters either side of a word.
fn blocks_of(text: &str) -> Vec<(usize, usize)> {
    let mut blocks: Vec<(usize, usize)> = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    let mut offset = 0;

    for line in text.split_inclusive('\n') {
        let length = line.chars().count();
        let content = line.trim_end_matches(['\n', '\r']);
        if content.trim().is_empty() {
            blocks.extend(open.take());
        } else {
            let (start, _) = open.unwrap_or((offset, offset));
            open = Some((start, offset + content.chars().count()));
        }
        offset += length;
    }

    blocks.extend(open);
    blocks
}

/// The headings of a markdown document, and where what stands under each of
/// them begins.
///
/// A document is not divided into verses, but it is divided into what its
/// author headed — and "under *Der Predigttext*" is the same kind of answer to
/// "where was this found" that a verse number is for a song.
fn markdown_sections(text: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut offset = 0;

    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            let heading = trimmed.trim_start_matches('#').trim();
            if !heading.is_empty() {
                sections.push(Section {
                    start: offset,
                    label: heading.to_string(),
                });
            }
        }
        offset += line.chars().count();
    }

    sections
}

/// Reads every file of the library into the index.
#[cfg(test)]
pub fn refresh_search_cache(source_files: &[SourceFile]) {
    Filling::begin().fill(source_files, &Progress::default());
}

/// The index being filled. From [`begin`](Self::begin) until this is dropped a
/// search reads no file itself: they are all on their way.
pub struct Filling {
    number: u64,
}

impl Filling {
    /// Whatever was still filling the index gives up.
    pub fn begin() -> Filling {
        FILLING.fetch_add(1, Ordering::SeqCst);
        Filling {
            number: FILLINGS.fetch_add(1, Ordering::SeqCst) + 1,
        }
    }

    fn is_latest(&self) -> bool {
        FILLINGS.load(Ordering::SeqCst) == self.number
    }

    /// Reads every file of the library, one step of `progress` for each.
    ///
    /// Each is put into the index as soon as it has been read, so that it can
    /// be found while the others are still to come. The reading and the parsing
    /// happen outside the lock, so a search is never blocked by them. The files
    /// are independent of one another and read a handful at a time; see
    /// [`crate::logic::parallel`].
    pub fn fill(self, source_files: &[SourceFile], progress: &Progress) {
        progress.expect(source_files.len());

        // Documents last: one of them takes as long as a hundred songs.
        let mut files: Vec<&SourceFile> = source_files.iter().collect();
        files.sort_by_key(|file| {
            matches!(
                file.file_type,
                SourceFileType::Pdf | SourceFileType::Presentation
            )
        });

        let pages: Vec<Vec<String>> = map_beside_the_window(&files, |file| {
            if !self.is_latest() {
                return Vec::new();
            }
            let (indexed, pages) = index_file(file);
            let keys = pages.iter().map(|(key, _)| key.clone()).collect();
            if !self.is_latest() {
                return Vec::new();
            }
            match indexed {
                Some(indexed) => {
                    store(file, indexed);
                }
                // What was there is of a file that cannot be read any more.
                None => {
                    if let Ok(mut map) = index().lock() {
                        map.remove(&file.path);
                    }
                }
            }
            if !pages.is_empty()
                && let Ok(mut map) = pdf_page_cache().lock()
            {
                map.extend(pages);
            }
            progress.step();
            keys
        });

        // What belongs to a repository the user has removed does not stay
        // behind.
        if !self.is_latest() {
            return;
        }
        let paths: HashSet<&PathBuf> = source_files.iter().map(|file| &file.path).collect();
        if let Ok(mut map) = index().lock() {
            map.retain(|path, _| paths.contains(path));
        }
        // The web build caches the single page it is shown, see
        // `extract_pdf_page_text_from_bytes`, and none are read here.
        if cfg!(not(target_arch = "wasm32"))
            && let Ok(mut map) = pdf_page_cache().lock()
        {
            let keys: HashSet<&String> = pages.iter().flatten().collect();
            map.retain(|key, _| keys.contains(key));
        }
    }
}

impl Drop for Filling {
    fn drop(&mut self) {
        FILLING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What one file contributes. The web build parses no document: a page of one
/// is read when it is shown.
fn index_file(file: &SourceFile) -> IndexedFile {
    #[cfg(not(target_arch = "wasm32"))]
    if file.file_type == SourceFileType::Pdf {
        return index_pdf(&file.path);
    }
    (index_text(file), Vec::new())
}

/// Indexes a song or a document again after it has been changed here, without
/// waiting for the next scan.
pub fn refresh_entry(file: &SourceFile) {
    if let Some(indexed) = index_text(file) {
        store(file, indexed);
    }
}

/// Puts what one element contributes into the index.
fn store(file: &SourceFile, indexed: Indexed) -> Arc<Indexed> {
    let indexed = Arc::new(indexed);
    if let Ok(mut map) = index().lock() {
        map.insert(file.path.clone(), indexed.clone());
    }
    indexed
}

/// What the index holds of a file.
///
/// A file that has not been indexed yet is read on the spot — except while the
/// index is being filled, which will come to it, and except for a PDF or a
/// presentation: parsing one takes long enough to be felt between two
/// keystrokes.
fn indexed(source_file: &SourceFile) -> Option<Arc<Indexed>> {
    if let Ok(map) = index().lock()
        && let Some(known) = map.get(&source_file.path)
    {
        return Some(known.clone());
    }

    if matches!(
        source_file.file_type,
        SourceFileType::Pdf | SourceFileType::Presentation
    ) || FILLING.load(Ordering::SeqCst) > 0
    {
        return None;
    }

    Some(store(source_file, index_text(source_file)?))
}

/// A passage of an element's text that matched, ready to be shown.
#[derive(Clone, PartialEq, Debug)]
pub struct Excerpt {
    /// The passage itself: the verse, paragraph or page the match sits in,
    /// whole wherever that is short enough to read at a glance.
    pub text: String,
    /// Which characters of `text` matched, as positions in `char`s.
    pub highlights: Vec<usize>,
    /// What part of the element this is — `"Strophe 1"`, the heading it stands
    /// under, `"Seite 3"`. `None` where the element has no such structure.
    pub label: Option<String>,
    /// Whether the passage begins in the middle of its block, because the block
    /// was too long to show whole. The list draws an ellipsis where it does.
    pub cut_before: bool,
    /// The same at the end.
    pub cut_after: bool,
}

impl Excerpt {
    /// The distinct pieces of text that matched, longest first.
    ///
    /// The positions say which characters of the passage matched, which is all
    /// a plain rendering needs. A passage rendered as markdown is HTML by the
    /// time it is drawn and the positions no longer point at anything — so the
    /// words themselves are handed on instead. Longest first so that a longer
    /// match is marked before a shorter one it contains.
    pub fn matched_words(&self) -> Vec<String> {
        let characters: Vec<char> = self.text.chars().collect();
        let mut words: Vec<String> = Vec::new();
        let mut run = String::new();

        for index in 0..=characters.len() {
            if index < characters.len() && self.highlights.contains(&index) {
                run.push(characters[index]);
            } else if !run.is_empty() {
                if !words.contains(&run) {
                    words.push(run.clone());
                }
                run.clear();
            }
        }

        words.sort_by_key(|word| std::cmp::Reverse(word.chars().count()));
        words
    }
}

/// One element the search found.
#[derive(Clone, PartialEq, Debug)]
pub struct SearchResult {
    pub source_file: SourceFile,
    /// Which characters of the element's name matched, as positions in `char`s.
    /// Empty when the name did not match and only the content did.
    pub title_highlights: Vec<usize>,
    /// The passage that matched, when the hit came from the content.
    pub excerpt: Option<Excerpt>,
    /// The place in a hymnal that was searched for: "EG 258".
    pub hymnal: Option<String>,
    /// How well this hit fits the query. Higher is better; only meaningful in
    /// comparison with the other results of the same search.
    pub score: i64,
}

/// How much a hit in the name outweighs a hit in the text.
///
/// Someone who types a title wants that song, not the twelve others that
/// happen to quote it — and a title hit is the more precise statement, since
/// the name is short and the text is long.
const TITLE_WEIGHT: i64 = 1000;

/// The score of a song at the place in a hymnal that was searched for. Above
/// any name: the letters of "EG 1" are in many a name by accident.
const HYMNAL_SCORE: i64 = i64::MAX;

/// The score every content hit gets, before the bonus for matching more words.
const CONTENT_BASE_SCORE: i64 = 100;

/// How much of a block is shown when the block is too long to show whole, in
/// characters: this much before the hit and twice as much after it.
///
/// Only a document runs into this. A verse is a verse and is shown entire,
/// which is the point of cutting along blocks in the first place.
const EXCERPT_CONTEXT: usize = 120;

/// The longest passage shown whole, in characters.
///
/// A result list is read by glancing down it. Roughly a short paragraph is what
/// can be taken in that way; a page-long section of a sermon in every one of
/// ten results is a wall of text with the answer somewhere in it.
const MAX_EXCERPT: usize = 480;

/// Searches the library for `query`.
///
/// Names are matched *fuzzily*: the characters of the query have to turn up in
/// the name in order, but not next to each other, so "amzgrace" and "amazing g"
/// both find "Amazing Grace" and a typo does not send the user back to the
/// keyboard. Each hit carries a score, and the list is ordered by it.
///
/// The text of an element is matched by words instead. A fuzzy match over a
/// whole song would succeed for practically every song — the letters of any
/// short query can be found scattered through a page of lyrics — so this looks
/// for every word of the query, in any order, which is what someone half
/// remembering a line actually needs.
///
/// A query naming a place in a hymnal, "EG 258", finds the song that is there
/// before anything else. See [`crate::logic::hymnals`].
#[cfg(test)]
pub fn search_source_files(source_files: &[SourceFile], query: &str) -> Vec<SearchResult> {
    search_while(source_files, query, || true).unwrap_or_default()
}

/// Searches the library for `query`, see above, for as long as `wanted` says
/// so: with the next letter nobody waits for this answer any more, and `None`
/// is what comes back.
///
/// The elements are looked at several at a time. Not for the window to call
/// itself: in a large library this takes longer than it may stand still.
pub fn search_while(
    source_files: &[SourceFile],
    query: &str,
    wanted: impl Fn() -> bool + Sync,
) -> Option<Vec<SearchResult>> {
    let query = query.trim();
    if query.is_empty() {
        return Some(Vec::new());
    }
    let directory = song_directory::current();
    let search = Search {
        query,
        matcher: SkimMatcherV2::default(),
        words: query.split_whitespace().map(fold).collect(),
        places: hymnals::places_named_by(query, &directory.hymnaries),
        hymnaries: &directory.hymnaries,
    };

    // Handed out in pieces: one element alone is too little work for that.
    const PIECE: usize = 64;
    let pieces: Vec<&[SourceFile]> = source_files.chunks(PIECE).collect();
    let found = map_beside_the_window(&pieces, |piece| {
        let mut found = Vec::new();
        for file in *piece {
            if !wanted() {
                break;
            }
            found.extend(search.find_in(file));
        }
        found
    });
    if !wanted() {
        return None;
    }

    // Best first; among equally good hits the alphabet decides, so the list
    // does not reshuffle itself for no visible reason.
    let mut results: Vec<SearchResult> = found.into_iter().flatten().collect();
    results.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.source_file.name.cmp(&b.source_file.name))
    });
    Some(results)
}

/// What is searched for, prepared once for all elements.
struct Search<'a> {
    query: &'a str,
    matcher: SkimMatcherV2,
    words: Vec<String>,
    places: Vec<Reference>,
    hymnaries: &'a [Hymnary],
}

impl Search<'_> {
    fn find_in(&self, source_file: &SourceFile) -> Option<SearchResult> {
        // A whole Bible is not an element to be added or shown on its own.
        if source_file.file_type == SourceFileType::Bible {
            return None;
        }
        let result = |score| SearchResult {
            source_file: source_file.clone(),
            title_highlights: Vec::new(),
            excerpt: None,
            hymnal: None,
            score,
        };

        if !self.places.is_empty()
            && source_file.file_type == SourceFileType::Song
            && let Some(indexed) = indexed(source_file)
            && let Some(found) = hymnals::at_one_of(&indexed.references, &self.places)
        {
            return Some(SearchResult {
                hymnal: Some(format!(
                    "{} {}",
                    hymnals::short_name(self.hymnaries, &found.hymnary),
                    found.number
                )),
                ..result(HYMNAL_SCORE)
            });
        }

        if let Some((score, indices)) = self.matcher.fuzzy_indices(&source_file.name, self.query) {
            return Some(SearchResult {
                title_highlights: indices,
                ..result(score * TITLE_WEIGHT)
            });
        }

        let searchable = matches!(
            source_file.file_type,
            SourceFileType::Song
                | SourceFileType::Markdown
                | SourceFileType::Pdf
                | SourceFileType::Presentation
        );
        if !searchable {
            return None;
        }

        let indexed = indexed(source_file)?;
        let (excerpt, matched_words) = content_match(&indexed, &self.words)?;
        Some(SearchResult {
            excerpt: Some(excerpt),
            ..result(CONTENT_BASE_SCORE * matched_words as i64)
        })
    }
}

/// Lower-cases a text, one character per character.
///
/// `str::to_lowercase` is not usable here, because for a few characters it
/// returns more than one — Turkish `İ` becomes `i` followed by a combining dot
/// — and every position after such a character would be off by one. The
/// excerpt and its highlights are cut out of the *original* text by position,
/// so a shift there does not merely mislead the highlighting, it can index
/// past the end of the text and bring the program down.
///
/// Where a character has no single-character lower case, the first character
/// of its expansion is used, which is the letter itself; the mark that would
/// have followed is not something anyone types into the search field.
fn fold(text: &str) -> String {
    text.chars()
        .map(|character| character.to_lowercase().next().unwrap_or(character))
        .collect()
}

/// Whether the character at `at` begins a word.
fn starts_word(text: &[char], at: usize) -> bool {
    at == 0 || !text[at - 1].is_alphanumeric()
}

/// The first position, in bytes, at which `needle` begins a word in `haystack`.
///
/// A word of the query may be cut short — someone typing `wretc` is on their
/// way to `wretch` and should see the song before they get there — but it has
/// to *begin* where a word begins. Without that, `he` is found inside `the`
/// and a two-letter query brings back the whole library.
fn find_word(haystack: &str, needle: &str) -> Option<usize> {
    let first = needle.chars().next()?;
    let mut from = 0;
    while let Some(found) = haystack[from..].find(needle) {
        let at = from + found;
        let begins = haystack[..at]
            .chars()
            .next_back()
            .is_none_or(|before| !before.is_alphanumeric());
        if begins {
            return Some(at);
        }
        from = at + first.len_utf8();
    }
    None
}

/// Looks for every word of the query in the text of an element and cuts out the
/// passage around the first of them.
///
/// Returns the passage and how many of the words were found — all of them, or
/// nothing: a query is a description of one line, and a text that holds only
/// half of its words is not that line.
fn content_match(indexed: &Indexed, words: &[String]) -> Option<(Excerpt, usize)> {
    // Where each word turns up. One occurrence per word is enough to place the
    // excerpt; the rest are found again below, inside it. Most texts are done
    // with here, which is why nothing is taken apart before.
    let mut hits: Vec<usize> = Vec::with_capacity(words.len());
    for needle in words {
        hits.push(find_word(&indexed.folded, needle)?);
    }
    let first = hits.into_iter().min()?;
    let first = indexed.folded[..first].chars().count();

    let content = indexed.text.as_str();
    let original: Vec<char> = content.chars().collect();
    let haystack: Vec<char> = indexed.folded.chars().collect();
    debug_assert_eq!(haystack.len(), original.len());

    // The block the hit sits in — the verse, the paragraph — rather than a
    // fixed number of characters either side of it, which cuts lines in half
    // and leaves the reader to guess at the rest.
    let (block_start, block_end) = blocks_of(content)
        .into_iter()
        .find(|(from, to)| (*from..*to).contains(&first))
        .unwrap_or((0, original.len()));

    // …unless the block is a page of prose, in which case only the part of it
    // around the hit is shown and the list says so with an ellipsis.
    let (start, end) = if block_end - block_start > MAX_EXCERPT {
        (
            first.saturating_sub(EXCERPT_CONTEXT).max(block_start),
            (first + EXCERPT_CONTEXT * 2).min(block_end),
        )
    } else {
        (block_start, block_end)
    };
    let cut_before = start > block_start;
    let cut_after = end < block_end;
    let label = label_at(&indexed.sections, first);
    let excerpt: String = original[start..end].iter().collect();

    // Highlight every occurrence of every word that falls inside the excerpt,
    // not just the one that placed it. Whether a word begins is asked of the
    // whole text rather than of the cut-out passage, so that a word the cut
    // happens to run through is not mistaken for one starting at the edge.
    let excerpt_lower = &haystack[start..end];
    let mut highlights: Vec<usize> = Vec::new();
    for needle in words {
        let needle: Vec<char> = needle.chars().collect();
        if needle.is_empty() {
            continue;
        }
        for offset in 0..excerpt_lower.len() {
            if starts_word(&haystack, start + offset)
                && excerpt_lower[offset..].starts_with(&needle)
            {
                highlights.extend(offset..offset + needle.len());
            }
        }
    }
    highlights.sort_unstable();
    highlights.dedup();

    Some((
        Excerpt {
            text: excerpt,
            highlights,
            label,
            cut_before,
            cut_after,
        },
        words.len(),
    ))
}

/// Marks every occurrence of `needles` in the *text* of `html`.
///
/// A markdown passage is shown rendered, and by then the positions the search
/// recorded point into the source rather than into what is on screen — a `#`
/// that became an `<h2>` has moved everything after it. So the words are found
/// again in the rendered HTML, which is what the reader is actually looking at.
///
/// Only text is searched: inside a tag is where the attributes are, and a match
/// in a `href` would be marked with a `<mark>` in the middle of the tag,
/// wrecking the document. Nothing is escaped or unescaped — the needles come
/// from the passage's own text, so an entity in the HTML simply fails to match,
/// which loses a highlight rather than producing a wrong one.
pub fn highlight_in_html(html: &str, needles: &[String]) -> String {
    let needles: Vec<&String> = needles.iter().filter(|word| !word.is_empty()).collect();
    if needles.is_empty() {
        return html.to_string();
    }

    let characters: Vec<char> = html.chars().collect();
    let lowered: Vec<char> = fold(html).chars().collect();
    let folded: Vec<Vec<char>> = needles
        .iter()
        .map(|word| fold(word).chars().collect())
        .collect();

    let mut result = String::with_capacity(html.len());
    let mut index = 0;
    let mut in_tag = false;

    while index < characters.len() {
        match characters[index] {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ => {}
        }

        let found = (!in_tag && characters[index] != '>')
            .then(|| {
                folded
                    .iter()
                    .find(|needle| lowered[index..].starts_with(needle))
                    .map(|needle| needle.len())
            })
            .flatten();

        match found {
            Some(length) => {
                result.push_str("<mark class=\"search-highlight\">");
                result.extend(&characters[index..index + length]);
                result.push_str("</mark>");
                index += length;
            }
            None => {
                result.push(characters[index]);
                index += 1;
            }
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::sourcefiles::{SourceFile, SourceFileType};
    use std::path::PathBuf;

    fn file(name: &str, path: &str, file_type: SourceFileType) -> SourceFile {
        SourceFile {
            name: name.to_string(),
            path: PathBuf::from(path),
            file_type,
            md5_hash: None,
            relative_path: None,
        }
    }

    /// A search of `content` alone.
    fn content_match(
        content: &str,
        words: &[String],
        sections: &[Section],
    ) -> Option<(Excerpt, usize)> {
        let indexed = Indexed::new(content.to_string(), sections.to_vec(), Vec::new());
        super::content_match(&indexed, words)
    }

    fn song(name: &str, path: &str) -> SourceFile {
        file(name, path, SourceFileType::Song)
    }

    /// A folder of songs, each with the tags given.
    fn songs_with(folder: &std::path::Path, songs: &[(&str, &[(&str, &str)])]) -> Vec<SourceFile> {
        songs
            .iter()
            .map(|(title, tags)| {
                let mut yml = format!("version: 0.1\ntitle: {title}\ntags:\n  author: Somebody\n");
                for (tag, value) in *tags {
                    yml.push_str(&format!("  {tag}: \"{value}\"\n"));
                }
                yml.push_str(
                    "parts:\n- type: stanza\n  contents:\n  - type: lyrics\n    content: |\n      La la la\n",
                );
                let path = folder.join(format!("{title}.song.yml"));
                std::fs::write(&path, yml).unwrap();
                song(title, &path.to_string_lossy())
            })
            .collect()
    }

    fn found(library: &[SourceFile], query: &str) -> Vec<(String, Option<String>)> {
        search_source_files(library, query)
            .into_iter()
            .map(|result| (result.source_file.name, result.hymnal))
            .collect()
    }

    #[test]
    fn a_song_is_found_by_its_number_in_a_hymnal() {
        let _one_at_a_time = one_search_at_a_time();
        invalidate_search_cache();
        let folder = tempfile::tempdir().unwrap();
        let library = songs_with(
            folder.path(),
            &[
                ("Erstes", &[("reference.de-eg", "1")]),
                ("Zehntes", &[("reference.de-eg", "10")]),
                ("Anderes", &[("reference.de-gl", "1")]),
                // Has every character of the query, in order.
                ("Er Geht 1", &[]),
            ],
        );
        let first = ("Erstes".to_string(), Some("EG 1".to_string()));

        // Before the library was indexed, and from the index.
        for _ in 0..2 {
            assert_eq!(
                found(&library, "EG 1"),
                [first.clone(), ("Er Geht 1".to_string(), None)]
            );
            assert_eq!(found(&library, "de-eg 1")[0], first);
            assert_eq!(
                found(&library, "GL I 1")[0],
                ("Anderes".to_string(), Some("GL 1".to_string()))
            );
            assert!(
                !found(&library, "EG 2")
                    .iter()
                    .any(|(_, hymnal)| hymnal.is_some())
            );
            refresh_search_cache(&library);
        }
    }

    #[test]
    fn a_number_that_was_changed_is_found_at_once() {
        let _one_at_a_time = one_search_at_a_time();
        let folder = tempfile::tempdir().unwrap();
        let library = songs_with(folder.path(), &[("Lied", &[("reference.de-eg", "1")])]);
        refresh_search_cache(&library);
        songs_with(folder.path(), &[("Lied", &[("reference.de-eg", "2")])]);
        refresh_entry(&library[0]);

        assert!(found(&library, "EG 1").is_empty());
        assert_eq!(found(&library, "EG 2").len(), 1);
    }

    /// The point of the fuzzy match: a name is found without being spelled out
    /// in full, and a slip of the finger does not cost the hit.
    #[test]
    fn a_name_is_found_without_being_typed_out() {
        let library = vec![song("Amazing Grace", "testfiles/Amazing Grace.song")];

        for query in ["amazing grace", "amazing", "amzgrace", "AmGr"] {
            let results = search_source_files(&library, query);
            assert_eq!(results.len(), 1, "'{query}' should find the song");
            assert!(
                !results[0].title_highlights.is_empty(),
                "'{query}' should be a name match"
            );
        }
    }

    /// A query that shares no letters with anything finds nothing — a fuzzy
    /// match must still be able to say no.
    #[test]
    fn a_query_that_fits_nothing_finds_nothing() {
        let library = vec![song("Amazing Grace", "testfiles/Amazing Grace.song")];

        assert!(search_source_files(&library, "xylophon").is_empty());
    }

    /// The name is the stronger statement, so it comes first even when another
    /// song quotes the words in its text.
    /// One test at a time, where the search cache is concerned.
    ///
    /// The index is a handful of global maps and `refresh_search_cache`
    /// **clears** them before filling them. Rust runs tests in parallel, so a
    /// test that filled the cache with a PDF's pages and then read it back was
    /// racing every other test in this module: one of them calls
    /// `invalidate_search_cache`, another refreshes the cache with a single
    /// markdown file, and either wipes what the first was about to look at.
    ///
    /// It failed on macOS and nowhere else, which is what a scheduling race
    /// looks like from the outside — the code is the same on all three, only
    /// the interleaving differs. Left alone it would have gone on failing
    /// occasionally, on one platform, for reasons having nothing to do with
    /// searching.
    ///
    /// The same treatment `ONE_HELPER_AT_A_TIME` gives the network tests, for
    /// the same reason: a global cannot be shared by tests that run at once.
    static ONE_SEARCH_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Takes the lock above, and keeps it for as long as the guard lives.
    ///
    /// A poisoned lock means another search test panicked. The guard is still
    /// what serialises this one, so it is taken either way — the alternative
    /// is one genuine failure turning every other test in the module red.
    fn one_search_at_a_time() -> std::sync::MutexGuard<'static, ()> {
        ONE_SEARCH_AT_A_TIME
            .lock()
            .unwrap_or_else(|held| held.into_inner())
    }

    #[test]
    fn a_name_match_outranks_a_content_match() {
        let _one_at_a_time = one_search_at_a_time();
        invalidate_search_cache();
        let library = vec![
            song(
                "Alas, and Did My Savior Bleed",
                "testfiles/Alas, and Did My Savior Bleed.song",
            ),
            song("Amazing Grace", "testfiles/Amazing Grace.song"),
        ];

        let results = search_source_files(&library, "amazing");

        assert!(!results.is_empty());
        assert_eq!(results[0].source_file.name, "Amazing Grace");
        assert!(!results[0].title_highlights.is_empty());
    }

    /// What a song contributes to the index is its lyrics, not its file: the
    /// YAML keys and the Lilypond notes of the score must not be searchable,
    /// or every second query would hit them.
    #[test]
    fn a_song_is_indexed_as_lyrics_rather_than_as_its_file() {
        let _one_at_a_time = one_search_at_a_time();
        invalidate_search_cache();
        let indexed = index_text(&song("Amazing Grace", "testfiles/Amazing Grace.song.yml"))
            .expect("the song can be read")
            .text;

        assert!(
            indexed.contains("Amazing grace, How sweet the sound"),
            "the lyrics belong in the index, got: {indexed}"
        );
        assert!(
            !indexed.contains("version:") && !indexed.contains("\\breathe"),
            "neither the YAML keys nor the notation belong in it, got: {indexed}"
        );
    }

    /// Following from that: a search for a note group finds nothing, while a
    /// search for a line of the lyrics finds the song.
    #[test]
    fn the_notation_is_not_searchable_but_the_lyrics_are() {
        let _one_at_a_time = one_search_at_a_time();
        invalidate_search_cache();
        let library = vec![song("Amazing Grace", "testfiles/Amazing Grace.song.yml")];

        let lyrics = search_source_files(&library, "wretch like me");
        assert_eq!(lyrics.len(), 1, "a line of the lyrics should find the song");
        assert!(
            lyrics[0].excerpt.is_some(),
            "a hit in the text should come with the passage it was found in"
        );

        assert!(
            search_source_files(&library, "breathe").is_empty(),
            "a Lilypond command should not be searchable"
        );
    }

    /// The words of a query may be scattered over the line, and they may be in
    /// any order — someone half remembering a line does not remember its
    /// grammar.
    #[test]
    fn the_words_of_a_query_are_found_in_any_order() {
        let _one_at_a_time = one_search_at_a_time();
        invalidate_search_cache();
        let library = vec![song("Amazing Grace", "testfiles/Amazing Grace.song.yml")];

        assert_eq!(search_source_files(&library, "wretch sound").len(), 1);
        // …but every word has to be there.
        assert!(search_source_files(&library, "wretch banana").is_empty());
    }

    /// The passage that is shown carries the positions of what matched, so the
    /// list can pick them out without searching the text again.
    #[test]
    fn a_passage_knows_which_characters_matched() {
        let (excerpt, matched) =
            content_match("Amazing grace, how sweet the sound", &[fold("sweet")], &[])
                .expect("the word is in the text");

        assert_eq!(matched, 1);
        let highlighted: String = excerpt
            .text
            .chars()
            .enumerate()
            .filter(|(index, _)| excerpt.highlights.contains(index))
            .map(|(_, character)| character)
            .collect();
        assert_eq!(highlighted, "sweet");
    }

    /// A hit is shown as the block it sits in — the whole verse, not the words
    /// either side of the match. A line on its own says nothing about which
    /// song it is from; the verse around it does.
    #[test]
    fn a_passage_is_the_whole_verse_it_was_found_in() {
        let verse = "Amazing grace, how sweet the sound\n\
                     That saved a wretch like me\n\
                     I once was lost but now am found\n\
                     Was blind, but now I see";
        let content = format!("Amazing Grace\n\n{verse}\n\nTwas grace that taught my heart");

        let (excerpt, _) =
            content_match(&content, &[fold("wretch")], &[]).expect("the word is in the text");

        assert_eq!(excerpt.text, verse);
        assert!(
            !excerpt.cut_before && !excerpt.cut_after,
            "a verse is shown whole"
        );
    }

    /// …but a block that is a page of prose is not a verse, and ten of those
    /// in a result list is a wall of text. That one is cut, and says so.
    #[test]
    fn a_passage_too_long_to_read_at_a_glance_is_cut() {
        let content = format!("{} wretch {}", "wort ".repeat(200), "wort ".repeat(200));

        let (excerpt, _) =
            content_match(&content, &[fold("wretch")], &[]).expect("the word is in the text");

        assert!(excerpt.text.chars().count() < content.chars().count());
        assert!(excerpt.text.contains("wretch"));
        assert!(
            excerpt.cut_before && excerpt.cut_after,
            "the reader is told it was cut"
        );
    }

    /// And it says *where* it was found. Which is the whole point of the
    /// sections: "Strophe 1" is what turns a quoted line into an answer.
    #[test]
    fn a_passage_says_which_section_it_came_from() {
        let sections = vec![
            Section {
                start: 0,
                label: "Strophe 1".to_string(),
            },
            Section {
                start: 20,
                label: "Refrain".to_string(),
            },
        ];

        let (excerpt, _) =
            content_match("kurze zeile\n\nspäter das wort", &[fold("wort")], &sections)
                .expect("the word is in the text");

        assert_eq!(excerpt.label.as_deref(), Some("Refrain"));
    }

    /// The verses of a song are found in its exported text, so a hit can be
    /// labelled with the verse it belongs to rather than with nothing.
    #[test]
    fn a_song_hit_is_labelled_with_its_verse() {
        let _one_at_a_time = one_search_at_a_time();
        invalidate_search_cache();
        let library = vec![song("Amazing Grace", "testfiles/Amazing Grace.song.yml")];

        let results = search_source_files(&library, "wretch like me");

        let excerpt = results[0].excerpt.as_ref().expect("a hit in the text");
        assert!(
            excerpt.label.is_some(),
            "the hit should say which verse it is in, got {excerpt:?}"
        );
    }

    /// A markdown document is divided by what its author headed.
    #[test]
    fn a_document_is_divided_by_its_headings() {
        let sections = markdown_sections("Vorwort\n\n## Der Predigttext\n\nEs steht geschrieben\n");

        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].label, "Der Predigttext");
        assert!(
            label_at(&sections, 0).is_none(),
            "what stands before the first heading is under no heading"
        );
        assert_eq!(label_at(&sections, 40).as_deref(), Some("Der Predigttext"));
    }

    /// Blank lines are what divide a text, and the pieces have to be found
    /// where they really are — the passage is cut out of the original by
    /// position.
    #[test]
    fn a_text_is_divided_at_its_blank_lines() {
        let text = "eins\nzwei\n\nvier\n";

        let blocks = blocks_of(text);

        assert_eq!(blocks.len(), 2);
        let cut = |(from, to): (usize, usize)| {
            text.chars().skip(from).take(to - from).collect::<String>()
        };
        assert_eq!(cut(blocks[0]), "eins\nzwei");
        assert_eq!(cut(blocks[1]), "vier");
    }

    /// A rendered passage is HTML by the time it is drawn, so what matched is
    /// found again in it — but only in the text. A match inside a tag would put
    /// a `<mark>` in the middle of an attribute and wreck the document.
    #[test]
    fn what_matched_is_marked_in_the_rendered_text_only() {
        let html = r#"<p>Eine <a href="https://gnade.example">Gnade</a></p>"#;

        let marked = highlight_in_html(html, &["gnade".to_string()]);

        assert!(
            marked.contains(">Eine <"),
            "the untouched text stays as it was"
        );
        assert!(
            marked.contains("<mark class=\"search-highlight\">Gnade</mark>"),
            "the word in the text is marked, got: {marked}"
        );
        assert!(
            marked.contains(r#"href="https://gnade.example""#),
            "the link must not have been rewritten, got: {marked}"
        );
    }

    /// The words are taken from the passage itself, so that a rendering which
    /// no longer lines up with the recorded positions can still be marked.
    #[test]
    fn a_passage_can_say_what_matched_in_words() {
        let excerpt = Excerpt {
            text: "Amazing grace".to_string(),
            highlights: vec![0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12],
            label: None,
            cut_before: false,
            cut_after: false,
        };

        assert_eq!(excerpt.matched_words(), vec!["Amazing", "grace"]);
    }

    /// A word of the query has to start where a word starts. Without that,
    /// two letters of a half-typed query are found inside every second word
    /// of the library and the result list is noise.
    #[test]
    fn a_word_is_found_at_the_start_of_a_word_only() {
        assert!(
            content_match("how sweet the sound", &[fold("he")], &[]).is_none(),
            "'he' must not be found inside 'the'"
        );
        assert!(
            content_match("how sweet the sound", &[fold("the")], &[]).is_some(),
            "'the' is a word of the text"
        );
    }

    /// …but it may stop short of the end, or the list would stay empty until
    /// the last letter of a word has been typed.
    #[test]
    fn a_word_of_the_query_may_be_half_typed() {
        for query in ["s", "swe", "sweet"] {
            assert!(
                content_match("how sweet the sound", &[fold(query)], &[]).is_some(),
                "'{query}' should find 'sweet'"
            );
        }
    }

    /// Lower-casing must not move any character: the passage and the positions
    /// of what matched in it are cut out of the original text by position, and
    /// `İ` lower-cases to *two* characters.
    ///
    /// Before this, the mismatch shifted the highlights and could index past
    /// the end of the text.
    #[test]
    fn a_character_whose_lower_case_is_longer_does_not_shift_the_passage() {
        let content = format!("{} Amazing grace", "İ".repeat(50));
        let content = content.as_str();
        assert_eq!(fold(content).chars().count(), content.chars().count());
        assert!(
            content.to_lowercase().chars().count() > content.chars().count(),
            "the fixture no longer reproduces the mismatch"
        );

        let (excerpt, _) =
            content_match(content, &[fold("grace")], &[]).expect("the word is in the text");

        let highlighted: String = excerpt
            .text
            .chars()
            .enumerate()
            .filter(|(index, _)| excerpt.highlights.contains(index))
            .map(|(_, character)| character)
            .collect();
        assert_eq!(highlighted, "grace");
    }

    /// The search is indifferent to case in both directions.
    #[test]
    fn case_does_not_matter_in_the_content() {
        let (excerpt, _) =
            content_match("Amazing GRACE", &[fold("Grace")], &[]).expect("the word is in the text");

        assert!(excerpt.text.contains("GRACE"));
        assert!(!excerpt.highlights.is_empty());
    }

    #[test]
    fn search_markdown_content() {
        let _one_at_a_time = one_search_at_a_time();
        invalidate_search_cache();
        let sf = file("example", "testfiles/example.md", SourceFileType::Markdown);

        let results = search_source_files(&[sf], "slide");

        assert!(!results.is_empty(), "Should find markdown file by content");
    }

    #[test]
    fn search_returns_markdown_title_match() {
        let sf = file("example", "testfiles/example.md", SourceFileType::Markdown);

        let results = search_source_files(&[sf], "example");

        assert!(!results.is_empty(), "Should find markdown file by title");
        assert!(
            !results[0].title_highlights.is_empty(),
            "Should be a title match"
        );
    }

    /// Found by what is written on its slides, and in either format.
    #[test]
    fn a_presentation_is_found_by_its_words() {
        let _one_at_a_time = one_search_at_a_time();
        for path in ["testfiles/Animated.pptx", "testfiles/Animated.odp"] {
            invalidate_search_cache();
            let sf = file("Slides", path, SourceFileType::Presentation);
            refresh_search_cache(std::slice::from_ref(&sf));
            assert!(
                !search_source_files(std::slice::from_ref(&sf), "thanksgiving").is_empty(),
                "{path}"
            );
            assert!(
                search_source_files(&[sf], "unfindable").is_empty(),
                "{path}"
            );
        }
    }

    #[test]
    fn search_pdf_content() {
        let _one_at_a_time = one_search_at_a_time();
        // This PDF fixture is expected to have no extractable text; it should not produce matches.
        invalidate_search_cache();
        let sf = file("Example", "testfiles/Example.pdf", SourceFileType::Pdf);

        let results = search_source_files(&[sf], "unfindable");

        assert!(
            results.is_empty(),
            "PDFs without extractable text should not produce search results"
        );
    }

    #[test]
    fn search_pdf_with_text() {
        let _one_at_a_time = one_search_at_a_time();
        // MultiPage.pdf has pages with embedded text ("Page 1", "Page 2", "Page 3").
        // Query "page 2" contains a space+digit so it matches the content but not the
        // filename "MultiPage" (which would only match the bare word "page").
        let sf = file("MultiPage", "testfiles/MultiPage.pdf", SourceFileType::Pdf);
        // PDF content search requires the index to be filled first: nothing
        // parses a document while the user is typing.
        invalidate_search_cache();
        refresh_search_cache(std::slice::from_ref(&sf));

        let results = search_source_files(&[sf], "page 2");

        assert!(
            !results.is_empty(),
            "PDF with embedded text should produce search results"
        );
        assert!(
            results[0].title_highlights.is_empty(),
            "Should be a content match, not a title match"
        );
    }

    #[test]
    fn refresh_cache_includes_markdown() {
        let _one_at_a_time = one_search_at_a_time();
        let sf = file("example", "testfiles/example.md", SourceFileType::Markdown);
        invalidate_search_cache();
        refresh_search_cache(std::slice::from_ref(&sf));

        let content = indexed(&sf).map(|indexed| indexed.text.clone());

        assert!(content.is_some(), "Markdown content should be cached");
        assert!(
            content.unwrap().contains("slide"),
            "Markdown content should contain 'slide'"
        );
    }

    #[test]
    fn refresh_cache_includes_pdf_text() {
        let _one_at_a_time = one_search_at_a_time();
        // MultiPage.pdf has embedded text ("Page 1", "Page 2", "Page 3") across its pages.
        let sf = file("MultiPage", "testfiles/MultiPage.pdf", SourceFileType::Pdf);
        invalidate_search_cache();
        refresh_search_cache(std::slice::from_ref(&sf));

        let content = indexed(&sf).map(|indexed| indexed.text.clone());

        assert!(
            content.is_some(),
            "PDF content should be cached after refresh"
        );
        assert!(
            content.unwrap().contains("Page"),
            "Cached PDF content should contain 'Page'"
        );
    }

    /// A word is looked for at every place, also right behind one that was
    /// inside another word.
    #[test]
    fn a_word_is_found_behind_one_that_only_looks_like_it() {
        assert_eq!(find_word("anana ana", "ana"), Some(0));
        assert_eq!(find_word("banana ana", "ana"), Some(7));
        assert_eq!(find_word("über-äther", "äther"), Some(6));
        assert_eq!(find_word("xää ä", "ä"), Some(6));
        assert_eq!(find_word("text", ""), None);
    }

    #[test]
    fn a_search_nobody_waits_for_is_given_up() {
        let library = [song("Lied", "nowhere/Lied.song")];
        assert!(search_while(&library, "lied", || false).is_none());
        assert_eq!(
            search_while(&library, "lied", || true).map(|found| found.len()),
            Some(1)
        );
    }

    /// While the index is being filled a search finds what is in it, and does
    /// not read the rest itself.
    #[test]
    fn a_search_does_not_wait_for_the_index() {
        let _one_at_a_time = one_search_at_a_time();
        invalidate_search_cache();
        let library = [song("Amazing Grace", "testfiles/Amazing Grace.song.yml")];

        let filling = Filling::begin();
        assert!(search_source_files(&library, "wretch").is_empty());
        assert_eq!(search_source_files(&library, "amazing").len(), 1);

        let progress = Progress::default();
        filling.fill(&library, &progress);
        assert_eq!(search_source_files(&library, "wretch").len(), 1);
        let now = progress.now().unwrap();
        assert_eq!((now.done, now.total), (1, 1));
    }

    /// What is overtaken by a newer scan must not put the old library back.
    #[test]
    fn only_the_latest_scan_fills_the_index() {
        let _one_at_a_time = one_search_at_a_time();
        invalidate_search_cache();
        let old = song("Amazing Grace", "testfiles/Amazing Grace.song.yml");
        let new = file("example", "testfiles/example.md", SourceFileType::Markdown);

        let overtaken = Filling::begin();
        Filling::begin().fill(std::slice::from_ref(&new), &Progress::default());
        overtaken.fill(std::slice::from_ref(&old), &Progress::default());

        let map = index().lock().unwrap();
        assert!(map.contains_key(&new.path) && !map.contains_key(&old.path));
    }
}
