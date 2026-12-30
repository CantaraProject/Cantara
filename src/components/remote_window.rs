//! A presentation of another computer, drawn in a window of this one.
//!
//! There is nothing here that draws a slide: the presentation, the console and
//! the team view are the ones this program has. They are given the
//! presentation of the other computer in place of its own, and what somebody
//! changes in the console goes there. See [`crate::logic::remote`].

use dioxus::prelude::*;
use futures_util::StreamExt;
use rust_i18n::t;

use crate::components::presentation_components::{PresentationPage, VideoElsewhere, WatchOnly};
use crate::components::presenter_console_components::PresenterConsolePage;
use crate::components::remote_offers::{name_of, open_in_browser};
use crate::components::team_view::TeamView;
use crate::logic::console_host::ConsoleHost;
use crate::logic::contexts::SharedPresentations;
use crate::logic::remote::connection::{Answer, Connection, News, Status, log_in};
use crate::logic::remote::{Kind, Offer};
use crate::logic::states::RunningPresentation;

/// What a window with it is called.
pub fn title_of(offer: &Offer) -> String {
    let kind = name_of(offer.kind);
    if offer.name.is_empty() {
        format!("{kind} – {}", offer.host())
    } else {
        format!("{} – {kind}", offer.name)
    }
}

#[component]
pub fn RemotePresentation(offer: Offer) -> Element {
    // In place of the program's own, for everything below.
    let mut presentations = use_context_provider(|| SharedPresentations(Signal::new(Vec::new()))).0;
    let mut status = use_signal(|| Status::Connecting);
    let mut media_generation = use_signal(|| 0_u32);
    let mut connection: Signal<Option<Connection>> = use_signal(|| None);
    // The presentation as the other side was last told it or told us, so that
    // only what was changed here is told.
    let mut agreed: Signal<Option<RunningPresentation>> = use_signal(|| None);

    let mut following = {
        let offer = offer.clone();
        use_future(move || {
            let offer = offer.clone();
            async move {
                let (sender, mut events) = futures_channel::mpsc::unbounded();
                status.set(Status::Connecting);
                connection.set(Some(Connection::open(offer.clone(), sender)));
                while let Some(event) = events.next().await {
                    match event {
                        News::Presentation(now) => {
                            let now = now.map(|now| *now);
                            agreed.set(now.clone());
                            presentations.set(now.into_iter().collect());
                        }
                        // The presentation draws every slide as it comes to it;
                        // the others show all of them at once.
                        News::Arrived { on_screen }
                            if on_screen || !matches!(offer.kind, Kind::Presentation(_)) =>
                        {
                            media_generation += 1;
                        }
                        News::Arrived { .. } => {}
                        News::Status(now) => {
                            if now.is_final() {
                                presentations.write().clear();
                            }
                            status.set(now);
                        }
                    }
                }
            }
        })
    };

    let controls = offer.kind == Kind::Console;
    use_effect(move || {
        let here = presentations.read().first().cloned();
        let (Some(here), Some(before)) = (here, agreed.peek().clone()) else {
            return;
        };
        if !controls || here == before {
            return;
        }
        if let Some(connection) = &*connection.peek() {
            connection.changed(before, here.clone());
        }
        agreed.set(Some(here));
    });

    let retry = move |()| following.restart();
    let now = status();
    if now == Status::Password {
        return rsx! { PasswordForm { offer, onwelcome: retry } };
    }
    if now.is_final() || presentations.read().is_empty() {
        return rsx! { NothingToShow { offer, status: now, onretry: retry } };
    }
    // A picture that arrived after its slide was drawn needs the slide drawn
    // again, and the same slide in the same place is not. Two different
    // wrappers, taking turns, make it a different place.
    let page = rsx! {
        match offer.kind {
            Kind::Presentation(_) => rsx! { WatchedPresentation {} },
            Kind::Console => rsx! { ConsoleElsewhere {} },
            Kind::Team => rsx! { TeamView { media_generation: media_generation() } },
        }
    };
    let drawn_again = offer.kind != Kind::Team && media_generation() % 2 == 1;
    rsx! {
        // Not over the slides: what is in front of an audience stays as it is.
        if now == Status::Interrupted && !matches!(offer.kind, Kind::Presentation(_)) {
            p { class: "remote-interrupted", role: "status",
                { t!("remote.interrupted").to_string() }
            }
        }
        if drawn_again {
            section { class: "remote-page", {page} }
        } else {
            div { class: "remote-page", {page} }
        }
    }
}

