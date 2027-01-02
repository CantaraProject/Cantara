//! Cantara's network side: one process, one socket, both services.
//!
//! A browser on the hall's network reaches the presenter console here, and so
//! does a phone in a pew reaching the stream. They are one address and one
//! port because they are one server — the viewer's routes come from
//! [`crate::logic::stream::server`] and are merged with the console's onto the
//! same listener.
//!
//! Nothing here decides anything. What is offered, to whom, and what there is
//! to show all arrive over a socket from Cantara itself; this process serves
//! them. See [`crate::logic::network_host`] for the other half.
//!
//! # Why a process of its own
//!
//! Because `dioxus_html` keeps *one* event converter for the whole process —
//! `EVENT_CONVERTER`, a global — and the two renderers disagree about what an
//! event is. `dioxus_desktop` installs a converter that reads a mounted
//! element as its `DesktopElement` and a form event as its `DesktopFormData`;
//! `dioxus_liveview::LiveViewPool::new` overwrites it with one that reads the
//! same events as its own types. Neither tolerates the other's: both
//! `unwrap()` the downcast, in a place that cannot unwind.
//!
//! In one process the last one installed wins and the other aborts the
//! program. Cantara's own crash was the plainest possible version of it —
//! creating the pool switched the converter, the main window mounted an
//! element, and the process died at `events.rs:91`.
//!
//! So the console runs where nothing has installed a desktop converter: a
//! second copy of this binary, started with `--remote-console`, which never
//! calls [`dioxus::launch`] and therefore never gets one. It holds no state of
//! its own — it is given the presentation over a socket and sends back what
//! the operator does with it, which is the bridge in
//! [`crate::logic::remote_console`] with a process boundary in the middle.
//!
//! A phone has no second copy to start, and there one converter is put in
//! front of both — see [`crate::logic::console_events`].
//!
//! # What it is given
//!
//! Nothing on the command line but a port and a token, because a command line
//! is readable by everything on the machine. It connects to the parent on the
//! loopback interface, proves it is the child that was started, and is then
//! told which port to serve on and what password to ask for. The same
//! reasoning, and the same shape, as [`crate::logic::video_server`].

use std::io::Write;
use std::net::TcpStream;
use std::sync::{Arc, RwLock};

use axum::extract::{Path, State, WebSocketUpgrade};
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_i18n::t;
use serde::{Deserialize, Serialize};

use super::remote_console;
#[cfg(feature = "desktop")]
use super::remote_console::ConsoleCommand;
use super::remote_console::{Heard, Stamp};
use super::states::RunningPresentation;
use super::stream::StreamServer;
use super::stream::protocol::{StreamChapter, StreamState};
use super::stream::server::{
    Attempts, Door, WHOLE_PAGE_JS, constant_time_eq, device_of, too_many_attempts,
};
use super::timer::Timestamp;

/// The argument that turns this binary into the console helper.
#[cfg(feature = "desktop")]
pub const FLAG: &str = "--remote-console";

/// What this process is serving, for the console it is serving it to.
///
/// The other half of [`crate::logic::network_host::viewer_address`], which
/// answers out of the handle Cantara holds on the helper. A remote console
/// runs *inside* the helper, where there is no such handle: asked there, that
/// function says nothing is being streamed however busy the server around it
/// is. This is the same question asked of the process that knows.
static SERVED: RwLock<Served> = RwLock::new(Served {
    port: None,
    viewers: false,
});

struct Served {
    /// The port this server answers on, once it has one. The address is worked
    /// out when somebody asks: the computer may have changed networks since.
    port: Option<u16>,
    /// Whether the stream for viewers is among what it offers. Cantara may
    /// turn this on and off while the server stays up — see [`Offer`].
    viewers: bool,
}

/// The address a viewer types, as this process serves it, or `None` when the
/// stream is not being offered.
pub fn served_viewer_address() -> Option<String> {
    let served = SERVED.read().ok()?;
    let port = served.port.filter(|_| served.viewers)?;
    Some(super::stream::address_at(
        super::stream::local_address(),
        port,
    ))
}

/// Notes which port this server ended up with.
fn serving_at(port: u16) {
    if let Ok(mut served) = SERVED.write() {
        served.port = Some(port);
    }
}

/// Notes whether viewers are among what is on offer.
fn offering_viewers(viewers: bool) {
    if let Ok(mut served) = SERVED.write() {
        served.viewers = viewers;
    }
}

/// A page of the program that a browser in the network may open: drawn here
/// over a socket, and each behind a switch and a password of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RemotePage {
    /// The presenter console, which drives the presentation.
    Console,
    /// The view for the team, which follows it and drives nothing.
    Team,
}

impl RemotePage {
    pub(super) const ALL: [RemotePage; 2] = [RemotePage::Console, RemotePage::Team];

    /// Where a browser finds it. The constants the view settings validate
    /// against, so that "which paths are taken" is stated once.
    pub fn path(self) -> &'static str {
        match self {
            RemotePage::Console => crate::logic::settings::CONSOLE_PATH,
            RemotePage::Team => crate::logic::settings::TEAM_PATH,
        }
    }

    /// The name of the cookie a browser is given once it has proved it may
    /// open the page. One for each, because the password of the one says
    /// nothing about the other.
    fn cookie(self) -> &'static str {
        match self {
            RemotePage::Console => "cantara_console",
            RemotePage::Team => "cantara_team",
        }
    }

    fn open_label(self) -> String {
        match self {
            RemotePage::Console => t!("presenter.remote.open"),
            RemotePage::Team => t!("team.open"),
        }
        .to_string()
    }

    fn switched_off_label(self) -> String {
        match self {
            RemotePage::Console => t!("presenter.remote.switched_off"),
            RemotePage::Team => t!("team.switched_off"),
        }
        .to_string()
    }

    fn unreachable_label(self) -> String {
        match self {
            RemotePage::Console => t!("presenter.remote.unreachable"),
            RemotePage::Team => t!("team.unreachable"),
        }
        .to_string()
    }

    /// What is drawn in the browser.
    fn root(self) -> fn() -> dioxus::prelude::Element {
        match self {
            RemotePage::Console => crate::components::remote_console::RemoteConsoleRoot,
            RemotePage::Team => crate::components::remote_console::RemoteTeamRoot,
        }
    }

    /// Opens the page again when its connection has ended.
    fn reconnect_js(self) -> String {
        RECONNECT_JS.replace("{path}", self.path())
    }
}

/// The page that asks for the password.
const LOGIN_PAGE: &str = include_str!("../../assets/console_login.html");

/// See [`RemotePage::reconnect_js`].
const RECONNECT_JS: &str = include_str!("../../assets/console_reconnect.js");

/// The program's stylesheets, put straight into the page.
///
/// The console asks for these itself, with the `document::Link` elements every
/// other window uses, and LiveView does inject them — as a `<link>` pointing at
/// the hashed asset URL, which the browser then has to fetch back through
/// `/assets/…`. That is one more thing that has to be right in a process that
/// was not started by the bundler, and when it is not right the console arrives
/// unstyled, which is what happened.
///
/// Compiled in instead. A couple of hundred kilobytes on the first load of a
/// page that is then live for the whole service, no second request, and
/// nothing to resolve: the console is styled or the binary does not build.
/// None of these sheets refers to a font or a picture by URL, so there is
/// nothing left dangling.
///
/// All of them, and that took a second try. `main.css` holds Cantara's
/// own rules *on top of* PicoCSS, which `App` registers separately — and the
/// helper never runs `App`. With only Cantara's own rules the console arrived
/// looking like an unstyled document with a few things in the right places,
/// which is exactly what was reported. `presentation.css` is here for the
/// same reason: the console previews slides with the renderer the projection
/// uses, and that renderer's stylesheet is registered by whoever hosts it.
const PICO_CSS: &str = include_str!("../../node_modules/@picocss/pico/css/pico.min.css");
const MAIN_CSS: &str = include_str!("../../assets/main.css");
const PRESENTATION_CSS: &str = include_str!("../../assets/presentation.css");
const CONSOLE_CSS: &str = include_str!("../../assets/presenter_console.css");
const JUMP_SIDEBAR_CSS: &str = include_str!("../../assets/jump_sidebar.css");
const TEAM_CSS: &str = include_str!("../../assets/team_view.css");

