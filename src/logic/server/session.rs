//! Sharing the running presentation through a server.
//!
//! The LAN stream and the remote console stay as they are; this is the other
//! road, for watching and controlling from anywhere the server can be reached.
//! The program presenting opens a session on a server and keeps it told what
//! the presentation is (`cantara_api::SessionClientMessage`): the whole of it
//! once, then only the top-level fields of `RunningPresentation` that changed —
//! a slide change is a `position`, not the service again. Whoever controls the
//! session through a control link changes it the same way, and what they did
//! comes back here and is put into the running presentation.
//!
//! Like the remote console, it is driven from a loop that polls every fifty
//! milliseconds ([`crate::app_hooks::use_server_session`]): [`publish`] after a change here, [`drain`] for a
//! change made elsewhere. The connection itself runs beside it — a thread with
//! a runtime of its own on the desktop and on a phone, the browser's `WebSocket` in the web
//! build.

use std::sync::Mutex;

use cantara_api::{
    SessionClientMessage, SessionInfo, SessionServerMessage, apply_patch, diff_top_level,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Client, ClientError, client_for};
use crate::logic::sourcefiles::SourceFileType;
use crate::logic::states::RunningPresentation;
use crate::logic::timer::Timestamp;
use crate::logic::video::{self, LastTold};

/// What the settings and the presentation options show about a share.
#[derive(Clone, Debug, PartialEq)]
pub struct Sharing {
    pub instance: Uuid,
    pub tenant: Uuid,
    pub session: SessionInfo,
    pub connected: bool,
    pub viewers: usize,
    pub error: Option<String>,
    /// The files the others do not get to see, because the server takes none
    /// of that size.
    pub left_out: Vec<String>,
}

