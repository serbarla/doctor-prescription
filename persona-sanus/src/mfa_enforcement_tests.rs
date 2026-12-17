use std::path::PathBuf;

use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, Pool};
use diesel::sql_types::{BigInt, Text};
use diesel::SqliteConnection;
use diesel_migrations::MigrationHarness;
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::api_server;
use crate::auth_server::{self, AppState};
use crate::db::{self, DbPool};
use crate::pdf_server;
use crate::sync_server;

#[derive(QueryableByName)]
struct CountRow {
    #[diesel(sql_type = BigInt)]
    count: i64,
}

#[derive(QueryableByName)]
struct TextRow {
    #[diesel(sql_type = Text)]
    value: String,
}

pub(super) struct Fixture {
    pub(super) pool: DbPool,
    path: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.path.display()));
        }
    }
}

pub(super) fn fixture() -> Fixture {
    let path = std::env::temp_dir().join(format!(
        "persona-mfa-enforcement-{}.sqlite",
        uuid::Uuid::now_v7()
    ));
    let manager = ConnectionManager::<SqliteConnection>::new(path.to_string_lossy().into_owned());
    let pool = Pool::builder()
        .max_size(4)
        .connection_customizer(Box::new(db::ConnectionPragmas))
        .build(manager)
        .unwrap();
    pool.get()
        .unwrap()
        .run_pending_migrations(db::MIGRATIONS)
        .unwrap();
    Fixture { pool, path }
}

pub(super) fn state(fixture: &Fixture) -> AppState {
    AppState {
        pool: fixture.pool.clone(),
        cookie_secure: false,
        assets: None,
    }
}

pub(super) fn app(state: AppState) -> Router {
    let auth = Router::new()
        .route(
            "/api/auth/sign-up",
            axum::routing::post(auth_server::sign_up),
        )
        .route("/api/auth/onboard", axum::routing::post(auth_server::onboard))
        .route(
            "/api/auth/sign-in/email",
            axum::routing::post(auth_server::sign_in),
        )
        .route(
            "/api/auth/get-session",
            axum::routing::get(auth_server::get_session),
        )
        .route(
            "/api/auth/sign-out",
            axum::routing::post(auth_server::sign_out),
        )
        .route(
            "/api/auth/mfa/verify",
            axum::routing::post(auth_server::mfa_verify),
        )
        .route(
            "/api/auth/mfa/enroll",
            axum::routing::post(auth_server::mfa_enroll),
        )
        .route(
            "/api/auth/mfa/confirm",
            axum::routing::post(auth_server::mfa_confirm),
        )
        .route(
            "/api/auth/mfa/recover",
            axum::routing::post(auth_server::mfa_recover),
        )
        .route(
            "/api/auth/mfa/recovery-codes",
            axum::routing::post(auth_server::mfa_recovery_codes_regenerate),
        )
        .route(
            "/api/auth/mfa/cancel",
            axum::routing::post(auth_server::mfa_cancel),
        )
        .route(
            "/api/auth/mfa/status",
            axum::routing::get(auth_server::mfa_status),
        )
        .route(
            "/api/auth/change-password",
            axum::routing::post(auth_server::change_password),
        )
        .with_state(state.clone());
    Router::new()
        .merge(auth)
        .merge(api_server::router(state.clone()))
        .merge(pdf_server::router(state.clone()))
        .merge(sync_server::router(state))
}

pub(super) struct Reply {
    pub(super) status: StatusCode,
    pub(super) body: Value,
    pub(super) token: Option<String>,
    pub(super) headers: HeaderMap,
}

fn token_from_cookie(headers: &HeaderMap) -> Option<String> {
    for value in headers.get_all(header::SET_COOKIE).iter() {
        let Ok(value) = value.to_str() else {
            continue;
        };
        let Some(pair) = value.split(';').next() else {
            continue;
        };
        let Some((name, token)) = pair.split_once('=') else {
            continue;
        };
        if name.trim() == auth_server::SESSION_COOKIE {
            let token = token.trim();
            return if token.is_empty() {
                None
            } else {
                Some(token.to_owned())
            };
        }
    }
    None
}

pub(super) async fn call(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
    token: Option<&str>,
) -> Reply {
    let mut builder = Request::builder().method(method).uri(path);
    if body.is_some() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    if let Some(token) = token {
        builder = builder.header(header::COOKIE, format!("persona_session={token}"));
    }
    let request = builder
        .body(Body::from(
            body.map(|value| value.to_string()).unwrap_or_default(),
        ))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let token = token_from_cookie(&headers);
    let bytes = axum::body::to_bytes(response.into_body(), 2_000_000)
        .await
        .unwrap();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Reply {
        status,
        body,
        token,
        headers,
    }
}

