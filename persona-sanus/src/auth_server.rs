use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use argon2::password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier};
use argon2::Argon2;
use axum::body::Body;
use axum::extract::{rejection::JsonRejection, ConnectInfo, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{Duration as ChronoDuration, NaiveDate, SecondsFormat, Utc};
use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::assets::AssetStorage;
use crate::db::{self, DbPool, NewSession, NewUser};
use crate::service::{self, Registration, RegistrationKind, Role};

pub(crate) const SESSION_COOKIE: &str = "persona_session";
pub(crate) const STAGING_ADMIN_USER_ID: &str = "019ad8f0-0000-7000-8000-000000000001";
pub(crate) const STAGING_ADMIN_EMAIL: &str = "admin@admin.com";
const SESSION_DAYS: i64 = 30;
const MFA_TICKET_MINUTES: i64 = 5;
const TOTP_PERIOD_SECS: i64 = 30;
const RECOVERY_CODE_COUNT: usize = 10;
const TICKET_PURPOSE_CHALLENGE: &str = "challenge";
const TICKET_PURPOSE_ENROLL: &str = "enroll";
const INVALID_PASSWORD: &str = "Correo o contraseña incorrectos.";
const INVALID_TICKET: &str = "El código de verificación no es válido o ha expirado.";
const INVALID_RECOVERY: &str =
    "El correo, la contraseña o el código de recuperación no son válidos.";

static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| {
    Argon2::default()
        .hash_password(b"persona-sanus-dummy-credential")
        .map(|hash| hash.to_string())
        .unwrap_or_default()
});

pub(crate) fn staging_admin_enabled() -> bool {
    matches!(
        std::env::var("PERSONA_ENV").ok().as_deref(),
        Some("staging" | "development")
    )
}

fn is_staging_admin(user: &db::User) -> bool {
    user.id == STAGING_ADMIN_USER_ID && user.email == STAGING_ADMIN_EMAIL
}

pub(crate) fn login_allowed(user: &db::User) -> bool {
    user.id != STAGING_ADMIN_USER_ID || (is_staging_admin(user) && staging_admin_enabled())
}

fn staging_admin_conflict() -> AuthError {
    AuthError::Conflict("Staging administrator seed conflicts with existing data.".to_owned())
}

fn staging_admin_exists(connection: &mut SqliteConnection) -> Result<bool, AuthError> {
    let Some(user) = db::find_user_by_id(connection, STAGING_ADMIN_USER_ID)? else {
        if db::find_user_by_email(connection, STAGING_ADMIN_EMAIL)?.is_some() {
            return Err(staging_admin_conflict());
        }
        return Ok(false);
    };
    if !is_staging_admin(&user) {
        return Err(staging_admin_conflict());
    }
    let profile = db::find_profile_by_auth_user_id(connection, &user.id)?
        .filter(|profile| profile.status == "active")
        .ok_or_else(staging_admin_conflict)?;
    let practices = db::active_practices(connection, &profile.id)?;
    let [clinic] = practices.as_slice() else {
        return Err(staging_admin_conflict());
    };
    db::find_membership(connection, &clinic.id, &profile.id)?
        .filter(|member| member.role == Role::Administrator.as_str())
        .ok_or_else(staging_admin_conflict)?;
    Ok(true)
}

pub(crate) async fn ensure_staging_admin(pool: &DbPool) -> Result<(), AuthError> {
    if !staging_admin_enabled() {
        return Ok(());
    }
    if with_conn(pool, |connection| {
        db::immediate_transaction(connection, staging_admin_exists)
    })
    .await?
    {
        return Ok(());
    }
    let password_hash = hash_password_async("admin".to_owned()).await?;
    with_conn(pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            if staging_admin_exists(connection)? {
                return Ok(());
            }
            let at = now();
            let profile_id = Uuid::now_v7().to_string();
            let display_name = "Staging Administrator";
            db::insert_user(
                connection,
                &db::NewUser {
                    id: STAGING_ADMIN_USER_ID,
                    email: STAGING_ADMIN_EMAIL,
                    password_hash: &password_hash,
                    display_name,
                    created_at: &at,
                    updated_at: &at,
                },
            )?;
            db::insert_profile(
                connection,
                &db::NewProfile {
                    id: &profile_id,
                    auth_user_id: STAGING_ADMIN_USER_ID,
                    display_name,
                    status: "active",
                    created_at: &at,
                    updated_at: &at,
                    created_by: None,
                },
            )?;
            let clinic_id =
                service::create_clinic(connection, &profile_id, "Staging Demo Clinic", None, &at)?;
            db::insert_clinic_member(
                connection,
                &db::NewClinicMember {
                    clinic_id: &clinic_id,
                    profile_id: &profile_id,
                    role: Role::Administrator.as_str(),
                    created_at: &at,
                    updated_at: &at,
                    created_by: None,
                },
                false,
            )?;
            service::record_audit(
                connection,
                Some(&profile_id),
                "staging_admin_seed",
                "profile",
                &profile_id,
                Some(json!({ "staging": true })),
                &at,
            )?;
            Ok(())
        })
    })
    .await
}

#[derive(Debug, Clone)]
pub struct AppState {
    pub pool: DbPool,
    pub cookie_secure: bool,
    pub assets: Option<Arc<AssetStorage>>,
}

#[derive(Debug, Deserialize)]
pub struct SignInRequest {
    email: String,
    password: String,
}

#[derive(Debug, Deserialize)]
pub struct MfaVerifyRequest {
    ticket: String,
    code: String,
}

#[derive(Debug, Deserialize)]
pub struct MfaEnrollRequest {
    password: String,
}

#[derive(Debug, Deserialize)]
pub struct MfaTicketRequest {
    ticket: String,
}

#[derive(Debug, Deserialize)]
pub struct MfaTicketCodeRequest {
    ticket: String,
    code: String,
}

#[derive(Debug, Deserialize)]
pub struct MfaRecoverRequest {
    email: String,
    password: String,
    #[serde(alias = "recoveryCode")]
    recovery_code: String,
}

#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    #[serde(alias = "currentPassword")]
    current_password: String,
    #[serde(alias = "newPassword")]
    new_password: String,
}