struct Shared {
    status: Sharing,
    /// What this program last told the server the presentation is.
    published: Option<Value>,
    /// The presentation `published` was made from. The poll loop asks twenty
    /// times a second whether anything changed, and comparing two
    /// presentations is far cheaper than turning one into JSON to compare that.
    seen: Option<RunningPresentation>,
    /// When the others last heard where the video on the slide is.
    video_told: LastTold,
    /// The pictures, documents and videos `published` names.
    media: Vec<String>,
    /// Every file this program itself has put on a slide or behind one since
    /// the share began. What a controller names beyond these is not on offer —
    /// see [`leave_out_files_not_ours`].
    ours: std::collections::HashSet<String>,
    /// What the server says it is, as of the last message from it.
    remote: Option<Value>,
    /// Messages sent and not yet reflected back. While any are on their way,
    /// what comes back is this program's own change and not adopted.
    in_flight: usize,
    /// Whether `remote` has news this program has not taken up.
    remote_changed: bool,
    /// The pictures and documents handed to the server already, and those on
    /// their way.
    uploaded: std::collections::HashSet<String>,
    uploading: std::collections::HashSet<String>,
    outgoing: Outgoing,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

/// The current share, if there is one.
pub fn status() -> Option<Sharing> {
    SHARED
        .lock()
        .ok()?
        .as_ref()
        .map(|shared| shared.status.clone())
}

/// The address at which one view of a shared presentation is watched, made
/// from the link the server gave out for watching it.
///
/// The view is named by its id, because that is what the presentation keeps
/// its slides and designs under. A web page older than this ignores it and
/// shows what the projection shows.
pub fn watch_address(link: &str, view: Uuid) -> String {
    format!("{link}?view={view}")
}

/// What stands in place of the id of a view for the team view.
pub const TEAM_VIEW: &str = "team";

/// The address of the team view of a shared presentation.
pub fn team_address(link: &str) -> String {
    format!("{link}?view={TEAM_VIEW}")
}

fn handle(message: SessionServerMessage) {
    let Ok(mut guard) = SHARED.lock() else { return };
    let Some(shared) = guard.as_mut() else { return };
    match message {
        SessionServerMessage::Snapshot { state, .. } => {
            shared.status.connected = true;
            shared.remote = state;
            settle(shared);
        }
        SessionServerMessage::Patch { changes, .. } => {
            let mut state = shared.remote.take().unwrap_or(Value::Null);
            apply_patch(&mut state, &changes);
            shared.remote = Some(state);
            settle(shared);
        }
        SessionServerMessage::Viewers { count } => {
            // The server tells somebody who comes what it was last told, and
            // a video has gone on since.
            if count > shared.status.viewers {
                shared.video_told.forget();
            }
            shared.status.viewers = count;
        }
        SessionServerMessage::Ended => {
            shared.status.connected = false;
            shared.status.error = Some("ended".to_string());
        }
        SessionServerMessage::Error { message } => {
            shared.in_flight = shared.in_flight.saturating_sub(1);
            shared.status.error = Some(message);
        }
    }
}

/// After a message from the server: was it ours coming back, or news?
fn settle(shared: &mut Shared) {
    if shared.in_flight > 0 {
        shared.in_flight -= 1;
        return;
    }
    if shared.remote.is_some() && shared.remote != shared.published {
        shared.remote_changed = true;
    }
}

fn disconnected(error: Option<String>) {
    if let Ok(mut guard) = SHARED.lock()
        && let Some(shared) = guard.as_mut()
    {
        shared.status.connected = false;
        shared.status.error = error;
        shared.in_flight = 0;
    }
}

/// Starts sharing into `session`, which the caller has created on the server.
pub fn start(instance: Uuid, tenant: Uuid, session: SessionInfo) -> Result<(), String> {
    let client = client_for(instance).ok_or("the server is not known")?;
    stop(false);
    let outgoing = connect(&client, session.uuid)?;
    if let Ok(mut guard) = SHARED.lock() {
        *guard = Some(Shared {
            status: Sharing {
                instance,
                tenant,
                session,
                connected: false,
                viewers: 0,
                error: None,
                left_out: Vec::new(),
            },
            published: None,
            seen: None,
            video_told: LastTold::default(),
            media: Vec::new(),
            ours: Default::default(),
            remote: None,
            in_flight: 0,
            remote_changed: false,
            uploaded: Default::default(),
            uploading: Default::default(),
            outgoing,
        });
    }
    Ok(())
}

/// Stops sharing. With `end`, the session is ended on the server too, for
/// everybody watching.
pub fn stop(end: bool) {
    let shared = SHARED.lock().ok().and_then(|mut guard| guard.take());
    if let Some(shared) = shared {
        if end {
            shared.outgoing.send(&SessionClientMessage::End);
        }
        shared.outgoing.close();
    }
}

/// Notes that the presentation now belongs to another running order.
pub fn assigned_to(selection: Option<Uuid>) {
    if let Ok(mut guard) = SHARED.lock()
        && let Some(shared) = guard.as_mut()
    {
        shared.status.session.selection = selection;
    }
}

/// Tells the server about the presentation as it is now, if it changed.
pub fn publish(now: Option<&RunningPresentation>) {
    let Ok(mut guard) = SHARED.lock() else { return };
    let Some(shared) = guard.as_mut() else { return };
    let Some(now) = now else { return };
    tell(shared, now);
}

fn tell(shared: &mut Shared, now: &RunningPresentation) {
    let live = video::published_for(now);
    let moment = Timestamp::now();
    if shared.seen.as_ref() == Some(now) && !shared.video_told.is_outdated(live, moment) {
        return;
    }
    let Ok(mut value) = serde_json::to_value(now) else {
        return;
    };
    // Where the video is, is not in the presentation: it is a report of the
    // window that plays it, see [`crate::logic::states::VideoPlayback`].
    if let Some((position, duration, _)) = live {
        value["video"]["position"] = json!(position);
        value["video"]["duration"] = json!(duration);
    }
    // A change that came from a controller has been through `take_up`, which
    // left nothing in it that was not here already.
    files_named_by(&value, &mut shared.ours);
    if shared.published.as_ref() == Some(&value) {
        shared.video_told.tell(live, moment);
        shared.seen = Some(now.clone());
        return;
    }
    let message = match &shared.published {
        Some(before) => SessionClientMessage::Patch {
            changes: diff_top_level(before, &value),
        },
        None => SessionClientMessage::Replace {
            state: value.clone(),
        },
    };
    if shared.outgoing.send(&message) {
        shared.in_flight += 1;
        shared.media = cantara_api::media_paths(&value);
        shared.published = Some(value);
        shared.video_told.tell(live, moment);
        shared.seen = Some(now.clone());
    }
}

/// The bytes of a picture or document a slide names, from the in-memory file
/// system of the browser build.
#[cfg(target_arch = "wasm32")]
fn read_media(path: &str) -> Option<Vec<u8>> {
    crate::logic::settings::RepositoryType::web_read_file(path)
}

/// A document above this size goes up as it is, rather than being held in
/// memory twice to be rearranged.
#[cfg(not(target_arch = "wasm32"))]
const REARRANGE_LIMIT: u64 = 512 * 1024 * 1024;

/// The PDF at `path` as viewers are given it, or `None` for anything else and
/// for one that has to go up unchanged.
async fn document_for_sharing(path: &str) -> Option<Vec<u8>> {
    if !path.to_lowercase().ends_with(".pdf") {
        return None;
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::logic::pdf_repack::for_sharing(&read_media(path)?)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = path.to_string();
        // Reading and parsing it would hold up the window.
        let (sender, receiver) = futures_channel::oneshot::channel();
        std::thread::spawn(move || {
            let small = std::fs::metadata(&path).is_ok_and(|file| file.len() <= REARRANGE_LIMIT);
            let document = small
                .then(|| std::fs::read(&path).ok())
                .flatten()
                .and_then(|bytes| crate::logic::pdf_repack::for_sharing(&bytes));
            let _ = sender.send(document);
        });
        receiver.await.ok().flatten()
    }
}

/// Hands the server the pictures, documents and videos the presentation shows
/// that it does not have yet, so that a viewer on another device sees what the
/// room sees.
pub async fn upload_media() {
    let (client, session, organisation, wanted) = {
        let Ok(mut guard) = SHARED.lock() else { return };
        let Some(shared) = guard.as_mut() else { return };
        let wanted: Vec<String> = shared
            .media
            .iter()
            .filter(|path| !shared.uploaded.contains(*path) && !shared.uploading.contains(*path))
            // A slide shows pictures, documents and videos. A path that is none
            // of these — out of a design somebody sent, say — stays here.
            .filter(|path| SourceFileType::of(path).is_some())
            .cloned()
            .collect();
        if wanted.is_empty() {
            return;
        }
        let Some(client) = client_for(shared.status.instance) else {
            return;
        };
        shared.uploading.extend(wanted.iter().cloned());
        let organisation = (shared.status.instance, shared.status.tenant);
        (client, shared.status.session.uuid, organisation, wanted)
    };
    for path in wanted {
        // What is in a library there need not go up again, and a browser that
        // plays a video from there has nothing it could send. An older server
        // does not know this, and is given the file where there is one.
        let item = super::item_of(&path)
            .filter(|item| (item.instance, item.tenant) == organisation)
            .filter(|_| cantara_api::is_video(&path));
        let linked = match item {
            Some(item) => client
                .show_from_library(session, &path, item.version)
                .await
                .inspect_err(|error| log::warn!("{path} is not shown from its library: {error}"))
                .is_ok(),
            None => false,
        };
        // A document goes up rearranged, so that a viewer need not fetch all
        // of it to see a page — see [`crate::logic::pdf_repack`].
        let result = if linked {
            Some(Ok(()))
        } else if let Some(document) = document_for_sharing(&path).await {
            Some(client.put_session_media(session, &path, document).await)
        } else {
            // Outside the browser the file goes up as it is read; a video may be
            // gigabytes. The browser has it in memory anyway.
            #[cfg(not(target_arch = "wasm32"))]
            if std::path::Path::new(&path).exists() {
                Some(client.put_session_media_file(session, &path).await)
            } else {
                None
            }
            #[cfg(target_arch = "wasm32")]
            match read_media(&path) {
                Some(bytes) => Some(client.put_session_media(session, &path, bytes).await),
                None => None,
            }
        };
        let mut left_out = false;
        let sent = match result {
            Some(Ok(())) => true,
            // Too large, or no room for it. Sending it again and again, a video
            // of gigabytes maybe, would not change that.
            Some(Err(
                error @ ClientError::Refused {
                    status: 413 | 507, ..
                },
            )) => {
                log::warn!("{path} cannot be shared: {error}");
                left_out = true;
                true
            }
            Some(Err(error)) => {
                log::warn!("{path} cannot be shared: {error}");
                false
            }
            // Nothing to send; asking again would not change that.
            None => true,
        };
        if let Ok(mut guard) = SHARED.lock()
            && let Some(shared) = guard.as_mut()
        {
            shared.uploading.remove(&path);
            if left_out {
                shared.status.left_out.push(super::display_name(
                    path.rsplit(['/', '\\']).next().unwrap_or(&path),
                ));
            }
            if sent {
                shared.uploaded.insert(path);
            }
        }
    }
}

/// The presentation as somebody controlling the session has changed it, if
/// they have since this was last asked.
pub fn drain() -> Option<RunningPresentation> {
    let mut guard = SHARED.lock().ok()?;
    take_up(guard.as_mut()?)
}

fn take_up(shared: &mut Shared) -> Option<RunningPresentation> {
    if !std::mem::take(&mut shared.remote_changed) {
        return None;
    }
    let remote = shared.remote.clone()?;
    let mut theirs = remote.clone();
    if leave_out_files_not_ours(&mut theirs, &shared.ours) {
        log::warn!("a controller named a file this presentation does not show; it is left out");
    }
    let presentation = serde_json::from_value(theirs.clone()).ok()?;
    shared.media = cantara_api::media_paths(&theirs);
    shared.published = Some(remote);
    shared.seen = None;
    Some(presentation)
}

/// The fields of a presentation that name a file on this computer.
pub(crate) const FILE_FIELDS: [&str; 5] = [
    "picture_path",
    "pdf_path",
    "video_path",
    "linked_file",
    // Of a source file: a chapter's own, and a design's background picture.
    "path",
];

/// The file a field names, without the page a picture of a document carries.
pub(crate) fn file_of(path: &str) -> &str {
    path.rsplit_once("#page=").map_or(path, |(file, _)| file)
}

/// Adds every file `value` names to `found`.
pub(crate) fn files_named_by(value: &Value, found: &mut std::collections::HashSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                match value.as_str() {
                    Some(path) if FILE_FIELDS.contains(&key.as_str()) => {
                        found.insert(file_of(path).to_string());
                    }
                    _ => files_named_by(value, found),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| files_named_by(item, found)),
        _ => {}
    }
}

