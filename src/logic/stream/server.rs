//! The HTTP server that offers the presentation to the network.
//!
//! It runs on a Tokio runtime of its own, on a thread of its own. The window
//! must not be able to stall it and it must not be able to stall the window —
//! a viewer whose phone went to sleep mid-song is not a reason for a slide
//! change to wait, and a slow slide change is not a reason for a viewer to be
//! dropped.
//!
//! What passes between the two is one [`watch`] channel carrying the current
//! [`StreamState`], and one map of pictures. The program writes; every viewer
//! reads. Nothing is polled: a viewer's connection sleeps until the state it
//! is watching changes, which is what makes a slide change appear on a phone
//! at the same moment it appears on the wall.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, RwLock};
use uuid::Uuid;

use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::serve::ListenerExt;
use axum::{Json, Router};
use tokio::sync::watch;

use super::protocol::StreamState;
use crate::components::presentation_components::{ENGRAVE_JS, ENGRAVE_MARKER};

/// The page a viewer is served. Self-contained on purpose: a phone on a church
/// network should need nothing but the one address.
const VIEWER_PAGE: &str = include_str!("../../../assets/stream_viewer.html");

/// The engraver, for the slides that carry a staff.
///
/// Served rather than inlined — half a megabyte of library in front of the
/// first slide would be paid for by every viewer of every service, and most
/// services have no notation in them at all. Served *by Cantara* rather than
/// fetched from a CDN, because the network this runs on frequently has no way
/// out: the same reason the presentation window loads it from `node_modules`.
///
/// Compressed by `build.rs`, and sent that way: every phone in the hall may be
/// asking for it at once, over one wi-fi.
const ABCJS_GZIP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/abcjs.js.gz"));

/// The name of the cookie a viewer is given once they have proved they know
/// the password.
const SESSION_COOKIE: &str = "cantara_stream";

/// A picture a slide refers to, ready to be served.
#[derive(Clone)]
pub struct Media {
    /// Shared between all requests for it, not copied for each.
    pub bytes: Bytes,
    pub content_type: &'static str,
    /// What these particular bytes are, so a viewer can be told "still the
    /// same" without them being sent again — and, more importantly, told that
    /// they are *not* the same when the picture behind them has changed.
    pub etag: String,
}

/// What one view shows, ready to be sent.
///
/// Written out once, however many are watching: each viewer's connection sends
/// these same bytes.
struct Published {
    state: StreamState,
    /// The complete server-sent event.
    event: Bytes,
}

impl Published {
    fn new(mut state: StreamState, revision: u64) -> Self {
        state.revision = revision;
        let update = serde_json::to_string(&state.update(revision)).unwrap_or_default();
        Published {
            event: Bytes::from(format!("data: {update}\n\n")),
            state,
        }
    }
}

/// What the server and the program both reach into.
struct Shared {
    /// The current state of every view being served, by the view's identity.
    ///
    /// Viewers wait on this rather than asking for it. One channel rather than
    /// one per view: a change to any of them wakes every viewer, each of which
    /// then looks at its own and sends nothing when its own has not moved. A
    /// hall's worth of phones is a hall's worth of sleeping tasks either way,
    /// and one channel is one thing to keep in step.
    states: watch::Sender<Arc<HashMap<Uuid, Arc<Published>>>>,

    /// Which view each address serves.
    ///
    /// The router is built once, when the server goes up, and what is on offer
    /// arrives afterwards — Cantara says so over the socket. So the paths
    /// cannot be routes: they are looked up here, by the fallback handler, and
    /// change while the server stays up.
    paths: RwLock<HashMap<String, Uuid>>,
    /// The pictures the running order refers to, by the name the state gives
    /// them.
    media: RwLock<HashMap<String, Media>>,
    /// Changes whenever a picture has been added to them.
    media_arrived: watch::Sender<()>,
    /// Where the videos are, by the same kind of id the pictures use.
    ///
    /// A path rather than the bytes, which every other kind of media is held
    /// as: a service video is tens or hundreds of megabytes, holding it in
    /// memory would cost that much for as long as the presentation runs, and
    /// it is served in pieces anyway — a browser asks for the part it is about
    /// to play, so the whole file is never wanted at once. See
    /// [`crate::logic::video::parse_byte_range`].
    videos: RwLock<HashMap<String, std::path::PathBuf>>,
    /// What a viewer has to know. Empty means anyone may watch.
    ///
    /// `None` means the stream is switched off: the server is up for the
    /// presenter console instead, which is a switch of its own. Both are
    /// served from this one socket — see [`crate::logic::network_server`].
    ///
    /// Watched by every viewer's connection: whoever came in by a password
    /// that no longer holds has to give the new one.
    door: watch::Sender<Door>,
    /// Who has been guessing at the password.
    attempts: Attempts,
    /// Goes true once, when the server should stop.
    ///
    /// The accept loop is not the only thing that has to hear about this. A
    /// viewer's event stream never ends by itself — that is what makes it a
    /// live stream — so a graceful shutdown that only stops accepting waits
    /// for every open browser tab, which from the presenter's side looks
    /// exactly like the program hanging.
    stopping: watch::Sender<bool>,
}

/// Who is let in to something that is served to the network.
pub(crate) struct Door {
    /// What a browser has to give. Empty means anyone who can reach the
    /// address is let in, and `None` means that it is switched off.
    pub(crate) password: Option<String>,
    /// Handed out once it has been given. Made anew with every password:
    /// somebody who was let in with the old one has not given the new one.
    pub(crate) session: String,
}

impl Door {
    pub(crate) fn with(password: Option<String>) -> Self {
        Door {
            password,
            session: new_session_token(),
        }
    }

    /// Asks for `password` from now on. The same one again changes nothing,
    /// and nobody is put out by it.
    pub(crate) fn take(door: &watch::Sender<Door>, password: Option<String>) {
        door.send_if_modified(|door| {
            let changed = door.password != password;
            if changed {
                *door = Door::with(password);
            }
            changed
        });
    }
}

/// How often one device may give a wrong password within [`ATTEMPTS_WINDOW`].
const ATTEMPTS_ALLOWED: usize = 10;
const ATTEMPTS_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);

/// A brake on guessing a password, for each device by itself: somebody trying
/// out words must not keep the operator from logging in.
///
/// Making a wrong answer wait is not enough. Nothing keeps a program from
/// asking a thousand times at once and waiting for all of them together.
#[derive(Default)]
pub(crate) struct Attempts(std::sync::Mutex<HashMap<IpAddr, Vec<std::time::Instant>>>);

impl Attempts {
    /// Whether `is_right` — or `None` where it is not even asked, because
    /// there were too many wrong ones from there.
    pub(crate) fn check(&self, from: IpAddr, is_right: impl FnOnce() -> bool) -> Option<bool> {
        // Counted and answered under one lock, so that asking at the same
        // time is no way around it.
        let mut wrong = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = std::time::Instant::now();
        wrong.retain(|_, at| {
            at.retain(|at| now.duration_since(*at) < ATTEMPTS_WINDOW);
            !at.is_empty()
        });
        if wrong
            .get(&from)
            .is_some_and(|at| at.len() >= ATTEMPTS_ALLOWED)
        {
            return None;
        }
        let right = is_right();
        if right {
            wrong.remove(&from);
        } else {
            wrong.entry(from).or_default().push(now);
        }
        Some(right)
    }
}

/// The device a request comes from. All those of which it is not known count
/// as one.
pub(crate) fn device_of(extensions: &Extensions) -> IpAddr {
    extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), |from| from.0.ip())
}

/// What somebody is told who has guessed too often.
pub(crate) fn too_many_attempts() -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, "60")],
        "too many attempts",
    )
        .into_response()
}

impl Shared {
    /// Whether a request may be answered.
    ///
    /// With no password there is nothing to prove, which is the ordinary case
    /// in a hall: a congregation should not have to log in to read the words.
    fn may_watch(&self, headers: &HeaderMap) -> bool {
        may_watch(&self.door.borrow(), headers)
    }
}

/// Whether a request may see what the stream shows, going by its `door`.
pub(crate) fn may_watch(door: &Door, headers: &HeaderMap) -> bool {
    match door.password.as_deref() {
        None => return false,
        Some("") => return true,
        Some(_) => {}
    }
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|cookie| cookie.trim().split_once('='))
        .any(|(name, value)| name == SESSION_COOKIE && value == door.session)
}

/// A running server. Dropping it stops it.
pub struct StreamServer {
    shared: Arc<Shared>,
    /// The thread the runtime lives on, so that stopping can be waited for.
    thread: Option<std::thread::JoinHandle<()>>,
    /// Counts the states published, so a viewer can tell one from the next.
    revision: u64,
    port: u16,
}

