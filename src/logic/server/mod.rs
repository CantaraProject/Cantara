//! Cantara as a client of a Cantara server.
//!
//! A server holds an organisation's libraries, designs, slide divisions and
//! running orders (`crates/cantara-server`, `docs/specs/0008-server-version.md`).
//! This program logs in to one or several of them, and a library on a server is
//! then one more kind of repository — [`RepositoryType::Server`] — that answers
//! with the same list of [`SourceFile`]s every other kind does. Nothing that
//! reads the library has to know a server is involved.
//!
//! What this module holds:
//!
//! * [`ServerInstance`] — a server this program is logged in to, as the
//!   settings keep it;
//! * [`Client`] — the API, for one instance;
//! * the registry of instances and their tokens, which a repository consults
//!   to find out where its server is ([`register`], [`client_for`]);
//! * [`cache`] (native) — the libraries on disk, kept by version uuid, which
//!   is what makes them usable offline;
//! * [`web`] (browser) — the same into the in-memory file system;
//! * [`login`] (native) — the browser-based login (OAuth 2.0 with PKCE to a
//!   loopback port);
//! * [`secrets`] — where a token is kept.
//!
//! [`RepositoryType::Server`]: crate::logic::settings::RepositoryType::Server
//! [`SourceFile`]: crate::logic::sourcefiles::SourceFile

use std::collections::HashMap;
use std::sync::RwLock;

use cantara_api::*;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[cfg(not(target_arch = "wasm32"))]
pub mod cache;
#[cfg(not(target_arch = "wasm32"))]
pub mod login;
pub mod pending;
pub mod secrets;
pub mod session;
#[cfg(target_arch = "wasm32")]
pub mod web;

/// The instance a browser build of the server's own web app talks to: the
/// server it was loaded from. It has no entry in the settings, no token (the
/// browser's cookie does that), and its address is the page's.
pub const SAME_ORIGIN: Uuid = Uuid::nil();

/// A server this program is logged in to.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct ServerInstance {
    /// This program's name for the instance — not the server's. Repositories
    /// refer to it.
    pub uuid: Uuid,
    /// Where the server is, without a trailing slash.
    pub url: String,
    /// What the server calls itself.
    pub name: String,
    /// The organisation on the server this program acts in.
    #[serde(default)]
    pub tenant: Option<Uuid>,
    #[serde(default)]
    pub tenant_name: String,
    /// Who is logged in, for showing.
    #[serde(default)]
    pub user_email: String,
    #[serde(default)]
    pub user_name: String,
    /// Whether the server lets presentations be shared through it.
    #[serde(default = "sharing_by_default")]
    pub sharing: bool,
    /// The token, where the system has no keyring to keep it in. `None` while
    /// it is in the keyring — see [`secrets`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_fallback: Option<String>,
}

fn sharing_by_default() -> bool {
    true
}

/// What a repository needs to reach its server.
#[derive(Clone, Debug)]
struct Access {
    url: String,
    token: Option<String>,
}

static ACCESS: RwLock<Option<HashMap<Uuid, Access>>> = RwLock::new(None);

/// Tells the registry which instances there are and how to reach them. Called
/// when the settings are loaded and whenever an instance is added or removed.
pub fn register(instances: &[ServerInstance]) {
    let map: HashMap<Uuid, Access> = instances
        .iter()
        .map(|instance| {
            let token = instance
                .token_fallback
                .clone()
                .or_else(|| secrets::load(instance.uuid));
            (
                instance.uuid,
                Access {
                    url: instance.url.clone(),
                    token,
                },
            )
        })
        .collect();
    if let Ok(mut access) = ACCESS.write() {
        *access = Some(map);
    }
}

/// The API of an instance, if it is known.
pub fn client_for(instance: Uuid) -> Option<Client> {
    if instance == SAME_ORIGIN {
        return same_origin_url().map(|url| Client::new(&url, None));
    }
    let access = ACCESS.read().ok()?.as_ref()?.get(&instance)?.clone();
    Some(Client::new(&access.url, access.token))
}

/// The address of the page this build was loaded from.
fn same_origin_url() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()?.location().origin().ok()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

/// Where a server's address, as somebody typed it, is normalised to.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn normalise_url(input: &str) -> Option<String> {
    let trimmed = input.trim();
    let (scheme, rest) = match trimmed.split_once("://") {
        Some((scheme @ ("http" | "https"), rest)) => (scheme, rest),
        Some(_) => return None,
        None => ("https", trimmed),
    };
    // A host is needed, and nothing after it but an optional path.
    let rest = rest.trim_end_matches('/');
    if rest.is_empty() || rest.starts_with('/') || rest.contains(char::is_whitespace) {
        return None;
    }
    Some(format!("{scheme}://{rest}"))
}

/// Whether what is sent to the server at `url` can be read on the way there:
/// anywhere but on this computer, without TLS.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn is_unencrypted(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // Before the host there may be a name, and after it a port.
    let host = host.rsplit('@').next().unwrap_or_default();
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    let here = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback());
    !here
}

