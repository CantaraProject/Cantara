//! This module provides functionality for rendering the slides in HTML for the presentation

use crate::logic::contexts::use_shared_presentations;
use cantara_songlib::slides::*;
use dioxus::prelude::*;
use regex::Regex;
use rust_i18n::t;
use std::path::PathBuf;
use std::sync::LazyLock;
use uuid::Uuid;

use crate::logic::css::{CssHandler, PlaceItems};
use crate::logic::presentation::{get_markdown_html, get_picture_path};
use crate::logic::settings::{CssSize, HorizontalAlign, VerticalAlign};
#[cfg(target_arch = "wasm32")]
use crate::logic::sync::{
    SYNC_KEY_ACTIVE, SYNC_KEY_FILES, SYNC_KEY_POSITION, SYNC_KEY_POSITION_FROM_CONSOLE,
    SYNC_KEY_PRESENTATION, SYNC_KEY_QUIT,
};
#[cfg(target_arch = "wasm32")]
use crate::logic::web_storage;
use crate::{
    MAIN_CSS,
    logic::{
        settings::{
            AfterLastSlide, FontRepresentation, NotationSettings, PresentationDesign,
            PresentationDesignSettings, PresentationDesignTemplate, SlideTransition,
        },
        states::RunningPresentation,
    },
};

mod markdown;
mod notation;
mod picture;
mod renderer;
mod text;
mod video;

pub use markdown::*;
pub use notation::*;
pub use picture::*;
pub use renderer::*;
pub use text::*;
pub use video::*;

/// Puts the files a synced presentation needs — PDFs, so far — into this tab's
/// virtual file system, and forgets them again.
///
/// The presentation tab has no disk to read from: whatever it is to show came
/// across in local storage, base64-encoded, and has to be unpacked before the
/// first render. Forgotten afterwards because local storage is small and a PDF
/// is not, and because the tab that wrote it writes it again whenever it
/// changes.
#[cfg(target_arch = "wasm32")]
fn restore_synced_files() {
    use crate::logic::settings::RepositoryType;
    use std::collections::HashMap;

    let Some(files) = web_storage::read::<HashMap<String, String>>(SYNC_KEY_FILES) else {
        return;
    };

    for (path, encoded) in &files {
        if let Ok(bytes) =
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded)
        {
            RepositoryType::store_web_file(path, bytes);
        }
    }
    web_storage::remove(SYNC_KEY_FILES);
}

/// The stylesheet and the scripts of the presentation.
///
/// Public because [`App`](crate::App) registers them itself — see the comment
/// there for why a route may not be the one to do that. The components below
/// still register them as well, for the separate windows the desktop opens:
/// each of those runs its own `VirtualDom`, in which `App` does not exist.
pub const PRESENTATION_CSS: Asset = asset!("/assets/presentation.css");
pub const PRESENTATION_JS: Asset = asset!("/assets/presentation_positioning.js");
/// Installs the observer behind [`SlideTransition::Morph`].
pub const MORPH_JS: Asset = asset!("/assets/morph_transition.js");