impl StreamServer {
    /// Puts the server up on `port`.
    ///
    /// Returns what went wrong rather than panicking: the port may well be
    /// taken, and that is something to tell the user about, not to fall over
    /// on in the middle of preparing a service.
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "the helper starts it with the console's routes")
    )]
    pub fn start(port: u16, password: Option<String>) -> Result<StreamServer, String> {
        Self::start_with(port, password, Router::new())
    }

    /// The same, with another set of routes served from the same socket.
    ///
    /// This is what makes one address enough for the whole of Cantara's
    /// network side: the presenter console's routes are handed in here rather
    /// than binding a second port. See [`crate::logic::network_server`].
    pub fn start_with(
        port: u16,
        password: Option<String>,
        alongside: Router,
    ) -> Result<StreamServer, String> {
        let shared = Arc::new(Shared {
            states: watch::channel(Arc::new(HashMap::new())).0,
            paths: RwLock::new(HashMap::new()),
            media: RwLock::new(HashMap::new()),
            media_arrived: watch::channel(()).0,
            videos: RwLock::new(HashMap::new()),
            door: watch::channel(Door::with(password)).0,
            attempts: Attempts::default(),
            stopping: watch::channel(false).0,
        });

        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u16, String>>();

        let thread_shared = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("cantara-stream".to_string())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        let _ = ready_tx.send(Err(format!("no runtime for the server: {error}")));
                        return;
                    }
                };

                runtime.block_on(async move {
                    let address = SocketAddr::new(bind_address(), port);
                    let listener = match bind(address).await {
                        Ok(listener) => listener,
                        Err(error) => {
                            let _ = ready_tx.send(Err(describe_bind_failure(port, &error)));
                            return;
                        }
                    };
                    // The port that was actually taken. A `port` of 0 asks
                    // the operating system for any free one, and the answer is
                    // what a user has to be shown.
                    let bound = match listener.local_addr() {
                        Ok(address) => address.port(),
                        Err(error) => {
                            let _ = ready_tx.send(Err(format!("the server has no address: {error}")));
                            return;
                        }
                    };
                    let _ = ready_tx.send(Ok(bound));

                    // Politely first: stop accepting, let what is in flight
                    // finish.
                    let graceful = {
                        let mut stopping = thread_shared.stopping.subscribe();
                        async move {
                            let _ = stopping.wait_for(|stopping| *stopping).await;
                        }
                    };
                    // And then, shortly after, regardless. A viewer who leaves
                    // a tab open must not be able to hold the program still,
                    // and the alternative to a deadline here is a switch that
                    // sometimes never comes back.
                    let deadline = {
                        let mut stopping = thread_shared.stopping.subscribe();
                        async move {
                            let _ = stopping.wait_for(|stopping| *stopping).await;
                            tokio::time::sleep(STOP_DEADLINE).await;
                        }
                    };

                    // With the address each request comes from, for
                    // [`Attempts`].
                    let app = router(thread_shared)
                        .merge(alongside)
                        .into_make_service_with_connect_info::<SocketAddr>();
                    tokio::select! {
                        served = axum::serve(listener.tap_io(send_at_once), app)
                            .with_graceful_shutdown(graceful) => {
                            if let Err(error) = served {
                                log::error!("the streaming server stopped: {error}");
                            }
                        }
                        _ = deadline => {
                            log::warn!(
                                "a viewer was still connected when streaming was                                  switched off; stopping without waiting for it"
                            );
                        }
                    }
                });
            })
            .map_err(|error| format!("no thread for the server: {error}"))?;

        // Wait for the socket, so that a port already in use is reported here
        // rather than as a viewer failing to connect later.
        let port = match ready_rx.recv() {
            Ok(Ok(bound)) => bound,
            Ok(Err(error)) => {
                let _ = thread.join();
                return Err(error);
            }
            Err(_) => {
                let _ = thread.join();
                return Err("the streaming server stopped before it started".to_string());
            }
        };

        Ok(StreamServer {
            shared,
            thread: Some(thread),
            revision: 0,
            port,
        })
    }

    /// Starts or stops offering the stream to viewers, leaving the server up:
    /// the console may still be being served from the same socket.
    pub fn set_viewer(&self, password: Option<String>) {
        Door::take(&self.shared.door, password);
    }

    /// Who is let in to the stream, for whoever offers the same to programs.
    pub(crate) fn door(&self) -> watch::Receiver<Door> {
        self.shared.door.subscribe()
    }

    /// The port the server actually took, which is not the one that was asked
    /// for when that was 0.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Tells every viewer where the presentation now stands.
    ///
    /// Cheap and safe to call on every change: a viewer that is asleep misses
    /// the intermediate states and is woken with the latest, which is the only
    /// one that was ever worth having.
    pub fn publish(&mut self, states: HashMap<Uuid, StreamState>) {
        let before = Arc::clone(&self.shared.states.borrow());
        let states: HashMap<Uuid, Arc<Published>> = states
            .into_iter()
            .map(|(id, state)| {
                // A view that shows the same as before is left as it is, and
                // its viewers sleep on. The clock on a stage monitor ticks
                // every second, and is nothing to a hall full of phones.
                if let Some(known) = before.get(&id)
                    && known.state.update(0) == state.update(0)
                {
                    let known = if known.state.chapters == state.chapters
                        && known.state.design == state.design
                        && known.state.position == state.position
                    {
                        Arc::clone(known)
                    } else {
                        Arc::new(Published {
                            event: known.event.clone(),
                            state: StreamState {
                                revision: known.state.revision,
                                ..state
                            },
                        })
                    };
                    return (id, known);
                }
                self.revision += 1;
                (id, Arc::new(Published::new(state, self.revision)))
            })
            .collect();

        // `send_replace` rather than `send`: `send` reports failure when there
        // are no viewers *and leaves the value alone*, so everything published
        // before the first phone opened the address would be thrown away and
        // that viewer would arrive to a presentation that had not started.
        // Nobody listening is the ordinary state of affairs here, not an
        // error.
        self.shared.states.send_replace(Arc::new(states));
    }

    /// Says which address serves which view.
    ///
    /// Called whenever Cantara changes what is on offer. The router cannot
    /// carry these — it is built before Cantara has said anything — so they
    /// are looked up per request instead. See [`Shared::paths`].
    pub fn set_paths(&self, paths: HashMap<String, Uuid>) {
        if let Ok(mut held) = self.shared.paths.write() {
            *held = paths;
        }
    }

    /// Hands over a picture a slide refers to, under the name the state gives
    /// it.
    pub fn publish_media(&self, id: String, bytes: Vec<u8>, content_type: &'static str) {
        let etag = format!("\"{:x}\"", md5::compute(&bytes));
        if let Ok(mut media) = self.shared.media.write() {
            media.insert(
                id,
                Media {
                    bytes: bytes.into(),
                    content_type,
                    etag,
                },
            );
        }
        self.shared.media_arrived.send_replace(());
    }
}

