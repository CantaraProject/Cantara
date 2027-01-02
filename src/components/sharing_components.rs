//! Sharing the presentation: in the local network, and through a Cantara
//! server.
//!
//! Both do the same for the people in front of the other devices, so both are
//! operated the same way: one card each, side by side, with switches for what
//! is shared and the addresses below. What belongs to every presentation, such
//! as passwords, is in the settings, where the two are side by side as well —
//! see [`NetworkSettings`]. Whether *this* presentation is shared is decided
//! here and forgotten afterwards.

use cantara_api::SessionPermission;
use dioxus::prelude::*;
use rust_i18n::t;
use std::time::Duration;
use uuid::Uuid;

use crate::components::icons::{FaCloud, FaLaptop, Icon};
use crate::components::session_permissions::{SessionPermissions, Whom};
#[cfg(feature = "network")]
use crate::logic::network_server::RemotePage;
use crate::logic::server::{ServerInstance, client_for, session};
#[cfg(feature = "network")]
use crate::logic::settings::StreamSettings;
use crate::logic::settings::{Settings, use_settings};

/// Whether this build can log in to servers. The page on the web without a
/// server cannot, and the one a server delivers is logged in there.
const HAS_SERVERS: bool = cfg!(any(not(target_arch = "wasm32"), feature = "server-client"));

/// Whether this is the page a server delivers. It cannot reach anybody in the
/// local network, so sharing through that server is all there is to offer.
const IS_SERVER_PAGE: bool = cfg!(all(target_arch = "wasm32", feature = "server-client"));

fn share_headline() -> String {
    match IS_SERVER_PAGE {
        true => t!("selection.share_through_server").to_string(),
        false => t!("selection.share_headline").to_string(),
    }
}

/// The part of the presentation options that is about other devices.
///
/// Folded away, because most services need none of it — unless something is
/// being shared, which nobody should have to go looking for. On the page of a
/// server it is a single switch, and open.
#[component]
pub fn SharePanel() -> Element {
    let open_at_first = use_hook(|| IS_SERVER_PAGE || is_sharing());
    if !HAS_SERVERS {
        return rsx! {};
    }
    rsx! {
        details {
            id: "other-devices",
            // Not "share-panel": ad blockers hide that on every page, as part of
            // the share buttons of social networks.
            class: "other-devices-panel",
            open: open_at_first,
            onkeydown: super::selection_components::keep_key_press,
            summary { { share_headline() } }
            div { class: "share-columns",
                LocalShareCard {}
                ServerShareCard {}
            }
        }
    }
}

/// Shares the running presentation from its console, on the page of a server.
///
/// The other programs keep sharing to the options of the running order. In a
/// browser the console takes the place of that page as soon as a presentation
/// starts. Not in a console opened through a link: that presentation is shared
/// already, by somebody else.
#[component]
pub fn ShareFromConsole() -> Element {
    if !IS_SERVER_PAGE {
        return rsx! {};
    }
    rsx! {
        ShareFromConsoleButton {}
    }
}

#[component]
fn ShareFromConsoleButton() -> Element {
    let route: crate::Route = use_route();
    let mut open = use_signal(|| false);
    if !matches!(route, crate::Route::PresenterConsolePage {}) {
        return rsx! {};
    }
    rsx! {
        button {
            id: "share-from-console",
            class: "outline secondary",
            title: share_headline(),
            aria_label: share_headline(),
            onclick: move |_| open.set(true),
            span { class: "mobile-only",
                Icon { icon: FaCloud }
            }
            span { class: "desktop-only", { t!("selection.share").to_string() } }
        }
        if open() {
            div {
                class: "modal-overlay export-menu-overlay",
                onclick: move |_| open.set(false),
                // The keys turn the slides of the console below.
                onkeydown: |event: Event<KeyboardData>| event.stop_propagation(),
                div {
                    class: "export-menu-modal import-modal share-modal",
                    role: "dialog",
                    aria_modal: "true",
                    aria_label: share_headline(),
                    onclick: |event: Event<MouseData>| event.stop_propagation(),
                    h3 { { share_headline() } }
                    ServerShareCard {}
                    button { class: "secondary", onclick: move |_| open.set(false),
                        { t!("general.close").to_string() }
                    }
                }
            }
        }
    }
}

