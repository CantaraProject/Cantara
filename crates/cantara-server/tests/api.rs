//! The server, driven through its HTTP API against a real PostgreSQL.
//!
//! Each test gets a database of its own, created on the server that
//! `CANTARA_TEST_DATABASE_URL` points at (a URL whose user may create
//! databases). Without that variable the tests say so and pass — a plain
//! `cargo test` on a machine without PostgreSQL stays green, and CI sets it.
//!
//! ```sh
//! CANTARA_TEST_DATABASE_URL=postgres://cantara@127.0.0.1:5432/postgres cargo test -p cantara-server
//! ```

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use cantara_api::*;
use futures_util::{SinkExt, StreamExt};
use http_body_util::BodyExt;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

use cantara_server::config::Config;

struct TestServer {
    app: Router,
    state: cantara_server::state::AppState,
    _blobs: tempfile::TempDir,
    mail: tempfile::TempDir,
    database_url: String,
}

async fn server() -> Option<TestServer> {
    let Ok(base) = std::env::var("CANTARA_TEST_DATABASE_URL") else {
        eprintln!("CANTARA_TEST_DATABASE_URL is not set; skipping");
        return None;
    };
    let name = format!("cantara_test_{}", Uuid::now_v7().simple());
    let admin = sqlx::PgPool::connect(&base)
        .await
        .expect("the test database server answers");
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&admin)
        .await
        .expect("a test database can be created");
    let mut url = url::Url::parse(&base).expect("a URL");
    url.set_path(&name);

    let blobs = tempfile::tempdir().expect("a temporary directory");
    let mail = tempfile::tempdir().expect("a temporary directory");
    let mut config = Config::for_tests(url.as_str(), blobs.path().to_path_buf());
    config.storage = storage_under_test(&name);
    config.mail = cantara_server::config::MailConfig::Directory {
        path: mail.path().to_path_buf(),
        from: "Cantara <cantara@example.org>".to_string(),
    };
    let state = cantara_server::prepare(config)
        .await
        .expect("the server starts");
    Some(TestServer {
        app: cantara_server::app(state.clone()),
        state,
        _blobs: blobs,
        mail,
        database_url: url.to_string(),
    })
}

/// Where these tests keep file content: a directory unless
/// `CANTARA_TEST_STORAGE` says `memory` (an object store in memory) or `s3`
/// (a bucket, named by `CANTARA_TEST_S3_BUCKET` and reached at
/// `CANTARA_TEST_S3_ENDPOINT` with `CANTARA_TEST_S3_ACCESS_KEY_ID` and
/// `CANTARA_TEST_S3_SECRET_ACCESS_KEY` — a Versity S3 Gateway, in CI). Each test keeps its
/// content under a prefix of its own.
fn storage_under_test(prefix: &str) -> cantara_server::config::StorageConfig {
    use cantara_server::config::StorageConfig;
    let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    match var("CANTARA_TEST_STORAGE").as_deref() {
        Some("memory") => StorageConfig::Memory,
        Some("s3") => StorageConfig::S3 {
            bucket: var("CANTARA_TEST_S3_BUCKET").expect("CANTARA_TEST_S3_BUCKET"),
            region: Some(var("CANTARA_TEST_S3_REGION").unwrap_or_else(|| "us-east-1".to_string())),
            endpoint: var("CANTARA_TEST_S3_ENDPOINT"),
            access_key_id: var("CANTARA_TEST_S3_ACCESS_KEY_ID"),
            secret_access_key: var("CANTARA_TEST_S3_SECRET_ACCESS_KEY"),
            prefix: prefix.to_string(),
            path_style: true,
        },
        _ => StorageConfig::Directory,
    }
}

/// Who a request is sent as.
#[derive(Clone)]
enum As {
    Nobody,
    Bearer(String),
    Cookie(String),
}

impl TestServer {
    async fn send(&self, request: Request<Body>) -> (StatusCode, Vec<u8>, axum::http::HeaderMap) {
        let response = self.app.clone().oneshot(request).await.expect("an answer");
        let status = response.status();
        let headers = response.headers().clone();
        let body = response
            .into_body()
            .collect()
            .await
            .expect("a body")
            .to_bytes()
            .to_vec();
        (status, body, headers)
    }

    fn request(&self, method: &str, path: &str, who: &As) -> axum::http::request::Builder {
        let builder = Request::builder().method(method).uri(path);
        match who {
            As::Nobody => builder,
            As::Bearer(token) => builder.header(header::AUTHORIZATION, format!("Bearer {token}")),
            As::Cookie(token) => {
                builder.header(header::COOKIE, format!("{SESSION_COOKIE}={token}"))
            }
        }
    }

    async fn json<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        who: &As,
        body: Option<Value>,
    ) -> (StatusCode, Option<T>) {
        let path = format!("{API_PREFIX}{path}");
        let request = match body {
            Some(body) => self
                .request(method, &path, who)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string())),
            None => self.request(method, &path, who).body(Body::empty()),
        }
        .expect("a request");
        let (status, bytes, _) = self.send(request).await;
        (status, serde_json::from_slice(&bytes).ok())
    }

    async fn ok<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        who: &As,
        body: Option<Value>,
    ) -> T {
        let (status, value) = self.json::<Value>(method, path, who, body).await;
        assert!(
            status.is_success(),
            "{method} {path} answered {status}: {value:?}"
        );
        serde_json::from_value(value.unwrap_or(Value::Null)).expect("the expected answer")
    }

    async fn status(&self, method: &str, path: &str, who: &As, body: Option<Value>) -> StatusCode {
        self.json::<Value>(method, path, who, body).await.0
    }

    async fn upload(
        &self,
        path: &str,
        who: &As,
        file_name: &str,
        content: &[u8],
        fields: &[(&str, &str)],
    ) -> (StatusCode, Value) {
        let boundary = "cantara-test-boundary";
        let mut body = Vec::new();
        for (name, value) in fields {
            body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
        }
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(content);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let request = self
            .request(
                if path.contains("/items/") {
                    "PUT"
                } else {
                    "POST"
                },
                &format!("{API_PREFIX}{path}"),
                who,
            )
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .expect("a request");
        let (status, bytes, _) = self.send(request).await;
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    /// Logs in with a password and returns the session cookie's token.
    async fn login(&self, email: &str, password: &str) -> As {
        let request = Request::post(format!("{API_PREFIX}/auth/login"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "email": email, "password": password }).to_string(),
            ))
            .expect("a request");
        let (status, _, headers) = self.send(request).await;
        assert_eq!(status, StatusCode::OK, "login of {email}");
        let cookie = headers
            .get(header::SET_COOKIE)
            .and_then(|value| value.to_str().ok())
            .expect("a cookie");
        let token = cookie
            .split(';')
            .next()
            .and_then(|pair| pair.split_once('='))
            .map(|(_, token)| token.to_string())
            .expect("a token in the cookie");
        As::Cookie(token)
    }

    async fn register(&self, email: &str, name: &str) -> As {
        // Without mail there is no link to open first.
        let (app, _) = with_limits(self, |config| {
            config.mail = cantara_server::config::MailConfig::Off;
        });
        let request = Request::post(format!("{API_PREFIX}/auth/register"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "email": email, "password": "a long password", "display_name": name })
                    .to_string(),
            ))
            .unwrap();
        let answer = app.oneshot(request).await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK, "registration of {email}");
        self.login(email, "a long password").await
    }
}

async fn admin_and_tenant(server: &TestServer) -> (As, Uuid) {
    let admin = server.login("admin@example.org", "admin-password").await;
    let me: Me = server.ok("GET", "/me", &admin, None).await;
    assert!(me.user.is_server_admin);
    assert_eq!(
        me.tenants.len(),
        1,
        "the single tenant was created on first start"
    );
    assert!(me.tenants[0].is_admin);
    (admin, me.tenants[0].tenant.uuid)
}

const SONG: &str = "#title: Amazing Grace\n#author: John Newton\n\nAmazing grace, how sweet the sound\nthat saved a wretch like me\n";

