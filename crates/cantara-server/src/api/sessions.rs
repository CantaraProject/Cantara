//! Presentations running on the server, shared by link or with members.

use axum::Json;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::header::ORIGIN;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use cantara_api::{
    CreateSession, ItemKind, ResourceKind, Role, SessionAccess, SessionClientMessage, SessionInfo,
    SessionLink, SessionPermission, SessionServerMessage, UpdateSession, UserRef,
};
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::sync::Arc;
use uuid::Uuid;

use crate::api::grants::require;
use crate::api::session_permissions::{self, Rights, require_rights, rights};
use crate::auth::{CurrentUser, MaybeUser, Member, member, origin_of, user_of_headers};
use crate::error::{AppError, AppResult};
use crate::live::{Event, Live};
use crate::quota;
use crate::secrets::random_token;
use crate::state::AppState;
use crate::store;
use crate::upload_limits;

type SessionRow = (
    Uuid,
    String,
    Option<Uuid>,
    Option<String>,
    DateTime<Utc>,
    i64,
    bool,
    bool,
    String,
    String,
    Option<Uuid>,
);

const SESSION_QUERY: &str =
    "SELECT s.uuid, s.name, u.uuid, u.display_name, s.created_at, s.revision,
            s.state IS NOT NULL, s.anonymous_control, s.watch_token, s.control_token, s.selection_uuid
       FROM sessions s LEFT JOIN users u ON u.uuid = s.owner_uuid
      WHERE s.tenant_uuid = $1 AND s.ended_at IS NULL";

fn link(state: &AppState, token: &str) -> String {
    format!("{}/s/{token}", state.config.public_url)
}

/// The address of a session for the tenant's members: named by its id, which
/// opens nothing by itself.
pub fn member_link(state: &AppState, session: Uuid) -> String {
    link(state, &session.to_string())
}

fn info(state: &AppState, row: SessionRow, rights: Rights) -> SessionInfo {
    let (
        uuid,
        name,
        owner,
        owner_name,
        created_at,
        revision,
        running,
        anonymous_control,
        watch,
        control,
        selection,
    ) = row;
    let shareable = rights.role == Role::Manage;
    SessionInfo {
        uuid,
        name,
        owner: UserRef {
            uuid: owner.unwrap_or_default(),
            display_name: owner_name.unwrap_or_default(),
        },
        created_at,
        revision,
        running,
        anonymous_control,
        viewers: state.live.viewers(uuid),
        role: rights.role,
        watch_link: shareable.then(|| link(state, &watch)),
        control_link: shareable.then(|| link(state, &control)),
        member_link: Some(member_link(state, uuid)),
        access: rights.access,
        selection,
    }
}

async fn session_info(
    state: &AppState,
    tenant: Uuid,
    session: Uuid,
    rights: Rights,
) -> AppResult<SessionInfo> {
    let row: SessionRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SESSION_QUERY} AND s.uuid = $2"
    )))
    .bind(tenant)
    .bind(session)
    .fetch_one(&state.db)
    .await?;
    Ok(info(state, row, rights))
}

/// The presentations running in the tenant that the user may watch.
#[utoipa::path(get, path = "/tenants/{tenant}/sessions", tag = "sessions",
    params(("tenant" = Uuid, Path)), responses((status = 200, body = [SessionInfo])))]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(tenant): Path<Uuid>,
) -> AppResult<Json<Vec<SessionInfo>>> {
    let member = member(&state, &user, tenant).await?;
    let rows: Vec<SessionRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SESSION_QUERY} ORDER BY s.created_at DESC"
    )))
    .bind(tenant)
    .fetch_all(&state.db)
    .await?;
    let mut sessions = Vec::new();
    for row in rows {
        if let Some(rights) = rights(&state, &member, row.0).await? {
            sessions.push(info(&state, row, rights));
        }
    }
    Ok(Json(sessions))
}

/// Opens a session to present into. Whoever opens it owns it.
#[utoipa::path(post, path = "/tenants/{tenant}/sessions", tag = "sessions", request_body = CreateSession,
    params(("tenant" = Uuid, Path)), responses((status = 200, body = SessionInfo)))]
pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(tenant): Path<Uuid>,
    Json(request): Json<CreateSession>,
) -> AppResult<Json<SessionInfo>> {
    let member = member(&state, &user, tenant).await?;
    if !state.config.sharing_enabled {
        return Err(AppError::Forbidden);
    }
    if let Some(selection) = request.selection {
        require_selection(&state, &member, selection).await?;
    }
    let name = if request.name.trim().is_empty() {
        "Präsentation"
    } else {
        request.name.trim()
    };
    let uuid = Uuid::now_v7();
    let mut tx = state.db.begin().await?;
    sqlx::query(
        "INSERT INTO sessions (uuid, tenant_uuid, owner_uuid, name, anonymous_control, watch_token, control_token, selection_uuid)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(uuid)
    .bind(tenant)
    .bind(user.uuid)
    .bind(name)
    .bind(request.anonymous_control)
    .bind(random_token()?)
    .bind(random_token()?)
    .bind(request.selection)
    .execute(&mut *tx)
    .await?;
    match &request.permissions {
        Some(permissions) => {
            session_permissions::write(&mut tx, tenant, Some(uuid), permissions).await?;
        }
        None => session_permissions::copy_defaults(&mut tx, tenant, uuid).await?,
    }
    tx.commit().await?;
    Ok(Json(
        session_info(&state, tenant, uuid, Rights::OWNER).await?,
    ))
}

/// A presentation belongs to a running order of its own tenant that whoever
/// presents it can see.
async fn require_selection(state: &AppState, member: &Member, selection: Uuid) -> AppResult<()> {
    require(
        state,
        member,
        ResourceKind::Selection,
        selection,
        Role::Read,
    )
    .await?;
    Ok(())
}

/// Assigns a session to a running order, or to none.
#[utoipa::path(patch, path = "/tenants/{tenant}/sessions/{session}", tag = "sessions", request_body = UpdateSession,
    params(("tenant" = Uuid, Path), ("session" = Uuid, Path)), responses((status = 200, body = SessionInfo)))]
pub async fn update(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((tenant, session)): Path<(Uuid, Uuid)>,
    Json(request): Json<UpdateSession>,
) -> AppResult<Json<SessionInfo>> {
    let member = member(&state, &user, tenant).await?;
    let rights = require_rights(&state, &member, session, Role::Manage).await?;
    if let Some(selection) = request.selection {
        require_selection(&state, &member, selection).await?;
    }
    sqlx::query("UPDATE sessions SET selection_uuid = $3 WHERE uuid = $1 AND tenant_uuid = $2")
        .bind(session)
        .bind(tenant)
        .bind(request.selection)
        .execute(&state.db)
        .await?;
    Ok(Json(session_info(&state, tenant, session, rights).await?))
}

/// What the tenant's members may do with a session.
#[utoipa::path(get, path = "/tenants/{tenant}/sessions/{session}/permissions", tag = "sessions",
    params(("tenant" = Uuid, Path), ("session" = Uuid, Path)), responses((status = 200, body = [SessionPermission])))]
pub async fn permissions(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((tenant, session)): Path<(Uuid, Uuid)>,
) -> AppResult<Json<Vec<SessionPermission>>> {
    let member = member(&state, &user, tenant).await?;
    require_rights(&state, &member, session, Role::Manage).await?;
    Ok(Json(
        session_permissions::read(&state, tenant, Some(session)).await?,
    ))
}

/// Replaces what the tenant's members may do with a session. Whoever is
/// connected and may no longer be is disconnected.
#[utoipa::path(put, path = "/tenants/{tenant}/sessions/{session}/permissions", tag = "sessions", request_body = Vec<SessionPermission>,
    params(("tenant" = Uuid, Path), ("session" = Uuid, Path)), responses((status = 200, body = [SessionPermission])))]