/// Whether the presentation is being offered to another device right now.
pub fn is_sharing() -> bool {
    #[cfg(feature = "network")]
    if crate::logic::network_host::is_sharing() {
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
    console: SharedPage,
    team: SharedPage,
    consoles: usize,
}

/// One of the program's pages, as it is shared at the moment.
#[cfg(feature = "network")]
#[derive(Clone, PartialEq, Default)]
struct SharedPage {
    is_on: bool,
    addresses: Vec<String>,
}

#[cfg(feature = "network")]
impl SharedPage {
    fn now(page: RemotePage) -> Self {
        SharedPage {
            is_on: crate::logic::network_host::is_page_enabled(page),
            addresses: crate::logic::network_host::page_addresses(page),
        }
    }
}

#[cfg(feature = "network")]
impl LocalShare {
    /// Shared, but at no address anybody could open.
    fn is_out_of_reach(&self) -> bool {
        [
            (self.watching, &self.watch_addresses),
            (self.console.is_on, &self.console.addresses),
            (self.team.is_on, &self.team.addresses),
        ]
        .into_iter()
        .any(|(is_on, addresses)| is_on && addresses.is_empty())
    }

    fn page(&self, page: RemotePage) -> &SharedPage {
        match page {
            RemotePage::Console => &self.console,
            RemotePage::Team => &self.team,
        }
    }

    fn now() -> Self {
        use crate::logic::network_host;
        LocalShare {
            watching: network_host::is_viewer_enabled(),
            watch_addresses: network_host::viewer_addresses(),
            console: SharedPage::now(RemotePage::Console),
            team: SharedPage::now(RemotePage::Team),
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
pub(crate) async fn starting_a_helper<F>(start: F) -> Result<String, String>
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
            LocalPageSwitch { page: RemotePage::Console, share, failure }
            LocalPageSwitch { page: RemotePage::Team, share, failure }
            if shown.is_out_of_reach() {
                p { class: "stream-copy-failed", { t!("selection.share_no_network").to_string() } }
            }
            ShareFailure { reason: failure() }
        }
    }
}

/// What the switch of a page and what belongs to it are called.
#[cfg(feature = "network")]
struct PageLabels {
    switch: &'static str,
    password: &'static str,
    without_password: &'static str,
    address: &'static str,
}

#[cfg(feature = "network")]
impl PageLabels {
    fn of(page: RemotePage) -> PageLabels {
        match page {
            RemotePage::Console => PageLabels {
                switch: "selection.share_control",
                password: "selection.share_control_password",
                without_password: "selection.share_control_without_password",
                address: "selection.share_control_address",
            },
            RemotePage::Team => PageLabels {
                switch: "selection.share_team",
                password: "selection.share_team_password",
                without_password: "selection.share_team_without_password",
                address: "selection.share_team_address",
            },
        }
    }
}

/// The setting that holds the password of a page.
#[cfg(feature = "network")]
fn password_of(stream: &mut StreamSettings, page: RemotePage) -> &mut String {
    match page {
        RemotePage::Console => &mut stream.remote_password,
        RemotePage::Team => &mut stream.team_password,
    }
}

#[cfg(feature = "network")]
fn use_password(page: RemotePage) -> Memo<String> {
    let settings = use_settings();
    use_memo(move || password_of(&mut settings.read().stream.clone(), page).clone())
}

/// A page of the program for the browsers in the local network: the console,
/// to control the presentation, or the team view, to read along.
#[cfg(feature = "network")]
#[component]
fn LocalPageSwitch(
    page: RemotePage,
    share: Signal<LocalShare>,
    failure: Signal<Option<String>>,
) -> Element {
    use crate::logic::network_host;

    let mut share = share;
    let mut failure = failure;
    let settings = use_settings();
    let password = use_password(page);
    let mut starting = use_signal(|| false);
    // Handed over as soon as the page is on, for the reason the generation
    // is bumped above.
    let running_presentations = crate::logic::contexts::use_shared_presentations();

    let switch = move |wanted: bool| {
        failure.set(None);
        if !wanted {
            network_host::disable_page(page);
            share.set(LocalShare::now());
            return;
        }
        let port = settings.read().stream.port;
        let password = password();
        starting.set(true);
        spawn(async move {
            let started =
                starting_a_helper(move || network_host::enable_page(page, port, password)).await;
            if started.is_ok() {
                network_host::publish(running_presentations.read().first());
            }
            failure.set(started.err());
            share.set(LocalShare::now());
            starting.set(false);
        });
    };

    let labels = PageLabels::of(page);
    let shown = share();
    let SharedPage { is_on, addresses } = shown.page(page).clone();
    rsx! {
        ShareSwitch {
            label: t!(labels.switch).to_string(),
            checked: is_on,
            busy: starting(),
            onchange: switch,
        }
        // Here as well as in the settings, and before the page is on: it is
        // decided together with switching it on.
        PagePassword { page, label: t!(labels.password).to_string() }
        if is_on && password.read().is_empty() {
            small { class: "muted", { t!(labels.without_password).to_string() } }
        }
        for address in addresses {
            ShareAddress {
                key: "{address}",
                label: t!(labels.address).to_string(),
                address,
            }
        }
        if is_on && page == RemotePage::Console {
            small { class: "muted",
                { t!("selection.share_controlling_devices", count = shown.consoles).to_string() }
            }
        }
    }
}

/// The password of a page in the local network. A change applies at once, also
/// to the devices that have the page open.
#[cfg(feature = "network")]
#[component]
fn PagePassword(page: RemotePage, label: String, help: Option<String>) -> Element {
    let mut settings = use_settings();
    let password = use_password(page);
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
                    *password_of(&mut settings.write().stream, page) = event.value();
                    settings.read().save();
                    crate::logic::network_host::change_page_password(page, event.value());
                },
            }
            if let Some(help) = help {
                small { { help } }
            }
        }
    }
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

    let target = sharing()
        .map(|current| (current.instance, current.tenant))
        .or_else(|| {
            let instance = instance.as_ref()?;
            Some((instance.uuid, instance.tenant?))
        });
    let shared = sharing().map(|current| current.session.uuid);
    let choices = use_context_provider(|| ShareChoices {
        order: Signal::new(None),
        permissions: Signal::new(None),
    });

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
            let started = start_session(instance, tenant, anonymous_control(), choices).await;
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
                        onchange: move |event: FormEvent| {
                            chosen.set(Uuid::parse_str(&event.value()).ok());
                            // Its running orders and groups are others.
                            choices.forget();
                        },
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
                            ShareAddress {
                                label: t!("selection.share_team_address").to_string(),
                                address: session::team_address(&link),
                            }
                        }
                        if let Some(address) = current.session.member_link.clone() {
                            ShareAddress { label: t!("remote.member_address").to_string(), address }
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
                        if !current.left_out.is_empty() {
                            small { role: "alert",
                                { t!("selection.share_left_out", files = current.left_out.join(", ")).to_string() }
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
                if let Some((instance, tenant)) = target {
                    // Anew for another organisation, and once it is shared:
                    // from then on what is chosen here applies at once.
                    ForMembers {
                        key: "{tenant}{shared:?}",
                        instance,
                        tenant,
                        shared,
                    }
                }
            }
            ShareFailure { reason: failure() }
        }
    }
}

