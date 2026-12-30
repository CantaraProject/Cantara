//! Following a presentation that runs somewhere else, and controlling it.
//!
//! The connection has a thread with a runtime of its own, like the one a
//! presentation is shared through ([`crate::logic::server::session`]). It holds
//! the presentation as the other side has it, fetches the files its slides
//! show, and hands the window a presentation that is all on this computer.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

use cantara_api::{
    SessionAccess, SessionClientMessage, SessionServerMessage, apply_patch, media_paths,
};
use futures_channel::mpsc::UnboundedSender as Events;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error as SocketError, Message};

use super::files::{Names, known_version, remember_version};
use super::{Kind, LOCAL_PREFIX, Offer, Place, changes_between};
use crate::logic::server::session::{file_of, files_named_by};
use crate::logic::server::{Client, client_for};
use crate::logic::sourcefiles::SourceFileType;
use crate::logic::states::{Division, RunningPresentation, SlideChapter};

/// How long to wait before the next try, by how many have failed.
const PAUSES: [u64; 5] = [1, 2, 4, 8, 15];

/// How often the other side is asked whether it is still there. A laptop that
/// was closed says nothing when it goes.
const PULSE: Duration = Duration::from_secs(20);
const SILENCE: Duration = Duration::from_secs(65);

/// How long until a file the other side did not have is asked for again. The
/// program that shares hands them to a server one after the other.
const ASK_AGAIN: Duration = Duration::from_secs(2);

/// How many files are fetched at a time.
const AT_ONCE: usize = 4;

/// What a window is told.
#[derive(Clone, PartialEq)]
pub enum News {
    /// The presentation as it is now, or that there is none at the moment.
    Presentation(Option<Box<RunningPresentation>>),
    /// Files have arrived after slides that show them may have been drawn.
    Arrived {
        /// Whether what is on screen is among those slides.
        on_screen: bool,
    },
    Status(Status),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Connected,
    /// The connection broke, and is being made again.
    Interrupted,
    // From here on nothing more comes. Trying again is a new connection.
    /// It is over, or not shared any more.
    Ended,
    Password,
    Login,
    /// What the page shows is not for this user.
    NotAllowed,
    /// It comes from a Cantara whose presentations this one cannot read.
    Unreadable,
}

impl Status {
    pub fn is_final(self) -> bool {
        !matches!(
            self,
            Status::Connecting | Status::Connected | Status::Interrupted
        )
    }
}

/// A connection, which lasts as long as this is kept.
pub struct Connection {
    changed: UnboundedSender<Change>,
}

/// How a window had the presentation, and how it has it now. Both, because
/// something newer may be on its way to the window: compared with that, the
/// window would seem to have undone it.
struct Change {
    before: Box<RunningPresentation>,
    now: Box<RunningPresentation>,
}

impl Connection {
    /// Follows what `offer` offers.
    pub fn open(offer: Offer, events: Events<News>) -> Self {
        let (changed, changes) = unbounded_channel();
        let started = std::thread::Builder::new()
            .name("cantara-remote".to_string())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                match runtime {
                    Ok(runtime) => runtime.block_on(follow(offer, events, changes)),
                    Err(error) => log::error!("no connection without a runtime: {error}"),
                }
            });
        if let Err(error) = started {
            log::error!("no connection without a thread: {error}");
        }
        Connection { changed }
    }

    /// Tells the other side what was changed here. Only where the offer is a
    /// console.
    pub fn changed(&self, before: RunningPresentation, now: RunningPresentation) {
        let _ = self.changed.send(Change {
            before: Box::new(before),
            now: Box::new(now),
        });
    }
}

/// The sessions given out for passwords, by the address of the page. For as
/// long as the program runs, so that a window opened again does not ask again.
static SESSIONS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn cookie_for(page: &str) -> Option<String> {
    SESSIONS.lock().ok()?.as_ref()?.get(page).cloned()
}

/// What became of a password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Welcome,
    Wrong,
    TooMany,
    Unreachable,
}

/// The page a session is given out for. The views have one between them.
fn session_page(base: &str, path: &str, kind: Kind) -> String {
    match kind {
        Kind::Presentation(_) => base.to_string(),
        Kind::Console | Kind::Team => format!("{base}{path}"),
    }
}