#[derive(Debug)]
pub enum AuthError {
    BadRequest(String),
    Validation(HashMap<&'static str, &'static str>),
    EmailInUse,
    Conflict(String),
    DraftConflict(Box<crate::service::PrescriptionDetail>),
    Unauthorized(String),
    Forbidden(String),
    NotFound(String),
    Unprocessable(String),
    DuplicateNationalId,
    ImageQuotaExceeded,
    AssetInUse,
    TooLarge(String),
    UnsupportedMedia(String),
    StorageUnavailable(String),
    UnacknowledgedWarnings(Vec<String>),
    RateLimited,
    Internal,
}

impl IntoResponse for AuthError {
    fn into_response(self) -> Response {
        let (status, body) = match self {
            Self::BadRequest(message) => (StatusCode::BAD_REQUEST, json!({ "message": message })),
            Self::Validation(fields) => (
                StatusCode::BAD_REQUEST,
                json!({ "error": { "code": "validation_error", "fields": fields } }),
            ),
            Self::EmailInUse => (
                StatusCode::CONFLICT,
                json!({
                    "error": {
                        "code": "email_in_use",
                        "message": "Este correo ya está registrado.",
                    },
                }),
            ),
            Self::Conflict(message) => (StatusCode::CONFLICT, json!({ "message": message })),
            Self::DraftConflict(current) => (
                StatusCode::CONFLICT,
                json!({
                    "code": "draft_conflict",
                    "message": "La receta cambió en otro dispositivo. Revisa ambas versiones antes de continuar.",
                    "current": crate::api_server::prescription_detail_json(&current),
                }),
            ),
            Self::Unauthorized(message) => {
                (StatusCode::UNAUTHORIZED, json!({ "message": message }))
            }
            Self::Forbidden(message) => (StatusCode::FORBIDDEN, json!({ "message": message })),
            Self::NotFound(message) => (StatusCode::NOT_FOUND, json!({ "message": message })),
            Self::Unprocessable(message) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({ "message": message }),
            ),
            Self::DuplicateNationalId => (
                StatusCode::CONFLICT,
                json!({
                    "code": "duplicate_national_id",
                    "message": "Ya existe un paciente con esta cédula.",
                }),
            ),
            Self::ImageQuotaExceeded => (
                StatusCode::CONFLICT,
                json!({
                    "code": "image_quota_exceeded",
                    "message": "La biblioteca de la clínica ya tiene su imagen. Elimínala antes de subir otra.",
                }),
            ),
            Self::AssetInUse => (
                StatusCode::CONFLICT,
                json!({
                    "code": "asset_in_use",
                    "message": "La imagen está fijada por una versión publicada o una receta retenida.",
                }),
            ),
            Self::TooLarge(message) => (
                StatusCode::PAYLOAD_TOO_LARGE,
                json!({ "code": "image_too_large", "message": message }),
            ),
            Self::UnsupportedMedia(message) => (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                json!({ "code": "unsupported_media_type", "message": message }),
            ),
            Self::StorageUnavailable(message) => (
                StatusCode::SERVICE_UNAVAILABLE,
                json!({ "code": "storage_unavailable", "message": message }),
            ),
            Self::UnacknowledgedWarnings(keys) => (
                StatusCode::CONFLICT,
                json!({
                    "code": "unacknowledged_warnings",
                    "message": "La plantilla tiene variables desconocidas.",
                    "unknownKeys": keys,
                }),
            ),
            Self::RateLimited => (
                StatusCode::TOO_MANY_REQUESTS,
                json!({
                    "code": "rate_limited",
                    "message": "Demasiadas solicitudes. Inténtalo de nuevo en un minuto.",
                }),
            ),
            Self::Internal => (
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "message": "No se pudo iniciar la sesión." }),
            ),
        };
        (status, Json(body)).into_response()
    }
}

impl From<diesel::result::Error> for AuthError {
    fn from(error: diesel::result::Error) -> Self {
        match error {
            diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::UniqueViolation,
                _,
            ) => Self::Conflict("Ya existe una cuenta con este correo.".to_owned()),
            _ => Self::Internal,
        }
    }
}

impl From<diesel::r2d2::PoolError> for AuthError {
    fn from(_: diesel::r2d2::PoolError) -> Self {
        Self::Internal
    }
}

pub struct AuthRateLimiter {
    limit: u32,
    windows: Mutex<HashMap<IpAddr, VecDeque<Instant>>>,
}