#[tokio::test]
async fn logging_in_and_out() {
    let Some(server) = server().await else { return };
    let info: ServerInfo = server.ok("GET", "/info", &As::Nobody, None).await;
    assert!(info.single_tenant);

    assert_eq!(
        server.status("GET", "/me", &As::Nobody, None).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .status(
                "POST",
                "/auth/login",
                &As::Nobody,
                Some(json!({ "email": "admin@example.org", "password": "wrong" }))
            )
            .await,
        StatusCode::UNAUTHORIZED
    );
    let (admin, _) = admin_and_tenant(&server).await;
    assert_eq!(
        server.status("POST", "/auth/logout", &admin, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        server.status("GET", "/me", &admin, None).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_song_is_stored_versioned_and_synced() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let library: LibraryInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/libraries"),
            &admin,
            Some(json!({ "name": "Lieder" })),
        )
        .await;
    let base = format!("/tenants/{tenant}/libraries/{}", library.uuid);

    // A song without a uuid is given one, written into the file.
    let (status, stored) = server
        .upload(
            &format!("{base}/items"),
            &admin,
            "Amazing Grace.song",
            SONG.as_bytes(),
            &[("relative_path", "Lieder/Amazing Grace.song")],
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{stored}");
    let stored: StoredItem = serde_json::from_value(stored).unwrap();
    assert_eq!(stored.outcome, StoreOutcome::Created);
    assert_eq!(stored.item.current.title, "Amazing Grace");
    assert_eq!(
        stored.item.current.tags.get("author").map(String::as_str),
        Some("John Newton")
    );
    let lineage = stored.item.lineage;
    let first_version = stored.item.current.uuid;

    let request = server
        .request(
            "GET",
            &format!("{API_PREFIX}/tenants/{tenant}/versions/{first_version}/content"),
            &admin,
        )
        .body(Body::empty())
        .unwrap();
    let (status, content, headers) = server.send(request).await;
    assert_eq!(status, StatusCode::OK);
    let content = String::from_utf8(content).unwrap();
    assert!(
        content.starts_with(&format!("#uuid: {lineage}\n")),
        "{content}"
    );
    assert!(
        headers
            .get(header::CACHE_CONTROL)
            .unwrap()
            .to_str()
            .unwrap()
            .contains("immutable")
    );

    // Whoever has it already is told so, and gets nothing.
    let mut request = server
        .request(
            "GET",
            &format!("{API_PREFIX}/tenants/{tenant}/versions/{first_version}/content"),
            &admin,
        )
        .body(Body::empty())
        .unwrap();
    request
        .headers_mut()
        .insert(header::IF_NONE_MATCH, headers[header::ETAG].clone());
    let (status, nothing, _) = server.send(request).await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert!(nothing.is_empty());

    // The same file again is nothing new.
    let (_, again) = server
        .upload(
            &format!("{base}/items"),
            &admin,
            "Amazing Grace.song",
            SONG.as_bytes(),
            &[("relative_path", "Lieder/Amazing Grace.song")],
        )
        .await;
    assert_eq!(again["outcome"], "unchanged");

    let index: LibraryIndex = server
        .ok("GET", &format!("{base}/index"), &admin, None)
        .await;
    assert!(index.complete);
    assert_eq!(index.entries.len(), 1);
    let seen = index.revision;

    // Edited: a new version under the same lineage, and the sync sees it.
    let edited = content.replace("Amazing grace", "Amazing Grace");
    let (_, changed) = server
        .upload(
            &format!("{base}/items/{lineage}"),
            &admin,
            "Amazing Grace.song",
            edited.as_bytes(),
            &[("base_version", &first_version.to_string())],
        )
        .await;
    assert_eq!(changed["outcome"], "new_version", "{changed}");
    let index: LibraryIndex = server
        .ok("GET", &format!("{base}/index?since={seen}"), &admin, None)
        .await;
    assert!(!index.complete);
    assert_eq!(index.entries.len(), 1);
    assert_ne!(index.entries[0].version, first_version);

    // An edit that started from the old version is refused.
    let (status, conflict) = server
        .upload(
            &format!("{base}/items/{lineage}"),
            &admin,
            "Amazing Grace.song",
            b"#title: Other\n\nText\n",
            &[("base_version", &first_version.to_string())],
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(conflict["code"], "version_conflict");

    let versions: Vec<VersionInfo> = server
        .ok(
            "GET",
            &format!("{base}/items/{lineage}/versions"),
            &admin,
            None,
        )
        .await;
    assert_eq!(versions.len(), 2);

    // Deleted, the sync is told; restored, it is back.
    let seen = index.revision;
    assert_eq!(
        server
            .status("DELETE", &format!("{base}/items/{lineage}"), &admin, None)
            .await,
        StatusCode::NO_CONTENT
    );
    let index: LibraryIndex = server
        .ok("GET", &format!("{base}/index?since={seen}"), &admin, None)
        .await;
    assert_eq!(index.removed, vec![lineage]);
    assert!(index.entries.is_empty());
    let restored: StoredItem = server
        .ok(
            "POST",
            &format!("{base}/items/{lineage}/restore"),
            &admin,
            Some(json!({ "version": first_version })),
        )
        .await;
    assert!(!restored.item.deleted);
    let index: LibraryIndex = server
        .ok("GET", &format!("{base}/index"), &admin, None)
        .await;
    assert_eq!(index.entries.len(), 1);

    // Formats Cantara does not read are refused.
    let (status, _) = server
        .upload(&format!("{base}/items"), &admin, "notes.txt", b"text", &[])
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn members_see_only_what_is_shared_with_them() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let singer = server.register("singer@example.org", "Sänger").await;
    let me: Me = server.ok("GET", "/me", &singer, None).await;
    let singer_uuid = me.user.uuid;
    assert_eq!(me.tenants.len(), 1, "registration joins the single tenant");
    assert!(!me.tenants[0].is_admin);

    let library: LibraryInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/libraries"),
            &admin,
            Some(json!({ "name": "Intern" })),
        )
        .await;
    let base = format!("/tenants/{tenant}/libraries/{}", library.uuid);

    let visible: Vec<LibraryInfo> = server
        .ok(
            "GET",
            &format!("/tenants/{tenant}/libraries"),
            &singer,
            None,
        )
        .await;
    assert!(visible.is_empty());
    assert_eq!(
        server
            .status("GET", &format!("{base}/index"), &singer, None)
            .await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        server
            .status(
                "POST",
                &format!("/tenants/{tenant}/libraries"),
                &singer,
                Some(json!({ "name": "Meins" }))
            )
            .await,
        StatusCode::FORBIDDEN
    );

    // Shared with a group the singer is in: readable, not writable.
    let group: GroupInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/groups"),
            &admin,
            Some(json!({ "name": "Chor" })),
        )
        .await;
    assert_eq!(
        server
            .status(
                "PUT",
                &format!("/tenants/{tenant}/groups/{}/members", group.uuid),
                &admin,
                Some(json!({ "user": singer_uuid }))
            )
            .await,
        StatusCode::NO_CONTENT
    );
    let _: GrantInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/grants/library/{}", library.uuid),
            &admin,
            Some(json!({ "grantee": { "type": "group", "uuid": group.uuid }, "role": "read" })),
        )
        .await;
    let visible: Vec<LibraryInfo> = server
        .ok(
            "GET",
            &format!("/tenants/{tenant}/libraries"),
            &singer,
            None,
        )
        .await;
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].role, Role::Read);
    let (status, _) = server
        .upload(
            &format!("{base}/items"),
            &singer,
            "Lied.song",
            SONG.as_bytes(),
            &[],
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Raised to write for the singer personally.
    let _: GrantInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/grants/library/{}", library.uuid),
            &admin,
            Some(json!({ "grantee": { "type": "user", "uuid": singer_uuid }, "role": "write" })),
        )
        .await;
    let (status, _) = server
        .upload(
            &format!("{base}/items"),
            &singer,
            "Lied.song",
            SONG.as_bytes(),
            &[],
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    // A group member who is not a manager cannot add people.
    assert_eq!(
        server
            .status(
                "PUT",
                &format!("/tenants/{tenant}/groups/{}/members", group.uuid),
                &singer,
                Some(json!({ "user": singer_uuid, "role": "manager" }))
            )
            .await,
        StatusCode::FORBIDDEN
    );

    // Every member can use the tenant's designs; only granted ones change them.
    let entries: Vec<SettingsEntry> = server
        .ok("GET", &format!("/tenants/{tenant}/settings"), &singer, None)
        .await;
    assert!(entries.is_empty());
    let design = json!({ "name": "Gottesdienst", "body": { "name": "Gottesdienst", "presentation_design_settings": {} } });
    assert_eq!(
        server
            .status(
                "POST",
                &format!("/tenants/{tenant}/settings/design"),
                &singer,
                Some(design.clone())
            )
            .await,
        StatusCode::FORBIDDEN
    );
    let created: SettingsEntry = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/settings/design"),
            &admin,
            Some(design.clone()),
        )
        .await;
    let entries: Vec<SettingsEntry> = server
        .ok(
            "GET",
            &format!("/tenants/{tenant}/settings?kind=design"),
            &singer,
            None,
        )
        .await;
    assert_eq!(entries.len(), 1);
    let saved: SettingsEntry = server
        .ok(
            "PUT",
            &format!("/tenants/{tenant}/settings/design/{}", created.lineage),
            &admin,
            Some(json!({ "name": "Neu", "body": {}, "base_version": created.version })),
        )
        .await;
    assert_ne!(saved.version, created.version);
    assert_eq!(
        server
            .status(
                "PUT",
                &format!("/tenants/{tenant}/settings/design/{}", created.lineage),
                &admin,
                Some(json!({ "name": "Alt", "body": {}, "base_version": created.version })),
            )
            .await,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn tenants_do_not_see_one_another() {
    let Some(server) = server().await else { return };
    let (admin, first) = admin_and_tenant(&server).await;
    let library: LibraryInfo = server
        .ok(
            "POST",
            &format!("/tenants/{first}/libraries"),
            &admin,
            Some(json!({ "name": "Lieder" })),
        )
        .await;
    let (_, stored) = server
        .upload(
            &format!("/tenants/{first}/libraries/{}/items", library.uuid),
            &admin,
            "Lied.song",
            SONG.as_bytes(),
            &[],
        )
        .await;
    let version = stored["item"]["current"]["uuid"]
        .as_str()
        .unwrap()
        .to_string();

    let second: TenantInfo = server
        .ok(
            "POST",
            "/tenants",
            &admin,
            Some(json!({ "name": "Nachbargemeinde", "slug": "nachbar" })),
        )
        .await;
    let invitation: InvitationInfo = server
        .ok(
            "POST",
            &format!("/tenants/{}/invitations", second.uuid),
            &admin,
            Some(json!({ "email": "other@example.org" })),
        )
        .await;
    let token = invitation
        .link
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    let preview: InvitationPreview = server
        .ok("GET", &format!("/invitations/{token}"), &As::Nobody, None)
        .await;
    assert_eq!(preview.tenant.uuid, second.uuid);
    let _: Me = server
        .ok(
            "POST",
            "/auth/register",
            &As::Nobody,
            Some(json!({ "email": "other@example.org", "password": "a long password", "display_name": "Other", "invitation": token })),
        )
        .await;
    let other = server.login("other@example.org", "a long password").await;
    let me: Me = server.ok("GET", "/me", &other, None).await;
    // Registration on a single-tenant server joins the default tenant too, so
    // this account is in both — leave the first, then look.
    if me
        .tenants
        .iter()
        .any(|membership| membership.tenant.uuid == first)
    {
        assert_eq!(
            server
                .status(
                    "DELETE",
                    &format!("/tenants/{first}/members/{}", me.user.uuid),
                    &other,
                    None
                )
                .await,
            StatusCode::NO_CONTENT
        );
    }

    for path in [
        format!("/tenants/{first}/libraries"),
        format!("/tenants/{first}/libraries/{}/index", library.uuid),
        format!("/tenants/{first}/versions/{version}/content"),
        format!("/tenants/{first}/members"),
        format!("/tenants/{first}/selections"),
    ] {
        assert_eq!(
            server.status("GET", &path, &other, None).await,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    // Asked through the tenant the account does belong to, the version of the
    // other tenant is not there either.
    assert_eq!(
        server
            .status(
                "GET",
                &format!("/tenants/{}/versions/{version}/content", second.uuid),
                &other,
                None
            )
            .await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_desktop_program_gets_a_token_through_the_browser() {
    let Some(server) = server().await else { return };
    let (admin, _) = admin_and_tenant(&server).await;
    let As::Cookie(cookie) = admin.clone() else {
        unreachable!()
    };

    let verifier = "a-verifier-that-is-long-enough-to-be-a-real-pkce-verifier-1234";
    let challenge = {
        use base64::Engine;
        use sha2::Digest;
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(sha2::Sha256::digest(verifier.as_bytes()))
    };
    let redirect = "http://127.0.0.1:53999/callback";
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", DESKTOP_CLIENT_ID)
        .append_pair("redirect_uri", redirect)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", "xyz")
        .append_pair("device_name", "Technik-Laptop")
        .finish();
    let request = Request::post("/authorize")
        .header(header::COOKIE, format!("{SESSION_COOKIE}={cookie}"))
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form))
        .unwrap();
    let (status, _, headers) = server.send(request).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let location =
        url::Url::parse(headers.get(header::LOCATION).unwrap().to_str().unwrap()).unwrap();
    assert!(location.as_str().starts_with(redirect));
    let pairs: std::collections::HashMap<_, _> = location.query_pairs().into_owned().collect();
    assert_eq!(pairs["state"], "xyz");

    // A wrong verifier gets nothing, and burns the code.
    let token: TokenResponse = server
        .ok(
            "POST",
            "/auth/token",
            &As::Nobody,
            Some(json!({ "code": pairs["code"], "code_verifier": verifier, "redirect_uri": redirect, "device_name": "Technik-Laptop" })),
        )
        .await;
    let program = As::Bearer(token.access_token);
    let me: Me = server.ok("GET", "/me", &program, None).await;
    assert_eq!(me.user.email, "admin@example.org");
    assert_eq!(
        server
            .status("POST", "/auth/token", &As::Nobody, Some(json!({ "code": pairs["code"], "code_verifier": verifier, "redirect_uri": redirect })))
            .await,
        StatusCode::BAD_REQUEST,
        "a code is used once"
    );

    let tokens: Vec<ApiTokenInfo> = server.ok("GET", "/me/tokens", &admin, None).await;
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].name, "Technik-Laptop");
    assert_eq!(
        server
            .status(
                "DELETE",
                &format!("/me/tokens/{}", tokens[0].uuid),
                &admin,
                None
            )
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        server.status("GET", "/me", &program, None).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_cookie_request_from_another_site_is_refused() {
    let Some(server) = server().await else { return };
    let (As::Cookie(cookie), tenant) = admin_and_tenant(&server).await else {
        unreachable!()
    };
    let request = Request::post(format!("{API_PREFIX}/tenants/{tenant}/libraries"))
        .header(header::COOKIE, format!("{SESSION_COOKIE}={cookie}"))
        .header(header::ORIGIN, "https://evil.example")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "name": "x" }).to_string()))
        .unwrap();
    assert_eq!(server.send(request).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn running_orders_are_saved_and_shared() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let singer = server.register("singer@example.org", "Sänger").await;
    let manifest = json!({ "format": "cantara.selection", "version": 1, "items": [{ "name": "Amazing Grace", "lineage": Uuid::now_v7() }] });
    let saved: SelectionDetail = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/selections"),
            &admin,
            Some(json!({ "name": "3. Advent", "date": "2026-12-13", "manifest": manifest })),
        )
        .await;
    assert_eq!(saved.summary.item_count, 1);
    assert_eq!(
        server
            .status(
                "POST",
                &format!("/tenants/{tenant}/selections"),
                &admin,
                Some(json!({ "name": "x", "manifest": { "items": [] } }))
            )
            .await,
        StatusCode::BAD_REQUEST
    );

    let visible: Vec<SelectionSummary> = server
        .ok(
            "GET",
            &format!("/tenants/{tenant}/selections"),
            &singer,
            None,
        )
        .await;
    assert!(visible.is_empty());
    let me: Me = server.ok("GET", "/me", &singer, None).await;
    let _: GrantInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/grants/selection/{}", saved.summary.uuid),
            &admin,
            Some(json!({ "grantee": { "type": "user", "uuid": me.user.uuid }, "role": "read" })),
        )
        .await;
    let visible: Vec<SelectionSummary> = server
        .ok(
            "GET",
            &format!("/tenants/{tenant}/selections"),
            &singer,
            None,
        )
        .await;
    assert_eq!(visible.len(), 1);
    assert_eq!(
        server
            .status(
                "PUT",
                &format!("/tenants/{tenant}/selections/{}", saved.summary.uuid),
                &singer,
                Some(json!({ "name": "x", "manifest": manifest }))
            )
            .await,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn a_presentation_is_shared_through_the_server() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let session: SessionInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/sessions"),
            &admin,
            Some(json!({ "name": "Gottesdienst" })),
        )
        .await;
    let watch = session
        .watch_link
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    let control = session
        .control_link
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();

    let link: SessionLink = server
        .ok("GET", &format!("/links/{watch}"), &As::Nobody, None)
        .await;
    assert_eq!(link.access, SessionAccess::Watch);
    assert!(!link.login_required);
    let link: SessionLink = server
        .ok("GET", &format!("/links/{control}"), &As::Nobody, None)
        .await;
    assert!(link.login_required);

    // A real socket needs a real listener.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = server.app.clone();
    tokio::spawn(async move { axum::serve(listener, app).await });
    let socket_url = |link: &str| {
        format!(
            "ws://{address}{API_PREFIX}/sessions/{}/socket?link={link}",
            session.uuid
        )
    };

    let As::Cookie(cookie) = admin.clone() else {
        unreachable!()
    };
    let mut request =
        tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(socket_url(
            &control,
        ))
        .unwrap();
    request.headers_mut().insert(
        header::COOKIE,
        format!("{SESSION_COOKIE}={cookie}").parse().unwrap(),
    );
    let (mut controller, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    let (mut watcher, _) = tokio_tungstenite::connect_async(socket_url(&watch))
        .await
        .unwrap();

    async fn next(
        socket: &mut (
                 impl StreamExt<
            Item = Result<
                tokio_tungstenite::tungstenite::Message,
                tokio_tungstenite::tungstenite::Error,
            >,
        > + Unpin
             ),
    ) -> SessionServerMessage {
        loop {
            let message = tokio::time::timeout(std::time::Duration::from_secs(5), socket.next())
                .await
                .expect("a message in time")
                .expect("an open socket")
                .expect("a message");
            if let tokio_tungstenite::tungstenite::Message::Text(text) = message {
                let parsed: SessionServerMessage = serde_json::from_str(text.as_str()).unwrap();
                if !matches!(parsed, SessionServerMessage::Viewers { .. }) {
                    return parsed;
                }
            }
        }
    }
    let send = |message: SessionClientMessage| {
        tokio_tungstenite::tungstenite::Message::Text(
            serde_json::to_string(&message).unwrap().into(),
        )
    };

    assert!(matches!(
        next(&mut controller).await,
        SessionServerMessage::Snapshot {
            state: None,
            access: SessionAccess::Control,
            ..
        }
    ));
    assert!(matches!(
        next(&mut watcher).await,
        SessionServerMessage::Snapshot {
            state: None,
            access: SessionAccess::Watch,
            ..
        }
    ));

    let presentation = json!({ "presentation": [{ "slides": [1, 2, 3] }], "position": { "chapter": 0, "slide": 0 }, "is_black_screen": false });
    controller
        .send(send(SessionClientMessage::Replace {
            state: presentation.clone(),
        }))
        .await
        .unwrap();
    match next(&mut watcher).await {
        SessionServerMessage::Snapshot {
            state: Some(state),
            revision,
            ..
        } => {
            assert_eq!(state, presentation);
            assert_eq!(revision, 1);
        }
        other => panic!("expected the presentation, got {other:?}"),
    }

    let after = json!({ "presentation": [{ "slides": [1, 2, 3] }], "position": { "chapter": 0, "slide": 1 }, "is_black_screen": false });
    controller
        .send(send(SessionClientMessage::Patch {
            changes: diff_top_level(&presentation, &after),
        }))
        .await
        .unwrap();
    match next(&mut watcher).await {
        SessionServerMessage::Patch { changes, revision } => {
            assert_eq!(revision, 2);
            assert_eq!(changes.len(), 1, "only the position travels");
            let mut state = presentation.clone();
            apply_patch(&mut state, &changes);
            assert_eq!(state, after);
        }
        other => panic!("expected a patch, got {other:?}"),
    }

    // A watcher cannot steer.
    watcher
        .send(send(SessionClientMessage::Patch {
            changes: serde_json::Map::new(),
        }))
        .await
        .unwrap();
    assert!(matches!(
        next(&mut watcher).await,
        SessionServerMessage::Error { .. }
    ));

    // The state survives in the database.
    let db = sqlx::PgPool::connect(&server.database_url).await.unwrap();
    let revision: i64 = sqlx::query_scalar("SELECT revision FROM sessions WHERE uuid = $1")
        .bind(session.uuid)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(revision, 2);

    // Ended by its owner, everybody is told.
    assert_eq!(
        server
            .status(
                "DELETE",
                &format!("/tenants/{tenant}/sessions/{}", session.uuid),
                &admin,
                None
            )
            .await,
        StatusCode::NO_CONTENT
    );
    assert!(matches!(
        next(&mut watcher).await,
        SessionServerMessage::Ended
    ));
}

