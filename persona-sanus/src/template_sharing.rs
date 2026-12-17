use diesel::{
    prelude::*,
    sql_query,
    sql_types::{Integer, Text},
};
use serde_json::json;
use uuid::Uuid;

use crate::{
    auth_server::{self, AuthError},
    db::{self, DbPool},
    service::{self, ActorContext, Role},
};

#[derive(Debug, QueryableByName)]
pub(crate) struct TemplateShare {
    #[diesel(sql_type = Text)]
    pub id: String,
    #[diesel(sql_type = Text)]
    pub author_id: String,
    #[diesel(sql_type = Text)]
    pub template_id: String,
    #[diesel(sql_type = Text)]
    pub version_id: String,
    #[diesel(sql_type = Text)]
    pub template_name: String,
    #[diesel(sql_type = Integer)]
    pub version_no: i32,
    #[diesel(sql_type = Text)]
    pub status: String,
}

const SELECT: &str = "SELECT s.id, s.author_id, s.version_id, s.status,
    t.id AS template_id, t.name AS template_name, v.version_no
    FROM template_shares s JOIN template_versions v ON v.id = s.version_id
    JOIN templates t ON t.id = v.template_id AND t.clinic_id = s.clinic_id";

fn not_found() -> AuthError {
    AuthError::NotFound("Solicitud de aprobación no encontrada.".to_owned())
}

fn find(conn: &mut SqliteConnection, clinic: &str, id: &str) -> Result<TemplateShare, AuthError> {
    sql_query(format!("{SELECT} WHERE s.clinic_id = ? AND s.id = ?"))
        .bind::<Text, _>(clinic)
        .bind::<Text, _>(id)
        .get_result(conn)
        .optional()?
        .ok_or_else(not_found)
}

fn authorizes_owner(member: &db::ClinicMember, share: &TemplateShare) -> bool {
    member.role == "doctor" && member.profile_id == share.author_id
}

pub(crate) async fn list_template_shares(
    pool: &DbPool,
    actor: &ActorContext,
) -> Result<Vec<TemplateShare>, AuthError> {
    let clinic_id = actor.clinic_id()?.to_owned();
    let profile = actor.profile.id.clone();
    auth_server::with_conn(pool, move |conn| {
        let member = db::find_membership(conn, &clinic_id, &profile)?.ok_or_else(not_found)?;
        if !(member.can_administer() || member.role == "doctor") {
            return Err(not_found());
        }
        Ok(sql_query(format!(
            "{SELECT} WHERE s.clinic_id = ? AND (? = 1 OR s.author_id = ?)
            ORDER BY s.created_at DESC, s.id DESC"
        ))
        .bind::<Text, _>(&clinic_id)
        .bind::<Integer, _>(i32::from(member.can_administer()))
        .bind::<Text, _>(&profile)
        .load(conn)?)
    })
    .await
}

