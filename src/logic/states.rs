//! Runtime state and presentation navigation types used by UI components.
//!
//! This module intentionally contains only in-memory state representations and
//! navigation behavior. Persistent application configuration is implemented in
//! [`crate::logic::settings`].

use dioxus::prelude::Signal;
// What [`LibraryRefresh::request`] needs.
use dioxus::prelude::{ReadableExt, WritableExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::{
    language::{SlideLanguages, StatedLanguages},
    settings::{PresentationDesign, SelectionSidebarType, SlideTimerSettings, SlideTransition},
    song_options::SongOptions,
    sourcefiles::{SourceFile, SourceFileType},
    timer::Timestamp,
};
use crate::logic::settings::{AfterLastSlide, SlideSettings};
use crate::logic::unknown::readable_part;
use cantara_songlib::slides::Slide;

#[derive(Clone)]
pub struct RuntimeInformation {
    pub language: String,
}

/// Whether the reader reached the about page from inside Cantara.
///
/// The about page's way out goes back where the reader came from, and the
/// obvious way to ask that — the navigator's `can_go_back` — is the wrong one.
/// On the web it reports the *browser's* history, which contains whatever the
/// tab was showing before Cantara: the page is an address people link to, so a
/// visitor arriving from a chat message would be sent back to the chat
/// message, out of the program altogether. That is not a hypothetical; it is
/// what the browser test found.
///
/// So the door records that it was used. Set where the about page is opened
/// from, read where it is left. In a context provided by `App` because the two
/// are different pages, and the one that reads it is mounted after the one
/// that wrote it has gone.
#[derive(Clone, Copy)]
pub struct AboutEntryState {
    pub from_inside: Signal<bool>,
}

/// Which kind of element the library list is showing.
///
/// Held by `App` rather than by the two views that draw the list, for two
/// reasons. The selection view and the detail view show the *same* list, and a
/// user who was looking through the PDFs in one of them is still looking
/// through the PDFs after switching to the other — a signal owned by a view
/// would start over at whatever it was initialised with every time that view
/// mounts. And the detail view mounts constantly: opening an element writes
/// the element's identifier into the address, which is a route change, which
/// re-creates the view. That is what threw the list back to the songs the
/// moment a picture or a PDF was opened.
#[derive(Clone, Copy)]
pub struct LibraryFilterState {
    pub active: Signal<SelectionSidebarType>,
}

/// Asks for the library to be read again.
///
/// The scan reacts to the configured repositories, which is right for the case
/// it was built for: a folder is added, so its files appear. It cannot see a
/// change *inside* a folder, and there is now one thing that makes those — the
/// editor, which creates files and moves them between repositories. A song
/// written into a folder that Cantara is already watching would otherwise not
/// show up until the program was restarted.
///
/// A counter rather than a flag: two operations in quick succession each move
/// it, and nothing has to reset it.
#[derive(Clone, Copy)]
pub struct LibraryRefresh {
    generation: Signal<u64>,
}

impl LibraryRefresh {
    /// Builds the trigger. There is one, provided at the top of the program.
    pub fn new() -> LibraryRefresh {
        LibraryRefresh {
            generation: Signal::new(0),
        }
    }

    /// Reads the counter, which is how the scan subscribes to it.
    pub fn generation(&self) -> u64 {
        (self.generation)()
    }

    /// Asks for a fresh scan.
    ///
    /// The desktop asks after changing a folder (see
    /// [`crate::components::element_creation`]); every build asks after a
    /// change has reached a server (see [`crate::logic::server::pending`]).
    pub fn request(&mut self) {
        let next = *self.generation.peek() + 1;
        self.generation.set(next);
    }
}

impl Default for LibraryRefresh {
    fn default() -> Self {
        LibraryRefresh::new()
    }
}

/// The kind of element the library list starts on: whichever the user has put
/// at the top of the sidebar.
///
/// The sidebar can be reordered by dragging, and the top button is what a user
/// means by "the one I work with" — starting on the songs regardless was only
/// ever the order the buttons happened to be declared in.
pub fn first_sidebar_type(order: &[SelectionSidebarType]) -> SelectionSidebarType {
    order
        .first()
        .copied()
        .or_else(|| {
            crate::logic::settings::default_sidebar_order()
                .first()
                .copied()
        })
        .unwrap_or(SelectionSidebarType::Songs)
}

/// This struct represents a selected item
#[derive(Clone, PartialEq, Debug)]
pub struct SelectedItemRepresentation {
    /// The source file of the selected item
    pub source_file: SourceFile,

    /// The [`PresentationDesign`] as an option. If [`None`], the default one
    /// is used.
    pub presentation_design_option: Option<PresentationDesign>,

    /// The [PresentationDesign] as an option. If [None], the default [PresentationDesign] will be used.
    pub slide_settings_option: Option<SlideSettings>,

    /// The design the network stream shows this element in, where it is not
    /// the one on the wall. [None] falls back to the service's general choice,
    /// and that in turn to the projection's own — a phone showing the same
    /// thing as the projector is the ordinary case and costs nothing.
    pub stream_design_option: Option<PresentationDesign>,

    /// The same, for how this element is divided into slides on a phone. A
    /// congregation reading from their own screens can be given the whole
    /// verse while the wall goes two lines at a time.
    pub stream_slide_settings_option: Option<SlideSettings>,

    /// Optional inline markdown content for spontaneous markdown text.
    /// When set, this content is used instead of reading from the source file path.
    pub inline_markdown: Option<String>,

    /// Optional timer settings for automatic slide advance. If [None], no timer is used.
    pub timer_settings_option: Option<SlideTimerSettings>,

    /// The transition effect for this selection. Uses the default (Fade) when not set.
    pub transition_effect: SlideTransition,

    /// Which pages of a PDF to show, as the user wrote it — `1-3+6`.
    ///
    /// Kept as the text rather than as the parsed selection so that the field
    /// shows back what was typed, including a pattern that is half-written or
    /// wrong. It is read by [`crate::logic::pdf_pages::PageSelection::parse`]
    /// where the slides are made; empty, which is the ordinary case, is every
    /// page. Means nothing for an element that is not a PDF.
    pub pdf_pages: String,

    /// How a video element is meant to be played. Means nothing for an element
    /// that is not a video.
    pub video_settings: VideoSettings,

    /// Which verses and languages of a song are shown, and whether as notes.
    /// Means nothing for an element that is not a song.
    pub song_options: SongOptions,

    /// The passage of the Bible this element is, with its text. [`None`] for
    /// everything that is not one.
    pub bible: Option<std::sync::Arc<crate::logic::bible::Passage>>,

    /// What a running order written by a later Cantara says about the element
    /// that this one has no name for, to be written back.
    pub unknown: crate::logic::unknown::Unknown,
}

/// How a video in the running order is played.
///
/// Both of these are the service's choice about *this* element, so they live
/// here beside the timer and the PDF page selection rather than in the
/// presentation design: the same video in two services is played differently,
/// and two videos in one service usually are too.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct VideoSettings {
    /// Whether it starts as soon as the slide is reached, rather than waiting
    /// to be started.
    ///
    /// On by default. A video that has to be started by hand once it is already
    /// on the wall is a pause in front of the congregation, and the operator
    /// who wanted that pause can turn this off.
    pub autostart: bool,

    /// Whether it begins again when it reaches the end.
    ///
    /// Off by default: most videos in a service are shown once and then handed
    /// back to the person leading it. Looping is for the ones that are
    /// background — a scene under the welcome, a countdown before the start.
    pub looping: bool,
}

impl Default for VideoSettings {
    fn default() -> Self {
        VideoSettings {
            autostart: true,
            looping: false,
        }
    }
}

impl SelectedItemRepresentation {
    pub fn new_with_sourcefile(source_file: SourceFile) -> Self {
        SelectedItemRepresentation {
            source_file,
            presentation_design_option: None,
            slide_settings_option: None,
            stream_design_option: None,
            stream_slide_settings_option: None,
            inline_markdown: None,
            timer_settings_option: None,
            transition_effect: SlideTransition::default(),
            pdf_pages: String::new(),
            video_settings: VideoSettings::default(),
            song_options: SongOptions::default(),
            bible: None,
            unknown: Default::default(),
        }
    }

    /// An element of a given kind at a given path, with nothing chosen for it.
    ///
    /// For tests, and here rather than in each of them: an element written out
    /// field by field has to be revisited by everyone who adds a field, which
    /// is the friction that keeps a field out of the place it belongs. A test
    /// that is *about* an unusual combination still says so in its own words.
    #[cfg(test)]
    pub fn for_test(
        name: &str,
        path: &str,
        file_type: crate::logic::sourcefiles::SourceFileType,
    ) -> Self {
        use std::path::PathBuf;

        Self::new_with_sourcefile(SourceFile {
            name: name.to_string(),
            path: PathBuf::from(path),
            file_type,
            md5_hash: None,
            relative_path: None,
        })
    }
}