/// Gives the password of a page in the local network.
pub async fn log_in(offer: &Offer, password: &str) -> Answer {
    let Place::Local { base, path } = &offer.place else {
        return Answer::Wrong;
    };
    let page = session_page(base, path, offer.kind);
    let Ok(client) = crate::logic::settings::http_client_builder().build() else {
        return Answer::Unreachable;
    };
    let asked = client
        .post(format!("{page}/login"))
        .json(&serde_json::json!({ "password": password }))
        .timeout(Duration::from_secs(10))
        .send()
        .await;
    let Ok(answer) = asked else {
        return Answer::Unreachable;
    };
    match answer.status().as_u16() {
        200..300 => {}
        429 => return Answer::TooMany,
        401 | 403 => return Answer::Wrong,
        _ => return Answer::Unreachable,
    }
    let cookie = answer
        .headers()
        .get(reqwest::header::SET_COOKIE)
        .and_then(|cookie| cookie.to_str().ok())
        .and_then(|cookie| cookie.split(';').next())
        .map(str::to_string);
    if let (Some(cookie), Ok(mut sessions)) = (cookie, SESSIONS.lock()) {
        sessions.get_or_insert_default().insert(page, cookie);
    }
    Answer::Welcome
}

// ── Asking the other side ────────────────────────────────────────────────────

/// How the two kinds of place are asked for the same things.
#[derive(Clone)]
struct Door {
    http: reqwest::Client,
    socket: String,
    /// Everything up to the name of the file.
    media: Media,
    header: Option<(&'static str, String)>,
}

#[derive(Clone)]
enum Media {
    Server {
        client: Client,
        session: uuid::Uuid,
        token: String,
    },
    Local {
        address: reqwest::Url,
    },
}

impl Door {
    fn of(offer: &Offer) -> Option<Self> {
        let http = crate::logic::settings::http_client_builder().build().ok()?;
        Some(match &offer.place {
            Place::Server {
                base,
                token,
                session,
                instance,
            } => {
                let client = instance
                    .and_then(client_for)
                    .unwrap_or_else(|| Client::new(base, None));
                Door {
                    http,
                    socket: client.socket_url(*session, Some(token)),
                    header: client
                        .token()
                        .map(|token| ("Authorization", format!("Bearer {token}"))),
                    media: Media::Server {
                        client,
                        session: *session,
                        token: token.clone(),
                    },
                }
            }
            Place::Local { base, path } => {
                let address = |what: &str| {
                    let mut url =
                        reqwest::Url::parse(&format!("{base}{LOCAL_PREFIX}/{what}")).ok()?;
                    url.query_pairs_mut().append_pair("page", path);
                    Some(url)
                };
                Door {
                    http,
                    socket: address("session")?.as_str().replacen("http", "ws", 1),
                    header: cookie_for(&session_page(base, path, offer.kind))
                        .map(|cookie| ("Cookie", cookie)),
                    media: Media::Local {
                        address: address("media")?,
                    },
                }
            }
        })
    }

    fn request(&self) -> Option<tokio_tungstenite::tungstenite::handshake::client::Request> {
        let mut request = self.socket.as_str().into_client_request().ok()?;
        if let Some((name, value)) = &self.header {
            request.headers_mut().insert(*name, value.parse().ok()?);
        }
        Some(request)
    }

    /// Fetches a file, unless the version that is here is still the one.
    async fn fetch(self, theirs: String, here: std::path::PathBuf) -> Fetched {
        let url = match &self.media {
            Media::Server {
                client,
                session,
                token,
            } => client.session_media_url(*session, &theirs, Some(token)),
            Media::Local { address } => {
                let mut url = address.clone();
                url.query_pairs_mut().append_pair("path", &theirs);
                url.into()
            }
        };
        let mut request = self.http.get(url);
        if let Some((name, value)) = &self.header {
            request = request.header(*name, value);
        }
        if let Some(version) = known_version(&here) {
            request = request.header(reqwest::header::IF_NONE_MATCH, version);
        }
        let outcome = match request.send().await {
            Ok(answer) if answer.status() == reqwest::StatusCode::NOT_MODIFIED => {
                Outcome::Unchanged
            }
            Ok(answer) if answer.status().is_success() => keep(answer, &here).await,
            _ => Outcome::Missing,
        };
        Fetched { theirs, outcome }
    }
}

struct Fetched {
    theirs: String,
    outcome: Outcome,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    New,
    Unchanged,
    Missing,
}

/// Puts an answer where the file belongs, once all of it is there.
async fn keep(answer: reqwest::Response, here: &std::path::Path) -> Outcome {
    let version = answer
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|version| version.to_str().ok())
        .map(str::to_string);
    // Two windows may show the same presentation.
    let arriving = here.with_extension(format!("{}.part", uuid::Uuid::new_v4().simple()));
    let kept = match crate::logic::disk_cache::save_response(answer, &arriving, None).await {
        Ok(_) => std::fs::rename(&arriving, here).map_err(|error| error.to_string()),
        Err(error) => Err(error),
    };
    if let Err(error) = kept {
        log::warn!("a file of the presentation did not arrive: {error}");
        let _ = std::fs::remove_file(&arriving);
        return Outcome::Missing;
    }
    remember_version(here, version.as_deref());
    Outcome::New
}

