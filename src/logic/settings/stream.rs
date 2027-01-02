//! What the network stream and the views it serves are set up to do.

use super::*;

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

    /// What someone has to type before they are shown the team view.
    ///
    /// Not [`Self::password`] either: the team sees the whole running order,
    /// also what the congregation has not been shown yet. Empty means that the
    /// view is open to anyone who can reach the address.
    #[serde(default)]
    pub team_password: String,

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
            team_password: String::new(),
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

    /// What a later Cantara has to say here. See [`crate::logic::unknown`].
    #[serde(flatten)]
    pub unknown: crate::logic::unknown::Unknown,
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

/// Where the team view is served from. See [`CONSOLE_PATH`].
pub const TEAM_PATH: &str = "/teamview";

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
    TEAM_PATH,
    ASSETS_PREFIX,
    // The stream's own routes, merged onto the same socket.
    "/state",
    "/events",
    "/abcjs.js",
    "/media",
    "/video",
    "/login",
    crate::logic::remote::LOCAL_PREFIX,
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