pub async fn save_permissions(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((tenant, session)): Path<(Uuid, Uuid)>,
    Json(request): Json<Vec<SessionPermission>>,
) -> AppResult<Json<Vec<SessionPermission>>> {
    let member = member(&state, &user, tenant).await?;
    require_rights(&state, &member, session, Role::Manage).await?;
    let mut tx = state.db.begin().await?;
    session_permissions::write(&mut tx, tenant, Some(session), &request).await?;
    tx.commit().await?;
    state.live.access_changed(session);
    Ok(Json(
        session_permissions::read(&state, tenant, Some(session)).await?,
    ))
}

/// One session.
#[utoipa::path(get, path = "/tenants/{tenant}/sessions/{session}", tag = "sessions",
    params(("tenant" = Uuid, Path), ("session" = Uuid, Path)), responses((status = 200, body = SessionInfo)))]
pub async fn get(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((tenant, session)): Path<(Uuid, Uuid)>,
) -> AppResult<Json<SessionInfo>> {
    let member = member(&state, &user, tenant).await?;
    let rights = require_rights(&state, &member, session, Role::Read).await?;
    Ok(Json(session_info(&state, tenant, session, rights).await?))
}

/// Replaces both links; whoever held the old ones is shut out from the next
/// time they connect.
#[utoipa::path(post, path = "/tenants/{tenant}/sessions/{session}/links", tag = "sessions",
    params(("tenant" = Uuid, Path), ("session" = Uuid, Path)), responses((status = 200, body = SessionInfo)))]
pub async fn renew_links(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((tenant, session)): Path<(Uuid, Uuid)>,
) -> AppResult<Json<SessionInfo>> {
    let member = member(&state, &user, tenant).await?;
    let rights = require_rights(&state, &member, session, Role::Manage).await?;
    sqlx::query("UPDATE sessions SET watch_token = $3, control_token = $4 WHERE uuid = $1 AND tenant_uuid = $2")
        .bind(session)
        .bind(tenant)
        .bind(random_token()?)
        .bind(random_token()?)
        .execute(&state.db)
        .await?;
    // Whoever came in by an old link is out, not only kept from coming again.
    state.live.access_changed(session);
    Ok(Json(session_info(&state, tenant, session, rights).await?))
}

/// Ends the presentation for everybody.
#[utoipa::path(delete, path = "/tenants/{tenant}/sessions/{session}", tag = "sessions",
    params(("tenant" = Uuid, Path), ("session" = Uuid, Path)), responses((status = 204)))]
pub async fn end(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((tenant, session)): Path<(Uuid, Uuid)>,
) -> AppResult<StatusCode> {
    let member = member(&state, &user, tenant).await?;
    require_rights(&state, &member, session, Role::Manage).await?;
    state.live.end(&state.db, session).await?;
    Ok(StatusCode::NO_CONTENT)
}

struct LinkTarget {
    session: Uuid,
    tenant: Uuid,
    name: String,
    access: SessionAccess,
    anonymous_control: bool,
}

impl LinkTarget {
    fn login_required(&self) -> bool {
        self.access == SessionAccess::Control && !self.anonymous_control
    }
}

/// Refuses a link that takes a login to somebody who is not a member. An
/// account alone says little on a server with several organisations, or of
/// somebody who has left this one.
async fn may_control(state: &AppState, user: &CurrentUser, target: &LinkTarget) -> AppResult<()> {
    if !target.login_required() {
        return Ok(());
    }
    match member(state, user, target.tenant).await {
        Ok(_) => Ok(()),
        Err(AppError::NotFound) => Err(AppError::Forbidden),
        Err(error) => Err(error),
    }
}

async fn resolve_link(state: &AppState, token: &str) -> AppResult<LinkTarget> {
    let row: Option<(Uuid, Uuid, String, bool, String)> = sqlx::query_as(
        "SELECT uuid, tenant_uuid, name, anonymous_control, watch_token FROM sessions
          WHERE (watch_token = $1 OR control_token = $1) AND ended_at IS NULL",
    )
    .bind(token)
    .fetch_optional(&state.db)
    .await?;
    let (session, tenant, name, anonymous_control, watch) = row.ok_or(AppError::NotFound)?;
    Ok(LinkTarget {
        session,
        tenant,
        name,
        access: if watch == token {
            SessionAccess::Watch
        } else {
            SessionAccess::Control
        },
        anonymous_control,
    })
}