// ── The API ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum ClientError {
    /// The server could not be reached — offline, or the address is wrong.
    Unreachable(String),
    /// The token is no longer valid: log in again.
    Unauthorized,
    /// The server refused, with its reason.
    Refused {
        status: u16,
        error: Option<ApiError>,
    },
    /// The answer was not what this program understands.
    Unreadable(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Unreachable(reason) => write!(f, "the server cannot be reached: {reason}"),
            ClientError::Unauthorized => write!(f, "the login at the server is no longer valid"),
            ClientError::Refused { status, error } => match error {
                Some(error) => write!(f, "{} ({status})", error.message),
                None => write!(f, "the server answered {status}"),
            },
            ClientError::Unreadable(reason) => {
                write!(f, "the server's answer cannot be read: {reason}")
            }
        }
    }
}

/// The API of one server.
#[derive(Clone)]
pub struct Client {
    base: String,
    token: Option<String>,
    http: reqwest::Client,
}

fn http_client() -> reqwest::Client {
    #[cfg(target_arch = "wasm32")]
    let builder = reqwest::Client::builder();
    #[cfg(not(target_arch = "wasm32"))]
    let builder = crate::logic::settings::http_client_builder()
        .user_agent(concat!("Cantara/", env!("CARGO_PKG_VERSION")));
    builder.build().unwrap_or_default()
}

/// How much of a file is read at a time while it goes up.
#[cfg(not(target_arch = "wasm32"))]
const UPLOAD_PIECE: usize = 256 * 1024;

impl Client {
    pub fn new(base: &str, token: Option<String>) -> Client {
        Client {
            base: base.trim_end_matches('/').to_string(),
            token,
            http: http_client(),
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    fn url(&self, path: &str) -> String {
        format!("{}{API_PREFIX}{path}", self.base)
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let request = self.http.request(method, self.url(path));
        match &self.token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    }

    async fn answer<T: DeserializeOwned>(
        response: Result<reqwest::Response, reqwest::Error>,
    ) -> Result<T, ClientError> {
        let response = response.map_err(|error| ClientError::Unreachable(error.to_string()))?;
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ClientError::Unauthorized);
        }
        if !status.is_success() {
            let error = response.json::<ApiError>().await.ok();
            return Err(ClientError::Refused {
                status: status.as_u16(),
                error,
            });
        }
        if status == reqwest::StatusCode::NO_CONTENT {
            return serde_json::from_value(serde_json::Value::Null)
                .map_err(|error| ClientError::Unreadable(error.to_string()));
        }
        response
            .json::<T>()
            .await
            .map_err(|error| ClientError::Unreadable(error.to_string()))
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ClientError> {
        Self::answer(self.request(reqwest::Method::GET, path).send().await).await
    }

    async fn send<T: DeserializeOwned, B: Serialize>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: &B,
    ) -> Result<T, ClientError> {
        Self::answer(self.request(method, path).json(body).send().await).await
    }

    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub async fn info(&self) -> Result<ServerInfo, ClientError> {
        self.get("/info").await
    }

    pub async fn me(&self) -> Result<Me, ClientError> {
        self.get("/me").await
    }

