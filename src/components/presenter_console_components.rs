//! This module contains the components for the Presenter Console window.
//! The presenter console shows the current slide text, a live preview, and navigation controls.

use crate::MAIN_CSS;
use crate::components::chord_lines::ChordLines;
use crate::components::icons::{
    FaChevronLeft, FaChevronRight, FaCopy, FaEyeSlash, FaPenToSquare, FaXmark, Icon,
};
use crate::components::sharing_components::address_of_view;
use crate::logic::chord_text::{chapter_has_chords, slides_with_chords, without_chords};
use crate::logic::console_host::ConsoleHost;
use crate::logic::contexts::use_shared_presentations;
use crate::logic::jianpu::{marked, octave_of};
use crate::logic::language::SlideLanguages;
use crate::logic::presentation::{get_markdown_html, get_picture_path, html_to_plain_text};
use crate::logic::settings::{
    PresentationDesign, PresenterConsoleView, try_settings, use_settings,
};
use crate::logic::song_notation::staff_of_part;
use crate::logic::states::{
    Division, RunningPresentation, SlideChapter, VideoCommand, VideoPlayback,
};
#[cfg(target_arch = "wasm32")]
use crate::logic::sync::{
    SYNC_KEY_ACTIVE, SYNC_KEY_POSITION, SYNC_KEY_POSITION_FROM_CONSOLE, SYNC_KEY_PRESENTATION,
    SYNC_KEY_QUIT,
};
#[cfg(target_arch = "wasm32")]
use crate::logic::web_storage;
use cantara_songlib::slides::{Slide, SlideContent, SlideRow};
use dioxus::prelude::*;
use rust_i18n::t;

use super::detail_components::Staff;
use super::jump_sidebar::{JumpSidebar, JumpTarget};
use super::presentation_components::{
    PresentationRendererComponent, PresentationRole, SlideStep, StaticSlideRendererComponent,
};
use super::selection_components::keep_key_press;
use super::shared_components::SlideCountdown;
use super::splitter::{self, Splitter};
use super::swipe::SwipeArea;

/// The stylesheet of the presenter console.
///
/// Public for the same reason as [`PRESENTATION_CSS`](super::presentation_components::PRESENTATION_CSS):
/// [`App`](crate::App) registers it, and the registration below is what the
/// separate console window on the desktop needs.
pub const PRESENTER_CONSOLE_CSS: Asset = asset!("/assets/presenter_console.css");

/// Leaves the console, in the way its host is left.
///
/// Three hosts, three answers, and getting them the wrong way round is how a
/// remote browser would close a window on somebody else's desk.
fn leave(host: ConsoleHost, nav: Option<&dioxus::router::Navigator>) {
    match host {
        ConsoleHost::MainWindow => {
            if let Some(nav) = nav {
                nav.replace(crate::Route::Selection {});
            }
        }
        #[cfg(feature = "desktop")]
        ConsoleHost::SeparateWindow => dioxus::desktop::window().close(),
        #[cfg(not(feature = "desktop"))]
        ConsoleHost::SeparateWindow => {}
        // Nothing to close and nowhere to go: the page says the presentation
        // has ended and waits for the next one.
        ConsoleHost::Remote => {}
        // The window says so itself, and waits likewise.
        ConsoleHost::RemoteWindow => {}
    }
}

/// Applies a change the console makes to its own settings, and writes it out
/// where that is this machine's business.
///
/// A remote console is someone else, on someone else's screen. Their choice of
/// the grid view and the size of their thumbnails holds for as long as their
/// page is open and is then forgotten — it is not a change to how Cantara
/// opens next Sunday on the machine at the front. See
/// [`ConsoleHost::persists_settings`].
fn remember(
    host: ConsoleHost,
    settings: &mut Signal<crate::logic::settings::Settings>,
    change: impl FnOnce(&mut crate::logic::settings::Settings),
) {
    change(&mut settings.write());
    if host.persists_settings() {
        settings.read().save();
    }
}

/// The entry point for the presenter console window.
/// Works both as a routed page in the main window and as a standalone window
/// (via `with_root_context`).
///
/// Everything the console *does* is in [`PresenterConsoleRunning`]; what is
/// left here is the one question that has to be asked before any of it: is
/// there a presentation at all. It is asked in its own component so that the
/// answer may change while the page is open — the console's hooks are the
/// child's, and a child that is left out of a rendering is dropped with them.
#[component]
pub fn PresenterConsolePage() -> Element {
    let running_presentations: Signal<Vec<RunningPresentation>> = use_shared_presentations();

    // Where this console is being shown: a page in the main window, a window
    // of its own, or a browser on the network. Three things below depend on
    // it, and none of them can be decided by the build — the remote console is
    // in the same binary as the desktop one. See [`ConsoleHost`].
    let host = ConsoleHost::current();

    // While a console is on screen it is what the room hears: it is where the
    // operator is, it is where the controls are, and it is the machine's one
    // sound source. The projection mutes itself while this holds, and gets the
    // sound back when the console closes — see [`crate::logic::video`].
    //
    // Except a remote one, which is not where the machine's speakers are:
    // somebody opening a console on a tablet at the back must not silence the
    // room. The hook is claimed either way, because a hook that is sometimes
    // taken and sometimes not is a different component from one render to the
    // next.
    use_hook(move || {
        if host.claims_audio() {
            crate::logic::video::claim_audio(crate::logic::video::AudioOwner::Console);
        }
    });
    use_drop(move || {
        if host.claims_audio() {
            crate::logic::video::release_audio(crate::logic::video::AudioOwner::Console);
        }
    });

    let is_main_window = host == ConsoleHost::MainWindow;
    // Only acquire the navigator if a router is present to avoid panicking:
    // a window of its own has none, and neither has a browser at the far end
    // of a socket.
    let nav = if is_main_window {
        Some(navigator())
    } else {
        None
    };

    // Read rather than peeked where this is a remote console, on purpose. The
    // consoles that live in a window are told the presentation ended by a sync
    // loop and then close or navigate; a remote console has no window to close
    // and nowhere to go, so the page itself has to change — which only happens
    // if this scope subscribed. Without the subscription the console kept the
    // ended presentation on screen, arrows and all, for the rest of the
    // service.
    //
    // The others keep the `peek`: their leaving is the sync loop's business
    // and a subscription here would only redraw the page at every scroll
    // report.
    let nothing_running = if host.is_remote() {
        running_presentations.read().is_empty()
    } else {
        running_presentations.peek().is_empty()
    };

    if nothing_running {
        leave(host, nav.as_ref());
        // A remote console has nowhere to go and says so instead. The address
        // stays open, and the next presentation appears on it.
        if host.is_remote() {
            return rsx! {
                document::Link { rel: "stylesheet", href: MAIN_CSS }
                document::Link { rel: "stylesheet", href: PRESENTER_CONSOLE_CSS }
                main { class: "container presenter-nothing-running",
                    p { {t!("presenter.remote.nothing_running").to_string()} }
                }
            };
        }
        return rsx! {};
    }

    rsx! {
        PresenterConsoleRunning {}
    }
}

/// The console proper: everything from the header to the control bar, for as
/// long as there is a presentation to drive.
#[component]
fn PresenterConsoleRunning() -> Element {
    let mut running_presentations: Signal<Vec<RunningPresentation>> = use_shared_presentations();
    let host = ConsoleHost::current();
    let is_main_window = host == ConsoleHost::MainWindow;
    // Only acquire the navigator if a router is present to avoid panicking:
    // a window of its own has none, and neither has a browser at the far end
    // of a socket.
    let nav = if is_main_window {
        Some(navigator())
    } else {
        None
    };

    let mut running_presentation: Signal<RunningPresentation> = use_signal(move || {
        running_presentations
            .peek()
            .first()
            .cloned()
            .unwrap_or_else(|| {
                // This fallback is only hit if the list is concurrently cleared between
                // the empty-check above and signal initialization.
                running_presentations
                    .peek()
                    .first()
                    .cloned()
                    .unwrap_or_else(|| {
                        // If it was cleared, the polling/effects will immediately close/navigate.
                        // Use the first available entry if it comes back in the same tick.
                        RunningPresentation::new(vec![])
                    })
            })
    });

    // View mode signal, initialized from settings
    let settings = use_settings();
    let view: Signal<PresenterConsoleView> =
        use_signal(move || settings.read().presenter_console_view);

    // Kept in step with the shared presentation, and left when it has ended.
    // See [`use_kept_in_step`].
    crate::components::presentation_components::use_kept_in_step(
        running_presentations,
        running_presentation,
        move || leave(host, nav.as_ref()),
    );

    #[cfg(target_arch = "wasm32")]
    crate::components::presentation_components::use_kept_in_step_across_tabs(
        crate::logic::sync::Side::Console,
        running_presentations,
        running_presentation,
    );

    let mut quit_presentation = move || {
        // The presentation is somebody else's to end.
        #[cfg(feature = "desktop")]
        if host == ConsoleHost::RemoteWindow {
            dioxus::desktop::window().close();
            return;
        }
        // Clean up sync state on web
        #[cfg(target_arch = "wasm32")]
        {
            web_storage::write_text(SYNC_KEY_QUIT, "true");
            web_storage::remove_all(&[
                SYNC_KEY_ACTIVE,
                SYNC_KEY_PRESENTATION,
                SYNC_KEY_POSITION,
                SYNC_KEY_POSITION_FROM_CONSOLE,
            ]);
        }
        running_presentations.write().clear();
        // A remote console may end the presentation — it is the console, and
        // half a console is harder to explain than the button being there. The
        // bridge carries the decision to the machine; see
        // [`crate::logic::remote_console`].
        #[cfg(not(target_arch = "wasm32"))]
        if host.is_remote() {
            crate::logic::remote_console::send(crate::logic::remote_console::ConsoleCommand::Quit);
        }
        leave(host, nav.as_ref());
    };

    rsx! {
        document::Link { rel: "stylesheet", href: MAIN_CSS }
        // The console is a window of its own on the desktop, so it needs its
        // own video handler for the same reason the presentation window does.
        crate::components::video_host::VideoAssetHost {}
        document::Link { rel: "stylesheet", href: PRESENTER_CONSOLE_CSS }
        // The PDF viewer, loaded once per window. Registered *here*, at the
        // root, for the reason written above about the stylesheets: a
        // registration made by a scope that is dropped before its effect runs
        // is lost, and Dioxus never inserts the same src twice — so a script
        // asked for from inside a slide or a thumbnail may never arrive at
        // all. That is what left the presenter console's overview blank.
        document::Script { src: crate::logic::pdf::PDF_VIEWER_JS }
        document::Script { src: crate::logic::office::viewer::OFFICE_VIEWER_JS }
        // Only a window of its own gets its own name. Setting the title while
        // the console is a page *inside* the main window renamed the window —
        // or the browser tab — and nothing put the name back when the console
        // was left again, so it kept calling itself the presenter console for
        // the rest of the session. The main window is Cantara throughout; the
        // name is set once, by `App`.
        if !is_main_window {
            document::Title { {t!("presenter.title").to_string()} }
        }

        div {
            class: "presenter-console",
            tabindex: 0,
            // The keys lead through the slides without a click first.
            onmounted: move |event: Event<MountedData>| async move {
                let _ = event.set_focus(true).await;
            },
            onkeydown: move |event: Event<KeyboardData>| {
                if let Some(step) = SlideStep::of(&event.key()) {
                    event.prevent_default();
                    step.take_in(&mut running_presentation.write());
                    return;
                }
                match event.key() {
                    Key::Named(NamedKey::Escape) => {
                        quit_presentation();
                    }
                    Key::Character(ref c) if c == "b" || c == "B" || c == "." => {
                        running_presentation.write().toggle_black_screen();
                    }
                    _ => {}
                }
            },

            PresenterHeader { running_presentation, view }

            PresenterContent { running_presentation, view }

            PresenterControlBar {
                running_presentation,
                on_quit: move |_| quit_presentation(),
                on_edit_selection: {
                    if is_main_window {
                        let nav_clone = nav;
                        Some(EventHandler::new(move |_: ()| {
                            if let Some(ref n) = nav_clone {
                                n.push(crate::Route::Selection {});
                            }
                        }))
                    } else {
                        None
                    }
                },
            }
        }
    }
}