async fn sign_up(app: &Router, name: &str, email: &str) -> Reply {
    let reply = call(
        app,
        Method::POST,
        "/api/auth/sign-up",
        Some(json!({
            "kind": "clinic", "name": name, "email": email, "password": "CorrectHorse9",
            "clinic_legal_name": name, "clinic_id": "SYNTHETIC", "address": "Quito",
            "phone": "+593 2 555 0100"
        })),
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    reply
}

pub(super) fn seed_legacy(pool: &DbPool, email: &str) -> (String, String) {
    let user = uuid::Uuid::now_v7().to_string();
    let profile = uuid::Uuid::now_v7().to_string();
    let mut connection = pool.get().unwrap();
    let hash = diesel::sql_query("SELECT password_hash AS value FROM users LIMIT 1")
        .get_result::<TextRow>(&mut *connection)
        .unwrap()
        .value;
    db::insert_user(&mut connection, &db::NewUser {
        id: &user, email, password_hash: &hash, display_name: "Legacy",
        created_at: "2026-01-01", updated_at: "2026-01-01",
    }).unwrap();
    db::insert_profile(&mut connection, &db::NewProfile {
        id: &profile, auth_user_id: &user, display_name: "Legacy", status: "active",
        created_at: "2026-01-01", updated_at: "2026-01-01", created_by: None,
    }).unwrap();
    (user, profile)
}

fn seed_clinic_staff(pool: &DbPool, admin_email: &str, email: &str, role: &str) -> String {
    let (_, profile) = seed_legacy(pool, email);
    let admin = profile_id(pool, admin_email);
    let mut connection = pool.get().unwrap();
    let clinic = sole_practice(&mut connection, &admin);
    db::insert_clinic_member(&mut connection, &db::NewClinicMember {
        clinic_id: &clinic.id,
        profile_id: &profile,
        role,
        created_at: "2026-01-01",
        updated_at: "2026-01-01",
        created_by: Some(&admin),
    }, false).unwrap();
    profile
}

pub(super) async fn sign_in(app: &Router, email: &str) -> Reply {
    call(
        app,
        Method::POST,
        "/api/auth/sign-in/email",
        Some(json!({ "email": email, "password": "CorrectHorse9" })),
        None,
    )
    .await
}

fn assert_session(reply: &Reply, assurance: &str) {
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(reply.body["session"]["assurance"], assurance);
    let expires_at = reply.body["session"]["expiresAt"].as_str().unwrap();
    assert!(chrono::DateTime::parse_from_rfc3339(expires_at).unwrap() > chrono::Utc::now());
    for key in ["mfaTicket", "mfaSetupTicket", "mfaSetupRequired"] {
        assert!(reply.body.get(key).is_none());
    }
}

fn challenge_ticket(reply: &Reply) -> String {
    reply.body["mfaTicket"]
        .as_str()
        .unwrap_or_else(|| panic!("missing challenge ticket: {}", reply.body))
        .to_owned()
}

fn codes(reply: &Reply) -> Vec<String> {
    reply.body["recoveryCodes"]
        .as_array()
        .map(|codes| {
            codes
                .iter()
                .filter_map(|code| code.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

async fn start_enrollment(app: &Router, password: &str, session: Option<&str>) -> Reply {
    call(
        app,
        Method::POST,
        "/api/auth/mfa/enroll",
        Some(json!({ "password": password })),
        session,
    )
    .await
}

async fn enroll(app: &Router, session: &str) -> (String, String) {
    let reply = start_enrollment(app, "CorrectHorse9", Some(session)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(reply.body["enabled"], false);
    assert!(reply.token.is_none());
    assert!(reply.body.get("recoveryCodes").is_none());
    (
        reply.body["ticket"].as_str().unwrap().to_owned(),
        reply.body["secret"].as_str().unwrap().to_owned(),
    )
}

async fn confirm(app: &Router, ticket: &str, secret: &str, session: &str) -> Reply {
    let now = chrono::Utc::now().timestamp();
    call(
        app,
        Method::POST,
        "/api/auth/mfa/confirm",
        Some(json!({ "ticket": ticket, "code": auth_server::totp_code_at(secret, now) })),
        Some(session),
    )
    .await
}

async fn cancel_enrollment(app: &Router, ticket: &str, session: &str) -> Reply {
    call(
        app,
        Method::POST,
        "/api/auth/mfa/cancel",
        Some(json!({ "ticket": ticket })),
        Some(session),
    )
    .await
}

async fn activate(app: &Router, session: &str) -> Reply {
    let (ticket, secret) = enroll(app, session).await;
    let reply = confirm(app, &ticket, &secret, session).await;
    assert_session(&reply, "mfa_verified");
    assert_ne!(reply.token.as_deref().unwrap(), session);
    assert_eq!(codes(&reply).len(), 10);
    reply
}

async fn enroll_account(app: &Router, fixture: &Fixture, email: &str) -> (String, Vec<String>) {
    let reply = sign_up(app, "Cuenta", email).await;
    let reply = activate(app, reply.token.as_deref().unwrap()).await;
    let recovery = codes(&reply);
    reset_step(fixture, email);
    (reply.token.unwrap(), recovery)
}

fn user_id(pool: &DbPool, email: &str) -> String {
    let mut connection = pool.get().unwrap();
    db::find_user_by_email(&mut connection, email)
        .unwrap()
        .unwrap()
        .id
}

fn profile_id(pool: &DbPool, email: &str) -> String {
    let mut connection = pool.get().unwrap();
    let id = user_id(pool, email);
    db::find_profile_by_auth_user_id(&mut connection, &id)
        .unwrap()
        .unwrap()
        .id
}

fn reset_step(fixture: &Fixture, email: &str) {
    let id = user_id(&fixture.pool, email);
    let mut connection = fixture.pool.get().unwrap();
    diesel::sql_query("UPDATE user_mfa SET last_step = 0 WHERE user_id = ?")
        .bind::<Text, _>(id)
        .execute(&mut *connection)
        .unwrap();
}

fn insert_ticket(fixture: &Fixture, user: &str, purpose: &str, token: &str, expires_at: &str) {
    let mut connection = fixture.pool.get().unwrap();
    diesel::sql_query(
        "INSERT INTO mfa_tickets(id, token_hash, user_id, purpose, expires_at, created_at) \
         VALUES (?, ?, ?, ?, ?, '2026')",
    )
    .bind::<Text, _>(uuid::Uuid::now_v7().to_string())
    .bind::<Text, _>(auth_server::hash_token(token))
    .bind::<Text, _>(user)
    .bind::<Text, _>(purpose)
    .bind::<Text, _>(expires_at)
    .execute(&mut *connection)
    .unwrap();
}

fn insert_session(fixture: &Fixture, user: &str, token: &str, mfa_verified: i32) {
    let mut connection = fixture.pool.get().unwrap();
    diesel::sql_query(
        "INSERT INTO sessions(id, token_hash, user_id, expires_at, created_at, mfa_pending, mfa_verified) \
         VALUES (?, ?, ?, '2099-01-01T00:00:00Z', '2026', 0, ?)",
    )
    .bind::<Text, _>(uuid::Uuid::now_v7().to_string())
    .bind::<Text, _>(auth_server::hash_token(token))
    .bind::<Text, _>(user)
    .bind::<diesel::sql_types::Integer, _>(mfa_verified)
    .execute(&mut *connection)
    .unwrap();
}

pub(super) fn count(pool: &DbPool, sql: &str) -> i64 {
    let mut connection = pool.get().unwrap();
    diesel::sql_query(sql)
        .get_result::<CountRow>(&mut *connection)
        .unwrap()
        .count
}

#[tokio::test]
async fn enrollment_requires_password_confirmation_and_initiating_session_then_rotates() {
    let fixture = fixture();
    let mut state = state(&fixture);
    state.cookie_secure = true;
    let app = app(state);
    let email = "admin@example.invalid";
    let signup = sign_up(&app, "Admin", email).await;
    let original = signup.token.clone().unwrap();
    let session = call(&app, Method::GET, "/api/auth/get-session", None, Some(&original)).await;
    assert_session(&session, "password_only");
    let other = sign_in(&app, email).await.token.unwrap();
    assert_ne!(original, other);
    let cookie = signup.headers[header::SET_COOKIE].to_str().unwrap();
    for attribute in ["HttpOnly", "Secure", "SameSite=Lax", "Path=/"] {
        assert!(cookie.split(';').skip(1).any(|part| part.trim() == attribute));
    }
    assert_eq!(signup.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        start_enrollment(&app, "CorrectHorse9", None).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        start_enrollment(&app, "wrong-password", Some(&original)).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(count(&fixture.pool, "SELECT COUNT(*) AS count FROM mfa_tickets"), 0);

    let (abandoned, secret) = enroll(&app, &original).await;
    let _ = cancel_enrollment(&app, &abandoned, &other).await;
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM mfa_tickets"),
        1
    );
    assert_eq!(
        cancel_enrollment(&app, &abandoned, &original).await.status,
        StatusCode::OK
    );
    assert!(confirm(&app, &abandoned, &secret, &original)
        .await
        .status
        .is_client_error());

    let (ticket, secret) = enroll(&app, &original).await;
    for session in [None, Some(other.as_str())] {
        let reply = call(
            &app,
            Method::POST,
            "/api/auth/mfa/confirm",
            Some(json!({
                "ticket": ticket,
                "code": auth_server::totp_code_at(&secret, chrono::Utc::now().timestamp())
            })),
            session,
        )
        .await;
        assert!(reply.status.is_client_error());
        assert!(reply.token.is_none());
    }
    let invalid = call(
        &app,
        Method::POST,
        "/api/auth/mfa/confirm",
        Some(json!({ "ticket": ticket, "code": "invalid" })),
        Some(&original),
    )
    .await;
    assert!(invalid.status.is_client_error());
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM user_mfa WHERE enabled = 1"),
        0
    );
    assert_session(
        &call(&app, Method::GET, "/api/auth/get-session", None, Some(&original)).await,
        "password_only",
    );
    for path in ["/api/me", "/api/sync/state", "/api/prescriptions/x/pdf"] {
        assert_eq!(
            call(&app, Method::GET, path, None, Some(&ticket)).await.status,
            StatusCode::UNAUTHORIZED,
            "{path}"
        );
    }

    let user = user_id(&fixture.pool, email);
    insert_ticket(&fixture, &user, "challenge", "old-ticket", "2099-01-01T00:00:00Z");
    let confirmed = confirm(&app, &ticket, &secret, &original).await;
    assert_session(&confirmed, "mfa_verified");
    assert_eq!(codes(&confirmed).len(), 10);
    assert_eq!(confirmed.headers[header::CACHE_CONTROL], "no-store");
    let rotated = confirmed.token.unwrap();
    assert_ne!(rotated, original);
    assert_session_rejected(&app, &original).await;
    assert_session_rejected(&app, &other).await;
    assert_session(
        &call(&app, Method::GET, "/api/auth/get-session", None, Some(&rotated)).await,
        "mfa_verified",
    );
    assert_eq!(count(&fixture.pool, "SELECT COUNT(*) AS count FROM mfa_tickets"), 0);
    assert!(confirm(&app, &ticket, &secret, &rotated).await.status.is_client_error());
    assert_eq!(
        start_enrollment(&app, "CorrectHorse9", Some(&rotated)).await.status,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn enrolled_challenge_rotates_session_and_rejects_replay_and_old_sessions() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let (admin_session, _codes) = enroll_account(&app, &fixture, "admin2@example.invalid").await;
    let admin_id = user_id(&fixture.pool, "admin2@example.invalid");

    let signed_out = call(
        &app,
        Method::POST,
        "/api/auth/sign-out",
        Some(json!({})),
        Some(&admin_session),
    )
    .await;
    assert_eq!(signed_out.status, StatusCode::OK);

    let signin = sign_in(&app, "admin2@example.invalid").await;
    assert_eq!(signin.body["mfaRequired"], true);
    assert!(signin.token.is_none());
    let ticket = challenge_ticket(&signin);
    let secret = {
        let mut connection = fixture.pool.get().unwrap();
        db::find_user_mfa(&mut connection, &admin_id)
            .unwrap()
            .unwrap()
            .secret
    };
    reset_step(&fixture, "admin2@example.invalid");
    let code = auth_server::totp_code_at(&secret, chrono::Utc::now().timestamp());

    for path in ["/api/me", "/api/sync/state", "/api/prescriptions/x/pdf"] {
        assert_eq!(
            call(&app, Method::GET, path, None, Some(&ticket))
                .await
                .status,
            StatusCode::UNAUTHORIZED,
            "{path}"
        );
    }

    let verified = call(
        &app,
        Method::POST,
        "/api/auth/mfa/verify",
        Some(json!({ "ticket": ticket, "code": code })),
        None,
    )
    .await;
    assert_session(&verified, "mfa_verified");
    let fresh = verified.token.clone().unwrap();
    assert_ne!(fresh, ticket);
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some(&fresh))
            .await
            .status,
        StatusCode::OK
    );

    let reused = call(
        &app,
        Method::POST,
        "/api/auth/mfa/verify",
        Some(json!({ "ticket": ticket, "code": code })),
        None,
    )
    .await;
    assert_eq!(reused.status, StatusCode::UNAUTHORIZED);

    let second = sign_in(&app, "admin2@example.invalid").await;
    let second_ticket = challenge_ticket(&second);
    let replay = call(
        &app,
        Method::POST,
        "/api/auth/mfa/verify",
        Some(json!({ "ticket": second_ticket, "code": code })),
        None,
    )
    .await;
    assert_eq!(replay.status, StatusCode::UNAUTHORIZED);

    reset_step(&fixture, "admin2@example.invalid");
    let legacy_ticket = challenge_ticket(&sign_in(&app, "admin2@example.invalid").await);
    let legacy_code = auth_server::legacy_totp_code_at(&secret, chrono::Utc::now().timestamp());
    let legacy = call(
        &app,
        Method::POST,
        "/api/auth/mfa/verify",
        Some(json!({ "ticket": legacy_ticket, "code": legacy_code })),
        None,
    )
    .await;
    assert_eq!(legacy.status, StatusCode::OK, "{}", legacy.body);

    insert_session(&fixture, &admin_id, "legacy-session", 0);
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some("legacy-session"))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    insert_session(&fixture, &admin_id, "verified-session", 1);
    assert_eq!(
        call(
            &app,
            Method::GET,
            "/api/me",
            None,
            Some("verified-session")
        )
        .await
        .status,
        StatusCode::OK
    );

    let bad = call(
        &app,
        Method::POST,
        "/api/auth/mfa/verify",
        Some(json!({ "ticket": "unknown", "code": "000000" })),
        None,
    )
    .await;
    assert_eq!(bad.status, StatusCode::UNAUTHORIZED);
    insert_ticket(
        &fixture,
        &admin_id,
        "challenge",
        "expired-ticket",
        "2000-01-01T00:00:00Z",
    );
    let expired = call(
        &app,
        Method::POST,
        "/api/auth/mfa/verify",
        Some(json!({ "ticket": "expired-ticket", "code": code })),
        None,
    )
    .await;
    assert_eq!(expired.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn factor_state_not_role_controls_sessions_for_every_role() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let admin_email = "role-admin@example.invalid";
    let admin = sign_up(&app, "Admin", admin_email).await.token.unwrap();

    for (role, email) in [
        ("doctor", "doctor@example.invalid"),
        ("secretary", "secretary@example.invalid"),
        ("nursing", "nurse@example.invalid"),
        ("administrator", admin_email),
    ] {
        if role != "administrator" {
            let profile = seed_clinic_staff(&fixture.pool, admin_email, email, "secretary");
            let changed = call(
                &app,
                Method::POST,
                "/api/settings/users/role",
                Some(json!({ "profileId": profile, "role": role })),
                Some(&admin),
            )
            .await;
            assert_eq!(changed.status, StatusCode::OK, "{role}: {}", changed.body);
        }
        let login = sign_in(&app, email).await;
        assert_session(&login, "password_only");
        let me = call(&app, Method::GET, "/api/me", None, login.token.as_deref()).await;
        assert_eq!(me.status, StatusCode::OK);
        assert_eq!(me.body["role"], role);

        let active = activate(&app, login.token.as_deref().unwrap()).await;
        let challenge = sign_in(&app, email).await;
        assert_eq!(challenge.body["mfaRequired"], true, "{role}");
        assert!(challenge.token.is_none(), "{role}");
        assert!(challenge.body.get("session").is_none());
        assert_session_rejected(&app, &challenge_ticket(&challenge)).await;

        reset_step(&fixture, email);
        let secret = db::find_user_mfa(&mut fixture.pool.get().unwrap(), &user_id(&fixture.pool, email))
            .unwrap()
            .unwrap()
            .secret;
        let verified = call(
            &app,
            Method::POST,
            "/api/auth/mfa/verify",
            Some(json!({
                "ticket": challenge_ticket(&challenge),
                "code": auth_server::totp_code_at(&secret, chrono::Utc::now().timestamp())
            })),
            None,
        )
        .await;
        assert_session(&verified, "mfa_verified");
        assert_ne!(verified.token.as_deref().unwrap(), active.token.as_deref().unwrap());
    }
}

#[tokio::test]
async fn concurrent_challenge_redemption_allows_one_session() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let (session, _) = enroll_account(&app, &fixture, "admin4@example.invalid").await;
    let _ = call(
        &app,
        Method::POST,
        "/api/auth/sign-out",
        Some(json!({})),
        Some(&session),
    )
    .await;
    let signin = sign_in(&app, "admin4@example.invalid").await;
    let ticket = challenge_ticket(&signin);
    let user = user_id(&fixture.pool, "admin4@example.invalid");
    let secret = {
        let mut connection = fixture.pool.get().unwrap();
        db::find_user_mfa(&mut connection, &user)
            .unwrap()
            .unwrap()
            .secret
    };
    reset_step(&fixture, "admin4@example.invalid");
    let code = auth_server::totp_code_at(&secret, chrono::Utc::now().timestamp());
    let first = call(
        &app,
        Method::POST,
        "/api/auth/mfa/verify",
        Some(json!({ "ticket": ticket, "code": code })),
        None,
    );
    let second = call(
        &app,
        Method::POST,
        "/api/auth/mfa/verify",
        Some(json!({ "ticket": ticket, "code": code })),
        None,
    );
    let (first, second) = tokio::join!(first, second);
    let (winner, loser) = if first.status == StatusCode::OK {
        (first, second)
    } else {
        (second, first)
    };
    assert_session(&winner, "mfa_verified");
    assert!(winner.token.is_some());
    assert_eq!(loser.status, StatusCode::UNAUTHORIZED);
    assert!(loser.token.is_none());
    assert_eq!(count(&fixture.pool, "SELECT COUNT(*) AS count FROM sessions"), 1);
}

#[tokio::test]
async fn recovery_requires_password_and_one_use_code_then_fresh_password_login() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let email = "admin5@example.invalid";
    let (session, original_codes) = enroll_account(&app, &fixture, email).await;
    let regenerated = call(
        &app,
        Method::POST,
        "/api/auth/mfa/recovery-codes",
        Some(json!({})),
        Some(&session),
    )
    .await;
    assert_eq!(regenerated.status, StatusCode::OK);
    let recovery = codes(&regenerated);
    assert_eq!(recovery.len(), 10);
    assert!(regenerated.token.is_none());
    let recover = |password: &str, code: &str| {
        call(
            &app,
            Method::POST,
            "/api/auth/mfa/recover",
            Some(json!({ "email": email, "password": password, "recoveryCode": code })),
            Some(&session),
        )
    };
    for (password, code) in [
        ("wrong-password", recovery[0].as_str()),
        ("CorrectHorse9", original_codes[0].as_str()),
    ] {
        let denied = recover(password, code).await;
        assert_eq!(denied.status, StatusCode::UNAUTHORIZED);
        assert!(denied.token.is_none());
    }
    let challenge = sign_in(&app, email).await;
    assert!(!challenge_ticket(&challenge).is_empty());

    let (first, second) = tokio::join!(
        recover("CorrectHorse9", &recovery[0]),
        recover("CorrectHorse9", &recovery[0])
    );
    let (winner, loser) = if first.status == StatusCode::OK {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(winner.status, StatusCode::OK);
    assert_eq!(loser.status, StatusCode::UNAUTHORIZED);
    assert_eq!(winner.body, json!({ "success": true }));
    assert!(winner.token.is_none());
    let cookie = winner.headers[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.starts_with("persona_session=;"));
    assert!(cookie.contains("Max-Age=0"));
    assert_session_rejected(&app, &session).await;
    for table in ["sessions", "mfa_tickets", "user_mfa", "mfa_recovery_codes"] {
        assert_eq!(count(&fixture.pool, &format!("SELECT COUNT(*) AS count FROM {table}")), 0);
    }
    assert_eq!(
        recover("CorrectHorse9", &recovery[0]).await.status,
        StatusCode::UNAUTHORIZED
    );
    let login = sign_in(&app, email).await;
    assert_session(&login, "password_only");
    assert!(login.token.is_some());
}

#[tokio::test]
async fn role_changes_revoke_sessions_without_changing_factor_state() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let (admin, _) = enroll_account(&app, &fixture, "admin6@example.invalid").await;

    let secretary_profile = seed_clinic_staff(&fixture.pool, "admin6@example.invalid", "secretary6@example.invalid", "nursing");
    let secretary_session = sign_in(&app, "secretary6@example.invalid").await.token.unwrap();
    let set_role = call(
        &app,
        Method::POST,
        "/api/settings/users/role",
        Some(json!({ "profileId": secretary_profile, "role": "secretary" })),
        Some(&admin),
    )
    .await;
    assert_eq!(set_role.status, StatusCode::OK);
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some(&secretary_session))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    let secretary_login = sign_in(&app, "secretary6@example.invalid").await;
    assert_eq!(secretary_login.status, StatusCode::OK);
    let secretary_session = secretary_login.token.unwrap();
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some(&secretary_session))
            .await
            .status,
        StatusCode::OK
    );

    let promote = call(
        &app,
        Method::POST,
        "/api/settings/users/role",
        Some(json!({ "profileId": secretary_profile, "role": "doctor" })),
        Some(&admin),
    )
    .await;
    assert_eq!(promote.status, StatusCode::OK);
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some(&secretary_session))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    let doctor_login = sign_in(&app, "secretary6@example.invalid").await;
    assert_session(&doctor_login, "password_only");
    let confirmed = activate(&app, doctor_login.token.as_deref().unwrap()).await;
    let doctor_session = confirmed.token.unwrap();
    let stale_ticket = challenge_ticket(&sign_in(&app, "secretary6@example.invalid").await);

    let demote = call(
        &app,
        Method::POST,
        "/api/settings/users/role",
        Some(json!({ "profileId": secretary_profile, "role": "nursing" })),
        Some(&admin),
    )
    .await;
    assert_eq!(demote.status, StatusCode::OK);
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some(&doctor_session))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    let nursing_login = sign_in(&app, "secretary6@example.invalid").await;
    assert_eq!(nursing_login.body["mfaRequired"], true);
    assert!(nursing_login.token.is_none());
    let ticket = challenge_ticket(&nursing_login);
    let email = "secretary6@example.invalid";
    reset_step(&fixture, email);
    let secret = db::find_user_mfa(&mut fixture.pool.get().unwrap(), &user_id(&fixture.pool, email))
        .unwrap()
        .unwrap()
        .secret;
    let code = auth_server::totp_code_at(&secret, chrono::Utc::now().timestamp());
    for (ticket, status) in [(stale_ticket, StatusCode::UNAUTHORIZED), (ticket, StatusCode::OK)] {
        let verified = call(
            &app,
            Method::POST,
            "/api/auth/mfa/verify",
            Some(json!({ "ticket": ticket, "code": code })),
            None,
        )
        .await;
        assert_eq!(verified.status, status);
    }
}

