use axum::http::HeaderMap;
use chrono::{
    Datelike, Duration as ChronoDuration, FixedOffset, Months, NaiveDate, SecondsFormat, Utc,
};
use diesel::prelude::*;
use serde_json::{json, Value};
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

use crate::auth_server::{self, AuthError, SESSION_COOKIE};
use crate::db::{
    self, DbPool, NewAuditLog, NewClinic, NewClinicMember, NewDoctor, NewProfile, NewUser,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Administrator,
    Doctor,
    Nursing,
    Secretary,
}

impl Role {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "administrator" => Some(Self::Administrator),
            "doctor" => Some(Self::Doctor),
            "nursing" => Some(Self::Nursing),
            "secretary" => Some(Self::Secretary),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Administrator => "administrator",
            Self::Doctor => "doctor",
            Self::Nursing => "nursing",
            Self::Secretary => "secretary",
        }
    }
}

#[derive(Debug)]
pub struct ActorContext {
    pub user: db::User,
    pub session_id: String,
    pub device_id: Option<String>,
    pub profile: db::Profile,
    pub clinic: Option<db::Clinic>,
    pub member: Option<db::ClinicMember>,
    pub doctor: Option<db::Doctor>,
}

impl ActorContext {
    pub fn role(&self) -> Option<Role> {
        self.member
            .as_ref()
            .and_then(|member| Role::parse(&member.role))
    }

    pub fn clinic_id(&self) -> Result<&str, AuthError> {
        self.clinic
            .as_ref()
            .map(|clinic| clinic.id.as_str())
            .ok_or_else(|| AuthError::Forbidden("Sin pertenencia a una clínica.".to_owned()))
    }

    pub fn is_solo_owner(&self) -> bool {
        self.member.as_ref().is_some_and(|member| member.solo_owner)
    }

    fn can_administer(&self) -> bool {
        self.member.as_ref().is_some_and(db::ClinicMember::can_administer)
    }

    pub fn require_administrator(&self) -> Result<(), AuthError> {
        if self.can_administer() {
            Ok(())
        } else {
            Err(AuthError::Forbidden(
                "Se requiere el rol de administrador.".to_owned(),
            ))
        }
    }

    pub fn require_patient_read(&self) -> Result<(), AuthError> {
        match self.role() {
            Some(_) => Ok(()),
            None => Err(AuthError::Forbidden(
                "Se requiere un rol en la clínica.".to_owned(),
            )),
        }
    }

    pub fn require_patient_write(&self) -> Result<(), AuthError> {
        match self.role() {
            Some(Role::Doctor | Role::Nursing | Role::Secretary) => Ok(()),
            Some(Role::Administrator) => Err(AuthError::Forbidden(
                "El administrador solo puede leer pacientes.".to_owned(),
            )),
            None => Err(AuthError::Forbidden(
                "Se requiere un rol en la clínica.".to_owned(),
            )),
        }
    }
}

pub(crate) enum RegistrationKind {
    Patient { cedula: String, birth_date: String },
    SoloDoctor { cedula: String, license: String, specialty: String },
    Clinic { legal_name: String, identifier: String, address: String },
}

pub(crate) struct Registration {
    pub kind: RegistrationKind,
    pub phone: String,
}

impl Registration {
    pub fn kind(&self) -> &'static str {
        match self.kind {
            RegistrationKind::Patient { .. } => "patient",
            RegistrationKind::SoloDoctor { .. } => "solo_doctor",
            RegistrationKind::Clinic { .. } => "clinic",
        }
    }
}

pub struct ProfileUpdate {
    pub display_name: String,
}

pub struct DoctorUpdate {
    pub specialty: Option<String>,
    pub license_no: Option<String>,
    pub national_id: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
}

pub struct UserRow {
    pub profile: db::Profile,
    pub role: String,
    pub email: String,
}

pub struct DeviceRegistration {
    pub device_id: String,
    pub platform: String,
    pub name: Option<String>,
    pub app_version: Option<String>,
}

pub struct DeviceRow {
    pub device: db::Device,
    pub profile_name: String,
}

pub struct DeviceList {
    pub devices: Vec<DeviceRow>,
    pub current_device_id: Option<String>,
}

pub struct PatientInput {
    pub full_name: String,
    pub national_id: Option<String>,
    pub birth_date: Option<String>,
    pub sex: Option<String>,
    pub phone: Option<String>,
    pub notes: Option<String>,
    pub medical_record_no: Option<String>,
    pub allergies: Option<String>,
    pub client_id: Option<String>,
}

pub struct PatientUpdate {
    pub full_name: Option<String>,
    pub national_id: Option<String>,
    pub birth_date: Option<String>,
    pub sex: Option<String>,
    pub phone: Option<String>,
    pub notes: Option<String>,
    pub medical_record_no: Option<String>,
    pub allergies: Option<String>,
}

#[allow(clippy::large_enum_variant)]
pub enum PatientCreateOutcome {
    Created(db::Patient),
    LikelyDuplicate(Vec<String>),
}

pub fn record_audit(
    connection: &mut SqliteConnection,
    actor_id: Option<&str>,
    action: &str,
    entity: &str,
    entity_id: &str,
    metadata: Option<Value>,
    at: &str,
) -> Result<(), AuthError> {
    let id = Uuid::now_v7().to_string();
    let metadata_json = metadata.and_then(|value| serde_json::to_string(&value).ok());
    db::insert_audit(
        connection,
        &NewAuditLog {
            id: &id,
            actor_id,
            action,
            entity,
            entity_id,
            metadata_json: metadata_json.as_deref(),
            at,
        },
    )?;
    Ok(())
}

pub fn create_clinic(
    connection: &mut SqliteConnection,
    creator: &str,
    name: &str,
    registration: Option<(&str, &str, &str)>,
    created_at: &str,
) -> Result<String, AuthError> {
    let created = Utc::now();
    let server_retention = created
        .checked_add_months(Months::new(3))
        .unwrap_or(created);
    let grace_ends = server_retention + ChronoDuration::days(30);
    let server_retention_until = server_retention.to_rfc3339_opts(SecondsFormat::Secs, true);
    let data_grace_ends_at = grace_ends.to_rfc3339_opts(SecondsFormat::Secs, true);
    let id = Uuid::now_v7().to_string();
    db::insert_clinic(
        connection,
        &NewClinic {
            id: &id,
            name,
            address: registration.map(|(address, _, _)| address),
            phone: registration.map(|(_, phone, _)| phone),
            logo_asset_id: None,
            timezone: "America/Guayaquil",
            llm_url_template: None,
            retention_days: 30,
            server_retention_until: &server_retention_until,
            data_grace_ends_at: Some(&data_grace_ends_at),
            created_at,
            updated_at: created_at,
            created_by: Some(creator),
        },
        registration.map(|(_, _, identifier)| identifier),
    )?;
    Ok(id)
}

pub(crate) fn register_user(
    connection: &mut SqliteConnection,
    user: &NewUser<'_>,
    registration: &Registration,
) -> Result<(), AuthError> {
    if db::find_user_by_email(connection, user.email)?.is_some() {
        return Err(AuthError::EmailInUse);
    }
    db::insert_user(connection, user)?;
    let profile_id = Uuid::now_v7().to_string();
    db::insert_profile(
        connection,
        &NewProfile {
            id: &profile_id,
            auth_user_id: user.id,
            display_name: user.display_name,
            status: "active",
            created_at: user.created_at,
            updated_at: user.created_at,
            created_by: None,
        },
    )?;
    provision_account(
        connection,
        &profile_id,
        user.display_name,
        user.email,
        registration,
        user.created_at,
    )?;
    record_audit(
        connection,
        Some(&profile_id),
        "sign_up",
        "auth",
        user.id,
        Some(json!({ "kind": registration.kind() })),
        user.created_at,
    )
}

pub(crate) fn onboard_user(
    connection: &mut SqliteConnection,
    user: &db::User,
    profile: &db::Profile,
    registration: &Registration,
    at: &str,
) -> Result<Option<String>, AuthError> {
    if profile.account_kind.is_some() || db::has_membership(connection, &profile.id)? {
        return Err(AuthError::Conflict("Esta cuenta ya tiene un perfil configurado.".to_owned()));
    }
    let clinic_id = provision_account(
        connection,
        &profile.id,
        &profile.display_name,
        &user.email,
        registration,
        at,
    )
    .map_err(|_| AuthError::Internal)?;
    record_audit(
        connection,
        Some(&profile.id),
        "onboard",
        "auth",
        &user.id,
        Some(json!({ "kind": registration.kind() })),
        at,
    )
    .map_err(|_| AuthError::Internal)?;
    Ok(clinic_id)
}

fn provision_account(
    connection: &mut SqliteConnection,
    profile_id: &str,
    name: &str,
    email: &str,
    registration: &Registration,
    at: &str,
) -> Result<Option<String>, AuthError> {
    let phone = registration.phone.as_str();
    let patient_identity = match &registration.kind {
        RegistrationKind::Patient { cedula, birth_date } => {
            Some((cedula.as_str(), birth_date.as_str(), phone))
        }
        _ => None,
    };
    db::set_account_kind(connection, profile_id, registration.kind(), patient_identity, at)?;
    let (clinic_id, role) = match &registration.kind {
        RegistrationKind::Patient { .. } => return Ok(None),
        RegistrationKind::SoloDoctor { cedula, license, specialty } => {
            let clinic_id = create_clinic(
                connection,
                profile_id,
                &format!("Consultorio de {name}"),
                None,
                at,
            )?;
            if let Some(doctor) = db::find_doctor_by_profile_id(connection, profile_id)? {
                db::update_doctor(
                    connection,
                    &doctor.id,
                    &db::DoctorFields {
                        specialty: Some(specialty),
                        license_no: Some(license),
                        national_id: Some(cedula),
                        phone: Some(phone),
                        email: Some(email),
                    },
                    at,
                )?;
            } else {
                db::insert_doctor(
                    connection,
                    &NewDoctor {
                        id: &Uuid::now_v7().to_string(),
                        profile_id,
                        specialty: Some(specialty),
                        license_no: Some(license),
                        national_id: Some(cedula),
                        phone: Some(phone),
                        email: Some(email),
                        created_at: at,
                        updated_at: at,
                        created_by: Some(profile_id),
                    },
                )?;
            }
            (clinic_id, Role::Doctor)
        }
        RegistrationKind::Clinic { legal_name, identifier, address } => (
            create_clinic(connection, profile_id, legal_name, Some((address, phone, identifier)), at)?,
            Role::Administrator,
        ),
    };
    db::insert_clinic_member(
        connection,
        &NewClinicMember {
            clinic_id: &clinic_id,
            profile_id,
            role: role.as_str(),
            created_at: at,
            updated_at: at,
            created_by: Some(profile_id),
        },
        role == Role::Doctor,
    )?;
    record_audit(
        connection,
        Some(profile_id),
        "create_clinic",
        "clinic",
        &clinic_id,
        None,
        at,
    )?;
    Ok(Some(clinic_id))
}

pub async fn resolve_actor(
    pool: &DbPool,
    headers: &HeaderMap,
) -> Result<Option<ActorContext>, AuthError> {
    resolve_session(pool, headers, None).await
}

pub async fn select_practice(
    pool: &DbPool,
    headers: &HeaderMap,
    clinic_id: &str,
) -> Result<ActorContext, AuthError> {
    resolve_session(pool, headers, Some(clinic_id))
        .await?
        .ok_or_else(|| AuthError::Unauthorized("Se requiere iniciar sesión.".to_owned()))
}

pub(crate) fn load_live_session(
    connection: &mut SqliteConnection,
    token_hash: &str,
    at: &str,
) -> Result<Option<(db::SessionRow, db::User, db::Profile)>, AuthError> {
    let Some(session) = db::find_session_by_token_hash(connection, token_hash)? else {
        return Ok(None);
    };
    if session.expires_at.as_str() <= at {
        db::delete_session_by_token_hash(connection, token_hash)?;
        return Ok(None);
    }
    if session.mfa_pending != 0 {
        return Ok(None);
    }
    let Some(user) = db::find_user_by_id(connection, &session.user_id)?
        .filter(auth_server::login_allowed)
    else {
        db::delete_session_by_token_hash(connection, token_hash)?;
        return Ok(None);
    };
    let Some(profile) = db::find_profile_by_auth_user_id(connection, &user.id)? else {
        db::delete_session_by_token_hash(connection, token_hash)?;
        return Ok(None);
    };
    if profile.status != "active" {
        return Err(AuthError::Forbidden("Perfil deshabilitado.".to_owned()));
    }
    if let Some(device_id) = session.device_id.as_deref() {
        let valid = db::find_device_by_id(connection, device_id)?.is_some_and(|device| {
            device.profile_id == profile.id && device.revoked_at.is_none()
        });
        if !valid {
            db::delete_session_by_token_hash(connection, token_hash)?;
            return Ok(None);
        }
    }
    if session.mfa_verified != i32::from(db::has_enabled_mfa(connection, &user.id)?) {
        db::delete_session_by_token_hash(connection, token_hash)?;
        return Ok(None);
    }
    Ok(Some((session, user, profile)))
}

async fn resolve_session(
    pool: &DbPool,
    headers: &HeaderMap,
    selection: Option<&str>,
) -> Result<Option<ActorContext>, AuthError> {
    let Some(token) = auth_server::cookie_value(headers, SESSION_COOKIE) else {
        return Ok(None);
    };
    let token_hash = auth_server::hash_token(&token);
    let selection = selection.map(str::to_owned);
    let expected = if selection.is_some() {
        let practice_headers = headers.get_all("x-practice-id");
        let mut values = practice_headers.iter();
        let expected = values.next().cloned();
        if values.next().is_some() {
            return Err(AuthError::Forbidden("Clínica no válida.".to_owned()));
        }
        expected
    } else {
        None
    };
    auth_server::with_conn(pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let Some((session, user, profile)) =
                load_live_session(connection, &token_hash, &auth_server::now())?
            else {
                return Ok(None);
            };
            let current = session.active_clinic_id.as_deref();
            if expected
                .as_ref()
                .is_some_and(|value| current.is_none_or(|id| value.as_bytes() != id.as_bytes()))
            {
                return Err(AuthError::Forbidden("La clínica seleccionada cambió.".to_owned()));
            }
            let member = match selection.as_deref().or(current) {
                Some(id) => db::find_membership(connection, id, &profile.id)?,
                None => None,
            };
            if selection.is_some() && member.is_none() {
                return Err(AuthError::Forbidden("Sin pertenencia a la clínica.".to_owned()));
            }
            let role = member.as_ref().and_then(|member| Role::parse(&member.role));
            let clinic = match &member {
                Some(member) => db::find_clinic_by_id(connection, &member.clinic_id)?,
                None => None,
            };
            let doctor = if role == Some(Role::Doctor) {
                db::find_doctor_by_profile_id(connection, &profile.id)?
            } else {
                None
            };
            let selected = clinic.as_ref().map(|clinic| clinic.id.as_str());
            if selected != current {
                db::set_session_practice(connection, &session.id, selected)?;
            }
            Ok(Some(ActorContext {
                user,
                session_id: session.id,
                device_id: session.device_id,
                profile,
                clinic,
                member,
                doctor,
            }))
        })
    })
    .await
}

pub async fn register_device(
    pool: &DbPool,
    actor: &ActorContext,
    input: DeviceRegistration,
) -> Result<db::Device, AuthError> {
    let device_id = input.device_id.trim().to_owned();
    if device_id.is_empty() || device_id.chars().count() > 200 {
        return Err(AuthError::BadRequest(
            "Identificador de dispositivo no válido.".to_owned(),
        ));
    }
    let platform = input.platform.trim().to_owned();
    if !matches!(platform.as_str(), "macos" | "windows" | "web") {
        return Err(AuthError::BadRequest("Plataforma desconocida.".to_owned()));
    }
    let name = clean_optional(input.name);
    if name.as_ref().is_some_and(|name| name.chars().count() > 120) {
        return Err(AuthError::BadRequest(
            "El nombre del dispositivo es demasiado largo.".to_owned(),
        ));
    }
    let app_version = clean_optional(input.app_version);
    if app_version
        .as_ref()
        .is_some_and(|version| version.chars().count() > 64)
    {
        return Err(AuthError::BadRequest(
            "La versión de la app es demasiado larga.".to_owned(),
        ));
    }
    let profile_id = actor.profile.id.clone();
    let session_id = actor.session_id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let existing = db::find_device_by_id(connection, &device_id)?;
            let device = match existing {
                Some(device) => {
                    if device.profile_id != profile_id {
                        return Err(AuthError::Conflict(
                            "El dispositivo ya está registrado.".to_owned(),
                        ));
                    }
                    if device.revoked_at.is_some() {
                        return Err(AuthError::Forbidden(
                            "Este dispositivo ha sido revocado.".to_owned(),
                        ));
                    }
                    db::update_device_seen(
                        connection,
                        &device_id,
                        name.as_deref(),
                        app_version.as_deref(),
                        &at,
                    )?;
                    db::find_device_by_id(connection, &device_id)?.ok_or(AuthError::Internal)?
                }
                None => {
                    db::insert_device(
                        connection,
                        &db::NewDevice {
                            id: &device_id,
                            profile_id: &profile_id,
                            name: name.as_deref(),
                            platform: &platform,
                            app_version: app_version.as_deref(),
                            last_seen_at: Some(&at),
                            revoked_at: None,
                            created_at: &at,
                            updated_at: &at,
                            created_by: Some(&profile_id),
                        },
                    )?;
                    db::find_device_by_id(connection, &device_id)?.ok_or(AuthError::Internal)?
                }
            };
            db::link_session_device(connection, &session_id, &device_id)?;
            Ok(device)
        })
    })
    .await
}

pub async fn list_devices(pool: &DbPool, actor: &ActorContext) -> Result<DeviceList, AuthError> {
    let profile_id = actor.profile.id.clone();
    let profile_name = actor.profile.display_name.clone();
    let clinic_id = actor.clinic.as_ref().map(|clinic| clinic.id.clone());
    let is_administrator = actor.can_administer();
    let current_device_id = actor.device_id.clone();
    auth_server::with_conn(pool, move |connection| {
        let rows = if is_administrator {
            match clinic_id {
                Some(clinic_id) => db::list_devices_by_clinic(connection, &clinic_id, &profile_id)?,
                None => db::list_devices_by_profile(connection, &profile_id)?
                    .into_iter()
                    .map(|device| (device, profile_name.clone()))
                    .collect(),
            }
        } else {
            db::list_devices_by_profile(connection, &profile_id)?
                .into_iter()
                .map(|device| (device, profile_name.clone()))
                .collect()
        };
        Ok(DeviceList {
            devices: rows
                .into_iter()
                .map(|(device, profile_name)| DeviceRow {
                    device,
                    profile_name,
                })
                .collect(),
            current_device_id,
        })
    })
    .await
}

pub async fn revoke_device(
    pool: &DbPool,
    actor: &ActorContext,
    device_id: String,
) -> Result<(), AuthError> {
    let device_id = device_id.trim().to_owned();
    if device_id.is_empty() {
        return Err(AuthError::BadRequest(
            "Identificador de dispositivo no válido.".to_owned(),
        ));
    }
    let actor_profile_id = actor.profile.id.clone();
    let is_administrator = actor.can_administer();
    let clinic_id = actor.clinic.as_ref().map(|clinic| clinic.id.clone());
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let device = db::find_device_by_id(connection, &device_id)?
                .ok_or_else(|| AuthError::NotFound("Dispositivo no encontrado.".to_owned()))?;
            let is_owner = device.profile_id == actor_profile_id;
            if !is_owner {
                let Some(id) = clinic_id.as_deref().filter(|_| is_administrator) else {
                    return Err(AuthError::NotFound("Dispositivo no encontrado.".to_owned()));
                };
                require_current_admin(connection, id, &actor_profile_id)?;
                if db::find_membership(connection, id, &device.profile_id)?.is_none()
                    || db::has_other_membership(connection, id, &device.profile_id)?
                {
                    return Err(AuthError::NotFound("Dispositivo no encontrado.".to_owned()));
                }
            }
            if device.revoked_at.is_none() {
                db::revoke_device(connection, &device_id, &at)?;
                record_audit(
                    connection,
                    Some(&actor_profile_id),
                    "revoke_device",
                    "device",
                    &device_id,
                    Some(json!({ "profileId": device.profile_id })),
                    &at,
                )?;
            }
            db::delete_sessions_by_device(connection, &device_id)?;
            Ok(())
        })
    })
    .await
}

pub async fn list_users(pool: &DbPool, actor: &ActorContext) -> Result<Vec<UserRow>, AuthError> {
    actor.require_administrator()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let (actor_id, session_id) = (actor.profile.id.clone(), actor.session_id.clone());
    auth_server::with_conn(pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            require_staff_admin(connection, &clinic_id, &actor_id, &session_id, &auth_server::now())?;
            Ok(db::list_profiles_with_membership(connection, &clinic_id)?
                .into_iter()
                .map(|(mut profile, role, email, status)| {
                    if profile.status == "active" {
                        profile.status = status;
                    }
                    UserRow { profile, role, email }
                })
                .collect())
        })
    })
    .await
}

fn require_current_admin(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    actor_id: &str,
) -> Result<db::ClinicMember, AuthError> {
    db::find_membership(connection, clinic_id, actor_id)?
        .filter(db::ClinicMember::can_administer)
        .ok_or_else(|| AuthError::Forbidden("Se requiere el rol de administrador.".to_owned()))
}

fn require_staff_admin(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    profile_id: &str,
    session_id: &str,
    now: &str,
) -> Result<(), AuthError> {
    if !db::session_has_practice(connection, session_id, clinic_id, now)? {
        return Err(AuthError::Forbidden("El consultorio activo cambió.".to_owned()));
    }
    require_current_admin(connection, clinic_id, profile_id)?;
    Ok(())
}

fn protect_last_admin(
    connection: &mut SqliteConnection,
    member: &db::ClinicMember,
) -> Result<(), AuthError> {
    if member.status == "active"
        && member.can_administer()
        && db::count_administrators(connection, &member.clinic_id)? <= 1
        && db::find_profile_by_id(connection, &member.profile_id)?
            .is_some_and(|profile| profile.status == "active")
    {
        return Err(AuthError::BadRequest(
            "La clínica necesita un administrador.".to_owned(),
        ));
    }
    Ok(())
}