/// A running presentation that holds all state needed to display and navigate slides.
///
/// This struct is shared between the presentation window and the presenter console
/// via a `Signal<Vec<RunningPresentation>>` context. On desktop, each window runs
/// a separate VirtualDom, so changes are synchronized via a polling loop (see
/// `PresentationPage` and `PresenterConsolePage`).
///
/// ## Scroll position and `eq_ignoring_scroll`
///
/// The `markdown_scroll_position` field is synced separately by `MarkdownSlideComponent`
/// using its own dedicated polling loop. To prevent scroll updates from triggering
/// full component re-renders or interfering with slide navigation, the cross-window
/// sync loops compare presentations using [`eq_ignoring_scroll`](Self::eq_ignoring_scroll)
/// rather than the derived `PartialEq`. Slide navigation methods (`next_slide`,
/// `previous_slide`, `jump_to`) automatically reset the scroll position to 0.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct RunningPresentation {
    pub presentation: Vec<SlideChapter>,
    pub position: Option<RunningPresentationPosition>,
    /// Whether the presentation is currently showing a black screen
    pub is_black_screen: bool,
    /// The resolution of the presentation screen in pixels (width, height).
    /// Defaults to 1920x1080 (16:9) when no monitor info is available.
    #[serde(default = "default_presentation_resolution")]
    pub presentation_resolution: (u32, u32),
    /// The current DOM `scrollTop` value for markdown slides, synchronized between
    /// the presentation window and the presenter console preview. This field is
    /// excluded from [`eq_ignoring_scroll`](Self::eq_ignoring_scroll) comparisons
    /// and is synced by a dedicated polling loop in `MarkdownSlideComponent`.
    #[serde(default)]
    pub markdown_scroll_position: f64,
    /// The size the presentation is actually laid out at, in CSS pixels, as
    /// the presentation window measures it.
    ///
    /// Not the same as [`presentation_resolution`](Self::presentation_resolution),
    /// which is the monitor in *physical* pixels: a screen at 150% scaling
    /// lays a window out at two thirds of that. The console's preview has to
    /// use this number, or its text breaks in different places from the screen
    /// the audience is looking at — and a preview that breaks its lines
    /// somewhere else is not a preview.
    ///
    /// `None` until the presentation window has measured itself; the monitor's
    /// size stands in until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation_layout: Option<(f64, f64)>,

    /// Where the video on the current slide stands, and what it has been told
    /// to do. Means nothing while the slide is not a video.
    #[serde(default)]
    pub video: VideoPlayback,

    /// When the presentation arrived at the chapter it is in.
    ///
    /// What a monitor view's chapter timer counts from: how long the sermon
    /// has run, how long this song has been going on. `None` before the
    /// presentation has started, and for one restored from a session that did
    /// not record it.
    ///
    /// It lives here, travelling with the presentation, rather than being
    /// measured by each view for itself. A view that started its own clock
    /// would restart the sermon at zero every time a browser showing it was
    /// reloaded, and two monitors in the same building would disagree by
    /// however long their connections differ. One number, published like
    /// everything else, has neither problem.
    ///
    /// Set in exactly one place — see [`RunningPresentation::moved`] — so that
    /// the next way of changing the position that gets added cannot forget it.
    #[serde(default)]
    pub chapter_entered_at: Option<Timestamp>,
}

/// The state of the video on the current slide, shared by every window showing
/// the presentation.
///
/// This lives here, on the running presentation, rather than in the component
/// that holds the `<video>` element, because more than one window holds one:
/// the projection the room is looking at and the presenter console in front of
/// the operator. A pause pressed in the console has to stop the projection, and
/// that only works if the two are looking at the same value.
///
/// # Commands and reports
///
/// The fields fall into two kinds, and keeping them apart is what makes the
/// synchronisation between windows work at all:
///
/// * **Commands** — [`playing`](Self::playing), [`muted`](Self::muted),
///   [`volume`](Self::volume) and [`seek_to`](Self::seek_to). These change when
///   somebody presses something, which is rarely. Every window applies them.
/// * **A report** — [`position`](Self::position), which the window that is
///   actually playing writes several times a second so that the console's
///   scrubber can follow and the network stream knows where the service is.
///
/// Only the commands take part in [`RunningPresentation::eq_ignoring_scroll`].
/// If the report did too, the two windows would consider themselves out of step
/// several times a second and push their whole state at one another — which is
/// exactly the trap the markdown scroll position is kept out of, one field up.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct VideoPlayback {
    /// Whether the video should be running.
    pub playing: bool,

    /// Whether the sound is off. Separate from *which window* makes the sound,
    /// which is [`crate::logic::video::AudioOwner`] and is a property of the
    /// machine rather than of the presentation.
    pub muted: bool,

    /// How loud, from 0.0 to 1.0.
    pub volume: f64,

    /// Where the operator has asked the video to jump to, in seconds, and a
    /// count of how many times they have asked.
    ///
    /// The count is what makes a repeated seek to the same second work: jumping
    /// twice to 0:30 is two commands, and without it the second would look
    /// identical to the first and be ignored. It is also what tells a window
    /// "jump now" apart from "you have drifted a little" — see
    /// [`position`](Self::position).
    pub seek_to: Option<(f64, u64)>,

    /// How far into the video the window that is playing it has got, in
    /// seconds. A report, not a command: writing to it does not move anything.
    pub position: f64,

    /// How long the video is, in seconds, once the window playing it has found
    /// out. `0.0` until then.
    pub duration: f64,
}

impl Default for VideoPlayback {
    fn default() -> Self {
        VideoPlayback {
            playing: false,
            muted: false,
            volume: 1.0,
            seek_to: None,
            position: 0.0,
            duration: 0.0,
        }
    }
}

impl VideoPlayback {
    /// Whether two states differ in something a window has to act on.
    ///
    /// The position is left out on purpose; see the note on the struct.
    pub fn commands_eq(&self, other: &Self) -> bool {
        self.playing == other.playing
            && self.muted == other.muted
            && self.volume == other.volume
            && self.seek_to == other.seek_to
    }

    /// Asks the video to jump to `seconds`.
    ///
    /// Counts the ask, so that jumping twice to the same second is two
    /// commands rather than one that appears not to have changed.
    pub fn seek(&mut self, seconds: f64) {
        let count = self.seek_to.map(|(_, count)| count).unwrap_or(0);
        self.seek_to = Some((seconds.max(0.0), count + 1));
        // The scrubber should move under the finger rather than waiting for the
        // playing window to report back.
        self.position = seconds.max(0.0);
    }

    /// Moves by `seconds`, forwards or backwards, from where the video is now.
    ///
    /// Clamped at both ends: before the beginning is the beginning, and past
    /// the end is the end — a jump past the end would otherwise stop the video
    /// and look like a crash.
    pub fn skip(&mut self, seconds: f64) {
        let target = (self.position + seconds).max(0.0);
        let target = if self.duration > 0.0 {
            target.min(self.duration)
        } else {
            target
        };
        self.seek(target);
    }

    /// Carries out what was pressed on a set of playback controls.
    ///
    /// The controls themselves know nothing about *whose* playback they are
    /// operating — the same row of buttons drives the video on the slide of a
    /// running service and the one being previewed in the detail view. So they
    /// report what was pressed and this decides what it means, in one place,
    /// rather than each caller working it out again.
    pub fn apply(&mut self, command: VideoCommand) {
        match command {
            VideoCommand::TogglePlay => self.playing = !self.playing,
            VideoCommand::Seek(seconds) => self.seek(seconds),
            VideoCommand::Skip(seconds) => self.skip(seconds),
            VideoCommand::ToggleMute => self.muted = !self.muted,
            VideoCommand::SetVolume(volume) => {
                self.volume = volume.clamp(0.0, 1.0);
                // Turning it up is also how somebody unmutes; leaving it muted
                // while the slider moved would look broken.
                if self.volume > 0.0 {
                    self.muted = false;
                }
            }
        }
    }
}

/// What somebody pressed on a set of video playback controls.
///
/// See [`VideoPlayback::apply`] for why this is a message rather than the
/// controls writing to a playback state directly.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum VideoCommand {
    /// Play if it is paused, pause if it is playing.
    TogglePlay,
    /// Jump to this many seconds from the start.
    Seek(f64),
    /// Move this many seconds from where it is now, forwards or backwards.
    Skip(f64),
    /// Sound off if it is on, on if it is off.
    ToggleMute,
    /// How loud, from 0.0 to 1.0.
    SetVolume(f64),
}

impl RunningPresentation {
    /// Takes over from an earlier preview of a single element, and says
    /// whether what is shown has changed.
    ///
    /// A preview is built anew each time it is drawn, and every chapter that is
    /// built gets an identity of its own. Without the old one no two would ever
    /// be the same, and each click would be undone by the redrawing it causes.
    pub fn continue_preview(&mut self, shown: &RunningPresentation) -> bool {
        let (Some(chapter), Some(before)) =
            (self.presentation.first_mut(), shown.presentation.first())
        else {
            return self.presentation != shown.presentation;
        };
        chapter.id = before.id;

        if chapter.source_file == before.source_file
            && let (Some(last), Some(position)) =
                (chapter.slides.len().checked_sub(1), &shown.position)
        {
            let slide = position.chapter_slide().min(last);
            self.position = Some(RunningPresentationPosition::from_raw(0, slide, slide));
        }
        self.presentation != shown.presentation
    }