    pub async fn logout(&self) -> Result<(), ClientError> {
        let response = self
            .request(reqwest::Method::POST, "/auth/logout")
            .send()
            .await;
        let response = response.map_err(|error| ClientError::Unreachable(error.to_string()))?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(ClientError::Refused {
                status: response.status().as_u16(),
                error: None,
            })
        }
    }

    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub async fn device_authorize(
        &self,
        device_name: &str,
    ) -> Result<DeviceAuthorization, ClientError> {
        let request = DeviceAuthorizationRequest {
            client_id: DESKTOP_CLIENT_ID.to_string(),
            device_name: device_name.to_string(),
        };
        self.send(reqwest::Method::POST, "/auth/device", &request)
            .await
    }

    /// Asks once whether a device code has been approved. A refusal with the
    /// code `authorization_pending` or `slow_down` means: ask again later.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub async fn device_token(&self, device_code: &str) -> Result<TokenResponse, ClientError> {
        let request = DeviceTokenRequest {
            device_code: device_code.to_string(),
        };
        self.send(reqwest::Method::POST, "/auth/device/token", &request)
            .await
    }

    /// Stores a new version of an item. `base_version` is the version the
    /// edit started from; the server refuses with `version_conflict` if the
    /// item has moved on since.
    pub async fn replace_item(
        &self,
        tenant: Uuid,
        library: Uuid,
        lineage: Uuid,
        file_name: &str,
        bytes: Vec<u8>,
        base_version: Option<Uuid>,
    ) -> Result<StoredItem, ClientError> {
        let part = reqwest::multipart::Part::bytes(bytes).file_name(file_name.to_string());
        let mut form = reqwest::multipart::Form::new().part("file", part);
        if let Some(base) = base_version {
            form = form.text("base_version", base.to_string());
        }
        Self::answer(
            self.request(
                reqwest::Method::PUT,
                &format!("/tenants/{tenant}/libraries/{library}/items/{lineage}"),
            )
            .multipart(form)
            .send()
            .await,
        )
        .await
    }

    /// Every version of an item there has been, the newest first.
    pub async fn versions(
        &self,
        tenant: Uuid,
        library: Uuid,
        lineage: Uuid,
    ) -> Result<Vec<VersionInfo>, ClientError> {
        self.get(&format!(
            "/tenants/{tenant}/libraries/{library}/items/{lineage}/versions"
        ))
        .await
    }

    /// Makes an earlier version of an item the newest one again.
    pub async fn restore(
        &self,
        tenant: Uuid,
        library: Uuid,
        lineage: Uuid,
        version: Uuid,
    ) -> Result<StoredItem, ClientError> {
        self.send(
            reqwest::Method::POST,
            &format!("/tenants/{tenant}/libraries/{library}/items/{lineage}/restore"),
            &serde_json::json!({ "version": version }),
        )
        .await
    }

    /// A version of a song or a document, as text.
    pub async fn content_text(&self, tenant: Uuid, version: Uuid) -> Result<String, ClientError> {
        let bytes = self
            .content(tenant, version)
            .await?
            .bytes()
            .await
            .map_err(|error| ClientError::Unreachable(error.to_string()))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Hands a picture or document of a shared presentation to the server,
    /// under the path its slides name it by.
    pub async fn put_session_media(
        &self,
        session: Uuid,
        path: &str,
        bytes: Vec<u8>,
    ) -> Result<(), ClientError> {
        let response = self
            .http
            .put(self.session_media_url(session, path, None))
            .body(bytes);
        let response = match &self.token {
            Some(token) => response.bearer_auth(token),
            None => response,
        }
        .send()
        .await
        .map_err(|error| ClientError::Unreachable(error.to_string()))?;
        match response.status() {
            status if status.is_success() => Ok(()),
            reqwest::StatusCode::UNAUTHORIZED => Err(ClientError::Unauthorized),
            status => Err(ClientError::Refused {
                status: status.as_u16(),
                error: None,
            }),
        }
    }

    /// Shows a file of a library in a shared presentation, which the server
    /// has already.
    pub async fn show_from_library(
        &self,
        session: Uuid,
        path: &str,
        version: Uuid,
    ) -> Result<(), ClientError> {
        self.send(
            reqwest::Method::POST,
            &format!("/sessions/{session}/media/from-library"),
            &cantara_api::SessionMediaFromLibrary {
                path: path.to_string(),
                version,
            },
        )
        .await
    }

    /// Whether the server has a picture or document of a shared presentation
    /// yet, without fetching it.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub async fn has_session_media(&self, session: Uuid, path: &str, link: Option<&str>) -> bool {
        let request = self.http.head(self.session_media_url(session, path, link));
        let request = match &self.token {
            Some(token) => request.bearer_auth(token),
            None => request,
        };
        request
            .send()
            .await
            .is_ok_and(|response| response.status().is_success())
    }

    /// Hands a file of a shared presentation to the server as it is read —
    /// a video may be gigabytes, and is not read into memory first.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn put_session_media_file(
        &self,
        session: Uuid,
        path: &str,
    ) -> Result<(), ClientError> {
        let file = tokio::fs::File::open(path)
            .await
            .map_err(|error| ClientError::Unreadable(format!("{path}: {error}")))?;
        let body = reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::with_capacity(
            file,
            UPLOAD_PIECE,
        ));
        let request = self
            .http
            .put(self.session_media_url(session, path, None))
            .body(body);
        let request = match &self.token {
            Some(token) => request.bearer_auth(token),
            None => request,
        };
        let response = request
            .send()
            .await
            .map_err(|error| ClientError::Unreachable(error.to_string()))?;
        match response.status() {
            status if status.is_success() => Ok(()),
            reqwest::StatusCode::UNAUTHORIZED => Err(ClientError::Unauthorized),
            status => Err(ClientError::Refused {
                status: status.as_u16(),
                error: None,
            }),
        }
    }

    /// Where the bytes of a version are, for a page that fetches them itself
    /// — a `<video>` playing from the server.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn content_url(&self, tenant: Uuid, version: Uuid) -> String {
        self.url(&format!("/tenants/{tenant}/versions/{version}/content"))
    }

    /// Where a viewer fetches a picture or document of a shared presentation.
    pub fn session_media_url(&self, session: Uuid, path: &str, link: Option<&str>) -> String {
        let path: String = path
            .bytes()
            .map(|byte| match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    (byte as char).to_string()
                }
                other => format!("%{other:02X}"),
            })
            .collect();
        let mut url = self.url(&format!("/sessions/{session}/media?path={path}"));
        if let Some(link) = link {
            url.push_str("&link=");
            url.push_str(link);
        }
        url
    }

    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    /// The bytes of a picture or document of a shared presentation, if the
    /// presenting computer has handed it over yet.
    pub async fn session_media(
        &self,
        session: Uuid,
        path: &str,
        link: Option<&str>,
    ) -> Result<Vec<u8>, ClientError> {
        let request = self.http.get(self.session_media_url(session, path, link));
        let request = match &self.token {
            Some(token) => request.bearer_auth(token),
            None => request,
        };
        let response = request
            .send()
            .await
            .map_err(|error| ClientError::Unreachable(error.to_string()))?;
        if !response.status().is_success() {
            return Err(ClientError::Refused {
                status: response.status().as_u16(),
                error: None,
            });
        }
        response
            .bytes()
            .await
            .map(|bytes| bytes.to_vec())
            .map_err(|error| ClientError::Unreadable(error.to_string()))
    }

    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub async fn exchange_code(
        &self,
        request: &TokenRequest,
    ) -> Result<TokenResponse, ClientError> {
        self.send(reqwest::Method::POST, "/auth/token", request)
            .await
    }

    pub async fn libraries(&self, tenant: Uuid) -> Result<Vec<LibraryInfo>, ClientError> {
        self.get(&format!("/tenants/{tenant}/libraries")).await
    }

    pub async fn index(
        &self,
        tenant: Uuid,
        library: Uuid,
        since: Option<i64>,
    ) -> Result<LibraryIndex, ClientError> {
        match since {
            Some(since) => {
                self.get(&format!(
                    "/tenants/{tenant}/libraries/{library}/index?since={since}"
                ))
                .await
            }
            None => {
                self.get(&format!("/tenants/{tenant}/libraries/{library}/index"))
                    .await
            }
        }
    }

    /// The bytes of a version, as a response to be read as it arrives.
    pub async fn content(
        &self,
        tenant: Uuid,
        version: Uuid,
    ) -> Result<reqwest::Response, ClientError> {
        let response = self
            .request(
                reqwest::Method::GET,
                &format!("/tenants/{tenant}/versions/{version}/content"),
            )
            .send()
            .await
            .map_err(|error| ClientError::Unreachable(error.to_string()))?;
        match response.status() {
            status if status.is_success() => Ok(response),
            reqwest::StatusCode::UNAUTHORIZED => Err(ClientError::Unauthorized),
            status => Err(ClientError::Refused {
                status: status.as_u16(),
                error: None,
            }),
        }
    }

    pub async fn settings(&self, tenant: Uuid) -> Result<Vec<SettingsEntry>, ClientError> {
        self.get(&format!("/tenants/{tenant}/settings")).await
    }

    /// Offers a design or slide division to the organisation. `kind` is
    /// `design` or `slide_settings`.
    pub async fn publish_settings(
        &self,
        tenant: Uuid,
        kind: &str,
        request: &SaveSettings,
    ) -> Result<SettingsEntry, ClientError> {
        self.send(
            reqwest::Method::POST,
            &format!("/tenants/{tenant}/settings/{kind}"),
            request,
        )
        .await
    }

    /// Attaches a design's package (`.cantara-design.zip`) to the version
    /// the server has now.
    pub async fn put_settings_package(
        &self,
        tenant: Uuid,
        kind: &str,
        lineage: Uuid,
        bytes: Vec<u8>,
    ) -> Result<SettingsEntry, ClientError> {
        Self::answer(
            self.request(
                reqwest::Method::PUT,
                &format!("/tenants/{tenant}/settings/{kind}/{lineage}/package"),
            )
            .body(bytes)
            .send()
            .await,
        )
        .await
    }

    /// A design's package, with its fonts and background picture.
    pub async fn settings_package(
        &self,
        tenant: Uuid,
        kind: &str,
        lineage: Uuid,
    ) -> Result<Vec<u8>, ClientError> {
        let response = self
            .request(
                reqwest::Method::GET,
                &format!("/tenants/{tenant}/settings/{kind}/{lineage}/package"),
            )
            .send()
            .await
            .map_err(|error| ClientError::Unreachable(error.to_string()))?;
        if !response.status().is_success() {
            return Err(ClientError::Refused {
                status: response.status().as_u16(),
                error: None,
            });
        }
        response
            .bytes()
            .await
            .map(|bytes| bytes.to_vec())
            .map_err(|error| ClientError::Unreadable(error.to_string()))
    }

    pub async fn oidc_providers(
        &self,
        tenant: Uuid,
    ) -> Result<Vec<TenantOidcProvider>, ClientError> {
        self.get(&format!("/tenants/{tenant}/oidc-providers")).await
    }

    pub async fn create_oidc_provider(
        &self,
        tenant: Uuid,
        provider: &SaveTenantOidcProvider,
    ) -> Result<TenantOidcProvider, ClientError> {
        self.send(
            reqwest::Method::POST,
            &format!("/tenants/{tenant}/oidc-providers"),
            provider,
        )
        .await
    }

    pub async fn delete_oidc_provider(
        &self,
        tenant: Uuid,
        provider: Uuid,
    ) -> Result<(), ClientError> {
        self.delete(&format!("/tenants/{tenant}/oidc-providers/{provider}"))
            .await
    }

    pub async fn selections(&self, tenant: Uuid) -> Result<Vec<SelectionSummary>, ClientError> {
        self.get(&format!("/tenants/{tenant}/selections")).await
    }

    pub async fn selection(
        &self,
        tenant: Uuid,
        selection: Uuid,
    ) -> Result<SelectionDetail, ClientError> {
        self.get(&format!("/tenants/{tenant}/selections/{selection}"))
            .await
    }

    pub async fn create_selection(
        &self,
        tenant: Uuid,
        selection: &SaveSelection,
    ) -> Result<SelectionDetail, ClientError> {
        self.send(
            reqwest::Method::POST,
            &format!("/tenants/{tenant}/selections"),
            selection,
        )
        .await
    }

    pub async fn save_selection(
        &self,
        tenant: Uuid,
        uuid: Uuid,
        selection: &SaveSelection,
    ) -> Result<SelectionDetail, ClientError> {
        self.send(
            reqwest::Method::PUT,
            &format!("/tenants/{tenant}/selections/{uuid}"),
            selection,
        )
        .await
    }

    async fn delete(&self, path: &str) -> Result<(), ClientError> {
        let response = self
            .request(reqwest::Method::DELETE, path)
            .send()
            .await
            .map_err(|error| ClientError::Unreachable(error.to_string()))?;
        match response.status() {
            status if status.is_success() => Ok(()),
            reqwest::StatusCode::UNAUTHORIZED => Err(ClientError::Unauthorized),
            status => Err(ClientError::Refused {
                status: status.as_u16(),
                error: response.json::<ApiError>().await.ok(),
            }),
        }
    }

    async fn send_empty<B: Serialize>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: &B,
    ) -> Result<(), ClientError> {
        let response = self
            .request(method, path)
            .json(body)
            .send()
            .await
            .map_err(|error| ClientError::Unreachable(error.to_string()))?;
        match response.status() {
            status if status.is_success() => Ok(()),
            reqwest::StatusCode::UNAUTHORIZED => Err(ClientError::Unauthorized),
            status => Err(ClientError::Refused {
                status: status.as_u16(),
                error: response.json::<ApiError>().await.ok(),
            }),
        }
    }

    // ── Administration ───────────────────────────────────────────────────

    pub async fn create_tenant(&self, tenant: &CreateTenant) -> Result<TenantInfo, ClientError> {
        self.send(reqwest::Method::POST, "/tenants", tenant).await
    }

    pub async fn update_tenant(
        &self,
        uuid: Uuid,
        tenant: &CreateTenant,
    ) -> Result<TenantInfo, ClientError> {
        self.send(reqwest::Method::PATCH, &format!("/tenants/{uuid}"), tenant)
            .await
    }

    /// How large a file of each kind may be in the organisation.
    pub async fn upload_limits(&self, tenant: Uuid) -> Result<Vec<UploadLimit>, ClientError> {
        self.get(&format!("/tenants/{tenant}/upload-limits")).await
    }

    pub async fn save_upload_limits(
        &self,
        tenant: Uuid,
        limits: &[SaveUploadLimit],
    ) -> Result<Vec<UploadLimit>, ClientError> {
        self.send(
            reqwest::Method::PUT,
            &format!("/tenants/{tenant}/upload-limits"),
            &limits,
        )
        .await
    }

    /// Every account on the server, for whoever runs it.
    pub async fn accounts(&self) -> Result<Vec<AccountInfo>, ClientError> {
        self.get("/accounts").await
    }

    /// Keeps an account out, or lets it in again.
    pub async fn disable_account(&self, account: Uuid, disabled: bool) -> Result<(), ClientError> {
        self.send_empty(
            reqwest::Method::PATCH,
            &format!("/accounts/{account}"),
            &UpdateAccount { disabled },
        )
        .await
    }

    /// A link that sets a new password for an account, to pass on.
    pub async fn password_link(&self, account: Uuid) -> Result<PasswordLink, ClientError> {
        self.send(
            reqwest::Method::POST,
            &format!("/accounts/{account}/password-link"),
            &serde_json::json!({}),
        )
        .await
    }

    pub async fn members(&self, tenant: Uuid) -> Result<Vec<MemberInfo>, ClientError> {
        self.get(&format!("/tenants/{tenant}/members")).await
    }

    pub async fn set_admin(
        &self,
        tenant: Uuid,
        user: Uuid,
        is_admin: bool,
    ) -> Result<(), ClientError> {
        self.send_empty(
            reqwest::Method::PATCH,
            &format!("/tenants/{tenant}/members/{user}"),
            &serde_json::json!({ "is_admin": is_admin }),
        )
        .await
    }

    pub async fn remove_member(&self, tenant: Uuid, user: Uuid) -> Result<(), ClientError> {
        self.delete(&format!("/tenants/{tenant}/members/{user}"))
            .await
    }

    pub async fn groups(&self, tenant: Uuid) -> Result<Vec<GroupInfo>, ClientError> {
        self.get(&format!("/tenants/{tenant}/groups")).await
    }

    pub async fn create_group(&self, tenant: Uuid, name: &str) -> Result<GroupInfo, ClientError> {
        self.send(
            reqwest::Method::POST,
            &format!("/tenants/{tenant}/groups"),
            &SaveGroup {
                name: name.to_string(),
            },
        )
        .await
    }

    pub async fn delete_group(&self, tenant: Uuid, group: Uuid) -> Result<(), ClientError> {
        self.delete(&format!("/tenants/{tenant}/groups/{group}"))
            .await
    }

    pub async fn group_members(
        &self,
        tenant: Uuid,
        group: Uuid,
    ) -> Result<Vec<GroupMemberInfo>, ClientError> {
        self.get(&format!("/tenants/{tenant}/groups/{group}/members"))
            .await
    }

    pub async fn save_group_member(
        &self,
        tenant: Uuid,
        group: Uuid,
        member: &SaveGroupMember,
    ) -> Result<(), ClientError> {
        self.send_empty(
            reqwest::Method::PUT,
            &format!("/tenants/{tenant}/groups/{group}/members"),
            member,
        )
        .await
    }

    pub async fn remove_group_member(
        &self,
        tenant: Uuid,
        group: Uuid,
        user: Uuid,
    ) -> Result<(), ClientError> {
        self.delete(&format!("/tenants/{tenant}/groups/{group}/members/{user}"))
            .await
    }

    pub async fn invitations(&self, tenant: Uuid) -> Result<Vec<InvitationInfo>, ClientError> {
        self.get(&format!("/tenants/{tenant}/invitations")).await
    }

    pub async fn invite(
        &self,
        tenant: Uuid,
        invitation: &CreateInvitation,
    ) -> Result<InvitationInfo, ClientError> {
        self.send(
            reqwest::Method::POST,
            &format!("/tenants/{tenant}/invitations"),
            invitation,
        )
        .await
    }

    pub async fn withdraw_invitation(
        &self,
        tenant: Uuid,
        invitation: Uuid,
    ) -> Result<(), ClientError> {
        self.delete(&format!("/tenants/{tenant}/invitations/{invitation}"))
            .await
    }

    pub async fn create_library(
        &self,
        tenant: Uuid,
        library: &SaveLibrary,
    ) -> Result<LibraryInfo, ClientError> {
        self.send(
            reqwest::Method::POST,
            &format!("/tenants/{tenant}/libraries"),
            library,
        )
        .await
    }

    pub async fn delete_library(&self, tenant: Uuid, library: Uuid) -> Result<(), ClientError> {
        self.delete(&format!("/tenants/{tenant}/libraries/{library}"))
            .await
    }

    pub async fn grants(
        &self,
        tenant: Uuid,
        kind: &str,
        resource: Uuid,
    ) -> Result<Vec<GrantInfo>, ClientError> {
        self.get(&format!("/tenants/{tenant}/grants/{kind}/{resource}"))
            .await
    }

    pub async fn grant(
        &self,
        tenant: Uuid,
        kind: &str,
        resource: Uuid,
        grant: &CreateGrant,
    ) -> Result<GrantInfo, ClientError> {
        self.send(
            reqwest::Method::POST,
            &format!("/tenants/{tenant}/grants/{kind}/{resource}"),
            grant,
        )
        .await
    }

    pub async fn revoke_grant(
        &self,
        tenant: Uuid,
        kind: &str,
        resource: Uuid,
        grant: Uuid,
    ) -> Result<(), ClientError> {
        self.delete(&format!(
            "/tenants/{tenant}/grants/{kind}/{resource}/{grant}"
        ))
        .await
    }

    /// Stores a file in a library — or, where `import` is set, a whole
    /// repository from a ZIP.
    pub async fn upload(
        &self,
        tenant: Uuid,
        library: Uuid,
        file_name: &str,
        bytes: Vec<u8>,
        import: bool,
    ) -> Result<serde_json::Value, ClientError> {
        let part = reqwest::multipart::Part::bytes(bytes).file_name(file_name.to_string());
        let form = reqwest::multipart::Form::new().part("file", part);
        let path = if import {
            format!("/tenants/{tenant}/libraries/{library}/import")
        } else {
            format!("/tenants/{tenant}/libraries/{library}/items")
        };
        Self::answer(
            self.request(reqwest::Method::POST, &path)
                .multipart(form)
                .send()
                .await,
        )
        .await
    }

    /// Deletes an item of a library. The server keeps its versions, but the
    /// library no longer lists it.
    pub async fn delete_item(
        &self,
        tenant: Uuid,
        library: Uuid,
        lineage: Uuid,
    ) -> Result<(), ClientError> {
        self.delete(&format!(
            "/tenants/{tenant}/libraries/{library}/items/{lineage}"
        ))
        .await
    }

    pub async fn create_session(
        &self,
        tenant: Uuid,
        request: &CreateSession,
    ) -> Result<SessionInfo, ClientError> {
        self.send(
            reqwest::Method::POST,
            &format!("/tenants/{tenant}/sessions"),
            request,
        )
        .await
    }

    /// The presentations running in the organisation.
    pub async fn sessions(&self, tenant: Uuid) -> Result<Vec<SessionInfo>, ClientError> {
        self.get(&format!("/tenants/{tenant}/sessions")).await
    }

    /// Assigns a presentation to a running order, or to none.
    pub async fn update_session(
        &self,
        tenant: Uuid,
        session: Uuid,
        request: &UpdateSession,
    ) -> Result<SessionInfo, ClientError> {
        self.send(
            reqwest::Method::PATCH,
            &format!("/tenants/{tenant}/sessions/{session}"),
            request,
        )
        .await
    }

    /// Where the permissions of a presentation are kept, or the
    /// organisation's defaults.
    fn permissions_path(tenant: Uuid, session: Option<Uuid>) -> String {
        match session {
            Some(session) => format!("/tenants/{tenant}/sessions/{session}/permissions"),
            None => format!("/tenants/{tenant}/session-permissions"),
        }
    }

    /// What members may do with a presentation, or with one nobody said
    /// anything about.
    pub async fn session_permissions(
        &self,
        tenant: Uuid,
        session: Option<Uuid>,
    ) -> Result<Vec<SessionPermission>, ClientError> {
        self.get(&Self::permissions_path(tenant, session)).await
    }

    pub async fn save_session_permissions(
        &self,
        tenant: Uuid,
        session: Option<Uuid>,
        permissions: &[SessionPermission],
    ) -> Result<Vec<SessionPermission>, ClientError> {
        self.send(
            reqwest::Method::PUT,
            &Self::permissions_path(tenant, session),
            &permissions,
        )
        .await
    }

    pub async fn link(&self, token: &str) -> Result<SessionLink, ClientError> {
        self.get(&format!("/links/{token}")).await
    }

    /// The address of a session's socket.
    pub fn socket_url(&self, session: Uuid, link: Option<&str>) -> String {
        let base = self
            .base
            .replacen("https://", "wss://", 1)
            .replacen("http://", "ws://", 1);
        match link {
            Some(link) => format!("{base}{API_PREFIX}/sessions/{session}/socket?link={link}"),
            None => format!("{base}{API_PREFIX}/sessions/{session}/socket"),
        }
    }

    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }
}

