//! Logging in through an OpenID Connect provider.
//!
//! `/auth/oidc/{provider}` sends the browser to the provider with a fresh
//! state, nonce and PKCE challenge, remembered in `oidc_states`;
//! `/auth/oidc/callback` takes the code back, checks the ID token and finds or
//! makes the account. An account is found by the provider's subject, or —
//! the first time — by a verified e-mail address the server knows; a new one
//! is only made where registration is open or an invitation for that address
//! is waiting.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use axum::extract::{Path, Query, State};
use axum::http::header::{LOCATION, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{Duration, Utc};
use openidconnect::core::{CoreAuthenticationFlow, CoreClient, CoreProviderMetadata};
use openidconnect::{
    AuthorizationCode, ClaimsVerificationError, ClientId, ClientSecret, CsrfToken, HttpRequest,
    HttpResponse, IssuerUrl, Nonce, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope,
    TokenResponse,
};
use serde::Deserialize;
use uuid::Uuid;

use openidconnect::reqwest;
use std::net::IpAddr;
use std::pin::Pin;

use crate::auth::{CurrentUser, cookie_value, create_token, session_cookie};
use crate::config::OidcProvider;
use crate::error::{AppError, AppResult};
use crate::pages;
use crate::state::AppState;

/// How long what a provider said about itself is believed. Its keys are part
/// of that, and one it has withdrawn — because somebody else has it — must not
/// open accounts here for much longer.
const KEPT: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// The providers, and what each one said about itself when it was last asked —
/// discovery is a network round trip, and its answer rarely changes.
pub struct OidcClients {
    providers: Vec<OidcProvider>,
    metadata: Mutex<HashMap<String, (Instant, CoreProviderMetadata)>>,
}

impl OidcClients {
    pub fn new(providers: Vec<OidcProvider>) -> OidcClients {
        OidcClients {
            providers,
            metadata: Mutex::new(HashMap::new()),
        }
    }
}

/// What talks to a provider.
///
/// Where an organisation names its own provider, its administrator says where
/// this server sends requests to — the issuer, and every address the issuer
/// answers with. On a server for several organisations that must not lead into
/// the network the server stands in; see [`Config::allow_private_oidc`].
///
/// [`Config::allow_private_oidc`]: crate::config::Config::allow_private_oidc
struct ProviderClient {
    client: reqwest::Client,
    public_only: bool,
}

/// The most a provider may answer with. A key set or a token is a few KiB.
const LARGEST_ANSWER: usize = 1024 * 1024;

/// Whether an address is one of the internet, and not of this machine or the
/// network around it.
pub fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_documentation()
                // "This network", carrier-grade NAT, protocol assignments,
                // benchmarks, and everything reserved, broadcast included.
                || a == 0
                || (a == 100 && (64..128).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (18..20).contains(&b))
                || a >= 240)
        }
        // Of IPv6 only what is given out to networks (2000::/3), without the
        // part that wraps an IPv4 address in it (6to4).
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_public(IpAddr::V4(v4)),
            None => v6.segments()[0] & 0xe000 == 0x2000 && v6.segments()[0] != 0x2002,
        },
    }
}

