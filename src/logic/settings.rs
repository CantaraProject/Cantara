//! This module contains the logic and structures for managing, loading and saving the program's settings.

use crate::logic::css::{CssFontFamily, CssString};
use crate::logic::reorder;
use crate::logic::sourcefiles::{ImageSourceFile, SourceFile};
use crate::logic::tag_mapping::TagMapping;
// The directory scan and the paths it works on exist on the desktop only; the
// web build reads its repositories from an in-memory VFS instead.
#[cfg(not(target_arch = "wasm32"))]
use crate::logic::sourcefiles::{count_source_files, get_source_files};
// `Path` goes with the directory scan above and so is desktop-only; `PathBuf`
// is not — `repository_folder` hands one back on every target.
use cantara_songlib::slides::SlideSettings;
use dioxus::prelude::*;
use reqwest::Client as AsyncClient;
use rgb::*;
use rust_i18n::t;
use serde::{Deserialize, Serialize};
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use std::{
    fs,
    io::{self, Write},
};
#[cfg(not(target_arch = "wasm32"))]
use tempfile::TempDir;
use uuid::Uuid;
use zip::ZipArchive;

/// Returns the settings of the program
///
/// # Panics
/// When the settings are not available -> if you call this function before they are set in the main function.
pub fn use_settings() -> Signal<Settings> {
    use_context()
}

/// The struct representing Cantara's settings.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Settings {
    /// A vector with the repositories which Cantara uses
    /// This should at least contain one element.
    pub repositories: Vec<Repository>,

    /// A boolean variable which is set to true when the initial wizard has been completed once.
    /// It can't be changed from the user interface.
    pub wizard_completed: bool,

    /// The configured presentation designs in Cantara.
    /// There is a default added when none is found.
    #[serde(default = "default_presentation_design_vec")]
    pub presentation_designs: Vec<PresentationDesign>,

    /// The configured song slide settings in Cantara
    /// There is a default added when none is found.
    #[serde(default = "default_song_slide_vec")]
    pub song_slide_settings: Vec<SongSlideSettings>,

    /// Which of the [`presentation_designs`](Self::presentation_designs) an
    /// element is shown with when it does not name one of its own.
    ///
    /// Kept as a position in the list rather than as a copy of the design, so
    /// that editing that design reaches every presentation built from it.
    /// Zero — the first design — is what a settings file written before this
    /// existed reads as, which is the behaviour it had.
    #[serde(default)]
    pub default_design_index: usize,

    /// Which of the [`song_slide_settings`](Self::song_slide_settings) an
    /// element is divided into slides by when it does not name its own. See
    /// [`default_design_index`](Self::default_design_index).
    #[serde(default)]
    pub default_slide_settings_index: usize,

    /// Which repository an imported selection puts songs into that the
    /// library does not have yet.
    ///
    /// Only a local folder can be written to, so a position naming any other
    /// kind of repository is read as "the first local one" — see
    /// [`Self::import_repository_index`].
    #[serde(default)]
    pub import_repository_index: usize,

    /// A boolean variable which determines if presentations should start in fullscreen mode by default.
    #[serde(default = "default_always_start_fullscreen")]
    pub always_start_fullscreen: bool,

    /// What the projection's screen *was*, before views existed.
    ///
    /// Not a setting any more, however much it looks like one: the only thing
    /// that reads it is [`ensure_views`](Self::ensure_views), which runs once,
    /// on a settings file written before views arrived, and seeds the
    /// projection's view from it. Everything since then asks the view.
    ///
    /// Kept so that an old file still migrates. The screen settings write the
    /// reference view instead — see decision D1 of
    /// `docs/specs/0007-screen-map.md`, which is also where the story of this
    /// field being a control that did nothing is told.
    #[serde(default)]
    pub presentation_screen: Option<String>,

    /// The name of the monitor to use for the presenter console. None means automatic (prefer primary).
    #[serde(default)]
    pub presenter_screen: Option<String>,

    /// Whether to show the presenter console when starting a presentation.
    #[serde(default = "default_show_presenter_console")]
    pub show_presenter_console: bool,

    /// Whether to show the presenter console in the main window instead of a separate window.
    #[serde(default = "default_presenter_console_in_main_window")]
    pub presenter_console_in_main_window: bool,

    /// Which view mode to use for the presenter console left panel.
    #[serde(default)]
    pub presenter_console_view: PresenterConsoleView,

    /// The thumbnail column width (in pixels) for the presenter console grid view.
    #[serde(default = "default_presenter_console_grid_size")]
    pub presenter_console_grid_size: u32,

    /// The order of the source-type filter buttons in the selection sidebar.
    /// When `None` or empty, the default order (Songs → Pictures → PDFs) is used.
    #[serde(default)]
    pub sidebar_order: Vec<SelectionSidebarType>,

    /// Whether the live preview is docked into the presentation design editor
    /// on narrow screens. Wide screens always show it beside the settings, so
    /// this only records the choice made where space is tight.
    #[serde(default = "default_show_design_preview")]
    pub show_design_preview: bool,

    /// How a running presentation is offered to browsers on the network.
    ///
    /// Whether it *is* offered is not kept here: streaming is switched on for
    /// the presentation at hand, next to the rest of its options, and is not
    /// something the program should quietly start doing again next time it
    /// opens. These are the settings that describe *how*, and they are worth
    /// keeping.
    #[serde(default)]
    pub stream: StreamSettings,

    /// Tag names this installation reads as other tag names.
    ///
    /// A library grown from several collections calls the same thing by
    /// several names, and a meta line asking for `{{composer}}` stays empty
    /// for the files that say `author`. These rules close that gap at the
    /// moment the slides are built — no file is touched, and a rule removed
    /// here leaves everything exactly as it was. See
    /// [`crate::logic::tag_mapping`].
    #[serde(default)]
    pub tag_mappings: Vec<TagMapping>,

    /// Every surface a running presentation is shown on.
    ///
    /// Empty in a settings file written before views existed, and filled in
    /// from the old fields when one is read — see [`Settings::ensure_views`].
    /// It is never left empty afterwards: a Cantara with no views has nowhere
    /// to put a presentation.
    #[serde(default)]
    pub views: Vec<View>,

    /// Which of [`views`](Self::views) is the reference.
    ///
    /// Slide numbers, the presenter console's counting and the whole-multiple
    /// rule on slide divisions all need one authoritative sequence of slides,
    /// and this names the view whose sequence that is. It is the projection,
    /// in every configuration that has one.
    ///
    /// A position rather than a flag on the view itself, because exactly one
    /// view has to be it: two views both claiming to be the reference, or none
    /// claiming it, are states a flag makes representable and this does not.
    /// Out of range is read as the first view — see
    /// [`Settings::reference_view`].
    #[serde(default)]
    pub reference_view_index: usize,

    /// The Cantara servers this program is logged in to. A library on one of
    /// them is a repository of the kind [`RepositoryType::Server`], naming the
    /// instance by its uuid. See [`crate::logic::server`].
    #[serde(default)]
    pub server_instances: Vec<crate::logic::server::ServerInstance>,
}

/// What the streaming server is set up to do, when it is switched on.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct StreamSettings {
    /// The port to listen on.
    pub port: u16,

    /// What a viewer has to type before they are shown anything.
    ///
    /// Empty means no password at all: anyone on the network who opens the
    /// address can watch, which is usually the point in a hall full of people.
    /// It travels in the clear either way — this is plain HTTP on a local
    /// network, and a password here keeps the curious out, not an attacker.
    pub password: String,

    /// What someone has to type before they may *drive* the presentation from
    /// a browser.
    ///
    /// Deliberately not [`Self::password`]. That one is meant to be given out
    /// — read from the front, printed in a sheet — and everyone who has it
    /// would otherwise be able to take the service over.
    ///
    /// Empty means the console is open to anyone who can reach the address.
    /// That is the operator's decision to make and not the program's: a
    /// locked room on a network with nothing else on it is a real situation,
    /// and a program that insists on a password there is in the way rather
    /// than being careful. The panel with the switch says plainly what an
    /// empty one means.
    #[serde(default)]
    pub remote_password: String,

    /// Which of [`Settings::presentation_designs`] the phones are shown, as an
    /// index into that list. `None` — the ordinary case — means they are shown
    /// the same design as the projection.
    ///
    /// An index rather than a copy, so that editing a design reaches the
    /// stream as it reaches the wall. The two lists a user maintains are
    /// exactly the choice on offer here: a stream design is a presentation
    /// design, built and previewed in the same editor.
    #[serde(default)]
    pub design_index: Option<usize>,

    /// The same, for [`Settings::song_slide_settings`] — how a song is divided
    /// into slides for a phone.
    ///
    /// What is chosen here is not always what is used: the projection is the
    /// reference, and the line wrap is reconciled against it by
    /// [`crate::logic::stream_view::stream_slide_settings`].
    #[serde(default)]
    pub slide_settings_index: Option<usize>,
}

impl Default for StreamSettings {
    fn default() -> Self {
        StreamSettings {
            port: default_stream_port(),
            password: String::new(),
            remote_password: String::new(),
            design_index: None,
            slide_settings_index: None,
        }
    }
}

/// The port streaming listens on unless it is changed.
///
/// High enough to need no privileges, and not one of the ports something else
/// on a church laptop is likely to have taken.
pub const fn default_stream_port() -> u16 {
    8420
}

/// One surface a running presentation is shown on.
///
/// Cantara had exactly two of these and neither was a value: the projection
/// was a screen name and a default design, the stream was [`StreamSettings`],
/// and the code that served each was written separately. A monitor view for
/// the platform is a third, and a fourth and fifth are the same request again
/// — so a view becomes something the user makes as many of as they need, and
/// the two that already existed become the first two entries in the list.
///
/// See `docs/specs/0003-add-monitor-view.md`.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct View {
    /// What tells this view from every other, for as long as it exists.
    ///
    /// Nothing needed one while a view was only ever read as "the entry at
    /// position 2": the list is short and the editor addresses it by position.
    /// A *running order* cannot. An element that says "on the stage monitor,
    /// use this design" has to keep meaning that when the views above it are
    /// reordered or deleted — and a position does not survive either, silently
    /// naming the neighbour instead. A selection also travels to another
    /// computer, where position means nothing at all.
    ///
    /// Generated once, when the view is made, and never changed afterwards.
    /// A settings file from before this existed gets one per view when it is
    /// read; see [`Settings::ensure_views`].
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,

    /// What the user calls it — "Beamer", "Bühne", "Band".
    ///
    /// Only ever shown, never matched on. Two views may share a name; what
    /// tells them apart is their [`id`](Self::id).
    pub name: String,

    /// Which of [`Settings::presentation_designs`] this view is shown in.
    ///
    /// `None` means "whatever the reference view shows", which is what the
    /// stream has always meant by leaving its design unset, and what the
    /// projection means by having no design of its own beyond
    /// [`Settings::default_design_index`].
    ///
    /// An index rather than a copy, so that editing a design reaches every
    /// view built from it. An index past the end of the list is read as
    /// `None` rather than as a reason to fall over in the middle of a service
    /// — see [`Settings::design_of_view`].
    #[serde(default)]
    pub design_index: Option<usize>,

    /// The same, for [`Settings::song_slide_settings`] — how a song is divided
    /// into slides for this view.
    ///
    /// What is chosen is not always what is used: the reference view is the
    /// reference, and the line wrap is reconciled against it by
    /// [`crate::logic::stream_view::stream_slide_settings`], so that a slide
    /// change on the wall never lands in the middle of a slide anywhere else.
    #[serde(default)]
    pub slide_settings_index: Option<usize>,

    /// Where this view is shown.
    pub output: ViewOutput,

    /// Whether this view is running.
    ///
    /// Changeable while a presentation is on, from the selection screen. So
    /// this is not only a starting condition: switching it on mid-service has
    /// to open the window or add the route against a presentation that is
    /// already running, and show it the presentation as it stands rather than
    /// waiting for the next slide change.
    #[serde(default)]
    pub enabled: bool,

    /// Where in the service this view is looking.
    #[serde(default)]
    pub focus: ViewFocus,
}

/// Where a view is shown.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub enum ViewOutput {
    /// A window on a screen.
    ///
    /// `None` picks one the way the projection has always picked one: the
    /// first non-primary monitor, falling back to whatever there is. See
    /// [`crate::logic::screens::resolve_monitor`], which stays the one place
    /// that answers "which screen, and what if it is gone".
    Screen { monitor_name: Option<String> },

    /// A path on the network helper's port — `/`, `/stage`, `/band`.
    ///
    /// The port, the password and the remote console belong to the server and
    /// stay in [`StreamSettings`]: they are the same for every view served,
    /// and a view does not get to choose them.
    Network { path: String },
}

/// Where in the service a view is looking.
///
/// A band monitor showing the next song while the sermon is on the wall is a
/// real request, so views do not all have to be in the same place. What does
/// not change is that there is one authoritative sequence of slides — the
/// reference view's — that everything else is described against.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub enum ViewFocus {
    /// Show whatever the reference view shows.
    ///
    /// The ordinary case, and the only one the reference view itself may have.
    #[default]
    Follow,

    /// Show a fixed chapter, from its first slide, wherever the service
    /// actually is.
    Chapter { index: usize },

    /// Show a fixed chapter and a fixed slide within it.
    Slide { chapter: usize, slide: usize },
}

/// Where the presenter console is served from, on the helper's port.
///
/// This and [`ASSETS_PREFIX`] live here, beside the validation that needs
/// them, because the settings are what has to refuse a colliding path and the
/// settings are compiled for every target — the servers that claim them are
/// desktop-only. The console's router reads these rather than repeating the
/// strings.
pub const CONSOLE_PATH: &str = "/console";

/// Where the helper serves Cantara's own assets from. See [`CONSOLE_PATH`].
pub const ASSETS_PREFIX: &str = "/assets";

/// Every path on the helper's port that is already taken.
///
/// Two handlers on one path is a panic in the server thread, and the helper
/// goes on reporting itself as up while answering nothing. That is the failure
/// this list exists to prevent, and it is worth preventing where the user
/// types the path rather than where the service starts.
///
/// It is longer than it looks like it should be because *two* routers are
/// merged onto that one socket: the presenter console's
/// ([`crate::logic::network_server`]) and the stream's
/// ([`crate::logic::stream::server`]). The stream's routes sit at the top
/// level beside the console's — `/state`, `/events` and the rest are what its
/// own page fetches from — so they are as taken as `/console` is.
///
/// The stream server cannot be named from here on every target, so a test in
/// that module checks each route it declares against this list. That test is
/// what keeps the two from drifting; this array is where the answer lives.
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "read by `check_network_path`, which no editor calls yet"
    )
)]
const RESERVED_PATHS: &[&str] = &[
    CONSOLE_PATH,
    ASSETS_PREFIX,
    // The stream's own routes, merged onto the same socket.
    "/state",
    "/events",
    "/abcjs.js",
    "/media",
    "/video",
    "/login",
];

/// Why a network path cannot be used.
///
/// Kept apart from the message shown for it so that the reason can be
/// translated where it is displayed, rather than English being baked in here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "no editor offers a path to type yet")
)]
pub enum PathProblem {
    /// Empty, or only a slash and nothing else.
    Empty,
    /// Does not begin with a slash.
    NotAbsolute,
    /// Holds something other than letters, digits, `-`, `_` and one leading
    /// slash.
    BadCharacter,
    /// One of the paths the server has already claimed.
    Reserved,
}

/// Whether `path` may be given to a view.
///
/// The rules are deliberately narrow. This is user input that becomes a route
/// on a live server, and the set of paths worth allowing — a word, in the
/// user's own language, naming a monitor — is much smaller than the set of
/// paths that would parse. Anything rejected here is something nobody needs to
/// have working during a service.
///
/// `/` itself is allowed and is the stream's own path: the bare address is
/// what a congregation is given, and it was the viewer's before views existed.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "no editor offers a path to type yet")
)]
pub fn check_network_path(path: &str) -> Result<(), PathProblem> {
    if path == "/" {
        return Ok(());
    }

    let Some(rest) = path.strip_prefix('/') else {
        return Err(if path.is_empty() {
            PathProblem::Empty
        } else {
            PathProblem::NotAbsolute
        });
    };

    if rest.is_empty() {
        return Err(PathProblem::Empty);
    }

    if !rest
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_')
    {
        return Err(PathProblem::BadCharacter);
    }

    // Compared without regard to case because a browser will not distinguish
    // them either: `/Console` reaching the console would make the reservation
    // pointless.
    let video_handler = format!("/{}", crate::logic::video::VIDEO_HANDLER);
    if RESERVED_PATHS
        .iter()
        .copied()
        .chain(std::iter::once(video_handler.as_str()))
        .any(|taken| taken.eq_ignore_ascii_case(path))
    {
        return Err(PathProblem::Reserved);
    }

    Ok(())
}

/// The design preview starts docked: seeing the effect of a setting is the
/// point of the editor, and it can be folded away when space is tight.
fn default_show_design_preview() -> bool {
    true
}

/// The view mode for the presenter console left panel.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Default)]
pub enum PresenterConsoleView {
    /// Text-based list view (default, existing behaviour)
    #[default]
    Text,
    /// Grid overview showing slide thumbnails grouped by chapter
    Grid,
}

/// Represents an individual source-type button in the selection sidebar.
/// The order of these values in `Settings::sidebar_order` determines the
/// display order of the sidebar icons.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SelectionSidebarType {
    Songs,
    Pictures,
    Pdfs,
    Markdown,
    Videos,
}

/// Returns the default sidebar order: Songs → Pictures → Videos → PDFs → Markdown.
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
        SelectionSidebarType::Pdfs,
        SelectionSidebarType::Markdown,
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

impl Default for Settings {
    fn default() -> Self {
        Self {
            repositories: vec![],
            wizard_completed: false,
            presentation_designs: default_presentation_design_vec(),
            song_slide_settings: default_song_slide_vec(),
            default_design_index: 0,
            default_slide_settings_index: 0,
            import_repository_index: 0,
            always_start_fullscreen: default_always_start_fullscreen(),
            presentation_screen: None,
            presenter_screen: None,
            show_presenter_console: default_show_presenter_console(),
            presenter_console_in_main_window: default_presenter_console_in_main_window(),
            presenter_console_view: PresenterConsoleView::default(),
            stream: StreamSettings::default(),
            presenter_console_grid_size: default_presenter_console_grid_size(),
            sidebar_order: default_sidebar_order(),
            show_design_preview: default_show_design_preview(),
            tag_mappings: Vec::new(),
            views: Vec::new(),
            reference_view_index: 0,
            server_instances: Vec::new(),
        }
    }
}

fn default_presenter_console_grid_size() -> u32 {
    250
}

/// This creates the default presentation designs
fn default_presentation_design_vec() -> Vec<PresentationDesign> {
    vec![PresentationDesign::default()]
}

/// This creates the default slide settings
fn default_song_slide_vec() -> Vec<SongSlideSettings> {
    vec![SongSlideSettings::default()]
}

/// This returns the default value for always_start_fullscreen
fn default_always_start_fullscreen() -> bool {
    false
}

/// This returns the default value for show_presenter_console
fn default_show_presenter_console() -> bool {
    true
}

/// This returns the default value for presenter_console_in_main_window
fn default_presenter_console_in_main_window() -> bool {
    true
}

/// Bring a stored settings document up to the current shape.
///
/// Cantara 0.3 and earlier wrote `show_meta_information` as one of the strings
/// `"None"`, `"FirstSlide"`, `"LastSlide"` or `"FirstSlideAndLastSlide"`,
/// because the song library modelled it as an enum. Version 0.2 of the library
/// replaced that with a struct of three independent flags so that the title
/// slide became selectable on its own.
///
/// Without this step the whole settings file would fail to parse and
/// [`Settings::load`] would fall back to the defaults, silently discarding
/// every repository, presentation design and font the user had set up.
fn migrate_settings_json(json: &str) -> String {
    let Ok(mut document) = serde_json::from_str::<serde_json::Value>(json) else {
        // Not valid JSON at all; leave it to the caller's error handling.
        return json.to_string();
    };

    fn upgrade(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                // `SlideSettings::show_chords` came with a newer song library
                // and has no serde default there, so a file written before it
                // would not parse at all. Chords were shown before, so `true`.
                if map.contains_key("show_spoiler") && !map.contains_key("show_chords") {
                    map.insert("show_chords".to_string(), serde_json::Value::Bool(true));
                }
                if let Some(meta) = map.get("show_meta_information")
                    && let Some(name) = meta.as_str()
                {
                    let (title_slide, first_slide, last_slide) = match name {
                        "FirstSlide" => (false, true, false),
                        "LastSlide" => (false, false, true),
                        "FirstSlideAndLastSlide" => (false, true, true),
                        // "None" and anything unrecognised mean "nowhere".
                        _ => (false, false, false),
                    };
                    map.insert(
                        "show_meta_information".to_string(),
                        serde_json::json!({
                            "title_slide": title_slide,
                            "first_slide": first_slide,
                            "last_slide": last_slide,
                        }),
                    );
                }
                for nested in map.values_mut() {
                    upgrade(nested);
                }
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(upgrade),
            _ => {}
        }
    }

    upgrade(&mut document);
    serde_json::to_string(&document).unwrap_or_else(|_| json.to_string())
}