#[tokio::test]
async fn practice_switch_and_password_rotation_preserve_factor_assurance() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let email = "mixed@example.invalid";
    let (session, _) = enroll_account(&app, &fixture, email).await;
    let admin_clinic = {
        let profile = profile_id(&fixture.pool, email);
        let mut conn = fixture.pool.get().unwrap();
        let clinic = sole_practice(&mut conn, &profile);
        conn.batch_execute(
            "INSERT INTO clinics(id,name,server_retention_until,created_at,updated_at)
             VALUES ('second','Second','2099','2026','2026');
             INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at)
             SELECT 'second',id,'nursing','2026','2026' FROM profiles;",
        )
        .unwrap();
        clinic.id
    };
    let login = sign_in(&app, email).await;
    assert_eq!(login.body["mfaRequired"], true);
    assert!(login.token.is_none());
    insert_session(&fixture, &user_id(&fixture.pool, email), "unassured", 0);
    let denied = call(
        &app,
        Method::POST,
        "/api/practices/select",
        Some(json!({ "clinicId": admin_clinic })),
        Some("unassured"),
    )
    .await;
    assert_eq!(denied.status, StatusCode::UNAUTHORIZED);
    let switch = call(
        &app,
        Method::POST,
        "/api/practices/select",
        Some(json!({ "clinicId": "second" })),
        Some(&session),
    )
    .await;
    assert_eq!(switch.body["role"], "nursing");
    assert_session(
        &call(&app, Method::GET, "/api/auth/get-session", None, Some(&session)).await,
        "mfa_verified",
    );
    let challenge = sign_in(&app, email).await;
    assert_eq!(challenge.body["mfaRequired"], true);
    assert!(challenge.token.is_none());
    let rotated = call(
        &app,
        Method::POST,
        "/api/auth/change-password",
        Some(json!({ "currentPassword": "CorrectHorse9", "newPassword": "ChangedHorse9" })),
        Some(&session),
    )
    .await;
    assert_session(&rotated, "mfa_verified");
    let token = rotated.token.unwrap();
    assert_session_rejected(&app, &session).await;
    let me = call(&app, Method::GET, "/api/me", None, Some(&token)).await;
    assert_eq!(me.body["role"], "nursing");
    let switch = call(
        &app,
        Method::POST,
        "/api/practices/select",
        Some(json!({ "clinicId": admin_clinic })),
        Some(&token),
    )
    .await;
    assert_eq!(switch.body["role"], "administrator");
}

