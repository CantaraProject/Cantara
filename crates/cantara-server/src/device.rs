//! Logging in a device that has no browser of its own — a tablet on a music
//! stand, a TV behind the stage, a computer whose browser cannot reach back
//! to it (RFC 8628, the device authorization grant).
//!
//! The device asks for a pair of codes (`POST /api/v1/auth/device`) and shows
//! the short one with an address. Somebody opens that address anywhere, logs
//! in, types the code in, is shown which device it belongs to and which account
//! it will use, and says yes (`/device`). The device, which has been asking all
//! along (`POST /api/v1/auth/device/token`), is then given a token like any
//! other program.
//!
//! The code can come with the address, and then a stranger can send somebody
//! the address of *their* device. What is shown before saying yes is all there
//! is against that.

use axum::Json;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::http::header::LOCATION;
use axum::response::{IntoResponse, Response};
use cantara_api::{
    ApiError, DESKTOP_CLIENT_ID, DeviceAuthorization, DeviceAuthorizationRequest,
    DeviceTokenRequest, TokenResponse,
};
use chrono::{Duration, Utc};
use serde::Deserialize;
use uuid::Uuid;

use crate::api::account::user_info;
use crate::auth::{MaybeUser, create_token_in, hold_user};
use crate::client_address::ClientAddress;
use crate::error::{AppError, AppResult};
use crate::pages::escape;
use crate::secrets::{hash_token, random_token};
use crate::state::AppState;

/// How long a pair of codes is good for.
const VALID_MINUTES: i64 = 10;
/// How often a device may ask, in seconds.
const INTERVAL: i64 = 5;
/// Letters that cannot be mistaken for one another or for digits, as RFC 8628
/// suggests: no vowels (no words), no I/O/0/1.
const ALPHABET: &[u8] = b"BCDFGHJKLMNPQRSTVWXZ";

fn user_code() -> AppResult<String> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(AppError::internal)?;
    let letters: String = bytes
        .iter()
        .map(|byte| ALPHABET[*byte as usize % ALPHABET.len()] as char)
        .collect();
    Ok(format!("{}-{}", &letters[..4], &letters[4..]))
}

/// What somebody typed, the way the codes are stored: capitals, one dash.
pub fn normalise_user_code(typed: &str) -> String {
    let letters: String = typed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if letters.len() == 8 {
        format!("{}-{}", &letters[..4], &letters[4..])
    } else {
        letters
    }
}

/// A device asks to be logged in.
#[utoipa::path(post, path = "/auth/device", tag = "account", request_body = DeviceAuthorizationRequest,
    responses((status = 200, body = DeviceAuthorization)))]
pub async fn authorize(
    State(state): State<AppState>,
    address: ClientAddress,
    Json(request): Json<DeviceAuthorizationRequest>,
) -> AppResult<Json<DeviceAuthorization>> {
    state.limiter.ask("device", &address)?;
    if request.client_id != DESKTOP_CLIENT_ID {
        return Err(AppError::BadRequest("unknown client".to_string()));
    }
    sqlx::query("DELETE FROM device_codes WHERE expires_at < now()")
        .execute(&state.db)
        .await?;

    let device_code = random_token()?;
    // A clash of user codes is possible, if unlikely; a second draw settles it.
    let mut code = user_code()?;
    for _ in 0..5 {
        let inserted = sqlx::query(
            "INSERT INTO device_codes (device_code_hash, user_code, device_name, expires_at)
             VALUES ($1, $2, $3, $4) ON CONFLICT (user_code) DO NOTHING",
        )
        .bind(hash_token(&device_code))
        .bind(&code)
        .bind(
            request
                .device_name
                .trim()
                .chars()
                .take(100)
                .collect::<String>(),
        )
        .bind(Utc::now() + Duration::minutes(VALID_MINUTES))
        .execute(&state.db)
        .await?;
        if inserted.rows_affected() == 1 {
            let verification_uri = format!("{}/device", state.config.public_url);
            return Ok(Json(DeviceAuthorization {
                device_code,
                verification_uri_complete: format!("{verification_uri}?code={code}"),
                user_code: code,
                verification_uri,
                expires_in: VALID_MINUTES * 60,
                interval: INTERVAL,
            }));
        }
        code = user_code()?;
    }
    Err(AppError::internal("no free user code"))
}

