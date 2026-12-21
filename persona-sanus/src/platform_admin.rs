use std::io::{self, IsTerminal, Write};
use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use diesel::prelude::*;
use serde::Deserialize;
use uuid::Uuid;

use crate::auth_server::{
    check_password_hash, cookie_value, generate_secret, hash_password_async, hash_token, new_token,
    totp_step, with_conn, AppState, AuthRateLimiter,
};
use crate::db;
use crate::platform_admin_ui as ui;
use crate::schema::{
    platform_admins as admins, platform_audit as audit, platform_challenges as challenges,
    platform_codes as codes, platform_enrollments as enrollments, platform_sessions as sessions,
};

const CODE_LIFETIME: i64 = 15 * 60;
const FLOW_LIFETIME: i64 = 5 * 60;
const IDLE: i64 = 30 * 60;
const ABSOLUTE: i64 = 8 * 60 * 60;
const FLOW: &str = "persona_platform_flow";
const SESSION: &str = "persona_platform_session";
const SETUP_CODE_ERROR: &str = "El código no es válido o ha expirado.";
const FACTOR_ERROR: &str = "El código del autenticador no es válido o ya se usó.";
const LOGIN_ERROR: &str = "Correo o contraseña incorrectos.";

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn append_audit(conn: &mut SqliteConnection, action: &str, actor: Option<&str>) -> QueryResult<()> {
    diesel::insert_into(audit::table)
        .values((
            audit::id.eq(Uuid::now_v7().to_string()),
            audit::actor_id.eq(actor),
            audit::action.eq(action),
            audit::at.eq(crate::auth_server::now()),
        ))
        .execute(conn)?;
    Ok(())
}

pub(crate) fn run_operator_command(args: &[String]) -> anyhow::Result<()> {
    let recovery = match args {
        [arg] if arg == "--platform-admin-setup" => false,
        [arg] if arg == "--platform-admin-recover" => true,
        _ => anyhow::bail!("Pass exactly one platform administrator command without arguments."),
    };
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        anyhow::bail!("An interactive terminal is required.");
    }
    let mut conn = db::open_existing()?;
    let code = new_token();
    let digest = hash_token(&code);
    db::immediate_transaction(&mut conn, |conn| -> anyhow::Result<()> {
        let actor = admins::table
            .select(admins::id)
            .first::<String>(conn)
            .optional()
            .map_err(|_| {
                anyhow::anyhow!("Platform schema unavailable; start the service first.")
            })?;
        match (recovery, actor.as_deref()) {
            (true, Some(id)) => {
                diesel::update(admins::table.find(id))
                    .set(admins::locked.eq(true))
                    .execute(conn)?;
                diesel::delete(sessions::table).execute(conn)?;
                diesel::delete(challenges::table).execute(conn)?;
            }
            (true, None) => anyhow::bail!("No platform administrator exists."),
            (false, Some(_)) => {
                anyhow::bail!("Platform administrator setup is permanently closed.")
            }
            (false, None) => {}
        }
        let (kind, event) = if recovery {
            ("recovery", "recovery_activated")
        } else {
            ("setup", "setup_activated")
        };
        diesel::delete(codes::table).execute(conn)?;
        diesel::insert_into(codes::table)
            .values((
                codes::slot.eq(1),
                codes::token_hash.eq(&digest),
                codes::kind.eq(kind),
                codes::expires_at.eq(now() + CODE_LIFETIME),
            ))
            .execute(conn)?;
        append_audit(conn, event, actor.as_deref())?;
        Ok(())
    })?;
    let mut terminal = io::stdout().lock();
    writeln!(terminal, "Código: {code}")?;
    terminal.flush()?;
    Ok(())
}

struct BrowserGuard {
    origin: Option<String>,
    secure: bool,
    limiter: AuthRateLimiter,
}