/// Takes the files out of `value` that are not among `ours`, and says whether
/// there were any.
///
/// A controller moves what is shown; the files are on this computer, and a
/// controller has no business choosing among them. Whatever path arrived used
/// to be opened, drawn and handed to the server — so anybody holding the link
/// to control a presentation could read any file the person presenting can.
/// The name of a file that is not on offer is emptied rather than the change
/// refused, so that everything else in it still happens.
pub(crate) fn leave_out_files_not_ours(
    value: &mut Value,
    ours: &std::collections::HashSet<String>,
) -> bool {
    match value {
        Value::Object(map) => {
            let mut left_out = false;
            for (key, value) in map {
                match value.as_str() {
                    Some(path) if FILE_FIELDS.contains(&key.as_str()) => {
                        if !path.is_empty() && !ours.contains(file_of(path)) {
                            *value = Value::String(String::new());
                            left_out = true;
                        }
                    }
                    _ => {
                        let changed = leave_out_files_not_ours(value, ours);
                        // A background without a file is no background.
                        if changed && key == "background_image" {
                            *value = Value::Null;
                        }
                        left_out |= changed;
                    }
                }
            }
            left_out
        }
        Value::Array(items) => items.iter_mut().fold(false, |left_out, item| {
            leave_out_files_not_ours(item, ours) | left_out
        }),
        _ => false,
    }
}