/// The presentation as the room sees it.
#[component]
fn WatchedPresentation() -> Element {
    use_context_provider(|| WatchOnly);
    use_context_provider(|| VideoElsewhere { audible: true });
    rsx! { PresentationPage {} }
}

/// The console. Its videos are silent: they are heard where they are shown.
#[component]
fn ConsoleElsewhere() -> Element {
    use_context_provider(|| ConsoleHost::RemoteWindow);
    use_context_provider(|| VideoElsewhere { audible: false });
    rsx! { PresenterConsolePage {} }
}

/// What the window says while there is no presentation in it.
#[component]
fn NothingToShow(offer: Offer, status: Status, onretry: EventHandler<()>) -> Element {
    let said = match status {
        Status::Connecting => t!("remote.connecting"),
        Status::Connected => t!("selection.server_share_waiting"),
        Status::Interrupted => t!("remote.interrupted"),
        Status::Ended => t!("remote.ended"),
        Status::Login => t!("remote.login_needed"),
        Status::Password => t!("remote.password_needed"),
        Status::NotAllowed => t!("remote.not_allowed"),
        Status::Unreadable => t!("remote.unreadable"),
    };
    let address = offer.browser_address();
    rsx! {
        main { class: "container remote-notice",
            h3 { { title_of(&offer) } }
            p {
                role: "status",
                aria_busy: if status.is_final() { "false" } else { "true" },
                { said.to_string() }
            }
            if status.is_final() {
                div { class: "remote-notice-actions",
                    button { onclick: move |_| onretry.call(()), { t!("remote.retry").to_string() } }
                    button {
                        class: "secondary",
                        onclick: move |_| open_in_browser(&address),
                        { t!("remote.open_in_browser").to_string() }
                    }
                }
            }
        }
    }
}

/// Asks for the password of a presentation in the local network.
#[component]
fn PasswordForm(offer: Offer, onwelcome: EventHandler<()>) -> Element {
    let mut password = use_signal(String::new);
    let mut asking = use_signal(|| false);
    let mut answer: Signal<Option<Answer>> = use_signal(|| None);
    let problem = answer().and_then(|answer| {
        Some(match answer {
            Answer::Welcome => return None,
            Answer::Wrong => t!("remote.wrong_password").to_string(),
            Answer::TooMany => t!("remote.too_many_attempts").to_string(),
            Answer::Unreachable => t!("remote.unreachable").to_string(),
        })
    });
    let title = title_of(&offer);
    rsx! {
        main { class: "container remote-notice",
            h3 { { title } }
            form {
                onsubmit: move |event: FormEvent| {
                    event.prevent_default();
                    let offer = offer.clone();
                    async move {
                        if asking() {
                            return;
                        }
                        asking.set(true);
                        let given = password.peek().clone();
                        let said = log_in(&offer, &given).await;
                        asking.set(false);
                        answer.set(Some(said));
                        if said == Answer::Welcome {
                            onwelcome.call(());
                        }
                    }
                },
                label {
                    { t!("remote.password_needed").to_string() }
                    input {
                        r#type: "password",
                        autofocus: true,
                        aria_invalid: if problem.is_some() { "true" },
                        value: "{password}",
                        oninput: move |event| password.set(event.value()),
                        onmounted: move |event: Event<MountedData>| async move {
                            let _ = event.set_focus(true).await;
                        },
                    }
                    if let Some(problem) = problem.clone() {
                        small { role: "alert", { problem } }
                    }
                }
                button { r#type: "submit", aria_busy: asking(), disabled: asking(),
                    { t!("remote.connect").to_string() }
                }
            }
        }
    }
}
