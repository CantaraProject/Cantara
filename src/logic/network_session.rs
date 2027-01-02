//! What another Cantara in the local network is told, so that it can draw the
//! presentation itself.
//!
//! A browser is sent finished pages, and a console in one is a page this
//! computer draws for it click by click. A program that has the same
//! components needs neither: it is given the presentation once, its files, and
//! afterwards only what changed — which for the next slide is its number. The
//! messages are the ones a Cantara server speaks
//! (`cantara_api::SessionServerMessage`), so that whoever is at the other end
//! has one protocol for both — see [`crate::logic::remote`].
//!
//! It opens no door of its own. Every page is behind the switch and the
//! password it has for a browser, and the session a browser would be given is
//! the one asked for here.

use std::collections::HashSet;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Query, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use cantara_api::{SessionAccess, SessionClientMessage, SessionServerMessage, apply_patch};
use serde::Deserialize;
use tokio::sync::watch;

use super::network_server::{RemotePage, Shared, locked, opened_by_a_page_of_ours};
use super::remote::{Kind, LOCAL_PREFIX, LocalOffers, LocalPage, changes_between};
use super::remote_console::{self, Agreement, ConsoleCommand, Published};
use super::server::session::{files_named_by, leave_out_files_not_ours};
use super::sourcefiles::SourceFileType;
use super::states::{Division, RunningPresentation};
use super::stream::server::{Door, may_watch};

/// The most a program may send at once. What it sends is a change to a
/// presentation, which names its pictures and does not contain them.
const LARGEST_MESSAGE: usize = 16 * 1024 * 1024;

pub(super) fn routes() -> Router<Arc<Shared>> {
    Router::new()
        .route(&format!("{LOCAL_PREFIX}/offers"), get(offers))
        .route(&format!("{LOCAL_PREFIX}/session"), get(session))
        .route(&format!("{LOCAL_PREFIX}/media"), get(media))
}

/// The pictures, documents and videos a presentation shows.
pub(super) fn files_of(presentation: Option<&RunningPresentation>) -> HashSet<String> {
    presentation
        .and_then(|presentation| serde_json::to_value(&presentation.presentation).ok())
        .map(|chapters| cantara_api::media_paths(&chapters).into_iter().collect())
        .unwrap_or_default()
}

/// What is shared from this computer. Says no more than the pages themselves
/// say to whoever opens their addresses.
async fn offers(State(shared): State<Arc<Shared>>) -> Json<LocalOffers> {
    let mut pages = Vec::new();
    let password = shared
        .viewer
        .get()
        .and_then(|door| door.borrow().password.clone());
    if let (Some(password), Ok(views)) = (password, shared.views.read()) {
        pages.extend(views.iter().map(|view| LocalPage {
            kind: Kind::Presentation(Some(view.id)),
            path: view.path.clone(),
            name: view.name.clone(),
            password: !password.is_empty(),
        }));
    }
    for page in RemotePage::ALL {
        let password = shared.door(page).borrow().password.clone();
        if let Some(password) = password {
            pages.push(LocalPage {
                kind: match page {
                    RemotePage::Console => Kind::Console,
                    RemotePage::Team => Kind::Team,
                },
                path: page.path().to_string(),
                name: String::new(),
                password: !password.is_empty(),
            });
        }
    }
    Json(LocalOffers { pages })
}

/// The page a request is about, named by its address.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    View(uuid::Uuid),
    Program(RemotePage),
}

impl Page {
    fn at(path: &str, shared: &Shared) -> Option<Page> {
        RemotePage::ALL
            .into_iter()
            .find(|page| page.path() == path)
            .map(Page::Program)
            .or_else(|| {
                let views = shared.views.read().ok()?;
                let view = views.iter().find(|view| view.path == path)?;
                Some(Page::View(view.id))
            })
    }

    /// Whose change means that everybody has to be asked again.
    fn door(self, shared: &Shared) -> Option<watch::Receiver<Door>> {
        match self {
            Page::View(_) => shared.viewer.get().cloned(),
            Page::Program(page) => Some(shared.door(page).subscribe()),
        }
    }

    fn may_open(self, shared: &Shared, headers: &HeaderMap) -> bool {
        match self {
            Page::View(_) => shared
                .viewer
                .get()
                .is_some_and(|door| may_watch(&door.borrow(), headers)),
            Page::Program(page) => shared.may_open(page, headers),
        }
    }

    fn access(self) -> SessionAccess {
        match self {
            Page::View(_) => SessionAccess::Watch,
            Page::Program(RemotePage::Team) => SessionAccess::Team,
            Page::Program(RemotePage::Console) => SessionAccess::Control,
        }
    }