// ── The connection ───────────────────────────────────────────────────────────

/// Where messages to the server go.
#[cfg(not(target_arch = "wasm32"))]
struct Outgoing(tokio::sync::mpsc::UnboundedSender<Option<String>>);

#[cfg(not(target_arch = "wasm32"))]
impl Outgoing {
    fn send(&self, message: &SessionClientMessage) -> bool {
        serde_json::to_string(message)
            .ok()
            .is_some_and(|text| self.0.send(Some(text)).is_ok())
    }

    fn close(&self) {
        let _ = self.0.send(None);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn connect(client: &Client, session: Uuid) -> Result<Outgoing, String> {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    let mut request = client
        .socket_url(session, None)
        .into_client_request()
        .map_err(|error| error.to_string())?;
    if let Some(token) = client.token() {
        let value = format!("Bearer {token}")
            .parse()
            .map_err(|_| "the token cannot be sent".to_string())?;
        request.headers_mut().insert("Authorization", value);
    }
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel::<Option<String>>();

    std::thread::Builder::new()
        .name("cantara-session".to_string())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
                disconnected(Some("no runtime".to_string()));
                return;
            };
            runtime.block_on(async move {
                let socket = match tokio_tungstenite::connect_async(request).await {
                    Ok((socket, _)) => socket,
                    Err(error) => {
                        disconnected(Some(error.to_string()));
                        return;
                    }
                };
                let (mut write, mut read) = socket.split();
                loop {
                    tokio::select! {
                        outgoing = receiver.recv() => match outgoing {
                            Some(Some(text)) => {
                                if write.send(Message::Text(text.into())).await.is_err() {
                                    disconnected(Some("the connection broke".to_string()));
                                    return;
                                }
                            }
                            _ => {
                                let _ = write.send(Message::Close(None)).await;
                                return;
                            }
                        },
                        incoming = read.next() => match incoming {
                            Some(Ok(Message::Text(text))) => {
                                if let Ok(message) = serde_json::from_str::<SessionServerMessage>(text.as_str()) {
                                    handle(message);
                                }
                            }
                            Some(Ok(Message::Close(_))) | None => {
                                disconnected(None);
                                return;
                            }
                            Some(Err(error)) => {
                                disconnected(Some(error.to_string()));
                                return;
                            }
                            Some(Ok(_)) => {}
                        },
                    }
                }
            });
        })
        .map_err(|error| error.to_string())?;
    Ok(Outgoing(sender))
}