pub async fn set_member_role(
    pool: &DbPool,
    actor: &ActorContext,
    profile_id: String,
    role: String,
) -> Result<(), AuthError> {
    actor.require_administrator()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let (actor_id, session_id) = (actor.profile.id.clone(), actor.session_id.clone());
    let Some(role) = Role::parse(&role) else {
        return Err(AuthError::BadRequest("Rol desconocido.".to_owned()));
    };
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            require_staff_admin(connection, &clinic_id, &actor_id, &session_id, &at)?;
            let not_found = || AuthError::NotFound("Perfil no encontrado.".to_owned());
            let member = db::membership_for_admin(connection, &clinic_id, &profile_id)?
                .ok_or_else(not_found)?;
            let profile = db::find_profile_by_id(connection, &profile_id)?
                .filter(|profile| profile.account_kind.as_deref() != Some("patient"))
                .ok_or_else(not_found)?;
            let solo_owner = member.solo_owner && role == Role::Doctor;
            if role != Role::Administrator && !solo_owner {
                protect_last_admin(connection, &member)?;
            }
            db::update_clinic_member_role(
                connection,
                &clinic_id,
                &profile_id,
                role.as_str(),
                solo_owner,
                &at,
            )?;
            db::delete_role_sessions(connection, &profile.auth_user_id, &clinic_id)?;
            db::delete_mfa_tickets_by_user(connection, &profile.auth_user_id)?;
            if role == Role::Doctor
                && db::find_doctor_by_profile_id(connection, &profile_id)?.is_none()
            {
                let doctor_id = Uuid::now_v7().to_string();
                db::insert_doctor(
                    connection,
                    &NewDoctor {
                        id: &doctor_id,
                        profile_id: &profile_id,
                        specialty: None,
                        license_no: None,
                        national_id: None,
                        phone: None,
                        email: None,
                        created_at: &at,
                        updated_at: &at,
                        created_by: Some(&actor_id),
                    },
                )?;
            }
            record_audit(
                connection,
                Some(&actor_id),
                "set_member_role",
                "clinic_member",
                &profile_id,
                Some(json!({ "role": role.as_str(), "clinic_id": clinic_id })),
                &at,
            )
        })
    })
    .await
}

pub async fn remove_member(
    pool: &DbPool,
    actor: &ActorContext,
    profile_id: String,
) -> Result<(), AuthError> {
    actor.require_administrator()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let (actor_id, session_id) = (actor.profile.id.clone(), actor.session_id.clone());
    auth_server::with_conn(pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let at = auth_server::now();
            require_staff_admin(connection, &clinic_id, &actor_id, &session_id, &at)?;
            let member = db::membership_for_admin(connection, &clinic_id, &profile_id)?
                .ok_or_else(|| AuthError::NotFound("Miembro no encontrado.".to_owned()))?;
            protect_last_admin(connection, &member)?;
            db::delete_clinic_member(connection, &clinic_id, &profile_id)?;
            record_audit(
                connection,
                Some(&actor_id),
                "remove_member",
                "clinic_member",
                &profile_id,
                Some(json!({ "clinic_id": clinic_id })),
                &at,
            )
        })
    })
    .await
}

pub async fn disable_profile(
    pool: &DbPool,
    actor: &ActorContext,
    profile_id: String,
    disabled: bool,
) -> Result<(), AuthError> {
    actor.require_administrator()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let (actor_id, session_id) = (actor.profile.id.clone(), actor.session_id.clone());
    auth_server::with_conn(pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let at = auth_server::now();
            require_staff_admin(connection, &clinic_id, &actor_id, &session_id, &at)?;
            let member = db::membership_for_admin(connection, &clinic_id, &profile_id)?
                .ok_or_else(|| AuthError::NotFound("Miembro no encontrado.".to_owned()))?;
            if disabled {
                protect_last_admin(connection, &member)?;
            } else if !db::has_other_membership(connection, &clinic_id, &profile_id)?
                && db::find_profile_by_id(connection, &profile_id)?
                    .is_some_and(|profile| profile.status == "disabled")
            {
                db::update_profile_status(connection, &profile_id, "active", &at)?;
            }
            let status = if disabled { "disabled" } else { "active" };
            db::update_membership_status(connection, &clinic_id, &profile_id, status, &at)?;
            record_audit(
                connection,
                Some(&actor_id),
                "disable_profile",
                "profile",
                &profile_id,
                Some(json!({ "status": status, "clinic_id": clinic_id })),
                &at,
            )
        })
    })
    .await
}

pub async fn update_profile(
    pool: &DbPool,
    actor: &ActorContext,
    input: ProfileUpdate,
) -> Result<db::Profile, AuthError> {
    let display_name = input.display_name.trim().to_owned();
    if display_name.is_empty() {
        return Err(AuthError::BadRequest(
            "Ingresa un nombre visible.".to_owned(),
        ));
    }
    if display_name.chars().count() > 120 {
        return Err(AuthError::BadRequest(
            "El nombre visible es demasiado largo.".to_owned(),
        ));
    }
    let profile_id = actor.profile.id.clone();
    let user_id = actor.user.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            db::update_profile_display_name(connection, &profile_id, &display_name, &at)?;
            db::update_user_display_name(connection, &user_id, &display_name, &at)?;
            record_audit(
                connection,
                Some(&profile_id),
                "update_profile",
                "profile",
                &profile_id,
                Some(json!({ "display_name": display_name })),
                &at,
            )?;
            db::find_profile_by_id(connection, &profile_id)?
                .ok_or_else(|| AuthError::NotFound("Perfil no encontrado.".to_owned()))
        })
    })
    .await
}

pub async fn update_doctor(
    pool: &DbPool,
    actor: &ActorContext,
    input: DoctorUpdate,
) -> Result<db::Doctor, AuthError> {
    if actor.role() != Some(Role::Doctor) {
        return Err(AuthError::Forbidden(
            "Se requiere el rol de doctor.".to_owned(),
        ));
    }
    let profile_id = actor.profile.id.clone();
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let fields = db::DoctorFields {
                specialty: input.specialty.as_deref(),
                license_no: input.license_no.as_deref(),
                national_id: input.national_id.as_deref(),
                phone: input.phone.as_deref(),
                email: input.email.as_deref(),
            };
            let existing = db::find_doctor_by_profile_id(connection, &profile_id)?;
            let doctor_id = match existing {
                Some(doctor) => {
                    db::update_doctor(connection, &doctor.id, &fields, &at)?;
                    doctor.id
                }
                None => {
                    let doctor_id = Uuid::now_v7().to_string();
                    db::insert_doctor(
                        connection,
                        &NewDoctor {
                            id: &doctor_id,
                            profile_id: &profile_id,
                            specialty: fields.specialty,
                            license_no: fields.license_no,
                            national_id: fields.national_id,
                            phone: fields.phone,
                            email: fields.email,
                            created_at: &at,
                            updated_at: &at,
                            created_by: Some(&actor_id),
                        },
                    )?;
                    doctor_id
                }
            };
            record_audit(
                connection,
                Some(&actor_id),
                "update_doctor",
                "doctor",
                &doctor_id,
                None,
                &at,
            )?;
            db::find_doctor_by_profile_id(connection, &profile_id)?
                .ok_or_else(|| AuthError::NotFound("Doctor no encontrado.".to_owned()))
        })
    })
    .await
}

fn clean_name(value: &str) -> Result<String, AuthError> {
    let name = value.trim().to_owned();
    if name.is_empty() {
        return Err(AuthError::BadRequest(
            "Ingresa el nombre del paciente.".to_owned(),
        ));
    }
    if name.chars().count() > 200 {
        return Err(AuthError::BadRequest(
            "El nombre del paciente es demasiado largo.".to_owned(),
        ));
    }
    Ok(name)
}

fn clean_optional(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn clean_birth_date(value: Option<String>) -> Result<Option<String>, AuthError> {
    let Some(date) = clean_optional(value) else {
        return Ok(None);
    };
    NaiveDate::parse_from_str(&date, "%Y-%m-%d")
        .map_err(|_| AuthError::BadRequest("Ingresa una fecha de nacimiento válida.".to_owned()))?;
    Ok(Some(date))
}

fn clean_sex(value: Option<String>) -> Result<Option<String>, AuthError> {
    let Some(sex) = clean_optional(value) else {
        return Ok(None);
    };
    match sex.as_str() {
        "male" | "female" | "other" | "unspecified" => Ok(Some(sex)),
        _ => Err(AuthError::BadRequest(
            "Selecciona un sexo válido.".to_owned(),
        )),
    }
}

fn normalize_name(value: &str) -> String {
    value
        .case_fold()
        .collect::<String>()
        .nfd()
        .filter(|character| !is_combining_mark(*character))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub async fn create_patient(
    pool: &DbPool,
    actor: &ActorContext,
    input: PatientInput,
    confirm_duplicate: bool,
) -> Result<PatientCreateOutcome, AuthError> {
    actor.require_patient_write()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let full_name = clean_name(&input.full_name)?;
    let national_id = clean_optional(input.national_id);
    let birth_date = clean_birth_date(input.birth_date)?;
    let sex = clean_sex(input.sex)?;
    let phone = clean_optional(input.phone);
    let notes = clean_optional(input.notes);
    let medical_record_no = clean_optional(input.medical_record_no);
    let allergies = clean_optional(input.allergies);
    let normalized_name = normalize_name(&full_name);
    let client_id = input
        .client_id
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            if let Some(client_id) = client_id.as_deref() {
                if let Some(existing) =
                    db::find_patient_by_client_id(connection, &clinic_id, client_id)?
                {
                    return Ok(PatientCreateOutcome::Created(existing));
                }
            }
            if let Some(national_id) = national_id.as_deref() {
                if db::find_patient_id_by_national_id(connection, &clinic_id, national_id)?
                    .is_some()
                {
                    return Err(AuthError::DuplicateNationalId);
                }
            }
            if !confirm_duplicate {
                let duplicates: Vec<String> = db::list_patient_names(connection, &clinic_id)?
                    .into_iter()
                    .filter_map(|(id, name)| {
                        (normalize_name(&name) == normalized_name).then_some(id)
                    })
                    .collect();
                if !duplicates.is_empty() {
                    return Ok(PatientCreateOutcome::LikelyDuplicate(duplicates));
                }
            }
            let id = Uuid::now_v7().to_string();
            let inserted = db::insert_patient(
                connection,
                &db::NewPatient {
                    id: &id,
                    clinic_id: &clinic_id,
                    full_name: &full_name,
                    national_id: national_id.as_deref(),
                    birth_date: birth_date.as_deref(),
                    sex: sex.as_deref(),
                    phone: phone.as_deref(),
                    notes: notes.as_deref(),
                    medical_record_no: medical_record_no.as_deref(),
                    allergies: allergies.as_deref(),
                    client_id: client_id.as_deref(),
                    deleted_at: None,
                    created_at: &at,
                    updated_at: &at,
                    created_by: Some(&actor_id),
                },
            );
            match inserted {
                Err(diesel::result::Error::DatabaseError(
                    diesel::result::DatabaseErrorKind::UniqueViolation,
                    _,
                )) => return Err(AuthError::DuplicateNationalId),
                Err(error) => return Err(error.into()),
                Ok(_) => {}
            }
            record_audit(
                connection,
                Some(&actor_id),
                "create_patient",
                "patient",
                &id,
                None,
                &at,
            )?;
            db::find_patient_by_id(connection, &clinic_id, &id)?
                .map(PatientCreateOutcome::Created)
                .ok_or_else(|| AuthError::NotFound("Paciente no encontrado.".to_owned()))
        })
    })
    .await
}

pub async fn update_patient(
    pool: &DbPool,
    actor: &ActorContext,
    patient_id: String,
    input: PatientUpdate,
) -> Result<db::Patient, AuthError> {
    actor.require_patient_write()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let existing = db::find_patient_by_id(connection, &clinic_id, &patient_id)?
                .ok_or_else(|| AuthError::NotFound("Paciente no encontrado.".to_owned()))?;
            let full_name = match input.full_name.as_deref() {
                Some(value) => clean_name(value)?,
                None => existing.full_name.clone(),
            };
            let national_id = match input.national_id.as_deref() {
                Some(value) => clean_optional(Some(value.to_owned())),
                None => existing.national_id.clone(),
            };
            let birth_date = match input.birth_date.as_deref() {
                Some(value) => clean_birth_date(Some(value.to_owned()))?,
                None => existing.birth_date.clone(),
            };
            let sex = match input.sex.as_deref() {
                Some(value) => clean_sex(Some(value.to_owned()))?,
                None => existing.sex.clone(),
            };
            let phone = match input.phone.as_deref() {
                Some(value) => clean_optional(Some(value.to_owned())),
                None => existing.phone.clone(),
            };
            let notes = match input.notes.as_deref() {
                Some(value) => clean_optional(Some(value.to_owned())),
                None => existing.notes.clone(),
            };
            let medical_record_no = match input.medical_record_no.as_deref() {
                Some(value) => clean_optional(Some(value.to_owned())),
                None => existing.medical_record_no.clone(),
            };
            let allergies = match input.allergies.as_deref() {
                Some(value) => clean_optional(Some(value.to_owned())),
                None => existing.allergies.clone(),
            };
            if let Some(national_id) = national_id.as_deref() {
                if let Some(other_id) =
                    db::find_patient_id_by_national_id(connection, &clinic_id, national_id)?
                {
                    if other_id != patient_id {
                        return Err(AuthError::DuplicateNationalId);
                    }
                }
            }
            let updated = db::update_patient(
                connection,
                &clinic_id,
                &patient_id,
                &db::PatientFields {
                    full_name: &full_name,
                    national_id: national_id.as_deref(),
                    birth_date: birth_date.as_deref(),
                    sex: sex.as_deref(),
                    phone: phone.as_deref(),
                    notes: notes.as_deref(),
                    medical_record_no: medical_record_no.as_deref(),
                    allergies: allergies.as_deref(),
                },
                &at,
            );
            match updated {
                Err(diesel::result::Error::DatabaseError(
                    diesel::result::DatabaseErrorKind::UniqueViolation,
                    _,
                )) => return Err(AuthError::DuplicateNationalId),
                Err(error) => return Err(error.into()),
                Ok(_) => {}
            }
            record_audit(
                connection,
                Some(&actor_id),
                "update_patient",
                "patient",
                &patient_id,
                None,
                &at,
            )?;
            db::find_patient_by_id(connection, &clinic_id, &patient_id)?
                .ok_or_else(|| AuthError::NotFound("Paciente no encontrado.".to_owned()))
        })
    })
    .await
}

pub async fn search_patients(
    pool: &DbPool,
    actor: &ActorContext,
    query: Option<String>,
) -> Result<Vec<db::Patient>, AuthError> {
    actor.require_patient_read()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let query = query
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let found = db::search_patients(connection, &clinic_id, query.as_deref(), 50)?;
            if found.is_empty() {
                record_audit(
                    connection,
                    Some(&actor_id),
                    "sensitive_read",
                    "patient",
                    &clinic_id,
                    Some(json!({ "via": "search", "results": 0 })),
                    &at,
                )?;
            } else {
                for patient in &found {
                    record_audit(
                        connection,
                        Some(&actor_id),
                        "sensitive_read",
                        "patient",
                        &patient.id,
                        Some(json!({ "via": "search" })),
                        &at,
                    )?;
                }
            }
            Ok(found)
        })
    })
    .await
}

pub async fn get_patient(
    pool: &DbPool,
    actor: &ActorContext,
    patient_id: String,
) -> Result<db::Patient, AuthError> {
    actor.require_patient_read()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let patient = db::find_patient_by_id(connection, &clinic_id, &patient_id)?;
            record_audit(
                connection,
                Some(&actor_id),
                "sensitive_read",
                "patient",
                &patient_id,
                Some(json!({ "via": "detail", "found": patient.is_some() })),
                &at,
            )?;
            patient.ok_or_else(|| AuthError::NotFound("Paciente no encontrado.".to_owned()))
        })
    })
    .await
}

pub async fn soft_delete_patient(
    pool: &DbPool,
    actor: &ActorContext,
    patient_id: String,
) -> Result<(), AuthError> {
    actor.require_patient_write()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            db::find_patient_by_id(connection, &clinic_id, &patient_id)?
                .ok_or_else(|| AuthError::NotFound("Paciente no encontrado.".to_owned()))?;
            db::soft_delete_patient(connection, &clinic_id, &patient_id, &at)?;
            record_audit(
                connection,
                Some(&actor_id),
                "delete_patient",
                "patient",
                &patient_id,
                None,
                &at,
            )
        })
    })
    .await
}

pub struct TemplateVersionInput {
    pub doc_json: String,
    pub theme: Option<String>,
}

fn template_name(value: &str) -> Result<String, AuthError> {
    let name = value.trim().to_owned();
    if name.is_empty() {
        return Err(AuthError::BadRequest(
            "Escribe el nombre de la plantilla.".to_owned(),
        ));
    }
    if name.chars().count() > 120 {
        return Err(AuthError::BadRequest(
            "El nombre de la plantilla es demasiado largo.".to_owned(),
        ));
    }
    Ok(name)
}

fn template_document(value: &str) -> Result<String, AuthError> {
    let document = crate::forms::parse_document(value).map_err(AuthError::BadRequest)?;
    serde_json::to_string(&document).map_err(|_| AuthError::Internal)
}

fn template_theme(value: Option<String>) -> Result<String, AuthError> {
    let raw = value.unwrap_or_else(|| "{\"margin_mm\":15}".to_owned());
    let parsed: Value = serde_json::from_str(&raw)
        .map_err(|_| AuthError::BadRequest("El tema de la plantilla no es válido.".to_owned()))?;
    let Some(object) = parsed.as_object() else {
        return Err(AuthError::BadRequest(
            "El tema de la plantilla debe ser un objeto.".to_owned(),
        ));
    };
    if let Some(margin) = object.get("margin_mm") {
        let Some(margin) = margin.as_u64() else {
            return Err(AuthError::BadRequest(
                "El margen debe ser un número entero en milímetros.".to_owned(),
            ));
        };
        if !(5..=40).contains(&margin) {
            return Err(AuthError::BadRequest(
                "El margen debe estar entre 5 y 40 mm.".to_owned(),
            ));
        }
    }
    serde_json::to_string(&parsed).map_err(|_| AuthError::Internal)
}

fn canonical_variables() -> Result<String, AuthError> {
    serde_json::to_string(&crate::forms::TEMPLATE_VARIABLES).map_err(|_| AuthError::Internal)
}

fn template_access(
    is_administrator: bool,
    is_nursing: bool,
    doctor_id: Option<&str>,
    clinic_id: Option<&str>,
    template: &db::Template,
    write: bool,
) -> Result<(), AuthError> {
    if clinic_id.is_none() || template.clinic_id.as_deref() != clinic_id {
        return Err(AuthError::NotFound("Plantilla no encontrada.".to_owned()));
    }
    let own = template.owner_type == "doctor" && Some(template.owner_id.as_str()) == doctor_id;
    let clinic_master =
        template.owner_type == "clinic" && Some(template.owner_id.as_str()) == clinic_id;
    if own || (clinic_master && (is_administrator || (!write && (is_nursing || doctor_id.is_some())))) {
        return Ok(());
    }
    Err(AuthError::NotFound("Plantilla no encontrada.".to_owned()))
}

pub async fn list_templates(
    pool: &DbPool,
    actor: &ActorContext,
) -> Result<Vec<(db::Template, Option<db::TemplateVersion>)>, AuthError> {
    let is_administrator = actor.can_administer();
    let is_nursing = actor.role() == Some(Role::Nursing);
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let clinic_id = actor.clinic_id()?.to_owned();
    if !is_administrator && !is_nursing && doctor_id.is_none() {
        return Err(AuthError::Forbidden(
            "El rol de doctor es necesario para ver plantillas.".to_owned(),
        ));
    }
    auth_server::with_conn(pool, move |connection| {
        let mut rows = Vec::new();
        if let Some(doctor_id) = doctor_id.as_deref() {
            rows.extend(db::list_templates_by_owner(
                connection, &clinic_id, "doctor", doctor_id,
            )?);
        }
        rows.extend(db::list_templates_by_owner(
            connection, &clinic_id, "clinic", &clinic_id,
        )?);
        let mut result = Vec::with_capacity(rows.len());
        for template in rows {
            let version = match template.current_version_id.as_deref() {
                Some(id) => db::find_template_version(connection, &template.id, id)?,
                None => None,
            };
            result.push((template, version));
        }
        let mut previous = String::new();
        for (template_id, version_id) in crate::template_sharing::approved_versions(connection, &clinic_id, None)? {
            if template_id == previous {
                continue;
            }
            previous = template_id;
            let template = db::find_template_by_id(connection, &previous)?.ok_or(AuthError::Internal)?;
            if Some(template.owner_id.as_str()) == doctor_id.as_deref() {
                continue;
            }
            let version = db::find_template_version(connection, &template.id, &version_id)?.ok_or(AuthError::Internal)?;
            result.push((shared_template_head(template, &version), Some(version)));
        }
        Ok(result)
    })
    .await
}

fn shared_template_head(mut template: db::Template, version: &db::TemplateVersion) -> db::Template {
    template.current_version_id = Some(version.id.clone());
    template.status = "published".to_owned();
    template.updated_at.clone_from(&version.updated_at);
    template.client_id = None;
    template
}

pub async fn get_template(
    pool: &DbPool,
    actor: &ActorContext,
    template_id: String,
) -> Result<(db::Template, Vec<db::TemplateVersion>), AuthError> {
    let is_administrator = actor.can_administer();
    let is_nursing = actor.role() == Some(Role::Nursing);
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let clinic_id = actor.clinic_id()?.to_owned();
    auth_server::with_conn(pool, move |connection| {
        let template = db::find_template_by_id(connection, &template_id)?
            .ok_or_else(|| AuthError::NotFound("Plantilla no encontrada.".to_owned()))?;
        match template_access(
            is_administrator,
            is_nursing,
            doctor_id.as_deref(),
            Some(&clinic_id),
            &template,
            false,
        ) {
            Ok(()) => {
                let versions = db::list_template_versions(connection, &template.id)?;
                Ok((template, versions))
            }
            Err(error) => {
                if !(is_administrator || is_nursing || doctor_id.is_some())
                    || template.owner_type != "doctor"
                    || template.clinic_id.as_deref() != Some(&clinic_id)
                {
                    return Err(error);
                }
                let versions = crate::template_sharing::approved_versions(connection, &clinic_id, Some(&template.id))?
                    .into_iter()
                    .map(|(_, version)| db::find_template_version(connection, &template.id, &version)?.ok_or(AuthError::Internal))
                    .collect::<Result<Vec<_>, _>>()?;
                let version = versions.first().ok_or(error)?;
                Ok((shared_template_head(template, version), versions))
            }
        }
    })
    .await
}