/// The device asks whether it has been let in.
#[utoipa::path(post, path = "/auth/device/token", tag = "account", request_body = DeviceTokenRequest,
    responses((status = 200, body = TokenResponse), (status = 400, body = ApiError)))]
pub async fn token(
    State(state): State<AppState>,
    Json(request): Json<DeviceTokenRequest>,
) -> AppResult<Json<TokenResponse>> {
    let hash = hash_token(&request.device_code);
    let row: Option<(Option<Uuid>, bool, Option<chrono::DateTime<Utc>>, chrono::DateTime<Utc>, String)> = sqlx::query_as(
        "SELECT user_uuid, denied, last_poll, expires_at, device_name FROM device_codes WHERE device_code_hash = $1",
    )
    .bind(&hash)
    .fetch_optional(&state.db)
    .await?;
    let Some((user, denied, last_poll, expires_at, device_name)) = row else {
        return Err(AppError::Device(
            "expired_token",
            "the code is not known or has expired".to_string(),
        ));
    };
    let forget = || sqlx::query("DELETE FROM device_codes WHERE device_code_hash = $1").bind(&hash);
    if expires_at < Utc::now() {
        forget().execute(&state.db).await?;
        return Err(AppError::Device(
            "expired_token",
            "the code has expired".to_string(),
        ));
    }
    if denied {
        forget().execute(&state.db).await?;
        return Err(AppError::Device(
            "access_denied",
            "the login was declined".to_string(),
        ));
    }
    let Some(user) = user else {
        if last_poll.is_some_and(|last| Utc::now() - last < Duration::seconds(INTERVAL)) {
            sqlx::query("UPDATE device_codes SET last_poll = now() WHERE device_code_hash = $1")
                .bind(&hash)
                .execute(&state.db)
                .await?;
            return Err(AppError::Device(
                "slow_down",
                "asking too often".to_string(),
            ));
        }
        sqlx::query("UPDATE device_codes SET last_poll = now() WHERE device_code_hash = $1")
            .bind(&hash)
            .execute(&state.db)
            .await?;
        return Err(AppError::Device(
            "authorization_pending",
            "waiting for the user".to_string(),
        ));
    };
    // Asked twice at the same time, only one is given a token; and one whose
    // owner has changed the password since is given none, see `account::token`.
    let used = || {
        AppError::Device(
            "expired_token",
            "the code is not known or has expired".to_string(),
        )
    };
    let mut tx = state.db.begin().await?;
    let user = hold_user(&mut *tx, user).await?.ok_or_else(used)?;
    let taken = forget().execute(&mut *tx).await?;
    if taken.rows_affected() == 0 {
        return Err(used());
    }
    let name = if device_name.is_empty() {
        "Cantara".to_string()
    } else {
        device_name
    };
    let access_token = create_token_in(&mut *tx, &state, user.uuid, "api", &name).await?;
    tx.commit().await?;
    Ok(Json(TokenResponse {
        access_token,
        user: user_info(&user),
    }))
}

// ── The page the code is typed into ──────────────────────────────────────────

#[derive(Deserialize)]
pub struct CodeQuery {
    pub code: Option<String>,
}

fn page(body: &str) -> Response {
    crate::pages::plain_page("Gerät verbinden / Connect a device", body)
}

fn code_form() -> Response {
    page(
        r#"<h1>Gerät verbinden</h1>
<p>Gib den Code ein, den das Gerät anzeigt. / Enter the code the device shows.</p>
<form method="get" action="/device">
<label for="code">Code</label>
<input id="code" name="code" autocomplete="off" autocapitalize="characters" required autofocus>
<button type="submit">Weiter / Continue</button>
</form>"#,
    )
}

fn unknown_code(code: &str) -> Response {
    page(&format!(
        "<h1>Unbekannter Code</h1><p class=\"error\">Den Code {} gibt es nicht (mehr). / That code is not known or has expired.</p>\
         <a class=\"button\" href=\"/device\">Noch einmal / Again</a>",
        escape(code)
    ))
}