/// The session a member's address names — see [`member_link`]. A link's token
/// is never written like one.
fn member_address(token: &str) -> Option<Uuid> {
    Uuid::parse_str(token)
        .ok()
        .filter(|session| session.to_string() == token)
}

/// What a session link leads to. Needs no login, except for the address
/// members use.
#[utoipa::path(get, path = "/links/{token}", tag = "sessions",
    params(("token" = String, Path)), responses((status = 200, body = SessionLink)))]
pub async fn link_info(
    State(state): State<AppState>,
    Path(token): Path<String>,
    MaybeUser(user): MaybeUser,
) -> AppResult<Json<SessionLink>> {
    if let Some(session) = member_address(&token) {
        let user = user.ok_or(AppError::Unauthorized)?;
        let access = access_as_member(&state, &user, session).await?;
        let name = sqlx::query_scalar("SELECT name FROM sessions WHERE uuid = $1")
            .bind(session)
            .fetch_one(&state.db)
            .await?;
        return Ok(Json(SessionLink {
            session,
            name,
            access,
            login_required: true,
        }));
    }
    let target = resolve_link(&state, &token).await?;
    if let Some(user) = &user {
        may_control(&state, user, &target).await?;
    }
    Ok(Json(SessionLink {
        login_required: target.login_required(),
        session: target.session,
        name: target.name,
        access: target.access,
    }))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct SocketQuery {
    /// The token of a session link. Without one, the user's membership
    /// decides.
    pub link: Option<String>,
}

/// The socket a presenting device, a console or a viewer connects to. The
/// messages are `SessionServerMessage` and `SessionClientMessage` of the
/// `cantara-api` crate, as JSON text frames.
#[utoipa::path(get, path = "/sessions/{session}/socket", tag = "sessions",
    params(("session" = Uuid, Path), SocketQuery), responses((status = 101)))]
pub async fn socket(
    State(state): State<AppState>,
    Path(session): Path<Uuid>,
    Query(query): Query<SocketQuery>,
    headers: HeaderMap,
    user: MaybeUser,
    upgrade: WebSocketUpgrade,
) -> AppResult<Response> {
    let access = access_of(&state, session, query.link.as_deref(), &headers, user).await?;
    let live = state.live.get(&state.db, session).await?;
    let entry = Entry {
        session,
        link: query.link,
        headers,
    };
    let upgrade = upgrade
        .max_message_size(LARGEST_MESSAGE)
        .max_frame_size(LARGEST_MESSAGE);
    Ok(upgrade.on_upgrade(move |socket| serve(state, live, entry, access, socket)))
}

/// What a request may do with a session: by the link it carries, or by the
/// user's membership where it carries none.
async fn access_of(
    state: &AppState,
    session: Uuid,
    link: Option<&str>,
    headers: &HeaderMap,
    user: MaybeUser,
) -> AppResult<SessionAccess> {
    // A page elsewhere may make a request here and the browser would send the
    // cookie along; such a request is treated as anonymous.
    let foreign = headers
        .get(ORIGIN)
        .and_then(|origin| origin.to_str().ok())
        .is_some_and(|origin| origin != origin_of(&state.config.public_url));
    let user = if foreign { None } else { user.0 };

    match link.filter(|token| member_address(token) != Some(session)) {
        Some(token) => {
            let target = resolve_link(state, token).await?;
            if target.session != session {
                return Err(AppError::NotFound);
            }
            if target.login_required() {
                may_control(state, &user.ok_or(AppError::Unauthorized)?, &target).await?;
            }
            Ok(target.access)
        }
        None => {
            let user = user.ok_or(AppError::Unauthorized)?;
            access_as_member(state, &user, session).await
        }
    }
}

