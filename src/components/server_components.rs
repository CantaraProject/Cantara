//! The servers this program is logged in to, in the settings.
//!
//! Logging in opens the server's own login page in the browser (see
//! [`crate::logic::server::login`]); what comes back is an instance in the
//! settings, with the organisation it acts in and the libraries it offers.
//! A library ticked here is a repository like any other from then on.

use crate::logic::contexts::{OpenedOrder, use_opened_order, use_source_files};
use cantara_api::{LibraryInfo, TenantMembership};
use dioxus::prelude::*;
use rust_i18n::t;
use uuid::Uuid;

use super::dialogs::{confirm_box, message_box, prompt_box};
use crate::logic::server::{ServerInstance, client_for};
use crate::logic::settings::use_settings;

/// What a server says about an instance when asked.
#[derive(Clone, PartialEq)]
struct Offered {
    tenants: Vec<TenantMembership>,
    /// Whether the user runs the server, and so may create organisations.
    is_server_admin: bool,
    libraries: Result<Vec<LibraryInfo>, String>,
}

async fn offered(instance: ServerInstance) -> Offered {
    let Some(client) = client_for(instance.uuid) else {
        return Offered {
            tenants: Vec::new(),
            is_server_admin: false,
            libraries: Err(t!("settings.server_unknown").to_string()),
        };
    };
    let (tenants, is_server_admin) = client
        .me()
        .await
        .map(|me| (me.tenants, me.user.is_server_admin))
        .unwrap_or_default();
    let libraries = match instance.tenant {
        Some(tenant) => client
            .libraries(tenant)
            .await
            .map_err(|error| error.to_string()),
        None => Ok(Vec::new()),
    };
    Offered {
        tenants,
        is_server_admin,
        libraries,
    }
}

/// Asks before a login goes over a network in plain text. Without a question
/// where it does not.
#[cfg(not(target_arch = "wasm32"))]
async fn unencrypted_is_fine(address: &str) -> bool {
    match crate::logic::server::normalise_url(address) {
        Some(url) if crate::logic::server::is_unencrypted(&url) => {
            confirm_box(t!("settings.server_unencrypted", address = url).to_string()).await
        }
        _ => true,
    }
}

