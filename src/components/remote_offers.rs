//! Presentations of other computers, where they are offered: in the search
//! field that was given an address, and beside a running order whose
//! presentation is running. See [`crate::logic::remote`].

use dioxus::prelude::*;
use rust_i18n::t;

use crate::components::icons::{FaDisplay, FaSliders, FaUsers, Icon};
use crate::components::selection_components::search_ui::ResultPicker;
use crate::logic::remote::discover::{Found, TYPING, discover};
use crate::logic::remote::{Kind, Lock, Offer, address_of};
use crate::logic::settings::use_settings;

/// What a kind of view is called.
pub fn name_of(kind: Kind) -> String {
    match kind {
        Kind::Presentation(_) => t!("general.presentation"),
        Kind::Console => t!("presenter.title"),
        Kind::Team => t!("team.title"),
    }
    .to_string()
}

/// Opens an address outside this program, or in another tab of it.
pub fn open_in_browser(address: &str) {
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let _ = window.open_with_url_and_target(address, "_blank");
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(error) = webbrowser::open(address) {
        log::warn!("no browser opens {address}: {error}");
    }
}

/// Opens what was offered: in a window that draws it here where there are
/// windows, in the browser elsewhere.
pub fn open_offer(offer: Offer) {
    #[cfg(feature = "desktop")]
    if offer.lock != Lock::Login {
        super::window_host::open_remote_window(offer);
        return;
    }
    open_in_browser(&offer.browser_address());
}

/// Looks for a presentation whenever what is typed is the address of one.
pub fn use_remote_search(query: Signal<String>) -> Signal<Found> {
    let settings = use_settings();
    let mut found = use_signal(Found::default);
    // Counts what is typed, so that an answer to something else is not shown.
    let mut round = use_signal(|| 0_u64);
    use_effect(move || {
        let address = address_of(&query.read());
        round += 1;
        let this_round = *round.peek();
        let Some(address) = address else {
            if *found.peek() != Found::NoAddress {
                found.set(Found::NoAddress);
            }
            return;
        };
        found.set(Found::Looking);
        spawn(async move {
            crate::logic::timer::sleep(TYPING).await;
            if *round.peek() != this_round {
                return;
            }
            let instances = settings.peek().server_instances.clone();
            let answer = discover(address, instances).await;
            if *round.peek() == this_round {
                found.set(answer);
            }
        });
    });
    found
}

/// What the search found at an address, above what it found in the library.
#[component]
pub fn RemoteResults(picker: ResultPicker, active_result: Signal<usize>) -> Element {
    let said = match &*picker.remote.read() {
        Found::NoAddress => return rsx! {},
        Found::Offers(_) => None,
        Found::Looking => Some((t!("remote.looking"), true)),
        Found::Nothing => Some((t!("remote.nothing_here"), false)),
        Found::Unreachable => Some((t!("remote.unreachable"), false)),
    };
    rsx! {
        h3 { { t!("remote.headline").to_string() } }
        if let Some((said, busy)) = said {
            p { class: "search-remote-status", role: "status", aria_busy: busy, { said.to_string() } }
        }
        for (index , offer) in picker.remote.read().offers().iter().cloned().enumerate() {
            RemoteResult { key: "{offer.browser_address()}", picker, offer, index, is_active: index == active_result() }
        }
    }
}

#[component]
fn RemoteResult(picker: ResultPicker, offer: Offer, index: usize, is_active: bool) -> Element {
    let kind = name_of(offer.kind);
    let lock = match offer.lock {
        Lock::Open => None,
        Lock::Password => Some(t!("remote.password_needed").to_string()),
        Lock::Login => Some(t!("remote.login_needed").to_string()),
    };
    rsx! {
        div {
            class: if is_active { "search-result search-result-active" } else { "search-result" },
            div { class: "search-result-header",
                if index < 10 {
                    span { class: "search-result-shortcut",
                        { t!("search.result_number", number => (index + 1) % 10).to_string() }
                    }
                }
                span { class: "search-result-type", KindIcon { kind: offer.kind } }
                button {
                    r#type: "button",
                    class: "search-result-title search-remote-title",
                    // The field keeps the focus, see `SearchResults`.
                    tabindex: -1,
                    onclick: move |_| picker.take(index),
                    span { { kind } }
                    if !offer.name.is_empty() {
                        span { class: "search-remote-name", { offer.name.clone() } }
                    }
                }
                span { class: "muted", { offer.host().to_string() } }
            }
            if let Some(lock) = lock {
                small { class: "muted search-remote-lock", { lock } }
            }
        }
    }
}

#[component]
fn KindIcon(kind: Kind) -> Element {
    rsx! {
        match kind {
            Kind::Presentation(_) => rsx! { Icon { icon: FaDisplay } },
            Kind::Console => rsx! { Icon { icon: FaSliders } },
            Kind::Team => rsx! { Icon { icon: FaUsers } },
        }
    }
}

/// A button for each way to look at a presentation that is running.
#[component]
pub fn OfferButtons(
    offers: Vec<Offer>,
    #[props(default)] onopen: Option<EventHandler<()>>,
) -> Element {
    rsx! {
        div { class: "offer-buttons", role: "group",
            for offer in offers {
                button {
                    key: "{offer.browser_address()}",
                    r#type: "button",
                    class: "outline smaller-buttons",
                    title: name_of(offer.kind),
                    onclick: {
                        let offer = offer.clone();
                        move |event: Event<MouseData>| {
                            event.stop_propagation();
                            open_offer(offer.clone());
                            if let Some(onopen) = onopen {
                                onopen.call(());
                            }
                        }
                    },
                    KindIcon { kind: offer.kind }
                    " "
                    match offer.kind {
                        Kind::Presentation(_) => t!("remote.join").to_string(),
                        Kind::Console => t!("remote.control").to_string(),
                        Kind::Team => t!("team.title").to_string(),
                    }
                }
            }
        }
    }
}
