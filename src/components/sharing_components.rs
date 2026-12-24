//! Sharing the presentation: in the local network, and through a Cantara
//! server.
//!
//! Both do the same for the people in front of the other devices, so both are
//! operated the same way: one card each, side by side, with switches for what
//! is shared and the addresses below. What belongs to every presentation, such
//! as passwords, is in the settings, where the two are side by side as well —
//! see [`NetworkSettings`]. Whether *this* presentation is shared is decided
//! here and forgotten afterwards.

use dioxus::prelude::*;
use rust_i18n::t;
use std::time::Duration;
use uuid::Uuid;

use crate::components::icons::{FaCloud, FaLaptop, Icon};
use crate::logic::server::{ServerInstance, client_for, session};
use crate::logic::settings::{Settings, use_settings};

rust_i18n::i18n!("locales", fallback = "en");

/// Whether this build can log in to servers. The page on the web without a
/// server cannot, and the one a server delivers is logged in there.
const HAS_SERVERS: bool = cfg!(any(not(target_arch = "wasm32"), feature = "server-client"));

/// The part of the presentation options that is about other devices.
///
/// Folded away, because most services need none of it — unless something is
/// being shared, which nobody should have to go looking for.
#[component]
pub fn SharePanel() -> Element {
    let open_at_first = use_hook(is_sharing);
    if !HAS_SERVERS {
        return rsx! {};
    }
    rsx! {
        details {
            id: "other-devices",
            class: "share-panel",
            open: open_at_first,
            onkeydown: super::selection_components::keep_key_press,
            summary { { t!("selection.share_headline").to_string() } }
            div { class: "share-columns",
                LocalShareCard {}
                ServerShareCard {}
            }
        }
    }
}

/// Whether the presentation is being offered to another device right now.
pub fn is_sharing() -> bool {
    #[cfg(feature = "network")]
    if crate::logic::network_host::is_viewer_enabled() {
        return true;
    }
    #[cfg(feature = "desktop")]
    if crate::logic::network_host::is_console_enabled() {
        return true;
    }
    session::status().is_some()
}

/// One of the two ways to reach other devices, in the options and in the
/// settings.
#[component]
fn NetworkCard(server: bool, description: Option<String>, children: Element) -> Element {
    rsx! {
        article { class: "share-card",
            header {
                if server {
                    Icon { icon: FaCloud, width: 16, height: 16 }
                    strong { { t!("settings.network_server").to_string() } }
                } else {
                    Icon { icon: FaLaptop, width: 16, height: 16 }
                    strong { { t!("settings.network_local").to_string() } }
                }
            }
            if let Some(description) = description {
                p { class: "muted", { description } }
            }
            {children}
        }
    }
}

/// Called before sharing starts — see [`Settings::ensure_network_view`].
fn ensure_network_view(mut settings: Signal<Settings>) {
    if settings.write().ensure_network_view() {
        settings.read().save();
    }
}

/// What the address of each of [`Settings::network_views`] is called: by the
/// name of the view where there are several to tell apart.
fn watch_labels(settings: &Settings) -> Vec<String> {
    let views = settings.network_views();
    let several = views.len() > 1;
    views
        .iter()
        .map(|(view, _)| match several {
            true => t!("selection.share_watch_address_of", view = view.name).to_string(),
            false => t!("selection.share_watch_address").to_string(),
        })
        .collect()
}

/// Where a view is watched in the local network. The bare address stays
/// without a slash at its end.
pub fn address_of_view(address: &str, path: &str) -> String {
    format!("{address}{}", path.trim_end_matches('/'))
}

#[component]
fn ShareSwitch(
    label: String,
    checked: bool,
    /// While it is being switched on. The switch stays where it was put and
    /// comes back by itself if that fails.
    busy: bool,
    onchange: EventHandler<bool>,
) -> Element {
    rsx! {
        label { class: "share-switch",
            input {
                r#type: "checkbox",
                role: "switch",
                checked: checked || busy,
                disabled: busy,
                aria_busy: if busy { "true" } else { "false" },
                onchange: move |event| onchange.call(event.checked()),
            }
            { label }
        }
    }
}

