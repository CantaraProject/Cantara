//! The windows of a running service, drawn as part of the main window's tree.
//!
//! Dioxus 0.8 has one `VirtualDom` for the whole program. A window is no
//! longer a `VirtualDom` of its own that is handed to the desktop; it is a
//! [`Window`] component, and what it contains is rendered into a native window
//! instead of into the place it stands. The consequence that matters here is
//! that the contexts the windows used to be given by hand
//! (`with_root_context(settings)` and the like) are now simply inherited from
//! [`App`](crate::App), and that opening a window is no longer a call but a
//! state: a request in [`OpenWindows`], which [`WindowHost`] turns into a
//! `Window`.
//!
//! Closing is the same in reverse. A page that wants its window gone calls
//! `window().close()` as before; the desktop hands the request to the
//! component, [`WindowHost`] drops the request in `onclose`, and the native
//! window goes with the component.
//!
//! A closed presentation window also ends the service, which is what lets the
//! console notice and close too. That happens in `onclose` and not when the
//! component is dropped, because a component is dropped as well when a new
//! service *replaces* its window — and the presentations it would clear then
//! are already the new service's.

use crate::components::presentation_components::PresentationPage;
use crate::components::presentation_start::PresentationStart;
use crate::components::presenter_console_components::PresenterConsolePage;
use crate::components::selection_components::ShownView;
use crate::components::team_view::TeamViewPage;
use crate::logic::console_host::ConsoleHost;
use crate::logic::contexts::use_shared_presentations;
use crate::logic::live_windows::WindowTarget;
use crate::logic::remote::{Kind, Offer};
use dioxus::desktop::tao::window::WindowBuilder;
use dioxus::desktop::{Window, WindowConfig};
use dioxus::prelude::*;
use rust_i18n::t;

/// What a requested window shows.
#[derive(Clone, PartialEq, Debug)]
pub enum WindowPage {
    /// One of the settings' views, by its id — see [`ShownView`].
    View(uuid::Uuid),
    /// The presenter console, in a window of its own.
    Console,
    /// The team view.
    Team,
    /// A presentation that runs on another computer.
    Remote(Box<Offer>),
}

impl WindowPage {
    /// Whether it opens with the presentation of this computer.
    fn belongs_to_the_service(&self) -> bool {
        match self {
            WindowPage::View(_) | WindowPage::Console => true,
            WindowPage::Team | WindowPage::Remote(_) => false,
        }
    }
}

/// A window that has been asked for and not yet closed.
#[derive(Clone)]
pub struct WindowRequest {
    id: u64,
    pub target: WindowTarget,
    pub page: WindowPage,
    pub builder: WindowBuilder,
    /// The screen it was *put* on, as a [`screen_key`](crate::logic::screens::screen_key).
    /// Told to [`live_windows::remember`](crate::logic::live_windows::remember)
    /// by the window itself, as against the screen it happens to be over now.
    pub on: Option<String>,
    /// Whether the keys are to arrive here once it is open. Of the windows of
    /// one start, only one may say so.
    takes_the_keys: bool,
}

impl WindowRequest {
    pub fn new(
        target: WindowTarget,
        page: WindowPage,
        builder: WindowBuilder,
        on: Option<String>,
    ) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            target,
            page,
            builder,
            on,
            takes_the_keys: true,
        }
    }

    /// Opens the window without taking the focus from another one.
    pub fn in_the_background(mut self) -> Self {
        self.takes_the_keys = false;
        self.builder = self.builder.with_focused(false);
        self
    }
}

/// The windows that should be open. Provided by [`App`](crate::App).
#[derive(Clone, Copy)]
pub struct OpenWindows(pub Signal<Vec<WindowRequest>>);

impl OpenWindows {
    /// Asks for a window. One that is already open for the same
    /// [`WindowTarget`] is replaced, which is what a second start of the
    /// service during the first one's last seconds should mean.
    pub fn open(mut self, request: WindowRequest) {
        let mut windows = self.0.write();
        windows.retain(|open| open.target != request.target);
        windows.push(request);
    }