#[tokio::test]
async fn secrets_and_tickets_do_not_reach_audit_or_ordinary_responses() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let signup = sign_up(&app, "Admin", "admin7@example.invalid").await;
    assert!(!signup.body.to_string().contains("secret"));
    let session = signup.token.unwrap();
    let (ticket, secret) = enroll(&app, &session).await;
    let confirmed = confirm(&app, &ticket, &secret, &session).await;
    let recovery = codes(&confirmed);
    let session = confirmed.token.unwrap();
    let challenge = sign_in(&app, "admin7@example.invalid").await;
    let challenge = challenge_ticket(&challenge);
    for path in ["/api/me", "/api/auth/get-session", "/api/auth/mfa/status"] {
        let reply = call(&app, Method::GET, path, None, Some(&session)).await;
        assert_eq!(reply.status, StatusCode::OK);
        let body = reply.body.to_string();
        for sensitive in [&secret, &ticket, &challenge].into_iter().chain(&recovery) {
            assert!(!body.contains(sensitive));
        }
    }
    let mut connection = fixture.pool.get().unwrap();
    let stored = diesel::sql_query("SELECT code_hash AS value FROM mfa_recovery_codes")
        .load::<TextRow>(&mut *connection)
        .unwrap();
    assert_eq!(stored.len(), recovery.len());
    for row in stored {
        for code in &recovery {
            assert!(!row.value.contains(code));
        }
    }
    let rows = diesel::sql_query(
        "SELECT metadata_json AS value FROM audit_log WHERE metadata_json IS NOT NULL",
    )
    .load::<TextRow>(&mut *connection)
    .unwrap();
    for row in rows {
        assert!(!row.value.contains(&secret));
        assert!(!row.value.contains(&ticket));
        assert!(!row.value.contains(&challenge));
        for code in &recovery {
            assert!(!row.value.contains(code));
        }
    }
}