/// Shortens the spoiler of a slide that is too tall for its box. In the page
/// for the reason the stylesheets are: the console's previews have to show
/// what the projection shows, and nobody here answers for an asset's address.
const SLIDE_FIT_JS: &str = include_str!("../../assets/slide_fit.js");

/// What the bundled `pdf.js` expects a browser to have and some browsers do
/// not yet.
///
/// `Map.prototype.getOrInsertComputed` is new — new enough that the Chromium
/// web view Cantara draws its own windows in has it and a current Firefox does
/// not. Without it every PDF slide in a remote console is a black rectangle
/// and the only sign of why is `TypeError: this[#Ar].getOrInsertComputed is
/// not a function` in a console nobody is looking at.
///
/// Written to the specification's behaviour and only where it is missing, so a
/// browser that has the real thing is untouched. It goes in ahead of
/// everything else on the page, because `pdf.js` is loaded on demand and may
/// arrive at any moment after that.
const MAP_POLYFILL: &str = r#"
(function () {
    function define(prototype, name, implementation) {
        if (typeof prototype[name] !== "function") {
            Object.defineProperty(prototype, name, {
                value: implementation,
                writable: true,
                configurable: true,
                enumerable: false,
            });
        }
    }
    function getOrInsert(key, value) {
        if (!this.has(key)) { this.set(key, value); }
        return this.get(key);
    }
    function getOrInsertComputed(key, compute) {
        if (!this.has(key)) { this.set(key, compute(key)); }
        return this.get(key);
    }
    for (const prototype of [Map.prototype, WeakMap.prototype]) {
        define(prototype, "getOrInsert", getOrInsert);
        define(prototype, "getOrInsertComputed", getOrInsertComputed);
    }
})();
"#;

/// How long a wrong password is answered with nothing.
///
/// Guessing at a password over a network is the one attack this feature has,
/// and it costs nothing to make it slow.
const WRONG_PASSWORD_DELAY: std::time::Duration = std::time::Duration::from_millis(750);

/// What the parent tells the child once it has proved itself.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Configuration {
    /// The port to serve on. Both services share it.
    pub port: u16,
    /// What is on offer to begin with.
    pub offer: Offer,
    /// The language the program speaks.
    pub language: String,
}

/// Which of the services are being offered, and what each asks for.
///
/// `None` means switched off. An empty password means no password: for the
/// stream that is the ordinary case in a hall, and for the console it is the
/// operator's decision — a locked room on a network with nothing else on it is
/// a real situation, and a program that insists on a password there is in the
/// way rather than being careful. The panel with the switches says plainly
/// what an empty one means.
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Offer {
    pub viewer: Option<String>,
    /// Every address the stream serves, and the view behind each.
    ///
    /// Needed because a chapter holds a division per view — see
    /// [`crate::logic::states::Division`] — so this process has to be told not
    /// only *that* it is streaming but which slides belong at which address.
    ///
    /// Empty before Cantara has said anything, which serves nothing: a viewer
    /// who opens an address between services is told to wait, as they always
    /// were.
    #[serde(default)]
    pub views: Vec<ServedView>,
    pub console: Option<String>,
    #[serde(default)]
    pub team: Option<String>,
}

impl Offer {
    /// What a page of the program asks for, or `None` while it is off.
    pub fn page(&self, page: RemotePage) -> Option<&String> {
        match page {
            RemotePage::Console => self.console.as_ref(),
            RemotePage::Team => self.team.as_ref(),
        }
    }

    pub fn set_page(&mut self, page: RemotePage, password: Option<String>) {
        match page {
            RemotePage::Console => self.console = password,
            RemotePage::Team => self.team = password,
        }
    }

    /// Whether everything is switched off.
    pub fn is_empty(&self) -> bool {
        self.viewer.is_none() && self.console.is_none() && self.team.is_none()
    }
}

/// One address the stream is served at, and the view it shows.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ServedView {
    /// Where a browser finds it: `/`, `/stage`, `/band`.
    pub path: String,
    /// Which view's slides it shows, as the running order names it.
    pub id: uuid::Uuid,
    /// What it is called, for another Cantara that offers it to somebody.
    #[serde(default)]
    pub name: String,
}

/// What travels from the parent to the child.
#[derive(Serialize, Deserialize)]
pub enum ToChild {
    /// The presentation as it now stands, or nothing between services.
    ///
    /// Everything a viewer is shown is worked out from this, here — see
    /// [`crate::logic::stream::protocol::StreamState::of`]. The console gets
    /// the same value, because it is the same presentation.
    Presentation {
        presentation: Box<Option<RunningPresentation>>,
        /// The same presentation as HTML, drawn by Cantara's own components,
        /// once per view being served.
        ///
        /// This process cannot render it: the pictures come from a cache
        /// filled off the library on disk, and which design a view uses is a
        /// setting — and the helper has neither, deliberately. See
        /// [`crate::components::stream_render`].
        #[serde(default)]
        rendered: std::collections::HashMap<uuid::Uuid, String>,
        /// The slides are those of the message before and are left out here.
        /// On a slide change nothing else is new, and they are by far the
        /// largest part of a presentation.
        #[serde(default)]
        same_chapters: bool,
    },

    /// A picture a slide refers to, rendered into bytes.
    ///
    /// Rendered by Cantara rather than here, because a PDF page is drawn by
    /// the web view Cantara has and this process has not — see
    /// [`crate::logic::pdf::page_image`]. Everything else about serving it
    /// belongs here.
    Media {
        id: String,
        /// As base64 on the wire: a list of numbers, which is what JSON makes
        /// of bytes, is almost three times as long.
        #[serde(with = "as_base64")]
        bytes: Vec<u8>,
        content_type: String,
    },

    /// Where the video on the current slide has got to, so that a phone shows
    /// the same moment of it as the room does.
    VideoPosition(Option<(f64, f64, bool)>),

    /// Which changes of the consoles are in the presentation sent before this.
    ///
    /// After it and not along with it, so that no console believes that its
    /// change is in a presentation that is older.
    Heard(Heard),

    /// A switch was thrown.
    Offering(Offer),
}

/// Bytes in a message that is text.
mod as_base64 {
    use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&BASE64.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        BASE64.decode(text).map_err(D::Error::custom)
    }
}

/// What travels back.
#[derive(Serialize, Deserialize)]
pub enum ToParent {
    /// The presentation as a remote console now has it.
    Update(Box<RunningPresentation>, Stamp),
    /// End the presentation.
    Quit,
    /// How many browsers have the console open.
    Connections(usize),
    /// The console is being served, at this address.
    Serving { port: u16 },
    /// It could not be, and why.
    Failed { reason: String },
}

/// Runs the helper. Returns when the parent goes away.
///
/// Called from `main` before anything else has a chance to start a window, and
/// never returns to it.
pub fn run(ipc_port: u16, token: &str) -> Result<(), String> {
    let mut socket = TcpStream::connect(("127.0.0.1", ipc_port))
        .map_err(|error| format!("the console helper could not reach Cantara: {error}"))?;

    writeln!(socket, "{token}")
        .map_err(|error| format!("the console helper could not announce itself: {error}"))?;

    // The configuration, read a byte at a time rather than through a buffered
    // reader: whatever the buffer took past the end of the line would be lost
    // when the socket is handed to the runtime below, and the first thing
    // Cantara sends after it is the presentation.
    let line = read_line(&socket)?;

    let configuration: Configuration = serde_json::from_str(line.trim()).map_err(|error| {
        format!("the console helper was told something it cannot read: {error}")
    })?;

    // The helper never runs `App`, which is where Cantara picks its language,
    // so it would otherwise serve an English console to a German operator.
    rust_i18n::set_locale(&configuration.language);

    serve(configuration, socket)
}

