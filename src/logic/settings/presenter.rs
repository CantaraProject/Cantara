//! How the presenter console and the selection page are laid out, and what
//! happens between and after slides.

use super::*;

/// The view mode for the presenter console left panel.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Default)]
pub enum PresenterConsoleView {
    /// Text-based list view (default, existing behaviour)
    #[default]
    Text,
    /// Grid overview showing slide thumbnails grouped by chapter
    Grid,
}

/// The view the program opens with.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum StartView {
    /// Where a presentation is put together.
    #[default]
    Selection,
    /// Where one element is looked at and edited.
    Detail,
}

/// Represents an individual source-type button in the selection sidebar.
/// The order of these values in `Settings::sidebar_order` determines the
/// display order of the sidebar icons.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SelectionSidebarType {
    Songs,
    Pictures,
    Markdown,
    Videos,
    /// PDF files as well as PowerPoint and OpenDocument presentations. They
    /// are read and shown in different ways, and to whoever builds a service
    /// they are formats of the same thing. PDF files had an entry of their own
    /// in settings written before, which now names this one.
    #[serde(alias = "Pdfs")]
    Presentations,
    Bible,
}

impl SelectionSidebarType {
    /// The list files of this type are in.
    pub fn of(file_type: SourceFileType) -> Self {
        match file_type {
            SourceFileType::Song => Self::Songs,
            SourceFileType::Image => Self::Pictures,
            SourceFileType::Video => Self::Videos,
            SourceFileType::Markdown => Self::Markdown,
            SourceFileType::Pdf | SourceFileType::Presentation => Self::Presentations,
            SourceFileType::Bible => Self::Bible,
        }
    }

    /// The types of file in this list, the other way round from [`Self::of`].
    pub fn file_types(self) -> &'static [SourceFileType] {
        match self {
            Self::Songs => &[SourceFileType::Song],
            Self::Pictures => &[SourceFileType::Image],
            Self::Markdown => &[SourceFileType::Markdown],
            Self::Videos => &[SourceFileType::Video],
            Self::Presentations => &[SourceFileType::Pdf, SourceFileType::Presentation],
            Self::Bible => &[SourceFileType::Bible],
        }
    }
}

/// The design chosen for a list of the library, see
/// [`Settings::design_choice`](super::Settings::design_choice).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DesignChoice {
    /// The position of the design, or `None` for the general one.
    Same(Option<usize>),
    /// The types of file in the list have different ones.
    Mixed,
}

/// Returns the default sidebar order: Songs → Pictures → Videos →
/// presentation files → Markdown → Bible.
///
/// Videos sit beside pictures because that is what they are to somebody
/// building a service: something to show rather than something to read.
///
/// A user who has already arranged the sidebar has their order kept, and it
/// will not mention videos — see [`Settings::ensure_sidebar_order`], which adds
/// what is missing rather than replacing what is there.
pub fn default_sidebar_order() -> Vec<SelectionSidebarType> {
    vec![
        SelectionSidebarType::Songs,
        SelectionSidebarType::Pictures,
        SelectionSidebarType::Videos,
        SelectionSidebarType::Presentations,
        SelectionSidebarType::Markdown,
        SelectionSidebarType::Bible,
    ]
}

/// Specifies what happens after the last slide of a chapter when a timer is active.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Default, Debug)]
pub enum AfterLastSlide {
    /// Go to the next slide in the next chapter (if available), default behavior.
    #[default]
    GoToNextChapter,
    /// Restart from the first slide of the current chapter.
    RestartCurrentChapter,
}

/// Settings for the automatic slide advance timer.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct SlideTimerSettings {
    /// Number of seconds before automatically advancing to the next slide.
    pub timer_seconds: u32,
    /// What to do after reaching the last slide of the chapter.
    pub after_last_slide: AfterLastSlide,
}

impl Default for SlideTimerSettings {
    fn default() -> Self {
        SlideTimerSettings {
            timer_seconds: 5,
            after_last_slide: AfterLastSlide::default(),
        }
    }
}

impl SlideTimerSettings {
    /// The longest a slide may be left to stand before the timer moves on.
    ///
    /// An hour. Longer than any slide in a service, and — the reason it is a
    /// hard limit rather than a suggestion — well inside what a browser's
    /// `setTimeout` can be given. That takes a *signed 32-bit* count of
    /// milliseconds: past about 24.9 days it overflows and the timer fires
    /// **immediately** instead of never. A slide set to advance in a year
    /// would advance at once, in front of the congregation.
    pub const MAX_SECONDS: u32 = 3600;

    /// The wait a timer will actually use.
    ///
    /// The editor's field states the same bounds, but a field is not the only
    /// way a value gets in: a running order is a file, and one written by hand
    /// or by an older version can say anything. Read through here rather than
    /// trusted, so the two cannot disagree — and so the bound is stated once.
    pub fn usable_seconds(seconds: u32) -> u32 {
        seconds.clamp(1, Self::MAX_SECONDS)
    }
}

/// The transition effect to use between slides.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Default, Debug)]
pub enum SlideTransition {
    /// No transition – slide appears instantly.
    None,
    /// Fade in (default, previously hardcoded).
    #[default]
    Fade,
    /// Slide in from the right (new slide enters from right).
    SlideFromRight,
    /// Slide in from the left (new slide enters from left).
    SlideFromLeft,
    /// Zoom in from the center.
    ZoomIn,
    /// Transform one slide into the next: text that appears on both slides
    /// travels to its new place instead of being faded out and back in.
    Morph,
}