/// Looks a name up and keeps the public addresses. Done where the connection
/// is made, so that a name cannot answer differently the second time.
struct PublicOnly;

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let found: Vec<std::net::SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|address| is_public(address.ip()))
                .collect();
            if found.is_empty() {
                return Err(format!("{} has no public address", name.as_str()).into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

impl ProviderClient {
    fn new(public_only: bool) -> AppResult<ProviderClient> {
        let mut builder = reqwest::ClientBuilder::new()
            // Following redirects would let a provider point the server anywhere.
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(15));
        if public_only {
            builder = builder.dns_resolver(std::sync::Arc::new(PublicOnly));
        }
        Ok(ProviderClient {
            client: builder.build().map_err(AppError::internal)?,
            public_only,
        })
    }

    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, ClientError> {
        let request: reqwest::Request = request.try_into().map_err(Box::new)?;
        // An address written as a number is never looked up.
        if self.public_only && !leads_outside(request.url()) {
            return Err(ClientError::Other(format!(
                "{} is not a public https address",
                request.url()
            )));
        }
        let mut response = self.client.execute(request).await.map_err(Box::new)?;
        let mut answer = axum::http::Response::builder().status(response.status());
        for (name, value) in response.headers() {
            answer = answer.header(name, value);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(Box::new)? {
            if body.len() + chunk.len() > LARGEST_ANSWER {
                return Err(ClientError::Other("the answer is too large".to_string()));
            }
            body.extend_from_slice(&chunk);
        }
        answer.body(body).map_err(ClientError::Http)
    }
}

/// Whether an address is encrypted and does not name a machine of this network
/// by its number. A name is checked when it is looked up.
fn leads_outside(url: &url::Url) -> bool {
    url.scheme() == "https"
        && match url.host() {
            Some(url::Host::Ipv4(v4)) => is_public(IpAddr::V4(v4)),
            Some(url::Host::Ipv6(v6)) => is_public(IpAddr::V6(v6)),
            Some(url::Host::Domain(_)) => true,
            None => false,
        }
}

type ClientError = openidconnect::HttpClientError<reqwest::Error>;

impl<'c> openidconnect::AsyncHttpClient<'c> for ProviderClient {
    type Error = ClientError;
    type Future = Pin<Box<dyn Future<Output = Result<HttpResponse, ClientError>> + Send + 'c>>;

    fn call(&'c self, request: HttpRequest) -> Self::Future {
        Box::pin(self.send(request))
    }
}

/// The client for asking `provider`: one the deployment configured may be
/// anywhere, one an organisation brought where the deployment allows it.
fn http_client(state: &AppState, provider: &OidcProvider) -> AppResult<ProviderClient> {
    ProviderClient::new(provider.id.starts_with("t:") && !state.config.allow_private_oidc)
}

fn redirect_url(state: &AppState) -> AppResult<RedirectUrl> {
    RedirectUrl::new(format!("{}/auth/oidc/callback", state.config.public_url))
        .map_err(AppError::internal)
}

async fn metadata(state: &AppState, provider: &OidcProvider) -> AppResult<CoreProviderMetadata> {
    match state.oidc.known(&provider.id, Instant::now()) {
        Some(known) => Ok(known),
        None => discover(state, provider).await,
    }
}

/// Asks a provider about itself, whatever it said before.
async fn discover(state: &AppState, provider: &OidcProvider) -> AppResult<CoreProviderMetadata> {
    let issuer = IssuerUrl::new(provider.issuer.clone()).map_err(AppError::internal)?;
    let discovered = CoreProviderMetadata::discover_async(issuer, &http_client(state, provider)?)
        .await
        .map_err(|error| AppError::internal(format!("discovering {}: {error}", provider.issuer)))?;
    state
        .oidc
        .metadata
        .lock()
        .map_err(AppError::internal)?
        .insert(provider.id.clone(), (Instant::now(), discovered.clone()));
    Ok(discovered)
}

/// A provider and, for one an organisation brought itself, that
/// organisation and whether its people join it by logging in.
#[derive(Clone, Debug)]
struct Found {
    provider: OidcProvider,
    tenant: Option<(Uuid, bool)>,
}

/// The key a tenant's provider is known by in states and identities:
/// `t:{tenant uuid}:{slug}`. A global provider's key is its id.
pub fn tenant_key(tenant: Uuid, slug: &str) -> String {
    format!("t:{tenant}:{slug}")
}

async fn provider(state: &AppState, key: &str) -> AppResult<Found> {
    if let Some(rest) = key.strip_prefix("t:") {
        let (tenant, slug) = rest.split_once(':').ok_or(AppError::NotFound)?;
        let tenant = Uuid::parse_str(tenant).map_err(|_| AppError::NotFound)?;
        let row: Option<(String, String, String, Option<String>, bool)> = sqlx::query_as(
            "SELECT name, issuer, client_id, client_secret, auto_join FROM tenant_oidc_providers
              WHERE tenant_uuid = $1 AND slug = $2",
        )
        .bind(tenant)
        .bind(slug)
        .fetch_optional(&state.db)
        .await?;
        let (name, issuer, client_id, client_secret, auto_join) = row.ok_or(AppError::NotFound)?;
        return Ok(Found {
            provider: OidcProvider {
                id: key.to_string(),
                name,
                issuer,
                client_id,
                client_secret,
            },
            tenant: Some((tenant, auto_join)),
        });
    }
    state
        .oidc
        .providers
        .iter()
        .find(|provider| provider.id == key)
        .cloned()
        .map(|provider| Found {
            provider,
            tenant: None,
        })
        .ok_or(AppError::NotFound)
}

impl OidcClients {
    /// What a provider said about itself, if that is not too long ago.
    fn known(&self, key: &str, now: Instant) -> Option<CoreProviderMetadata> {
        let metadata = self.metadata.lock().ok()?;
        let (at, said) = metadata.get(key)?;
        (now.duration_since(*at) < KEPT).then(|| said.clone())
    }

    /// Forgets what a provider said about itself — after an admin changed or
    /// removed it.
    pub fn forget(&self, key: &str) {
        if let Ok(mut metadata) = self.metadata.lock() {
            metadata.remove(key);
        }
    }
}

/// The providers of every tenant, for the login page: (path, label).
pub async fn tenant_providers(state: &AppState) -> AppResult<Vec<(String, String)>> {
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT t.slug, p.slug, p.name, t.name FROM tenant_oidc_providers p JOIN tenants t ON t.uuid = p.tenant_uuid
          ORDER BY t.name, p.name",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(tenant, slug, name, tenant_name)| {
            let label = if state.config.single_tenant {
                name
            } else {
                format!("{name} ({tenant_name})")
            };
            (format!("t/{tenant}/{slug}"), label)
        })
        .collect())
}