#[tokio::test]
async fn operator_recovery_requires_approval_and_rolls_back_failures() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let (session, recovery) = enroll_account(&app, &fixture, "admin8@example.invalid").await;
    let user = user_id(&fixture.pool, "admin8@example.invalid");
    insert_ticket(
        &fixture,
        &user,
        "challenge",
        "pending-ticket",
        "2099-01-01T00:00:00Z",
    );
    let mut connection = fixture.pool.get().unwrap();

    for (operator, approval) in [("", "APP-1"), ("operator", "")] {
        assert!(
            auth_server::operator_recover(&mut connection, &user, operator, approval, "2026")
                .is_err()
        );
    }
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM user_mfa"),
        1
    );

    let missing =
        auth_server::operator_recover(&mut connection, "missing-user", "operator", "APP-1", "2026");
    assert!(missing.is_err());

    connection
        .batch_execute(
            "CREATE TRIGGER fail_audit BEFORE INSERT ON audit_log BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    let rolled_back =
        auth_server::operator_recover(&mut connection, &user, "operator", "APP-2", "2026");
    assert!(rolled_back.is_err());
    connection
        .batch_execute("DROP TRIGGER fail_audit;")
        .unwrap();
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM user_mfa"),
        1
    );
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM sessions"),
        1
    );
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM mfa_tickets"),
        1
    );

    let factor = db::find_user_mfa(&mut connection, &user).unwrap().unwrap();
    auth_server::operator_recover(&mut connection, &user, "operator", "APP-3", "2026").unwrap();
    let preserved = db::find_user_mfa(&mut connection, &user).unwrap().unwrap();
    assert_eq!(preserved.secret, factor.secret);
    assert_eq!(preserved.enabled, factor.enabled);
    assert_eq!(preserved.last_step, factor.last_step);
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM mfa_recovery_codes"),
        10
    );
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM sessions"),
        0
    );
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM mfa_tickets"),
        0
    );
    let audit = {
        let connection = fixture.pool.get().unwrap();
        let mut connection = connection;
        diesel::sql_query(
            "SELECT metadata_json AS value FROM audit_log WHERE action = 'operator_mfa_recovery'",
        )
        .load::<TextRow>(&mut *connection)
        .unwrap()
    };
    assert_eq!(audit.len(), 1);
    assert!(audit[0].value.contains("APP-3"));
    assert!(!audit[0].value.contains(&session));

    assert_session_rejected(&app, &session).await;
    let login = sign_in(&app, "admin8@example.invalid").await;
    assert_eq!(login.body["mfaRequired"], true);
    assert!(login.token.is_none());
    let recovered = call(
        &app,
        Method::POST,
        "/api/auth/mfa/recover",
        Some(json!({
            "email": "admin8@example.invalid",
            "password": "CorrectHorse9",
            "recoveryCode": recovery[0]
        })),
        None,
    )
    .await;
    assert_eq!(recovered.status, StatusCode::OK);

    assert!(auth_server::parse_operator_recovery_args(&["--recover-mfa".to_owned()]).is_err());
    let parsed = auth_server::parse_operator_recovery_args(&[
        "--recover-mfa".to_owned(),
        "--user".to_owned(),
        user.clone(),
        "--operator".to_owned(),
        "operator".to_owned(),
        "--approval".to_owned(),
        "APP-4".to_owned(),
    ])
    .unwrap();
    assert_eq!(parsed.1, "operator");
    assert_eq!(parsed.2, "APP-4");
}

#[tokio::test]
async fn optional_mfa_migration_keeps_existing_factors_and_secure_sessions() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let email = "migration-doctor@example.invalid";
    let signup = sign_up(&app, "Doctor", email).await;
    let verified = activate(&app, signup.token.as_deref().unwrap()).await;
    let recovery = codes(&verified);
    let verified = verified.token.unwrap();
    seed_legacy(&fixture.pool, "migration-other@example.invalid");
    let other = sign_in(&app, "migration-other@example.invalid").await;
    let other = other.token.unwrap();
    let user = user_id(&fixture.pool, email);

    let mut connection = fixture.pool.get().unwrap();
    let optional = diesel::migration::MigrationVersion::from("20261217000000");
    let mut reverted = Vec::new();
    loop {
        let version = connection.revert_last_migration(db::MIGRATIONS).unwrap();
        let reached_optional = version == optional;
        reverted.push(version);
        if reached_optional {
            break;
        }
    }
    reverted.reverse();
    let factor = db::find_user_mfa(&mut connection, &user).unwrap().unwrap();
    diesel::sql_query(
        "UPDATE clinic_members SET role = 'doctor' \
         WHERE profile_id = (SELECT id FROM profiles WHERE auth_user_id = ?)",
    )
    .bind::<Text, _>(&user)
    .execute(&mut *connection)
    .unwrap();
    insert_ticket(
        &fixture,
        &user,
        "enroll",
        "legacy-setup",
        "2099-01-01T00:00:00Z",
    );
    insert_ticket(
        &fixture,
        &user,
        "challenge",
        "legacy-challenge",
        "2099-01-01T00:00:00Z",
    );
    insert_session(&fixture, &user, "legacy-unverified", 0);

    assert_eq!(
        connection.run_pending_migrations(db::MIGRATIONS).unwrap(),
        reverted
    );
    let kept = db::find_user_mfa(&mut connection, &user).unwrap().unwrap();
    assert_eq!(kept.secret, factor.secret);
    assert_eq!(kept.enabled, factor.enabled);
    assert_eq!(kept.last_step, factor.last_step);
    drop(connection);

    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM mfa_tickets WHERE purpose = 'enroll'"),
        0
    );
    assert!(staging_admin_session(&fixture.pool, "legacy-unverified").is_none());
    assert_session_rejected(&app, "legacy-unverified").await;
    for (token, assurance) in [(&verified, "mfa_verified"), (&other, "password_only")] {
        let session = call(&app, Method::GET, "/api/auth/get-session", None, Some(token)).await;
        assert_session(&session, assurance);
    }
    let login = sign_in(&app, email).await;
    assert_eq!(login.body["mfaRequired"], true);
    assert!(login.token.is_none());
    reset_step(&fixture, email);
    let verified = call(
        &app,
        Method::POST,
        "/api/auth/mfa/verify",
        Some(json!({
            "ticket": "legacy-challenge",
            "code": auth_server::totp_code_at(&kept.secret, chrono::Utc::now().timestamp())
        })),
        None,
    )
    .await;
    assert_session(&verified, "mfa_verified");
    let recovered = call(
        &app,
        Method::POST,
        "/api/auth/mfa/recover",
        Some(json!({ "email": email, "password": "CorrectHorse9", "recoveryCode": recovery[0] })),
        None,
    )
    .await;
    assert_eq!(recovered.status, StatusCode::OK);
    assert_eq!(recovered.body, json!({ "success": true }));
}

#[tokio::test]
async fn mfa_verification_attempts_are_rate_limited() {
    use axum::extract::ConnectInfo;
    use std::net::SocketAddr;
    use std::sync::Arc;

    let fixture = fixture();
    let limit = std::env::var("AUTH_RATE_LIMIT_PER_MINUTE")
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(20);
    let app = app(state(&fixture))
        .layer(axum::middleware::from_fn_with_state(
            Arc::new(auth_server::AuthRateLimiter::new()),
            auth_server::auth_rate_limit,
        ))
        .layer(axum::Extension(ConnectInfo(SocketAddr::from((
            [192, 0, 2, 1],
            1234,
        )))));
    for _ in 0..limit {
        let reply = call(
            &app,
            Method::POST,
            "/api/auth/mfa/verify",
            Some(json!({ "ticket": "unknown", "code": "000000" })),
            None,
        )
        .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    }
    let limited = call(
        &app,
        Method::POST,
        "/api/auth/mfa/verify",
        Some(json!({ "ticket": "unknown", "code": "000000" })),
        None,
    )
    .await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.body["code"], "rate_limited");
    assert!(limited.token.is_none());
    let signup = call(
        &app,
        Method::POST,
        "/api/auth/sign-up",
        Some(json!({})),
        None,
    )
    .await;
    assert_eq!(signup.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(signup.token.is_none());
}

#[tokio::test]
async fn missing_recovery_codes_never_permit_password_only_bypass() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let (session, _) = enroll_account(&app, &fixture, "admin9@example.invalid").await;
    fixture
        .pool
        .get()
        .unwrap()
        .batch_execute("DELETE FROM mfa_recovery_codes;")
        .unwrap();
    let wrong = call(
        &app,
        Method::POST,
        "/api/auth/mfa/recover",
        Some(json!({
            "email": "admin9@example.invalid",
            "password": "CorrectHorse9",
            "recoveryCode": "AAAA-BBBB-CCCC",
        })),
        None,
    )
    .await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    let disable = call(
        &app,
        Method::POST,
        "/api/auth/mfa/disable",
        Some(json!({ "password": "CorrectHorse9" })),
        Some(&session),
    )
    .await;
    assert_eq!(disable.status, StatusCode::NOT_FOUND);
    assert_eq!(
        count(
            &fixture.pool,
            "SELECT COUNT(*) AS count FROM user_mfa WHERE enabled = 1"
        ),
        1
    );
    let login = sign_in(&app, "admin9@example.invalid").await;
    assert_eq!(login.body["mfaRequired"], true);
    assert!(login.token.is_none());
}

async fn staging_admin_login(app: &Router, password: &str) -> Reply {
    call(
        app,
        Method::POST,
        "/api/auth/sign-in/email",
        Some(json!({
            "email": auth_server::STAGING_ADMIN_EMAIL,
            "password": password,
        })),
        None,
    )
    .await
}