#[tokio::test]
async fn a_repository_is_imported_from_a_zip() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let library: LibraryInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/libraries"),
            &admin,
            Some(json!({ "name": "Import" })),
        )
        .await;

    let mut archive = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut archive);
        let options = zip::write::SimpleFileOptions::default();
        for (name, content) in [
            ("Songs-main/Lieder/Amazing Grace.song", SONG),
            ("Songs-main/Lieder/Kopie.song", SONG),
            ("Songs-main/README.txt", "nothing"),
            ("Songs-main/Info.md", "# Info\ntext"),
        ] {
            zip.start_file(name, options).unwrap();
            std::io::Write::write_all(&mut zip, content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }
    let (status, report) = server
        .upload(
            &format!("/tenants/{tenant}/libraries/{}/import", library.uuid),
            &admin,
            "songs.zip",
            archive.get_ref(),
            &[],
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    let report: ImportReport = serde_json::from_value(report).unwrap();
    assert_eq!(report.created, 3);
    assert_eq!(report.skipped, vec!["README.txt".to_string()]);

    let index: LibraryIndex = server
        .ok(
            "GET",
            &format!("/tenants/{tenant}/libraries/{}/index", library.uuid),
            &admin,
            None,
        )
        .await;
    let paths: Vec<_> = index
        .entries
        .iter()
        .map(|entry| entry.relative_path.as_str())
        .collect();
    assert_eq!(
        paths,
        vec!["Info.md", "Lieder/Amazing Grace.song", "Lieder/Kopie.song"]
    );
    assert_eq!(index.entries[0].title, "Info");
}

#[tokio::test]
async fn a_device_without_a_browser_is_let_in_by_code() {
    let Some(server) = server().await else { return };
    let (admin, _) = admin_and_tenant(&server).await;

    let device: DeviceAuthorization = server
        .ok(
            "POST",
            "/auth/device",
            &As::Nobody,
            Some(json!({ "client_id": DESKTOP_CLIENT_ID, "device_name": "Notenpult" })),
        )
        .await;
    assert!(device.verification_uri.ends_with("/device"));
    assert_eq!(device.user_code.len(), 9);

    let server = &server;
    let poll = |code: String| async move {
        server
            .json::<ApiError>(
                "POST",
                "/auth/device/token",
                &As::Nobody,
                Some(json!({ "device_code": code })),
            )
            .await
    };
    let (status, error) = poll(device.device_code.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error.unwrap().code, "authorization_pending");
    let (_, error) = poll(device.device_code.clone()).await;
    assert_eq!(error.unwrap().code, "slow_down", "asked again at once");

    // Somebody logged in types the code in and is shown what they let in.
    let page = |path: String, who: As| async move {
        let request = server.request("GET", &path, &who).body(Body::empty());
        let (status, body, headers) = server.send(request.unwrap()).await;
        (status, String::from_utf8(body).unwrap(), headers)
    };
    let typed = device.user_code.to_lowercase().replace('-', " ");
    let (status, asked, _) = page(
        format!("/device?code={}", typed.replace(' ', "+")),
        admin.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for shown in ["Notenpult", "admin@example.org", &device.user_code] {
        assert!(asked.contains(shown), "{shown} is not in {asked}");
    }
    // Without a code there is nothing to say yes to, and whoever is not logged
    // in is not told what is waiting.
    let (_, asked, _) = page("/device".to_string(), admin.clone()).await;
    assert!(!asked.contains("Allow"), "{asked}");
    let (status, _, headers) = page(format!("/device?code={}", device.user_code), As::Nobody).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(
        headers[header::LOCATION],
        format!("/login?next=%2Fdevice%3Fcode%3D{}", device.user_code)
    );

    let As::Cookie(cookie) = admin else {
        unreachable!()
    };
    let request = Request::post("/device")
        .header(header::COOKIE, format!("{SESSION_COOKIE}={cookie}"))
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!(
            "user_code={}&decision=allow",
            typed.replace(' ', "+")
        )))
        .unwrap();
    let (status, page, _) = server.send(request).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&page).contains("Verbunden"));

    let token: TokenResponse = server
        .ok(
            "POST",
            "/auth/device/token",
            &As::Nobody,
            Some(json!({ "device_code": device.device_code })),
        )
        .await;
    assert_eq!(token.user.email, "admin@example.org");
    let me: Me = server
        .ok("GET", "/me", &As::Bearer(token.access_token), None)
        .await;
    assert_eq!(me.user.email, "admin@example.org");
    let tokens: Vec<ApiTokenInfo> = server
        .ok("GET", "/me/tokens", &As::Cookie(cookie), None)
        .await;
    assert_eq!(tokens[0].name, "Notenpult");

    // The code is used up.
    assert_eq!(
        server
            .json::<ApiError>(
                "POST",
                "/auth/device/token",
                &As::Nobody,
                Some(json!({ "device_code": device.device_code }))
            )
            .await
            .1
            .unwrap()
            .code,
        "expired_token"
    );
}

#[tokio::test]
async fn the_pictures_of_a_shared_presentation_travel_with_it() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let session: SessionInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/sessions"),
            &admin,
            Some(json!({ "name": "Mit Bildern" })),
        )
        .await;
    let watch = session
        .watch_link
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    let path = "/home/technik/Bilder/Banner.png";
    let encoded: String = url::form_urlencoded::byte_serialize(path.as_bytes()).collect();
    let media = format!(
        "{API_PREFIX}/sessions/{}/media?path={encoded}",
        session.uuid
    );

    // A watcher cannot put anything there.
    let request = server
        .request("PUT", &format!("{media}&link={watch}"), &As::Nobody)
        .body(Body::from(b"\x89PNG fake".to_vec()))
        .unwrap();
    assert_eq!(server.send(request).await.0, StatusCode::FORBIDDEN);

    // Before it is there, a viewer is told so.
    let request = server
        .request("GET", &format!("{media}&link={watch}"), &As::Nobody)
        .body(Body::empty())
        .unwrap();
    assert_eq!(server.send(request).await.0, StatusCode::NOT_FOUND);

    // The presenting program, which owns the session, hands it over.
    let request = server
        .request("PUT", &media, &admin)
        .body(Body::from(b"\x89PNG fake".to_vec()))
        .unwrap();
    assert_eq!(server.send(request).await.0, StatusCode::NO_CONTENT);

    // And somebody holding the link to watch gets it.
    let request = server
        .request("GET", &format!("{media}&link={watch}"), &As::Nobody)
        .body(Body::empty())
        .unwrap();
    let (status, bytes, headers) = server.send(request).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, b"\x89PNG fake");
    assert_eq!(headers.get(header::CONTENT_TYPE).unwrap(), "image/png");

    // A document is read in pieces. For that a viewer has to be told that it
    // may be, and how long it is — also by a browser that takes compressed
    // answers — and may ask whether it is there without fetching it.
    let document = media.replace("Banner.png", "Predigt.pdf");
    let request = server
        .request("PUT", &document, &admin)
        .body(Body::from("0123456789".repeat(100)))
        .unwrap();
    assert_eq!(server.send(request).await.0, StatusCode::NO_CONTENT);
    let watched = format!("{document}&link={watch}");
    for (method, range, status, length) in [
        ("HEAD", None, StatusCode::OK, "1000"),
        ("GET", None, StatusCode::OK, "1000"),
        ("GET", Some("bytes=10-14"), StatusCode::PARTIAL_CONTENT, "5"),
    ] {
        let mut request = server
            .request(method, &watched, &As::Nobody)
            .header(header::ACCEPT_ENCODING, "gzip, br");
        if let Some(range) = range {
            request = request.header(header::RANGE, range);
        }
        let (answered, _, headers) = server.send(request.body(Body::empty()).unwrap()).await;
        assert_eq!(answered, status);
        assert_eq!(headers.get(header::ACCEPT_RANGES).unwrap(), "bytes");
        assert_eq!(headers.get(header::CONTENT_LENGTH).unwrap(), length);
        assert!(headers.get(header::CONTENT_ENCODING).is_none());
    }
}