/// What `user` may do with a session as a member of its tenant.
async fn access_as_member(
    state: &AppState,
    user: &CurrentUser,
    session: Uuid,
) -> AppResult<SessionAccess> {
    let tenant: Uuid =
        sqlx::query_scalar("SELECT tenant_uuid FROM sessions WHERE uuid = $1 AND ended_at IS NULL")
            .bind(session)
            .fetch_one(&state.db)
            .await?;
    let member = member(state, user, tenant).await?;
    Ok(require_rights(state, &member, session, Role::Read)
        .await?
        .access)
}

/// Hands a picture or document the presentation shows to the server, under
/// the path the slides name it by. Only for whoever may control the session —
/// in practice the computer presenting.
#[utoipa::path(put, path = "/sessions/{session}/media", tag = "sessions",
    params(("session" = Uuid, Path), cantara_api::SessionMediaQuery),
    request_body(content_type = "application/octet-stream", content = Vec<u8>),
    responses((status = 204)))]
pub async fn put_media(
    State(state): State<AppState>,
    Path(session): Path<Uuid>,
    Query(query): Query<cantara_api::SessionMediaQuery>,
    headers: HeaderMap,
    user: MaybeUser,
    body: axum::body::Body,
) -> AppResult<StatusCode> {
    if access_of(&state, session, query.link.as_deref(), &headers, user).await?
        != SessionAccess::Control
    {
        return Err(AppError::Forbidden);
    }
    if query.path.is_empty() || query.path.len() > 4096 {
        return Err(AppError::BadRequest("a path is needed".to_string()));
    }
    // What is on its way takes room as well, so only a few may be at a time.
    let live = state.live.get(&state.db, session).await?;
    let _turn = live.uploads.acquire().await.map_err(AppError::internal)?;
    let tenant: Uuid = sqlx::query_scalar("SELECT tenant_uuid FROM sessions WHERE uuid = $1")
        .bind(session)
        .fetch_one(&state.db)
        .await?;
    let kind = ItemKind::of(&query.path);
    let largest = upload_limits::of_tenant(&state, tenant).await?.of(kind);
    let left = quota::left_for_session(&state, session).await?;
    let mut incoming = state.blobs.incoming(largest.min(left))?;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| AppError::BadRequest(error.to_string()))?;
        incoming.write(&chunk).map_err(|error| match error {
            AppError::TooLarge if left < largest => AppError::QuotaExceeded,
            AppError::TooLarge => AppError::TooLargeFor {
                kind,
                limit: largest,
            },
            other => other,
        })?;
    }
    let received = incoming.finish()?;
    let sha256 = received.sha256.clone();
    let size = received.size as i64;
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM session_media WHERE session_uuid = $1 AND path = $2 AND sha256 = $3)",
    )
    .bind(session)
    .bind(&query.path)
    .bind(&sha256)
    .fetch_one(&state.db)
    .await?;
    if !known {
        quota::check_tenant(&state, tenant, &sha256, received.size).await?;
        quota::count_for_session(&state, session, received.size).await?;
    }
    state.blobs.store(received).await?;
    let file_name = query
        .path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("file")
        .to_string();
    let mut tx = state.db.begin().await?;
    sqlx::query("INSERT INTO blobs (sha256, size) VALUES ($1, $2) ON CONFLICT (sha256) DO UPDATE SET created_at = now()")
        .bind(&sha256)
        .bind(size)
        .execute(&mut *tx)
        .await?;
    shows(&mut tx, session, &query.path, &sha256, &file_name).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Notes what the file is that the slides of a presentation call `path`.
async fn shows(
    tx: &mut sqlx::PgConnection,
    session: Uuid,
    path: &str,
    sha256: &str,
    file_name: &str,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO session_media (session_uuid, path, sha256, file_name) VALUES ($1, $2, $3, $4)
         ON CONFLICT (session_uuid, path) DO UPDATE SET sha256 = EXCLUDED.sha256, file_name = EXCLUDED.file_name",
    )
    .bind(session)
    .bind(path)
    .bind(sha256)
    .bind(file_name)
    .execute(tx)
    .await?;
    Ok(())
}