fn staging_admin_session(pool: &DbPool, token: &str) -> Option<db::SessionRow> {
    let mut connection = pool.get().unwrap();
    db::find_session_by_token_hash(&mut connection, &auth_server::hash_token(token)).unwrap()
}

fn staging_admin_cookie(reply: &Reply) -> String {
    assert_session(reply, "password_only");
    assert!(reply.body.get("mfaRequired").is_none(), "{}", reply.body);
    reply.token.clone().expect("missing staging session cookie")
}

async fn assert_session_rejected(app: &Router, token: &str) {
    let session = call(app, Method::GET, "/api/auth/get-session", None, Some(token)).await;
    assert_eq!(session.status, StatusCode::OK, "{}", session.body);
    assert_eq!(session.body, Value::Null);
    let me = call(app, Method::GET, "/api/me", None, Some(token)).await;
    assert_eq!(me.status, StatusCode::UNAUTHORIZED, "{}", me.body);
}

fn staging_admin_snapshot(pool: &DbPool) -> [String; 5] {
    use crate::schema::{clinic_members, clinics, profiles, users};

    let mut connection = pool.get().unwrap();
    [
        format!(
            "{:?}",
            users::table.order(users::id).load::<db::User>(&mut *connection).unwrap()
        ),
        format!(
            "{:?}",
            profiles::table.order(profiles::id).load::<db::Profile>(&mut *connection).unwrap()
        ),
        format!(
            "{:?}",
            clinics::table.order(clinics::id).load::<db::Clinic>(&mut *connection).unwrap()
        ),
        format!(
            "{:?}",
            clinic_members::table
                .order((clinic_members::clinic_id, clinic_members::profile_id))
                .load::<db::ClinicMember>(&mut *connection)
                .unwrap()
        ),
        format!(
            "{:?}",
            diesel::sql_query(
                "SELECT json_array(id, actor_id, action, entity, entity_id, metadata_json, at) AS value FROM audit_log ORDER BY id",
            )
            .load::<TextRow>(&mut *connection)
            .unwrap()
            .into_iter()
            .map(|row| row.value)
            .collect::<Vec<_>>()
        ),
    ]
}

fn sole_practice(connection: &mut SqliteConnection, profile_id: &str) -> db::Clinic {
    let [clinic]: [db::Clinic; 1] = db::active_practices(connection, profile_id)
        .unwrap()
        .try_into()
        .unwrap();
    clinic
}

fn staging_admin_identity(pool: &DbPool, email: &str) -> String {
    let mut connection = pool.get().unwrap();
    let user = db::find_user_by_email(&mut connection, email)
        .unwrap()
        .unwrap();
    let profile = db::find_profile_by_auth_user_id(&mut connection, &user.id)
        .unwrap()
        .unwrap();
    let clinic = sole_practice(&mut connection, &profile.id);
    let member = db::find_membership(&mut connection, &clinic.id, &profile.id)
        .unwrap()
        .unwrap();
    format!("{user:?}{profile:?}{member:?}{clinic:?}")
}

async fn staging_admin_password_access_and_rotation() {
    let fixture = fixture();
    let app = app(state(&fixture));
    auth_server::ensure_staging_admin(&fixture.pool)
        .await
        .unwrap();
    let initial = staging_admin_snapshot(&fixture.pool);
    auth_server::ensure_staging_admin(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(staging_admin_snapshot(&fixture.pool), initial);
    let seed_profile = profile_id(&fixture.pool, auth_server::STAGING_ADMIN_EMAIL);
    {
        let mut connection = fixture.pool.get().unwrap();
        let user = db::find_user_by_email(&mut connection, auth_server::STAGING_ADMIN_EMAIL)
            .unwrap()
            .unwrap();
        assert_eq!(user.id, auth_server::STAGING_ADMIN_USER_ID);
        assert_eq!(user.display_name, "Staging Administrator");
        assert_ne!(user.password_hash, "admin");
        assert!(user.password_hash.starts_with("$argon2"));
        let profile = db::find_profile_by_auth_user_id(&mut connection, &user.id)
            .unwrap()
            .unwrap();
        assert_eq!(profile.status, "active");
        assert_eq!(
            uuid::Uuid::parse_str(&profile.id)
                .unwrap()
                .get_version_num(),
            7
        );
        let clinic = sole_practice(&mut connection, &profile.id);
        let member = db::find_membership(&mut connection, &clinic.id, &profile.id)
            .unwrap()
            .unwrap();
        assert_eq!(member.role, "administrator");
        assert_eq!(clinic.name, "Staging Demo Clinic");
        let audit = diesel::sql_query(
            "SELECT metadata_json AS value FROM audit_log WHERE action = 'staging_admin_seed' AND entity = 'profile' AND entity_id = ?",
        )
        .bind::<Text, _>(&seed_profile)
        .load::<TextRow>(&mut *connection)
        .unwrap();
        assert_eq!(audit.len(), 1);
        assert_eq!(
            serde_json::from_str::<Value>(&audit[0].value).unwrap(),
            json!({ "staging": true })
        );
    }
    let login = staging_admin_login(&app, "admin").await;
    let token = staging_admin_cookie(&login);
    assert_eq!(
        staging_admin_session(&fixture.pool, &token)
            .unwrap()
            .mfa_verified,
        0
    );
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM user_mfa"),
        0
    );
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM mfa_tickets"),
        0
    );
    let session = call(
        &app,
        Method::GET,
        "/api/auth/get-session",
        None,
        Some(&token),
    )
    .await;
    assert_eq!(session.status, StatusCode::OK, "{}", session.body);
    assert_eq!(
        session.body["user"]["id"],
        auth_server::STAGING_ADMIN_USER_ID
    );
    assert_eq!(
        session.body["user"]["email"],
        auth_server::STAGING_ADMIN_EMAIL
    );
    assert_eq!(
        session.body["session"]["userId"],
        auth_server::STAGING_ADMIN_USER_ID
    );
    let me = call(&app, Method::GET, "/api/me", None, Some(&token)).await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.body);
    assert_eq!(me.body["role"], "administrator");
    let audit = call(&app, Method::GET, "/api/audit", None, Some(&token)).await;
    assert_eq!(audit.status, StatusCode::OK, "{}", audit.body);
    let status = call(
        &app,
        Method::GET,
        "/api/auth/mfa/status",
        None,
        Some(&token),
    )
    .await;
    assert_eq!(status.status, StatusCode::OK, "{}", status.body);
    assert_eq!(status.body, json!({ "required": false, "enabled": false }));
    let wrong_password = staging_admin_login(&app, "not-admin").await;
    let wrong_email = call(
        &app,
        Method::POST,
        "/api/auth/sign-in/email",
        Some(json!({ "email": "not-admin@example.invalid", "password": "admin" })),
        None,
    )
    .await;
    for rejected in [&wrong_password, &wrong_email] {
        assert_eq!(rejected.status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            rejected.body,
            json!({ "message": "Correo o contraseña incorrectos." })
        );
        assert!(rejected.token.is_none());
    }
    let short_signup = call(
        &app,
        Method::POST,
        "/api/auth/sign-up",
        Some(json!({
            "kind": "clinic", "name": "Not a seed", "email": "short@example.invalid",
            "password": "admin", "clinic_legal_name": "Synthetic", "clinic_id": "SYNTHETIC",
            "address": "Quito", "phone": "+593 2 555 0100"
        })),
        None,
    )
    .await;
    assert_eq!(short_signup.status, StatusCode::BAD_REQUEST);
    assert!(short_signup.token.is_none());
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM users"),
        1
    );
    let rotated = call(
        &app,
        Method::POST,
        "/api/auth/change-password",
        Some(json!({ "currentPassword": "admin", "newPassword": "ChangedHorse9" })),
        Some(&token),
    )
    .await;
    let rotated_token = staging_admin_cookie(&rotated);
    assert_ne!(rotated_token, token);
    assert_eq!(
        staging_admin_session(&fixture.pool, &rotated_token)
            .unwrap()
            .mfa_verified,
        0
    );
    assert_session_rejected(&app, &token).await;
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some(&rotated_token))
            .await
            .status,
        StatusCode::OK
    );
    let changed = staging_admin_snapshot(&fixture.pool);
    auth_server::ensure_staging_admin(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(staging_admin_snapshot(&fixture.pool), changed);
    assert_eq!(
        staging_admin_login(&app, "admin").await.status,
        StatusCode::UNAUTHORIZED
    );
    let fresh = staging_admin_login(&app, "ChangedHorse9").await;
    let fresh_token = staging_admin_cookie(&fresh);
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some(&fresh_token))
            .await
            .status,
        StatusCode::OK
    );
    let signed_out = call(
        &app,
        Method::POST,
        "/api/auth/sign-out",
        Some(json!({})),
        Some(&rotated_token),
    )
    .await;
    assert_eq!(signed_out.status, StatusCode::OK);
    assert!(signed_out.token.is_none());
    assert!(staging_admin_session(&fixture.pool, &rotated_token).is_none());
    assert_session_rejected(&app, &rotated_token).await;
}