impl AuthRateLimiter {
    pub fn new() -> Self {
        let limit = std::env::var("AUTH_RATE_LIMIT_PER_MINUTE")
            .ok()
            .and_then(|value| value.trim().parse::<u32>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(20);
        Self {
            limit,
            windows: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn allowed(&self, ip: IpAddr) -> bool {
        let now = Instant::now();
        let cutoff = now - Duration::from_secs(60);
        let mut windows = self
            .windows
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        crate::client_ip::admit(&mut windows, ip, now, cutoff, self.limit)
    }
}

pub async fn auth_rate_limit(
    State(limiter): State<Arc<AuthRateLimiter>>,
    ConnectInfo(connect): ConnectInfo<SocketAddr>,
    request: Request<Body>,
    next: Next,
) -> Response {
    if !request.uri().path().starts_with("/api/auth/") || request.method() != Method::POST {
        return next.run(request).await;
    }
    let ip = crate::client_ip::client_ip(connect.ip(), request.headers());
    if limiter.allowed(ip) {
        return next.run(request).await;
    }
    AuthError::RateLimited.into_response()
}

async fn audit_auth(
    pool: &DbPool,
    actor_id: Option<String>,
    action: &str,
    entity_id: &str,
    metadata: Value,
) {
    let pool = pool.clone();
    let action = action.to_owned();
    let entity_id = entity_id.to_owned();
    let at = now();
    let _ = with_conn(&pool, move |connection| {
        service::record_audit(
            connection,
            actor_id.as_deref(),
            &action,
            "auth",
            &entity_id,
            Some(metadata),
            &at,
        )
    })
    .await;
}

async fn actor_profile_id(pool: &DbPool, user_id: &str) -> Option<String> {
    let user_id = user_id.to_owned();
    with_conn(pool, move |connection| {
        Ok(db::find_profile_by_auth_user_id(connection, &user_id)?.map(|profile| profile.id))
    })
    .await
    .ok()
    .flatten()
}

struct RegistrationFields {
    input: Map<String, Value>,
    errors: HashMap<&'static str, &'static str>,
}

impl RegistrationFields {
    fn new(request: Result<Json<Value>, JsonRejection>) -> Result<Self, AuthError> {
        let Ok(Json(Value::Object(input))) = request else {
            return Err(AuthError::Validation(HashMap::from([(
                "body",
                "Envía los datos del formulario en formato JSON.",
            )])));
        };
        Ok(Self { input, errors: HashMap::new() })
    }

    fn field(
        &mut self,
        key: &'static str,
        message: &'static str,
        valid: impl FnOnce(&str) -> bool,
    ) -> String {
        let value = match self.input.remove(key) {
            Some(Value::String(value)) if key == "password" => value,
            Some(Value::String(value)) if value.trim().len() == value.len() => value,
            Some(Value::String(value)) => value.trim().to_owned(),
            _ => String::new(),
        };
        if !valid(&value) {
            self.errors.insert(key, message);
        }
        value
    }

    fn registration(mut self) -> Result<Registration, AuthError> {
        let kind = self.field("kind", "Elige paciente, médico independiente o clínica.", |kind| {
            matches!(kind, "patient" | "solo_doctor" | "clinic")
        });
        let phone = self.field("phone", "Ingresa un número de teléfono válido.", |value| {
            value.len() <= 40
                && (7..=15).contains(&value.bytes().filter(u8::is_ascii_digit).count())
                && value.strip_prefix('+').unwrap_or(value).bytes().all(|byte| {
                    byte.is_ascii_digit() || matches!(byte, b' ' | b'-' | b'(' | b')' | b'.')
                })
        });
        let cedula = if matches!(kind.as_str(), "patient" | "solo_doctor") {
            self.field("cedula", "Ingresa los 10 dígitos de la cédula.", |value| {
                value.len() == 10 && value.bytes().all(|byte| byte.is_ascii_digit())
            })
        } else {
            String::new()
        };
        let details = match kind.as_str() {
            "patient" => Some(RegistrationKind::Patient {
                cedula,
                birth_date: self.field(
                    "birth_date",
                    "Ingresa una fecha de nacimiento válida en formato AAAA-MM-DD.",
                    valid_birth_date,
                ),
            }),
            "solo_doctor" => Some(RegistrationKind::SoloDoctor {
                cedula,
                license: self.field(
                    "medical_license_number",
                    "Ingresa el número de registro profesional (máximo 80 caracteres).",
                    valid_registration_identifier,
                ),
                specialty: self.field(
                    "specialty",
                    "Ingresa tu especialidad (máximo 120 caracteres).",
                    |value| valid_registration_text(value, 120),
                ),
            }),
            "clinic" => Some(RegistrationKind::Clinic {
                legal_name: self.field(
                    "clinic_legal_name",
                    "Ingresa el nombre legal de la clínica (máximo 150 caracteres).",
                    |value| valid_registration_text(value, 150),
                ),
                identifier: self.field(
                    "clinic_id",
                    "Ingresa el identificador de la clínica (máximo 80 caracteres).",
                    valid_registration_identifier,
                ),
                address: self.field(
                    "address",
                    "Ingresa la dirección de la clínica (máximo 200 caracteres).",
                    |value| valid_registration_text(value, 200),
                ),
            }),
            _ => None,
        };
        if details.is_some() && !self.input.is_empty() {
            self.errors.insert("body", "Envía solo los campos de este tipo de cuenta.");
        }
        match details {
            Some(kind) if self.errors.is_empty() => Ok(Registration { kind, phone }),
            _ => Err(AuthError::Validation(self.errors)),
        }
    }
}

fn valid_registration_text(value: &str, max: usize) -> bool {
    !value.is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn valid_registration_identifier(value: &str) -> bool {
    valid_registration_text(value, 80) && value.chars().any(char::is_alphanumeric)
}

fn valid_birth_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes.iter().enumerate().all(|(i, byte)| i == 4 || i == 7 || byte.is_ascii_digit())
        && !value.starts_with("0000")
        && NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .is_ok_and(|date| date <= Utc::now().date_naive())
}

fn valid_registration_email(value: &str) -> bool {
    valid_registration_text(value, 254)
        && !value.chars().any(char::is_whitespace)
        && value.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
}

pub async fn sign_up(
    State(state): State<AppState>,
    request: Result<Json<Value>, JsonRejection>,
) -> Result<Response, AuthError> {
    let mut fields = RegistrationFields::new(request)?;
    let name = fields.field("name", "Ingresa tu nombre (máximo 120 caracteres).", |value| {
        valid_registration_text(value, 120)
    });
    let email = fields.field("email", "Ingresa un correo válido.", valid_registration_email)
        .to_lowercase();
    let password = fields.field(
        "password",
        "La contraseña debe tener al menos 8 caracteres y no puede contener solo espacios.",
        |value| value.chars().count() >= 8 && value.chars().any(|c| !c.is_whitespace()),
    );
    let registration = fields.registration()?;
    let password_hash = hash_password_async(password).await?;
    let (session, body) = with_conn(&state.pool, move |connection| {
        let id = Uuid::now_v7().to_string();
        let at = now();
        let session = db::immediate_transaction(connection, |connection| {
            service::register_user(
                connection,
                &NewUser {
                    id: &id,
                    email: &email,
                    password_hash: &password_hash,
                    display_name: &name,
                    created_at: &at,
                    updated_at: &at,
                },
                &registration,
            )
            .map_err(|error| match error {
                AuthError::EmailInUse => error,
                _ => AuthError::Internal,
            })?;
            insert_session_token(connection, &id, None, false, &at)
                .map_err(|_| AuthError::Internal)
        })?;
        Ok((session, registration_json(&id, &name, &email, &registration, true)))
    })
    .await?;

    let mut response = json_no_store(body);
    *response.status_mut() = StatusCode::CREATED;
    add_cookie(&mut response, session_cookie(&session.token, state.cookie_secure));
    Ok(response)
}

pub async fn onboard(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Result<Json<Value>, JsonRejection>,
) -> Result<Response, AuthError> {
    let token_hash = require_session_cookie(&headers)?;
    let registration = RegistrationFields::new(request)?.registration()?;
    let body = with_conn(&state.pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let at = now();
            let (session, user, profile) = require_live_session(connection, &token_hash, &at)?;
            if let Some(clinic_id) =
                service::onboard_user(connection, &user, &profile, &registration, &at)?
            {
                db::set_session_practice(connection, &session.id, Some(&clinic_id))?;
            }
            Ok(registration_json(
                &user.id,
                &user.display_name,
                &user.email,
                &registration,
                session.mfa_verified == 0,
            ))
        })
    })
    .await?;
    Ok(json_no_store(body))
}