    /// Whether one of them shows the running presentation.
    pub fn show_the_presentation(self) -> bool {
        self.0
            .read()
            .iter()
            .any(|open| matches!(open.page, WindowPage::View(_)))
    }
}

/// Set by a presentation window that wants the presenter console shown in the
/// main window. Provided by [`App`](crate::App), and answered by the layout of
/// the routes, which has the router.
#[derive(Clone, Copy)]
pub struct ConsoleWanted(pub Signal<bool>);

/// Gives a window the theme the program already has.
///
/// On Linux, a window that comes without one asks the desktop portal, and the
/// whole program stands still until that answers or five seconds are over. A
/// portal that does not answer had a presentation of three windows take a
/// quarter of a minute to open. The main window has asked already, and what it
/// was told is in GTK's settings, which are the whole program's.
fn with_the_theme_there_is(builder: WindowBuilder) -> WindowBuilder {
    #[cfg(target_os = "linux")]
    if let Some(settings) = gtk::Settings::default() {
        use dioxus::desktop::tao::window::Theme;
        use gtk::prelude::GtkSettingsExt;

        return builder.with_theme(Some(if settings.is_gtk_application_prefer_dark_theme() {
            Theme::Dark
        } else {
            Theme::Light
        }));
    }
    builder
}

/// Draws a [`Window`] for every request in [`OpenWindows`]. Mounted once, at
/// the root, and never unmounted.
#[component]
pub fn WindowHost() -> Element {
    let mut windows = use_context::<OpenWindows>().0;
    let running_presentations = use_shared_presentations();
    let start = use_context::<PresentationStart>();

    rsx! {
        for request in windows.read().iter().cloned() {
            Window {
                key: "{request.id}",
                config: WindowConfig::new()
                    .with_custom_head(crate::logic::window_edits::HEAD.to_string())
                    .with_menu(None)
                    .with_disable_drag_drop_handler(true)
                    // Nothing in these windows takes a dropped file; it must
                    // not replace the page either.
                    .with_navigation_handler(crate::logic::file_drop::allow_navigation_without_adding)
                    .with_window(with_the_theme_there_is(request.builder.clone())),
                onclose: {
                    let id = request.id;
                    let ends_the_service = matches!(request.page, WindowPage::View(_));
                    let mut running_presentations = running_presentations;
                    move |_| {
                        windows.write().retain(|open| open.id != id);
                        // A presentation can end before any of its windows has
                        // said that it is there. Nobody would take the notice
                        // of the start away then, and until it gives up by
                        // itself the start button does nothing.
                        if !windows.peek().iter().any(|open| open.page.belongs_to_the_service()) {
                            start.opened();
                        }
                        if ends_the_service {
                            // `try_write` for the reason the page's own
                            // teardown on the web gives: this may run while the
                            // main window is going away.
                            if let Ok(mut presentations) = running_presentations.try_write() {
                                presentations.clear();
                            }
                        }
                    }
                },
                match request.page {
                    WindowPage::View(view) => rsx! {
                        ViewWindow {
                            view,
                            target: request.target,
                            on: request.on,
                            takes_the_keys: request.takes_the_keys,
                        }
                    },
                    WindowPage::Console => rsx! {
                        ConsoleWindow {
                            target: request.target,
                            on: request.on,
                            takes_the_keys: request.takes_the_keys,
                        }
                    },
                    WindowPage::Team => rsx! {
                        TeamWindow { target: request.target, on: request.on }
                    },
                    WindowPage::Remote(offer) => rsx! {
                        RemoteWindow { offer: *offer, target: request.target }
                    },
                }
            }
        }
    }
}