/// Reads one line from `socket`.
///
/// A byte at a time, which is slow and does not matter: this is one line, once,
/// at startup. A buffered reader would be faster and would swallow whatever
/// came after the line into a buffer that is dropped when the socket is handed
/// to the runtime — and what comes after it is the presentation.
fn read_line(socket: &TcpStream) -> Result<String, String> {
    use std::io::Read;

    let mut reader = socket;
    let mut line = Vec::new();
    let mut byte = [0u8; 1];

    loop {
        match reader.read(&mut byte) {
            Ok(0) => return Err("Cantara said nothing to the console helper".to_string()),
            Ok(_) => {
                if byte[0] == b'\n' {
                    break;
                }
                line.push(byte[0]);
            }
            Err(error) => {
                return Err(format!(
                    "the console helper could not be told what to do: {error}"
                ));
            }
        }
    }

    String::from_utf8(line).map_err(|error| format!("Cantara said something unreadable: {error}"))
}

/// Puts the console up and pumps the socket until it closes.
///
/// Everything inside the runtime is an ordinary async task, deliberately.
/// Blocking tasks cannot be cancelled, and dropping a runtime *waits* for
/// them: a helper whose command pump was blocked on a channel that never
/// closes kept the process alive after Cantara had gone, still serving the
/// console. One was found running an hour later, which is exactly the kind of
/// thing a helper process must never do.
fn serve(configuration: Configuration, socket: TcpStream) -> Result<(), String> {
    // What this process is serving, to begin with.
    //
    // The offer arrives *twice* in the ordinary course of things: once here,
    // in the configuration the helper is started with, and again as a message
    // whenever the operator changes it. Taken before the configuration is
    // taken apart below.
    let started_with = configuration.offer.clone();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|error| format!("no runtime for the network server: {error}"))?;

    let shared = Arc::new(Shared::offering(&configuration.offer));

    socket
        .set_nonblocking(true)
        .map_err(|error| format!("the helper could not be made async: {error}"))?;

    runtime.block_on(async move {
        let socket = tokio::net::TcpStream::from_std(socket)
            .map_err(|error| format!("the helper could not be made async: {error}"))?;
        let (from_parent, mut to_parent) = socket.into_split();

        // One writer, so that the things which report to Cantara — what the
        // operator did, how many are connected, whether this started at all —
        // cannot interleave halfway through a line.
        let (say, mut said) = tokio::sync::mpsc::unbounded_channel::<ToParent>();
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            while let Some(message) = said.recv().await {
                let Ok(encoded) = serde_json::to_string(&message) else {
                    continue;
                };
                if to_parent
                    .write_all(format!("{encoded}\n").as_bytes())
                    .await
                    .is_err()
                {
                    return;
                }
            }
        });

        // One server, both services. The stream's routes come from
        // [`crate::logic::stream::server`] exactly as they always have; the
        // console's are handed to it to serve from the same socket.
        //
        // The port asked for, or any free one: a port that is taken is not a
        // reason to leave the service without a console, and the panel is told
        // which port it got either way.
        let server = match StreamServer::start_with(
            configuration.port,
            configuration.offer.viewer.clone(),
            router(Arc::clone(&shared)),
        ) {
            Ok(server) => server,
            Err(first) => {
                log::warn!(
                    "the network server could not take port {}: {first}",
                    configuration.port
                );
                match StreamServer::start_with(
                    0,
                    configuration.offer.viewer.clone(),
                    router(Arc::clone(&shared)),
                ) {
                    Ok(server) => server,
                    Err(error) => {
                        let reason = format!("there is no port to serve on: {error}");
                        let _ = say.send(ToParent::Failed {
                            reason: reason.clone(),
                        });
                        // Long enough for the writer to get it out before the
                        // runtime goes.
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                        return Err(reason);
                    }
                }
            }
        };
        let _ = say.send(ToParent::Serving {
            port: server.port(),
        });
        // The viewers' password is the stream's to ask for, and the programs
        // that show a view themselves are asked for the same one.
        let _ = shared.viewer.set(server.door());

        // The same address Cantara shows beside the switch, worked out from
        // the port that was actually taken — the console served from here
        // offers it to whoever is driving from a browser. See [`SERVED`].
        serving_at(server.port());
        offering_viewers(configuration.offer.viewer.is_some());

        // What the operator does on the console, on its way back to the
        // program.
        //
        // Not on a phone, where this server is a thread of the app itself: the
        // console and `remote_console::drain`, the program's half, have the
        // channel in common there, and taking its one receiver here would
        // take it from the app.
        #[cfg(feature = "desktop")]
        {
            let say = say.clone();
            tokio::spawn(async move {
                let Some(mut commands) = remote_console::take_commands() else {
                    return;
                };
                while let Some(command) = commands.recv().await {
                    let message = match command {
                        ConsoleCommand::Update(presentation, stamp) => {
                            ToParent::Update(presentation, stamp)
                        }
                        ConsoleCommand::Quit => ToParent::Quit,
                    };
                    if say.send(message).is_err() {
                        return;
                    }
                }
            });
        }

        // How many browsers have a console open, whenever that changes.
        {
            let say = say.clone();
            tokio::spawn(async move {
                let mut last = usize::MAX;
                loop {
                    let now = remote_console::connected();
                    if now != last {
                        last = now;
                        if say.send(ToParent::Connections(now)).is_err() {
                            return;
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                }
            });
        }

        // What this process is serving, to begin with.
        //
        // The offer arrives *twice* in the ordinary course of things: once
        // here, in the configuration the helper is started with, and again as
        // a message whenever the operator changes it. Starting from the
        // default meant the first of those was dropped — and since throwing
        // the switch is what *starts* the helper, no message followed it. The
        // helper therefore served no views at all: every address answered
        // "not found" and the bare one said the presentation had not begun.
        // Everything Cantara has to say. Reading this is also how the helper
        // notices that Cantara has gone: the socket ends, and so does the
        // helper — see [`crate::logic::network_host`], which is the only thing
        // that ever stops it deliberately.
        let listening = tokio::spawn(async move {
            use tokio::io::AsyncBufReadExt;

            let mut server = server;
            let mut shown = Shown {
                offer: started_with,
                ..Shown::default()
            };
            // The addresses are answered from a lookup rather than from routes
            // — see `page_at` — so they have to be set before the first
            // request, not only when a presentation first arrives.
            shown.publish(&mut server);
            shared.set_views(&shown.offer.views);
            let mut reader = tokio::io::BufReader::new(from_parent);
            let mut line = String::new();

            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    // The socket ended: Cantara has gone.
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }

                match serde_json::from_str::<ToChild>(line.trim()) {
                    Ok(message) => shown.apply(message, &mut server, &shared),
                    Err(error) => log::warn!("Cantara said something unreadable: {error}"),
                }
            }
        });

        let _ = listening.await;
        Ok(())
    })
}

/// What the network side is currently showing, and what it does with each
/// thing Cantara says.
///
/// Held here rather than asked for: a viewer's state is worked out from the
/// presentation and the video's position together, and either of them can
/// arrive without the other.
#[derive(Default)]
struct Shown {
    presentation: Option<RunningPresentation>,
    /// Which changes of the consoles are in it.
    heard: Heard,
    /// What this process is serving, so that it knows which view's slides a
    /// viewer is being shown. Kept in step by [`ToChild::Offering`].
    offer: Offer,
    /// The presentation as HTML, as Cantara last rendered it *for each view*.
    /// Passed straight through into what viewers are served — see
    /// [`ToChild::Presentation`].
    rendered: std::collections::HashMap<uuid::Uuid, String>,
    /// Where the video on the current slide has got to. Sent several times a
    /// second while one is playing and not at all otherwise.
    video: Option<(f64, f64, bool)>,
    /// When programs elsewhere last heard of it.
    video_told: super::video::LastTold,
    /// The running order as each view shows it, kept until it changes.
    chapters: std::collections::HashMap<uuid::Uuid, Arc<Vec<StreamChapter>>>,
}