async fn staging_admin_isolated_clinic_preserves_existing_accounts() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let existing_email = "existing@example.invalid";
    assert_eq!(
        sign_up(&app, "Existing Administrator", existing_email)
            .await
            .status,
        StatusCode::CREATED
    );
    let existing = staging_admin_identity(&fixture.pool, existing_email);
    auth_server::ensure_staging_admin(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(
        staging_admin_identity(&fixture.pool, existing_email),
        existing
    );
    let provisioned = staging_admin_snapshot(&fixture.pool);
    auth_server::ensure_staging_admin(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(staging_admin_snapshot(&fixture.pool), provisioned);
    for table in ["users", "profiles", "clinics", "clinic_members"] {
        assert_eq!(
            count(
                &fixture.pool,
                &format!("SELECT COUNT(*) AS count FROM {table}")
            ),
            2
        );
    }
    let mut connection = fixture.pool.get().unwrap();
    let seed_profile =
        db::find_profile_by_auth_user_id(&mut connection, auth_server::STAGING_ADMIN_USER_ID)
            .unwrap()
            .unwrap();
    let original_profile =
        db::find_profile_by_auth_user_id(&mut connection, &user_id(&fixture.pool, existing_email))
            .unwrap()
            .unwrap();
    let seed_clinic = sole_practice(&mut connection, &seed_profile.id);
    let original_clinic = sole_practice(&mut connection, &original_profile.id);
    assert_ne!(seed_clinic.id, original_clinic.id);
    drop(connection);
    let token = staging_admin_cookie(&staging_admin_login(&app, "admin").await);
    let me = call(&app, Method::GET, "/api/me", None, Some(&token)).await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.body);
    assert_eq!(me.body["role"], "administrator");
    let cross_clinic = call(
        &app,
        Method::POST,
        "/api/settings/users/role",
        Some(json!({ "profileId": original_profile.id, "role": "secretary" })),
        Some(&token),
    )
    .await;
    assert_eq!(
        cross_clinic.status,
        StatusCode::NOT_FOUND,
        "{}",
        cross_clinic.body
    );
    assert_eq!(
        staging_admin_identity(&fixture.pool, existing_email),
        existing
    );
}

async fn staging_admin_provisioning_conflicts_and_rollback() {
    {
        let fixture = fixture();
        let app = app(state(&fixture));
        let signup = sign_up(
            &app,
            "Unowned Administrator",
            auth_server::STAGING_ADMIN_EMAIL,
        )
        .await;
        assert!(signup.token.is_some());
        let original_id = user_id(&fixture.pool, auth_server::STAGING_ADMIN_EMAIL);
        assert_ne!(original_id, auth_server::STAGING_ADMIN_USER_ID);
        let before = staging_admin_snapshot(&fixture.pool);
        let error = auth_server::ensure_staging_admin(&fixture.pool)
            .await
            .unwrap_err();
        assert!(
            matches!(&error, auth_server::AuthError::Conflict(message) if message == "Staging administrator seed conflicts with existing data.")
        );
        assert_eq!(staging_admin_snapshot(&fixture.pool), before);
        assert_eq!(
            staging_admin_login(&app, "admin").await.status,
            StatusCode::UNAUTHORIZED
        );
        let login = sign_in(&app, auth_server::STAGING_ADMIN_EMAIL).await;
        assert_session(&login, "password_only");
        let confirmed = activate(&app, login.token.as_deref().unwrap()).await;
        let token = confirmed.token.unwrap();
        insert_session(&fixture, &original_id, "unowned-email-unverified", 0);
        assert_session_rejected(&app, "unowned-email-unverified").await;
        let status = call(
            &app,
            Method::GET,
            "/api/auth/mfa/status",
            None,
            Some(&token),
        )
        .await;
        assert_eq!(status.status, StatusCode::OK, "{}", status.body);
        assert_eq!(status.body, json!({ "required": true, "enabled": true }));
        let challenge = sign_in(&app, auth_server::STAGING_ADMIN_EMAIL).await;
        assert_eq!(challenge.body["mfaRequired"], true);
        assert!(!challenge_ticket(&challenge).is_empty());
        assert!(challenge.token.is_none());
    }
    for corruption in [
        "UPDATE users SET email = 'different@example.invalid'",
        "UPDATE users SET email = 'ADMIN@ADMIN.COM'",
        "DELETE FROM profiles",
        "UPDATE profiles SET status = 'disabled'",
        "DELETE FROM clinic_members",
        "UPDATE clinic_members SET status = 'disabled'",
        "UPDATE clinic_members SET role = 'doctor'",
        "UPDATE clinic_members SET clinic_id = 'missing-clinic'",
    ] {
        let fixture = fixture();
        auth_server::ensure_staging_admin(&fixture.pool)
            .await
            .unwrap();
        {
            let mut connection = fixture.pool.get().unwrap();
            connection
                .batch_execute("PRAGMA foreign_keys=OFF;")
                .unwrap();
            connection.batch_execute(corruption).unwrap();
            connection.batch_execute("PRAGMA foreign_keys=ON;").unwrap();
        }
        let before = staging_admin_snapshot(&fixture.pool);
        let error = auth_server::ensure_staging_admin(&fixture.pool)
            .await
            .unwrap_err();
        assert!(
            matches!(&error, auth_server::AuthError::Conflict(message) if message == "Staging administrator seed conflicts with existing data."),
            "{corruption}: {error:?}"
        );
        assert_eq!(
            staging_admin_snapshot(&fixture.pool),
            before,
            "{corruption}"
        );
        if corruption == "UPDATE users SET email = 'different@example.invalid'" {
            let app = app(state(&fixture));
            let login = call(
                &app,
                Method::POST,
                "/api/auth/sign-in/email",
                Some(json!({ "email": "different@example.invalid", "password": "admin" })),
                None,
            )
            .await;
            assert_eq!(login.status, StatusCode::UNAUTHORIZED);
            assert_eq!(login.body, json!({ "message": "Correo o contraseña incorrectos." }));
            assert!(login.token.is_none());
            insert_session(
                &fixture,
                auth_server::STAGING_ADMIN_USER_ID,
                "wrong-seed-email",
                0,
            );
            assert_session_rejected(&app, "wrong-seed-email").await;
        }
    }
    let fixture = fixture();
    let before = staging_admin_snapshot(&fixture.pool);
    {
        let mut connection = fixture.pool.get().unwrap();
        connection
            .batch_execute(
                "CREATE TRIGGER fail_seed_audit BEFORE INSERT ON audit_log WHEN NEW.action = 'staging_admin_seed' BEGIN SELECT RAISE(ABORT, 'seed audit failed'); END;",
            )
            .unwrap();
    }
    assert!(auth_server::ensure_staging_admin(&fixture.pool)
        .await
        .is_err());
    assert_eq!(staging_admin_snapshot(&fixture.pool), before);
    {
        let mut connection = fixture.pool.get().unwrap();
        connection
            .batch_execute("DROP TRIGGER fail_seed_audit;")
            .unwrap();
    }
    auth_server::ensure_staging_admin(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM users"),
        1
    );
}

async fn staging_admin_ordinary_privileged_users_keep_mfa() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let admin_email = "ordinary-admin@example.invalid";
    let (admin, _) = enroll_account(&app, &fixture, admin_email).await;
    let login = sign_in(&app, admin_email).await;
    assert_eq!(login.body["mfaRequired"], true);
    assert!(!challenge_ticket(&login).is_empty());
    assert!(login.token.is_none());
    let doctor_email = "ordinary-doctor@example.invalid";
    let doctor_profile = seed_clinic_staff(&fixture.pool, admin_email, doctor_email, "secretary");
    let promoted = call(
        &app,
        Method::POST,
        "/api/settings/users/role",
        Some(json!({ "profileId": doctor_profile, "role": "doctor" })),
        Some(&admin),
    )
    .await;
    assert_eq!(promoted.status, StatusCode::OK, "{}", promoted.body);
    let login = sign_in(&app, doctor_email).await;
    assert_session(&login, "password_only");
    let doctor = activate(&app, login.token.as_deref().unwrap()).await.token.unwrap();
    let login = sign_in(&app, doctor_email).await;
    assert_eq!(login.body["mfaRequired"], true);
    assert!(!challenge_ticket(&login).is_empty());
    assert!(login.token.is_none());
    for (email, token) in [
        (admin_email, admin.as_str()),
        (doctor_email, doctor.as_str()),
    ] {
        let status = call(&app, Method::GET, "/api/auth/mfa/status", None, Some(token)).await;
        assert_eq!(status.status, StatusCode::OK, "{}", status.body);
        assert_eq!(status.body, json!({ "required": true, "enabled": true }));
        insert_session(&fixture, &user_id(&fixture.pool, email), email, 0);
        assert_session_rejected(&app, email).await;
    }
    let rotated = call(
        &app,
        Method::POST,
        "/api/auth/change-password",
        Some(json!({ "currentPassword": "CorrectHorse9", "newPassword": "ChangedHorse9" })),
        Some(&admin),
    )
    .await;
    assert_eq!(rotated.status, StatusCode::OK, "{}", rotated.body);
    let token = rotated.token.unwrap();
    assert_eq!(
        staging_admin_session(&fixture.pool, &token)
            .unwrap()
            .mfa_verified,
        1
    );
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some(&token))
            .await
            .status,
        StatusCode::OK
    );
}