/// An address to pass on. A click copies it.
#[component]
fn ShareAddress(label: String, address: String) -> Element {
    let mut copied: Signal<Option<bool>> = use_signal(|| None);
    let for_copy = address.clone();
    rsx! {
        div { class: "share-address",
            small { { label } }
            code {
                class: "stream-address",
                // With the address in it, because a screen reader says the title
                // instead of the text.
                title: format!("{address} – {}", t!("selection.share_copy_hint")),
                onclick: move |_| {
                    let address = for_copy.clone();
                    spawn(async move {
                        copied.set(Some(crate::logic::clipboard::copy(&address).await));
                        crate::logic::timer::sleep(Duration::from_secs(3)).await;
                        copied.set(None);
                    });
                },
                "{address}"
            }
            match copied() {
                Some(true) => rsx! { span { class: "stream-copied", { t!("selection.share_copied").to_string() } } },
                Some(false) => rsx! { span { class: "stream-copy-failed", { t!("selection.share_copy_failed").to_string() } } },
                None => rsx! {},
            }
        }
    }
}

#[component]
fn ShareFailure(reason: Option<String>) -> Element {
    match reason {
        Some(reason) => rsx! {
            p { class: "stream-copy-failed", role: "alert",
                { t!("selection.share_failed", reason = reason).to_string() }
            }
        },
        None => rsx! {},
    }
}

// ── The local network ────────────────────────────────────────────────────────

/// What is shared in the local network at the moment, as the server says.
#[cfg(feature = "network")]
#[derive(Clone, PartialEq, Default)]
struct LocalShare {
    watching: bool,
    watch_addresses: Vec<String>,
    #[cfg(feature = "desktop")]
    controlling: bool,
    #[cfg(feature = "desktop")]
    control_addresses: Vec<String>,
    #[cfg(feature = "desktop")]
    consoles: usize,
}

#[cfg(feature = "network")]
impl LocalShare {
    /// Shared, but at no address anybody could open.
    fn is_out_of_reach(&self) -> bool {
        #[cfg(feature = "desktop")]
        if self.controlling && self.control_addresses.is_empty() {
            return true;
        }
        self.watching && self.watch_addresses.is_empty()
    }

    fn now() -> Self {
        use crate::logic::network_host;
        LocalShare {
            watching: network_host::is_viewer_enabled(),
            watch_addresses: network_host::viewer_addresses(),
            #[cfg(feature = "desktop")]
            controlling: network_host::is_console_enabled(),
            #[cfg(feature = "desktop")]
            control_addresses: network_host::console_addresses(),
            #[cfg(feature = "desktop")]
            consoles: network_host::connected(),
        }
    }
}

/// Starts the network server off the thread the window is drawn on.
///
/// It is waited for until it says it is serving, which takes up to fifteen
/// seconds when something is wrong (see [`crate::logic::network_host`]). The
/// window would stand still for as long.
///
/// A plain thread rather than `spawn_blocking`, which panics where there is no
/// runtime. A thread that panics drops the sending end, which arrives here as
/// the channel closing.
#[cfg(feature = "network")]
async fn starting_a_helper<F>(start: F) -> Result<String, String>
where
    F: FnOnce() -> Result<String, String> + Send + 'static,
{
    let (tell, told) = futures_channel::oneshot::channel();
    std::thread::Builder::new()
        .name("cantara-network-switch".to_string())
        .spawn(move || {
            // Nobody left to tell is not a failure: the panel was closed while
            // the server was starting, and it is running either way.
            let _ = tell.send(start());
        })
        .map_err(|error| error.to_string())?;

    told.await
        .unwrap_or_else(|_| Err("the network server was lost while starting".to_string()))
}