/// Status bar at the top of the presenter console with view toggle buttons
#[component]
fn PresenterHeader(
    running_presentation: Signal<RunningPresentation>,
    view: Signal<PresenterConsoleView>,
) -> Element {
    let mut settings = use_settings();
    let current_view = *view.read();

    let with_notes = settings.read().presenter_console_notes;
    let has_notes = use_memo(move || {
        running_presentation
            .read()
            .presentation
            .iter()
            .any(chapter_has_notes)
    });
    let with_chords = settings.read().presenter_console_chords;
    let has_chords = use_memo(move || {
        running_presentation
            .read()
            .presentation
            .iter()
            .any(chapter_has_chords)
    });

    // How far through the service the presentation is. The counter in the
    // control bar says it in numbers; this says it at a glance, which is what
    // is wanted from across a room while something else is being read.
    let (slides_done, total_slides) = running_presentation
        .read()
        .counter_in(Division::Projection)
        .unwrap_or((0, 0));

    rsx! {
        header { class: "presenter-header",
            // A button here is pressed by Enter and the space bar, which would
            // turn to the next slide as well.
            onkeydown: keep_key_press,
            h3 { {t!("presenter.status_running").to_string()} }

            // A presentation with nothing in it has no progress to show, and a
            // bar with a maximum of zero is one a browser draws as permanently
            // busy.
            if total_slides > 0 {
                progress {
                    class: "presenter-progress",
                    value: "{slides_done}",
                    max: "{total_slides}",
                    aria_label: t!("presenter.progress").to_string(),
                    title: format!("{slides_done} / {total_slides}"),
                }
            }

            if current_view == PresenterConsoleView::Text && (has_notes() || has_chords()) {
                div { class: "presenter-view-toggle",
                    if has_chords() {
                        button {
                            class: if with_chords { "view-toggle-btn active" } else { "view-toggle-btn" },
                            aria_pressed: with_chords.to_string(),
                            title: t!("display.chords_hint").to_string(),
                            onclick: move |_| {
                                remember(ConsoleHost::current(), &mut settings, |settings| {
                                    settings.presenter_console_chords = !with_chords;
                                });
                            },
                            {t!("detail.tab_chords").to_string()}
                        }
                    }
                    if has_notes() {
                        button {
                            class: if with_notes { "view-toggle-btn active" } else { "view-toggle-btn" },
                            aria_pressed: with_notes.to_string(),
                            title: t!("presenter.notes_help").to_string(),
                            onclick: move |_| {
                                remember(ConsoleHost::current(), &mut settings, |settings| {
                                    settings.presenter_console_notes = !with_notes;
                                });
                            },
                            {t!("presenter.notes").to_string()}
                        }
                    }
                }
            }

            div { class: "presenter-view-toggle",
                button {
                    class: if current_view == PresenterConsoleView::Text { "view-toggle-btn active" } else { "view-toggle-btn" },
                    onclick: move |_| {
                        view.set(PresenterConsoleView::Text);
                        remember(ConsoleHost::current(), &mut settings, |settings| {
                            settings.presenter_console_view = PresenterConsoleView::Text;
                        });
                    },
                    {t!("presenter.view_text").to_string()}
                }
                button {
                    class: if current_view == PresenterConsoleView::Grid { "view-toggle-btn active" } else { "view-toggle-btn" },
                    onclick: move |_| {
                        view.set(PresenterConsoleView::Grid);
                        remember(ConsoleHost::current(), &mut settings, |settings| {
                            settings.presenter_console_view = PresenterConsoleView::Grid;
                        });
                    },
                    {t!("presenter.view_grid").to_string()}
                }
            }
        }
    }
}

/// Main content area: switches between text+preview layout and grid overview
#[component]
fn PresenterContent(
    running_presentation: Signal<RunningPresentation>,
    view: Signal<PresenterConsoleView>,
) -> Element {
    // The elements of the service, as places to jump to. The same list the
    // dropdown in the control bar offers — but standing open beside the
    // console, where a glance says which one is running rather than a click.
    let rp = running_presentation.read();
    let chapters: Vec<JumpTarget> = rp
        .presentation
        .iter()
        .map(|chapter| JumpTarget {
            label: chapter.source_file.name.clone(),
            id: String::new(),
        })
        .collect();
    let current_chapter = rp.position.as_ref().map(|p| p.chapter());
    drop(rp);

    // Jumping to an element means its first slide — which is what the
    // dropdown does, and what "go to that song" means to a person.
    let jump = move |index: usize| {
        running_presentation.write().jump_to(index, 0);
    };

    let sidebar = rsx! {
        JumpSidebar {
            targets: chapters,
            active: current_chapter,
            title: t!("presenter.chapters").to_string(),
            on_select: jump,
        }
    };

    let overview = *view.read() == PresenterConsoleView::Grid;

    // Kept beside the settings while the bar is being dragged, as in the
    // detail view.
    let mut settings = use_settings();
    let words: Signal<f64> =
        use_signal(|| splitter::within_limits(settings.peek().presenter_console_text_percent));
    let mut panels: Signal<Option<std::rc::Rc<MountedData>>> = use_signal(|| None);

    // One tree for both views, with the preview panel in the same place in it
    // either way. That is not tidiness: the console's own `<video>` element
    // lives several layers inside that panel, and a component that is left out
    // of a rendering is dropped and built again when it comes back. Dropping it
    // took the video off the page in the middle of a service — the picture on
    // the wall stopped with it — and building it again started the file from
    // the beginning. Out of sight it stays where it is and goes on playing;
    // see `.presenter-preview-hidden`.
    rsx! {
        main {
            class: if overview {
                "presenter-content presenter-content-grid presenter-content-with-jumps"
            } else {
                "presenter-content presenter-content-with-jumps"
            },
            { sidebar }
            div {
                class: "presenter-panels",
                style: "--console-words: {words}fr; --console-preview: {100.0 - words()}fr;",
                onmounted: move |event: Event<MountedData>| panels.set(Some(event.data())),
                if overview {
                    PresenterGridPanel { running_presentation }
                } else {
                    PresenterTextPanel { running_presentation }
                    Splitter {
                        percent: words,
                        columns: panels,
                        label: t!("presenter.panel_size").to_string(),
                        onsettled: move |percent| {
                            remember(ConsoleHost::current(), &mut settings, |settings| {
                                settings.presenter_console_text_percent = percent;
                            });
                        },
                    }
                }
                PresenterPreviewPanel { running_presentation, hidden: overview }
            }
        }

        // The overview has no preview for the controls to sit under, so in it
        // they cross the foot of the console instead — above the buttons that
        // move between slides, which is where the operator's hand already is.
        // Nothing at all unless the slide that is up is a video.
        if overview {
            VideoControls { running_presentation, footer: true }
        }
    }
}

/// Left panel: scrollable chapter list with slide text
#[component]
fn PresenterTextPanel(running_presentation: Signal<RunningPresentation>) -> Element {
    let settings = use_settings();
    let notes = use_memo(move || settings.read().presenter_console_notes);
    let chords = use_memo(move || settings.read().presenter_console_chords);
    rsx! {
        SlideList { running_presentation, notes: notes(), chords: Some(chords()) }
    }
}

/// Whether there is a melody to show beside the words of a chapter.
fn chapter_has_notes(chapter: &SlideChapter) -> bool {
    chapter
        .song
        .as_ref()
        .is_some_and(|song| song.has_voice_content())
}

/// The staffs to show at each slide of the chapters: first those that stand
/// over the slide, because it is only the beginning of what they show, then
/// those that take the place of its words.
type SlideStaffs = (Option<Result<String, String>>, Vec<Result<String, String>>);

