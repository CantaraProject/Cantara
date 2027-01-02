//! This module provides functionality for rendering the slides in HTML for the presentation

use crate::components::context_menu::{
    ContextMenu, ContextMenuItem, ContextMenuSeparator, MenuPoint,
};
use crate::logic::contexts::use_shared_presentations;
use cantara_songlib::slides::*;
use dioxus::prelude::*;
use regex::Regex;
use rust_i18n::t;
use std::path::PathBuf;
use std::sync::LazyLock;
use uuid::Uuid;

use crate::logic::css::{CssHandler, CssValue, PlaceItems, TYPE_SCALE};
use crate::logic::language::SlideLanguages;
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
            ContentBox, FontRepresentation, NotationSettings, PresentationDesign,
            PresentationDesignSettings, PresentationDesignTemplate, SlideTransition,
        },
        states::RunningPresentation,
    },
};

mod bible;
mod kept_in_step;
mod markdown;
mod notation;
mod office;
mod picture;
mod renderer;
mod slide_timer;
mod text;
mod video;

pub(crate) use kept_in_step::use_kept_in_step;
#[cfg(target_arch = "wasm32")]
pub(crate) use kept_in_step::{newest_synced_state, use_kept_in_step_across_tabs};
pub use markdown::*;
pub use notation::*;
pub(crate) use office::OfficeScrollView;
pub use picture::*;
pub use renderer::*;
use slide_timer::use_slide_timer;
pub(crate) use slide_timer::use_timer_without_a_screen;
pub use text::*;
pub use video::*;

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// The addresses [`fetch_synced_files`] has been to. An address leads to
    /// the same content for as long as it leads anywhere.
    static FETCHED: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::default();
}

/// Puts the files a synced presentation needs into this tab's virtual file
/// system, unless they are there.
///
/// The presentation tab has no disk to read from: whatever it is to show is
/// fetched from the tab it was started in, which has left the addresses in
/// local storage. See
/// [`hand_files_to_presentation_tab`](crate::logic::presentation::hand_files_to_presentation_tab).
#[cfg(target_arch = "wasm32")]
async fn fetch_synced_files() {
    use crate::logic::settings::RepositoryType;
    use std::collections::HashMap;

    let files: HashMap<String, String> = web_storage::read(SYNC_KEY_FILES).unwrap_or_default();
    for (path, address) in files {
        if cantara_api::is_video(&path) {
            crate::logic::server::register_media_url(&path, address);
            continue;
        }
        if FETCHED.with(|fetched| fetched.borrow().contains(&address)) {
            continue;
        }
        match fetch_address(&address).await {
            Ok(bytes) => {
                crate::logic::images::forget(&path);
                RepositoryType::store_web_file(&path, bytes);
                FETCHED.with(|fetched| fetched.borrow_mut().insert(address));
            }
            Err(error) => log::warn!("{path} did not reach the presentation: {error:?}"),
        }
    }
}

#[cfg(target_arch = "wasm32")]
async fn fetch_address(address: &str) -> Result<Vec<u8>, wasm_bindgen::JsValue> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window().ok_or("there is no window")?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_str(address))
        .await?
        .unchecked_into();
    let content = JsFuture::from(response.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&content).to_vec())
}

/// The stylesheet and the scripts of the presentation.
///
/// Public because [`App`](crate::App) registers them itself — see the comment
/// there for why a route may not be the one to do that. The components below
/// still register them as well, for the separate windows the desktop opens:
/// each of those runs its own `VirtualDom`, in which `App` does not exist.
pub const PRESENTATION_CSS: Asset = asset!("/assets/presentation.css");
pub const PRESENTATION_JS: Asset = asset!(
    "/assets/presentation_positioning.js",
    // Only dx's web build brings the esbuild that makes it smaller.
    AssetOptions::js().with_minify(cfg!(target_arch = "wasm32"))
);
/// Shortens the spoiler of a slide that is too tall for its stage. Registered
/// before [`MORPH_JS`], which measures where the lines of a new slide are and
/// has to find them where they will stay.
pub const SLIDE_FIT_JS: Asset = asset!(
    "/assets/slide_fit.js",
    // Only dx's web build brings the esbuild that makes it smaller.
    AssetOptions::js().with_minify(cfg!(target_arch = "wasm32"))
);
/// Installs the observer behind [`SlideTransition::Morph`].
pub const MORPH_JS: Asset = asset!(
    "/assets/morph_transition.js",
    // Only dx's web build brings the esbuild that makes it smaller.
    AssetOptions::js().with_minify(cfg!(target_arch = "wasm32"))
);

