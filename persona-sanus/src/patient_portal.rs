use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use diesel::prelude::*;
use diesel::sql_types::{BigInt, Integer, Nullable, Text};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth_server::{self, AppState, AuthError, SESSION_COOKIE};
use crate::db::{self, Profile, SessionRow};
use crate::service::{self, Role};

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/patients/{patient_id}/portal-links",
            get(staff_links).post(request_link),
        )
        .route(
            "/api/patients/{patient_id}/portal-links/{id}/revoke",
            post(staff_revoke),
        )
        .route("/api/portal/links", get(patient_links))
        .route("/api/portal/links/{id}/{action}", post(patient_decision))
        .route("/api/portal/prescriptions", get(list_prescriptions))
        .route("/api/portal/prescriptions/{id}", get(prescription_detail))
        .route("/api/portal/prescriptions/{id}/pdf", get(prescription_pdf))
        .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
}

async fn transaction<T, F>(
    state: &AppState,
    headers: &HeaderMap,
    operation: F,
) -> Result<T, AuthError>
where
    T: Send + 'static,
    F: Fn(&mut SqliteConnection, &SessionRow, &Profile, &HeaderMap, &str) -> Result<T, AuthError>
        + Send
        + 'static,
{
    let unauthorized = || AuthError::Unauthorized("Se requiere iniciar sesión.".to_owned());
    let token = auth_server::cookie_value(headers, SESSION_COOKIE).ok_or_else(unauthorized)?;
    let hash = auth_server::hash_token(&token);
    let headers = headers.clone();
    auth_server::with_conn(&state.pool, move |conn| {
        db::immediate_transaction::<_, AuthError, _>(conn, |conn| {
            let now = auth_server::now();
            let Some((session, _, profile)) = service::load_live_session(conn, &hash, &now)? else {
                return Ok(Err(unauthorized()));
            };
            let result = if headers
                .get_all("x-profile-id")
                .iter()
                .any(|id| id != profile.id.as_str())
            {
                Err(forbidden())
            } else {
                operation(conn, &session, &profile, &headers, &now)
            };
            match result {
                Err(
                    error @ (AuthError::NotFound(_)
                    | AuthError::Forbidden(_)
                    | AuthError::BadRequest(_)),
                ) => {
                    record_denial(conn, &profile.id, &now)?;
                    Ok(Err(error))
                }
                Err(error) => Err(error),
                Ok(value) => Ok(Ok(value)),
            }
        })?
    })
    .await
}

pub(crate) fn record_denial(
    conn: &mut SqliteConnection,
    actor: &str,
    now: &str,
) -> Result<(), AuthError> {
    service::record_audit(
        conn,
        Some(actor),
        "deny_patient_portal_access",
        "patient_portal",
        "denied",
        None,
        now,
    )
}

fn forbidden() -> AuthError {
    AuthError::Forbidden("No tienes autorización para esta acción.".to_owned())
}

fn unavailable() -> AuthError {
    AuthError::NotFound("El acceso solicitado no está disponible.".to_owned())
}

fn is_patient(profile: &Profile) -> bool {
    profile.status == "active" && profile.account_kind.as_deref() == Some("patient")
}

fn require_patient(profile: &Profile, headers: &HeaderMap) -> Result<(), AuthError> {
    if !is_patient(profile) || headers.contains_key("x-practice-id") {
        return Err(forbidden());
    }
    Ok(())
}

fn staff_record<'a>(
    conn: &mut SqliteConnection,
    session: &'a SessionRow,
    profile: &Profile,
    headers: &HeaderMap,
    patient_id: &str,
) -> Result<&'a str, AuthError> {
    let clinic = session.active_clinic_id.as_deref().ok_or_else(forbidden)?;
    if is_patient(profile)
        || headers
            .get_all("x-practice-id")
            .iter()
            .any(|id| id != clinic)
        || !matches!(
            db::find_membership(conn, clinic, &profile.id)?.and_then(|m| Role::parse(&m.role)),
            Some(Role::Doctor | Role::Nursing | Role::Secretary)
        )
    {
        return Err(forbidden());
    }
    use crate::schema::patients::dsl as p;
    let live = p::patients
        .filter(p::id.eq(patient_id))
        .filter(p::clinic_id.eq(clinic))
        .filter(p::deleted_at.is_null());
    if !diesel::select(diesel::dsl::exists(live)).get_result::<bool>(conn)? {
        return Err(unavailable());
    }
    Ok(clinic)
}