impl Drop for StreamServer {
    fn drop(&mut self) {
        // `send_replace` rather than `send`: a `watch` sender reports failure
        // and throws the value away when nobody is listening, and whether the
        // runtime happens to be subscribed yet is not something stopping
        // should depend on.
        self.shared.stopping.send_replace(true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn router(shared: Arc<Shared>) -> Router {
    let router = Router::new()
        .route("/", get(page))
        .route("/state", get(state))
        .route("/events", get(events))
        .route("/abcjs.js", get(abcjs))
        .route("/media/{id}", get(media))
        .route("/video/{id}", get(video))
        .route("/login", post(login))
        // Every other address a view may have been given. See [`page_at`].
        .fallback(page_at);

    router.with_state(shared)
}

/// The stylesheets of the components that draw a slide.
///
/// A viewer is served markup made by Cantara's own components — see
/// [`crate::components::stream_render`] — and those components' rules live
/// here. Without them the slide arrives correct and unstyled.
///
/// The same reasoning as the console's page, which compiles its stylesheets in
/// for the same reason: the network this page arrives on frequently has no way
/// out, and a second request that may not be answered is worse than a larger
/// first one.
///
/// `presentation.css` draws the slide itself. The other two are what a
/// *monitor* design needs — its layout is the presenter console's slide list,
/// shared rather than written twice, so the console's sheet comes with it.
const PRESENTATION_CSS: &str = include_str!("../../../assets/presentation.css");
const CONSOLE_CSS: &str = include_str!("../../../assets/presenter_console.css");
const MONITOR_CSS: &str = include_str!("../../../assets/monitor_view.css");

/// Fits a slide into its box, on the page as in the window.
///
/// The same file the window evaluates — see
/// [`crate::components::monitor_view::SLIDE_SCALE_JS`]. A slide's type is in
/// points, so a slide put into a smaller box overflows it; the factor has to be
/// measured, and measuring it twice in two dialects is how the two would come
/// to disagree.
const SLIDE_SCALE_JS: &str = include_str!("../../../assets/monitor_slide_scale.js");

/// Shortens the spoiler of a slide that is too tall for the screen, on the page
/// as in the window. The page has no Dioxus behind it to load the script.
const SLIDE_FIT_JS: &str = include_str!("../../../assets/slide_fit.js");

/// Loads a page again whose connection broke while it was loading.
///
/// The scripts at the end of such a page never arrive, and it says for as long
/// as it is open that it is loading. So the page is fetched a second time: when
/// that copy is here and the first is still not complete, it is not going to be.
///
/// It has to come first in the page, and be small, because whatever breaks off
/// before it cannot be helped. The page sets `cantaraIsWhole` at its end.
pub const WHOLE_PAGE_JS: &str = include_str!("../../../assets/whole_page.js");

/// Where [`VIEWER_PAGE`] expects [`WHOLE_PAGE_JS`].
const WHOLE_MARKER: &str = "/*CANTARA_WHOLE_PAGE*/";

/// Where [`VIEWER_PAGE`] expects those stylesheets.
const STYLE_MARKER: &str = "/*CANTARA_COMPONENT_STYLES*/";

/// Where [`VIEWER_PAGE`] expects to be told which view it is showing.
const VIEW_MARKER: &str = "CANTARA_VIEW_ID";

/// Where [`VIEWER_PAGE`] expects the slide-fitting script.
const SCALE_MARKER: &str = "/*CANTARA_SLIDE_SCALE*/";

/// Where [`VIEWER_PAGE`] expects the script that shortens the spoiler.
const FIT_MARKER: &str = "/*CANTARA_SLIDE_FIT*/";

/// The page for whichever view is served at `/`.
async fn page(State(shared): State<Arc<Shared>>) -> Response {
    let id = shared
        .paths
        .read()
        .ok()
        .and_then(|paths| paths.get("/").copied());
    served_page(id)
}

/// The page for a view served at some other address.
///
/// A fallback rather than a route, because the router is built when the server
/// goes up and the addresses arrive afterwards — Cantara says what is on offer
/// over the socket, and it may say something different halfway through a
/// service. A route cannot be added to a built router; a lookup can change
/// under one.
///
/// Only paths that are actually on offer are answered. Everything else is a
/// plain not-found, which is what an address that was never given out should
/// be.
async fn page_at(State(shared): State<Arc<Shared>>, uri: axum::http::Uri) -> Response {
    let path = uri.path();
    let found = shared
        .paths
        .read()
        .ok()
        .and_then(|paths| paths.get(path).copied());

    match found {
        Some(id) => served_page(Some(id)),
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

/// The viewer page, told which view it is showing.
///
/// The page sends the identity back with every request it makes, so that the
/// state it is given is the one for the address it was opened at. Without it
/// two views on one socket would be two addresses showing the same slides.
fn served_page(id: Option<Uuid>) -> Response {
    let page = dressed_viewer_page().replace(
        VIEW_MARKER,
        &id.map(|id| id.to_string()).unwrap_or_default(),
    );

    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], page).into_response()
}

/// The viewer page with the component stylesheets in it.
///
/// Split out from the handler so that what is served can be asserted on
/// without a socket.
fn dressed_viewer_page() -> String {
    VIEWER_PAGE
        .replace(
            STYLE_MARKER,
            &format!("{PRESENTATION_CSS}\n{CONSOLE_CSS}\n{MONITOR_CSS}"),
        )
        .replace(SCALE_MARKER, SLIDE_SCALE_JS)
        .replace(FIT_MARKER, SLIDE_FIT_JS)
        .replace(WHOLE_MARKER, WHOLE_PAGE_JS)
        .replace(ENGRAVE_MARKER, ENGRAVE_JS)
}

/// The engraver, asked for the first time a slide carries a staff.
///
/// Not behind the password: it is a public library, the same bytes anyone can
/// download from npm, and nothing about the service is in it. Behind the
/// password it would also have to be fetched again by every viewer who has not
/// logged in yet, which is the one case where the half megabyte hurts.
async fn abcjs(headers: HeaderMap) -> Response {
    let headers_of_script = [
        (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
        // The bytes only change when Cantara does, and a viewer's browser
        // should not fetch the library once per slide.
        (header::CACHE_CONTROL, "public, max-age=86400"),
        (header::VARY, "accept-encoding"),
    ];
    if takes_gzip(&headers) {
        let encoding = [(header::CONTENT_ENCODING, "gzip")];
        return (headers_of_script, encoding, ABCJS_GZIP).into_response();
    }

    let mut script = Vec::new();
    match std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(ABCJS_GZIP), &mut script) {
        Ok(_) => (headers_of_script, script).into_response(),
        Err(error) => {
            log::error!("the notation library cannot be unpacked: {error}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// Whether a request says it takes gzip. Every browser does; `q=0` is how a
/// client says that it does not.
fn takes_gzip(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|offer| {
            let mut parts = offer.split(';').map(str::trim);
            let is_gzip = parts
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case("gzip"));
            let refused = parts
                .filter_map(|part| part.strip_prefix("q="))
                .any(|weight| weight.parse() == Ok(0.0_f32));
            is_gzip && !refused
        })
}

/// The state as it stands. What the page asks for once, on opening.
/// Which view a request is asking about.
///
/// The page is told its own view when it is served — see [`page`] — and sends
/// it back with every request. Absent, or naming a view that is not being
/// served, reads as the first one on offer: a viewer who has bookmarked an
/// address from a service that has since been rearranged is better shown
/// something than an error.
#[derive(serde::Deserialize)]
struct Viewing {
    view: Option<Uuid>,
}

impl Shared {
    /// The state to answer a request with.
    fn state_for(&self, wanted: Option<Uuid>) -> StreamState {
        let states = self.states.borrow();

        if let Some(id) = wanted
            && let Some(state) = states.get(&id)
        {
            return state.state.clone();
        }

        // Not "whatever happens to be first": a `HashMap`'s first value is an
        // arbitrary one, so an address whose view is not being served would be
        // shown *somebody else's* — a monitor view on the address the
        // congregation was given, chosen at random and differently on the next
        // start.
        //
        // The bare address's view is the one sensible answer, since that is
        // what a viewer who typed the address without a path asked for. Where
        // even that is not being served there is nothing to show, and the page
        // is told to wait — which is true, and which an address that has just
        // been added says until Cantara has sent the offer that includes it.
        self.paths
            .read()
            .ok()
            .and_then(|paths| paths.get("/").copied())
            .and_then(|id| states.get(&id))
            .map(|published| published.state.clone())
            .unwrap_or_else(|| StreamState::waiting(0))
    }
}

async fn state(
    State(shared): State<Arc<Shared>>,
    axum::extract::Query(viewing): axum::extract::Query<Viewing>,
    headers: HeaderMap,
) -> Response {
    if !shared.may_watch(&headers) {
        return locked();
    }
    Json(shared.state_for(viewing.view)).into_response()
}

/// How long a viewer's connection is silent before it says it is still there.
const KEEP_ALIVE: std::time::Duration = std::time::Duration::from_secs(15);

/// The state, and every state after it, as server-sent events.
///
/// One long-lived response per viewer. It sleeps on the channel and writes
/// only when something has actually changed, so a hundred phones cost a
/// hundred sleeping tasks rather than a hundred requests a second.
async fn events(
    State(shared): State<Arc<Shared>>,
    axum::extract::Query(viewing): axum::extract::Query<Viewing>,
    headers: HeaderMap,
) -> Response {
    use futures_util::{StreamExt, stream};

    // Before the question below, so that no change can fall between the two.
    let mut door = shared.door.subscribe();
    if !shared.may_watch(&headers) {
        return locked();
    }

    let receiver = shared.states.subscribe();
    let wanted = viewing.view;
    // The bare address's view, read once: the stream below is long-lived and
    // must not hold the lock, and this is what it falls back to.
    let default_view = shared
        .paths
        .read()
        .ok()
        .and_then(|paths| paths.get("/").copied());

    // The first thing a viewer gets is where things stand *now*; after that,
    // every change as it happens.
    //
    // The order matters and is the whole of it: waiting for a change before
    // sending anything means a page that connects between two slides sits on
    // its loading placeholder until the next one — which, in the middle of a
    // reading, is minutes. So the state is yielded first and the wait comes
    // after.
    // Ends the stream when the server is stopping, so that closing down does
    // not have to wait for a viewer to close their tab — and when another
    // password is asked for, or none is taken any more. The page then finds
    // out by itself whether it has to ask for one.
    let stop = {
        let mut stopping = shared.stopping.subscribe();
        async move {
            tokio::select! {
                _ = stopping.wait_for(|stopping| *stopping) => {}
                _ = door.changed() => {}
            }
        }
    };

    // The last revision this viewer was told about, so that a change to
    // *another* view — which wakes every viewer, since they share one channel
    // — does not send this one a state it already has.
    let updates = stream::unfold(
        (receiver, true, None::<u64>),
        move |(mut receiver, first, last)| async move {
            loop {
                if !first {
                    tokio::select! {
                        changed = receiver.changed() => {
                            // The program has gone; the stream ends and the
                            // page reconnects.
                            changed.ok()?;
                        }
                        // A comment, which the page does not see. It keeps a
                        // router from closing a connection that is silent for
                        // the length of a sermon.
                        () = tokio::time::sleep(KEEP_ALIVE) => {
                            return Some((
                                Ok::<Bytes, std::convert::Infallible>(Bytes::from_static(b":\n\n")),
                                (receiver, false, last),
                            ));
                        }
                    }
                }

                let published = {
                    let held = receiver.borrow_and_update();
                    // The same rule as `state_for`: never somebody else's view
                    // chosen at random.
                    wanted
                        .and_then(|id| held.get(&id))
                        .or_else(|| default_view.and_then(|id| held.get(&id)))
                        .cloned()
                };
                let published = published
                    .unwrap_or_else(|| Arc::new(Published::new(StreamState::waiting(0), 0)));

                let revision = published.state.revision;
                if !first && Some(revision) == last {
                    // Somebody else's view moved. Back to sleep.
                    continue;
                }
                return Some((
                    Ok(published.event.clone()),
                    (receiver, false, Some(revision)),
                ));
            }
        },
    )
    .take_until(Box::pin(stop));

    (
        [
            (header::CONTENT_TYPE, "text/event-stream"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        Body::from_stream(updates),
    )
        .into_response()
}

/// Says where the video with this id is, so it can be served from there.
///
/// The path is kept rather than the bytes; see [`Shared::videos`].
impl StreamServer {
    pub fn publish_video(&self, id: String, path: std::path::PathBuf) {
        if let Ok(mut videos) = self.shared.videos.write() {
            videos.insert(id, path);
        }
    }

    /// Whether a video of that id has been published.
    pub fn has_video(&self, id: &str) -> bool {
        self.shared
            .videos
            .read()
            .map(|videos| videos.contains_key(id))
            .unwrap_or(false)
    }
}

/// Serves a video, in whatever piece of it the browser asked for.
///
/// Range requests are the whole point: without them a phone cannot seek, and
/// it will not begin playing until the entire file has arrived. The same
/// parsing as the desktop's own handler, so the two cannot drift apart —
/// see [`crate::logic::video::parse_byte_range`].
async fn video(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    use crate::logic::video::{ByteRange, parse_byte_range};
    use std::io::{Seek, SeekFrom};

    if !shared.may_watch(&headers) {
        return locked();
    }

    let found = shared
        .videos
        .read()
        .ok()
        .and_then(|videos| videos.get(&id).cloned());

    let Some(path) = found else {
        return (StatusCode::NOT_FOUND, "no such video").into_response();
    };

    // Only something that is a video by its name, exactly as the desktop's own
    // handler insists. Both are reached with an id the program registered, so
    // neither *should* ever be pointed at anything else — but the paths come
    // from a running order, and a running order can be imported from a file
    // somebody else wrote. This route is reachable from the network, so the
    // consequence of being wrong here is worse: every file the user running
    // Cantara can read, handed to anyone who can open the stream.
    if crate::logic::sourcefiles::SourceFileType::of(
        &path.file_name().unwrap_or_default().to_string_lossy(),
    ) != Some(crate::logic::sourcefiles::SourceFileType::Video)
    {
        return (StatusCode::FORBIDDEN, "not a video").into_response();
    }

    let Ok(mut file) = std::fs::File::open(&path) else {
        return (StatusCode::NOT_FOUND, "the video is no longer there").into_response();
    };
    let Ok(metadata) = file.metadata() else {
        return (StatusCode::NOT_FOUND, "the video cannot be read").into_response();
    };
    let length = metadata.len();

    let content_type = crate::logic::sourcefiles::mime_type_of_video(
        &path.file_name().unwrap_or_default().to_string_lossy(),
    );

    let asked = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);

    let (wanted, partial) = match &asked {
        Some(header) => match parse_byte_range(header, length) {
            Some(wanted) => (wanted, true),
            None => {
                // Refused rather than answered with the beginning of the file:
                // a player that asked to start ten minutes in and silently got
                // the opening would play the wrong thing.
                return (
                    StatusCode::RANGE_NOT_SATISFIABLE,
                    [(header::CONTENT_RANGE, format!("bytes */{length}"))],
                )
                    .into_response();
            }
        },
        None => match ByteRange::whole(length) {
            Some(whole) => (whole, false),
            None => return (StatusCode::NOT_FOUND, "the video is empty").into_response(),
        },
    };

    if file.seek(SeekFrom::Start(wanted.start)).is_err() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            "the video could not be read",
        )
            .into_response();
    }

    let status = if partial {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };

    let body = crate::logic::video::in_pieces(Box::new(file), wanted.length());
    let mut response = (status, body).into_response();
    let response_headers = response.headers_mut();
    response_headers.insert(header::CONTENT_LENGTH, HeaderValue::from(wanted.length()));
    if let Ok(value) = header::HeaderValue::from_str(content_type) {
        response_headers.insert(header::CONTENT_TYPE, value);
    }
    // Without this a browser will not seek at all: it reads the absence of the
    // header as "the whole file or nothing".
    response_headers.insert(
        header::ACCEPT_RANGES,
        header::HeaderValue::from_static("bytes"),
    );
    if partial
        && let Ok(value) = header::HeaderValue::from_str(&format!(
            "bytes {}-{}/{}",
            wanted.start, wanted.end, length
        ))
    {
        response_headers.insert(header::CONTENT_RANGE, value);
    }

    response
}

/// How long a request for a picture that is still being drawn is kept waiting.
const PICTURE_PATIENCE: std::time::Duration = std::time::Duration::from_secs(20);

impl Shared {
    /// The picture of that name, waiting for one that is on its way.
    ///
    /// A slide reaches a viewer before its picture is drawn: a page of a large
    /// PDF takes a phone a while. Answered with "not found", the viewer kept an
    /// empty slide until the next one.
    async fn picture(&self, id: &str) -> Option<Media> {
        let mut arrived = self.media_arrived.subscribe();
        let mut stopping = self.stopping.subscribe();
        let deadline = tokio::time::sleep(PICTURE_PATIENCE);
        tokio::pin!(deadline);

        loop {
            arrived.mark_unchanged();
            if let Some(picture) = self.media.read().ok()?.get(id).cloned() {
                return Some(picture);
            }
            if !self.expects(id) {
                return None;
            }
            tokio::select! {
                _ = arrived.changed() => {}
                _ = stopping.wait_for(|stopping| *stopping) => return None,
                () = &mut deadline => return None,
            }
        }
    }

    /// Whether any view shows a picture of that name.
    fn expects(&self, id: &str) -> bool {
        self.states.borrow().values().any(|published| {
            let state = &published.state;
            state.html.contains(id) || state.media().iter().any(|name| name == id)
        })
    }
}

async fn media(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if !shared.may_watch(&headers) {
        return locked();
    }
    let Some(picture) = shared.picture(&id).await else {
        return (StatusCode::NOT_FOUND, "no such picture").into_response();
    };

    // A picture is named after where it came from, not after what is in it —
    // so the same name can come to mean different bytes, when someone edits
    // their background between two services. Telling a browser to keep it for
    // good, as this used to, meant it never saw the new one. It is kept, but
    // checked: an unchanged picture costs one small answer, and a changed one
    // is fetched again.
    let unchanged = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|given| given.split(',').any(|tag| tag.trim() == picture.etag));

    let Ok(etag) = HeaderValue::from_str(&picture.etag) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "bad picture name").into_response();
    };
    let caching = [
        (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
        (header::ETAG, etag),
    ];

    if unchanged {
        return (StatusCode::NOT_MODIFIED, caching).into_response();
    }
    (
        caching,
        [(header::CONTENT_TYPE, picture.content_type)],
        picture.bytes,
    )
        .into_response()
}

#[derive(serde::Deserialize)]
struct Login {
    password: String,
}

/// Takes a password and, if it is the right one, hands out a session.
async fn login(
    State(shared): State<Arc<Shared>>,
    extensions: Extensions,
    Json(given): Json<Login>,
) -> Response {
    let door = shared.door.borrow();
    let Some(password) = door.password.as_deref() else {
        // The stream is switched off; there is nothing to log in to.
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    match shared.attempts.check(device_of(&extensions), || {
        constant_time_eq(given.password.as_bytes(), password.as_bytes())
    }) {
        Some(true) => {}
        Some(false) => return (StatusCode::UNAUTHORIZED, "wrong password").into_response(),
        None => return too_many_attempts(),
    }

    let cookie = session_cookie(&door.session);
    match HeaderValue::from_str(&cookie) {
        Ok(cookie) => ([(header::SET_COOKIE, cookie)], "welcome").into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn locked() -> Response {
    (StatusCode::UNAUTHORIZED, "a password is needed").into_response()
}

/// Compares two secrets without giving away where they first differ.
///
/// Overkill for a password on a church network, and cheap enough that there is
/// no reason to write the version that leaks.
pub(crate) fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |differences, (a, b)| differences | (a ^ b))
        == 0
}

/// The cookie that says a viewer has given the password.
///
/// `HttpOnly` because nothing on the viewer's page has any business reading
/// it: the cookie is set by the server and sent back by the browser, and no
/// script is part of that. It costs nothing and takes the cookie out of reach
/// of anything that might one day manage to run on the page.
fn session_cookie(session: &str) -> String {
    format!("{SESSION_COOKIE}={session}; Path=/; SameSite=Lax; HttpOnly")
}

/// How long a viewer's connection is given to finish after streaming has been
/// switched off, before it is cut.
///
/// Long enough that an ordinary request in flight completes, short enough that
/// nobody reads it as the program having hung.
const STOP_DEADLINE: std::time::Duration = std::time::Duration::from_secs(3);

/// The address the server listens on: every interface this machine has.
///
/// Deliberately *not* loopback. Loopback would work perfectly on the machine
/// running Cantara and be invisible to every other device on the network,
/// which is the entire point of the feature — so the difference is worth a
/// name and a test rather than four digits buried in a call.
fn bind_address() -> IpAddr {
    IpAddr::V4(Ipv4Addr::UNSPECIFIED)
}

/// How long a port that is taken is waited for.
const PORT_PATIENCE: std::time::Duration = std::time::Duration::from_millis(1500);

/// Takes the port, waiting a moment for one that is still in use.
///
/// Switching streaming off and on again starts a second server while the first
/// is still letting go of its port. Going by the first answer gave the second
/// one another port, and the address the viewers already had stopped working.
async fn bind(address: SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    let deadline = tokio::time::Instant::now() + PORT_PATIENCE;
    loop {
        match tokio::net::TcpListener::bind(address).await {
            Err(error)
                if error.kind() == std::io::ErrorKind::AddrInUse
                    && tokio::time::Instant::now() < deadline =>
            {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            answer => return answer,
        }
    }
}

/// A slide change is one small message with nothing after it, which TCP
/// otherwise holds back for a moment in case more is coming.
fn send_at_once(connection: &mut tokio::net::TcpStream) {
    if let Err(error) = connection.set_nodelay(true) {
        log::debug!("a viewer's connection could not be set to send at once: {error}");
    }
}

/// A token nobody can guess, for the session cookie.
fn new_session_token() -> String {
    uuid::Uuid::new_v4().as_simple().to_string()
}

/// Says why a port could not be taken, in words that suggest what to do.
fn describe_bind_failure(port: u16, error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::AddrInUse => {
            format!("port {port} is already in use — choose another one in the settings")
        }
        std::io::ErrorKind::PermissionDenied => {
            format!("port {port} may not be used — choose one above 1024 in the settings")
        }
        _ => format!("the streaming server could not use port {port}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared_with(password: &str) -> Shared {
        Shared {
            states: watch::channel(Arc::new(HashMap::new())).0,
            paths: RwLock::new(HashMap::new()),
            media: RwLock::new(HashMap::new()),
            media_arrived: watch::channel(()).0,
            videos: RwLock::new(HashMap::new()),
            door: watch::channel(Door {
                password: Some(password.to_string()),
                session: "s3cret-session".to_string(),
            })
            .0,
            attempts: Attempts::default(),
            stopping: watch::channel(false).0,
        }
    }

    fn cookies(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_str(value).unwrap());
        headers
    }

    /// No password is the ordinary case: a hall full of people should not have
    /// to log in to read the words.
    #[test]
    fn without_a_password_anyone_may_watch() {
        let shared = shared_with("");

        assert!(shared.may_watch(&HeaderMap::new()));
        assert!(shared.may_watch(&cookies("something=else")));
    }

    /// With one set, nothing is answered until it has been given.
    #[test]
    fn with_a_password_a_session_is_needed() {
        let shared = shared_with("open sesame");

        assert!(!shared.may_watch(&HeaderMap::new()));
        assert!(!shared.may_watch(&cookies("cantara_stream=guessed")));
        assert!(shared.may_watch(&cookies("cantara_stream=s3cret-session")));
    }

    /// A browser sends every cookie it has for the address, so the right one
    /// has to be found among the others rather than assumed to be alone.
    #[test]
    fn the_session_is_found_among_other_cookies() {
        let shared = shared_with("open sesame");

        assert!(shared.may_watch(&cookies("theme=dark; cantara_stream=s3cret-session; a=b")));
        assert!(!shared.may_watch(&cookies("theme=dark; cantara_stream_x=s3cret-session")));
    }

    /// Comparing secrets must not give away where they first differ.
    #[test]
    fn passwords_are_compared_without_leaking_them() {
        assert!(constant_time_eq(b"open sesame", b"open sesame"));
        assert!(!constant_time_eq(b"open sesame", b"open sesamf"));
        assert!(!constant_time_eq(b"open", b"open sesame"));
        assert!(constant_time_eq(b"", b""));
    }

    /// Two sessions must never collide, or one viewer's cookie would let
    /// another in.
    #[test]
    fn every_session_token_is_its_own() {
        let tokens: Vec<String> = (0..64).map(|_| new_session_token()).collect();
        let mut unique = tokens.clone();
        unique.sort();
        unique.dedup();

        assert_eq!(unique.len(), tokens.len());
        assert!(tokens.iter().all(|token| token.len() >= 32));
    }

    /// A port that is taken is the likeliest thing to go wrong, and the
    /// message has to say what to do about it.
    #[test]
    fn a_taken_port_says_so() {
        let taken = std::io::Error::new(std::io::ErrorKind::AddrInUse, "taken");

        let message = describe_bind_failure(8420, &taken);

        assert!(message.contains("8420"), "got: {message}");
        assert!(message.contains("already in use"), "got: {message}");
        assert!(message.contains("settings"), "it says where to change it");
    }

    // ── The server as a viewer meets it ─────────────────────────────────────
    //
    // These start a real server on a port the operating system picks and talk
    // to it over HTTP. Everything above tests a decision; these test that the
    // decisions are wired to a socket.

    /// Starts a server on any free port. Panics rather than returns, because a
    /// test that cannot get a socket has nothing left to say.
    fn serving(password: &str) -> StreamServer {
        StreamServer::start(0, Some(password.to_string())).expect("a server on a free port")
    }

    fn client() -> reqwest::blocking::Client {
        reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .expect("a client")
    }

    /// The cookie a response hands out, as a browser would send it back.
    ///
    /// Carried by hand rather than by a cookie jar, so what is checked is the
    /// header a browser is actually given.
    fn cookie_from(response: &reqwest::blocking::Response) -> String {
        response
            .headers()
            .get(header::SET_COOKIE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .expect("a session was handed out")
            .to_string()
    }

    /// Publishes one view, at the bare address.
    ///
    /// What nearly every test here means by "the stream": one view, reachable
    /// without a path. Written once, so that a rule about how an address finds
    /// its view — see `state_for` — does not have to be repeated into a dozen
    /// fixtures.
    fn publish_one(server: &mut StreamServer, state: StreamState) {
        server.set_paths(HashMap::from([("/".to_string(), Uuid::nil())]));
        server.publish(HashMap::from([(Uuid::nil(), state)]));
    }

    fn at(server: &StreamServer, path: &str) -> String {
        format!("http://127.0.0.1:{}{}", server.port(), path)
    }

    /// Opening the address gives a page, not a file listing or an error.
    #[test]
    fn the_address_serves_a_page() {
        let server = serving("");

        let response = client().get(at(&server, "/")).send().expect("answers");

        assert!(response.status().is_success());
        assert!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .starts_with("text/html"),
            "a browser is told it is HTML"
        );
    }

    /// A viewer who opens the address before anything begins is told so,
    /// rather than being met with an error — the whole point of the server
    /// outliving the presentation.
    #[test]
    fn a_viewer_before_the_presentation_is_told_to_wait() {
        let server = serving("");

        let state: StreamState = client()
            .get(at(&server, "/state"))
            .send()
            .expect("answers")
            .json()
            .expect("with a state");

        assert!(!state.running);
        assert!(state.chapters.is_empty());
    }

    /// What the program publishes is what a viewer reads, and every change is
    /// numbered so a page can tell one from the next.
    #[test]
    fn what_is_published_is_what_is_served() {
        let mut server = serving("");
        publish_one(
            &mut server,
            StreamState {
                running: true,
                chapters: Arc::new(vec![super::super::protocol::StreamChapter {
                    title: "Amazing Grace".to_string(),
                    slides: vec![],
                }]),
                ..StreamState::default()
            },
        );

        let first: StreamState = client()
            .get(at(&server, "/state"))
            .send()
            .expect("answers")
            .json()
            .expect("with a state");
        assert!(first.running);
        assert_eq!(first.chapters[0].title, "Amazing Grace");
        assert_eq!(first.revision, 1, "the first change is the first revision");

        publish_one(
            &mut server,
            StreamState {
                running: true,
                html: "the next slide".to_string(),
                ..StreamState::default()
            },
        );
        let second: StreamState = client()
            .get(at(&server, "/state"))
            .send()
            .expect("answers")
            .json()
            .expect("with a state");
        assert_eq!(second.revision, 2, "every change counts up");
    }

    // ── What the socket may do to the service ──────────────────────────
    //
    // Stage 3 of `docs/specs/0004-testing-playwright.md`, and the place where
    // the requirement it grew from needed restating. The note asked for
    // "resistance against a DDoS attack via the network when streaming is
    // activated". That is not a property this program can have and should not
    // pretend to: it is a plain HTTP server on a hall network, and anything
    // that saturates the wire has already won before a single byte reaches it.
    //
    // The property that *matters*, and that these can actually assert:
    //
    //   **Nothing arriving on the socket may disturb the projection.**
    //
    // The congregation is looking at the wall. Whatever a phone — or a
    // hundred of them, or somebody in the car park with a script — does to
    // this server, the service goes on and what it serves is still the service
    // that is running. That is a real assertion about a real risk, and it is
    // the one worth having.

    /// A state that says which service is running, so a test can tell whether
    /// what came back is still it.
    fn a_named_service(title: &str) -> StreamState {
        StreamState {
            running: true,
            chapters: Arc::new(vec![super::super::protocol::StreamChapter {
                title: title.to_string(),
                slides: vec![],
            }]),
            ..StreamState::default()
        }
    }

    /// The state the server is serving right now, read over the socket.
    fn state_served_by(server: &StreamServer) -> StreamState {
        client()
            .get(at(server, "/state"))
            .send()
            .expect("the server still answers")
            .json()
            .expect("with a state")
    }

    /// A hall full of phones does not change what is being served.
    ///
    /// The ordinary Sunday load, which is also the shape of the attack: a lot
    /// of clients asking for the same thing at once. The stream is built for
    /// exactly this — the slide is rendered once per change and the same bytes
    /// go to everybody — and this is what says so.
    #[test]
    fn a_hall_full_of_viewers_does_not_change_what_is_served() {
        let mut server = serving("");
        publish_one(&mut server, a_named_service("Amazing Grace"));

        let address = at(&server, "/state");
        let answered: usize = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..64)
                .map(|_| {
                    let address = address.clone();
                    scope.spawn(move || {
                        client()
                            .get(&address)
                            .send()
                            .is_ok_and(|response| response.status().is_success())
                    })
                })
                .collect();
            handles
                .into_iter()
                .filter_map(|handle| handle.join().ok())
                .filter(|answered| *answered)
                .count()
        });

        assert_eq!(answered, 64, "some viewers were not served");
        assert_eq!(
            state_served_by(&server).chapters[0].title,
            "Amazing Grace",
            "the service changed under load"
        );
    }

