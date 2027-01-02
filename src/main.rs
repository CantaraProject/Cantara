//! Cantara is an open source song presentation software that allows people to present song lyrics for a bigger audience to sing together.
//!
//! While the program was originally written in Free Pascal/Lazarus, this repository is a rewrite in Rust using Dioxus.
//!
//! # Structure
//! - The [main] function is the entry point for the program which handles the initializing and startup.
//! - Modules ending with `_components` contain the dioxus components used in the program and some helper functions used by the components
//! - The [logic] module provides the business logic of the program including repositories, settings and states.
//!
//! ## Additional crates
//! The parsing of the song files, the song structures and the side generation are part of the [cantara_songlib] crate.
//!
//! ## A rule the compiler keeps
//! Nothing outside the tests may `unwrap` or `expect`. A panic in a program
//! that is running a service is a black screen in front of a congregation,
//! and there is always something better to do with a failure: say it in the
//! panel, write it to the log, or carry on without the part that failed. The
//! lint below is what keeps that true as the program grows; tests are exempt,
//! where panicking *is* how a failure is reported.
//!
//! `deny` rather than `warn`, and Clippy is run in CI — see the "Check the
//! lints" step in `.github/workflows/dioxus.yml`. A warning is a rule nobody
//! keeps: `cargo test` does not run Clippy, so nothing failed when an
//! `unwrap` was added, and the note scrolled past in a build log that is
//! thousands of lines long.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
// Make sure that no terminal window is shown on windows
#![windows_subsystem = "windows"]

// Named for its `wasm_js` feature alone, see Cargo.toml.
#[cfg(target_arch = "wasm32")]
use getrandom as _;
#[cfg(target_arch = "wasm32")]
use getrandom_0_4 as _;

mod app_hooks;
mod components;
mod logic;

use crate::components::about_components::AboutPage;
use crate::components::admin_components::AdminPage;
use crate::components::detail_components::Detail;
use crate::components::dialogs::DialogHost;
use crate::components::jump_sidebar::JUMP_SIDEBAR_CSS;
use crate::components::presentation_components::PresentationPage;
use crate::components::presentation_components::{
    BundledFontFaces, MORPH_JS, PRESENTATION_CSS, PRESENTATION_JS, SLIDE_FIT_JS,
};
use crate::components::presentation_design_settings_components::PresentationDesignSettingsPage;
use crate::components::presenter_console_components::PRESENTER_CONSOLE_CSS;
use crate::components::presenter_console_components::PresenterConsolePage;
use crate::components::route_transitions::RouteFadeLayout;
use crate::components::selection_components::Selection;
use crate::components::server_components::SharedSession;
use crate::components::settings_components::SettingsPage;
use crate::components::song_slide_settings_components::SongSlideSettingsPage;
use crate::components::team_view::{TEAM_VIEW_CSS, TeamViewPage};
use crate::components::wizard_components::Wizard;
use dioxus::prelude::*;
use logic::settings::*;
use logic::sourcefiles::SourceFile;
use logic::states::{self, RunningPresentation, SelectedItemRepresentation};

// Once for the whole program: `t!` asks what this makes at the root of the
// crate, whichever module it stands in.
rust_i18n::i18n!(
    "locales",
    fallback = "en",
    backend = crate::logic::translations::Translations
);

/// The CSS file provided by PicoCSS
const PICO_CSS: Asset = asset!("/node_modules/@picocss/pico/css/pico.min.css");

/// Cantara's own CSS file with additions to the PicoCSS definitions
const MAIN_CSS: Asset = asset!("/assets/main.css");

/// The Cantara logo, as a drawing rather than a picture: it is sharp at
/// whatever size a page gives it, and a hundredth of the size.
pub const LOGO_SVG: Asset = asset!("/assets/cantara-logo.svg");

/// The favicon. A tab draws it at 16 or 32 pixels, so not the 800 pixel
/// original. Asked for as PNG by name because `dx` gives such a picture a
/// palette; any other it saves again as it is, larger than it was.
const FAVICON: Asset = asset!(
    "/packaging/linux/icons/128.png",
    AssetOptions::image().with_png()
);

// Routable generates unreachable error handling for infallible String route segments.
#[allow(unreachable_code)]
mod routes {
    use super::*;