    /// Helper function to create a new [RunningPresentation] data structure
    pub fn new(presentation: Vec<SlideChapter>) -> Self {
        let position = RunningPresentationPosition::new(&presentation);

        RunningPresentation {
            presentation,
            // The first chapter is entered when the presentation starts, so
            // its clock starts here. A presentation with no slides at all has
            // no chapter and nothing to count.
            chapter_entered_at: position.as_ref().map(|_| Timestamp::now()),
            position,
            is_black_screen: false,
            presentation_resolution: default_presentation_resolution(),
            markdown_scroll_position: 0.0,
            presentation_layout: None,
            video: VideoPlayback::default(),
        }
    }

    /// The size a slide is laid out at, which is what anything showing the
    /// same slide beside it has to use.
    pub fn layout_size(&self) -> (f64, f64) {
        self.presentation_layout.unwrap_or((
            self.presentation_resolution.0 as f64,
            self.presentation_resolution.1 as f64,
        ))
    }

    /// Which chapter the presentation is in, if it has started.
    pub fn chapter_index(&self) -> Option<usize> {
        self.position.as_ref().map(|position| position.chapter())
    }

    /// What happens after the position has changed, whatever changed it.
    ///
    /// The three ways of moving — forwards, back, and a jump from the sidebar
    /// — all had the same line at the end of them, and the chapter timer would
    /// have made that three copies of two things instead of three copies of
    /// one. Both live here now, and a fourth way of moving gets them by
    /// calling this rather than by remembering to.
    ///
    /// `chapter_before` is where the presentation was, read before the move.
    /// The chapter clock is only restarted when the move actually left the
    /// chapter: going from verse two to verse three of a song does not mean
    /// the song has started again.
    fn moved(&mut self, chapter_before: Option<usize>) {
        self.markdown_scroll_position = 0.0;

        if self.chapter_index() != chapter_before {
            self.chapter_entered_at = Some(Timestamp::now());
        }
    }

    /// Go to the next slide (if any exists).
    /// Resets `markdown_scroll_position` to 0 so the new slide starts at the top.
    pub fn next_slide(&mut self) {
        let chapter_before = self.chapter_index();
        if let Some(ref mut pos) = self.position
            && pos.try_next(&self.presentation).is_ok()
        {
            self.moved(chapter_before);
        }
    }

    /// Go to the previous slide (if any exists).
    /// Resets `markdown_scroll_position` to 0 so the new slide starts at the top.
    pub fn previous_slide(&mut self) {
        let chapter_before = self.chapter_index();
        if let Some(ref mut pos) = self.position
            && pos.try_back(&self.presentation).is_ok()
        {
            self.moved(chapter_before);
        }
    }

    /// Jump to a specific chapter and slide position.
    /// Resets `markdown_scroll_position` to 0 so the new slide starts at the top.
    pub fn jump_to(&mut self, chapter: usize, slide: usize) {
        if chapter < self.presentation.len() {
            let chapter_slides = &self.presentation[chapter].slides;
            if slide < chapter_slides.len() {
                let chapter_before = self.chapter_index();

                // The running number of the slide jumped to — the same sum
                // [`counter_in`](Self::counter_in) reads back out of a
                // position, counted here once.
                let total = self.slides_before(chapter, Division::Projection) + slide;

                self.position = Some(RunningPresentationPosition {
                    chapter,
                    chapter_slide: slide,
                    slide_total: total,
                });
                self.moved(chapter_before);
            }
        }
    }

    /// The nearest chapter after this one that has slides.
    fn next_chapter_index(&self) -> Option<usize> {
        let current = self.chapter_index()?;
        (current + 1..self.presentation.len())
            .find(|&chapter| !self.presentation[chapter].slides.is_empty())
    }

    /// The nearest chapter before this one that has slides.
    fn previous_chapter_index(&self) -> Option<usize> {
        let current = self.chapter_index()?;
        (0..current.min(self.presentation.len()))
            .rev()
            .find(|&chapter| !self.presentation[chapter].slides.is_empty())
    }

    pub fn has_next_chapter(&self) -> bool {
        self.next_chapter_index().is_some()
    }

    pub fn has_previous_chapter(&self) -> bool {
        self.previous_chapter_index().is_some()
    }

    /// Whether [`next_slide`](Self::next_slide) would lead anywhere.
    pub fn has_next_slide(&self) -> bool {
        self.position
            .clone()
            .is_some_and(|mut position| position.try_next(&self.presentation).is_ok())
    }

    /// Whether [`previous_slide`](Self::previous_slide) would lead anywhere.
    pub fn has_previous_slide(&self) -> bool {
        self.position
            .clone()
            .is_some_and(|mut position| position.try_back(&self.presentation).is_ok())
    }

    /// Go to the first slide of the next chapter (if any exists).
    pub fn next_chapter(&mut self) {
        if let Some(chapter) = self.next_chapter_index() {
            self.jump_to(chapter, 0);
        }
    }

    /// Go to the first slide of the previous chapter (if any exists).
    pub fn previous_chapter(&mut self) {
        if let Some(chapter) = self.previous_chapter_index() {
            self.jump_to(chapter, 0);
        }
    }

    /// Go to the first slide of the presentation.
    pub fn first_slide(&mut self) {
        if let Some(chapter) = self
            .presentation
            .iter()
            .position(|chapter| !chapter.slides.is_empty())
        {
            self.jump_to(chapter, 0);
        }
    }

    /// Go to the last slide of the presentation.
    pub fn last_slide(&mut self) {
        if let Some(chapter) = self
            .presentation
            .iter()
            .rposition(|chapter| !chapter.slides.is_empty())
        {
            self.jump_to_end_of(chapter);
        }
    }

    /// Go to the last slide of the current chapter.
    pub fn last_slide_of_chapter(&mut self) {
        if let Some(chapter) = self.chapter_index() {
            self.jump_to_end_of(chapter);
        }
    }

    fn jump_to_end_of(&mut self, chapter: usize) {
        if let Some(last) = self
            .presentation
            .get(chapter)
            .and_then(|chapter| chapter.slides.len().checked_sub(1))
        {
            self.jump_to(chapter, last);
        }
    }

    /// Whether the presentation is at the first slide of its chapter.
    pub fn is_first_slide_in_chapter(&self) -> bool {
        self.position
            .as_ref()
            .is_none_or(|position| position.chapter_slide() == 0)
    }

    /// How many slides of `division` come before the given chapter.
    fn slides_before(&self, chapter: usize, division: Division) -> usize {
        slides_before(&self.presentation, chapter, division)
    }

    /// How far through the service it is in `division`: which slide is up,
    /// counted from one, and how many there are altogether.
    ///
    /// Every counter in the presenter console is this — the progress bar in
    /// the header, the number on the live preview, the one in the control bar,
    /// and the one on the preview of what the phones are showing. They differ
    /// in which division they are counting and in nothing else, which is why
    /// they are one function: written separately, the stream's counted the
    /// slides of the current song while the others counted the service, and
    /// the two numbers sat side by side looking comparable.
    ///
    /// A page of a presentation counts once, however much happens on it: "3 of
    /// 12" is about pages, and it would be a riddle if it went up while the
    /// page stays. See [`crate::logic::office::pages_among`].
    ///
    /// `None` when nothing is on screen.
    pub fn counter_in(&self, division: Division) -> Option<(usize, usize)> {
        let (chapter, slide) = match division {
            Division::Projection => {
                let position = self.position.as_ref()?;
                (position.chapter(), position.chapter_slide())
            }
            // Where a view stands is worked out from where the projection
            // stands, since that is what the operator moves.
            Division::View(_) => self.position_in(division)?,
        };

        let mut before = 0;
        let mut total = 0;
        for (index, slides) in self
            .presentation
            .iter()
            .map(|chapter| chapter.slides_in(division))
            .enumerate()
        {
            let pages = crate::logic::office::pages_among(slides);
            if index < chapter {
                before += pages.len();
            } else if index == chapter {
                before += pages.iter().filter(|page| page.start <= slide).count();
            }
            total += pages.len();
        }
        Some((before, total))
    }

    /// Toggle the black screen state
    pub fn toggle_black_screen(&mut self) {
        self.is_black_screen = !self.is_black_screen;
    }

    pub fn get_current_slide(&self) -> Option<Slide> {
        self.position.as_ref().and_then(|pos| {
            self.presentation
                .get(pos.chapter())?
                .slides
                .get(pos.chapter_slide())
                .cloned()
        })
    }

    /// The languages of the slide that is up.
    pub fn get_current_languages(&self) -> SlideLanguages {
        self.position
            .as_ref()
            .and_then(|position| {
                self.presentation
                    .get(position.chapter())?
                    .languages
                    .get(position.chapter_slide())
                    .cloned()
            })
            .unwrap_or_default()
    }