#[component]
pub fn ServerSettings() -> Element {
    // Written only by the desktop's login; the browser build has none.
    #[allow(unused_mut)]
    let mut settings = use_settings();
    #[allow(unused_mut)]
    let mut busy = use_signal(|| false);
    // The code to type in elsewhere, while a login by code is waiting.
    #[allow(unused_mut)]
    let mut device_code: Signal<Option<cantara_api::DeviceAuthorization>> = use_signal(|| None);
    let instances = use_memo(move || settings.read().server_instances.clone());

    let login_with_code = move |_| async move {
        let Some(address) = prompt_box(
            t!("settings.server_login_prompt_code").to_string(),
            String::new(),
        )
        .await
        else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !unencrypted_is_fine(&address).await {
                return;
            }
            busy.set(true);
            let result = crate::logic::server::login::login_with_code(&address, |authorization| {
                device_code.set(Some(authorization.clone()));
            })
            .await;
            busy.set(false);
            device_code.set(None);
            match result {
                Ok(logged_in) => settings.write().add_server_instance(logged_in.instance),
                Err(error) => {
                    message_box(t!("settings.server_login_failed", reason = error).to_string())
                        .await;
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = address;
            message_box(t!("settings.server_login_unavailable").to_string()).await;
        }
    };

    let login = move |_| async move {
        let Some(address) = prompt_box(
            t!("settings.server_login_prompt").to_string(),
            String::new(),
        )
        .await
        else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !unencrypted_is_fine(&address).await {
                return;
            }
            busy.set(true);
            let result = crate::logic::server::login::login(&address).await;
            busy.set(false);
            match result {
                Ok(logged_in) => {
                    settings.write().add_server_instance(logged_in.instance);
                }
                Err(error) => {
                    message_box(t!("settings.server_login_failed", reason = error).to_string())
                        .await;
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = address;
            message_box(t!("settings.server_login_unavailable").to_string()).await;
        }
    };

    rsx! {
        if instances().is_empty() {
            p { { t!("settings.servers_none").to_string() } }
        }
        for instance in instances() {
            ServerInstanceCard { key: "{instance.uuid}", instance: instance }
        }
        if let Some(code) = device_code() {
            article { class: "server-device-code",
                p { { t!("settings.server_code_instructions").to_string() } }
                p { a { href: "{code.verification_uri_complete}", target: "_blank", { code.verification_uri.clone() } } }
                p { class: "server-device-code-value", strong { { code.user_code.clone() } } }
            }
        }
        div { class: "share-buttons",
            button {
                class: "smaller-buttons",
                disabled: busy(),
                aria_busy: if busy() { "true" } else { "false" },
                onclick: login,
                if busy() {
                    { t!("settings.server_login_waiting").to_string() }
                } else {
                    { t!("settings.server_login").to_string() }
                }
            }
            button {
                class: "smaller-buttons secondary",
                disabled: busy(),
                onclick: login_with_code,
                { t!("settings.server_login_code").to_string() }
            }
        }
    }
}

#[component]
fn ServerInstanceCard(instance: ServerInstance) -> Element {
    let mut settings = use_settings();
    let uuid = instance.uuid;
    let for_resource = instance.clone();
    let offered = use_resource(move || offered(for_resource.clone()));

    let logout = move |_| async move {
        if !confirm_box(t!("settings.server_logout_confirm").to_string()).await {
            return;
        }
        if let Some(client) = client_for(uuid) {
            // The token is revoked by forgetting it here; telling the server
            // too is a courtesy that may fail offline.
            let _ = client.logout().await;
        }
        settings.write().remove_server_instance(uuid);
    };

    let tenant = instance.tenant;
    rsx! {
        article { class: "listed-article",
            h6 {
                { instance.name.clone() }
                span { class: "right-justified secondary", onclick: logout,
                    { t!("settings.server_logout").to_string() }
                }
                if offered.read().as_ref().is_some_and(|offered| offered.is_server_admin || offered.tenants.iter().any(|membership| Some(membership.tenant.uuid) == tenant && membership.is_admin)) {
                    Link { class: "right-justified", style: "margin-inline-end: 1rem", to: crate::Route::AdminPage {},
                        { t!("admin.open").to_string() }
                    }
                }
            }
            p { class: "muted",
                { instance.url.clone() }
                br {}
                { t!("settings.server_logged_in_as", user = instance.user_name, email = instance.user_email).to_string() }
            }
            match offered.read().clone() {
                None => rsx! { p { aria_busy: "true", { t!("settings.server_asking").to_string() } } },
                Some(offered) => rsx! {
                    if offered.tenants.len() > 1 {
                        label {
                            { t!("settings.server_tenant").to_string() }
                            select {
                                onchange: move |event| {
                                    let chosen = event.value();
                                    if let Ok(chosen) = Uuid::parse_str(&chosen) {
                                        let name = offered
                                            .tenants
                                            .iter()
                                            .find(|membership| membership.tenant.uuid == chosen)
                                            .map(|membership| membership.tenant.name.clone())
                                            .unwrap_or_default();
                                        settings.write().set_server_tenant(uuid, chosen, name);
                                    }
                                },
                                for membership in offered.tenants.clone() {
                                    option {
                                        value: "{membership.tenant.uuid}",
                                        selected: Some(membership.tenant.uuid) == tenant,
                                        { membership.tenant.name.clone() }
                                    }
                                }
                            }
                        }
                    }
                    match offered.libraries {
                        Err(error) => rsx! {
                            p { class: "muted", { t!("settings.server_unreachable", reason = error).to_string() } }
                        },
                        Ok(libraries) if libraries.is_empty() => rsx! {
                            p { class: "muted", { t!("settings.server_no_libraries").to_string() } }
                        },
                        Ok(libraries) => rsx! {
                            fieldset {
                                legend { { t!("settings.server_libraries").to_string() } }
                                for library in libraries {
                                    LibraryChoice { key: "{library.uuid}", instance: uuid, tenant: tenant.unwrap_or_default(), library: library }
                                }
                            }
                        },
                    }
                    if let Some(tenant) = tenant {
                        ServerDesigns { instance: uuid, tenant }
                    }
                },
            }
        }
    }
}

#[component]
fn LibraryChoice(instance: Uuid, tenant: Uuid, library: LibraryInfo) -> Element {
    let mut settings = use_settings();
    let used = settings.read().uses_server_library(instance, library.uuid);
    let for_change = library.clone();
    rsx! {
        label {
            input {
                r#type: "checkbox",
                role: "switch",
                checked: used,
                onchange: move |event| {
                    settings.write().use_server_library(instance, tenant, &for_change, event.checked());
                },
            }
            { library.name.clone() }
            span { class: "muted",
                {
                    format!(
                        " — {}, {}",
                        t!("settings.server_library_count", count = library.item_count),
                        human_size(library.size_bytes),
                    )
                }
            }
        }
        if let Some(offline) = settings.read().server_library_offline(instance, library.uuid) {
            label { class: "server-library-offline",
                input {
                    r#type: "checkbox",
                    checked: offline,
                    onchange: move |event| {
                        settings.write().set_server_library_offline(instance, library.uuid, event.checked());
                    },
                }
                { t!("settings.server_library_offline").to_string() }
            }
        }
    }
}

/// `1.4 GB`, `320 MB`, `12 KB`.
fn human_size(bytes: i64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes.max(0) as f64;
    let mut unit = 0;
    while size >= 1000.0 && unit < UNITS.len() - 1 {
        size /= 1000.0;
        unit += 1;
    }
    if unit == 0 || size >= 10.0 {
        format!("{size:.0} {}", UNITS[unit])
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

// ── Watching or controlling a shared presentation ────────────────────────────

#[cfg(target_arch = "wasm32")]
mod viewer {
    use std::cell::RefCell;

    use cantara_api::{SessionAccess, SessionServerMessage, apply_patch};
    use serde_json::Value;

    #[derive(Default)]
    pub struct Viewer {
        pub remote: Option<Value>,
        pub changed: bool,
        pub access: Option<SessionAccess>,
        pub ended: bool,
        pub closed: bool,
        pub error: Option<String>,
        pub socket: Option<web_sys::WebSocket>,
    }

    thread_local! {
        pub static VIEWER: RefCell<Viewer> = RefCell::new(Viewer::default());
    }

    pub fn on_message(message: SessionServerMessage) {
        VIEWER.with(|viewer| {
            let mut viewer = viewer.borrow_mut();
            match message {
                SessionServerMessage::Snapshot { state, access, .. } => {
                    viewer.access = Some(access);
                    viewer.remote = state;
                    viewer.changed = true;
                }
                SessionServerMessage::Patch { changes, .. } => {
                    let mut state = viewer.remote.take().unwrap_or(Value::Null);
                    apply_patch(&mut state, &changes);
                    viewer.remote = Some(state);
                    viewer.changed = true;
                }
                SessionServerMessage::Ended => viewer.ended = true,
                SessionServerMessage::Error { message } => viewer.error = Some(message),
                SessionServerMessage::Viewers { .. } => {}
            }
        });
    }

    pub fn on_close(error: Option<String>) {
        VIEWER.with(|viewer| {
            let mut viewer = viewer.borrow_mut();
            viewer.closed = true;
            if error.is_some() {
                viewer.error = error;
            }
        });
    }
}

/// What a session link shows: the presentation, to watch, or the presenter
/// console, to control it. Only in the server's own web build, which is the
/// page such a link leads to.
#[component]
pub fn SharedSession(
    token: String,
    /// The id of the view to show, nothing for what the projection shows, or
    /// [`TEAM_VIEW`](crate::logic::server::session::TEAM_VIEW).
    view: String,
) -> Element {
    #[cfg(target_arch = "wasm32")]
    {
        shared_session_web(token, view)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (token, view);
        rsx! { p { { t!("selection.server_share_not_here").to_string() } } }
    }
}

#[cfg(target_arch = "wasm32")]
fn shared_session_web(token: String, view: String) -> Element {
    use crate::components::presentation_components::PresentationPage;
    use crate::components::presenter_console_components::PresenterConsolePage;
    use crate::components::team_view::TeamView;
    use crate::logic::server::SAME_ORIGIN;
    use crate::logic::server::session::TEAM_VIEW;
    use crate::logic::states::{Division, RunningPresentation};
    use cantara_api::{SessionAccess, SessionClientMessage, diff_top_level};
    use viewer::VIEWER;

    let mut running_presentations: Signal<Vec<RunningPresentation>> =
        crate::logic::contexts::use_shared_presentations();
    let mut access: Signal<Option<SessionAccess>> = use_signal(|| None);
    let mut problem: Signal<Option<String>> = use_signal(|| None);
    let mut ended = use_signal(|| false);
    let mut media_generation = use_signal(|| 0u32);

    // The presentation drawn here is the presenting computer's, and it goes
    // when this page does. The page below is drawn anew whenever a picture
    // arrives late and must not clear it then (see `WatchOnly`), so it is
    // cleared here, where leaving means leaving: the presentation otherwise
    // stayed behind as if running, and the next Start updated it instead of
    // opening one.
    use_drop(move || {
        if let Ok(mut presentations) = running_presentations.try_write() {
            presentations.clear();
        }
    });

    // Reads along whatever the link would allow.
    let is_team = view == TEAM_VIEW;
    // So does a view, and whoever may control but said they only want to
    // watch. Only the address as it is leads to the console.
    let watches = !view.is_empty();

    use_future(move || {
        let token = token.clone();
        // A view the presentation has nothing of its own for shows what the
        // projection shows — see [`Division`].
        let division = Uuid::parse_str(&view).map_or(Division::Projection, Division::View);
        // Encoded, so that the view stays part of where to go next.
        let next = match (is_team, division) {
            (true, _) => format!("/s/{token}%3Fview%3D{TEAM_VIEW}"),
            (false, Division::View(id)) => format!("/s/{token}%3Fview%3D{id}"),
            (false, Division::Projection) if watches => {
                format!("/s/{token}%3Fview%3D{}", crate::logic::remote::WATCH_VIEW)
            }
            (false, Division::Projection) => format!("/s/{token}"),
        };
        async move {
            let Some(client) = client_for(SAME_ORIGIN) else {
                return;
            };
            let log_in = || {
                if let Some(window) = web_sys::window() {
                    let _ = window.location().set_href(&format!("/login?next={next}"));
                }
            };
            let link = match client.link(&token).await {
                Ok(link) => link,
                // The address for members, which says nothing to others.
                Err(crate::logic::server::ClientError::Unauthorized) => return log_in(),
                Err(_) => {
                    problem.set(Some(t!("selection.server_share_link_invalid").to_string()));
                    return;
                }
            };
            if link.login_required && client.me().await.is_err() {
                return log_in();
            }
            let url = client.socket_url(link.session, Some(&token));
            match crate::logic::server::session::open_socket(
                &url,
                viewer::on_message,
                viewer::on_close,
            ) {
                Ok(socket) => VIEWER.with(|viewer| viewer.borrow_mut().socket = Some(socket)),
                Err(reason) => {
                    problem.set(Some(reason));
                    return;
                }
            }

            // What the server last said the presentation is, as this page
            // sent it or received it — the base a controller's changes are
            // measured against.
            let mut known: Option<serde_json::Value> = None;
            // The presentation last compared with it, so that a round in which
            // nothing happened does not turn the whole service into JSON.
            let mut compared: Option<RunningPresentation> = None;
            // The pictures and documents the slides name that are not here
            // yet, and when they were last asked for: the presenting computer
            // hands them over as it gets to them.
            let mut missing: std::collections::HashSet<String> = std::collections::HashSet::new();
            let mut ticks: u32 = 0;
            let mut asked_at: u32 = 0;
            loop {
                ticks = ticks.wrapping_add(1);
                // What is missing is asked for at once, and then every second
                // until the presenting computer has handed it over.
                if !missing.is_empty() && ticks.wrapping_sub(asked_at) >= 20 {
                    asked_at = ticks;
                    let mut arrived = false;
                    let asked = missing.iter().cloned().collect::<Vec<_>>();
                    for path in fetch_media(&client, link.session, &token, asked).await {
                        missing.remove(&path);
                        arrived = true;
                    }
                    // The slides are drawn afresh: a picture slide whose
                    // picture was not there drew an empty box, and the same
                    // slide again would not be drawn again.
                    if arrived {
                        media_generation += 1;
                    }
                }
                crate::logic::timer::sleep(std::time::Duration::from_millis(50)).await;
                let (incoming, allowed, finished, error) = VIEWER.with(|viewer| {
                    let mut viewer = viewer.borrow_mut();
                    let incoming = if viewer.changed {
                        viewer.changed = false;
                        viewer.remote.clone()
                    } else {
                        None
                    };
                    (
                        incoming,
                        viewer.access,
                        viewer.ended || viewer.closed,
                        viewer.error.clone(),
                    )
                });
                let now_access = match allowed {
                    Some(SessionAccess::Control) if watches => Some(SessionAccess::Watch),
                    other => other,
                };
                if *access.peek() != now_access {
                    access.set(now_access);
                }
                if let Some(state) = incoming {
                    // What the slides name is fetched before they are drawn,
                    // where the presenting computer has handed it over
                    // already; what it has not is asked for again below.
                    let mut wanted = Vec::new();
                    for path in cantara_api::media_paths(&state) {
                        // A video plays from the server as it streams.
                        if cantara_api::is_video(&path) {
                            crate::logic::server::register_media_url(
                                &path,
                                client.session_media_url(link.session, &path, Some(&token)),
                            );
                            continue;
                        }
                        if crate::logic::settings::RepositoryType::web_read_file(&path).is_some() {
                            continue;
                        }
                        if !missing.contains(&path)
                            && crate::logic::server::media_url(&path).is_none()
                        {
                            wanted.push(path);
                        }
                    }
                    missing.extend(wanted.iter().cloned());
                    for path in fetch_media(&client, link.session, &token, wanted).await {
                        missing.remove(&path);
                    }
                    if let Ok(presentation) =
                        serde_json::from_value::<RunningPresentation>(state.clone())
                    {
                        // Whoever controls it is sent the whole of it, and
                        // sends it back.
                        running_presentations.set(vec![match now_access {
                            Some(SessionAccess::Control) => presentation,
                            _ => presentation.seen_in(division),
                        }]);
                    }
                    known = Some(state);
                    compared = None;
                } else if now_access == Some(SessionAccess::Control)
                    && compared.as_ref() != running_presentations.peek().first()
                {
                    // The console here changed the presentation: tell the
                    // server, which tells the room.
                    compared = running_presentations.peek().first().cloned();
                    let here = compared
                        .as_ref()
                        .and_then(|presentation| serde_json::to_value(presentation).ok());
                    if let (Some(here), Some(before)) = (here, known.clone())
                        && here != before
                    {
                        let message = SessionClientMessage::Patch {
                            changes: diff_top_level(&before, &here),
                        };
                        if let Ok(text) = serde_json::to_string(&message) {
                            VIEWER.with(|viewer| {
                                if let Some(socket) = &viewer.borrow().socket {
                                    let _ = socket.send_with_str(&text);
                                }
                            });
                        }
                        known = Some(here);
                    }
                }
                if finished {
                    running_presentations.set(Vec::new());
                    ended.set(true);
                    if let Some(error) = error {
                        problem.set(Some(error));
                    }
                    return;
                }
            }
        }
    });

    if ended() {
        return rsx! {
            main { class: "container",
                h3 { { t!("selection.server_share_ended").to_string() } }
                if let Some(problem) = problem() { p { class: "muted", { problem } } }
            }
        };
    }
    if let Some(problem) = problem() {
        return rsx! { main { class: "container", p { { problem } } } };
    }
    if running_presentations.read().is_empty() {
        return rsx! {
            main { class: "container",
                p { aria_busy: "true", { t!("selection.server_share_waiting").to_string() } }
            }
        };
    }
    if is_team {
        return rsx! { TeamView { media_generation: media_generation() } };
    }
    // A picture that arrived after its slide was drawn needs the slide drawn
    // again, and the same slide in the same place is not. Two different
    // wrappers, taking turns, make it a different place.
    let fresh = media_generation() % 2 == 1;
    let control = access() == Some(SessionAccess::Control);
    match (control, fresh) {
        // The console is silent: a video is heard where it is shown.
        (true, false) => rsx! {
            div { VideosOfAnother { audible: false, PresenterConsolePage {} } }
        },
        (true, true) => rsx! {
            section { VideosOfAnother { audible: false, PresenterConsolePage {} } }
        },
        (false, false) => rsx! {
            div { VideosOfAnother { audible: true, WatchingOnly { PresentationPage {} } } }
        },
        (false, true) => rsx! {
            section { VideosOfAnother { audible: true, WatchingOnly { PresentationPage {} } } }
        },
    }
}

/// Gets what the slides of a shared presentation name, all of it at once, and
/// says which of `paths` the server had.
///
/// A picture is fetched, and so is a presentation, which has to be read here to
/// know what happens on its pages. A PDF is not: the viewer in the page reads it
/// from the server in pieces, the ones the slide on screen needs first, so that a
/// large document does not have to arrive before anything is shown. See
/// [`crate::logic::pdf`].
#[cfg(target_arch = "wasm32")]
async fn fetch_media(
    client: &crate::logic::server::Client,
    session: Uuid,
    token: &str,
    paths: Vec<String>,
) -> Vec<String> {
    let fetched = paths.into_iter().map(|path| async move {
        if path.to_lowercase().ends_with(".pdf") {
            if !client.has_session_media(session, &path, Some(token)).await {
                return None;
            }
            let url = client.session_media_url(session, &path, Some(token));
            crate::logic::server::register_media_url(&path, url);
        } else {
            let bytes = client
                .session_media(session, &path, Some(token))
                .await
                .ok()?;
            crate::logic::settings::RepositoryType::store_web_file(&path, bytes);
        }
        Some(path)
    });
    futures_util::future::join_all(fetched)
        .await
        .into_iter()
        .flatten()
        .collect()
}

/// Marks what is inside it as only watching the presentation — see
/// [`crate::components::presentation_components::WatchOnly`]. A component of
/// its own because a context is provided by a component, and the session
/// page's own scope also draws the controlling console.
#[cfg(target_arch = "wasm32")]
#[component]
fn WatchingOnly(children: Element) -> Element {
    use_context_provider(|| crate::components::presentation_components::WatchOnly);
    children
}

/// Marks the videos inside it as playing on another computer, heard here or
/// not. Without it a page takes itself for the one the room sees, and plays a
/// video from where it likes.
#[cfg(target_arch = "wasm32")]
#[component]
fn VideosOfAnother(audible: bool, children: Element) -> Element {
    use_context_provider(|| crate::components::presentation_components::VideoElsewhere { audible });
    children
}

// ── Running orders kept on a server ──────────────────────────────────────────

/// One running order on one server, as the list shows it.
#[derive(Clone, PartialEq)]
struct ListedSelection {
    instance: ServerInstance,
    tenant: Uuid,
    summary: cantara_api::SelectionSummary,
}

impl ListedSelection {
    fn opened(&self) -> OpenedOrder {
        OpenedOrder {
            instance: self.instance.uuid,
            tenant: self.tenant,
            selection: self.summary.uuid,
            name: self.summary.name.clone(),
        }
    }
}

/// Says that a presentation of a running order is running, and offers what
/// the user may do with it.
#[component]
fn RunningNow(
    instance: ServerInstance,
    running: cantara_api::RunningSession,
    #[props(default)] onopen: Option<EventHandler<()>>,
) -> Element {
    let offers = running
        .access
        .filter(|_| running.member_link.is_some())
        .map(|access| {
            crate::logic::remote::discover::offers_for_member(
                &instance,
                running.session,
                &running.name,
                access,
            )
        })
        .unwrap_or_default();
    rsx! {
        span { class: "running-now",
            { t!("remote.running_by", name = running.owner.display_name).to_string() }
            if offers.is_empty() {
                small { { format!(" – {}", t!("remote.no_access")) } }
            }
        }
        if !offers.is_empty() {
            crate::components::remote_offers::OfferButtons { offers, onopen }
        }
    }
}

/// How often it is asked whether a presentation of the running order on
/// screen has begun.
const ASK_WHAT_IS_RUNNING: std::time::Duration = std::time::Duration::from_secs(20);

/// Above the running order, while somebody presents it: that they do, and the
/// way to it. For one that was opened from a server or saved to one.
#[component]
pub fn RunningOnServer(
    selected_items: Signal<Vec<crate::logic::states::SelectedItemRepresentation>>,
) -> Element {
    let settings = use_settings();
    let mut opened = use_opened_order();
    let mut running: Signal<Vec<cantara_api::RunningSession>> = use_signal(Vec::new);

    // An emptied running order is the beginning of another one.
    let is_empty = use_memo(move || selected_items.read().is_empty());
    use_effect(move || {
        if is_empty() && opened.peek().is_some() {
            opened.set(None);
        }
    });

    let mut asking = use_future(move || async move {
        let Some(order) = opened.peek().clone() else {
            return;
        };
        loop {
            if let Some(client) = client_for(order.instance) {
                match client.selection(order.tenant, order.selection).await {
                    Ok(detail) => {
                        let ours = crate::logic::server::session::status()
                            .map(|sharing| sharing.session.uuid);
                        let now: Vec<_> = detail
                            .summary
                            .running
                            .into_iter()
                            .filter(|running| Some(running.session) != ours)
                            .collect();
                        if *running.peek() != now {
                            running.set(now);
                        }
                    }
                    // Out of reach for a moment is not over.
                    Err(crate::logic::server::ClientError::Unreachable(_)) => {}
                    Err(_) => running.set(Vec::new()),
                }
            }
            crate::logic::timer::sleep(ASK_WHAT_IS_RUNNING).await;
        }
    });
    use_effect(move || {
        let _ = opened.read();
        running.set(Vec::new());
        asking.restart();
    });

    let instance = opened.read().as_ref().and_then(|order| {
        settings
            .read()
            .server_instances
            .iter()
            .find(|instance| instance.uuid == order.instance)
            .cloned()
    });
    let Some(instance) = instance else {
        return rsx! {};
    };
    rsx! {
        for session in running() {
            div { key: "{session.session}", class: "running-presentation-bar running-on-server", role: "status",
                RunningNow { instance: instance.clone(), running: session }
            }
        }
    }
}

async fn list_selections(instances: Vec<ServerInstance>) -> (Vec<ListedSelection>, Vec<String>) {
    let mut listed = Vec::new();
    let mut problems = Vec::new();
    for instance in instances {
        let (Some(tenant), Some(client)) = (instance.tenant, client_for(instance.uuid)) else {
            continue;
        };
        match client.selections(tenant).await {
            Ok(selections) => {
                listed.extend(selections.into_iter().map(|summary| ListedSelection {
                    instance: instance.clone(),
                    tenant,
                    summary,
                }))
            }
            Err(error) => problems.push(format!("{}: {error}", instance.name)),
        }
    }
    (listed, problems)
}

/// Whether a running order is one that `query` asks for: every word typed is
/// in what the list says about it, or in its note.
fn is_searched_for(entry: &ListedSelection, query: &str) -> bool {
    let summary = &entry.summary;
    let said = [
        summary.name.as_str(),
        &day_of(summary),
        &summary.owner.display_name,
        &summary.note,
        &entry.instance.name,
    ]
    .join(" ")
    .to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| said.contains(word))
}

/// The day a running order is for, as the list shows it.
fn day_of(summary: &cantara_api::SelectionSummary) -> String {
    summary
        .date
        .map(|date| date.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "–".to_string())
}

/// The running order on screen, as a manifest a server keeps.
fn manifest_of(
    items: &[crate::logic::states::SelectedItemRepresentation],
) -> Result<serde_json::Value, String> {
    crate::logic::selection_io::write_server_manifest(
        items,
        &crate::logic::sourcefiles::read_source_file_bytes,
        &|file| {
            crate::logic::server::item_of(&file.path.to_string_lossy())
                .map(|item| (item.lineage, item.version))
        },
    )
    .map_err(|error| format!("{error:?}"))
}

/// Opening a running order from a server, and saving the one on screen to
/// one. Only where the program is logged in to a server.
#[component]
pub fn ServerSelectionsButton(
    selected_items: Signal<Vec<crate::logic::states::SelectedItemRepresentation>>,
) -> Element {
    let settings = use_settings();
    let mut open = use_signal(|| false);
    let usable = settings
        .read()
        .server_instances
        .iter()
        .any(|instance| instance.tenant.is_some());
    if !usable {
        return rsx! {};
    }
    rsx! {
        button {
            class: "outline secondary smaller-buttons",
            onclick: move |_| open.set(true),
            span { class: "mobile-only",
                crate::components::icons::Icon { icon: crate::components::icons::FaCloud }
            }
            span { class: "desktop-only", { t!("selection.server_selections").to_string() } }
        }
        if open() {
            ServerSelectionsDialog { open, selected_items }
        }
    }
}

#[component]
fn ServerSelectionsDialog(
    open: Signal<bool>,
    selected_items: Signal<Vec<crate::logic::states::SelectedItemRepresentation>>,
) -> Element {
    use crate::logic::selection_io::{
        AssetOrigin, import_designs, read_server_manifest, resolve_selection, selected_item_of,
    };
    use crate::logic::sourcefiles::SourceFile;

    let mut settings = use_settings();
    let source_files: Signal<Vec<SourceFile>> = use_source_files();
    let mut message: Signal<Option<String>> = use_signal(|| None);
    let mut generation = use_signal(|| 0u32);
    let mut query = use_signal(String::new);
    let mut opened = use_opened_order();
    let instances: Vec<ServerInstance> = settings.read().server_instances.clone();
    let listing = use_resource(move || {
        let _ = generation();
        list_selections(instances.clone())
    });

    let open_selection = move |listed: ListedSelection| {
        spawn(async move {
            let Some(client) = client_for(listed.instance.uuid) else {
                return;
            };
            let detail = match client.selection(listed.tenant, listed.summary.uuid).await {
                Ok(detail) => detail,
                Err(error) => {
                    message.set(Some(error.to_string()));
                    return;
                }
            };
            let document = match read_server_manifest(&detail.manifest) {
                Ok(document) => document,
                Err(error) => {
                    message.set(Some(format!("{error:?}")));
                    return;
                }
            };
            let known_divisions: Vec<_> = settings
                .read()
                .song_slide_settings
                .iter()
                .map(|named| named.settings.clone())
                .collect();
            let resolved = resolve_selection(
                &document,
                &source_files.read(),
                &settings.read().presentation_designs,
                &known_divisions,
            );
            let mut items = Vec::new();
            let mut missing = 0;
            for entry in &resolved.items {
                let item = match &entry.origin {
                    AssetOrigin::InLibrary(path) => selected_item_of(entry, Some(path.clone())),
                    AssetOrigin::Inline => selected_item_of(entry, None),
                    AssetOrigin::New | AssetOrigin::Missing => None,
                };
                match item {
                    Some(item) => items.push(item),
                    None => missing += 1,
                }
            }
            import_designs(&mut settings.write(), &resolved);
            selected_items.set(items);
            opened.set(Some(listed.opened()));
            if missing > 0 {
                message.set(Some(
                    t!("selection.server_selection_missing", count = missing).to_string(),
                ));
            } else {
                open.set(false);
            }
        });
    };

    let save_new = move |instance: ServerInstance| {
        spawn(async move {
            let (Some(tenant), Some(client)) = (instance.tenant, client_for(instance.uuid)) else {
                return;
            };
            let manifest = match manifest_of(&selected_items.read()) {
                Ok(manifest) => manifest,
                Err(error) => {
                    message.set(Some(error));
                    return;
                }
            };
            let Some(name) = prompt_box(
                t!("selection.server_selection_name").to_string(),
                String::new(),
            )
            .await
            else {
                return;
            };
            let request = cantara_api::SaveSelection {
                name,
                date: Some(chrono::Local::now().date_naive()),
                note: String::new(),
                manifest,
            };
            match client.create_selection(tenant, &request).await {
                Ok(saved) => {
                    opened.set(Some(OpenedOrder {
                        instance: instance.uuid,
                        tenant,
                        selection: saved.summary.uuid,
                        name: saved.summary.name,
                    }));
                    message.set(Some(t!("selection.server_selection_saved").to_string()));
                    generation += 1;
                }
                Err(error) => message.set(Some(error.to_string())),
            }
        });
    };

    let overwrite = move |listed: ListedSelection| {
        spawn(async move {
            if !confirm_box(
                t!(
                    "selection.server_selection_overwrite_confirm",
                    name = listed.summary.name.clone()
                )
                .to_string(),
            )
            .await
            {
                return;
            }
            let Some(client) = client_for(listed.instance.uuid) else {
                return;
            };
            let manifest = match manifest_of(&selected_items.read()) {
                Ok(manifest) => manifest,
                Err(error) => {
                    message.set(Some(error));
                    return;
                }
            };
            let request = cantara_api::SaveSelection {
                name: listed.summary.name.clone(),
                date: listed.summary.date,
                note: listed.summary.note.clone(),
                manifest,
            };
            match client
                .save_selection(listed.tenant, listed.summary.uuid, &request)
                .await
            {
                Ok(_) => {
                    opened.set(Some(listed.opened()));
                    message.set(Some(t!("selection.server_selection_saved").to_string()));
                    generation += 1;
                }
                Err(error) => message.set(Some(error.to_string())),
            }
        });
    };

    let has_items = !selected_items.read().is_empty();
    let instances: Vec<ServerInstance> = settings
        .read()
        .server_instances
        .iter()
        .filter(|instance| instance.tenant.is_some())
        .cloned()
        .collect();

    let found: Vec<ListedSelection> = match &*listing.read() {
        Some((listed, _)) => listed
            .iter()
            .filter(|entry| is_searched_for(entry, &query.read()))
            .cloned()
            .collect(),
        None => Vec::new(),
    };

    rsx! {
        div { class: "modal-overlay export-menu-overlay", onclick: move |_| open.set(false),
            div {
                class: "export-menu-modal import-modal server-selections-modal",
                role: "dialog",
                aria_modal: "true",
                aria_label: t!("selection.server_selections_title").to_string(),
                onclick: move |event: Event<MouseData>| event.stop_propagation(),
                h3 { { t!("selection.server_selections_title").to_string() } }
                if has_items {
                    for instance in instances {
                        button {
                            class: "smaller-buttons",
                            onclick: {
                                move |_| save_new(instance.clone())
                            },
                            { t!("selection.server_selection_save", server = instance.name).to_string() }
                        }
                    }
                }
                match listing.read().clone() {
                    None => rsx! { p { aria_busy: "true", { t!("settings.server_asking").to_string() } } },
                    Some((listed, problems)) => rsx! {
                        for problem in problems { p { class: "muted", { problem } } }
                        if listed.is_empty() {
                            p { class: "muted", { t!("selection.server_selections_none").to_string() } }
                        } else {
                            input {
                                id: "server-selection-search",
                                r#type: "search",
                                aria_label: t!("selection.server_selections_search").to_string(),
                                placeholder: t!("selection.server_selections_search").to_string(),
                                value: "{query}",
                                // The selection sends what is typed to its own search.
                                onkeydown: |event: Event<KeyboardData>| event.stop_propagation(),
                                oninput: move |event| query.set(event.value()),
                            }
                            if found.is_empty() {
                                p { class: "muted", { t!("selection.server_selections_not_found").to_string() } }
                            }
                        }
                        div { class: "server-selection-list",
                            table {
                                tbody {
                                    for entry in found {
                                        tr { key: "{entry.summary.uuid}",
                                            td {
                                                strong { { entry.summary.name.clone() } }
                                                br {}
                                                small { class: "muted",
                                                    {
                                                        format!(
                                                            "{} · {} · {}",
                                                            day_of(&entry.summary),
                                                            entry.summary.owner.display_name,
                                                            t!("selection.server_selection_items", count = entry.summary.item_count),
                                                        )
                                                    }
                                                }
                                                for running in entry.summary.running.clone() {
                                                    div { key: "{running.session}", class: "server-selection-running",
                                                        RunningNow {
                                                            instance: entry.instance.clone(),
                                                            running,
                                                            onopen: move |()| open.set(false),
                                                        }
                                                    }
                                                }
                                            }
                                            td {
                                                button {
                                                    class: "smaller-buttons",
                                                    onclick: {
                                                        move |_| open_selection(entry.clone())
                                                    },
                                                    { t!("selection.server_selection_open").to_string() }
                                                }
                                                if has_items && entry.summary.role >= cantara_api::Role::Write {
                                                    button {
                                                        class: "smaller-buttons secondary",
                                                        onclick: {
                                                            let entry = entry.clone();
                                                            move |_| overwrite(entry.clone())
                                                        },
                                                        { t!("selection.server_selection_overwrite").to_string() }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
                if let Some(message) = message() {
                    p { role: "status", { message } }
                }
                button { class: "secondary smaller-buttons", onclick: move |_| open.set(false),
                    { t!("selection.server_selections_close").to_string() }
                }
            }
        }
    }
}

// ── Designs and slide divisions shared on a server ───────────────────────────

/// Where the background picture of a design taken over from a server is put.
fn picture_folder() -> std::path::PathBuf {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::logic::settings::get_settings_folder()
            .map(|folder| folder.join("design-pictures"))
            .unwrap_or_else(std::env::temp_dir)
    }
    #[cfg(target_arch = "wasm32")]
    {
        std::path::PathBuf::new()
    }
}

/// The designs and slide divisions an organisation shares on a server: taken
/// over into this program's own lists, or this program's own ones offered to
/// everybody there (Q9 of `docs/specs/0008-server-version.md`). A design taken
/// over is a copy; changing it here changes nobody else's.
#[component]
fn ServerDesigns(instance: Uuid, tenant: Uuid) -> Element {
    use crate::logic::settings::{PresentationDesign, SongSlideSettings};
    use cantara_api::{SaveSettings, SettingsKind};

    let mut settings = use_settings();
    let mut generation = use_signal(|| 0u32);
    let mut message: Signal<Option<String>> = use_signal(|| None);
    let entries = use_resource(move || async move {
        let _ = generation();
        match client_for(instance) {
            Some(client) => client
                .settings(tenant)
                .await
                .map_err(|error| error.to_string()),
            None => Err(t!("settings.server_unknown").to_string()),
        }
    });

    let take_over = move |entry: cantara_api::SettingsEntry| {
        spawn(async move {
            // A design that travelled with its package brings its fonts and
            // its background picture; the same import that opens a
            // `.cantara-design.zip` takes it in.
            if entry.kind == SettingsKind::Design && entry.has_package {
                let package = match client_for(instance) {
                    Some(client) => {
                        client
                            .settings_package(tenant, "design", entry.lineage)
                            .await
                    }
                    None => return,
                };
                let imported = package
                    .map_err(|error| error.to_string())
                    .and_then(|bytes| {
                        crate::logic::settings_io::read_design(&bytes)
                            .map_err(|error| format!("{error:?}"))
                    })
                    .and_then(|package| {
                        let folder = picture_folder();
                        crate::logic::settings_io::import_design(
                            &mut settings.write(),
                            &package,
                            &folder,
                        )
                        .map_err(|error| format!("{error:?}"))
                    });
                message.set(Some(match imported {
                    Ok(_) => {
                        t!("settings.server_design_taken", name = entry.name.clone()).to_string()
                    }
                    Err(error) => {
                        t!("settings.server_design_unreadable", reason = error).to_string()
                    }
                }));
                return;
            }
            let taken = match entry.kind {
                SettingsKind::Design => {
                    serde_json::from_value::<PresentationDesign>(entry.body.clone())
                        .map(|design| settings.write().presentation_designs.push(design))
                }
                SettingsKind::SlideSettings => {
                    serde_json::from_value::<SongSlideSettings>(entry.body.clone())
                        .map(|division| settings.write().song_slide_settings.push(division))
                }
            };
            message.set(Some(match taken {
                Ok(()) => t!("settings.server_design_taken", name = entry.name.clone()).to_string(),
                Err(error) => t!(
                    "settings.server_design_unreadable",
                    reason = error.to_string()
                )
                .to_string(),
            }));
        });
    };

    let publish = move |kind: SettingsKind, index: usize| {
        let (name, body) = match kind {
            SettingsKind::Design => {
                let Some(design) = settings.read().presentation_designs.get(index).cloned() else {
                    return;
                };
                (design.name.clone(), serde_json::to_value(&design))
            }
            SettingsKind::SlideSettings => {
                let Some(division) = settings.read().song_slide_settings.get(index).cloned() else {
                    return;
                };
                (division.name.clone(), serde_json::to_value(&division))
            }
        };
        let Ok(body) = body else { return };
        // A design goes with its package — its fonts and background picture
        // — so that it looks the same wherever it is taken over.
        let package = match kind {
            SettingsKind::Design => settings
                .read()
                .presentation_designs
                .get(index)
                .and_then(|design| {
                    crate::logic::settings_io::write_design(
                        design,
                        &crate::logic::sourcefiles::read_source_file_bytes,
                    )
                    .ok()
                })
                .map(|(_, bytes)| bytes),
            SettingsKind::SlideSettings => None,
        };
        spawn(async move {
            let Some(client) = client_for(instance) else {
                return;
            };
            let request = SaveSettings {
                name: name.clone(),
                body,
                base_version: None,
            };
            let path = kind.as_str();
            let published = match client.publish_settings(tenant, path, &request).await {
                Ok(entry) => match package {
                    Some(bytes) => {
                        client
                            .put_settings_package(tenant, path, entry.lineage, bytes)
                            .await
                    }
                    None => Ok(entry),
                },
                Err(error) => Err(error),
            };
            match published {
                Ok(_) => {
                    message.set(Some(
                        t!("settings.server_design_published", name = name).to_string(),
                    ));
                    generation += 1;
                }
                Err(error) => message.set(Some(error.to_string())),
            }
        });
    };

    let local_designs: Vec<String> = settings
        .read()
        .presentation_designs
        .iter()
        .map(|design| design.name.clone())
        .collect();
    let local_divisions: Vec<String> = settings
        .read()
        .song_slide_settings
        .iter()
        .enumerate()
        .map(|(index, division)| {
            if division.name.is_empty() {
                format!("#{}", index + 1)
            } else {
                division.name.clone()
            }
        })
        .collect();

    rsx! {
        details {
            summary { { t!("settings.server_designs").to_string() } }
            match entries.read().clone() {
                None => rsx! { p { aria_busy: "true" } },
                Some(Err(error)) => rsx! { p { class: "muted", { error } } },
                Some(Ok(entries)) => rsx! {
                    if entries.is_empty() {
                        p { class: "muted", { t!("settings.server_designs_none").to_string() } }
                    }
                    ul {
                        for entry in entries {
                            li { key: "{entry.lineage}",
                                {
                                    format!(
                                        "{} ({})",
                                        entry.name,
                                        match entry.kind {
                                            SettingsKind::Design => t!("settings.server_kind_design"),
                                            SettingsKind::SlideSettings => t!("settings.server_kind_slides"),
                                        }
                                    )
                                }
                                " "
                                a {
                                    href: "#",
                                    onclick: {
                                        move |event: Event<MouseData>| {
                                            event.prevent_default();
                                            take_over(entry.clone());
                                        }
                                    },
                                    { t!("settings.server_design_take").to_string() }
                                }
                            }
                        }
                    }
                },
            }
            label {
                { t!("settings.server_design_publish").to_string() }
                select {
                    onchange: move |event| {
                        let value = event.value();
                        if let Some((kind, index)) = value.split_once(':') {
                            let index: usize = index.parse().unwrap_or(usize::MAX);
                            match kind {
                                "design" => publish(SettingsKind::Design, index),
                                "slides" => publish(SettingsKind::SlideSettings, index),
                                _ => {}
                            }
                        }
                    },
                    option { value: "", selected: true, "—" }
                    for (index, name) in local_designs.iter().enumerate() {
                        option { value: "design:{index}", { format!("{} ({})", name, t!("settings.server_kind_design")) } }
                    }
                    for (index, name) in local_divisions.iter().enumerate() {
                        option { value: "slides:{index}", { format!("{} ({})", name, t!("settings.server_kind_slides")) } }
                    }
                }
            }
            if let Some(message) = message() {
                p { role: "status", { message } }
            }
        }
    }
}

/// Who is logged in, in the web build a server serves — the counterpart of
/// the instance card the desktop shows.
#[component]
pub fn ServerAccount() -> Element {
    let settings = use_settings();
    let instance = settings
        .read()
        .server_instance(crate::logic::server::SAME_ORIGIN)
        .cloned();
    let Some(instance) = instance else {
        return rsx! {};
    };
    let logout = move |_| async move {
        if let Some(client) = client_for(crate::logic::server::SAME_ORIGIN) {
            let _ = client.logout().await;
        }
        #[cfg(all(target_arch = "wasm32", feature = "server-client"))]
        crate::logic::server::web::forget_everything().await;
        #[cfg(target_arch = "wasm32")]
        if let Some(window) = web_sys::window() {
            let _ = window.location().set_href("/login");
        }
    };
    rsx! {
        hgroup {
            h3 { { t!("admin.account").to_string() } }
            p { { t!("settings.server_logged_in_as", user = instance.user_name, email = instance.user_email).to_string() } }
        }
        p { { format!("{} — {}", instance.name, instance.tenant_name) } }
        div { class: "grid",
            Link { class: "secondary", to: crate::Route::AdminPage {}, { t!("admin.open").to_string() } }
            button { class: "smaller-buttons secondary", onclick: logout, { t!("admin.logout").to_string() } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_order_is_found_by_everything_the_list_says_about_it() {
        let entry = ListedSelection {
            instance: ServerInstance {
                uuid: Uuid::nil(),
                url: "https://cantara.example.org".to_string(),
                name: "Gemeindeserver".to_string(),
                tenant: None,
                tenant_name: String::new(),
                user_email: String::new(),
                user_name: String::new(),
                sharing: true,
                token_fallback: None,
            },
            tenant: Uuid::nil(),
            summary: cantara_api::SelectionSummary {
                running: Vec::new(),
                uuid: Uuid::nil(),
                name: "Ökumenischer Gottesdienst".to_string(),
                date: chrono::NaiveDate::from_ymd_opt(2026, 12, 20),
                note: "mit Chor".to_string(),
                owner: cantara_api::UserRef {
                    uuid: Uuid::nil(),
                    display_name: "Anna Muster".to_string(),
                },
                updated_at: Default::default(),
                item_count: 5,
                role: cantara_api::Role::Read,
            },
        };
        for query in [
            "",
            "ökum",
            "20.12.",
            "anna gottes",
            "CHOR",
            " gemeindeserver ",
        ] {
            assert!(is_searched_for(&entry, query), "{query:?}");
        }
        for query in ["Advent", "anna advent"] {
            assert!(!is_searched_for(&entry, query), "{query:?}");
        }
    }
}