impl Shown {
    fn apply(&mut self, message: ToChild, server: &mut StreamServer, shared: &Arc<Shared>) {
        match message {
            ToChild::Presentation {
                presentation,
                rendered,
                same_chapters,
            } => {
                self.rendered = rendered;
                let slide_before = self.slide();
                match (*presentation, &mut self.presentation) {
                    (Some(now), Some(held)) if same_chapters => {
                        held.follow(&now);
                        // The console works on the presentation itself; the
                        // viewers are shown what is made of it below.
                        self.forget_video_of(slide_before);
                        remote_console::publish(self.with_live_video(), self.heard.clone());
                        self.publish(server);
                        return;
                    }
                    (now, held) => *held = now,
                }
                self.chapters.clear();
                self.forget_video_of(slide_before);
                remote_console::publish(self.with_live_video(), self.heard.clone());
                // What the console may ask for, from the service it is now
                // driving. Set here rather than read from `self` in the
                // handler because the handler is on another task and this is
                // the one place the presentation changes.
                shared.set_videos(video_paths(self.presentation.as_ref()));
                shared.set_files(super::network_session::files_of(self.presentation.as_ref()));
                self.register_videos(server);
                self.publish(server);
            }

            ToChild::Heard(heard) => {
                self.heard = heard;
                remote_console::publish(self.with_live_video(), self.heard.clone());
            }

            ToChild::VideoPosition(position) => {
                if self.video == position {
                    return;
                }
                self.video = position;
                self.publish(server);

                // The consoles drawn by this process ask it where the video
                // is, like the windows of the program ask theirs.
                let up = self.presentation.as_ref().and_then(|running| {
                    let (slide, video) = running.current_video()?;
                    Some((slide, video.video_path.clone()))
                });
                if let (Some((position, duration, playing)), Some((slide, path))) = (position, up) {
                    super::video::publish_position(super::video::Playback {
                        slide,
                        path,
                        position,
                        duration,
                        playing,
                        at: Timestamp::now(),
                    });
                }
                // The ones in a program elsewhere are told.
                if self.video_told.is_outdated(position, Timestamp::now()) {
                    remote_console::publish(self.with_live_video(), self.heard.clone());
                }
            }

            ToChild::Media {
                id,
                bytes,
                content_type,
            } => {
                // The content type crosses the socket as a `String` and is
                // served as a `&'static str`; only the two Cantara renders to
                // are accepted, which is also what keeps a header from being
                // whatever a message said it was.
                let content_type = match content_type.as_str() {
                    "image/jpeg" => "image/jpeg",
                    "image/png" => "image/png",
                    other => {
                        log::warn!("a picture arrived as {other}, which is not served");
                        return;
                    }
                };
                server.publish_media(id, bytes, content_type);
            }

            ToChild::Offering(offer) => {
                self.offer = offer.clone();
                self.chapters.clear();
                // The operator threw one of the switches. The server stays up
                // either way; what changes is what it answers, and a console
                // being driven from a browser has to hear about it — it shows
                // the stream only while there is one.
                offering_viewers(offer.viewer.is_some());
                server.set_viewer(offer.viewer.clone());
                // The addresses and the per-view states both come out of the
                // offer, so a change to it has to reach them. Without this a
                // view renamed mid-service would keep answering at its old
                // address and not at its new one.
                self.publish(server);
                shared.set_views(&offer.views);
                shared.take_passwords(&offer);
            }
        }
    }

    /// The number of the slide that is up.
    fn slide(&self) -> Option<usize> {
        let position = self.presentation.as_ref()?.position.as_ref()?;
        Some(position.slide_total())
    }

    /// Where the last video was says nothing about the slide after it.
    fn forget_video_of(&mut self, slide_before: Option<usize>) {
        if self.slide() != slide_before {
            self.video = None;
            self.video_told.forget();
            if let Some(slide) = slide_before {
                super::video::forget_position(slide);
            }
        }
    }

    /// The presentation with the video where it is, as
    /// [`StreamState::with_live_video`] has it for the viewers.
    fn with_live_video(&mut self) -> Option<RunningPresentation> {
        let mut running = self.presentation.clone()?;
        if let Some((position, duration, _)) = self.video {
            running.video.position = position;
            running.video.duration = duration;
        }
        self.video_told.tell(self.video, Timestamp::now());
        Some(running)
    }

    /// Every set of slides this process is serving, by the view they belong
    /// to.
    ///
    /// One place, so that the states, the pictures and the videos cannot
    /// disagree about which view a viewer is looking at.
    fn divisions(&self) -> Vec<(uuid::Uuid, crate::logic::states::Division)> {
        self.offer
            .views
            .iter()
            .map(|view| (view.id, crate::logic::states::Division::View(view.id)))
            .collect()
    }

    /// Tells the viewers where things stand.
    fn publish(&mut self, server: &mut StreamServer) {
        // Where each address leads. Set on every publish rather than only when
        // the offer changes: it is a map of a handful of entries, and one
        // place that cannot fall out of step is worth more than the saving.
        server.set_paths(
            self.offer
                .views
                .iter()
                .map(|view| (view.path.clone(), view.id))
                .collect(),
        );

        let states = self
            .divisions()
            .into_iter()
            .map(|(id, division)| {
                let state = match &self.presentation {
                    Some(running) => {
                        let chapters = self.chapters.entry(id).or_insert_with(|| {
                            Arc::new(StreamState::chapters_of(running, division))
                        });
                        StreamState::with_chapters(running, 0, division, Arc::clone(chapters))
                            .with_live_video(self.video)
                            .with_html(self.rendered.get(&id).cloned().unwrap_or_default())
                    }
                    // Between services. The address stays open and says so.
                    None => StreamState::waiting(0),
                };
                (id, state)
            })
            .collect();

        server.publish(states);
    }

    /// Says where the videos of this service are, so the server can serve them
    /// from where they lie.
    ///
    /// The paths come out of the presentation itself, which is the same list
    /// Cantara renders pictures from — see
    /// [`crate::logic::stream::protocol::media_sources`]. A video is far too
    /// large to send over the socket and does not need to be: this process can
    /// read the file.
    fn register_videos(&self, server: &StreamServer) {
        let Some(running) = &self.presentation else {
            return;
        };
        let divisions: Vec<_> = self
            .divisions()
            .into_iter()
            .map(|(_, division)| division)
            .collect();
        let sources = crate::logic::stream::protocol::media_sources(
            std::slice::from_ref(running),
            &divisions,
        );

        // Every division's videos, since a view may show one the wall does not.
        let wanted: std::collections::HashSet<String> = divisions
            .iter()
            .flat_map(|&division| StreamState::of(running, 0, division).videos())
            .collect();

        for id in wanted {
            if server.has_video(&id) {
                continue;
            }
            if let Some(path) = sources.get(&id) {
                server.publish_video(id, std::path::PathBuf::from(path));
            }
        }
    }
}

/// What the routes of the program's pages share.
pub(super) struct Shared {
    /// Watched by every open page: a socket is only asked for its session
    /// when it opens, so without this a console stayed in control after the
    /// operator had switched it off or set a password.
    console: tokio::sync::watch::Sender<Door>,
    team: tokio::sync::watch::Sender<Door>,
    /// Who has been guessing at the passwords.
    attempts: Attempts,
    /// The video files of the service that is running, and the only ones this
    /// server will read from the disk.
    ///
    /// The console asks for a video by naming its path, because that is what
    /// the `<video>` element in the console has in its `src` — the console is
    /// the program's own page and the path is the program's own. But the
    /// request arrives over the network, from a browser that may be anybody's,
    /// and a path in a request is not a path Cantara chose. Without this the
    /// route read any file the extension check let through: `/cantara-video/`
    /// and a guess at a name was every readable `.mp4` on the machine, handed
    /// to whoever could open the console — which, where the operator left the
    /// password empty, is everyone on the network.
    ///
    /// Rebuilt whenever the presentation changes, from the presentation
    /// itself. Between services it is empty and nothing is served.
    videos: RwLock<std::collections::HashSet<String>>,
    /// Who is let in to the views, which are the stream's. Nobody has to be
    /// before there is a stream.
    pub(super) viewer: std::sync::OnceLock<tokio::sync::watch::Receiver<Door>>,
    /// The views the stream serves, and their addresses.
    pub(super) views: RwLock<Vec<ServedView>>,
    /// The files another Cantara needs to draw the presentation itself, and
    /// the only ones it is given — for the reason `videos` states.
    pub(super) files: RwLock<std::collections::HashSet<String>>,
}

