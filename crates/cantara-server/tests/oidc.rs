//! Logging in through OpenID Connect, against an identity provider that is
//! started for the purpose.
//!
//! The provider below is small but real: it answers discovery, publishes its
//! signing key, checks the PKCE verifier and the client's credentials, and
//! signs its ID tokens with RS256. The server talks to it over HTTP exactly
//! as it would to Keycloak or Entra ID — discovery, code exchange, token
//! verification are the server's own code, unchanged. Only the person typing
//! a password at the provider is skipped: the test hands the provider the
//! person who "logged in" and follows the redirect itself.
//!
//! Like `tests/api.rs`, this needs `CANTARA_TEST_DATABASE_URL`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Form, State};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use cantara_api::*;
use http_body_util::BodyExt;
use rsa::RsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::signature::{SignatureEncoding, Signer};
use rsa::traits::PublicKeyParts;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

use cantara_server::config::{Config, OidcProvider};

// ── The identity provider ────────────────────────────────────────────────────

const CLIENT_ID: &str = "cantara-server";
const CLIENT_SECRET: &str = "very-secret";

/// Somebody the provider vouches for.
#[derive(Clone)]
struct Person {
    subject: String,
    email: String,
    verified: bool,
    name: String,
}

/// What a code stands for, as the provider remembers it between sending the
/// browser back and being asked for tokens.
struct Grant {
    person: Person,
    nonce: String,
    challenge: String,
    redirect_uri: String,
}

struct Idp {
    base: String,
    /// The key tokens are signed with, and the name it goes by.
    signing: Mutex<(RsaPrivateKey, String)>,
    grants: Mutex<HashMap<String, Grant>>,
    /// Whether the key it shows is not the one it signs with.
    publishes_another_key: std::sync::atomic::AtomicBool,
}

/// One RSA key for the whole run: making one is the slow part.
fn key() -> RsaPrivateKey {
    static KEY: std::sync::OnceLock<RsaPrivateKey> = std::sync::OnceLock::new();
    KEY.get_or_init(|| RsaPrivateKey::new(&mut rand::rngs::OsRng, 2048).expect("an RSA key"))
        .clone()
}

async fn discovery(State(idp): State<Arc<Idp>>) -> Json<Value> {
    Json(json!({
        "issuer": idp.base,
        "authorization_endpoint": format!("{}/authorize", idp.base),
        "token_endpoint": format!("{}/token", idp.base),
        "jwks_uri": format!("{}/jwks", idp.base),
        "response_types_supported": ["code"],
        "subject_types_supported": ["public"],
        "id_token_signing_alg_values_supported": ["RS256"],
        "scopes_supported": ["openid", "email", "profile"],
        "token_endpoint_auth_methods_supported": ["client_secret_basic"],
    }))
}

async fn jwks(State(idp): State<Arc<Idp>>) -> Json<Value> {
    let (key, name) = idp.signing.lock().unwrap().clone();
    let other = idp
        .publishes_another_key
        .load(std::sync::atomic::Ordering::Relaxed);
    let public = if other {
        RsaPrivateKey::new(&mut rand::rngs::OsRng, 2048)
            .unwrap()
            .to_public_key()
    } else {
        key.to_public_key()
    };
    Json(json!({
        "keys": [{
            "kty": "RSA",
            "use": "sig",
            "alg": "RS256",
            "kid": name,
            "n": URL_SAFE_NO_PAD.encode(public.n().to_bytes_be()),
            "e": URL_SAFE_NO_PAD.encode(public.e().to_bytes_be()),
        }]
    }))
}

#[derive(Deserialize)]
struct TokenForm {
    grant_type: String,
    code: String,
    redirect_uri: String,
    code_verifier: String,
}

