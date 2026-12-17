use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use diesel::prelude::*;
use diesel::sql_types::Text;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth_server::{self, AppState, AuthError, SESSION_COOKIE};
use crate::db::{self, NewClinicMember, Profile, SessionRow};
use crate::service::{self, Role};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InviteDoctor {
    email: String,
}

#[derive(QueryableByName, Serialize)]
#[serde(rename_all = "camelCase")]
struct PendingInvitation {
    #[diesel(sql_type = Text)]
    id: String,
    #[diesel(sql_type = Text)]
    created_at: String,
    #[diesel(sql_type = Text)]
    expires_at: String,
}

#[derive(QueryableByName, Serialize)]
#[serde(rename_all = "camelCase")]
struct DoctorInvitation {
    #[diesel(embed)]
    #[serde(flatten)]
    pending: PendingInvitation,
    #[diesel(sql_type = Text)]
    clinic_name: String,
}

#[derive(QueryableByName)]
struct InvitationState {
    #[diesel(sql_type = Text)]
    clinic_id: String,
    #[diesel(sql_type = Text)]
    status: String,
    #[diesel(sql_type = Text)]
    expires_at: String,
}

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/settings/users/invitations",
            get(outgoing).post(create),
        )
        .route("/api/settings/users/invitations/{id}/cancel", post(cancel))
        .route("/api/doctor-invitations", get(incoming))
        .route("/api/doctor-invitations/{id}/accept", post(accept))
        .route("/api/doctor-invitations/{id}/decline", post(decline))
}

async fn with_session<T, F>(
    state: AppState,
    headers: HeaderMap,
    operation: F,
) -> Result<T, AuthError>
where
    T: Send + 'static,
    F: Fn(
            &mut SqliteConnection,
            &SessionRow,
            &Profile,
            &HeaderMap,
            &str,
        ) -> Result<T, AuthError>
        + Send
        + 'static,
{
    let unauthorized = || AuthError::Unauthorized("Se requiere iniciar sesión.".to_owned());
    let token = auth_server::cookie_value(&headers, SESSION_COOKIE).ok_or_else(unauthorized)?;
    let hash = auth_server::hash_token(&token);
    auth_server::with_conn(&state.pool, move |conn| {
        db::immediate_transaction(conn, |conn| {
            let now = auth_server::now();
            let (session, _, profile) =
                service::load_live_session(conn, &hash, &now)?.ok_or_else(unauthorized)?;
            if headers
                .get_all("x-profile-id")
                .iter()
                .any(|id| id != profile.id.as_str())
            {
                return Err(AuthError::Forbidden("El perfil activo cambió.".to_owned()));
            }
            operation(conn, &session, &profile, &headers, &now)
        })
    })
    .await
}

fn admin_clinic<'a>(
    conn: &mut SqliteConnection,
    session: &'a SessionRow,
    profile: &Profile,
    headers: &HeaderMap,
) -> Result<&'a str, AuthError> {
    let denied = || AuthError::Forbidden("Se requiere el rol de administrador.".to_owned());
    let id = session.active_clinic_id.as_deref().ok_or_else(denied)?;
    if headers
        .get_all("x-practice-id")
        .iter()
        .any(|expected| expected != id)
        || !db::find_membership(conn, id, &profile.id)?
            .is_some_and(|member| member.can_administer())
    {
        return Err(denied());
    }
    Ok(id)
}

fn is_doctor(conn: &mut SqliteConnection, profile: &Profile) -> Result<bool, AuthError> {
    Ok(profile.status == "active"
        && profile.account_kind.as_deref() != Some("patient")
        && db::find_doctor_by_profile_id(conn, &profile.id)?.is_some())
}

fn unavailable() -> AuthError {
    AuthError::NotFound("La invitación ya no está disponible.".to_owned())
}

fn audit(
    conn: &mut SqliteConnection,
    actor: &Profile,
    action: &str,
    id: &str,
    clinic: &str,
    now: &str,
) -> Result<(), AuthError> {
    service::record_audit(
        conn,
        Some(&actor.id),
        action,
        "doctor_invitation",
        id,
        Some(json!({"clinic_id": clinic})),
        now,
    )
}

async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<InviteDoctor>,
) -> Result<Json<Value>, AuthError> {
    with_session(state, headers, move |conn, session, actor, headers, now| {
        let clinic = admin_clinic(conn, session, actor, headers)?;
        let email = input.email.trim().to_lowercase();
        if let Some(user) = db::find_user_by_email(conn, &email)?.filter(auth_server::login_allowed) {
            if let Some(profile) = db::find_profile_by_auth_user_id(conn, &user.id)? {
                if is_doctor(conn, &profile)? && db::membership_for_admin(conn, clinic, &profile.id)?.is_none() {
                    diesel::sql_query("UPDATE doctor_invitations SET status = 'expired' WHERE clinic_id = ? AND profile_id = ? AND status = 'pending' AND expires_at <= ?")
                        .bind::<Text, _>(clinic).bind::<Text, _>(&profile.id).bind::<Text, _>(now).execute(conn)?;
                    let id = Uuid::now_v7().to_string();
                    let inserted = diesel::sql_query("INSERT INTO doctor_invitations (id, clinic_id, profile_id, status, created_at, expires_at) VALUES (?, ?, ?, 'pending', ?, strftime('%Y-%m-%dT%H:%M:%SZ', ?, '+7 days')) ON CONFLICT(clinic_id, profile_id) WHERE status = 'pending' DO NOTHING")
                        .bind::<Text, _>(&id).bind::<Text, _>(clinic).bind::<Text, _>(&profile.id).bind::<Text, _>(now).bind::<Text, _>(now).execute(conn)?;
                    if inserted == 1 {
                        audit(conn, actor, "create_doctor_invitation", &id, clinic, now)?;
                    }
                }
            }
        }
        Ok(Json(json!({"ok": true})))
    }).await
}