fn registration_json(
    id: &str,
    name: &str,
    email: &str,
    registration: &Registration,
    mfa_enrollment_optional: bool,
) -> Value {
    json!({
        "user": { "id": id, "name": name, "email": email },
        "kind": registration.kind(),
        "mfa_enrollment_optional": mfa_enrollment_optional,
    })
}

pub async fn sign_in(
    State(state): State<AppState>,
    Json(request): Json<SignInRequest>,
) -> Result<Response, AuthError> {
    let email = request.email.trim().to_lowercase();
    let email_lookup = email.clone();
    let user = with_conn(&state.pool, move |connection| {
        db::find_user_by_email(connection, &email_lookup).map_err(AuthError::from)
    })
    .await?;

    let Some(user) = user else {
        let _ = tokio::task::spawn_blocking(|| {
            verify_password(&DUMMY_HASH, "persona-sanus-dummy-attempt")
        })
        .await;
        audit_auth(
            &state.pool,
            None,
            "sign_in_failed",
            &email,
            json!({ "email": email }),
        )
        .await;
        return Err(invalid_password());
    };

    if !check_password(&user, request.password).await? || !login_allowed(&user) {
        audit_auth(
            &state.pool,
            actor_profile_id(&state.pool, &user.id).await,
            "sign_in_failed",
            &user.id,
            json!({ "email": user.email }),
        )
        .await;
        return Err(invalid_password());
    }

    finish_password_login(&state, user, "sign_in").await
}

enum PasswordLogin {
    Challenge(String),
    Session(IssuedSession),
}

async fn finish_password_login(
    state: &AppState,
    snapshot: db::User,
    action: &str,
) -> Result<Response, AuthError> {
    let action = action.to_owned();
    let (user, outcome) = with_conn(&state.pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let at = now();
            let user = current_password_account(connection, &snapshot)?.ok_or_else(invalid_password)?;
            let actor = active_profile_id(connection, &user.id)?.ok_or_else(invalid_password)?;
            let (action, outcome) = if db::has_enabled_mfa(connection, &user.id)? {
                (
                    "mfa_challenge",
                    PasswordLogin::Challenge(issue_ticket(connection, &user.id, None, &at)?),
                )
            } else {
                (
                    action.as_str(),
                    PasswordLogin::Session(insert_session_token(
                        connection, &user.id, None, false, &at,
                    )?),
                )
            };
            service::record_audit(
                connection,
                Some(&actor),
                action,
                "auth",
                &user.id,
                Some(json!({ "email": user.email })),
                &at,
            )?;
            Ok((user, outcome))
        })
    })
    .await?;

    Ok(match outcome {
        PasswordLogin::Challenge(ticket) => json_no_store(json!({
            "mfaRequired": true,
            "mfaTicket": ticket,
            "user": user_json(&user),
        })),
        PasswordLogin::Session(session) => session_response(&session, &user, state, &[]),
    })
}

pub async fn mfa_verify(
    State(state): State<AppState>,
    Json(request): Json<MfaVerifyRequest>,
) -> Result<Response, AuthError> {
    let ticket = request.ticket.trim();
    let code = request.code.trim();
    if ticket.is_empty() || code.is_empty() {
        return Err(AuthError::BadRequest(
            "Ingresa el código de verificación.".to_owned(),
        ));
    }
    let token_hash = hash_token(ticket);
    let code = code.to_owned();
    let (session, user, recovery_codes) = with_conn(&state.pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let at = now();
            let ticket = db::find_mfa_ticket_by_hash(connection, &token_hash)?
                .filter(|ticket| {
                    ticket.purpose == TICKET_PURPOSE_CHALLENGE && ticket.expires_at > at
                })
                .ok_or_else(invalid_ticket)?;
            let user = db::find_user_by_id(connection, &ticket.user_id)?
                .filter(login_allowed)
                .ok_or_else(invalid_ticket)?;
            let actor = active_profile_id(connection, &user.id)?.ok_or_else(invalid_ticket)?;
            let mfa = db::find_user_mfa(connection, &user.id)?
                .filter(|mfa| mfa.enabled == 1)
                .ok_or_else(invalid_ticket)?;
            if !verify_totp_step(connection, &user.id, &mfa.secret, &code)? {
                return Err(invalid_ticket());
            }
            db::delete_mfa_ticket_by_hash(connection, &token_hash)?;
            let session = insert_session_token(connection, &user.id, None, true, &at)?;
            let recovery_codes = if db::count_unused_recovery_codes(connection, &user.id)? == 0 {
                issue_recovery_codes(connection, &user.id, &at)?
            } else {
                Vec::new()
            };
            service::record_audit(
                connection,
                Some(&actor),
                "mfa_verify",
                "auth",
                &user.id,
                Some(json!({ "email": user.email })),
                &at,
            )?;
            Ok((session, user, recovery_codes))
        })
    })
    .await?;

    Ok(session_response(&session, &user, &state, &recovery_codes))
}

pub async fn mfa_enroll(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<MfaEnrollRequest>,
) -> Result<Response, AuthError> {
    let token_hash = require_session_cookie(&headers)?;
    let snapshot = reauthenticate(&state, &token_hash, request.password).await?;
    let (ticket, secret) = with_conn(&state.pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let at = now();
            let (session, user, profile) = require_live_session(connection, &token_hash, &at)?;
            if !same_password_account(&user, &snapshot) {
                return Err(invalid_password());
            }
            if session.mfa_verified == 1 {
                return Err(AuthError::Conflict(
                    "La verificación en dos pasos ya está activada.".to_owned(),
                ));
            }
            let secret = generate_secret();
            let ticket = issue_ticket(connection, &user.id, Some((&session.id, &secret)), &at)?;
            service::record_audit(
                connection,
                Some(&profile.id),
                "mfa_enroll",
                "auth",
                &user.id,
                Some(json!({ "email": user.email })),
                &at,
            )?;
            Ok((ticket, secret))
        })
    })
    .await?;

    Ok(json_no_store(json!({ "ticket": ticket, "secret": secret, "enabled": false })))
}

