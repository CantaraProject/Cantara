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

mod components;
mod logic;

use crate::components::about_components::AboutPage;
use crate::components::admin_components::AdminPage;
use crate::components::detail_components::Detail;
use crate::components::dialogs::DialogHost;
use crate::components::presentation_components::PresentationPage;
use crate::components::presentation_components::{
    BundledFontFaces, MORPH_JS, PRESENTATION_CSS, PRESENTATION_JS,
};
use crate::components::presentation_design_settings_components::PresentationDesignSettingsPage;
use crate::components::presenter_console_components::PRESENTER_CONSOLE_CSS;
use crate::components::presenter_console_components::PresenterConsolePage;
use crate::components::route_transitions::RouteFadeLayout;
use crate::components::selection_components::Selection;
use crate::components::server_components::SharedSession;
use crate::components::settings_components::SettingsPage;
use crate::components::song_slide_settings_components::SongSlideSettingsPage;
use crate::components::wizard_components::Wizard;
use dioxus::prelude::*;
use logic::settings::*;
use logic::sourcefiles::SourceFile;
use logic::states::{self, RunningPresentation, SelectedItemRepresentation};
use sys_locale::get_locale;

rust_i18n::i18n!("locales", fallback = "en");

/// The CSS file provided by PicoCSS
const PICO_CSS: Asset = asset!("/node_modules/@picocss/pico/css/pico.min.css");

/// Cantara's own CSS file with additions to the PicoCSS definitions
const MAIN_CSS: Asset = asset!("/assets/main.css");

// `assets/positioning.js` used to be loaded here. It measured the bars and
// wrote pixel heights onto the scrolling boxes, tracked which swipe panel was
// in view, scrolled to one on request, and sent stray keystrokes to the search
// field. The first is a column flexbox — see the note on `.wrapper` in
// `assets/main.css` — and the rest are ordinary handlers in
// `components::selection_components`.

/// The Cantara Logo
pub const LOGO: Asset = asset!("/assets/cantara-logo_small.png");

/// The Cantara logo as a drawing rather than a picture.
///
/// The about page shows it at whatever size the layout gives it, and the small
/// PNG above goes soft as soon as that is larger than the pixels it has — on
/// any screen that draws more than one device pixel per CSS pixel, that is
/// always.
pub const LOGO_SVG: Asset = asset!("/assets/cantara-logo.svg");

