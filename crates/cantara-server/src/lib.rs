//! The Cantara server: libraries, designs, running orders and presentations
//! shared between the Cantara programs of one organisation.
//!
//! Licensed under the AGPL-3.0-or-later. See
//! `docs/specs/0008-server-version.md` for what it is and why it is built so,
//! and `deploy/` for how to run it.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
// Rows are read as tuples, in the order the query names its columns, right
// beside the query. Naming each tuple type would put the column list in two
// places.
#![allow(clippy::type_complexity)]

pub mod account_links;
pub mod api;
pub mod auth;
pub mod blobs;
pub mod bootstrap;
pub mod client_address;
pub mod config;
pub mod device;
pub mod error;
pub mod gc;
pub mod invitations;
pub mod limiter;
pub mod live;
pub mod mail;
pub mod oidc;
pub mod pages;
pub mod passwords;
pub mod policy;
pub mod quota;
pub mod secrets;
pub mod songs;
pub mod state;
pub mod store;
pub mod upload_limits;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use axum::routing::get;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceBuilder;
use tower_http::compression::CompressionLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::blobs::BlobStore;
use crate::config::Config;
use crate::state::AppState;

/// The most a request may hold that somebody who is not logged in can send: an
/// address, a password, a code. It is read into memory before anything is
/// checked.
pub const PUBLIC_BODY_LIMIT: usize = 64 * 1024;

/// The most a request may hold that is not an upload — a design, a running
/// order. Uploads are written to a file as they arrive and have a limit of
/// their own, `max_upload_bytes`.
pub const BODY_LIMIT: usize = 8 * 1024 * 1024;

/// Every route the server answers, with `state` in it.
pub fn app(state: AppState) -> Router {
    let max_upload_bytes = state.config.max_upload_bytes;
    let web_dir = state.config.web_dir.clone();

    let router = Router::new()
        .nest(cantara_api::API_PREFIX, api::routes(max_upload_bytes))
        .route(
            "/login",
            get(pages::login_page)
                .post(pages::login_submit)
                .layer(DefaultBodyLimit::max(PUBLIC_BODY_LIMIT)),
        )
        .route(
            "/register",
            get(pages::register_page)
                .post(pages::register_submit)
                .layer(DefaultBodyLimit::max(PUBLIC_BODY_LIMIT)),
        )
        .route(
            "/invite/{token}",
            get(pages::invite_page)
                .post(pages::invite_accept)
                .layer(DefaultBodyLimit::max(PUBLIC_BODY_LIMIT)),
        )
        .route(
            "/authorize",
            get(pages::authorize_page)
                .post(pages::authorize_submit)
                .layer(DefaultBodyLimit::max(PUBLIC_BODY_LIMIT)),
        )
        .route(
            "/device",
            get(device::device_page)
                .post(device::device_submit)
                .layer(DefaultBodyLimit::max(PUBLIC_BODY_LIMIT)),
        )
        .route(
            "/confirm/{token}",
            get(pages::confirm_page)
                .post(pages::confirm_submit)
                .layer(DefaultBodyLimit::max(PUBLIC_BODY_LIMIT)),
        )
        .route(
            "/forgot",
            get(pages::forgot_page)
                .post(pages::forgot_submit)
                .layer(DefaultBodyLimit::max(PUBLIC_BODY_LIMIT)),
        )
        .route(
            "/reset/{token}",
            get(pages::reset_page)
                .post(pages::reset_submit)
                .layer(DefaultBodyLimit::max(PUBLIC_BODY_LIMIT)),
        )
        .route("/auth/oidc/callback", get(oidc::callback))
        .route("/auth/oidc/{provider}", get(oidc::start))
        .route("/auth/oidc/t/{tenant}/{provider}", get(oidc::start_tenant))
        .route("/healthz", get(|| async { "ok" }))
        .route("/readyz", get(ready));

    // The web build, where there is one. Every path it does not have a file
    // for is its own route — `/settings`, `/s/{token}` — so it gets the page
    // and decides for itself.
    let router = match web_dir {
        Some(dir) => {
            let index = dir.join("index.html");
            // A file that lies there compressed as well (`app.wasm.br`,
            // `app.wasm.gz` — the Dockerfile and deploy-webserver.sh make
            // them) goes out that way, at no cost per request.
            let files = ServeDir::new(dir)
                .precompressed_br()
                .precompressed_gzip()
                .fallback(ServeFile::new(index));
            router.fallback_service(
                ServiceBuilder::new()
                    .layer(axum::middleware::from_fn(serve_web_build))
                    .service(files),
            )
        }
        None => router,
    };

    router
        // Text only, and WebAssembly. A picture or a PDF is compressed
        // already, and a PDF is read in pieces: a viewer that is sent it
        // compressed is not told how long it is and has to take it whole.
        .layer(CompressionLayer::new().compress_when(is_text))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(axum::middleware::from_fn_with_state(state.clone(), harden))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// What every answer tells the browser, whatever is in it.
async fn harden(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // Addresses of this server can be secrets: a shared presentation, an
    // invitation, a new password.
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    if state.config.secure_cookies() {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000"),
        );
    }
    response
}