    /// The slide that comes after the one that is up, without going there,
    /// and the languages of its texts.
    ///
    /// Crosses into the next chapter, because "what is next" for somebody
    /// about to speak does not stop at the end of a song — the slide after the
    /// last verse is the next element's first, and that is exactly what a
    /// speaker monitor has to show.
    ///
    /// `None` at the end of the service, and before it has started.
    pub fn peek_next_slide(&self) -> Option<(Slide, SlideLanguages)> {
        let position = self.position.as_ref()?;
        let chapter = self.presentation.get(position.chapter())?;
        let at = |chapter: &SlideChapter, index: usize| {
            let slide = chapter.slides.get(index)?.clone();
            Some((
                slide,
                chapter.languages.get(index).cloned().unwrap_or_default(),
            ))
        };

        match at(chapter, position.chapter_slide() + 1) {
            Some(next) => Some(next),
            // Past the end of this chapter, so the next slide is the first one
            // of the next chapter that actually has any. A chapter with no
            // slides is skipped rather than answered as "nothing follows".
            None => self
                .presentation
                .iter()
                .skip(position.chapter() + 1)
                .find_map(|chapter| at(chapter, 0)),
        }
    }

    pub fn get_current_presentation_design(&self) -> PresentationDesign {
        match self.position.as_ref() {
            Some(pos) => self
                .presentation
                .get(pos.chapter())
                .and_then(|ch| ch.presentation_design_option.clone())
                .unwrap_or_default(),
            None => PresentationDesign::default(),
        }
    }

    /// The design `division` sees, for the chapter that is up.
    pub fn current_design_in(&self, division: Division) -> PresentationDesign {
        match self.position.as_ref() {
            Some(pos) => self
                .presentation
                .get(pos.chapter())
                .and_then(|chapter| chapter.design_in(division))
                .unwrap_or_default(),
            None => PresentationDesign::default(),
        }
    }

    /// Where `division` stands, as a chapter and a slide within it.
    ///
    /// The same place as the projection where the two show the same slides,
    /// and the mapped one where the service asked the stream to divide the
    /// song differently.
    pub fn position_in(&self, division: Division) -> Option<(usize, usize)> {
        let position = self.position.as_ref()?;
        let chapter = self.presentation.get(position.chapter())?;
        Some((
            position.chapter(),
            chapter.slide_for(division, position.chapter_slide()),
        ))
    }

    /// The presentation as `division` shows it: its slides, its designs, and
    /// the place in them that belongs to the projection's.
    ///
    /// For whatever draws a view without being told about views. Only for
    /// drawing — it has forgotten what the projection shows.
    pub fn seen_in(&self, division: Division) -> Self {
        let mut seen = self.clone();
        if let (Some(position), Some((chapter, slide))) =
            (&mut seen.position, self.position_in(division))
        {
            let total = self.slides_before(chapter, division) + slide;
            *position = RunningPresentationPosition::from_raw(chapter, slide, total);
        }
        for chapter in &mut seen.presentation {
            chapter.presentation_design_option = chapter.design_in(division);
            let own = match division {
                Division::Projection => None,
                Division::View(id) => chapter.view_slides.remove(&id),
            };
            if let Some(own) = own.filter(|own| !own.slides.is_empty()) {
                chapter.languages = StatedLanguages::default().of_slides(&own.slides);
                chapter.slides = own.slides;
            }
            chapter.view_slides.clear();
        }
        seen
    }

    /// Whether the chapter that is up shows `division` something other than
    /// what the projection shows.
    pub fn current_differs_in(&self, division: Division) -> bool {
        self.position
            .as_ref()
            .and_then(|position| self.presentation.get(position.chapter()))
            .is_some_and(|chapter| chapter.differs_in(division))
    }

    /// Compares two `RunningPresentation` instances for structural equality,
    /// ignoring `markdown_scroll_position`.
    ///
    /// This is the primary comparison used by the cross-window sync polling loops
    /// in `PresentationPage` and `PresenterConsolePage`. It detects meaningful
    /// state changes (slide navigation, black screen toggle, resolution change)
    /// without being triggered by scroll position updates.
    ///
    /// Using the derived `PartialEq` (which includes `markdown_scroll_position`)
    /// for sync would cause scroll position writes from `MarkdownSlideComponent`
    /// to trigger full component re-renders and race with slide navigation,
    /// leading to slide changes being reverted.
    pub fn eq_ignoring_scroll(&self, other: &Self) -> bool {
        self.presentation == other.presentation
            && self.position == other.position
            && self.is_black_screen == other.is_black_screen
            && self.presentation_layout == other.presentation_layout
            && self.presentation_resolution == other.presentation_resolution
            // Only what a window has to act on — the video's running position
            // changes several times a second and is a report rather than a
            // command. See [`VideoPlayback`].
            && self.video.commands_eq(&other.video)
    }

    /// Everything but the slides: where the presentation stands. What there is
    /// to send when it has only moved on.
    #[cfg(feature = "network")]
    pub fn without_chapters(&self) -> Self {
        // Named one by one, so that a field added later cannot be forgotten.
        let RunningPresentation {
            presentation: _,
            position,
            is_black_screen,
            presentation_resolution,
            markdown_scroll_position,
            presentation_layout,
            video,
            chapter_entered_at,
        } = self;
        RunningPresentation {
            presentation: Vec::new(),
            position: position.clone(),
            is_black_screen: *is_black_screen,
            presentation_resolution: *presentation_resolution,
            markdown_scroll_position: *markdown_scroll_position,
            presentation_layout: *presentation_layout,
            video: video.clone(),
            chapter_entered_at: *chapter_entered_at,
        }
    }

    /// Moves to where `other` stands and keeps the slides that are here.
    #[cfg(feature = "network")]
    pub fn follow(&mut self, other: &Self) {
        let presentation = std::mem::take(&mut self.presentation);
        *self = other.without_chapters();
        self.presentation = presentation;
    }

    /// Returns the transition for the current chapter.
    pub fn get_current_transition(&self) -> SlideTransition {
        match self.position.clone() {
            Some(pos) => self
                .presentation
                .get(pos.chapter())
                .map(|ch| ch.transition_option)
                .unwrap_or_default(),
            None => SlideTransition::default(),
        }
    }

    /// Returns the timer settings for the current chapter, if any.
    pub fn get_current_timer_settings(&self) -> Option<SlideTimerSettings> {
        match self.position.clone() {
            Some(pos) => self
                .presentation
                .get(pos.chapter())
                .and_then(|ch| ch.timer_settings_option.clone()),
            None => None,
        }
    }

    /// Moves on because a slide timer has run out, to where its settings say.
    pub fn advance_by_timer(&mut self, after_last_slide: AfterLastSlide) {
        match after_last_slide {
            AfterLastSlide::RestartCurrentChapter if self.is_last_slide_in_chapter() => {
                self.restart_current_chapter();
            }
            _ => self.next_slide(),
        }
    }

    /// Returns true if the current slide is the last slide in its chapter.
    pub fn is_last_slide_in_chapter(&self) -> bool {
        match self.position.clone() {
            Some(pos) => {
                let chapter_len_opt = self
                    .presentation
                    .get(pos.chapter())
                    .map(|ch| ch.slides.len());

                match chapter_len_opt {
                    // Only consider it the last slide if the chapter exists and has at least one slide.
                    Some(chapter_len) if chapter_len > 0 => {
                        let current_index = pos.chapter_slide();
                        // `current_index` is zero-based; we're on the last slide if it's exactly the last index.
                        current_index + 1 == chapter_len
                    }
                    // Missing or empty chapter, or any other invalid state: not the last slide.
                    _ => false,
                }
            }
            None => false,
        }
    }

    /// Restart the current chapter from its first slide.
    pub fn restart_current_chapter(&mut self) {
        if let Some(ref pos) = self.position {
            let chapter = pos.chapter();
            self.jump_to(chapter, 0);
        }
    }
}

/// This represents a position in a running presentation.
/// This struct should always be save in that sense that the presentation does exist.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RunningPresentationPosition {
    /// The number of the current chapter
    chapter: usize,

    /// The number of the current slide of the chapter
    chapter_slide: usize,

    /// The total slide number of all chapters
    slide_total: usize,
}

impl RunningPresentationPosition {
    /// Creates a position from raw values. Used when restoring position
    /// after a presentation update.
    pub fn from_raw(chapter: usize, chapter_slide: usize, slide_total: usize) -> Self {
        RunningPresentationPosition {
            chapter,
            chapter_slide,
            slide_total,
        }
    }

    /// Creates a new position if there is at least one slide available
    pub fn new(presentation: &[SlideChapter]) -> Option<Self> {
        let has_first_slide = presentation
            .first()
            .is_some_and(|chapter| !chapter.slides.is_empty());

        if has_first_slide {
            Some(RunningPresentationPosition {
                chapter: 0,
                chapter_slide: 0,
                slide_total: 0,
            })
        } else {
            None
        }
    }

    /// Tries to go to the next position if it exists (and returns okay),
    /// if the next position does not exist, an error will be returned.
    pub fn try_next(&mut self, presentation: &[SlideChapter]) -> Result<(), ()> {
        let chapter_len = self.cur_chapter_slide_length(presentation);
        if chapter_len > 0 && self.chapter_slide < chapter_len - 1 {
            self.chapter_slide += 1;
            self.slide_total += 1;
            Ok(())
        } else if self.chapter < presentation.len().saturating_sub(1) {
            self.chapter += 1;
            self.chapter_slide = 0;
            self.slide_total += 1;
            Ok(())
        } else {
            Err(())
        }
    }