pub(crate) fn router(state: AppState) -> Router {
    let guard = Arc::new(BrowserGuard {
        origin: std::env::var("PUBLIC_BASE_URL")
            .ok()
            .and_then(|value| reqwest::Url::parse(value.trim()).ok())
            .filter(|url| matches!(url.scheme(), "https" | "http"))
            .map(|url| url.origin().ascii_serialization()),
        secure: state.cookie_secure,
        limiter: AuthRateLimiter::new(),
    });
    Router::new()
        .route("/admin/setup", get(setup_page).post(begin_setup))
        .route("/admin/setup/confirm", post(complete_setup))
        .route(
            "/admin/login",
            get(|| async { ui::login(None) }).post(begin_login),
        )
        .route("/admin/login/verify", post(complete_login))
        .route("/admin", get(dashboard))
        .route("/admin/status", get(status))
        .route("/admin/logout", post(logout))
        .layer(DefaultBodyLimit::max(4096))
        .layer(middleware::from_fn_with_state(guard, browser_guard))
        .with_state(state)
}

async fn browser_guard(
    State(guard): State<Arc<BrowserGuard>>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let mut response = if request.method() == Method::POST {
        let peer = request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|peer| peer.0.ip());
        let headers = request.headers();
        let local_origin = || {
            let trusted = peer.is_some_and(crate::client_ip::is_trusted);
            let host = trusted
                .then(|| headers.get("x-forwarded-host"))
                .flatten()
                .or_else(|| headers.get(header::HOST))?
                .to_str()
                .ok()?;
            let scheme = if guard.secure { "https" } else { "http" };
            let url = reqwest::Url::parse(&format!("{scheme}://{host}")).ok()?;
            Some(url.origin().ascii_serialization())
        };
        let expected = guard
            .origin
            .as_deref()
            .map(std::borrow::Cow::Borrowed)
            .or_else(|| local_origin().map(std::borrow::Cow::Owned));
        let actual = headers
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok());
        if actual.is_none() || actual != expected.as_deref() {
            (StatusCode::FORBIDDEN, "Origen no permitido.").into_response()
        } else if request.uri().path() != "/admin/logout"
            && !peer.is_some_and(|peer| {
                guard
                    .limiter
                    .allowed(crate::client_ip::client_ip(peer, headers))
            })
        {
            (
                StatusCode::TOO_MANY_REQUESTS,
                "Demasiadas solicitudes. Intente nuevamente en un minuto.",
            )
                .into_response()
        } else {
            next.run(request).await
        }
    } else {
        next.run(request).await
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn unavailable() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, ui::unavailable()).into_response()
}

fn set_cookie(response: &mut Response, state: &AppState, name: &str, value: &str, max_age: i64) {
    let secure = if state.cookie_secure { "; Secure" } else { "" };
    let cookie = format!(
        "{name}={value}; Path=/admin; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}"
    );
    response.headers_mut().append(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).expect("valid platform cookie"),
    );
}

fn token_digest(headers: &HeaderMap, name: &str) -> Option<String> {
    cookie_value(headers, name)
        .filter(|token| token.len() == 64)
        .map(|token| hash_token(&token))
}

#[derive(Deserialize)]
struct CodeForm {
    #[serde(default)]
    code: String,
}

#[derive(Deserialize)]
struct Credentials {
    #[serde(default)]
    email: String,
    #[serde(default)]
    password: String,
}

#[derive(Deserialize)]
struct EnrollmentForm {
    #[serde(default)]
    email: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    code: String,
}

fn active_code(conn: &mut SqliteConnection, at: i64) -> QueryResult<Option<(String, String, i64)>> {
    codes::table
        .filter(codes::expires_at.gt(at))
        .select((codes::token_hash, codes::kind, codes::expires_at))
        .first(conn)
        .optional()
}

fn setup_state(conn: &mut SqliteConnection) -> QueryResult<(bool, bool)> {
    let admin = admins::table
        .select(admins::locked)
        .first::<bool>(conn)
        .optional()?;
    let armed = active_code(conn, now())?.is_some_and(|(_, kind, _)| match admin {
        None => kind == "setup",
        Some(true) => kind == "recovery",
        Some(false) => false,
    });
    Ok((armed, admin.is_some()))
}

async fn setup_page(State(state): State<AppState>) -> Response {
    match with_conn(&state.pool, |conn| Ok(setup_state(conn)?)).await {
        Ok((armed, sealed)) => ui::setup(armed, sealed, None),
        Err(_) => unavailable(),
    }
}