async fn token(
    State(idp): State<Arc<Idp>>,
    headers: HeaderMap,
    Form(form): Form<TokenForm>,
) -> (StatusCode, Json<Value>) {
    let refuse = |error: &str| (StatusCode::BAD_REQUEST, Json(json!({ "error": error })));

    // The client has to say who it is.
    let expected = format!(
        "Basic {}",
        STANDARD.encode(format!("{CLIENT_ID}:{CLIENT_SECRET}"))
    );
    if headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        != Some(expected.as_str())
    {
        return refuse("invalid_client");
    }
    if form.grant_type != "authorization_code" {
        return refuse("unsupported_grant_type");
    }
    let Some(grant) = idp.grants.lock().unwrap().remove(&form.code) else {
        return refuse("invalid_grant");
    };
    // The code is good only together with the verifier the challenge was
    // made from, and only for where it was sent.
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(form.code_verifier.as_bytes()));
    if challenge != grant.challenge || form.redirect_uri != grant.redirect_uri {
        return refuse("invalid_grant");
    }

    let now = chrono::Utc::now().timestamp();
    let claims = json!({
        "iss": idp.base,
        "sub": grant.person.subject,
        "aud": CLIENT_ID,
        "iat": now,
        "exp": now + 300,
        "nonce": grant.nonce,
        "email": grant.person.email,
        "email_verified": grant.person.verified,
        "name": grant.person.name,
    });
    let (key, name) = idp.signing.lock().unwrap().clone();
    let header = json!({ "alg": "RS256", "typ": "JWT", "kid": name });
    let signed = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header.to_string()),
        URL_SAFE_NO_PAD.encode(claims.to_string())
    );
    let signature = SigningKey::<Sha256>::new(key)
        .sign(signed.as_bytes())
        .to_bytes();
    let id_token = format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature));

    (
        StatusCode::OK,
        Json(json!({
            "access_token": "opaque",
            "token_type": "Bearer",
            "expires_in": 300,
            "id_token": id_token,
        })),
    )
}

async fn start_idp() -> Arc<Idp> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let idp = Arc::new(Idp {
        base: format!("http://{}", listener.local_addr().unwrap()),
        signing: Mutex::new((key(), "test".to_string())),
        grants: Mutex::new(HashMap::new()),
        publishes_another_key: false.into(),
    });
    let app = Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/jwks", get(jwks))
        .route("/token", post(token))
        .with_state(idp.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });
    idp
}

// ── The Cantara server ───────────────────────────────────────────────────────

struct TestServer {
    app: Router,
    _blobs: tempfile::TempDir,
}

/// A server whose registration is closed — so that only an invitation or an
/// organisation's own provider lets anybody new in — knowing `idp` as a
/// provider of the whole deployment.
async fn server(idp: &Idp) -> Option<TestServer> {
    server_with(idp, |_| {}).await
}

async fn server_with(idp: &Idp, change: impl FnOnce(&mut Config)) -> Option<TestServer> {
    let Ok(base) = std::env::var("CANTARA_TEST_DATABASE_URL") else {
        eprintln!("CANTARA_TEST_DATABASE_URL is not set; skipping");
        return None;
    };
    let name = format!("cantara_test_{}", Uuid::now_v7().simple());
    let admin = sqlx::PgPool::connect(&base).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&admin)
        .await
        .unwrap();
    let mut url = url::Url::parse(&base).unwrap();
    url.set_path(&name);

    let blobs = tempfile::tempdir().unwrap();
    let mut config = Config::for_tests(url.as_str(), blobs.path().to_path_buf());
    config.registration_open = false;
    config.oidc_providers = vec![OidcProvider {
        id: "zentral".to_string(),
        name: "Zentrales Login".to_string(),
        issuer: idp.base.clone(),
        client_id: CLIENT_ID.to_string(),
        client_secret: Some(CLIENT_SECRET.to_string()),
    }];
    change(&mut config);
    let state = cantara_server::prepare(config).await.unwrap();
    Some(TestServer {
        app: cantara_server::app(state),
        _blobs: blobs,
    })
}