/// Shows a file of a library in the presentation, without handing over what
/// the server has already. A browser that presents a video plays it from the
/// server and has nothing to hand over.
///
/// Only for whoever may read the library: everybody who watches sees the file
/// from then on. It takes no room, and so does not count towards what a
/// presentation may hand over.
#[utoipa::path(post, path = "/sessions/{session}/media/from-library", tag = "sessions",
    params(("session" = Uuid, Path)),
    request_body = cantara_api::SessionMediaFromLibrary,
    responses((status = 204), (status = 403), (status = 404)))]
pub async fn media_from_library(
    State(state): State<AppState>,
    Path(session): Path<Uuid>,
    headers: HeaderMap,
    user: CurrentUser,
    Json(shown): Json<cantara_api::SessionMediaFromLibrary>,
) -> AppResult<StatusCode> {
    if shown.path.is_empty() || shown.path.len() > 4096 {
        return Err(AppError::BadRequest("a path is needed".to_string()));
    }
    let tenant: Uuid =
        sqlx::query_scalar("SELECT tenant_uuid FROM sessions WHERE uuid = $1 AND ended_at IS NULL")
            .bind(session)
            .fetch_one(&state.db)
            .await?;
    let member = member(&state, &user, tenant).await?;
    if access_of(&state, session, None, &headers, MaybeUser(Some(user))).await?
        != SessionAccess::Control
    {
        return Err(AppError::Forbidden);
    }
    let location = store::locate_version(&state, tenant, shown.version).await?;
    require(
        &state,
        &member,
        ResourceKind::Library,
        location.library,
        Role::Read,
    )
    .await?;
    let mut tx = state.db.begin().await?;
    // As if it had been handed over just now, so that it is not collected
    // between the item going and the presentation having it.
    sqlx::query("UPDATE blobs SET created_at = now() WHERE sha256 = $1")
        .bind(&location.sha256)
        .execute(&mut *tx)
        .await?;
    shows(
        &mut tx,
        session,
        &shown.path,
        &location.sha256,
        &location.file_name,
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A picture or document of the presentation, for whoever may watch it.
#[utoipa::path(get, path = "/sessions/{session}/media", tag = "sessions",
    params(("session" = Uuid, Path), cantara_api::SessionMediaQuery),
    responses((status = 200, content_type = "application/octet-stream"), (status = 404)))]
pub async fn get_media(
    State(state): State<AppState>,
    Path(session): Path<Uuid>,
    Query(query): Query<cantara_api::SessionMediaQuery>,
    headers: HeaderMap,
    user: MaybeUser,
    request: axum::extract::Request,
) -> AppResult<Response> {
    access_of(&state, session, query.link.as_deref(), &headers, user).await?;
    let (sha256, file_name): (String, String) = sqlx::query_as(
        "SELECT sha256, file_name FROM session_media WHERE session_uuid = $1 AND path = $2",
    )
    .bind(session)
    .bind(&query.path)
    .fetch_one(&state.db)
    .await?;
    crate::api::libraries::serve_blob(&state, &sha256, &file_name, request).await
}

fn text(message: &SessionServerMessage) -> Option<Message> {
    serde_json::to_string(message)
        .ok()
        .map(|text| Message::Text(text.into()))
}

/// The whole state, and the revision it has, which is noted in `sent`.
async fn snapshot(live: &Live, access: SessionAccess, sent: &mut i64) -> Option<Message> {
    let (revision, state) = live.snapshot().await;
    *sent = revision;
    text(&SessionServerMessage::Snapshot {
        revision,
        state,
        access,
    })
}

/// The most a message to a presentation may hold. The longest is a whole
/// presentation, which names its pictures and does not contain them.
const LARGEST_MESSAGE: usize = 16 * 1024 * 1024;

/// How often somebody connected is asked again whether they may be. A
/// membership, a grant or a login can end while a presentation runs.
const ASK_AGAIN: std::time::Duration = std::time::Duration::from_secs(30);

/// What a connection was let in with.
struct Entry {
    session: Uuid,
    link: Option<String>,
    headers: HeaderMap,
}