#[cfg(target_arch = "wasm32")]
struct Outgoing(web_sys::WebSocket);

// The browser build is single-threaded; the socket only lives in the static
// so that the poll loop can reach it.
#[cfg(target_arch = "wasm32")]
unsafe impl Send for Outgoing {}

#[cfg(target_arch = "wasm32")]
impl Outgoing {
    fn send(&self, message: &SessionClientMessage) -> bool {
        if self.0.ready_state() != web_sys::WebSocket::OPEN {
            return false;
        }
        serde_json::to_string(message)
            .ok()
            .is_some_and(|text| self.0.send_with_str(&text).is_ok())
    }

    fn close(&self) {
        let _ = self.0.close();
    }
}

#[cfg(target_arch = "wasm32")]
fn connect(client: &Client, session: Uuid) -> Result<Outgoing, String> {
    let socket = open_socket(&client.socket_url(session, None), handle, disconnected)?;
    Ok(Outgoing(socket))
}

/// Opens a socket in the browser and hands every message to `on_message`.
#[cfg(target_arch = "wasm32")]
pub fn open_socket(
    url: &str,
    on_message: fn(SessionServerMessage),
    on_close: fn(Option<String>),
) -> Result<web_sys::WebSocket, String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;

    let socket =
        web_sys::WebSocket::new(url).map_err(|_| "the socket cannot be opened".to_string())?;
    let message =
        Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |event: web_sys::MessageEvent| {
            if let Some(text) = event.data().as_string()
                && let Ok(message) = serde_json::from_str::<SessionServerMessage>(&text)
            {
                on_message(message);
            }
        });
    socket.set_onmessage(Some(message.as_ref().unchecked_ref()));
    message.forget();
    let close =
        Closure::<dyn FnMut(web_sys::CloseEvent)>::new(move |_event: web_sys::CloseEvent| {
            on_close(None);
        });
    socket.set_onclose(Some(close.as_ref().unchecked_ref()));
    close.forget();
    Ok(socket)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::sync::mpsc::UnboundedReceiver;

    fn shared() -> Shared {
        listened_to().0
    }

    /// The session, and what it sends.
    fn listened_to() -> (Shared, UnboundedReceiver<Option<String>>) {
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        let shared = Shared {
            status: Sharing {
                instance: Uuid::nil(),
                tenant: Uuid::nil(),
                session: SessionInfo {
                    uuid: Uuid::nil(),
                    name: String::new(),
                    owner: cantara_api::UserRef {
                        uuid: Uuid::nil(),
                        display_name: String::new(),
                    },
                    created_at: chrono::DateTime::UNIX_EPOCH,
                    revision: 0,
                    running: false,
                    anonymous_control: false,
                    viewers: 0,
                    role: cantara_api::Role::Manage,
                    watch_link: None,
                    control_link: None,
                    member_link: None,
                    access: cantara_api::SessionAccess::Control,
                    selection: None,
                },
                connected: true,
                viewers: 0,
                error: None,
                left_out: Vec::new(),
            },
            published: None,
            seen: None,
            video_told: LastTold::default(),
            media: Vec::new(),
            ours: Default::default(),
            remote: None,
            in_flight: 0,
            remote_changed: false,
            uploaded: Default::default(),
            uploading: Default::default(),
            outgoing: Outgoing(sender),
        };
        (shared, receiver)
    }

    /// The loop offers the presentation twenty times a second. It goes out
    /// when it has changed — also when it changes back to what it was before a
    /// controller moved it.
    #[test]
    fn a_presentation_is_sent_when_it_has_changed() {
        let (mut shared, mut sent) = listened_to();
        let mut sent = move || sent.try_recv().ok().flatten();
        let first = crate::logic::fixtures::picture_service();

        tell(&mut shared, &first);
        assert!(sent().is_some(), "the whole of it, to begin with");
        assert_eq!(shared.media.len(), 1, "and the picture is to go up");
        tell(&mut shared, &first);
        assert!(sent().is_none(), "nothing happened");

        let mut black = first.clone();
        black.is_black_screen = true;
        shared.remote = serde_json::to_value(&black).ok();
        shared.in_flight = 0;
        settle(&mut shared);
        let theirs = take_up(&mut shared).expect("a controller's change");
        assert!(theirs.is_black_screen);
        assert!(take_up(&mut shared).is_none(), "taken up once");
        tell(&mut shared, &theirs);
        assert!(sent().is_none(), "the server knows it already");

        tell(&mut shared, &first);
        assert!(sent().is_some_and(|message| message.contains("is_black_screen")));
    }

    /// Whoever controls a presentation says what is shown, not which files of
    /// this computer are read.
    #[test]
    fn a_controller_cannot_ask_for_a_file_that_is_not_shown() {
        let (mut shared, mut sent) = listened_to();
        let first = crate::logic::fixtures::picture_service();
        tell(&mut shared, &first);
        let offered = shared.media.clone();
        assert_eq!(offered.len(), 1);
        while sent.try_recv().is_ok() {}

        let mut state = serde_json::to_value(&first).unwrap();
        fn point_elsewhere(value: &mut Value) {
            match value {
                Value::Object(map) => {
                    for (key, value) in map {
                        if key == "picture_path" {
                            *value = json!("/home/somebody/.ssh/id_rsa#page=1");
                        } else {
                            point_elsewhere(value);
                        }
                    }
                }
                Value::Array(items) => items.iter_mut().for_each(point_elsewhere),
                _ => {}
            }
        }
        point_elsewhere(&mut state);
        state["is_black_screen"] = json!(true);
        shared.remote = Some(state);
        shared.in_flight = 0;
        settle(&mut shared);

        let theirs = take_up(&mut shared).expect("the rest of the change");
        assert!(theirs.is_black_screen, "what they may do still happens");
        assert!(shared.media.is_empty(), "{:?}", shared.media);
        let shown = serde_json::to_string(&theirs).unwrap();
        assert!(!shown.contains("id_rsa"), "{shown}");

        // Nor by way of the next change made here.
        tell(&mut shared, &theirs);
        assert!(shared.media.is_empty(), "{:?}", shared.media);

        // What was shown before may be shown again.
        shared.remote = serde_json::to_value(&first).ok();
        shared.in_flight = 0;
        settle(&mut shared);
        assert!(take_up(&mut shared) == Some(first));
        assert_eq!(shared.media, offered);
    }

    /// A file named in any of the places a presentation names one.
    #[test]
    fn a_file_is_left_out_wherever_it_is_named() {
        let ours = std::collections::HashSet::from(["/songs/a.pdf".to_string()]);
        let mut state = json!({
            "slides": [{ "pdf_path": "/songs/a.pdf" }, { "picture_path": "/songs/a.pdf#page=2" }],
            "design": { "background_image": { "name": "x", "path": "/etc/passwd" } },
            "source_file": { "name": "x", "path": "/etc/passwd" },
            "clip": { "video_path": "/etc/passwd" },
        });
        assert!(leave_out_files_not_ours(&mut state, &ours));
        assert_eq!(
            state,
            json!({
                "slides": [{ "pdf_path": "/songs/a.pdf" }, { "picture_path": "/songs/a.pdf#page=2" }],
                "design": { "background_image": null },
                "source_file": { "name": "x", "path": "" },
                "clip": { "video_path": "" },
            })
        );
        assert!(!leave_out_files_not_ours(&mut state, &ours));
    }

    #[test]
    fn our_own_change_coming_back_is_not_news() {
        let mut shared = shared();
        shared.published = Some(json!({ "position": 2 }));
        shared.in_flight = 1;
        shared.remote = Some(json!({ "position": 2 }));
        settle(&mut shared);
        assert!(!shared.remote_changed);
        assert_eq!(shared.in_flight, 0);
    }

    #[test]
    fn a_change_from_a_controller_is_taken_up() {
        let mut shared = shared();
        shared.published = Some(json!({ "position": 2 }));
        shared.remote = Some(json!({ "position": 3 }));
        settle(&mut shared);
        assert!(shared.remote_changed);
    }
}
