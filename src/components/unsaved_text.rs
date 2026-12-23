//! Asking before unsaved text is lost.
//!
//! [`may_leave`] stands in front of everything that takes the editor of the
//! detail view away; [`UnsavedTextGuard`] does the same for closing the
//! window, or the tab.

use dioxus::prelude::*;
use rust_i18n::t;

use crate::components::dialogs::confirm_box;
use crate::logic::unsaved::UNSAVED;

rust_i18n::i18n!("locales", fallback = "en");

/// Whether the editor may be left: because nothing in it is unsaved, or
/// because the user says that what is can go.
pub async fn may_leave() -> bool {
    let Some(name) = UNSAVED.peek().as_ref().map(|unsaved| unsaved.name.clone()) else {
        return true;
    };
    let leave = confirm_box(t!("detail.discard_unsaved", name = name).to_string()).await;
    if leave {
        *UNSAVED.write() = None;
    }
    leave
}

/// Keeps the window open while there is unsaved text, and asks.
#[cfg(feature = "desktop")]
#[component]
pub fn UnsavedTextGuard() -> Element {
    use dioxus::desktop::tao::event::{Event as WryEvent, WindowEvent};
    use dioxus::desktop::{WindowCloseBehaviour, use_wry_event_handler, window};

    // A window cannot be asked to stay. It can be told to hide instead of
    // closing, which it is as soon as there is something to lose, and is then
    // shown again with the question in it.
    let anything_unsaved = use_memo(|| UNSAVED.read().is_some());
    use_effect(move || {
        window().set_close_behavior(if anything_unsaved() {
            WindowCloseBehaviour::WindowHides
        } else {
            WindowCloseBehaviour::WindowCloses
        });
    });

    let mut asked_to_close = use_signal(|| 0u32);
    let main_window = window().id();
    use_wry_event_handler(move |event, _| {
        if let WryEvent::WindowEvent {
            window_id,
            event: WindowEvent::CloseRequested,
            ..
        } = event
            && *window_id == main_window
            && UNSAVED.peek().is_some()
        {
            asked_to_close += 1;
        }
    });
    use_effect(move || {
        if asked_to_close() == 0 {
            return;
        }
        window().set_visible(true);
        spawn(async move {
            if may_leave().await {
                window().set_close_behavior(WindowCloseBehaviour::WindowCloses);
                window().close();
            }
        });
    });

    rsx! {}
}

/// Has the browser ask before the page goes. The words are the browser's; a
/// page may only say that there is a question.
#[cfg(target_arch = "wasm32")]
#[component]
pub fn UnsavedTextGuard() -> Element {
    let anything_unsaved = use_memo(|| UNSAVED.read().is_some());
    use_effect(move || {
        let handler = if anything_unsaved() {
            "function (event) { event.preventDefault(); event.returnValue = true; }"
        } else {
            "null"
        };
        let _ = document::eval(&format!("window.onbeforeunload = {handler};"));
    });

    rsx! {}
}

/// Android puts an app away without asking it.
#[cfg(not(any(feature = "desktop", target_arch = "wasm32")))]
#[component]
pub fn UnsavedTextGuard() -> Element {
    rsx! {}
}