/// Whether an answer is worth compressing on its way out.
fn is_text(
    _: StatusCode,
    _: axum::http::Version,
    headers: &HeaderMap,
    _: &axum::http::Extensions,
) -> bool {
    let kind = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let kind = kind.split(';').next().unwrap_or_default().trim();
    // Not an event stream, which has to arrive as it is written.
    (kind.starts_with("text/") && kind != "text/event-stream")
        || matches!(
            kind,
            "application/json" | "application/javascript" | "application/wasm" | "image/svg+xml"
        )
}

/// How long a browser may keep a file of the web build.
///
/// A file whose name carries the hash of its content (`cantara-dxh….js`) never
/// changes, and is not asked for again. Everything else — above all the page
/// that names those files — is asked about every time, or a browser would go
/// on running the version before the last update.
///
/// The page itself is also told what it may load, see [`policy`].
async fn serve_web_build(request: Request, next: Next) -> Response {
    let shared = request.uri().path().starts_with("/s/");
    let hashed = request
        .uri()
        .path()
        .strip_prefix("/assets/")
        .is_some_and(|name| name.contains("-dxh"));
    let mut response = next.run(request).await;
    // A file that is gone is answered with the page, which must not be kept
    // under that file's name.
    let is_page = response
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|kind| kind.as_bytes().starts_with(b"text/html"));
    if is_page {
        policy::set(
            response.headers_mut(),
            if shared {
                policy::SHARED_PRESENTATION
            } else {
                policy::WEB_BUILD
            },
        );
    }
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if hashed && !is_page {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        }),
    );
    response
}

/// Ready when the database answers.
async fn ready(State(state): State<AppState>) -> StatusCode {
    match sqlx::query("SELECT 1").execute(&state.db).await {
        Ok(_) => StatusCode::OK,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// Where file content is kept, as configured.
fn open_storage(config: &Config) -> Result<BlobStore, String> {
    use std::sync::Arc;

    let receiving =
        |error: std::io::Error| format!("cannot use {}: {error}", config.blob_dir.display());
    match &config.storage {
        config::StorageConfig::Directory => BlobStore::open(&config.blob_dir).map_err(receiving),
        config::StorageConfig::Memory => BlobStore::object(
            Arc::new(object_store::memory::InMemory::new()),
            "",
            &config.blob_dir.join("tmp"),
        )
        .map_err(receiving),
        config::StorageConfig::S3 {
            bucket,
            region,
            endpoint,
            access_key_id,
            secret_access_key,
            prefix,
            path_style,
        } => {
            // What the environment says the AWS way (`AWS_*`) is the base;
            // Cantara's own variables win.
            let mut builder =
                object_store::aws::AmazonS3Builder::from_env().with_bucket_name(bucket);
            if let Some(region) = region {
                builder = builder.with_region(region);
            }
            if let Some(endpoint) = endpoint {
                builder = builder
                    .with_endpoint(endpoint)
                    .with_allow_http(endpoint.starts_with("http://"));
            }
            if let Some(key) = access_key_id {
                builder = builder.with_access_key_id(key);
            }
            if let Some(secret) = secret_access_key {
                builder = builder.with_secret_access_key(secret);
            }
            let store = builder
                .with_virtual_hosted_style_request(!path_style)
                .build()
                .map_err(|error| format!("the S3 storage cannot be used: {error}"))?;
            BlobStore::object(Arc::new(store), prefix, &config.blob_dir.join("tmp"))
                .map_err(receiving)
        }
    }
}

/// Connects, migrates, prepares a fresh server, and returns the state to serve
/// from.
pub async fn prepare(config: Config) -> Result<AppState, String> {
    let db = PgPoolOptions::new()
        .max_connections(20)
        .connect(&config.database_url)
        .await
        .map_err(|error| format!("cannot reach the database: {error}"))?;
    sqlx::migrate!("./migrations")
        .run(&db)
        .await
        .map_err(|error| format!("cannot migrate the database: {error}"))?;
    mail::Mailer::new(&config.mail)?;
    let blobs = open_storage(&config)?;
    tracing::info!("keeping file content in {}", blobs.describe());
    bootstrap::run(&db, &config)
        .await
        .map_err(|error| format!("cannot prepare the server: {error}"))?;
    Ok(AppState::new(config, db, blobs))
}