#[tokio::test]
async fn an_invitation_is_sent_by_mail() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let invitation: InvitationInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/invitations"),
            &admin,
            Some(json!({ "email": "chor@example.org" })),
        )
        .await;
    assert!(invitation.mailed);
    let link = invitation.link.unwrap();

    let messages: Vec<_> = std::fs::read_dir(server.mail.path())
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(messages.len(), 1);
    let message = std::fs::read_to_string(messages[0].path()).unwrap();
    assert!(message.contains("To: chor@example.org"), "{message}");
    assert!(message.contains("Gemeinde"));
    // The link is in it — in the text, wrapped or not.
    let unfolded = message.replace("=\r\n", "").replace("=3D", "=");
    assert!(unfolded.contains(&link), "{message}");
}

#[tokio::test]
async fn a_design_travels_with_its_package() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let design: SettingsEntry = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/settings/design"),
            &admin,
            Some(json!({ "name": "Fest", "body": { "name": "Fest" } })),
        )
        .await;
    assert!(!design.has_package);
    let package_path = format!(
        "{API_PREFIX}/tenants/{tenant}/settings/design/{}/package",
        design.lineage
    );

    let request = server
        .request("GET", &package_path, &admin)
        .body(Body::empty())
        .unwrap();
    assert_eq!(server.send(request).await.0, StatusCode::NOT_FOUND);

    let request = server
        .request("PUT", &package_path, &admin)
        .body(Body::from(b"PK zip".to_vec()))
        .unwrap();
    let (status, body, _) = server.send(request).await;
    assert_eq!(status, StatusCode::OK);
    let entry: SettingsEntry = serde_json::from_slice(&body).unwrap();
    assert!(entry.has_package);

    let singer = server.register("singer@example.org", "Sänger").await;
    let request = server
        .request("GET", &package_path, &singer)
        .body(Body::empty())
        .unwrap();
    let (status, bytes, _) = server.send(request).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "every member may take a design over"
    );
    assert_eq!(bytes, b"PK zip");
    let request = server
        .request("PUT", &package_path, &singer)
        .body(Body::from(b"other".to_vec()))
        .unwrap();
    assert_eq!(server.send(request).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_organisation_brings_its_own_login() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let singer = server.register("singer@example.org", "Sänger").await;
    let provider = json!({
        "slug": "bistum",
        "name": "Bistums-Login",
        "issuer": "https://login.example.org/realms/bistum",
        "client_id": "cantara",
        "client_secret": "geheim",
        "auto_join": true
    });
    assert_eq!(
        server
            .status(
                "POST",
                &format!("/tenants/{tenant}/oidc-providers"),
                &singer,
                Some(provider.clone())
            )
            .await,
        StatusCode::FORBIDDEN
    );
    let created: TenantOidcProvider = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/oidc-providers"),
            &admin,
            Some(provider),
        )
        .await;
    assert!(created.has_secret);
    assert_eq!(created.login_path, "/auth/oidc/t/default/bistum");
    assert!(created.redirect_uri.ends_with("/auth/oidc/callback"));

    // The secret is never handed out again.
    let listed: Vec<serde_json::Value> = server
        .ok(
            "GET",
            &format!("/tenants/{tenant}/oidc-providers"),
            &admin,
            None,
        )
        .await;
    assert_eq!(listed.len(), 1);
    assert!(listed[0].get("client_secret").is_none());

    // Offered to everybody before logging in.
    let info: ServerInfo = server.ok("GET", "/info", &As::Nobody, None).await;
    assert!(
        info.oidc_providers
            .iter()
            .any(|provider| provider.id == "t/default/bistum" && provider.name == "Bistums-Login")
    );
    let request = Request::get("/login")
        .header(header::ACCEPT_LANGUAGE, "en")
        .body(Body::empty())
        .unwrap();
    let (_, page, _) = server.send(request).await;
    let page = String::from_utf8_lossy(&page);
    assert!(page.contains("/auth/oidc/t/default/bistum"), "{page}");
    assert!(page.contains("Log in with Bistums-Login"));

    // A provider that does not exist is not started.
    let request = Request::get("/auth/oidc/t/default/nirgends")
        .body(Body::empty())
        .unwrap();
    assert_eq!(server.send(request).await.0, StatusCode::NOT_FOUND);

    assert_eq!(
        server
            .status(
                "DELETE",
                &format!("/tenants/{tenant}/oidc-providers/{}", created.uuid),
                &admin,
                None
            )
            .await,
        StatusCode::NO_CONTENT
    );
    let info: ServerInfo = server.ok("GET", "/info", &As::Nobody, None).await;
    assert!(info.oidc_providers.is_empty());
}

#[tokio::test]
async fn what_a_presentation_showed_goes_when_it_ends() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;

    // A song in a library, whose content must survive any collecting.
    let library: LibraryInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/libraries"),
            &admin,
            Some(json!({ "name": "Lieder" })),
        )
        .await;
    let (_, stored) = server
        .upload(
            &format!("/tenants/{tenant}/libraries/{}/items", library.uuid),
            &admin,
            "Lied.song",
            SONG.as_bytes(),
            &[],
        )
        .await;
    let song_sha = stored["item"]["current"]["sha256"]
        .as_str()
        .unwrap()
        .to_string();

    let session: SessionInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/sessions"),
            &admin,
            Some(json!({ "name": "Kurz" })),
        )
        .await;
    let media = |path: &str| {
        let encoded: String = url::form_urlencoded::byte_serialize(path.as_bytes()).collect();
        format!(
            "{API_PREFIX}/sessions/{}/media?path={encoded}",
            session.uuid
        )
    };
    let video = vec![7u8; 4096];
    let request = server
        .request("PUT", &media("/clips/Intro.mp4"), &admin)
        .body(Body::from(video.clone()))
        .unwrap();
    assert_eq!(server.send(request).await.0, StatusCode::NO_CONTENT);

    // A video is streamed: a range is answered with that range.
    let request = server
        .request("GET", &media("/clips/Intro.mp4"), &admin)
        .header(header::RANGE, "bytes=100-199")
        .body(Body::empty())
        .unwrap();
    let (status, bytes, headers) = server.send(request).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(bytes.len(), 100);
    assert_eq!(headers.get(header::CONTENT_TYPE).unwrap(), "video/mp4");

    // What is in a library is shown without being handed over.
    let linked = format!("/sessions/{}/media/from-library", session.uuid);
    let song = json!({ "path": "/web/Lied.song", "version": stored["item"]["current"]["uuid"] });
    assert_eq!(
        server
            .status("POST", &linked, &As::Nobody, Some(song.clone()))
            .await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server.status("POST", &linked, &admin, Some(song)).await,
        StatusCode::NO_CONTENT
    );
    let request = server
        .request("GET", &media("/web/Lied.song"), &admin)
        .body(Body::empty())
        .unwrap();
    let (status, bytes, _) = server.send(request).await;
    assert_eq!(status, StatusCode::OK);
    // The server has written the identity of the song into it.
    assert!(bytes.ends_with(SONG.as_bytes()));
    let unknown = json!({ "path": "/web/X.mp4", "version": session.uuid });
    assert_eq!(
        server.status("POST", &linked, &admin, Some(unknown)).await,
        StatusCode::NOT_FOUND
    );

    assert_eq!(
        server
            .status(
                "DELETE",
                &format!("/tenants/{tenant}/sessions/{}", session.uuid),
                &admin,
                None
            )
            .await,
        StatusCode::NO_CONTENT
    );
    let db = sqlx::PgPool::connect(&server.database_url).await.unwrap();
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM session_media")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(left, 0);

    let video_sha = {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(&video))
    };
    assert!(server.state.blobs.exists(&video_sha).await);
    let removed = cantara_server::gc::collect(
        &server.state,
        std::time::Duration::ZERO,
        std::time::Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(removed, 1);
    assert!(!server.state.blobs.exists(&video_sha).await);
    assert!(
        server.state.blobs.exists(&song_sha).await,
        "what a library uses stays"
    );
}

#[tokio::test]
async fn old_presentations_are_removed() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let singer = server.register("singer@example.org", "Sänger").await;
    let me: Me = server.ok("GET", "/me", &singer, None).await;
    let open = |name: &'static str| {
        let admin = admin.clone();
        let server = &server;
        async move {
            let session: SessionInfo = server
                .ok(
                    "POST",
                    &format!("/tenants/{tenant}/sessions"),
                    &admin,
                    Some(json!({ "name": name })),
                )
                .await;
            session.uuid
        }
    };
    let ended_long_ago = open("Ostern").await;
    let ended_recently = open("Pfingsten").await;
    let forgotten = open("Vergessen").await;
    let running = open("Läuft").await;
    let _: GrantInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/grants/session/{ended_long_ago}"),
            &admin,
            Some(json!({ "grantee": { "type": "user", "uuid": me.user.uuid }, "role": "read" })),
        )
        .await;
    for session in [ended_long_ago, ended_recently] {
        assert_eq!(
            server
                .status(
                    "DELETE",
                    &format!("/tenants/{tenant}/sessions/{session}"),
                    &admin,
                    None
                )
                .await,
            StatusCode::NO_CONTENT
        );
    }

    // Time passes: one presentation ended more than a week ago, another was
    // left running when the laptop was closed a month ago.
    let db = sqlx::PgPool::connect(&server.database_url).await.unwrap();
    sqlx::query("UPDATE sessions SET ended_at = now() - interval '8 days' WHERE uuid = $1")
        .bind(ended_long_ago)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET last_active = now() - interval '31 days' WHERE uuid = $1")
        .bind(forgotten)
        .execute(&db)
        .await
        .unwrap();

    let removed = cantara_server::gc::remove_sessions(&server.state)
        .await
        .unwrap();
    assert_eq!(
        removed,
        cantara_server::gc::SessionsRemoved {
            ended: 1,
            deleted: 1
        }
    );

    let remaining: Vec<(Uuid, bool)> =
        sqlx::query_as("SELECT uuid, ended_at IS NOT NULL FROM sessions ORDER BY created_at")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(
        remaining,
        vec![(ended_recently, true), (forgotten, true), (running, false)]
    );
    let grants: i64 =
        sqlx::query_scalar("SELECT count(*) FROM grants WHERE resource_kind = 'session'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(
        grants, 0,
        "what was shared of a deleted presentation goes with it"
    );

    // The one ended for being idle is not deleted before its week is up.
    let again = cantara_server::gc::remove_sessions(&server.state)
        .await
        .unwrap();
    assert_eq!(again, cantara_server::gc::SessionsRemoved::default());
}