/// What was chosen for a presentation before it is shared.
#[derive(Clone, Copy)]
struct ShareChoices {
    /// The running order it is one of. `None` until that is known.
    order: Signal<Option<Option<Uuid>>>,
    /// What members may do, where that is not the organisation's default.
    permissions: Signal<Option<Vec<SessionPermission>>>,
}

impl ShareChoices {
    fn forget(mut self) {
        self.order.set(None);
        self.permissions.set(None);
    }
}

/// For the members of the organisation: which running order the presentation
/// belongs to, where they find it, and what they may do with it.
#[component]
fn ForMembers(
    instance: Uuid,
    tenant: Uuid,
    /// The presentation, if it is shared already.
    shared: Option<Uuid>,
) -> Element {
    let mut choices = use_context::<ShareChoices>();
    let opened = crate::logic::contexts::use_opened_order();
    let mut problem: Signal<Option<String>> = use_signal(|| None);
    let mut permissions: Signal<Option<Vec<SessionPermission>>> = use_signal(|| None);
    let about = use_resource(move || async move {
        // Saving the running order on screen adds one to the list.
        let _ = opened.read();
        let client = client_for(instance)?;
        let orders = client.selections(tenant).await.unwrap_or_default();
        let whom = Whom::of(&client, tenant).await;
        // The permissions of this presentation, or what they would be.
        let now = match choices
            .permissions
            .peek()
            .clone()
            .filter(|_| shared.is_none())
        {
            Some(chosen) => Ok(chosen),
            None => client.session_permissions(tenant, shared).await,
        };
        match now {
            Ok(now) => permissions.set(Some(now)),
            Err(error) => problem.set(Some(error.to_string())),
        }
        Some((orders, whom))
    });

    // The running order on screen, unless something else was chosen.
    let order = use_memo(move || {
        let of_this_one = opened
            .read()
            .as_ref()
            .filter(|opened| (opened.instance, opened.tenant) == (instance, tenant))
            .map(|opened| opened.selection);
        match shared {
            Some(_) => choices
                .order
                .read()
                .unwrap_or_else(|| session::status().and_then(|current| current.session.selection)),
            None => choices.order.read().unwrap_or(of_this_one),
        }
    });

    let assign = move |event: FormEvent| {
        let chosen = Uuid::parse_str(&event.value()).ok();
        choices.order.set(Some(chosen));
        let Some(session) = shared else {
            return;
        };
        spawn(async move {
            let Some(client) = client_for(instance) else {
                return;
            };
            let request = cantara_api::UpdateSession { selection: chosen };
            match client.update_session(tenant, session, &request).await {
                Ok(_) => {
                    session::assigned_to(chosen);
                    problem.set(None);
                }
                Err(error) => problem.set(Some(error.to_string())),
            }
        });
    };
    let allow = move |wanted: Vec<SessionPermission>| {
        permissions.set(Some(wanted.clone()));
        if shared.is_none() {
            choices.permissions.set(Some(wanted));
            return;
        }
        spawn(async move {
            let Some(client) = client_for(instance) else {
                return;
            };
            let answer = client
                .save_session_permissions(tenant, shared, &wanted)
                .await;
            problem.set(answer.err().map(|error| error.to_string()));
        });
    };

    let Some(Some((orders, whom))) = about.read().clone() else {
        return rsx! {};
    };
    rsx! {
        label { class: "share-order",
            { t!("remote.belongs_to").to_string() }
            select {
                onkeydown: |event: Event<KeyboardData>| event.stop_propagation(),
                onchange: assign,
                option { value: "", selected: order().is_none(), { t!("remote.belongs_to_none").to_string() } }
                for listed in orders {
                    option {
                        key: "{listed.uuid}",
                        value: "{listed.uuid}",
                        selected: order() == Some(listed.uuid),
                        {
                            match listed.date {
                                Some(date) => format!("{} ({})", listed.name, date.format("%d.%m.%Y")),
                                None => listed.name.clone(),
                            }
                        }
                    }
                }
            }
        }
        if let Some(permissions) = permissions() {
            details { class: "share-permissions",
                summary { { t!("remote.permissions").to_string() } }
                SessionPermissions { permissions, whom, onchange: allow }
            }
        }
        if let Some(problem) = problem() {
            p { class: "stream-copy-failed", role: "alert", { problem } }
        }
    }
}