/// Moves a chosen position along after the entry at `removed` has been deleted.
///
/// The chosen entry itself becoming "no choice" is deliberate: the thing that
/// was picked is gone, and the alternative — leaving the position and letting
/// it point past the end — comes back to life the moment the list grows again,
/// silently choosing something the user never picked.
fn forget_choice(chosen: &mut Option<usize>, removed: usize) {
    match *chosen {
        Some(index) if index == removed => *chosen = None,
        Some(index) if index > removed => *chosen = Some(index - 1),
        _ => {}
    }
}

/// The same, for a choice that has no "none" to fall back to and so falls back
/// to the first.
fn shift_default(chosen: &mut usize, removed: usize) {
    if *chosen == removed {
        *chosen = 0;
    } else if *chosen > removed {
        *chosen -= 1;
    }
}

/// Renumbers a stored choice after the entry at `from` was moved to `landed`.
/// A choice of nothing stays a choice of nothing.
fn follow_choice(chosen: &mut Option<usize>, from: usize, landed: usize) {
    if let Some(index) = *chosen {
        *chosen = Some(reorder::index_after_move(index, from, landed));
    }
}

/// Where the settings live in the browser's local storage. The desktop keeps
/// them in a file instead, whose location `get_settings_file` decides.
#[cfg(target_arch = "wasm32")]
const SETTINGS_KEY: &str = "cantara-settings";

impl Settings {
    /// Load settings from storage or creates a new default settings if
    /// the program is run for the first time.
    pub fn load() -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            let mut settings = crate::logic::web_storage::text(SETTINGS_KEY)
                .and_then(|stored| Self::from_stored(&stored))
                .unwrap_or_else(Self::started_fresh);
            settings.ensure_bundled_repos();
            // The web build a server serves is set up by that server: its
            // libraries are the repositories, and there is nothing for the
            // first-start wizard to ask.
            #[cfg(feature = "server-client")]
            {
                settings.wizard_completed = true;
            }
            crate::logic::server::register(&settings.server_instances);
            settings
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            // A settings file that cannot be read or understood is not worth
            // reporting: the defaults are a working configuration, and the
            // wizard picks the user up from there.
            //
            // Whether there *is* one is a different question from whether it
            // could be read, and the two are kept apart here: a file that is
            // there but unreadable is not a first start, and must not lead to
            // a Cantara 2 configuration being imported over settings that are
            // merely damaged. Only a file which is plainly not there is a
            // first start; if not even the path can be determined, nothing
            // could be written out afterwards either, so no import is run.
            let read = get_settings_file().map(std::fs::read_to_string);
            let first_start = matches!(
                &read,
                Some(Err(error)) if error.kind() == std::io::ErrorKind::NotFound
            );
            let mut settings = read
                .and_then(|result| result.ok())
                .and_then(|content| Self::from_stored(&content))
                .unwrap_or_else(Self::started_fresh);

            // Nobody starts with an empty program if they have been using
            // Cantara 2: their library, design and metadata line are on this
            // machine already. See [`crate::logic::legacy_import`].
            if first_start
                && let Some(report) =
                    crate::logic::legacy_import::import_from_cantara_2(&mut settings)
            {
                crate::logic::legacy_import::leave_notice(report);
            }

            // Where the libraries on servers are to be fetched from, and with
            // which token — the repositories only name the instance.
            crate::logic::server::register(&settings.server_instances);

            settings
        }
    }

    /// The settings a stored document describes, brought up to the current
    /// shape.
    ///
    /// The whole of reading a settings file that is not the reading: migrate
    /// the document, parse it, then run every fixup. Both places that load —
    /// the desktop from a file, the browser from local storage — did these
    /// three steps in a row with nothing shared but the habit, which is
    /// exactly the arrangement [`bring_up_to_date`](Self::bring_up_to_date)
    /// was written to end and only got half of.
    ///
    /// `None` when the document cannot be understood at all. That is not an
    /// error worth reporting: the defaults are a working configuration and the
    /// wizard picks the user up from there. It *is* worth keeping separate
    /// from a file that is simply not there, which is a first start and means
    /// something else entirely — see [`load`](Self::load).
    ///
    /// This is also the only way the migration can be tested as the one thing
    /// it is. Testing the steps separately says nothing about the order they
    /// run in, and the order is where a migration goes wrong.
    pub fn from_stored(json: &str) -> Option<Self> {
        let mut settings: Settings = serde_json::from_str(&migrate_settings_json(json)).ok()?;
        settings.bring_up_to_date();
        Some(settings)
    }

    /// The configuration somebody starting with no settings gets.
    ///
    /// The defaults *plus the fixups* — not the bare defaults. A default
    /// `Settings` has no views in it at all, so a first start that skipped
    /// this would come up with nothing to project onto.
    pub(crate) fn started_fresh() -> Self {
        let mut settings = Self::default();
        settings.bring_up_to_date();
        settings
    }

    /// Save the current settings to storage.
    ///
    /// A failure is written to the log and otherwise passed over: most of the
    /// places that save do so as a side effect of an edit, and a dialog there
    /// would interrupt what the user is doing for something they can do
    /// nothing about. Where losing the settings is the point — leaving the
    /// settings page — [`Settings::try_save`] says what went wrong instead.
    pub fn save(&self) {
        if let Err(error) = self.try_save() {
            dioxus::logger::tracing::error!("the settings could not be saved: {error}");
        }
    }

    /// Save the current settings to storage, and say why if that did not work.
    ///
    /// The message is meant to be shown: it names the file or the storage that
    /// could not be written, so that a settings directory that is read-only or
    /// full is something the user can act on rather than guess at.
    pub fn try_save(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|error| format!("the settings could not be encoded: {error}"))?;

        #[cfg(target_arch = "wasm32")]
        {
            let storage = crate::logic::web_storage::storage()
                .ok_or_else(|| "this browser offers no local storage".to_string())?;
            storage
                .set_item(SETTINGS_KEY, &json)
                .map_err(|_| "the browser refused to store the settings".to_string())?;
            Ok(())
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let file = get_settings_file()
                .ok_or_else(|| "no settings file location could be determined".to_string())?;

            if let Some(folder) = get_settings_folder()
                && let Err(error) = fs::create_dir_all(&folder)
            {
                return Err(format!(
                    "{} could not be created: {error}",
                    folder.display()
                ));
            }

            // Not `std::fs::write`: that empties the file before it writes,
            // and a save cut short would lose every setting there is.
            crate::logic::atomic_file::write(&file, json)
                .map_err(|error| format!("{} could not be written: {error}", file.display()))
        }
    }

    /// Add a new repository folder given as String to the settings if the repository is not already present (avoiding duplicates).
    pub fn add_repository_folder(&mut self, folder: String) {
        let name: &str = get_last_dir(&folder).unwrap_or(&folder);

        self.repositories
            .push(Repository::new_local_folder(name.into(), folder));
    }

    /// Add a new remote ZIP repository given as URL to the settings.
    /// The name will be derived from the URL if possible.
    ///
    /// **Platform-specific behaviour on WASM:** if `url` is a GitHub archive URL
    /// (e.g. `https://github.com/owner/repo/archive/refs/heads/main.zip` or a
    /// `codeload.github.com` download link), the repository is stored as
    /// [`RepositoryType::GitHub`] instead of [`RepositoryType::RemoteZip`]. This
    /// avoids CORS failures caused by GitHub's redirect chain to `codeload.github.com`,
    /// and always resolves to the default branch via the GitHub API.
    ///
    /// # Arguments
    /// * `url` - The URL to the ZIP file
    pub fn add_remote_zip_repository_url(&mut self, url: String) {
        // GitHub archive URLs should be stored as GitHub-type repositories:
        // - On WASM this avoids CORS issues caused by GitHub's redirect chain
        // - On mobile/desktop this ensures a consistent download path via the GitHub API
        if let Some((owner, repo)) = RepositoryType::parse_github_from_zip_url(&url) {
            self.add_github_repository(owner, repo, None);
            return;
        }

        // Extract a name from the URL (last part of the path before the extension)
        let name = url
            .split('/')
            .next_back()
            .unwrap_or(&url)
            .split('.')
            .next()
            .unwrap_or(&url)
            .to_string();

        self.repositories
            .push(Repository::new_remote_zip(name, url));
    }

    /// Add a new GitHub repository to the settings.
    ///
    /// # Arguments
    /// * `owner` - The GitHub repository owner (user or organization)
    /// * `repo` - The GitHub repository name
    /// * `token` - An optional personal access token for private repositories
    pub fn add_github_repository(&mut self, owner: String, repo: String, token: Option<String>) {
        self.repositories
            .push(Repository::new_github(owner, repo, token));
    }

    /// The files of the given repositories.
    ///
    /// Taking the repositories rather than the whole settings lets a caller
    /// depend on just those: the scan reads every file to fingerprint it and
    /// parses every PDF for the search cache, so it must not be triggered by an
    /// unrelated setting.
    pub async fn sourcefiles_of_async(repositories: &[Repository]) -> Vec<SourceFile> {
        let mut source_files: Vec<SourceFile> = vec![];

        for repo in repositories {
            let files = repo.repository_type.get_files_async().await;
            source_files.extend(files);
        }

        source_files.sort();
        source_files.dedup();

        source_files
    }

    /// Ensures that at least one presentation design exists.
    /// If there are no presentation designs, a default one is created.
    pub fn ensure_default_presentation_design(&mut self) {
        if self.presentation_designs.is_empty() {
            self.presentation_designs
                .push(PresentationDesign::default());
        }
    }

    /// The design an element is shown with when it does not name one itself.
    ///
    /// A position that no longer has a design behind it — the chosen one was
    /// deleted since — falls back to the first rather than leaving the
    /// presentation without a design in the middle of a service.
    pub fn default_presentation_design(&self) -> PresentationDesign {
        self.presentation_designs
            .get(self.default_design_index)
            .or_else(|| self.presentation_designs.first())
            .cloned()
            .unwrap_or_default()
    }

    /// The slide division an element is given when it does not name one
    /// itself. Falls back like [`Self::default_presentation_design`].
    pub fn default_song_slide_settings(&self) -> SlideSettings {
        self.song_slide_settings
            .get(self.default_slide_settings_index)
            .or_else(|| self.song_slide_settings.first())
            .map(|named| named.settings.clone())
            .unwrap_or_default()
    }

    /// Which repositories an import could be written into.
    ///
    /// A downloaded one is a copy of somebody else's library that is unpacked
    /// again on every start, so writing a song into it would lose the song.
    /// Only a folder on this computer is offered.
    pub fn writable_repositories(&self) -> Vec<(usize, &Repository)> {
        self.repositories
            .iter()
            .enumerate()
            .filter(|(_, repository)| {
                matches!(
                    repository.repository_type,
                    RepositoryType::LocaleFilePath(_)
                ) && repository.writing_permissions
            })
            .collect()
    }

    /// The folder a repository is, where it is one on this computer.
    ///
    /// `None` for a downloaded repository, which is unpacked afresh on every
    /// start — a song written into one would be gone by the next.
    pub fn repository_folder(&self, index: usize) -> Option<PathBuf> {
        match self
            .repositories
            .get(index)
            .map(|repository| &repository.repository_type)
        {
            Some(RepositoryType::LocaleFilePath(path)) => Some(PathBuf::from(path)),
            _ => None,
        }
    }

    /// Deletes the design at `index`, and moves every stored choice along with
    /// it.
    ///
    /// The choices — the general default, what the streamed view is set to,
    /// what each view is set to — are kept as positions in this list, and
    /// `Vec::remove` shifts everything after the hole down by one. Deleting a
    /// design therefore silently re-pointed every choice that sat after it at
    /// its neighbour: a service set up to project design 3 would quietly start
    /// projecting what used to be design 4. Nothing catches this later,
    /// because the position is perfectly valid — it simply means something
    /// else now.
    ///
    /// Doing the deletion here rather than at the button is the point. The
    /// bookkeeping belongs with the list it is about, where it cannot be left
    /// out of a second caller.
    ///
    /// The last design is never deleted: a presentation cannot be shown
    /// without one. And the slide divisions are left alone — the two lists
    /// used to be deleted in step, position for position, which stopped
    /// meaning anything once either could be put in order on its own. See
    /// `docs/specs/0006-reorder-designs-and-slide-settings.md`, question 2.
    pub fn delete_presentation_design(&mut self, index: usize) {
        if index >= self.presentation_designs.len() || self.presentation_designs.len() <= 1 {
            return;
        }

        self.presentation_designs.remove(index);
        forget_choice(&mut self.stream.design_index, index);
        shift_default(&mut self.default_design_index, index);
        // Every view holds the same kind of position into the same list, so
        // every view moves by the same rule. A view whose design was the one
        // deleted falls back to the reference view's, which is what `None`
        // has always meant.
        for view in &mut self.views {
            forget_choice(&mut view.design_index, index);
        }
    }

    /// Deletes the slide division at `index`, by the same rules as
    /// [`Self::delete_presentation_design`]: every stored choice moves with
    /// the list, and the last division is never deleted.
    ///
    /// The settings page used to do this itself, with a plain `Vec::remove`
    /// on a copy of the list — which re-pointed the default and every view at
    /// the neighbour of the division that was deleted.
    pub fn delete_song_slide_settings(&mut self, index: usize) {
        if index >= self.song_slide_settings.len() || self.song_slide_settings.len() <= 1 {
            return;
        }

        self.song_slide_settings.remove(index);
        forget_choice(&mut self.stream.slide_settings_index, index);
        shift_default(&mut self.default_slide_settings_index, index);
        for view in &mut self.views {
            forget_choice(&mut view.slide_settings_index, index);
        }
    }

    /// Moves the design at `from` into the gap `to` — see
    /// [`crate::logic::reorder`] for how gaps are counted — and says where it
    /// landed. `None`, and nothing changed, when that is no move.
    ///
    /// Every stored choice is a position in this list, so every one is
    /// renumbered with the move. Without that, dragging the default design to
    /// the end of the list would make whatever slid into its place the
    /// default: the same defect deleting used to have, and harder to notice,
    /// because the list is exactly as long as before.
    pub fn move_presentation_design(&mut self, from: usize, to: usize) -> Option<usize> {
        let landed = reorder::move_into_gap(&mut self.presentation_designs, from, to)?;

        follow_choice(&mut self.stream.design_index, from, landed);
        self.default_design_index =
            reorder::index_after_move(self.default_design_index, from, landed);
        for view in &mut self.views {
            follow_choice(&mut view.design_index, from, landed);
        }
        Some(landed)
    }

    /// The same, for the slide divisions.
    ///
    /// An unnamed division is called by its position, and keeps being called
    /// by its position after the move — so its name changes with it. That is
    /// what was decided in `0006`, question 3.
    pub fn move_song_slide_settings(&mut self, from: usize, to: usize) -> Option<usize> {
        let landed = reorder::move_into_gap(&mut self.song_slide_settings, from, to)?;

        follow_choice(&mut self.stream.slide_settings_index, from, landed);
        self.default_slide_settings_index =
            reorder::index_after_move(self.default_slide_settings_index, from, landed);
        for view in &mut self.views {
            follow_choice(&mut view.slide_settings_index, from, landed);
        }
        Some(landed)
    }

    /// Ensures that at least one slide division exists, as
    /// [`Self::ensure_default_presentation_design`] does for designs.
    ///
    /// This used to keep at least as many divisions as designs, a leftover
    /// from when the two lists were treated as pairs. They are not: each is
    /// its own list, put in order on its own, and all either needs is not to
    /// be empty.
    pub fn ensure_default_song_slide_settings(&mut self) {
        if self.song_slide_settings.is_empty() {
            self.song_slide_settings.push(SongSlideSettings::default());
        }
    }

    /// Puts any sidebar entry the saved order does not mention at the end of
    /// it.
    ///
    /// The order is the user's arrangement and is kept as they left it. But it
    /// was written out when Cantara had fewer kinds of source than it has now,
    /// and an entry that is in no saved order is an icon that never appears —
    /// which is how adding videos would have hidden them from everybody who had
    /// ever touched the sidebar.
    ///
    /// Appended rather than inserted in the default position: the point of a
    /// saved order is that things stay where they were put, and the new one has
    /// nowhere it has to be.
    pub fn ensure_sidebar_order(&mut self) {
        if self.sidebar_order.is_empty() {
            self.sidebar_order = default_sidebar_order();
            return;
        }

        for entry in default_sidebar_order() {
            if !self.sidebar_order.contains(&entry) {
                self.sidebar_order.push(entry);
            }
        }
    }

    /// Everything a freshly read configuration needs before it is used.
    ///
    /// The desktop and the web build read their settings from different
    /// places, and both then had the same list of fixups written out after it.
    /// The two lists drifted the moment one of them gained a step — so there
    /// is one list, here, and the two callers differ only in where the JSON
    /// came from.
    ///
    /// Every step is safe to run on settings that need none of it: that is
    /// what makes it callable on the default configuration and on one read
    /// from a file of any age.
    fn bring_up_to_date(&mut self) {
        self.ensure_default_presentation_design();
        self.ensure_default_song_slide_settings();
        self.ensure_sidebar_order();
        self.ensure_views();
        self.migrate_github_zip_repos();
    }

    /// Builds the view list from the two outputs Cantara used to have, for a
    /// settings file written before views existed.
    ///
    /// Both are always created, and the result behaves exactly as the old
    /// fields did:
    ///
    /// * The projection, enabled, with no design of its own — which is what
    ///   "the design this service uses" has always meant for the wall, and
    ///   which keeps following [`Self::default_design_index`] when the user
    ///   changes it. It is the reference view.
    /// * The stream, *disabled*, carrying whatever design and division the
    ///   user had chosen for it. Disabled because whether streaming is on has
    ///   deliberately never been remembered between sessions — see
    ///   [`Self::stream`] — so an enabled stream view would start putting the
    ///   service on the network for people who had never asked it to.
    ///
    /// The stream view is created even for somebody who has never streamed,
    /// because the alternative is guessing from settings that look untouched,
    /// and a disabled view costs nothing but the line it takes up.
    ///
    /// Does nothing once there are views: this is a migration, not a repair,
    /// and a user who has deleted a view is not to have it put back on the
    /// next start.
    pub fn ensure_views(&mut self) {
        if !self.views.is_empty() {
            return;
        }

        self.views = vec![
            View {
                id: Uuid::new_v4(),
                name: t!("settings.view_projection").to_string(),
                design_index: None,
                slide_settings_index: None,
                output: ViewOutput::Screen {
                    monitor_name: self.presentation_screen.clone(),
                },
                enabled: true,
                focus: ViewFocus::Follow,
            },
            View {
                id: Uuid::new_v4(),
                name: t!("settings.view_stream").to_string(),
                design_index: self.stream.design_index,
                slide_settings_index: self.stream.slide_settings_index,
                output: ViewOutput::Network {
                    path: "/".to_string(),
                },
                enabled: false,
                focus: ViewFocus::Follow,
            },
        ];
        self.reference_view_index = 0;
    }

    /// The addresses the helper should serve, and which view is at each.
    ///
    /// One list, built here, because it was built in two places: once when the
    /// stream switch is thrown and once on every change to the presentation.
    /// The two had drifted into filtering differently — harmlessly, as it
    /// happened, but the next difference would not have been — and neither of
    /// them checked the path at all.
    ///
    /// # Why the path is checked again here
    ///
    /// The editor already refuses an address that
    /// [`check_network_path`] does not like, and that is the right place for
    /// it: the person typing gets told why. But **a field is not the only way
    /// a value gets in.** The settings are a file. It can be edited by hand,
    /// written by a version of Cantara that allowed something this one does
    /// not, or copied from another installation.
    ///
    /// A bad address that reaches the helper does not fail loudly. A path with
    /// characters the router cannot match simply never answers; a *reserved*
    /// one — `/console`, `/media`, `/state` — is quietly shadowed by the real
    /// route that owns it, so the view exists, the switch says the stream is
    /// on, and the address shows somebody else's page. Dropping it here means
    /// the view is unreachable, which is the same outcome, arrived at without
    /// the router being asked to arbitrate.
    #[cfg(feature = "network")]
    pub fn served_views(&self) -> Vec<crate::logic::network_server::ServedView> {
        // Addresses already given out, so that a second view claiming one is
        // caught here rather than downstream.
        //
        // The helper keeps a map from path to view. Two views at `/stage`
        // means one entry, so the second view simply *is not served* — the
        // list in the settings shows it, the switch says the stream is on, and
        // whoever opens that address is shown the other view's design. Nothing
        // anywhere reports it. That is the same shape as the reserved-path
        // problem below and needs the same treatment.
        //
        // Compared without regard to case, because a browser will not
        // distinguish `/Stage` from `/stage` either — see `check_network_path`,
        // which reserves its own paths the same way.
        let mut taken: Vec<String> = Vec::new();

        self.views
            .iter()
            .filter_map(|view| match &view.output {
                ViewOutput::Network { path } => Some((view.id, path)),
                ViewOutput::Screen { .. } => None,
            })
            .filter(|(_, path)| match check_network_path(path) {
                Ok(()) => true,
                Err(problem) => {
                    log::error!("the view at {path} is not served: {problem:?}");
                    false
                }
            })
            .filter(|(_, path)| {
                // The first view to claim an address keeps it. Which of the two
                // that is hardly matters — both readings are arbitrary — but
                // *saying* one of them is not served does.
                if taken.iter().any(|other| other.eq_ignore_ascii_case(path)) {
                    log::error!("two views are set to {path}; only the first is served");
                    return false;
                }
                taken.push((*path).clone());
                true
            })
            .map(|(id, path)| crate::logic::network_server::ServedView {
                path: path.clone(),
                id,
            })
            .collect()
    }

    /// Adds a view, and answers where it went.
    ///
    /// A new view starts as a screen view that names no screen, no design and
    /// no division: "another window, showing what the projection shows". That
    /// is the least surprising thing a freshly added entry can do, and every
    /// part of it is one choice away from what the user actually wants.
    ///
    /// It starts *enabled*, because somebody who has just pressed "add view"
    /// wants it. `place_screen_views` will give it a screen no other view has
    /// taken.
    pub fn add_view(&mut self, name: String) -> usize {
        self.views.push(View {
            id: Uuid::new_v4(),
            name,
            design_index: None,
            slide_settings_index: None,
            output: ViewOutput::Screen { monitor_name: None },
            enabled: true,
            focus: ViewFocus::Follow,
        });
        self.views.len() - 1
    }

    /// Removes the view at `index`, and moves the reference along with it.
    ///
    /// Refuses to remove the reference view: slide numbers, the console's
    /// counting and every other view's "same as the reference" are described
    /// against it, and a configuration without one is not a configuration.
    /// The editor does not offer the button; this is what makes it true rather
    /// than merely unoffered.
    ///
    /// Answers whether anything was removed, so a caller can say why not.
    pub fn delete_view(&mut self, index: usize) -> bool {
        if index >= self.views.len() || index == self.reference_view_index {
            return false;
        }

        self.views.remove(index);

        // `Vec::remove` shifts everything after the hole down by one, so a
        // reference sitting after it now names its neighbour. The same
        // bookkeeping as `delete_presentation_design`, and here for the same
        // reason: it belongs with the list it is about.
        if self.reference_view_index > index {
            self.reference_view_index -= 1;
        }

        true
    }

    /// The view everything else is described against.
    ///
    /// Falls back to the first view when the stored position names one that is
    /// no longer there, for the reason every other index in this file does: a
    /// service is not the place to discover that a number is out of date.
    /// `None` only when there are no views at all, which
    /// [`ensure_views`](Self::ensure_views) makes sure does not happen to a
    /// loaded configuration.
    #[cfg_attr(
        not(any(test, feature = "desktop")),
        allow(dead_code, reason = "only a desktop build opens a window per view")
    )]
    pub fn reference_view(&self) -> Option<&View> {
        self.views
            .get(self.reference_view_index)
            .or_else(|| self.views.first())
    }

    /// Where [`reference_view`](Self::reference_view) is in the list.
    ///
    /// The same answer, as a position rather than a borrow, for an editor that
    /// has to *write* to that view — the projection's screen is set that way,
    /// through the view rather than through a field of its own. Carries the
    /// same fallback, so the two cannot disagree about which view is meant.
    #[cfg_attr(
        not(any(test, feature = "desktop")),
        allow(dead_code, reason = "only a desktop build chooses a screen")
    )]
    pub fn reference_view_position(&self) -> Option<usize> {
        if self.views.get(self.reference_view_index).is_some() {
            return Some(self.reference_view_index);
        }
        (!self.views.is_empty()).then_some(0)
    }

    /// The design a view is shown in, or `None` for "the same as the
    /// reference view".
    ///
    /// The one place that reads a view's design choice, so that the rule for
    /// an index left pointing past the end of the list — read as no choice,
    /// rather than panicking or silently showing the wrong design — is stated
    /// once. Same rule as [`crate::logic::stream_view::ViewDefaults`],
    /// which this eventually replaces.
    pub fn design_of_view(&self, view: &View) -> Option<PresentationDesign> {
        view.design_index
            .and_then(|index| self.presentation_designs.get(index).cloned())
    }

    /// The view the network stream is.
    ///
    /// The first one with a [`ViewOutput::Network`] output. There is exactly
    /// one in every configuration `ensure_views` has touched, and until
    /// stage 3b of the spec it is also the only one the helper can serve —
    /// which is why this answers "the stream" rather than "the streams".
    pub fn stream_view(&self) -> Option<&View> {
        self.views.get(self.stream_view_index()?)
    }

    /// Where [`stream_view`](Self::stream_view) is in the list, for an editor
    /// that has to write to it.
    pub fn stream_view_index(&self) -> Option<usize> {
        self.views
            .iter()
            .position(|view| matches!(view.output, ViewOutput::Network { .. }))
    }

    /// The monitor design the view at `index` is shown in, if it is shown in
    /// one.
    ///
    /// `None` for a view that does not exist, one that names no design of its
    /// own, and one whose design is an audience design — all three mean "draw
    /// this the way Cantara has always drawn a presentation", which is what a
    /// window with no answer here does.
    ///
    /// Looked up rather than carried into the window, so that editing a design
    /// during a service reaches the window showing it. That is the same reason
    /// views hold positions into the design list rather than copies of a
    /// design.
    pub fn monitor_design_of_view(&self, index: usize) -> Option<MonitorDesign> {
        let view = self.views.get(index)?;
        self.design_of_view(view)?
            .presentation_design_settings
            .monitor()
            .cloned()
    }

    /// The slide division a view uses, or `None` for the reference view's.
    /// See [`design_of_view`](Self::design_of_view).
    pub fn slide_settings_of_view(&self, view: &View) -> Option<SlideSettings> {
        view.slide_settings_index.and_then(|index| {
            self.song_slide_settings
                .get(index)
                .map(|named| named.settings.clone())
        })
    }

    /// Migrates any `RemoteZip` repositories whose URLs are GitHub archive URLs
    /// (github.com/.../archive/... or codeload.github.com/...) to `GitHub` type repositories.
    ///
    /// This avoids CORS issues on WASM caused by GitHub's redirect chain, and on mobile
    /// it ensures a consistent download path via the GitHub API which always fetches the
    /// default branch, avoiding failures from stale branch references.
    pub fn migrate_github_zip_repos(&mut self) {
        for repo in &mut self.repositories {
            if let RepositoryType::RemoteZip(url) = &repo.repository_type
                && let Some((owner, repo_name)) = RepositoryType::parse_github_from_zip_url(url)
            {
                repo.repository_type = RepositoryType::GitHub {
                    owner,
                    repo: repo_name,
                    token: None,
                };
            }
        }
    }

    /// On WASM, ensures that all build-time bundled repositories are present in the
    /// settings and their embedded file data is loaded into the in-memory VFS.
    ///
    /// Bundled repositories are configured via the `CANTARA_BUNDLED_REPOS` environment
    /// variable at build time (set in CI/CD). They are:
    /// - Added as `GitHub`-type repositories with `removable: false`
    /// - Not modifiable or deletable by the user in WebAssembly
    /// - Automatically skip the welcome wizard when present
    ///
    /// This method is a no-op when no repositories were bundled at build time.
    #[cfg(target_arch = "wasm32")]
    pub fn ensure_bundled_repos(&mut self) {
        use crate::logic::bundled_repos;

        let bundled = bundled_repos::get_bundled_repos();
        if bundled.is_empty() {
            return;
        }

        // Always populate WEB_FILES with embedded data (in-memory, lost on page reload)
        let files = bundled_repos::get_bundled_files();
        if !files.is_empty() {
            WEB_FILES.with(|web_files| {
                let mut web_files = web_files.borrow_mut();
                for (path, data) in files {
                    web_files
                        .entry(path.to_string())
                        .or_insert_with(|| data.to_vec());
                }
            });
        }

        let mut changed = false;

        // Add bundled repos to settings if not already present
        for &(owner, repo) in bundled {
            let already_exists = self.repositories.iter().any(|r| {
                matches!(
                    &r.repository_type,
                    RepositoryType::GitHub { owner: o, repo: r, .. }
                    if o == owner && r == repo
                )
            });
            if !already_exists {
                let mut new_repo =
                    Repository::new_github(owner.to_string(), repo.to_string(), None);
                new_repo.removable = false;
                self.repositories.push(new_repo);
                changed = true;
            }
        }

        // Ensure bundled repos are always non-removable (even if loaded from storage)
        for r in &mut self.repositories {
            if let RepositoryType::GitHub {
                owner, repo: rname, ..
            } = &r.repository_type
                && bundled
                    .iter()
                    .any(|&(o, n)| o == owner.as_str() && n == rname.as_str())
                && r.removable
            {
                r.removable = false;
                changed = true;
            }
        }

        // Skip the wizard when bundled repos are present
        if !self.wizard_completed {
            self.wizard_completed = true;
            changed = true;
        }

        if changed {
            self.save();
        }
    }
}