impl Entry {
    /// What it lets in to by now, and `None` where that is nothing any more.
    /// A question that cannot be answered — the database is away for a moment —
    /// changes nothing: it is no reason to end a presentation.
    async fn access_now(&self, state: &AppState, before: SessionAccess) -> Option<SessionAccess> {
        let access = async {
            let user = user_of_headers(state, &self.headers).await?;
            access_of(
                state,
                self.session,
                self.link.as_deref(),
                &self.headers,
                user,
            )
            .await
        };
        match access.await {
            Ok(access) => Some(access),
            Err(AppError::Unauthorized | AppError::Forbidden | AppError::NotFound) => None,
            Err(_) => Some(before),
        }
    }
}

async fn serve(
    state: AppState,
    live: Arc<Live>,
    entry: Entry,
    mut access: SessionAccess,
    socket: WebSocket,
) {
    let mut ask_again =
        tokio::time::interval_at(tokio::time::Instant::now() + ASK_AGAIN, ASK_AGAIN);
    ask_again.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let (mut sender, mut receiver) = socket.split();
    let mut events = live.subscribe();
    let mut sent = 0;
    live.join();

    if let Some(message) = snapshot(&live, access, &mut sent).await
        && sender.send(message).await.is_err()
    {
        live.leave();
        return;
    }

    loop {
        let mut ask = false;
        tokio::select! {
            _ = ask_again.tick() => ask = true,
            event = events.recv() => {
                let message = match event {
                    Ok(Event::AccessChanged) => {
                        ask = true;
                        None
                    }
                    // One answer for each change, because whoever sent it counts
                    // them. Where the state went out with a later change in it
                    // already, it goes out again rather than back.
                    Ok(Event::Replaced) => snapshot(&live, access, &mut sent).await,
                    Ok(Event::Patched { revision, .. }) if revision <= sent => snapshot(&live, access, &mut sent).await,
                    Ok(Event::Patched { revision, changes }) => {
                        sent = revision;
                        text(&SessionServerMessage::Patch { revision, changes })
                    }
                    Ok(Event::Viewers(count)) => text(&SessionServerMessage::Viewers { count }),
                    Ok(Event::Ended) => {
                        if let Some(message) = text(&SessionServerMessage::Ended) {
                            let _ = sender.send(message).await;
                        }
                        break;
                    }
                    // Too far behind to catch up change by change: start over.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => snapshot(&live, access, &mut sent).await,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                };
                if let Some(message) = message
                    && sender.send(message).await.is_err() {
                        break;
                    }
            }
            incoming = receiver.next() => {
                let Some(Ok(incoming)) = incoming else { break };
                let Message::Text(body) = incoming else {
                    if matches!(incoming, Message::Close(_)) { break; }
                    continue;
                };
                let reply = match serde_json::from_str::<SessionClientMessage>(body.as_str()) {
                    Err(error) => Some(format!("not a message: {error}")),
                    Ok(SessionClientMessage::Resync) => {
                        if let Some(message) = snapshot(&live, access, &mut sent).await
                            && sender.send(message).await.is_err() { break; }
                        None
                    }
                    Ok(_) if access != SessionAccess::Control => Some("this link may only watch".to_string()),
                    Ok(SessionClientMessage::Replace { state: presented }) => {
                        live.replace(&state.db, presented).await.err().map(|error| error.to_string())
                    }
                    Ok(SessionClientMessage::Patch { changes }) => {
                        live.patch(&state.db, changes).await.err().map(|error| error.to_string())
                    }
                    Ok(SessionClientMessage::End) => {
                        state.live.end(&state.db, live.uuid).await.err().map(|error| error.to_string())
                    }
                };
                if let Some(message) = reply.and_then(|message| text(&SessionServerMessage::Error { message }))
                    && sender.send(message).await.is_err() { break; }
            }
        }
        if ask {
            let Some(now) = entry.access_now(&state, access).await else {
                // For them it is over, and their screen should say so.
                if let Some(message) = text(&SessionServerMessage::Ended) {
                    let _ = sender.send(message).await;
                }
                break;
            };
            if now != access {
                access = now;
                if let Some(message) = snapshot(&live, access, &mut sent).await
                    && sender.send(message).await.is_err()
                {
                    break;
                }
            }
        }
    }
    live.leave();
}