/// The `%%staffsep` value at which abcjs engraves exactly as it does without
/// the directive at all.
///
/// Measured, not documented: rendering the same tune with and without the
/// directive gives an identical height at 46, and 2 units either side shift it
/// by about 3px. The design's staff line height is a multiple of this, so 1.0
/// leaves the engraving untouched.
const ABCJS_NEUTRAL_STAFF_SEPARATION: f64 = 46.0;
const ABC_RENDER_JS: &str = include_str!("../../../assets/abc_render_inline.js");
/// How a tune is drawn, for the program's own pages and the stream's alike.
pub(crate) const ENGRAVE_JS: &str = concat!(
    include_str!("../../../assets/jianpu.js"),
    include_str!("../../../assets/engrave.js")
);
/// Where a script expects [`ENGRAVE_JS`].
pub(crate) const ENGRAVE_MARKER: &str = "/*CANTARA_ENGRAVE*/";
/// abcjs is bundled from `node_modules` so that notation renders without a
/// network connection — a presentation in a church hall often has none.
///
/// Already minified, and minifying it again risks breaking the UMD wrapper that
/// publishes `window.ABCJS` — the way it broke PptxGenJS.
const ABCJS_LIB: Asset = asset!(
    "/node_modules/abcjs/dist/abcjs-basic-min.js",
    AssetOptions::js().with_minify(false)
);

/// The presentation page as the entry point for the presentation window.
/// Works as a standalone desktop window, an in-app routed page, or a synced
/// new-tab presentation on the web target.
///
/// A synced tab draws nothing before it has the files it was handed.
#[component]
pub fn PresentationPage() -> Element {
    #[cfg(target_arch = "wasm32")]
    {
        let shared = use_shared_presentations();
        let mut ready = use_signal(|| !shared.peek().is_empty());
        use_future(move || async move {
            if !*ready.peek() {
                fetch_synced_files().await;
                ready.set(true);
            }
        });
        if !ready() {
            return rsx! {};
        }
    }
    rsx! { PresentationView {} }
}