fn link_audit(
    conn: &mut SqliteConnection,
    actor: &Profile,
    action: &str,
    id: &str,
    clinic: Option<&str>,
    now: &str,
) -> Result<(), AuthError> {
    service::record_audit(
        conn,
        Some(&actor.id),
        action,
        "patient_portal_link",
        id,
        clinic.map(|clinic| json!({"clinic_id": clinic})),
        now,
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LinkRequest {
    email: String,
    #[serde(default)]
    identity_verified: bool,
}

async fn request_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
    Json(input): Json<LinkRequest>,
) -> Result<Json<Value>, AuthError> {
    let email = input.email.trim().to_lowercase();
    transaction(&state, &headers, move |conn, session, actor, headers, now| {
        let clinic = staff_record(conn, session, actor, headers, &patient_id)?;
        if !input.identity_verified {
            return Err(AuthError::BadRequest("Confirma que verificaste la identidad fuera de la aplicación.".to_owned()));
        }
        if let Some(user) = db::find_user_by_email(conn, &email)?.filter(auth_server::login_allowed) {
            if let Some(profile) = db::find_profile_by_auth_user_id(conn, &user.id)?.filter(is_patient) {
                diesel::sql_query("UPDATE patient_portal_links SET status = 'expired', decided_at = expires_at WHERE patient_id = ? AND profile_id = ? AND status = 'pending' AND expires_at <= ?")
                    .bind::<Text, _>(&patient_id).bind::<Text, _>(&profile.id).bind::<Text, _>(now).execute(conn)?;
                let id = Uuid::now_v7().to_string();
                let created = diesel::sql_query("INSERT INTO patient_portal_links (id, patient_id, clinic_id, profile_id, created_by, status, created_at, expires_at) VALUES (?, ?, ?, ?, ?, 'pending', ?, strftime('%Y-%m-%dT%H:%M:%SZ', ?, '+7 days')) ON CONFLICT(patient_id, profile_id) WHERE status IN ('pending', 'accepted') DO NOTHING")
                    .bind::<Text, _>(&id).bind::<Text, _>(&patient_id).bind::<Text, _>(clinic)
                    .bind::<Text, _>(&profile.id).bind::<Text, _>(&actor.id)
                    .bind::<Text, _>(now).bind::<Text, _>(now).execute(conn)?;
                if created == 1 {
                    service::record_audit(conn, None, "create_patient_portal_link", "patient_portal_link", &id, None, now)?;
                }
            }
        }
        service::record_audit(conn, Some(&actor.id), "request_patient_portal_link", "patient", &patient_id, None, now)?;
        Ok(Json(json!({"ok": true})))
    }).await
}

#[derive(QueryableByName, Serialize)]
#[serde(rename_all = "camelCase")]
struct Link {
    #[diesel(sql_type = Text)]
    id: String,
    #[diesel(sql_type = Text)]
    clinic_name: String,
    #[diesel(sql_type = Text)]
    status: String,
    #[diesel(sql_type = Text)]
    created_at: String,
    #[diesel(sql_type = Text)]
    expires_at: String,
}

async fn staff_links(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<Vec<Link>>, AuthError> {
    transaction(&state, &headers, move |conn, session, profile, headers, _| {
        let clinic = staff_record(conn, session, profile, headers, &patient_id)?;
        Ok(Json(diesel::sql_query("SELECT l.id, c.name AS clinic_name, l.status, l.created_at, l.expires_at FROM patient_portal_links l JOIN clinics c ON c.id = l.clinic_id WHERE l.patient_id = ? AND l.clinic_id = ? AND l.status = 'accepted' ORDER BY l.created_at DESC, l.id DESC")
            .bind::<Text, _>(&patient_id).bind::<Text, _>(clinic).load(conn)?))
    }).await
}

async fn staff_revoke(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((patient_id, id)): Path<(String, String)>,
    Json(_): Json<Value>,
) -> Result<Json<Value>, AuthError> {
    transaction(&state, &headers, move |conn, session, actor, headers, now| {
        let clinic = staff_record(conn, session, actor, headers, &patient_id)?;
        let changed = diesel::sql_query("UPDATE patient_portal_links SET status = 'revoked', decided_at = ? WHERE id = ? AND patient_id = ? AND clinic_id = ? AND status = 'accepted'")
            .bind::<Text, _>(now).bind::<Text, _>(&id).bind::<Text, _>(&patient_id).bind::<Text, _>(clinic).execute(conn)?;
        if changed == 0 {
            return Err(unavailable());
        }
        link_audit(conn, actor, "revoke_patient_portal_link", &id, Some(clinic), now)?;
        Ok(Json(json!({"ok": true})))
    }).await
}

async fn patient_links(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<Link>>, AuthError> {
    transaction(&state, &headers, |conn, _, actor, headers, now| {
        require_patient(actor, headers)?;
        Ok(Json(diesel::sql_query("SELECT l.id, c.name AS clinic_name, l.status, l.created_at, l.expires_at FROM patient_portal_links l JOIN clinics c ON c.id = l.clinic_id JOIN patients p ON p.id = l.patient_id AND p.clinic_id = l.clinic_id WHERE l.profile_id = ? AND (l.status = 'revoked' OR (p.deleted_at IS NULL AND (l.status = 'accepted' OR (l.status = 'pending' AND l.expires_at > ?)))) ORDER BY l.created_at DESC, l.id DESC")
            .bind::<Text, _>(&actor.id).bind::<Text, _>(now).load(conn)?))
    }).await
}

#[derive(QueryableByName)]
struct DecisionState {
    #[diesel(sql_type = Text)]
    clinic_id: String,
    #[diesel(sql_type = Text)]
    status: String,
    #[diesel(sql_type = Text)]
    expires_at: String,
}

async fn patient_decision(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, action)): Path<(String, String)>,
    Json(_): Json<Value>,
) -> Result<Json<Value>, AuthError> {
    transaction(&state, &headers, move |conn, _, actor, headers, now| {
        require_patient(actor, headers)?;
        let link = diesel::sql_query("SELECT l.clinic_id, l.status, l.expires_at FROM patient_portal_links l JOIN patients p ON p.id = l.patient_id AND p.clinic_id = l.clinic_id WHERE l.id = ? AND l.profile_id = ? AND p.deleted_at IS NULL")
            .bind::<Text, _>(&id).bind::<Text, _>(&actor.id).get_result::<DecisionState>(conn).optional()?.ok_or_else(unavailable)?;
        let clinic = Some(link.clinic_id.as_str());
        let (status, event, clinic) = match (action.as_str(), link.status.as_str()) {
            ("accept", "accepted") => return Ok(Json(json!({"ok": true}))),
            ("accept", "pending") if link.expires_at.as_str() > now => ("accepted", "accept_patient_portal_link", clinic),
            ("reject", "pending") if link.expires_at.as_str() > now => ("rejected", "reject_patient_portal_link", None),
            ("revoke", "accepted") => ("revoked", "revoke_patient_portal_link", clinic),
            _ => return Err(unavailable()),
        };
        diesel::sql_query("UPDATE patient_portal_links SET status = ?, decided_at = ? WHERE id = ?")
            .bind::<Text, _>(status).bind::<Text, _>(now).bind::<Text, _>(&id).execute(conn)?;
        link_audit(conn, actor, event, &id, clinic, now)?;
        Ok(Json(json!({"ok": true})))
    }).await
}

#[derive(QueryableByName, Serialize)]
#[serde(rename_all = "camelCase")]
struct PrescriptionSummary {
    #[diesel(sql_type = Text)]
    id: String,
    #[diesel(sql_type = Text)]
    #[serde(skip)]
    clinic_id: String,
    #[diesel(sql_type = Text)]
    clinic_name: String,
    #[diesel(sql_type = Text)]
    status: String,
    #[diesel(sql_type = Nullable<Integer>)]
    rx_number: Option<i32>,
    #[diesel(sql_type = Nullable<Text>)]
    issued_at: Option<String>,
}

macro_rules! authorized_prescriptions {
    ($suffix:literal) => {
        diesel::sql_query(concat!(
            "SELECT r.id, r.clinic_id, c.name AS clinic_name, r.status, r.rx_number, r.signed_at AS issued_at ",
            "FROM patient_portal_links l JOIN patients p ON p.id = l.patient_id AND p.clinic_id = l.clinic_id ",
            "JOIN prescriptions r ON r.patient_id = p.id AND r.clinic_id = p.clinic_id JOIN clinics c ON c.id = r.clinic_id ",
            "WHERE l.profile_id = ? AND l.status = 'accepted' AND p.deleted_at IS NULL AND r.status IN ('signed', 'voided', 'superseded') ",
            $suffix
        ))
    };
}

#[derive(Deserialize)]
struct Page {
    limit: Option<i64>,
    offset: Option<i64>,
}

async fn list_prescriptions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Vec<PrescriptionSummary>>, AuthError> {
    transaction(&state, &headers, move |conn, _, actor, headers, now| {
        require_patient(actor, headers)?;
        let rows =
            authorized_prescriptions!("ORDER BY r.signed_at DESC, r.id DESC LIMIT ? OFFSET ?")
                .bind::<Text, _>(&actor.id)
                .bind::<BigInt, _>(page.limit.unwrap_or(25).clamp(1, 100))
                .bind::<BigInt, _>(page.offset.unwrap_or(0).max(0))
                .load(conn)?;
        service::record_audit(
            conn,
            Some(&actor.id),
            "read_patient_portal_list",
            "patient_portal",
            &actor.id,
            None,
            now,
        )?;
        Ok(Json(rows))
    })
    .await
}

fn authorized_prescription(
    conn: &mut SqliteConnection,
    actor: &Profile,
    headers: &HeaderMap,
    id: &str,
) -> Result<PrescriptionSummary, AuthError> {
    require_patient(actor, headers)?;
    authorized_prescriptions!("AND r.id = ?")
        .bind::<Text, _>(&actor.id)
        .bind::<Text, _>(id)
        .get_result(conn)
        .optional()?
        .ok_or_else(unavailable)
}

fn audit_read(
    conn: &mut SqliteConnection,
    actor: &Profile,
    action: &str,
    row: &PrescriptionSummary,
    now: &str,
) -> Result<(), AuthError> {
    service::record_audit(
        conn,
        Some(&actor.id),
        action,
        "prescription",
        &row.id,
        Some(json!({"clinic_id": row.clinic_id})),
        now,
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PrescriptionDetail {
    #[serde(flatten)]
    summary: PrescriptionSummary,
    diagnosis: Option<String>,
    instructions: Option<String>,
    warning_signs: Option<String>,
    medications: Vec<crate::forms::MedicationBlock>,
}

async fn prescription_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<PrescriptionDetail>, AuthError> {
    transaction(&state, &headers, move |conn, _, actor, headers, now| {
        let summary = authorized_prescription(conn, actor, headers, &id)?;
        let prescription =
            db::find_prescription_by_id(conn, &summary.clinic_id, &id)?.ok_or_else(unavailable)?;
        let medications = db::list_prescription_items(conn, &id)?
            .into_iter()
            .map(|item| crate::forms::MedicationBlock {
                name: item.med_name,
                dose: item.dose.unwrap_or_default(),
                route: item.route.unwrap_or_default(),
                frequency: item.frequency.unwrap_or_default(),
                duration: item.duration.unwrap_or_default(),
                quantity: item.quantity.unwrap_or_default(),
                quantity_number: item.quantity_number,
                notes: item.notes.unwrap_or_default(),
            })
            .collect();
        audit_read(
            conn,
            actor,
            "read_patient_portal_prescription",
            &summary,
            now,
        )?;
        Ok(Json(PrescriptionDetail {
            summary,
            diagnosis: prescription.diagnosis,
            instructions: prescription.instructions,
            warning_signs: prescription.warning_signs,
            medications,
        }))
    })
    .await
}

async fn prescription_pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, AuthError> {
    let document = transaction(&state, &headers, {
        let id = id.clone();
        move |conn, _, actor, headers, _| {
            let summary = authorized_prescription(conn, actor, headers, &id)?;
            let prescription = db::find_prescription_by_id(conn, &summary.clinic_id, &id)?
                .ok_or_else(unavailable)?;
            service::issued_prescription_document(conn, &prescription)
        }
    })
    .await?;
    let pdf = crate::pdf_server::render_prescription_pdf(&state, document).await;
    let rendered = pdf.is_ok();
    transaction(&state, &headers, move |conn, _, actor, headers, now| {
        let summary = authorized_prescription(conn, actor, headers, &id)?;
        if rendered {
            audit_read(conn, actor, "read_patient_portal_pdf", &summary, now)?;
        }
        Ok(())
    })
    .await?;
    pdf
}
