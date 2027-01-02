//! The designs of the monitor view: what a musician or speaker sees on a
//! screen of their own.

use super::*;

/// A view for the platform: the speaker, the musicians, the technician.
///
/// It shows the same presentation as the wall, read differently — what is up,
/// what is next, how long this has been going on. It never controls anything;
/// the one place that drives a presentation is the presenter console.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct MonitorDesign {
    /// The look it shares with an audience design: fonts, colours, padding.
    ///
    /// Embedded rather than restated so that the existing design editor edits
    /// this half — one font editor, one colour picker, one preview. Some of
    /// its fields mean nothing here and are documented as ignored:
    /// `vertical_alignment` and `background_image` are the layout's business,
    /// not the design's, once there is more than one thing on the screen.
    pub base: PresentationDesignTemplate,

    /// How the slides are arranged.
    pub layout: MonitorLayout,

    /// What is shown alongside them.
    pub widgets: Vec<MonitorWidget>,

    /// What a later Cantara has to say here. See [`crate::logic::unknown`].
    #[serde(flatten)]
    pub unknown: crate::logic::unknown::Unknown,
}

impl MonitorDesign {
    /// Whether anything on this view changes with the clock rather than with
    /// the presentation.
    ///
    /// The window redraws its widgets on a timer of its own. A view served
    /// over the network cannot: it is rendered to HTML when something changes,
    /// and a clock is not something that changes — so a stage monitor on a
    /// phone showed the time the slide came up and held it until the next
    /// slide. Asked by [`crate::logic::network_host`], which re-renders while
    /// this is true.
    #[cfg_attr(
        not(any(test, feature = "desktop")),
        allow(
            dead_code,
            reason = "only a desktop build serves a stream to re-render"
        )
    )]
    pub fn has_live_widget(&self) -> bool {
        self.widgets.iter().any(|widget| {
            matches!(
                widget.kind,
                WidgetKind::Clock { .. } | WidgetKind::ChapterTimer { .. }
            )
        })
    }
}

/// How a monitor view arranges the slides.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum MonitorLayout {
    /// Every slide of the service, the current one marked, the ones before and
    /// after it readable.
    ///
    /// The presenter console's list without the buttons — and it is that list,
    /// shared, rather than a second one that looks like it.
    SlideList {
        /// How many slides either side are drawn. `None` draws them all and
        /// keeps the current one in view.
        context: Option<usize>,
    },

    /// The current slide large, the next one small. For whoever is speaking.
    Speaker {
        /// How much of the layout the next slide takes, from 0.0 to 1.0.
        ///
        /// Of the *height* when it sits below, of the *width* when it sits
        /// beside — the share is of whichever direction the two are stacked
        /// in, so that moving one to the other side keeps its proportion.
        ///
        /// Read through [`Self::speaker_share`], which keeps it inside the
        /// range a layout can actually use: a share of 0.9 would leave the
        /// speaker reading the *next* slide, and one of 0.0 would draw a strip
        /// of nothing.
        next_slide_share: f64,

        /// Where the next slide sits.
        #[serde(default)]
        next_position: SpeakerNextPosition,
    },
}

/// Where the smaller slide sits in a speaker layout.
///
/// Both are useful and which is depends on the screen. A monitor on the floor
/// in front of the platform is wide and short — two slides stacked on it leave
/// each of them a letterbox, and side by side each gets a usable shape. A
/// monitor turned upright, or one on a stand beside the lectern, is the other
/// way round.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SpeakerNextPosition {
    /// Under the current slide. What the layout has always done.
    #[default]
    Below,

    /// Beside it, to the right.
    Right,
}

impl SpeakerNextPosition {
    /// Both, in the order the editor offers them.
    pub const ALL: [SpeakerNextPosition; 2] =
        [SpeakerNextPosition::Below, SpeakerNextPosition::Right];

    /// The translation key for what this is called.
    pub fn label_key(self) -> &'static str {
        match self {
            SpeakerNextPosition::Below => "settings.monitor_next_below",
            SpeakerNextPosition::Right => "settings.monitor_next_right",
        }
    }

    /// A stable name for a `<select>` to hand back. Not the translated label,
    /// for the reason [`DesignKind::value`] gives.
    pub fn value(self) -> &'static str {
        match self {
            SpeakerNextPosition::Below => "below",
            SpeakerNextPosition::Right => "right",
        }
    }

    /// Reads back what [`value`](Self::value) wrote.
    pub fn from_value(value: &str) -> SpeakerNextPosition {
        match value {
            "right" => SpeakerNextPosition::Right,
            _ => SpeakerNextPosition::Below,
        }
    }
}

impl Default for MonitorLayout {
    fn default() -> Self {
        // The list is the one that needs no explaining: it is what a
        // technician already recognises from the console.
        MonitorLayout::SlideList { context: Some(2) }
    }
}

impl MonitorLayout {
    /// The smallest and largest share of the height the next slide may take.
    ///
    /// Not a matter of taste: outside these the layout stops being what it is
    /// called. A stored value out of range — a settings file edited by hand, a
    /// slider that once allowed more — is brought back into it rather than
    /// drawn.
    pub const SPEAKER_SHARE_RANGE: std::ops::RangeInclusive<f64> = 0.1..=0.5;

    /// What share of the height the next slide actually gets.
    pub fn speaker_share(share: f64) -> f64 {
        // A NaN out of a settings file compares false against everything, so
        // it is replaced rather than clamped — `f64::clamp` panics on one.
        if share.is_nan() {
            return *Self::SPEAKER_SHARE_RANGE.start();
        }
        share.clamp(
            *Self::SPEAKER_SHARE_RANGE.start(),
            *Self::SPEAKER_SHARE_RANGE.end(),
        )
    }
}

/// Something shown on a monitor view beside the slides.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct MonitorWidget {
    pub kind: WidgetKind,
    pub placement: WidgetPlacement,
}

/// What a widget shows.
///
/// User-supplied widgets — WebAssembly, by decision 2 of the spec — are not
/// here yet and are the last thing to be built, behind an explicit opt-in on
/// import. A design that carries executable code carries it to whoever it is
/// sent to.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum WidgetKind {
    /// The time, and optionally the date, in the language Cantara is running
    /// in. The format is the locale's rather than a string the user writes:
    /// a German installation should get a German date without configuring one.
    Clock { with_date: bool },

    /// How long the service has been in the current chapter — how long the
    /// sermon has run, how long this song has gone on.
    ///
    /// Counts from [`crate::logic::states::RunningPresentation::chapter_entered_at`].
    ChapterTimer {
        /// After how many seconds the timer says so, by drawing itself
        /// differently. `None` never does.
        ///
        /// The point of the widget for a preacher who has been asked to keep
        /// to twenty minutes, and the reason it is a warning rather than
        /// anything louder: nothing here interrupts a service.
        warn_after_seconds: Option<u32>,
    },
}

/// Which corner of the monitor view a widget sits in.
///
/// Corners rather than coordinates. A monitor is read at a glance from a few
/// metres away by someone who is about to speak, and the useful question is
/// "out of the way of the text, somewhere I can find it" — which four answers
/// cover, and which a pair of numbers makes worse by allowing the widget to be
/// put on top of the slide.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum WidgetPlacement {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}