#[test]
fn the_published_openapi_document_is_current() {
    let generated = serde_json::to_string_pretty(&cantara_server::api::openapi()).unwrap() + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("openapi.json");
    if std::env::var("UPDATE_OPENAPI").is_ok() || !path.exists() {
        std::fs::write(&path, &generated).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap();
    assert!(
        committed == generated,
        "the API changed: run `UPDATE_OPENAPI=1 cargo test -p cantara-server` and commit openapi.json"
    );
}

/// The web build is several megabytes, and is what a viewer waits for first:
/// it goes out compressed, and is asked for once per version.
#[tokio::test]
async fn the_web_build_is_sent_compressed_and_kept_by_the_browser() {
    let Some(server) = server().await else { return };
    let web = tempfile::tempdir().expect("a temporary directory");
    let assets = web.path().join("assets");
    std::fs::create_dir(&assets).expect("a directory");
    let write = |name: &str, content: &str| {
        std::fs::write(assets.join(name), content).expect("written");
    };
    std::fs::write(web.path().join("index.html"), "<html></html>".repeat(100)).expect("written");
    write("app-dxh1.wasm", "the program");
    write("app-dxh1.wasm.br", "the program, small");
    write("app-dxh1.js", &"let a;".repeat(100));
    write("photo-dxh1.png", &"pixels".repeat(100));

    let mut config = server.state.config.clone();
    config.web_dir = Some(web.path().to_path_buf());
    let (db, blobs) = (server.state.db.clone(), server.state.blobs.clone());
    let app = cantara_server::app(cantara_server::state::AppState::new(config, db, blobs));
    let get = async |path: &str| {
        let request = Request::get(path)
            .header(header::ACCEPT_ENCODING, "gzip, br")
            .body(Body::empty())
            .expect("a request");
        let response = app.clone().oneshot(request).await.expect("an answer");
        let header = |name| {
            response
                .headers()
                .get(name)
                .map(|value| value.to_str().expect("text").to_string())
                .unwrap_or_default()
        };
        (
            header(header::CONTENT_ENCODING),
            header(header::CACHE_CONTROL),
        )
    };
    let kept = "public, max-age=31536000, immutable".to_string();
    let asked = "no-cache".to_string();

    // As it was compressed beforehand, and on the way out where it was not.
    assert_eq!(
        get("/assets/app-dxh1.wasm").await,
        ("br".into(), kept.clone())
    );
    assert_eq!(
        get("/assets/app-dxh1.js").await,
        ("gzip".into(), kept.clone())
    );
    assert_eq!(get("/assets/photo-dxh1.png").await, (String::new(), kept));
    // The page names the files, so it is never taken from the cache unasked —
    // nor when it stands in for a file that is gone.
    assert_eq!(get("/s/a-link").await, ("gzip".into(), asked.clone()));
    assert_eq!(get("/assets/old-dxh0.js").await, ("gzip".into(), asked));
}

/// The name of a shared presentation leads to it for the members who may join,
/// as far as they may.
#[tokio::test]
async fn members_join_a_presentation_as_far_as_they_may() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let (berta, carl) = (
        server.register("berta@example.org", "Berta").await,
        server.register("carl@example.org", "Carl").await,
    );
    let berta_id = server.ok::<Me>("GET", "/me", &berta, None).await.user.uuid;
    let everyone = |access: &str| json!({ "grantee": { "type": "everyone" }, "access": access });
    let to_berta =
        |access: &str| json!({ "grantee": { "type": "user", "uuid": berta_id }, "access": access });

    // Only an admin says what holds where nothing else is said, and a
    // presentation takes it with it when it is opened.
    let defaults = format!("/tenants/{tenant}/session-permissions");
    assert_eq!(
        server
            .status("PUT", &defaults, &berta, Some(json!([everyone("watch")])))
            .await,
        StatusCode::FORBIDDEN
    );
    let _: Vec<SessionPermission> = server
        .ok("PUT", &defaults, &admin, Some(json!([everyone("team")])))
        .await;
    let session: SessionInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/sessions"),
            &admin,
            Some(json!({ "name": "Gottesdienst" })),
        )
        .await;
    let _: Vec<SessionPermission> = server.ok("PUT", &defaults, &admin, Some(json!([]))).await;
    let base = format!("/tenants/{tenant}/sessions/{}", session.uuid);
    let of_berta: SessionInfo = server.ok("GET", &base, &berta, None).await;
    assert_eq!(of_berta.access, SessionAccess::Team);
    assert_eq!(of_berta.role, Role::Read);
    assert!(of_berta.watch_link.is_none() && of_berta.control_link.is_none());

    // The address for members says what each of them may do, and nothing to
    // anybody else.
    let address = of_berta.member_link.unwrap();
    let token = address.rsplit('/').next().unwrap().to_string();
    let link = format!("/links/{token}");
    assert_eq!(
        server.status("GET", &link, &As::Nobody, None).await,
        StatusCode::UNAUTHORIZED
    );
    let permissions = format!("{base}/permissions");
    let _: Vec<SessionPermission> = server
        .ok(
            "PUT",
            &permissions,
            &admin,
            Some(json!([to_berta("control")])),
        )
        .await;
    let found: SessionLink = server.ok("GET", &link, &berta, None).await;
    assert_eq!(found.access, SessionAccess::Control);
    assert_eq!(
        server.status("GET", &link, &carl, None).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        server.status("GET", &permissions, &berta, None).await,
        StatusCode::FORBIDDEN
    );

    // Neither somebody named twice nor somebody from elsewhere is taken, and
    // what was there stays.
    let stranger =
        json!({ "grantee": { "type": "group", "uuid": Uuid::now_v7() }, "access": "watch" });
    for wrong in [
        json!([everyone("watch"), everyone("control")]),
        json!([everyone("watch"), stranger]),
    ] {
        assert_eq!(
            server
                .status("PUT", &permissions, &admin, Some(wrong))
                .await,
            StatusCode::BAD_REQUEST
        );
    }
    let left: Vec<SessionPermission> = server.ok("GET", &permissions, &admin, None).await;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].grantee_name, "Berta");

    // Pictures follow the same rule.
    let media = format!(
        "{API_PREFIX}/sessions/{}/media?path=a.png&link={token}",
        session.uuid
    );
    for (who, status) in [
        (&carl, StatusCode::NOT_FOUND),
        (&berta, StatusCode::NO_CONTENT),
    ] {
        let request = server
            .request("PUT", &media, who)
            .body(Body::from("a"))
            .unwrap();
        assert_eq!(server.send(request).await.0, status);
    }

    // Whoever leaves takes nothing with them.
    assert_eq!(
        server
            .status(
                "DELETE",
                &format!("/tenants/{tenant}/members/{berta_id}"),
                &admin,
                None
            )
            .await,
        StatusCode::NO_CONTENT
    );
    let left: Vec<SessionPermission> = server.ok("GET", &permissions, &admin, None).await;
    assert!(left.is_empty());
}

/// Whoever opens a running order sees that its presentation has begun, also
/// where they may not join it.
#[tokio::test]
async fn a_running_order_knows_its_presentation() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let berta = server.register("berta@example.org", "Berta").await;
    let berta_id = server.ok::<Me>("GET", "/me", &berta, None).await.user.uuid;
    let selections = format!("/tenants/{tenant}/selections");
    let selection: SelectionDetail = server
        .ok(
            "POST",
            &selections,
            &admin,
            Some(json!({ "name": "Sonntag", "manifest": { "format": "cantara.selection", "items": [] } })),
        )
        .await;
    let selection = selection.summary.uuid;
    let sessions = format!("/tenants/{tenant}/sessions");

    // Nobody assigns a presentation to a running order they cannot see.
    assert_eq!(
        server
            .status(
                "POST",
                &sessions,
                &berta,
                Some(json!({ "name": "", "selection": selection }))
            )
            .await,
        StatusCode::NOT_FOUND
    );
    let _: GrantInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/grants/selection/{selection}"),
            &admin,
            Some(json!({ "grantee": { "type": "user", "uuid": berta_id }, "role": "read" })),
        )
        .await;

    let session: SessionInfo = server
        .ok(
            "POST",
            &sessions,
            &admin,
            Some(json!({ "name": "Gottesdienst" })),
        )
        .await;
    let base = format!("{sessions}/{}", session.uuid);
    let assigned: SessionInfo = server
        .ok(
            "PATCH",
            &base,
            &admin,
            Some(json!({ "selection": selection })),
        )
        .await;
    assert_eq!(assigned.selection, Some(selection));

    let running = async |who: &As| -> Vec<RunningSession> {
        let listed: Vec<SelectionSummary> = server.ok("GET", &selections, who, None).await;
        let opened: SelectionDetail = server
            .ok("GET", &format!("{selections}/{selection}"), who, None)
            .await;
        assert_eq!(listed[0].running, opened.summary.running);
        opened.summary.running
    };
    // Opened, but nothing is shown yet.
    assert!(running(&berta).await.is_empty());

    let live = server
        .state
        .live
        .get(&server.state.db, session.uuid)
        .await
        .unwrap();
    live.replace(&server.state.db, json!({ "position": 0 }))
        .await
        .unwrap();
    let seen = running(&berta).await;
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].name, "Gottesdienst");
    assert_eq!((seen[0].access, &seen[0].member_link), (None, &None));

    let _: Vec<SessionPermission> = server
        .ok(
            "PUT",
            &format!("{base}/permissions"),
            &admin,
            Some(json!([{ "grantee": { "type": "everyone" }, "access": "team" }])),
        )
        .await;
    let seen = running(&berta).await;
    assert_eq!(seen[0].access, Some(SessionAccess::Team));
    assert!(seen[0].member_link.is_some());
    assert_eq!(
        running(&admin).await[0].access,
        Some(SessionAccess::Control)
    );

    // With the running order gone the presentation goes on by itself.
    assert_eq!(
        server
            .status("DELETE", &format!("{selections}/{selection}"), &admin, None)
            .await,
        StatusCode::NO_CONTENT
    );
    let left: SessionInfo = server.ok("GET", &base, &admin, None).await;
    assert_eq!(left.selection, None);
}

/// What somebody uploaded is served from the address people are logged in at,
/// so a page among it must not run there.
#[tokio::test]
async fn an_uploaded_page_does_not_run_on_the_servers_address() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let session: SessionInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/sessions"),
            &admin,
            Some(json!({ "name": "Seite" })),
        )
        .await;
    for (name, shown) in [
        ("a.html", false),
        ("a.svg", false),
        ("a.png", true),
        ("a.pdf", true),
    ] {
        let media = format!("{API_PREFIX}/sessions/{}/media?path={name}", session.uuid);
        let request = server
            .request("PUT", &media, &admin)
            .body(Body::from("content"))
            .unwrap();
        assert_eq!(server.send(request).await.0, StatusCode::NO_CONTENT);
        let request = server
            .request("GET", &media, &admin)
            .body(Body::empty())
            .unwrap();
        let (status, _, headers) = server.send(request).await;
        assert_eq!(status, StatusCode::OK);
        let text = |name| {
            headers
                .get(name)
                .and_then(|value: &header::HeaderValue| value.to_str().ok())
                .unwrap_or_default()
        };
        assert_eq!(text(header::X_CONTENT_TYPE_OPTIONS), "nosniff", "{name}");
        assert_eq!(
            text(header::CONTENT_DISPOSITION).starts_with("inline"),
            shown,
            "{name}"
        );
        assert_eq!(
            text(header::CONTENT_SECURITY_POLICY).contains("sandbox"),
            !shown,
            "{name}"
        );
    }
}

/// What anybody can send is small; only an upload may be large.
#[tokio::test]
async fn only_an_upload_may_be_large() {
    let Some(server) = server().await else { return };
    let long = "x".repeat(100 * 1024);
    for (path, body) in [
        ("/auth/login", json!({ "email": long, "password": "x" })),
        (
            "/auth/register",
            json!({ "email": "a@example.org", "password": long, "display_name": "x" }),
        ),
    ] {
        assert_eq!(
            server.status("POST", path, &As::Nobody, Some(body)).await,
            StatusCode::PAYLOAD_TOO_LARGE,
            "{path}"
        );
    }
    let request = Request::post("/login")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!("email={long}&password=x")))
        .unwrap();
    assert_eq!(server.send(request).await.0, StatusCode::PAYLOAD_TOO_LARGE);

    let (admin, tenant) = admin_and_tenant(&server).await;
    let library: LibraryInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/libraries"),
            &admin,
            Some(json!({ "name": "Bilder" })),
        )
        .await;
    let (status, answer) = server
        .upload(
            &format!("/tenants/{tenant}/libraries/{}/items", library.uuid),
            &admin,
            "gross.png",
            &vec![7u8; cantara_server::BODY_LIMIT + 1024],
            &[],
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

/// A password is changed because somebody else may know it.
#[tokio::test]
async fn a_new_password_ends_every_other_login() {
    let Some(server) = server().await else { return };
    let here = server.register("singer@example.org", "Sänger").await;
    let there = server.login("singer@example.org", "a long password").await;
    let change =
        |current: &str, new: &str| Some(json!({ "current_password": current, "password": new }));

    assert_eq!(
        server
            .status(
                "PATCH",
                "/me",
                &here,
                change("a long password", "another password")
            )
            .await,
        StatusCode::OK
    );
    assert_eq!(
        server.status("GET", "/me", &here, None).await,
        StatusCode::OK
    );
    assert_eq!(
        server.status("GET", "/me", &there, None).await,
        StatusCode::UNAUTHORIZED
    );

    // And the old one cannot be found out here by trying.
    for _ in 0..10 {
        assert_eq!(
            server
                .status("PATCH", "/me", &here, change("a guess", "another password"))
                .await,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        server
            .status(
                "PATCH",
                "/me",
                &here,
                change("another password", "a third password")
            )
            .await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

/// New links put out whoever came in by the old ones, and nobody else.
#[tokio::test]
async fn new_links_put_out_whoever_came_by_the_old_ones() {
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let session: SessionInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/sessions"),
            &admin,
            Some(json!({ "name": "Gottesdienst" })),
        )
        .await;
    let link = session.watch_link.unwrap();
    let token = link.rsplit('/').next().unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = server.app.clone();
    tokio::spawn(async move { axum::serve(listener, app).await });
    let url = format!(
        "ws://{address}{API_PREFIX}/sessions/{}/socket",
        session.uuid
    );
    let (mut watcher, _) = tokio_tungstenite::connect_async(format!("{url}?link={token}"))
        .await
        .unwrap();
    let As::Cookie(cookie) = &admin else {
        unreachable!()
    };
    let mut request = url.into_client_request().unwrap();
    request.headers_mut().insert(
        header::COOKIE,
        format!("{SESSION_COOKIE}={cookie}").parse().unwrap(),
    );
    let (mut presenter, _) = tokio_tungstenite::connect_async(request).await.unwrap();

    let _: SessionInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/sessions/{}/links", session.uuid),
            &admin,
            None,
        )
        .await;

    let ended = async {
        while let Some(Ok(message)) = watcher.next().await {
            if let Message::Text(text) = message
                && matches!(
                    serde_json::from_str(text.as_str()).unwrap(),
                    SessionServerMessage::Ended
                )
            {
                return true;
            }
        }
        false
    };
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(5), ended)
            .await
            .expect("told in time")
    );

    let resync = serde_json::to_string(&SessionClientMessage::Resync).unwrap();
    presenter.send(Message::Text(resync.into())).await.unwrap();
    let mut snapshots = 0;
    while snapshots < 2 {
        let message = tokio::time::timeout(std::time::Duration::from_secs(5), presenter.next())
            .await
            .expect("an answer in time")
            .expect("still connected")
            .unwrap();
        if let Message::Text(text) = message {
            match serde_json::from_str(text.as_str()).unwrap() {
                SessionServerMessage::Snapshot { .. } => snapshots += 1,
                SessionServerMessage::Ended => panic!("the presenter was put out"),
                _ => {}
            }
        }
    }
}