pub(crate) async fn submit_template_share(
    pool: &DbPool,
    actor: &ActorContext,
    version_id: String,
) -> Result<TemplateShare, AuthError> {
    if actor.role() != Some(Role::Doctor) {
        return Err(not_found());
    }
    let clinic_id = actor.clinic_id()?.to_owned();
    let profile = actor.profile.id.clone();
    auth_server::with_conn(pool, move |conn| {
        db::immediate_transaction(conn, |conn| {
            db::find_membership(conn, &clinic_id, &profile)?.filter(|member| member.role == "doctor").ok_or_else(not_found)?;
            let doctor = db::find_doctor_by_profile_id(conn, &profile)?.ok_or_else(not_found)?;
            let version = db::find_template_version_by_id(conn, &version_id)?.ok_or_else(not_found)?;
            let template = db::find_template_by_id(conn, &version.template_id)?
                .filter(|row| row.clinic_id.as_deref() == Some(&clinic_id) && row.owner_type == "doctor" && row.owner_id == doctor.id)
                .ok_or_else(not_found)?;
            if version.status != "published" || template.status == "archived" {
                return Err(AuthError::Conflict("Solo puedes enviar una versión publicada de una plantilla activa.".to_owned()));
            }
            let id = Uuid::now_v7().to_string();
            let at = auth_server::now();
            let inserted = sql_query("INSERT INTO template_shares (id, clinic_id, version_id, author_id, status, created_at, updated_at)
                VALUES (?, ?, ?, ?, 'pending', ?, ?) ON CONFLICT(clinic_id, version_id) DO NOTHING")
                .bind::<Text, _>(&id).bind::<Text, _>(&clinic_id).bind::<Text, _>(&version_id)
                .bind::<Text, _>(&profile).bind::<Text, _>(&at).bind::<Text, _>(&at).execute(conn)?;
            if inserted == 0 {
                return Err(AuthError::Conflict("Esta versión ya fue enviada a la clínica.".to_owned()));
            }
            service::record_audit(conn, Some(&profile), "submit_template_share", "template_share", &id,
                Some(json!({"clinic_id": clinic_id, "version_id": version_id})), &at)?;
            find(conn, &clinic_id, &id)
        })
    }).await
}

pub(crate) async fn transition_template_share(
    pool: &DbPool,
    actor: &ActorContext,
    id: String,
    action: String,
) -> Result<TemplateShare, AuthError> {
    let clinic_id = actor.clinic_id()?.to_owned();
    let profile = actor.profile.id.clone();
    let (next, from, event) = match action.as_str() {
        "approve" => ("approved", &["pending"][..], "approve_template_share"),
        "reject" => ("rejected", &["pending"][..], "reject_template_share"),
        "withdraw" => (
            "withdrawn",
            &["pending", "approved"][..],
            "withdraw_template_share",
        ),
        "revoke" => ("revoked", &["approved"][..], "revoke_template_share"),
        _ => {
            return Err(AuthError::BadRequest(
                "Acción de aprobación no válida.".to_owned(),
            ))
        }
    };
    auth_server::with_conn(pool, move |conn| {
        db::immediate_transaction(conn, |conn| {
            let member = db::find_membership(conn, &clinic_id, &profile)?.ok_or_else(not_found)?;
            let mut share = find(conn, &clinic_id, &id)?;
            if !(if next == "withdrawn" {
                authorizes_owner(&member, &share)
            } else {
                member.can_administer()
            }) {
                return Err(not_found());
            }
            if share.status == next {
                return Ok(share);
            }
            if !from.contains(&share.status.as_str())
                || (next == "approved"
                    && db::find_template_by_id(conn, &share.template_id)?
                        .is_none_or(|template| template.status == "archived"))
            {
                return Err(AuthError::Conflict(
                    "La solicitud ya cambió de estado.".to_owned(),
                ));
            }
            let at = auth_server::now();
            sql_query("UPDATE template_shares SET status = ?, updated_at = ? WHERE id = ?")
                .bind::<Text, _>(next)
                .bind::<Text, _>(&at)
                .bind::<Text, _>(&id)
                .execute(conn)?;
            service::record_audit(
                conn,
                Some(&profile),
                event,
                "template_share",
                &id,
                Some(json!({"clinic_id": clinic_id, "version_id": share.version_id})),
                &at,
            )?;
            share.status = next.to_owned();
            Ok(share)
        })
    })
    .await
}

#[derive(QueryableByName)]
struct ApprovedVersion {
    #[diesel(sql_type = Text)]
    template_id: String,
    #[diesel(sql_type = Text)]
    id: String,
}

pub(crate) fn approved_versions(
    conn: &mut SqliteConnection,
    clinic: &str,
    template: Option<&str>,
) -> QueryResult<Vec<(String, String)>> {
    Ok(sql_query("SELECT t.id AS template_id, v.id FROM template_shares s
        JOIN template_versions v ON v.id = s.version_id AND v.status = 'published'
        JOIN templates t ON t.id = v.template_id AND t.clinic_id = s.clinic_id AND t.owner_type = 'doctor'
        WHERE s.clinic_id = ? AND s.status = 'approved' AND t.status <> 'archived'
            AND (? IS NULL OR t.id = ?)
        ORDER BY t.id, v.version_no DESC")
        .bind::<Text, _>(clinic)
        .bind::<diesel::sql_types::Nullable<Text>, _>(template)
        .bind::<diesel::sql_types::Nullable<Text>, _>(template)
        .load::<ApprovedVersion>(conn)?
        .into_iter().map(|row| (row.template_id, row.id)).collect())
}

pub(crate) fn is_approved(
    conn: &mut SqliteConnection,
    clinic: &str,
    version: &str,
) -> QueryResult<bool> {
    Ok(sql_query("SELECT v.template_id, v.id FROM template_shares s
        JOIN template_versions v ON v.id = s.version_id AND v.status = 'published'
        JOIN templates t ON t.id = v.template_id AND t.clinic_id = s.clinic_id AND t.owner_type = 'doctor'
        WHERE s.clinic_id = ? AND s.version_id = ? AND s.status = 'approved' AND t.status <> 'archived'")
        .bind::<Text, _>(clinic).bind::<Text, _>(version)
        .get_result::<ApprovedVersion>(conn).optional()?.is_some())
}