/// This struct reprents a repository
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Repository {
    /// A user given name for the repository which makes it easier to identify it
    pub name: String,

    /// Whether the repository is removable
    pub removable: bool,

    /// Whether the user has writing permissions to the repository
    pub writing_permissions: bool,

    /// The type of the repository-linked to it are additional information
    pub repository_type: RepositoryType,
}

impl Repository {
    /// Cleans up any temporary resources associated with this repository
    pub fn cleanup(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        match &self.repository_type {
            RepositoryType::RemoteZip(url) => {
                RepositoryType::cleanup_temp_dir(url);
            }
            RepositoryType::GitHub { owner, repo, .. } => {
                RepositoryType::cleanup_temp_dir(&RepositoryType::github_cache_key(owner, repo));
            }
            _ => {}
        }
    }

    pub fn new_local_folder(name: String, path: String) -> Self {
        Repository {
            name,
            removable: true,
            writing_permissions: true,
            repository_type: RepositoryType::LocaleFilePath(path),
        }
    }

    /// Creates a new repository that downloads and extracts a remote ZIP file.
    ///
    /// # Arguments
    /// * `name` - A user-friendly name for the repository
    /// * `url` - The URL to the ZIP file
    ///
    /// # Returns
    /// A new `Repository` instance configured to use a remote ZIP file
    pub fn new_remote_zip(name: String, url: String) -> Self {
        Repository {
            name,
            removable: true,
            writing_permissions: false, // ZIP repositories are read-only
            repository_type: RepositoryType::RemoteZip(url),
        }
    }

    /// Creates a new repository backed by a GitHub repository via the GitHub API.
    ///
    /// # Arguments
    /// * `owner` - The owner of the GitHub repository (user or organization)
    /// * `repo` - The name of the GitHub repository
    /// * `token` - An optional personal access token for private repositories
    ///
    /// # Returns
    /// A new `Repository` instance configured to use a GitHub repository
    pub fn new_github(owner: String, repo: String, token: Option<String>) -> Self {
        let name = format!("{}/{}", owner, repo);
        Repository {
            name,
            removable: true,
            writing_permissions: false, // GitHub repositories are read-only
            repository_type: RepositoryType::GitHub { owner, repo, token },
        }
    }

    /// How many files this repository holds, for the settings page to show.
    ///
    /// Deliberately *not* the length of [`RepositoryType::get_files_async`]:
    /// that reads and hashes every file of the library, which is seconds of
    /// work for a number next to a folder name — and the settings page asked
    /// for it once per repository every time it was drawn.
    pub async fn get_source_file_count_async(&self) -> usize {
        self.repository_type.get_file_count_async().await
    }
}

/// The enum represents the different types of repositories.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum RepositoryType {
    /// A repository that is a local folder represented by a file path.
    LocaleFilePath(String),

    /// A repository that is a remote URL.
    /// Hint: This is not implemented yet!
    Remote(String),

    /// A repository that is a remote ZIP file which is downloaded and extracted temporarily.
    /// The String contains the URL to the ZIP file.
    RemoteZip(String),

    /// A library on a Cantara server. The server is the instance of
    /// [`Settings::server_instances`] with that uuid; the files are kept in a
    /// cache on this computer by version, so the library stays usable without
    /// a network. See [`crate::logic::server`].
    Server {
        instance: uuid::Uuid,
        tenant: uuid::Uuid,
        library: uuid::Uuid,
        /// Whether pictures, PDFs and videos are kept on this computer as
        /// well, so that the whole library works without a network. Songs and
        /// Markdown always are; without this, the rest is fetched when it is
        /// first used and let go again after a week unused (Q13).
        #[serde(default = "crate::logic::server::offline_by_default")]
        offline: bool,
    },

    /// A repository that is a GitHub repository, accessed via the GitHub API.
    /// The zipball of the default branch (main/master) is downloaded and extracted.
    GitHub {
        /// The owner of the GitHub repository (user or organization)
        owner: String,
        /// The name of the GitHub repository
        repo: String,
        /// An optional personal access token for authenticating with private repositories
        token: Option<String>,
    },
}

// On non-WASM platforms, extracted ZIPs are stored in TempDir instances on the filesystem.
#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    static TEMP_DIRS: std::cell::RefCell<std::collections::HashMap<String, TempDir>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

