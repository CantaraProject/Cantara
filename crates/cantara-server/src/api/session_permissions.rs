//! What a tenant's members may do with a presentation running on the server,
//! and what they may do where nobody said anything else.

use axum::Json;
use axum::extract::{Path, State};
use cantara_api::{ResourceKind, Role, SessionAccess, SessionGrantee, SessionPermission};
use sqlx::PgConnection;
use std::collections::HashSet;
use uuid::Uuid;

use crate::api::grants::resource_role;
use crate::auth::{CurrentUser, Member, member};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

fn access_str(access: SessionAccess) -> &'static str {
    match access {
        SessionAccess::Watch => "watch",
        SessionAccess::Team => "team",
        SessionAccess::Control => "control",
    }
}

fn parse_access(access: &str) -> SessionAccess {
    match access {
        "control" => SessionAccess::Control,
        "team" => SessionAccess::Team,
        _ => SessionAccess::Watch,
    }
}

/// What somebody may do with a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rights {
    pub access: SessionAccess,
    pub role: Role,
}

impl Rights {
    pub const OWNER: Rights = Rights {
        access: SessionAccess::Control,
        role: Role::Manage,
    };
}

/// What `member` may do with a session, all things considered: owning it,
/// being an admin, grants, and its permissions. `None` also for a session
/// that does not exist in the member's tenant.
pub async fn rights(state: &AppState, member: &Member, session: Uuid) -> AppResult<Option<Rights>> {
    let role = resource_role(state, member, ResourceKind::Session, session).await?;
    let permitted: Vec<String> = sqlx::query_scalar(
        "SELECT access FROM session_permissions
          WHERE tenant_uuid = $1 AND session_uuid = $2
            AND ((user_uuid IS NULL AND group_uuid IS NULL)
                 OR user_uuid = $3 OR group_uuid = ANY($4))",
    )
    .bind(member.tenant)
    .bind(session)
    .bind(member.user.uuid)
    .bind(&member.groups)
    .fetch_all(&state.db)
    .await?;
    let permitted = permitted.iter().map(|access| parse_access(access)).max();
    let by_role = role.map(|role| match role {
        Role::Read => SessionAccess::Watch,
        Role::Write | Role::Manage => SessionAccess::Control,
    });
    let by_permission = permitted.map(|access| match access {
        SessionAccess::Watch | SessionAccess::Team => Role::Read,
        SessionAccess::Control => Role::Write,
    });
    Ok(by_role
        .max(permitted)
        .zip(role.max(by_permission))
        .map(|(access, role)| Rights { access, role }))
}

/// Like [`rights`], refusing below `needed`.
pub async fn require_rights(
    state: &AppState,
    member: &Member,
    session: Uuid,
    needed: Role,
) -> AppResult<Rights> {
    match rights(state, member, session).await? {
        None => Err(AppError::NotFound),
        Some(rights) if rights.role < needed => Err(AppError::Forbidden),
        Some(rights) => Ok(rights),
    }
}

/// The permissions of a session, or the tenant's defaults.
pub async fn read(
    state: &AppState,
    tenant: Uuid,
    session: Option<Uuid>,
) -> AppResult<Vec<SessionPermission>> {
    let rows: Vec<(
        Option<Uuid>,
        Option<Uuid>,
        Option<String>,
        Option<String>,
        String,
    )> = sqlx::query_as(
        "SELECT p.user_uuid, p.group_uuid, u.display_name, g.name, p.access
           FROM session_permissions p
           LEFT JOIN users u ON u.uuid = p.user_uuid
           LEFT JOIN groups g ON g.uuid = p.group_uuid
          WHERE p.tenant_uuid = $1 AND p.session_uuid IS NOT DISTINCT FROM $2
          ORDER BY p.user_uuid IS NOT NULL, p.group_uuid IS NOT NULL,
                   coalesce(g.name, u.display_name)",
    )
    .bind(tenant)
    .bind(session)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(user, group, user_name, group_name, access)| {
            let (grantee, name) = match (user, group) {
                (Some(user), _) => (SessionGrantee::User(user), user_name),
                (_, Some(group)) => (SessionGrantee::Group(group), group_name),
                _ => (SessionGrantee::Everyone, None),
            };
            SessionPermission {
                grantee,
                grantee_name: name.unwrap_or_default(),
                access: parse_access(&access),
            }
        })
        .collect())
}