async fn start_session(
    instance: Uuid,
    tenant: Uuid,
    anonymous_control: bool,
    choices: ShareChoices,
) -> Result<(), String> {
    let opened = consume_context::<crate::logic::contexts::OpenedFromServer>()
        .0
        .peek()
        .clone()
        .filter(|opened| (opened.instance, opened.tenant) == (instance, tenant));
    let selection = match *choices.order.peek() {
        Some(chosen) => chosen,
        None => opened.as_ref().map(|opened| opened.selection),
    };
    let permissions = choices.permissions.peek().clone();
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
                selection,
                permissions,
            },
        )
        .await
        .map_err(|error| error.to_string())?;
    choices.forget();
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

#[cfg(feature = "network")]
#[component]
fn PagePasswords() -> Element {
    rsx! {
        PagePassword {
            page: RemotePage::Console,
            label: t!("settings.network_control_password").to_string(),
            help: t!("settings.network_control_password_help").to_string(),
        }
        PagePassword {
            page: RemotePage::Team,
            label: t!("settings.network_team_password").to_string(),
            help: t!("settings.network_team_password_help").to_string(),
        }
    }
}

/// A page in a browser shares nothing in the local network.
#[cfg(not(feature = "network"))]
#[component]
fn PagePasswords() -> Element {
    rsx! {}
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
        PagePasswords {}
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