/// Puts the stylesheets and scripts every one of these windows needs into *its*
/// head.
///
/// `document::Link` and `document::Script` look like they do this, and in a
/// window of the old kind they did. In Dioxus 0.8 they remember the hrefs they
/// have inserted in a context of the whole `VirtualDom`, not of the window —
/// so everything [`App`](crate::App) registered for the main window counts as
/// done, the window's own `Link` is skipped, and the window comes up without
/// its stylesheet: no background, the wrong font, the web view's default
/// margin. The window's own document is asked directly instead, which has no
/// such memory.
///
/// `with_pico` is for the console and the team view. The console is drawn with
/// Pico everywhere else it appears — in the main window, which
/// [`App`](crate::App) styles, and over the network, where the page brings its
/// own copy — and was the one host without it. The presentation is not given
/// Pico: it styles `body`, and what the audience sees should not change because
/// a stylesheet for buttons was loaded behind it.
fn head_for_this_window(with_pico: bool) {
    let document = use_hook(dioxus::document::document);
    // After the render, as the document's own `create_link` does: the web view
    // is not there to be told anything until then.
    use_effect(move || {
        let pico = with_pico.then_some(crate::PICO_CSS);
        for href in pico.into_iter().chain([
            crate::MAIN_CSS,
            crate::components::presentation_components::PRESENTATION_CSS,
            crate::components::presenter_console_components::PRESENTER_CONSOLE_CSS,
            crate::components::jump_sidebar::JUMP_SIDEBAR_CSS,
            crate::components::monitor_view::MONITOR_VIEW_CSS,
            crate::components::team_view::TEAM_VIEW_CSS,
        ]) {
            document.create_head_element(
                "link",
                &[
                    ("rel", "stylesheet".to_string()),
                    ("href", href.to_string()),
                ],
                None,
            );
        }
        for src in [
            crate::components::presentation_components::PRESENTATION_JS,
            crate::components::presentation_components::SLIDE_FIT_JS,
            crate::components::presentation_components::MORPH_JS,
            crate::logic::pdf::PDF_VIEWER_JS,
            crate::logic::office::viewer::OFFICE_VIEWER_JS,
        ] {
            document.create_head_element("script", &[("src", src.to_string())], None);
        }
    });
}

/// Remembers the window this is drawn in, so that it can be moved later — see
/// [`crate::logic::live_windows`] and D5 of spec 0007.
fn remember_this_window(target: WindowTarget, on: Option<String>) {
    use_hook(|| crate::logic::live_windows::remember(target, &dioxus::desktop::window(), on));
    #[cfg(target_os = "linux")]
    {
        let window = use_hook(|| std::rc::Rc::downgrade(&dioxus::desktop::window()));
        use_drop(move || {
            if let Some(window) = window.upgrade() {
                crate::logic::web_view_release::release(&window);
            }
        });
    }
}

/// Has a presentation window fill its screen if it was given one, or if the
/// settings want that of all of them.
#[cfg(target_os = "macos")]
fn fill_the_screen(was_given_one: bool) {
    use crate::logic::whole_screen;

    let settings = crate::logic::settings::use_settings();
    let window = use_hook(|| {
        let window = dioxus::desktop::window();
        if was_given_one || settings.peek().always_start_fullscreen {
            whole_screen::fill_this(&window);
        }
        std::rc::Rc::downgrade(&window)
    });
    use_drop(move || {
        if let Some(window) = window.upgrade() {
            whole_screen::closed(&window);
        }
    });
}

#[component]
fn ViewWindow(
    view: uuid::Uuid,
    target: WindowTarget,
    on: Option<String>,
    takes_the_keys: bool,
) -> Element {
    // Which of the settings' views this window is drawing.
    use_context_provider(|| ShownView(view));
    head_for_this_window(false);
    #[cfg(target_os = "macos")]
    fill_the_screen(on.is_some());
    remember_this_window(target, on);
    say_that_it_is_there(takes_the_keys);
    rsx! { PresentationPage {} }
}

/// Takes the notice of a starting presentation away once this window's page
/// answers, which it does when it has been loaded and drawn into, and has the
/// keys arrive here if they are to.
///
/// A new window does not have them by itself everywhere, and the web view in it
/// is something the focus has to be given to once more. Inside the page, the
/// presentation and the console ask for it themselves.
fn say_that_it_is_there(takes_the_keys: bool) {
    let start = use_context::<PresentationStart>();
    use_future(move || async move {
        crate::logic::window_edits::ask("return true;").await;
        start.opened();
        if takes_the_keys {
            take_the_keys();
        }
    });
}