pub async fn create_template(
    pool: &DbPool,
    actor: &ActorContext,
    name: String,
    owner_type: Option<String>,
    client_id: Option<String>,
    preset: Option<String>,
) -> Result<db::Template, AuthError> {
    let name = template_name(&name)?;
    let is_administrator = actor.can_administer();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let clinic_id = actor.clinic_id()?.to_owned();
    let preset = preset.unwrap_or_else(|| "blank".to_owned());
    if preset != "blank" && preset != "hvq" {
        return Err(AuthError::BadRequest(
            "El tipo de plantilla no es válido.".to_owned(),
        ));
    }
    let seed = if preset == "hvq" {
        let doc = crate::forms::hvq_preset_document();
        let doc_json = serde_json::to_string(&doc).map_err(|_| AuthError::Internal)?;
        Some((doc_json, "{\"margin_mm\":8}".to_owned()))
    } else {
        None
    };
    let (seed_doc, seed_theme, seed_variables): (Option<String>, Option<String>, Option<String>) =
        match seed.as_ref() {
            Some((raw_doc, raw_theme)) => (
                Some(template_document(raw_doc)?),
                Some(template_theme(Some(raw_theme.clone()))?),
                Some(canonical_variables()?),
            ),
            None => (None, None, None),
        };
    let requested = owner_type.unwrap_or_else(|| {
        if is_administrator {
            "clinic".to_owned()
        } else {
            "doctor".to_owned()
        }
    });
    let (owner_type, owner_id) = match requested.as_str() {
        "clinic" if is_administrator => ("clinic".to_owned(), clinic_id.clone()),
        "doctor" => (
            "doctor".to_owned(),
            doctor_id
                .clone()
                .ok_or_else(|| AuthError::Forbidden("El rol de doctor es necesario.".to_owned()))?,
        ),
        _ => return Err(AuthError::Forbidden("No puedes crear este tipo de plantilla.".to_owned())),
    };
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let client_id = client_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            if let Some(client_id) = client_id {
                if let Some(existing) = db::find_template_by_client_id(connection, client_id)? {
                    if existing.clinic_id.as_deref() != Some(&clinic_id)
                        || existing.owner_type != owner_type
                        || existing.owner_id != owner_id
                        || existing.created_by.as_deref() != Some(&actor_id)
                    {
                        return Err(AuthError::NotFound("Plantilla no encontrada.".to_owned()));
                    }
                    return Ok(existing);
                }
            }
            let id = Uuid::now_v7().to_string();
            db::insert_template(
                connection,
                &db::NewTemplate {
                    id: &id,
                    clinic_id: &clinic_id,
                    owner_type: &owner_type,
                    owner_id: &owner_id,
                    name: &name,
                    current_version_id: None,
                    status: "draft",
                    client_id,
                    created_at: &at,
                    updated_at: &at,
                    created_by: Some(&actor_id),
                },
            )?;
            record_audit(
                connection,
                Some(&actor_id),
                "create_template",
                "template",
                &id,
                Some(json!({ "owner_type": owner_type, "name": name })),
                &at,
            )?;
            if let Some(((seed_doc, seed_theme), seed_variables)) = seed_doc
                .as_ref()
                .zip(seed_theme.as_ref())
                .zip(seed_variables.as_ref())
            {
                let seeded_version_id = Uuid::now_v7().to_string();
                db::insert_template_version(
                    connection,
                    &db::NewTemplateVersion {
                        id: &seeded_version_id,
                        template_id: &id,
                        version_no: 1,
                        doc_json: seed_doc,
                        variables_spec: seed_variables,
                        theme: Some(seed_theme),
                        status: "draft",
                        created_at: &at,
                        updated_at: &at,
                        created_by: Some(&actor_id),
                    },
                )?;
            }
            db::find_template_by_id(connection, &id)?
                .ok_or_else(|| AuthError::NotFound("Plantilla no encontrada.".to_owned()))
        })
    })
    .await
}

fn validated_template_assets(
    connection: &mut SqliteConnection,
    template: &db::Template,
    doc_json: &str,
) -> Result<crate::forms::TemplateDocument, AuthError> {
    let document = crate::forms::parse_document(doc_json).map_err(AuthError::BadRequest)?;
    for asset_id in document
        .images
        .iter()
        .filter_map(|image| image.asset_id.as_deref())
        .chain(document.letterhead.logo_asset_id.as_deref())
    {
        db::find_asset_by_id(connection, asset_id)?
            .filter(|asset| {
                template.clinic_id.as_deref() == Some(asset.clinic_id.as_str())
                    && asset.status == "ready"
                    && (asset.owner_type == "clinic"
                        || (template.owner_type == "doctor"
                            && doctor_owns_asset(asset, Some(&template.owner_id))))
            })
            .ok_or_else(|| {
                AuthError::BadRequest(
                    "La plantilla referencia una imagen que no está disponible.".to_owned(),
                )
            })?;
    }
    Ok(document)
}

pub async fn create_template_version(
    pool: &DbPool,
    actor: &ActorContext,
    template_id: String,
    input: TemplateVersionInput,
) -> Result<db::TemplateVersion, AuthError> {
    let doc_json = template_document(&input.doc_json)?;
    let theme = template_theme(input.theme)?;
    let variables_spec = canonical_variables()?;
    let is_administrator = actor.can_administer();
    let is_nursing = false;
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let clinic_id = actor.clinic.as_ref().map(|clinic| clinic.id.clone());
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let template = db::find_template_by_id(connection, &template_id)?
                .ok_or_else(|| AuthError::NotFound("Plantilla no encontrada.".to_owned()))?;
            template_access(
                is_administrator,
                is_nursing,
                doctor_id.as_deref(),
                clinic_id.as_deref(),
                &template,
                true,
            )?;
            if template.status == "archived" {
                return Err(AuthError::Conflict(
                    "La plantilla está archivada.".to_owned(),
                ));
            }
            validated_template_assets(connection, &template, &doc_json)?;
            let version_no =
                db::latest_template_version_no(connection, &template_id)?.unwrap_or(0) + 1;
            let id = Uuid::now_v7().to_string();
            db::insert_template_version(
                connection,
                &db::NewTemplateVersion {
                    id: &id,
                    template_id: &template.id,
                    version_no,
                    doc_json: &doc_json,
                    variables_spec: &variables_spec,
                    theme: Some(&theme),
                    status: "draft",
                    created_at: &at,
                    updated_at: &at,
                    created_by: Some(&actor_id),
                },
            )?;
            record_audit(
                connection,
                Some(&actor_id),
                "create_template_version",
                "template_version",
                &id,
                Some(json!({ "template_id": template.id, "version_no": version_no })),
                &at,
            )?;
            db::find_template_version(connection, &template.id, &id)?
                .ok_or_else(|| AuthError::NotFound("Versión no encontrada.".to_owned()))
        })
    })
    .await
}

pub async fn update_template_version(
    pool: &DbPool,
    actor: &ActorContext,
    template_id: String,
    version_id: String,
    input: TemplateVersionInput,
) -> Result<db::TemplateVersion, AuthError> {
    let doc_json = template_document(&input.doc_json)?;
    let theme = template_theme(input.theme)?;
    let variables_spec = canonical_variables()?;
    let is_administrator = actor.can_administer();
    let is_nursing = false;
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let clinic_id = actor.clinic.as_ref().map(|clinic| clinic.id.clone());
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let template = db::find_template_by_id(connection, &template_id)?
                .ok_or_else(|| AuthError::NotFound("Plantilla no encontrada.".to_owned()))?;
            template_access(
                is_administrator,
                is_nursing,
                doctor_id.as_deref(),
                clinic_id.as_deref(),
                &template,
                true,
            )?;
            if template.status == "archived" {
                return Err(AuthError::Conflict(
                    "La plantilla está archivada.".to_owned(),
                ));
            }
            let version = db::find_template_version(connection, &template.id, &version_id)?
                .ok_or_else(|| AuthError::NotFound("Versión no encontrada.".to_owned()))?;
            validated_template_assets(connection, &template, &doc_json)?;
            let updated = db::update_template_version_draft(
                connection,
                &version.id,
                &doc_json,
                &variables_spec,
                Some(&theme),
                &at,
            )?;
            if updated == 0 {
                return Err(AuthError::Conflict(
                    "Una versión publicada es inmutable.".to_owned(),
                ));
            }
            record_audit(
                connection,
                Some(&actor_id),
                "update_template_version",
                "template_version",
                &version.id,
                Some(json!({ "template_id": template.id, "version_no": version.version_no })),
                &at,
            )?;
            db::find_template_version(connection, &template.id, &version.id)?
                .ok_or_else(|| AuthError::NotFound("Versión no encontrada.".to_owned()))
        })
    })
    .await
}

pub async fn publish_template_version(
    pool: &DbPool,
    actor: &ActorContext,
    template_id: String,
    version_id: String,
) -> Result<db::Template, AuthError> {
    let is_administrator = actor.can_administer();
    let is_nursing = actor.role() == Some(Role::Nursing);
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let clinic_id = actor.clinic.as_ref().map(|clinic| clinic.id.clone());
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let template = db::find_template_by_id(connection, &template_id)?
                .ok_or_else(|| AuthError::NotFound("Plantilla no encontrada.".to_owned()))?;
            template_access(
                is_administrator,
                is_nursing,
                doctor_id.as_deref(),
                clinic_id.as_deref(),
                &template,
                true,
            )?;
            if template.status == "archived" {
                return Err(AuthError::Conflict(
                    "La plantilla está archivada.".to_owned(),
                ));
            }
            let version = db::find_template_version(connection, &template.id, &version_id)?
                .ok_or_else(|| AuthError::NotFound("Versión no encontrada.".to_owned()))?;
            if version.status == "published" {
                db::set_template_published(connection, &template.id, &version.id, &at)?;
                return db::find_template_by_id(connection, &template.id)?
                    .ok_or_else(|| AuthError::NotFound("Plantilla no encontrada.".to_owned()));
            }
            let published = db::publish_template_version_row(connection, &version.id, &at)?;
            if published == 0 {
                return Err(AuthError::Conflict(
                    "La versión ya está publicada y es inmutable.".to_owned(),
                ));
            }
            db::set_template_published(connection, &template.id, &version.id, &at)?;
            let document = validated_template_assets(connection, &template, &version.doc_json)?;
            let mut asset_ids: Vec<String> = document
                .images
                .into_iter()
                .filter_map(|image| image.asset_id)
                .collect();
            if let Some(logo) = document.letterhead.logo_asset_id {
                asset_ids.push(logo);
            }
            asset_ids.sort();
            asset_ids.dedup();
            for asset_id in asset_ids {
                db::insert_template_version_asset(connection, &version.id, &asset_id)?;
            }
            record_audit(
                connection,
                Some(&actor_id),
                "publish_template_version",
                "template_version",
                &version.id,
                Some(json!({ "template_id": template.id, "version_no": version.version_no })),
                &at,
            )?;
            db::find_template_by_id(connection, &template.id)?
                .ok_or_else(|| AuthError::NotFound("Plantilla no encontrada.".to_owned()))
        })
    })
    .await
}

pub async fn archive_template(
    pool: &DbPool,
    actor: &ActorContext,
    template_id: String,
) -> Result<db::Template, AuthError> {
    let is_administrator = actor.can_administer();
    let is_nursing = actor.role() == Some(Role::Nursing);
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let clinic_id = actor.clinic.as_ref().map(|clinic| clinic.id.clone());
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let template = db::find_template_by_id(connection, &template_id)?
                .ok_or_else(|| AuthError::NotFound("Plantilla no encontrada.".to_owned()))?;
            template_access(
                is_administrator,
                is_nursing,
                doctor_id.as_deref(),
                clinic_id.as_deref(),
                &template,
                true,
            )?;
            if template.status != "archived" {
                db::archive_template_row(connection, &template.id, &at)?;
                record_audit(
                    connection,
                    Some(&actor_id),
                    "archive_template",
                    "template",
                    &template.id,
                    None,
                    &at,
                )?;
            }
            db::find_template_by_id(connection, &template.id)?
                .ok_or_else(|| AuthError::NotFound("Plantilla no encontrada.".to_owned()))
        })
    })
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKind {
    Image,
    Logo,
}

impl AssetKind {
    fn as_db(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Logo => "logo",
        }
    }
}

#[derive(Debug)]
pub struct UploadFile {
    pub file_name: Option<String>,
    pub bytes: Vec<u8>,
}

#[derive(Debug)]
pub struct ClinicSettings {
    pub clinic: db::Clinic,
    pub logo: Option<db::Asset>,
}

fn upload_owner(
    actor: &ActorContext,
    kind: AssetKind,
) -> Result<(&'static str, String, String), AuthError> {
    let clinic_id = actor.clinic_id()?.to_owned();
    match kind {
        AssetKind::Logo => {
            actor.require_administrator()?;
            Ok(("clinic", clinic_id.clone(), clinic_id))
        }
        AssetKind::Image => match actor.role() {
            _ if actor.can_administer() => Ok(("clinic", clinic_id.clone(), clinic_id)),
            Some(Role::Doctor) => {
                let doctor_id = actor
                    .doctor
                    .as_ref()
                    .map(|doctor| doctor.id.clone())
                    .ok_or_else(|| {
                        AuthError::Forbidden(
                            "El perfil de doctor es necesario para subir imágenes.".to_owned(),
                        )
                    })?;
                Ok(("doctor", doctor_id, clinic_id))
            }
            _ => Err(AuthError::Forbidden(
                "Solo el administrador y el doctor pueden subir imágenes.".to_owned(),
            )),
        },
    }
}

pub async fn authorize_template_image_upload(
    pool: &DbPool,
    actor: &ActorContext,
    template_id: String,
) -> Result<(), AuthError> {
    upload_owner(actor, AssetKind::Image)?;
    let is_administrator = actor.can_administer();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let clinic_id = actor.clinic_id()?.to_owned();
    auth_server::with_conn(pool, move |connection| {
        let template = db::find_template_by_id(connection, &template_id)?
            .ok_or_else(|| AuthError::NotFound("Plantilla no encontrada.".to_owned()))?;
        template_access(
            is_administrator,
            false,
            doctor_id.as_deref(),
            Some(&clinic_id),
            &template,
            true,
        )?;
        if template.status == "archived" {
            return Err(AuthError::Conflict(
                "La plantilla está archivada.".to_owned(),
            ));
        }
        Ok(())
    })
    .await
}

pub async fn upload_asset(
    pool: &DbPool,
    storage: &crate::assets::AssetStorage,
    actor: &ActorContext,
    kind: AssetKind,
    file: UploadFile,
) -> Result<db::Asset, AuthError> {
    let (owner_type, owner_id, clinic_id) = upload_owner(actor, kind)?;
    if file.bytes.is_empty() {
        return Err(AuthError::BadRequest("Adjunta una imagen.".to_owned()));
    }
    let bytes = file.bytes;
    let processed = tokio::task::spawn_blocking(move || crate::assets::process_image(&bytes))
        .await
        .map_err(|_| AuthError::Internal)??;
    let actor_id = actor.profile.id.clone();
    let asset_id = Uuid::now_v7().to_string();
    let object_key = crate::assets::object_key(&clinic_id, &asset_id);
    let original_name = file
        .file_name
        .map(|name| name.trim().chars().take(200).collect::<String>())
        .filter(|name| !name.is_empty());
    let content_type = processed.content_type.to_owned();
    let put_content_type = content_type.clone();
    let sha256 = processed.sha256.clone();
    let size_bytes = processed.bytes.len() as i32;
    let width = processed.width as i32;
    let height = processed.height as i32;
    let kind_db = kind.as_db();
    let owner_type = owner_type.to_owned();
    let staged_id = asset_id.clone();
    let staged_clinic = clinic_id.clone();
    let staged_key = object_key.clone();
    let staged_actor = actor_id.clone();
    let staged_content_type = content_type.clone();
    let staged_sha256 = sha256.clone();
    let staged_pending = auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            if kind == AssetKind::Image
                && db::count_assets_by_kind(connection, &staged_clinic, "image")? >= 1
            {
                return Err(AuthError::ImageQuotaExceeded);
            }
            db::insert_asset(
                connection,
                &db::NewAsset {
                    id: &staged_id,
                    clinic_id: &staged_clinic,
                    object_key: &staged_key,
                    owner_type: &owner_type,
                    owner_id: &owner_id,
                    kind: kind_db,
                    original_name: original_name.as_deref(),
                    content_type: &staged_content_type,
                    size_bytes,
                    sha256: &staged_sha256,
                    width: Some(width),
                    height: Some(height),
                    status: "pending",
                    deleted_at: None,
                    created_at: &at,
                    updated_at: &at,
                    created_by: Some(&staged_actor),
                },
            )?;
            Ok(())
        })
    })
    .await;
    staged_pending?;
    if let Err(error) = storage
        .put_object(&object_key, &put_content_type, &processed.bytes)
        .await
    {
        let cleanup_id = asset_id.clone();
        let _ = auth_server::with_conn(pool, move |connection| {
            db::hard_delete_asset(connection, &cleanup_id)?;
            Ok(())
        })
        .await;
        let _ = storage.delete_object(&object_key).await;
        return Err(error);
    }
    let ready_id = asset_id.clone();
    let ready_clinic = clinic_id.clone();
    let ready_actor = actor_id.clone();
    let ready = auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            db::mark_asset_ready(connection, &ready_id, &at)?;
            record_audit(
                connection,
                Some(&ready_actor),
                "asset_upload",
                "asset",
                &ready_id,
                Some(json!({
                    "kind": kind_db,
                    "size_bytes": size_bytes,
                    "content_type": content_type,
                    "width": width,
                    "height": height,
                    "sha256": sha256,
                })),
                &at,
            )?;
            let mut replaced = Vec::new();
            if kind == AssetKind::Logo {
                for previous in db::list_assets_by_kind(connection, &ready_clinic, "logo")? {
                    if previous.id == ready_id
                        || previous.status != "ready"
                        || db::count_asset_references(connection, &previous.id)? > 0
                    {
                        continue;
                    }
                    db::soft_delete_asset(connection, &previous.id, &at)?;
                    record_audit(
                        connection,
                        Some(&ready_actor),
                        "asset_delete",
                        "asset",
                        &previous.id,
                        Some(json!({ "kind": "logo", "replaced": true })),
                        &at,
                    )?;
                    replaced.push(previous.object_key);
                }
                db::set_clinic_logo(connection, &ready_clinic, Some(&ready_id), &at)?;
            }
            let asset = db::find_asset_by_id(connection, &ready_id)?
                .ok_or_else(|| AuthError::NotFound("Imagen no encontrada.".to_owned()))?;
            Ok((asset, replaced))
        })
    })
    .await?;
    for key in ready.1 {
        let _ = storage.delete_object(&key).await;
    }
    Ok(ready.0)
}

pub async fn delete_asset(
    pool: &DbPool,
    storage: &crate::assets::AssetStorage,
    actor: &ActorContext,
    asset_id: String,
) -> Result<(), AuthError> {
    let clinic_id = actor.clinic_id()?.to_owned();
    let is_administrator = actor.can_administer();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    if !is_administrator && doctor_id.is_none() {
        return Err(AuthError::Forbidden(
            "Solo el administrador y el doctor pueden eliminar imágenes.".to_owned(),
        ));
    }
    let actor_id = actor.profile.id.clone();
    let object_key = auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let asset = db::find_asset_by_id(connection, &asset_id)?
                .filter(|asset| {
                    asset.clinic_id == clinic_id
                        && (asset.owner_type == "clinic"
                            || doctor_owns_asset(asset, doctor_id.as_deref()))
                })
                .ok_or_else(|| AuthError::NotFound("Imagen no encontrada.".to_owned()))?;
            if asset.owner_type == "clinic" && !is_administrator {
                return Err(AuthError::Forbidden(
                    "No puedes eliminar esta imagen.".to_owned(),
                ));
            }
            if db::count_asset_references(connection, &asset.id)? > 0 {
                return Err(AuthError::AssetInUse);
            }
            if asset.kind == "logo"
                && db::find_clinic_by_id(connection, &clinic_id)?
                    .and_then(|clinic| clinic.logo_asset_id)
                    .as_deref()
                    == Some(asset.id.as_str())
            {
                db::set_clinic_logo(connection, &clinic_id, None, &at)?;
            }
            db::soft_delete_asset(connection, &asset.id, &at)?;
            record_audit(
                connection,
                Some(&actor_id),
                "asset_delete",
                "asset",
                &asset.id,
                Some(json!({ "kind": asset.kind, "clinic_id": asset.clinic_id })),
                &at,
            )?;
            Ok(asset.object_key)
        })
    })
    .await?;
    storage.delete_object(&object_key).await
}

fn doctor_owns_asset(asset: &db::Asset, doctor_id: Option<&str>) -> bool {
    asset.owner_type == "doctor" && doctor_id == Some(asset.owner_id.as_str())
}

pub async fn list_assets(
    pool: &DbPool,
    actor: &ActorContext,
) -> Result<(Vec<db::Asset>, usize), AuthError> {
    actor.require_patient_read()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    auth_server::with_conn(pool, move |connection| {
        let mut assets = db::list_assets_by_clinic(connection, &clinic_id)?;
        let used = assets.iter().filter(|asset| asset.kind == "image").count();
        assets.retain(|asset| {
            asset.status == "ready"
                && (asset.owner_type == "clinic" || doctor_owns_asset(asset, doctor_id.as_deref()))
        });
        Ok((assets, used))
    })
    .await
}

pub async fn asset_for_read(
    pool: &DbPool,
    actor: &ActorContext,
    asset_id: String,
) -> Result<db::Asset, AuthError> {
    actor.require_patient_read()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let can_read_shared =
        actor.can_administer() || actor.role() == Some(Role::Nursing) || doctor_id.is_some();
    auth_server::with_conn(pool, move |connection| {
        let not_found = || AuthError::NotFound("Imagen no encontrada.".to_owned());
        let asset = db::find_asset_by_id(connection, &asset_id)?
            .filter(|asset| asset.clinic_id == clinic_id && asset.status == "ready")
            .ok_or_else(not_found)?;
        if asset.owner_type == "clinic"
            || doctor_owns_asset(&asset, doctor_id.as_deref())
            || (can_read_shared
                && asset.owner_type == "doctor"
                && asset_has_approved_pin(connection, &asset)?)
        {
            Ok(asset)
        } else {
            Err(not_found())
        }
    })
    .await
}

fn asset_has_approved_pin(connection: &mut SqliteConnection, asset: &db::Asset) -> QueryResult<bool> {
    use diesel::sql_types::{Bool, Text};

    #[derive(QueryableByName)]
    struct ApprovedPin {
        #[diesel(sql_type = Bool)]
        approved: bool,
    }

    Ok(diesel::sql_query(
        "SELECT EXISTS (
            SELECT 1 FROM template_version_assets pin
            JOIN template_versions v ON v.id = pin.template_version_id
            JOIN template_shares s ON s.version_id = v.id
            JOIN templates t ON t.id = v.template_id AND t.clinic_id = s.clinic_id
            WHERE pin.asset_id = ? AND s.clinic_id = ? AND t.owner_id = ?
                AND s.status = 'approved' AND v.status = 'published'
                AND t.owner_type = 'doctor' AND t.status <> 'archived'
        ) AS approved",
    )
    .bind::<Text, _>(&asset.id)
    .bind::<Text, _>(&asset.clinic_id)
    .bind::<Text, _>(&asset.owner_id)
    .get_result::<ApprovedPin>(connection)?
    .approved)
}

fn clinic_name(value: &str) -> Result<String, AuthError> {
    let name = value.trim().to_owned();
    if name.is_empty() {
        return Err(AuthError::BadRequest(
            "Escribe el nombre de la clínica.".to_owned(),
        ));
    }
    if name.chars().count() > 150 {
        return Err(AuthError::BadRequest(
            "El nombre de la clínica es demasiado largo.".to_owned(),
        ));
    }
    Ok(name)
}

fn clinic_llm_url(value: Option<String>) -> Result<Option<String>, AuthError> {
    let value = value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    if let Some(text) = value.as_deref() {
        if text.chars().count() > 500 {
            return Err(AuthError::BadRequest(
                "La dirección del LLM es demasiado larga.".to_owned(),
            ));
        }
        if !text.starts_with("http://") && !text.starts_with("https://") {
            return Err(AuthError::BadRequest(
                "La dirección del LLM debe iniciar con http:// o https://.".to_owned(),
            ));
        }
    }
    Ok(value)
}