/// The favicon / window icon
const FAVICON: Asset = asset!("/assets/favicon.png");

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
        #[route("/s/:token")]
        SharedSession { token: String },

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
            let port = arguments.get(2).and_then(|port| port.parse::<u16>().ok());
            match (port, arguments.get(3)) {
                (Some(port), Some(token)) => {
                    if let Err(reason) = logic::network_server::run(port, token) {
                        eprintln!("{reason}");
                        std::process::exit(1);
                    }
                }
                _ => {
                    eprintln!("the console helper needs a port and a token");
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
            // With `scroll` or `slides`, the surfaces of a service are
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

    #[cfg(feature = "desktop")]
    fn launch_app() {
        logic::window_platform::prepare();

        use dioxus::desktop::tao;

        // The program is perfectly usable without its icon in the task bar, so
        // a picture that cannot be decoded is written to the log and the
        // window opens with the system's default icon instead of not at all.
        let icon = {
            let icon_bytes = include_bytes!("../assets/favicon.png");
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

#[component]
fn App() -> Element {
    let locale = get_locale().unwrap_or_else(|| String::from("en-US"));

    rust_i18n::set_locale(&locale);

    // On Linux (especially GNOME), system theme detection might fail in the WebView.
    // We explicitly detect it and set the data-theme attribute for PicoCSS.
    #[cfg(all(feature = "desktop", target_os = "linux"))]
    use_effect(move || match dark_light::detect() {
        Ok(mode) => match mode {
            dark_light::Mode::Dark => {
                let _ =
                    document::eval("document.documentElement.setAttribute('data-theme', 'dark')");
            }
            dark_light::Mode::Light => {
                let _ =
                    document::eval("document.documentElement.setAttribute('data-theme', 'light')");
            }
            _ => {}
        },
        Err(e) => {
            log::error!("Failed to detect system theme: {}", e);
            let _ = document::eval("document.documentElement.setAttribute('data-theme', 'light')");
        }
    });

    // On Android the page cannot go by `prefers-color-scheme`: the web view
    // takes it from the app's theme rather than from the system. So the
    // system is asked, and asked again every two seconds, because switching
    // dark mode while Cantara is open does not restart it and nothing else
    // would tell the page. See [`logic::system_theme`].
    #[cfg(target_os = "android")]
    use_future(move || async move {
        let mut shown: Option<bool> = None;
        // A `None` means Java could not be asked, which will not change; the
        // DayNight theme in Dioxus.toml is left to do what it can, without a
        // line in the log every two seconds.
        while let Some(dark) = logic::system_theme::is_dark() {
            if shown != Some(dark) {
                let theme = if dark { "dark" } else { "light" };
                let _ = document::eval(&format!(
                    "document.documentElement.setAttribute('data-theme', '{theme}')"
                ));
                shown = Some(dark);
            }
            logic::timer::sleep(std::time::Duration::from_secs(2)).await;
        }
    });

    // Keeps track of how large the window is, so that the next start can open
    // it the same way. Every window of the program reports through the same
    // handler, so the events of the presentation and of a separate presenter
    // console have to be told apart from this one's — otherwise going
    // fullscreen for a presentation would be remembered as the main window's
    // size. See [`logic::window_state`].
    #[cfg(feature = "desktop")]
    {
        use dioxus::desktop::tao::event::{Event as WindowingEvent, WindowEvent};

        let main_window_id = dioxus::desktop::window().id();
        dioxus::desktop::use_wry_event_handler(move |event, _| {
            let WindowingEvent::WindowEvent {
                window_id, event, ..
            } = event
            else {
                return;
            };
            if *window_id != main_window_id {
                return;
            }
            match event {
                WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
                    let window = dioxus::desktop::window();
                    let maximized = window.is_maximized();
                    let size = (!maximized).then(|| {
                        let logical = window.inner_size().to_logical::<f64>(window.scale_factor());
                        (logical.width, logical.height)
                    });
                    logic::window_state::record(size, maximized);
                }
                // The last resize before the window closes is the one the user
                // meant to keep, and it is usually inside the interval the
                // periodic write skips.
                WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                    logic::window_state::flush();
                }
                _ => {}
            }
        });
    }

    let cloned_locale = locale.clone();
    use_context_provider(|| states::RuntimeInformation {
        language: cloned_locale,
    });

    // Initialize settings and provide them as a context to all components
    let settings: Signal<Settings> = use_signal(Settings::load);
    use_context_provider(|| logic::settings::SettingsContext(settings));

    // The web build a Cantara server serves is that server's client: it finds
    // out who is logged in there (or sends them to log in) and offers the
    // libraries they may use. See `docs/specs/0008-server-version.md`.
    #[cfg(all(target_arch = "wasm32", feature = "server-client"))]
    use_future(move || logic::server::web::connect_to_origin(settings));

    // The installed fonts are read on a thread of their own, started here so
    // that they are usually there by the time anyone opens a design — the
    // settings show what is available without ever waiting for them. See
    // [`logic::fonts`].
    use_hook(logic::fonts::prepare_system_fonts);

    // The source files and selected items should live here because they should stay persistent in the different routes.
    let mut source_files: Signal<Vec<SourceFile>> =
        use_context_provider(|| logic::contexts::SourceFiles(Signal::new(vec![]))).0;
    let selected_items: Signal<Vec<SelectedItemRepresentation>> =
        use_context_provider(|| logic::contexts::SelectedItems(Signal::new(vec![]))).0;

    // A file dragged onto the window is always taken by the page, wherever it
    // is let go, so that the web view never opens it in Cantara's place. And
    // should the web view set out to open one all the same, the main window
    // refuses and hands the file over here, to be added like any other drop.
    // See [`logic::file_drop`].
    use_effect(|| {
        let _ = document::eval(logic::file_drop::GUARD_SCRIPT);
    });
    #[cfg(feature = "desktop")]
    use_future(move || async move {
        use futures_util::StreamExt;
        let Some(mut refused) = logic::file_drop::take_receiver() else {
            return;
        };
        while let Some(path) = refused.next().await {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            components::selection_components::source_items::add_file_at_path(
                path,
                &name,
                source_files,
                selected_items,
            );
        }
    });

    // A picture, PDF or video from a server library that is not kept whole on
    // this computer is fetched the moment it is put into the running order,
    // so that the service has it before it starts. See
    // [`logic::server::ensure_local`].
    //
    // The designs' background pictures as well: a presentation opened in a
    // browser tab of its own is handed the picture from this one, and can only
    // be handed what is here. Which files come from a server is only known
    // once the libraries have been scanned, so the scan's result is read too,
    // for this to look again when it lands.
    //
    // An element of the running order may carry a design of its own — for the
    // projection or for the stream, perhaps one imported and never added to
    // the settings — and its picture is fetched as well.
    use_effect(move || {
        let _ = source_files.read();
        let items = selected_items.read();
        let settings = settings.read();
        let item_designs = items.iter().flat_map(|item| {
            item.presentation_design_option
                .iter()
                .chain(item.stream_design_option.iter())
        });
        let backgrounds = settings
            .presentation_designs
            .iter()
            .chain(item_designs)
            .filter_map(|design| design.presentation_design_settings.template())
            .filter_map(|template| template.background_image.as_ref())
            .map(|picture| picture.as_source().path.to_string_lossy().to_string());
        let wanted: Vec<String> = items
            .iter()
            .map(|item| item.source_file.path.to_string_lossy().to_string())
            .chain(backgrounds)
            .filter(|path| logic::server::needs_fetch(path))
            .collect();
        drop(settings);
        drop(items);
        if !wanted.is_empty() {
            spawn(async move {
                logic::server::ensure_local(&wanted).await;
            });
        }
    });

    // Which kind of element the library list is showing. Kept here so that it
    // survives switching between the selection and the detail view, and so
    // that the detail view — which re-mounts every time an element is opened,
    // since that writes the address — does not throw it away. It starts on
    // whatever the user has dragged to the top of the sidebar.
    // Something that changes a file in a watched folder — the editor — asks
    // for a fresh scan through this.
    let library_refresh = use_context_provider(states::LibraryRefresh::new);

    // Changes to files from a server go there as soon as it can be reached.
    // See [`logic::server::pending`].
    {
        let mut library_refresh = library_refresh;
        use_future(move || async move {
            loop {
                if logic::server::pending::flush().await {
                    library_refresh.request();
                }
                logic::timer::sleep(std::time::Duration::from_secs(15)).await;
            }
        });
    }

    use_context_provider(|| states::LibraryFilterState {
        active: Signal::new(states::first_sidebar_type(&settings.peek().sidebar_order)),
    });

    // The running presentations given as a global signal
    let shared_presentations: Signal<Vec<RunningPresentation>> =
        use_context_provider(|| logic::contexts::SharedPresentations(Signal::new(vec![]))).0;

    // A presentation shared through a Cantara server: told what changed here,
    // and given what a controller changed there, with the pictures and
    // documents its slides show. The same polling loop as the remote
    // console's, for the same reasons — on the desktop, and in the web build a
    // server serves. See [`logic::server::session`].
    #[cfg(any(
        feature = "desktop",
        all(target_arch = "wasm32", feature = "server-client")
    ))]
    use_future(move || async move {
        let mut running_presentations = shared_presentations;
        loop {
            logic::timer::sleep(std::time::Duration::from_millis(50)).await;
            if logic::server::session::status().is_none() {
                continue;
            }
            let mut presentations = running_presentations.peek().clone();
            if logic::server::session::drain(&mut presentations) {
                running_presentations.set(presentations);
            }
            logic::server::session::publish(running_presentations.peek().first());
            logic::server::session::upload_media().await;
        }
    });
    #[cfg(not(any(
        feature = "desktop",
        all(target_arch = "wasm32", feature = "server-client")
    )))]
    let _ = shared_presentations;

    // The windows a running service has open. They are rendered by
    // `WindowHost` below, from this tree, so they inherit everything provided
    // here. See [`components::window_host`].
    #[cfg(feature = "desktop")]
    use_context_provider(|| components::window_host::OpenWindows(Signal::new(vec![])));

    // Keeps every browser watching over the network in step with the
    // presentation.
    //
    // Here rather than in the presentation window, because this is the window
    // that outlives it: a viewer who opens the address between two services
    // is told to wait rather than met with a dead connection, which is the
    // whole reason the server stays up while the switch is on.
    //
    // Publishing is cheap and does nothing at all when streaming is off, so
    // this may follow every change without asking first.
    //
    // Only where there *is* a network side, which the desktop and the phone
    // have and the browser has not. See [`logic::network_host`].
    #[cfg(feature = "network")]
    {
        // Counts up when streaming is switched on or off — see
        // [`logic::contexts::StreamGeneration`].
        let stream_generation: Signal<u64> =
            use_context_provider(|| logic::contexts::StreamGeneration(Signal::new(0))).0;
        let running_presentations: Signal<Vec<RunningPresentation>> =
            crate::logic::contexts::use_shared_presentations();

        use_effect(move || {
            use logic::stream::protocol::StreamState;

            // Read before deciding, both of them. An effect subscribes to
            // what it *reads*, so returning early on "streaming is off" before
            // touching a signal meant this effect subscribed to nothing at all
            // and never ran a second time — the server sat on its opening
            // "nothing is running" for the rest of the session. And switching
            // streaming on is not a change to the presentation, so the switch
            // bumps a counter of its own to bring this back round.
            let _ = stream_generation();
            let presentations = running_presentations.read().clone();

            // What is running, for both services at once: the network
            // server works out from it what a viewer is shown and hands the
            // same value to the console. See [`logic::network_server`].
            // What the helper is serving, kept in step with the settings.
            //
            // The list is settled when the switch is thrown, and a view added
            // or re-addressed during a service would otherwise never reach the
            // helper: its address would answer "not found", and an address the
            // helper did not know would be shown some other view's slides.
            // Cheap and quiet when nothing has changed — see `serve_views`.
            #[cfg(feature = "network")]
            logic::network_host::serve_views(settings.read().served_views());

            #[cfg(feature = "network")]
            logic::network_host::publish(presentations.first().cloned());

            #[cfg(feature = "network")]
            if logic::network_host::is_viewer_enabled() {
                // The pictures, which are the one thing the network server
                // cannot work out for itself: a PDF page is drawn by this
                // window's web view, and that process has not got one.
                //
                // Which pictures are wanted is decided from the same state the
                // server will build, by the same function, so the names match
                // without either side being told them.
                // Every view the phones can reach, not just one of them.
                //
                // This asked `stream_view()` — the singular, from before a
                // service could be streamed at several addresses at once — and
                // collected the pictures of that view alone. A second network
                // view with a division of its own has slides the first never
                // shows, so its pictures were never rendered or sent: the
                // markup at that address named `media/<id>`, the server had
                // nothing under it, and the viewer got an empty box. Which
                // address it happened to be depended on the order of the view
                // list, which is not a thing anybody would think to check.
                //
                // `served_views` is the same list the helper is offering, so
                // the pictures and the addresses cannot disagree about which
                // views exist.
                let divisions: Vec<logic::states::Division> = settings
                    .read()
                    .served_views()
                    .iter()
                    .map(|view| logic::states::Division::View(view.id))
                    .collect();
                let divisions = if divisions.is_empty() {
                    vec![logic::states::Division::Projection]
                } else {
                    divisions
                };

                let empty = RunningPresentation::new(vec![]);
                let running = presentations.first().unwrap_or(&empty);
                let wanted = logic::network_host::media_wanted(
                    divisions
                        .iter()
                        .flat_map(|division| StreamState::of(running, 0, *division).media())
                        .collect::<std::collections::BTreeSet<String>>(),
                );
                if !wanted.is_empty() {
                    let sources =
                        logic::stream::protocol::media_sources(&presentations, &divisions);
                    spawn(async move {
                        for id in wanted {
                            let Some(source) = sources.get(&id) else {
                                continue;
                            };
                            if let Some((bytes, content_type)) = render_for_stream(source).await {
                                logic::network_host::publish_media(id, bytes, content_type);
                            }
                        }
                    });
                }
            }
        });

        // A clock does not change when the presentation does.
        //
        // A monitor view served over the network is HTML rendered when
        // something changes, and the passing of a second is not a change — so
        // its clock and its chapter timer stood still between slides. This
        // brings them round. It costs nothing unless a view being served
        // actually shows the time; see `refresh_time_widgets`.
        #[cfg(feature = "network")]
        use_future(move || async move {
            loop {
                logic::timer::sleep(std::time::Duration::from_millis(1000)).await;
                logic::network_host::refresh_time_widgets();
            }
        });

        // ── The remote console ───────────────────────────────────────────
        //
        // A slide change reaches the helper by two roads, because one of them
        // is not enough. The effect above is woken by whatever wakes the
        // streaming publisher — the same signal, the same subscription — and
        // that is the road that carries a change the moment it happens. But
        // the presentation is driven from *other* windows, each with a
        // VirtualDom of its own, and the whole reason those windows keep in
        // step by polling is that a write from one is not a reliable wake-up
        // in another (see `PresenterConsolePage`). So there is also a watch
        // below, which notices anything the effect slept through.
        //
        // Sending twice costs nothing: `publish` compares before it writes.

        // Both directions, in one loop, polled rather than woken.
        //
        // Awaiting the command channel was the obvious way to write this half
        // and it did not work: a message sent from the thread that reads the
        // helper wakes the task's `Waker`, and whether that reaches a
        // VirtualDom driven by a window's event loop is exactly the question
        // every other cross-window path in this program answers by polling
        // instead (see the loops in `PresentationPage` and
        // `PresenterConsolePage`). What the operator saw was a remote console
        // that showed everything and changed nothing.
        //
        // So: fifty milliseconds, the same interval those loops use. Draining
        // is `try_recv` until empty — a burst of clicks is one write to the
        // signal — and publishing is guarded by a comparison inside
        // `publish`, so a quiet loop costs a lock and two `peek`s.
        //
        // A phone has no remote console — see `network_host` — and so nothing
        // to drain, but the watch is kept: it is the second road the slides
        // take to the viewers.
        #[cfg(feature = "network")]
        use_future(move || async move {
            #[cfg(feature = "desktop")]
            let mut running_presentations = running_presentations;

            loop {
                let _ = document::eval("await new Promise(r => setTimeout(r, 50))").await;

                #[cfg(feature = "desktop")]
                {
                    let mut presentations = running_presentations.peek().clone();
                    if logic::remote_console::drain(&mut presentations) {
                        running_presentations.set(presentations);
                    }
                }

                let now = running_presentations.peek().first().cloned();
                logic::network_host::publish(now);
            }
        });

        // A video moves by itself, and nothing about the presentation changes
        // while it does — so the effect above does not run again, and every
        // viewer is left with the position the slide came up with. That is
        // what a phone opening the address in the middle of a video was told:
        // "nought, and playing", which it obediently seeked to.
        //
        // Twice a second, and only while there is a video to talk about. The
        // page leaves its own playback alone until it is more than half a
        // second out — `VIDEO_DRIFT` in `assets/stream_viewer.html` — so
        // telling it more often than that is traffic with nothing to show for
        // it, and every viewer is downloading the video itself at the same
        // time.
        #[cfg(feature = "network")]
        use_future(move || async move {
            // What was last said, so a video that is paused — or a service
            // with no video in it at all — says nothing at all.
            let mut last: Option<(u64, bool)> = None;

            loop {
                logic::timer::sleep(std::time::Duration::from_millis(500)).await;

                if !logic::network_host::is_viewer_enabled() {
                    continue;
                }

                let position = logic::video::published_position();

                // Tenths of a second: finer than that is below what the page
                // acts on, and comparing floats for equality would never find
                // two the same.
                let now = position.map(|(at, _, playing)| ((at * 10.0) as u64, playing));
                if last == now {
                    continue;
                }

                last = now;
                // What is made of it — whether the slide that is up is a video
                // at all — is worked out where the state is built, which is in
                // the network server. This says only where the video has got
                // to.
                logic::network_host::publish_video_position(position);
            }
        });
    }

    // Where a build starts. The desktop is built around assembling a
    // presentation, so it opens the selection; the web version is mostly used
    // to look songs up, so it opens the detail view.
    //
    // The actual navigation has to happen in the `Selection` component, since
    // only a descendant of `Router` (rendered below) can call `navigator()` —
    // calling it here, in `App` itself, panics because the router context
    // doesn't exist yet at this point in the render. What belongs here is only
    // the "have we already done this" flag, so it survives `Selection`
    // unmounting and remounting as the user navigates.
    #[cfg(target_arch = "wasm32")]
    use_context_provider(|| states::InitialRouteState {
        redirected_to_detail: Signal::new(false),
    });

    // Whether the about page was opened from inside the program, which is what
    // decides where its way out leads. See `states::AboutEntryState`.
    use_context_provider(|| states::AboutEntryState {
        from_inside: Signal::new(false),
    });

    // Read the library here rather than in a view. It used to be loaded by the
    // selection view, which meant the list stayed empty for anyone who never
    // opened it — the web build starts in the detail view, so its songs never
    // appeared at all.
    //
    // Scanning is expensive: every file is read to fingerprint it and every PDF
    // is parsed for the search index, so this depends on the repositories alone
    // and not on the rest of the settings.
    let repositories = use_memo(move || settings.read().repositories.clone());
    let mut scan_generation: Signal<u64> = use_signal(|| 0);

    use_effect(move || {
        let repositories = repositories();
        // Subscribes this scan to the editor's requests as well; the value
        // itself means nothing beyond "something changed on disk".
        let _ = library_refresh.generation();

        // A scan takes seconds on a large library, so a second one can start
        // while the first is still running. Each claims a generation and only
        // publishes its result while that generation is still the current one
        // — otherwise a slow scan of the old repositories would land on top of
        // a finished scan of the new ones.
        //
        // `peek` rather than a read: this effect must not subscribe to the
        // counter it writes itself. The value has to be copied out of the
        // guard as well, since a borrow cannot be held across the `await`.
        let generation = *scan_generation.peek() + 1;
        scan_generation.set(generation);

        spawn(async move {
            let files = Settings::sourcefiles_of_async(&repositories).await;
            if *scan_generation.peek() != generation {
                return;
            }
            source_files.set(files.clone());

            // The list of pictures shows scaled-down copies, which are made on
            // background threads. Started here rather than when that list is
            // first drawn, so that they are usually there by the time anyone
            // looks — see [`logic::images`].
            crate::logic::images::prepare_thumbnails(
                files
                    .iter()
                    .filter(|file| file.file_type == logic::sourcefiles::SourceFileType::Image)
                    .map(|file| file.path.clone())
                    .collect(),
            );

            #[cfg(not(target_arch = "wasm32"))]
            std::thread::spawn(move || {
                crate::logic::search::refresh_search_cache(&files);
            });
            #[cfg(target_arch = "wasm32")]
            crate::logic::search::refresh_search_cache(&files);
        });
    });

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
        document::Script { src: PRESENTATION_JS }
        document::Script { src: MORPH_JS }
        // The PDF viewer, loaded once per window. Registered *here*, at the
        // root, for the reason written above about the stylesheets: a
        // registration made by a scope that is dropped before its effect runs
        // is lost, and Dioxus never inserts the same src twice — so a script
        // asked for from inside a slide or a thumbnail may never arrive at
        // all. That is what left the presenter console's overview blank.
        document::Script { src: crate::logic::pdf::PDF_VIEWER_JS }
        // Makes the fonts shipped in `assets/fonts/` usable by name.
        BundledFontFaces {}
        // Answers this window's requests for video files.
        crate::components::video_host::VideoAssetHost {}
        document::Link { rel: "icon", href: FAVICON }
        document::Title { "Cantara" }

        document::Meta { name: "viewport", content: "width=device-width, initial-scale=1" }
        document::Meta { name: "color-scheme", content: "light dark" }
        document::Meta { name: "content-language", content: locale }

        Router::<Route> {}

        WindowHost {}

        // Whatever question is being asked, drawn over the page. Mounted at the
        // root and never unmounted, so that a dialog opened from a view that is
        // navigating away still has somewhere to appear. See
        // [`components::dialogs`].
        DialogHost {}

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