// On WASM, extracted ZIP contents are stored in memory (virtual filesystem).
#[cfg(target_arch = "wasm32")]
thread_local! {
    static WEB_FILES: std::cell::RefCell<std::collections::HashMap<String, Vec<u8>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Strips a `refs/heads/` or `refs/tags/` prefix from a git ref string,
/// returning just the branch or tag name.
#[cfg(any(target_arch = "wasm32", test))]
fn normalize_git_ref(ref_part: &str) -> &str {
    ref_part
        .strip_prefix("refs/heads/")
        .or_else(|| ref_part.strip_prefix("refs/tags/"))
        .unwrap_or(ref_part)
}

/// On WASM, transforms GitHub archive URLs to GitHub API zipball URLs
/// which support CORS headers required by browser fetch.
/// Non-GitHub URLs are returned unchanged.
#[cfg(any(target_arch = "wasm32", test))]
fn cors_friendly_url(url: &str) -> String {
    // Transform https://github.com/{owner}/{repo}/archive/... to
    // https://api.github.com/repos/{owner}/{repo}/zipball/{ref}
    if let Some(rest) = url.strip_prefix("https://github.com/") {
        let parts: Vec<&str> = rest.splitn(3, '/').collect();
        if parts.len() == 3 {
            let owner = parts[0];
            let repo = parts[1];
            if let Some(archive_path) = parts[2].strip_prefix("archive/") {
                let ref_part = archive_path.strip_suffix(".zip").unwrap_or(archive_path);
                return format!(
                    "https://api.github.com/repos/{}/{}/zipball/{}",
                    owner,
                    repo,
                    normalize_git_ref(ref_part)
                );
            }
        }
    }
    // Transform https://codeload.github.com/{owner}/{repo}/legacy.zip/{ref} and
    // https://codeload.github.com/{owner}/{repo}/zip/{ref} to
    // https://api.github.com/repos/{owner}/{repo}/zipball/{ref}
    if let Some(rest) = url.strip_prefix("https://codeload.github.com/") {
        let parts: Vec<&str> = rest.splitn(3, '/').collect();
        if parts.len() == 3 {
            let owner = parts[0];
            let repo = parts[1];
            let ref_path = parts[2]
                .strip_prefix("legacy.zip/")
                .or_else(|| parts[2].strip_prefix("zip/"));
            if let Some(ref_part) = ref_path {
                return format!(
                    "https://api.github.com/repos/{}/{}/zipball/{}",
                    owner,
                    repo,
                    normalize_git_ref(ref_part)
                );
            }
        }
    }
    url.to_string()
}

impl RepositoryType {
    /// Cleans up the temporary directory for a specific URL (desktop only).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn cleanup_temp_dir(url: &str) {
        TEMP_DIRS.with(|temp_dirs| {
            let mut temp_dirs = temp_dirs.borrow_mut();
            if temp_dirs.remove(url).is_some() {
                log::info!("Cleaned up temporary directory for URL: {}", url);
            }
        });
    }

    /// Returns the GitHub API zipball URL for a given owner and repo.
    /// This URL fetches the default branch's latest commit as a ZIP archive.
    pub fn github_zipball_url(owner: &str, repo: &str) -> String {
        format!("https://api.github.com/repos/{}/{}/zipball", owner, repo)
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// Returns a cache key for a GitHub repository, used for temporary directory management.
    pub fn github_cache_key(owner: &str, repo: &str) -> String {
        format!("github://{}/{}", owner, repo)
    }

    /// Parses a GitHub repository identifier string (e.g. `owner/repo` or
    /// `https://github.com/owner/repo`)
    /// into (owner, repo) tuple. Returns None if the format is invalid.
    pub fn parse_github_repo(input: &str) -> Option<(String, String)> {
        let trimmed = input.trim().trim_end_matches('/');

        // Try to parse as a full GitHub URL
        if let Some(rest) = trimmed.strip_prefix("https://github.com/") {
            let parts: Vec<&str> = rest.splitn(3, '/').collect();
            if parts.len() >= 2 && !parts[0].is_empty() && !parts[1].is_empty() {
                return Some((parts[0].to_string(), parts[1].to_string()));
            }
        }

        // Try to parse as "owner/repo"
        let parts: Vec<&str> = trimmed.splitn(2, '/').collect();
        if parts.len() == 2 && !parts[0].is_empty() && !parts[1].is_empty() {
            return Some((parts[0].to_string(), parts[1].to_string()));
        }

        None
    }

    /// Parses a GitHub archive ZIP URL (e.g. from a github.com/archive or codeload.github.com
    /// download link) into an `(owner, repo)` tuple. Returns `None` for non-GitHub URLs.
    ///
    /// Handles:
    /// - `https://github.com/{owner}/{repo}/archive/...`
    /// - `https://codeload.github.com/{owner}/{repo}/legacy.zip/...`
    /// - `https://codeload.github.com/{owner}/{repo}/zip/...`
    pub fn parse_github_from_zip_url(url: &str) -> Option<(String, String)> {
        // https://github.com/{owner}/{repo}/archive/...
        if let Some(rest) = url.strip_prefix("https://github.com/") {
            let parts: Vec<&str> = rest.splitn(3, '/').collect();
            if parts.len() == 3
                && !parts[0].is_empty()
                && !parts[1].is_empty()
                && parts[2].starts_with("archive/")
            {
                return Some((parts[0].to_string(), parts[1].to_string()));
            }
        }
        // https://codeload.github.com/{owner}/{repo}/legacy.zip/... or /zip/...
        if let Some(rest) = url.strip_prefix("https://codeload.github.com/") {
            let parts: Vec<&str> = rest.splitn(3, '/').collect();
            if parts.len() == 3
                && !parts[0].is_empty()
                && !parts[1].is_empty()
                && (parts[2].starts_with("legacy.zip/") || parts[2].starts_with("zip/"))
            {
                return Some((parts[0].to_string(), parts[1].to_string()));
            }
        }
        None
    }

    /// Get files which are provided by the repository asynchronously.
    pub async fn get_files_async(&self) -> Vec<SourceFile> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            match self {
                RepositoryType::LocaleFilePath(path_string) => {
                    get_source_files(Path::new(&path_string))
                }
                RepositoryType::RemoteZip(url) => {
                    let mut files = vec![];
                    TEMP_DIRS.with(|temp_dirs| {
                        let temp_dirs = temp_dirs.borrow_mut();
                        if let Some(temp_dir) = temp_dirs.get(url) {
                            log::info!("Using existing temporary directory for URL: {}", url);
                            files = get_source_files(&archive_content_root(temp_dir.path()));
                        }
                    });
                    if files.is_empty() {
                        log::info!("Downloading and extracting ZIP file from URL: {}", url);
                        match self.download_and_extract_zip_async(url, None).await {
                            Ok(temp_dir) => {
                                let path = temp_dir.path().to_path_buf();
                                log::info!("Extracted ZIP file to temporary directory: {:?}", path);
                                files = get_source_files(&archive_content_root(&path));
                                TEMP_DIRS.with(|temp_dirs| {
                                    let mut temp_dirs = temp_dirs.borrow_mut();
                                    temp_dirs.insert(url.clone(), temp_dir);
                                });
                            }
                            Err(e) => {
                                log::error!("Failed to download or extract ZIP file: {}", e);
                            }
                        }
                    }
                    files
                }
                RepositoryType::GitHub { owner, repo, token } => {
                    let cache_key = Self::github_cache_key(owner, repo);
                    let url = Self::github_zipball_url(owner, repo);
                    let mut files = vec![];
                    TEMP_DIRS.with(|temp_dirs| {
                        let temp_dirs = temp_dirs.borrow_mut();
                        if let Some(temp_dir) = temp_dirs.get(&cache_key) {
                            log::info!(
                                "Using existing temporary directory for GitHub repo: {}/{}",
                                owner,
                                repo
                            );
                            files = get_source_files(&archive_content_root(temp_dir.path()));
                        }
                    });
                    if files.is_empty() {
                        log::info!("Downloading GitHub repository: {}/{}", owner, repo);
                        match self
                            .download_and_extract_zip_async(&url, token.as_deref())
                            .await
                        {
                            Ok(temp_dir) => {
                                let path = temp_dir.path().to_path_buf();
                                log::info!(
                                    "Extracted GitHub repo to temporary directory: {:?}",
                                    path
                                );
                                files = get_source_files(&archive_content_root(&path));
                                TEMP_DIRS.with(|temp_dirs| {
                                    let mut temp_dirs = temp_dirs.borrow_mut();
                                    temp_dirs.insert(cache_key, temp_dir);
                                });
                            }
                            Err(e) => {
                                log::error!("Failed to download GitHub repository: {}", e);
                            }
                        }
                    }
                    files
                }
                RepositoryType::Server {
                    instance,
                    tenant,
                    library,
                    offline,
                } => {
                    crate::logic::server::cache::files_of(*instance, *tenant, *library, *offline)
                        .await
                }
                _ => vec![],
            }
        }

        #[cfg(target_arch = "wasm32")]
        {
            match self {
                RepositoryType::Server {
                    instance,
                    tenant,
                    library,
                    offline,
                } => {
                    crate::logic::server::web::files_of(*instance, *tenant, *library, *offline)
                        .await
                }
                RepositoryType::RemoteZip(url) => {
                    let prefix = format!("web-zip://{}", url);
                    // Return cached files if already downloaded
                    let cached: Vec<SourceFile> = WEB_FILES.with(|files| {
                        files
                            .borrow()
                            .keys()
                            .filter(|k| k.starts_with(&prefix))
                            .filter_map(|path| {
                                Self::source_file_from_web_path_with_md5(path, &prefix)
                            })
                            .collect()
                    });
                    if !cached.is_empty() {
                        return cached;
                    }
                    // Download and extract in memory
                    let download_url = cors_friendly_url(url);
                    log::info!("Downloading ZIP from URL (web): {}", download_url);
                    self.download_and_extract_zip_wasm(&download_url, &prefix, None)
                        .await
                }
                RepositoryType::GitHub { owner, repo, token } => {
                    let prefix = format!("web-github://{}/{}", owner, repo);
                    // Return cached files if already downloaded
                    let cached: Vec<SourceFile> = WEB_FILES.with(|files| {
                        files
                            .borrow()
                            .keys()
                            .filter(|k| k.starts_with(&prefix))
                            .filter_map(|path| {
                                Self::source_file_from_web_path_with_md5(path, &prefix)
                            })
                            .collect()
                    });
                    if !cached.is_empty() {
                        return cached;
                    }
                    // Download and extract in memory
                    let download_url = Self::github_zipball_url(owner, repo);
                    log::info!("Downloading GitHub repo (web): {}/{}", owner, repo);
                    self.download_and_extract_zip_wasm(&download_url, &prefix, token.as_deref())
                        .await
                }
                _ => vec![],
            }
        }
    }

    /// How many files this repository holds.
    ///
    /// Where the files are already there — a local folder, or an archive that
    /// has been unpacked once already — only their names are looked at. That
    /// is all a count needs, and it is what keeps the settings page from
    /// reading the whole library from disk every time it is drawn. A
    /// repository that has not been fetched yet still has to be fetched, and
    /// then the ordinary scan answers.
    pub async fn get_file_count_async(&self) -> usize {
        #[cfg(not(target_arch = "wasm32"))]
        {
            match self {
                RepositoryType::LocaleFilePath(path_string) => {
                    return count_source_files(Path::new(&path_string));
                }
                RepositoryType::RemoteZip(url) => {
                    if let Some(count) = Self::count_in_temp_dir(url) {
                        return count;
                    }
                }
                RepositoryType::GitHub { owner, repo, .. } => {
                    let cache_key = Self::github_cache_key(owner, repo);
                    if let Some(count) = Self::count_in_temp_dir(&cache_key) {
                        return count;
                    }
                }
                RepositoryType::Server {
                    instance, library, ..
                } => {
                    if let Some(count) =
                        crate::logic::server::cache::cached_count(*instance, *library)
                    {
                        return count;
                    }
                }
                _ => return 0,
            }
        }

        self.get_files_async().await.len()
    }

    /// How many files the already-unpacked copy of `cache_key` holds, if there
    /// is one.
    #[cfg(not(target_arch = "wasm32"))]
    fn count_in_temp_dir(cache_key: &str) -> Option<usize> {
        TEMP_DIRS.with(|temp_dirs| {
            temp_dirs
                .borrow()
                .get(cache_key)
                .map(|temp_dir| count_source_files(&archive_content_root(temp_dir.path())))
        })
    }

    /// Downloads a ZIP file and extracts it to the WASM in-memory VFS.
    #[cfg(target_arch = "wasm32")]
    async fn download_and_extract_zip_wasm(
        &self,
        download_url: &str,
        prefix: &str,
        token: Option<&str>,
    ) -> Vec<SourceFile> {
        let mut request = AsyncClient::new()
            .get(download_url)
            .header("User-Agent", "Cantara");
        if let Some(token) = token {
            request = request.header("Authorization", format!("Bearer {}", token));
        }
        match request.send().await {
            Ok(response) => match response.bytes().await {
                Ok(bytes) => {
                    let cursor = std::io::Cursor::new(bytes);
                    match ZipArchive::new(cursor) {
                        Ok(mut archive) => {
                            // The same wrapper directory the desktop strips
                            // after extracting — see `archive_content_root`.
                            let wrapper = archive_wrapper_directory(&archive);
                            // The same bounded reading the desktop uses. A
                            // browser has no disk to fill, so a bomb fills the
                            // tab's memory instead and takes the service down
                            // that way rather than the other.
                            // Collected first, published afterwards.
                            //
                            // `read_entries` stops at the first thing it
                            // refuses, on the principle that half an archive is
                            // not a repository. Writing each file into
                            // `WEB_FILES` as it arrived quietly broke that: a
                            // ZIP whose *tenth* entry was a bomb or a hostile
                            // name still left nine files in the global map, and
                            // the code below then read them back and reported a
                            // working repository. The refusal was logged and
                            // otherwise had no effect.
                            //
                            // Staging costs one copy of an archive already
                            // bounded to `total_bytes`, which is the price of
                            // the contract actually holding.
                            let mut staged: Vec<(String, Vec<u8>)> = Vec::new();
                            let refused = crate::logic::archive::read_entries(
                                &mut archive,
                                crate::logic::archive::Limits::default(),
                                |path, entry| {
                                    let name = path.to_string_lossy().into_owned();
                                    let name = match &wrapper {
                                        Some(wrapper) => name
                                            .strip_prefix(wrapper.as_str())
                                            .unwrap_or(&name)
                                            .to_string(),
                                        None => name,
                                    };
                                    let mut content = Vec::new();
                                    std::io::Read::read_to_end(entry, &mut content)?;
                                    staged.push((format!("{}/{}", prefix, name), content));
                                    Ok(())
                                },
                            );
                            match refused {
                                Ok(()) => WEB_FILES.with(|files| {
                                    let mut files = files.borrow_mut();
                                    for (path, content) in staged {
                                        files.insert(path, content);
                                    }
                                }),
                                Err(refused) => log::error!("{refused}"),
                            }
                        }
                        Err(e) => log::error!("Failed to parse ZIP archive: {}", e),
                    }
                }
                Err(e) => log::error!("Failed to read response bytes: {}", e),
            },
            Err(e) => log::error!("Failed to download ZIP: {}", e),
        }
        WEB_FILES.with(|files| {
            files
                .borrow()
                .keys()
                .filter(|k| k.starts_with(prefix))
                .filter_map(|path| Self::source_file_from_web_path_with_md5(path, prefix))
                .collect()
        })
    }

    /// Reads a file from the web VFS by its virtual path.
    #[cfg(target_arch = "wasm32")]
    pub fn web_read_file(path: &str) -> Option<Vec<u8>> {
        WEB_FILES.with(|files| files.borrow().get(path).cloned())
    }

    /// Stores a file in the web VFS. Used for temporarily adding dropped files on WASM targets.
    #[cfg(target_arch = "wasm32")]
    pub fn store_web_file(path: &str, content: Vec<u8>) {
        WEB_FILES.with(|files| {
            files.borrow_mut().insert(path.to_string(), content);
        });
    }

    /// Creates a [SourceFile] from a web VFS path and computes its MD5 hash from the stored content.
    /// This is the preferred way to create SourceFiles on WASM because it includes the MD5 hash.
    #[cfg(target_arch = "wasm32")]
    fn source_file_from_web_path_with_md5(
        path: &str,
        repository_prefix: &str,
    ) -> Option<SourceFile> {
        let mut sf = SourceFile::from_web_path(path, repository_prefix)?;
        sf.md5_hash = WEB_FILES.with(|files| {
            files
                .borrow()
                .get(path)
                .map(|content| format!("{:x}", md5::compute(content)))
        });
        Some(sf)
    }

    /// Downloads a ZIP file and extracts it to a temporary directory asynchronously (desktop only).
    /// Optionally includes an authorization token for authenticated requests (e.g. private GitHub repos).
    #[cfg(not(target_arch = "wasm32"))]
    async fn download_and_extract_zip_async(
        &self,
        url: &str,
        token: Option<&str>,
    ) -> Result<TempDir, String> {
        let temp_dir = create_temp_dir()?;
        let zip_path = temp_dir.path().join("download.zip");
        #[allow(unused_mut)]
        let mut builder = AsyncClient::builder().http1_only();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            builder = builder.use_preconfigured_tls(mobile_tls_config());
        }
        let client = builder
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {}", e))?;
        let mut request = client.get(url).header("User-Agent", "Cantara");
        if let Some(token) = token {
            request = request.header("Authorization", format!("Bearer {}", token));
        }
        let response = request
            .send()
            .await
            .map_err(|e| format!("Failed to download ZIP file: {}", e))?;
        if !response.status().is_success() {
            return Err(format!(
                "Failed to download ZIP file: HTTP status {}",
                response.status()
            ));
        }
        // Streamed to the file a chunk at a time, with a running total.
        //
        // It was `response.bytes()`, which reads the **whole** body into
        // memory before anything looks at it — so the archive limits below,
        // and the comment claiming they bound "how much of this machine an
        // archive gets", were both applied after the damage could already have
        // been done. A server can serve a hundred gigabytes to a request for a
        // song repository, and nothing here would have objected until it was
        // over.
        //
        // Two properties now, where there were none: the body never sits in
        // memory whole, and it stops at `download_bytes`.
        let limits = crate::logic::archive::Limits::default();
        let mut file = fs::File::create(&zip_path)
            .map_err(|e| format!("Failed to create temporary file: {}", e))?;
        let mut downloaded: u64 = 0;
        let mut response = response;
        loop {
            let chunk = response
                .chunk()
                .await
                .map_err(|e| format!("Failed to read response body: {}", e))?;
            let Some(chunk) = chunk else {
                break;
            };
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if downloaded > limits.download_bytes {
                return Err(format!(
                    "the download is larger than {} MB, which is more than a song \
                     repository should be",
                    limits.download_bytes / (1024 * 1024)
                ));
            }
            file.write_all(&chunk)
                .map_err(|e| format!("Failed to write to temporary file: {}", e))?;
        }
        drop(file);

        let file = fs::File::open(&zip_path)
            .map_err(|e| format!("Failed to open downloaded ZIP file: {}", e))?;
        let mut archive =
            ZipArchive::new(file).map_err(|e| format!("Failed to parse ZIP file: {}", e))?;

        // Through `archive::read_entries` rather than over the entries
        // directly. What it adds is a bound on how much of this machine an
        // archive gets and a guarantee that every path it hands back stays
        // under `temp_dir` — see that module for what an archive at somebody
        // else's URL can otherwise do. The destination is the only part that
        // differs from the web build's unpacking, which goes through the same
        // function.
        let destination = temp_dir.path().to_path_buf();
        crate::logic::archive::read_entries(&mut archive, limits, |path, contents| {
            let outpath = destination.join(path);
            if let Some(parent) = outpath.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut outfile = fs::File::create(&outpath)?;
            io::copy(contents, &mut outfile)?;
            Ok(())
        })
        .map_err(|refused| refused.to_string())?;

        // The download itself must not be left lying among what came out of
        // it.
        //
        // `archive_content_root` strips a zipball's wrapper directory —
        // `cantara-songrepo-4f2ab9c` — only when it is the *sole* entry in the
        // folder, and the wrapper's name carries the commit it was built from.
        // `download.zip` sitting beside it makes two entries, so the wrapper
        // was never stripped, so every file's `relative_path` began with a name
        // that changes on every update. The identifiers the detail view puts
        // in its URLs are derived from that path, and they are meant to outlive
        // both the download and the update: a link to a song stopped resolving
        // as soon as the repository was refreshed.
        //
        // Removed rather than downloaded elsewhere, because "elsewhere" is a
        // second temporary directory to create, clean up and get wrong on
        // Android.
        if let Err(error) = fs::remove_file(&zip_path) {
            // Not fatal. The repository is extracted and usable; what suffers
            // is the stability of its identifiers, and refusing the whole
            // download over it would be the worse trade.
            log::warn!("the downloaded archive could not be removed: {error}");
        }

        Ok(temp_dir)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn get_settings_file() -> Option<PathBuf> {
    get_settings_folder().map(|settings_folder| settings_folder.join("settings.json"))
}

/// Creates a new temporary directory in a platform-appropriate location.
///
/// On Android, the standard `/tmp` directory does not exist. The `tempfile` crate's
/// `TempDir::new()` would fail because `std::env::temp_dir()` returns `/tmp` when
/// `TMPDIR` is not set. Instead, we create temporary directories inside the app's
/// private storage obtained via JNI (`Context.getFilesDir()`).
///
/// On other platforms, this delegates to `TempDir::new()` which uses the system's
/// standard temp directory.
/// The single directory every entry of the archive lies in, `"name/"`, if there
/// is one.
///
/// The web build never writes the archive to a file system, so it has to spot
/// the wrapper directory in the entry names rather than after unpacking; the
/// reason for stripping it is the same as in [`archive_content_root`].
#[cfg(target_arch = "wasm32")]
fn archive_wrapper_directory<R: std::io::Read + std::io::Seek>(
    archive: &ZipArchive<R>,
) -> Option<String> {
    let mut names = archive
        .file_names()
        .filter_map(|name| name.ok())
        .filter(|name| !name.is_empty());
    let first = names.next()?;
    let wrapper = format!("{}/", first.split('/').next()?);

    names
        .all(|name| name.starts_with(&wrapper))
        .then_some(wrapper)
}

/// Where the content of an extracted archive actually begins.
///
/// A zipball from GitHub wraps the whole repository in a single directory whose
/// name carries the commit it was built from — `cantara-songrepo-4f2ab9c`. That
/// name changes with every update of the repository, so it must not end up in a
/// file's [`relative_path`](SourceFile::relative_path): the identifiers the
/// detail view puts into its URLs are derived from that, and they are supposed
/// to outlive both the download and the update. Stripping it also makes them
/// agree with the web build, which unpacks the same repository without the
/// wrapper.
///
/// Anything that is not wrapped in exactly one directory is returned unchanged.
#[cfg(not(target_arch = "wasm32"))]
fn archive_content_root(dir: &Path) -> PathBuf {
    let mut entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries.flatten(),
        Err(_) => return dir.to_path_buf(),
    };

    match (entries.next(), entries.next()) {
        (Some(only), None) if only.path().is_dir() => only.path(),
        _ => dir.to_path_buf(),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn create_temp_dir() -> Result<TempDir, String> {
    // On Android, use the app's private files directory as the temp base
    #[cfg(target_os = "android")]
    {
        if let Some(base) = get_android_files_dir() {
            let tmp_base = base.join("tmp");
            std::fs::create_dir_all(&tmp_base)
                .map_err(|e| format!("Failed to create Android temp base directory: {}", e))?;
            return TempDir::new_in(&tmp_base)
                .map_err(|e| format!("Failed to create temporary directory on Android: {}", e));
        }
        return Err("Failed to obtain Android files directory for temp storage".to_string());
    }

    #[allow(unreachable_code)]
    TempDir::new().map_err(|e| format!("Failed to create temporary directory: {}", e))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn get_settings_folder() -> Option<PathBuf> {
    // On Android, the `dirs` crate cannot resolve standard config/data directories
    // because the HOME and XDG_* environment variables are not set by the Android runtime.
    // Use JNI to query the app's private files directory instead.
    #[cfg(target_os = "android")]
    if let Some(dir) = get_android_files_dir() {
        return Some(dir.join("cantara"));
    }

    // Try config_local_dir first (works on desktop Linux, macOS, Windows).
    // Fall back to data_local_dir and then home_dir for mobile (iOS)
    // where the config dir might not be available.
    dirs::config_local_dir()
        .or_else(dirs::data_local_dir)
        .or_else(|| dirs::home_dir().map(|h| h.join(".config")))
        .map(|dir| dir.join("cantara"))
}

/// Creates a rustls `ClientConfig` using embedded Mozilla root certificates
/// (from the `webpki-root-certs` crate) instead of the platform verifier.
///
/// On Android, the default TLS configuration in reqwest uses
/// `rustls-platform-verifier`, which performs certificate verification via JNI
/// and a Java helper class (`rustls-platform-verifier-android`). If that class
/// is not bundled in the APK (which is the case for Dioxus-built apps), the
/// JNI class-loading fails and causes a fatal SIGABRT.
///
/// By providing a pre-configured `ClientConfig` with WebPKI roots we bypass
/// the platform verifier entirely, while still verifying server certificates
/// against Mozilla's trusted root CA bundle.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub(crate) fn mobile_tls_config() -> rustls::ClientConfig {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.add_parsable_certificates(webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().cloned());
    rustls::ClientConfig::builder()
        .with_root_certificates(root_store)
        .with_no_client_auth()
}

/// Returns the app's private files directory on Android via JNI.
///
/// Uses `ndk-context` to obtain the Android Activity reference, then calls
/// `Context.getFilesDir().getAbsolutePath()` through JNI to get a persistent,
/// app-private directory path.
#[cfg(target_os = "android")]
fn get_android_files_dir() -> Option<PathBuf> {
    // `::` because `dioxus::prelude::*` also brings a `jni` into scope; without
    // it the name is ambiguous and the Android build stops here.
    use ::jni::errors::Error as JniError;
    use ::jni::objects::JString;
    // jni 0.22 wants method names and signatures pre-encoded rather than as
    // `&str`; both macros do that at compile time.
    use ::jni::{jni_sig, jni_str};

    // The VM, the activity and a Java exception left behind are all
    // [`with_activity`](crate::logic::android_jni::with_activity)'s business,
    // as they are for every other call into Java.
    let path = crate::logic::android_jni::with_activity(
        "ask Android for the app's files directory",
        |env, activity| {
            // Context.getFilesDir() -> java.io.File
            let files_dir = env
                .call_method(
                    activity,
                    jni_str!("getFilesDir"),
                    jni_sig!("()Ljava/io/File;"),
                    &[],
                )?
                .l()?;

            // File.getAbsolutePath() -> java.lang.String
            let path = env
                .call_method(
                    &files_dir,
                    jni_str!("getAbsolutePath"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;

            let path = env.cast_local::<JString>(path)?;
            Ok::<PathBuf, JniError>(PathBuf::from(path.try_to_string(env)?))
        },
    )?;

    log::info!("Android files directory: {}", path.display());
    Some(path)
}

/// A configured Presentation Design which is used both for creating the presentation slides as well as for rendering them.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct PresentationDesign {
    /// A name which helps to identify the design
    pub name: String,

    /// A description (can be empty)
    pub description: String,

    /// Presentation Design settings for that PresentationDesign
    pub presentation_design_settings: PresentationDesignSettings,
}

impl Default for PresentationDesign {
    fn default() -> Self {
        PresentationDesign {
            name: "Default".to_string(),
            description: "".to_string(),
            presentation_design_settings: PresentationDesignSettings::default(),
        }
    }
}

/// A slide division the user maintains, under a name.
///
/// [`SlideSettings`] is the song library's, and says how a song is broken into
/// slides. What it has no room for is what the *user* needs to tell one of
/// them from another in a list — so the name and the description are added
/// here rather than there.
///
/// The division itself is flattened into the same JSON object, which is what
/// keeps a settings file written before this existed readable: the two new
/// fields are simply absent and default to empty.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct SongSlideSettings {
    /// What the user calls it. Empty for a division that has never been named
    /// — the views then fall back to its position in the list.
    #[serde(default)]
    pub name: String,

    /// What it is for, in the user's own words.
    #[serde(default)]
    pub description: String,

    /// The division itself, as the song library understands it.
    #[serde(flatten)]
    pub settings: SlideSettings,
}

impl SongSlideSettings {
    /// The name to show for the division at `index`.
    ///
    /// A division that has never been named is called by its position, which
    /// is what the list showed before names existed.
    pub fn display_name(&self, index: usize) -> String {
        match self.name.trim().is_empty() {
            true => format!("{} {}", t!("settings.slide_settings"), index + 1),
            false => self.name.clone(),
        }
    }
}

impl From<SlideSettings> for SongSlideSettings {
    fn from(settings: SlideSettings) -> Self {
        SongSlideSettings {
            name: String::new(),
            description: String::new(),
            settings,
        }
    }
}

/// This enum describes the general design of the presentation (background color, font-colors etc.).
/// It can be configured via a Template or imputed by direct HTML/CSS
///
/// The two variants differ a lot in size, and that is left as it is: a design
/// exists once per configured design — a handful per installation, never a
/// collection worth the indirection — and the template is read on every frame
/// the presentation renders.
#[allow(clippy::large_enum_variant)]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum PresentationDesignSettings {
    /// Describe the design via a template set up in Cantara
    Template(PresentationDesignTemplate),

    /// Manually specified template with HTML/CSS/Javascript (not implemented yet)
    Custom(String),

    /// Describes a *monitor view* — the screen the people making the service
    /// happen are looking at, rather than the one the congregation is.
    ///
    /// See `docs/specs/0003-add-monitor-view.md`.
    Monitor(MonitorDesign),
}

