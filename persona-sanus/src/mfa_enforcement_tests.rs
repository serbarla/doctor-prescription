use std::path::PathBuf;

use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use diesel::connection::SimpleConnection;
use diesel::r2d2::{ConnectionManager, Pool};
use diesel::prelude::*;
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

struct Fixture {
    pool: DbPool,
    path: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.path.display()));
        }
    }
}

fn fixture() -> Fixture {
    let path = std::env::temp_dir().join(format!(
        "persona-mfa-enforcement-{}.sqlite",
        uuid::Uuid::now_v7()
    ));
    let manager =
        ConnectionManager::<SqliteConnection>::new(path.to_string_lossy().into_owned());
    let pool = Pool::builder().max_size(4).build(manager).unwrap();
    {
        let mut connection = pool.get().unwrap();
        connection.batch_execute("PRAGMA foreign_keys=ON;").unwrap();
        connection.run_pending_migrations(db::MIGRATIONS).unwrap();
    }
    Fixture { pool, path }
}

fn state(fixture: &Fixture) -> AppState {
    AppState {
        pool: fixture.pool.clone(),
        cookie_secure: false,
        assets: None,
    }
}

fn app(state: AppState) -> Router {
    let auth = Router::new()
        .route(
            "/api/auth/sign-up/email",
            axum::routing::post(auth_server::sign_up),
        )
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
            "/api/auth/mfa/setup-status",
            axum::routing::post(auth_server::mfa_setup_status),
        )
        .route(
            "/api/auth/mfa/cancel",
            axum::routing::post(auth_server::mfa_cancel),
        )
        .route(
            "/api/auth/mfa/status",
            axum::routing::get(auth_server::mfa_status),
        )
        .with_state(state.clone());
    Router::new()
        .merge(auth)
        .merge(api_server::router(state.clone()))
        .merge(pdf_server::router(state.clone()))
        .merge(sync_server::router(state))
}

struct Reply {
    status: StatusCode,
    body: Value,
    token: Option<String>,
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

async fn call(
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
            body.map(|value| value.to_string())
                .unwrap_or_default(),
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
    }
}

async fn sign_up(app: &Router, name: &str, email: &str) -> Reply {
    call(
        app,
        Method::POST,
        "/api/auth/sign-up/email",
        Some(json!({ "name": name, "email": email, "password": "CorrectHorse9" })),
        None,
    )
    .await
}

async fn sign_in(app: &Router, email: &str) -> Reply {
    call(
        app,
        Method::POST,
        "/api/auth/sign-in/email",
        Some(json!({ "email": email, "password": "CorrectHorse9" })),
        None,
    )
    .await
}