    /// The routes of the application.
    ///
    /// All of them live inside [`RouteFadeLayout`], which renders the outlet and
    /// lets the page arriving in it fade in, so that a page change is a short fade
    /// rather than a jump. Every page fades the same way — see
    /// [`route_transitions`](components::route_transitions) for why there is no
    /// route-specific effect, and why the fade is not an animated outlet.
    #[derive(Routable, PartialEq, Clone)]
    #[rustfmt::skip]
    pub enum Route {
        #[layout(RouteFadeLayout)]
        /// The selection route allows the user to select songs or other elements for the presentation
        #[route("/")]
        Selection {},


        /// The detail view shows and edits one element at a time.
        ///
        /// The trailing segment names the element that is open, so a link leads
        /// straight to it: `/detail/a3f9c2b1`. It is a catch-all rather than a
        /// second route, so that opening an element only changes this field
        /// instead of swapping the route — the view keeps its state, and the fade
        /// stays where it belongs, between the views.
        /// Everything about that identifier is in [`logic::element_id`].
        #[route("/detail/:..element")]
        Detail { element: Vec<String> },

        /// The wizard is shown when the program is run for the first time (no configuration file exists)
        #[route("/wizard")]
        Wizard {},

        /// The settings page is shown when explicitly called
        #[route("/settings")]
        SettingsPage {},

        /// The presentation design settings page with a dynamic index
        #[route("/settings/design/:index")]
        PresentationDesignSettingsPage { index: u16 },

        /// The song slide settings page with a dynamic index
        #[route("/settings/slide/:index")]
        SongSlideSettingsPage { index: u16 },

        /// The presenter console shown in the main window during a presentation
        #[route("/presenter")]
        PresenterConsolePage {},

        /// The team view, where it has no window of its own.
        #[route("/teamview")]
        TeamViewPage {},

        /// The presentation view shown in the same tab (when presenter console is disabled)
        /// or opened in a new tab (when presenter console is enabled, on web).
        #[route("/presentation")]
        PresentationPage {},

        /// What the program is, who wrote it, and under what licence.
        ///
        /// An address of its own rather than a panel inside the settings: the web
        /// build serves Cantara over a network, and the licence it is under is
        /// about what a network user is owed — so this is a page people can link
        /// to. See `docs/specs/0005-add-info-page.md`.
        #[route("/about")]
        AboutPage {},

        /// A presentation shared through a Cantara server, reached by the link
        /// to watch or to control it. Only meaningful in the web build the server
        /// serves. See `docs/specs/0008-server-version.md`.
        /// `view` says which view of it to show — see
        /// [`logic::server::session::watch_address`].
        #[route("/s/:token?:view")]
        SharedSession { token: String, view: String },

        /// Administering an organisation on a Cantara server: members, groups,
        /// invitations, libraries.
        #[route("/admin")]
        AdminPage {},
    }
}

pub use routes::Route;