// ── Following ────────────────────────────────────────────────────────────────

/// How a connection came to its end.
enum End {
    /// To be tried again.
    Broken,
    Final(Status),
    /// The window is gone.
    Left,
}

async fn follow(offer: Offer, events: Events<News>, mut changes: UnboundedReceiver<Change>) {
    let tell = |event| events.unbounded_send(event).is_ok();
    let Some(names) = Names::of(&offer.browser_address()) else {
        tell(News::Status(Status::Unreadable));
        return;
    };
    let mut copy = Copy::of(
        offer.kind,
        matches!(offer.place, Place::Local { .. }),
        names,
    );
    let mut failed = 0;
    loop {
        // Asked anew each time: the login may be another one by now.
        let Some(door) = Door::of(&offer) else {
            tell(News::Status(Status::Ended));
            return;
        };
        let connected = match door.request() {
            Some(request) => {
                tokio::select! {
                    connected = tokio_tungstenite::connect_async(request) => connected,
                    left = until_left(&mut changes) => return left,
                    () = tokio::time::sleep(Duration::from_secs(15)) => {
                        Err(SocketError::ConnectionClosed)
                    }
                }
            }
            None => return,
        };
        let end = match connected {
            Ok((socket, _)) => {
                failed = 0;
                if !tell(News::Status(Status::Connected)) {
                    return;
                }
                copy.connected();
                while_connected(&mut copy, &door, socket, &events, &mut changes).await
            }
            Err(SocketError::Http(answer)) => match answer.status().as_u16() {
                401 | 403 => End::Final(match offer.place {
                    Place::Local { .. } => Status::Password,
                    Place::Server { .. } if door.header.is_none() => Status::Login,
                    Place::Server { .. } => Status::NotAllowed,
                }),
                404 | 410 => End::Final(Status::Ended),
                _ => End::Broken,
            },
            Err(_) => End::Broken,
        };
        match end {
            End::Left => return,
            End::Final(status) => {
                tell(News::Status(status));
                return;
            }
            End::Broken => {}
        }
        if !tell(News::Status(Status::Interrupted)) {
            return;
        }
        let pause = PAUSES[failed.min(PAUSES.len() - 1)];
        failed += 1;
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(pause)) => {}
            left = until_left(&mut changes) => return left,
        }
    }
}