#[cfg(feature = "network")]
#[component]
fn LocalShareCard() -> Element {
    use crate::logic::network_host;

    let settings = use_settings();
    // Asked of the server rather than remembered: this panel is built and
    // thrown away as the user moves about, and the server is not.
    let mut share = use_signal(LocalShare::now);
    let mut failure: Signal<Option<String>> = use_signal(|| None);
    let mut starting_to_watch = use_signal(|| false);
    // Bumped so that the publisher in `App` sends the presentation as it
    // stands. Switching this on is not a change to the presentation, and a
    // viewer should not have to wait for the next slide.
    let mut stream_generation: Signal<u64> = crate::logic::contexts::use_stream_generation();

    // The addresses change when the device joins another network.
    use_future(move || async move {
        loop {
            crate::logic::timer::sleep(Duration::from_secs(1)).await;
            let now = LocalShare::now();
            if *share.peek() != now {
                share.set(now);
            }
        }
    });

    let watch = move |wanted: bool| {
        failure.set(None);
        if !wanted {
            network_host::disable_viewer();
            share.set(LocalShare::now());
            stream_generation += 1;
            return;
        }
        ensure_network_view(settings);
        let stream = settings.read().stream.clone();
        let views = settings.read().served_views();
        starting_to_watch.set(true);
        spawn(async move {
            let started = starting_a_helper(move || {
                network_host::enable_viewer(stream.port, stream.password, views)
            })
            .await;
            failure.set(started.err());
            share.set(LocalShare::now());
            starting_to_watch.set(false);
            stream_generation += 1;
        });
    };

    let shown = share();
    // Every view at every address of this device, one view after the other.
    let watching: Vec<(String, String)> = watch_labels(&settings.read())
        .into_iter()
        .zip(settings.read().served_views())
        .flat_map(|(label, view)| {
            shown
                .watch_addresses
                .iter()
                .map(|address| (label.clone(), address_of_view(address, &view.path)))
                .collect::<Vec<_>>()
        })
        .collect();

    rsx! {
        NetworkCard {
            server: false,
            ShareSwitch {
                label: t!("selection.share_watch").to_string(),
                checked: shown.watching,
                busy: starting_to_watch(),
                onchange: watch,
            }
            for (label , address) in watching {
                ShareAddress { key: "{address}", label, address }
            }
            LocalControlSwitch { share, failure }
            if shown.is_out_of_reach() {
                p { class: "stream-copy-failed", { t!("selection.share_no_network").to_string() } }
            }
            ShareFailure { reason: failure() }
        }
    }
}

/// Controlling the presentation from a browser in the local network.
#[cfg(feature = "desktop")]
#[component]
fn LocalControlSwitch(share: Signal<LocalShare>, failure: Signal<Option<String>>) -> Element {
    use crate::logic::network_host;

    let mut share = share;
    let mut failure = failure;
    let settings = use_settings();
    let mut starting = use_signal(|| false);
    // Handed over as soon as the console is on, for the reason the generation
    // is bumped above.
    let running_presentations = crate::logic::contexts::use_shared_presentations();
    let without_password = use_memo(move || settings.read().stream.remote_password.is_empty());

    let control = move |wanted: bool| {
        failure.set(None);
        if !wanted {
            network_host::disable_console();
            share.set(LocalShare::now());
            return;
        }
        let stream = settings.read().stream.clone();
        starting.set(true);
        spawn(async move {
            let started = starting_a_helper(move || {
                network_host::enable_console(stream.port, stream.remote_password)
            })
            .await;
            if started.is_ok() {
                network_host::publish(running_presentations.read().first());
            }
            failure.set(started.err());
            share.set(LocalShare::now());
            starting.set(false);
        });
    };

    let shown = share();
    rsx! {
        ShareSwitch {
            label: t!("selection.share_control").to_string(),
            checked: shown.controlling,
            busy: starting(),
            onchange: control,
        }
        // Here as well as in the settings, and before the console is on: it is
        // decided together with switching it on.
        ControlPassword { label: t!("selection.share_control_password").to_string() }
        if shown.controlling && without_password() {
            small { class: "muted", { t!("selection.share_control_without_password").to_string() } }
        }
        for address in shown.control_addresses.clone() {
            ShareAddress {
                key: "{address}",
                label: t!("selection.share_control_address").to_string(),
                address,
            }
        }
        if shown.controlling {
            small { class: "muted",
                { t!("selection.share_controlling_devices", count = shown.consoles).to_string() }
            }
        }
    }
}

/// The password of the console in the local network. A change applies at once,
/// also to the devices that have the console open.
#[cfg(feature = "desktop")]
#[component]
fn ControlPassword(label: String, help: Option<String>) -> Element {
    let mut settings = use_settings();
    let password = use_memo(move || settings.read().stream.remote_password.clone());
    rsx! {
        label { class: "share-password",
            { label }
            input {
                r#type: "password",
                autocomplete: "new-password",
                // The selection sends what is typed to the search.
                onkeydown: |event: Event<KeyboardData>| event.stop_propagation(),
                value: "{password}",
                onchange: move |event| {
                    settings.write().stream.remote_password = event.value();
                    settings.read().save();
                    crate::logic::network_host::change_console_password(event.value());
                },
            }
            if let Some(help) = help {
                small { { help } }
            }
        }
    }
}