async fn begin_setup(State(state): State<AppState>, Form(form): Form<CodeForm>) -> Response {
    let code_hash = hash_token(form.code.trim());
    let token = new_token();
    let digest = hash_token(&token);
    let result = with_conn(&state.pool, move |conn| {
        db::immediate_transaction(conn, |conn| {
            let at = now();
            let Some((_, kind, expiry)) =
                active_code(conn, at)?.filter(|(hash, _, _)| hash == &code_hash)
            else {
                return Ok(None);
            };
            let admin = admins::table
                .select(admins::locked)
                .first::<bool>(conn)
                .optional()?;
            let recovery = kind == "recovery";
            if (recovery && admin != Some(true)) || (!recovery && admin.is_some()) {
                return Ok(None);
            }
            let secret = generate_secret();
            let lifetime = FLOW_LIFETIME.min(expiry - at);
            diesel::delete(enrollments::table.filter(enrollments::expires_at.le(at)))
                .execute(conn)?;
            diesel::insert_into(enrollments::table)
                .values((
                    enrollments::token_hash.eq(&digest),
                    enrollments::code_hash.eq(&code_hash),
                    enrollments::secret.eq(&secret),
                    enrollments::expires_at.eq(at + lifetime),
                ))
                .execute(conn)?;
            Ok(Some((secret, recovery, lifetime)))
        })
    })
    .await;
    match result {
        Ok(Some((secret, recovery, lifetime))) => {
            let mut response = ui::enroll(&secret, recovery, None);
            set_cookie(&mut response, &state, FLOW, &token, lifetime);
            response
        }
        Ok(None) => match with_conn(&state.pool, |conn| Ok(setup_state(conn)?)).await {
            Ok((armed, sealed)) => (
                StatusCode::UNAUTHORIZED,
                ui::setup(armed, sealed, Some(SETUP_CODE_ERROR)),
            )
                .into_response(),
            Err(_) => unavailable(),
        },
        Err(_) => unavailable(),
    }
}

fn enrollment(conn: &mut SqliteConnection, digest: &str) -> QueryResult<Option<(String, bool)>> {
    let at = now();
    let Some((code_hash, kind, _)) = active_code(conn, at)? else {
        return Ok(None);
    };
    let secret = enrollments::table
        .find(digest)
        .filter(enrollments::code_hash.eq(code_hash))
        .filter(enrollments::expires_at.gt(at))
        .select(enrollments::secret)
        .first::<String>(conn)
        .optional()?;
    Ok(secret.map(|secret| (secret, kind == "recovery")))
}

fn stale_enrollment() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        ui::setup(false, false, Some(SETUP_CODE_ERROR)),
    )
        .into_response()
}

async fn complete_setup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<EnrollmentForm>,
) -> Response {
    let Some(digest) = token_digest(&headers, FLOW) else {
        return stale_enrollment();
    };
    let result = with_conn(&state.pool, {
        let digest = digest.clone();
        move |conn| Ok(enrollment(conn, &digest)?)
    })
    .await;
    let (secret, recovery) = match result {
        Ok(Some(pending)) => pending,
        Ok(None) => return stale_enrollment(),
        Err(_) => return unavailable(),
    };
    let email = form.email.trim().to_lowercase();
    if (!recovery && !valid_email(&email)) || !(8..=256).contains(&form.password.chars().count()) {
        return (
            StatusCode::BAD_REQUEST,
            ui::enroll(
                &secret,
                recovery,
                Some("Ingrese un correo válido y una contraseña de 8 a 256 caracteres."),
            ),
        )
            .into_response();
    }
    let Some(step) = totp_step(&secret, &form.code) else {
        return (
            StatusCode::UNAUTHORIZED,
            ui::enroll(&secret, recovery, Some(FACTOR_ERROR)),
        )
            .into_response();
    };
    let Ok(password_hash) = hash_password_async(form.password).await else {
        return unavailable();
    };
    let result = with_conn(&state.pool, move |conn| {
        db::immediate_transaction(conn, |conn| {
            if !enrollment(conn, &digest)?
                .is_some_and(|(current, kind)| current == secret && kind == recovery)
                || totp_step(&secret, &form.code) != Some(step)
            {
                return Ok(false);
            }
            let admin = admins::table
                .select((admins::id, admins::locked))
                .first::<(String, bool)>(conn)
                .optional()?;
            let (actor, event) = match (recovery, admin) {
                (false, None) => {
                    let id = Uuid::now_v7().to_string();
                    diesel::insert_into(admins::table)
                        .values((
                            admins::id.eq(&id),
                            admins::email.eq(&email),
                            admins::password_hash.eq(&password_hash),
                            admins::totp_secret.eq(&secret),
                            admins::last_step.eq(step),
                            admins::locked.eq(false),
                        ))
                        .execute(conn)?;
                    (id, "setup_completed")
                }
                (true, Some((id, true))) => {
                    diesel::update(admins::table.find(&id))
                        .set((
                            admins::password_hash.eq(&password_hash),
                            admins::totp_secret.eq(&secret),
                            admins::last_step.eq(step),
                            admins::locked.eq(false),
                        ))
                        .execute(conn)?;
                    (id, "recovery_completed")
                }
                _ => return Ok(false),
            };
            diesel::delete(codes::table).execute(conn)?;
            append_audit(conn, event, Some(&actor))?;
            Ok(true)
        })
    })
    .await;
    match result {
        Ok(true) => {
            let mut response = Redirect::to("/admin/login").into_response();
            set_cookie(&mut response, &state, FLOW, "", 0);
            response
        }
        Ok(false) => stale_enrollment(),
        Err(_) => unavailable(),
    }
}

