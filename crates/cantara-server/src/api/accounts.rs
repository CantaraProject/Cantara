//! The accounts of the server, for whoever runs it: keeping one out, and
//! giving somebody a link to a new password.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use cantara_api::{AccountInfo, PasswordLink, UpdateAccount, UserInfo};
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::account_links;
use crate::auth::{CurrentUser, end_every_login};
use crate::error::{AppError, AppResult};
use crate::invitations;
use crate::state::AppState;

fn require_server_admin(user: &CurrentUser) -> AppResult<()> {
    if user.is_server_admin {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

/// Every account on the server.
#[utoipa::path(get, path = "/accounts", tag = "account",
    responses((status = 200, body = [AccountInfo]), (status = 403, body = cantara_api::ApiError)))]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> AppResult<Json<Vec<AccountInfo>>> {
    require_server_admin(&user)?;
    let rows: Vec<(Uuid, String, String, bool, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT uuid, email, display_name, is_server_admin, disabled, created_at FROM users
          ORDER BY lower(display_name), uuid",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(
                |(uuid, email, display_name, is_server_admin, disabled, created_at)| AccountInfo {
                    user: UserInfo {
                        uuid,
                        email,
                        display_name,
                        is_server_admin,
                    },
                    disabled,
                    created_at,
                },
            )
            .collect(),
    ))
}

/// Keeps an account out, or lets it in again. Every login of a disabled
/// account ends, and so do the invitations it sent; what it stored stays.
#[utoipa::path(patch, path = "/accounts/{account}", tag = "account", request_body = UpdateAccount,
    params(("account" = Uuid, Path)), responses((status = 204), (status = 403, body = cantara_api::ApiError)))]
pub async fn update(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(account): Path<Uuid>,
    Json(request): Json<UpdateAccount>,
) -> AppResult<StatusCode> {
    require_server_admin(&user)?;
    if account == user.uuid {
        return Err(AppError::Conflict(
            "nobody can disable their own account".to_string(),
        ));
    }
    let mut tx = state.db.begin().await?;
    let updated = sqlx::query("UPDATE users SET disabled = $2 WHERE uuid = $1")
        .bind(account)
        .bind(request.disabled)
        .execute(&mut *tx)
        .await?;
    if updated.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    if request.disabled {
        end_every_login(&mut *tx, account).await?;
        invitations::withdraw_all_of(&mut *tx, account).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A link that sets a new password for the account, to be handed to whoever
/// it belongs to. Works without a mail server.
#[utoipa::path(post, path = "/accounts/{account}/password-link", tag = "account",
    params(("account" = Uuid, Path)), responses((status = 200, body = PasswordLink), (status = 403, body = cantara_api::ApiError)))]
pub async fn password_link(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(account): Path<Uuid>,
) -> AppResult<Json<PasswordLink>> {
    require_server_admin(&user)?;
    if !state.config.password_login {
        return Err(AppError::Conflict(
            "this server has no logins with a password".to_string(),
        ));
    }
    let there: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE uuid = $1 AND NOT disabled)")
            .bind(account)
            .fetch_one(&state.db)
            .await?;
    if !there {
        return Err(AppError::NotFound);
    }
    let (link, expires_at) = account_links::password_link(&state, account, false).await?;
    Ok(Json(PasswordLink { link, expires_at }))
}