    /// Nonsense from the network is answered and forgotten.
    ///
    /// Every one of these is something a real client sends by accident and a
    /// hostile one sends on purpose. None of them may take the server with
    /// them: what has to be true afterwards is that the *next* viewer, the
    /// ordinary one, still gets the service.
    #[test]
    fn nothing_nonsensical_on_the_socket_takes_the_service_down() {
        let mut server = serving("");
        publish_one(&mut server, a_named_service("Amazing Grace"));

        let client = client();
        for path in [
            "/no-such-address",
            "/media/nothing-is-filed-under-this",
            "/video/nor-under-this",
            "/state/../../etc/passwd",
            "/%2e%2e/%2e%2e/etc/passwd",
            // A path long enough to be a probe rather than a mistake.
            "/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "/state?revision=not-a-number",
            "/state?revision=99999999999999999999999999",
        ] {
            let response = client.get(at(&server, path)).send();

            assert!(
                response.is_ok(),
                "{path} did not get an answer at all, so the server is gone"
            );
        }

        assert_eq!(
            state_served_by(&server).chapters[0].title,
            "Amazing Grace",
            "the service did not survive being probed"
        );
    }

    /// A range request that makes no sense is refused, and the server carries
    /// on.
    ///
    /// The one route that does arithmetic on a number the client chose. A
    /// range is turned into a buffer of exactly that length, so an unchecked
    /// one is an allocation the network gets to specify — the difference
    /// between "refused" and "the machine running the service starts
    /// swapping" is entirely in the parsing.
    #[test]
    fn a_nonsensical_range_is_refused_rather_than_believed() {
        let mut server = serving("");
        publish_one(&mut server, a_named_service("Amazing Grace"));

        // A video that is really there.
        //
        // This asked for an id nothing was filed under, so every request was
        // answered 404 *at the lookup* and the range was never parsed at all —
        // the test asserted only that a response came back, which it would
        // have done just as happily on a server that believed every range it
        // was given. A test of range handling has to get as far as the range.
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("clip.mp4");
        std::fs::write(&path, (0..=255u8).collect::<Vec<u8>>()).expect("written");
        server.publish_video("a-clip".to_string(), path);

        let client = client();
        for range in [
            "bytes=0-99999999999999999999",
            "bytes=99999999999-1",
            "bytes=-",
            "bytes=abc-def",
            "not a range header at all",
            "bytes=18446744073709551615-18446744073709551615",
            // Past the end of a 256-byte file. Worth its place: this is the one
            // that would turn into an enormous allocation if a start beyond the
            // file were not refused before the length is worked out.
            "bytes=300-400",
        ] {
            let response = client
                .get(at(&server, "/video/a-clip"))
                .header(header::RANGE, range)
                .send()
                .unwrap_or_else(|error| panic!("{range:?} got no answer at all: {error}"));

            // Refused, and refused *as a range problem*. Answering the start of
            // the file instead would be worse than an error: a player that
            // asked to resume ten minutes in would silently play the opening.
            assert_eq!(
                response.status(),
                reqwest::StatusCode::RANGE_NOT_SATISFIABLE,
                "{range:?} was not refused; the server answered {}",
                response.status()
            );
        }

        // And a range that does make sense still works, so the check above is
        // not simply refusing everything.
        let good = client
            .get(at(&server, "/video/a-clip"))
            .header(header::RANGE, "bytes=10-19")
            .send()
            .expect("answers");
        assert_eq!(good.status(), reqwest::StatusCode::PARTIAL_CONTENT);

        // Several ranges at once is *not* nonsense, and the first draft of this
        // test said it was. `parse_byte_range` deliberately serves the first of
        // them — permitted, and what a player asking for one piece at a time
        // gets anyway. What matters is that the answer says which piece it is:
        // a 206 whose `Content-Range` did not match the bytes in it would have
        // a player assembling the file wrongly, which is far worse than a
        // refusal.
        let several = client
            .get(at(&server, "/video/a-clip"))
            .header(header::RANGE, "bytes=0-1, 2-3, 4-5")
            .send()
            .expect("answers");
        assert_eq!(several.status(), reqwest::StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            several
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|value| value.to_str().ok()),
            Some("bytes 0-1/256"),
            "the answer does not say which of the ranges it is"
        );
        assert_eq!(several.bytes().expect("bytes").as_ref(), &[0u8, 1u8]);