/// An archive that unpacks to a multiple of itself fills no disk.
#[tokio::test]
async fn an_archive_that_grows_without_measure_is_refused() {
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let library: LibraryInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/libraries"),
            &admin,
            Some(json!({ "name": "Lieder" })),
        )
        .await;
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    // Each of them within the limit for one file.
    let nothing = vec![0u8; 20 * 1024 * 1024];
    for index in 0..5 {
        archive
            .start_file(format!("{index}.png"), SimpleFileOptions::default())
            .unwrap();
        archive.write_all(&nothing).unwrap();
    }
    let bytes = archive.finish().unwrap().into_inner();
    let (status, answer) = server
        .upload(
            &format!("/tenants/{tenant}/libraries/{}/import", library.uuid),
            &admin,
            "bomb.zip",
            &bytes,
            &[],
        )
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{answer}");
}

/// One attempt to log in, as if from `address`.
fn attempt(email: &str, password: &str, address: &str) -> Request<Body> {
    Request::post(format!("{API_PREFIX}/auth/login"))
        .header(header::CONTENT_TYPE, "application/json")
        .extension(axum::extract::ConnectInfo(std::net::SocketAddr::new(
            address.parse().unwrap(),
            40000,
        )))
        .body(Body::from(
            json!({ "email": email, "password": password }).to_string(),
        ))
        .unwrap()
}

/// How many of `count` attempts sent at the same time were checked at all, and
/// not turned away.
async fn checked_at_once(
    server: &TestServer,
    count: usize,
    request: impl Fn(usize) -> Request<Body>,
) -> usize {
    let mut sent = tokio::task::JoinSet::new();
    for number in 0..count {
        let app = server.app.clone();
        let request = request(number);
        sent.spawn(async move { app.oneshot(request).await.unwrap().status() });
    }
    sent.join_all()
        .await
        .into_iter()
        .filter(|status| *status != StatusCode::TOO_MANY_REQUESTS)
        .count()
}

#[tokio::test(flavor = "multi_thread")]
async fn sending_many_passwords_at_once_does_not_get_more_of_them_checked() {
    let Some(server) = server().await else { return };
    let checked = checked_at_once(&server, 50, |number| {
        attempt("admin@example.org", &format!("wrong {number}"), "1.1.1.1")
    })
    .await;
    assert_eq!(checked, 10);

    // The right one is turned away as well, or it would be told apart.
    let (status, ..) = server
        .send(attempt("admin@example.org", "admin-password", "1.1.1.1"))
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test(flavor = "multi_thread")]
async fn trying_out_the_current_password_is_braked_just_as_much() {
    let Some(server) = server().await else { return };
    let user = server.register("otto@example.org", "Otto").await;
    let checked = checked_at_once(&server, 30, |number| {
        server
            .request("PATCH", &format!("{API_PREFIX}/me"), &user)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "password": "another long one", "current_password": format!("wrong {number}") })
                    .to_string(),
            ))
            .unwrap()
    })
    .await;
    assert_eq!(checked, 10);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_address_cannot_try_every_account() {
    let Some(server) = server().await else { return };
    let stranger = |number: usize| format!("person{number}@example.org");
    let checked = checked_at_once(&server, 120, |number| {
        attempt(&stranger(number), "a guess", "1.1.1.1")
    })
    .await;
    assert_eq!(checked, 100);

    let (status, ..) = server
        .send(attempt("admin@example.org", "admin-password", "1.1.1.1"))
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    // Everybody else gets in, and so does whoever is behind a proxy the server
    // was not told about.
    for address in ["1.0.0.1", "172.18.0.1"] {
        let (status, ..) = server
            .send(attempt("admin@example.org", "admin-password", address))
            .await;
        assert_eq!(status, StatusCode::OK, "{address}");
    }
}

/// How long an answer takes must not say whether there is an account.
#[tokio::test]
async fn an_unknown_address_takes_as_long_as_a_wrong_password() {
    let Some(server) = server().await else { return };
    let mut fastest = [std::time::Duration::MAX; 2];
    for _ in 0..4 {
        for (fastest, email) in fastest
            .iter_mut()
            .zip(["admin@example.org", "nobody@example.org"])
        {
            let start = std::time::Instant::now();
            let (status, ..) = server.send(attempt(email, "wrong", "1.1.1.1")).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            *fastest = start.elapsed().min(*fastest);
        }
    }
    let [known, unknown] = fastest;
    // Far apart from the thousandfold it is without the work being done, and
    // wide enough for a busy machine.
    assert!(
        unknown * 3 > known && known * 3 > unknown,
        "{known:?} with an account, {unknown:?} without"
    );
}

#[tokio::test]
async fn a_program_that_is_not_used_is_logged_out_in_time() {
    let Some(server) = server().await else { return };
    let (admin, _) = admin_and_tenant(&server).await;
    let me: Me = server.ok("GET", "/me", &admin, None).await;
    let token = cantara_server::auth::create_token(&server.state, me.user.uuid, "api", "Laptop")
        .await
        .unwrap();
    let program = As::Bearer(token);
    let days_left = || async {
        let tokens: Vec<ApiTokenInfo> = server.ok("GET", "/me/tokens", &admin, None).await;
        let left = tokens[0].expires_at.expect("an end") - chrono::Utc::now();
        left.num_hours() as f64 / 24.0
    };
    let set_end = |days: i32| {
        sqlx::query(
            "UPDATE auth_tokens SET last_used_at = NULL, expires_at = now() + make_interval(days => $1)
              WHERE kind = 'api'",
        )
        .bind(days)
        .execute(&server.state.db)
    };
    assert!(days_left().await > 179.0);

    // Used shortly before its end, it has its whole time again.
    set_end(1).await.unwrap();
    assert_eq!(
        server.status("GET", "/me", &program, None).await,
        StatusCode::OK
    );
    assert!(days_left().await > 179.0);

    set_end(-1).await.unwrap();
    assert_eq!(
        server.status("GET", "/me", &program, None).await,
        StatusCode::UNAUTHORIZED
    );
}

/// Nothing from elsewhere may run on a page people are logged in at, and none
/// of the server's own can be put into somebody else's frame.
#[tokio::test]
async fn every_page_says_what_it_may_load() {
    let Some(server) = server().await else { return };
    let (admin, _) = admin_and_tenant(&server).await;
    let web = tempfile::tempdir().unwrap();
    std::fs::write(web.path().join("index.html"), "<html></html>").unwrap();
    let mut config = server.state.config.clone();
    config.web_dir = Some(web.path().to_path_buf());
    let (db, blobs) = (server.state.db.clone(), server.state.blobs.clone());
    let app = cantara_server::app(cantara_server::state::AppState::new(config, db, blobs));
    let get = async |path: &str, who: &As| {
        let request = server.request("GET", path, who).body(Body::empty());
        let response = app.clone().oneshot(request.unwrap()).await.unwrap();
        let policy = response
            .headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .unwrap_or_else(|| panic!("{path} has no policy"))
            .to_str()
            .unwrap()
            .to_string();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (policy, String::from_utf8_lossy(&body).into_owned())
    };

    let authorize = format!(
        "/authorize?client_id={DESKTOP_CLIENT_ID}&redirect_uri=http%3A%2F%2F127.0.0.1%3A5000%2F&code_challenge={}",
        "a".repeat(43)
    );
    for (path, who) in [
        ("/login", &As::Nobody),
        ("/register", &As::Nobody),
        ("/invite/unknown", &As::Nobody),
        ("/device", &admin),
        (&authorize, &admin),
        ("/api/v1/docs", &As::Nobody),
    ] {
        let (policy, page) = get(path, who).await;
        assert!(policy.contains("default-src 'none'"), "{path}: {policy}");
        assert!(
            policy.contains("frame-ancestors 'none'"),
            "{path}: {policy}"
        );
        assert!(!page.contains("<script"), "{path}");
        // Only here does the form lead on to the program that asked.
        assert_eq!(
            policy.contains("http:"),
            path == authorize,
            "{path}: {policy}"
        );
    }

    let (policy, _) = get("/settings", &As::Nobody).await;
    assert!(policy.contains("script-src 'self'"), "{policy}");
    assert!(policy.contains("frame-ancestors 'self'"), "{policy}");
    // A shared presentation may be shown in a congregation's own page.
    let (policy, _) = get("/s/a-link", &As::Nobody).await;
    assert!(policy.contains("script-src 'self'"), "{policy}");
    assert!(!policy.contains("frame-ancestors"), "{policy}");
}

/// The same server with other limits.
fn with_limits(
    server: &TestServer,
    change: impl FnOnce(&mut Config),
) -> (Router, cantara_server::state::AppState) {
    let mut config = server.state.config.clone();
    change(&mut config);
    let (db, blobs) = (server.state.db.clone(), server.state.blobs.clone());
    let state = cantara_server::state::AppState::new(config, db, blobs);
    (cantara_server::app(state.clone()), state)
}

#[tokio::test]
async fn only_so_much_is_taken_for_one_presentation() {
    let Some(mut server) = server().await else {
        return;
    };
    let (admin, tenant) = admin_and_tenant(&server).await;
    (server.app, server.state) =
        with_limits(&server, |config| config.max_shared_bytes = 1024 * 1024);
    let session: SessionInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/sessions"),
            &admin,
            Some(json!({ "name": "Voll" })),
        )
        .await;
    let put = async |name: &str, content: Vec<u8>| {
        let path = format!("{API_PREFIX}/sessions/{}/media?path={name}", session.uuid);
        let request = server
            .request("PUT", &path, &admin)
            .body(Body::from(content));
        let (status, body, _) = server.send(request.unwrap()).await;
        let code = serde_json::from_slice::<ApiError>(&body).map(|error| error.code);
        (status, code.unwrap_or_default())
    };
    let half = |byte: u8| vec![byte; 512 * 1024];
    let done = (StatusCode::NO_CONTENT, String::new());
    let full = (
        StatusCode::INSUFFICIENT_STORAGE,
        "quota_exceeded".to_string(),
    );

    assert_eq!(put("a.png", half(1)).await, done);
    // The same again takes nothing.
    assert_eq!(put("a.png", half(1)).await, done);
    assert_eq!(put("b.png", vec![2; 1024 * 1024]).await, full);
    // Replacing does: what was there is still on the disk.
    assert_eq!(put("a.png", half(3)).await, done);
    assert_eq!(put("c.png", vec![4]).await, full);

    // Files with nothing in them come to an end as well.
    sqlx::query("UPDATE sessions SET media_bytes = 0")
        .execute(&server.state.db)
        .await
        .unwrap();
    let mut taken = 0;
    while put(&format!("{taken}.png"), Vec::new()).await == done {
        taken += 1;
    }
    assert_eq!(taken, 16);
}