impl Shared {
    /// Nothing is running yet, so there is no video to serve.
    pub(super) fn offering(offer: &Offer) -> Self {
        let door = |page| tokio::sync::watch::Sender::new(Door::with(offer.page(page).cloned()));
        Shared {
            console: door(RemotePage::Console),
            team: door(RemotePage::Team),
            attempts: Attempts::default(),
            videos: RwLock::new(std::collections::HashSet::new()),
            viewer: std::sync::OnceLock::new(),
            views: RwLock::new(offer.views.clone()),
            files: RwLock::new(std::collections::HashSet::new()),
        }
    }

    pub(super) fn door(&self, page: RemotePage) -> &tokio::sync::watch::Sender<Door> {
        match page {
            RemotePage::Console => &self.console,
            RemotePage::Team => &self.team,
        }
    }

    /// Takes what is asked for from now on. The same password again changes
    /// nothing: the offer also arrives when only the stream was switched.
    pub(super) fn take_passwords(&self, offer: &Offer) {
        for page in RemotePage::ALL {
            Door::take(self.door(page), offer.page(page).cloned());
        }
    }

    /// Whether the page is on offer at all.
    pub(super) fn is_offered(&self, page: RemotePage) -> bool {
        self.door(page).borrow().password.is_some()
    }

    /// Whether the page is open to anybody, but not under the address it was
    /// asked for at — see [`reached_by_an_address_of_ours`].
    fn needs_a_password_here(&self, page: RemotePage, headers: &HeaderMap) -> bool {
        self.door(page).borrow().password.as_deref() == Some("")
            && !reached_by_an_address_of_ours(headers)
    }

    /// Whether a request may open the page.
    pub(super) fn may_open(&self, page: RemotePage, headers: &HeaderMap) -> bool {
        let door = self.door(page).borrow();
        match door.password.as_deref() {
            // Switched off: there is nothing here to open.
            None => false,
            Some("") => reached_by_an_address_of_ours(headers),
            Some(_) => headers
                .get_all(header::COOKIE)
                .iter()
                .filter_map(|value| value.to_str().ok())
                .flat_map(|value| value.split(';'))
                .filter_map(|cookie| cookie.trim().split_once('='))
                .any(|(name, value)| name == page.cookie() && value == door.session),
        }
    }

    /// Whether a request may fetch what the pages are made of. Both show the
    /// same slides from the same files, so either is enough.
    fn may_fetch(&self, headers: &HeaderMap) -> bool {
        RemotePage::ALL
            .into_iter()
            .any(|page| self.may_open(page, headers))
    }

    /// Whether `path` is one of the videos of the service that is running.
    ///
    /// Compared as the text the presentation holds, which is the text the
    /// console puts in the URL: both come from the same running order, so
    /// there is nothing here to normalise and nothing that a `..` or a symlink
    /// could make of a path that is not in the list — an answer of "no" does
    /// not open the file at all.
    fn may_serve_video(&self, path: &str) -> bool {
        self.videos
            .read()
            .map(|videos| videos.contains(path))
            .unwrap_or(false)
    }

    pub(super) fn set_files(&self, paths: std::collections::HashSet<String>) {
        if let Ok(mut files) = self.files.write() {
            *files = paths;
        }
    }

    pub(super) fn set_views(&self, views: &[ServedView]) {
        if let Ok(mut held) = self.views.write() {
            *held = views.to_vec();
        }
    }

    /// Takes the videos of the presentation as the ones that may be read.
    fn set_videos(&self, paths: std::collections::HashSet<String>) {
        if let Ok(mut videos) = self.videos.write() {
            *videos = paths;
        }
    }
}

/// Every video file, PDF and presentation a running presentation names: what the console's
/// page reads from this computer in pieces.
///
/// Both divisions of it: the console shows the projection's slides and the
/// viewers may be shown a division of their own, and a video that is only in
/// one of them is still a video of this service. The console is what asks for
/// these — the stream serves its videos by id from a list of its own, in
/// [`crate::logic::stream::server`].
fn video_paths(presentation: Option<&RunningPresentation>) -> std::collections::HashSet<String> {
    use cantara_songlib::slides::SlideContent;

    let mut paths = std::collections::HashSet::new();
    let Some(presentation) = presentation else {
        return paths;
    };

    for chapter in &presentation.presentation {
        // Every division's slides, not only the projection's: a view may be
        // shown a video the wall is not, and the server has to be able to find
        // the file either way.
        let every_division = chapter.slides.iter().chain(
            chapter
                .view_slides
                .values()
                .flat_map(|view| view.slides.iter()),
        );
        for slide in every_division {
            match &slide.slide_content {
                SlideContent::Video(video) => {
                    paths.insert(video.video_path.clone());
                }
                // The viewer in the console's page reads a document from its
                // file too — see [`crate::logic::pdf`].
                SlideContent::PdfPage(page) => {
                    paths.insert(page.pdf_path.clone());
                }
                SlideContent::SimplePicture(picture) => {
                    let path = crate::logic::presentation::get_picture_path(picture);
                    if let Some((document, _)) = crate::logic::pdf::pdf_page_of(&path) {
                        paths.insert(document);
                    } else if let Some(place) = crate::logic::office::Place::of(&path) {
                        paths.insert(place.path);
                    }
                }
                _ => {}
            }
        }
    }
    paths
}

/// The console's routes, merged with the stream's onto one socket.
///
/// The same on a phone, where this runs as a thread of the app — see
/// [`crate::logic::console_events`] for how the two share a process.
pub(super) fn router(shared: Arc<Shared>) -> Router {
    #[cfg(feature = "desktop")]
    let pool = Arc::new(dioxus_liveview::LiveViewPool::new());
    #[cfg(not(feature = "desktop"))]
    let pool = Arc::new(crate::logic::console_events::pool());

    // No `/` here: the bare address belongs to the stream's own page, which is
    // served from this same socket — see [`crate::logic::stream::server`]. The
    // console is at `/console`, which is what the panel shows. Two handlers
    // for one path is a panic in the server thread, and the helper goes on
    // reporting itself as up while answering nothing.
    // The paths are named by the constants the view settings validate against.
    // A path this router claims but that list does not know about is a path a
    // user can be allowed to type — and then this function panics, at the
    // moment a service starts.
    let mut pages = Router::new();
    for page in RemotePage::ALL {
        let pool = Arc::clone(&pool);
        let path = page.path();
        pages = pages
            .route(
                path,
                get(
                    move |State(shared): State<Arc<Shared>>, headers: HeaderMap| async move {
                        document(page, &shared, &headers)
                    },
                ),
            )
            .route(
                &format!("{path}/login"),
                post(
                    move |State(shared): State<Arc<Shared>>,
                          extensions: Extensions,
                          headers: HeaderMap,
                          Json(given): Json<Password>| {
                        let from = device_of(&extensions);
                        login(page, shared, from, headers, given)
                    },
                ),
            )
            .route(
                &format!("{path}/ws"),
                get(
                    move |upgrade: WebSocketUpgrade, headers: HeaderMap, State(shared)| {
                        socket(page, pool, shared, upgrade, headers)
                    },
                ),
            );
    }
    pages
        .route(
            &format!("{}/{{*path}}", crate::logic::settings::ASSETS_PREFIX),
            get(asset),
        )
        .route(
            &format!("/{}/{{*path}}", crate::logic::video::VIDEO_HANDLER),
            get(video),
        )
        .merge(super::network_session::routes())
        .with_state(shared)
}