#[derive(Deserialize)]
pub struct StartQuery {
    pub next: Option<String>,
}

/// Sends the browser to a provider the deployment configures.
pub async fn start(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<StartQuery>,
) -> AppResult<Response> {
    start_with(&state, &id, query).await
}

/// Sends the browser to a provider an organisation brought itself.
pub async fn start_tenant(
    State(state): State<AppState>,
    Path((tenant_slug, slug)): Path<(String, String)>,
    Query(query): Query<StartQuery>,
) -> AppResult<Response> {
    let tenant: Uuid = sqlx::query_scalar("SELECT uuid FROM tenants WHERE slug = $1")
        .bind(&tenant_slug)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    start_with(&state, &tenant_key(tenant, &slug), query).await
}

async fn start_with(state: &AppState, key: &str, query: StartQuery) -> AppResult<Response> {
    let state = state.clone();
    let provider = provider(&state, key).await?.provider;
    let metadata = metadata(&state, &provider).await?;
    let client = CoreClient::from_provider_metadata(
        metadata,
        ClientId::new(provider.client_id.clone()),
        provider.client_secret.clone().map(ClientSecret::new),
    )
    .set_redirect_uri(redirect_url(&state)?);

    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    let (url, csrf, nonce) = client
        .authorize_url(
            CoreAuthenticationFlow::AuthorizationCode,
            CsrfToken::new_random,
            Nonce::new_random,
        )
        .add_scope(Scope::new("email".to_string()))
        .add_scope(Scope::new("profile".to_string()))
        .set_pkce_challenge(challenge)
        .url();

    sqlx::query("DELETE FROM oidc_states WHERE expires_at < now()")
        .execute(&state.db)
        .await?;
    sqlx::query(
        "INSERT INTO oidc_states (state, provider, nonce, pkce_verifier, next, expires_at) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(csrf.secret())
    .bind(&provider.id)
    .bind(nonce.secret())
    .bind(verifier.secret())
    .bind(pages::safe_next(query.next.as_deref()))
    .bind(Utc::now() + Duration::minutes(10))
    .execute(&state.db)
    .await?;

    let mark = format!("{}; Max-Age=600", login_mark(&state, csrf.secret(), "1"));
    Ok((
        StatusCode::SEE_OTHER,
        [(LOCATION, url.to_string()), (SET_COOKIE, mark)],
    )
        .into_response())
}

/// The cookie that says a login was started in this browser.
///
/// Without it the address a provider sends somebody back to could be handed on:
/// whoever opened it would be logged in as the person who started that login,
/// and put their songs into a stranger's account. One cookie per login, named
/// after it, so that two tabs do not get in each other's way.
fn login_mark_name(login: &str) -> String {
    let name: String = login
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .take(64)
        .collect();
    format!("cantara_login_{name}")
}

fn login_mark(state: &AppState, login: &str, value: &str) -> String {
    let secure = if state.config.secure_cookies() {
        "; Secure"
    } else {
        ""
    };
    format!(
        "{}={value}; Path=/auth/oidc; HttpOnly; SameSite=Lax{secure}",
        login_mark_name(login)
    )
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

/// Where the provider sends the browser back to.
pub async fn callback(
    State(state): State<AppState>,
    Query(query): Query<CallbackQuery>,
    headers: HeaderMap,
) -> Response {
    let started_here = query
        .state
        .as_deref()
        .is_some_and(|login| cookie_value(&headers, &login_mark_name(login)).is_some());
    if !started_here {
        return pages::error_page(
            "Diese Anmeldung wurde nicht in diesem Browser begonnen. Bitte beginne sie neu. / \
             This login was not started in this browser. Please start again.",
        );
    }
    let over = query
        .state
        .as_deref()
        .map(|login| format!("{}; Max-Age=0", login_mark(&state, login, "")));
    let mut response = finished(&state, query).await;
    if let Some(over) = over.and_then(|over| HeaderValue::from_str(&over).ok()) {
        response.headers_mut().append(SET_COOKIE, over);
    }
    response
}

async fn finished(state: &AppState, query: CallbackQuery) -> Response {
    match finish(state, query).await {
        Ok((user, next)) => match create_token(state, user.uuid, "session", "").await {
            Ok(token) => (
                StatusCode::SEE_OTHER,
                [(LOCATION, next), (SET_COOKIE, session_cookie(state, &token).to_str().unwrap_or_default().to_string())],
            )
                .into_response(),
            Err(error) => pages::error_page(&error.to_string()),
        },
        Err(error) => pages::error_page(&match error {
            AppError::Forbidden => "Für dieses Konto gibt es auf diesem Server keinen Zugang. \
                                    Bitte lass dich einladen. / There is no access to this server for that account."
                .to_string(),
            other => other.to_string(),
        }),
    }
}

async fn finish(state: &AppState, query: CallbackQuery) -> AppResult<(CurrentUser, String)> {
    if let Some(error) = query.error {
        return Err(AppError::BadRequest(format!(
            "the provider refused: {error}"
        )));
    }
    let (code, csrf) = query
        .code
        .zip(query.state)
        .ok_or_else(|| AppError::BadRequest("the provider sent no code".to_string()))?;
    let (provider_id, nonce, verifier, next): (String, String, String, String) = sqlx::query_as(
        "DELETE FROM oidc_states WHERE state = $1 AND expires_at > now() RETURNING provider, nonce, pkce_verifier, next",
    )
    .bind(&csrf)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::BadRequest("the login took too long or was not started here".to_string()))?;

    let found = provider(state, &provider_id).await?;
    let provider = found.provider.clone();
    let metadata = metadata(state, &provider).await?;
    let client = |metadata| {
        CoreClient::from_provider_metadata(
            metadata,
            ClientId::new(provider.client_id.clone()),
            provider.client_secret.clone().map(ClientSecret::new),
        )
    };
    let asking = client(metadata).set_redirect_uri(redirect_url(state)?);

    let http = http_client(state, &provider)?;
    let response = asking
        .exchange_code(AuthorizationCode::new(code))
        .map_err(AppError::internal)?
        .set_pkce_verifier(PkceCodeVerifier::new(verifier))
        .request_async(&http)
        .await
        .map_err(|error| {
            AppError::BadRequest(format!("the provider did not accept the code: {error}"))
        })?;
    let id_token = response
        .id_token()
        .ok_or_else(|| AppError::BadRequest("the provider sent no ID token".to_string()))?;
    let nonce = Nonce::new(nonce);
    let claims = match id_token.claims(&asking.id_token_verifier(), &nonce) {
        // Signed with a key the provider did not have when it was last asked.
        // Providers change them, and nobody could log in until the old ones
        // are forgotten.
        Err(ClaimsVerificationError::SignatureVerification(_)) => {
            let asking = client(discover(state, &provider).await?);
            id_token.claims(&asking.id_token_verifier(), &nonce)
        }
        claims => claims,
    };
    let claims = claims
        .map_err(|error| AppError::BadRequest(format!("the ID token is not valid: {error}")))?;

    let subject = claims.subject().as_str().to_string();
    let email = claims.email().map(|email| email.as_str().to_string());
    let verified = claims.email_verified().unwrap_or(false);
    let name = claims
        .name()
        .and_then(|name| name.get(None))
        .map(|name| name.as_str().to_string())
        .or_else(|| email.clone())
        .unwrap_or_else(|| "Unbenannt".to_string());

    let user = find_or_create(
        state,
        &provider.id,
        found.tenant.map(|(tenant, _)| tenant),
        &subject,
        email.as_deref(),
        verified,
        &name,
    )
    .await;
    // An organisation's own provider vouches for its people: one that joins
    // them lets in an account nobody invited, and makes it a member.
    let user = match (user, found.tenant) {
        (Ok(user), Some((tenant, true))) => {
            join(state, tenant, &user).await?;
            user
        }
        (Err(AppError::Forbidden), Some((tenant, true))) => {
            let user = create_unasked(
                state,
                &provider.id,
                &subject,
                email.as_deref(),
                verified,
                &name,
            )
            .await?;
            join(state, tenant, &user).await?;
            user
        }
        (result, _) => result?,
    };
    Ok((user, next))
}

/// Makes `user` a member of `tenant`, if they are not one yet.
async fn join(state: &AppState, tenant: Uuid, user: &CurrentUser) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO memberships (tenant_uuid, user_uuid) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(tenant)
    .bind(user.uuid)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// An account for somebody an organisation's provider vouches for, where
/// neither an invitation nor open registration would have let them in.
async fn create_unasked(
    state: &AppState,
    provider: &str,
    subject: &str,
    email: Option<&str>,
    verified: bool,
    name: &str,
) -> AppResult<CurrentUser> {
    let email = email.filter(|_| verified).ok_or(AppError::Forbidden)?;
    let user = CurrentUser {
        uuid: Uuid::now_v7(),
        email: email.to_string(),
        display_name: name.to_string(),
        is_server_admin: false,
    };
    insert_user(state, &user, state.config.single_tenant).await?;
    sqlx::query(
        "INSERT INTO oidc_identities (uuid, user_uuid, provider, subject) VALUES ($1, $2, $3, $4)",
    )
    .bind(Uuid::now_v7())
    .bind(user.uuid)
    .bind(provider)
    .bind(subject)
    .execute(&state.db)
    .await?;
    Ok(user)
}

/// Whether an organisation's own provider may let somebody into `user`.
///
/// Whoever administers the organisation decides what that provider says, up to
/// and including whose address it vouches for. So it opens only accounts there
/// is nothing in beyond that organisation: not a server administrator's, and
/// not one that is in another organisation too. Asked at every login and not
/// only at the first — the account may have joined another one since, and the
/// provider may have been pointed somewhere else.
async fn within_reach(state: &AppState, tenant: Uuid, user: &CurrentUser) -> AppResult<bool> {
    if user.is_server_admin {
        return Ok(false);
    }
    let elsewhere: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM memberships WHERE user_uuid = $1 AND tenant_uuid <> $2)",
    )
    .bind(user.uuid)
    .bind(tenant)
    .fetch_one(&state.db)
    .await?;
    Ok(!elsewhere)
}