#[tokio::test]
async fn an_organisation_keeps_no_more_than_it_may() {
    let Some(mut server) = server().await else {
        return;
    };
    let (admin, tenant) = admin_and_tenant(&server).await;
    (server.app, server.state) =
        with_limits(&server, |config| config.max_tenant_bytes = Some(1000));
    let library: LibraryInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/libraries"),
            &admin,
            Some(json!({ "name": "Bilder" })),
        )
        .await;
    let items = format!("/tenants/{tenant}/libraries/{}/items", library.uuid);
    let store = async |name: &str, content: &[u8]| {
        server
            .upload(&items, &admin, name, content, &[("relative_path", name)])
            .await
            .0
    };
    assert_eq!(store("a.png", &[1; 600]).await, StatusCode::OK);
    assert_eq!(
        store("b.png", &[2; 600]).await,
        StatusCode::INSUFFICIENT_STORAGE
    );
    // Content that is there already takes no room, and less of it fits.
    assert_eq!(store("again.png", &[1; 600]).await, StatusCode::OK);
    assert_eq!(store("c.png", &[3; 400]).await, StatusCode::OK);

    // What is shown in a presentation is the organisation's as well.
    let session: SessionInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/sessions"),
            &admin,
            Some(json!({ "name": "Voll" })),
        )
        .await;
    let path = format!("{API_PREFIX}/sessions/{}/media?path=d.png", session.uuid);
    let request = server.request("PUT", &path, &admin).body(Body::from("x"));
    assert_eq!(
        server.send(request.unwrap()).await.0,
        StatusCode::INSUFFICIENT_STORAGE
    );
}

/// Whoever may control a presentation could otherwise have the server hold
/// whatever they send in memory, many times over.
#[tokio::test]
async fn a_presentation_is_told_in_messages_of_bounded_size() {
    use tokio_tungstenite::tungstenite::Message;

    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let session: SessionInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/sessions"),
            &admin,
            Some(json!({ "name": "Gross", "anonymous_control": true })),
        )
        .await;
    let link = session.control_link.unwrap();
    let link = link.rsplit('/').next().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = server.app.clone();
    tokio::spawn(async move { axum::serve(listener, app).await });
    let (mut socket, _) = tokio_tungstenite::connect_async(format!(
        "ws://{address}{API_PREFIX}/sessions/{}/socket?link={link}",
        session.uuid
    ))
    .await
    .unwrap();
    let send = |message: SessionClientMessage| {
        Message::Text(serde_json::to_string(&message).unwrap().into())
    };
    let changes = |field: &str, length: usize| {
        let mut changes = serde_json::Map::new();
        changes.insert(field.to_string(), Value::String("x".repeat(length)));
        changes
    };

    // One answer for every change, however large: the program counts them.
    let replace = SessionClientMessage::Replace {
        state: json!({ "slide": 0 }),
    };
    socket.send(send(replace)).await.unwrap();
    for (field, length) in [("small", 10), ("large", 1024 * 1024), ("last", 10)] {
        let patch = SessionClientMessage::Patch {
            changes: changes(field, length),
        };
        socket.send(send(patch)).await.unwrap();
    }
    let mut state = Value::Null;
    let mut answers = 0;
    // The greeting, and the four changes.
    while answers < 5 {
        let message = tokio::time::timeout(std::time::Duration::from_secs(10), socket.next())
            .await
            .expect("an answer for each")
            .unwrap()
            .unwrap();
        let Message::Text(message) = message else {
            continue;
        };
        match serde_json::from_str(message.as_str()).unwrap() {
            SessionServerMessage::Snapshot { state: whole, .. } => {
                state = whole.unwrap_or_default();
                answers += 1;
            }
            SessionServerMessage::Patch { changes, .. } => {
                apply_patch(&mut state, &changes);
                answers += 1;
            }
            _ => {}
        }
    }
    assert_eq!(state["small"], "x".repeat(10));
    assert_eq!(state["large"].as_str().unwrap().len(), 1024 * 1024);
    assert_eq!(state["last"], "x".repeat(10));

    // Too much, and the connection is over.
    let patch = SessionClientMessage::Patch {
        changes: changes("huge", 17 * 1024 * 1024),
    };
    let _ = socket.send(send(patch)).await;
    let ended = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while let Some(Ok(message)) = socket.next().await {
            if matches!(message, Message::Close(_)) {
                break;
            }
        }
    });
    ended.await.expect("the connection ends");
    let (revision, _) = server
        .state
        .live
        .get(&server.state.db, session.uuid)
        .await
        .unwrap()
        .snapshot()
        .await;
    assert_eq!(revision, 4, "it was not taken");
}

// ── Found in the security audit ──────────────────────────────────────────────

impl TestServer {
    async fn form(
        &self,
        path: &str,
        who: &As,
        origin: Option<&str>,
        fields: &[(&str, &str)],
    ) -> (StatusCode, String, axum::http::HeaderMap) {
        let mut request = self
            .request("POST", path, who)
            .header(header::HOST, "localhost:8080")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        let body = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(fields)
            .finish();
        let (status, body, headers) = self.send(request.body(Body::from(body)).unwrap()).await;
        (status, String::from_utf8_lossy(&body).into_owned(), headers)
    }

    /// The link in the newest message sent to `to`, once there are `count` of
    /// them: they are sent after the answer has gone.
    async fn mailed(&self, to: &str, count: usize) -> String {
        for _ in 0..200 {
            let mut mails: Vec<_> = std::fs::read_dir(self.mail.path())
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect();
            mails.sort();
            let mails: Vec<String> = mails
                .iter()
                .map(|path| {
                    std::fs::read_to_string(path)
                        .unwrap()
                        // Quoted-printable.
                        .replace("=\r\n", "")
                        .replace("=3D", "=")
                })
                .filter(|mail| mail.contains(&format!("To: {to}")))
                .collect();
            if mails.len() >= count {
                let mail = mails.last().unwrap();
                let start = mail.find("http://localhost:8080/").expect("a link");
                return mail[start + "http://localhost:8080".len()..]
                    .split_whitespace()
                    .next()
                    .unwrap()
                    .to_string();
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("no message for {to}");
    }
}

async fn user_uuid(server: &TestServer, who: &As) -> Uuid {
    server.ok::<Me>("GET", "/me", who, None).await.user.uuid
}

#[tokio::test]
async fn whoever_is_removed_does_not_come_back_by_an_invitation_of_theirs() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let groups: Vec<GroupInfo> = server
        .ok("GET", &format!("/tenants/{tenant}/groups"), &admin, None)
        .await;
    let admins = groups.iter().find(|group| group.system).unwrap().uuid;

    for (number, removed) in [true, false].into_iter().enumerate() {
        let name = format!("bob{number}");
        let bob = server.register(&format!("{name}@example.org"), &name).await;
        let bob_uuid = user_uuid(&server, &bob).await;
        let member = format!("/tenants/{tenant}/members/{bob_uuid}");
        let make_admin = Some(json!({ "is_admin": true }));
        server
            .ok::<Value>("PATCH", &member, &admin, make_admin)
            .await;
        let invitation: InvitationInfo = server
            .ok(
                "POST",
                &format!("/tenants/{tenant}/invitations"),
                &bob,
                Some(json!({ "email": "eve@example.org", "group": admins, "role": "manager" })),
            )
            .await;
        let presented: SessionInfo = server
            .ok(
                "POST",
                &format!("/tenants/{tenant}/sessions"),
                &bob,
                Some(json!({ "name": "Bobs", "anonymous_control": true })),
            )
            .await;

        let (method, body) = if removed {
            ("DELETE", None)
        } else {
            ("PATCH", Some(json!({ "is_admin": false })))
        };
        server.ok::<Value>(method, &member, &admin, body).await;

        let link = invitation.link.unwrap();
        let token = link.rsplit('/').next().unwrap();
        assert_eq!(
            server
                .status("GET", &format!("/invitations/{token}"), &As::Nobody, None)
                .await,
            StatusCode::NOT_FOUND,
            "removed: {removed}"
        );
        let control = presented.control_link.unwrap();
        let control = control.rsplit('/').next().unwrap();
        assert_eq!(
            server
                .status("GET", &format!("/links/{control}"), &As::Nobody, None)
                .await,
            if removed {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::OK
            }
        );
    }
}

#[tokio::test]
async fn a_control_link_without_anonymous_control_takes_a_member() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let session: SessionInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/sessions"),
            &admin,
            Some(json!({ "name": "Gottesdienst" })),
        )
        .await;
    let link = session.control_link.unwrap();
    let link = link.rsplit('/').next().unwrap().to_string();
    let member = server.register("mia@example.org", "Mia").await;
    let gone = server.register("gone@example.org", "Gone").await;
    let gone_uuid = user_uuid(&server, &gone).await;
    server
        .ok::<Value>(
            "DELETE",
            &format!("/tenants/{tenant}/members/{gone_uuid}"),
            &admin,
            None,
        )
        .await;

    for (who, expected) in [
        (&member, StatusCode::NO_CONTENT),
        (&gone, StatusCode::FORBIDDEN),
        (&As::Nobody, StatusCode::UNAUTHORIZED),
    ] {
        let request = server
            .request(
                "PUT",
                &format!(
                    "{API_PREFIX}/sessions/{}/media?path=a.png&link={link}",
                    session.uuid
                ),
                who,
            )
            .body(Body::from("a picture"))
            .unwrap();
        assert_eq!(server.send(request).await.0, expected);
        // The page of the link says so before it connects; whoever is not
        // logged in is told to.
        let page = match expected {
            StatusCode::FORBIDDEN => StatusCode::FORBIDDEN,
            _ => StatusCode::OK,
        };
        assert_eq!(
            server
                .status("GET", &format!("/links/{link}"), who, None)
                .await,
            page
        );
    }
}