fn clinic_field(value: Option<String>, label: &str) -> Result<Option<String>, AuthError> {
    let value = value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    if let Some(text) = value.as_deref() {
        if text.chars().count() > 200 {
            return Err(AuthError::BadRequest(format!(
                "El campo {label} es demasiado largo."
            )));
        }
    }
    Ok(value)
}

fn clinic_timezone(value: Option<String>) -> Result<Option<String>, AuthError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let timezone = value.trim().to_owned();
    if timezone.is_empty() {
        return Err(AuthError::BadRequest(
            "Escribe la zona horaria de la clínica.".to_owned(),
        ));
    }
    if timezone.chars().count() > 64 {
        return Err(AuthError::BadRequest(
            "La zona horaria es demasiado larga.".to_owned(),
        ));
    }
    let valid = timezone
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || "_/+-".contains(character))
        && !timezone.starts_with('/')
        && !timezone.ends_with('/')
        && !timezone.contains("//")
        && timezone.split('/').all(|segment| !segment.is_empty());
    if !valid {
        return Err(AuthError::BadRequest(
            "La zona horaria no es válida.".to_owned(),
        ));
    }
    Ok(Some(timezone))
}

fn clinic_retention_days(value: Option<i32>) -> Result<Option<i32>, AuthError> {
    if let Some(retention_days) = value {
        if retention_days <= 0 {
            return Err(AuthError::BadRequest(
                "La retención debe ser un número positivo de días.".to_owned(),
            ));
        }
    }
    Ok(value)
}

pub async fn clinic_settings(
    pool: &DbPool,
    actor: &ActorContext,
) -> Result<ClinicSettings, AuthError> {
    actor.require_patient_read()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    auth_server::with_conn(pool, move |connection| {
        let clinic = db::find_clinic_by_id(connection, &clinic_id)?
            .ok_or_else(|| AuthError::NotFound("Clínica no encontrada.".to_owned()))?;
        let logo = match clinic.logo_asset_id.as_deref() {
            Some(id) => db::find_asset_by_id(connection, id)?,
            None => None,
        };
        Ok(ClinicSettings { clinic, logo })
    })
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn update_clinic_settings(
    pool: &DbPool,
    actor: &ActorContext,
    name: String,
    address: Option<String>,
    phone: Option<String>,
    llm_url_template: Option<String>,
    timezone: Option<String>,
    retention_days: Option<i32>,
) -> Result<ClinicSettings, AuthError> {
    actor.require_administrator()?;
    let name = clinic_name(&name)?;
    let address = clinic_field(address, "dirección")?;
    let phone = clinic_field(phone, "teléfono")?;
    let llm_url_template = clinic_llm_url(llm_url_template)?;
    let timezone = clinic_timezone(timezone)?;
    let retention_days = clinic_retention_days(retention_days)?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            require_current_admin(connection, &clinic_id, &actor_id)?;
            db::set_clinic_branding(
                connection,
                &clinic_id,
                &name,
                address.as_deref(),
                phone.as_deref(),
                &at,
            )?;
            db::set_clinic_llm_url(connection, &clinic_id, llm_url_template.as_deref(), &at)?;
            db::set_clinic_timezone_retention(
                connection,
                &clinic_id,
                timezone.as_deref(),
                retention_days,
                &at,
            )?;
            record_audit(
                connection,
                Some(&actor_id),
                "update_clinic",
                "clinic",
                &clinic_id,
                None,
                &at,
            )?;
            let clinic = db::find_clinic_by_id(connection, &clinic_id)?
                .ok_or_else(|| AuthError::NotFound("Clínica no encontrada.".to_owned()))?;
            let logo = match clinic.logo_asset_id.as_deref() {
                Some(id) => db::find_asset_by_id(connection, id)?,
                None => None,
            };
            Ok(ClinicSettings { clinic, logo })
        })
    })
    .await
}

pub(crate) async fn export_patient_data(
    pool: &DbPool,
    actor: &ActorContext,
    patient_id: String,
) -> Result<Vec<u8>, AuthError> {
    use crate::schema::prescriptions as rx;

    actor.require_administrator()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            require_current_admin(connection, &clinic_id, &actor_id)?;
            let patient = db::find_patient_by_id(connection, &clinic_id, &patient_id)?
                .ok_or_else(|| AuthError::NotFound("Paciente no encontrado.".to_owned()))?;
            let records = rx::table
                .filter(rx::clinic_id.eq(&clinic_id))
                .filter(rx::patient_id.eq(&patient.id))
                .order((rx::created_at.asc(), rx::id.asc()))
                .select(db::Prescription::as_select())
                .load(connection)?;
            let ids: std::collections::HashSet<_> = records.iter().map(|r| r.id.as_str()).collect();
            let mut prescriptions = Vec::with_capacity(records.len());
            let mut item_count = 0;
            for record in &records {
                if record.supersedes_id.as_deref().is_some_and(|id| !ids.contains(id)) {
                    return Err(AuthError::Internal);
                }
                let snapshot = record.issued_snapshot.as_ref().map(|_| read_issued_snapshot(record)).transpose()?;
                let verification = db::find_verification_code_by_prescription(connection, &record.id)?;
                if record.status == "draft" {
                    if record.rx_number.is_some() || record.signed_at.is_some() || verification.is_some() || snapshot.is_some() {
                        return Err(AuthError::Internal);
                    }
                } else if verification.is_none() {
                    return Err(AuthError::Internal);
                }
                let items = db::list_prescription_items(connection, &record.id)?;
                item_count += items.len();
                prescriptions.push(json!({
                    "id": record.id, "doctorId": record.doctor_id, "status": record.status,
                    "rxNumber": record.rx_number, "diagnosis": record.diagnosis,
                    "validity": record.validity, "validityDays": record.validity_days,
                    "recetarioType": record.recetario_type, "warningSigns": record.warning_signs,
                    "instructions": record.instructions, "signedAt": record.signed_at,
                    "voidedAt": record.voided_at, "voidReason": record.void_reason,
                    "supersedesId": record.supersedes_id, "revision": record.revision,
                    "createdAt": record.created_at, "updatedAt": record.updated_at,
                    "syncedAt": record.synced_at, "createdBy": record.created_by,
                    "templateVersionId": record.template_version_id,
                    "issuedSnapshot": snapshot,
                    "verification": verification.map(|v| json!({
                        "code": v.code, "status": v.status, "createdAt": v.created_at, "updatedAt": v.updated_at,
                    })),
                    "items": items.iter().map(|i| json!({
                        "id": i.id, "position": i.position, "medName": i.med_name,
                        "dose": i.dose, "route": i.route, "frequency": i.frequency,
                        "duration": i.duration, "quantity": i.quantity, "quantityNumber": i.quantity_number,
                        "notes": i.notes, "createdAt": i.created_at, "updatedAt": i.updated_at,
                        "createdBy": i.created_by,
                    })).collect::<Vec<_>>(),
                }));
            }
            let at = auth_server::now();
            let bytes = serde_json::to_vec(&json!({
                "schemaVersion": 1, "exportedAt": at,
                "patient": {
                    "id": patient.id, "fullName": patient.full_name, "nationalId": patient.national_id,
                    "birthDate": patient.birth_date, "sex": patient.sex, "phone": patient.phone,
                    "medicalRecordNo": patient.medical_record_no, "allergies": patient.allergies,
                    "notes": patient.notes, "createdAt": patient.created_at, "updatedAt": patient.updated_at,
                    "createdBy": patient.created_by,
                },
                "prescriptions": prescriptions,
            })).map_err(|_| AuthError::Internal)?;
            record_audit(connection, Some(&actor_id), "patient_export", "patient", &patient.id,
                Some(json!({ "prescriptions": records.len(), "items": item_count })), &at)?;
            Ok(bytes)
        })
    }).await
}

pub async fn export_clinic_data(
    pool: &DbPool,
    actor: &ActorContext,
) -> Result<serde_json::Value, AuthError> {
    actor.require_administrator()?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        let patients = db::patients_by_clinic(connection, &clinic_id)?;
        let prescriptions = db::prescriptions_by_clinic(connection, &clinic_id)?;
        let ids: Vec<String> = prescriptions.iter().map(|item| item.id.clone()).collect();
        let items = db::items_by_prescription_ids(connection, &ids)?;
        record_audit(
            connection,
            Some(&actor_id),
            "clinic_export",
            "clinic",
            &clinic_id,
            Some(serde_json::json!({
                "patients": patients.len(),
                "prescriptions": prescriptions.len(),
                "items": items.len(),
            })),
            &at,
        )?;
        Ok(serde_json::json!({
            "patients": patients.iter().map(|item| serde_json::json!({
                "id": item.id, "fullName": item.full_name, "nationalId": item.national_id,
                "birthDate": item.birth_date, "sex": item.sex, "phone": item.phone,
                "notes": item.notes, "createdAt": item.created_at,
            })).collect::<Vec<_>>(),
            "prescriptions": prescriptions.iter().map(|item| serde_json::json!({
                "id": item.id, "patientId": item.patient_id, "status": item.status,
                "rxNumber": item.rx_number, "diagnosis": item.diagnosis,
                "validity": item.validity, "instructions": item.instructions,
                "signedAt": item.signed_at, "createdAt": item.created_at,
            })).collect::<Vec<_>>(),
            "items": items.iter().map(|item| serde_json::json!({
                "id": item.id, "prescriptionId": item.prescription_id, "position": item.position,
                "medName": item.med_name, "dose": item.dose, "route": item.route,
                "frequency": item.frequency, "duration": item.duration,
                "quantity": item.quantity, "notes": item.notes,
            })).collect::<Vec<_>>(),
        }))
    })
    .await
}

pub struct PrescriptionInput {
    pub prescription_id: Option<String>,
    pub patient_id: String,
    pub template_version_id: String,
    pub client_id: Option<String>,
    pub diagnosis: Option<String>,
    pub validity: Option<String>,
    pub recetario_type: Option<String>,
    pub validity_days: Option<i32>,
    pub warning_signs: Option<String>,
    pub instructions: Option<String>,
    pub seed_template_medications: Option<bool>,
}

#[derive(serde::Serialize)]
pub struct PrescriptionUpdate {
    pub expected_revision: i64,
    pub operation_id: Option<String>,
    pub diagnosis: Option<String>,
    pub validity: Option<String>,
    pub recetario_type: Option<String>,
    pub validity_days: Option<i32>,
    pub warning_signs: Option<String>,
    pub instructions: Option<String>,
}

#[derive(serde::Serialize)]
pub struct PrescriptionItemInput {
    pub expected_revision: i64,
    pub operation_id: Option<String>,
    pub item_id: Option<String>,
    pub med_name: String,
    pub dose: Option<String>,
    pub route: Option<String>,
    pub frequency: Option<String>,
    pub duration: Option<String>,
    pub quantity: Option<String>,
    pub quantity_number: Option<i32>,
    pub notes: Option<String>,
}

pub struct PrescriptionSignInput {
    pub expected_revision: i64,
    pub acknowledge_warnings: bool,
}

pub struct PrescriptionSupersedeInput {
    pub client_id: String,
    pub expected_revision: i64,
    pub diagnosis: Option<String>,
    pub validity: Option<String>,
    pub instructions: Option<String>,
    pub acknowledge_warnings: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PrescriptionDetail {
    pub prescription: db::Prescription,
    pub items: Vec<db::PrescriptionItem>,
    pub verification: Option<db::VerificationCode>,
    pub patient_name: String,
}

pub struct PrescriptionListRow {
    pub prescription: db::Prescription,
    pub patient_name: String,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrescriptionDraftResolution {
    pub expected_revision: i64,
    pub operation_id: String,
    pub draft: PrescriptionDraft,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrescriptionDraft {
    pub diagnosis: Option<String>,
    pub validity: Option<String>,
    pub recetario_type: Option<String>,
    pub validity_days: Option<i32>,
    pub warning_signs: Option<String>,
    pub instructions: Option<String>,
    pub items: Vec<PrescriptionDraftItem>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrescriptionDraftItem {
    #[serde(alias = "itemId")]
    pub id: String,
    pub position: i32,
    pub med_name: String,
    pub dose: Option<String>,
    pub route: Option<String>,
    pub frequency: Option<String>,
    pub duration: Option<String>,
    pub quantity: Option<String>,
    pub quantity_number: Option<i32>,
    pub notes: Option<String>,
}

fn clean_rx_text(value: Option<String>, limit: usize) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .map(|text| text.chars().take(limit).collect())
}

fn validate_recetario_type(value: Option<String>) -> Result<String, AuthError> {
    let value = value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    match value.as_deref() {
        None | Some("ambulatorio") => Ok("ambulatorio".to_owned()),
        _ => Err(AuthError::Unprocessable(
            "Tipo de recetario no válido.".to_owned(),
        )),
    }
}

fn validate_validity_days(value: Option<i32>) -> Result<Option<i32>, AuthError> {
    match value {
        None => Ok(None),
        Some(1) | Some(3) => Ok(value),
        _ => Err(AuthError::Unprocessable(
            "La vigencia debe ser de 1 o 3 días.".to_owned(),
        )),
    }
}

fn validate_quantity_number(value: Option<i32>) -> Result<Option<i32>, AuthError> {
    match value {
        None => Ok(None),
        Some(number) if (0..=100_000).contains(&number) => Ok(value),
        _ => Err(AuthError::Unprocessable(
            "La cantidad no es válida.".to_owned(),
        )),
    }
}

fn prescription_read_allowed(
    role: Option<Role>,
    doctor_id: Option<&str>,
    prescription: &db::Prescription,
) -> bool {
    match role {
        Some(Role::Doctor) => doctor_id.is_some_and(|id| {
            prescription.doctor_id.as_deref() == Some(id)
                || (prescription.doctor_id.is_none() && prescription.status == "draft")
        }),
        Some(Role::Nursing | Role::Administrator) => true,
        Some(Role::Secretary) => matches!(
            prescription.status.as_str(),
            "signed" | "voided" | "superseded"
        ),
        None => false,
    }
}

fn require_prescription_read(
    role: Option<Role>,
    doctor_id: Option<&str>,
    prescription: &db::Prescription,
) -> Result<(), AuthError> {
    if prescription_read_allowed(role, doctor_id, prescription) {
        Ok(())
    } else {
        Err(AuthError::NotFound("Receta no encontrada.".to_owned()))
    }
}

fn prescription_detail_locked(
    connection: &mut SqliteConnection,
    prescription: db::Prescription,
) -> Result<PrescriptionDetail, AuthError> {
    let items = db::list_prescription_items(connection, &prescription.id)?;
    let verification = db::find_verification_code_by_prescription(connection, &prescription.id)?;
    let patient_name = db::find_patient_any(
        connection,
        &prescription.clinic_id,
        &prescription.patient_id,
    )?
    .map(|patient| patient.full_name)
    .unwrap_or_else(|| "Paciente eliminado".to_owned());
    Ok(PrescriptionDetail {
        prescription,
        items,
        verification,
        patient_name,
    })
}

#[allow(clippy::too_many_arguments)]
fn begin_draft_mutation(
    connection: &mut SqliteConnection,
    role: Option<Role>,
    doctor_id: Option<&str>,
    prescription: &db::Prescription,
    actor_id: &str,
    expected_revision: i64,
    operation_id: Option<&str>,
    request_json: &str,
    at: &str,
) -> Result<Option<PrescriptionDetail>, AuthError> {
    require_prescription_read(role, doctor_id, prescription)?;
    if !matches!(role, Some(Role::Doctor | Role::Nursing)) {
        return Err(AuthError::Forbidden(
            "La receta no se puede editar.".to_owned(),
        ));
    }
    if let Some(operation_id) = operation_id {
        if operation_id.trim().is_empty() || operation_id.len() > 200 {
            return Err(AuthError::BadRequest(
                "Identidad de operación no válida.".to_owned(),
            ));
        }
        if let Some((saved_request, saved_response)) = db::find_prescription_draft_operation(
            connection,
            &prescription.id,
            actor_id,
            operation_id,
        )? {
            if saved_request != request_json {
                return Err(AuthError::Conflict(
                    "La operación ya se usó con otros datos.".to_owned(),
                ));
            }
            return serde_json::from_str(&saved_response)
                .map(Some)
                .map_err(|_| AuthError::Internal);
        }
    }
    if prescription.status != "draft" || prescription.revision != expected_revision {
        return Err(AuthError::DraftConflict(Box::new(
            prescription_detail_locked(connection, prescription.clone())?,
        )));
    }
    if expected_revision == i64::MAX {
        return Err(AuthError::Unprocessable(
            "La revisión de la receta está agotada.".to_owned(),
        ));
    }
    if db::advance_prescription_revision(
        connection,
        &prescription.clinic_id,
        &prescription.id,
        expected_revision,
        at,
    )? != 1
    {
        return Err(AuthError::Internal);
    }
    Ok(None)
}

fn finish_draft_mutation(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    prescription_id: &str,
    actor_id: &str,
    operation_id: Option<&str>,
    request_json: &str,
) -> Result<PrescriptionDetail, AuthError> {
    let prescription = db::find_prescription_by_id(connection, clinic_id, prescription_id)?
        .ok_or(AuthError::Internal)?;
    let detail = prescription_detail_locked(connection, prescription)?;
    if let Some(operation_id) = operation_id {
        let response_json = serde_json::to_string(&detail).map_err(|_| AuthError::Internal)?;
        db::insert_prescription_draft_operation(
            connection,
            prescription_id,
            actor_id,
            operation_id,
            request_json,
            &response_json,
        )?;
    }
    Ok(detail)
}

fn prescription_sign_allowed(
    role: Option<Role>,
    doctor_id: Option<&str>,
    prescription: &db::Prescription,
) -> Result<(), AuthError> {
    if role != Some(Role::Doctor) {
        return Err(AuthError::Forbidden(
            "Solo el médico puede firmar recetas.".to_owned(),
        ));
    }
    let doctor_id = doctor_id
        .ok_or_else(|| AuthError::Forbidden("El perfil no tiene ficha de médico.".to_owned()))?;
    if prescription.status != "draft" {
        return Err(AuthError::Conflict(
            "Solo un borrador se puede firmar.".to_owned(),
        ));
    }
    if prescription
        .doctor_id
        .as_deref()
        .is_some_and(|owner| owner != doctor_id)
    {
        return Err(AuthError::Forbidden(
            "Solo el médico autor puede firmar esta receta.".to_owned(),
        ));
    }
    Ok(())
}

fn prescription_transition_allowed(
    role: Option<Role>,
    doctor_id: Option<&str>,
    prescription: &db::Prescription,
) -> Result<(), AuthError> {
    if role != Some(Role::Doctor) {
        return Err(AuthError::Forbidden(
            "Solo el médico autor puede modificar una receta firmada.".to_owned(),
        ));
    }
    let doctor_id = doctor_id
        .ok_or_else(|| AuthError::Forbidden("El perfil no tiene ficha de médico.".to_owned()))?;
    if prescription.status != "signed" {
        return Err(AuthError::Conflict("La receta no está firmada.".to_owned()));
    }
    if prescription.doctor_id.as_deref() != Some(doctor_id) {
        return Err(AuthError::Forbidden(
            "Solo el médico autor puede modificar esta receta.".to_owned(),
        ));
    }
    Ok(())
}

fn template_version_for_prescription(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    template_version_id: &str,
) -> Result<db::TemplateVersion, AuthError> {
    let version = db::find_template_version_by_id(connection, template_version_id)?
        .ok_or_else(|| AuthError::NotFound("Versión de plantilla no encontrada.".to_owned()))?;
    if version.status != "published" {
        return Err(AuthError::BadRequest(
            "La plantilla debe estar publicada.".to_owned(),
        ));
    }
    let template = db::find_template_by_id(connection, &version.template_id)?
        .ok_or_else(|| AuthError::NotFound("Plantilla no encontrada.".to_owned()))?;
    if template.clinic_id.as_deref() != Some(clinic_id) {
        return Err(AuthError::NotFound("Plantilla no encontrada.".to_owned()));
    }
    Ok(version)
}

const STANDARD_PRESCRIPTION_OWNER: &str = "standard-rx";

fn is_standard_prescription_template(template: &db::Template, clinic_id: &str) -> bool {
    template.owner_type == "doctor"
        && template.owner_id == STANDARD_PRESCRIPTION_OWNER
        && template.clinic_id.as_deref() == Some(clinic_id)
}

fn insert_standard_prescription_version(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    version_id: &str,
    at: &str,
) -> Result<db::TemplateVersion, AuthError> {
    let template_id = format!("standard-rx-template:{clinic_id}");
    let document = crate::forms::standard_prescription_document();
    let doc_json = serde_json::to_string(&document).map_err(|_| AuthError::Internal)?;
    db::insert_template(
        connection,
        &db::NewTemplate {
            id: &template_id,
            clinic_id,
            owner_type: "doctor",
            owner_id: STANDARD_PRESCRIPTION_OWNER,
            name: "Receta estándar",
            current_version_id: None,
            status: "published",
            client_id: None,
            created_at: at,
            updated_at: at,
            created_by: None,
        },
    )?;
    db::insert_template_version(
        connection,
        &db::NewTemplateVersion {
            id: version_id,
            template_id: &template_id,
            version_no: 1,
            doc_json: &doc_json,
            variables_spec: &canonical_variables()?,
            theme: None,
            status: "published",
            created_at: at,
            updated_at: at,
            created_by: None,
        },
    )?;
    db::set_template_published(connection, &template_id, version_id, at)?;
    db::find_template_version(connection, &template_id, version_id)?.ok_or(AuthError::Internal)
}

fn require_template_pin_access(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    doctor_id: Option<&str>,
    version_id: &str,
    allow_share: bool,
) -> Result<(), AuthError> {
    let version = template_version_for_prescription(connection, clinic_id, version_id)?;
    let template = db::find_template_by_id(connection, &version.template_id)?.ok_or(AuthError::Internal)?;
    if template.owner_type == "clinic"
        || Some(template.owner_id.as_str()) == doctor_id
        || (is_standard_prescription_template(&template, clinic_id)
            && version_id == crate::forms::standard_prescription_version_id(clinic_id))
        || (allow_share && crate::template_sharing::is_approved(connection, clinic_id, version_id)?)
    {
        return Ok(());
    }
    Err(AuthError::NotFound("Versión de plantilla no encontrada.".to_owned()))
}

fn prescription_warnings(
    connection: &mut SqliteConnection,
    prescription: &db::Prescription,
) -> Result<Vec<String>, AuthError> {
    let Some(version_id) = prescription.template_version_id.as_deref() else {
        return Ok(Vec::new());
    };
    let Some(version) = db::find_template_version_by_id(connection, version_id)? else {
        return Ok(Vec::new());
    };
    let document =
        crate::forms::parse_document(&version.doc_json).map_err(AuthError::BadRequest)?;
    let mut warnings = crate::forms::document_warnings(&document);
    warnings.sort();
    warnings.dedup();
    Ok(warnings)
}

fn new_verification_code() -> (String, String) {
    let raw = Uuid::new_v4().simple().to_string();
    let code = raw[..16].to_uppercase();
    let printable = format!(
        "{}-{}-{}-{}",
        &code[..4],
        &code[4..8],
        &code[8..12],
        &code[12..16]
    );
    let hash = auth_server::hash_token(&printable);
    (printable, hash)
}

fn next_rx_number(connection: &mut SqliteConnection, clinic_id: &str) -> Result<i32, AuthError> {
    if let Some(counter) = db::find_rx_counter(connection, clinic_id)? {
        let number = counter.last_rx_number.checked_add(1).ok_or_else(|| {
            AuthError::Unprocessable("La numeración de la clínica está agotada.".to_owned())
        })?;
        db::set_rx_counter(connection, clinic_id, number)?;
        Ok(number)
    } else {
        db::insert_rx_counter(connection, clinic_id, 1)?;
        Ok(1)
    }
}

pub async fn create_prescription(
    pool: &DbPool,
    actor: &ActorContext,
    input: PrescriptionInput,
) -> Result<db::Prescription, AuthError> {
    let role = actor
        .role()
        .ok_or_else(|| AuthError::Forbidden("Se necesita un rol en la clínica.".to_owned()))?;
    if !matches!(role, Role::Doctor | Role::Nursing) {
        return Err(AuthError::Forbidden(
            "Solo doctor o enfermería pueden crear recetas.".to_owned(),
        ));
    }
    let clinic_id = actor.clinic_id()?.to_owned();
    let patient_id = input.patient_id.trim().to_owned();
    if patient_id.is_empty() {
        return Err(AuthError::BadRequest("Selecciona un paciente.".to_owned()));
    }
    let template_version_id = input.template_version_id.trim().to_owned();
    if template_version_id.is_empty() {
        return Err(AuthError::BadRequest(
            "Selecciona una plantilla.".to_owned(),
        ));
    }
    let standard = template_version_id == crate::forms::standard_prescription_version_id(&clinic_id);
    if standard && input.template_version_id != template_version_id {
        return Err(AuthError::NotFound("Versión de plantilla no encontrada.".to_owned()));
    }
    let client_id = input
        .client_id
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| Uuid::now_v7().to_string());
    let prescription_id = input
        .prescription_id
        .map(|value| {
            Uuid::parse_str(value.trim())
                .ok()
                .filter(|id| {
                    id.get_version_num() == 7 && id.get_variant() == uuid::Variant::RFC4122
                })
                .map(|id| id.to_string())
                .ok_or_else(|| {
                    AuthError::BadRequest("La identidad de la receta debe ser UUID v7.".to_owned())
                })
        })
        .transpose()?;
    let diagnosis = input
        .diagnosis
        .map(|value| value.trim().chars().take(2000).collect::<String>());
    let validity = clean_rx_text(input.validity, 200);
    let recetario_type = validate_recetario_type(input.recetario_type)?;
    let validity_days = validate_validity_days(input.validity_days)?;
    let warning_signs = clean_rx_text(input.warning_signs, 2000);
    let instructions = clean_rx_text(input.instructions, 8000);
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    if role == Role::Doctor && doctor_id.is_none() {
        return Err(AuthError::Forbidden(
            "El perfil no tiene ficha de médico.".to_owned(),
        ));
    }
    let doctor_id = if role == Role::Doctor {
        doctor_id
    } else {
        None
    };
    let actor_id = actor.profile.id.clone();
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            if let Some(existing) =
                db::find_prescription_by_client_id(connection, &clinic_id, &client_id)?
            {
                require_prescription_read(Some(role), doctor_id.as_deref(), &existing)?;
                if existing.patient_id != patient_id
                    || existing.template_version_id.as_deref() != Some(template_version_id.as_str())
                {
                    return Err(AuthError::Conflict("El identificador de cliente ya está en uso.".to_owned()));
                }
                if existing.status == "draft" {
                    require_template_pin_access(connection, &clinic_id, doctor_id.as_deref(), &template_version_id, role == Role::Doctor)?;
                }
                if prescription_id
                    .as_ref()
                    .is_some_and(|id| id != &existing.id)
                {
                    return Err(AuthError::DraftConflict(Box::new(
                        prescription_detail_locked(connection, existing)?,
                    )));
                }
                return Ok(existing);
            }
            if let Some(id) = &prescription_id {
                if db::find_prescription_any(connection, id)?.is_some() {
                    return Err(AuthError::Conflict(
                        "La identidad solicitada no está disponible.".to_owned(),
                    ));
                }
            }
            let patient = db::find_patient_by_id(connection, &clinic_id, &patient_id)?
                .ok_or_else(|| AuthError::NotFound("Paciente no encontrado.".to_owned()))?;
            let version = match db::find_template_version_by_id(connection, &template_version_id)? {
                Some(version) => version,
                None if standard => insert_standard_prescription_version(connection, &clinic_id, &template_version_id, &at)?,
                None => return Err(AuthError::NotFound("Versión de plantilla no encontrada.".to_owned())),
            };
            let template = db::find_template_by_id(connection, &version.template_id)?
                .ok_or_else(|| AuthError::NotFound("Plantilla no encontrada.".to_owned()))?;
            let shared = if standard {
                if !is_standard_prescription_template(&template, &clinic_id) {
                    return Err(AuthError::NotFound("Plantilla no encontrada.".to_owned()));
                }
                false
            } else {
                match template_access(
                    false,
                    role == Role::Nursing,
                    doctor_id.as_deref(),
                    Some(&clinic_id),
                    &template,
                    false,
                ) {
                    Ok(()) => false,
                    Err(error) => {
                        if role != Role::Doctor || !crate::template_sharing::is_approved(connection, &clinic_id, &version.id)? {
                            return Err(error);
                        }
                        true
                    }
                }
            };
            if template.status == "archived"
                || version.status != "published"
                || (!shared && template.current_version_id.as_deref() != Some(version.id.as_str()))
            {
                return Err(AuthError::BadRequest(
                    "Selecciona la versión publicada vigente de una plantilla no archivada."
                        .to_owned(),
                ));
            }
            let variables_spec =
                serde_json::from_str::<Value>(&version.variables_spec).map_err(|_| {
                    AuthError::BadRequest(
                        "Las variables de la plantilla no son válidas.".to_owned(),
                    )
                })?;
            let document = crate::forms::prescription_prefill(&version.doc_json, &variables_spec)
                .map_err(AuthError::BadRequest)?;
            let diagnosis = match diagnosis.clone() {
                Some(diagnosis) => Some(diagnosis),
                None => clean_rx_text(Some(document.diagnosis.clone()), 2000),
            };
            let id = prescription_id
                .clone()
                .unwrap_or_else(|| Uuid::now_v7().to_string());
            db::insert_prescription(
                connection,
                &db::NewPrescription {
                    id: &id,
                    patient_id: &patient.id,
                    doctor_id: doctor_id.as_deref(),
                    clinic_id: &clinic_id,
                    template_version_id: Some(&version.id),
                    status: "draft",
                    rx_number: None,
                    diagnosis: diagnosis.as_deref(),
                    validity: validity.as_deref(),
                    recetario_type: recetario_type.as_str(),
                    validity_days,
                    warning_signs: warning_signs.as_deref(),
                    instructions: instructions.as_deref(),
                    signed_at: None,
                    synced_at: None,
                    voided_at: None,
                    void_reason: None,
                    client_id: &client_id,
                    supersedes_id: None,
                    created_at: &at,
                    updated_at: &at,
                    created_by: Some(&actor_id),
                },
            )?;
            if input.seed_template_medications != Some(false) {
                for (index, medication) in document.medications.iter().enumerate() {
                    let med_name = medication.name.trim().to_owned();
                    if med_name.is_empty() {
                        continue;
                    }
                    let med_name = med_name.chars().take(500).collect::<String>();
                    let dose = clean_rx_text(Some(medication.dose.clone()), 500);
                    let route = clean_rx_text(Some(medication.route.clone()), 500);
                    let frequency = clean_rx_text(Some(medication.frequency.clone()), 500);
                    let duration = clean_rx_text(Some(medication.duration.clone()), 500);
                    let quantity = clean_rx_text(Some(medication.quantity.clone()), 500);
                    let quantity_number = validate_quantity_number(medication.quantity_number)?;
                    let notes = clean_rx_text(Some(medication.notes.clone()), 1000);
                    let item_id = Uuid::now_v7().to_string();
                    db::insert_prescription_item(
                        connection,
                        &db::NewPrescriptionItem {
                            id: &item_id,
                            prescription_id: &id,
                            position: (index + 1) as i32,
                            med_name: &med_name,
                            dose: dose.as_deref(),
                            route: route.as_deref(),
                            frequency: frequency.as_deref(),
                            duration: duration.as_deref(),
                            quantity: quantity.as_deref(),
                            quantity_number,
                            notes: notes.as_deref(),
                            created_at: &at,
                            updated_at: &at,
                            created_by: Some(&actor_id),
                        },
                    )?;
                }
            }
            record_audit(
                connection,
                Some(&actor_id),
                "create_prescription",
                "prescription",
                &id,
                Some(json!({ "patient_id": patient.id, "template_version_id": version.id })),
                &at,
            )?;
            db::find_prescription_by_id(connection, &clinic_id, &id)?
                .ok_or_else(|| AuthError::NotFound("Receta no encontrada.".to_owned()))
        })
    })
    .await
}