/// Which kind of view a presentation design describes.
///
/// The choice the editor offers under "Darstellungsart": what the design is
/// *for*, before anything about how it looks. Two kinds rather than a flag
/// because a third is imaginable — and because "not a monitor" is not a good
/// name for what an audience view is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DesignKind {
    /// What the congregation sees. Everything Cantara did before monitor
    /// views existed.
    #[default]
    Audience,

    /// What the people making the service happen see.
    Monitor,
}

impl DesignKind {
    /// Both kinds, in the order the editor offers them.
    ///
    /// The audience view first: it is what nearly every design is, and what a
    /// new one should be.
    pub const ALL: [DesignKind; 2] = [DesignKind::Audience, DesignKind::Monitor];

    /// The translation key for what this kind is called.
    ///
    /// The key rather than the text, so that the logic stays out of the
    /// interface's business — the caller has the user's language.
    pub fn label_key(self) -> &'static str {
        match self {
            DesignKind::Audience => "settings.design_kind_audience",
            DesignKind::Monitor => "settings.design_kind_monitor",
        }
    }

    /// A stable name for this kind, for a `<select>` to hand back.
    ///
    /// Not the translated label: a form sends back the value it was given, and
    /// matching on translated text would break the moment somebody switched
    /// language mid-edit.
    pub fn value(self) -> &'static str {
        match self {
            DesignKind::Audience => "audience",
            DesignKind::Monitor => "monitor",
        }
    }

    /// Reads back what [`value`](Self::value) wrote.
    ///
    /// Anything unrecognised is the audience view: a selector that has somehow
    /// sent something else should not be able to turn a design into a monitor
    /// one by accident.
    pub fn from_value(value: &str) -> DesignKind {
        match value {
            "monitor" => DesignKind::Monitor,
            _ => DesignKind::Audience,
        }
    }
}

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

impl Default for PresentationDesignSettings {
    fn default() -> Self {
        PresentationDesignSettings::Template(PresentationDesignTemplate::default())
    }
}

impl PresentationDesignSettings {
    /// The look of this design — fonts, colours, padding — whatever kind of
    /// view it describes.
    ///
    /// A monitor design carries the same template as an audience design, by
    /// decision 1 of the spec, and almost everything that reaches for one
    /// wants it for that reason: to lay out text, to carry a font into an
    /// export, to draw a preview. Those places ask here rather than matching
    /// on the variant, so that adding a kind of design does not mean editing
    /// every one of them — and so that a monitor design's fonts travel with it
    /// through the export exactly as an audience design's do.
    ///
    /// `None` only for [`Custom`](Self::Custom), which is a string of HTML and
    /// has no template to give. That variant is still not implemented.
    pub fn template(&self) -> Option<&PresentationDesignTemplate> {
        match self {
            PresentationDesignSettings::Template(template) => Some(template),
            PresentationDesignSettings::Monitor(monitor) => Some(&monitor.base),
            PresentationDesignSettings::Custom(_) => None,
        }
    }

    /// The same, to be written to.
    pub fn template_mut(&mut self) -> Option<&mut PresentationDesignTemplate> {
        match self {
            PresentationDesignSettings::Template(template) => Some(template),
            PresentationDesignSettings::Monitor(monitor) => Some(&mut monitor.base),
            PresentationDesignSettings::Custom(_) => None,
        }
    }

    /// Which kind of view this design describes.
    ///
    /// [`Custom`](Self::Custom) answers [`DesignKind::Audience`]: it is a page
    /// of HTML meant for the congregation, and it is still not implemented.
    pub fn kind(&self) -> DesignKind {
        match self {
            PresentationDesignSettings::Monitor(_) => DesignKind::Monitor,
            _ => DesignKind::Audience,
        }
    }

    /// The same design, describing the other kind of view.
    ///
    /// The look is carried across — fonts, colours, padding — which is the
    /// whole point of decision 1 of the spec: somebody who has spent time on a
    /// design and then decides it belongs on a stage monitor should not have
    /// to set it up again. Switching back and forth is therefore lossless for
    /// everything the two kinds share.
    ///
    /// What does not survive is what only one kind has: turning a monitor
    /// design into an audience design forgets its layout and its widgets, and
    /// turning one back gives it the default layout and no widgets. There is
    /// nowhere to keep them, and the alternative — a design quietly carrying
    /// the settings of a kind it no longer is — is worse than losing two
    /// choices the user can see they have lost.
    ///
    /// Returns `self` unchanged when it is already that kind, so that the
    /// selector writing on every change costs nothing and cannot destroy a
    /// layout by being clicked on the value it already has.
    pub fn into_kind(self, kind: DesignKind) -> PresentationDesignSettings {
        if self.kind() == kind {
            return self;
        }

        // Not `template()` — this consumes the design, and taking the template
        // by value is what makes the carry-across free rather than a clone of
        // every font in it.
        let template = match self {
            PresentationDesignSettings::Template(template) => template,
            PresentationDesignSettings::Monitor(monitor) => monitor.base,
            // A hand-written HTML design has no template to carry, so the
            // design it becomes starts from the defaults.
            PresentationDesignSettings::Custom(_) => PresentationDesignTemplate::default(),
        };

        match kind {
            DesignKind::Audience => PresentationDesignSettings::Template(template),
            DesignKind::Monitor => PresentationDesignSettings::Monitor(MonitorDesign {
                base: template,
                ..MonitorDesign::default()
            }),
        }
    }

    /// The monitor design this describes, if it describes one.
    ///
    /// What tells the two kinds of view apart at the point of drawing: a
    /// design that answers `None` here is an audience design and is drawn the
    /// way Cantara has always drawn one.
    pub fn monitor(&self) -> Option<&MonitorDesign> {
        match self {
            PresentationDesignSettings::Monitor(monitor) => Some(monitor),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct PresentationDesignTemplate {
    /// The font configuration for all kinds of contents
    pub fonts: Vec<FontRepresentation>,

    /// The index of the font configuration for default headlines
    headline_index: Option<u16>,

    /// The index of the font configuration for default spoilers
    pub spoiler_index: Option<u16>,

    /// The index of the font configuration for default meta-block
    pub meta_index: Option<u16>,

    /// The vertical alignment of the content
    pub vertical_alignment: VerticalAlign,

    /// The factor for the font size of the spoiler content relative to the main content font size
    pub spoiler_content_fontsize_factor: f64,

    /// The background color of the presentation
    pub background_color: RGB8,

    /// The background color transparancy towards an image (0-255)
    pub background_transparency: u8,

    /// The padding of the presentation (top, bottom, left, right)
    pub padding: TopBottomLeftRight,

    /// An optional background picture
    pub background_image: Option<ImageSourceFile>,

    /// The distance between the main content and the spoiler content.
    ///
    /// Also used between the title and its meta line, so a design only has to
    /// state one "distance between the two blocks of a slide".
    pub main_content_spoiler_content_padding: CssSize,

    /// How the notation block is drawn.
    #[serde(default)]
    pub notation: NotationSettings,

    /// Whether the title on a title slide is set in bold.
    ///
    /// Kept apart from the headline block's weight so that turning it on does
    /// not also thicken the body text — by default both are the same block.
    #[serde(default)]
    pub title_bold: bool,
}

/// How the notation block of a complex slide is drawn.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct NotationSettings {
    /// The width of the staff as a percentage of the content width.
    ///
    /// At 100 the staff spans exactly the same box as the text blocks around
    /// it, so the two line up on the left and right edges.
    pub width_percent: f64,

    /// Where a staff narrower than the content sits.
    pub horizontal_alignment: HorizontalAlign,

    /// The height of one staff line, as a multiple of the engraver's default.
    ///
    /// Reads like the `line_height` of a text block: 1.0 is normal spacing,
    /// larger values open the systems up.
    pub staff_line_height: f64,

    /// The size of the words printed under the notes.
    pub font_size: CssSize,
}

impl Default for NotationSettings {
    fn default() -> Self {
        NotationSettings {
            width_percent: 100.0,
            horizontal_alignment: HorizontalAlign::Centered,
            staff_line_height: 1.0,
            // Matches the default spoiler size, which is what the notation
            // lyrics were drawn at before this became configurable.
            font_size: CssSize::Pt(22.4),
        }
    }
}

impl PresentationDesignTemplate {
    /// Returns the background color as a hexadecimal string
    /// for example, pure black would equal to #000000
    pub fn get_background_color_as_hex_string(&self) -> String {
        rgb_to_hex_string(&self.background_color)
    }

    /// Set the background color from a hex str if the hex string is valid.
    /// Returns `Ok(())` if the setting was successfully and `Err(())` if the validation of the string failed.
    pub fn set_background_color_from_hex_str(&mut self, hex_string: &str) -> Result<(), ()> {
        match hex_string_to_rgb(hex_string) {
            Some(rgb) => {
                self.background_color = rgb;
                Ok(())
            }
            None => Err(()),
        }
    }

    pub fn spoiler_index(&self) -> Option<u16> {
        self.spoiler_index
    }

    /// Gets the default [FontRepresentation] (the first element of the `fonts` vector or the configured default
    /// font as a fallback
    pub fn get_default_font(&self) -> FontRepresentation {
        match self.fonts.first() {
            Some(font) => font.clone(),
            None => FontRepresentation::default(),
        }
    }

    /// Gets the default font [FontRepresentation] for the spoiler part.
    /// If none is defined, the system default will be returned as a fallback.
    pub fn get_default_spoiler_font(&self) -> FontRepresentation {
        match self.spoiler_index {
            Some(spoiler_index) => match self.fonts.get(spoiler_index as usize) {
                Some(font) => font.clone(),
                None => FontRepresentation::default_spoiler(),
            },
            None => FontRepresentation::default_spoiler(),
        }
    }

    /// Gets the default font [FontRepresentation] for the headline part.
    /// If none is defined, the system default will be returned as a fallback.
    pub fn get_default_headline_font(&self) -> FontRepresentation {
        match self.headline_index {
            Some(headline_index) => match self.fonts.get(headline_index as usize) {
                Some(font) => font.clone(),
                None => FontRepresentation::default(),
            },
            None => FontRepresentation::default(),
        }
    }

    /// The block configured for `language`, if a design defines one.
    ///
    /// A block claims a language by carrying its code; the comparison ignores
    /// case and surrounding space so that `"DE"` and `"de "` still match a
    /// song tagged `de`.
    pub fn font_for_language(&self, language: &str) -> Option<FontRepresentation> {
        let wanted = language.trim().to_lowercase();
        if wanted.is_empty() {
            return None;
        }

        self.fonts
            .iter()
            .find(|font| {
                font.language
                    .as_deref()
                    .map(|code| code.trim().to_lowercase() == wanted)
                    .unwrap_or(false)
            })
            .cloned()
    }

    /// The block a row of a complex slide is drawn with.
    ///
    /// A row is drawn with the block that claims its language; where no block
    /// does, it falls back to the main block. That one rule covers both cases
    /// the design has to handle: the first row of a slide is its main text and
    /// normally lands on the main block, and a song in a language the design
    /// was never set up for still gets drawn.
    pub fn font_for_row(&self, language: Option<&str>) -> FontRepresentation {
        language
            .and_then(|code| self.font_for_language(code))
            .unwrap_or_else(|| self.get_default_font())
    }

    /// Gets the default font [FontRepresentation] for the meta part.
    /// If none is defined, the system default will be returned as a fallback.
    pub fn get_default_meta_font(&self) -> FontRepresentation {
        match self.meta_index {
            Some(meta_index) => match self.fonts.get(meta_index as usize) {
                Some(font) => font.clone(),
                None => FontRepresentation::default_meta(),
            },
            None => FontRepresentation::default_meta(),
        }
    }
}

impl Default for PresentationDesignTemplate {
    fn default() -> Self {
        PresentationDesignTemplate {
            fonts: vec![
                FontRepresentation::default(),
                FontRepresentation::default_spoiler(),
                FontRepresentation::default_meta(),
            ],
            headline_index: Some(0),
            spoiler_index: Some(1),
            meta_index: Some(2),
            vertical_alignment: VerticalAlign::default(),
            spoiler_content_fontsize_factor: 0.6,
            background_color: Rgb::new(0, 0, 0),
            background_transparency: 0,
            padding: default_padding(),
            background_image: None,
            main_content_spoiler_content_padding: CssSize::Px(20.0),
            notation: NotationSettings::default(),
            title_bold: false,
        }
    }
}

/// Represents a font representation for an element in the presentation
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct FontRepresentation {
    /// The font family. If 'None', the web default will be displayed.
    pub font_family: Option<CssFontFamily>,

    /// The font size for normal paragraphs, song lyrics, etc.
    pub font_size: CssSize,

    /// Whether to show a shadow around the font
    pub shadow: bool,

    /// The height of the line (distance above and below)
    pub line_height: f64,

    /// The color of the font
    pub color: RGBA8,

    /// The horizontal alignment of the block
    pub horizontal_alignment: HorizontalAlign,

    /// How heavy the type is drawn, as a CSS font weight (100–900).
    #[serde(default = "default_font_weight")]
    pub weight: u16,

    /// Whether the type is slanted.
    ///
    /// A switch rather than a degree, unlike [`weight`](Self::weight): a face
    /// either has an italic or it does not, and where it does not the browser
    /// slants the upright one — which is the same thing every other program
    /// does with the same button.
    #[serde(default)]
    pub italic: bool,

    /// An outline drawn around the glyphs. Keeps light text readable on a busy
    /// background image without darkening the whole slide.
    #[serde(default)]
    pub outline: Option<FontOutline>,

    /// How the shadow is drawn when [`FontRepresentation::shadow`] is on.
    #[serde(default)]
    pub shadow_style: FontShadow,

    /// The language this block is for, as a language code such as `"de"`.
    ///
    /// Only meaningful for a complex presentation, where one slide shows the
    /// same passage in several languages: a row is drawn with the block
    /// carrying its language, and falls back to the main block when no block
    /// claims it. `None` means the block is not tied to a language.
    #[serde(default)]
    pub language: Option<String>,
}

/// An outline drawn around the glyphs of a [`FontRepresentation`].
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct FontOutline {
    pub color: RGBA8,
    /// The stroke width in pixels. Anything above roughly 3 starts to close up
    /// the counters of the letters.
    pub width: f64,
}

impl Default for FontOutline {
    fn default() -> Self {
        FontOutline {
            color: Rgba::new(0, 0, 0, 255),
            width: 1.0,
        }
    }
}

/// How a [`FontRepresentation`]'s shadow is drawn.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct FontShadow {
    pub color: RGBA8,
    pub offset_x: f64,
    pub offset_y: f64,
    pub blur: f64,
}

impl Default for FontShadow {
    fn default() -> Self {
        FontShadow {
            // A soft, slightly offset black shadow: enough to lift text off a
            // photograph without reading as an effect.
            color: Rgba::new(0, 0, 0, 180),
            offset_x: 2.0,
            offset_y: 2.0,
            blur: 6.0,
        }
    }
}

/// Regular weight — what type is drawn at unless the design says otherwise.
fn default_font_weight() -> u16 {
    400
}

/// The weight the bold switch turns type up to.
pub const BOLD_WEIGHT: u16 = 700;

/// From where up type reads as bold rather than merely a little heavier.
///
/// Semibold is included: a design set to 600 has a bold switch that says so,
/// which is less surprising than a switch that is off while the text on the
/// slide is plainly heavy.
const BOLD_THRESHOLD: u16 = 600;

impl FontRepresentation {
    /// Whether this block reads as bold.
    ///
    /// Derived from [`weight`](Self::weight) rather than kept beside it: two
    /// fields saying the same thing is two fields that can disagree, and the
    /// weight is the one a stylesheet is written from. The bold switch in the
    /// settings is a view of this and of [`set_bold`](Self::set_bold).
    pub fn is_bold(&self) -> bool {
        self.weight >= BOLD_THRESHOLD
    }

    /// Turns the weight up to bold, or back down to regular.
    ///
    /// Turning it off lands on regular even from light, which is the one place
    /// this loses something the weight list can say. The alternative —
    /// remembering what it was before — makes a switch whose off position
    /// depends on history, and there is a weight list right beside it for
    /// anyone who wants light.
    pub fn set_bold(&mut self, bold: bool) {
        self.weight = match bold {
            true => BOLD_WEIGHT,
            false => default_font_weight(),
        };
    }

    pub fn default_spoiler() -> Self {
        let mut default = Self::default();
        default
            .font_size
            .set_float(default.font_size.get_float() * 0.7);
        default
    }

    fn default_meta() -> FontRepresentation {
        let mut default = Self::default();
        default
            .font_size
            .set_float(default.font_size.get_float() * 0.5);
        default
    }
}

impl Default for FontRepresentation {
    fn default() -> Self {
        FontRepresentation {
            font_family: None,
            font_size: CssSize::Pt(32.0),
            shadow: false,
            line_height: 1.2,
            color: Rgba::new(255, 255, 255, 255),
            horizontal_alignment: HorizontalAlign::default(),
            weight: default_font_weight(),
            italic: false,
            outline: None,
            shadow_style: FontShadow::default(),
            language: None,
        }
    }
}

/// The horizontal alignment of a block
#[derive(Serialize, Deserialize, Debug, Copy, Clone, PartialEq, Default)]
pub enum HorizontalAlign {
    Left,

    #[default]
    Centered,

    Right,

    /// Justified text without hyphenation
    Justify,

    /// Justified text with automatic hyphenation (`hyphens: auto`)
    JustifyWithHyphenation,
}

impl CssString for HorizontalAlign {
    fn to_css_string(&self) -> String {
        match self {
            HorizontalAlign::Left => "left".to_string(),
            HorizontalAlign::Centered => "center".to_string(),
            HorizontalAlign::Right => "right".to_string(),
            HorizontalAlign::Justify => "justify".to_string(),
            HorizontalAlign::JustifyWithHyphenation => "justify".to_string(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Copy, Clone, PartialEq, Default)]
pub enum VerticalAlign {
    Top,

    #[default]
    Middle,

    Bottom,
}

/// Returns the default padding for the presentation design
fn default_padding() -> TopBottomLeftRight {
    TopBottomLeftRight {
        top: CssSize::Px(20.0),
        bottom: CssSize::Px(20.0),
        left: CssSize::Px(20.0),
        right: CssSize::Px(20.0),
    }
}

/// Represens for distance values (top, bottom, left, right)
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct TopBottomLeftRight {
    pub top: CssSize,
    pub bottom: CssSize,
    pub left: CssSize,
    pub right: CssSize,
}

impl Default for TopBottomLeftRight {
    fn default() -> Self {
        TopBottomLeftRight {
            top: CssSize::Null,
            bottom: CssSize::Null,
            left: CssSize::Null,
            right: CssSize::Null,
        }
    }
}

/// A size value representing a CSS file
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub enum CssSize {
    Px(f32),
    Pt(f32),
    Em(f32),
    Percentage(f32),
    #[default]
    Null,
}

impl CssString for CssSize {
    fn to_css_string(&self) -> String {
        match self {
            CssSize::Px(size) => format!("{}px", size),
            CssSize::Pt(size) => format!("{}pt", size),
            CssSize::Em(size) => format!("{}em", size),
            CssSize::Percentage(size) => format!("{}%", size),
            CssSize::Null => "0".to_string(),
        }
    }
}

impl CssSize {
    /// Gets the inner float independent of the unit
    pub fn get_float(&self) -> f32 {
        match self {
            CssSize::Px(x) => *x,
            CssSize::Pt(x) => *x,
            CssSize::Em(x) => *x,
            CssSize::Percentage(x) => *x,
            CssSize::Null => 0.0,
        }
    }

    /// Sets a float and keeps the unit
    /// If the enum is [`CssSize::Null`], it will turn into a [`CssSize::Px`].
    pub fn set_float(&mut self, value: f32) {
        match self {
            CssSize::Px(x) => *x = value,
            CssSize::Pt(x) => *x = value,
            CssSize::Em(x) => *x = value,
            CssSize::Percentage(x) => *x = value,
            CssSize::Null => *self = CssSize::Px(value),
        }
    }
}

/// Gets the last dir from a given path as String
fn get_last_dir(path: &str) -> Option<&str> {
    path.trim_end_matches(['\\', '/']) // Remove trailing separators
        .rsplit(['\\', '/']) // Split by either separator
        .next() // Get the last segment
        .filter(|s| !s.is_empty()) // Ensure it's not empty
}

/// Converts an [RGB8] value to a hex string
fn rgb_to_hex_string(rgb: &RGB8) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb.r, rgb.g, rgb.b)
}

/// Converts a hexadecimal color expression as string to an [RGB8] if possible
fn hex_string_to_rgb(hex_string: &str) -> Option<RGB8> {
    // Remove optional leading '#' and convert to uppercase for consistency
    let hex = hex_string.trim_start_matches('#').to_uppercase();

    // Check if the string is exactly 6 characters long
    if hex.len() != 6 {
        return None;
    }

    // Verify all characters are valid hexadecimal digits
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }

    // Parse each pair of characters as a u8 value
    let red = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let green = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&hex[4..6], 16).ok()?;

    Some(RGB8::new(red, green, blue))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a settings document in the shape Cantara 0.3 wrote: everything as
    /// it is today, but `show_meta_information` back as a plain string.
    fn settings_json_with_old_meta(name: &str) -> String {
        let mut document = serde_json::to_value(Settings::default()).unwrap();

        let slide_settings = document
            .get_mut("song_slide_settings")
            .and_then(|value| value.as_array_mut())
            .expect("the default settings carry slide settings");
        assert!(
            !slide_settings.is_empty(),
            "the fixture needs at least one slide setting"
        );

        for entry in slide_settings.iter_mut() {
            entry
                .as_object_mut()
                .unwrap()
                .insert("show_meta_information".to_string(), serde_json::json!(name));
            entry
                .as_object_mut()
                .unwrap()
                .insert("meta_syntax".to_string(), serde_json::json!("{{title}}"));
        }

        serde_json::to_string(&document).unwrap()
    }

    /// A settings file written before streaming existed has no `stream`
    /// section, and must still load with everything else in it intact — the
    /// alternative is a user losing their repositories to an upgrade.
    #[test]
    fn test_settings_without_a_stream_section_still_load() {
        let mut document = serde_json::to_value(Settings::default()).expect("serialises");
        document
            .as_object_mut()
            .expect("an object")
            .remove("stream")
            .expect("the section is written");

        let settings: Settings = serde_json::from_value(document).expect("loads without it");

        assert_eq!(settings.stream, StreamSettings::default());
        assert_eq!(settings.stream.port, default_stream_port());
        assert!(
            settings.stream.password.is_empty(),
            "no password means anyone on the network can watch, which is the default"
        );
    }

    /// Settings written by Cantara 0.3 and earlier stored
    /// `show_meta_information` as a plain string, because the song library's
    /// `ShowMetaInformation` was an enum. It is a struct of three flags now.
    ///
    /// Deserialising the whole settings file fails on the old shape, and
    /// `Settings::load` then falls back to the defaults — which would throw
    /// away every repository, design and font the user had configured, not
    /// just this one field.
    #[test]
    fn test_settings_from_an_older_version_still_load() {
        let old = settings_json_with_old_meta("FirstSlideAndLastSlide");

        // Without the migration the whole document is rejected …
        assert!(
            serde_json::from_str::<Settings>(&old).is_err(),
            "the fixture no longer reproduces the old shape"
        );

        // … and with it, everything survives.
        let settings: Settings =
            serde_json::from_str(&migrate_settings_json(&old)).expect("old settings should load");

        let slide_settings = &settings
            .song_slide_settings
            .first()
            .expect("the slide settings survived")
            .settings;

        assert!(slide_settings.show_meta_information.first_slide);
        assert!(slide_settings.show_meta_information.last_slide);
        assert!(!slide_settings.show_meta_information.title_slide);
        assert_eq!(slide_settings.meta_syntax, "{{title}}");
    }

    #[test]
    fn test_every_old_meta_name_is_understood() {
        let cases = [
            ("None", (false, false, false)),
            ("FirstSlide", (false, true, false)),
            ("LastSlide", (false, false, true)),
            ("FirstSlideAndLastSlide", (false, true, true)),
        ];

        for (name, expected) in cases {
            let json = migrate_settings_json(&settings_json_with_old_meta(name));
            let settings: Settings =
                serde_json::from_str(&json).unwrap_or_else(|error| panic!("{name}: {error}"));

            let show = settings.song_slide_settings[0]
                .settings
                .show_meta_information;
            assert_eq!(
                (show.title_slide, show.first_slide, show.last_slide),
                expected,
                "for {name}"
            );
        }
    }

    /// Settings already in the new shape must pass through untouched.
    #[test]
    fn test_current_settings_are_left_alone() {
        let current = serde_json::to_string(&Settings::default()).unwrap();
        let migrated = migrate_settings_json(&current);

        // Compared as documents rather than as text. The migration reads the
        // settings into a `serde_json::Value` and writes them back out, and a
        // `Value` holds its keys sorted while `Settings` writes them in the
        // order it declares them — so the two strings differ by key order alone
        // even when not one value was touched. Comparing the strings made this
        // test depend on those two orders happening to agree, which is not
        // something either side promises and which stopped being true without
        // anything here changing.
        //
        // What the test is about is that nothing was changed, and that is a
        // statement about the documents.
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&migrated).expect("valid JSON"),
            serde_json::from_str::<serde_json::Value>(&current).expect("valid JSON"),
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_load_settings() {
        let settings = get_settings_folder().unwrap();
        dbg!(&settings);
        println!("Settings folder: {:?}", settings);
    }

    #[test]
    fn test_color_conversion() {
        let color_hex_black = "#000000";
        let color_hex_white = "#FFFFFF";
        let color_hex_red = "#ff0000";

        assert_eq!(
            RGB8::new(0, 0, 0),
            hex_string_to_rgb(color_hex_black).unwrap()
        );
        assert_eq!(
            RGB8::new(255, 255, 255),
            hex_string_to_rgb(color_hex_white).unwrap()
        );
        assert_eq!(
            RGB8::new(255, 0, 0),
            hex_string_to_rgb(color_hex_red).unwrap()
        );
    }

    #[test]
    fn test_cors_friendly_url_github_heads() {
        assert_eq!(
            cors_friendly_url(
                "https://github.com/reckel-jm/cantara-songrepo/archive/refs/heads/master.zip"
            ),
            "https://api.github.com/repos/reckel-jm/cantara-songrepo/zipball/master"
        );
    }

    #[test]
    fn test_cors_friendly_url_github_tags() {
        assert_eq!(
            cors_friendly_url("https://github.com/owner/repo/archive/refs/tags/v1.0.0.zip"),
            "https://api.github.com/repos/owner/repo/zipball/v1.0.0"
        );
    }

    #[test]
    fn test_cors_friendly_url_github_short() {
        assert_eq!(
            cors_friendly_url("https://github.com/owner/repo/archive/main.zip"),
            "https://api.github.com/repos/owner/repo/zipball/main"
        );
    }

    #[test]
    fn test_cors_friendly_url_non_github() {
        let url = "https://example.com/some/archive.zip";
        assert_eq!(cors_friendly_url(url), url);
    }

    #[test]
    fn test_cors_friendly_url_codeload_legacy_zip_heads() {
        assert_eq!(
            cors_friendly_url(
                "https://codeload.github.com/reckel-jm/cantara-songrepo/legacy.zip/refs/heads/master"
            ),
            "https://api.github.com/repos/reckel-jm/cantara-songrepo/zipball/master"
        );
    }

    #[test]
    fn test_cors_friendly_url_codeload_legacy_zip_tags() {
        assert_eq!(
            cors_friendly_url("https://codeload.github.com/owner/repo/legacy.zip/refs/tags/v1.0.0"),
            "https://api.github.com/repos/owner/repo/zipball/v1.0.0"
        );
    }

    #[test]
    fn test_cors_friendly_url_codeload_zip_heads() {
        assert_eq!(
            cors_friendly_url("https://codeload.github.com/owner/repo/zip/refs/heads/main"),
            "https://api.github.com/repos/owner/repo/zipball/main"
        );
    }

    #[test]
    fn test_ensure_default_presentation_design_when_empty() {
        let mut settings = Settings {
            presentation_designs: vec![],
            ..Default::default()
        };
        assert!(settings.presentation_designs.is_empty());
        settings.ensure_default_presentation_design();
        assert_eq!(settings.presentation_designs.len(), 1);
        assert_eq!(settings.presentation_designs[0].name, "Default");
    }

    /// The general half of the presentation options picks which of the
    /// configured designs "Default" means, and that is what everything
    /// showing an element without one of its own has to use.
    #[test]
    fn the_chosen_design_is_what_default_means() {
        let second = PresentationDesign {
            name: "Dark".to_string(),
            ..PresentationDesign::default()
        };
        let settings = Settings {
            presentation_designs: vec![PresentationDesign::default(), second],
            default_design_index: 1,
            ..Default::default()
        };

        assert_eq!(settings.default_presentation_design().name, "Dark");
    }

    /// A design deleted since it was chosen must not leave a service without
    /// one in the middle of it.
    #[test]
    fn a_default_that_is_no_longer_there_falls_back_to_the_first() {
        let settings = Settings {
            presentation_designs: vec![PresentationDesign::default()],
            default_design_index: 7,
            default_slide_settings_index: 7,
            ..Default::default()
        };

        assert_eq!(
            settings.default_presentation_design().name,
            settings.presentation_designs[0].name
        );
        assert_eq!(
            settings.default_song_slide_settings(),
            settings.song_slide_settings[0].settings
        );
    }

    /// An import has to go into a folder on this computer. A downloaded
    /// repository is unpacked afresh on every start, so a song written into
    /// one would be gone by the next — it is not offered.
    #[test]
    fn only_a_folder_on_this_computer_can_be_imported_into() {
        let settings = Settings {
            repositories: vec![
                Repository::new_remote_zip(
                    "Shared".to_string(),
                    "https://example.org/songs.zip".to_string(),
                ),
                Repository::new_local_folder("Mine".to_string(), "/songs".to_string()),
            ],
            ..Default::default()
        };

        let writable: Vec<usize> = settings
            .writable_repositories()
            .iter()
            .map(|(index, _)| *index)
            .collect();
        assert_eq!(writable, vec![1]);
        assert_eq!(settings.repository_folder(1), Some(PathBuf::from("/songs")));
        assert_eq!(settings.repository_folder(0), None);
        assert_eq!(settings.repository_folder(9), None);
    }

    /// A settings file written before the choice existed reads as the first
    /// entry, which is what it did back then.
    #[test]
    fn an_older_settings_file_keeps_the_first_entry_as_its_default() {
        let json = r#"{"repositories":[],"wizard_completed":true}"#;
        let settings: Settings =
            serde_json::from_str(json).expect("an older settings file still reads");

        assert_eq!(settings.default_design_index, 0);
        assert_eq!(settings.default_slide_settings_index, 0);
    }

    // -------------------------------------------------------------------------
    // Views, and the migration from the two outputs Cantara used to have.
    // See docs/specs/0003-add-monitor-view.md.
    // -------------------------------------------------------------------------

    // What the helper is told to serve. See `Settings::served_views` and
    // stage 3 of docs/specs/0004-testing-playwright.md.

    /// The ordinary case: a network view's address is served, a screen view's
    /// is not.
    #[cfg(feature = "network")]
    #[test]
    fn only_the_network_views_are_offered_to_the_helper() {
        let mut settings = Settings::default();
        settings.ensure_views();
        // `ensure_views` makes a projection and a stream; give the stream a
        // name of its own so the assertion is about which was chosen.
        settings.views[1].output = ViewOutput::Network {
            path: "/buehne".to_string(),
        };

        let served = settings.served_views();

        assert_eq!(served.len(), 1, "the projection was offered as an address");
        assert_eq!(served[0].path, "/buehne");
        assert_eq!(served[0].id, settings.views[1].id);
    }

    /// An address the editor would refuse never reaches the helper.
    ///
    /// The settings are a file, and the editor is not the only way a value
    /// gets into one. What makes this worth a test rather than a shrug is how
    /// it fails: a reserved address does not error, it is *shadowed* by the
    /// route that owns it, so the view exists, the switch says the stream is
    /// on, and whoever opens that address is shown somebody else's page.
    #[cfg(feature = "network")]
    #[test]
    fn an_address_the_editor_would_refuse_is_not_served() {
        for bad in [
            CONSOLE_PATH,
            ASSETS_PREFIX,
            "/state",
            "not-absolute",
            "",
            "/hat räume",
            "/../etc",
            "/a?b=c",
        ] {
            let mut settings = Settings::default();
            settings.ensure_views();
            settings.views[1].output = ViewOutput::Network {
                path: bad.to_string(),
            };

            assert!(
                settings.served_views().is_empty(),
                "{bad:?} was handed to the helper, and check_network_path says                  {:?}",
                check_network_path(bad)
            );
        }
    }

    /// One bad address does not cost the good ones.
    ///
    /// A service with three views, one of them mis-addressed by a hand edit,
    /// must still stream the other two. Refusing the whole list would turn a
    /// typo into no stream at all.
    #[cfg(feature = "network")]
    #[test]
    fn a_single_bad_address_does_not_silence_the_others() {
        let settings = Settings {
            views: vec![
                View {
                    id: uuid::Uuid::from_u128(1),
                    name: "Gemeinde".to_string(),
                    design_index: None,
                    slide_settings_index: None,
                    output: ViewOutput::Network {
                        path: "/".to_string(),
                    },
                    enabled: true,
                    focus: ViewFocus::Follow,
                },
                View {
                    id: uuid::Uuid::from_u128(2),
                    name: "Vertippt".to_string(),
                    design_index: None,
                    slide_settings_index: None,
                    output: ViewOutput::Network {
                        path: CONSOLE_PATH.to_string(),
                    },
                    enabled: true,
                    focus: ViewFocus::Follow,
                },
                View {
                    id: uuid::Uuid::from_u128(3),
                    name: "Buehne".to_string(),
                    design_index: None,
                    slide_settings_index: None,
                    output: ViewOutput::Network {
                        path: "/buehne".to_string(),
                    },
                    enabled: true,
                    focus: ViewFocus::Follow,
                },
            ],
            ..Settings::default()
        };

        let served = settings.served_views();

        assert_eq!(served.len(), 2);
        assert!(served.iter().all(|view| view.path != CONSOLE_PATH));
    }

    /// Two views set to the same address: the second is not served, and says
    /// so.
    ///
    /// The helper keeps one view per path, so without this the second view
    /// vanished — present in the settings, absent from the network, and
    /// nothing anywhere saying which of the two the address was showing.
    #[cfg(feature = "network")]
    #[test]
    fn two_views_at_one_address_do_not_both_claim_it() {
        let at = |id: u128, path: &str| View {
            id: uuid::Uuid::from_u128(id),
            name: format!("View {id}"),
            design_index: None,
            slide_settings_index: None,
            output: ViewOutput::Network {
                path: path.to_string(),
            },
            enabled: true,
            focus: ViewFocus::Follow,
        };

        let settings = Settings {
            views: vec![at(1, "/stage"), at(2, "/stage"), at(3, "/buehne")],
            ..Settings::default()
        };

        let served = settings.served_views();

        assert_eq!(served.len(), 2, "the duplicate was served as well");
        assert_eq!(served[0].id, uuid::Uuid::from_u128(1), "the first keeps it");
        assert_eq!(served[1].path, "/buehne", "the unrelated view still works");
    }

    /// Addresses differing only in case are the same address.
    ///
    /// A browser will not distinguish them, so neither may this — the same
    /// reasoning `check_network_path` uses for its reserved paths.
    #[test]
    #[cfg(feature = "network")]
    fn two_addresses_differing_only_in_case_are_one_address() {
        let at = |id: u128, path: &str| View {
            id: uuid::Uuid::from_u128(id),
            name: format!("View {id}"),
            design_index: None,
            slide_settings_index: None,
            output: ViewOutput::Network {
                path: path.to_string(),
            },
            enabled: true,
            focus: ViewFocus::Follow,
        };

        let settings = Settings {
            views: vec![at(1, "/Stage"), at(2, "/stage")],
            ..Settings::default()
        };

        assert_eq!(settings.served_views().len(), 1);
    }

    /// A settings file from before views existed gets the two it always had,
    /// in the order the reference view is first.
    #[test]
    fn a_configuration_without_views_gets_the_two_outputs_it_always_had() {
        let json = r#"{"repositories":[],"wizard_completed":true}"#;
        let mut settings: Settings =
            serde_json::from_str(json).expect("an older settings file still reads");
        assert!(settings.views.is_empty(), "nothing to start from");

        settings.ensure_views();

        assert_eq!(settings.views.len(), 2);
        assert!(matches!(
            settings.views[0].output,
            ViewOutput::Screen { .. }
        ));
        assert!(matches!(
            settings.views[1].output,
            ViewOutput::Network { .. }
        ));
        assert_eq!(
            settings.reference_view().map(|view| &view.output),
            Some(&settings.views[0].output),
            "the projection is the reference"
        );
    }

    /// The projection was on and the stream was not, and that is what the
    /// migrated configuration has to do. Whether streaming is on has never
    /// been remembered between sessions — a migration that enabled the stream
    /// view would start putting services on the network for people who had
    /// never switched it on.
    #[test]
    fn the_migrated_stream_view_is_switched_off() {
        let mut settings = Settings::default();
        settings.ensure_views();

        assert!(settings.views[0].enabled, "the projection projects");
        assert!(
            !settings.views[1].enabled,
            "the migration switched streaming on by itself"
        );
    }

    /// The screen the projection was set to is the screen its view uses.
    #[test]
    fn the_projections_screen_is_carried_into_its_view() {
        let mut settings = Settings {
            presentation_screen: Some("HDMI-2".to_string()),
            ..Settings::default()
        };

        settings.ensure_views();

        assert_eq!(
            settings.views[0].output,
            ViewOutput::Screen {
                monitor_name: Some("HDMI-2".to_string())
            }
        );
    }

    /// What the user had chosen for the phones — a lighter design, a different
    /// slide division — is what their stream view is set to. Losing these in
    /// the migration would be losing a setting somebody made deliberately.
    #[test]
    fn the_streams_own_design_and_division_are_carried_into_its_view() {
        let mut settings = Settings::default();
        settings
            .presentation_designs
            .push(PresentationDesign::default());
        settings
            .song_slide_settings
            .push(SongSlideSettings::default());
        settings.stream.design_index = Some(1);
        settings.stream.slide_settings_index = Some(1);

        settings.ensure_views();

        assert_eq!(settings.views[1].design_index, Some(1));
        assert_eq!(settings.views[1].slide_settings_index, Some(1));
    }

    /// The projection follows the service's default design rather than being
    /// pinned to whichever design happened to be the default at the moment of
    /// migration. A copied index would freeze the wall onto one design, and
    /// changing the default afterwards would silently stop reaching it.
    #[test]
    fn the_projection_view_names_no_design_of_its_own() {
        let mut settings = Settings {
            default_design_index: 1,
            ..Settings::default()
        };
        settings
            .presentation_designs
            .push(PresentationDesign::default());

        settings.ensure_views();

        assert_eq!(settings.views[0].design_index, None);
    }

    /// A migration, not a repair. Somebody who has arranged their views — and
    /// deleted one they do not want — must not find it back on the next start.
    #[test]
    fn views_that_exist_are_left_alone() {
        let mut settings = Settings::default();
        settings.views.push(View {
            id: uuid::Uuid::new_v4(),
            name: "Only this one".to_string(),
            design_index: None,
            slide_settings_index: None,
            output: ViewOutput::Screen { monitor_name: None },
            enabled: true,
            focus: ViewFocus::Follow,
        });

        settings.ensure_views();

        assert_eq!(settings.views.len(), 1, "the migration ran a second time");
        assert_eq!(settings.views[0].name, "Only this one");
    }

    /// Running it twice is running it once. `bring_up_to_date` is called on
    /// every load, including loads of a file it has already migrated.
    #[test]
    fn migrating_twice_changes_nothing_the_second_time() {
        let mut settings = Settings::default();
        settings.ensure_views();
        let after_first = settings.views.clone();

        settings.ensure_views();

        assert_eq!(settings.views, after_first);
    }

    /// A stored reference position naming a view that is no longer there
    /// falls back to the first view. Nothing about a service should turn on
    /// an index being current.
    #[test]
    fn a_reference_position_past_the_end_reads_as_the_first_view() {
        let mut settings = Settings::default();
        settings.ensure_views();
        settings.reference_view_index = 17;

        assert_eq!(
            settings.reference_view().map(|view| view.name.clone()),
            Some(settings.views[0].name.clone())
        );
    }

    /// The position and the view are the same answer. An editor writing to
    /// the position must not reach a different view than the one the rest of
    /// the program reads.
    #[test]
    fn the_reference_position_names_the_reference_view() {
        let mut settings = Settings::default();
        settings.ensure_views();

        for stored in [0, 1, 17] {
            settings.reference_view_index = stored;
            let by_position = settings
                .reference_view_position()
                .and_then(|index| settings.views.get(index));

            assert_eq!(
                by_position,
                settings.reference_view(),
                "the position and the view disagreed with {stored} stored"
            );
        }
    }

    /// With no views at all there is no reference to write to, and the
    /// caller is told so rather than handed a zero that names nothing.
    #[test]
    fn there_is_no_reference_position_without_views() {
        let settings = Settings {
            views: Vec::new(),
            ..Default::default()
        };

        assert_eq!(settings.reference_view_position(), None);
    }

    /// And with no views at all there is no reference, rather than a panic.
    #[test]
    fn a_configuration_with_no_views_has_no_reference_view() {
        let settings = Settings::default();

        assert!(settings.views.is_empty());
        assert!(settings.reference_view().is_none());
    }

    /// Deleting a design moves every view's choice along with it, exactly as
    /// it moves the stream's and the service default. A view left pointing at
    /// the position of a deleted design would quietly start showing its
    /// neighbour — valid, and wrong.
    #[test]
    fn deleting_a_design_moves_the_views_that_named_one() {
        let mut settings = Settings::default();
        for _ in 0..3 {
            settings
                .presentation_designs
                .push(PresentationDesign::default());
            settings
                .song_slide_settings
                .push(SongSlideSettings::default());
        }
        settings.views = vec![
            View {
                id: uuid::Uuid::new_v4(),
                name: "Points at the one being deleted".to_string(),
                design_index: Some(1),
                slide_settings_index: None,
                output: ViewOutput::Screen { monitor_name: None },
                enabled: true,
                focus: ViewFocus::Follow,
            },
            View {
                id: uuid::Uuid::new_v4(),
                name: "Points after it".to_string(),
                design_index: Some(3),
                slide_settings_index: None,
                output: ViewOutput::Network {
                    path: "/".to_string(),
                },
                enabled: false,
                focus: ViewFocus::Follow,
            },
        ];

        settings.delete_presentation_design(1);

        assert_eq!(
            settings.views[0].design_index, None,
            "a view whose design was deleted should fall back, not point at its neighbour"
        );
        assert_eq!(
            settings.views[1].design_index,
            Some(2),
            "a view pointing after the hole should move down with it"
        );
    }

    /// Every view has an identity of its own, and two views never share one.
    ///
    /// This is what a running order will name when an element says "on the
    /// stage monitor, use this design". A position would not do: reordering
    /// or deleting a view above it would silently point the element at its
    /// neighbour, and a selection carried to another computer would mean
    /// something else entirely there.
    #[test]
    fn every_view_has_an_identity_of_its_own() {
        let mut settings = Settings::default();
        settings.ensure_views();
        settings.add_view("Bühne".to_string());

        let ids: std::collections::HashSet<Uuid> =
            settings.views.iter().map(|view| view.id).collect();

        assert_eq!(
            ids.len(),
            settings.views.len(),
            "two views were given the same identity"
        );
    }

    /// And it survives being written out and read back, which is the whole
    /// point of it being an identity rather than a position.
    #[test]
    fn a_views_identity_survives_the_settings_file() {
        let mut settings = Settings::default();
        settings.ensure_views();
        let before: Vec<Uuid> = settings.views.iter().map(|view| view.id).collect();

        let written = serde_json::to_string(&settings).expect("serialisable");
        let read: Settings = serde_json::from_str(&written).expect("readable back");

        let after: Vec<Uuid> = read.views.iter().map(|view| view.id).collect();
        assert_eq!(after, before);
    }

    /// A settings file written before views had identities gets one per view
    /// rather than failing to load — the field defaults to a fresh identity.
    #[test]
    fn views_written_before_identities_existed_are_given_them() {
        let json = r#"{
            "repositories": [],
            "wizard_completed": true,
            "views": [
                {
                    "name": "Projection",
                    "output": { "Screen": { "monitor_name": null } },
                    "enabled": true
                }
            ]
        }"#;

        let settings: Settings =
            serde_json::from_str(json).expect("a view without an identity still reads");

        assert_eq!(settings.views.len(), 1);
        assert_ne!(
            settings.views[0].id,
            Uuid::nil(),
            "the view was given no identity at all"
        );
    }

    /// A design that shows the time says so.
    ///
    /// A window redraws its widgets on a timer of its own; a view served over
    /// the network is HTML rendered when *something changes*, and a second
    /// passing is not a change. So the clock on a streamed stage monitor stood
    /// still between slides. `network_host` asks this and re-renders while it
    /// is true — and, just as importantly, does not while it is false: an
    /// ordinary service must not pay for a slide rendered every second.
    #[test]
    fn a_design_says_whether_anything_on_it_follows_the_clock() {
        let still = MonitorDesign::default();
        assert!(!still.has_live_widget(), "nothing here follows the clock");

        for kind in [
            WidgetKind::Clock { with_date: false },
            WidgetKind::ChapterTimer {
                warn_after_seconds: None,
            },
        ] {
            let ticking = MonitorDesign {
                widgets: vec![MonitorWidget {
                    kind,
                    placement: WidgetPlacement::TopRight,
                }],
                ..MonitorDesign::default()
            };
            assert!(
                ticking.has_live_widget(),
                "{kind:?} follows the clock and was not recognised"
            );
        }
    }

    /// A slide timer is kept inside what a browser's timer can be given.
    ///
    /// `setTimeout` takes a *signed 32-bit* count of milliseconds. Past about
    /// 24.9 days it overflows and fires **immediately** rather than never — so
    /// a slide set to advance in a year would advance at once, in front of the
    /// congregation. The editor's field says the same bound, but a running
    /// order is a file and can say anything.
    #[test]
    fn a_slide_timer_cannot_be_set_past_what_a_browser_can_wait() {
        assert_eq!(SlideTimerSettings::usable_seconds(30), 30);
        assert_eq!(
            SlideTimerSettings::usable_seconds(u32::MAX),
            SlideTimerSettings::MAX_SECONDS
        );

        // The bound in milliseconds, which is the number that actually reaches
        // the browser.
        let milliseconds = u64::from(SlideTimerSettings::MAX_SECONDS) * 1000;
        assert!(
            milliseconds < i32::MAX as u64,
            "the longest wait still overflows a browser timer"
        );
    }

    /// Zero is not a wait. A timer of nought would advance every slide as fast
    /// as the page could draw it.
    #[test]
    fn a_slide_timer_of_nothing_is_read_as_a_second() {
        assert_eq!(SlideTimerSettings::usable_seconds(0), 1);
    }

    /// A view added from the list starts as another window showing what the
    /// projection shows: every part of it is one choice away from whatever the
    /// user actually wants, and none of it is a surprise.
    #[test]
    fn a_new_view_is_another_screen_showing_the_same_thing() {
        let mut settings = Settings::default();
        settings.ensure_views();

        let index = settings.add_view("Bühne".to_string());
        let added = &settings.views[index];

        assert_eq!(added.name, "Bühne");
        assert_eq!(added.design_index, None);
        assert_eq!(added.slide_settings_index, None);
        assert_eq!(added.output, ViewOutput::Screen { monitor_name: None });
        assert!(added.enabled, "a view just added should be shown");
        assert_eq!(added.focus, ViewFocus::Follow);
    }

    /// The reference view cannot be removed. Slide numbers, the console's
    /// counting and every other view's "same as the presentation" are
    /// described against it, and a configuration without one is not one.
    #[test]
    fn the_reference_view_cannot_be_deleted() {
        let mut settings = Settings::default();
        settings.ensure_views();
        let before = settings.views.len();

        assert!(!settings.delete_view(settings.reference_view_index));
        assert_eq!(settings.views.len(), before);
    }

    /// Removing a view before the reference moves the reference with it.
    /// `Vec::remove` shifts everything down by one, so a reference left where
    /// it was would quietly start naming its neighbour.
    #[test]
    fn deleting_a_view_before_the_reference_moves_the_reference() {
        let mut settings = Settings::default();
        settings.views.extend([
            View {
                id: uuid::Uuid::new_v4(),
                name: "First".to_string(),
                design_index: None,
                slide_settings_index: None,
                output: ViewOutput::Screen { monitor_name: None },
                enabled: true,
                focus: ViewFocus::Follow,
            },
            View {
                id: uuid::Uuid::new_v4(),
                name: "The reference".to_string(),
                design_index: None,
                slide_settings_index: None,
                output: ViewOutput::Screen { monitor_name: None },
                enabled: true,
                focus: ViewFocus::Follow,
            },
        ]);
        settings.reference_view_index = 1;

        assert!(settings.delete_view(0));

        assert_eq!(settings.reference_view_index, 0);
        assert_eq!(
            settings.reference_view().map(|view| view.name.as_str()),
            Some("The reference"),
            "the reference moved to a different view"
        );
    }

    /// Deleting past the end changes nothing rather than panicking.
    #[test]
    fn deleting_a_view_that_is_not_there_does_nothing() {
        let mut settings = Settings::default();
        settings.ensure_views();
        let before = settings.views.clone();

        assert!(!settings.delete_view(17));
        assert_eq!(settings.views, before);
    }

    /// The stream is the network view, and that is where its design is read
    /// from.
    ///
    /// It used to be read from `StreamSettings` while the editor wrote it to
    /// the view — two places holding one setting, and a design chosen in the
    /// list would have quietly done nothing.
    #[test]
    fn the_streams_design_is_read_off_its_view() {
        let mut settings = Settings::default();
        settings.presentation_designs.push(PresentationDesign {
            name: "For phones".to_string(),
            ..PresentationDesign::default()
        });
        settings.ensure_views();

        let stream = settings
            .stream_view_index()
            .expect("there is a stream view");
        settings.views[stream].design_index = Some(1);

        let defaults = crate::logic::stream_view::ViewDefaults::all(&settings);
        let stream_defaults = defaults
            .iter()
            .find(|defaults| Some(defaults.id) == settings.stream_view().map(|view| view.id))
            .expect("the stream view is among them");
        assert_eq!(
            stream_defaults
                .design
                .as_ref()
                .map(|design| design.name.clone()),
            Some("For phones".to_string())
        );
    }

    /// A configuration whose stream view has been deleted shows the phones
    /// what the wall shows, rather than falling over.
    #[test]
    fn a_configuration_with_no_stream_view_streams_the_projection() {
        let mut settings = Settings::default();
        settings.ensure_views();
        let stream = settings
            .stream_view_index()
            .expect("there is a stream view");
        settings.delete_view(stream);

        let defaults = crate::logic::stream_view::ViewDefaults::all(&settings);

        assert!(
            settings.stream_view().is_none(),
            "the stream view was deleted"
        );
        assert!(
            defaults.iter().all(|view| view.design.is_none()),
            "a view names a design although none was set"
        );
    }

    /// An index left pointing past the end of the list — a design deleted by
    /// something that did not do the bookkeeping, a file edited by hand — is
    /// read as "no choice", not as a crash during a service.
    #[test]
    fn a_view_naming_a_design_that_is_gone_reads_as_naming_none() {
        let settings = Settings::default();
        let view = View {
            id: uuid::Uuid::new_v4(),
            name: "Stale".to_string(),
            design_index: Some(99),
            slide_settings_index: Some(99),
            output: ViewOutput::Screen { monitor_name: None },
            enabled: true,
            focus: ViewFocus::Follow,
        };

        assert!(settings.design_of_view(&view).is_none());
        assert!(settings.slide_settings_of_view(&view).is_none());
    }

    /// Views survive being written out and read back. They are the shape of
    /// the settings file now, and a field that does not round-trip is a
    /// configuration lost on the next start.
    #[test]
    fn views_survive_a_round_trip_through_the_settings_file() {
        let mut settings = Settings::default();
        settings.ensure_views();
        settings.views[1].focus = ViewFocus::Chapter { index: 2 };

        let written = serde_json::to_string(&settings).expect("settings are serialisable");
        let read: Settings = serde_json::from_str(&written).expect("and readable back");

        assert_eq!(read.views, settings.views);
        assert_eq!(read.reference_view_index, settings.reference_view_index);
    }

    // -------------------------------------------------------------------------
    // The kind of view a design describes
    // -------------------------------------------------------------------------

    /// A design made before monitor views existed is an audience design, and
    /// every stored one is: the variant did not exist to be written.
    #[test]
    fn a_design_is_an_audience_design_unless_it_says_otherwise() {
        assert_eq!(
            PresentationDesignSettings::default().kind(),
            DesignKind::Audience
        );
        assert_eq!(
            PresentationDesignSettings::Monitor(MonitorDesign::default()).kind(),
            DesignKind::Monitor
        );
    }

    /// The point of embedding the template rather than restating it: somebody
    /// who has spent an evening on the fonts and colours of a design and then
    /// decides it belongs on a stage monitor keeps all of it.
    #[test]
    fn switching_a_design_to_a_monitor_keeps_the_look_it_was_given() {
        let template = PresentationDesignTemplate {
            background_color: RGB8::new(12, 34, 56),
            title_bold: true,
            ..PresentationDesignTemplate::default()
        };
        let audience = PresentationDesignSettings::Template(template.clone());

        let monitor = audience.into_kind(DesignKind::Monitor);

        assert_eq!(monitor.kind(), DesignKind::Monitor);
        assert_eq!(monitor.template(), Some(&template));
    }

    /// And back again, so that changing one's mind costs nothing either.
    #[test]
    fn switching_back_to_an_audience_design_keeps_the_look_too() {
        let template = PresentationDesignTemplate {
            background_color: RGB8::new(12, 34, 56),
            ..PresentationDesignTemplate::default()
        };
        let monitor = PresentationDesignSettings::Monitor(MonitorDesign {
            base: template.clone(),
            ..MonitorDesign::default()
        });

        let audience = monitor.into_kind(DesignKind::Audience);

        assert_eq!(audience.kind(), DesignKind::Audience);
        assert_eq!(audience.template(), Some(&template));
    }

    /// Asking for the kind it already is changes nothing at all.
    ///
    /// The selector writes on every change event, and a conversion that reset
    /// the layout each time would quietly destroy a monitor design's settings
    /// when the user clicked the value it was already on.
    #[test]
    fn asking_for_the_kind_it_already_is_leaves_the_design_untouched() {
        let monitor = PresentationDesignSettings::Monitor(MonitorDesign {
            layout: MonitorLayout::Speaker {
                next_slide_share: 0.25,
                next_position: SpeakerNextPosition::default(),
            },
            widgets: vec![MonitorWidget {
                kind: WidgetKind::Clock { with_date: true },
                placement: WidgetPlacement::TopLeft,
            }],
            ..MonitorDesign::default()
        });

        let same = monitor.clone().into_kind(DesignKind::Monitor);

        assert_eq!(same, monitor, "the layout and widgets were reset");
    }

    /// What a `<select>` sends back is read as what it was given, and nothing
    /// else can turn a design into a monitor one.
    #[test]
    fn the_selectors_value_round_trips() {
        for kind in DesignKind::ALL {
            assert_eq!(DesignKind::from_value(kind.value()), kind);
        }
        assert_eq!(
            DesignKind::from_value("something else"),
            DesignKind::Audience
        );
    }

    /// The share the next slide takes is kept inside the range that makes the
    /// layout what it is called — including for a value out of a settings file
    /// edited by hand, and for a NaN, which `f64::clamp` panics on.
    #[test]
    fn the_speaker_layouts_share_is_kept_usable() {
        assert_eq!(MonitorLayout::speaker_share(0.25), 0.25);
        assert_eq!(MonitorLayout::speaker_share(0.9), 0.5);
        assert_eq!(MonitorLayout::speaker_share(0.0), 0.1);
        assert_eq!(MonitorLayout::speaker_share(f64::NAN), 0.1);
    }

    /// A monitor design survives being written out and read back, layout,
    /// widgets and all.
    #[test]
    fn a_monitor_design_round_trips_through_the_settings_file() {
        let design = PresentationDesign {
            name: "Bühne".to_string(),
            description: String::new(),
            presentation_design_settings: PresentationDesignSettings::Monitor(MonitorDesign {
                layout: MonitorLayout::Speaker {
                    next_slide_share: 0.3,
                    next_position: SpeakerNextPosition::default(),
                },
                widgets: vec![
                    MonitorWidget {
                        kind: WidgetKind::Clock { with_date: false },
                        placement: WidgetPlacement::TopRight,
                    },
                    MonitorWidget {
                        kind: WidgetKind::ChapterTimer {
                            warn_after_seconds: Some(1200),
                        },
                        placement: WidgetPlacement::BottomLeft,
                    },
                ],
                ..MonitorDesign::default()
            }),
        };

        let written = serde_json::to_string(&design).expect("serialisable");
        let read: PresentationDesign = serde_json::from_str(&written).expect("readable back");

        assert_eq!(read, design);
    }

    // -------------------------------------------------------------------------
    // Network paths
    // -------------------------------------------------------------------------

    /// What a user would actually type for a stage monitor.
    #[test]
    fn an_ordinary_path_is_allowed() {
        assert_eq!(check_network_path("/stage"), Ok(()));
        assert_eq!(check_network_path("/band-2"), Ok(()));
        assert_eq!(check_network_path("/buehne_links"), Ok(()));
    }

    /// The bare address is the stream's, and was the viewer's before views
    /// existed. It has to stay usable or the migration would produce a view
    /// with an invalid path.
    #[test]
    fn the_bare_address_is_a_path() {
        assert_eq!(check_network_path("/"), Ok(()));
    }

    /// The failure this is all for: a path the server already claims. Two
    /// handlers on one path is a panic in the server thread, and the helper
    /// goes on reporting itself as up while answering nothing — so it is
    /// refused where it is typed, not where it is served.
    #[test]
    fn a_path_the_server_already_claims_is_refused() {
        assert_eq!(check_network_path(CONSOLE_PATH), Err(PathProblem::Reserved));
        assert_eq!(
            check_network_path(ASSETS_PREFIX),
            Err(PathProblem::Reserved)
        );
        assert_eq!(
            check_network_path(&format!("/{}", crate::logic::video::VIDEO_HANDLER)),
            Err(PathProblem::Reserved)
        );
    }

    /// A browser does not distinguish them, so neither does this. Allowing
    /// `/Console` would make the reservation pointless.
    #[test]
    fn a_reserved_path_is_refused_whatever_its_case() {
        assert_eq!(check_network_path("/Console"), Err(PathProblem::Reserved));
        assert_eq!(check_network_path("/ASSETS"), Err(PathProblem::Reserved));
    }

    /// Nothing that could reach out of its place on the server, and nothing
    /// that needs escaping to be written into a route.
    #[test]
    fn a_path_with_anything_unusual_in_it_is_refused() {
        for path in [
            "/../console",
            "/stage/../console",
            "/stage/deep",
            "/stage?x=1",
            "/stage#top",
            "/stage monitor",
            "/{stage}",
            "/*",
            "/bühne",
        ] {
            assert_eq!(
                check_network_path(path),
                Err(PathProblem::BadCharacter),
                "{path} should not be allowed"
            );
        }
    }

    /// A path has to be one, and say which one.
    #[test]
    fn a_path_that_is_not_a_path_is_refused() {
        assert_eq!(check_network_path(""), Err(PathProblem::Empty));
        assert_eq!(check_network_path("stage"), Err(PathProblem::NotAbsolute));
    }

    #[test]
    fn test_ensure_default_presentation_design_when_not_empty() {
        let mut settings = Settings::default();
        let original_count = settings.presentation_designs.len();
        settings.ensure_default_presentation_design();
        assert_eq!(settings.presentation_designs.len(), original_count);
    }

    #[test]
    fn test_deserialize_empty_presentation_designs_gets_default() {
        let json = r#"{"repositories":[],"wizard_completed":false,"presentation_designs":[],"song_slide_settings":[]}"#;
        let mut settings: Settings = serde_json::from_str(json).unwrap();
        assert!(settings.presentation_designs.is_empty());
        settings.ensure_default_presentation_design();
        assert_eq!(settings.presentation_designs.len(), 1);
    }

    #[test]
    fn test_github_zipball_url() {
        assert_eq!(
            RepositoryType::github_zipball_url("reckel-jm", "cantara-songrepo"),
            "https://api.github.com/repos/reckel-jm/cantara-songrepo/zipball"
        );
    }

    #[test]
    fn test_github_cache_key() {
        assert_eq!(
            RepositoryType::github_cache_key("owner", "repo"),
            "github://owner/repo"
        );
    }

    #[test]
    fn test_parse_github_repo_owner_repo() {
        let (owner, repo) = RepositoryType::parse_github_repo("owner/repo").unwrap();
        assert_eq!(owner, "owner");
        assert_eq!(repo, "repo");
    }

    #[test]
    fn test_parse_github_repo_full_url() {
        let (owner, repo) =
            RepositoryType::parse_github_repo("https://github.com/reckel-jm/cantara-songrepo")
                .unwrap();
        assert_eq!(owner, "reckel-jm");
        assert_eq!(repo, "cantara-songrepo");
    }

    #[test]
    fn test_parse_github_repo_full_url_trailing_slash() {
        let (owner, repo) =
            RepositoryType::parse_github_repo("https://github.com/owner/repo/").unwrap();
        assert_eq!(owner, "owner");
        assert_eq!(repo, "repo");
    }

    #[test]
    fn test_parse_github_repo_invalid() {
        assert!(RepositoryType::parse_github_repo("invalid").is_none());
        assert!(RepositoryType::parse_github_repo("").is_none());
        assert!(RepositoryType::parse_github_repo("/").is_none());
    }

    #[test]
    fn test_repository_new_github() {
        let repo = Repository::new_github(
            "reckel-jm".to_string(),
            "cantara-songrepo".to_string(),
            None,
        );
        assert_eq!(repo.name, "reckel-jm/cantara-songrepo");
        assert!(repo.removable);
        assert!(!repo.writing_permissions);
        assert_eq!(
            repo.repository_type,
            RepositoryType::GitHub {
                owner: "reckel-jm".to_string(),
                repo: "cantara-songrepo".to_string(),
                token: None,
            }
        );
    }

    #[test]
    fn test_repository_new_github_with_token() {
        let repo = Repository::new_github(
            "owner".to_string(),
            "private-repo".to_string(),
            Some("ghp_test123".to_string()),
        );
        assert_eq!(repo.name, "owner/private-repo");
        if let RepositoryType::GitHub { token, .. } = &repo.repository_type {
            assert_eq!(token.as_deref(), Some("ghp_test123"));
        } else {
            panic!("Expected GitHub repository type");
        }
    }

    #[test]
    fn test_github_repository_type_serialization() {
        let repo_type = RepositoryType::GitHub {
            owner: "owner".to_string(),
            repo: "repo".to_string(),
            token: Some("token123".to_string()),
        };
        let json = serde_json::to_string(&repo_type).unwrap();
        let deserialized: RepositoryType = serde_json::from_str(&json).unwrap();
        assert_eq!(repo_type, deserialized);
    }

    #[test]
    fn test_add_github_repository() {
        let mut settings = Settings::default();
        settings.add_github_repository("owner".to_string(), "repo".to_string(), None);
        assert_eq!(settings.repositories.len(), 1);
        assert_eq!(settings.repositories[0].name, "owner/repo");
    }

    #[test]
    fn test_parse_github_from_zip_url_github_archive() {
        let (owner, repo) = RepositoryType::parse_github_from_zip_url(
            "https://github.com/reckel-jm/cantara-songrepo/archive/refs/heads/master.zip",
        )
        .unwrap();
        assert_eq!(owner, "reckel-jm");
        assert_eq!(repo, "cantara-songrepo");
    }

    #[test]
    fn test_parse_github_from_zip_url_codeload_legacy_zip() {
        let (owner, repo) = RepositoryType::parse_github_from_zip_url(
            "https://codeload.github.com/reckel-jm/cantara-songrepo/legacy.zip/refs/heads/master",
        )
        .unwrap();
        assert_eq!(owner, "reckel-jm");
        assert_eq!(repo, "cantara-songrepo");
    }

    #[test]
    fn test_parse_github_from_zip_url_codeload_zip() {
        let (owner, repo) = RepositoryType::parse_github_from_zip_url(
            "https://codeload.github.com/owner/repo/zip/refs/heads/main",
        )
        .unwrap();
        assert_eq!(owner, "owner");
        assert_eq!(repo, "repo");
    }

    #[test]
    fn test_parse_github_from_zip_url_non_github() {
        assert!(
            RepositoryType::parse_github_from_zip_url("https://example.com/some.zip").is_none()
        );
    }

    #[test]
    fn test_parse_github_from_zip_url_plain_github_url() {
        // Plain github.com URL without archive path should not match
        assert!(
            RepositoryType::parse_github_from_zip_url("https://github.com/owner/repo").is_none()
        );
    }

    #[test]
    fn test_add_remote_zip_repository_url_github_archive_migrates() {
        let mut settings = Settings::default();
        settings.add_remote_zip_repository_url(
            "https://github.com/owner/repo/archive/refs/heads/main.zip".to_string(),
        );
        // Should be stored as GitHub type, not RemoteZip
        assert_eq!(settings.repositories.len(), 1);
        match &settings.repositories[0].repository_type {
            RepositoryType::GitHub { owner, repo, token } => {
                assert_eq!(owner, "owner");
                assert_eq!(repo, "repo");
                assert!(token.is_none());
            }
            other => panic!("Expected GitHub repository type, got {:?}", other),
        }
    }

    #[test]
    fn test_add_remote_zip_repository_url_non_github_stays_remote_zip() {
        let mut settings = Settings::default();
        settings.add_remote_zip_repository_url("https://example.com/songs.zip".to_string());
        // Should remain as RemoteZip
        assert_eq!(settings.repositories.len(), 1);
        match &settings.repositories[0].repository_type {
            RepositoryType::RemoteZip(url) => {
                assert_eq!(url, "https://example.com/songs.zip");
            }
            other => panic!("Expected RemoteZip repository type, got {:?}", other),
        }
    }

    #[test]
    fn test_migrate_github_zip_repos() {
        let mut settings = Settings::default();
        // Add a GitHub archive URL as RemoteZip
        settings.repositories.push(Repository::new_remote_zip(
            "Test".to_string(),
            "https://github.com/owner/repo/archive/refs/heads/main.zip".to_string(),
        ));
        // Add a non-GitHub RemoteZip that should not be migrated
        settings.repositories.push(Repository::new_remote_zip(
            "Other".to_string(),
            "https://example.com/songs.zip".to_string(),
        ));
        settings.migrate_github_zip_repos();

        // First repo should be migrated to GitHub type
        match &settings.repositories[0].repository_type {
            RepositoryType::GitHub { owner, repo, .. } => {
                assert_eq!(owner, "owner");
                assert_eq!(repo, "repo");
            }
            other => panic!("Expected GitHub repository type, got {:?}", other),
        }
        // Second repo should remain as RemoteZip
        match &settings.repositories[1].repository_type {
            RepositoryType::RemoteZip(url) => {
                assert_eq!(url, "https://example.com/songs.zip");
            }
            other => panic!("Expected RemoteZip repository type, got {:?}", other),
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::field_reassign_with_default,
    reason = "these design structs keep private fields, so `..Default::default()`               is not available outside the module that defines them"
)]
mod design_block_tests {
    use super::*;

