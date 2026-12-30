//! Links that open an account: to confirm the address of a new one, and to
//! set a new password.
//!
//! Neither page says whether an address has an account here. What there is to
//! say goes to that address, and is worked out after the answer has gone, so
//! that the time it takes says nothing either.

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::auth::{CurrentUser, end_every_login};
use crate::error::{AppError, AppResult};
use crate::secrets::{hash_token, random_token};
use crate::state::AppState;

/// How long either link is valid.
const VALID_HOURS: i64 = 24;

/// How many messages one address is sent in an hour. Anybody can have them
/// sent to anybody.
const MAILS_PER_HOUR: usize = 5;

fn may_be_mailed(state: &AppState, email: &str) -> bool {
    let key = format!("mail:{}", email.to_lowercase());
    state
        .limiter
        .attempt_within(&key, MAILS_PER_HOUR, std::time::Duration::from_secs(3600))
}

/// Whether new accounts have to be confirmed by e-mail: wherever that can be
/// sent. Without it, registering makes the account at once.
pub fn confirms_accounts(state: &AppState) -> bool {
    state.mailer.is_on()
}

/// Whether somebody can have a link for a new password sent to them.
pub fn resets_passwords(state: &AppState) -> bool {
    state.mailer.is_on() && state.config.password_login
}

/// Sends whoever the address belongs to a link that makes the account — or
/// tells them that they have one.
pub fn ask_for_account(
    state: &AppState,
    email: String,
    display_name: String,
    password_hash: String,
    next: String,
) {
    if !may_be_mailed(state, &email) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(error) = send_account(&state, &email, &display_name, &password_hash, &next).await
        {
            tracing::warn!("the message about a new account could not be sent: {error}");
        }
    });
}

async fn send_account(
    state: &AppState,
    email: &str,
    display_name: &str,
    password_hash: &str,
    next: &str,
) -> AppResult<()> {
    let known: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE lower(email) = lower($1))")
            .bind(email)
            .fetch_one(&state.db)
            .await?;
    let server = &state.config.name;
    if known {
        return state
            .mailer
            .account_exists(email, server, &format!("{}/login", state.config.public_url))
            .await
            .map_err(AppError::Internal);
    }
    let token = random_token()?;
    sqlx::query(
        "INSERT INTO pending_accounts (token_hash, email, display_name, password_hash, next, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(hash_token(&token))
    .bind(email)
    .bind(display_name)
    .bind(password_hash)
    .bind(next)
    .bind(Utc::now() + Duration::hours(VALID_HOURS))
    .execute(&state.db)
    .await?;
    state
        .mailer
        .confirm_account(
            email,
            server,
            &format!("{}/confirm/{token}", state.config.public_url),
        )
        .await
        .map_err(AppError::Internal)
}

/// Whether the link still makes an account.
pub async fn account_is_pending(state: &AppState, token: &str) -> AppResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pending_accounts WHERE token_hash = $1 AND expires_at > now())",
    )
    .bind(hash_token(token))
    .fetch_one(&state.db)
    .await?)
}

/// Makes the account the link was sent for, and says where to go next.
pub async fn confirm_account(state: &AppState, token: &str) -> AppResult<(CurrentUser, String)> {
    if !state.config.registration_open {
        // Closed since the link was sent.
        return Err(AppError::NotFound);
    }
    let mut tx = state.db.begin().await?;
    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "DELETE FROM pending_accounts WHERE token_hash = $1 AND expires_at > now()
         RETURNING email, display_name, password_hash, next",
    )
    .bind(hash_token(token))
    .fetch_optional(&mut *tx)
    .await?;
    let (email, display_name, password_hash, next) = row.ok_or(AppError::NotFound)?;
    let user = CurrentUser {
        uuid: Uuid::now_v7(),
        email,
        display_name,
        is_server_admin: false,
    };
    sqlx::query(
        "INSERT INTO users (uuid, email, display_name, password_hash, email_verified)
         VALUES ($1, $2, $3, $4, true)",
    )
    .bind(user.uuid)
    .bind(&user.email)
    .bind(&user.display_name)
    .bind(password_hash)
    .execute(&mut *tx)
    .await?;
    // Whatever else was asked for with this address.
    sqlx::query("DELETE FROM pending_accounts WHERE lower(email) = lower($1)")
        .bind(&user.email)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    crate::api::account::admit(state, &user, None).await?;
    Ok((user, next))
}