/// The notes of every slide of a chapter.
///
/// A slide that shows notes itself has them here as well. The others have the
/// staff of the verse they are from, once, however many slides it takes. All of
/// them are digits with `jianpu`, whatever the slide shows.
fn staffs_of(chapter: &SlideChapter, jianpu: bool) -> Vec<SlideStaffs> {
    let song = chapter.song.as_ref().filter(|_| chapter_has_notes(chapter));
    let parts = song.map(|song| song.ordered_parts()).unwrap_or_default();
    let octave = song.filter(|_| jianpu).and_then(|song| octave_of(song));
    let sung = |slide: usize| chapter.sung_parts.get(slide).copied().flatten();

    chapter
        .slides
        .iter()
        .enumerate()
        .map(|(index, slide)| {
            if let SlideContent::Complex(content) = &slide.slide_content {
                let own: Vec<_> = content
                    .rows
                    .iter()
                    .filter(|row| row.is_notation())
                    .map(|row| Ok(marked(&row.content, octave)))
                    .collect();
                if !own.is_empty() {
                    return (None, own);
                }
            }
            let part = sung(index);
            let begins = index == 0 || sung(index - 1) != part;
            let staff = part
                .filter(|_| begins)
                .and_then(|part| parts.get(part))
                .and_then(|part| staff_of_part(song?, part))
                .map(|staff| staff.map(|abc| marked(&abc, octave)));
            match staff {
                Some(staff) if sung(index + 1) == part => (Some(staff), Vec::new()),
                Some(staff) => (None, vec![staff]),
                None => (None, Vec::new()),
            }
        })
        .collect()
}