/// Whether the page that opened a socket is one this server sent.
///
/// A browser lets any page open a socket to any address, and says in `Origin`
/// which page it was. So without this question, a page from anywhere, open in
/// some browser of this network, could drive the presentation: the console is
/// often left without a password. Something that is not a browser says nothing
/// and is no way around anything, for it could say whatever it likes.
pub(super) fn opened_by_a_page_of_ours(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok());
    let origin = origin
        .to_str()
        .ok()
        .and_then(|origin| origin.split_once("://"))
        .map(|(_, host)| host);
    match (origin, host) {
        (Some(origin), Some(host)) => origin.eq_ignore_ascii_case(host),
        _ => false,
    }
}

/// Whether the address in the browser is one a device in this building has: a
/// number, or a name that only means something in here.
///
/// A name out of the internet can be made to lead here by whoever owns it, and
/// their page is then, to a browser, one of ours — the question above does not
/// see the difference. Only asked where there is no password: where there is
/// one, that page does not have it.
fn reached_by_an_address_of_ours(headers: &HeaderMap) -> bool {
    /// The endings a router or the devices themselves give out, and that
    /// nobody can register.
    const ENDINGS: [&str; 10] = [
        ".local",
        ".localhost",
        ".localdomain",
        ".lan",
        ".home",
        ".home.arpa",
        ".internal",
        ".intranet",
        ".corp",
        ".fritz.box",
    ];

    let Some(host) = headers.get(header::HOST) else {
        // No browser leaves it out.
        return true;
    };
    let Some(host) = host
        .to_str()
        .ok()
        .and_then(|host| host.parse::<axum::http::uri::Authority>().ok())
    else {
        return false;
    };
    let name = host.host().trim_end_matches('.').to_ascii_lowercase();
    let number = name.trim_start_matches('[').trim_end_matches(']');
    number.parse::<std::net::IpAddr>().is_ok()
        || !name.contains('.')
        || ENDINGS.iter().any(|ending| name.ends_with(ending))
}

/// What the address of a page answers with: the glue that connects the browser
/// to the socket, or the form that asks for the password first.
fn document(page: RemotePage, shared: &Shared, headers: &HeaderMap) -> Response {
    if !shared.is_offered(page) {
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            switched_off_page(page),
        )
            .into_response();
    }
    if shared.needs_a_password_here(page, headers) {
        return (
            StatusCode::FORBIDDEN,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            note_page(&t!("presenter.remote.needs_a_password_here"), ""),
        )
            .into_response();
    }
    if !shared.may_open(page, headers) {
        return (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            login_page(page),
        )
            .into_response();
    }

    let glue = dioxus_liveview::interpreter_glue(&format!("{}/ws", page.path()));
    let html = format!(
        r#"<!DOCTYPE html>
<html>
    <head>
        <meta charset="utf-8">
        <script>{WHOLE_PAGE_JS}</script>
        <meta name="viewport" content="width=device-width, initial-scale=1">
        <title>Cantara</title>
        <script>{MAP_POLYFILL}</script>
        <style>{PICO_CSS}</style>
        <style>{MAIN_CSS}</style>
        <style>{PRESENTATION_CSS}</style>
        <style>{CONSOLE_CSS}</style>
        <style>{JUMP_SIDEBAR_CSS}</style>
        <style>{TEAM_CSS}</style>
        <script>{SLIDE_FIT_JS}</script>
    </head>
    <body>
        <div id="main"></div>
        <p id="console-lost" role="alert" hidden>{lost}</p>
    </body>
    <script>{reconnect}</script>
    {glue}
    <script>window.cantaraIsWhole = true;</script>
</html>"#,
        lost = t!("presenter.remote.lost"),
        reconnect = page.reconnect_js(),
    );

    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
}

/// The page that asks for the password, in the language of the program.
fn login_page(page: RemotePage) -> String {
    LOGIN_PAGE
        .replace("{path}", page.path())
        .replace("{password}", &t!("presenter.remote.password"))
        .replace("{open}", &page.open_label())
        .replace("{wrong}", &t!("presenter.remote.wrong_password"))
        .replace("{too_many}", &t!("presenter.remote.too_many_attempts"))
        .replace("{unreachable}", &page.unreachable_label())
}

/// What the address says while the page is switched off. It opens by itself
/// as soon as the page is on again.
fn switched_off_page(page: RemotePage) -> String {
    note_page(
        &page.switched_off_label(),
        &format!("{} cantaraReopen();", page.reconnect_js()),
    )
}

/// A page that says one thing.
fn note_page(text: &str, script: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html>
    <head>
        <meta charset="utf-8">
        <meta name="viewport" content="width=device-width, initial-scale=1">
        <title>Cantara</title>
        <style>{PICO_CSS}</style>
    </head>
    <body>
        <main class="container"><p>{text}</p></main>
        <script>{script}</script>
    </body>
</html>"#
    )
}

#[derive(Deserialize)]
struct Password {
    password: String,
}