    /// Tries to go to the next position if it exists (and returns okay),
    /// if the next position does not exist, an error will be returned.
    pub fn try_back(&mut self, presentation: &[SlideChapter]) -> Result<(), ()> {
        if self.chapter_slide > 0 {
            self.chapter_slide -= 1;
            self.slide_total -= 1;
            Ok(())
        } else if self.chapter > 0 {
            self.chapter -= 1;
            self.chapter_slide = self
                .cur_chapter_slide_length(presentation)
                .saturating_sub(1);
            self.slide_total -= 1;
            Ok(())
        } else {
            Err(())
        }
    }

    /// Helper function for getting the current slide length
    fn cur_chapter_slide_length(&self, presentation: &[SlideChapter]) -> usize {
        presentation
            .get(self.chapter)
            .map(|ch| ch.slides.len())
            .unwrap_or(0)
    }

    /// Get the number of the current chapter
    pub fn chapter(&self) -> usize {
        self.chapter
    }

    /// Get the number of the current slide in the current chapter
    pub fn chapter_slide(&self) -> usize {
        self.chapter_slide
    }

    /// Get the total slide number position
    pub fn slide_total(&self) -> usize {
        self.slide_total
    }
}

/// Contains slide, the source file and the presentation design for each chapter (e.g. a song)
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SlideChapter {
    /// Stable identifier for matching chapters across presentation updates.
    /// Generated once at slide generation time.
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub slides: Vec<Slide>,
    pub source_file: SourceFile,
    pub presentation_design_option: Option<PresentationDesign>,
    pub slide_settings_option: Option<SlideSettings>,

    /// What one view shows of this chapter, where that is not what the
    /// projection shows — by the view's own identity.
    ///
    /// Empty in the ordinary case, which is every view showing
    /// [`slides`](Self::slides) in the chapter's own design. An entry exists
    /// only where a view asked for a design or a division of its own.
    ///
    /// Keyed by [`View::id`](crate::logic::settings::View::id) rather than by
    /// a position, because a running order outlives an edit to the view list:
    /// a chapter built while "Stream" was second would otherwise start
    /// describing whatever became second after a view above it was deleted.
    ///
    /// This was a single pair of fields — `stream_design_option` and
    /// `stream_slides` — from when a service had exactly one second output.
    #[serde(default)]
    pub view_slides: std::collections::HashMap<Uuid, ViewDivision>,

    /// Optional timer settings for automatic slide advance.
    #[serde(default)]
    pub timer_settings_option: Option<SlideTimerSettings>,
    /// The transition effect for this chapter.
    #[serde(default)]
    pub transition_option: SlideTransition,
    /// Inline markdown content, if this chapter was created from an inline
    /// (spontaneous) markdown item rather than a file on disk.
    /// Stored here so `update_presentation` can use it as part of the chapter
    /// fingerprint to distinguish two items that share the same `source_file.path`
    /// but have different content (e.g. two inline-text items).
    #[serde(default)]
    pub inline_markdown: Option<String>,
    /// What language the texts of each slide are in, slide by slide.
    ///
    /// Beside the slides rather than on them: the slides are the song
    /// library's, and one of its text slides does not say.
    #[serde(default)]
    pub languages: Vec<SlideLanguages>,
    /// The song as it is sung: the chosen parts in their order, in the
    /// languages shown and in the key it is sung in. [`None`] for everything
    /// that is no song.
    ///
    /// Slides are cut for a wall. Somebody who plays from the page needs the
    /// words and the notes in one piece, and on another device there is no
    /// file to read them from. See [`crate::logic::team_view`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song: Option<std::sync::Arc<cantara_songlib::song::Song>>,
    /// Which part of [`song`](Self::song) each slide shows, as its position in
    /// the order the parts are sung in. [`None`] for a title and for the empty
    /// slide at the end; empty where it is not known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sung_parts: Vec<Option<usize>>,
}

impl RunningPresentation {
    /// The presentation another device shares, which may be a later Cantara's.
    /// See [`SlideChapter::read_all`].
    #[cfg_attr(
        not(any(test, target_arch = "wasm32")),
        allow(
            dead_code,
            reason = "outside a browser the chapters are read apart from the rest"
        )
    )]
    pub fn read_shared(mut state: Value) -> serde_json::Result<RunningPresentation> {
        let chapters = state
            .get_mut("presentation")
            .map(|chapters| std::mem::replace(chapters, Value::Array(Vec::new())))
            .unwrap_or_default();
        let mut presentation: RunningPresentation = serde_json::from_value(state)?;
        presentation.presentation = SlideChapter::read_all(chapters)?;
        Ok(presentation)
    }
}

impl SlideChapter {
    pub fn new(
        slides: Vec<Slide>,
        source_file: SourceFile,
        presentation_design: Option<PresentationDesign>,
        slide_settings: Option<SlideSettings>,
    ) -> Self {
        SlideChapter {
            id: Uuid::new_v4(),
            languages: StatedLanguages::default().of_slides(&slides),
            slides,
            source_file,
            presentation_design_option: presentation_design,
            slide_settings_option: slide_settings,
            view_slides: std::collections::HashMap::new(),
            timer_settings_option: None,
            transition_option: SlideTransition::default(),
            inline_markdown: None,
            song: None,
            sung_parts: Vec::new(),
        }
    }

    /// The chapters of a presentation another device shows, which may be a
    /// later Cantara's.
    ///
    /// What cannot be read of them is left out, and a slide that cannot is
    /// empty: the others are still there, and as many as before, so that the
    /// position means the same one everywhere. An error if it is no list of
    /// chapters at all.
    #[cfg_attr(
        not(any(test, target_arch = "wasm32", feature = "network")),
        allow(dead_code, reason = "only these show what another device shares")
    )]
    pub fn read_all(chapters: Value) -> serde_json::Result<Vec<SlideChapter>> {
        let chapters: Vec<Value> = match Vec::deserialize(&chapters) {
            Ok(chapters) => return Ok(chapters),
            Err(_) => serde_json::from_value(chapters)?,
        };
        chapters.into_iter().map(SlideChapter::read_one).collect()
    }

    #[cfg_attr(
        not(any(test, target_arch = "wasm32", feature = "network")),
        allow(dead_code, reason = "only these show what another device shares")
    )]
    fn read_one(chapter: Value) -> serde_json::Result<SlideChapter> {
        if let Ok(chapter) = SlideChapter::deserialize(&chapter) {
            return Ok(chapter);
        }
        let mut stored: serde_json::Map<String, Value> = serde_json::from_value(chapter)?;

        if let Some(Value::Array(slides)) = stored.get_mut("slides") {
            for slide in slides {
                if Slide::deserialize(&*slide).is_err() {
                    log::warn!("a slide is of a kind that is not known here");
                    *slide = serde_json::to_value(Slide::new_empty_slide(false))?;
                }
            }
        }
        // The kind of the file decides nothing here, where the slides are
        // made already; its name is what the chapter is called.
        if let Some(Value::Object(file)) = stored.get_mut("source_file")
            && let Some(kind) = file.get_mut("file_type")
            && SourceFileType::deserialize(&*kind).is_err()
        {
            *kind = serde_json::to_value(SourceFileType::Markdown)?;
        }

        let nothing = SourceFile {
            name: String::new(),
            path: std::path::PathBuf::new(),
            file_type: SourceFileType::Markdown,
            md5_hash: None,
            relative_path: None,
        };
        let empty = SlideChapter::new(Vec::new(), nothing, None, None);
        let base = serde_json::from_value(serde_json::to_value(empty)?)?;
        let (part, lost) = readable_part::<SlideChapter>(base, stored);
        if !lost.is_empty() {
            log::warn!("a chapter is shown without {lost:?}");
        }
        serde_json::from_value(Value::Object(part))
    }

    /// What this view was given of this chapter, if it was given anything.
    fn division(&self, division: Division) -> Option<&ViewDivision> {
        match division {
            Division::Projection => None,
            Division::View(id) => self.view_slides.get(&id),
        }
    }

    /// The slides of this chapter in `division`.
    ///
    /// The one place that answers "which set of slides is meant", so that
    /// everything counting them agrees. A view that asked for no division of
    /// its own is shown the projection's, which is the ordinary case and costs
    /// nothing. See [`Division`].
    pub fn slides_in(&self, division: Division) -> &[Slide] {
        match self.division(division) {
            Some(view) if !view.slides.is_empty() => &view.slides,
            _ => &self.slides,
        }
    }

    /// Which slide `division` is showing while the projection shows `slide`.
    ///
    /// The same index where there is no second division, and the mapped one
    /// where there is. Clamped rather than trusted: a map is generated
    /// alongside the slides, and a presentation restored from an older session
    /// may have one that no longer fits.
    pub fn slide_for(&self, division: Division, slide: usize) -> usize {
        let Some(view) = self.division(division) else {
            return slide;
        };
        if view.slides.is_empty() {
            return slide;
        }
        let last = view.slides.len().saturating_sub(1);
        view.map.get(slide).copied().unwrap_or(0).min(last)
    }

    /// The design `division` shows this chapter in — its own where it has one,
    /// and otherwise the chapter's.
    pub fn design_in(&self, division: Division) -> Option<PresentationDesign> {
        self.division(division)
            .and_then(|view| view.design.clone())
            .or_else(|| self.presentation_design_option.clone())
    }

    /// Whether `division` is being shown something other than the projection.
    ///
    /// What the presenter console asks before offering a second preview: with
    /// nothing differing there is nothing to preview, and a second picture of
    /// the same slide is just clutter beside the first.
    pub fn differs_in(&self, division: Division) -> bool {
        self.division(division)
            .is_some_and(|view| !view.slides.is_empty() || view.design.is_some())
    }
}