/// Only the desktop can be controlled from the local network.
#[cfg(not(feature = "desktop"))]
#[component]
fn ControlPassword(label: String, help: Option<String>) -> Element {
    let _ = (label, help);
    rsx! {}
}

/// A phone shares to be watched only — see [`crate::logic::network_host`].
#[cfg(all(feature = "network", not(feature = "desktop")))]
#[component]
fn LocalControlSwitch(share: Signal<LocalShare>, failure: Signal<Option<String>>) -> Element {
    let _ = (share, failure);
    rsx! {}
}

/// A page in a browser cannot be a server for others.
#[cfg(not(feature = "network"))]
#[component]
fn LocalShareCard() -> Element {
    rsx! {}
}

// ── A Cantara server ─────────────────────────────────────────────────────────

#[component]
fn ServerShareCard() -> Element {
    let settings = use_settings();
    let mut sharing = use_signal(session::status);
    let mut failure: Signal<Option<String>> = use_signal(|| None);
    let mut starting = use_signal(|| false);
    let mut anonymous_control = use_signal(|| false);
    let mut chosen: Signal<Option<Uuid>> = use_signal(|| None);

    // The connection lives outside this panel.
    use_future(move || async move {
        loop {
            crate::logic::timer::sleep(Duration::from_secs(1)).await;
            let now = session::status();
            if *sharing.peek() != now {
                sharing.set(now);
            }
        }
    });

    let logged_in: Vec<ServerInstance> = settings
        .read()
        .server_instances
        .iter()
        .filter(|instance| instance.tenant.is_some())
        .cloned()
        .collect();
    let usable: Vec<ServerInstance> = logged_in
        .iter()
        .filter(|instance| instance.sharing)
        .cloned()
        .collect();
    let instance = usable
        .iter()
        .find(|instance| Some(instance.uuid) == chosen())
        .or_else(|| usable.first())
        .cloned();

    let share = move |wanted: bool| {
        failure.set(None);
        if !wanted {
            session::stop(true);
            sharing.set(None);
            return;
        }
        let Some((instance, tenant)) = instance
            .clone()
            .and_then(|instance| Some((instance.uuid, instance.tenant?)))
        else {
            return;
        };
        ensure_network_view(settings);
        starting.set(true);
        spawn(async move {
            let started = start_session(instance, tenant, anonymous_control()).await;
            failure.set(started.err());
            sharing.set(session::status());
            starting.set(false);
        });
    };

    rsx! {
        NetworkCard {
            server: true,
            if usable.is_empty() && sharing().is_none() {
                p {
                    if logged_in.is_empty() {
                        { t!("selection.share_server_not_logged_in").to_string() }
                    } else {
                        { t!("selection.share_server_switched_off").to_string() }
                    }
                }
                if cfg!(not(target_arch = "wasm32")) && logged_in.is_empty() {
                    Link { to: crate::Route::SettingsPage {},
                        { t!("selection.share_server_open_settings").to_string() }
                    }
                }
            } else {
                if usable.len() > 1 && sharing().is_none() {
                    select {
                        aria_label: t!("settings.network_server").to_string(),
                        onchange: move |event| chosen.set(Uuid::parse_str(&event.value()).ok()),
                        for option in usable.clone() {
                            option { value: "{option.uuid}", "{option.name} – {option.tenant_name}" }
                        }
                    }
                }
                ShareSwitch {
                    label: t!("selection.share_watch_and_control").to_string(),
                    checked: sharing().is_some(),
                    busy: starting(),
                    onchange: share,
                }
                match sharing() {
                    Some(current) => rsx! {
                        if let Some(link) = current.session.watch_link.clone() {
                            for (label , address) in watch_labels(&settings.read())
                                .into_iter()
                                .zip(
                                    settings
                                        .read()
                                        .network_views()
                                        .iter()
                                        .map(|(view, _)| session::watch_address(&link, view.id)),
                                )
                                .collect::<Vec<_>>()
                            {
                                ShareAddress { key: "{address}", label, address }
                            }
                        }
                        if let Some(address) = current.session.control_link.clone() {
                            ShareAddress { label: t!("selection.share_control_address").to_string(), address }
                        }
                        small { class: "muted",
                            if current.connected {
                                { t!("selection.share_connected_devices", count = current.viewers).to_string() }
                            } else if let Some(reason) = current.error.clone() {
                                { t!("selection.share_connection_lost", reason = reason).to_string() }
                            } else {
                                span { aria_busy: "true", { t!("selection.share_connecting").to_string() } }
                            }
                        }
                    },
                    // Decided before, because the server makes the address
                    // accordingly.
                    None => rsx! {
                        label {
                            input {
                                r#type: "checkbox",
                                checked: anonymous_control(),
                                onchange: move |event| anonymous_control.set(event.checked()),
                            }
                            { t!("selection.share_control_without_login").to_string() }
                        }
                    },
                }
            }
            ShareFailure { reason: failure() }
        }
    }
}