/// A link to set a new password with.
pub async fn password_link(
    state: &AppState,
    user: Uuid,
    mailed: bool,
) -> AppResult<(String, DateTime<Utc>)> {
    let token = random_token()?;
    let expires_at = Utc::now() + Duration::hours(VALID_HOURS);
    sqlx::query(
        "INSERT INTO password_resets (token_hash, user_uuid, mailed, expires_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(hash_token(&token))
    .bind(user)
    .bind(mailed)
    .bind(expires_at)
    .execute(&state.db)
    .await?;
    Ok((
        format!("{}/reset/{token}", state.config.public_url),
        expires_at,
    ))
}

/// Sends the account with this address, if there is one, a link for a new
/// password. One that only ever logs in through a provider is sent nothing:
/// whether its owner may come in is for the provider to say.
pub fn ask_for_password(state: &AppState, email: &str) {
    let email = email.trim().to_string();
    if email.len() > 254 || !may_be_mailed(state, &email) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let sent = async {
            let account: Option<(Uuid, String)> = sqlx::query_as(
                "SELECT uuid, email FROM users
                  WHERE lower(email) = lower($1) AND NOT disabled AND password_hash IS NOT NULL",
            )
            .bind(&email)
            .fetch_optional(&state.db)
            .await?;
            let Some((user, email)) = account else {
                return Ok(());
            };
            let (link, _) = password_link(&state, user, true).await?;
            state
                .mailer
                .reset_password(&email, &state.config.name, &link)
                .await
                .map_err(AppError::Internal)
        };
        if let Err(error) = sent.await {
            tracing::warn!("the link for a new password could not be sent: {error}");
        }
    });
}

/// Whether the link still sets a password.
pub async fn password_is_open(state: &AppState, token: &str) -> AppResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM password_resets r JOIN users u ON u.uuid = r.user_uuid
                         WHERE r.token_hash = $1 AND r.expires_at > now() AND NOT u.disabled)",
    )
    .bind(hash_token(token))
    .fetch_one(&state.db)
    .await?)
}

/// Sets the password of the account the link is for, and ends every login of
/// it.
pub async fn set_password(state: &AppState, token: &str, password: &str) -> AppResult<()> {
    crate::secrets::check_password_rules(password)?;
    if !password_is_open(state, token).await? {
        return Err(AppError::NotFound);
    }
    let password_hash = state.passwords.hash(password).await?;
    let mut tx = state.db.begin().await?;
    // The account first, as everywhere, so that no two of them wait for each
    // other.
    let (user, verified): (Uuid, bool) = sqlx::query_as(
        "SELECT uuid, email_verified FROM users
          WHERE uuid = (SELECT user_uuid FROM password_resets WHERE token_hash = $1)
            AND NOT disabled FOR UPDATE",
    )
    .bind(hash_token(token))
    .fetch_one(&mut *tx)
    .await?;
    let mailed: bool = sqlx::query_scalar(
        "DELETE FROM password_resets WHERE token_hash = $1 AND expires_at > now() RETURNING mailed",
    )
    .bind(hash_token(token))
    .fetch_one(&mut *tx)
    .await?;
    if mailed && !verified {
        // Whoever made the account need not be who its address belongs to, see
        // `oidc::shut_strangers_out`.
        sqlx::query("DELETE FROM oidc_identities WHERE user_uuid = $1")
            .bind(user)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE users SET password_hash = $2, email_verified = $3 WHERE uuid = $1")
        .bind(user)
        .bind(password_hash)
        .bind(verified || mailed)
        .execute(&mut *tx)
        .await?;
    end_every_login(&mut *tx, user).await?;
    tx.commit().await?;
    Ok(())
}

/// Forgets links nobody can use any more.
pub async fn forget_expired(state: &AppState) -> AppResult<()> {
    for expired in [
        "DELETE FROM pending_accounts WHERE expires_at < now()",
        "DELETE FROM password_resets WHERE expires_at < now()",
        "DELETE FROM auth_codes WHERE expires_at < now()",
        "DELETE FROM device_codes WHERE expires_at < now()",
    ] {
        sqlx::query(expired).execute(&state.db).await?;
    }
    Ok(())
}