#[tokio::test]
async fn a_form_from_another_site_logs_nobody_in() {
    let Some(server) = server().await else { return };
    let fields = [
        ("email", "admin@example.org"),
        ("password", "admin-password"),
        ("next", "/\t/evil.example"),
    ];
    for origin in ["https://evil.example", "null"] {
        let (status, _, headers) = server
            .form("/login", &As::Nobody, Some(origin), &fields)
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(!headers.contains_key(header::SET_COOKIE));
        let (status, ..) = server
            .form(
                "/register",
                &As::Nobody,
                Some(origin),
                &[
                    ("email", "x@example.org"),
                    ("password", "a long password"),
                    ("display_name", "X"),
                ],
            )
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    for origin in [None, Some("http://localhost:8080")] {
        let (status, _, headers) = server.form("/login", &As::Nobody, origin, &fields).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert!(headers.contains_key(header::SET_COOKIE));
        assert_eq!(headers[header::LOCATION], "/");
    }
}

/// Asks for a device code and approves it as `user`.
async fn approved_device(server: &TestServer, user: &As) -> String {
    let device: DeviceAuthorization = server
        .ok(
            "POST",
            "/auth/device",
            &As::Nobody,
            Some(json!({ "client_id": DESKTOP_CLIENT_ID })),
        )
        .await;
    let (status, page, _) = server
        .form(
            "/device",
            user,
            None,
            &[("user_code", &device.user_code), ("decision", "allow")],
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("Verbunden"), "{page}");
    device.device_code
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_code_is_one_token_and_none_after_a_new_password() {
    let Some(server) = server().await else { return };
    let user = server.register("dan@example.org", "Dan").await;
    let exchange = |code: &str| {
        Request::post(format!("{API_PREFIX}/auth/device/token"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({ "device_code": code }).to_string()))
            .unwrap()
    };

    let code = approved_device(&server, &user).await;
    let mut sent = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let app = server.app.clone();
        let request = exchange(&code);
        sent.spawn(async move { app.oneshot(request).await.unwrap().status() });
    }
    let let_in = sent
        .join_all()
        .await
        .into_iter()
        .filter(|status| *status == StatusCode::OK)
        .count();
    assert_eq!(let_in, 1);

    let code = approved_device(&server, &user).await;
    server
        .ok::<Value>(
            "PATCH",
            "/me",
            &user,
            Some(json!({ "password": "another long one", "current_password": "a long password" })),
        )
        .await;
    assert_eq!(
        server.send(exchange(&code)).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn an_organisation_says_how_large_its_files_may_be() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let path = format!("/tenants/{tenant}/upload-limits");
    let limits: Vec<UploadLimit> = server.ok("GET", &path, &admin, None).await;
    let of = |limits: &[UploadLimit], kind| *limits.iter().find(|l| l.kind == kind).unwrap();
    assert_eq!(limits.len(), ItemKind::KNOWN.len());
    assert_eq!(of(&limits, ItemKind::Song).default_bytes, 5 * 1024 * 1024);
    assert_eq!(of(&limits, ItemKind::Song).bytes, None);

    // Nobody but an administrator, and nothing beyond what the server takes.
    let member = server.register("mia@example.org", "Mia").await;
    let small = json!([{ "kind": "video", "bytes": 1000 }, { "kind": "image", "bytes": 2000 }]);
    assert_eq!(
        server
            .status("PUT", &path, &member, Some(small.clone()))
            .await,
        StatusCode::FORBIDDEN
    );
    for wrong in [
        json!([{ "kind": "song", "bytes": 33 * 1024 * 1024 }]),
        json!([{ "kind": "song", "bytes": 0 }]),
        json!([{ "kind": "video", "bytes": of(&limits, ItemKind::Video).most_bytes + 1 }]),
        json!([{ "kind": "nonsense", "bytes": 5 }]),
    ] {
        assert_eq!(
            server
                .status("PUT", &path, &admin, Some(wrong.clone()))
                .await,
            StatusCode::BAD_REQUEST,
            "{wrong}"
        );
    }

    let library: LibraryInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/libraries"),
            &admin,
            Some(json!({ "name": "Medien" })),
        )
        .await;
    let base = format!("/tenants/{tenant}/libraries/{}", library.uuid);
    let items = format!("{base}/items");
    let (status, clip) = server
        .upload(&items, &admin, "clip.mp4", &[7; 1500], &[])
        .await;
    assert_eq!(status, StatusCode::OK);
    let clip: StoredItem = serde_json::from_value(clip).unwrap();

    let saved: Vec<UploadLimit> = server.ok("PUT", &path, &admin, Some(small)).await;
    assert_eq!(of(&saved, ItemKind::Video).bytes, Some(1000));
    let (status, refused) = server
        .upload(&items, &admin, "other.mp4", &[8; 1500], &[])
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{refused}");
    assert!(
        refused["message"].as_str().unwrap().contains("1000 bytes"),
        "{refused}"
    );
    // Each kind by itself, and by the name it is stored under.
    let (status, _) = server
        .upload(&items, &admin, "p.png", &[8; 1500], &[])
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = server
        .upload(
            &items,
            &admin,
            "p.png",
            &[9; 1500],
            &[("relative_path", "hidden.mp4")],
        )
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    // Out of an archive, and in a shared presentation.
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, size) in [("big.mp4", 1500), ("small.mp4", 900)] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, &vec![1; size]).unwrap();
    }
    let archive = zip.finish().unwrap().into_inner();
    let (status, report) = server
        .upload(&format!("{base}/import"), &admin, "a.zip", &archive, &[])
        .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    let report: ImportReport = serde_json::from_value(report).unwrap();
    assert_eq!(report.created, 1);
    assert_eq!(report.skipped.len(), 1);
    assert!(report.skipped[0].starts_with("big.mp4"), "{report:?}");
    let session: SessionInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/sessions"),
            &admin,
            Some(json!({ "name": "x" })),
        )
        .await;
    for (size, expected) in [
        (1500, StatusCode::PAYLOAD_TOO_LARGE),
        (900, StatusCode::NO_CONTENT),
    ] {
        let request = server
            .request(
                "PUT",
                &format!("{API_PREFIX}/sessions/{}/media?path=/v/x.mp4", session.uuid),
                &admin,
            )
            .body(Body::from(vec![3; size]))
            .unwrap();
        assert_eq!(server.send(request).await.0, expected);
    }

    // What was there before stays, and can be brought back.
    server
        .ok::<Value>(
            "DELETE",
            &format!("{items}/{}", clip.item.lineage),
            &admin,
            None,
        )
        .await;
    let back: StoredItem = server
        .ok(
            "POST",
            &format!("{items}/{}/restore", clip.item.lineage),
            &admin,
            Some(json!({ "version": clip.item.current.uuid })),
        )
        .await;
    assert_eq!(back.item.current.sha256, clip.item.current.sha256);
    assert_eq!(back.item.current.size, 1500);

    // And back to the default.
    let saved: Vec<UploadLimit> = server
        .ok(
            "PUT",
            &path,
            &admin,
            Some(json!([{ "kind": "video", "bytes": null }])),
        )
        .await;
    assert_eq!(of(&saved, ItemKind::Video).bytes, None);
    assert_eq!(of(&saved, ItemKind::Image).bytes, Some(2000));
}

#[tokio::test]
async fn text_is_small_and_so_are_the_fields_beside_a_file() {
    let Some(server) = server().await else { return };
    let (admin, tenant) = admin_and_tenant(&server).await;
    let library: LibraryInfo = server
        .ok(
            "POST",
            &format!("/tenants/{tenant}/libraries"),
            &admin,
            Some(json!({ "name": "Lieder" })),
        )
        .await;
    let items = format!("/tenants/{tenant}/libraries/{}/items", library.uuid);
    let (status, _) = server
        .upload(
            &items,
            &admin,
            "long.song",
            &vec![b'a'; 5 * 1024 * 1024 + 1],
            &[],
        )
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    let (status, _) = server
        .upload(
            &items,
            &admin,
            "a.song",
            SONG.as_bytes(),
            &[("relative_path", &"a".repeat(5000))],
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn one_address_can_ask_for_only_so_much() {
    let Some(server) = server().await else { return };
    let ask = |path: &str, address: &str, body: Value| {
        Request::post(format!("{API_PREFIX}{path}"))
            .header(header::CONTENT_TYPE, "application/json")
            .extension(axum::extract::ConnectInfo(std::net::SocketAddr::new(
                address.parse().unwrap(),
                40000,
            )))
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let device = json!({ "client_id": DESKTOP_CLIENT_ID });
    let account = json!({ "email": "nobody", "password": "x", "display_name": "x" });
    for (path, body) in [("/auth/device", device), ("/auth/register", account)] {
        for _ in 0..30 {
            let (status, ..) = server.send(ask(path, "1.1.1.1", body.clone())).await;
            assert_ne!(status, StatusCode::TOO_MANY_REQUESTS);
        }
        let (status, ..) = server.send(ask(path, "1.1.1.1", body.clone())).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{path}");
        let (status, ..) = server.send(ask(path, "9.9.9.9", body)).await;
        assert_ne!(status, StatusCode::TOO_MANY_REQUESTS, "{path}");
    }
}

#[tokio::test]
async fn somebody_elses_guesses_do_not_keep_the_owner_out() {
    let Some(server) = server().await else { return };
    for number in 0..12 {
        server
            .send(attempt(
                "admin@example.org",
                &format!("wrong {number}"),
                "1.1.1.1",
            ))
            .await;
    }
    let (status, ..) = server
        .send(attempt("admin@example.org", "admin-password", "9.9.9.9"))
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn registering_does_not_say_who_has_an_account() {
    let Some(server) = server().await else { return };
    let ask = |email: &'static str| {
        [
            ("email", email),
            ("password", "a long password"),
            ("display_name", "Neu"),
            ("next", "/settings"),
        ]
    };
    let known = server
        .form("/register", &As::Nobody, None, &ask("admin@example.org"))
        .await;
    let new = server
        .form("/register", &As::Nobody, None, &ask("neu@example.org"))
        .await;
    assert_eq!((known.0, &known.1), (new.0, &new.1));
    assert!(!known.2.contains_key(header::SET_COOKIE));
    assert_eq!(server.mailed("admin@example.org", 1).await, "/login");

    let link = server.mailed("neu@example.org", 1).await;
    assert!(link.starts_with("/confirm/"), "{link}");
    // Looking at the link does not use it up.
    for _ in 0..2 {
        let (status, ..) = server
            .send(Request::get(&link).body(Body::empty()).unwrap())
            .await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, _, headers) = server.form(&link, &As::Nobody, None, &[]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], "/settings");
    let (status, ..) = server.form(&link, &As::Nobody, None, &[]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let user = server.login("neu@example.org", "a long password").await;
    let me: Me = server.ok("GET", "/me", &user, None).await;
    assert_eq!(me.tenants.len(), 1);
}

#[tokio::test]
async fn a_forgotten_password_is_set_anew() {
    let Some(server) = server().await else { return };
    let before = server.login("admin@example.org", "admin-password").await;
    let unknown = server
        .form(
            "/forgot",
            &As::Nobody,
            None,
            &[("email", "nobody@example.org")],
        )
        .await;
    let known = server
        .form(
            "/forgot",
            &As::Nobody,
            None,
            &[("email", "ADMIN@example.org")],
        )
        .await;
    assert_eq!((unknown.0, unknown.1), (known.0, known.1));

    let link = server.mailed("admin@example.org", 1).await;
    assert!(link.starts_with("/reset/"), "{link}");
    let (status, ..) = server
        .form(&link, &As::Nobody, None, &[("password", "short")])
        .await;
    assert_eq!(status, StatusCode::OK, "asked again, the link still good");
    let (status, _, headers) = server
        .form(&link, &As::Nobody, None, &[("password", "a brand new one")])
        .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert!(!headers.contains_key(header::SET_COOKIE));
    assert_eq!(
        server.status("GET", "/me", &before, None).await,
        StatusCode::UNAUTHORIZED
    );
    server.login("admin@example.org", "a brand new one").await;
    let (status, ..) = server
        .form(&link, &As::Nobody, None, &[("password", "and another one")])
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn whoever_runs_the_server_keeps_an_account_out() {
    let Some(server) = server().await else { return };
    let (admin, _) = admin_and_tenant(&server).await;
    let user = server.register("max@example.org", "Max").await;
    let uuid = user_uuid(&server, &user).await;
    assert_eq!(
        server.status("GET", "/accounts", &user, None).await,
        StatusCode::FORBIDDEN
    );
    let account = format!("/accounts/{uuid}");
    let disable = |disabled: bool| Some(json!({ "disabled": disabled }));
    for (method, path, body) in [
        ("PATCH", account.clone(), disable(true)),
        ("POST", format!("{account}/password-link"), None),
    ] {
        assert_eq!(
            server.status(method, &path, &user, body).await,
            StatusCode::FORBIDDEN
        );
    }
    let own = user_uuid(&server, &admin).await;
    assert_eq!(
        server
            .status("PATCH", &format!("/accounts/{own}"), &admin, disable(true))
            .await,
        StatusCode::CONFLICT
    );

    let link: PasswordLink = server
        .ok("POST", &format!("{account}/password-link"), &admin, None)
        .await;
    let link = link
        .link
        .strip_prefix("http://localhost:8080")
        .unwrap()
        .to_string();
    server
        .ok::<Value>("PATCH", &account, &admin, disable(true))
        .await;
    let accounts: Vec<AccountInfo> = server.ok("GET", "/accounts", &admin, None).await;
    assert!(
        accounts
            .iter()
            .any(|account| account.user.uuid == uuid && account.disabled)
    );
    assert_eq!(
        server.status("GET", "/me", &user, None).await,
        StatusCode::UNAUTHORIZED
    );
    let (status, ..) = server
        .form(&link, &As::Nobody, None, &[("password", "a brand new one")])
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    server
        .ok::<Value>("PATCH", &account, &admin, disable(false))
        .await;
    let user = server.login("max@example.org", "a long password").await;

    // Nor does a link outlast the password it was meant to replace.
    let link: PasswordLink = server
        .ok("POST", &format!("{account}/password-link"), &admin, None)
        .await;
    let link = link.link.strip_prefix("http://localhost:8080").unwrap();
    server
        .ok::<Value>(
            "PATCH",
            "/me",
            &user,
            Some(json!({ "password": "another long one", "current_password": "a long password" })),
        )
        .await;
    let (status, ..) = server
        .form(link, &As::Nobody, None, &[("password", "a brand new one")])
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_server_does_not_start_with_the_password_of_the_example() {
    let Some(server) = server().await else { return };
    sqlx::query("DELETE FROM users")
        .execute(&server.state.db)
        .await
        .unwrap();
    for (password, starts) in [
        ("change-me-too", false),
        ("short", false),
        ("chosen by somebody", true),
    ] {
        let mut config = server.state.config.clone();
        config.bootstrap_admin_password = Some(password.to_string());
        assert_eq!(
            cantara_server::prepare(config).await.is_ok(),
            starts,
            "{password}"
        );
    }
}

#[tokio::test]
async fn every_answer_is_hardened() {
    let Some(mut server) = server().await else {
        return;
    };
    (server.app, server.state) = with_limits(&server, |config| {
        config.public_url = "https://cantara.example.org".to_string();
    });
    let (_, _, headers) = server
        .send(Request::get("/login").body(Body::empty()).unwrap())
        .await;
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(headers[header::REFERRER_POLICY], "same-origin");
    assert_eq!(
        headers[header::STRICT_TRANSPORT_SECURITY],
        "max-age=31536000"
    );
}