async fn staging_admin_profile_device_membership_and_expiry_are_enforced() {
    let fixture = fixture();
    let app = app(state(&fixture));
    auth_server::ensure_staging_admin(&fixture.pool)
        .await
        .unwrap();
    let token = staging_admin_cookie(&staging_admin_login(&app, "admin").await);
    {
        let mut connection = fixture.pool.get().unwrap();
        connection
            .batch_execute("UPDATE profiles SET status = 'disabled';")
            .unwrap();
    }
    let session = call(&app, Method::GET, "/api/auth/get-session", None, Some(&token)).await;
    assert_eq!(session.status, StatusCode::OK);
    assert_eq!(session.body, Value::Null);
    for path in ["/api/me", "/api/audit"] {
        assert_eq!(
            call(&app, Method::GET, path, None, Some(&token))
                .await
                .status,
            StatusCode::FORBIDDEN,
            "{path}"
        );
    }
    {
        let mut connection = fixture.pool.get().unwrap();
        connection
            .batch_execute(
                "UPDATE profiles SET status = 'active'; \
                 INSERT INTO devices(id, profile_id, platform, created_at, updated_at) \
                 SELECT 'staging-browser', id, 'web', '2026', '2026' FROM profiles; \
                 UPDATE sessions SET device_id = 'staging-browser';",
            )
            .unwrap();
    }
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some(&token))
            .await
            .status,
        StatusCode::OK
    );
    {
        let mut connection = fixture.pool.get().unwrap();
        connection
            .batch_execute("UPDATE devices SET revoked_at = '2026';")
            .unwrap();
    }
    assert_session_rejected(&app, &token).await;
    assert!(staging_admin_session(&fixture.pool, &token).is_none());
    let expired = staging_admin_cookie(&staging_admin_login(&app, "admin").await);
    {
        let mut connection = fixture.pool.get().unwrap();
        diesel::sql_query(
            "UPDATE sessions SET expires_at = '2000-01-01T00:00:00Z' WHERE token_hash = ?",
        )
        .bind::<Text, _>(auth_server::hash_token(&expired))
        .execute(&mut *connection)
        .unwrap();
    }
    assert_session_rejected(&app, &expired).await;
    assert!(staging_admin_session(&fixture.pool, &expired).is_none());
    let token = staging_admin_cookie(&staging_admin_login(&app, "admin").await);
    {
        let mut connection = fixture.pool.get().unwrap();
        connection
            .batch_execute("DELETE FROM clinic_members;")
            .unwrap();
    }
    assert_eq!(
        call(&app, Method::GET, "/api/audit", None, Some(&token))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
}

async fn staging_admin_complete_challenge(app: &Router, fixture: &Fixture, secret: &str) -> String {
    reset_step(fixture, auth_server::STAGING_ADMIN_EMAIL);
    let login = staging_admin_login(app, "admin").await;
    assert_eq!(login.body["mfaRequired"], true);
    assert!(login.token.is_none());
    let verified = call(
        app,
        Method::POST,
        "/api/auth/mfa/verify",
        Some(json!({
            "ticket": challenge_ticket(&login),
            "code": auth_server::totp_code_at(secret, chrono::Utc::now().timestamp())
        })),
        None,
    )
    .await;
    assert_session(&verified, "mfa_verified");
    verified.token.unwrap()
}

#[tokio::test]
async fn staging_admin_security_boundaries() {
    struct RestoreEnvironment(Option<std::ffi::OsString>);

    impl Drop for RestoreEnvironment {
        fn drop(&mut self) {
            match self.0.take() {
                Some(value) => std::env::set_var("PERSONA_ENV", value),
                None => std::env::remove_var("PERSONA_ENV"),
            }
        }
    }

    let _restore = RestoreEnvironment(std::env::var_os("PERSONA_ENV"));
    let set_environment = |value: Option<&str>| match value {
        Some(value) => std::env::set_var("PERSONA_ENV", value),
        None => std::env::remove_var("PERSONA_ENV"),
    };
    for mode in ["staging", "development"] {
        set_environment(Some(mode));
        assert!(auth_server::staging_admin_enabled());
        staging_admin_password_access_and_rotation().await;
        staging_admin_isolated_clinic_preserves_existing_accounts().await;
        staging_admin_provisioning_conflicts_and_rollback().await;
        staging_admin_ordinary_privileged_users_keep_mfa().await;
        staging_admin_profile_device_membership_and_expiry_are_enforced().await;
    }
    set_environment(Some("staging"));

    let seeded = fixture();
    let app = app(state(&seeded));
    let secret = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
    auth_server::ensure_staging_admin(&seeded.pool)
        .await
        .unwrap();
    {
        let mut connection = seeded.pool.get().unwrap();
        diesel::sql_query(
            "INSERT INTO user_mfa(user_id, secret, enabled, created_at, updated_at) VALUES (?, ?, 1, '2026', '2026')",
        )
        .bind::<Text, _>(auth_server::STAGING_ADMIN_USER_ID)
        .bind::<Text, _>(secret)
        .execute(&mut *connection)
        .unwrap();
    }
    for mode in [
        None,
        Some("production"),
        Some("unknown"),
        Some("Staging"),
        Some("Development"),
    ] {
        set_environment(mode);
        assert!(!auth_server::staging_admin_enabled(), "{mode:?}");
        let empty = fixture();
        let empty_app = self::app(state(&empty));
        let before = staging_admin_snapshot(&empty.pool);
        auth_server::ensure_staging_admin(&empty.pool)
            .await
            .unwrap();
        assert_eq!(staging_admin_snapshot(&empty.pool), before, "{mode:?}");
        let rejected = staging_admin_login(&empty_app, "admin").await;
        assert_eq!(rejected.status, StatusCode::UNAUTHORIZED, "{mode:?}");
        assert_eq!(
            rejected.body,
            json!({ "message": "Correo o contraseña incorrectos." })
        );
        assert!(rejected.token.is_none());
        set_environment(Some("staging"));
        insert_session(&seeded, auth_server::STAGING_ADMIN_USER_ID, "legacy-seed", 0);
        assert_session_rejected(&app, "legacy-seed").await;
        let token = staging_admin_complete_challenge(&app, &seeded, secret).await;
        let status = call(&app, Method::GET, "/api/auth/mfa/status", None, Some(&token)).await;
        assert_eq!(status.status, StatusCode::OK);
        assert_eq!(status.body, json!({ "required": true, "enabled": true }));
        let fresh = staging_admin_complete_challenge(&app, &seeded, secret).await;

        set_environment(mode);
        let before = staging_admin_snapshot(&seeded.pool);
        auth_server::ensure_staging_admin(&seeded.pool)
            .await
            .unwrap();
        assert_eq!(staging_admin_snapshot(&seeded.pool), before, "{mode:?}");
        let rejected = staging_admin_login(&app, "admin").await;
        assert_eq!(rejected.status, StatusCode::UNAUTHORIZED, "{mode:?}");
        assert_eq!(rejected.body, json!({ "message": "Correo o contraseña incorrectos." }));
        assert!(rejected.token.is_none());
        assert_session_rejected(&app, &token).await;
        assert!(staging_admin_session(&seeded.pool, &token).is_none());
        assert_eq!(
            call(&app, Method::GET, "/api/me", None, Some(&fresh)).await.status,
            StatusCode::UNAUTHORIZED,
            "{mode:?}"
        );
        assert!(staging_admin_session(&seeded.pool, &fresh).is_none());
    }
}