pub async fn mfa_confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<MfaTicketCodeRequest>,
) -> Result<Response, AuthError> {
    let token_hash = require_session_cookie(&headers)?;
    let ticket = request.ticket.trim();
    let code = request.code.trim();
    if ticket.is_empty() || code.is_empty() {
        return Err(AuthError::BadRequest(
            "Ingresa el código de verificación.".to_owned(),
        ));
    }
    let ticket_hash = hash_token(ticket);
    let code = code.to_owned();
    let (session, user, recovery_codes) = with_conn(&state.pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let at = now();
            let (previous, user, profile) = require_live_session(connection, &token_hash, &at)?;
            let ticket = setup_ticket(connection, &ticket_hash, &previous, &at)?;
            let secret = ticket.setup_secret.as_deref().ok_or_else(invalid_ticket)?;
            let step = totp_step(secret, &code).ok_or_else(invalid_ticket)?;
            db::activate_user_mfa(connection, &user.id, secret, step, &at)?;
            let codes = issue_recovery_codes(connection, &user.id, &at)?;
            revoke_sessions_and_tickets(connection, &user.id)?;
            let session = insert_session_token(connection, &user.id, Some(&previous), true, &at)?;
            service::record_audit(
                connection,
                Some(&profile.id),
                "mfa_confirm",
                "auth",
                &user.id,
                Some(json!({ "email": user.email })),
                &at,
            )?;
            Ok((session, user, codes))
        })
    })
    .await?;

    Ok(session_response(&session, &user, &state, &recovery_codes))
}

pub async fn mfa_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AuthError> {
    let token_hash = require_session_cookie(&headers)?;
    let enabled = with_conn(&state.pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let (session, _, _) = require_live_session(connection, &token_hash, &now())?;
            Ok(session.mfa_verified == 1)
        })
    })
    .await?;
    Ok(json_no_store(json!({ "enabled": enabled, "required": enabled })))
}

pub async fn mfa_cancel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<MfaTicketRequest>,
) -> Result<Response, AuthError> {
    let token_hash = require_session_cookie(&headers)?;
    let ticket_hash = hash_token(request.ticket.trim());
    with_conn(&state.pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let at = now();
            let (session, _, _) = require_live_session(connection, &token_hash, &at)?;
            setup_ticket(connection, &ticket_hash, &session, &at)?;
            db::delete_mfa_ticket_by_hash(connection, &ticket_hash)?;
            Ok(())
        })
    })
    .await?;
    Ok(json_no_store(json!({ "cancelled": true })))
}

pub async fn mfa_recovery_codes_regenerate(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AuthError> {
    let token_hash = require_session_cookie(&headers)?;
    let codes = with_conn(&state.pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let at = now();
            let (session, user, profile) = require_live_session(connection, &token_hash, &at)?;
            if session.mfa_verified != 1 {
                return Err(AuthError::Forbidden(
                    "La verificación en dos pasos no está activada.".to_owned(),
                ));
            }
            let codes = issue_recovery_codes(connection, &user.id, &at)?;
            service::record_audit(
                connection,
                Some(&profile.id),
                "mfa_recovery_codes",
                "auth",
                &user.id,
                Some(json!({ "count": codes.len() })),
                &at,
            )?;
            Ok(codes)
        })
    })
    .await?;
    Ok(json_no_store(json!({ "recoveryCodes": codes })))
}

pub async fn mfa_recover(
    State(state): State<AppState>,
    Json(request): Json<MfaRecoverRequest>,
) -> Result<Response, AuthError> {
    let email = request.email.trim().to_lowercase();
    let email_lookup = email.clone();
    let user = with_conn(&state.pool, move |connection| {
        db::find_user_by_email(connection, &email_lookup).map_err(AuthError::from)
    })
    .await?;
    let Some(user) = user else {
        let _ = tokio::task::spawn_blocking(|| {
            verify_password(&DUMMY_HASH, "persona-sanus-dummy-attempt")
        })
        .await;
        return Err(invalid_recovery());
    };
    if !check_password(&user, request.password).await? || !login_allowed(&user) {
        return Err(invalid_recovery());
    }
    let code = request.recovery_code.trim().to_owned();
    with_conn(&state.pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let at = now();
            let user = current_password_account(connection, &user)?.ok_or_else(invalid_recovery)?;
            if !db::has_enabled_mfa(connection, &user.id)? {
                return Err(invalid_recovery());
            }
            let unused = db::list_unused_recovery_codes(connection, &user.id)?;
            let matched = unused
                .iter()
                .find(|candidate| recovery_code_matches(&candidate.code_hash, &code))
                .ok_or_else(invalid_recovery)?;
            if db::consume_recovery_code(connection, &matched.id, &at)? != 1 {
                return Err(invalid_recovery());
            }
            revoke_sessions_and_tickets(connection, &user.id)?;
            db::delete_user_mfa(connection, &user.id)?;
            db::delete_recovery_codes_by_user(connection, &user.id)?;
            let actor = db::find_profile_by_auth_user_id(connection, &user.id)?;
            service::record_audit(
                connection,
                actor.as_ref().map(|profile| profile.id.as_str()),
                "mfa_recovery",
                "auth",
                &user.id,
                Some(json!({ "email": user.email })),
                &at,
            )?;
            Ok(())
        })
    })
    .await?;
    let mut response = json_no_store(json!({ "success": true }));
    add_cookie(&mut response, expired_cookie(state.cookie_secure));
    Ok(response)
}

fn invalid_recovery() -> AuthError {
    AuthError::Unauthorized(INVALID_RECOVERY.to_owned())
}

fn invalid_password() -> AuthError {
    AuthError::Unauthorized(INVALID_PASSWORD.to_owned())
}

fn invalid_ticket() -> AuthError {
    AuthError::Unauthorized(INVALID_TICKET.to_owned())
}

fn active_profile_id(
    connection: &mut SqliteConnection,
    user_id: &str,
) -> Result<Option<String>, AuthError> {
    Ok(db::find_profile_by_auth_user_id(connection, user_id)?
        .filter(|profile| profile.status == "active")
        .map(|profile| profile.id))
}

fn current_password_account(
    connection: &mut SqliteConnection,
    snapshot: &db::User,
) -> Result<Option<db::User>, AuthError> {
    Ok(db::find_user_by_id(connection, &snapshot.id)?
        .filter(|user| login_allowed(user) && same_password_account(user, snapshot)))
}