fn setup_ticket(reply: &Reply) -> String {
    reply.body["mfaSetupTicket"]
        .as_str()
        .unwrap_or_else(|| panic!("missing setup ticket: {}", reply.body))
        .to_owned()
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

async fn enroll(app: &Router, ticket: &str) -> String {
    let reply = call(
        app,
        Method::POST,
        "/api/auth/mfa/enroll",
        Some(json!({ "ticket": ticket })),
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    reply.body["secret"].as_str().unwrap().to_owned()
}

async fn confirm(app: &Router, ticket: &str, secret: &str) -> Reply {
    let now = chrono::Utc::now().timestamp();
    call(
        app,
        Method::POST,
        "/api/auth/mfa/confirm",
        Some(json!({ "ticket": ticket, "code": auth_server::totp_code_at(secret, now) })),
        None,
    )
    .await
}

async fn enroll_required(app: &Router, fixture: &Fixture, email: &str) -> (String, Vec<String>) {
    let reply = sign_up(app, "Cuenta", email).await;
    let ticket = setup_ticket(&reply);
    let secret = enroll(app, &ticket).await;
    let reply = confirm(app, &ticket, &secret).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert!(reply.token.is_some());
    let recovery = codes(&reply);
    assert_eq!(recovery.len(), 10);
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

fn count(pool: &DbPool, sql: &str) -> i64 {
    let mut connection = pool.get().unwrap();
    diesel::sql_query(sql)
        .get_result::<CountRow>(&mut *connection)
        .unwrap()
        .count
}

#[tokio::test]
async fn bootstrap_enrollment_blocks_clinical_access_until_confirmed() {
    let fixture = fixture();
    let app = app(state(&fixture));

    let signup = sign_up(&app, "Admin", "admin@example.invalid").await;
    assert_eq!(signup.status, StatusCode::OK);
    assert_eq!(signup.body["mfaSetupRequired"], true);
    assert!(signup.body.get("secret").is_none());
    assert!(signup.token.is_none());
    let ticket = setup_ticket(&signup);
    let admin_id = user_id(&fixture.pool, "admin@example.invalid");
    assert_eq!(count(&fixture.pool, "SELECT COUNT(*) AS count FROM sessions"), 0);

    for path in ["/api/me", "/api/sync/state", "/api/prescriptions/x/pdf"] {
        let reply = call(&app, Method::GET, path, None, Some(&ticket)).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{path}");
    }
    let reply = call(&app, Method::GET, "/api/me", None, None).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);

    let secret = enroll(&app, &ticket).await;
    assert_eq!(secret.len(), 32);
    let confirmed = confirm(&app, &ticket, &secret).await;
    assert_eq!(confirmed.status, StatusCode::OK, "{}", confirmed.body);
    let session = confirmed.token.clone().unwrap();
    assert_ne!(session, ticket);
    assert_eq!(codes(&confirmed).len(), 10);
    assert_eq!(
        count(
            &fixture.pool,
            "SELECT COUNT(*) AS count FROM mfa_tickets WHERE user_id = (SELECT id FROM users WHERE email = 'admin@example.invalid')"
        ),
        0
    );

    let reply = call(&app, Method::GET, "/api/me", None, Some(&session)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(reply.body["role"], "administrator");

    let replay = call(
        &app,
        Method::POST,
        "/api/auth/mfa/confirm",
        Some(json!({ "ticket": ticket, "code": auth_server::totp_code_at(&secret, chrono::Utc::now().timestamp()) })),
        None,
    )
    .await;
    assert_eq!(replay.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM user_mfa WHERE enabled = 1"),
        1
    );
    assert!(!admin_id.is_empty());
}

#[tokio::test]
async fn enrolled_challenge_rotates_session_and_rejects_replay_and_old_sessions() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let (admin_session, _codes) =
        enroll_required(&app, &fixture, "admin2@example.invalid").await;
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
            call(&app, Method::GET, path, None, Some(&ticket)).await.status,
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
    assert_eq!(verified.status, StatusCode::OK, "{}", verified.body);
    let fresh = verified.token.clone().unwrap();
    assert_ne!(fresh, ticket);
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some(&fresh)).await.status,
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
    let second_code = auth_server::totp_code_at(&secret, chrono::Utc::now().timestamp());
    let replay = call(
        &app,
        Method::POST,
        "/api/auth/mfa/verify",
        Some(json!({ "ticket": second_ticket, "code": second_code })),
        None,
    )
    .await;
    assert_eq!(replay.status, StatusCode::UNAUTHORIZED);

    insert_session(&fixture, &admin_id, "legacy-session", 0);
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some("legacy-session")).await.status,
        StatusCode::UNAUTHORIZED
    );
    insert_session(&fixture, &admin_id, "unverified-session", 1);
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some("unverified-session")).await.status,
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
async fn unenrolled_login_is_restricted_and_repeat_enrollment_is_refused() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let signup = sign_up(&app, "Admin", "admin3@example.invalid").await;
    let first_ticket = setup_ticket(&signup);
    let secret = enroll(&app, &first_ticket).await;
    let confirmed = confirm(&app, &first_ticket, &secret).await;
    assert_eq!(confirmed.status, StatusCode::OK);
    let user = user_id(&fixture.pool, "admin3@example.invalid");

    let signin = sign_in(&app, "admin3@example.invalid").await;
    let second = challenge_ticket(&signin);
    assert_eq!(signin.body["mfaRequired"], true);
    assert_ne!(second, first_ticket);

    let existing_secret = {
        let mut connection = fixture.pool.get().unwrap();
        db::find_user_mfa(&mut connection, &user).unwrap().unwrap().secret
    };
    insert_ticket(
        &fixture,
        &user,
        "enroll",
        "enroll-against-enabled",
        "2099-01-01T00:00:00Z",
    );
    let repeated = call(
        &app,
        Method::POST,
        "/api/auth/mfa/enroll",
        Some(json!({ "ticket": "enroll-against-enabled" })),
        None,
    )
    .await;
    assert_eq!(repeated.status, StatusCode::CONFLICT);
    let unchanged = {
        let mut connection = fixture.pool.get().unwrap();
        db::find_user_mfa(&mut connection, &user).unwrap().unwrap().secret
    };
    assert_eq!(existing_secret, unchanged);
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM user_mfa WHERE enabled = 1"),
        1
    );
}