#[component]
fn PresentationView() -> Element {
    let mut running_presentations: Signal<Vec<RunningPresentation>> = use_shared_presentations();

    // On web, check if this is a synced new-tab presentation (opened by the presenter console).
    // In that case the running_presentations signal will be empty, and we load data from
    // localStorage. The data is stored in a local variable first; it is pushed into the
    // shared signal via use_effect (after rendering completes) to avoid writing to a signal
    // during the render phase, which causes "RefCell already borrowed" panics on web.
    #[cfg(target_arch = "wasm32")]
    let synced_rp: Option<RunningPresentation> = {
        if running_presentations.peek().is_empty() {
            // A tab that was reloaded carries on where the presentation is.
            newest_synced_state()
                .map(|state| state.presentation)
                .or_else(|| web_storage::read(SYNC_KEY_PRESENTATION))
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

    // Kept in step with the shared presentation. When it has ended, the
    // window closes, or the page goes back to the selection.
    use_kept_in_step(running_presentations, running_presentation, move || {
        // A viewer of a shared presentation is drawn inside the main window,
        // and the session page around it says the presentation has ended —
        // closing "this" window would close Cantara.
        #[cfg(feature = "desktop")]
        if !watch_only {
            dioxus::desktop::window().close();
        }
        #[cfg(not(feature = "desktop"))]
        if is_routed {
            nav.replace(crate::Route::Selection {});
        }
    });

    #[cfg(target_arch = "wasm32")]
    use_kept_in_step_across_tabs(
        crate::logic::sync::Side::Presentation,
        running_presentations,
        running_presentation,
    );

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
            // A viewer has the settings of its own device, not those of the
            // presenting one. The design came with the presentation.
            if watch_only {
                return running_presentation
                    .read()
                    .get_current_presentation_design()
                    .presentation_design_settings
                    .monitor()
                    .cloned();
            }
            let shown =
                try_consume_context::<crate::components::selection_components::ShownView>()?;
            let settings = settings_for_view?;
            let settings = settings.read();
            let index = settings.views.iter().position(|view| view.id == shown.0)?;
            settings.monitor_design_of_view(index)
        });

    // A monitor view need not draw the slide at all, so the renderer cannot be
    // left to move it on there. It may well be the only window that is open.
    use_slide_timer(running_presentation, move || {
        !watch_only && shown_monitor_design.read().is_some()
    });

    // Context menu state
    let mut context_menu: Signal<Option<MenuPoint>> = use_signal(|| None);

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
        document::Script { src: crate::logic::office::viewer::OFFICE_VIEWER_JS }
        document::Title { {t!("presentation.title").to_string()} }
        // This div is needed for fullscreen mode
        div {
            tabindex: 0,
            style: PRESENTATION_WINDOW_STYLE,
            // A monitor view has nothing in it that takes the keys. In a
            // projection it is the slide, which has asked for them itself.
            onmounted: move |event: Event<MountedData>| async move {
                if shown_monitor_design.peek().is_some() {
                    let _ = event.set_focus(true).await;
                }
            },
            oncontextmenu: move |event: Event<MouseData>| {
                event.prevent_default();
                if watch_only {
                    return;
                }
                context_menu.set(Some(MenuPoint::of(&event.data())));
            },
            onkeydown: move |event: Event<KeyboardData>| {
                match event.key() {
                    Key::Named(NamedKey::F5 | NamedKey::F11) => toggle_fullscreen(),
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
                        unknown: Default::default(),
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

            if let Some(at) = context_menu() {
                PresentationMenu {
                    at,
                    running_presentation,
                    onclose: move |()| context_menu.set(None),
                    onquit: move |()| quit_presentation(),
                }
            }
        }
    }
}

/// Makes the presentation fill the screen, or gives it back its window.
fn toggle_fullscreen() {
    #[cfg(feature = "desktop")]
    crate::logic::whole_screen::toggle(&dioxus::desktop::window());
    // Sent at once and not from a task: a browser only allows it as the
    // direct answer to a click or a key.
    #[cfg(not(feature = "desktop"))]
    let _ = document::eval(
        "if (document.fullscreenElement) {
             document.exitFullscreen();
         } else {
             document.documentElement.requestFullscreen();
         }",
    );
}

/// What a right-click in the presentation offers.
#[component]
fn PresentationMenu(
    at: MenuPoint,
    running_presentation: Signal<RunningPresentation>,
    onclose: Callback<()>,
    onquit: Callback<()>,
) -> Element {
    let running = running_presentation.read();

    rsx! {
        ContextMenu { at, onclose,
            ContextMenuItem {
                label: t!("presenter.previous_slide").to_string(),
                disabled: !running.has_previous_slide(),
                onselect: move |()| running_presentation.write().previous_slide(),
            }
            ContextMenuItem {
                label: t!("presenter.next_slide").to_string(),
                disabled: !running.has_next_slide(),
                onselect: move |()| running_presentation.write().next_slide(),
            }
            ContextMenuSeparator {}
            ContextMenuItem {
                label: t!("presenter.first_slide_of_chapter").to_string(),
                disabled: running.is_first_slide_in_chapter(),
                onselect: move |()| running_presentation.write().restart_current_chapter(),
            }
            ContextMenuItem {
                label: t!("presenter.last_slide_of_chapter").to_string(),
                disabled: running.is_last_slide_in_chapter(),
                onselect: move |()| running_presentation.write().last_slide_of_chapter(),
            }
            ContextMenuItem {
                label: t!("presenter.previous_chapter").to_string(),
                disabled: !running.has_previous_chapter(),
                onselect: move |()| running_presentation.write().previous_chapter(),
            }
            ContextMenuItem {
                label: t!("presenter.next_chapter").to_string(),
                disabled: !running.has_next_chapter(),
                onselect: move |()| running_presentation.write().next_chapter(),
            }
            ContextMenuSeparator {}
            ContextMenuItem {
                label: t!("presenter.first_slide").to_string(),
                disabled: !running.has_previous_slide(),
                onselect: move |()| running_presentation.write().first_slide(),
            }
            ContextMenuItem {
                label: t!("presenter.last_slide").to_string(),
                disabled: !running.has_next_slide(),
                onselect: move |()| running_presentation.write().last_slide(),
            }
            ContextMenuSeparator {}
            ContextMenuItem {
                label: t!("presenter.black_screen").to_string(),
                checked: running.is_black_screen,
                onselect: move |()| running_presentation.write().toggle_black_screen(),
            }
            // A web view on a phone has the whole screen already.
            if cfg!(any(feature = "desktop", target_arch = "wasm32")) {
                ContextMenuItem {
                    label: t!("presenter.toggle_fullscreen").to_string(),
                    onselect: move |()| toggle_fullscreen(),
                }
            }
            OpenConsoleItem {}
            ContextMenuSeparator {}
            ContextMenuItem {
                label: t!("presenter.quit_presentation").to_string(),
                onselect: onquit,
            }
        }
    }
}