fn same_password_account(user: &db::User, snapshot: &db::User) -> bool {
    user.id == snapshot.id && user.password_hash == snapshot.password_hash
}

fn session_required() -> AuthError {
    AuthError::Unauthorized("Se requiere iniciar sesión.".to_owned())
}

fn require_session_cookie(headers: &HeaderMap) -> Result<String, AuthError> {
    cookie_value(headers, SESSION_COOKIE)
        .map(|token| hash_token(&token))
        .ok_or_else(session_required)
}

fn require_live_session(
    connection: &mut SqliteConnection,
    token_hash: &str,
    at: &str,
) -> Result<(db::SessionRow, db::User, db::Profile), AuthError> {
    service::load_live_session(connection, token_hash, at)?.ok_or_else(session_required)
}

async fn reauthenticate(
    state: &AppState,
    token_hash: &str,
    password: String,
) -> Result<db::User, AuthError> {
    let token_hash = token_hash.to_owned();
    let user = with_conn(&state.pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let (_, user, _) = require_live_session(connection, &token_hash, &now())?;
            Ok(user)
        })
    })
    .await?;
    if !check_password(&user, password).await? {
        return Err(invalid_password());
    }
    Ok(user)
}

fn issue_ticket(
    connection: &mut SqliteConnection,
    user_id: &str,
    setup: Option<(&str, &str)>,
    at: &str,
) -> Result<String, AuthError> {
    db::delete_expired_mfa_tickets(connection, at)?;
    let token = new_token();
    let expires_at = (Utc::now() + ChronoDuration::minutes(MFA_TICKET_MINUTES))
        .to_rfc3339_opts(SecondsFormat::Secs, true);
    let (purpose, session_id, setup_secret) = match setup {
        Some((session_id, secret)) => (TICKET_PURPOSE_ENROLL, Some(session_id), Some(secret)),
        None => (TICKET_PURPOSE_CHALLENGE, None, None),
    };
    db::insert_mfa_ticket(
        connection,
        &db::NewMfaTicket {
            id: &Uuid::now_v7().to_string(),
            token_hash: &hash_token(&token),
            user_id,
            purpose,
            expires_at: &expires_at,
            created_at: at,
            session_id,
            setup_secret,
        },
    )?;
    Ok(token)
}

fn setup_ticket(
    connection: &mut SqliteConnection,
    ticket_hash: &str,
    session: &db::SessionRow,
    at: &str,
) -> Result<db::MfaTicket, AuthError> {
    db::find_mfa_ticket_by_hash(connection, ticket_hash)?
        .filter(|ticket| {
            ticket.purpose == TICKET_PURPOSE_ENROLL
                && ticket.expires_at.as_str() > at
                && ticket.user_id == session.user_id
                && ticket.session_id.as_deref() == Some(session.id.as_str())
        })
        .ok_or_else(invalid_ticket)
}

fn revoke_sessions_and_tickets(
    connection: &mut SqliteConnection,
    user_id: &str,
) -> Result<(), AuthError> {
    db::delete_sessions_by_user(connection, user_id)?;
    db::delete_mfa_tickets_by_user(connection, user_id)?;
    Ok(())
}

struct IssuedSession {
    id: String,
    token: String,
    expires_at: String,
    mfa_verified: bool,
}

fn insert_session_token(
    connection: &mut SqliteConnection,
    user_id: &str,
    previous: Option<&db::SessionRow>,
    mfa_verified: bool,
    at: &str,
) -> Result<IssuedSession, AuthError> {
    let session = IssuedSession {
        id: Uuid::now_v7().to_string(),
        token: new_token(),
        expires_at: session_expiry(),
        mfa_verified,
    };
    db::insert_session(
        connection,
        &NewSession {
            id: &session.id,
            token_hash: &hash_token(&session.token),
            user_id,
            expires_at: &session.expires_at,
            created_at: at,
            device_id: previous.and_then(|row| row.device_id.as_deref()),
            mfa_pending: 0,
            mfa_verified: i32::from(mfa_verified),
        },
    )?;
    if let Some(previous) = previous {
        db::set_session_practice(connection, &session.id, previous.active_clinic_id.as_deref())?;
    }
    Ok(session)
}

fn verify_totp_step(
    connection: &mut SqliteConnection,
    user_id: &str,
    secret: &str,
    code: &str,
) -> Result<bool, AuthError> {
    let Some(step) = totp_step(secret, code) else {
        return Ok(false);
    };
    Ok(db::mark_user_mfa_step(connection, user_id, step)? == 1)
}

fn issue_recovery_codes(
    connection: &mut SqliteConnection,
    user_id: &str,
    at: &str,
) -> Result<Vec<String>, AuthError> {
    db::delete_recovery_codes_by_user(connection, user_id)?;
    let mut codes = Vec::with_capacity(RECOVERY_CODE_COUNT);
    for _ in 0..RECOVERY_CODE_COUNT {
        let code = generate_recovery_code();
        let hash = hash_recovery_code(&code);
        db::insert_recovery_code(connection, &Uuid::now_v7().to_string(), user_id, &hash, at)?;
        codes.push(code);
    }
    Ok(codes)
}

fn generate_recovery_code() -> String {
    let bytes = {
        let mut bytes = Vec::with_capacity(10);
        bytes.extend_from_slice(&Uuid::new_v4().into_bytes()[..10]);
        bytes
    };
    let encoded = base32_encode(&bytes);
    format!("{}-{}-{}", &encoded[0..4], &encoded[4..8], &encoded[8..12])
}

fn hash_recovery_code(code: &str) -> String {
    let salt = Uuid::new_v4().simple().to_string();
    let digest = Sha256::digest(format!("{salt}:{}", code.trim().to_uppercase()).as_bytes());
    format!("sha256${salt}${}", hex::encode(digest))
}

fn recovery_code_matches(stored: &str, code: &str) -> bool {
    let mut parts = stored.split('$');
    if parts.next() != Some("sha256") {
        return false;
    }
    let Some(salt) = parts.next() else {
        return false;
    };
    let Some(expected) = parts.next() else {
        return false;
    };
    let digest = Sha256::digest(format!("{salt}:{}", code.trim().to_uppercase()).as_bytes());
    hex::encode(digest) == expected
}