fn valid_email(email: &str) -> bool {
    email.len() <= 254
        && !email.chars().any(|c| c.is_whitespace() || c.is_control())
        && email.split_once('@').is_some_and(|(name, domain)| {
            !name.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
}

async fn begin_login(State(state): State<AppState>, Form(form): Form<Credentials>) -> Response {
    let email = form.email.trim().to_lowercase();
    let account = with_conn(&state.pool, move |conn| {
        Ok(admins::table
            .filter(admins::email.eq(email))
            .filter(admins::locked.eq(false))
            .select((admins::id, admins::password_hash))
            .first::<(String, String)>(conn)
            .optional()?)
    })
    .await;
    let account = match account {
        Ok(account) => account,
        Err(_) => return unavailable(),
    };
    let password_ok = check_password_hash(
        account.as_ref().map(|(_, hash)| hash.clone()),
        form.password,
    )
    .await;
    let (id, hash) = match (account, password_ok) {
        (Some(account), Ok(true)) => account,
        (_, Ok(_)) => {
            return (StatusCode::UNAUTHORIZED, ui::login(Some(LOGIN_ERROR))).into_response()
        }
        (_, Err(_)) => return unavailable(),
    };
    let token = new_token();
    let digest = hash_token(&token);
    let result = with_conn(&state.pool, move |conn| {
        db::immediate_transaction(conn, |conn| {
            let unchanged = admins::table
                .find(&id)
                .filter(admins::locked.eq(false))
                .filter(admins::password_hash.eq(&hash))
                .select(admins::id)
                .first::<String>(conn)
                .optional()?
                .is_some();
            if !unchanged {
                return Ok(false);
            }
            let at = now();
            diesel::delete(challenges::table.filter(challenges::expires_at.le(at)))
                .execute(conn)?;
            diesel::insert_into(challenges::table)
                .values((
                    challenges::token_hash.eq(&digest),
                    challenges::admin_id.eq(&id),
                    challenges::expires_at.eq(at + FLOW_LIFETIME),
                ))
                .execute(conn)?;
            Ok(true)
        })
    })
    .await;
    match result {
        Ok(true) => {
            let mut response = ui::challenge(None);
            set_cookie(&mut response, &state, FLOW, &token, FLOW_LIFETIME);
            response
        }
        Ok(false) => (StatusCode::UNAUTHORIZED, ui::login(Some(LOGIN_ERROR))).into_response(),
        Err(_) => unavailable(),
    }
}

async fn complete_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CodeForm>,
) -> Response {
    let expired = || {
        (
            StatusCode::UNAUTHORIZED,
            ui::login(Some("Inicie sesión de nuevo.")),
        )
            .into_response()
    };
    let Some(flow) = token_digest(&headers, FLOW) else {
        return expired();
    };
    let token = new_token();
    let digest = hash_token(&token);
    let result = with_conn(&state.pool, move |conn| {
        db::immediate_transaction(conn, |conn| {
            let at = now();
            let Some(id) = challenges::table
                .find(&flow)
                .filter(challenges::expires_at.gt(at))
                .select(challenges::admin_id)
                .first::<String>(conn)
                .optional()?
            else {
                return Ok(None);
            };
            let Some(secret) = admins::table
                .find(&id)
                .filter(admins::locked.eq(false))
                .select(admins::totp_secret)
                .first::<String>(conn)
                .optional()?
            else {
                return Ok(None);
            };
            let Some(step) = totp_step(&secret, &form.code) else {
                return Ok(Some(false));
            };
            if diesel::update(admins::table.find(&id).filter(admins::last_step.lt(step)))
                .set(admins::last_step.eq(step))
                .execute(conn)?
                != 1
            {
                return Ok(Some(false));
            }
            diesel::delete(challenges::table.find(&flow)).execute(conn)?;
            diesel::delete(
                sessions::table.filter(
                    sessions::last_seen_at
                        .le(at - IDLE)
                        .or(sessions::created_at.le(at - ABSOLUTE)),
                ),
            )
            .execute(conn)?;
            diesel::insert_into(sessions::table)
                .values((
                    sessions::token_hash.eq(&digest),
                    sessions::admin_id.eq(&id),
                    sessions::created_at.eq(at),
                    sessions::last_seen_at.eq(at),
                ))
                .execute(conn)?;
            append_audit(conn, "login_succeeded", Some(&id))?;
            Ok(Some(true))
        })
    })
    .await;
    match result {
        Ok(Some(true)) => {
            let mut response = Redirect::to("/admin").into_response();
            set_cookie(&mut response, &state, SESSION, &token, ABSOLUTE);
            set_cookie(&mut response, &state, FLOW, "", 0);
            response
        }
        Ok(Some(false)) => {
            (StatusCode::UNAUTHORIZED, ui::challenge(Some(FACTOR_ERROR))).into_response()
        }
        Ok(None) => expired(),
        Err(_) => unavailable(),
    }
}

fn resolve_session(
    conn: &mut SqliteConnection,
    token_hash: &str,
    at: i64,
) -> QueryResult<Option<(String, i64)>> {
    Ok(sessions::table
        .inner_join(admins::table)
        .filter(sessions::token_hash.eq(token_hash))
        .filter(admins::locked.eq(false))
        .filter(sessions::created_at.gt(at - ABSOLUTE))
        .filter(sessions::last_seen_at.gt(at - IDLE))
        .select((admins::email, sessions::created_at))
        .first::<(String, i64)>(conn)
        .optional()?)
}

async fn dashboard(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(digest) = token_digest(&headers, SESSION) else {
        return Redirect::to("/admin/login").into_response();
    };
    let result = with_conn(&state.pool, move |conn| {
        db::immediate_transaction(conn, |conn| {
            let at = now();
            let Some((email, created)) = resolve_session(conn, &digest, at)? else {
                return Ok(None);
            };
            diesel::update(sessions::table.find(&digest))
                .set(sessions::last_seen_at.eq(at))
                .execute(conn)?;
            Ok(Some((email, IDLE.min(created + ABSOLUTE - at))))
        })
    })
    .await;
    match result {
        Ok(Some((email, remaining))) => ui::dashboard(&email, remaining),
        Ok(None) => Redirect::to("/admin/login").into_response(),
        Err(_) => unavailable(),
    }
}

async fn status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(digest) = token_digest(&headers, SESSION) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    match with_conn(&state.pool, move |conn| {
        Ok(resolve_session(conn, &digest, now())?.is_some())
    })
    .await
    {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => StatusCode::UNAUTHORIZED.into_response(),
        Err(_) => unavailable(),
    }
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(digest) = token_digest(&headers, SESSION) {
        if with_conn(&state.pool, move |conn| {
            Ok(diesel::delete(sessions::table.find(digest)).execute(conn)?)
        })
        .await
        .is_err()
        {
            return unavailable();
        }
    }
    let mut response = Redirect::to("/admin/login").into_response();
    set_cookie(&mut response, &state, SESSION, "", 0);
    response
}