pub async fn update_prescription(
    pool: &DbPool,
    actor: &ActorContext,
    prescription_id: String,
    input: PrescriptionUpdate,
) -> Result<PrescriptionDetail, AuthError> {
    let request_json = if input.operation_id.is_some() {
        serde_json::to_string(&("header", &input)).map_err(|_| AuthError::Internal)?
    } else {
        String::new()
    };
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let role = actor.role();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let diagnosis = clean_rx_text(input.diagnosis, 2000);
    let validity = clean_rx_text(input.validity, 200);
    let recetario_type = validate_recetario_type(input.recetario_type)?;
    let validity_days = validate_validity_days(input.validity_days)?;
    let warning_signs = clean_rx_text(input.warning_signs, 2000);
    let instructions = clean_rx_text(input.instructions, 8000);
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let prescription =
                db::find_prescription_by_id(connection, &clinic_id, &prescription_id)?
                    .ok_or_else(|| AuthError::NotFound("Receta no encontrada.".to_owned()))?;
            if let Some(replayed) = begin_draft_mutation(
                connection,
                role,
                doctor_id.as_deref(),
                &prescription,
                &actor_id,
                input.expected_revision,
                input.operation_id.as_deref(),
                &request_json,
                &at,
            )? {
                return Ok(replayed);
            }
            db::update_prescription_draft(
                connection,
                &clinic_id,
                &prescription.id,
                diagnosis.as_deref(),
                validity.as_deref(),
                recetario_type.as_str(),
                validity_days,
                warning_signs.as_deref(),
                instructions.as_deref(),
                &at,
            )?;
            record_audit(
                connection,
                Some(&actor_id),
                "update_prescription",
                "prescription",
                &prescription.id,
                None,
                &at,
            )?;
            finish_draft_mutation(
                connection,
                &clinic_id,
                &prescription.id,
                &actor_id,
                input.operation_id.as_deref(),
                &request_json,
            )
        })
    })
    .await
}

pub async fn upsert_prescription_item(
    pool: &DbPool,
    actor: &ActorContext,
    prescription_id: String,
    input: PrescriptionItemInput,
) -> Result<PrescriptionDetail, AuthError> {
    let request_json = if input.operation_id.is_some() {
        serde_json::to_string(&("item", &input)).map_err(|_| AuthError::Internal)?
    } else {
        String::new()
    };
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let role = actor.role();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let med_name = input.med_name.trim().to_owned();
    if med_name.is_empty() {
        return Err(AuthError::BadRequest(
            "Escribe el nombre del medicamento.".to_owned(),
        ));
    }
    if med_name.chars().count() > 500 {
        return Err(AuthError::BadRequest(
            "El nombre del medicamento es demasiado largo.".to_owned(),
        ));
    }
    let dose = clean_rx_text(input.dose, 500);
    let route = clean_rx_text(input.route, 500);
    let frequency = clean_rx_text(input.frequency, 500);
    let duration = clean_rx_text(input.duration, 500);
    let quantity = clean_rx_text(input.quantity, 500);
    let quantity_number = validate_quantity_number(input.quantity_number)?;
    let notes = clean_rx_text(input.notes, 1000);
    let item_id = input
        .item_id
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let prescription =
                db::find_prescription_by_id(connection, &clinic_id, &prescription_id)?
                    .ok_or_else(|| AuthError::NotFound("Receta no encontrada.".to_owned()))?;
            if let Some(replayed) = begin_draft_mutation(
                connection,
                role,
                doctor_id.as_deref(),
                &prescription,
                &actor_id,
                input.expected_revision,
                input.operation_id.as_deref(),
                &request_json,
                &at,
            )? {
                return Ok(replayed);
            }
            let item = match item_id.clone() {
                Some(item_id) => {
                    if let Some(existing) =
                        db::find_prescription_item(connection, &prescription.id, &item_id)?
                    {
                        db::update_prescription_item(
                            connection,
                            &prescription.id,
                            &existing.id,
                            &db::PrescriptionItemFields {
                                position: existing.position,
                                med_name: &med_name,
                                dose: dose.as_deref(),
                                route: route.as_deref(),
                                frequency: frequency.as_deref(),
                                duration: duration.as_deref(),
                                quantity: quantity.as_deref(),
                                quantity_number,
                                notes: notes.as_deref(),
                            },
                            &at,
                        )?;
                        existing.id
                    } else {
                        let items = db::list_prescription_items(connection, &prescription.id)?;
                        let position =
                            items.iter().map(|item| item.position).max().unwrap_or(0) + 1;
                        db::insert_prescription_item(
                            connection,
                            &db::NewPrescriptionItem {
                                id: &item_id,
                                prescription_id: &prescription.id,
                                position,
                                med_name: &med_name,
                                dose: dose.as_deref(),
                                route: route.as_deref(),
                                frequency: frequency.as_deref(),
                                duration: duration.as_deref(),
                                quantity: quantity.as_deref(),
                                quantity_number,
                                notes: notes.as_deref(),
                                created_at: &at,
                                updated_at: &at,
                                created_by: Some(&actor_id),
                            },
                        )?;
                        item_id
                    }
                }
                None => {
                    let items = db::list_prescription_items(connection, &prescription.id)?;
                    let position = items.iter().map(|item| item.position).max().unwrap_or(0) + 1;
                    let id = Uuid::now_v7().to_string();
                    db::insert_prescription_item(
                        connection,
                        &db::NewPrescriptionItem {
                            id: &id,
                            prescription_id: &prescription.id,
                            position,
                            med_name: &med_name,
                            dose: dose.as_deref(),
                            route: route.as_deref(),
                            frequency: frequency.as_deref(),
                            duration: duration.as_deref(),
                            quantity: quantity.as_deref(),
                            quantity_number,
                            notes: notes.as_deref(),
                            created_at: &at,
                            updated_at: &at,
                            created_by: Some(&actor_id),
                        },
                    )?;
                    id
                }
            };
            record_audit(
                connection,
                Some(&actor_id),
                "upsert_prescription_item",
                "prescription_item",
                &item,
                Some(json!({ "prescription_id": prescription.id })),
                &at,
            )?;
            finish_draft_mutation(
                connection,
                &clinic_id,
                &prescription.id,
                &actor_id,
                input.operation_id.as_deref(),
                &request_json,
            )
        })
    })
    .await
}

pub async fn delete_prescription_item(
    pool: &DbPool,
    actor: &ActorContext,
    prescription_id: String,
    item_id: String,
    expected_revision: i64,
    operation_id: Option<String>,
) -> Result<PrescriptionDetail, AuthError> {
    let request_json = if operation_id.is_some() {
        serde_json::to_string(&("delete", &item_id, expected_revision))
            .map_err(|_| AuthError::Internal)?
    } else {
        String::new()
    };
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let role = actor.role();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let prescription =
                db::find_prescription_by_id(connection, &clinic_id, &prescription_id)?
                    .ok_or_else(|| AuthError::NotFound("Receta no encontrada.".to_owned()))?;
            if let Some(replayed) = begin_draft_mutation(
                connection,
                role,
                doctor_id.as_deref(),
                &prescription,
                &actor_id,
                expected_revision,
                operation_id.as_deref(),
                &request_json,
                &at,
            )? {
                return Ok(replayed);
            }
            db::delete_prescription_item(connection, &prescription.id, &item_id)?;
            record_audit(
                connection,
                Some(&actor_id),
                "delete_prescription_item",
                "prescription_item",
                &item_id,
                Some(json!({ "prescription_id": prescription.id })),
                &at,
            )?;
            finish_draft_mutation(
                connection,
                &clinic_id,
                &prescription.id,
                &actor_id,
                operation_id.as_deref(),
                &request_json,
            )
        })
    })
    .await
}

pub async fn reorder_prescription_items(
    pool: &DbPool,
    actor: &ActorContext,
    prescription_id: String,
    ordered_ids: Vec<String>,
    expected_revision: i64,
    operation_id: Option<String>,
) -> Result<PrescriptionDetail, AuthError> {
    let request_json = if operation_id.is_some() {
        serde_json::to_string(&("reorder", &ordered_ids, expected_revision))
            .map_err(|_| AuthError::Internal)?
    } else {
        String::new()
    };
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let role = actor.role();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let prescription =
                db::find_prescription_by_id(connection, &clinic_id, &prescription_id)?
                    .ok_or_else(|| AuthError::NotFound("Receta no encontrada.".to_owned()))?;
            if let Some(replayed) = begin_draft_mutation(
                connection,
                role,
                doctor_id.as_deref(),
                &prescription,
                &actor_id,
                expected_revision,
                operation_id.as_deref(),
                &request_json,
                &at,
            )? {
                return Ok(replayed);
            }
            let items = db::list_prescription_items(connection, &prescription.id)?;
            if items.len() != ordered_ids.len()
                || ordered_ids
                    .iter()
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                    != ordered_ids.len()
            {
                return Err(AuthError::BadRequest(
                    "El orden debe incluir todos los medicamentos.".to_owned(),
                ));
            }
            for item in &items {
                db::update_prescription_item_position(
                    connection,
                    &prescription.id,
                    &item.id,
                    -(item.position + 1),
                    &at,
                )?;
            }
            for (index, id) in ordered_ids.iter().enumerate() {
                if !items.iter().any(|item| &item.id == id) {
                    return Err(AuthError::BadRequest(
                        "El orden incluye un medicamento desconocido.".to_owned(),
                    ));
                }
                db::update_prescription_item_position(
                    connection,
                    &prescription.id,
                    id,
                    index as i32 + 1,
                    &at,
                )?;
            }
            record_audit(
                connection,
                Some(&actor_id),
                "reorder_prescription_items",
                "prescription",
                &prescription.id,
                Some(json!({ "order": ordered_ids })),
                &at,
            )?;
            finish_draft_mutation(
                connection,
                &clinic_id,
                &prescription.id,
                &actor_id,
                operation_id.as_deref(),
                &request_json,
            )
        })
    })
    .await
}

pub async fn resolve_prescription_draft(
    pool: &DbPool,
    actor: &ActorContext,
    prescription_id: String,
    input: PrescriptionDraftResolution,
) -> Result<PrescriptionDetail, AuthError> {
    let request_json =
        serde_json::to_string(&("resolution", &input)).map_err(|_| AuthError::Internal)?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let role = actor.role();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        db::immediate_transaction(connection, |connection| {
            let prescription =
                db::find_prescription_by_id(connection, &clinic_id, &prescription_id)?
                    .ok_or_else(|| AuthError::NotFound("Receta no encontrada.".to_owned()))?;
            if let Some(replayed) = begin_draft_mutation(
                connection,
                role,
                doctor_id.as_deref(),
                &prescription,
                &actor_id,
                input.expected_revision,
                Some(&input.operation_id),
                &request_json,
                &at,
            )? {
                return Ok(replayed);
            }
            let draft = &input.draft;
            let diagnosis = clean_rx_text(draft.diagnosis.clone(), 2000);
            let validity = clean_rx_text(draft.validity.clone(), 200);
            let recetario_type = validate_recetario_type(draft.recetario_type.clone())?;
            let validity_days = validate_validity_days(draft.validity_days)?;
            let warning_signs = clean_rx_text(draft.warning_signs.clone(), 2000);
            let instructions = clean_rx_text(draft.instructions.clone(), 8000);
            let mut items = draft.items.iter().collect::<Vec<_>>();
            items.sort_unstable_by_key(|item| item.position);
            let mut ids = std::collections::HashSet::with_capacity(items.len());
            for (index, item) in items.iter().enumerate() {
                if item.id.trim().is_empty()
                    || item.id.len() > 200
                    || !ids.insert(&item.id)
                    || item.position as usize != index + 1
                {
                    return Err(AuthError::BadRequest(
                        "Identidad u orden de medicamentos no válido.".to_owned(),
                    ));
                }
                if item.med_name.trim().is_empty() || item.med_name.trim().chars().count() > 500 {
                    return Err(AuthError::BadRequest(
                        "Escribe un nombre de medicamento de hasta 500 caracteres.".to_owned(),
                    ));
                }
                validate_quantity_number(item.quantity_number)?;
            }
            db::update_prescription_draft(
                connection,
                &clinic_id,
                &prescription.id,
                diagnosis.as_deref(),
                validity.as_deref(),
                &recetario_type,
                validity_days,
                warning_signs.as_deref(),
                instructions.as_deref(),
                &at,
            )?;
            let previous_items = db::list_prescription_items(connection, &prescription.id)?;
            db::delete_prescription_items(connection, &prescription.id)?;
            for item in items {
                let dose = clean_rx_text(item.dose.clone(), 500);
                let route = clean_rx_text(item.route.clone(), 500);
                let frequency = clean_rx_text(item.frequency.clone(), 500);
                let duration = clean_rx_text(item.duration.clone(), 500);
                let quantity = clean_rx_text(item.quantity.clone(), 500);
                let notes = clean_rx_text(item.notes.clone(), 1000);
                let previous = previous_items.iter().find(|old| old.id == item.id);
                db::insert_prescription_item(
                    connection,
                    &db::NewPrescriptionItem {
                        id: &item.id,
                        prescription_id: &prescription.id,
                        position: item.position,
                        med_name: item.med_name.trim(),
                        dose: dose.as_deref(),
                        route: route.as_deref(),
                        frequency: frequency.as_deref(),
                        duration: duration.as_deref(),
                        quantity: quantity.as_deref(),
                        quantity_number: item.quantity_number,
                        notes: notes.as_deref(),
                        created_at: previous.map(|old| old.created_at.as_str()).unwrap_or(&at),
                        updated_at: &at,
                        created_by: previous
                            .and_then(|old| old.created_by.as_deref())
                            .or(Some(&actor_id)),
                    },
                )?;
            }
            record_audit(
                connection,
                Some(&actor_id),
                "resolve_prescription_draft",
                "prescription",
                &prescription.id,
                None,
                &at,
            )?;
            finish_draft_mutation(
                connection,
                &clinic_id,
                &prescription.id,
                &actor_id,
                Some(&input.operation_id),
                &request_json,
            )
        })
    })
    .await
}