/// The `%%staffsep` value at which abcjs engraves exactly as it does without
/// the directive at all.
///
/// Measured, not documented: rendering the same tune with and without the
/// directive gives an identical height at 46, and 2 units either side shift it
/// by about 3px. The design's staff line height is a multiple of this, so 1.0
/// leaves the engraving untouched.
const ABCJS_NEUTRAL_STAFF_SEPARATION: f64 = 46.0;
const ABC_RENDER_JS: &str = include_str!("../../../assets/abc_render_inline.js");
/// abcjs is bundled from `node_modules` so that notation renders without a
/// network connection — a presentation in a church hall often has none.
#[cfg(not(target_arch = "wasm32"))]
/// Already minified, and minifying it again risks breaking the UMD wrapper that
/// publishes `window.ABCJS` — the way it broke PptxGenJS.
const ABCJS_LIB: Asset = asset!(
    "/node_modules/abcjs/dist/abcjs-basic-min.js",
    AssetOptions::js().with_minify(false)
);
/// On the web target `node_modules` is not available, so the library comes
/// from a CDN, as it does for PDF.js.
#[cfg(target_arch = "wasm32")]
const ABCJS_CDN_LIB: &str = "https://cdn.jsdelivr.net/npm/abcjs@6.6.4/dist/abcjs-basic-min.js";
#[cfg(not(target_arch = "wasm32"))]
#[cfg(not(target_arch = "wasm32"))]
/// CDN URL for PDF.js library (used on the web/WASM target where node_modules are unavailable).
/// Loaded via dynamic `import()` in JavaScript, which does not support Subresource Integrity (SRI).
#[cfg(target_arch = "wasm32")]
#[cfg(target_arch = "wasm32")]

rust_i18n::i18n!("locales", fallback = "en");