struct Answer {
    status: StatusCode,
    /// The cookie that says a login was started here, as it is sent back.
    mark: Option<String>,
    location: Option<String>,
    cookie: Option<String>,
    body: String,
}

impl TestServer {
    async fn get(&self, path: &str, cookie: Option<&str>) -> Answer {
        let mut request = Request::get(path).header(header::ACCEPT_LANGUAGE, "en");
        if let Some(cookie) = cookie {
            request = request.header(header::COOKIE, format!("{SESSION_COOKIE}={cookie}"));
        }
        self.send(request.body(Body::empty()).unwrap()).await
    }

    async fn send(&self, request: Request<Body>) -> Answer {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let header_text = |name| {
            response
                .headers()
                .get(name)
                .and_then(|value: &header::HeaderValue| value.to_str().ok())
                .map(str::to_string)
        };
        let location = header_text(header::LOCATION);
        let cookie = header_text(header::SET_COOKIE).and_then(|cookie| {
            cookie
                .split(';')
                .next()
                .and_then(|pair| pair.split_once('='))
                .map(|(_, token)| token.to_string())
                .filter(|token| !token.is_empty())
        });
        let mark = header_text(header::SET_COOKIE)
            .filter(|cookie| cookie.starts_with("cantara_login_"))
            .and_then(|cookie| cookie.split(';').next().map(str::to_string));
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        Answer {
            status,
            mark,
            location,
            cookie,
            body: String::from_utf8_lossy(&body).into_owned(),
        }
    }

    async fn json(
        &self,
        method: &str,
        path: &str,
        cookie: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(format!("{API_PREFIX}{path}"))
            .header(header::COOKIE, format!("{SESSION_COOKIE}={cookie}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(
                body.map(|body| Body::from(body.to_string()))
                    .unwrap_or_else(Body::empty),
            )
            .unwrap();
        let answer = self.send(request).await;
        (
            answer.status,
            serde_json::from_str(&answer.body).unwrap_or(Value::Null),
        )
    }

    async fn admin(&self) -> String {
        let request = Request::post(format!("{API_PREFIX}/auth/login"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "email": "admin@example.org", "password": "admin-password" }).to_string(),
            ))
            .unwrap();
        self.send(request)
            .await
            .cookie
            .expect("the administrator logs in")
    }

    /// Starts a login at `start`, lets `person` log in at the provider, and
    /// follows the provider back to the server. `nonce` replaces the nonce
    /// the provider is meant to repeat — for the test that it is checked.
    async fn log_in(&self, idp: &Idp, start: &str, person: &Person, nonce: Option<&str>) -> Answer {
        let sent = self.get(start, None).await;
        assert_eq!(sent.status, StatusCode::SEE_OTHER, "{}", sent.body);
        let location = url::Url::parse(&sent.location.unwrap()).unwrap();
        assert_eq!(
            format!(
                "{}{}",
                location.origin().ascii_serialization(),
                location.path()
            ),
            format!("{}/authorize", idp.base)
        );
        let query: HashMap<String, String> = location.query_pairs().into_owned().collect();
        assert_eq!(query["client_id"], CLIENT_ID);
        assert_eq!(query["code_challenge_method"], "S256");
        assert!(query["scope"].contains("openid"));

        let code = Uuid::now_v7().simple().to_string();
        idp.grants.lock().unwrap().insert(
            code.clone(),
            Grant {
                person: person.clone(),
                nonce: nonce
                    .map(str::to_string)
                    .unwrap_or_else(|| query["nonce"].clone()),
                challenge: query["code_challenge"].clone(),
                redirect_uri: query["redirect_uri"].clone(),
            },
        );
        let back = url::Url::parse(&query["redirect_uri"]).unwrap();
        let request = Request::get(format!(
            "{}?code={code}&state={}",
            back.path(),
            query["state"]
        ))
        .header(header::ACCEPT_LANGUAGE, "en")
        .header(header::COOKIE, sent.mark.expect("the login is marked"))
        .body(Body::empty())
        .unwrap();
        self.send(request).await
    }

    async fn me(&self, cookie: &str) -> Me {
        let (status, me) = self.json("GET", "/me", cookie, None).await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_value(me).unwrap()
    }
}