// ── Which file is which item ─────────────────────────────────────────────────

/// What a file from a server library is on the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerItem {
    pub instance: Uuid,
    pub tenant: Uuid,
    pub library: Uuid,
    pub lineage: Uuid,
    pub version: Uuid,
}

static ITEMS: RwLock<Option<HashMap<String, ServerItem>>> = RwLock::new(None);

/// Remembers that the file at `path` is `item`. Called by the cache and the
/// web VFS as they hand out files, so that a running order saved to a server
/// can name its elements by lineage instead of by a path only this computer
/// knows.
pub fn remember_item(path: &str, item: ServerItem) {
    if let Ok(mut items) = ITEMS.write() {
        items
            .get_or_insert_with(HashMap::new)
            .insert(path.to_string(), item);
    }
}

/// What the file at `path` is on a server, if it came from one.
pub fn item_of(path: &str) -> Option<ServerItem> {
    ITEMS.read().ok()?.as_ref()?.get(path).copied()
}

/// Whether a server library newly put to use is kept whole on this
/// computer. Yes, unless it is large — see [`Settings::use_server_library`].
pub fn offline_by_default() -> bool {
    true
}

/// A library above this size is not kept whole unless the user says so: a
/// church's video archive may not fit on the laptop at the technician's desk.
pub const OFFLINE_LIMIT_BYTES: i64 = 500 * 1024 * 1024;