#[tokio::test]
async fn concurrent_challenge_redemption_allows_one_session() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let (session, _) = enroll_required(&app, &fixture, "admin4@example.invalid").await;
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
        db::find_user_mfa(&mut connection, &user).unwrap().unwrap().secret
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
    let successes = [&first, &second]
        .iter()
        .filter(|reply| reply.status == StatusCode::OK)
        .count();
    assert_eq!(successes, 1, "{} {}", first.status, second.status);
    assert_eq!(
        [&first, &second]
            .iter()
            .filter(|reply| reply.token.is_some())
            .count(),
        1
    );
}

#[tokio::test]
async fn recovery_code_is_single_use_and_forces_reenrollment() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let (session, recovery) = enroll_required(&app, &fixture, "admin5@example.invalid").await;
    let user = user_id(&fixture.pool, "admin5@example.invalid");

    let recovered = call(
        &app,
        Method::POST,
        "/api/auth/mfa/recover",
        Some(json!({
            "email": "admin5@example.invalid",
            "password": "CorrectHorse9",
            "recoveryCode": recovery[0],
        })),
        None,
    )
    .await;
    assert_eq!(recovered.status, StatusCode::OK, "{}", recovered.body);
    assert_eq!(recovered.body["mfaSetupRequired"], true);
    assert!(recovered.token.is_none());
    let setup = setup_ticket(&recovered);
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some(&session)).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM user_mfa"),
        0
    );
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM sessions"),
        0
    );

    let reused = call(
        &app,
        Method::POST,
        "/api/auth/mfa/recover",
        Some(json!({
            "email": "admin5@example.invalid",
            "password": "CorrectHorse9",
            "recoveryCode": recovery[0],
        })),
        None,
    )
    .await;
    assert_eq!(reused.status, StatusCode::UNAUTHORIZED);

    let signin = sign_in(&app, "admin5@example.invalid").await;
    assert_eq!(signin.body["mfaSetupRequired"], true);
    assert!(signin.token.is_none());

    let secret = enroll(&app, &setup).await;
    let confirmed = confirm(&app, &setup, &secret).await;
    assert_eq!(confirmed.status, StatusCode::OK);
    reset_step(&fixture, "admin5@example.invalid");
    let new_codes = codes(&confirmed);
    assert_eq!(new_codes.len(), 10);

    let regenerated = call(
        &app,
        Method::POST,
        "/api/auth/mfa/recovery-codes",
        Some(json!({})),
        confirmed.token.as_deref(),
    )
    .await;
    assert_eq!(regenerated.status, StatusCode::OK);
    let newer = codes(&regenerated);
    assert_eq!(newer.len(), 10);
    assert_ne!(new_codes[0], newer[0]);

    let old_code = call(
        &app,
        Method::POST,
        "/api/auth/mfa/recover",
        Some(json!({
            "email": "admin5@example.invalid",
            "password": "CorrectHorse9",
            "recoveryCode": new_codes[1],
        })),
        None,
    )
    .await;
    assert_eq!(old_code.status, StatusCode::UNAUTHORIZED);
    let current_code = call(
        &app,
        Method::POST,
        "/api/auth/mfa/recover",
        Some(json!({
            "email": "admin5@example.invalid",
            "password": "CorrectHorse9",
            "recoveryCode": newer[0],
        })),
        None,
    )
    .await;
    assert_eq!(current_code.status, StatusCode::OK);
    assert!(user.is_empty() == false);
}