        assert_eq!(
            state_served_by(&server).chapters[0].title,
            "Amazing Grace",
            "the service did not survive being asked for nonsense"
        );
    }

    /// Viewers that leave in the middle cost the ones who stay nothing.
    ///
    /// The commonest thing that happens to this server, and it happens on
    /// every slide: a phone goes to sleep, a tab is closed, somebody walks out
    /// of range of the wi-fi. Each of those is a connection dropped halfway
    /// through a response. A server that let one of those wedge it would fail
    /// on an ordinary Sunday with nobody attacking anything.
    #[test]
    fn viewers_that_leave_halfway_through_do_not_wedge_the_stream() {
        let mut server = serving("");
        publish_one(&mut server, a_named_service("Amazing Grace"));

        // The events stream, opened and abandoned. It is the long-lived one —
        // a viewer holds it open for the whole service — so it is the one an
        // abandoned connection would accumulate on.
        for _ in 0..32 {
            let mut connection = std::net::TcpStream::connect(("127.0.0.1", server.port()))
                .expect("the port is open");
            use std::io::Write;
            let _ = connection.write_all(b"GET /events HTTP/1.1\r\nHost: x\r\n\r\n");
            // Dropped without reading a byte of the answer.
        }

        assert_eq!(
            state_served_by(&server).chapters[0].title,
            "Amazing Grace",
            "abandoned connections stopped the stream being served"
        );
    }

    /// A connection that says nothing at all is not a connection.
    ///
    /// Opened and held. This is the cheapest attack there is — it costs the
    /// other end one socket — and the assertion is the modest one that is
    /// actually true: an ordinary viewer is still served while they are held
    /// open. Cantara cannot promise more than that against somebody with
    /// enough sockets, and a test claiming otherwise would be a test claiming
    /// something false.
    #[test]
    fn a_viewer_is_still_served_while_silent_connections_are_held_open() {
        let mut server = serving("");
        publish_one(&mut server, a_named_service("Amazing Grace"));

        let held: Vec<std::net::TcpStream> = (0..32)
            .filter_map(|_| std::net::TcpStream::connect(("127.0.0.1", server.port())).ok())
            .collect();
        assert!(!held.is_empty(), "nothing could be connected at all");

        assert_eq!(
            state_served_by(&server).chapters[0].title,
            "Amazing Grace",
            "an ordinary viewer was shut out by connections that said nothing"
        );

        drop(held);
    }

    /// The service moves on while the socket is busy, and the new slide is
    /// what is served.
    ///
    /// The other half of "the projection is undisturbed": not only must the
    /// state survive the load, the operator must still be able to *change* it.
    /// A stream that froze on the slide it was on when the load began would
    /// leave the congregation reading the previous verse.
    #[test]
    fn the_service_can_still_move_on_while_the_socket_is_busy() {
        let mut server = serving("");
        publish_one(&mut server, a_named_service("The first song"));

        let address = at(&server, "/state");
        std::thread::scope(|scope| {
            for _ in 0..16 {
                let address = address.clone();
                scope.spawn(move || {
                    for _ in 0..4 {
                        let _ = client().get(&address).send();
                    }
                });
            }

            // The operator presses "next" in the middle of all that.
            publish_one(&mut server, a_named_service("The second song"));
        });

        assert_eq!(
            state_served_by(&server).chapters[0].title,
            "The second song",
            "the stream stayed on the slide it was on when the load began"
        );
    }

    /// A video is served from where it is, in whatever piece the browser asked
    /// for. Range requests are the whole point: without them a phone will not
    /// begin playing until the entire file has arrived, and cannot seek at all.
    #[test]
    fn a_video_is_served_in_the_pieces_a_browser_asks_for() {
        let server = serving("");
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("clip.mp4");
        let contents: Vec<u8> = (0..=255u8).collect();
        std::fs::write(&path, &contents).expect("the file can be written");

        assert!(!server.has_video("a-clip"));
        let missing = client()
            .get(at(&server, "/video/a-clip"))
            .send()
            .expect("answers");
        assert_eq!(missing.status(), 404, "before it is registered");

        server.publish_video("a-clip".to_string(), path);
        assert!(server.has_video("a-clip"));

        // The whole thing, and the header without which no browser will seek.
        let whole = client()
            .get(at(&server, "/video/a-clip"))
            .send()
            .expect("answers");
        assert_eq!(whole.status(), 200);
        assert_eq!(
            whole
                .headers()
                .get("accept-ranges")
                .and_then(|v| v.to_str().ok()),
            Some("bytes"),
            "without this a browser takes it as the whole file or nothing"
        );
        assert_eq!(whole.bytes().expect("bytes").as_ref(), contents.as_slice());

        // A piece out of the middle, which is what a seek is.
        let piece = client()
            .get(at(&server, "/video/a-clip"))
            .header("Range", "bytes=10-19")
            .send()
            .expect("answers");
        assert_eq!(piece.status(), 206);
        assert_eq!(
            piece
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok()),
            Some("bytes 10-19/256")
        );
        assert_eq!(piece.bytes().expect("bytes").as_ref(), &contents[10..=19]);

        // And a range that cannot be met is refused rather than answered with
        // the beginning of the file.
        let past_the_end = client()
            .get(at(&server, "/video/a-clip"))
            .header("Range", "bytes=9999-")
            .send()
            .expect("answers");
        assert_eq!(past_the_end.status(), 416);
    }

    /// The paths this route serves come from a running order, and a running
    /// order can be imported from a file somebody else wrote. The route is
    /// reachable from the network, so anything that is not a video by its name
    /// is refused however it came to be registered.
    #[test]
    fn only_a_video_is_served_to_the_network() {
        let server = serving("");
        let folder = tempfile::tempdir().expect("a temporary folder");
        let secret = folder.path().join("settings.json");
        std::fs::write(&secret, b"a token nobody should be handed").expect("written");

        server.publish_video("not-a-video".to_string(), secret);

        let refused = client()
            .get(at(&server, "/video/not-a-video"))
            .send()
            .expect("answers");

        assert_eq!(refused.status(), 403);
        assert!(
            !refused.text().unwrap_or_default().contains("token"),
            "the file was served anyway"
        );
    }

    /// A picture is fetched from the server rather than pushed with every
    /// update, so it has to be there once it has been handed over — and not
    /// before.
    #[test]
    fn a_picture_is_served_once_it_has_been_handed_over() {
        let server = serving("");
        let id = "a-page";

        let missing = client()
            .get(at(&server, "/media/a-page"))
            .send()
            .expect("answers");
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);

        server.publish_media(id.to_string(), b"not really a png".to_vec(), "image/png");

        let found = client()
            .get(at(&server, "/media/a-page"))
            .send()
            .expect("answers");
        assert!(found.status().is_success());
        assert_eq!(
            found.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/png"
        );
        assert_eq!(
            found.bytes().expect("bytes"),
            b"not really a png".as_slice()
        );
    }

    /// A slide with a staff on it needs the engraver, and the network Cantara
    /// runs on frequently has no way out to a CDN — so it comes from here.
    #[test]
    fn the_engraver_is_served_by_cantara_itself() {
        let server = serving("");

        let response = client()
            .get(at(&server, "/abcjs.js"))
            .send()
            .expect("answers");

        assert!(response.status().is_success());
        assert!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .contains("javascript"),
            "a browser is told it is a script"
        );
        let body = response.text().expect("a script");
        assert!(body.contains("ABCJS"), "and it is the engraver");
    }

    /// Sent compressed to a browser that takes it, and it is the same script.
    /// The test above is the client that does not ask for it.
    #[test]
    fn the_engraver_is_sent_compressed_where_that_is_taken() {
        let server = serving("");
        let fetch = |accepts: &str| {
            client()
                .get(at(&server, "/abcjs.js"))
                .header(header::ACCEPT_ENCODING, accepts)
                .send()
                .expect("answers")
        };

        let packed = fetch("gzip, deflate");
        assert_eq!(
            packed.headers().get(header::CONTENT_ENCODING),
            Some(&HeaderValue::from_static("gzip"))
        );
        let packed = packed.bytes().expect("a body");
        let mut script = String::new();
        std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&packed[..]), &mut script)
            .expect("gzip");

        let refused = fetch("gzip;q=0");
        assert!(refused.headers().get(header::CONTENT_ENCODING).is_none());
        assert_eq!(refused.text().expect("a script"), script);
        assert!(packed.len() * 3 < script.len(), "it is worth it");
    }

    /// The engraver is a public library and nothing about the service is in it,
    /// so it is not behind the password — which also spares a viewer who has
    /// not logged in yet from fetching half a megabyte twice.
    #[test]
    fn the_engraver_is_not_behind_the_password() {
        let server = serving("open sesame");

        let response = client()
            .get(at(&server, "/abcjs.js"))
            .send()
            .expect("answers");

        assert!(response.status().is_success());
    }

    /// The whole path, from a song on disk to what a browser is handed: a
    /// service that divides the song two lines at a time on the wall and four
    /// on the phones, published, and fetched back over HTTP.
    ///
    /// Everything below this is tested in pieces elsewhere. This is the one
    /// that would catch the pieces being wired together wrongly — a viewer sent
    /// the projection's slides with the stream's position, say, which each half
    /// would pass on its own.
    #[test]
    fn a_viewer_is_served_the_streams_own_division_of_the_song() {
        use crate::logic::presentation::build_presentation;
        use crate::logic::settings::PresentationDesign;
        use crate::logic::settings::SlideSettings;
        use crate::logic::sourcefiles::{SourceFile, SourceFileType};
        use crate::logic::states::SelectedItemRepresentation;
        use crate::logic::stream_view::ViewDefaults;

        // The view the phones are, for this test.
        let phones = uuid::Uuid::from_u128(4);

        let item = SelectedItemRepresentation::new_with_sourcefile(SourceFile {
            name: "Amazing Grace".to_string(),
            path: std::path::PathBuf::from("testfiles/Amazing Grace.song"),
            file_type: SourceFileType::Song,
            md5_hash: None,
            relative_path: None,
        });

        let mut presentation = build_presentation(
            &[item],
            &PresentationDesign::default(),
            &SlideSettings {
                max_lines: Some(2),
                ..SlideSettings::default()
            },
            &[ViewDefaults {
                id: phones,
                design: None,
                slide_settings: Some(SlideSettings {
                    max_lines: Some(4),
                    ..SlideSettings::default()
                }),
            }],
            &[],
        )
        .expect("a presentation");

        // Two slide changes on the wall, which is one on the phones.
        presentation.next_slide();
        presentation.next_slide();
        let projection_slide = presentation
            .position
            .as_ref()
            .expect("a position")
            .chapter_slide();
        let (_, stream_slide) = presentation
            .position_in(crate::logic::states::Division::View(phones))
            .expect("a mapped position");

        let mut server = serving("");
        publish_one(
            &mut server,
            StreamState::of(
                &presentation,
                0,
                crate::logic::states::Division::View(phones),
            ),
        );

        let served: StreamState = client()
            .get(at(&server, "/state"))
            .send()
            .expect("answers")
            .json()
            .expect("with a state");

        let projection_count = presentation.presentation[0].slides.len();
        assert!(
            served.chapters[0].slides.len() < projection_count,
            "the phones were sent their own, shorter division: {} against {projection_count}",
            served.chapters[0].slides.len()
        );
        assert_eq!(
            served.position.expect("a position").slide,
            stream_slide,
            "and the position that came with it is the mapped one"
        );
        assert!(
            stream_slide < projection_slide,
            "which on the third slide of the wall is not the wall's own number: \
             {stream_slide} against {projection_slide}"
        );
        assert!(
            served.current_slide().is_some(),
            "and it points at a slide that exists"
        );
    }

    /// With a password set, nothing is given away until it has been typed.
    #[test]
    fn a_password_is_asked_for_and_then_remembered() {
        let server = serving("open sesame");
        let client = client();

        let refused = client.get(at(&server, "/state")).send().expect("answers");
        assert_eq!(refused.status(), reqwest::StatusCode::UNAUTHORIZED);

        let wrong = client
            .post(at(&server, "/login"))
            .json(&serde_json::json!({ "password": "guessed" }))
            .send()
            .expect("answers");
        assert_eq!(wrong.status(), reqwest::StatusCode::UNAUTHORIZED);

        let right = client
            .post(at(&server, "/login"))
            .json(&serde_json::json!({ "password": "open sesame" }))
            .send()
            .expect("answers");
        assert!(right.status().is_success());

        // The cookie the login handed out is enough from here on: a viewer
        // types the password once, not once per slide.
        let session = cookie_from(&right);
        let allowed = client
            .get(at(&server, "/state"))
            .header(header::COOKIE, session)
            .send()
            .expect("answers");
        assert!(allowed.status().is_success());
    }

    /// Whoever was let in with a password that no longer holds is out, also
    /// while they are watching.
    #[test]
    fn a_new_password_puts_out_whoever_is_watching() {
        use std::io::Read;

        let mut server = serving("open sesame");
        publish_one(&mut server, StreamState::waiting(1));
        let client = client();
        let let_in = client
            .post(at(&server, "/login"))
            .json(&serde_json::json!({ "password": "open sesame" }))
            .send()
            .expect("answers");
        let session = cookie_from(&let_in);
        let mut watching = client
            .get(at(&server, "/events"))
            .header(header::COOKIE, &session)
            .send()
            .expect("answers");
        assert!(watching.status().is_success());

        // The same one again puts nobody out.
        server.set_viewer(Some("open sesame".to_string()));
        let state = |session: &str| {
            client
                .get(at(&server, "/state"))
                .header(header::COOKIE, session)
                .send()
                .expect("answers")
                .status()
        };
        assert!(state(&session).is_success());

        server.set_viewer(Some("another".to_string()));
        assert_eq!(state(&session), reqwest::StatusCode::UNAUTHORIZED);
        // Ends, rather than running into the time the client waits.
        let mut seen = String::new();
        watching.read_to_string(&mut seen).expect("the stream ends");
    }

    /// A password cannot be found out by trying, however many are tried at
    /// the same time.
    #[test]
    fn guessing_is_stopped() {
        let server = serving("open sesame");
        let client = client();
        let try_out = |password: &str| {
            client
                .post(at(&server, "/login"))
                .json(&serde_json::json!({ "password": password }))
                .send()
                .expect("answers")
                .status()
        };
        let answers: Vec<_> = std::thread::scope(|scope| {
            let tries: Vec<_> = (0..ATTEMPTS_ALLOWED + 5)
                .map(|_| scope.spawn(|| try_out("guessed")))
                .collect();
            tries
                .into_iter()
                .map(|tried| tried.join().expect("an answer"))
                .collect()
        });
        let count = |status| answers.iter().filter(|answer| **answer == status).count();
        assert_eq!(count(reqwest::StatusCode::UNAUTHORIZED), ATTEMPTS_ALLOWED);
        assert_eq!(count(reqwest::StatusCode::TOO_MANY_REQUESTS), 5);
        assert_eq!(
            try_out("open sesame"),
            reqwest::StatusCode::TOO_MANY_REQUESTS
        );
    }

    /// One device's guesses are not another's.
    #[test]
    fn every_device_has_its_own_attempts() {
        let attempts = Attempts::default();
        let [guessing, other] = [1, 2].map(|last| IpAddr::V4(Ipv4Addr::new(10, 0, 0, last)));
        for _ in 0..ATTEMPTS_ALLOWED {
            assert_eq!(attempts.check(guessing, || false), Some(false));
        }
        assert_eq!(attempts.check(guessing, || true), None);
        assert_eq!(attempts.check(other, || true), Some(true));
    }

    /// The password guards the pictures too. A running order of scanned music
    /// would otherwise be readable by anyone who guessed a name.
    #[test]
    fn a_password_guards_the_pictures_as_well() {
        let server = serving("open sesame");
        server.publish_media("a-page".to_string(), b"bytes".to_vec(), "image/png");

        let refused = client()
            .get(at(&server, "/media/a-page"))
            .send()
            .expect("answers");

        assert_eq!(refused.status(), reqwest::StatusCode::UNAUTHORIZED);
    }

    /// Turning streaming off has to actually free the port, or turning it on
    /// again would fail on the address it was just using.
    #[test]
    fn stopping_gives_the_port_back() {
        let port = {
            let server = serving("");
            server.port()
        };

        // The same port, straight away.
        let again = StreamServer::start(port, Some(String::new()));

        assert!(
            again.is_ok(),
            "the port was not released: {:?}",
            again.err()
        );
    }

    /// A viewer is told where things stand the moment it connects, not when
    /// something next changes.
    ///
    /// This is what a page opened between two slides depends on. Waiting for a
    /// change first left it on its loading placeholder — for as long as the
    /// reading lasted.
    #[test]
    fn a_viewer_is_told_where_things_stand_on_connecting() {
        use std::io::Read;

        let mut server = serving("");
        publish_one(
            &mut server,
            StreamState {
                running: true,
                html: "Amazing Grace".to_string(),
                ..StreamState::default()
            },
        );

        // Connecting *after* the change, and receiving without another one.
        let mut stream = client()
            .get(at(&server, "/events"))
            .send()
            .expect("the stream opens");

        let mut buffer = [0u8; 1024];
        let read = stream
            .read(&mut buffer)
            .expect("the current state arrives without waiting for a change");
        let first = String::from_utf8_lossy(&buffer[..read]);

        assert!(read > 0, "something arrives at once");
        assert!(
            first.contains("Amazing Grace"),
            "and it is the state that was published, got: {first}"
        );
    }

    fn showing(html: &str) -> StreamState {
        StreamState {
            running: true,
            html: html.to_string(),
            ..StreamState::default()
        }
    }

    /// Reads events until one contains `wanted`, and returns that one.
    fn event_with(stream: &mut impl std::io::BufRead, wanted: &str) -> String {
        loop {
            let mut line = String::new();
            let read = stream.read_line(&mut line).expect("the stream goes on");
            assert!(read > 0, "the stream ended before {wanted}");
            if line.contains(wanted) {
                return line;
            }
        }
    }

    /// A hall full of phones: everybody has the next slide at once, and a
    /// change costs the server the same however many they are.
    #[test]
    fn a_slide_reaches_many_viewers_at_once() {
        const VIEWERS: usize = 150;
        let mut server = serving("");
        let view = Uuid::nil();
        server.set_paths(HashMap::from([("/".to_string(), view)]));
        server.publish(HashMap::from([(view, showing("first"))]));

        let (tell, told) = std::sync::mpsc::channel();
        let viewers: Vec<_> = (0..VIEWERS)
            .map(|_| {
                let address = at(&server, "/events");
                let tell = tell.clone();
                std::thread::spawn(move || {
                    let answer = client().get(address).send().expect("the stream opens");
                    let mut stream = std::io::BufReader::new(answer);
                    event_with(&mut stream, "first");
                    tell.send(()).expect("somebody listens");
                    event_with(&mut stream, "second");
                    std::time::Instant::now()
                })
            })
            .collect();
        for _ in 0..VIEWERS {
            told.recv().expect("everybody is connected");
        }

        let sent = std::time::Instant::now();
        server.publish(HashMap::from([(view, showing("second"))]));
        let slowest = viewers
            .into_iter()
            .map(|viewer| viewer.join().expect("a viewer").duration_since(sent))
            .max()
            .expect("there are viewers");
        eprintln!("{VIEWERS} viewers, the slowest after {slowest:?}");

        // Far above what it takes, for the sake of a busy build server.
        assert!(slowest < std::time::Duration::from_secs(2), "{slowest:?}");
    }

    /// The clock of a stage monitor ticks once a second. Nobody in the hall is
    /// sent anything for it.
    #[test]
    fn a_view_that_did_not_change_sends_nothing() {
        let mut server = serving("");
        let (hall, stage) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let publish = |server: &mut StreamServer, song: &str, clock: &str| {
            server.publish(HashMap::from([
                (hall, showing(song)),
                (stage, showing(clock)),
            ]));
        };
        publish(&mut server, "a verse", "10:00");

        let answer = client()
            .get(format!("{}?view={hall}", at(&server, "/events")))
            .send()
            .expect("the stream opens");
        let mut stream = std::io::BufReader::new(answer);
        event_with(&mut stream, "a verse");
        publish(&mut server, "a verse", "10:01");
        publish(&mut server, "a verse", "10:02");
        publish(&mut server, "the chorus", "10:03");

        let mut line = String::new();
        while line.trim().is_empty() {
            line.clear();
            std::io::BufRead::read_line(&mut stream, &mut line).expect("the stream goes on");
        }
        assert!(line.contains("the chorus"), "got {line}");
    }

    /// What travels on a slide change is that slide.
    #[test]
    fn an_update_leaves_out_the_running_order() {
        let mut state = showing("<p>the slide</p>");
        state.chapters = Arc::new(vec![super::super::protocol::StreamChapter {
            title: "Another song".to_string(),
            slides: vec![],
        }]);

        let event = Published::new(state, 7).event;
        let event = String::from_utf8_lossy(&event);

        assert!(event.starts_with("data: {") && event.ends_with("\n\n"));
        assert!(event.contains("the slide"));
        assert!(!event.contains("Another song"), "got {event}");
    }

    /// The slide is there before its picture is drawn.
    #[test]
    fn a_picture_on_its_way_is_waited_for() {
        let mut server = serving("");
        server.publish(HashMap::from([(
            Uuid::nil(),
            showing(r#"<img src="media/a-page"/>"#),
        )]));
        let address = at(&server, "/media/a-page");
        let viewer = std::thread::spawn(move || client().get(address).send().expect("an answer"));
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!viewer.is_finished(), "it is waited for");

        server.publish_media("a-page".to_string(), vec![1, 2, 3], "image/png");

        let answer = viewer.join().expect("the viewer");
        assert_eq!(answer.status(), reqwest::StatusCode::OK);
        assert_eq!(answer.bytes().expect("the picture").as_ref(), [1, 2, 3]);
    }

    /// The port is given back a moment late when the server before is still
    /// stopping. The address must not change because of that.
    #[test]
    fn a_port_that_is_about_to_be_free_is_waited_for() {
        let held = std::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).expect("a free port");
        let port = held.local_addr().expect("its address").port();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(held);
        });

        let server = StreamServer::start(port, Some(String::new())).expect("the port comes free");

        assert_eq!(server.port(), port);
        release.join().expect("released");
    }

    /// A picture is named after where it came from, not after what is in it.
    /// So a browser may keep it, but has to check: a background edited between
    /// two services must reach the viewers who saw the old one.
    #[test]
    fn a_changed_picture_reaches_a_viewer_who_has_the_old_one() {
        let server = serving("");
        let client = client();
        server.publish_media("a-page".to_string(), b"the first one".to_vec(), "image/png");

        let first = client
            .get(at(&server, "/media/a-page"))
            .send()
            .expect("answers");
        assert!(first.status().is_success());
        let tag = first
            .headers()
            .get(header::ETAG)
            .and_then(|value| value.to_str().ok())
            .expect("a picture says what it is")
            .to_string();

        // Asking again with what it already has: nothing to send.
        let again = client
            .get(at(&server, "/media/a-page"))
            .header(header::IF_NONE_MATCH, &tag)
            .send()
            .expect("answers");
        assert_eq!(again.status(), reqwest::StatusCode::NOT_MODIFIED);

        // The picture behind the name changes; the old answer must not stand.
        server.publish_media(
            "a-page".to_string(),
            b"a different one".to_vec(),
            "image/png",
        );
        let changed = client
            .get(at(&server, "/media/a-page"))
            .header(header::IF_NONE_MATCH, &tag)
            .send()
            .expect("answers");

        assert!(changed.status().is_success(), "the new picture is sent");
        assert_eq!(
            changed.bytes().expect("bytes"),
            b"a different one".as_slice()
        );
    }

    /// The one that would silently reduce this feature to "works on my
    /// machine": listening on loopback only.
    #[test]
    fn the_server_listens_on_every_interface() {
        let address = bind_address();

        assert!(address.is_unspecified(), "got: {address}");
        assert!(
            !address.is_loopback(),
            "loopback would hide it from the network"
        );
    }

    /// Switching streaming off while somebody is watching must return at once.
    ///
    /// This is the shape of a real freeze: the presenter turns the switch off
    /// and the whole interface stands still until every browser tab pointed at
    /// Cantara is closed — because a graceful shutdown waits for connections,
    /// and an event stream has no end of its own.
    #[test]
    fn stopping_does_not_wait_for_viewers() {
        use std::io::{Read, Write};
        use std::time::{Duration, Instant};

        let server = StreamServer::start(0, Some(String::new())).expect("started");
        let port = server.port();

        let mut viewer = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connected");
        viewer
            .write_all(b"GET /events HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .expect("asked for the events");
        viewer
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("set a timeout");

        // Read the opening state, so the stream is known to be live and not
        // merely connected.
        let mut opening = [0u8; 512];
        let read = viewer.read(&mut opening).expect("got the opening state");
        assert!(read > 0, "the viewer is watching");

        let started = Instant::now();
        drop(server);
        let took = started.elapsed();

        assert!(
            took < Duration::from_secs(2),
            "stopping waited {took:?} for a viewer who never went away"
        );
    }

    /// Nothing on the page reads the session cookie, so nothing should be able
    /// to. Cheap to keep, and awkward to add back after a page has grown a
    /// script that someone else can influence.
    #[test]
    fn the_session_cookie_is_out_of_reach_of_scripts() {
        let cookie = session_cookie("s3cret-session");

        assert!(cookie.contains("HttpOnly"), "got: {cookie}");
        assert!(cookie.contains("SameSite=Lax"), "got: {cookie}");
        assert!(
            cookie.starts_with("cantara_stream=s3cret-session;"),
            "got: {cookie}"
        );
    }

    /// Two views on one socket are two addresses showing different slides.
    ///
    /// The whole of 3b. Before this the server held one state and every
    /// address was the same address: a second network view was a
    /// configuration the settings accepted and nothing served.
    #[test]
    fn two_views_are_served_at_their_own_addresses() {
        let mut server = serving("");
        let pews = Uuid::from_u128(10);
        let stage = Uuid::from_u128(11);

        server.set_paths(HashMap::from([
            ("/".to_string(), pews),
            ("/stage".to_string(), stage),
        ]));
        server.publish(HashMap::from([
            (
                pews,
                StreamState::waiting(0).with_html("<p>for the pews</p>".to_string()),
            ),
            (
                stage,
                StreamState::waiting(0).with_html("<p>for the stage</p>".to_string()),
            ),
        ]));

        let asked = |view: Uuid| {
            client()
                .get(format!("{}?view={view}", at(&server, "/state")))
                .send()
                .expect("answers")
                .text()
                .expect("a body")
        };

        assert!(asked(pews).contains("for the pews"));
        assert!(asked(stage).contains("for the stage"));
    }

    /// A view's own address serves its page, and tells that page which view it
    /// is showing.
    ///
    /// Without the identity in the page the second address would fetch the
    /// first view's state, and two addresses would be two ways to the same
    /// slides.
    #[test]
    fn an_address_tells_its_page_which_view_it_shows() {
        let mut server = serving("");
        let stage = Uuid::from_u128(12);
        server.set_paths(HashMap::from([("/stage".to_string(), stage)]));
        server.publish(HashMap::from([(stage, StreamState::waiting(0))]));

        let page = client()
            .get(at(&server, "/stage"))
            .send()
            .expect("answers")
            .text()
            .expect("a body");

        assert!(
            page.contains(&stage.to_string()),
            "the page was not told which view it is"
        );
        assert!(
            !page.contains(VIEW_MARKER),
            "the marker was left in the page"
        );
    }

    /// An address whose view is not being served shows *nothing*, never
    /// somebody else's view.
    ///
    /// This is what turned a stale offer into the worst possible symptom: the
    /// fallback took whichever state came first out of a `HashMap`, so the
    /// address the congregation had been given could show a stage monitor —
    /// arbitrarily, and differently on the next start.
    #[test]
    fn an_unknown_view_is_never_shown_someone_elses() {
        let mut server = serving("");
        let stage = Uuid::from_u128(14);

        // Only the stage is being served; nothing is at the bare address.
        server.set_paths(HashMap::from([("/stage".to_string(), stage)]));
        server.publish(HashMap::from([(
            stage,
            StreamState::waiting(0).with_html("<p>for the stage</p>".to_string()),
        )]));

        let body = client()
            .get(format!(
                "{}?view={}",
                at(&server, "/state"),
                Uuid::from_u128(99)
            ))
            .send()
            .expect("answers")
            .text()
            .expect("a body");

        assert!(
            !body.contains("for the stage"),
            "an address was shown a view that is not its own: {body}"
        );
    }

    /// Where the bare address *is* being served, that is what an unknown view
    /// falls back to — a viewer who typed the address without a path asked for
    /// exactly that.
    #[test]
    fn an_unknown_view_falls_back_to_the_bare_address() {
        let mut server = serving("");
        let pews = Uuid::from_u128(15);

        server.set_paths(HashMap::from([("/".to_string(), pews)]));
        server.publish(HashMap::from([(
            pews,
            StreamState::waiting(0).with_html("<p>for the pews</p>".to_string()),
        )]));

        let body = client()
            .get(format!(
                "{}?view={}",
                at(&server, "/state"),
                Uuid::from_u128(99)
            ))
            .send()
            .expect("answers")
            .text()
            .expect("a body");

        assert!(body.contains("for the pews"), "got: {body}");
    }

    /// An address nobody was given is not an address.
    ///
    /// The fallback answers every path that is not a route, so it has to
    /// refuse the ones that are not on offer — otherwise a guess at a name
    /// would be served the service.
    #[test]
    fn an_address_that_is_not_on_offer_is_not_found() {
        let mut server = serving("");
        server.set_paths(HashMap::from([("/stage".to_string(), Uuid::from_u128(13))]));
        server.publish(HashMap::from([(
            Uuid::from_u128(13),
            StreamState::waiting(0),
        )]));

        let response = client().get(at(&server, "/band")).send().expect("answers");

        assert_eq!(response.status(), reqwest::StatusCode::NOT_FOUND);
    }

    /// The page arrives with the stylesheets of the components that drew the
    /// slide in it.
    ///
    /// The markup a viewer is served is made by Cantara's own components, and
    /// their rules live in Cantara's own stylesheets. Without them the slide is
    /// correct and unstyled, which is the difference between "the same as the
    /// projection" and "a wall of text". Nothing else would notice: the state
    /// would be right, the markup would be right, and the screen would be
    /// wrong.
    #[test]
    fn the_page_carries_the_stylesheets_of_what_it_shows() {
        let page = dressed_viewer_page();

        assert!(
            !page.contains(STYLE_MARKER),
            "the stylesheets were not put in"
        );
        // A rule from each of the three, so that dropping one is caught.
        assert!(
            page.contains(".presentation"),
            "presentation.css is missing"
        );
        assert!(
            page.contains(".presenter-text-panel"),
            "the console's sheet is missing, so a monitor design's slide list is unstyled"
        );
        assert!(
            page.contains(".monitor-view"),
            "the monitor sheet is missing"
        );
    }

    /// The page carries the script that fits a slide into its box.
    ///
    /// A slide's type is in points, so a slide dropped into a box that is not
    /// a screen overflows it. The factor has to be measured — it was CSS for a
    /// while, and the engine dropped the declaration whole — and the page is
    /// where the measuring happens for a viewer.
    #[test]
    fn the_page_carries_the_script_that_fits_a_slide() {
        let page = dressed_viewer_page();

        assert!(!page.contains(SCALE_MARKER), "the script was not put in");
        assert!(
            page.contains("monitor-slide-stage"),
            "the script does not look like the one that fits slides"
        );
    }

    /// The page carries the script that shortens the spoiler. A phone is where
    /// a slide is most often too tall, and it loads nothing by itself.
    #[test]
    fn the_page_carries_the_script_that_shortens_the_spoiler() {
        let page = dressed_viewer_page();

        assert!(!page.contains(FIT_MARKER), "the script was not put in");
        assert!(page.contains("__cantaraSlideFitInstalled"));
        // In what arrives first, and with something at the end to look for.
        assert!(page.find(WHOLE_PAGE_JS).is_some_and(|at| at < 300));
        assert!(page.rfind("window.cantaraIsWhole = true;") > page.rfind("<script>"));
    }

    /// The page no longer draws a slide, so nothing in it may claim to.
    ///
    /// This is what keeps the duplication from creeping back: a second
    /// renderer is easy to reintroduce a function at a time, and each one on
    /// its own looks reasonable.
    #[test]
    fn the_page_does_not_draw_slides_any_more() {
        for gone in [
            "function applyDesign",
            "function currentSlide",
            "function showMeta",
        ] {
            assert!(
                !VIEWER_PAGE.contains(gone),
                "{gone} is back: the page is drawing slides again"
            );
        }
    }

    /// What Cantara rendered is what a viewer is served.
    ///
    /// The whole point of the change: the page no longer decides what a slide
    /// looks like, so a rendering that did not reach the viewer would leave
    /// them with nothing at all.
    #[test]
    fn the_rendering_reaches_the_viewer() {
        let mut server = serving("");
        publish_one(
            &mut server,
            StreamState::waiting(1)
                .with_html("<div class=\"presentation\">Amazing grace</div>".to_string()),
        );

        let body = client()
            .get(at(&server, "/state"))
            .send()
            .expect("answers")
            .text()
            .expect("a body");

        assert!(
            body.contains("Amazing grace"),
            "the rendering did not reach the viewer: {body}"
        );
    }

    /// Writes the page a viewer is served, with a real rendering in it, so it
    /// can be opened in a browser and looked at.
    ///
    /// Ignored: it produces a file rather than asserting anything, and it is
    /// how "does the stream look like the projection" is actually checked —
    /// which is a question no assertion answers.
    #[test]
    #[ignore = "diagnostic output, not an assertion"]
    fn dump_the_served_page() {
        use crate::components::stream_render;

        let slides = crate::logic::presentation::slides_from_song_content(
            "#title: Amazing Grace\n\nAmazing grace how sweet the sound\nThat saved a wretch like me\n\n---\n\nI once was lost but now am found\nWas blind but now I see\n",
            "Amazing Grace.song",
            &crate::logic::settings::SlideSettings::default(),
            "Amazing Grace",
            &[],
        )
        .expect("the song builds into slides");
        let chapter = crate::logic::states::SlideChapter::new(
            slides,
            crate::logic::sourcefiles::SourceFile {
                name: "Amazing Grace".to_string(),
                path: std::path::PathBuf::from("Amazing Grace.song"),
                file_type: crate::logic::sourcefiles::SourceFileType::Song,
                md5_hash: None,
                relative_path: None,
            },
            None,
            None,
        );
        // A PDF page as well as the song, because the page is the one whose
        // proportions were wrong and geometry is what has to be looked at.
        let pdf = crate::logic::states::SlideChapter::new(
            vec![cantara_songlib::slides::Slide::new_pdf_page_slide(
                "/srv/Handout.pdf".to_string(),
                1,
            )],
            crate::logic::sourcefiles::SourceFile {
                name: "Handout".to_string(),
                path: std::path::PathBuf::from("Handout.pdf"),
                file_type: crate::logic::sourcefiles::SourceFileType::Pdf,
                md5_hash: None,
                relative_path: None,
            },
            None,
            None,
        );
        let mut running = crate::logic::states::RunningPresentation::new(vec![chapter, pdf]);
        running.jump_to(0, 0);

        // A monitor design, because its layouts are what is worth looking at.
        // Change the layout here to look at the other one.
        let design = crate::logic::settings::PresentationDesign {
            name: "Stage".to_string(),
            description: String::new(),
            presentation_design_settings:
                crate::logic::settings::PresentationDesignSettings::Monitor(
                    crate::logic::settings::MonitorDesign {
                        layout: crate::logic::settings::MonitorLayout::Speaker {
                            next_slide_share: 0.25,
                            next_position: crate::logic::settings::SpeakerNextPosition::Right,
                        },
                        // A clock, so the diagnostic exercises the path that
                        // re-renders once a second.
                        widgets: vec![crate::logic::settings::MonitorWidget {
                            kind: crate::logic::settings::WidgetKind::Clock { with_date: false },
                            placement: crate::logic::settings::WidgetPlacement::TopRight,
                        }],
                        ..crate::logic::settings::MonitorDesign::default()
                    },
                ),
            unknown: Default::default(),
        };
        let html =
            stream_render::for_network(&stream_render::render_presentation(&running, Some(design)));

        // The stylesheets the page carries, around the rendering and nothing
        // else. The page's own script is left out on purpose: without a server
        // to talk to it reports the connection lost and clears the stage,
        // which says nothing about how a slide looks.
        let page = format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\">\
             <style>html,body{{margin:0;height:100%;background:#000;}}</style>\
             <style>{PRESENTATION_CSS}</style><style>{CONSOLE_CSS}</style>\
             <style>{MONITOR_CSS}</style></head>\
             <body><div style=\"position:relative;width:100vw;height:100vh;\">{html}</div>\
             <script>{SLIDE_SCALE_JS}</script></body></html>"
        );

        let out = std::path::Path::new("target").join("served_page.html");
        std::fs::write(&out, page).expect("the page is writable");
        println!("wrote {}", out.display());
    }

    /// Every path this router claims is one a view cannot be given.
    ///
    /// This router is merged onto the same socket as the presenter console's,
    /// so its routes sit at the top level where a user-defined view path would
    /// also sit. `/state` is not an obvious thing to call a stage monitor, but
    /// `/video` is, and a view given one of these names is two handlers on one
    /// path — which is a panic in the server thread at the moment a service
    /// starts, with the helper still reporting itself as up.
    ///
    /// The list is in `crate::logic::settings`, which cannot name this module
    /// on every target. So the link between the two is this test: a route
    /// added above without being reserved there fails here.
    #[test]
    fn the_paths_this_router_claims_are_refused_to_views() {
        use crate::logic::settings::check_network_path;

        // The path each route declares, with any parameter segment dropped:
        // `/media/{id}` claims `/media`, and a view called `/media` collides
        // with it just as surely.
        //
        // Refused, rather than refused for a particular reason: `/abcjs.js` is
        // turned away for the dot in it before the reserved list is ever
        // consulted, and which of the two rules catches a path does not matter
        // to the server that would otherwise panic on it.
        for claimed in [
            "/state",
            "/events",
            "/abcjs.js",
            "/media",
            "/video",
            "/login",
        ] {
            assert!(
                check_network_path(claimed).is_err(),
                "{claimed} is served here but could be given to a view"
            );
        }
    }
}