/// Asks for the code and then, once there is one, whether its device may in.
pub async fn device_page(
    State(state): State<AppState>,
    user: MaybeUser,
    Query(query): Query<CodeQuery>,
) -> Response {
    let code = normalise_user_code(&query.code.unwrap_or_default());
    let Some(user) = user.0 else {
        let next = if code.is_empty() {
            "/device".to_string()
        } else {
            format!("/device?code={code}")
        };
        let encoded: String = url::form_urlencoded::byte_serialize(next.as_bytes()).collect();
        return (
            StatusCode::SEE_OTHER,
            [(LOCATION, format!("/login?next={encoded}"))],
        )
            .into_response();
    };
    if code.is_empty() {
        return code_form();
    }
    let waiting: Result<Option<String>, _> = sqlx::query_scalar(
        "SELECT device_name FROM device_codes
          WHERE user_code = $1 AND expires_at > now() AND user_uuid IS NULL AND NOT denied",
    )
    .bind(&code)
    .fetch_optional(&state.db)
    .await;
    let device = match waiting {
        Ok(Some(device)) if device.is_empty() => "Cantara".to_string(),
        Ok(Some(device)) => device,
        Ok(None) => return unknown_code(&code),
        Err(error) => return crate::pages::error_page(&error.to_string()),
    };
    page(&format!(
        r#"<h1>Gerät verbinden</h1>
<p>Dieses Gerät möchte sich mit deinem Konto anmelden. / This device asks to log in with your account.</p>
<p><strong>{device}</strong></p>
<p>Code: <strong>{code}</strong></p>
<p class="muted">Angemeldet als / Logged in as {account}</p>
<p>Erlaube es nur, wenn das Gerät vor dir steht und genau diesen Code anzeigt. Hat dir jemand diesen Link geschickt, lehne ab. /
Only allow it if the device is in front of you and shows this very code. If somebody sent you this link, deny it.</p>
<form method="post" action="/device">
<input type="hidden" name="user_code" value="{code}">
<button type="submit" name="decision" value="allow">Erlauben / Allow</button>
<button type="submit" name="decision" value="deny" class="secondary">Ablehnen / Deny</button>
</form>"#,
        device = escape(&device),
        code = escape(&code),
        account = escape(&user.email),
    ))
}

#[derive(Deserialize)]
pub struct DecisionForm {
    pub user_code: String,
    pub decision: String,
}

pub async fn device_submit(
    State(state): State<AppState>,
    user: MaybeUser,
    Form(form): Form<DecisionForm>,
) -> Response {
    let Some(user) = user.0 else {
        return (
            StatusCode::SEE_OTHER,
            [(LOCATION, "/login?next=/device".to_string())],
        )
            .into_response();
    };
    let code = normalise_user_code(&form.user_code);
    let allow = form.decision == "allow";
    let updated = sqlx::query(
        "UPDATE device_codes SET user_uuid = CASE WHEN $2 THEN $3 ELSE NULL END, denied = NOT $2
          WHERE user_code = $1 AND expires_at > now() AND user_uuid IS NULL AND NOT denied",
    )
    .bind(&code)
    .bind(allow)
    .bind(user.uuid)
    .execute(&state.db)
    .await;
    match updated {
        Ok(result) if result.rows_affected() == 1 => page(if allow {
            "<h1>Verbunden</h1><p>Das Gerät ist jetzt angemeldet. / The device is now logged in.</p>"
        } else {
            "<h1>Abgelehnt</h1><p>Das Gerät wurde nicht angemeldet. / The device was not logged in.</p>"
        }),
        Ok(_) => unknown_code(&code),
        Err(error) => crate::pages::error_page(&error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_codes_are_easy_to_type_and_read_back_however_typed() {
        let code = user_code().unwrap();
        assert_eq!(code.len(), 9);
        assert!(
            code.chars()
                .all(|c| c == '-' || ALPHABET.contains(&(c as u8)))
        );
        assert_eq!(normalise_user_code("wdjb mjht"), "WDJB-MJHT");
        assert_eq!(normalise_user_code("WDJB-MJHT"), "WDJB-MJHT");
    }
}