/// Every slide of the service, the current one marked.
///
/// Written for the presenter console and now shared with the monitor view's
/// `SlideList` layout, which is the same list without the ability to press it
/// — that is what `interactive` is for. A second list that looked like this
/// one would be two places to fix the next thing wrong with it, which is what
/// [0001](../../docs/specs/0001-duplicated-code.md) is a whole document about.
///
/// The classes are the console's, and the monitor view's stylesheet builds on
/// them rather than replacing them: a slide list should look like a slide
/// list in both places.
#[component]
pub fn SlideList(
    running_presentation: Signal<RunningPresentation>,
    /// Whether pressing a slide jumps the presentation to it.
    ///
    /// True in the console, which is where a presentation is driven from.
    /// False on a monitor view, which shows and does not control — the one
    /// place that drives a presentation is the console, and a stage monitor
    /// that could be leant on would be a second one.
    #[props(default = true)]
    interactive: bool,
    /// How many slides either side of the current one are drawn.
    ///
    /// `None` draws the whole service, which is what the console does: an
    /// operator wants to see what is coming. A monitor on a wall may have room
    /// for three lines, and then the useful thing is the slides around this
    /// one.
    #[props(default)]
    context: Option<usize>,
    /// Whether songs that have notes are shown with them.
    #[props(default)]
    notes: bool,
    /// Whether the chords are over the words. [`None`] where the slides have
    /// them, which is what the division of a monitor view decides.
    #[props(default)]
    chords: Option<bool>,
) -> Element {
    // Written down once for a presentation, and not with every slide.
    let songs = use_memo(move || {
        let rp = running_presentation.read();
        let song = |chapter: &SlideChapter| (chapter.id, chapter.slides.len());
        rp.presentation.iter().map(song).collect::<Vec<_>>()
    });
    // The list is also drawn for the stream and on monitors, where there are no
    // settings. A component without them must not ask for them.
    let settings = use_hook(try_settings);
    let jianpu = use_memo(move || settings.is_some_and(|settings| settings.read().jianpu));
    let staffs = use_memo(use_reactive!(|notes| {
        songs.read();
        let jianpu = jianpu();
        if !notes {
            return Vec::new();
        }
        let rp = running_presentation.peek();
        rp.presentation
            .iter()
            .map(|chapter| staffs_of(chapter, jianpu))
            .collect::<Vec<_>>()
    }));
    let with_chords = use_memo(use_reactive!(|chords| {
        songs.read();
        if chords != Some(true) {
            return Vec::new();
        }
        let rp = running_presentation.peek();
        rp.presentation
            .iter()
            .map(slides_with_chords)
            .collect::<Vec<_>>()
    }));
    // An entry with notes stays in place when it becomes the current one: put
    // there anew, as the others are, its staff would be drawn again.
    let at = use_memo(move || {
        let rp = running_presentation.read();
        let position = rp.position.as_ref()?;
        Some((position.chapter(), position.chapter_slide()))
    });
    use_effect(use_reactive!(|notes| {
        if notes && at().is_some() {
            follow_in_panel(".presenter-slide-item.active", ".presenter-text-panel");
        }
    }));

    let rp = running_presentation.read();
    let staffs = staffs.read();
    let with_chords = with_chords.read();
    let current_chapter = rp.position.as_ref().map(|p| p.chapter()).unwrap_or(0);
    let current_slide = rp.position.as_ref().map(|p| p.chapter_slide()).unwrap_or(0);
    // Where the service is, counted over the whole of it, so that "two slides
    // either side" reaches across the end of a song rather than stopping at
    // it — the slide after the last verse is the next song's first, and that
    // is exactly what somebody about to speak wants to see.
    let current_overall = rp
        .position
        .as_ref()
        .map(|position| position.slide_total())
        .unwrap_or(0);

    rsx! {
        div { class: "presenter-text-panel",
            for (ch_idx , chapter) in rp.presentation.iter().enumerate() {
                {
                    let chapter_starts_at = crate::logic::states::slides_before(
                        &rp.presentation,
                        ch_idx,
                        crate::logic::states::Division::Projection,
                    );
                    // A chapter with nothing of it in range is left out
                    // entirely, heading and all — a list of headings with no
                    // slides under them says nothing.
                    //
                    // An entry is a page: what happens on a page of a
                    // presentation is several slides, and one thing to read.
                    let pages = crate::logic::office::pages_among(&chapter.slides);
                    let in_range = move |page: &std::ops::Range<usize>| {
                        let nearest = current_overall.clamp(
                            chapter_starts_at + page.start,
                            chapter_starts_at + page.end - 1,
                        );
                        within_context(nearest, current_overall, context)
                    };
                    let shows_any = pages.iter().any(in_range);
                    rsx! {
                        if shows_any {
                            div { class: "presenter-chapter",
                                h4 { class: if ch_idx == current_chapter { "presenter-chapter-title active" } else { "presenter-chapter-title" },
                                    {chapter.source_file.name.clone()}
                                }
                                for (page , slide) in pages.into_iter().filter_map(|page| {
                                    let slide = chapter.slides.get(page.start)?;
                                    Some((page, slide))
                                }) {
                                    {
                                        let is_active = ch_idx == current_chapter && page.contains(&current_slide);
                                        let in_range = in_range(&page);
                                        let sl_idx = page.start;
                                        let (over, own) = staffs
                                            .get(ch_idx)
                                            .and_then(|chapter| chapter.get(sl_idx))
                                            .cloned()
                                            .unwrap_or_default();
                                        // What the staff does not show: a translation, say.
                                        let beside = match &slide.slide_content {
                                            SlideContent::Complex(content) if !own.is_empty() => {
                                                words_beside_notes(&content.rows)
                                            }
                                            _ => Vec::new(),
                                        };
                                        let words = match chords {
                                            None => slide.slide_content.clone(),
                                            Some(false) => without_chords(slide.slide_content.clone()),
                                            Some(true) => with_chords
                                                .get(ch_idx)
                                                .and_then(|chapter| chapter.get(sl_idx))
                                                .unwrap_or(&slide.slide_content)
                                                .clone(),
                                        };
                                        let key = match notes {
                                            true => format!("{ch_idx}-{sl_idx}"),
                                            false => format!("{ch_idx}-{sl_idx}-{is_active}"),
                                        };
                                        rsx! {
                                            if let Some(abc) = over.filter(|_| in_range) {
                                                div { class: "presenter-part-staff", Staff { abc } }
                                            }
                                            if in_range {
                                                div {
                                                    // key forces Dioxus to remount when the active slide changes,
                                                    // ensuring onmounted fires on the newly-active element.
                                                    key: "{key}",
                                                    class: if is_active { "presenter-slide-item active" } else { "presenter-slide-item" },
                                                    onclick: move |_| {
                                                        if interactive {
                                                            running_presentation.write().jump_to(ch_idx, sl_idx);
                                                        }
                                                    },
                                                    onmounted: move |_| {
                                                        if is_active {
                                                            center_in_panel(
                                                                ".presenter-slide-item.active",
                                                                ".presenter-text-panel",
                                                            );
                                                        }
                                                    },
                                                    if own.is_empty() {
                                                        PresenterSlideTextContent { slide_content: words }
                                                    } else {
                                                        for abc in own {
                                                            Staff { abc }
                                                        }
                                                        div { class: "slide-text-content",
                                                            for line in beside {
                                                                p { "{line}" }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Scrolls every `panel` so that the `item` inside it stands in its middle.
///
/// Not `scrollIntoView`: it scrolls every scrolling ancestor, not only the
/// panel. The slide list is also drawn in the previews of monitor designs, so
/// opening the settings moved the whole page down to the preview.
///
/// Every panel rather than the first match, because a page may show several
/// monitor designs beside each other.
fn center_in_panel(item: &str, panel: &str) {
    let selectors = serde_json::json!({ "item": item, "panel": panel });
    let _ = document::eval(&format!(
        r#"const {{ item, panel }} = {selectors};
           requestAnimationFrame(function () {{
               for (const element of document.querySelectorAll(item)) {{
                   const box = element.closest(panel);
                   if (!box || !box.offsetHeight) {{ continue; }}
                   const outer = box.getBoundingClientRect();
                   const inner = element.getBoundingClientRect();
                   // A preview is shrunk with a `transform`. The rectangles
                   // are measured after it, the scroll offset before it.
                   const scale = outer.height / box.offsetHeight || 1;
                   const middle = (rect) => rect.top + rect.height / 2;
                   box.scrollBy({{
                       top: (middle(inner) - middle(outer)) / scale,
                       behavior: "smooth",
                   }});
               }}
           }});"#
    ));
}

/// [`center_in_panel`] for a panel that is still growing: staffs are drawn
/// after the page, and everything under them moves down. Ends when somebody
/// scrolls.
fn follow_in_panel(item: &str, panel: &str) {
    center_in_panel(item, panel);
    let selectors = serde_json::json!({ "item": item, "panel": panel });
    let _ = document::eval(&format!(
        r#"const {{ item, panel }} = {selectors};
           clearInterval(window.__followInPanel);
           const box = document.querySelector(panel);
           if (!box) {{ return; }}
           const until = Date.now() + 2500;
           let height = box.scrollHeight;
           const stop = () => clearInterval(window.__followInPanel);
           box.addEventListener("wheel", stop, {{ once: true, passive: true }});
           box.addEventListener("touchmove", stop, {{ once: true, passive: true }});
           window.__followInPanel = setInterval(function () {{
               if (Date.now() > until) {{ stop(); return; }}
               if (box.scrollHeight === height) {{ return; }}
               height = box.scrollHeight;
               const element = box.querySelector(item);
               if (!element) {{ return; }}
               const outer = box.getBoundingClientRect();
               const inner = element.getBoundingClientRect();
               box.scrollBy({{ top: inner.top + inner.height / 2 - outer.top - outer.height / 2 }});
           }}, 100);"#
    ));
}

/// Whether the slide at `overall` is near enough to `current` to be drawn.
///
/// `None` is "no limit", which is the console. Kept apart from the component
/// so the rule can be tested without a renderer — the arithmetic is on
/// unsigned indices, where `current - context` underflows for the first slides
/// of a service and would otherwise wrap to an enormous number and show
/// nothing at all.
fn within_context(overall: usize, current: usize, context: Option<usize>) -> bool {
    match context {
        None => true,
        Some(context) => {
            overall >= current.saturating_sub(context) && overall <= current.saturating_add(context)
        }
    }
}

/// Grid overview panel: shows all slides as rendered thumbnails grouped by chapter,
/// with a slider to adjust thumbnail size.
#[component]
fn PresenterGridPanel(running_presentation: Signal<RunningPresentation>) -> Element {
    let mut settings = use_settings();
    let mut grid_size: Signal<u32> =
        use_signal(move || settings.read().presenter_console_grid_size);

    let rp = running_presentation.read();
    let current = rp.position.as_ref().map_or((0, 0), |position| {
        (position.chapter(), position.chapter_slide())
    });

    let size = *grid_size.read();

    rsx! {
        div { class: "presenter-grid-panel",
            // How large the thumbnails are drawn. It stays at the top of the
            // overview while it is scrolled — a setting that scrolls away is
            // one that has to be scrolled back to, and the point of it is
            // trying sizes against what is on the screen.
            //
            // The slider carries no visible label: a range control between 150
            // and 500 pixels of thumbnail says what it does by doing it, and
            // the word took a line of an overview that is all pictures. Screen
            // readers still get it, from `aria-label`.
            div { class: "presenter-grid-toolbar",
                // The arrow keys move the slider.
                onkeydown: |event: Event<KeyboardData>| event.stop_propagation(),
                input {
                    r#type: "range",
                    class: "presenter-grid-size-slider",
                    min: "150",
                    max: "500",
                    value: "{size}",
                    aria_label: t!("presenter.grid_size").to_string(),
                    title: t!("presenter.grid_size").to_string(),
                    oninput: move |evt| {
                        if let Ok(val) = evt.value().parse::<u32>() {
                            grid_size.set(val);
                            remember(ConsoleHost::current(), &mut settings, |settings| {
                                settings.presenter_console_grid_size = val;
                            });
                        }
                    },
                }
            }
            { slide_tiles(&rp.presentation, Tiles {
                layout: rp.layout_size(),
                width: size,
                current: Some(current),
                mirrors: true,
                centered_in: Some(".presenter-grid-panel"),
                on_select: Callback::new(move |(chapter, slide)| {
                    running_presentation.write().jump_to(chapter, slide);
                }),
            }) }
        }
    }
}

/// How [`slide_tiles`] draws.
pub(crate) struct Tiles {
    /// The size the slides are laid out at.
    pub layout: (f64, f64),
    /// How wide each one is shown, in pixels.
    pub width: u32,
    /// The slide the room is at, as its chapter and its place in it.
    pub current: Option<(usize, usize)>,
    /// Whether a video on that slide is shown running; see [`MirroredSlide`].
    pub mirrors: bool,
    /// The panel that slide is brought to the middle of, by its selector.
    pub centered_in: Option<&'static str>,
    pub on_select: Callback<(usize, usize)>,
}

/// Every slide of the presentation as a small picture, element by element.
///
/// For the presenter console and the team view. A function rather than a
/// component, so that the chapters need not be copied for it.
pub(crate) fn slide_tiles(chapters: &[SlideChapter], tiles: Tiles) -> Element {
    let current = tiles.current;
    let size = tiles.width;
    // Columns of exactly the thumbnail's width. Columns that stretch to fill
    // the row leave the slide narrower than the cell it sits in, and the
    // scale no longer the one the column was built for.
    let grid_style = format!("grid-template-columns: repeat(auto-fill, {size}px);");
    // The size the presentation window is actually laid out at — not the
    // monitor's, which is in physical pixels and is two thirds larger on a
    // screen at 150% scaling. Laying the thumbnail out at a different size
    // breaks its text in different places, and then it is no longer a picture
    // of the slide.
    let (native_w, native_h) = tiles.layout;
    // The slide is laid out at the presentation's size and then scaled down as
    // a whole — see `.slide-scale`. Everything keeps its proportions, which is
    // what makes the thumbnail a picture of the slide rather than the same
    // slide re-laid-out into a smaller page.
    let scale = f64::from(size) / native_w;
    // The scaled height matches the presentation aspect ratio
    let thumb_height = (f64::from(size) * native_h / native_w).round() as u32;

    rsx! {
        for (ch_idx , chapter) in chapters.iter().enumerate() {
            {
                let design = chapter
                    .presentation_design_option
                    .clone()
                    .unwrap_or(PresentationDesign::default());
                rsx! {
                    div { class: "presenter-grid-chapter", "data-chapter": "{ch_idx}",
                        h4 { class: if current.is_some_and(|(chapter, _)| chapter == ch_idx) { "presenter-chapter-title active" } else { "presenter-chapter-title" },
                            {chapter.source_file.name.clone()}
                        }
                        div { class: "presenter-grid-slides", style: "{grid_style}",
                            for page in crate::logic::office::pages_among(&chapter.slides) {
                                {
                                    let up = current
                                            .filter(|(chapter, slide)| *chapter == ch_idx && page.contains(slide));
                                        let is_active = up.is_some();
                                    // A page on which things happen is shown with all of
                                    // them done, and the one that is up as it is. Going to
                                    // it goes to its beginning.
                                    let shown = up.map_or(page.end - 1, |(_, slide)| slide);
                                    let Some(slide) = chapter.slides.get(shown) else {
                                        return rsx! {};
                                    };
                                    let sl_idx = page.start;
                                    rsx! {
                                        div {
                                            key: "{ch_idx}-{sl_idx}-{is_active}",
                                            class: if is_active { "presenter-grid-slide active" } else { "presenter-grid-slide" },
                                            // What this thumbnail measures
                                            // while it is off screen and
                                            // not being drawn. Without it a
                                            // skipped thumbnail measures
                                            // nothing and the grid collapses
                                            // as it scrolls. See
                                            // `.presenter-grid-slide`.
                                            "data-current": is_active.then_some("true"),
                                            style: "contain-intrinsic-size: {size}px {thumb_height}px;",
                                            onclick: move |_| {
                                                tiles.on_select.call((ch_idx, sl_idx));
                                            },
                                            onmounted: move |_| {
                                                if is_active && let Some(panel) = tiles.centered_in {
                                                    center_in_panel(".presenter-grid-slide.active", panel);
                                                }
                                            },
                                            div {
                                                class: "presenter-grid-slide-inner slide-scale",
                                                style: "width: {size}px; height: {thumb_height}px;",
                                                div {
                                                    class: "slide-scale-inner",
                                                    style: "width: {native_w}px; height: {native_h}px; transform: scale({scale});",
                                                    // The thumbnail of the slide that is up shows what
                                                    // the room is watching, which for a video means the
                                                    // video and not its first frame. Every other
                                                    // thumbnail stays a still; see [`MirroredSlide`].
                                                    if is_active && tiles.mirrors {
                                                        MirroredSlide {
                                                            slide: slide.clone(),
                                                            languages: chapter.languages.get(sl_idx).cloned().unwrap_or_default(),
                                                            presentation_design: design.clone(),
                                                        }
                                                    } else {
                                                        StaticSlideRendererComponent {
                                                            slide: slide.clone(),
                                                            languages: chapter.languages.get(sl_idx).cloned().unwrap_or_default(),
                                                            presentation_design: design.clone(),
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The thumbnail of the slide the service is on.
///
/// The same rendering as any other thumbnail, with one thing said around it:
/// a video in here is a picture of the one that is playing rather than a still
/// of its opening frame. A still of a video that is running tells the operator
/// nothing about what the room is watching — not where it has got to, and not
/// whether it is moving at all.
///
/// Only the slide that is up gets this. The overview draws every slide of the
/// service at once, and a service of twenty videos would otherwise open twenty
/// decoders for the nineteen nobody is looking at.
///
/// The marker travels down through the context; what reads it, and what a
/// mirrored video does differently, is in
/// [`VideoSlideComponent`](crate::components::presentation_components).
#[component]
fn MirroredSlide(
    slide: Slide,
    languages: SlideLanguages,
    presentation_design: PresentationDesign,
) -> Element {
    use_context_provider(|| crate::components::presentation_components::MirrorsTheVideo);

    rsx! {
        StaticSlideRendererComponent { slide, languages, presentation_design }
    }
}

/// Extracts and renders per-page PDF text for the presenter console.
///
/// The extraction calls `extract_pdf_page_text` which hits `PDF_PAGE_CACHE` first.
/// Because `refresh_search_cache` pre-populates the page cache when source files are
/// loaded, this is almost always an O(1) hash-map lookup with no file I/O.
/// On a cold cache miss it loads the entire PDF once and caches every page, so
/// subsequent slides of the same document are still instant.
///
/// The caller must supply `key: "{path}#{page_number}"` so Dioxus destroys and
/// re-creates this component (fresh extraction state) on every slide change.
#[component]
fn PdfPageTextContent(path: String, page_number: u32, page_info: String) -> Element {
    #[cfg(not(target_arch = "wasm32"))]
    let text =
        crate::logic::search::extract_pdf_page_text(std::path::Path::new(&path), page_number);

    #[cfg(target_arch = "wasm32")]
    let text = crate::logic::settings::RepositoryType::web_read_file(&path).and_then(|bytes| {
        crate::logic::search::extract_pdf_page_text_from_bytes(&bytes, page_number, &path)
    });

    rsx! {
        div { class: "slide-text-content",
            em { "📄 {t!(\"general.pdf\")}{page_info}" }
            if let Some(text) = text {
                if !text.trim().is_empty() {
                    p { {text.trim().to_string()} }
                }
            }
        }
    }
}

/// The rows of a complex slide that a moderator can actually read.
///
/// Notation rows are dropped — their content is ABC source. Rows flagged
/// `redundant` are **kept**: they repeat the words printed under the notes, and
/// on a notation slide that is the only place the text appears as text.
fn readable_rows(rows: &[SlideRow]) -> Vec<String> {
    rows.iter()
        .filter(|row| !row.is_notation())
        .map(|row| row.content.clone())
        .filter(|content| !content.trim().is_empty())
        .collect()
}

/// The rows of a slide with notes that are not printed under them already.
fn words_beside_notes(rows: &[SlideRow]) -> Vec<String> {
    let rows: Vec<SlideRow> = rows.iter().filter(|row| !row.redundant).cloned().collect();
    readable_rows(&rows)
}

/// Extracts and renders text from a slide for the presenter console text panel
#[component]
fn PresenterSlideTextContent(slide_content: SlideContent) -> Element {
    match slide_content {
        SlideContent::Title(title_slide) => {
            rsx! {
                div { class: "slide-text-title",
                    strong { {title_slide.title_text} }
                }
            }
        }
        SlideContent::SingleLanguageMainContent(main_slide) => {
            let text = main_slide.clone().main_text();
            if let Some(slide) = crate::logic::bible::slide_of(&text) {
                rsx! {
                    div { class: "slide-text-content",
                        for (index , version) in slide.versions.iter().enumerate() {
                            p { key: "{index}", dir: "auto", {version.plain()} }
                            if !version.caption.is_empty() {
                                p { key: "c{index}", dir: "auto", em { "{version.caption}" } }
                            }
                        }
                    }
                }
            } else if let Some(html) = get_markdown_html(&text) {
                let plain = html_to_plain_text(html);
                rsx! {
                    div { class: "slide-text-content",
                        p { {plain} }
                    }
                }
            } else {
                rsx! {
                    div { class: "slide-text-content",
                        p { {main_slide.clone().main_text()} }
                        if let Some(spoiler) = main_slide.spoiler_text() {
                            p { class: "slide-text-spoiler", {spoiler} }
                        }
                    }
                }
            }
        }
        SlideContent::Empty(_) => {
            rsx! {
                div { class: "slide-text-empty",
                    em { {t!("presenter.empty_slide").to_string()} }
                }
            }
        }
        SlideContent::SimplePicture(picture_slide) => {
            let path = get_picture_path(&picture_slide);
            if let Some(place) = crate::logic::office::Place::of(&path) {
                let text = crate::logic::office::deck(&place.path)
                    .and_then(|deck| Some(deck.pages.get(place.page.checked_sub(1)?)?.text.clone()))
                    .unwrap_or_default();
                return rsx! {
                    div { class: "slide-text-content",
                        em { "📄 {t!(\"general.pdf_page\", page => place.page)}" }
                        for line in text.lines().filter(|line| !line.trim().is_empty()) {
                            p { "{line}" }
                        }
                    }
                };
            }
            let base_path = path.split('#').next().unwrap_or(&path);
            let is_pdf = base_path.to_lowercase().ends_with(".pdf");
            if is_pdf {
                // Extract page number from fragment (e.g. #page=2)
                let page_number: u32 = path
                    .split("#page=")
                    .nth(1)
                    .and_then(|p| p.parse().ok())
                    .unwrap_or(1);
                let page_info = format!(" ({})", t!("general.pdf_page", page => page_number));

                // Render the async sub-component; keyed so it re-creates on slide change.
                rsx! {
                    PdfPageTextContent {
                        key: "{base_path}#{page_number}",
                        path: base_path.to_string(),
                        page_number,
                        page_info,
                    }
                }
            } else {
                rsx! {
                    div { class: "slide-text-content",
                        em { "📄 {t!(\"general.picture\")}" }
                    }
                }
            }
        }
        // The words the congregation sees, whatever the layout puts them in.
        // The notation row is left out — its content is ABC source, not
        // something a moderator can read — but the lyrics row that repeats what
        // the notes carry is kept, because on a notation slide it is the only
        // place the text appears in readable form.
        SlideContent::Complex(complex_slide) => {
            let rows = complex_slide
                .rows
                .into_iter()
                .filter(|row| !row.is_notation() && !row.content.trim().is_empty());
            let spoiler = readable_rows(&complex_slide.spoiler);

            rsx! {
                div { class: "slide-text-content",
                    for row in rows {
                        p {
                            if row.has_chords() {
                                ChordLines { lines: row.chord_lines() }
                            } else {
                                {row.content}
                            }
                        }
                    }
                    for line in spoiler {
                        p { class: "slide-text-spoiler", {line} }
                    }
                }
            }
        }
        // A PDF page reached the console as "..." while the wildcard arm was
        // still here; it gets the same text extraction as a PDF picture slide.
        SlideContent::PdfPage(pdf_slide) => {
            let page_number = pdf_slide.page_number;
            let path = pdf_slide.pdf_path;
            let page_info = format!(" ({})", t!("general.pdf_page", page => page_number));

            rsx! {
                PdfPageTextContent {
                    key: "{path}#{page_number}",
                    path,
                    page_number,
                    page_info,
                }
            }
        }
        SlideContent::MultiLanguageMainContent(multi_slide) => {
            rsx! {
                div { class: "slide-text-content",
                    for text in multi_slide.main_text_list.clone() {
                        p { {text} }
                    }
                    for text in multi_slide.spoiler_text_vector.clone() {
                        p { class: "slide-text-spoiler", {text} }
                    }
                }
            }
        }
        // A video has no words to read out. What a moderator needs here is not
        // text but the playback controls — which is a piece of work of its own;
        // until then, the name of the file at least says which video is up.
        SlideContent::Video(video_slide) => {
            let name = std::path::Path::new(&video_slide.video_path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| video_slide.video_path.clone());

            rsx! {
                div { class: "slide-text-content",
                    em { "🎬 {name}" }
                }
            }
        }
    }
}

/// Right panel: live preview of the current slide using PresentationRendererComponent directly.
/// This uses the actual signal so that clicks inside the preview (next/previous slide)
/// are synced back to the shared running presentation state.
#[component]
fn PresenterPreviewPanel(
    running_presentation: Signal<RunningPresentation>,
    /// Whether the panel is out of sight because the overview is up.
    ///
    /// Moved off the page rather than left out of it: what is inside it has to
    /// keep running. See [`PresenterContent`].
    #[props(default)]
    hidden: bool,
) -> Element {
    let rp = running_presentation.read();
    let (native_w, native_h) = rp.layout_size();
    // The slide keeps the presentation's own layout and is scaled as a whole
    // — see `.slide-scale`. That is what makes the preview show the slide the
    // audience is looking at, down to where the text breaks, and what lets a
    // scroll position taken from one mean the same in the other.
    // How large it is shown is up to the stylesheet, which knows how large the
    // panel is: see `.presenter-preview`.
    let measures = format!("--slide-width: {native_w}; --slide-height: {native_h};");

    let timer_seconds = rp.get_current_timer_settings().map(|t| t.timer_seconds);
    // Which slide of the service is on the wall — the same count the header
    // and the control bar show. See [`RunningPresentation::counter_in`].
    let (current_slide, total_slides) = rp.counter_in(Division::Projection).unwrap_or((0, 0));

    rsx! {
        div {
            class: if hidden {
                "presenter-preview-panel presenter-preview-hidden"
            } else {
                "presenter-preview-panel"
            },
            // Off the page but still on it: nothing in here is for reading
            // while the overview is up.
            aria_hidden: hidden.to_string(),
            h4 { {t!("presenter.preview").to_string()} }
            SwipeArea {
                class: "presenter-preview slide-scale slide-fitted",
                style: measures,
                onswipe: move |step: SlideStep| step.take_in(&mut running_presentation.write()),
                onclick: move |_| running_presentation.write().next_slide(),
                div {
                    class: "slide-scale-inner",
                    PresentationRendererComponent {
                        running_presentation,
                        role: PresentationRole::Follower,
                        turns_on_click: false,
                    }
                }
                // The timer and the counter belong to the console, not to the
                // slide, so they sit outside the scaled box and are read at
                // their own size. Inside it they were shrunk along with
                // everything else — a counter set in twenty pixels arrived on
                // screen in five.
                if let Some(seconds) = timer_seconds {
                    SlideCountdown { seconds, slide: current_slide }
                }
                div { style: "position: absolute; bottom: 8px; right: 8px; background: rgba(0, 0, 0, 0.6); color: white; padding: 2px 8px; border-radius: 4px; font-size: 0.9rem; z-index: 100;",
                    {format!("{current_slide} / {total_slides}")}
                }
            }

            // Directly under the picture it operates, and the same width as it.
            // These act on what is *on* the slide, unlike the buttons in the
            // footer, which move between slides — putting them across the whole
            // console mixed up the two. Renders nothing unless the slide that is
            // up is a video.
            VideoControls { running_presentation }

            StreamPreview { running_presentation }
        }
    }
}

/// What the congregation's phones are showing, where that is not what the wall
/// is showing.
///
/// A moderator can see the projection over their shoulder; the stream they
/// cannot see at all. Once a service gives the phones a design or a slide
/// division of their own, the second half of what the room is looking at is
/// invisible from the console — including, and this is the one that matters,
/// *which* slide it is on, since a wall going two lines at a time and phones
/// going four do not change together.
///
/// Nothing at all unless a stream is actually being served: a console for a
/// service nobody is watching on a phone has nothing to say about phones. And
/// where a stream *is* being served but shows exactly what the wall shows —
/// the ordinary case — the address is offered without a second picture of the
/// slide already above it.
#[component]
fn StreamPreview(running_presentation: Signal<RunningPresentation>) -> Element {
    let host = ConsoleHost::current();

    // Where the stream can be watched, and whether there is one at all.
    //
    // Polled, and for the reason the count of connected consoles is polled in
    // the options panel: the answer lives outside Dioxus — in the handle on
    // the helper process, or in the helper itself — and nothing about reading
    // it tells this component to draw itself again. The operator can throw the
    // switch in the middle of a service, and this is what notices.
    let mut address: Signal<Option<String>> = use_signal(move || stream_address(host));
    // The other road to a screen elsewhere, asked in the same round.
    let mut shared = use_signal(is_shared_through_server);
    use_future(move || async move {
        loop {
            crate::logic::timer::sleep(std::time::Duration::from_secs(1)).await;
            let now = stream_address(host);
            if now != *address.peek() {
                address.set(now);
            }
            let now = is_shared_through_server();
            if now != *shared.peek() {
                shared.set(now);
            }
        }
    });
    let mut copied: Signal<Option<bool>> = use_signal(|| None);
    let settings = use_settings();

    let Some(watch_at) = address() else {
        // On a phone the console *is* the screen: there is no window for the
        // slides beside it, and the stream and a server are the only ways they
        // reach a projector. Without either they are shown nowhere, which is
        // worth saying rather than leaving the operator to wonder.
        if cfg!(all(feature = "network", not(feature = "desktop")))
            && !host.is_remote()
            && !shared()
        {
            return rsx! {
                p { class: "presenter-stream-needed",
                    {t!("presenter.stream_needed_on_mobile").to_string()}
                }
            };
        }
        return rsx! {};
    };

    // Which view the phones are looking at. A chapter holds a division per
    // view now, so the preview has to say which one it is previewing, and
    // name the address that view is at: the first of those being served.
    let (division, watch_at) = match settings.read().network_views().first() {
        Some((view, path)) => (Division::View(view.id), address_of_view(&watch_at, path)),
        None => (Division::Projection, watch_at),
    };

    let rp = running_presentation.read();
    let differs = rp.current_differs_in(division);
    let design = rp.current_design_in(division);
    let blacked_out = rp.is_black_screen;

    // Laid out at the projection's size and scaled down, exactly as the
    // preview above it is. The two then sit one under the other at the same
    // size and can be read against each other, which is the whole point of
    // showing the second one — and a design's sizes are stated for the
    // presentation's geometry, so laying it out at anything else would be a
    // picture of a design nobody configured.
    //
    // Not a picture of the phone's own page: a viewer's browser reflows the
    // words to whatever screen it is on, and there is no one shape to draw.
    // What can be shown, and what a moderator needs, is *which slide* the
    // phones are on and what design it is wearing.
    let (native_w, native_h) = rp.layout_size();
    // How large it is shown is up to the stylesheet, which knows how large the
    // panel is: see `.presenter-preview`.
    let measures = format!("--slide-width: {native_w}; --slide-height: {native_h};");

    // Which slide the phones are on, counted in their own division — the whole
    // point of showing this is that it is not the projection's number.
    //
    // Counted over the service, exactly as the number above it is. This used
    // to count within the song: beside a projection reading "3 / 17" the
    // stream read "3 / 11", which is the length of the song and not of
    // anything the other number was measuring. Two counters side by side are
    // read as the same kind of thing, and they now are — see
    // [`RunningPresentation::counter_in`].
    let counter = rp
        .counter_in(division)
        .map(|(slide, total)| format!("{slide} / {total}"));

    rsx! {
        div { class: "presenter-stream-head", onkeydown: keep_key_press,
            h4 { {t!("presenter.stream_preview").to_string()} }
            // The address, one click away rather than read off the options
            // panel and typed out again. It is what somebody at the front is
            // asked for — "where do I watch this?" — while the service is
            // running and the panel is two windows away.
            button {
                class: "outline secondary presenter-stream-copy",
                title: format!("{} ({watch_at})", t!("presenter.stream_copy").to_string()),
                aria_label: t!("presenter.stream_copy").to_string(),
                onclick: {
                    move |_| {
                        let watch_at = watch_at.clone();
                        async move {
                            copied.set(Some(crate::logic::clipboard::copy(&watch_at).await));
                            crate::logic::timer::sleep(std::time::Duration::from_secs(3)).await;
                            copied.set(None);
                        }
                    }
                },
                Icon { icon: FaCopy, width: 14, height: 14 }
            }
            match copied() {
                Some(true) => rsx! {
                    span { class: "stream-copied", {t!("presenter.stream_copied").to_string()} }
                },
                // Worth saying: a webview without clipboard access leaves the
                // operator clicking something that appears to do nothing.
                Some(false) => rsx! {
                    span { class: "stream-copy-failed", {t!("presenter.stream_copy_failed").to_string()} }
                },
                None => rsx! {},
            }
        }

        if differs {
            div {
                    class: "presentation-preview presenter-preview slide-scale slide-fitted",
                    style: "{measures}",
                    div {
                        class: "slide-scale-inner",
                        // Drawn the way the view's design says, which for a
                        // monitor design is its layout — this drew a single
                        // slide whatever the design was, so the operator was
                        // shown a plain slide while the phones showed a stage
                        // monitor. Every other preview in the program goes
                        // through the same component; this one had been
                        // missed. See [`DesignedPresentation`].
                        //
                        // Blacked out where the projection is: the phones go
                        // black with the wall, so a preview of them that did
                        // not would be showing the operator something nobody
                        // can see.
                        crate::components::monitor_view::DesignedPresentation {
                            running_presentation,
                            design: design,
                            role: PresentationRole::Follower,
                            contained: true,
                        }
                        if blacked_out {
                            div {
                                style: crate::components::presentation_components::BLACK_SCREEN_STYLE,
                            }
                        }
                    }
                    if let Some(counter) = counter {
                        div { style: "position: absolute; bottom: 8px; right: 8px; background: rgba(0, 0, 0, 0.6); color: white; padding: 2px 8px; border-radius: 4px; font-size: 0.9rem; z-index: 100;",
                            { counter }
                        }
                    }
            }
        } else {
            // Streaming, and showing what the wall shows. A second picture of
            // the slide already above would say nothing; that it is the same
            // picture is what there is to say.
            p { class: "presenter-stream-same",
                {t!("presenter.stream_same_as_projection").to_string()}
            }
        }
    }
}

/// Whether the presentation is being shared through a Cantara server, and the
/// server can be reached. A share that is not connected shows nobody anything.
fn is_shared_through_server() -> bool {
    crate::logic::server::session::status().is_some_and(|sharing| sharing.connected)
}

/// Where the stream can be watched, or `None` when none is being served.
///
/// Two places hold the answer and neither can be asked from the other. In
/// Cantara itself it is the handle on the helper process
/// ([`crate::logic::network_host::viewer_address`]); in a remote console it is
/// the helper's own record of what it is serving
/// ([`crate::logic::network_server::served_viewer_address`]), because that
/// console is running inside the helper and Cantara's handle is in the other
/// process entirely.
#[cfg(feature = "network")]
fn stream_address(host: ConsoleHost) -> Option<String> {
    if host == ConsoleHost::RemoteWindow {
        // What this computer streams is another presentation.
        None
    } else if host.is_remote() {
        crate::logic::network_server::served_viewer_address()
    } else {
        crate::logic::network_host::viewer_address()
    }
}

/// A build with no server in it has no stream to show. The web build's console
/// drives a second browser tab, which is not something anybody can be sent the
/// address of.
#[cfg(not(feature = "network"))]
fn stream_address(_host: ConsoleHost) -> Option<String> {
    None
}

/// Bottom control bar with navigation buttons, chapter jump dropdown, and black screen toggle
#[component]
fn PresenterControlBar(
    running_presentation: Signal<RunningPresentation>,
    on_quit: EventHandler<()>,
    #[props(default)] on_edit_selection: Option<EventHandler<()>>,
) -> Element {
    let rp = running_presentation.read();
    // The same count as the header's bar and the preview's corner. See
    // [`RunningPresentation::counter_in`].
    let (current_total, total_slides) = rp.counter_in(Division::Projection).unwrap_or((0, 0));
    let is_black = rp.is_black_screen;
    let current_chapter = rp.position.as_ref().map(|p| p.chapter()).unwrap_or(0);
    let chapters: Vec<(usize, String)> = rp
        .presentation
        .iter()
        .enumerate()
        .map(|(i, ch)| (i, ch.source_file.name.clone()))
        .collect();

    rsx! {
        footer { class: "presenter-control-bar",
            onkeydown: keep_key_press,
            div { class: "presenter-controls",
                button {
                    class: "secondary",
                    // The words are gone at this width, so the name has to be
                    // somewhere: `title` for a mouse, `aria_label` for a
                    // screen reader. Both are set at every width — the label
                    // an icon carries is the same one the word says.
                    title: t!("presenter.previous").to_string(),
                    aria_label: t!("presenter.previous").to_string(),
                    onclick: move |_| {
                        running_presentation.write().previous_slide();
                    },
                    span { class: "mobile-only",
                        Icon { icon: FaChevronLeft }
                    }
                    span { class: "desktop-only", {t!("presenter.previous").to_string()} }
                }
                span { class: "slide-counter", {format!("{current_total} / {total_slides}")} }
                button {
                    class: "secondary",
                    title: t!("presenter.next").to_string(),
                    aria_label: t!("presenter.next").to_string(),
                    onclick: move |_| {
                        running_presentation.write().next_slide();
                    },
                    span { class: "mobile-only",
                        Icon { icon: FaChevronRight }
                    }
                    span { class: "desktop-only", {t!("presenter.next").to_string()} }
                }
                // Chapter jump dropdown
                select {
                    class: "chapter-select",
                    // The arrow keys go through the list.
                    onkeydown: |event: Event<KeyboardData>| event.stop_propagation(),
                    onchange: move |evt| {
                        if let Ok(idx) = evt.value().parse::<usize>() {
                            running_presentation.write().jump_to(idx, 0);
                        }
                    },
                    for (idx , name) in chapters.iter() {
                        option { value: "{idx}", selected: *idx == current_chapter, {name.clone()} }
                    }
                }
                button {
                    class: if is_black { "contrast" } else { "outline secondary" },
                    title: t!("presenter.black_screen").to_string(),
                    aria_label: t!("presenter.black_screen").to_string(),
                    onclick: move |_| {
                        running_presentation.write().toggle_black_screen();
                    },
                    span { class: "mobile-only",
                        Icon { icon: FaEyeSlash }
                    }
                    span { class: "desktop-only", {t!("presenter.black_screen").to_string()} }
                }
                crate::components::sharing_components::ShareFromConsole {}
                if let Some(ref handler) = on_edit_selection {
                    button {
                        class: "outline secondary",
                        title: t!("presenter.edit_selection").to_string(),
                        aria_label: t!("presenter.edit_selection").to_string(),
                        onclick: {
                            let handler = *handler;
                            move |_| {
                                handler.call(());
                            }
                        },
                        span { class: "mobile-only",
                            Icon { icon: FaPenToSquare }
                        }
                        span { class: "desktop-only", {t!("presenter.edit_selection").to_string()} }
                    }
                }
                button {
                    class: "outline secondary",
                    title: t!("presenter.quit").to_string(),
                    aria_label: t!("presenter.quit").to_string(),
                    onclick: move |_| {
                        on_quit.call(());
                    },
                    span { class: "mobile-only",
                        Icon { icon: FaXmark }
                    }
                    span { class: "desktop-only", {t!("presenter.quit").to_string()} }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every verse has its staff once, at the slide it begins with, whether it
    /// is on one slide or on several.
    #[test]
    fn a_verse_has_its_notes_where_it_begins() {
        let running = crate::logic::fixtures::team_service();
        let mut chapter = running.presentation[0].clone();
        let shown = |staffs: &SlideStaffs| (staffs.0.is_some(), staffs.1.len());

        // The title, and two verses with a slide each.
        let staffs = staffs_of(&chapter, false);
        assert_eq!(staffs.len(), chapter.slides.len());
        assert_eq!(shown(&staffs[0]), (false, 0));
        assert_eq!(shown(&staffs[1]), (false, 1));
        assert_eq!(staffs.iter().filter(|staff| shown(staff).1 == 1).count(), 2);

        // The first verse on two slides: its staff stands over them.
        chapter.slides.insert(1, chapter.slides[1].clone());
        chapter.sung_parts.insert(1, chapter.sung_parts[1]);
        let staffs = staffs_of(&chapter, false);
        assert_eq!(shown(&staffs[1]), (true, 0));
        assert_eq!(shown(&staffs[2]), (false, 0));

        // The same as digits, if the settings say so.
        let digits = staffs_of(&chapter, true);
        for (staff, digits) in staffs.iter().zip(&digits) {
            assert_eq!(shown(staff), shown(digits));
            for abc in digits.0.iter().chain(&digits.1) {
                assert!(abc.as_ref().unwrap().starts_with("%%jianpu 4\n"));
            }
        }

        // Without a melody there is nothing to show.
        assert!(!chapter_has_notes(&running.presentation[1]));
        let staffs = staffs_of(&running.presentation[1], false);
        assert!(staffs.iter().all(|staff| shown(staff) == (false, 0)));
    }

    /// Switching between the text view and the overview must not rebuild the
    /// preview panel.
    ///
    /// This is the whole reason [`PresenterContent`] renders one tree with a
    /// flag in it rather than one tree per view. The console's `<video>`
    /// element lives inside that panel; a panel that is left out of a
    /// rendering is dropped, and an element that leaves the page stops
    /// playing. Switching to the overview used to stop the video the room was
    /// watching and switching back started it from the beginning.
    ///
    /// The panel is stood in for here by something that counts how often it is
    /// built: what is being tested is the shape of the tree, and the real
    /// panel needs a running presentation, a settings signal and a translation
    /// catalogue to render at all.
    #[test]
    fn switching_the_view_does_not_rebuild_the_preview() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static PREVIEW_BUILDS: AtomicUsize = AtomicUsize::new(0);
        static OVERVIEW_BUILDS: AtomicUsize = AtomicUsize::new(0);

        #[component]
        fn Preview(hidden: bool) -> Element {
            use_hook(|| PREVIEW_BUILDS.fetch_add(1, Ordering::Relaxed));
            rsx! {
                div { "preview, hidden: {hidden}" }
            }
        }

        #[component]
        fn TextPanel() -> Element {
            rsx! {
                div { "the words" }
            }
        }

        #[component]
        fn Overview() -> Element {
            use_hook(|| OVERVIEW_BUILDS.fetch_add(1, Ordering::Relaxed));
            rsx! {
                div { "the thumbnails" }
            }
        }

        // The signal that switches the view, handed back out of the tree so
        // that the test can throw it. A component's own state is the only
        // place a signal can be made, and this is what the view toggle in the
        // header writes to.
        thread_local! {
            static SWITCH: std::cell::Cell<Option<Signal<bool>>> =
                const { std::cell::Cell::new(None) };
        }

        // The shape `PresenterContent` has: the two views swap in one place,
        // and the preview stands after them in the same tree either way.
        #[component]
        fn Harness() -> Element {
            let switch = use_signal(|| false);
            SWITCH.with(|held| held.set(Some(switch)));
            let overview = switch();
            rsx! {
                main {
                    if overview {
                        Overview {}
                    } else {
                        TextPanel {}
                    }
                    Preview { hidden: overview }
                }
            }
        }

        let mut dom = VirtualDom::new(Harness);
        dom.rebuild_in_place();
        let mut switch = SWITCH
            .with(|held| held.get())
            .expect("the harness handed its switch out");

        assert_eq!(PREVIEW_BUILDS.load(Ordering::Relaxed), 1);
        assert_eq!(
            OVERVIEW_BUILDS.load(Ordering::Relaxed),
            0,
            "the text view is up"
        );

        // To the overview…
        dom.in_runtime(|| switch.set(true));
        dom.render_immediate(&mut dioxus::dioxus_vdom::NoOpMutations);

        assert_eq!(
            OVERVIEW_BUILDS.load(Ordering::Relaxed),
            1,
            "the overview replaced the text view, so the switch did happen"
        );
        assert_eq!(
            PREVIEW_BUILDS.load(Ordering::Relaxed),
            1,
            "the preview was built again — the video in it would have stopped"
        );

        // …and back.
        dom.in_runtime(|| switch.set(false));
        dom.render_immediate(&mut dioxus::dioxus_vdom::NoOpMutations);

        assert_eq!(
            PREVIEW_BUILDS.load(Ordering::Relaxed),
            1,
            "the preview survived the way back as well"
        );
    }

    /// …and the shape it replaced does not survive it, which is why the shape
    /// above is the shape it is.
    ///
    /// A tree per view is the obvious way to write two views, and it is what
    /// the console had. The preview is then in a different tree in each of
    /// them, so switching builds it again — and with it the `<video>` element
    /// several layers inside it, from the beginning of the file.
    #[test]
    fn a_tree_for_each_view_rebuilds_the_preview() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static PREVIEW_BUILDS: AtomicUsize = AtomicUsize::new(0);

        #[component]
        fn Preview() -> Element {
            use_hook(|| PREVIEW_BUILDS.fetch_add(1, Ordering::Relaxed));
            rsx! {
                div { "preview" }
            }
        }

        thread_local! {
            static SWITCH: std::cell::Cell<Option<Signal<bool>>> =
                const { std::cell::Cell::new(None) };
        }

        #[component]
        fn Harness() -> Element {
            let switch = use_signal(|| false);
            SWITCH.with(|held| held.set(Some(switch)));

            if switch() {
                rsx! {
                    main { class: "overview",
                        div { "the thumbnails" }
                        Preview {}
                    }
                }
            } else {
                rsx! {
                    main { class: "text",
                        div { "the words" }
                        Preview {}
                    }
                }
            }
        }

        let mut dom = VirtualDom::new(Harness);
        dom.rebuild_in_place();
        let mut switch = SWITCH
            .with(|held| held.get())
            .expect("the harness handed its switch out");
        assert_eq!(PREVIEW_BUILDS.load(Ordering::Relaxed), 1);

        dom.in_runtime(|| switch.set(true));
        dom.render_immediate(&mut dioxus::dioxus_vdom::NoOpMutations);

        assert_eq!(
            PREVIEW_BUILDS.load(Ordering::Relaxed),
            2,
            "this is the rebuild that stopped the video, and what the one tree above avoids"
        );
    }

    /// A remote console has to notice that the presentation ended, and that is
    /// a question of *how* it reads the presentations rather than what it does
    /// with the answer.
    ///
    /// The console asked with `peek`, which deliberately does not subscribe.
    /// That is right for a console in a window: it is told the presentation
    /// ended by its sync loop and closes. A remote console has no window to
    /// close and nowhere to navigate to — the page itself has to become the
    /// "nothing is running" screen, and a scope that never subscribed is never
    /// rendered again. What the operator saw was an ended presentation still
    /// on the page, arrows and all, for the rest of the service.
    ///
    /// Both shapes are built here, from the same signal, so that the one that
    /// does not work is on the record beside the one that does.
    #[test]
    fn a_console_that_peeks_never_notices_the_end() {
        thread_local! {
            static PRESENTATIONS: std::cell::Cell<Option<Signal<Vec<u8>>>> =
                const { std::cell::Cell::new(None) };
        }

        #[component]
        fn Peeking() -> Element {
            let running: Signal<Vec<u8>> = use_context();
            if running.peek().is_empty() {
                return rsx! { p { "nothing is running" } };
            }
            rsx! { p { "the console" } }
        }

        #[component]
        fn Reading() -> Element {
            let running: Signal<Vec<u8>> = use_context();
            if running.read().is_empty() {
                return rsx! { p { "nothing is running" } };
            }
            rsx! { p { "the console" } }
        }

        #[component]
        fn Harness() -> Element {
            // One presentation, as a console is opened onto.
            let running = use_context_provider(|| Signal::new(vec![1u8]));
            PRESENTATIONS.with(|held| held.set(Some(running)));
            rsx! {
                div { class: "peeking", Peeking {} }
                div { class: "reading", Reading {} }
            }
        }

        let mut dom = VirtualDom::new(Harness);
        dom.rebuild_in_place();
        assert_eq!(
            dioxus_ssr::render(&dom).matches("the console").count(),
            2,
            "both consoles are up while the presentation is running"
        );

        // The presentation ends — from the console itself, over the bridge, or
        // because the operator closed the projection. All three come to the
        // same thing here: the list is cleared.
        let mut running = PRESENTATIONS
            .with(|held| held.get())
            .expect("the harness handed its signal out");
        dom.in_runtime(|| running.set(Vec::new()));
        dom.render_immediate(&mut dioxus::dioxus_vdom::NoOpMutations);

        let html = dioxus_ssr::render(&dom);
        assert!(
            html.contains(r#"<div class="peeking"><p>the console</p></div>"#),
            "the peeking console still shows a presentation that has ended: {html}"
        );
        assert!(
            html.contains(r#"<div class="reading"><p>nothing is running</p></div>"#),
            "the reading console says so, which is what the remote console does: {html}"
        );
    }

    /// The bug this guards against: a notation slide showed nothing but "..."
    /// in the console, because the lyrics row that carries the words under the
    /// notes is flagged redundant and was being filtered out.
    #[test]
    fn test_redundant_rows_are_still_readable() {
        let rows = vec![
            SlideRow::notation("X:1\nK:C\nCDEF|", 4),
            SlideRow::lyrics(
                Some("de".to_string()),
                "Sei nicht stolz auf das, was du bist",
            )
            .also_shown_in_notation(),
        ];

        let lines = readable_rows(&rows);

        assert_eq!(lines, vec!["Sei nicht stolz auf das, was du bist"]);
    }

    /// ABC source is not something a moderator can read off a screen.
    #[test]
    fn test_notation_source_never_reaches_the_console() {
        let rows = vec![
            SlideRow::notation("X:1\nM:4/4\nK:G\nGABc|", 4),
            SlideRow::lyrics(Some("en".to_string()), "Amazing grace"),
        ];

        for line in readable_rows(&rows) {
            assert!(!line.contains("X:1"), "the ABC header leaked through");
            assert!(!line.contains("K:G"), "the ABC key leaked through");
        }
    }

    /// Every language stays, in the order the user asked for.
    #[test]
    fn test_every_language_is_listed_in_order() {
        let rows = vec![
            SlideRow::lyrics(Some("en".to_string()), "Amazing grace"),
            SlideRow::lyrics(Some("de".to_string()), "Erstaunliche Gnade"),
        ];

        assert_eq!(
            readable_rows(&rows),
            vec!["Amazing grace", "Erstaunliche Gnade"]
        );
    }

    #[test]
    fn test_blank_rows_are_dropped() {
        let rows = vec![
            SlideRow::lyrics(None, "   "),
            SlideRow::lyrics(None, "Sing to the Lord"),
        ];

        assert_eq!(readable_rows(&rows), vec!["Sing to the Lord"]);
    }

    /// The console draws the whole service: an operator wants to see what is
    /// coming, all of it.
    #[test]
    fn no_limit_shows_every_slide() {
        for overall in 0..20 {
            assert!(within_context(overall, 7, None));
        }
    }

    /// A monitor with room for a few lines shows the slides around this one.
    #[test]
    fn a_context_shows_that_many_slides_either_side() {
        assert!(!within_context(4, 7, Some(2)));
        assert!(within_context(5, 7, Some(2)));
        assert!(within_context(7, 7, Some(2)));
        assert!(within_context(9, 7, Some(2)));
        assert!(!within_context(10, 7, Some(2)));
    }

    /// The first slides of a service are the case this would get wrong.
    /// `current - context` on unsigned indices underflows to an enormous
    /// number, and the whole list would then be out of range — a stage monitor
    /// showing nothing at all for the opening song.
    #[test]
    fn the_beginning_of_the_service_does_not_underflow() {
        assert!(within_context(0, 0, Some(2)));
        assert!(within_context(1, 0, Some(2)));
        assert!(within_context(2, 0, Some(2)));
        assert!(!within_context(3, 0, Some(2)));
    }

    /// Zero context is only the slide that is up, which is a legitimate thing
    /// to want on a narrow monitor.
    #[test]
    fn no_context_at_all_shows_only_the_current_slide() {
        assert!(within_context(7, 7, Some(0)));
        assert!(!within_context(6, 7, Some(0)));
        assert!(!within_context(8, 7, Some(0)));
    }
}

/// The playback controls for a video on the current slide.
///
/// Shown where the operator is: in the presenter console when there is one, and
/// in the presentation window itself when there is not — a video nobody can
/// pause is not something to put in front of a congregation.
///
/// Every button writes to the running presentation rather than to an element,
/// so that the projection follows whatever is pressed here. See
/// [`crate::logic::states::VideoPlayback`].
#[component]
pub fn VideoControls(
    running_presentation: Signal<RunningPresentation>,
    /// Whether these are the console's footer controls rather than the ones
    /// under the live preview. The overview has no preview to sit under; see
    /// [`PresenterContent`].
    #[props(default)]
    footer: bool,
) -> Element {
    // Only when the slide that is up is a video.
    let is_video = use_memo(move || {
        matches!(
            running_presentation
                .read()
                .get_current_slide()
                .map(|slide| slide.slide_content),
            Some(SlideContent::Video(_))
        )
    });

    if !is_video() {
        return rsx! {};
    }

    let playback = running_presentation.read().video.clone();

    rsx! {
        PlaybackControls {
            playback,
            footer,
            on_command: move |command| running_presentation.write().video.apply(command),
        }
    }
}

/// The row of buttons itself, for whatever video is being operated.
///
/// Split from [`VideoControls`] because the detail view plays a video too, and
/// that one belongs to no running presentation — a file being looked at is not
/// a service. What is pressed is reported as a [`VideoCommand`] rather than
/// written to a state here, so the same controls serve both without knowing
/// which they are in.
#[component]
pub fn PlaybackControls(
    /// Where the playback stands: what the buttons draw themselves from.
    playback: VideoPlayback,
    /// What was pressed.
    on_command: EventHandler<VideoCommand>,
    /// Whether these are the console's footer controls rather than the ones
    /// under the live preview.
    #[props(default)]
    footer: bool,
) -> Element {
    use crate::components::icons::{
        FaPause, FaPlay, FaRotateLeft, FaRotateRight, FaVolumeHigh, FaVolumeXmark, Icon,
    };
    use crate::logic::video::clock;

    let duration = playback.duration;
    // Kept inside the scrubber's own range. A video reports its position a
    // little past its length as it ends, and a range input handed a value above
    // its maximum snaps the thumb to the start — the bar would jump back to
    // zero in the last moment of every video.
    //
    // Only once the length is known: before that there is nothing to clamp
    // against, and clamping to zero would peg the scrubber at the beginning.
    let position = if duration > 0.0 {
        playback.position.clamp(0.0, duration)
    } else {
        playback.position.max(0.0)
    };

    // How far through it is, as the filled part of the scrubber's track. A
    // range input draws one track in one colour, so the part that has been
    // played is painted in behind the thumb — which is what a player looks
    // like everywhere else, and what says at a glance how much is left.
    let played = if duration > 0.0 {
        (position / duration * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let volume_filled = (playback.volume.clamp(0.0, 1.0) * 100.0).round();

    rsx! {
        div {
            class: if footer { "video-controls video-controls-footer" } else { "video-controls" },
            // Its sliders move with the arrow keys, its buttons are pressed.
            onkeydown: |event: Event<KeyboardData>| {
                if SlideStep::of(&event.key()).is_some() {
                    event.stop_propagation();
                }
            },

            // The whole width, above everything else: this is the one control
            // that is aimed at rather than pressed, and a short one cannot be
            // aimed. Disabled until the length is known — a slider with no
            // range to it is a control that lies about what it can do.
            input {
                r#type: "range",
                class: "video-scrubber",
                style: "--played: {played}%;",
                min: "0",
                max: "{duration.max(0.1)}",
                step: "0.1",
                value: "{position}",
                disabled: duration <= 0.0,
                aria_label: t!("presenter.video.position").to_string(),
                oninput: move |event| {
                    if let Ok(seconds) = event.value().parse::<f64>() {
                        on_command.call(VideoCommand::Seek(seconds));
                    }
                },
            }

            div { class: "video-controls-row",

                // The transport, in the order and the shapes a player is
                // usually in: the two jumps either side of a round play button,
                // which is the one that is pressed most and the only one that
                // is filled.
                div { class: "video-transport",
                    button {
                        r#type: "button",
                        class: "video-skip",
                        aria_label: t!("presenter.video.back").to_string(),
                        title: t!("presenter.video.back").to_string(),
                        onclick: move |_| on_command.call(VideoCommand::Skip(-10.0)),
                        Icon { icon: FaRotateLeft, width: 15, height: 15 }
                        span { class: "video-skip-seconds", "10" }
                    }

                    button {
                        r#type: "button",
                        class: "video-play",
                        aria_label: if playback.playing {
                            t!("presenter.video.pause").to_string()
                        } else {
                            t!("presenter.video.play").to_string()
                        },
                        title: if playback.playing {
                            t!("presenter.video.pause").to_string()
                        } else {
                            t!("presenter.video.play").to_string()
                        },
                        onclick: move |_| on_command.call(VideoCommand::TogglePlay),
                        if playback.playing {
                            Icon { icon: FaPause, width: 16, height: 16 }
                        } else {
                            // A triangle looks left-heavy in a circle unless it
                            // is nudged the way it points.
                            span { class: "video-play-glyph",
                                Icon { icon: FaPlay, width: 16, height: 16 }
                            }
                        }
                    }

                    button {
                        r#type: "button",
                        class: "video-skip",
                        aria_label: t!("presenter.video.forward").to_string(),
                        title: t!("presenter.video.forward").to_string(),
                        onclick: move |_| on_command.call(VideoCommand::Skip(10.0)),
                        Icon { icon: FaRotateRight, width: 15, height: 15 }
                        span { class: "video-skip-seconds", "10" }
                    }
                }

                // Where it has got to, beside the buttons, as every player
                // writes it.
                span { class: "video-time",
                    span { class: "video-time-position", {clock(position)} }
                    span { class: "video-time-separator", " / " }
                    {clock(duration)}
                }

                // And the sound at the far end, which is where a hand goes
                // looking for it.
                div { class: "video-sound",
                    button {
                        r#type: "button",
                        class: "video-mute",
                        aria_pressed: playback.muted.to_string(),
                        aria_label: t!("presenter.video.mute").to_string(),
                        title: t!("presenter.video.mute").to_string(),
                        onclick: move |_| on_command.call(VideoCommand::ToggleMute),
                        if playback.muted {
                            Icon { icon: FaVolumeXmark, width: 16, height: 16 }
                        } else {
                            Icon { icon: FaVolumeHigh, width: 16, height: 16 }
                        }
                    }

                    input {
                        r#type: "range",
                        class: "video-volume",
                        style: "--played: {volume_filled}%;",
                        min: "0",
                        max: "1",
                        step: "0.05",
                        value: "{playback.volume}",
                        aria_label: t!("presenter.video.volume").to_string(),
                        oninput: move |event| {
                            if let Ok(volume) = event.value().parse::<f64>() {
                                on_command.call(VideoCommand::SetVolume(volume));
                            }
                        },
                    }
                }
            }
        }
    }
}