    /// As much of the presentation as this page shows.
    fn sees(self, presentation: &RunningPresentation) -> RunningPresentation {
        match self {
            Page::View(view) => presentation.seen_in(Division::View(view)),
            Page::Program(_) => presentation.clone(),
        }
    }
}

#[derive(Deserialize)]
struct Asked {
    /// The address of the page.
    page: String,
    /// The file, for [`media`].
    #[serde(default)]
    path: String,
}

fn not_here() -> Response {
    (StatusCode::NOT_FOUND, "not found").into_response()
}

async fn session(
    State(shared): State<Arc<Shared>>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let Some(page) = Page::at(&asked.page, &shared) else {
        return not_here();
    };
    // Before the question below, so that no change can fall between the two.
    let Some(mut door) = page.door(&shared) else {
        return not_here();
    };
    door.mark_unchanged();
    if door.borrow().password.is_none() {
        return not_here();
    }
    if !opened_by_a_page_of_ours(&headers) || !page.may_open(&shared, &headers) {
        return locked();
    }
    upgrade
        .max_message_size(LARGEST_MESSAGE)
        .max_frame_size(LARGEST_MESSAGE)
        .on_upgrade(move |socket| serve(page, door, socket))
}

/// One program, following one page.
async fn serve(page: Page, mut door: watch::Receiver<Door>, mut socket: WebSocket) {
    let mut published = remote_console::subscribe();
    let mut follower = Follower::of(page);
    let _connected =
        (page.access() == SessionAccess::Control).then(remote_console::Connection::open);

    let first = follower.program_says(&published.borrow_and_update().clone());
    let first = first.unwrap_or_else(|| follower.everything());
    if !send(&mut socket, &first).await {
        return;
    }
    loop {
        let answer = tokio::select! {
            // The password is another one, or the page is switched off. It
            // hears that when it comes back.
            _ = door.changed() => return,
            changed = published.changed() => {
                if changed.is_err() {
                    return;
                }
                let now = published.borrow_and_update().clone();
                follower.program_says(&now)
            }
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(text))) => Some(match serde_json::from_str(text.as_str()) {
                    Ok(message) => {
                        let (answer, command) = follower.they_say(message);
                        if let Some(command) = command {
                            remote_console::send(command);
                        }
                        answer
                    }
                    Err(error) => SessionServerMessage::Error {
                        message: format!("not a message: {error}"),
                    },
                }),
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => None,
            },
        };
        if let Some(answer) = answer
            && !send(&mut socket, &answer).await
        {
            return;
        }
    }
}

async fn send(socket: &mut WebSocket, message: &SessionServerMessage) -> bool {
    match serde_json::to_string(message) {
        Ok(text) => socket.send(Message::Text(text.into())).await.is_ok(),
        Err(_) => false,
    }
}

/// What one program has been told, and what it has to be told next.
struct Follower {
    page: Page,
    revision: i64,
    /// The presentation as the program has it.
    theirs: Option<RunningPresentation>,
    /// Keeps a console from being taken back by what was on its way when
    /// something was pressed there. The same as for a console in a browser.
    agreement: Agreement,
}

impl Follower {
    fn of(page: Page) -> Self {
        Follower {
            page,
            revision: 0,
            theirs: None,
            agreement: Agreement::default(),
        }
    }

    fn everything(&mut self) -> SessionServerMessage {
        self.revision += 1;
        SessionServerMessage::Snapshot {
            revision: self.revision,
            state: self
                .theirs
                .as_ref()
                .and_then(|presentation| serde_json::to_value(presentation).ok()),
            access: self.page.access(),
        }
    }

    /// Takes in where the presentation stands, and what of it is news.
    fn program_says(&mut self, now: &Published) -> Option<SessionServerMessage> {
        let next = if self.page.access() == SessionAccess::Control {
            match self.agreement.program_published(now, self.theirs.as_ref()) {
                Some(next) => next,
                None => self.video_moved(now)?,
            }
        } else {
            now.presentation
                .as_ref()
                .map(|presentation| self.page.sees(presentation))
        };
        let before = std::mem::replace(&mut self.theirs, next);
        let (Some(before), Some(now)) = (&before, &self.theirs) else {
            let news = before.is_some() || self.theirs.is_some();
            return news.then(|| self.everything());
        };
        let changes = changes_between(before, now);
        if changes.is_empty() {
            return None;
        }
        self.revision += 1;
        Some(SessionServerMessage::Patch {
            revision: self.revision,
            changes,
        })
    }