/// A file that is listed but not fetched yet, and what fetching it takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Lazy {
    pub instance: Uuid,
    pub tenant: Uuid,
    pub version: Uuid,
    pub sha256: String,
}

static LAZY: RwLock<Option<HashMap<String, Lazy>>> = RwLock::new(None);

pub(crate) fn remember_lazy(path: &str, lazy: Lazy) {
    if let Ok(mut known) = LAZY.write() {
        known
            .get_or_insert_with(HashMap::new)
            .insert(path.to_string(), lazy);
    }
}

fn lazy_of(path: &str) -> Option<Lazy> {
    LAZY.read().ok()?.as_ref()?.get(path).cloned()
}

/// Whether the file at `path` is one from a server that has not been fetched.
pub fn needs_fetch(path: &str) -> bool {
    lazy_of(path).is_some() && !is_local(path)
}

fn is_local(path: &str) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::path::Path::new(path).exists()
    }
    #[cfg(target_arch = "wasm32")]
    {
        web::is_local(path)
    }
}

/// Fetches whichever of `paths` are server files not fetched yet. Called when
/// an element is put into the running order or opened, so that a library
/// that is not kept whole still has what the service needs. Returns how many
/// were fetched.
pub async fn ensure_local(paths: &[String]) -> usize {
    let mut fetched = 0;
    for path in paths {
        let Some(lazy) = lazy_of(path) else { continue };
        #[cfg(not(target_arch = "wasm32"))]
        let result = cache::fetch(path, &lazy).await;
        #[cfg(target_arch = "wasm32")]
        let result = if is_local(path) {
            Ok(())
        } else {
            web::fetch(path, &lazy).await
        };
        match result {
            Ok(()) => fetched += 1,
            Err(error) => log::warn!("{path}: {error}"),
        }
    }
    fetched
}