pub async fn get_prescription(
    pool: &DbPool,
    actor: &ActorContext,
    prescription_id: String,
) -> Result<PrescriptionDetail, AuthError> {
    let role = actor
        .role()
        .ok_or_else(|| AuthError::Forbidden("Se necesita un rol en la clínica.".to_owned()))?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let can_administer = actor.can_administer();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    auth_server::with_conn(pool, move |connection| {
        let prescription =
            db::find_prescription_by_id(connection, &clinic_id, &prescription_id)?
                .ok_or_else(|| AuthError::NotFound("Receta no encontrada.".to_owned()))?;
        if !can_administer {
            require_prescription_read(Some(role), doctor_id.as_deref(), &prescription)?;
        }
        let items = db::list_prescription_items(connection, &prescription.id)?;
        let verification =
            db::find_verification_code_by_prescription(connection, &prescription.id)?;
        let patient_name = db::find_patient_any(connection, &clinic_id, &prescription.patient_id)?
            .map(|patient| patient.full_name)
            .unwrap_or_else(|| "Paciente eliminado".to_owned());
        record_audit(
            connection,
            Some(&actor_id),
            "sensitive_read",
            "prescription",
            &prescription.id,
            Some(json!({ "scope": "detail" })),
            &auth_server::now(),
        )?;
        Ok(PrescriptionDetail {
            prescription,
            items,
            verification,
            patient_name,
        })
    })
    .await
}

#[derive(Debug, Clone)]
pub struct PrescriptionDocument {
    pub prescription_id: String,
    pub clinic_id: String,
    pub status: String,
    pub rx_number: Option<i32>,
    pub verification_code: Option<String>,
    pub doc_json: String,
    pub margin_mm: u32,
    pub asset_ids: Vec<String>,
    pub items: Vec<db::PrescriptionItem>,
    pub patient_name: String,
    pub patient_national_id: Option<String>,
    pub patient_birth_date: Option<String>,
    pub patient_hcl: Option<String>,
    pub patient_allergies: Option<String>,
    pub patient_sex: Option<String>,
    pub doctor_name: String,
    pub doctor_specialty: Option<String>,
    pub doctor_national_id: Option<String>,
    pub doctor_license_no: Option<String>,
    pub doctor_phone: Option<String>,
    pub doctor_email: Option<String>,
    pub clinic_name: String,
    pub clinic_address: Option<String>,
    pub clinic_phone: Option<String>,
    pub diagnosis: Option<String>,
    pub recetario_type: String,
    pub validity_days: Option<i32>,
    pub warning_signs: Option<String>,
    pub instructions: Option<String>,
    pub issued_at: String,
    pub issued_snapshot: Option<crate::api::IssuedSnapshot>,
}

impl PrescriptionDocument {
    pub fn file_date(&self) -> String {
        display_date(&self.issued_at)
    }

    fn age_date(&self) -> Option<NaiveDate> {
        if self.issued_at.is_empty() {
            Some(
                chrono::Utc::now()
                    .with_timezone(&ecuador_offset())
                    .date_naive(),
            )
        } else {
            NaiveDate::parse_from_str(&self.file_date(), "%d-%m-%Y").ok()
        }
    }

    pub fn patient_age(&self) -> Option<i32> {
        let birth = self
            .patient_birth_date
            .as_deref()
            .and_then(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())?;
        let issued = self.age_date()?;
        let mut age = issued.year() - birth.year();
        if (issued.month(), issued.day()) < (birth.month(), birth.day()) {
            age -= 1;
        }
        (age >= 0).then_some(age)
    }

    pub fn patient_age_detail(&self) -> Option<String> {
        let birth = self
            .patient_birth_date
            .as_deref()
            .and_then(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())?;
        let issued = self.age_date()?;
        Some(age_detail(&birth, &issued))
    }

    pub fn variables(&self) -> Vec<(String, String)> {
        if let Some(snapshot) = &self.issued_snapshot {
            return snapshot.variables.clone();
        }
        let mut values = vec![
            ("patient.name".to_owned(), self.patient_name.clone()),
            (
                "patient.national_id".to_owned(),
                self.patient_national_id
                    .clone()
                    .unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "patient.age".to_owned(),
                self.patient_age()
                    .map(|age| format!("{age} años"))
                    .unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "patient.age_detail".to_owned(),
                self.patient_age_detail().unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "patient.sex".to_owned(),
                self.patient_sex.clone().unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "patient.hcl".to_owned(),
                self.patient_hcl.clone().unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "patient.allergies".to_owned(),
                self.patient_allergies
                    .clone()
                    .unwrap_or_else(|| "—".to_owned()),
            ),
            ("doctor.name".to_owned(), self.doctor_name.clone()),
            (
                "doctor.specialty".to_owned(),
                self.doctor_specialty
                    .clone()
                    .unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "doctor.national_id".to_owned(),
                self.doctor_national_id
                    .clone()
                    .unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "doctor.license_no".to_owned(),
                self.doctor_license_no
                    .clone()
                    .unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "doctor.contact".to_owned(),
                [self.doctor_phone.clone(), self.doctor_email.clone()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<String>>()
                    .join(" · "),
            ),
            ("clinic.name".to_owned(), self.clinic_name.clone()),
            (
                "clinic.address".to_owned(),
                self.clinic_address
                    .clone()
                    .unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "clinic.phone".to_owned(),
                self.clinic_phone.clone().unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "prescription.number".to_owned(),
                self.rx_number
                    .map(|number| format!("{number:06}"))
                    .unwrap_or_else(|| "PENDIENTE".to_owned()),
            ),
            (
                "prescription.date".to_owned(),
                display_date(&self.issued_at),
            ),
            (
                "prescription.time".to_owned(),
                display_time(&self.issued_at),
            ),
            (
                "prescription.recetario_type".to_owned(),
                if self.recetario_type.trim().is_empty() {
                    "—".to_owned()
                } else {
                    self.recetario_type.to_uppercase()
                },
            ),
            (
                "prescription.validity".to_owned(),
                self.validity_days
                    .map(|days| format!("{days} DIA{}", if days == 1 { "" } else { "S" }))
                    .unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "prescription.diagnosis".to_owned(),
                self.diagnosis.clone().unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "prescription.warning_signs".to_owned(),
                self.warning_signs.clone().unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "prescription.instructions".to_owned(),
                self.instructions.clone().unwrap_or_else(|| "—".to_owned()),
            ),
            (
                "medications[]".to_owned(),
                self.items
                    .iter()
                    .map(|item| item.med_name.clone())
                    .collect::<Vec<String>>()
                    .join(", "),
            ),
        ];
        if values.last().is_some_and(|(_, value)| value.is_empty()) {
            if let Some(last) = values.last_mut() {
                last.1 = "—".to_owned();
            }
        }
        values
    }

    pub fn medications(&self) -> Vec<crate::forms::MedicationBlock> {
        if let Some(snapshot) = &self.issued_snapshot {
            return snapshot.medications.clone();
        }
        self.items
            .iter()
            .map(|item| crate::forms::MedicationBlock {
                name: item.med_name.clone(),
                dose: item.dose.clone().unwrap_or_default(),
                route: item.route.clone().unwrap_or_default(),
                frequency: item.frequency.clone().unwrap_or_default(),
                duration: item.duration.clone().unwrap_or_default(),
                quantity: item.quantity.clone().unwrap_or_default(),
                quantity_number: item.quantity_number,
                notes: item.notes.clone().unwrap_or_default(),
            })
            .collect()
    }
}

fn ecuador_offset() -> FixedOffset {
    FixedOffset::west_opt(5 * 3600).unwrap_or_else(|| FixedOffset::east_opt(0).unwrap())
}

fn display_date(value: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(value)
        .map(|moment| {
            moment
                .with_timezone(&ecuador_offset())
                .date_naive()
                .format("%d-%m-%Y")
                .to_string()
        })
        .unwrap_or_else(|_| value.to_owned())
}

fn display_time(value: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(value)
        .map(|moment| {
            moment
                .with_timezone(&ecuador_offset())
                .format("%H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| value.to_owned())
}

fn age_detail(birth: &NaiveDate, on: &NaiveDate) -> String {
    if birth > on {
        return "—".to_owned();
    }
    let mut years = on.year() - birth.year();
    if (on.month(), on.day()) < (birth.month(), birth.day()) {
        years -= 1;
    }
    let anniversary = birth
        .with_year(
            on.year()
                - if (on.month(), on.day()) < (birth.month(), birth.day()) {
                    1
                } else {
                    0
                },
        )
        .unwrap_or(*birth);
    let mut cursor = anniversary;
    let mut months = 0i32;
    while {
        let next = cursor.checked_add_months(chrono::Months::new(1));
        next.map(|d| d <= *on).unwrap_or(false)
    } {
        cursor = cursor
            .checked_add_months(chrono::Months::new(1))
            .unwrap_or(cursor);
        months += 1;
    }
    let days = (*on - cursor).num_days() as i32;
    format!("{years}a {months}m {days}d")
}

pub struct VerificationResult {
    pub status: String,
    pub doctor_name: Option<String>,
    pub issued_at: Option<String>,
    pub rx_number: Option<i32>,
}

fn canonical_verification_code(value: &str) -> String {
    let compact: String = value
        .trim()
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '-')
        .collect::<String>()
        .to_uppercase();
    if compact.len() == 16
        && compact
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
    {
        format!(
            "{}-{}-{}-{}",
            &compact[..4],
            &compact[4..8],
            &compact[8..12],
            &compact[12..16]
        )
    } else {
        compact
    }
}

pub async fn verify_code(pool: &DbPool, code: &str) -> Result<VerificationResult, AuthError> {
    let canonical = canonical_verification_code(code);
    let code_hash = auth_server::hash_token(&canonical);
    auth_server::with_conn(pool, move |connection| {
        let at = auth_server::now();
        let found = db::find_verification_code_by_hash(connection, &code_hash)?;
        let Some(verification) = found else {
            record_audit(
                connection,
                None,
                "verification_attempt",
                "verification",
                "not_found",
                Some(json!({ "status": "not found" })),
                &at,
            )?;
            return Ok(VerificationResult {
                status: "not found".to_owned(),
                doctor_name: None,
                issued_at: None,
                rx_number: None,
            });
        };
        let prescription = db::find_prescription_any(connection, &verification.prescription_id)?;
        let (doctor_name, issued_at, rx_number) = match prescription.as_ref() {
            Some(prescription) => {
                let doctor_name = prescription
                    .doctor_id
                    .as_deref()
                    .and_then(|doctor_id| {
                        db::find_doctor_by_id(connection, doctor_id).ok().flatten()
                    })
                    .and_then(|doctor| {
                        db::find_profile_by_id(connection, &doctor.profile_id)
                            .ok()
                            .flatten()
                    })
                    .map(|profile| profile.display_name)
                    .or_else(|| {
                        prescription
                            .created_by
                            .as_deref()
                            .and_then(|profile_id| {
                                db::find_profile_by_id(connection, profile_id)
                                    .ok()
                                    .flatten()
                            })
                            .map(|profile| profile.display_name)
                    });
                let issued_at = prescription
                    .signed_at
                    .clone()
                    .unwrap_or_else(|| prescription.created_at.clone());
                (doctor_name, Some(issued_at), prescription.rx_number)
            }
            None => (None, None, None),
        };
        record_audit(
            connection,
            None,
            "verification_attempt",
            "verification",
            &verification.id,
            Some(json!({ "status": verification.status })),
            &at,
        )?;
        Ok(VerificationResult {
            status: verification.status.clone(),
            doctor_name,
            issued_at,
            rx_number,
        })
    })
    .await
}

pub async fn prescription_document(
    pool: &DbPool,
    actor: &ActorContext,
    prescription_id: String,
    allow_draft: bool,
) -> Result<PrescriptionDocument, AuthError> {
    let role = actor
        .role()
        .ok_or_else(|| AuthError::Forbidden("Se necesita un rol en la clínica.".to_owned()))?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let actor_name = actor.profile.display_name.clone();
    let can_administer = actor.can_administer();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    auth_server::with_conn(pool, move |connection| {
        let prescription =
            db::find_prescription_by_id(connection, &clinic_id, &prescription_id)?
                .ok_or_else(|| AuthError::NotFound("Receta no encontrada.".to_owned()))?;
        if !can_administer {
            require_prescription_read(Some(role), doctor_id.as_deref(), &prescription)?;
        }
        if prescription.status == "draft" && !allow_draft {
            return Err(AuthError::Unprocessable(
                "La receta todavía no está firmada.".to_owned(),
            ));
        }
        let document = if prescription.status == "draft" {
            if let Some(version_id) = prescription.template_version_id.as_deref() {
                require_template_pin_access(connection, &clinic_id, doctor_id.as_deref(), version_id, role != Role::Secretary)?;
            }
            live_document_locked(connection, prescription, clinic_id, actor_name)?
        } else {
            issued_prescription_document(connection, &prescription)?
        };
        record_audit(
            connection,
            Some(&actor_id),
            "sensitive_read",
            "prescription",
            &document.prescription_id,
            Some(json!({ "scope": "pdf" })),
            &auth_server::now(),
        )?;
        Ok(document)
    })
    .await
}

pub(crate) fn issued_prescription_document(
    connection: &mut SqliteConnection,
    prescription: &db::Prescription,
) -> Result<PrescriptionDocument, AuthError> {
    let snapshot = read_issued_snapshot(prescription)?;
    let code = db::find_verification_code_by_prescription(connection, &prescription.id)?
        .map(|code| code.code);
    Ok(frozen_document(prescription, snapshot, code))
}

fn live_document_locked(
    connection: &mut SqliteConnection,
    prescription: db::Prescription,
    clinic_id: String,
    actor_name: String,
) -> Result<PrescriptionDocument, AuthError> {
    let version_id = prescription.template_version_id.clone().ok_or_else(|| {
        AuthError::Unprocessable("La receta no tiene una versión fijada.".to_owned())
    })?;
    let version = db::find_template_version_by_id(connection, &version_id)?
        .ok_or_else(|| AuthError::NotFound("Versión de plantilla no encontrada.".to_owned()))?;
    let margin_mm = crate::forms::template_theme_margin(version.theme.as_deref());
    let asset_ids = db::list_template_version_asset_ids(connection, &version.id)?;
    let patient = db::find_patient_any(connection, &clinic_id, &prescription.patient_id)?
        .ok_or_else(|| AuthError::NotFound("Paciente no encontrado.".to_owned()))?;
    let doctor = match prescription.doctor_id.as_deref() {
        Some(doctor_id) => db::find_doctor_by_id(connection, doctor_id)?,
        None => None,
    };
    let doctor_profile = match doctor.as_ref() {
        Some(doctor) => db::find_profile_by_id(connection, &doctor.profile_id)?,
        None => None,
    };
    let clinic = db::find_clinic_by_id(connection, &clinic_id)?
        .ok_or_else(|| AuthError::NotFound("Clínica no encontrada.".to_owned()))?;
    let items = db::list_prescription_items(connection, &prescription.id)?;
    let doctor_name = doctor_profile
        .map(|profile| profile.display_name)
        .unwrap_or(actor_name);
    Ok(PrescriptionDocument {
        prescription_id: prescription.id,
        clinic_id,
        status: prescription.status,
        rx_number: prescription.rx_number,
        verification_code: None,
        doc_json: version.doc_json,
        margin_mm,
        asset_ids,
        items,
        patient_name: patient.full_name,
        patient_national_id: patient.national_id,
        patient_birth_date: patient.birth_date,
        patient_hcl: patient.medical_record_no,
        patient_allergies: patient.allergies,
        patient_sex: patient.sex,
        doctor_name,
        doctor_specialty: doctor.as_ref().and_then(|doctor| doctor.specialty.clone()),
        doctor_national_id: doctor
            .as_ref()
            .and_then(|doctor| doctor.national_id.clone()),
        doctor_license_no: doctor.as_ref().and_then(|doctor| doctor.license_no.clone()),
        doctor_phone: doctor.as_ref().and_then(|doctor| doctor.phone.clone()),
        doctor_email: doctor.as_ref().and_then(|doctor| doctor.email.clone()),
        clinic_name: clinic.name,
        clinic_address: clinic.address,
        clinic_phone: clinic.phone,
        diagnosis: prescription.diagnosis,
        recetario_type: prescription.recetario_type,
        validity_days: prescription.validity_days,
        warning_signs: prescription.warning_signs,
        instructions: prescription.instructions,
        issued_at: prescription.signed_at.unwrap_or_default(),
        issued_snapshot: None,
    })
}

fn read_issued_snapshot(
    prescription: &db::Prescription,
) -> Result<crate::api::IssuedSnapshot, AuthError> {
    let raw = prescription.issued_snapshot.as_deref().ok_or_else(|| AuthError::Unprocessable(
        "El documento original no está disponible: esta receta se emitió sin historial conservado. Consulte el ejemplar original; los datos de la receta y su verificación siguen disponibles.".to_owned()))?;
    let snapshot: crate::api::IssuedSnapshot = serde_json::from_str(raw).map_err(|_| AuthError::Unprocessable(
        "El historial del documento no se puede leer. Contacte al administrador y conserve el ejemplar original.".to_owned()))?;
    snapshot
        .validate_structure()
        .map_err(AuthError::Unprocessable)?;
    if snapshot.prescription_id != prescription.id
        || snapshot.clinic_id != prescription.clinic_id
        || snapshot.patient_id != prescription.patient_id
        || snapshot.client_id != prescription.client_id
        || Some(snapshot.doctor_id.as_str()) != prescription.doctor_id.as_deref()
        || Some(snapshot.rx_number) != prescription.rx_number
        || Some(snapshot.issued_at.as_str()) != prescription.signed_at.as_deref()
    {
        return Err(AuthError::Unprocessable(
            "El documento conservado no corresponde a esta receta. Contacte al administrador."
                .to_owned(),
        ));
    }
    Ok(snapshot)
}

fn frozen_document(
    prescription: &db::Prescription,
    snapshot: crate::api::IssuedSnapshot,
    verification_code: Option<String>,
) -> PrescriptionDocument {
    let value = |key: &str| {
        snapshot
            .variables
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    };
    PrescriptionDocument {
        prescription_id: prescription.id.clone(),
        clinic_id: prescription.clinic_id.clone(),
        status: prescription.status.clone(),
        rx_number: Some(snapshot.rx_number),
        verification_code,
        doc_json: snapshot.doc_json.clone(),
        margin_mm: crate::forms::template_theme_margin(snapshot.theme.as_deref()),
        asset_ids: snapshot
            .assets
            .iter()
            .map(|asset| asset.id.clone())
            .collect(),
        items: Vec::new(),
        patient_name: value("patient.name").unwrap_or_default(),
        patient_national_id: value("patient.national_id"),
        patient_birth_date: snapshot.patient_birth_date.clone(),
        patient_hcl: value("patient.hcl"),
        patient_allergies: value("patient.allergies"),
        patient_sex: value("patient.sex"),
        doctor_name: value("doctor.name").unwrap_or_default(),
        doctor_specialty: value("doctor.specialty"),
        doctor_national_id: value("doctor.national_id"),
        doctor_license_no: value("doctor.license_no"),
        doctor_phone: None,
        doctor_email: None,
        clinic_name: value("clinic.name").unwrap_or_default(),
        clinic_address: value("clinic.address"),
        clinic_phone: value("clinic.phone"),
        diagnosis: value("prescription.diagnosis"),
        recetario_type: prescription.recetario_type.clone(),
        validity_days: prescription.validity_days,
        warning_signs: value("prescription.warning_signs"),
        instructions: value("prescription.instructions"),
        issued_at: snapshot.issued_at.clone(),
        issued_snapshot: Some(snapshot),
    }
}

fn snapshot_assets_locked(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    version_id: &str,
) -> Result<Vec<crate::api::IssuedSnapshotAsset>, AuthError> {
    let mut ids = db::list_template_version_asset_ids(connection, version_id)?;
    ids.sort();
    ids.into_iter().map(|id| {
        let asset = db::find_asset_by_id(connection, &id)?
            .filter(|asset| asset.clinic_id == clinic_id && asset.status == "ready" && asset.deleted_at.is_none())
            .ok_or_else(|| AuthError::Unprocessable("Falta una imagen fijada de la receta; vuelva a descargarla antes de firmar.".to_owned()))?;
        Ok(crate::api::IssuedSnapshotAsset { id, sha256: asset.sha256 })
    }).collect()
}

fn capture_issued_snapshot(
    connection: &mut SqliteConnection,
    prescription: &db::Prescription,
    actor_id: &str,
    device_id: &str,
) -> Result<crate::api::IssuedSnapshot, AuthError> {
    let version_id = prescription
        .template_version_id
        .as_deref()
        .ok_or_else(|| AuthError::Unprocessable("La receta no tiene plantilla.".to_owned()))?;
    let version =
        template_version_for_prescription(connection, &prescription.clinic_id, version_id)?;
    let actor_name = db::find_profile_by_id(connection, actor_id)?
        .ok_or(AuthError::Internal)?
        .display_name;
    let document = live_document_locked(
        connection,
        prescription.clone(),
        prescription.clinic_id.clone(),
        actor_name,
    )?;
    let snapshot = crate::api::IssuedSnapshot {
        version: 1,
        prescription_id: prescription.id.clone(),
        client_id: prescription.client_id.clone(),
        clinic_id: prescription.clinic_id.clone(),
        patient_id: prescription.patient_id.clone(),
        patient_birth_date: document.patient_birth_date.clone(),
        doctor_id: prescription.doctor_id.clone().ok_or(AuthError::Internal)?,
        actor_id: actor_id.to_owned(),
        device_id: device_id.to_owned(),
        template_version_id: version_id.to_owned(),
        rx_number: prescription.rx_number.ok_or(AuthError::Internal)?,
        issued_at: prescription.signed_at.clone().ok_or(AuthError::Internal)?,
        doc_sha256: auth_server::hash_token(&version.doc_json),
        theme_sha256: auth_server::hash_token(version.theme.as_deref().unwrap_or("")),
        doc_json: version.doc_json,
        theme: version.theme,
        assets: snapshot_assets_locked(connection, &prescription.clinic_id, version_id)?,
        variables: document.variables(),
        medications: document.medications(),
    };
    snapshot
        .validate_structure()
        .map_err(AuthError::Unprocessable)?;
    Ok(snapshot)
}

fn finish_issuance(
    connection: &mut SqliteConnection,
    mut prescription: db::Prescription,
    actor_id: &str,
    device_id: &str,
    at: &str,
) -> Result<PrescriptionDetail, AuthError> {
    let snapshot = capture_issued_snapshot(connection, &prescription, actor_id, device_id)?;
    let raw = serde_json::to_string(&snapshot).map_err(|_| AuthError::Internal)?;
    if db::bind_issued_snapshot(connection, &prescription.id, &raw)? != 1 {
        return Err(AuthError::Internal);
    }
    prescription.issued_snapshot = Some(raw);
    let (code, code_hash) = new_verification_code();
    db::insert_verification_code(
        connection,
        &db::NewVerificationCode {
            id: &Uuid::now_v7().to_string(),
            prescription_id: &prescription.id,
            code: &code,
            code_hash: &code_hash,
            status: "valid",
            created_at: at,
            updated_at: at,
            created_by: Some(actor_id),
        },
    )?;
    prescription_detail_locked(connection, prescription)
}

fn require_issuance_revision(
    connection: &mut SqliteConnection,
    prescription: &db::Prescription,
    expected_revision: i64,
) -> Result<(), AuthError> {
    if expected_revision < 0 {
        return Err(AuthError::BadRequest(
            "La revisión de la receta no es válida.".to_owned(),
        ));
    }
    if prescription.revision != expected_revision {
        return Err(AuthError::DraftConflict(Box::new(
            prescription_detail_locked(connection, prescription.clone())?,
        )));
    }
    Ok(())
}

pub async fn list_prescriptions(
    pool: &DbPool,
    actor: &ActorContext,
    patient_id: Option<String>,
    status: Option<String>,
    date: Option<String>,
) -> Result<Vec<PrescriptionListRow>, AuthError> {
    let role = actor
        .role()
        .ok_or_else(|| AuthError::Forbidden("Se necesita un rol en la clínica.".to_owned()))?;
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let doctor_filter = match role {
        Role::Doctor if !actor.can_administer() => Some(
            actor
                .doctor
                .as_ref()
                .ok_or_else(|| {
                    AuthError::Forbidden("El perfil no tiene ficha de médico.".to_owned())
                })?
                .id
                .clone(),
        ),
        _ => None,
    };
    let patient_id = patient_id
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let status = status
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let date = date
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    auth_server::with_conn(pool, move |connection| {
        let rows = db::list_prescriptions(
            connection,
            &clinic_id,
            doctor_filter.as_deref(),
            role == Role::Secretary,
            patient_id.as_deref(),
            status.as_deref(),
            date.as_deref(),
            200,
        )?;
        let mut result = Vec::with_capacity(rows.len());
        for prescription in rows {
            let patient_name =
                db::find_patient_any(connection, &clinic_id, &prescription.patient_id)?
                    .map(|patient| patient.full_name)
                    .unwrap_or_else(|| "Paciente eliminado".to_owned());
            result.push(PrescriptionListRow {
                prescription,
                patient_name,
            });
        }
        record_audit(
            connection,
            Some(&actor_id),
            "sensitive_read",
            "prescription",
            "list",
            Some(json!({ "scope": "list", "clinic_id": clinic_id })),
            &auth_server::now(),
        )?;
        Ok(result)
    })
    .await
}

pub async fn sign_prescription(
    pool: &DbPool,
    actor: &ActorContext,
    prescription_id: String,
    input: PrescriptionSignInput,
) -> Result<PrescriptionDetail, AuthError> {
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let role = actor.role();
    if role != Some(Role::Doctor) {
        return Err(AuthError::Forbidden(
            "Solo el médico puede firmar recetas.".to_owned(),
        ));
    }
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let device_id = actor.device_id.clone().unwrap_or_default();
    auth_server::with_conn(pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let prescription =
                db::find_prescription_by_id(connection, &clinic_id, &prescription_id)?
                    .ok_or_else(|| AuthError::NotFound("Receta no encontrada.".to_owned()))?;
            require_prescription_read(role, doctor_id.as_deref(), &prescription)?;
            let doctor_id = doctor_id.as_deref().ok_or_else(|| {
                AuthError::Forbidden("El perfil no tiene ficha de médico.".to_owned())
            })?;
            require_issuance_revision(connection, &prescription, input.expected_revision)?;
            if prescription.status != "draft" {
                if prescription.rx_number.is_some() {
                    return prescription_detail_locked(connection, prescription);
                }
                return Err(AuthError::Conflict(
                    "Solo un borrador se puede firmar.".to_owned(),
                ));
            }
            prescription_sign_allowed(role, Some(doctor_id), &prescription)?;
            if let Some(version_id) = prescription.template_version_id.as_deref() {
                require_template_pin_access(connection, &clinic_id, Some(doctor_id), version_id, true)?;
            }
            let warnings = prescription_warnings(connection, &prescription)?;
            if !warnings.is_empty() && !input.acknowledge_warnings {
                return Err(AuthError::UnacknowledgedWarnings(warnings));
            }
            let at = auth_server::now();
            let number = next_rx_number(connection, &clinic_id)?;
            db::mark_prescription_signed(
                connection,
                &clinic_id,
                &prescription.id,
                doctor_id,
                number,
                &at,
            )?;
            let signed = db::find_prescription_by_id(connection, &clinic_id, &prescription.id)?
                .ok_or(AuthError::Internal)?;
            let detail = finish_issuance(connection, signed, &actor_id, &device_id, &at)?;
            record_audit(
                connection,
                Some(&actor_id),
                "sign_prescription",
                "prescription",
                &prescription.id,
                Some(json!({ "rx_number": number, "warnings": warnings })),
                &at,
            )?;
            Ok(detail)
        })
    })
    .await
}