/// Offers the presenter console while none is open.
///
/// On the desktop only: elsewhere the console and the presentation are pages
/// that take each other's place, and leaving the presentation ends it.
#[component]
fn OpenConsoleItem() -> Element {
    #[cfg(feature = "desktop")]
    {
        let settings = use_hook(crate::logic::settings::try_settings);
        // An open console has the sound, whichever window it is in.
        let is_open = crate::logic::video::owns_audio(crate::logic::video::AudioOwner::Console);
        if let Some(settings) = settings.filter(|_| !is_open) {
            return rsx! {
                ContextMenuItem {
                    label: t!("presenter.open_console").to_string(),
                    onselect: move |()| {
                        crate::components::selection_components::reopen_console(&settings.peek());
                    },
                }
            };
        }
    }
    rsx! {}
}

/// Where a key leads in a presentation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlideStep {
    Next,
    Previous,
}

impl SlideStep {
    /// The same keys wherever a presentation is led from. An effect on a slide
    /// is a step like any other, so all of them play it first.
    pub fn of(key: &Key) -> Option<SlideStep> {
        match key {
            Key::Named(
                NamedKey::ArrowRight | NamedKey::ArrowDown | NamedKey::PageDown | NamedKey::Enter,
            ) => Some(SlideStep::Next),
            Key::Character(character) if character == " " => Some(SlideStep::Next),
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp | NamedKey::PageUp) => {
                Some(SlideStep::Previous)
            }
            _ => None,
        }
    }

    /// Goes there.
    pub fn take_in(self, running_presentation: &mut RunningPresentation) {
        match self {
            SlideStep::Next => running_presentation.next_slide(),
            SlideStep::Previous => running_presentation.previous_slide(),
        }
    }
}

/// What a rendering of a presentation is *for*.
///
/// Two things follow from it, and they do not line up with any single yes or
/// no — which is why this is a role and not a flag. It was one, called
/// `fire_timer`, and by the time it also decided which view publishes its
/// layout size, the name had stopped describing what it did.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PresentationRole {
    /// The window the audience is looking at. Exactly one of these exists
    /// while a presentation is running.
    ///
    /// It drives the auto-advance timer, so a slide is not advanced once per
    /// window showing it; it measures and publishes the size it is laid out
    /// at, which is what everything showing the same slide beside it lays
    /// itself out at.
    #[default]
    Audience,
    /// A view that follows the presentation without being it: the presenter
    /// console's preview, the design selector. It advances when the
    /// presentation does and never of its own accord.
    Follower,
    /// A preview that runs by itself — the options panel's example of a slide
    /// timer, which has to advance in order to show what was configured. It
    /// fires the timer as the audience view does but is not one: the size it
    /// happens to be laid out at is nobody else's business.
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
    /// configured, and would have published its layout size had the two been one boolean.
    #[test]
    fn running_by_itself_does_not_make_a_preview_the_audience_view() {
        assert!(PresentationRole::SelfRunning.fires_timer());
        assert!(!PresentationRole::SelfRunning.is_audience_view());
    }
}