fn main() {
    // Started as the console helper rather than as Cantara itself? Then this
    // process serves the presenter console to a browser and never opens a
    // window — see [`logic::network_server`], which explains why that
    // has to be a process of its own.
    #[cfg(feature = "desktop")]
    {
        let arguments: Vec<String> = std::env::args().collect();
        if arguments.get(1).map(String::as_str) == Some(logic::network_server::FLAG) {
            logic::logbook::start(logic::logbook::NETWORK_HELPER);
            logic::logbook::open();
            let port = arguments.get(2).and_then(|port| port.parse::<u16>().ok());
            match (port, arguments.get(3)) {
                (Some(port), Some(token)) => {
                    if let Err(reason) = logic::network_server::run(port, token) {
                        log::error!("{reason}");
                        std::process::exit(1);
                    }
                }
                _ => {
                    log::error!("the console helper needs a port and a token");
                    std::process::exit(2);
                }
            }
            return;
        }

        // Started to be driven by a browser test rather than by a person.
        // Only in a build that asked for it — see [`logic::harness`] for why
        // this is a cargo feature and not merely a flag.
        #[cfg(feature = "test-harness")]
        if arguments.get(1).map(String::as_str) == Some(logic::harness::FLAG) {
            // With `measure`, the window itself is what is being checked —
            // see [`logic::measure`], which is the only tier that reaches it.
            if arguments.get(2).map(String::as_str) == Some("measure") {
                logic::measure::run();
            }
            // With `pdf`, how a document gets into the window — see
            // [`logic::pdf_check`].
            if arguments.get(2).map(String::as_str) == Some("pdf") {
                logic::pdf_check::run();
            }
            // With `office`, the slides of a presentation and what happens on
            // them — see [`logic::office_check`].
            if arguments.get(2).map(String::as_str) == Some("office") {
                logic::office_check::run();
            }
            // With `hidden`, a presentation window goes on while the main one
            // cannot be seen — see [`logic::hidden_window_check`].
            if arguments.get(2).map(String::as_str) == Some("hidden") {
                logic::hidden_window_check::run();
            }
            // With `start`, a presentation is started in the program itself —
            // see [`logic::start_check`].
            if arguments.get(2).map(String::as_str) == Some("start") {
                logic::start_check::run();
            }
            // With `remote`, it shows and controls the presentation of another
            // one — see [`logic::remote_check`].
            if arguments.get(2).map(String::as_str) == Some("remote") {
                logic::remote_check::run();
            }
            // With `video` or `video-alone`, a video is played in it — see
            // [`logic::video_check`].
            match arguments.get(2).map(String::as_str) {
                Some("video") => logic::video_check::run(true),
                Some("video-alone") => logic::video_check::run(false),
                _ => {}
            }
            // With `library`, songs are converted and deleted in it — see
            // [`logic::library_check`].
            if arguments.get(2).map(String::as_str) == Some("library") {
                logic::library_check::run();
            }
            // With `responsive`, a large library is read and searched in it —
            // see [`logic::responsive_check`].
            if arguments.get(2).map(String::as_str) == Some("responsive") {
                let songs = arguments.get(3).and_then(|songs| songs.parse().ok());
                logic::responsive_check::run(songs);
            }
            // With `stress`, the program is started for the test in
            // `tests/stress/` to operate — see [`logic::stress`].
            if arguments.get(2).map(String::as_str) == Some("stress") {
                logic::stress::run(&arguments[3..]);
            }
            // With `scroll`, `slides` or `timer`, the surfaces of a service are
            // checked for keeping in step — see [`logic::sync_check`].
            if let Some(check) = arguments
                .get(2)
                .and_then(|name| logic::sync_check::Check::named(name))
            {
                logic::sync_check::run(check);
            }
            if let Err(reason) = logic::harness::run() {
                eprintln!("{reason}");
                std::process::exit(1);
            }
            return;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    logic::logbook::start(logic::logbook::PROGRAM);

    #[cfg(feature = "desktop")]
    fn launch_app() {
        logic::logbook::open();
        logic::window_platform::prepare();

        use dioxus::desktop::tao;

        // The program is perfectly usable without its icon in the task bar, so
        // a picture that cannot be decoded is written to the log and the
        // window opens with the system's default icon instead of not at all.
        let icon = {
            let icon_bytes = include_bytes!("../packaging/linux/icons/256.png");
            match image::load_from_memory(icon_bytes) {
                Ok(icon_image) => {
                    let icon_rgba = icon_image.to_rgba8();
                    let (width, height) = icon_rgba.dimensions();
                    match tao::window::Icon::from_rgba(icon_rgba.into_raw(), width, height) {
                        Ok(icon) => Some(icon),
                        Err(error) => {
                            dioxus::logger::tracing::warn!(
                                "the window icon could not be built: {error}"
                            );
                            None
                        }
                    }
                }
                Err(error) => {
                    dioxus::logger::tracing::warn!("the window icon could not be read: {error}");
                    None
                }
            }
        };

        let mut window = tao::window::WindowBuilder::new()
            .with_resizable(true)
            .with_title("Cantara")
            .with_decorations(true)
            .with_visible(true)
            .with_window_icon(icon);

        // The size the window was left at last time, if there was a last time.
        // Only the size: where the window *stood* is not restored, because a
        // screen that has since been unplugged would put it out of sight with
        // nothing to say why. See [`logic::window_state`].
        window = match logic::window_state::load() {
            Some(state) => window
                .with_inner_size(tao::dpi::LogicalSize::new(state.width, state.height))
                .with_maximized(state.maximized),
            None => window.with_inner_size(tao::dpi::LogicalSize::new(900.0, 800.0)),
        };
        dioxus::LaunchBuilder::new()
            .with_cfg(
                dioxus::desktop::Config::new()
                    .with_custom_head(crate::logic::window_edits::HEAD.to_string())
                    .with_window(window)
                    .with_menu(None)
                    // A file dropped on the window that the page did not take
                    // must not be opened in its place. See [`logic::file_drop`].
                    .with_navigation_handler(logic::file_drop::allow_navigation),
            )
            .launch(App);
    }

    #[cfg(not(feature = "desktop"))]
    fn launch_app() {
        #[cfg(feature = "network")]
        logic::console_events::pool();
        #[cfg(target_arch = "wasm32")]
        logic::web_address::remember();
        dioxus::launch(App);
    }

    launch_app();
}

#[cfg(feature = "desktop")]
use components::window_host::WindowHost;

/// The browser build has one page and no windows of its own to host.
#[cfg(not(feature = "desktop"))]
#[component]
fn WindowHost() -> Element {
    VNode::empty()
}

/// Only a browser has to be told to keep the program.
fn offline_app() -> Element {
    #[cfg(target_arch = "wasm32")]
    return rsx! { components::offline_app::OfflineApp {} };
    #[cfg(not(target_arch = "wasm32"))]
    rsx! {}
}

#[component]
fn App() -> Element {
    // Not before there is a window: Android does not say where the app's files
    // are any earlier.
    #[cfg(not(any(target_arch = "wasm32", feature = "desktop")))]
    use_hook(logic::logbook::open);

    #[cfg(all(feature = "network", not(feature = "desktop")))]
    use_hook(logic::console_events::share_with_the_window);

    app_hooks::use_system_theme();
    app_hooks::use_main_window_size_memory();

    // On a phone the stress test cannot start the program with settings of its
    // own, and leaves a note for it instead.
    #[cfg(all(
        feature = "network",
        feature = "test-harness",
        not(feature = "desktop")
    ))]
    use_hook(logic::stress::begin_on_a_phone);

    // Initialize settings and provide them as a context to all components
    let settings: Signal<Settings> = use_signal(|| {
        // Before the settings are read, because the names of the first designs
        // are written in the language spoken then.
        rust_i18n::set_locale(logic::translations::language_to_speak(None));
        let settings = Settings::load();
        rust_i18n::set_locale(logic::translations::language_to_speak(
            settings.language.as_deref(),
        ));
        settings
    });
    use_context_provider(|| logic::settings::SettingsContext(settings));
    logic::translations::use_page_language();
    use_context_provider(|| states::RuntimeInformation {
        language: rust_i18n::locale().to_string(),
    });

    // The web build a Cantara server serves is that server's client: it finds
    // out who is logged in there (or sends them to log in) and offers the
    // libraries they may use. See `docs/specs/0008-server-version.md`.
    #[cfg(all(target_arch = "wasm32", feature = "server-client"))]
    use_future(move || logic::server::web::connect_to_origin(settings));

    // Which public song repositories and hymnals there are. What was known the
    // last time is used until the network has answered.
    use_future(logic::song_directory::refresh);

    // The installed fonts are read on a thread of their own, started here so
    // that they are usually there by the time anyone opens a design — the
    // settings show what is available without ever waiting for them. See
    // [`logic::fonts`].
    use_hook(logic::fonts::prepare_system_fonts);

    // The source files and selected items should live here because they should stay persistent in the different routes.
    let source_files: Signal<Vec<SourceFile>> =
        use_context_provider(|| logic::contexts::SourceFiles(Signal::new(vec![]))).0;
    let library_copies =
        use_context_provider(|| logic::contexts::LibraryCopies(Signal::default())).0;
    let library_loading =
        use_context_provider(|| logic::contexts::LibraryLoading(Signal::new(true))).0;
    let library_progress =
        use_context_provider(|| logic::contexts::LibraryProgress(Signal::new(None))).0;
    let selected_items: Signal<Vec<SelectedItemRepresentation>> =
        use_context_provider(|| logic::contexts::SelectedItems(Signal::new(vec![]))).0;

    app_hooks::use_dropped_files(source_files, selected_items);
    app_hooks::use_server_files_fetched(settings, source_files, selected_items);

    // Which kind of element the library list is showing. Kept here so that it
    // survives switching between the selection and the detail view, and so
    // that the detail view — which re-mounts every time an element is opened,
    // since that writes the address — does not throw it away. It starts on
    // whatever the user has dragged to the top of the sidebar.
    // Something that changes a file in a watched folder — the editor — asks
    // for a fresh scan through this.
    let library_refresh = use_context_provider(states::LibraryRefresh::new);

    app_hooks::use_pending_server_changes(library_refresh);

    use_context_provider(|| states::LibraryFilterState {
        active: Signal::new(states::first_sidebar_type(&settings.peek().sidebar_order)),
    });

    // The running presentations given as a global signal
    let shared_presentations: Signal<Vec<RunningPresentation>> =
        use_context_provider(|| logic::contexts::SharedPresentations(Signal::new(vec![]))).0;
    use_context_provider(|| logic::contexts::OpenedFromServer(Signal::new(None)));

    use_context_provider(components::presentation_start::PresentationStart::new);

    app_hooks::use_server_session(shared_presentations);

    // The windows a running service has open. They are rendered by
    // `WindowHost` below, from this tree, so they inherit everything provided
    // here. See [`components::window_host`].
    #[cfg(feature = "desktop")]
    use_context_provider(|| components::window_host::OpenWindows(Signal::new(vec![])));

    #[cfg(feature = "desktop")]
    use_context_provider(|| components::window_host::ConsoleWanted(Signal::new(false)));

    app_hooks::use_view_for_other_devices(settings);
    app_hooks::use_network_publishing(settings);

    // Nothing at all unless the program was started by the stress test.
    #[cfg(all(feature = "network", feature = "test-harness"))]
    logic::stress::use_control(settings, shared_presentations);

    // Whether the about page was opened from inside the program, which is what
    // decides where its way out leads. See `states::AboutEntryState`.
    use_context_provider(|| states::AboutEntryState {
        from_inside: Signal::new(false),
    });

    app_hooks::use_library_scan(
        settings,
        source_files,
        library_copies,
        library_loading,
        library_progress,
        library_refresh,
    );

    rsx! {
        document::Link { rel: "stylesheet", href: PICO_CSS }
        document::Link { rel: "stylesheet", href: MAIN_CSS }
        // Every stylesheet and script the routes need is registered *here*,
        // although only some of the views use them.
        //
        // A `document::Link` puts its tag into the head from an effect that is
        // queued when the component mounts, and Dioxus discards the queued
        // effects of a scope that is dropped before they run. It also remembers
        // every href it has already seen and never inserts it twice, so a lost
        // insertion cannot be made up for later. A route is exactly such a
        // scope: the animated outlet (see
        // [`route_transitions`](components::route_transitions)) mounts the page
        // that is being navigated to once inside the running transition and
        // again after it has settled, and the first of those two is dropped —
        // taking the stylesheet with it. That is what left the presenter
        // console and the slide preview unstyled.
        //
        // `App` is the root component and is never unmounted, so its
        // registrations always arrive.
        document::Link { rel: "stylesheet", href: PRESENTATION_CSS }
        document::Link { rel: "stylesheet", href: PRESENTER_CONSOLE_CSS }
        document::Link { rel: "stylesheet", href: JUMP_SIDEBAR_CSS }
        document::Link { rel: "stylesheet", href: TEAM_VIEW_CSS }
        document::Script { src: PRESENTATION_JS }
        document::Script { src: SLIDE_FIT_JS }
        document::Script { src: MORPH_JS }
        // The PDF viewer, loaded once per window. Registered *here*, at the
        // root, for the reason written above about the stylesheets: a
        // registration made by a scope that is dropped before its effect runs
        // is lost, and Dioxus never inserts the same src twice — so a script
        // asked for from inside a slide or a thumbnail may never arrive at
        // all. That is what left the presenter console's overview blank.
        document::Script { src: crate::logic::pdf::PDF_VIEWER_JS }
        document::Script { src: crate::logic::office::viewer::OFFICE_VIEWER_JS }
        // Makes the fonts shipped in `assets/fonts/` usable by name.
        BundledFontFaces {}
        // Answers this window's requests for video files.
        crate::components::video_host::VideoAssetHost {}
        document::Link { rel: "icon", href: FAVICON }
        document::Title { "Cantara" }

        document::Meta { name: "viewport", content: "width=device-width, initial-scale=1" }
        document::Meta { name: "color-scheme", content: "light dark" }

        Router::<Route> {}

        WindowHost {}

        // Whatever question is being asked, drawn over the page. Mounted at the
        // root and never unmounted, so that a dialog opened from a view that is
        // navigating away still has somewhere to appear. See
        // [`components::dialogs`].
        DialogHost {}

        // That a presentation is being started, for as long as it takes.
        components::presentation_start::StartNotice {}

        {offline_app()}

        // Closing the window, or the tab, with something unsaved in the editor.
        components::unsaved_text::UnsavedTextGuard {}

        // On the start where it happened: that the settings could not be read
        // as they were. See [`logic::settings::safety`].
        crate::components::settings_notice::SettingsNotice {}

        // And, on the one start where it happened, what was taken over from a
        // Cantara 2 installation on this machine. See
        // [`logic::legacy_import`].
        crate::components::legacy_import_notice::LegacyImportNotice {}

        // On Android, a library in shared storage that Cantara may not read:
        // asks for access and scans again once it is there. Renders nothing
        // anywhere else. See [`components::storage_access`].
        crate::components::storage_access::StorageAccessNotice {}
    }
}