pub async fn void_prescription(
    pool: &DbPool,
    actor: &ActorContext,
    prescription_id: String,
    reason: String,
) -> Result<PrescriptionDetail, AuthError> {
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let role = actor.role();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let reason = reason.trim().to_owned();
    if reason.is_empty() {
        return Err(AuthError::BadRequest(
            "Escribe el motivo de anulación.".to_owned(),
        ));
    }
    if reason.chars().count() > 1000 {
        return Err(AuthError::BadRequest(
            "El motivo de anulación es demasiado largo.".to_owned(),
        ));
    }
    auth_server::with_conn(pool, move |connection| {
        db::immediate_transaction(connection, |connection| {
            let prescription =
                db::find_prescription_by_id(connection, &clinic_id, &prescription_id)?
                    .ok_or_else(|| AuthError::NotFound("Receta no encontrada.".to_owned()))?;
            require_prescription_read(role, doctor_id.as_deref(), &prescription)?;
            if role != Some(Role::Doctor)
                || doctor_id.as_deref() != prescription.doctor_id.as_deref()
                || doctor_id.is_none()
            {
                return Err(AuthError::NotFound("Receta no encontrada.".to_owned()));
            }
            if prescription.status == "voided" {
                if prescription.void_reason.as_deref() != Some(&reason) {
                    return Err(AuthError::Conflict(
                        "La receta ya fue anulada con otro motivo.".to_owned(),
                    ));
                }
                return prescription_detail_locked(connection, prescription);
            }
            prescription_transition_allowed(role, doctor_id.as_deref(), &prescription)?;
            let at = auth_server::now();
            db::mark_prescription_voided(connection, &clinic_id, &prescription.id, &reason, &at)?;
            if db::set_verification_code_status(connection, &prescription.id, "voided", &at)? != 1 {
                return Err(AuthError::Internal);
            }
            record_audit(
                connection,
                Some(&actor_id),
                "void_prescription",
                "prescription",
                &prescription.id,
                Some(json!({ "reason": reason })),
                &at,
            )?;
            let voided = db::find_prescription_by_id(connection, &clinic_id, &prescription.id)?
                .ok_or_else(|| AuthError::NotFound("Receta no encontrada.".to_owned()))?;
            prescription_detail_locked(connection, voided)
        })
    })
    .await
}

pub async fn supersede_prescription(
    pool: &DbPool,
    actor: &ActorContext,
    prescription_id: String,
    input: PrescriptionSupersedeInput,
) -> Result<PrescriptionDetail, AuthError> {
    let clinic_id = actor.clinic_id()?.to_owned();
    let actor_id = actor.profile.id.clone();
    let role = actor.role();
    let doctor_id = actor.doctor.as_ref().map(|doctor| doctor.id.clone());
    let device_id = actor.device_id.clone().unwrap_or_default();
    let client_id = input.client_id;
    if client_id.trim().is_empty() || client_id.trim().len() > 200 {
        return Err(AuthError::BadRequest(
            "El identificador de cliente no es válido.".to_owned(),
        ));
    }
    let diagnosis_override = clean_rx_text(input.diagnosis, 2000);
    let validity_override = clean_rx_text(input.validity, 200);
    let instructions_override = clean_rx_text(input.instructions, 8000);
    auth_server::with_conn(pool, move |connection| {
        let client_id = client_id.trim();
        db::immediate_transaction(connection, |connection| {
            let original =
                db::find_prescription_by_id(connection, &clinic_id, &prescription_id)?
                    .ok_or_else(|| AuthError::NotFound("Receta no encontrada.".to_owned()))?;
            require_prescription_read(role, doctor_id.as_deref(), &original)?;
            if role != Some(Role::Doctor)
                || doctor_id.is_none()
                || doctor_id.as_deref() != original.doctor_id.as_deref()
            {
                return Err(AuthError::NotFound("Receta no encontrada.".to_owned()));
            }
            require_issuance_revision(connection, &original, input.expected_revision)?;
            let diagnosis = diagnosis_override
                .as_deref()
                .or(original.diagnosis.as_deref());
            let validity = validity_override
                .as_deref()
                .or(original.validity.as_deref());
            let instructions = instructions_override
                .as_deref()
                .or(original.instructions.as_deref());
            if let Some(existing) =
                db::find_prescription_by_client_id(connection, &clinic_id, client_id)?
            {
                require_prescription_read(role, doctor_id.as_deref(), &existing)?;
                if doctor_id.as_deref() != existing.doctor_id.as_deref() {
                    return Err(AuthError::NotFound("Receta no encontrada.".to_owned()));
                }
                if existing.supersedes_id.as_deref() != Some(prescription_id.as_str())
                    || existing.diagnosis.as_deref() != diagnosis
                    || existing.validity.as_deref() != validity
                    || existing.instructions.as_deref() != instructions
                {
                    return Err(AuthError::Conflict(
                        "El identificador de cliente ya está en uso.".to_owned(),
                    ));
                }
                return prescription_detail_locked(connection, existing);
            }
            prescription_transition_allowed(role, doctor_id.as_deref(), &original)?;
            if let Some(version_id) = original.template_version_id.as_deref() {
                require_template_pin_access(connection, &clinic_id, doctor_id.as_deref(), version_id, true)?;
            }
            let warnings = prescription_warnings(connection, &original)?;
            if !warnings.is_empty() && !input.acknowledge_warnings {
                return Err(AuthError::UnacknowledgedWarnings(warnings));
            }
            let at = auth_server::now();
            let number = next_rx_number(connection, &clinic_id)?;
            let new_id = Uuid::now_v7().to_string();
            db::insert_prescription(
                connection,
                &db::NewPrescription {
                    id: &new_id,
                    patient_id: &original.patient_id,
                    doctor_id: doctor_id.as_deref(),
                    clinic_id: &clinic_id,
                    template_version_id: original.template_version_id.as_deref(),
                    status: "signed",
                    rx_number: Some(number),
                    diagnosis,
                    validity,
                    recetario_type: original.recetario_type.as_str(),
                    validity_days: original.validity_days,
                    warning_signs: original.warning_signs.as_deref(),
                    instructions,
                    signed_at: Some(&at),
                    synced_at: None,
                    voided_at: None,
                    void_reason: None,
                    client_id,
                    supersedes_id: Some(&original.id),
                    created_at: &at,
                    updated_at: &at,
                    created_by: Some(&actor_id),
                },
            )?;
            for item in db::list_prescription_items(connection, &original.id)? {
                let item_id = Uuid::now_v7().to_string();
                db::insert_prescription_item(
                    connection,
                    &db::NewPrescriptionItem {
                        id: &item_id,
                        prescription_id: &new_id,
                        position: item.position,
                        med_name: &item.med_name,
                        dose: item.dose.as_deref(),
                        route: item.route.as_deref(),
                        frequency: item.frequency.as_deref(),
                        duration: item.duration.as_deref(),
                        quantity: item.quantity.as_deref(),
                        quantity_number: item.quantity_number,
                        notes: item.notes.as_deref(),
                        created_at: &at,
                        updated_at: &at,
                        created_by: Some(&actor_id),
                    },
                )?;
            }
            let created = db::find_prescription_by_id(connection, &clinic_id, &new_id)?
                .ok_or(AuthError::Internal)?;
            let detail = finish_issuance(connection, created, &actor_id, &device_id, &at)?;
            db::mark_prescription_superseded(connection, &clinic_id, &original.id, &at)?;
            if db::set_verification_code_status(connection, &original.id, "superseded", &at)? != 1 {
                return Err(AuthError::Internal);
            }
            record_audit(
                connection,
                Some(&actor_id),
                "supersede_prescription",
                "prescription",
                &new_id,
                Some(json!({
                    "supersedes_id": original.id,
                    "rx_number": number,
                    "warnings": warnings,
                })),
                &at,
            )?;
            Ok(detail)
        })
    })
    .await
}