// ── Media a page plays from the server ───────────────────────────────────────

static MEDIA_URLS: RwLock<Option<HashMap<String, String>>> = RwLock::new(None);

/// Says that the video named `path` is played from `url` rather than looked
/// for on this computer: a video of a shared presentation, or one of a server
/// library in the browser build. Streamed, with range requests, rather than
/// fetched whole.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn register_media_url(path: &str, url: String) {
    if let Ok(mut urls) = MEDIA_URLS.write() {
        urls.get_or_insert_with(HashMap::new)
            .insert(path.to_string(), url);
    }
}

/// Where the video named `path` is played from, if it is played from a
/// server.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn media_url(path: &str) -> Option<String> {
    MEDIA_URLS.read().ok()?.as_ref()?.get(path).cloned()
}

/// The display name of a file, as the rest of the program would give it.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn display_name(file_name: &str) -> String {
    crate::logic::sourcefiles::SourceFileType::display_name(file_name)
}

// ── What the settings do with instances ──────────────────────────────────────

use crate::logic::settings::{Repository, RepositoryType, Settings};

impl Settings {
    /// Adds an instance this program has just logged in to.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn add_server_instance(&mut self, instance: ServerInstance) {
        self.server_instances
            .retain(|known| known.uuid != instance.uuid);
        self.server_instances.push(instance);
        register(&self.server_instances);
    }

    /// Forgets an instance: its token, its libraries among the repositories,
    /// and what is cached of them.
    pub fn remove_server_instance(&mut self, uuid: Uuid) {
        self.server_instances
            .retain(|instance| instance.uuid != uuid);
        self.repositories.retain(|repository| {
            !matches!(repository.repository_type, RepositoryType::Server { instance, .. } if instance == uuid)
        });
        secrets::delete(uuid);
        #[cfg(not(target_arch = "wasm32"))]
        cache::remove_instance(uuid);
        register(&self.server_instances);
    }

    /// Switches the organisation an instance acts in. Its libraries from the
    /// old one are no longer repositories.
    pub fn set_server_tenant(&mut self, uuid: Uuid, tenant: Uuid, tenant_name: String) {
        if let Some(instance) = self
            .server_instances
            .iter_mut()
            .find(|instance| instance.uuid == uuid)
        {
            instance.tenant = Some(tenant);
            instance.tenant_name = tenant_name;
        }
        self.repositories.retain(|repository| {
            !matches!(repository.repository_type, RepositoryType::Server { instance, tenant: used, .. } if instance == uuid && used != tenant)
        });
    }

    /// Whether a server library is among the repositories.
    pub fn uses_server_library(&self, instance: Uuid, library: Uuid) -> bool {
        self.repositories.iter().any(|repository| {
            matches!(repository.repository_type, RepositoryType::Server { instance: i, library: l, .. } if i == instance && l == library)
        })
    }

    /// Makes a server library a repository, or no longer one.
    pub fn use_server_library(
        &mut self,
        instance: Uuid,
        tenant: Uuid,
        library: &LibraryInfo,
        used: bool,
    ) {
        let present = self.uses_server_library(instance, library.uuid);
        if used && !present {
            self.repositories.push(Repository {
                name: library.name.clone(),
                removable: true,
                writing_permissions: library.role >= Role::Write,
                repository_type: RepositoryType::Server {
                    instance,
                    tenant,
                    library: library.uuid,
                    offline: library.size_bytes <= OFFLINE_LIMIT_BYTES,
                },
            });
        } else if !used && present {
            self.repositories.retain(|repository| {
                !matches!(repository.repository_type, RepositoryType::Server { instance: i, library: l, .. } if i == instance && l == library.uuid)
            });
        }
    }

    /// Whether a server library in use is kept whole on this computer.
    pub fn server_library_offline(&self, instance: Uuid, library: Uuid) -> Option<bool> {
        self.repositories
            .iter()
            .find_map(|repository| match repository.repository_type {
                RepositoryType::Server {
                    instance: i,
                    library: l,
                    offline,
                    ..
                } if i == instance && l == library => Some(offline),
                _ => None,
            })
    }

    /// Keeps a server library whole on this computer, or no longer.
    pub fn set_server_library_offline(&mut self, instance: Uuid, library: Uuid, keep: bool) {
        for repository in &mut self.repositories {
            if let RepositoryType::Server {
                instance: i,
                library: l,
                offline,
                ..
            } = &mut repository.repository_type
                && *i == instance
                && *l == library
            {
                *offline = keep;
            }
        }
    }

    /// The instance a repository's server is, if it is on one.
    pub fn server_instance(&self, uuid: Uuid) -> Option<&ServerInstance> {
        self.server_instances
            .iter()
            .find(|instance| instance.uuid == uuid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_normalised() {
        assert_eq!(
            normalise_url("lieder.example.org/").as_deref(),
            Some("https://lieder.example.org")
        );
        assert_eq!(
            normalise_url("http://localhost:8080").as_deref(),
            Some("http://localhost:8080")
        );
        assert_eq!(normalise_url("  "), None);
        for (url, readable) in [
            ("https://cantara.example.org", false),
            ("http://localhost:8080", false),
            ("http://127.0.0.1:8080/x", false),
            ("http://[::1]:8080", false),
            ("http://192.168.1.5:8080", true),
            ("http://localhost.example.org", true),
            ("http://localhost@example.org", true),
        ] {
            assert_eq!(is_unencrypted(url), readable, "{url}");
        }
        assert_eq!(normalise_url("https://"), None);
    }

    #[test]
    fn the_socket_follows_the_scheme() {
        let session = Uuid::nil();
        assert!(
            Client::new("https://a.example", None)
                .socket_url(session, None)
                .starts_with("wss://a.example/api/v1/")
        );
        assert!(
            Client::new("http://localhost:8080/", None)
                .socket_url(session, Some("t"))
                .ends_with("/socket?link=t")
        );
    }

    #[test]
    fn item_kinds_agree_with_the_program() {
        // `cantara-api` cannot depend on the program, so it carries its own
        // list of suffixes. This is what keeps the two lists one.
        use crate::logic::sourcefiles::SourceFileType;
        for name in [
            "a.song",
            "a.song.yml",
            "a.song.yaml",
            "a.ccli",
            "a.sng",
            "a.png",
            "a.jpg",
            "a.jpeg",
            "a.pdf",
            "a.pptx",
            "a.ppsx",
            "a.pptm",
            "a.ppsm",
            "a.potx",
            "a.odp",
            "a.otp",
            "a.md",
            "a.mp4",
            "a.m4v",
            "a.webm",
            "a.ogv",
            "a.mov",
            "a.bible.json",
            "a.osis",
            "a.osis.xml",
            "a.usfm",
            "a.sfm",
            "a_usfm.zip",
            "a.usfm.zip",
            "a.json",
            "a.zip",
            "a.txt",
            "a.mkv",
        ] {
            let program = SourceFileType::of(name);
            let api = ItemKind::of(name);
            let expected = match program {
                Some(SourceFileType::Song) => ItemKind::Song,
                Some(SourceFileType::Image) => ItemKind::Image,
                Some(SourceFileType::Video) => ItemKind::Video,
                Some(SourceFileType::Pdf) => ItemKind::Pdf,
                Some(SourceFileType::Markdown) => ItemKind::Markdown,
                Some(SourceFileType::Bible) => ItemKind::Bible,
                Some(SourceFileType::Presentation) => ItemKind::Presentation,
                None => ItemKind::Other,
            };
            assert_eq!(api, expected, "{name}");
        }
    }
}