async fn start_session(
    instance: Uuid,
    tenant: Uuid,
    anonymous_control: bool,
) -> Result<(), String> {
    let client = client_for(instance).ok_or_else(|| t!("settings.server_unknown").to_string())?;
    let name = format!(
        "{} {}",
        t!("selection.share_session_name"),
        chrono::Local::now().format("%d.%m.%Y %H:%M")
    );
    let created = client
        .create_session(
            tenant,
            &cantara_api::CreateSession {
                name,
                anonymous_control,
            },
        )
        .await
        .map_err(|error| error.to_string())?;
    session::start(instance, tenant, created)
}

// ── The settings ─────────────────────────────────────────────────────────────

/// The settings of both, side by side. Not in the browser, which can neither be
/// a server nor log in to one.
#[component]
pub fn NetworkSettings() -> Element {
    rsx! {
        hgroup {
            h3 { { t!("settings.network_headline").to_string() } }
            p { { t!("settings.network_description").to_string() } }
        }
        div { class: "share-columns",
            NetworkCard {
                server: false,
                description: t!("settings.network_local_description").to_string(),
                LocalNetworkSettings {}
            }
            NetworkCard {
                server: true,
                description: t!("settings.network_server_description").to_string(),
                super::server_components::ServerSettings {}
            }
        }
    }
}

#[component]
fn LocalNetworkSettings() -> Element {
    let mut settings = use_settings();
    let port = use_memo(move || settings.read().stream.port);
    let password = use_memo(move || settings.read().stream.password.clone());

    rsx! {
        label {
            { t!("settings.network_watch_password").to_string() }
            input {
                r#type: "password",
                value: "{password}",
                onchange: move |event| {
                    settings.write().stream.password = event.value();
                    settings.read().save();
                },
            }
            small { { t!("settings.network_watch_password_help").to_string() } }
        }
        ControlPassword {
            label: t!("settings.network_control_password").to_string(),
            help: t!("settings.network_control_password_help").to_string(),
        }
        label {
            { t!("settings.network_port").to_string() }
            input {
                r#type: "number",
                min: "1024",
                max: "65535",
                value: "{port}",
                onchange: move |event| {
                    // Anything that is not a port leaves the setting alone: a
                    // half-typed number should not move the server.
                    if let Ok(chosen) = event.value().parse::<u16>()
                        && chosen >= 1024
                    {
                        settings.write().stream.port = chosen;
                        settings.read().save();
                    }
                },
            }
            small { { t!("settings.network_port_help").to_string() } }
        }
        small { class: "muted", { t!("settings.network_unencrypted").to_string() } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_is_at_its_own_address() {
        let device = "http://192.168.1.5:8420";
        assert_eq!(address_of_view(device, "/"), device);
        assert_eq!(address_of_view(device, "/stage"), format!("{device}/stage"));
    }

    #[test]
    fn addresses_carry_the_name_of_the_view_only_where_there_are_several() {
        let mut settings = Settings::started_fresh();
        assert_eq!(watch_labels(&settings).len(), 1);
        assert!(!watch_labels(&settings)[0].contains(&settings.views[1].name));

        let added = settings.add_view("Stage".to_string());
        settings.views[added].output = crate::logic::settings::ViewOutput::Network {
            path: "/stage".to_string(),
        };
        let labels = watch_labels(&settings);
        assert_eq!(labels.len(), 2);
        assert!(labels[1].contains("Stage"), "got {labels:?}");
    }
}