    /// The presentation as the program has it, with its video where it is now.
    /// Nobody has changed anything when a video plays, so the agreement has
    /// nothing to say about it.
    fn video_moved(&self, now: &Published) -> Option<Option<RunningPresentation>> {
        let (theirs, now) = (self.theirs.as_ref()?, now.presentation.as_ref()?);
        let same = theirs.eq_ignoring_scroll(now);
        if !same || theirs.video.position == now.video.position {
            return None;
        }
        let mut moved = theirs.clone();
        moved.video.position = now.video.position;
        moved.video.duration = now.video.duration;
        Some(Some(moved))
    }

    /// Takes in what the program sends. Every message has an answer, as the
    /// program counts them to know which of its own changes have arrived.
    fn they_say(
        &mut self,
        message: SessionClientMessage,
    ) -> (SessionServerMessage, Option<ConsoleCommand>) {
        let refused = |message: &str| {
            let message = message.to_string();
            (SessionServerMessage::Error { message }, None)
        };
        let changes = match message {
            SessionClientMessage::Resync => return (self.everything(), None),
            _ if self.page.access() != SessionAccess::Control => {
                return refused("this page may only watch");
            }
            SessionClientMessage::Patch { changes } => changes,
            SessionClientMessage::Replace { .. } | SessionClientMessage::End => {
                return refused("the presentation is not this program's");
            }
        };
        let Some(mut state) = self
            .theirs
            .as_ref()
            .and_then(|theirs| serde_json::to_value(theirs).ok())
        else {
            return refused("nothing is being presented");
        };
        let mut ours = HashSet::new();
        files_named_by(&state, &mut ours);
        apply_patch(&mut state, &changes);
        let left_out = leave_out_files_not_ours(&mut state, &ours);
        let Ok(changed) = serde_json::from_value::<RunningPresentation>(state) else {
            return refused("not a presentation");
        };
        let command = self
            .agreement
            .console_moved(&changed)
            .map(|stamp| ConsoleCommand::Update(Box::new(changed.clone()), stamp));
        self.theirs = Some(changed);
        if left_out {
            return (self.everything(), command);
        }
        self.revision += 1;
        let answer = SessionServerMessage::Patch {
            revision: self.revision,
            changes,
        };
        (answer, command)
    }
}

/// A file the presentation shows, whole. Whoever has it already is told so.
async fn media(
    State(shared): State<Arc<Shared>>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
) -> Response {
    let Some(page) = Page::at(&asked.page, &shared) else {
        return not_here();
    };
    if !page.may_open(&shared, &headers) {
        return locked();
    }
    let is_ours = shared
        .files
        .read()
        .is_ok_and(|files| files.contains(&asked.path))
        && SourceFileType::of(&asked.path).is_some();
    if !is_ours {
        return not_here();
    }
    let opened = tokio::task::spawn_blocking(move || {
        let file = std::fs::File::open(&asked.path)?;
        let about = file.metadata()?;
        Ok::<_, std::io::Error>((file, about))
    })
    .await;
    let Ok(Ok((file, about))) = opened else {
        return not_here();
    };
    let changed = about
        .modified()
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_millis());
    let etag = format!("\"{changed:x}-{:x}\"", about.len());
    if headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|known| known.as_bytes() == etag.as_bytes())
    {
        return StatusCode::NOT_MODIFIED.into_response();
    }
    (
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_LENGTH, about.len().to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            (header::ETAG, etag),
        ],
        super::video::in_pieces(Box::new(file), about.len()),
    )
        .into_response()
}

#[cfg(all(test, feature = "desktop"))]
mod tests {
    use std::time::Duration;

    use futures_util::StreamExt;

    use super::super::network_server::{Offer, ServedView, router};
    use super::super::remote::connection::{Answer, Connection, News, Status, log_in};
    use super::super::remote::discover::{Found, discover};
    use super::super::remote::{Lock, address_of};
    use super::super::stream::server::StreamServer;
    use super::super::{fixtures, remote_console};
    use super::*;

    type AllNews = futures_channel::mpsc::UnboundedReceiver<News>;

    fn open(offer: &super::super::remote::Offer) -> (Connection, AllNews) {
        let (sender, news) = futures_channel::mpsc::unbounded();
        (Connection::open(offer.clone(), sender), news)
    }