/// Waits until the window is gone. What is changed in the meantime cannot be
/// told to anybody.
async fn until_left(changes: &mut UnboundedReceiver<Change>) {
    while changes.recv().await.is_some() {}
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn while_connected(
    copy: &mut Copy,
    door: &Door,
    socket: Socket,
    events: &Events<News>,
    changes: &mut UnboundedReceiver<Change>,
) -> End {
    let tell = |event| events.unbounded_send(event).is_ok();
    let (mut write, mut read) = socket.split();
    let mut fetching: JoinSet<Fetched> = JoinSet::new();
    let mut pulse = tokio::time::interval(PULSE);
    let mut again = tokio::time::interval(ASK_AGAIN);
    let mut heard = Instant::now();
    loop {
        while fetching.len() < AT_ONCE
            && let Some((theirs, here)) = copy.next_file()
        {
            fetching.spawn(door.clone().fetch(theirs, here));
        }
        tokio::select! {
            incoming = read.next() => {
                heard = Instant::now();
                let text = match incoming {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return End::Broken,
                    Some(Ok(_)) => continue,
                };
                let Ok(message) = serde_json::from_str(text.as_str()) else {
                    continue;
                };
                let heard = copy.they_say(message);
                if let Some(answer) = heard.answer
                    && !send(&mut write, &answer).await
                {
                    return End::Broken;
                }
                if let Some(event) = heard.event
                    && !tell(event)
                {
                    return End::Left;
                }
                if let Some(status) = heard.end {
                    return End::Final(status);
                }
            }
            change = changes.recv() => {
                let Some(change) = change else {
                    let _ = write.send(Message::Close(None)).await;
                    return End::Left;
                };
                if let Some(message) = copy.we_say(change)
                    && !send(&mut write, &message).await
                {
                    return End::Broken;
                }
            }
            Some(fetched) = fetching.join_next() => {
                if let Ok(fetched) = fetched
                    && let Some(event) = copy.fetched(&fetched, fetching.is_empty())
                    && !tell(event)
                {
                    return End::Left;
                }
            }
            _ = again.tick() => copy.ask_again(),
            _ = pulse.tick() => {
                if heard.elapsed() > SILENCE
                    || write.send(Message::Ping(Default::default())).await.is_err()
                {
                    return End::Broken;
                }
            }
        }
    }
}

async fn send(write: &mut (impl SinkExt<Message> + Unpin), message: &SessionClientMessage) -> bool {
    match serde_json::to_string(message) {
        Ok(text) => write.send(Message::Text(text.into())).await.is_ok(),
        Err(_) => true,
    }
}

/// What follows from a message.
#[derive(Default)]
struct Heard {
    answer: Option<SessionClientMessage>,
    event: Option<News>,
    end: Option<Status>,
}

/// The presentation of the other side, as it is known here.
struct Copy {
    kind: Kind,
    /// Whether what arrives is already what the view shows.
    is_seen_there: bool,
    names: Names,
    access: SessionAccess,
    /// As the other side has it, with its names. Nothing while nothing runs.
    theirs: Option<Map<String, Value>>,
    /// The chapters of `theirs`, read. They hardly ever change, and reading
    /// them is most of the work.
    chapters: Option<Vec<SlideChapter>>,
    /// What the window has.
    shown: Option<RunningPresentation>,
    /// Changes sent that have not come back yet. Until they have, what comes
    /// is older than what is on screen.
    in_flight: usize,
    /// The files the presentation shows, in the order they are fetched.
    wanted: Vec<String>,
    /// Those that are here, or on their way.
    settled: HashSet<String>,
    /// Those the other side did not have yet.
    missing: Vec<String>,
    /// Whether a file has come that no window has been told of.
    untold: bool,
}

impl Copy {
    fn of(kind: Kind, is_seen_there: bool, names: Names) -> Self {
        Copy {
            kind,
            is_seen_there,
            names,
            access: SessionAccess::Watch,
            theirs: None,
            chapters: None,
            shown: None,
            in_flight: 0,
            wanted: Vec::new(),
            settled: HashSet::new(),
            missing: Vec::new(),
            untold: false,
        }
    }

    /// Everything comes anew, and what was on its way does not.
    fn connected(&mut self) {
        self.in_flight = 0;
        self.settled.clear();
        self.missing.clear();
    }

    fn controls(&self) -> bool {
        self.kind == Kind::Console && self.access == SessionAccess::Control
    }

    fn they_say(&mut self, message: SessionServerMessage) -> Heard {
        match message {
            SessionServerMessage::Snapshot { state, access, .. } => {
                self.access = access;
                let allowed = match self.kind {
                    Kind::Console => access == SessionAccess::Control,
                    Kind::Team | Kind::Presentation(_) => true,
                };
                if !allowed {
                    return Heard {
                        end: Some(Status::NotAllowed),
                        ..Heard::default()
                    };
                }
                self.theirs = match state {
                    Some(Value::Object(fields)) => Some(fields),
                    _ => None,
                };
                self.chapters = None;
            }
            SessionServerMessage::Patch { changes, .. } => {
                if changes.contains_key("presentation") {
                    self.chapters = None;
                }
                let mut state = Value::Object(self.theirs.take().unwrap_or_default());
                apply_patch(&mut state, &changes);
                if let Value::Object(fields) = state {
                    self.theirs = Some(fields);
                }
            }
            SessionServerMessage::Viewers { .. } => return Heard::default(),
            SessionServerMessage::Ended => {
                return Heard {
                    end: Some(Status::Ended),
                    ..Heard::default()
                };
            }
            // Something sent from here was not taken. What counts is how it
            // is over there.
            SessionServerMessage::Error { message } => {
                log::warn!("the presentation was not changed: {message}");
                self.in_flight = 1;
                return Heard {
                    answer: Some(SessionClientMessage::Resync),
                    ..Heard::default()
                };
            }
        }
        if self.in_flight > 0 {
            self.in_flight -= 1;
            if self.in_flight > 0 {
                return Heard::default();
            }
        }
        self.show()
    }

    /// What the window has to be told, now that nothing is on its way.
    fn show(&mut self) -> Heard {
        let Some(theirs) = &self.theirs else {
            self.shown = None;
            return Heard {
                event: Some(News::Presentation(None)),
                ..Heard::default()
            };
        };
        if self.chapters.is_none() {
            let mut chapters = theirs.get("presentation").cloned().unwrap_or_default();
            self.wanted = files_to_fetch(&chapters);
            self.names.translate(&mut chapters);
            match serde_json::from_value(chapters) {
                Ok(chapters) => self.chapters = Some(chapters),
                Err(error) => return unreadable(&error),
            }
        }
        let mut rest = Map::new();
        for (name, value) in theirs {
            let value = match name.as_str() {
                "presentation" => Value::Array(Vec::new()),
                _ => value.clone(),
            };
            rest.insert(name.clone(), value);
        }
        let mut rest = Value::Object(rest);
        self.names.translate(&mut rest);
        let mut presentation: RunningPresentation = match serde_json::from_value(rest) {
            Ok(presentation) => presentation,
            Err(error) => return unreadable(&error),
        };
        presentation.presentation = self.chapters.clone().unwrap_or_default();
        if !self.is_seen_there
            && let Kind::Presentation(view) = self.kind
        {
            let division = view.map_or(Division::Projection, Division::View);
            presentation = presentation.seen_in(division);
        }
        if self.shown.as_ref() == Some(&presentation) {
            return Heard::default();
        }
        self.shown = Some(presentation.clone());
        Heard {
            event: Some(News::Presentation(Some(Box::new(presentation)))),
            ..Heard::default()
        }
    }

    /// What to send because of what was changed in the window.
    fn we_say(&mut self, change: Change) -> Option<SessionClientMessage> {
        if !self.controls() {
            return None;
        }
        self.theirs.as_ref()?;
        let mut changes = Value::Object(changes_between(&change.before, &change.now));
        self.names.translate_back(&mut changes);
        // If the window was sent something else in the meantime, it has to be
        // sent the outcome whatever that is.
        self.shown = (self.shown.as_ref() == Some(&*change.before)).then_some(*change.now);
        let Value::Object(changes) = changes else {
            return None;
        };
        if changes.is_empty() {
            return None;
        }
        self.in_flight += 1;
        Some(SessionClientMessage::Patch { changes })
    }

    /// The next file to fetch, and where to.
    fn next_file(&mut self) -> Option<(String, std::path::PathBuf)> {
        let theirs = self
            .wanted
            .iter()
            .find(|file| !self.settled.contains(*file))?
            .clone();
        self.settled.insert(theirs.clone());
        let here = self.names.here(&theirs);
        Some((theirs, here))
    }

    /// Takes in what became of a file. `is_last` when no other is on its way.
    fn fetched(&mut self, fetched: &Fetched, is_last: bool) -> Option<News> {
        match fetched.outcome {
            // The window drew it with the file that was here already.
            Outcome::Unchanged => {}
            Outcome::Missing => self.missing.push(fetched.theirs.clone()),
            Outcome::New if self.is_on_screen(&fetched.theirs) => {
                self.untold = false;
                return Some(News::Arrived { on_screen: true });
            }
            Outcome::New => self.untold = true,
        }
        let all_here = is_last && self.wanted.iter().all(|file| self.settled.contains(file));
        (all_here && std::mem::take(&mut self.untold)).then_some(News::Arrived { on_screen: false })
    }

    /// Whether the chapter that is up shows the file.
    fn is_on_screen(&self, theirs: &str) -> bool {
        let chapter = self
            .shown
            .as_ref()
            .and_then(|shown| shown.position.as_ref())
            .map(|position| position.chapter());
        let chapter = chapter.and_then(|chapter| {
            self.theirs
                .as_ref()?
                .get("presentation")?
                .as_array()?
                .get(chapter)
        });
        chapter.is_some_and(|chapter| {
            let mut files = HashSet::new();
            files_named_by(chapter, &mut files);
            files.contains(theirs)
        })
    }

    fn ask_again(&mut self) {
        for file in self.missing.drain(..) {
            self.settled.remove(&file);
        }
    }
}

fn unreadable(error: &serde_json::Error) -> Heard {
    log::error!("the presentation cannot be read: {error}");
    Heard {
        end: Some(Status::Unreadable),
        ..Heard::default()
    }
}

/// The files the slides show: in the order of the slides, but films last, as
/// one of them may take longer than everything else.
fn files_to_fetch(chapters: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut files: Vec<String> = media_paths(chapters)
        .iter()
        .map(|path| file_of(path).to_string())
        .filter(|file| SourceFileType::of(file).is_some() && seen.insert(file.clone()))
        .collect();
    files.sort_by_key(|file| cantara_api::is_video(file));
    files
}