/// What one view shows of a chapter, where that is not what the projection
/// shows.
///
/// Both halves are optional in effect: a view may differ only in its design,
/// only in its division, or in both. `slides` empty means "the projection's
/// slides", which keeps the ordinary case free.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct ViewDivision {
    /// The design this view shows the chapter in, where that is not the
    /// chapter's own.
    #[serde(default)]
    pub design: Option<PresentationDesign>,

    /// A second division of the same song.
    ///
    /// Empty — the ordinary case — means this view shows the projection's own
    /// slides, and nothing here has to be kept in step with anything. A second
    /// set only exists where the view asked for one, and then [`map`](Self::map)
    /// says which of these slides each slide of the projection is showing part
    /// of.
    #[serde(default)]
    pub slides: Vec<Slide>,

    /// For every slide of the projection, the index into [`slides`](Self::slides)
    /// that shows it.
    ///
    /// Worked out once, when the slides are generated, rather than every time a
    /// viewer is told where things stand: it depends only on the two sets of
    /// slides, and both are fixed for as long as the presentation runs.
    #[serde(default)]
    pub map: Vec<usize>,
}

/// How many slides of `division` come before `chapter`.
///
/// The running number of a slide is this plus its place in its own chapter,
/// and that sum is what a position carries as its
/// [`slide_total`](RunningPresentationPosition::slide_total). Three places
/// worked it out: [`RunningPresentation::jump_to`], the counters in the
/// presenter console, and
/// [`crate::logic::presentation::update_presentation`], which has to put the
/// number back together after the running order has been edited. It is written
/// here once, over a slice, because that last one is holding chapters that are
/// not in a presentation yet.
pub fn slides_before(chapters: &[SlideChapter], chapter: usize, division: Division) -> usize {
    chapters
        .iter()
        .take(chapter)
        .map(|chapter| chapter.slides_in(division).len())
        .sum()
}

/// Which set of slides a service has is meant.
///
/// A view may be given a division of its own — a song that goes two lines at a
/// time on the wall and four on a phone — and from then on there are as many
/// answers to every question about slides as there are views that asked: which
/// one is up, how many there are, how far through the service it is.
///
/// This was a pair, `Projection` and `Stream`, from when a service had exactly
/// two outputs. A view is named by its own identity now, so that a second
/// network view is a second division rather than a second special case. See
/// [`SlideChapter::view_slides`].
///
/// A value rather than a second set of methods because everything that counts
/// slides counts them the same way and differs only in which set it is
/// counting. The counters in the presenter console are the reason it exists:
/// the projection's said "3 / 17" and the stream's, written separately, said
/// "3 / 11" — the total of the song rather than of the service, which is a
/// different thing from the number beside it and read as though it were the
/// same.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Division {
    /// What the wall shows: the reference view's slides, which every other
    /// division is described against.
    Projection,
    /// What one view shows, where that is not the same. Named by the view's
    /// own [`id`](crate::logic::settings::View::id).
    View(Uuid),
}