    /// The first news that `wanted` takes.
    async fn hear<T>(news: &mut AllNews, wanted: impl Fn(News) -> Option<T>) -> T {
        let hearing = async {
            loop {
                match news.next().await.map(&wanted) {
                    Some(Some(found)) => return found,
                    Some(None) => {}
                    None => panic!("the connection ended"),
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(20), hearing)
            .await
            .expect("it is heard of in time")
    }

    async fn presentation(news: &mut AllNews) -> RunningPresentation {
        hear(news, |news| match news {
            News::Presentation(Some(now)) => Some(*now),
            _ => None,
        })
        .await
    }

    async fn status(news: &mut AllNews) -> Status {
        hear(news, |news| match news {
            News::Status(status) => Some(status),
            _ => None,
        })
        .await
    }

    /// The path of the picture on the first slide.
    fn picture_of(presentation: &RunningPresentation) -> String {
        let chapters = serde_json::to_value(&presentation.presentation).unwrap();
        cantara_api::media_paths(&chapters).remove(0)
    }

    /// From the address to a presentation that is followed and controlled, as
    /// the two programs do it. One test, because what is published is the
    /// whole process's.
    #[tokio::test(flavor = "multi_thread")]
    async fn another_cantara_follows_and_controls_a_presentation() {
        let _alone = remote_console::ONE_AT_A_TIME.lock().await;
        let view = fixtures::view_id(1);
        let offer = Offer {
            console: Some("control".to_string()),
            team: None,
            views: vec![ServedView {
                path: "/".to_string(),
                id: view,
                name: "Saal".to_string(),
            }],
            ..Offer::default()
        };
        let shared = Arc::new(Shared::offering(&offer));
        let server =
            StreamServer::start_with(0, Some(String::new()), router(Arc::clone(&shared))).unwrap();
        assert!(shared.viewer.set(server.door()).is_ok());

        let service = fixtures::picture_service();
        let original = picture_of(&service);
        shared.set_files(files_of(Some(&service)));
        remote_console::publish(Some(service.clone()), remote_console::Heard::default());

        // What is there, and what stands before it.
        let address = format!("127.0.0.1:{}", server.port());
        let found = discover(address_of(&address).unwrap(), Vec::new()).await;
        let Found::Offers(offers) = found else {
            panic!("nothing was found: {found:?}");
        };
        let kinds: Vec<_> = offers
            .iter()
            .map(|offer| (offer.kind, offer.lock))
            .collect();
        assert_eq!(
            kinds,
            [
                (Kind::Presentation(Some(view)), Lock::Open),
                (Kind::Console, Lock::Password),
            ]
        );
        assert_eq!(offers[0].name, "Saal");

        // Watching needs nothing. The file is fetched and is this computer's.
        let (watching, mut seen) = open(&offers[0]);
        let shown = presentation(&mut seen).await;
        let picture = picture_of(&shown);
        assert_ne!(picture, original);
        if !std::path::Path::new(&picture).exists() {
            hear(&mut seen, |news| {
                matches!(news, News::Arrived { .. }).then_some(())
            })
            .await;
        }
        assert_eq!(
            std::fs::read(&picture).unwrap(),
            std::fs::read(&original).unwrap()
        );
        // Whoever watches changes nothing.
        let mut meddled = shown.clone();
        meddled.is_black_screen = true;
        watching.changed(shown.clone(), meddled);

        // Controlling needs the password.
        let console = &offers[1];
        let (_locked, mut refused) = open(console);
        assert_eq!(status(&mut refused).await, Status::Password);
        assert_eq!(log_in(console, "guessed").await, Answer::Wrong);
        assert_eq!(log_in(console, "control").await, Answer::Welcome);
        let (controlling, mut heard) = open(console);
        let here = presentation(&mut heard).await;

        let mut program = vec![service.clone()];
        let mut black = here.clone();
        black.is_black_screen = true;
        controlling.changed(here, black);
        let arrived = async {
            while !remote_console::drain(&mut program) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(20), arrived)
            .await
            .expect("the change arrives");
        let told = program.remove(0);
        assert!(told.is_black_screen);
        // With the names it has there.
        assert_eq!(picture_of(&told), original);

        // The program does it, and whoever watches sees it.
        remote_console::publish(Some(told), remote_console::Heard::default());
        assert!(presentation(&mut seen).await.is_black_screen);

        // Another password, and the console is asked again.
        shared.take_passwords(&Offer {
            console: Some("another".to_string()),
            ..offer
        });
        let asked = async { while status(&mut heard).await != Status::Password {} };
        tokio::time::timeout(Duration::from_secs(20), asked)
            .await
            .expect("it is let in no longer");

        remote_console::publish(None, remote_console::Heard::default());
        if let Some(folder) = std::path::Path::new(&picture).parent() {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}