#[cfg(test)]
mod issued_snapshot_tests {
    #[tokio::test]
    async fn patient_arco_export_route() {
        use axum::{
            body::{to_bytes, Body},
            http::{Request, StatusCode},
        };
        use tower::ServiceExt;

        const ID: &str = "00000000-0000-7000-8000-000000000001";
        const FOREIGN: &str = "00000000-0000-7000-8000-000000000002";
        const DELETED: &str = "00000000-0000-7000-8000-000000000003";
        const MISSING: &str = "00000000-0000-7000-8000-000000000004";
        let fixture = fixture();
        let pool = &fixture.pool;
        {
            let mut conn = pool.get().unwrap();
            conn.batch_execute(&format!("
                UPDATE clinic_members SET role='administrator' WHERE profile_id='other';
                INSERT INTO patients(id,clinic_id,full_name,medical_record_no,allergies,deleted_at,created_at,updated_at) VALUES
                    ('{ID}','clinic','Synthetic Subject','HCL-123','Synthetic allergy',NULL,'2026','2026'),
                    ('{FOREIGN}','foreign-clinic','Foreign Subject',NULL,NULL,NULL,'2026','2026'),
                    ('{DELETED}','clinic','Deleted Subject',NULL,NULL,'2026','2026','2026');
                UPDATE prescriptions SET patient_id='{ID}' WHERE id='rx';
                WITH RECURSIVE numbers(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n<201)
                INSERT INTO prescriptions(id,patient_id,clinic_id,status,client_id,created_at,updated_at)
                    SELECT 'draft-'||n,'{ID}','clinic','draft','client-'||n,'2026','2026' FROM numbers;
                UPDATE prescriptions SET doctor_id='doctor', template_version_id='version' WHERE id='draft-1';
                UPDATE templates SET current_version_id='version' WHERE id='template';
                UPDATE template_versions SET variables_spec='[]' WHERE id='version';
                INSERT INTO prescriptions(id,patient_id,clinic_id,doctor_id,status,rx_number,signed_at,client_id,created_at,updated_at)
                    VALUES ('legacy','{ID}','clinic','doctor','signed',99,'2026-11-26T00:00:00Z','legacy','2026','2026');
                INSERT INTO verification_codes(id,prescription_id,code,code_hash,status,created_at,updated_at)
                    VALUES ('legacy-code','legacy','legacy-code','legacy-hash','valid','2026','2026');
                INSERT INTO prescriptions(id,patient_id,clinic_id,status,diagnosis,client_id,created_at,updated_at) VALUES
                    ('foreign-rx','{FOREIGN}','foreign-clinic','draft','Foreign diagnosis','foreign-client','2026','2026'),
                    ('unrelated','patient','clinic','draft','Unrelated diagnosis','unrelated-client','2026','2026');
                INSERT INTO user_mfa(user_id,secret,enabled,created_at,updated_at,last_step)
                    SELECT id,'JBSWY3DPEHPK3PXP',1,'2026','2026',0 FROM users;
                INSERT INTO devices(id,profile_id,platform,revoked_at,created_at,updated_at)
                    VALUES ('revoked-device','other','web','2026','2026','2026');
            ")).unwrap();
            for (token, user, expires, device) in [
                ("admin", "other", "2099", None),
                ("doctor", "actor", "2099", Some("device")),
                ("expired", "other", "2000", None),
                ("revoked", "other", "2099", Some("revoked-device")),
            ] {
                diesel::sql_query("INSERT INTO sessions(id,token_hash,user_id,expires_at,created_at,device_id,mfa_pending,mfa_verified) VALUES (?,?,?,?,'2026',?,0,1)")
                    .bind::<diesel::sql_types::Text,_>(token)
                    .bind::<diesel::sql_types::Text,_>(auth_server::hash_token(token))
                    .bind::<diesel::sql_types::Text,_>(user)
                    .bind::<diesel::sql_types::Text,_>(expires)
                    .bind::<diesel::sql_types::Nullable<diesel::sql_types::Text>,_>(device)
                    .execute(&mut *conn).unwrap();
            }
        }
        let author = actor(pool, "actor");
        sign_prescription(pool, &author, "rx".to_owned(), online_input())
            .await
            .unwrap();
        let app = crate::api_server::router(auth_server::AppState {
            pool: pool.clone(),
            cookie_secure: false,
            assets: None,
        });
        let request = |method: &str, path: String, token: &str, body: Body| {
            let app = app.clone();
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json")
                .header("cookie", format!("persona_session={token}"))
                .body(body)
                .unwrap();
            async move {
                let response = app.oneshot(request).await.unwrap();
                let (parts, body) = response.into_parts();
                let body: Value =
                    serde_json::from_slice(&to_bytes(body, 2_000_000).await.unwrap()).unwrap();
                (parts, body)
            }
        };
        let export = |id, token| {
            request(
                "POST",
                format!("/api/patients/{id}/export"),
                token,
                Body::empty(),
            )
        };
        for (token, status) in [
            ("", 401),
            ("expired", 401),
            ("revoked", 401),
            ("doctor", 403),
        ] {
            let (parts, body) = export(ID, token).await;
            assert_eq!(parts.status.as_u16(), status);
            assert!(body.get("patient").is_none());
        }
        let (_, missing) = export(MISSING, "admin").await;
        for id in [MISSING, FOREIGN, DELETED] {
            let (parts, body) = export(id, "admin").await;
            assert_eq!(parts.status, StatusCode::NOT_FOUND);
            assert_eq!(body, missing);
        }
        let (parts, before) = export(ID, "admin").await;
        assert_eq!(parts.status, StatusCode::OK);
        assert_eq!(parts.headers["cache-control"], "no-store");
        assert_eq!(
            parts.headers["content-type"],
            "application/json; charset=utf-8"
        );
        let filename = parts.headers["content-disposition"]
            .to_str()
            .unwrap()
            .strip_prefix("attachment; filename=\"")
            .unwrap()
            .strip_suffix(".json\"")
            .unwrap();
        assert_ne!(filename, ID);
        assert!(Uuid::parse_str(filename).is_ok());
        assert_eq!(before["schemaVersion"], 1);
        assert_eq!(before["patient"]["medicalRecordNo"], "HCL-123");
        assert!(before["patient"]["phone"].is_null());
        let rows = before["prescriptions"].as_array().unwrap();
        assert_eq!(rows.len(), 203);
        let legacy = rows.iter().find(|r| r["id"] == "legacy").unwrap();
        assert_eq!(legacy.get("issuedSnapshot"), Some(&Value::Null));
        assert_eq!(legacy["verification"]["code"], "legacy-code");
        let issued = rows.iter().find(|r| r["id"] == "rx").unwrap();
        assert_eq!(issued["issuedSnapshot"]["patientId"], ID);
        assert_eq!(issued["verification"]["status"], "valid");
        assert_eq!(issued["items"][0]["quantityNumber"], 7);
        assert_eq!(issued["items"][1]["medName"], "Second medication");
        assert!(!before.to_string().contains("Foreign diagnosis"));
        assert!(!before.to_string().contains("Unrelated diagnosis"));

        for (method, path, body) in [
            (
                "POST",
                "/api/prescriptions",
                json!({"patientId": ID, "templateVersionId": "version",
                "clientId": "local-draft", "diagnosis": "New acknowledged draft"}),
            ),
            (
                "PUT",
                "/api/prescriptions/draft-1",
                json!({"expectedRevision": 0,
                "operationId": "draft-edit", "diagnosis": "Acknowledged edit"}),
            ),
        ] {
            let (parts, body) = request(
                method,
                path.to_owned(),
                "doctor",
                Body::from(body.to_string()),
            )
            .await;
            assert!(parts.status.is_success(), "{}: {body}", parts.status);
        }
        let replacement = supersede_prescription(
            pool,
            &author,
            "rx".to_owned(),
            PrescriptionSupersedeInput {
                client_id: "replacement-client".to_owned(),
                expected_revision: 0,
                diagnosis: Some("Corrected diagnosis".to_owned()),
                validity: None,
                instructions: None,
                acknowledge_warnings: true,
            },
        )
        .await
        .unwrap();
        let replacement_id = replacement.prescription.id;
        void_prescription(
            pool,
            &author,
            replacement_id.clone(),
            "Synthetic reason".to_owned(),
        )
        .await
        .unwrap();
        let (_, after) = export(ID, "admin").await;
        let rows = after["prescriptions"].as_array().unwrap();
        assert_eq!(rows.len(), 205);
        assert!(before["prescriptions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "draft-1")
            .unwrap()["diagnosis"]
            .is_null());
        for diagnosis in ["New acknowledged draft", "Acknowledged edit"] {
            let draft = rows.iter().find(|r| r["diagnosis"] == diagnosis).unwrap();
            assert_eq!(draft["status"], "draft");
            for key in ["issuedSnapshot", "rxNumber", "signedAt", "verification"] {
                assert_eq!(draft.get(key), Some(&Value::Null));
            }
        }
        let superseded = rows.iter().find(|r| r["id"] == "rx").unwrap();
        assert_eq!(superseded["status"], "superseded");
        assert_eq!(superseded["verification"]["status"], "superseded");
        assert_eq!(superseded["rxNumber"], issued["rxNumber"]);
        let voided = rows.iter().find(|r| r["id"] == replacement_id).unwrap();
        assert_eq!(voided["supersedesId"], "rx");
        assert_eq!(voided["voidReason"], "Synthetic reason");
        assert_eq!(voided["verification"]["status"], "voided");
        let (parts, _) = request(
            "GET",
            "/api/clinic/export".to_owned(),
            "doctor",
            Body::empty(),
        )
        .await;
        assert_eq!(parts.status, StatusCode::FORBIDDEN);
        let (parts, clinic) = request(
            "GET",
            "/api/clinic/export".to_owned(),
            "admin",
            Body::empty(),
        )
        .await;
        assert!(parts.status.is_success());
        assert!(clinic["patients"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "patient"));
        assert!(clinic.get("schemaVersion").is_none());
        pool.get().unwrap().batch_execute("CREATE TRIGGER fail_patient_export BEFORE INSERT ON audit_log WHEN NEW.action='patient_export' BEGIN SELECT RAISE(ABORT,'audit failure'); END;").unwrap();
        let (parts, body) = export(ID, "admin").await;
        assert_eq!(parts.status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!parts.headers.contains_key("content-disposition"));
        assert!(body.get("patient").is_none());
        use crate::schema::audit_log::dsl::{
            action, actor_id, at, audit_log, entity_id, metadata_json,
        };
        let events = audit_log
            .filter(action.eq("patient_export"))
            .select((actor_id, entity_id, metadata_json, at))
            .load::<(Option<String>, String, Option<String>, String)>(&mut *pool.get().unwrap())
            .unwrap();
        assert_eq!(events.len(), 2);
        for (actor, entity, metadata, timestamp) in events {
            assert_eq!(actor.as_deref(), Some("other"));
            assert_eq!(entity, ID);
            let metadata: Value = serde_json::from_str(&metadata.unwrap()).unwrap();
            assert_eq!(metadata.as_object().unwrap().len(), 2);
            match metadata["prescriptions"].as_u64().unwrap() {
                203 => assert_eq!(metadata["items"], 2),
                205 => assert_eq!(metadata["items"], 4),
                count => panic!("Unexpected history count: {count}"),
            }
            assert!(chrono::DateTime::parse_from_rfc3339(&timestamp).is_ok());
        }
    }

    use super::*;
    use diesel::connection::SimpleConnection;
    use diesel::r2d2::{ConnectionManager, Pool};
    use diesel_migrations::MigrationHarness;

    struct Fixture {
        pool: DbPool,
        path: std::path::PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    fn fixture() -> Fixture {
        let path =
            std::env::temp_dir().join(format!("persona-issued-snapshot-{}.sqlite", Uuid::now_v7()));
        let pool = Pool::builder()
            .max_size(1)
            .build(ConnectionManager::<SqliteConnection>::new(
                path.to_string_lossy().into_owned(),
            ))
            .unwrap();
        {
            let mut connection = pool.get().unwrap();
            connection.batch_execute("PRAGMA foreign_keys=ON;").unwrap();
            connection.run_pending_migrations(db::MIGRATIONS).unwrap();
            connection.batch_execute("
                INSERT INTO users(id,email,password_hash,display_name,created_at,updated_at) VALUES
                    ('actor','actor@example.invalid','unused','Issued doctor','2026','2026'),
                    ('other','other@example.invalid','unused','Other doctor','2026','2026'),
                    ('foreign','foreign@example.invalid','unused','Foreign doctor','2026','2026');
                INSERT INTO profiles(id,auth_user_id,display_name,created_at,updated_at) SELECT id,id,display_name,'2026','2026' FROM users;
                INSERT INTO clinics(id,name,address,phone,server_retention_until,created_at,updated_at) VALUES
                    ('clinic','Issued clinic','Issued address','111','2099','2026','2026'),
                    ('foreign-clinic','Foreign clinic',NULL,NULL,'2099','2026','2026');
                INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at) VALUES
                    ('clinic','actor','doctor','2026','2026'),('clinic','other','doctor','2026','2026'),
                    ('foreign-clinic','foreign','doctor','2026','2026');
                INSERT INTO doctors(id,profile_id,specialty,license_no,national_id,phone,email,created_at,updated_at) VALUES
                    ('doctor','actor','Issued specialty','Issued license','Issued professional id','222','issued@example.invalid','2026','2026'),
                    ('other-doctor','other',NULL,NULL,NULL,NULL,NULL,'2026','2026'),
                    ('foreign-doctor','foreign',NULL,NULL,NULL,NULL,NULL,'2026','2026');
                INSERT INTO devices(id,profile_id,platform,created_at,updated_at) VALUES ('device','actor','macos','2026','2026');
                INSERT INTO patients(id,clinic_id,full_name,national_id,birth_date,sex,medical_record_no,allergies,created_at,updated_at)
                    VALUES ('patient','clinic','Issued patient','Issued identity','2000-11-27','female','Issued HCL','Issued allergy','2026','2026');
                INSERT INTO templates(id,owner_type,owner_id,name,status,created_at,updated_at)
                    VALUES ('template','clinic','clinic','Issued template','published','2026','2026');
                INSERT INTO assets(id,clinic_id,object_key,owner_type,owner_id,kind,content_type,size_bytes,sha256,status,created_at,updated_at)
                    VALUES ('asset','clinic','clinic/asset','clinic','clinic','logo','image/png',1,'0000000000000000000000000000000000000000000000000000000000000000','ready','2026','2026');
            ").unwrap();
            let mut document =
                crate::forms::parse_document(&crate::forms::default_document_json()).unwrap();
            document.letterhead.logo_asset_id = Some("asset".to_owned());
            document.letterhead.doctor_details =
                "{{doctor.name}} · {{doctor.specialty}}".to_owned();
            document.letterhead.clinic_details = "{{clinic.name}} · {{clinic.address}}".to_owned();
            diesel::sql_query("INSERT INTO template_versions(id,template_id,version_no,doc_json,variables_spec,theme,status,created_at,updated_at) VALUES ('version','template',1,?,'{}','{\"margin_mm\":21}','published','2026','2026')")
                .bind::<diesel::sql_types::Text,_>(serde_json::to_string(&document).unwrap()).execute(&mut *connection).unwrap();
            connection.batch_execute("
                INSERT INTO template_version_assets(template_version_id,asset_id) VALUES ('version','asset');
                INSERT INTO prescriptions(id,patient_id,doctor_id,clinic_id,template_version_id,status,diagnosis,validity,recetario_type,validity_days,warning_signs,instructions,client_id,created_at,updated_at,created_by)
                    VALUES ('rx','patient','doctor','clinic','version','draft','Issued diagnosis','Issued validity','ambulatorio',3,'Issued warning','Issued instructions','client','2026-11-26T04:59:00Z','2026','actor');
                INSERT INTO prescription_items(id,prescription_id,position,med_name,dose,route,frequency,duration,quantity,quantity_number,notes,created_at,updated_at)
                    VALUES ('item','rx',1,'Issued medication','Issued dose','Issued route','Issued frequency','Issued duration','Issued quantity',7,'Issued notes','2026','2026'),
                           ('item-two','rx',2,'Second medication','Second dose','Second route','Second frequency','Second duration','Second quantity',2,'Second notes','2026','2026');
            ").unwrap();
        }
        Fixture { pool, path }
    }

    fn actor(pool: &DbPool, id: &str) -> ActorContext {
        let mut connection = pool.get().unwrap();
        let clinic_id = if id == "foreign" { "foreign-clinic" } else { "clinic" };
        let member = db::find_membership(&mut connection, clinic_id, id)
            .unwrap()
            .unwrap();
        ActorContext {
            user: db::find_user_by_id(&mut connection, id).unwrap().unwrap(),
            session_id: "session".to_owned(),
            device_id: Some("device".to_owned()),
            profile: db::find_profile_by_id(&mut connection, id)
                .unwrap()
                .unwrap(),
            clinic: db::find_clinic_by_id(&mut connection, &member.clinic_id).unwrap(),
            doctor: db::find_doctor_by_profile_id(&mut connection, id).unwrap(),
            member: Some(member),
        }
    }

    fn online_input() -> PrescriptionSignInput {
        PrescriptionSignInput {
            expected_revision: 0,
            acknowledge_warnings: true,
        }
    }

    fn mutate_live(pool: &DbPool) {
        pool.get().unwrap().batch_execute("
            UPDATE patients SET full_name='Changed patient',national_id='Changed identity',birth_date='1990-01-01',sex='other',medical_record_no='Changed HCL',allergies='Changed allergy';
            UPDATE profiles SET display_name='Changed doctor' WHERE id='actor';
            UPDATE doctors SET specialty='Changed specialty',license_no='Changed license',national_id='Changed professional id',phone='333',email='changed@example.invalid' WHERE id='doctor';
            UPDATE clinics SET name='Changed clinic',address='Changed address',phone='444' WHERE id='clinic';
        ").unwrap();
    }

    #[tokio::test]
    async fn standard_prescription_pins_private_immutable_layout() {
        let fixture = fixture();
        let pool = &fixture.pool;
        let author = actor(pool, "actor");
        let standard_id = crate::forms::standard_prescription_version_id("clinic");
        let input = |template_version_id: String, client_id: &str| PrescriptionInput {
            prescription_id: None,
            patient_id: "patient".to_owned(),
            template_version_id,
            client_id: Some(client_id.to_owned()),
            diagnosis: None,
            validity: None,
            recetario_type: None,
            validity_days: None,
            warning_signs: None,
            instructions: None,
            seed_template_medications: None,
        };
        assert!(matches!(
            create_prescription(pool, &author, input(format!(" {standard_id}"), "wrong"))
                .await,
            Err(AuthError::NotFound(_))
        ));
        assert!(matches!(
            create_prescription(
                pool,
                &author,
                input(crate::forms::standard_prescription_version_id("foreign-clinic"), "foreign"),
            )
            .await,
            Err(AuthError::NotFound(_))
        ));
        let draft = create_prescription(pool, &author, input(standard_id.clone(), "standard"))
            .await
            .unwrap();
        assert_eq!(draft.template_version_id.as_deref(), Some(standard_id.as_str()));
        assert_eq!(draft.diagnosis, None);
        let replay = create_prescription(pool, &author, input(standard_id.clone(), "standard"))
            .await
            .unwrap();
        assert_eq!(replay.id, draft.id);
        let second = create_prescription(pool, &actor(pool, "other"), input(standard_id.clone(), "second"))
            .await
            .unwrap();
        assert_eq!(second.template_version_id, draft.template_version_id);
        let version = db::find_template_version_by_id(&mut pool.get().unwrap(), &standard_id)
            .unwrap()
            .unwrap();
        assert!(list_templates(pool, &author)
            .await
            .unwrap()
            .iter()
            .all(|(template, _)| template.id != version.template_id));
        assert!(matches!(
            get_template(pool, &author, version.template_id.clone()).await,
            Err(AuthError::NotFound(_))
        ));
        assert!(matches!(
            archive_template(pool, &author, version.template_id.clone()).await,
            Err(AuthError::NotFound(_))
        ));
        assert!(matches!(
            crate::template_sharing::submit_template_share(pool, &author, standard_id).await,
            Err(AuthError::NotFound(_))
        ));
        let preview = prescription_document(pool, &author, draft.id.clone(), true)
            .await
            .unwrap();
        assert!(preview.medications().is_empty());
        let issued = sign_prescription(pool, &author, draft.id, online_input())
            .await
            .unwrap();
        let snapshot = read_issued_snapshot(&issued.prescription).unwrap();
        assert_eq!(snapshot.doc_json, preview.doc_json);
        assert_eq!(snapshot.template_version_id, version.id);
        assert_eq!(snapshot.doc_json, version.doc_json);
    }

    #[tokio::test]
    async fn online_first_prescriptions_freezes_render_and_lifecycle() {
        let fixture = fixture();
        let pool = &fixture.pool;
        let author = actor(pool, "actor");
        let first = sign_prescription(pool, &author, "rx".to_owned(), online_input())
            .await
            .unwrap();
        let snapshot = read_issued_snapshot(&first.prescription).unwrap();
        let before = prescription_document(pool, &author, "rx".to_owned(), false)
            .await
            .unwrap();
        assert_eq!(before.variables(), snapshot.variables);
        assert_eq!(before.medications(), snapshot.medications);
        assert_eq!(before.margin_mm, 21);
        assert!(
            diesel::sql_query("UPDATE prescriptions SET issued_snapshot='{}' WHERE id='rx'")
                .execute(&mut *pool.get().unwrap())
                .is_err()
        );
        assert_eq!(snapshot.assets[0].id, "asset");
        mutate_live(pool);
        pool.get().unwrap().batch_execute("UPDATE template_versions SET doc_json='{}',theme='{\"margin_mm\":40}'; UPDATE prescription_items SET med_name='Changed medication',dose='Changed dose'; UPDATE assets SET sha256='changed'; UPDATE prescriptions SET diagnosis='Changed diagnosis',warning_signs='Changed warning',instructions='Changed instructions';").unwrap();
        let after = prescription_document(pool, &author, "rx".to_owned(), false)
            .await
            .unwrap();
        assert_eq!(after.variables(), before.variables());
        assert_eq!(after.medications(), before.medications());
        assert_eq!(after.doc_json, before.doc_json);
        assert_eq!(after.margin_mm, before.margin_mm);
        assert_eq!(after.issued_snapshot, before.issued_snapshot);
        let replay = sign_prescription(pool, &author, "rx".to_owned(), online_input())
            .await
            .unwrap();
        assert_eq!(
            replay.prescription.issued_snapshot,
            first.prescription.issued_snapshot
        );
        assert_eq!(
            replay.verification.as_ref().unwrap().code,
            first.verification.as_ref().unwrap().code
        );
        assert!(
            get_prescription(pool, &actor(pool, "other"), "rx".to_owned())
                .await
                .is_err()
        );
        assert!(
            prescription_document(pool, &actor(pool, "foreign"), "rx".to_owned(), true)
                .await
                .is_err()
        );
        let verification = verify_code(pool, &first.verification.as_ref().unwrap().code)
            .await
            .unwrap();
        let public = json!({ "status": verification.status, "doctorName": verification.doctor_name, "issuedAt": verification.issued_at, "rxNumber": verification.rx_number });
        assert!(!public.to_string().contains("Issued patient"));
        assert!(!public.to_string().contains("Issued diagnosis"));
        assert!(public.get("issuedSnapshot").is_none());
        let voided = void_prescription(
            pool,
            &author,
            "rx".to_owned(),
            "Test cancellation".to_owned(),
        )
        .await
        .unwrap();
        assert_eq!(
            voided.prescription.issued_snapshot,
            first.prescription.issued_snapshot
        );
        assert_eq!(
            prescription_document(pool, &author, "rx".to_owned(), true)
                .await
                .unwrap()
                .variables(),
            before.variables()
        );
    }

    #[tokio::test]
    async fn online_first_prescriptions_failure_rolls_back_status_number_code_and_audit() {
        let fixture = fixture();
        let pool = &fixture.pool;
        pool.get().unwrap().batch_execute("CREATE TRIGGER fail_issue_audit BEFORE INSERT ON audit_log WHEN NEW.action = 'sign_prescription' BEGIN SELECT RAISE(ABORT,'issue failure'); END;").unwrap();
        assert!(
            sign_prescription(pool, &actor(pool, "actor"), "rx".to_owned(), online_input())
                .await
                .is_err()
        );
        {
            let mut connection = pool.get().unwrap();
            let saved = db::find_prescription_by_id(&mut connection, "clinic", "rx")
                .unwrap()
                .unwrap();
            assert_eq!(saved.status, "draft");
            assert!(
                saved.rx_number.is_none()
                    && saved.signed_at.is_none()
                    && saved.issued_snapshot.is_none()
            );
            assert!(db::find_rx_counter(&mut connection, "clinic")
                .unwrap()
                .is_none());
            assert!(
                db::find_verification_code_by_prescription(&mut connection, "rx")
                    .unwrap()
                    .is_none()
            );
            assert_eq!(
                crate::schema::audit_log::table
                    .count()
                    .get_result::<i64>(&mut *connection)
                    .unwrap(),
                0
            );
            connection
                .batch_execute("DROP TRIGGER fail_issue_audit; UPDATE assets SET status='pending';")
                .unwrap();
        }
        assert!(
            sign_prescription(pool, &actor(pool, "actor"), "rx".to_owned(), online_input())
                .await
                .is_err()
        );
        let mut connection = pool.get().unwrap();
        assert!(db::find_rx_counter(&mut connection, "clinic")
            .unwrap()
            .is_none());
        assert_eq!(
            db::find_prescription_by_id(&mut connection, "clinic", "rx")
                .unwrap()
                .unwrap()
                .status,
            "draft"
        );
    }

    #[tokio::test]
    async fn online_first_prescriptions_correction_and_snapshot_migration() {
        let fixture = fixture();
        let pool = &fixture.pool;
        let author = actor(pool, "actor");
        let first = sign_prescription(pool, &author, "rx".to_owned(), online_input())
            .await
            .unwrap();
        let replacement = supersede_prescription(
            pool,
            &author,
            "rx".to_owned(),
            PrescriptionSupersedeInput {
                client_id: "replacement-client".to_owned(),
                expected_revision: 0,
                diagnosis: Some("Corrected diagnosis".to_owned()),
                validity: None,
                instructions: None,
                acknowledge_warnings: true,
            },
        )
        .await
        .unwrap();
        let replacement_id = replacement.prescription.id.clone();
        assert!(replacement.prescription.issued_snapshot.is_some());
        assert_ne!(
            replacement.prescription.issued_snapshot,
            first.prescription.issued_snapshot
        );
        let original = get_prescription(pool, &author, "rx".to_owned())
            .await
            .unwrap();
        assert_eq!(original.prescription.status, "superseded");
        assert_eq!(
            original.prescription.issued_snapshot,
            first.prescription.issued_snapshot
        );
        {
            let mut connection = pool.get().unwrap();
            while connection
                .applied_migrations()
                .unwrap()
                .iter()
                .any(|version| version.to_string() == "20261127000000")
            {
                connection.revert_last_migration(db::MIGRATIONS).unwrap();
            }
            connection.batch_execute("
                INSERT INTO prescriptions(id,patient_id,doctor_id,clinic_id,template_version_id,status,client_id,created_at,updated_at) VALUES
                    ('legacy-signed','patient','doctor','clinic','version','signed','legacy-signed','2026','2026'),
                    ('legacy-voided','patient','doctor','clinic','version','voided','legacy-voided','2026','2026'),
                    ('pending-draft','patient','doctor','clinic','version','draft','pending-draft','2026','2026');
            ").unwrap();
            connection.run_pending_migrations(db::MIGRATIONS).unwrap();
        }
        for id in ["rx", &replacement_id, "legacy-signed", "legacy-voided"] {
            let detail = get_prescription(pool, &author, id.to_owned())
                .await
                .unwrap();
            assert!(detail.prescription.issued_snapshot.is_none());
            assert!(matches!(
                prescription_document(pool, &author, id.to_owned(), true).await,
                Err(AuthError::Unprocessable(_))
            ));
        }
        let pending = get_prescription(pool, &author, "pending-draft".to_owned())
            .await
            .unwrap();
        assert!(pending.prescription.synced_at.is_none());
        assert_eq!(pending.prescription.status, "draft");
        assert!(
            prescription_document(pool, &author, "pending-draft".to_owned(), true)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn online_first_prescriptions_private_delivery_and_preview_pdf_use_frozen_inputs() {
        use axum::extract::{Path, State};
        async fn body(response: axum::response::Response) -> Vec<u8> {
            axum::body::to_bytes(response.into_body(), 2_000_000)
                .await
                .unwrap()
                .to_vec()
        }
        let headers = |id: &str| {
            let mut headers = axum::http::HeaderMap::new();
            headers.insert(
                axum::http::header::COOKIE,
                format!("persona_session={id}").parse().unwrap(),
            );
            headers
        };
        let fixture = fixture();
        let pool = &fixture.pool;
        {
            let mut connection = pool.get().unwrap();
            let version = db::find_template_version_by_id(&mut connection, "version")
                .unwrap()
                .unwrap();
            let mut document = crate::forms::parse_document(&version.doc_json).unwrap();
            document.letterhead.logo_asset_id = None;
            diesel::sql_query("UPDATE template_versions SET doc_json=? WHERE id='version'")
                .bind::<diesel::sql_types::Text, _>(serde_json::to_string(&document).unwrap())
                .execute(&mut *connection)
                .unwrap();
            connection.batch_execute("
                DELETE FROM template_version_assets WHERE template_version_id='version';
                INSERT INTO users(id,email,password_hash,display_name,created_at,updated_at)
                    VALUES ('secretary','secretary@example.invalid','unused','Secretary','2026','2026');
                INSERT INTO profiles(id,auth_user_id,display_name,created_at,updated_at)
                    VALUES ('secretary','secretary','Secretary','2026','2026');
                INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at)
                    VALUES ('clinic','secretary','secretary','2026','2026');
                INSERT INTO user_mfa(user_id,secret,enabled,created_at,updated_at,last_step)
                    VALUES ('actor','JBSWY3DPEHPK3PXP',1,'2026','2026',0),
                           ('other','JBSWY3DPEHPK3PXP',1,'2026','2026',0),
                           ('foreign','JBSWY3DPEHPK3PXP',1,'2026','2026',0);
            ").unwrap();
            for id in ["actor", "other", "foreign", "secretary"] {
                let verified = if id == "secretary" { 0 } else { 1 };
                diesel::sql_query("INSERT INTO sessions(id,user_id,token_hash,expires_at,created_at,mfa_pending,mfa_verified) VALUES (?,?,?,'2099-01-01T00:00:00Z','2026',0,?)")
                    .bind::<diesel::sql_types::Text,_>(id)
                    .bind::<diesel::sql_types::Text,_>(id)
                    .bind::<diesel::sql_types::Text,_>(auth_server::hash_token(id))
                    .bind::<diesel::sql_types::Integer,_>(verified)
                    .execute(&mut *connection).unwrap();
            }
        }
        sign_prescription(pool, &actor(pool, "actor"), "rx".to_owned(), online_input())
            .await
            .unwrap();
        let app = auth_server::AppState {
            pool: pool.clone(),
            cookie_secure: false,
            assets: None,
        };
        let response = crate::api_server::get_prescription(
            State(app.clone()),
            headers("actor"),
            Path("rx".to_owned()),
        )
        .await
        .unwrap();
        let detail: serde_json::Value = serde_json::from_slice(&body(response).await).unwrap();
        assert_eq!(detail["issuedSnapshot"]["version"], 1);
        assert_eq!(detail["historyAvailability"], "available");
        for who in ["other", "foreign"] {
            assert!(crate::api_server::get_prescription(
                State(app.clone()),
                headers(who),
                Path("rx".to_owned())
            )
            .await
            .is_err());
            assert!(crate::pdf_server::prescription_preview(
                State(app.clone()),
                headers(who),
                Path("rx".to_owned())
            )
            .await
            .is_err());
        }
        let response = crate::pdf_server::prescription_preview(
            State(app.clone()),
            headers("actor"),
            Path("rx".to_owned()),
        )
        .await
        .unwrap();
        let before: serde_json::Value = serde_json::from_slice(&body(response).await).unwrap();
        mutate_live(pool);
        pool.get().unwrap().batch_execute("UPDATE template_versions SET doc_json='{}',theme='{\"margin_mm\":40}' WHERE id='version'; UPDATE prescriptions SET diagnosis='Changed diagnosis' WHERE id='rx'; UPDATE prescription_items SET med_name='Changed medication';").unwrap();
        let response = crate::pdf_server::prescription_preview(
            State(app.clone()),
            headers("secretary"),
            Path("rx".to_owned()),
        )
        .await
        .unwrap();
        let after: serde_json::Value = serde_json::from_slice(&body(response).await).unwrap();
        for key in [
            "variables",
            "medications",
            "docJson",
            "marginMm",
            "issuedAt",
            "imageSources",
            "qrDataUrl",
        ] {
            assert_eq!(before[key], after[key], "{key}");
        }
        let response = crate::pdf_server::prescription_pdf(
            State(app.clone()),
            headers("secretary"),
            Path("rx".to_owned()),
        )
        .await
        .unwrap();
        assert_eq!(
            response
                .headers()
                .get(axum::http::header::CONTENT_TYPE)
                .unwrap(),
            "application/pdf"
        );
        let bytes = body(response).await;
        assert!(bytes.starts_with(b"%PDF-"));
        let pdf =
            printpdf::PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
        assert!(after["imageSources"].as_array().unwrap().is_empty());
        assert!(!pdf.resources.xobjects.map.is_empty());
        let code = detail["verification"]["code"].as_str().unwrap().to_owned();
        assert_eq!(after["verificationCode"], code);
        assert_eq!(code.split('-').count(), 4);
        assert!(code
            .split('-')
            .all(|segment| segment.len() == 4
                && segment.bytes().all(|byte| byte.is_ascii_hexdigit())));
        let response = crate::verify_server::verify(State(app), Path(code))
            .await
            .unwrap();
        let public: serde_json::Value = serde_json::from_slice(&body(response).await).unwrap();
        assert!(public.get("issuedSnapshot").is_none());
        assert!(public.get("patientName").is_none());
        assert!(!public.to_string().contains("Issued diagnosis"));
        assert!(!public.to_string().contains("Issued patient"));
        assert!(!public.to_string().contains("Changed patient"));
    }
}