/// Takes the password and, if it is the right one, hands out a session.
async fn login(
    page: RemotePage,
    shared: Arc<Shared>,
    from: std::net::IpAddr,
    headers: HeaderMap,
    given: Password,
) -> Response {
    if shared.needs_a_password_here(page, &headers) {
        return locked();
    }
    let (password, session) = {
        let door = shared.door(page).borrow();
        let Some(password) = door.password.clone() else {
            return (StatusCode::NOT_FOUND, "not found").into_response();
        };
        (password, door.session.clone())
    };

    let Some(right) = shared.attempts.check(from, || {
        constant_time_eq(given.password.as_bytes(), password.as_bytes())
    }) else {
        return too_many_attempts();
    };
    if !right {
        // After the comparison rather than before it, so that the delay says
        // nothing about the password either.
        tokio::time::sleep(WRONG_PASSWORD_DELAY).await;
        return (StatusCode::UNAUTHORIZED, "wrong password").into_response();
    }

    let cookie = format!(
        "{}={session}; Path=/; SameSite=Lax; HttpOnly",
        page.cookie()
    );
    match HeaderValue::from_str(&cookie) {
        Ok(cookie) => ([(header::SET_COOKIE, cookie)], "welcome").into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// One browser, one page.
async fn socket(
    page: RemotePage,
    pool: Arc<dioxus_liveview::LiveViewPool>,
    shared: Arc<Shared>,
    upgrade: WebSocketUpgrade,
    headers: HeaderMap,
) -> Response {
    // Before the question below, so that no change can fall between the two.
    let mut door = shared.door(page).subscribe();
    if !opened_by_a_page_of_ours(&headers) || !shared.may_open(page, &headers) {
        return locked();
    }

    upgrade.on_upgrade(move |socket| async move {
        use futures_util::StreamExt;

        // The page hears the end of its socket, and the browser that of the
        // page: it then asks for the password again, or says that the page is
        // switched off.
        let closed = Box::pin(async move {
            let _ = door.changed().await;
        });
        let socket = dioxus_liveview::axum_socket(socket).take_until(closed);

        // Counted for as long as the socket is open, so the panel with the
        // switch in it can say how many consoles are out there.
        let _connected = (page == RemotePage::Console).then(remote_console::Connection::open);

        let _ = pool
            .launch_virtualdom(socket, move || {
                #[cfg(not(feature = "desktop"))]
                crate::logic::console_events::this_thread_draws_a_console();
                dioxus::prelude::VirtualDom::new(page.root())
            })
            .await;
    })
}

/// Whether `path` can only lead to a file inside the program's own folder.
///
/// What answers it takes the path as it comes: it decodes it a second time,
/// ends the program where that is not text, and follows a `..` out of the
/// folder. So nothing gets that far that is more than plain names — no `%`
/// left to decode, no step up, no root, no drive.
fn names_an_asset(path: &str) -> bool {
    path.split('/')
        .all(|part| !matches!(part, "" | "." | "..") && !part.contains(['%', '\\', ':', '\0']))
}

/// A file of the program's own: a stylesheet, a font, the PDF viewer.
async fn asset(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Path(path): Path<String>,
) -> Response {
    if !shared.may_fetch(&headers) {
        return locked();
    }

    if !names_an_asset(&path) {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }

    match dioxus::asset_resolver::native::serve_asset(&format!("/assets/{path}")) {
        Ok(response) => {
            let (parts, body) = response.into_parts();
            (parts.status, parts.headers, body).into_response()
        }
        Err(_) => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

/// A video of the running service.
///
/// The same answer the window gets, from the same function — see
/// [`crate::logic::video::answer_video_request`], where the rules about ranges
/// are written down.
///
/// With one rule of its own in front of it, because this is the one of the two
/// that answers the network: the file has to be a video *of this service*. The
/// window's handler is asked by a page Cantara built, in a process nobody else
/// can talk to; this is asked by a browser somewhere in the building. The
/// extension check inside `answer_video_request` says "this is a video file",
/// which is not the same question as "this is one of ours" — and the
/// difference was every readable video on the machine.
async fn video(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Path(path): Path<String>,
) -> Response {
    if !shared.may_fetch(&headers) {
        return locked();
    }

    let url_path = format!("/{}/{}", crate::logic::video::VIDEO_HANDLER, path);
    let Some(wanted) = crate::logic::video::path_of_video_url(&url_path) else {
        return (StatusCode::BAD_REQUEST, "not a video address").into_response();
    };
    if !shared.may_serve_video(&wanted) {
        // Not "forbidden": what may be asked for is what this service is
        // showing, and a request for anything else is answered the same way
        // whether the file exists or not. There is nothing to learn from it.
        return (StatusCode::NOT_FOUND, "no such video").into_response();
    }

    let range = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    // A presentation may have to be taken apart first, which takes a while.
    let Ok(answer) = tokio::task::spawn_blocking(move || {
        crate::logic::video::open_video_request(&url_path, range.as_deref())
    })
    .await
    else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };

    let mut response = Response::builder().status(answer.status);
    for (name, value) in &answer.headers {
        response = response.header(*name, value);
    }
    let body = match answer.body {
        Some((source, length)) => crate::logic::video::in_pieces(source, length),
        None => axum::body::Body::empty(),
    };
    match response.body(body) {
        Ok(response) => response,
        Err(error) => {
            log::error!("a video could not be answered: {error}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

pub(super) fn locked() -> Response {
    (StatusCode::UNAUTHORIZED, "a password is needed").into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A console with this password, and no page for the team.
    fn shared_with(password: &str) -> Shared {
        let shared = shared_switched_off();
        shared.console.send_replace(Door {
            password: Some(password.to_string()),
            session: "c0nsole-session".to_string(),
        });
        shared
    }

    impl Shared {
        fn may_control(&self, headers: &HeaderMap) -> bool {
            self.may_open(RemotePage::Console, headers)
        }
    }

    /// A console that is switched off is not there for anybody, cookie or no
    /// cookie — the stream may still be being served from the same socket.
    fn shared_switched_off() -> Shared {
        Shared::offering(&Offer::default())
    }

    fn cookies(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        match HeaderValue::from_str(value) {
            Ok(value) => {
                headers.insert(header::COOKIE, value);
            }
            Err(error) => panic!("a cookie header that cannot be built: {error}"),
        }
        headers
    }

    /// An empty password is the operator's decision, and it means what it
    /// says: anyone who can reach the address may drive the presentation.
    #[test]
    fn without_a_password_anyone_who_reaches_it_may_drive() {
        let shared = shared_with("");

        assert!(shared.may_control(&HeaderMap::new()));
        assert!(shared.may_control(&cookies("something=else")));
    }

    /// With one set, nothing is answered until it has been given.
    #[test]
    fn with_a_password_a_session_is_needed() {
        let shared = shared_with("control");

        assert!(!shared.may_control(&HeaderMap::new()));
        assert!(!shared.may_control(&cookies("cantara_console=guessed")));
        assert!(shared.may_control(&cookies("cantara_console=c0nsole-session")));
    }

    /// A browser sends every cookie it has for the address, so the right one
    /// has to be found among the others rather than assumed to be alone.
    #[test]
    fn the_session_is_found_among_other_cookies() {
        let shared = shared_with("control");

        assert!(shared.may_control(&cookies("theme=dark; cantara_console=c0nsole-session; a=b")));
        assert!(!shared.may_control(&cookies("cantara_console_x=c0nsole-session")));
    }

    /// The viewer's stream cookie is a different cookie, and must not open
    /// this.
    #[test]
    fn a_viewer_session_is_not_a_console_session() {
        let shared = shared_with("control");

        assert!(!shared.may_control(&cookies("cantara_stream=c0nsole-session")));
    }

    #[test]
    fn a_console_that_is_switched_off_answers_nobody() {
        let shared = shared_switched_off();

        assert!(!shared.may_control(&HeaderMap::new()));
        assert!(!shared.may_control(&cookies("cantara_console=c0nsole-session")));
    }

    /// Who was let in is only let in for as long as nothing changes.
    #[test]
    fn a_new_password_ends_the_consoles_that_are_open() {
        let shared = shared_with("control");
        let mut open = shared.console.subscribe();
        let set_password = |console: Option<&str>| {
            shared.take_passwords(&Offer {
                console: console.map(str::to_string),
                // Switched at the same time, and nothing to the console.
                team: Some("band".to_string()),
                ..Offer::default()
            })
        };
        let session = cookies("cantara_console=c0nsole-session");

        set_password(Some("control"));
        assert!(!open.has_changed().expect("the door is still there"));
        assert!(shared.may_control(&session));

        set_password(Some("another"));
        assert!(open.has_changed().expect("the door is still there"));
        assert!(!shared.may_control(&session));

        open.mark_unchanged();
        set_password(None);
        assert!(open.has_changed().expect("the door is still there"));
        assert!(!shared.is_offered(RemotePage::Console));
        assert!(shared.is_offered(RemotePage::Team));
    }

    fn headers(of: &[(header::HeaderName, &str)]) -> HeaderMap {
        of.iter()
            .map(|(name, value)| (name.clone(), HeaderValue::from_str(value).unwrap()))
            .collect()
    }

    /// A page from elsewhere can open a socket to here, and is not let in.
    #[test]
    fn a_socket_is_for_pages_of_ours() {
        let opened = |origin: &str, host: &str| {
            opened_by_a_page_of_ours(&headers(&[(header::ORIGIN, origin), (header::HOST, host)]))
        };
        assert!(opened("http://192.168.1.5:8420", "192.168.1.5:8420"));
        assert!(opened("http://Laptop.local:8420", "laptop.local:8420"));
        assert!(!opened("https://evil.example", "192.168.1.5:8420"));
        assert!(!opened("http://192.168.1.5:80", "192.168.1.5:8420"));
        assert!(!opened("null", "192.168.1.5:8420"));
        assert!(opened_by_a_page_of_ours(&HeaderMap::new()));
    }

    /// The same over the network, where a browser would try it.
    #[test]
    fn a_page_from_elsewhere_gets_no_socket() {
        use std::io::{Read, Write};

        let server = StreamServer::start_with(0, None, router(Arc::new(shared_with(""))))
            .expect("a server on a free port");
        let host = format!("127.0.0.1:{}", server.port());
        let answer_to = |origin: &str| {
            let mut socket = TcpStream::connect(&host).expect("connects");
            write!(
                socket,
                "GET /console/ws HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\n\
                 Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
                 Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
            )
            .expect("asks");
            let mut start = [0u8; 12];
            socket.read_exact(&mut start).expect("answers");
            String::from_utf8_lossy(&start).into_owned()
        };
        assert_eq!(answer_to("https://evil.example"), "HTTP/1.1 401");
        assert_eq!(answer_to(&format!("http://{host}")), "HTTP/1.1 101");
    }

    /// Without a password, a name somebody else owns does not lead in here.
    #[test]
    fn without_a_password_only_an_address_of_this_network_opens_the_console() {
        let open = shared_with("");
        for host in [
            "192.168.1.5:8420",
            "localhost:8420",
            "[::1]:8420",
            "laptop",
            "laptop.local:8420",
            "Laptop.fritz.box",
        ] {
            assert!(
                open.may_control(&headers(&[(header::HOST, host)])),
                "{host}"
            );
        }
        for host in ["evil.example:8420", "192.168.1.5.evil.example", "x.box", ""] {
            let asked = headers(&[(header::HOST, host)]);
            assert!(!open.may_control(&asked), "{host}");
            assert!(!open.may_fetch(&asked), "{host}");
            assert!(open.needs_a_password_here(RemotePage::Console, &asked));
        }

        // With one, the name does not matter.
        let asked = headers(&[
            (header::HOST, "console.gemeinde.example"),
            (header::COOKIE, "cantara_console=c0nsole-session"),
        ]);
        assert!(shared_with("control").may_control(&asked));
    }

    /// Whoever may read along must not be able to drive the presentation with
    /// the same session, and what both are made of is served to either.
    #[test]
    fn the_page_for_the_team_does_not_open_the_console() {
        let shared = shared_with("control");
        shared.team.send_replace(Door {
            password: Some("band".to_string()),
            session: "team-session".to_string(),
        });

        let team = cookies("cantara_team=team-session");
        assert!(shared.may_open(RemotePage::Team, &team));
        assert!(shared.may_fetch(&team));
        assert!(!shared.may_open(RemotePage::Console, &team));
        assert!(!shared.may_open(
            RemotePage::Console,
            &cookies("cantara_console=team-session")
        ));

        let console = cookies("cantara_console=c0nsole-session");
        assert!(!shared.may_open(RemotePage::Team, &console));
        assert!(shared.may_fetch(&console));
        assert!(!shared.may_fetch(&HeaderMap::new()));
    }

    #[test]
    fn the_login_page_has_all_of_its_words() {
        for page in RemotePage::ALL {
            let html = login_page(page);
            for place in [
                "{path}",
                "{password}",
                "{open}",
                "{wrong}",
                "{too_many}",
                "{unreachable}",
            ] {
                assert!(LOGIN_PAGE.contains(place), "{place} is not in the page");
                assert!(!html.contains(place), "{place} was left in the page");
            }
            assert!(html.contains(&format!("fetch(\"{}/login\"", page.path())));
            assert!(
                page.reconnect_js()
                    .contains(&format!("fetch(\"{}\"", page.path()))
            );
        }
    }

    #[test]
    fn passwords_are_compared_without_leaking_them() {
        assert!(constant_time_eq(b"open sesame", b"open sesame"));
        assert!(!constant_time_eq(b"open sesame", b"open sesamf"));
        assert!(!constant_time_eq(b"open", b"open sesame"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn two_sessions_are_never_the_same() {
        assert_ne!(Door::with(None).session, Door::with(None).session);
    }

    /// A running order with one video in it, for the two tests below.
    fn presentation_with(video: &str) -> RunningPresentation {
        use cantara_songlib::slides::Slide;

        let chapter = crate::logic::states::SlideChapter::new(
            vec![Slide::new_video_slide(video.to_string(), true, true)],
            crate::logic::sourcefiles::SourceFile {
                name: "Der Film".to_string(),
                path: std::path::PathBuf::from("testfiles/Test.song"),
                file_type: crate::logic::sourcefiles::SourceFileType::Song,
                md5_hash: None,
                relative_path: None,
            },
            None,
            None,
        );
        RunningPresentation::new(vec![chapter])
    }

    /// What may be read is what the service is showing.
    ///
    /// The route is reachable from anywhere on the hall's network, and where
    /// the operator left the password empty it is reachable by anyone there.
    /// A path in a request is not a path Cantara chose, and the extension
    /// check inside `answer_video_request` only asks whether a name looks like
    /// a video — so before this, `/cantara-video/` and a guessed name read any
    /// video file the user running Cantara could read.
    #[test]
    fn only_the_videos_of_this_service_may_be_read() {
        let shared = shared_with("");
        shared.set_videos(video_paths(Some(&presentation_with(
            "/home/operator/Videos/Der Film.mp4",
        ))));

        assert!(shared.may_serve_video("/home/operator/Videos/Der Film.mp4"));
        assert!(
            !shared.may_serve_video("/home/operator/Videos/Private.mp4"),
            "a video on the machine is not a video of this service"
        );
        assert!(
            !shared.may_serve_video("/home/operator/Videos/../Videos/Der Film.mp4"),
            "the list holds the paths the running order holds, and nothing else"
        );
    }

    /// The console draws a presentation from its file, the way it plays a
    /// video.
    #[test]
    fn the_presentations_of_this_service_may_be_read() {
        let shared = shared_with("");
        let running = crate::logic::fixtures::presentation_service();
        shared.set_videos(video_paths(Some(&running)));

        assert!(shared.may_serve_video(&crate::logic::fixtures::presentation_path()));
        assert!(!shared.may_serve_video("/home/operator/Private.pptx"));
    }

    /// Between services there is nothing to serve, and asking is not how a
    /// browser finds that out.
    #[test]
    fn nothing_is_served_when_nothing_is_running() {
        let shared = shared_with("");
        shared.set_videos(video_paths(Some(&presentation_with("clip.mp4"))));
        assert!(shared.may_serve_video("clip.mp4"));

        // The presentation ended: the console stays open and says so, and the
        // videos of the service that has finished go with it.
        shared.set_videos(video_paths(None));
        assert!(!shared.may_serve_video("clip.mp4"));
    }

    /// The folder of the program's own files is all there is to be had.
    #[test]
    fn an_asset_is_a_file_of_the_programs_own() {
        for asset in [
            "main.css",
            "fonts/Noto Sans.ttf",
            "pdfjs/build/pdf.mjs",
            "a..b.js",
        ] {
            assert!(names_an_asset(asset), "{asset}");
        }
        for other in [
            "",
            "../Cargo.toml",
            "fonts/../../secret",
            "/etc/passwd",
            "fonts//etc/passwd",
            "./main.css",
            "..\\..\\secret",
            "C:/secret",
            "%2e%2e/secret",
            "%FF",
        ] {
            assert!(!names_an_asset(other), "{other}");
        }
    }

    /// The router builds at all.
    ///
    /// `Router::route` panics when two handlers claim one path, and on a path
    /// pattern it cannot parse. Both happen in the server thread at the moment
    /// a service starts, and the helper then goes on reporting itself as up
    /// while answering nothing. Nothing else in these tests builds the router,
    /// so without this the paths could be broken and every test would pass.
    #[test]
    fn the_router_builds() {
        let _ = router(Arc::new(shared_switched_off()));
    }

    /// The paths are composed from [`crate::logic::settings::CONSOLE_PATH`]
    /// and [`crate::logic::settings::ASSETS_PREFIX`] rather than written out,
    /// so that the view-path validation and this router cannot disagree about
    /// what is taken. This is what pins the composition: a browser that has
    /// been told the console is at `/console` has to find it there, and the
    /// remote console's own glue names these paths too.
    #[test]
    fn the_paths_are_composed_into_the_addresses_browsers_are_given() {
        use crate::logic::settings::{ASSETS_PREFIX, CONSOLE_PATH};

        assert_eq!(CONSOLE_PATH, "/console");
        assert_eq!(format!("{CONSOLE_PATH}/login"), "/console/login");
        assert_eq!(format!("{CONSOLE_PATH}/ws"), "/console/ws");
        assert_eq!(format!("{ASSETS_PREFIX}/{{*path}}"), "/assets/{*path}");
    }

    /// Every path this router claims has to be one a view cannot be given.
    ///
    /// The two lists are the same constants, which is the point — this is the
    /// test that says so, and that would fail if somebody added a route here
    /// without adding it to what the settings refuse.
    #[test]
    fn the_paths_the_router_claims_are_refused_to_views() {
        use crate::logic::settings::{PathProblem, check_network_path};

        for claimed in [
            crate::logic::settings::CONSOLE_PATH,
            crate::logic::settings::TEAM_PATH,
            crate::logic::settings::ASSETS_PREFIX,
            crate::logic::remote::LOCAL_PREFIX,
            &format!("/{}", crate::logic::video::VIDEO_HANDLER),
        ] {
            assert_eq!(
                check_network_path(claimed),
                Err(PathProblem::Reserved),
                "{claimed} is served here but could be given to a view"
            );
        }
    }
}