    fn template_with_language(code: &str) -> PresentationDesignTemplate {
        let mut template = PresentationDesignTemplate::default();
        template.fonts.push(FontRepresentation {
            language: Some(code.to_string()),
            font_size: CssSize::Pt(11.0),
            ..FontRepresentation::default()
        });
        template
    }

    /// A row is drawn with the block that claims its language.
    #[test]
    fn test_a_row_takes_the_block_for_its_language() {
        let template = template_with_language("de");

        let font = template.font_for_row(Some("de"));

        assert_eq!(font.font_size, CssSize::Pt(11.0));
    }

    /// A song in a language the design was never set up for still has to be
    /// drawn, so it falls back to the main block.
    #[test]
    fn test_an_unclaimed_language_falls_back_to_the_main_block() {
        let template = template_with_language("de");

        let font = template.font_for_row(Some("fi"));

        assert_eq!(font.font_size, template.get_default_font().font_size);
    }

    /// The classic `.song` format carries no language at all.
    #[test]
    fn test_a_row_without_a_language_uses_the_main_block() {
        let template = template_with_language("de");

        assert_eq!(
            template.font_for_row(None).font_size,
            template.get_default_font().font_size
        );
    }

    /// A language code is a label a user types, so matching must not hinge on
    /// how they typed it.
    #[test]
    fn test_language_matching_ignores_case_and_space() {
        let template = template_with_language(" DE ");

        assert_eq!(
            template.font_for_row(Some("de")).font_size,
            CssSize::Pt(11.0)
        );
        assert_eq!(
            template.font_for_row(Some("De")).font_size,
            CssSize::Pt(11.0)
        );
    }