/// Replaces the permissions of a session, or the tenant's defaults. Only the
/// tenant's own members and groups can be named, each once.
pub async fn write(
    db: &mut PgConnection,
    tenant: Uuid,
    session: Option<Uuid>,
    permissions: &[SessionPermission],
) -> AppResult<()> {
    let mut named = HashSet::new();
    if !permissions
        .iter()
        .all(|permission| named.insert(permission.grantee))
    {
        return Err(AppError::BadRequest(
            "somebody is named more than once".to_string(),
        ));
    }
    // Two people saving at the same time: one after the other, so that what
    // is left is what one of them wanted and not both lists together.
    sqlx::query("SELECT 1 FROM tenants WHERE uuid = $1 FOR UPDATE")
        .bind(tenant)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        "DELETE FROM session_permissions
          WHERE tenant_uuid = $1 AND session_uuid IS NOT DISTINCT FROM $2",
    )
    .bind(tenant)
    .bind(session)
    .execute(&mut *db)
    .await?;
    for permission in permissions {
        let (user, group) = match permission.grantee {
            SessionGrantee::Everyone => (None, None),
            SessionGrantee::User(user) => (Some(user), None),
            SessionGrantee::Group(group) => (None, Some(group)),
        };
        let known: bool = sqlx::query_scalar(
            "SELECT ($2::uuid IS NULL OR EXISTS (
                        SELECT 1 FROM memberships WHERE tenant_uuid = $1 AND user_uuid = $2))
                AND ($3::uuid IS NULL OR EXISTS (
                        SELECT 1 FROM groups WHERE tenant_uuid = $1 AND uuid = $3))",
        )
        .bind(tenant)
        .bind(user)
        .bind(group)
        .fetch_one(&mut *db)
        .await?;
        if !known {
            return Err(AppError::BadRequest(
                "not a member or a group of this tenant".to_string(),
            ));
        }
        sqlx::query(
            "INSERT INTO session_permissions (uuid, tenant_uuid, session_uuid, user_uuid, group_uuid, access)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(Uuid::now_v7())
        .bind(tenant)
        .bind(session)
        .bind(user)
        .bind(group)
        .bind(access_str(permission.access))
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}

/// Gives a session that was just opened the tenant's defaults. A copy, so
/// that changing the defaults changes no presentation that is running.
pub async fn copy_defaults(db: &mut PgConnection, tenant: Uuid, session: Uuid) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO session_permissions (uuid, tenant_uuid, session_uuid, user_uuid, group_uuid, access)
         SELECT gen_random_uuid(), tenant_uuid, $2, user_uuid, group_uuid, access
           FROM session_permissions WHERE tenant_uuid = $1 AND session_uuid IS NULL",
    )
    .bind(tenant)
    .bind(session)
    .execute(db)
    .await?;
    Ok(())
}

/// What members may do with a presentation whose owner said nothing else.
#[utoipa::path(get, path = "/tenants/{tenant}/session-permissions", tag = "sessions",
    params(("tenant" = Uuid, Path)), responses((status = 200, body = [SessionPermission])))]
pub async fn defaults(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(tenant): Path<Uuid>,
) -> AppResult<Json<Vec<SessionPermission>>> {
    member(&state, &user, tenant).await?;
    Ok(Json(read(&state, tenant, None).await?))
}

/// Replaces the tenant's defaults. Presentations already opened keep theirs.
#[utoipa::path(put, path = "/tenants/{tenant}/session-permissions", tag = "sessions", request_body = Vec<SessionPermission>,
    params(("tenant" = Uuid, Path)), responses((status = 200, body = [SessionPermission])))]
pub async fn save_defaults(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(tenant): Path<Uuid>,
    Json(request): Json<Vec<SessionPermission>>,
) -> AppResult<Json<Vec<SessionPermission>>> {
    member(&state, &user, tenant).await?.require_admin()?;
    let mut tx = state.db.begin().await?;
    write(&mut tx, tenant, None, &request).await?;
    tx.commit().await?;
    Ok(Json(read(&state, tenant, None).await?))
}