pub fn default_presentation_resolution() -> (u32, u32) {
    (1920, 1080)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A preview that is drawn again stays where it was clicked to, also when
    /// a setting changed; another element starts from its beginning.
    #[test]
    fn a_preview_keeps_its_slide() {
        use crate::logic::sourcefiles::{SourceFile, SourceFileType};
        let preview = |name: &str, slides: usize| {
            RunningPresentation::new(vec![SlideChapter::new(
                (0..slides).map(|_| Slide::new_empty_slide(false)).collect(),
                SourceFile {
                    name: name.to_string(),
                    path: std::path::PathBuf::from(name),
                    file_type: SourceFileType::Song,
                    md5_hash: None,
                    relative_path: None,
                },
                None,
                None,
            )])
        };
        let slide_of = |preview: &RunningPresentation| {
            preview
                .position
                .as_ref()
                .map(|position| position.chapter_slide())
        };

        let mut shown = preview("Lied", 4);
        shown.next_slide();
        shown.next_slide();

        let mut same = preview("Lied", 4);
        assert!(!same.continue_preview(&shown));

        let mut shorter = preview("Lied", 2);
        assert!(shorter.continue_preview(&shown));
        assert_eq!(slide_of(&shorter), Some(1));

        let mut other = preview("Anderes", 4);
        assert!(other.continue_preview(&shown));
        assert_eq!(slide_of(&other), Some(0));
    }

    /// Two songs, the second of which the phones see in a division of its
    /// own: four slides on the wall shown as two on a phone.
    fn service() -> RunningPresentation {
        use cantara_songlib::slides::Slide;

        let source = |name: &str| crate::logic::sourcefiles::SourceFile {
            name: name.to_string(),
            path: std::path::PathBuf::from(format!("{name}.song")),
            file_type: crate::logic::sourcefiles::SourceFileType::Song,
            md5_hash: None,
            relative_path: None,
        };
        let slides = |count: usize| -> Vec<Slide> {
            (0..count).map(|_| Slide::new_empty_slide(false)).collect()
        };

        let first = SlideChapter::new(slides(3), source("Erstes Lied"), None, None);

        let mut second = SlideChapter::new(slides(4), source("Zweites Lied"), None, None);
        second.view_slides.insert(
            phones(),
            ViewDivision {
                design: None,
                slides: slides(2),
                // Two of the wall's slides to each of the phones'.
                map: vec![0, 0, 1, 1],
            },
        );

        RunningPresentation::new(vec![first, second])
    }

    /// The view the phones are, as this fixture names it.
    ///
    /// A fixed identity so that the tests can ask about the same view the
    /// fixture built a division for. Any two would do; what matters is that
    /// they are the same one.
    fn phones() -> Uuid {
        Uuid::from_u128(0x0000_0000_0000_0000_0000_0000_0000_0001)
    }

    /// Both counters count the service, not the song.
    ///
    /// This is what the presenter console shows beside its two previews, and
    /// what was wrong: the stream's counter counted within the chapter, so a
    /// projection reading "5 / 7" sat beside a stream reading "1 / 2" — the
    /// same moment described in two different units, side by side, as though
    /// they could be compared.
    #[test]
    fn both_divisions_are_counted_over_the_whole_service() {
        let mut running = service();

        // The second slide of the first song: the same in both, since that
        // song has no division of its own.
        running.jump_to(0, 1);
        assert_eq!(running.counter_in(Division::Projection), Some((2, 7)));
        assert_eq!(running.counter_in(Division::View(phones())), Some((2, 5)));

        // The third slide of the second song is the sixth of the service on
        // the wall, and the second of that song on a phone — which is the
        // fifth of the service.
        running.jump_to(1, 2);
        assert_eq!(running.counter_in(Division::Projection), Some((6, 7)));
        assert_eq!(
            running.counter_in(Division::View(phones())),
            Some((5, 5)),
            "three slides of the first song and the second of the phones' two"
        );
    }

    /// "Slide 2 of 4" is what somebody would say who has the presentation
    /// before them; how much happens on it is another matter.
    #[test]
    fn a_presentation_is_counted_by_its_pages() {
        let mut running = crate::logic::fixtures::presentation_service();
        assert_eq!(running.counter_in(Division::Projection), Some((2, 4)));
        for _ in 0..3 {
            running.next_slide();
            assert_eq!(running.counter_in(Division::Projection), Some((2, 4)));
        }
        running.next_slide();
        assert_eq!(running.counter_in(Division::Projection), Some((3, 4)));
        running.previous_slide();
        let place = running
            .get_current_slide()
            .and_then(|slide| crate::logic::office::place_of(&slide.slide_content))
            .expect("a page of a presentation");
        assert_eq!((place.page, place.step), (2, 3), "back to all of it");
    }

    /// What a view shows, as a presentation of its own.
    #[test]
    fn a_presentation_seen_in_a_view_has_the_slides_of_that_view() {
        let mut running = service();
        let design = PresentationDesign {
            name: "Phones".to_string(),
            ..PresentationDesign::default()
        };
        if let Some(own) = running.presentation[1].view_slides.get_mut(&phones()) {
            own.design = Some(design.clone());
        }
        running.jump_to(1, 2);

        let seen = running.seen_in(Division::View(phones()));
        assert_eq!(seen.presentation[0].slides.len(), 3, "the projection's");
        assert_eq!(seen.presentation[1].slides.len(), 2, "its own");
        assert_eq!(seen.presentation[1].languages.len(), 2);
        assert_eq!(
            seen.position,
            Some(RunningPresentationPosition::from_raw(1, 1, 4))
        );
        assert_eq!(seen.get_current_presentation_design(), design);

        // A view with nothing of its own shows what the projection shows.
        let other = running.seen_in(Division::View(Uuid::from_u128(9)));
        assert_eq!(other.position, running.position);
        assert_eq!(other.presentation[1].slides.len(), 4);
    }

    /// The number a position carries and the number the counter works out are
    /// the same number, however the position was reached.
    ///
    /// They are two pieces of arithmetic over the same running order — one
    /// kept up as the slides are stepped through, one worked out from where
    /// the position now is — and a counter that disagreed with the progress
    /// bar beside it would be the plainest possible sign that they had drifted.
    #[test]
    fn stepping_through_agrees_with_counting_up() {
        let mut running = service();
        running.jump_to(0, 0);

        for expected in 1..=7 {
            assert_eq!(
                running
                    .counter_in(Division::Projection)
                    .map(|(slide, _)| slide),
                Some(expected)
            );
            assert_eq!(
                running
                    .position
                    .as_ref()
                    .map(|position| position.slide_total() + 1),
                Some(expected),
                "the position's own running number went its own way"
            );
            running.next_slide();
        }
    }

    /// Nothing on screen is not a slide number.
    #[test]
    fn a_service_that_has_not_started_has_no_counter() {
        let mut running = service();
        running.position = None;

        assert_eq!(running.counter_in(Division::Projection), None);
        assert_eq!(running.counter_in(Division::View(phones())), None);
    }

    /// A seek to the same second twice is two commands. Without the count the
    /// second would look identical to the first, and a video that ran on past
    /// the mark would not be pulled back when the operator pressed again.
    #[test]
    fn test_seeking_twice_to_the_same_place_is_two_commands() {
        let mut playback = VideoPlayback::default();

        playback.seek(30.0);
        let first = playback.seek_to;
        playback.seek(30.0);

        assert_ne!(playback.seek_to, first, "the second ask was lost");
        assert_eq!(playback.seek_to.map(|(at, _)| at), Some(30.0));
    }

    /// Every button on the controls means the same thing wherever they are
    /// drawn — under the console's preview and in the detail view both.
    #[test]
    fn test_what_the_buttons_do() {
        let mut playback = VideoPlayback::default();

        playback.apply(VideoCommand::TogglePlay);
        assert!(playback.playing);
        playback.apply(VideoCommand::TogglePlay);
        assert!(!playback.playing);

        playback.apply(VideoCommand::Seek(30.0));
        assert_eq!(playback.position, 30.0);
        playback.apply(VideoCommand::Skip(-10.0));
        assert_eq!(playback.position, 20.0);

        playback.apply(VideoCommand::ToggleMute);
        assert!(playback.muted);
    }

    /// Turning the sound up is also how somebody unmutes: leaving it muted
    /// while the slider moved would look broken.
    #[test]
    fn test_turning_the_volume_up_unmutes() {
        let mut playback = VideoPlayback {
            muted: true,
            volume: 0.0,
            ..VideoPlayback::default()
        };

        playback.apply(VideoCommand::SetVolume(0.5));

        assert_eq!(playback.volume, 0.5);
        assert!(!playback.muted);

        // …and turning it all the way down does not unmute anything.
        playback.apply(VideoCommand::SetVolume(0.0));
        assert!(!playback.muted, "silence is not the same as pressing mute");
        assert_eq!(playback.volume, 0.0);
    }

    /// The scrubber moves under the finger rather than waiting for the window
    /// that is playing to report back.
    #[test]
    fn test_seeking_moves_the_reported_position_at_once() {
        let mut playback = VideoPlayback::default();

        playback.seek(42.0);

        assert_eq!(playback.position, 42.0);
    }

    /// Skipping back from near the start lands at the start, not before it.
    #[test]
    fn test_skipping_back_past_the_beginning_lands_at_the_beginning() {
        let mut playback = VideoPlayback {
            position: 3.0,
            duration: 100.0,
            ..VideoPlayback::default()
        };

        playback.skip(-10.0);

        assert_eq!(playback.seek_to.map(|(at, _)| at), Some(0.0));
    }

    /// …and skipping forward past the end lands at the end. Jumping past it
    /// would stop the video and look like a crash in front of the room.
    #[test]
    fn test_skipping_past_the_end_lands_at_the_end() {
        let mut playback = VideoPlayback {
            position: 95.0,
            duration: 100.0,
            ..VideoPlayback::default()
        };

        playback.skip(10.0);

        assert_eq!(playback.seek_to.map(|(at, _)| at), Some(100.0));
    }

    /// Before the length is known there is nothing to clamp against, and
    /// refusing to skip would leave the buttons dead for the first moment of
    /// every video.
    #[test]
    fn test_skipping_works_before_the_length_is_known() {
        let mut playback = VideoPlayback::default();

        playback.skip(10.0);

        assert_eq!(playback.seek_to.map(|(at, _)| at), Some(10.0));
    }

    /// The running position is a report, not a command. If it counted as a
    /// difference, the two windows would consider themselves out of step
    /// several times a second and push their whole state at one another.
    #[test]
    fn test_the_running_position_is_not_a_command() {
        let playing = VideoPlayback::default();
        let further_along = VideoPlayback {
            position: 61.0,
            duration: 120.0,
            ..playing
        };

        assert!(playing.commands_eq(&further_along));
    }

    /// Everything somebody can press is.
    #[test]
    fn test_everything_that_is_pressed_is_a_command() {
        let base = VideoPlayback::default();

        for changed in [
            VideoPlayback {
                playing: !base.playing,
                ..base.clone()
            },
            VideoPlayback {
                muted: !base.muted,
                ..base.clone()
            },
            VideoPlayback {
                volume: 0.4,
                ..base.clone()
            },
            VideoPlayback {
                seek_to: Some((12.0, 1)),
                ..base.clone()
            },
        ] {
            assert!(
                !base.commands_eq(&changed),
                "{changed:?} should have reached the other window"
            );
        }
    }

    #[test]
    fn test_running_presentation_serialization() {
        use crate::logic::sourcefiles::{SourceFile, SourceFileType};
        use cantara_songlib::slides::{EmptySlide, Slide, SlideContent};
        use std::path::PathBuf;

        let source_file = SourceFile {
            name: "Test Song".to_string(),
            path: PathBuf::from("test/path.song"),
            file_type: SourceFileType::Song,
            md5_hash: None,
            relative_path: None,
        };

        let slide = Slide {
            slide_content: SlideContent::Empty(EmptySlide {
                black_background: false,
            }),
            linked_file: None,
        };

        let chapter = SlideChapter::new(vec![slide], source_file, None, None);

        let rp = RunningPresentation::new(vec![chapter]);

        // Serialize to JSON
        let json = serde_json::to_string(&rp).expect("Failed to serialize RunningPresentation");
        assert!(!json.is_empty());

        // Deserialize back
        let rp2: RunningPresentation =
            serde_json::from_str(&json).expect("Failed to deserialize RunningPresentation");
        assert!(rp == rp2, "Deserialized presentation should match original");
        assert!(rp2.presentation.len() == 1);
        assert!(rp2.presentation[0].source_file.name == "Test Song");
        assert!(rp2.position.is_some());
        assert!(!rp2.is_black_screen);
    }

    /// A presentation of three slides, to move about in.
    fn three_slides() -> RunningPresentation {
        use crate::logic::sourcefiles::{SourceFile, SourceFileType};
        use cantara_songlib::slides::Slide;
        use std::path::PathBuf;

        let source_file = SourceFile {
            name: "Handout".to_string(),
            path: PathBuf::from("handout.pdf"),
            file_type: SourceFileType::Pdf,
            md5_hash: None,
            relative_path: None,
        };
        let slides: Vec<Slide> = (1..=3)
            .map(|page| Slide::new_pdf_page_slide("handout.pdf".to_string(), page))
            .collect();

        RunningPresentation::new(vec![SlideChapter::new(slides, source_file, None, None)])
    }

    /// Moving about a presentation: forwards, straight to a slide, and back.
    #[test]
    fn the_presentation_moves_where_it_is_told() {
        let mut rp = three_slides();
        assert_eq!(rp.position.as_ref().map(|p| p.slide_total()), Some(0));

        rp.next_slide();
        assert_eq!(rp.position.as_ref().map(|p| p.slide_total()), Some(1));

        rp.jump_to(0, 2);
        assert_eq!(rp.position.as_ref().map(|p| p.slide_total()), Some(2));

        rp.previous_slide();
        assert_eq!(rp.position.as_ref().map(|p| p.slide_total()), Some(1));
    }

    /// To either end of the chapter, and of the whole presentation, passing
    /// over chapters without slides.
    #[test]
    fn the_presentation_goes_to_the_ends() {
        let chapter = three_slides().presentation.remove(0);
        let mut empty = chapter.clone();
        empty.slides.clear();
        let mut rp = RunningPresentation::new(vec![
            empty.clone(),
            chapter.clone(),
            chapter.clone(),
            chapter,
            empty,
        ]);
        let at = |rp: &RunningPresentation| {
            rp.position
                .as_ref()
                .map(|position| (position.chapter(), position.chapter_slide()))
        };

        rp.jump_to(2, 1);
        assert!(!rp.is_first_slide_in_chapter());
        rp.last_slide_of_chapter();
        assert_eq!(at(&rp), Some((2, 2)));
        assert!(rp.is_last_slide_in_chapter());
        rp.restart_current_chapter();
        assert_eq!(at(&rp), Some((2, 0)));
        assert!(rp.is_first_slide_in_chapter());

        rp.last_slide();
        assert_eq!(at(&rp), Some((3, 2)));
        rp.first_slide();
        assert_eq!(at(&rp), Some((1, 0)));
    }

    /// There is no slide after the last one, and asking for one must leave the
    /// presentation where it is rather than run off the end.
    #[test]
    fn the_presentation_stops_at_the_last_slide() {
        let mut rp = three_slides();
        rp.jump_to(0, 2);
        rp.next_slide();

        assert_eq!(rp.position.as_ref().map(|p| p.slide_total()), Some(2));
    }

    /// A position outside the presentation is not a position: asking to jump
    /// there must change nothing.
    #[test]
    fn a_jump_outside_the_presentation_is_ignored() {
        let mut rp = three_slides();
        rp.jump_to(0, 1);

        rp.jump_to(0, 99);
        rp.jump_to(7, 0);

        assert_eq!(rp.position.as_ref().map(|p| p.slide_total()), Some(1));
    }

    /// The console lays a slide out at the size the presentation window is
    /// actually using, not at the monitor's. They are different numbers on any
    /// screen that is not at 100% scaling — the monitor is in physical pixels
    /// and a window at 150% is laid out at two thirds of it — and laying the
    /// preview out at the wrong one breaks its text in different places from
    /// the screen the audience is looking at.
    #[test]
    fn a_slide_is_laid_out_at_the_size_the_presentation_uses() {
        let mut rp = three_slides();
        rp.presentation_resolution = (1920, 1080);

        // Nothing measured yet: the monitor stands in.
        assert_eq!(rp.layout_size(), (1920.0, 1080.0));

        // Measured: a window on that monitor at 150% scaling.
        rp.presentation_layout = Some((1280.0, 720.0));
        assert_eq!(rp.layout_size(), (1280.0, 720.0));
    }

    /// The measurement is made in the presentation window and needed in the
    /// console, so it has to survive the comparison the windows sync through —
    /// otherwise the console never hears about it.
    #[test]
    fn the_layout_size_reaches_the_other_window() {
        let mut measured = three_slides();
        let unmeasured = measured.clone();
        measured.presentation_layout = Some((1280.0, 720.0));

        assert!(
            !measured.eq_ignoring_scroll(&unmeasured),
            "a window that has measured itself differs from one that has not"
        );
    }

    /// A service that has started is already in its first chapter, so the
    /// clock for that chapter runs from the start. Without this the first
    /// song of every service would show no time at all until the operator
    /// happened to move to the second one.
    #[test]
    fn the_first_chapter_is_being_timed_as_soon_as_the_service_starts() {
        assert!(
            service().chapter_entered_at.is_some(),
            "the first chapter of a started service is not being timed"
        );
    }

    /// Nothing is up, so there is nothing to time. A timer counting from the
    /// moment an empty running order was opened would be counting the
    /// operator's preparation.
    #[test]
    fn a_service_with_no_slides_times_nothing() {
        let empty = RunningPresentation::new(vec![]);

        assert_eq!(empty.position, None);
        assert_eq!(empty.chapter_entered_at, None);
    }

    /// A time nothing could have been entered at, used to tell "the clock was
    /// restarted" from "the clock was left alone".
    ///
    /// These tests cannot ask whether the timestamp *changed*: two readings
    /// of a millisecond clock inside one test are usually the same number, so
    /// a restarted clock and an untouched one look identical. Marking the
    /// field with a value the program would never write turns both questions
    /// into ones with a definite answer — and one that does not depend on how
    /// fast the machine running the tests is.
    fn long_ago() -> Option<Timestamp> {
        Some(Timestamp::from_milliseconds(0))
    }

    /// The rule the chapter timer exists for: moving between the verses of a
    /// song does not mean the song has started again. A preacher who moves to
    /// their second slide has not begun preaching afresh.
    #[test]
    fn moving_within_a_chapter_does_not_restart_its_clock() {
        let mut running = service();
        running.jump_to(0, 0);
        running.chapter_entered_at = long_ago();

        running.next_slide();

        assert_eq!(running.chapter_index(), Some(0), "still the first song");
        assert_eq!(
            running.chapter_entered_at,
            long_ago(),
            "the clock restarted inside the chapter"
        );
    }

    /// And the other half of it: leaving the chapter does restart it.
    #[test]
    fn arriving_in_another_chapter_starts_its_clock() {
        let mut running = service();
        running.jump_to(0, 2);
        running.chapter_entered_at = long_ago();

        // The last slide of the first song, so this crosses into the second.
        running.next_slide();

        assert_eq!(running.chapter_index(), Some(1), "the second song is up");
        assert_ne!(
            running.chapter_entered_at,
            long_ago(),
            "the second song is being timed from when the first one started"
        );
    }

    /// Going back is arriving somewhere too. The clock is "how long this has
    /// been up", not "how far through the service we are" — an operator who
    /// steps back into the previous song has that song up again, from now.
    #[test]
    fn going_back_into_the_previous_chapter_starts_its_clock_again() {
        let mut running = service();
        running.jump_to(1, 0);
        running.chapter_entered_at = long_ago();

        running.previous_slide();

        assert_eq!(running.chapter_index(), Some(0));
        assert_ne!(
            running.chapter_entered_at,
            long_ago(),
            "the clock was carried backwards along with the position"
        );
    }

    /// A jump from the sidebar is the third way of moving, and it has to
    /// behave like the other two. This is the case that a chapter clock
    /// written into `next_slide` and `previous_slide` alone would miss.
    #[test]
    fn a_jump_across_chapters_starts_the_clock_of_the_one_jumped_to() {
        let mut running = service();
        running.jump_to(0, 0);
        running.chapter_entered_at = long_ago();

        running.jump_to(1, 3);

        assert_ne!(
            running.chapter_entered_at,
            long_ago(),
            "jumping to another chapter left the previous chapter's clock running"
        );
    }

    /// What the speaker layout shows in its smaller box, inside a song.
    #[test]
    fn the_next_slide_is_the_one_after_this_one() {
        let mut running = service();
        running.jump_to(0, 0);

        assert_eq!(
            running.peek_next_slide().map(|(slide, _)| slide),
            running.presentation[0].slides.get(1).cloned()
        );
    }

    /// And across the end of one: what comes after the last verse of a song is
    /// the next element, which is exactly what somebody about to speak needs
    /// to see. A "next slide" that stopped at the chapter boundary would go
    /// blank at the very moment the speaker most wants to know what is coming.
    #[test]
    fn the_next_slide_reaches_into_the_following_chapter() {
        let mut running = service();
        // The last slide of the first song.
        running.jump_to(0, 2);

        assert_eq!(
            running.peek_next_slide().map(|(slide, _)| slide),
            running.presentation[1].slides.first().cloned(),
            "the next slide should be the second song's first"
        );
    }

    #[test]
    fn a_chapter_is_entered_at_its_first_slide() {
        let mut running = service();
        running.jump_to(0, 2);
        running.next_chapter();
        assert_eq!(running.position_in(Division::Projection), Some((1, 0)));

        running.next_slide();
        running.previous_chapter();
        assert_eq!(running.position_in(Division::Projection), Some((0, 0)));
    }

    #[test]
    fn a_chapter_without_slides_is_passed_over() {
        let mut running = service();
        let mut empty = running.presentation[0].clone();
        empty.slides.clear();
        running.presentation.insert(1, empty);

        running.next_chapter();
        assert_eq!(running.chapter_index(), Some(2));
        running.previous_chapter();
        assert_eq!(running.chapter_index(), Some(0));
    }

    #[test]
    fn the_ends_of_the_service_are_known() {
        let mut running = service();
        assert!(!running.has_previous_slide() && !running.has_previous_chapter());
        assert!(running.has_next_slide() && running.has_next_chapter());

        running.jump_to(1, 3);
        assert!(!running.has_next_slide() && !running.has_next_chapter());
        assert!(running.has_previous_slide() && running.has_previous_chapter());

        running.next_chapter();
        assert_eq!(running.position_in(Division::Projection), Some((1, 3)));
    }

    /// At the end of the service there is nothing next, and the layout says
    /// so rather than showing the first slide again.
    #[test]
    fn there_is_no_next_slide_at_the_end_of_the_service() {
        let mut running = service();
        running.jump_to(1, 3);

        assert_eq!(running.peek_next_slide(), None);
    }

    /// Looking ahead does not move the presentation. The clue is in the name,
    /// and getting it wrong would advance the projection every time a stage
    /// monitor redrew itself.
    #[test]
    fn peeking_at_the_next_slide_does_not_go_there() {
        let mut running = service();
        running.jump_to(0, 0);
        let before = running.position.clone();

        let _ = running.peek_next_slide();

        assert_eq!(running.position, before);
    }

    /// A jump that lands where it started changes nothing, so it does not
    /// restart the clock either — the sidebar is clicked on the current song
    /// often enough for this to matter.
    #[test]
    fn a_jump_within_the_same_chapter_leaves_its_clock_alone() {
        let mut running = service();
        running.jump_to(0, 0);
        running.chapter_entered_at = long_ago();

        running.jump_to(0, 2);

        assert_eq!(running.chapter_entered_at, long_ago());
    }
}