fn json_no_store(value: Value) -> Response {
    let mut response = Json(value).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<ChangePasswordRequest>,
) -> Result<Response, AuthError> {
    let token_hash = require_session_cookie(&headers)?;
    if request.new_password.chars().count() < 8 {
        return Err(AuthError::BadRequest(
            "La contraseña debe tener al menos 8 caracteres.".to_owned(),
        ));
    }
    let snapshot = reauthenticate(&state, &token_hash, request.current_password).await?;
    let new_hash = hash_password_async(request.new_password).await?;
    let (session, user) = with_conn(&state.pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let at = now();
            let (previous, mut user, profile) = require_live_session(connection, &token_hash, &at)?;
            if !same_password_account(&user, &snapshot) {
                return Err(invalid_password());
            }
            db::update_user_password(connection, &user.id, &new_hash, &at)?;
            revoke_sessions_and_tickets(connection, &user.id)?;
            let session = insert_session_token(
                connection,
                &user.id,
                Some(&previous),
                previous.mfa_verified == 1,
                &at,
            )?;
            service::record_audit(
                connection,
                Some(&profile.id),
                "change_password",
                "auth",
                &user.id,
                Some(json!({ "email": user.email })),
                &at,
            )?;
            user.updated_at = at;
            Ok((session, user))
        })
    })
    .await?;
    Ok(session_response(&session, &user, &state, &[]))
}

pub async fn get_session(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AuthError> {
    let Some(token) = cookie_value(&headers, SESSION_COOKIE) else {
        return Ok(json_no_store(Value::Null));
    };
    let token_hash = hash_token(&token);
    let result = with_conn(&state.pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            match service::load_live_session(connection, &token_hash, &now()) {
                Err(AuthError::Forbidden(_)) => Ok(None),
                result => result,
            }
        })
    })
    .await?;
    let Some((session, user, _)) = result else {
        return Ok(json_no_store(Value::Null));
    };
    Ok(json_no_store(json!({
        "session": session_json(&session.id, &user.id, &session.expires_at, session.mfa_verified == 1),
        "user": user_json(&user),
    })))
}

pub async fn sign_out(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AuthError> {
    if let Some(token) = cookie_value(&headers, SESSION_COOKIE) {
        let token_hash = hash_token(&token);
        with_conn(&state.pool, move |connection| {
            db::delete_session_by_token_hash(connection, &token_hash)?;
            Ok(())
        })
        .await?;
    }

    let mut response = Json(json!({ "success": true })).into_response();
    add_cookie(&mut response, expired_cookie(state.cookie_secure));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

pub(crate) async fn with_conn<T, F>(pool: &DbPool, operation: F) -> Result<T, AuthError>
where
    T: Send + 'static,
    F: FnOnce(&mut SqliteConnection) -> Result<T, AuthError> + Send + 'static,
{
    let pool = pool.clone();
    tokio::task::spawn_blocking(move || {
        let mut connection = pool.get()?;
        operation(&mut connection)
    })
    .await
    .map_err(|_| AuthError::Internal)?
}

pub(crate) async fn hash_password_async(password: String) -> Result<String, AuthError> {
    tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|_| AuthError::Internal)?
}

fn hash_password(password: &str) -> Result<String, AuthError> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|_| AuthError::Internal)
}

async fn check_password(user: &db::User, password: String) -> Result<bool, AuthError> {
    check_password_hash(Some(user.password_hash.clone()), password).await
}

pub(crate) async fn check_password_hash(
    hash: Option<String>,
    password: String,
) -> Result<bool, AuthError> {
    tokio::task::spawn_blocking(move || {
        let matched = verify_password(hash.as_deref().unwrap_or_else(|| DUMMY_HASH.as_str()), &password);
        matched && hash.is_some()
    })
    .await
    .map_err(|_| AuthError::Internal)
}

fn verify_password(hash: &str, password: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub(crate) fn new_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

pub(crate) fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

pub(crate) fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn session_expiry() -> String {
    (Utc::now() + ChronoDuration::days(SESSION_DAYS)).to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn user_json(user: &db::User) -> Value {
    json!({
        "id": user.id,
        "email": user.email,
        "name": user.display_name,
        "createdAt": user.created_at,
        "updatedAt": user.updated_at,
    })
}

fn session_json(id: &str, user_id: &str, expires_at: &str, mfa_verified: bool) -> Value {
    json!({
        "id": id,
        "userId": user_id,
        "expiresAt": expires_at,
        "assurance": if mfa_verified { "mfa_verified" } else { "password_only" },
    })
}

fn session_response(
    session: &IssuedSession,
    user: &db::User,
    state: &AppState,
    recovery_codes: &[String],
) -> Response {
    let mut body = json!({
        "user": user_json(user),
        "session": session_json(&session.id, &user.id, &session.expires_at, session.mfa_verified),
    });
    if !recovery_codes.is_empty() {
        body["recoveryCodes"] = json!(recovery_codes);
    }
    let mut response = json_no_store(body);
    add_cookie(
        &mut response,
        session_cookie(&session.token, state.cookie_secure),
    );
    response
}

fn add_cookie(response: &mut Response, cookie: String) {
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
}

fn session_cookie(token: &str, secure: bool) -> String {
    let max_age = SESSION_DAYS * 24 * 60 * 60;
    let secure = if secure { "; Secure" } else { "" };
    format!("{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}")
}

fn expired_cookie(secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}")
}

pub(crate) fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|part| {
            let (key, value) = part.trim().split_once('=')?;
            (key == name).then(|| value.to_owned())
        })
}

pub(crate) fn generate_secret() -> String {
    let mut bytes = Vec::with_capacity(20);
    bytes.extend_from_slice(&Uuid::new_v4().into_bytes());
    bytes.extend_from_slice(&Uuid::new_v4().into_bytes()[..4]);
    base32_encode(&bytes)
}

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn base32_encode(bytes: &[u8]) -> String {
    let mut output = String::new();
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for &byte in bytes {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let index = ((buffer >> bits) & 0x1f) as usize;
            output.push(BASE32_ALPHABET[index] as char);
        }
    }
    if bits > 0 {
        let index = ((buffer << (5 - bits)) & 0x1f) as usize;
        output.push(BASE32_ALPHABET[index] as char);
    }
    output
}

fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for ch in text.trim().trim_end_matches('=').chars() {
        let value = match ch.to_ascii_uppercase() {
            'A'..='Z' => ch.to_ascii_uppercase() as u32 - 'A' as u32,
            '2'..='7' => ch as u32 - '2' as u32 + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            output.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Some(output)
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = Sha256::digest(key);
        key_block[..hashed.len()].copy_from_slice(&hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(64 + message.len());
    inner.extend(key_block.iter().map(|byte| byte ^ 0x36));
    inner.extend_from_slice(message);
    let inner_hash = Sha256::digest(&inner);
    let mut outer = Vec::with_capacity(64 + inner_hash.len());
    outer.extend(key_block.iter().map(|byte| byte ^ 0x5c));
    outer.extend_from_slice(&inner_hash);
    Sha256::digest(&outer).into()
}

fn hmac_sha1(key: &[u8], message: &[u8]) -> [u8; 20] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = Sha1::digest(key);
        key_block[..hashed.len()].copy_from_slice(&hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(64 + message.len());
    inner.extend(key_block.iter().map(|byte| byte ^ 0x36));
    inner.extend_from_slice(message);
    let inner_hash = Sha1::digest(&inner);
    let mut outer = Vec::with_capacity(64 + inner_hash.len());
    outer.extend(key_block.iter().map(|byte| byte ^ 0x5c));
    outer.extend_from_slice(&inner_hash);
    Sha1::digest(&outer).into()
}

fn hotp(secret: &[u8], counter: u64, legacy: bool) -> u32 {
    let message = counter.to_be_bytes();
    if legacy {
        hotp_digest(&hmac_sha256(secret, &message))
    } else {
        hotp_digest(&hmac_sha1(secret, &message))
    }
}

fn hotp_digest(digest: &[u8]) -> u32 {
    let offset = usize::from(digest[digest.len() - 1] & 0x0f);
    let code = u32::from(digest[offset] & 0x7f) << 24
        | u32::from(digest[offset + 1]) << 16
        | u32::from(digest[offset + 2]) << 8
        | u32::from(digest[offset + 3]);
    code % 1_000_000
}

pub(crate) fn totp_step(secret: &str, code: &str) -> Option<i64> {
    let key = base32_decode(secret)?;
    let candidate = code.trim().parse::<u32>().ok()?;
    if code.trim().chars().count() != 6 {
        return None;
    }
    let counter = Utc::now().timestamp() / TOTP_PERIOD_SECS;
    (-1i64..=1).find_map(|step| {
        let counter = (counter + step) as u64;
        (hotp(&key, counter, false) == candidate || hotp(&key, counter, true) == candidate)
            .then_some(counter as i64)
    })
}

#[cfg(test)]
pub(crate) fn totp_code_at(secret: &str, unix_seconds: i64) -> String {
    let key = base32_decode(secret).unwrap_or_default();
    let counter = unix_seconds / TOTP_PERIOD_SECS;
    format!("{:06}", hotp(&key, counter as u64, false))
}

#[cfg(test)]
pub(crate) fn legacy_totp_code_at(secret: &str, unix_seconds: i64) -> String {
    let key = base32_decode(secret).unwrap_or_default();
    let counter = unix_seconds / TOTP_PERIOD_SECS;
    format!("{:06}", hotp(&key, counter as u64, true))
}

#[cfg(test)]
mod mfa_enforcement_tests_vectors {
    use super::*;

    #[test]
    fn rfc_6238_sha1_and_sha256() {
        let sha1 = base32_encode(b"12345678901234567890");
        let sha256 = base32_encode(b"12345678901234567890123456789012");
        assert_eq!(totp_code_at(&sha1, 59), "287082");
        assert_eq!(legacy_totp_code_at(&sha256, 59), "119246");
    }
}

pub fn operator_recover(
    connection: &mut SqliteConnection,
    user_id: &str,
    operator: &str,
    approval: &str,
    at: &str,
) -> Result<(), AuthError> {
    let user_id = user_id.trim();
    let operator = operator.trim();
    let approval = approval.trim();
    if user_id.is_empty() || operator.is_empty() || approval.is_empty() {
        return Err(AuthError::BadRequest(
            "Se requieren --user, --operator y --approval.".to_owned(),
        ));
    }
    connection
        .batch_execute("BEGIN EXCLUSIVE")
        .map_err(AuthError::from)?;
    let result = (|| {
        if db::find_user_by_id(connection, user_id)?.is_none() {
            return Err(AuthError::NotFound("Usuario no encontrado.".to_owned()));
        }
        revoke_sessions_and_tickets(connection, user_id)?;
        service::record_audit(
            connection,
            None,
            "operator_mfa_recovery",
            "user",
            user_id,
            Some(json!({ "operator": operator, "approval": approval })),
            at,
        )?;
        connection.batch_execute("COMMIT")?;
        Ok(())
    })();
    if result.is_err() {
        let _ = connection.batch_execute("ROLLBACK");
    }
    result
}

pub fn parse_operator_recovery_args(args: &[String]) -> Result<(String, String, String), String> {
    let value = |flag: &str| {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|index| args.get(index + 1))
            .cloned()
    };
    let user = value("--user").ok_or_else(|| {
        "Uso: persona-sanus --recover-mfa --user <id> --operator <id> --approval <ref>".to_owned()
    })?;
    let operator = value("--operator")
        .ok_or_else(|| "Falta --operator con la identidad del operador.".to_owned())?;
    let approval = value("--approval")
        .ok_or_else(|| "Falta --approval con la referencia de aprobación.".to_owned())?;
    Ok((user, operator, approval))
}

pub async fn run_operator_recovery(args: Vec<String>) -> Result<String, String> {
    let (user, operator, approval) = parse_operator_recovery_args(&args)?;
    let pool = db::connect().map_err(|error| error.to_string())?;
    let mut connection = pool.get().map_err(|error| error.to_string())?;
    connection
        .batch_execute("PRAGMA locking_mode = EXCLUSIVE;")
        .map_err(|error| error.to_string())?;
    let at = now();
    operator_recover(&mut connection, &user, &operator, &approval, &at).map_err(
        |error| match error {
            AuthError::BadRequest(message)
            | AuthError::NotFound(message)
            | AuthError::Unauthorized(message)
            | AuthError::Forbidden(message)
            | AuthError::Conflict(message) => message,
            AuthError::RateLimited => "Demasiadas solicitudes.".to_owned(),
            _ => "No se pudo completar la recuperación administrativa.".to_owned(),
        },
    )?;
    Ok(json!({ "status": "ok", "user": user }).to_string())
}