#[tokio::test]
async fn role_changes_revoke_sessions_and_require_new_mfa_or_enrollment() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let (admin, _) = enroll_required(&app, &fixture, "admin6@example.invalid").await;

    let secretary_signup = sign_up(&app, "Secretary", "secretary6@example.invalid").await;
    let secretary_session = secretary_signup.token.unwrap();
    let secretary_profile = profile_id(&fixture.pool, "secretary6@example.invalid");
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
        call(&app, Method::GET, "/api/me", None, Some(&secretary_session)).await.status,
        StatusCode::UNAUTHORIZED
    );

    let secretary_login = sign_in(&app, "secretary6@example.invalid").await;
    assert_eq!(secretary_login.status, StatusCode::OK);
    let secretary_session = secretary_login.token.unwrap();
    assert_eq!(
        call(&app, Method::GET, "/api/me", None, Some(&secretary_session)).await.status,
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
        call(&app, Method::GET, "/api/me", None, Some(&secretary_session)).await.status,
        StatusCode::UNAUTHORIZED
    );
    let doctor_login = sign_in(&app, "secretary6@example.invalid").await;
    assert_eq!(doctor_login.body["mfaSetupRequired"], true);
    let doctor_ticket = setup_ticket(&doctor_login);
    let secret = enroll(&app, &doctor_ticket).await;
    let confirmed = confirm(&app, &doctor_ticket, &secret).await;
    assert_eq!(confirmed.status, StatusCode::OK);
    let doctor_session = confirmed.token.unwrap();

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
        call(&app, Method::GET, "/api/me", None, Some(&doctor_session)).await.status,
        StatusCode::UNAUTHORIZED
    );
    let nursing_login = sign_in(&app, "secretary6@example.invalid").await;
    assert_eq!(nursing_login.status, StatusCode::OK);
    assert!(nursing_login.token.is_some());
}

#[tokio::test]
async fn secrets_and_tickets_do_not_reach_audit_or_ordinary_responses() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let signup = sign_up(&app, "Admin", "admin7@example.invalid").await;
    assert!(!signup.body.to_string().contains("secret"));
    let ticket = setup_ticket(&signup);
    let enroll_reply = call(
        &app,
        Method::POST,
        "/api/auth/mfa/enroll",
        Some(json!({ "ticket": ticket })),
        None,
    )
    .await;
    let secret = enroll_reply.body["secret"].as_str().unwrap().to_owned();
    assert!(!enroll_reply.body.to_string().contains("recoveryCodes"));
    let confirmed = confirm(&app, &ticket, &secret).await;
    let recovery = codes(&confirmed);
    let session = confirmed.token.unwrap();
    let me = call(&app, Method::GET, "/api/me", None, Some(&session)).await;
    for sensitive in [&secret, &ticket] {
        assert!(!me.body.to_string().contains(sensitive));
    }
    assert!(!me.body.to_string().contains(&recovery[0]));
    let mut connection = fixture.pool.get().unwrap();
    let rows = diesel::sql_query(
        "SELECT metadata_json AS value FROM audit_log WHERE metadata_json IS NOT NULL",
    )
    .load::<TextRow>(&mut *connection)
    .unwrap();
    for row in rows {
        assert!(!row.value.contains(&secret));
        assert!(!row.value.contains(&ticket));
        for code in &recovery {
            assert!(!row.value.contains(code));
        }
    }
}