fn take_the_keys() {
    let window = dioxus::desktop::window();
    window.set_focus();
    if let Err(error) = window.webview.focus() {
        log::warn!("the keys do not arrive in the new window: {error}");
    }
}

/// Whether the presentation in the window of `view` is the one whose size the
/// others are laid out for.
///
/// Exactly one is. Windows on screens of different sizes that all reported
/// theirs took turns in changing it, and everything was drawn again each time.
/// It is the reference view, or the first one open where that has no window.
pub fn sets_the_layout(view: uuid::Uuid) -> bool {
    let Some(windows) = try_consume_context::<OpenWindows>() else {
        return true;
    };
    let windows = windows.0.peek();
    let open: Vec<uuid::Uuid> = windows
        .iter()
        .filter_map(|window| match window.page {
            WindowPage::View(view) => Some(view),
            _ => None,
        })
        .collect();
    let reference = crate::logic::settings::try_settings()
        .and_then(|settings| settings.peek().reference_view().map(|view| view.id));
    reference
        .filter(|reference| open.contains(reference))
        .or(open.first().copied())
        .is_none_or(|chosen| chosen == view)
}

#[component]
fn ConsoleWindow(target: WindowTarget, on: Option<String>, takes_the_keys: bool) -> Element {
    crate::logic::translations::use_page_language();
    // Which console this is. Without it the console would take itself for the
    // routed one and navigate a router that is not there. See
    // [`crate::logic::console_host`].
    use_context_provider(|| ConsoleHost::SeparateWindow);
    head_for_this_window(true);
    remember_this_window(target, on);
    say_that_it_is_there(takes_the_keys);
    rsx! { PresenterConsolePage {} }
}

/// Opens the team view, or brings the one that is open to the front.
///
/// Beside the main window and not over the whole screen: it is for reading
/// along at this computer, not for the room.
pub fn open_team_window() {
    if crate::logic::live_windows::focus(WindowTarget::TeamView) {
        return;
    }
    let builder = WindowBuilder::new()
        .with_title(format!("Cantara – {}", t!("team.title")))
        .with_inner_size(dioxus::desktop::tao::dpi::LogicalSize::new(1100.0, 800.0));
    consume_context::<OpenWindows>().open(WindowRequest::new(
        WindowTarget::TeamView,
        WindowPage::Team,
        builder,
        None,
    ));
}

#[component]
fn TeamWindow(target: WindowTarget, on: Option<String>) -> Element {
    crate::logic::translations::use_page_language();
    head_for_this_window(true);
    remember_this_window(target, on);
    crate::app_hooks::use_system_theme();
    rsx! { TeamViewPage {} }
}

/// Opens a window for a presentation of another computer, or brings the one
/// that is open to the front.
pub fn open_remote_window(offer: Offer) {
    let target = WindowTarget::Remote(offer.id());
    if crate::logic::live_windows::focus(target) {
        return;
    }
    let builder = WindowBuilder::new()
        .with_title(crate::components::remote_window::title_of(&offer))
        .with_inner_size(dioxus::desktop::tao::dpi::LogicalSize::new(1280.0, 800.0));
    consume_context::<OpenWindows>().open(WindowRequest::new(
        target,
        WindowPage::Remote(Box::new(offer)),
        builder,
        None,
    ));
}

#[component]
fn RemoteWindow(offer: Offer, target: WindowTarget) -> Element {
    crate::logic::translations::use_page_language();
    // As in the windows of this program's own presentation: the slides look the
    // way they do on the other computer, without a stylesheet for buttons.
    head_for_this_window(!matches!(offer.kind, Kind::Presentation(_)));
    remember_this_window(target, None);
    crate::app_hooks::use_system_theme();
    use_future(|| async {
        crate::logic::window_edits::ask("return true;").await;
        take_the_keys();
    });
    rsx! { crate::components::remote_window::RemotePresentation { offer } }
}