/// A picture, as bytes a browser can be handed.
///
/// A PDF page has to be rendered first, which happens in this window's own
/// page and needs nothing to be on screen — the same route the PowerPoint
/// export takes. See [`logic::pdf::page_image`].
#[cfg(feature = "network")]
async fn render_for_stream(source: &str) -> Option<(Vec<u8>, &'static str)> {
    use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

    let data_url = match logic::pdf::pdf_page_of(source) {
        Some((document, page)) => {
            logic::pdf::page_image(&document, page, STREAM_PICTURE_WIDTH).await?
        }
        None => logic::images::image_data_url(std::path::Path::new(source))?,
    };

    // `data:{type};base64,{payload}` — the server wants the bytes, not the
    // wrapper a web view needs.
    let (declared, payload) = data_url.split_once(";base64,")?;
    let content_type = if declared.contains("jpeg") {
        "image/jpeg"
    } else {
        "image/png"
    };
    let bytes = BASE64.decode(payload).ok()?;
    Some((bytes, content_type))
}

/// How wide a picture is rendered for a viewer.
///
/// A phone is not a projector: a full-resolution page would be several
/// megabytes over a hall's wi-fi for no visible gain on a screen a few inches
/// across.
#[cfg(feature = "network")]
const STREAM_PICTURE_WIDTH: u32 = 1280;