fn person(email: &str) -> Person {
    Person {
        subject: Uuid::now_v7().to_string(),
        email: email.to_string(),
        verified: true,
        name: "Hildegard Beispiel".to_string(),
    }
}

async fn add_provider(
    server: &TestServer,
    admin: &str,
    tenant: Uuid,
    issuer: &str,
    auto_join: bool,
) {
    let (status, created) = server
        .json(
            "POST",
            &format!("/tenants/{tenant}/oidc-providers"),
            admin,
            Some(json!({
                "slug": "bistum",
                "name": "Bistums-Login",
                "issuer": issuer,
                "client_id": CLIENT_ID,
                "client_secret": CLIENT_SECRET,
                "auto_join": auto_join,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
}

// ── The tests ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn an_organisations_own_provider_lets_its_people_join() {
    let idp = start_idp().await;
    let Some(server) = server(&idp).await else {
        return;
    };
    let admin = server.admin().await;
    let tenant = server.me(&admin).await.tenants[0].tenant.uuid;
    add_provider(&server, &admin, tenant, &idp.base, true).await;

    // Somebody nobody invited, on a server whose registration is closed.
    let hildegard = person("hildegard@bistum.example");
    let answer = server
        .log_in(
            &idp,
            "/auth/oidc/t/default/bistum?next=/admin",
            &hildegard,
            None,
        )
        .await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    assert_eq!(
        answer.location.as_deref(),
        Some("/admin"),
        "back where the login started"
    );
    let cookie = answer.cookie.expect("a session");

    let me = server.me(&cookie).await;
    assert_eq!(me.user.email, "hildegard@bistum.example");
    assert_eq!(me.user.display_name, "Hildegard Beispiel");
    assert_eq!(
        me.tenants.len(),
        1,
        "a member of the organisation whose provider vouched for her"
    );
    assert_eq!(me.tenants[0].tenant.uuid, tenant);
    assert!(!me.tenants[0].is_admin);

    // The same person again is the same account.
    let again = server
        .log_in(&idp, "/auth/oidc/t/default/bistum", &hildegard, None)
        .await;
    let me_again = server.me(&again.cookie.unwrap()).await;
    assert_eq!(me_again.user.uuid, me.user.uuid);
}

#[tokio::test]
async fn without_joining_only_the_invited_get_in() {
    let idp = start_idp().await;
    let Some(server) = server(&idp).await else {
        return;
    };
    let admin = server.admin().await;
    let tenant = server.me(&admin).await.tenants[0].tenant.uuid;
    add_provider(&server, &admin, tenant, &idp.base, false).await;

    let otto = person("otto@bistum.example");
    let refused = server
        .log_in(&idp, "/auth/oidc/t/default/bistum", &otto, None)
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert!(
        refused.body.contains("no access to this server"),
        "{}",
        refused.body
    );
    assert!(refused.cookie.is_none());

    // Invited, the same login lets him in — into the organisation that
    // invited him.
    let (status, _) = server
        .json(
            "POST",
            &format!("/tenants/{tenant}/invitations"),
            &admin,
            Some(json!({ "email": "otto@bistum.example" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let answer = server
        .log_in(&idp, "/auth/oidc/t/default/bistum", &otto, None)
        .await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    let me = server.me(&answer.cookie.unwrap()).await;
    assert_eq!(me.tenants.len(), 1);

    // The invitation is used up.
    let (_, invitations) = server
        .json(
            "GET",
            &format!("/tenants/{tenant}/invitations"),
            &admin,
            None,
        )
        .await;
    assert_eq!(invitations.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn an_existing_account_is_joined_by_a_verified_address_only() {
    let idp = start_idp().await;
    let Some(server) = server(&idp).await else {
        return;
    };

    // The administrator's address, but the provider does not vouch for it.
    let mut unverified = person("admin@example.org");
    unverified.verified = false;
    let refused = server
        .log_in(&idp, "/auth/oidc/zentral", &unverified, None)
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);

    // Vouched for: the provider's account and the existing one are one from
    // now on.
    let verified = person("admin@example.org");
    let answer = server
        .log_in(&idp, "/auth/oidc/zentral", &verified, None)
        .await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    let me = server.me(&answer.cookie.unwrap()).await;
    assert!(me.user.is_server_admin);
    assert_eq!(
        me.user.display_name, "Administrator",
        "the account kept its own name"
    );
}

#[tokio::test]
async fn a_token_that_does_not_answer_this_login_is_refused() {
    let idp = start_idp().await;
    let Some(server) = server(&idp).await else {
        return;
    };

    // An ID token made for some other login — its nonce is not this one's.
    let answer = server
        .log_in(
            &idp,
            "/auth/oidc/zentral",
            &person("admin@example.org"),
            Some("a-different-nonce"),
        )
        .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert!(answer.cookie.is_none());

    // A state the server never handed out leads nowhere either.
    let forged = server
        .get("/auth/oidc/callback?code=anything&state=made-up", None)
        .await;
    assert_eq!(forged.status, StatusCode::BAD_REQUEST);
    assert!(forged.cookie.is_none());
}

/// Whoever runs an organisation decides what its own provider says. That must
/// not open accounts there is more in than this organisation.
#[tokio::test]
async fn an_organisations_own_provider_opens_no_account_beyond_it() {
    let idp = start_idp().await;
    let Some(server) = server(&idp).await else {
        return;
    };
    let admin = server.admin().await;
    let tenant = server.me(&admin).await.tenants[0].tenant.uuid;
    add_provider(&server, &admin, tenant, &idp.base, true).await;
    let start = "/auth/oidc/t/default/bistum";

    // The administrator of the server, "verified" by the organisation.
    let refused = server
        .log_in(&idp, start, &person("admin@example.org"), None)
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    assert!(refused.cookie.is_none());

    // One of its own people is let in …
    let hildegard = person("hildegard@bistum.example");
    let answer = server.log_in(&idp, start, &hildegard, None).await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    let cookie = answer.cookie.unwrap();

    // … and an account of theirs is joined by another login of the same
    // address, as long as it is in this organisation alone.
    let mut again = hildegard.clone();
    again.subject = "another-subject".to_string();
    let answer = server.log_in(&idp, start, &again, None).await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);

    // A second organisation takes them in.
    let (status, second) = server
        .json(
            "POST",
            "/tenants",
            &admin,
            Some(json!({ "name": "Nachbargemeinde", "slug": "nachbar" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    let second = second["uuid"].as_str().unwrap().to_string();
    let (status, _) = server
        .json(
            "POST",
            &format!("/tenants/{second}/invitations"),
            &admin,
            Some(json!({ "email": "hildegard@bistum.example" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    // The first one's provider does not take up the second one's invitation …
    let mut third = hildegard.clone();
    third.subject = "a-third-subject".to_string();
    let answer = server.log_in(&idp, start, &third, None).await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    assert_eq!(server.me(&cookie).await.tenants.len(), 1);

    // … the server's own does, and from then on the first one's provider
    // opens this account no more, not even for a login it knows.
    let central = person("hildegard@bistum.example");
    let answer = server
        .log_in(&idp, "/auth/oidc/zentral", &central, None)
        .await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    assert_eq!(server.me(&cookie).await.tenants.len(), 2);
    let refused = server.log_in(&idp, start, &hildegard, None).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    assert!(refused.cookie.is_none());
}

/// The address a provider sends somebody back to logs in whoever started that
/// login, and nobody it is handed on to.
#[tokio::test]
async fn a_login_is_finished_in_the_browser_it_was_started_in() {
    let idp = start_idp().await;
    let Some(server) = server(&idp).await else {
        return;
    };
    let sent = server.get("/auth/oidc/zentral", None).await;
    let location = url::Url::parse(&sent.location.unwrap()).unwrap();
    let query: HashMap<String, String> = location.query_pairs().into_owned().collect();
    idp.grants.lock().unwrap().insert(
        "a-code".to_string(),
        Grant {
            person: person("admin@example.org"),
            nonce: query["nonce"].clone(),
            challenge: query["code_challenge"].clone(),
            redirect_uri: query["redirect_uri"].clone(),
        },
    );
    let back = format!("/auth/oidc/callback?code=a-code&state={}", query["state"]);

    let elsewhere = server.get(&back, None).await;
    assert_eq!(elsewhere.status, StatusCode::BAD_REQUEST);
    assert!(elsewhere.cookie.is_none());

    // And it is not used up by that.
    let request = Request::get(&back)
        .header(header::COOKIE, sent.mark.unwrap())
        .body(Body::empty())
        .unwrap();
    assert_eq!(server.send(request).await.status, StatusCode::SEE_OTHER);
}

/// On a server for several organisations, one's provider cannot be used to ask
/// around in the network the server stands in.
#[tokio::test]
async fn a_provider_inside_the_servers_network_is_not_asked() {
    let idp = start_idp().await;
    let Some(server) = server_with(&idp, |config| config.allow_private_oidc = false).await else {
        return;
    };
    let admin = server.admin().await;
    let tenant = server.me(&admin).await.tenants[0].tenant.uuid;
    add_provider(&server, &admin, tenant, &idp.base, true).await;
    let refused = server.get("/auth/oidc/t/default/bistum", None).await;
    assert!(!refused.status.is_redirection(), "{}", refused.status);
    assert!(refused.location.is_none());

    // The deployment's own is wherever it was configured to be.
    let sent = server.get("/auth/oidc/zentral", None).await;
    assert_eq!(sent.status, StatusCode::SEE_OTHER, "{}", sent.body);
}

impl TestServer {
    /// Sends `body` to an address anybody may ask.
    async fn post(&self, path: &str, body: Value) -> Answer {
        self.send(
            Request::post(format!("{API_PREFIX}{path}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
    }

    async fn register(&self, email: &str, password: &str) -> String {
        let answer = self
            .post(
                "/auth/register",
                json!({ "email": email, "password": password, "display_name": "Hildegard" }),
            )
            .await;
        answer.cookie.expect("registration is open")
    }

    /// Whether `password` opens the account of `email`.
    async fn opens(&self, email: &str, password: &str) -> bool {
        self.post(
            "/auth/login",
            json!({ "email": email, "password": password }),
        )
        .await
        .cookie
        .is_some()
    }

    async fn status_of_me(&self, cookie: &str) -> StatusCode {
        self.json("GET", "/me", cookie, None).await.0
    }
}

/// A provider changes its key, under a new name or — as some do — the old one.
#[tokio::test]
async fn a_provider_may_change_its_key() {
    let idp = start_idp().await;
    let Some(server) = server_with(&idp, |config| config.registration_open = true).await else {
        return;
    };
    let hildegard = person("hildegard@bistum.example");
    let log_in = || server.log_in(&idp, "/auth/oidc/zentral", &hildegard, None);
    assert_eq!(log_in().await.status, StatusCode::SEE_OTHER);

    for name in ["another", "another"] {
        let key = RsaPrivateKey::new(&mut rand::rngs::OsRng, 2048).unwrap();
        *idp.signing.lock().unwrap() = (key, name.to_string());
        let answer = log_in().await;
        assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    }
}

/// Asking again does not mean believing anything.
#[tokio::test]
async fn a_token_signed_with_an_unpublished_key_is_refused() {
    let idp = start_idp().await;
    let Some(server) = server_with(&idp, |config| config.registration_open = true).await else {
        return;
    };
    idp.publishes_another_key
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let answer = server
        .log_in(
            &idp,
            "/auth/oidc/zentral",
            &person("hildegard@bistum.example"),
            None,
        )
        .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert!(answer.cookie.is_none());
}

/// Somebody registers with another's address and waits for them to come.
#[tokio::test]
async fn an_account_made_in_somebody_elses_name_does_not_stay_open_to_its_maker() {
    let idp = start_idp().await;
    let Some(server) = server_with(&idp, |config| config.registration_open = true).await else {
        return;
    };
    let email = "hildegard@bistum.example";
    let stranger = server.register(email, "known to a stranger").await;

    // She is to run the organisation.
    let admin = server.admin().await;
    let tenant = server.me(&admin).await.tenants[0].tenant.uuid;
    let (_, groups) = server
        .json("GET", &format!("/tenants/{tenant}/groups"), &admin, None)
        .await;
    let admins = groups[0]["uuid"].clone();
    let (status, invited) = server
        .json(
            "POST",
            &format!("/tenants/{tenant}/invitations"),
            &admin,
            Some(json!({ "email": email, "group": admins, "role": "member" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{invited}");

    let hildegard = person(email);
    let hers = server
        .log_in(&idp, "/auth/oidc/zentral", &hildegard, None)
        .await
        .cookie
        .expect("she gets in");
    assert!(server.me(&hers).await.tenants[0].is_admin);

    assert_eq!(
        server.status_of_me(&stranger).await,
        StatusCode::UNAUTHORIZED,
        "the stranger's session is over"
    );
    assert!(!server.opens(email, "known to a stranger").await);

    // A password she sets herself stays, whichever way she comes in next.
    let (status, _) = server
        .json(
            "PATCH",
            "/me",
            &hers,
            Some(json!({ "password": "known to her alone" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    add_provider(&server, &admin, tenant, &idp.base, false).await;
    let again = Person {
        subject: "the same, elsewhere".to_string(),
        ..hildegard
    };
    server
        .log_in(&idp, "/auth/oidc/t/default/bistum", &again, None)
        .await
        .cookie
        .expect("she gets in there too");
    assert!(server.opens(email, "known to her alone").await);
    assert_eq!(server.status_of_me(&hers).await, StatusCode::OK);
}

/// Where there are several organisations, what one's own provider says about
/// an address proves nothing to the others.
#[tokio::test]
async fn an_organisation_cannot_vouch_for_an_address_beyond_itself() {
    let idp = start_idp().await;
    let Some(server) = server_with(&idp, |config| {
        config.registration_open = true;
        config.single_tenant = false;
    })
    .await
    else {
        return;
    };
    let admin = server.admin().await;
    let (_, tenant) = server
        .json(
            "POST",
            "/tenants",
            &admin,
            Some(json!({ "name": "Default", "slug": "default" })),
        )
        .await;
    let tenant: Uuid = serde_json::from_value(tenant["uuid"].clone()).expect("a tenant");
    add_provider(&server, &admin, tenant, &idp.base, true).await;

    // Its people log in through it, and one of them claims to be Hildegard
    // and then sets a password.
    let email = "hildegard@bistum.example";
    let claimed = server
        .log_in(&idp, "/auth/oidc/t/default/bistum", &person(email), None)
        .await
        .cookie
        .expect("the organisation lets its people in");
    let (status, _) = server
        .json(
            "PATCH",
            "/me",
            &claimed,
            Some(json!({ "password": "known to a stranger" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    server
        .log_in(&idp, "/auth/oidc/zentral", &person(email), None)
        .await
        .cookie
        .expect("she gets in");
    assert_eq!(
        server.status_of_me(&claimed).await,
        StatusCode::UNAUTHORIZED
    );
    assert!(!server.opens(email, "known to a stranger").await);
}