#[tokio::test]
async fn operator_recovery_requires_approval_and_rolls_back_failures() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let (session, _) = enroll_required(&app, &fixture, "admin8@example.invalid").await;
    let user = user_id(&fixture.pool, "admin8@example.invalid");
    insert_ticket(
        &fixture,
        &user,
        "challenge",
        "pending-ticket",
        "2099-01-01T00:00:00Z",
    );
    let mut connection = fixture.pool.get().unwrap();

    let bad = auth_server::operator_recover(&mut connection, &user, "", "APP-1", "2026");
    assert!(bad.is_err());
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM user_mfa"),
        1
    );

    let missing = auth_server::operator_recover(
        &mut connection,
        "missing-user",
        "operator",
        "APP-1",
        "2026",
    );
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

    auth_server::operator_recover(&mut connection, &user, "operator", "APP-3", "2026").unwrap();
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM user_mfa"),
        0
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

    let login = sign_in(&app, "admin8@example.invalid").await;
    assert_eq!(login.body["mfaSetupRequired"], true);
    assert!(login.token.is_none());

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
async fn migration_retains_enabled_factors_and_revokes_legacy_privileged_sessions() {
    let fixture = fixture();
    let mut connection = fixture.pool.get().unwrap();
    connection
        .batch_execute(
            "INSERT INTO users(id,email,password_hash,display_name,created_at,updated_at) VALUES \
             ('doctor','doctor@example.invalid','x','Doctor','2026','2026'),\
             ('admin','admin@example.invalid','x','Admin','2026','2026'),\
             ('nurse','nurse@example.invalid','x','Nurse','2026','2026');\
             INSERT INTO profiles(id,auth_user_id,display_name,created_at,updated_at) SELECT id,id,display_name,'2026','2026' FROM users;\
             INSERT INTO clinics(id,name,server_retention_until,created_at,updated_at) VALUES ('c','Clinic','2099','2026','2026');\
             INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at) VALUES \
             ('c','doctor','doctor','2026','2026'),('c','admin','administrator','2026','2026'),('c','nurse','nursing','2026','2026');\
             INSERT INTO user_mfa(user_id,secret,enabled,created_at,updated_at) VALUES ('doctor','KEEPSECRET',1,'2026','2026');",
        )
        .unwrap();
    connection.revert_last_migration(db::MIGRATIONS).unwrap();
    connection
        .batch_execute(
            "INSERT INTO sessions(id,token_hash,user_id,expires_at,created_at,mfa_pending) VALUES \
             ('doctor-session','h1','doctor','2099','2026',0),\
             ('admin-session','h2','admin','2099','2026',0),\
             ('nurse-session','h3','nurse','2099','2026',0);",
        )
        .unwrap();
    connection.run_pending_migrations(db::MIGRATIONS).unwrap();
    drop(connection);

    let mut connection = fixture.pool.get().unwrap();
    let kept = diesel::sql_query(
        "SELECT secret AS value FROM user_mfa WHERE user_id = 'doctor'",
    )
    .load::<TextRow>(&mut *connection)
    .unwrap();
    assert_eq!(kept[0].value, "KEEPSECRET");
    let disabled = diesel::sql_query("SELECT COUNT(*) AS count FROM sessions WHERE user_id IN ('doctor','admin')")
        .get_result::<CountRow>(&mut *connection)
        .unwrap();
    assert_eq!(disabled.count, 0);
    assert!(db::find_session_by_token_hash(&mut connection, "h3")
        .unwrap()
        .is_some());
    assert!(db::find_session_by_token_hash(&mut connection, "h1")
        .unwrap()
        .is_none());
    assert!(db::find_session_by_token_hash(&mut connection, "h2")
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn missing_recovery_codes_never_permit_password_only_bypass() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let (_session, recovery) = enroll_required(&app, &fixture, "admin9@example.invalid").await;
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
        None,
    )
    .await;
    assert_eq!(disable.status, StatusCode::NOT_FOUND);
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM user_mfa WHERE enabled = 1"),
        1
    );
    assert!(!recovery.is_empty());
}