    /// An empty code claims nothing — otherwise a half-filled block would
    /// silently capture every row.
    #[test]
    fn test_an_empty_code_claims_nothing() {
        let mut template = PresentationDesignTemplate::default();
        template.fonts.push(FontRepresentation {
            language: Some("  ".to_string()),
            font_size: CssSize::Pt(11.0),
            ..FontRepresentation::default()
        });

        assert_ne!(
            template.font_for_row(Some("de")).font_size,
            CssSize::Pt(11.0)
        );
    }

    /// Settings written before these fields existed have to keep loading.
    #[test]
    fn test_an_old_font_block_still_loads() {
        let json = r#"{
            "font_family": null,
            "font_size": {"Pt": 40.0},
            "shadow": false,
            "line_height": 1.2,
            "color": {"r": 255, "g": 255, "b": 255, "a": 255},
            "horizontal_alignment": "Centered"
        }"#;

        let font: FontRepresentation = serde_json::from_str(json).expect("old settings must load");

        assert_eq!(font.weight, 400);
        assert!(!font.italic);
        assert!(font.outline.is_none());
        assert!(font.language.is_none());
    }

    /// The bold switch in the settings is a view of the weight, so that there
    /// is one thing stored and not two that can disagree.
    #[test]
    fn test_bold_is_the_weight_read_as_a_switch() {
        let mut font = FontRepresentation::default();
        assert!(!font.is_bold(), "regular type is not bold");

        font.set_bold(true);
        assert_eq!(font.weight, BOLD_WEIGHT);
        assert!(font.is_bold());

        font.set_bold(false);
        assert_eq!(font.weight, 400);
        assert!(!font.is_bold());

        // Semibold reads as bold: a switch that is off while the text on the
        // slide is plainly heavy is the more surprising answer.
        font.weight = 600;
        assert!(font.is_bold());
        font.weight = 500;
        assert!(!font.is_bold());

        // Turning it off from light lands on regular. The weight list beside
        // the switch is there for anyone who wants light back.
        font.weight = 300;
        assert!(!font.is_bold());
        font.set_bold(false);
        assert_eq!(font.weight, 400);
    }

    /// The same for a design written before the notation had settings.
    #[test]
    fn test_an_old_template_gets_default_notation_settings() {
        let template = PresentationDesignTemplate::default();
        let mut value = serde_json::to_value(&template).unwrap();
        value.as_object_mut().unwrap().remove("notation");
        value.as_object_mut().unwrap().remove("title_bold");

        let loaded: PresentationDesignTemplate =
            serde_json::from_value(value).expect("old settings must load");

        assert_eq!(loaded.notation.width_percent, 100.0);
        assert!(!loaded.title_bold);
    }

    /// A design deleted from the middle must not drag every later choice onto
    /// its neighbour.
    ///
    /// This is the case that has no symptom until someone notices the wrong
    /// design on the wall: the stored position stays perfectly valid, it just
    /// means something else afterwards.
    #[test]
    fn deleting_a_design_keeps_the_later_choices_pointing_at_the_same_thing() {
        let mut settings = Settings::default();
        settings.presentation_designs = (0..4)
            .map(|number| PresentationDesign {
                name: format!("design {number}"),
                ..PresentationDesign::default()
            })
            .collect();
        settings.song_slide_settings = vec![SongSlideSettings::default(); 4];
        // Everything points at the third design.
        settings.stream.design_index = Some(2);
        settings.stream.slide_settings_index = Some(2);
        settings.default_design_index = 2;
        settings.default_slide_settings_index = 2;

        settings.delete_presentation_design(0);

        assert_eq!(settings.presentation_designs[1].name, "design 2");
        assert_eq!(settings.stream.design_index, Some(1), "still design 2");
        assert_eq!(settings.default_design_index, 1);
        // The slide divisions are a list of their own, and a design going
        // does not take one with it.
        assert_eq!(settings.song_slide_settings.len(), 4);
        assert_eq!(settings.stream.slide_settings_index, Some(2));
        assert_eq!(settings.default_slide_settings_index, 2);
    }

    /// Deleting the very design a choice names leaves no choice — rather than a
    /// position that springs back to life pointing at something else once the
    /// list grows again.
    #[test]
    fn deleting_the_chosen_design_is_no_choice_and_stays_that_way() {
        let mut settings = Settings::default();
        settings.presentation_designs = vec![PresentationDesign::default(); 3];
        settings.song_slide_settings = vec![SongSlideSettings::default(); 3];
        settings.stream.design_index = Some(2);
        settings.stream.slide_settings_index = Some(2);
        settings.default_design_index = 2;

        settings.delete_presentation_design(2);

        assert_eq!(settings.stream.design_index, None);
        assert_eq!(
            settings.stream.slide_settings_index,
            Some(2),
            "the division chosen beside it is not the design's to delete"
        );
        assert_eq!(settings.default_design_index, 0, "falls back to the first");

        // The list grows past where the old choice pointed. Nothing may come
        // back.
        settings.presentation_designs = vec![PresentationDesign::default(); 5];
        assert_eq!(settings.stream.design_index, None);
    }

    /// A choice sitting before the deleted design is not affected by it.
    #[test]
    fn deleting_a_later_design_leaves_an_earlier_choice_alone() {
        let mut settings = Settings::default();
        settings.presentation_designs = vec![PresentationDesign::default(); 3];
        settings.song_slide_settings = vec![SongSlideSettings::default(); 3];
        settings.stream.design_index = Some(0);
        settings.default_design_index = 0;

        settings.delete_presentation_design(2);

        assert_eq!(settings.stream.design_index, Some(0));
        assert_eq!(settings.default_design_index, 0);
    }

    /// Asking to delete something that is not there changes nothing.
    #[test]
    fn deleting_past_the_end_does_nothing() {
        let mut settings = Settings::default();
        settings.presentation_designs = vec![PresentationDesign::default(); 2];
        settings.song_slide_settings = vec![SongSlideSettings::default(); 2];
        settings.stream.design_index = Some(1);

        settings.delete_presentation_design(9);

        assert_eq!(settings.presentation_designs.len(), 2);
        assert_eq!(settings.stream.design_index, Some(1));
    }

    /// Four designs with names, four divisions with names, and a choice of
    /// each spread over every place a choice is kept — so that a move that
    /// forgets one of them is caught.
    fn settings_with_choices_everywhere() -> Settings {
        let mut settings = Settings::default();
        settings.presentation_designs = (0..4)
            .map(|number| PresentationDesign {
                name: format!("design {number}"),
                ..PresentationDesign::default()
            })
            .collect();
        settings.song_slide_settings = (0..4)
            .map(|number| SongSlideSettings {
                name: format!("division {number}"),
                ..SongSlideSettings::default()
            })
            .collect();
        settings.default_design_index = 1;
        settings.default_slide_settings_index = 2;
        settings.stream.design_index = Some(3);
        settings.stream.slide_settings_index = Some(0);
        settings.views = (0..5)
            .map(|number| View {
                id: uuid::Uuid::new_v4(),
                name: format!("view {number}"),
                // One view of each design, and one that follows the reference.
                design_index: (number < 4).then_some(number),
                slide_settings_index: (number > 0).then_some(4 - number),
                output: ViewOutput::Screen { monitor_name: None },
                enabled: true,
                focus: ViewFocus::Follow,
            })
            .collect();
        settings
    }

    /// Every choice, by the *name* of what it chooses. Comparing names rather
    /// than positions is the point: a move changes the positions, and what
    /// must not change is what they mean.
    fn chosen_names(settings: &Settings) -> Vec<Option<String>> {
        let design = |index: Option<usize>| {
            index.map(|index| settings.presentation_designs[index].name.clone())
        };
        let division = |index: Option<usize>| {
            index.map(|index| settings.song_slide_settings[index].name.clone())
        };

        let mut names = vec![
            design(Some(settings.default_design_index)),
            division(Some(settings.default_slide_settings_index)),
            design(settings.stream.design_index),
            division(settings.stream.slide_settings_index),
        ];
        for view in &settings.views {
            names.push(design(view.design_index));
            names.push(division(view.slide_settings_index));
        }
        names
    }

    /// Moving a design carries every choice of it along — for every move
    /// there is in a list of four.
    ///
    /// This is the defect deleting used to have, in the form a move would
    /// have it: the default dragged to the end of the list, and whatever slid
    /// into its place quietly becoming the default.
    #[test]
    fn moving_a_design_keeps_every_choice_pointing_at_the_same_design() {
        for from in 0..4 {
            for to in 0..=4 {
                let mut settings = settings_with_choices_everywhere();
                let before = chosen_names(&settings);

                let landed = settings.move_presentation_design(from, to);

                assert_eq!(
                    chosen_names(&settings),
                    before,
                    "moving design {from} into gap {to}"
                );
                if let Some(landed) = landed {
                    assert_eq!(
                        settings.presentation_designs[landed].name,
                        format!("design {from}")
                    );
                }
            }
        }
    }

    /// The same for the slide divisions.
    #[test]
    fn moving_a_division_keeps_every_choice_pointing_at_the_same_division() {
        for from in 0..4 {
            for to in 0..=4 {
                let mut settings = settings_with_choices_everywhere();
                let before = chosen_names(&settings);

                let landed = settings.move_song_slide_settings(from, to);

                assert_eq!(
                    chosen_names(&settings),
                    before,
                    "moving division {from} into gap {to}"
                );
                if let Some(landed) = landed {
                    assert_eq!(
                        settings.song_slide_settings[landed].name,
                        format!("division {from}")
                    );
                }
            }
        }
    }

    /// Moving one list leaves the other exactly as it was. They used to be
    /// treated as pairs; they are not.
    #[test]
    fn moving_a_design_leaves_the_divisions_alone() {
        let mut settings = settings_with_choices_everywhere();
        let divisions = settings.song_slide_settings.clone();

        assert_eq!(settings.move_presentation_design(0, 4), Some(3));

        assert_eq!(settings.song_slide_settings, divisions);
    }

    #[test]
    fn moving_a_division_leaves_the_designs_alone() {
        let mut settings = settings_with_choices_everywhere();
        let designs = settings.presentation_designs.clone();

        assert_eq!(settings.move_song_slide_settings(3, 0), Some(0));

        assert_eq!(settings.presentation_designs, designs);
    }

    /// A move that is no move, or is out of range, changes nothing at all.
    /// The positions come from a pointer and the list may have changed under
    /// it, so neither is trusted.
    #[test]
    fn an_impossible_move_changes_nothing() {
        for (from, to) in [(1, 1), (1, 2), (9, 0), (0, 9)] {
            let mut settings = settings_with_choices_everywhere();
            let before = settings.clone();

            assert_eq!(settings.move_presentation_design(from, to), None);
            assert_eq!(settings.move_song_slide_settings(from, to), None);

            assert!(settings == before, "{from} → {to} changed the settings");
        }
    }

    /// A choice of nothing — "follow the reference view" — stays a choice of
    /// nothing, rather than becoming a choice of whatever moved.
    #[test]
    fn moving_leaves_no_choice_as_no_choice() {
        let mut settings = settings_with_choices_everywhere();
        assert_eq!(settings.views[4].design_index, None);
        assert_eq!(settings.views[0].slide_settings_index, None);

        settings.move_presentation_design(0, 4);
        settings.move_song_slide_settings(0, 4);

        assert_eq!(settings.views[4].design_index, None);
        assert_eq!(settings.views[0].slide_settings_index, None);
    }

    /// An unnamed division is called by its position, and is still called by
    /// its position after it has moved — the name goes with the place, not
    /// with the division. That is what `0006` decided.
    #[test]
    fn an_unnamed_division_is_named_by_where_it_now_is() {
        let mut settings = Settings::default();
        let four_lines = SlideSettings {
            max_lines: Some(4),
            ..SlideSettings::default()
        };
        settings.song_slide_settings = vec![
            SongSlideSettings::default(),
            SongSlideSettings::from(four_lines.clone()),
        ];
        let first_name = settings.song_slide_settings[0].display_name(0);

        settings.move_song_slide_settings(1, 0);

        assert_eq!(settings.song_slide_settings[0].settings, four_lines);
        assert_eq!(settings.song_slide_settings[0].display_name(0), first_name);
        assert!(
            settings.song_slide_settings[0].name.is_empty(),
            "nothing was named"
        );
    }

    /// The order is what is stored: it survives being written and read back.
    #[test]
    fn a_new_order_survives_being_stored() {
        let mut settings = settings_with_choices_everywhere();
        settings.move_presentation_design(0, 4);
        settings.move_song_slide_settings(3, 1);

        let stored = serde_json::to_string(&settings).unwrap_or_default();
        let read: Settings = serde_json::from_str(&stored).unwrap_or_default();

        let names = |settings: &Settings| {
            (
                settings
                    .presentation_designs
                    .iter()
                    .map(|design| design.name.clone())
                    .collect::<Vec<_>>(),
                settings
                    .song_slide_settings
                    .iter()
                    .map(|division| division.name.clone())
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            names(&read),
            (
                vec!["design 1", "design 2", "design 3", "design 0"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
                vec!["division 0", "division 3", "division 1", "division 2"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
            )
        );
        assert_eq!(chosen_names(&read), chosen_names(&settings));
    }

    /// Deleting a division moves every choice of a later one along, exactly
    /// as deleting a design does. The settings page used to delete it with a
    /// plain `Vec::remove`, which left them pointing at the neighbour.
    #[test]
    fn deleting_a_division_keeps_the_later_choices_pointing_at_the_same_thing() {
        let mut settings = settings_with_choices_everywhere();
        let before = chosen_names(&settings);

        settings.delete_song_slide_settings(1);

        let after = chosen_names(&settings);
        for (index, (was, is)) in before.iter().zip(after.iter()).enumerate() {
            if *was == Some("division 1".to_string()) {
                // The default has nothing to fall back to but the first; every
                // other choice of the deleted division becomes no choice.
                if index == 1 {
                    assert_eq!(*is, Some("division 0".to_string()));
                } else {
                    assert_eq!(*is, None, "choice {index}");
                }
            } else {
                assert_eq!(is, was, "choice {index}");
            }
        }
        assert_eq!(
            settings.presentation_designs.len(),
            4,
            "the designs are not touched"
        );
    }

    /// The last design and the last division are never deleted: a
    /// presentation cannot be shown without either.
    #[test]
    fn the_last_design_and_the_last_division_cannot_be_deleted() {
        let mut settings = Settings::default();
        settings.presentation_designs = vec![PresentationDesign::default()];
        settings.song_slide_settings = vec![SongSlideSettings::default()];

        settings.delete_presentation_design(0);
        settings.delete_song_slide_settings(0);

        assert_eq!(settings.presentation_designs.len(), 1);
        assert_eq!(settings.song_slide_settings.len(), 1);
    }

    /// A configuration with no division at all — a hand-edited file — gets
    /// one, and only one: there is no longer one per design.
    #[test]
    fn an_empty_list_of_divisions_gets_exactly_one() {
        let mut settings = Settings::default();
        settings.presentation_designs = vec![PresentationDesign::default(); 3];
        settings.song_slide_settings.clear();

        settings.ensure_default_song_slide_settings();
        settings.ensure_default_song_slide_settings();

        assert_eq!(settings.song_slide_settings.len(), 1);
    }
}