async fn is_member(state: &AppState, tenant: Uuid, user: &CurrentUser) -> AppResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM memberships WHERE user_uuid = $1 AND tenant_uuid = $2)",
    )
    .bind(user.uuid)
    .bind(tenant)
    .fetch_one(&state.db)
    .await?)
}

fn out_of_reach() -> AppError {
    AppError::BadRequest(
        "Dieses Konto gehört nicht allein zu dieser Organisation. Bitte melde dich auf der \
         Anmeldeseite des Servers an. / This account does not belong to this organisation alone. \
         Please log in on the login page of the server."
            .to_string(),
    )
}

async fn insert_user(state: &AppState, user: &CurrentUser, email_verified: bool) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO users (uuid, email, display_name, email_verified) VALUES ($1, $2, $3, $4)",
    )
    .bind(user.uuid)
    .bind(&user.email)
    .bind(&user.display_name)
    .bind(email_verified)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// Takes from an account whose address nobody has shown to be theirs whatever
/// its maker could still get in with, before it is opened to the person the
/// address belongs to.
///
/// Registering asks for an address and does not check it. Somebody could make
/// an account in another's name, wait for them to log in through their provider
/// and be in the same account from then on, with every invitation the other
/// takes up. Whoever did make it themselves loses the password, and can set a
/// new one.
///
/// `proven` says whether the address counts as shown from now on.
async fn shut_strangers_out(state: &AppState, user: &CurrentUser, proven: bool) -> AppResult<()> {
    let mut tx = state.db.begin().await?;
    // The row stays locked to the end, see `auth::create_session_for_password`.
    let (verified, has_password): (bool, bool) = sqlx::query_as(
        "SELECT email_verified, password_hash IS NOT NULL FROM users WHERE uuid = $1 FOR UPDATE",
    )
    .bind(user.uuid)
    .fetch_one(&mut *tx)
    .await?;
    if verified || !(proven || has_password) {
        return Ok(());
    }
    sqlx::query("UPDATE users SET password_hash = NULL, email_verified = $2 WHERE uuid = $1")
        .bind(user.uuid)
        .bind(proven)
        .execute(&mut *tx)
        .await?;
    for ways_in in [
        "DELETE FROM auth_tokens WHERE user_uuid = $1",
        // Tokens about to be fetched.
        "DELETE FROM auth_codes WHERE user_uuid = $1",
        "DELETE FROM device_codes WHERE user_uuid = $1",
    ] {
        sqlx::query(ways_in)
            .bind(user.uuid)
            .execute(&mut *tx)
            .await?;
    }
    if proven {
        // Logins through a provider that vouched for less.
        sqlx::query("DELETE FROM oidc_identities WHERE user_uuid = $1")
            .bind(user.uuid)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    tracing::info!(
        "the account {} was opened by a login provider for the first time; its earlier logins are gone",
        user.uuid
    );
    Ok(())
}

/// The account behind what a provider said. `tenant` is the organisation whose
/// own provider it is, and `None` for one of the whole server.
async fn find_or_create(
    state: &AppState,
    provider: &str,
    tenant: Option<Uuid>,
    subject: &str,
    email: Option<&str>,
    verified: bool,
    name: &str,
) -> AppResult<CurrentUser> {
    type UserRow = (Uuid, String, String, bool);
    let known: Option<UserRow> = sqlx::query_as(
        "SELECT u.uuid, u.email, u.display_name, u.is_server_admin FROM oidc_identities i
           JOIN users u ON u.uuid = i.user_uuid
          WHERE i.provider = $1 AND i.subject = $2 AND NOT u.disabled",
    )
    .bind(provider)
    .bind(subject)
    .fetch_optional(&state.db)
    .await?;
    let to_user = |(uuid, email, display_name, is_server_admin): UserRow| CurrentUser {
        uuid,
        email,
        display_name,
        is_server_admin,
    };
    if let Some(row) = known {
        let user = to_user(row);
        if let Some(tenant) = tenant
            && !within_reach(state, tenant, &user).await?
        {
            return Err(out_of_reach());
        }
        return Ok(user);
    }

    let email = email.filter(|_| verified).ok_or(AppError::Forbidden)?;
    // Whose address it is, a provider of the whole server says for everybody.
    // An organisation's own says it for that organisation, which is everybody
    // only where there is no other.
    let proven = tenant.is_none() || state.config.single_tenant;
    let invitation: Option<String> = sqlx::query_scalar(
        "SELECT uuid::text FROM invitations WHERE lower(email) = lower($1) AND accepted_at IS NULL AND expires_at > now()
            AND ($2::uuid IS NULL OR tenant_uuid = $2)
          ORDER BY created_at DESC LIMIT 1",
    )
    .bind(email)
    .bind(tenant)
    .fetch_optional(&state.db)
    .await?;

    let existing: Option<UserRow> = sqlx::query_as(
        "SELECT uuid, email, display_name, is_server_admin FROM users WHERE lower(email) = lower($1) AND NOT disabled",
    )
    .bind(email)
    .fetch_optional(&state.db)
    .await?;

    let user = match existing {
        // An account that exists is joined to the provider by a verified
        // address — the bootstrap administrator logging in through the
        // organisation's provider for the first time, for one.
        Some(row) => {
            let user = to_user(row);
            // An organisation's own provider joins its members' accounts, and
            // nobody else's: an address is all it would take.
            if let Some(tenant) = tenant
                && !(is_member(state, tenant, &user).await?
                    && within_reach(state, tenant, &user).await?)
            {
                return Err(out_of_reach());
            }
            shut_strangers_out(state, &user, proven).await?;
            user
        }
        None => {
            if invitation.is_none() && !state.config.registration_open {
                return Err(AppError::Forbidden);
            }
            let user = CurrentUser {
                uuid: Uuid::now_v7(),
                email: email.to_string(),
                display_name: name.to_string(),
                is_server_admin: false,
            };
            insert_user(state, &user, proven).await?;
            crate::api::account::admit(state, &user, None).await?;
            user
        }
    };

    sqlx::query(
        "INSERT INTO oidc_identities (uuid, user_uuid, provider, subject) VALUES ($1, $2, $3, $4)",
    )
    .bind(Uuid::now_v7())
    .bind(user.uuid)
    .bind(provider)
    .bind(subject)
    .execute(&state.db)
    .await?;

    // Invitations waiting for this address are taken up at once — by an
    // organisation's own provider only the ones of that organisation.
    let tokens: Vec<Uuid> = sqlx::query_scalar(
        "SELECT uuid FROM invitations WHERE lower(email) = lower($1) AND accepted_at IS NULL AND expires_at > now()
            AND ($2::uuid IS NULL OR tenant_uuid = $2)",
    )
    .bind(email)
    .bind(tenant)
    .fetch_all(&state.db)
    .await?;
    for invitation in tokens {
        accept_by_uuid(state, invitation, &user).await?;
    }
    Ok(user)
}

async fn accept_by_uuid(state: &AppState, invitation: Uuid, user: &CurrentUser) -> AppResult<()> {
    let (tenant, group, role): (Uuid, Option<Uuid>, String) =
        sqlx::query_as("SELECT tenant_uuid, group_uuid, role FROM invitations WHERE uuid = $1")
            .bind(invitation)
            .fetch_one(&state.db)
            .await?;
    let mut tx = state.db.begin().await?;
    sqlx::query(
        "INSERT INTO memberships (tenant_uuid, user_uuid) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(tenant)
    .bind(user.uuid)
    .execute(&mut *tx)
    .await?;
    if let Some(group) = group {
        sqlx::query("INSERT INTO group_members (group_uuid, user_uuid, role) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING")
            .bind(group)
            .bind(user.uuid)
            .bind(role)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE invitations SET accepted_at = now() WHERE uuid = $1")
        .bind(invitation)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_provider_said_is_not_believed_forever() {
        let said: CoreProviderMetadata = serde_json::from_value(serde_json::json!({
            "issuer": "https://login.example.org",
            "authorization_endpoint": "https://login.example.org/authorize",
            "jwks_uri": "https://login.example.org/jwks",
            "response_types_supported": ["code"],
            "subject_types_supported": ["public"],
            "id_token_signing_alg_values_supported": ["RS256"],
        }))
        .unwrap();
        let clients = OidcClients::new(Vec::new());
        let then = Instant::now();
        clients
            .metadata
            .lock()
            .unwrap()
            .insert("zentral".to_string(), (then, said));
        assert!(clients.known("zentral", then + KEPT / 2).is_some());
        assert!(clients.known("zentral", then + KEPT).is_none());
    }

    #[test]
    fn a_public_address_is_not_one_of_this_network() {
        for public in ["1.1.1.1", "93.184.216.34", "2606:4700::1111"] {
            assert!(is_public(public.parse().unwrap()), "{public}");
        }
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "172.20.0.2",
            "192.168.178.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "::1",
            "::",
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::",
        ] {
            assert!(!is_public(private.parse().unwrap()), "{private}");
        }
    }

    #[test]
    fn a_provider_of_an_organisation_is_asked_over_https_and_outside() {
        let outside = |url: &str| leads_outside(&url::Url::parse(url).unwrap());
        assert!(outside("https://login.example.org/realms/a"));
        assert!(!outside("http://login.example.org/"));
        assert!(!outside("https://127.0.0.1/"));
        assert!(!outside("https://[::1]/"));
        // The same address in other clothes.
        assert!(!outside("https://2130706433/"));
        assert!(!outside("https://0x7f.1/"));
    }

    /// A name is no way around that.
    #[tokio::test]
    async fn a_name_that_leads_inside_is_not_connected_to() {
        let client = ProviderClient::new(true).unwrap();
        let error = client
            .client
            .get("https://localhost:1/")
            .send()
            .await
            .unwrap_err();
        assert!(
            format!("{error:?}").contains("no public address"),
            "{error:?}"
        );
    }
}