async fn outgoing(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<PendingInvitation>>, AuthError> {
    with_session(state, headers, |conn, session, actor, headers, now| {
        let clinic = admin_clinic(conn, session, actor, headers)?;
        let rows = diesel::sql_query("SELECT id, created_at, expires_at FROM doctor_invitations WHERE clinic_id = ? AND status = 'pending' AND expires_at > ? ORDER BY created_at DESC, id DESC")
            .bind::<Text, _>(clinic).bind::<Text, _>(now).load(conn)?;
        Ok(Json(rows))
    }).await
}

async fn cancel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, AuthError> {
    with_session(state, headers, move |conn, session, actor, headers, now| {
        let clinic = admin_clinic(conn, session, actor, headers)?;
        let changed = diesel::sql_query("UPDATE doctor_invitations SET status = 'cancelled' WHERE id = ? AND clinic_id = ? AND status = 'pending' AND expires_at > ?")
            .bind::<Text, _>(&id).bind::<Text, _>(clinic).bind::<Text, _>(now).execute(conn)?;
        if changed == 0 {
            return Err(unavailable());
        }
        audit(conn, actor, "cancel_doctor_invitation", &id, clinic, now)?;
        Ok(Json(json!({"ok": true})))
    }).await
}

async fn incoming(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<DoctorInvitation>>, AuthError> {
    with_session(state, headers, |conn, _, actor, _, now| {
        if !is_doctor(conn, actor)? {
            return Ok(Json(Vec::new()));
        }
        let rows = diesel::sql_query("SELECT i.id, i.created_at, i.expires_at, c.name AS clinic_name FROM doctor_invitations i JOIN clinics c ON c.id = i.clinic_id WHERE i.profile_id = ? AND i.status = 'pending' AND i.expires_at > ? AND NOT EXISTS (SELECT 1 FROM clinic_members m WHERE m.clinic_id = i.clinic_id AND m.profile_id = i.profile_id) ORDER BY i.created_at DESC, i.id DESC")
            .bind::<Text, _>(&actor.id).bind::<Text, _>(now).load(conn)?;
        Ok(Json(rows))
    }).await
}

async fn accept(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, AuthError> {
    respond(state, headers, id, true).await
}

async fn decline(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, AuthError> {
    respond(state, headers, id, false).await
}

async fn respond(
    state: AppState,
    headers: HeaderMap,
    id: String,
    accept: bool,
) -> Result<Json<Value>, AuthError> {
    with_session(state, headers, move |conn, session, actor, _, now| {
        if !is_doctor(conn, actor)? {
            return Err(unavailable());
        }
        let invitation = diesel::sql_query("SELECT i.clinic_id, i.status, i.expires_at FROM doctor_invitations i JOIN clinics c ON c.id = i.clinic_id WHERE i.id = ? AND i.profile_id = ?")
            .bind::<Text, _>(&id).bind::<Text, _>(&actor.id).get_result::<InvitationState>(conn).optional()?.ok_or_else(unavailable)?;
        let clinic = invitation.clinic_id.as_str();
        let membership = db::membership_for_admin(conn, clinic, &actor.id)?;
        if accept && invitation.status == "accepted" && membership.as_ref().is_some_and(|m| m.status == "active" && m.role == Role::Doctor.as_str()) {
            return Ok(Json(json!({"ok": true})));
        }
        if invitation.status != "pending" || invitation.expires_at.as_str() <= now || membership.is_some() {
            return Err(unavailable());
        }
        let (status, action) = if accept {
            db::insert_clinic_member(conn, &NewClinicMember {
                clinic_id: clinic,
                profile_id: &actor.id,
                role: Role::Doctor.as_str(),
                created_at: now,
                updated_at: now,
                created_by: Some(&actor.id),
            }, false)?;
            if session.active_clinic_id.is_none() {
                db::set_session_practice(conn, &session.id, Some(clinic))?;
            }
            ("accepted", "accept_doctor_invitation")
        } else {
            ("declined", "decline_doctor_invitation")
        };
        diesel::sql_query("UPDATE doctor_invitations SET status = ? WHERE id = ?")
            .bind::<Text, _>(status).bind::<Text, _>(&id).execute(conn)?;
        audit(conn, actor, action, &id, clinic, now)?;
        Ok(Json(json!({"ok": true})))
    }).await
}