/// The presentation page as the entry point for the presentation window.
/// Works as a standalone desktop window, an in-app routed page, or a synced
/// new-tab presentation on the web target.
#[component]
pub fn PresentationPage() -> Element {
    let mut running_presentations: Signal<Vec<RunningPresentation>> = use_shared_presentations();

    // On web, check if this is a synced new-tab presentation (opened by the presenter console).
    // In that case the running_presentations signal will be empty, and we load data from
    // localStorage. The data is stored in a local variable first; it is pushed into the
    // shared signal via use_effect (after rendering completes) to avoid writing to a signal
    // during the render phase, which causes "RefCell already borrowed" panics on web.
    #[cfg(target_arch = "wasm32")]
    let synced_rp: Option<RunningPresentation> = {
        if running_presentations.peek().is_empty() {
            // Restore VFS file data (e.g. PDFs) from localStorage so that
            // PdfPageCanvas can read them. This must happen before the
            // presentation renders.
            restore_synced_files();

            web_storage::read(SYNC_KEY_PRESENTATION)
        } else {
            None
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    let synced_rp: Option<RunningPresentation> = None;

    // On non-desktop builds, navigator() is used to detect whether this is a routed page
    // and to navigate back on quit. On desktop this page always runs as a standalone window
    // (without a router), so calling navigator() would panic.
    #[cfg(not(feature = "desktop"))]
    let nav = navigator();
    // Detect whether we are a standalone window (desktop) or a routed page (web/in-app).
    #[cfg(not(feature = "desktop"))]
    let is_routed = nav.can_go_back();
    // On web, detect if this is a synced tab by checking localStorage flag
    #[cfg(target_arch = "wasm32")]
    let is_synced_tab = web_storage::flag(SYNC_KEY_ACTIVE);
    #[cfg(all(not(target_arch = "wasm32"), not(feature = "desktop")))]
    let is_synced_tab = false;

    // If there is no presentation data (neither shared nor synced from
    // localStorage), close the window (desktop) or show an error.
    let Some(initial_rp) = synced_rp.or_else(|| running_presentations.peek().first().cloned())
    else {
        #[cfg(feature = "desktop")]
        dioxus::desktop::window().close();

        return rsx! {
            document::Link { rel: "stylesheet", href: MAIN_CSS }
            BundledFontFaces {}
            NoPresentationData {}
        };
    };
    let mut running_presentation: Signal<RunningPresentation> = use_signal(move || initial_rp);

    // A viewer of a shared presentation may make it fill the screen, and
    // nothing else: no black screen, no quitting, no video controls. See
    // [`WatchOnly`].
    let watch_only = use_hook(watches_only);

    // When this window/component is destroyed (e.g. user closes the window),
    // clear the shared running presentations so the presenter console also closes.
    // Use try_write() instead of write() to avoid a panic when the owning scope
    // (the main window's App component) has already been dropped before this
    // use_drop callback fires — which can happen on Windows when a drag-drop
    // event triggers an unexpected teardown sequence.
    //
    // Not on the desktop. There a window is a component in the one shared
    // `VirtualDom` (see [`crate::components::window_host`]), and it is dropped
    // not only when the window is closed but also when a new service replaces
    // it — by which time `add_presentation` has already put the *new*
    // presentation into this signal, and clearing it here took that one down
    // with the old window. The desktop clears it in the window's `onclose`
    // instead, which only a real close reaches.
    //
    // Nor for a viewer of a shared presentation. The presentation is the
    // presenting computer's to end, and the session page draws this one anew
    // whenever a picture arrives late — dropping the old one cleared the
    // presentation, and the viewer was left waiting for it to begin until the
    // next slide change brought it back. The session page clears it when it
    // is itself left, or the session ends.
    #[cfg(not(feature = "desktop"))]
    use_drop(move || {
        if watch_only {
            return;
        }
        if let Ok(mut guard) = running_presentations.try_write() {
            guard.clear();
        }
    });

    // Deferred: for synced new-tab presentations, push the localStorage data
    // into the shared signal after rendering (not during) so other subscribers
    // (e.g. the shared→local effect) can see it.
    #[cfg(target_arch = "wasm32")]
    use_effect(move || {
        if is_synced_tab && running_presentations.peek().is_empty() {
            running_presentations
                .write()
                .push(running_presentation.peek().clone());
        }
    });

    // ── Desktop: polling-based bidirectional sync ──────────────────────────
    //
    // On desktop, each window runs a separate VirtualDom instance. Dioxus
    // reactive primitives (use_effect, Signal subscriptions) only fire within
    // a single VirtualDom, so they CANNOT propagate changes across windows.
    //
    // A previous approach used reactive use_effect hooks alongside a polling
    // loop, but this caused race conditions: when the other window updated the
    // shared signal, the reactive local→shared effect would re-fire, read the
    // stale local value, and overwrite the shared signal — reverting the slide
    // change. The fix is to use a SINGLE polling loop as the sole sync
    // mechanism on desktop, with no reactive effects involved.
    //
    // The loop runs every 50ms and tracks both sides independently:
    //
    //   last_seen_shared  — snapshot of the shared signal from the previous tick.
    //                       When this differs from the current shared value, the
    //                       OTHER window must have pushed an update → pull it
    //                       into the local signal.
    //
    //   last_seen_local   — snapshot of the local signal from the previous tick.
    //                       When this differs from the current local value, THIS
    //                       window's user action caused a change → push it to
    //                       the shared signal.
    //
    // The shared-changed branch is checked FIRST (higher priority), so incoming
    // slide changes from the presenter console are never overwritten by a stale
    // local push.
    //
    // All comparisons use `eq_ignoring_scroll` to exclude the
    // `markdown_scroll_position` field, which is synced independently by
    // `MarkdownSlideComponent`. This prevents scroll position updates from
    // triggering full component re-renders or interfering with slide navigation.
    //
    // The loop also monitors whether the shared signal was cleared (presentation
    // ended) and closes the window in that case.
    #[cfg(feature = "desktop")]
    use_future(move || async move {
        let mut last_seen_shared = running_presentations
            .peek()
            .first()
            .cloned()
            .unwrap_or_else(|| running_presentation.peek().clone());
        let mut last_seen_local = running_presentation.peek().clone();

        loop {
            let _ = document::eval("await new Promise(r => setTimeout(r, 50))").await;

            // Presentation ended (signal cleared by use_drop) → close window
            if running_presentations.peek().is_empty() {
                dioxus::desktop::window().close();
                return;
            }

            let current_shared = running_presentations.peek().first().cloned();
            let current_local = running_presentation.peek().clone();

            if let Some(ref shared_rp) = current_shared {
                // Shared signal changed (other window pushed an update) → pull into local
                if !shared_rp.eq_ignoring_scroll(&last_seen_shared) {
                    last_seen_shared = shared_rp.clone();
                    if !shared_rp.eq_ignoring_scroll(&current_local) {
                        last_seen_local = shared_rp.clone();
                        running_presentation.set(shared_rp.clone());
                    }
                }
                // Local signal changed (this window's user action) → push to shared
                else if !current_local.eq_ignoring_scroll(&last_seen_local) {
                    last_seen_local = current_local.clone();
                    if !current_local.eq_ignoring_scroll(shared_rp) {
                        // Merge local non-scroll changes with the current shared scroll position
                        let mut merged = current_local.clone();
                        merged.markdown_scroll_position = shared_rp.markdown_scroll_position;
                        last_seen_shared = merged.clone();
                        if let Some(first) = running_presentations.write().first_mut() {
                            *first = merged;
                        }
                    }
                }
            }
        }
    });

    // ── Web: reactive bidirectional sync ─────────────────────────────────
    //
    // On the web there is only a single VirtualDom, so reactive use_effect
    // hooks work correctly and no polling is needed.

    // shared→local: propagate changes from the shared signal (e.g. from the
    // synced presenter console tab) into the local signal. Also navigates
    // back to selection if the presentation was ended.
    #[cfg(not(feature = "desktop"))]
    use_effect(move || {
        let current = running_presentations.read();
        if current.is_empty() {
            // Drop the read guard BEFORE navigating — on web (single VirtualDom),
            // nav.replace() triggers a synchronous re-render/diff that would
            // attempt to borrow the same RefCell, causing a "RefCell already
            // borrowed" panic.
            drop(current);
            if is_routed {
                nav.replace(crate::Route::Selection {});
            }
            return;
        }
        if let Some(rp) = current.first()
            && !rp.eq_ignoring_scroll(&running_presentation.peek())
        {
            let rp = rp.clone();
            drop(current);
            running_presentation.set(rp);
        }
    });

    // local→shared: push local changes (e.g. user clicked next slide) back
    // to the shared signal. Uses .peek() for the shared read to avoid
    // subscribing to it (only local changes should trigger this effect).
    #[cfg(not(feature = "desktop"))]
    use_effect(move || {
        let local = running_presentation.read().clone();
        let shared = running_presentations.peek();
        if let Some(first) = shared.first()
            && !first.eq_ignoring_scroll(&local)
        {
            drop(shared);
            if let Some(first) = running_presentations.write().first_mut() {
                // Merge local changes into the shared state, but preserve the
                // shared markdown_scroll_position to avoid overwriting a newer
                // scroll value with a stale local one.
                let mut merged = local;
                merged.markdown_scroll_position = first.markdown_scroll_position;
                *first = merged;
            }
        }
    });

    // On web synced tab: write position changes to localStorage for the presenter console
    #[cfg(target_arch = "wasm32")]
    use_effect(move || {
        if is_synced_tab {
            web_storage::write(SYNC_KEY_POSITION, &*running_presentation.read());
        }
    });

    // On web synced tab: poll for position changes from the presenter console
    #[cfg(target_arch = "wasm32")]
    {
        let mut last_sync_json = use_signal(String::new);
        use_future(move || async move {
            // If this is not a synced tab, do nothing.
            if !is_synced_tab {
                return;
            }
            loop {
                // Wait ~150ms between polls
                let _ = document::eval("await new Promise(r => setTimeout(r, 150))").await;

                // Check if the presentation was quit by the presenter console
                if web_storage::flag(SYNC_KEY_QUIT) {
                    running_presentations.write().clear();
                    // Close this tab
                    let _ = document::eval("window.close()").await;
                    return;
                }

                // Read position updates from the presenter console
                if let Some(json) = web_storage::text(SYNC_KEY_POSITION_FROM_CONSOLE)
                    && !json.is_empty()
                    && json != *last_sync_json.peek()
                {
                    last_sync_json.set(json.clone());
                    if let Ok(rp) = serde_json::from_str::<RunningPresentation>(&json)
                        && *running_presentation.peek() != rp
                    {
                        // Load any new VFS files (e.g. PDFs) that the
                        // update_presentation call stored in localStorage
                        restore_synced_files();
                        running_presentation.set(rp);
                    }
                }
            }
        });
    }

    // The monitor design this window draws, if it draws one.
    //
    // A window is told which view it is showing when it is opened — see
    // `ShownView` in `selection_components` — and reads the design out of the
    // settings as they now stand, so that editing the design during a service
    // reaches the screen showing it.
    //
    // A window with no `ShownView` is not one of the view list's: the routed
    // presentation page, the web build's synced tab, a preview. Those are
    // audience views and always were.
    // Asked for rather than demanded. `use_settings` is a `use_context` that
    // *panics* when nothing provided one, and this page is drawn in places
    // that may not have: a window opened on the desktop is a `VirtualDom` of
    // its own and inherits no context. That is exactly what happened —
    // "Encountered panic: Any { .. }" the moment a presentation started.
    //
    // The window is given the settings now (see `open_view_window`), so this
    // ordinarily finds them. It stays an `Option` because a page that cannot
    // read the settings should draw the presentation the way it always did,
    // not bring down the window in front of a congregation.
    let settings_for_view = use_hook(crate::logic::settings::try_settings);
    let shown_monitor_design: Memo<Option<crate::logic::settings::MonitorDesign>> =
        use_memo(move || {
            let shown =
                try_consume_context::<crate::components::selection_components::ShownView>()?;
            let settings = settings_for_view?;
            let settings = settings.read();
            let index = settings.views.iter().position(|view| view.id == shown.0)?;
            settings.monitor_design_of_view(index)
        });

    // Context menu state
    let mut show_context_menu = use_signal(|| false);
    let mut context_menu_x = use_signal(|| 0.0f64);
    let mut context_menu_y = use_signal(|| 0.0f64);

    let mut quit_presentation = move || {
        // Clean up sync state on web
        #[cfg(target_arch = "wasm32")]
        {
            // Signal quit to any synced tabs, then clear the rest so that
            // nothing stale is read back.
            web_storage::write_text(SYNC_KEY_QUIT, "true");
            web_storage::remove_all(&[
                SYNC_KEY_ACTIVE,
                SYNC_KEY_PRESENTATION,
                SYNC_KEY_POSITION,
                SYNC_KEY_POSITION_FROM_CONSOLE,
                SYNC_KEY_FILES,
            ]);
        }
        running_presentations.write().clear();
        #[cfg(feature = "desktop")]
        dioxus::desktop::window().close();
        #[cfg(not(feature = "desktop"))]
        {
            if is_synced_tab {
                // Close this tab (best effort, may be blocked by browser)
                let _ = document::eval("window.close()");
            } else if is_routed {
                nav.replace(crate::Route::Selection {});
            }
        }
    };

    rsx! {
        document::Link { rel: "stylesheet", href: MAIN_CSS }
        BundledFontFaces {}
        // Serves this window's video files. An asset handler belongs to a web
        // view, and the presentation window is a window of its own with a web
        // view of its own — registering one in the main window does nothing
        // for it. That is why the video played in the presenter console, which
        // lives in the main window, and showed nothing here.
        crate::components::video_host::VideoAssetHost {}
        document::Link { rel: "stylesheet", href: PRESENTATION_CSS }
        // The PDF viewer, loaded once per window. Registered *here*, at the
        // root, for the reason written above about the stylesheets: a
        // registration made by a scope that is dropped before its effect runs
        // is lost, and Dioxus never inserts the same src twice — so a script
        // asked for from inside a slide or a thumbnail may never arrive at
        // all. That is what left the presenter console's overview blank.
        document::Script { src: crate::logic::pdf::PDF_VIEWER_JS }
        document::Title { {t!("presentation.title").to_string()} }
        // This div is needed for fullscreen mode
        div {
            tabindex: 0,
            style: PRESENTATION_WINDOW_STYLE,
            onclick: move |_| {
                // Close context menu on any click
                show_context_menu.set(false);
            },
            oncontextmenu: move |event: Event<MouseData>| {
                event.prevent_default();
                if watch_only {
                    return;
                }
                let coords = event.page_coordinates();
                context_menu_x.set(coords.x);
                context_menu_y.set(coords.y);
                show_context_menu.set(true);
            },
            onkeydown: move |event: Event<KeyboardData>| {
                // Close context menu on any key press
                show_context_menu.set(false);
                match event.key() {
                    Key::Named(NamedKey::F5) | Key::Named(NamedKey::F11) => {
                        #[cfg(feature = "desktop")]
                        {
                            let desktop = dioxus::desktop::window();
                            let is_fullscreen = desktop.fullscreen().is_some();
                            desktop.set_fullscreen(!is_fullscreen);
                        }
                        #[cfg(not(feature = "desktop"))]
                        {
                            use_future(move || async move {
                                let _ = document::eval(
                                        "
                                                                            if (document.fullscreenElement) {
                                                                                document.exitFullscreen();
                                                                            } else {
                                                                                document.documentElement.requestFullscreen();
                                                                            }
                                                                        ",
                                    )
                                    .await;
                            });
                        }
                    }
                    Key::Named(NamedKey::Escape) if !watch_only => {
                        quit_presentation();
                    }
                    Key::Character(ref c) if !watch_only && (c == "b" || c == "B" || c == ".") => {
                        running_presentation.write().toggle_black_screen();
                    }
                    _ => {}
                }
            },
            // What this window draws depends on the design the view it is
            // showing was given: an audience design is the projection Cantara
            // has always drawn, a monitor design is the other reading of the
            // same presentation. See `docs/specs/0003-add-monitor-view.md`.
            if let Some(monitor_design) = shown_monitor_design() {
                crate::components::monitor_view::MonitorViewComponent {
                    running_presentation,
                    monitor_design: monitor_design.clone(),
                    // The monitor's own design, handed back as a
                    // `PresentationDesign` because that is what the slide
                    // renderer takes. Without this a slide drawn on a stage
                    // monitor would come out in Cantara's default colours
                    // rather than the ones the design was set up with.
                    slide_design: crate::logic::settings::PresentationDesign {
                        name: String::new(),
                        description: String::new(),
                        presentation_design_settings:
                            crate::logic::settings::PresentationDesignSettings::Monitor(
                                monitor_design,
                            ),
                    },
                }
            } else {
                PresentationRendererComponent { running_presentation }
            }

            // Where a video is operated from when there is no console to
            // operate it in. A video nobody can pause is not something to put
            // in front of a congregation — and the console, where these
            // normally live, may simply not be open.
            //
            // The bar floats over the projection and fades out of the way; see
            // `.presentation-video-controls` in `assets/presentation.css`.
            if !watch_only && !crate::logic::video::owns_audio(crate::logic::video::AudioOwner::Console) {
                div { class: "presentation-video-controls",
                    crate::components::presenter_console_components::VideoControls {
                        running_presentation,
                    }
                }
            }

            // Context menu overlay
            if *show_context_menu.read() {
                div {
                    class: "presentation-context-menu",
                    style: "left: {context_menu_x}px; top: {context_menu_y}px;",
                    div {
                        class: "presentation-context-menu-item",
                        onclick: move |_| {
                            show_context_menu.set(false);
                            quit_presentation();
                        },
                        {t!("presenter.quit").to_string()}
                    }
                }
            }
        }
    }
}

/// What a rendering of a presentation is *for*.
///
/// Three things follow from it, and they do not line up with any single yes or
/// no — which is why this is a role and not a flag. It was one, called
/// `fire_timer`, and by the time it also decided which view publishes its
/// layout size and which hides its scrollbar, the name had stopped describing
/// what it did.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PresentationRole {
    /// The window the audience is looking at. Exactly one of these exists
    /// while a presentation is running.
    ///
    /// It drives the auto-advance timer, so a slide is not advanced once per
    /// window showing it; it measures and publishes the size it is laid out
    /// at, which is what everything showing the same slide beside it lays
    /// itself out at; and it hides its scrollbar, because the audience should
    /// not be looking at one.
    #[default]
    Audience,
    /// A view that follows the presentation without being it: the presenter
    /// console's preview, the design selector. It advances when the
    /// presentation does and never of its own accord.
    Follower,
    /// A preview that runs by itself — the options panel's example of a slide
    /// timer, which has to advance in order to show what was configured. It
    /// fires the timer as the audience view does but is not one: it keeps its
    /// scrollbar, and the size it happens to be laid out at is nobody else's
    /// business.
    SelfRunning,
}

impl PresentationRole {
    /// Whether this is the window the audience is looking at.
    pub fn is_audience_view(self) -> bool {
        matches!(self, PresentationRole::Audience)
    }

    /// Whether this view advances the slides by itself when a timer is set.
    pub fn fires_timer(self) -> bool {
        matches!(
            self,
            PresentationRole::Audience | PresentationRole::SelfRunning
        )
    }
}

/// Provided above a presentation page that only watches: a viewer of a
/// presentation shared through a server, on a link that does not control it.
///
/// Such a page follows what the presenting computer says, and nothing else
/// moves it. A click, a key or a slide timer of its own used to advance the
/// viewer's copy — the server was never told, so the viewer was simply on
/// another slide than the room until the next change came in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct WatchOnly;

/// Whether the presentation drawn here only watches. See [`WatchOnly`].
fn watches_only() -> bool {
    try_consume_context::<WatchOnly>().is_some()
}

/// The actual presentation rendering component which can be used to render presentations accordingly
/// It takes a signal and rewrites to it when the presentation position changes
/// What a presentation surface shows when there is nothing to present.
///
/// One component for the page and the renderer alike, so that the message is
/// written and translated once.
#[component]
fn NoPresentationData() -> Element {
    rsx! {
        div { style: "all: initial; margin:0; width:100%; height:100%; background-color: black; color: white; display: flex; align-items: center; justify-content: center;",
            p { {t!("presentation.no_data").to_string()} }
        }
    }
}

#[cfg(test)]
mod role_tests {
    use super::*;

    /// Exactly one view is the screen the audience is looking at, and it is
    /// the one a caller gets without asking — the presentation window renders
    /// the component without naming a role.
    #[test]
    fn the_audience_view_is_the_one_nobody_has_to_ask_for() {
        assert_eq!(PresentationRole::default(), PresentationRole::Audience);
        assert!(PresentationRole::default().is_audience_view());
        assert!(!PresentationRole::Follower.is_audience_view());
        assert!(!PresentationRole::SelfRunning.is_audience_view());
    }

    /// A slide must not be advanced once per window showing it, so only the
    /// audience's screen and a preview that runs on its own fire the timer.
    #[test]
    fn only_a_view_that_runs_by_itself_advances_the_slides() {
        assert!(PresentationRole::Audience.fires_timer());
        assert!(PresentationRole::SelfRunning.fires_timer());
        assert!(!PresentationRole::Follower.fires_timer());
    }

    /// The reason this is a role rather than a flag: firing the timer and
    /// being the audience's screen are not the same question. The options
    /// panel's example of a slide timer has to advance to show what was
    /// configured, and would have hidden its scrollbar and published its
    /// layout size had the two been one boolean.
    #[test]
    fn running_by_itself_does_not_make_a_preview_the_audience_view() {
        assert!(PresentationRole::SelfRunning.fires_timer());
        assert!(!PresentationRole::SelfRunning.is_audience_view());
    }
}
