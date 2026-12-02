#![allow(unreachable_code)]
mod api;

#[cfg(feature = "server")]
mod api_server;
mod auth;
#[cfg(feature = "desktop")]
mod desktop_local;
#[cfg(all(test, feature = "desktop"))]
mod prescription_cache_authorization_tests;
#[cfg(all(test, feature = "server"))]
mod mfa_enforcement_tests;
#[cfg(all(test, feature = "server"))]
mod prescription_authorization_tests;
mod device;

#[cfg(feature = "server")]
mod assets;
#[cfg(feature = "server")]
mod auth_server;
#[cfg(feature = "server")]
mod client_ip;
#[cfg(feature = "server")]
mod db;
#[cfg(all(feature = "server", not(target_arch = "wasm32"), debug_assertions))]
mod dev_db;
mod footer;
mod forms;
mod http;
#[cfg(feature = "server")]
mod jobs;
mod navbar;
#[cfg(any(feature = "server", feature = "desktop"))]
mod pdf;
#[cfg(feature = "server")]
mod pdf_server;
#[cfg(feature = "server")]
mod schema;
#[cfg(feature = "server")]
mod server;
#[cfg(feature = "server")]
mod service;
#[cfg(feature = "server")]
mod sync_server;
mod ui;
#[cfg(any(feature = "server", feature = "desktop"))]
#[allow(dead_code)]
mod update;
#[cfg(feature = "server")]
mod verify_server;
use crate::footer::{Footer, FooterSurface};
use crate::navbar::Navbar;
use crate::ui::{
    device_name_label, format_date, format_timestamp, last_seen_label, optional_date,
    platform_label, prescription_status_label, role_label, sex_label, template_owner_label,
    template_status_label, version_status_label, A4Mock, A4MockKind, A4PreviewCard, AccentTone,
    AccountStatusBadge, ActionRow, Badge, BadgeTone, Button, ButtonLink, ButtonVariant, Card,
    ConfirmPanel, DataTable, DetailGrid, DetailItem, DeviceStatusBadge, EmptyState, ErrorText,
    FileField, FilterBar, FormColumns, FormGrid, Hero, HintText, Icon, IconName, ImageLibrary,
    LinkAction, ListRow, LlmExplainLink, LoadingState, LogoLockup, Notice, NoticeTone,
    NumberedStepCard, PageHeader, PageShell, PillBadge, PrescriptionStatusBadge, RxBlockIndicator,
    SearchField, SectionBand, SectionCard, SectionHeader, SelectField, SurfaceTone, SyncStatus,
    TemplateStatusBadge, TextAreaField, TextField, TrustSecurityRow, VerificationCodeForm,
    VerificationResultCard,
};
use api::Me;
use auth::SessionUser;
use dioxus::prelude::*;
use dioxus::router::Navigator;
use serde_json::Value;

#[derive(Debug, Clone, Routable, PartialEq)]
#[rustfmt::skip]
enum Route {
    #[route("/verify/:code")]
    Verify { code: String },
    #[route("/dev/ui")]
    DevUi {},
    #[layout(Navbar)]
    #[route("/")]
    Home {},
    #[route("/login")]
    AuthPage {},
    #[route("/dashboard")]
    Dashboard {},
    #[route("/patients")]
    Patients {},
    #[route("/patients/new")]
    PatientNew {},
    #[route("/patients/:id")]
    PatientDetail { id: String },
    #[route("/patients/:id/edit")]
    PatientEdit { id: String },
    #[route("/settings")]
    Settings {},
    #[route("/settings/users")]
    SettingsUsers {},
    #[route("/settings/profile")]
    SettingsProfile {},
    #[route("/settings/clinic")]
    SettingsClinic {},
    #[route("/audit")]
    Audit {},
    #[route("/templates")]
    Templates {},
    #[route("/templates/new")]
    TemplateNew {},
    #[route("/templates/:id/edit")]
    TemplateEdit { id: String },
    #[route("/templates/:id/preview")]
    TemplatePreview { id: String },
    #[route("/prescriptions?:status")]
    Prescriptions { status: Option<String> },
    #[route("/prescriptions/new?:patient_id&:template_id")]
    PrescriptionNew {
        patient_id: Option<String>,
        template_id: Option<String>,
    },
    #[route("/prescriptions/:id")]
    PrescriptionDetail { id: String },
    #[route("/prescriptions/:id/preview")]
    PrescriptionPreview { id: String },
}

const FAVICON: Asset = asset!("/assets/intermed-favicon.ico");
const FAVICON_SVG: Asset = asset!("/assets/intermed-favicon.svg");
#[cfg(not(feature = "desktop"))]
const MAIN_CSS: Asset = asset!("/assets/main.css");
#[cfg(feature = "desktop")]
const MAIN_CSS: &str = include_str!("../assets/main.css");

#[cfg(not(feature = "server"))]
fn main() {
    #[cfg(feature = "desktop")]
    std::thread::spawn(update::run_check);
    dioxus::launch(App);
}

#[cfg(feature = "server")]
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--recover-mfa") {
        match auth_server::run_operator_recovery(args).await {
            Ok(output) => {
                println!("{output}");
                return Ok(());
            }
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(2);
            }
        }
    }
    let addr = dioxus::cli_config::fullstack_address_or_localhost();
    let router = server::router().await?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await?;
    Ok(())
}

#[cfg(feature = "desktop")]
fn local_pending_count() -> i64 {
    desktop_local::open_local_db()
        .and_then(|mut conn| desktop_local::pending_count(&mut conn))
        .unwrap_or(0)
}
#[cfg(feature = "desktop")]
fn local_failed_count() -> i64 {
    desktop_local::open_local_db()
        .and_then(|mut conn| desktop_local::failed_count(&mut conn))
        .unwrap_or(0)
}
#[cfg(feature = "desktop")]
fn persist_local_session(token: Option<String>, user: &SessionUser, profile: Option<&Me>) {
    let Some(token) = token else {
        return;
    };
    http::set_session_token(Some(token.clone()));
    let user_value = serde_json::json!({
        "id": user.id,
        "email": user.email,
        "name": user.name,
    });
    let profile_value = profile.and_then(|profile| serde_json::to_value(profile).ok());
    let expires_at = (chrono::Utc::now() + chrono::Duration::days(30))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let _ =
        desktop_local::save_local_session(&token, &user_value, profile_value.as_ref(), &expires_at);
}
#[cfg(feature = "desktop")]
fn restore_local_session() -> Option<(SessionUser, Option<Me>)> {
    let stored = desktop_local::load_local_session()?;
    let user = auth::parse_session_user(&stored.user)?;
    let profile: Option<Me> = stored
        .profile
        .as_ref()
        .and_then(|value| serde_json::from_value(value.clone()).ok());
    http::set_session_token(Some(stored.token));
    Some((user, profile))
}
#[cfg(feature = "desktop")]
fn refresh_local_profile(user: &SessionUser, profile: Option<&Me>) {
    let user_value = serde_json::json!({
        "id": user.id,
        "email": user.email,
        "name": user.name,
    });
    let profile_value = profile.and_then(|profile| serde_json::to_value(profile).ok());
    let _ = desktop_local::refresh_local_session(&user_value, profile_value.as_ref());
}
#[cfg(feature = "desktop")]
async fn open_cache_for_network_error(error: &http::RequestError) -> Result<diesel::sqlite::SqliteConnection, String> {
    if matches!(error, http::RequestError::Network(_)) {
        desktop_local::open_local_db()
    } else {
        Err(error.to_string())
    }
}

#[cfg(feature = "desktop")]
fn clear_persisted_session() {
    http::set_session_token(None);
    desktop_local::clear_local_session();
}
#[cfg(not(feature = "desktop"))]
fn clear_persisted_session() {}
#[cfg(not(feature = "desktop"))]
fn restore_local_session() -> Option<(SessionUser, Option<Me>)> {
    None
}

#[cfg(not(feature = "desktop"))]
fn local_pending_count() -> i64 {
    0
}
#[cfg(not(feature = "desktop"))]
fn local_failed_count() -> i64 {
    0
}

#[cfg(feature = "desktop")]
fn ensure_sync_loop() {
    start_sync_loop();
}
#[cfg(not(feature = "desktop"))]
fn ensure_sync_loop() {}

async fn probe_sync_status() -> SyncStatus {
    let online = http::is_server_reachable().await;
    if online {
        ensure_sync_loop();
        #[cfg(feature = "desktop")]
        drain_outbox().await;
    }
    SyncStatus {
        online,
        pending: local_pending_count(),
        failed: local_failed_count(),
    }
}

#[cfg(feature = "desktop")]
fn populate_local_cache(profile: &Me) {
    let clinic_id = profile
        .clinic
        .as_ref()
        .map(|clinic| clinic.id.clone())
        .unwrap_or_default();
    let actor_id = profile.profile.id.clone();
    let expected_profile = serde_json::to_value(profile).ok();
    spawn(async move {
        drain_outbox().await;
        let mut conn = match desktop_local::open_local_db() {
            Ok(conn) => conn,
            Err(_) => return,
        };
        let session_token = desktop_local::get_meta(&mut conn, "session_token").ok().flatten();
        let session_profile = desktop_local::get_meta(&mut conn, "session_profile").ok().flatten();
        if session_token.is_none() || session_profile.as_deref().and_then(|s| serde_json::from_str::<Value>(s).ok()) != expected_profile {
            return;
        }
        let mut synced = false;
        let settings = api::fetch_clinic_settings().await.ok();
        if let Ok(me) = api::fetch_me().await {
            synced = true;
            if let Some(clinic) = me.clinic.as_ref() {
                let value = serde_json::json!({
                    "id": clinic.id,
                    "name": clinic.name,
                    "address": settings.as_ref().and_then(|row| row.address.clone()),
                    "phone": settings.as_ref().and_then(|row| row.phone.clone()),
                    "logo_asset_id": Value::Null,
                    "timezone": clinic.timezone,
                    "llm_url_template": clinic.llm_url_template,
                    "retention_days": clinic.retention_days.unwrap_or(30),
                    "rx_block_size": clinic.rx_block_size.unwrap_or(50),
                    "created_at": "1970-01-01T00:00:00Z",
                    "updated_at": "1970-01-01T00:00:00Z",
                });
                let _ = desktop_local::cache_clinic(&mut conn, &value);
            }
        }
        if let Ok(patients) = api::fetch_patients("").await {
            for patient in patients {
                let value = serde_json::json!({
                    "id": patient.id,
                    "clinic_id": clinic_id,
                    "full_name": patient.full_name,
                    "national_id": patient.national_id,
                    "birth_date": patient.birth_date,
                    "sex": patient.sex,
                    "phone": patient.phone,
                    "notes": patient.notes,
                    "medical_record_no": patient.medical_record_no,
                    "allergies": patient.allergies,
                    "client_id": Value::Null,
                    "deleted_at": Value::Null,
                    "created_at": patient.created_at,
                    "updated_at": patient.updated_at,
                    "created_by": actor_id,
                });
                let _ = desktop_local::cache_patient(&mut conn, &value);
            }
        }
        if let Ok(templates) = api::fetch_templates().await {
            for template in templates {
                let value = serde_json::json!({
                    "id": template.id,
                    "owner_type": template.owner_type,
                    "owner_id": template.owner_id,
                    "name": template.name,
                    "current_version_id": template.current_version_id,
                    "status": template.status,
                    "client_id": Value::Null,
                    "created_at": template.created_at,
                    "updated_at": template.updated_at,
                    "created_by": actor_id,
                });
                let _ = desktop_local::cache_template(&mut conn, &value);
                let mut versions = template.versions.clone();
                if let Some(current) = template.current_version.as_ref() {
                    if !versions.iter().any(|version| version.id == current.id) {
                        versions.push(current.clone());
                    }
                }
                for version in &versions {
                    let version_value = serde_json::json!({
                        "id": version.id,
                        "template_id": template.id,
                        "version_no": version.version_no,
                        "doc_json": version.doc_json,
                        "variables_spec": version.variables_spec,
                        "theme": version.theme,
                        "status": version.status,
                        "created_at": version.created_at,
                        "updated_at": version.created_at,
                        "created_by": actor_id,
                    });
                    let _ = desktop_local::cache_template_version(&mut conn, &version_value);
                    let asset_ids = desktop_local::doc_asset_ids(&version.doc_json);
                    let _ = desktop_local::upsert_pinned_assets(&mut conn, &version.id, &asset_ids);
                }
            }
        }
        if let Ok(prescriptions) = api::fetch_prescriptions("", "", "").await {
            if desktop_local::get_meta(&mut conn, "session_token").ok().flatten() != session_token
                || desktop_local::get_meta(&mut conn, "session_profile").ok().flatten() != session_profile {
                return;
            }
            for prescription in prescriptions {
                if desktop_local::get_meta(&mut conn, "session_token").ok().flatten() != session_token
                    || desktop_local::get_meta(&mut conn, "session_profile").ok().flatten() != session_profile {
                    return;
                }
                if let Ok(detail) = http::get_json_typed(&format!("/api/prescriptions/{}", prescription.id)).await {
                    if desktop_local::get_meta(&mut conn, "session_token").ok().flatten() != session_token
                        || desktop_local::get_meta(&mut conn, "session_profile").ok().flatten() != session_profile {
                        return;
                    }
                    let _ = desktop_local::observe_server_draft(&mut conn, &detail);
                }
            }
        }
        let mut asset_rows: Vec<api::AssetRow> = Vec::new();
        if let Ok(library) = api::fetch_assets().await {
            asset_rows.extend(library.assets);
        }
        if let Some(settings) = settings {
            if let Some(logo) = settings.logo {
                if !asset_rows.iter().any(|row| row.id == logo.id) {
                    asset_rows.push(logo);
                }
            }
        }
        let pinned: Vec<String> =
            desktop_local::cached_pinned_asset_ids(&mut conn).unwrap_or_default();
        for asset in &asset_rows {
            let meta = serde_json::json!({
                "id": asset.id,
                "clinic_id": clinic_id,
                "object_key": Value::Null,
                "owner_type": Value::Null,
                "owner_id": Value::Null,
                "kind": asset.kind,
                "original_name": asset.original_name,
                "content_type": asset.content_type,
                "size_bytes": asset.size_bytes,
                "sha256": asset.sha256,
                "width": asset.width,
                "height": asset.height,
                "status": asset.status,
                "deleted_at": Value::Null,
                "created_at": asset.created_at,
                "updated_at": asset.created_at,
                "created_by": actor_id,
            });
            let _ = desktop_local::cache_asset_meta(&mut conn, &meta);
            if pinned.contains(&asset.id) {
                if let Some(url) = asset.url.as_deref() {
                    if let Ok(bytes) = http::get_bytes(url).await {
                        let _ =
                            desktop_local::cache_image(&mut conn, &asset.id, &bytes, &asset.sha256);
                    }
                }
            }
        }
        if let Ok(cached) = desktop_local::cached_asset_ids(&mut conn) {
            for asset_id in cached {
                if !pinned.contains(&asset_id) {
                    let _ = desktop_local::evict_asset_cache(&mut conn, &asset_id);
                }
            }
        }
        let _ = desktop_local::set_meta(&mut conn, "image_quota", "1");
        if let Ok(status) = api::fetch_rx_block_status().await {
            if let Some(block_id) = status.block_id.as_deref() {
                let value = serde_json::json!({
                    "id": block_id,
                    "clinic_id": clinic_id,
                    "device_id": status.device_id,
                    "start_number": status.start_number,
                    "end_number": status.end_number,
                    "consumed": status.consumed,
                    "status": if status.exhausted { "exhausted" } else { "active" },
                    "created_by": actor_id,
                });
                let _ = desktop_local::cache_rx_block_status(&mut conn, &value);
            }
        }
        if synced {
            let _ = desktop_local::set_meta(
                &mut conn,
                "last_synced_at",
                &chrono::Utc::now().to_rfc3339(),
            );
            let _ = desktop_local::evict_expired(&mut conn);
        }
    });
}

#[cfg(feature = "desktop")]
fn payload_text(payload: &serde_json::Value, key: &str) -> String {
    payload
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

#[cfg(feature = "desktop")]
fn payload_number(payload: &serde_json::Value, key: &str) -> i64 {
    payload
        .get(key)
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_default()
}

#[cfg(feature = "desktop")]
async fn replay_outbox_row(operation: &str, payload: &serde_json::Value) -> Result<(), String> {
    match operation {
        "create_patient" => {
            let form = api::PatientForm {
                full_name: payload_text(payload, "fullName"),
                national_id: payload_text(payload, "nationalId"),
                birth_date: payload_text(payload, "birthDate"),
                sex: payload_text(payload, "sex"),
                phone: payload_text(payload, "phone"),
                notes: payload_text(payload, "notes"),
                medical_record_no: payload_text(payload, "medicalRecordNo"),
                allergies: payload_text(payload, "allergies"),
            };
            match api::create_patient_with_client_id(&form, &payload_text(payload, "clientId"))
                .await?
            {
                api::PatientCreateOutcome::Created(_) => Ok(()),
                api::PatientCreateOutcome::LikelyDuplicate(ids) => {
                    Err(format!("Posible duplicado: {}.", ids.join(", ")))
                }
            }
        }
        "update_patient" => {
            let form = api::PatientForm {
                full_name: payload_text(payload, "fullName"),
                national_id: payload_text(payload, "nationalId"),
                birth_date: payload_text(payload, "birthDate"),
                sex: payload_text(payload, "sex"),
                phone: payload_text(payload, "phone"),
                notes: payload_text(payload, "notes"),
                medical_record_no: payload_text(payload, "medicalRecordNo"),
                allergies: payload_text(payload, "allergies"),
            };
            api::update_patient(&payload_text(payload, "patientId"), &form).await?;
            Ok(())
        }
        "create_template" => {
            let client_id = payload_text(payload, "clientId");
            let created = api::create_template_with_client_id(
                &payload_text(payload, "name"),
                &payload_text(payload, "ownerType"),
                &client_id,
            )
            .await?;
            if let Ok(mut conn) = desktop_local::open_local_db() {
                if created.id != client_id {
                    let _ = desktop_local::reconcile_template_creation(&mut conn, &client_id, &created);
                }
            }
            Ok(())
        }
        "publish_template_version" => {
            api::publish_template(
                &payload_text(payload, "templateId"),
                &payload_text(payload, "versionId"),
            )
            .await?;
            Ok(())
        }
        _ => Err(format!("Operación desconocida: {operation}")),
    }
}

#[cfg(feature = "desktop")]
async fn replay_prescription_outbox(operation: &str, payload: &Value) -> Result<Value, http::RequestError> {
    let id = payload_text(payload, "prescriptionId");
    let path = format!("/api/prescriptions/{id}");
    if matches!(operation, "sign_prescription" | "supersede_prescription")
        && payload.get("issuedSnapshot").filter(|value| !value.is_null()).is_none()
    {
        return Err(http::RequestError::Response("La emisión pendiente no tiene una instantánea histórica fiable. Conserva el ejemplar impreso y resuelve esta operación sin reconstruirla con datos actuales.".to_owned()));
    }
    let fields = || serde_json::json!({
        "diagnosis": payload_text(payload, "diagnosis"),
        "validity": payload_text(payload, "validity"),
        "recetarioType": payload_text(payload, "recetarioType"),
        "validityDays": payload.get("validityDays"),
        "warningSigns": payload_text(payload, "warningSigns"),
        "instructions": payload_text(payload, "instructions"),
        "expectedRevision": payload.get("expectedRevision"),
        "operationId": payload.get("operationId"),
    });
    let value = match operation {
        "create_prescription" => {
            let mut body = fields();
            body["patientId"] = payload_text(payload, "patientId").into();
            body["prescriptionId"] = payload_text(payload, "prescriptionId").into();
            body["templateVersionId"] = payload_text(payload, "templateVersionId").into();
            body["clientId"] = payload_text(payload, "clientId").into();
            body["diagnosis"] = payload.get("diagnosis").cloned().unwrap_or(Value::Null);
            if let Some(seed) = payload.get("seedTemplateMedications") {
                body["seedTemplateMedications"] = seed.clone();
            }
            http::post_json_typed("/api/prescriptions", body).await?
        }
        "update_prescription" => http::put_json_typed(&path, fields()).await?,
        "upsert_prescription_item" => {
            let body = serde_json::json!({
                "itemId": payload_text(payload, "itemId"),
                "medName": payload_text(payload, "medName"),
                "dose": payload_text(payload, "dose"),
                "route": payload_text(payload, "route"),
                "frequency": payload_text(payload, "frequency"),
                "duration": payload_text(payload, "duration"),
                "quantity": payload_text(payload, "quantity"),
                "quantityNumber": payload.get("quantityNumber"),
                "notes": payload_text(payload, "notes"),
                "expectedRevision": payload.get("expectedRevision"),
                "operationId": payload.get("operationId"),
            });
            http::post_json_typed(&format!("{path}/items"), body).await?
        }
        "delete_prescription_item" => http::delete_json_body(
            &format!("{path}/items/{}", payload_text(payload, "itemId")),
            serde_json::json!({"expectedRevision":payload.get("expectedRevision"),"operationId":payload.get("operationId")})
        ).await?,
        "reorder_prescription_items" => http::post_json_typed(
            &format!("{path}/items/reorder"),
            serde_json::json!({"itemIds":payload.get("itemIds"),"expectedRevision":payload.get("expectedRevision"),"operationId":payload.get("operationId")})
        ).await?,
        "sign_prescription" => http::post_json_typed(&format!("{path}/sign"), serde_json::json!({
            "acknowledgeWarnings": true,
            "expectedRevision": payload.get("expectedRevision"),
            "rxNumber": payload_number(payload, "rxNumber"),
            "rxBlockId": payload_text(payload, "rxBlockId"),
            "issuedSnapshot": payload.get("issuedSnapshot"),
            "signedAt": payload.get("signedAt")
        })).await?,
        "void_prescription" => http::post_json_typed(&format!("{path}/void"), serde_json::json!({
            "voidReason": payload_text(payload, "voidReason")
        })).await?,
        "supersede_prescription" => http::post_json_typed(&format!("{path}/supersede"), serde_json::json!({
            "clientId": payload_text(payload, "clientId"),
            "newPrescriptionId": payload_text(payload, "newPrescriptionId"),
            "acknowledgeWarnings": true,
            "rxNumber": payload_number(payload, "rxNumber"),
            "rxBlockId": payload_text(payload, "rxBlockId"),
            "issuedSnapshot": payload.get("issuedSnapshot"),
            "signedAt": payload.get("signedAt")
        })).await?,
        _ => return Err(http::RequestError::Response(format!("Operación desconocida: {operation}"))),
    };
    if matches!(operation, "sign_prescription" | "supersede_prescription") {
        let mut conn = desktop_local::open_local_db().map_err(http::RequestError::Response)?;
        desktop_local::apply_issued_snapshot_reconciliation(&mut conn, payload, &value)
            .map_err(http::RequestError::Response)?;
    }
    serde_json::from_value::<api::Prescription>(value.clone())
        .map_err(|_| http::RequestError::Response("No se pudo leer la receta.".to_owned()))?;
    Ok(value)
}

#[cfg(feature = "desktop")]
fn finish_prescription_replay(
    conn: &mut diesel::sqlite::SqliteConnection,
    id: &str,
    attempts: i64,
    result: Result<(), http::RequestError>,
) -> bool {
    match result {
        Ok(()) => { let _ = desktop_local::mark_outbox_synced(conn, id); false }
        Err(http::RequestError::Network(error)) => {
            let _ = desktop_local::mark_outbox_retry(conn, id, attempts, &error);
            true
        }
        Err(http::RequestError::DraftConflict { .. }) => false,
        Err(http::RequestError::Response(error)) => {
            let _ = desktop_local::mark_outbox_failed(conn, id, &error);
            false
        }
    }
}

#[cfg(feature = "desktop")]
async fn drain_outbox() {
    static DRAIN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = DRAIN.lock().await;
    let mut conn = match desktop_local::open_local_db() {
        Ok(conn) => conn,
        Err(_) => return,
    };
    let _ = reconcile_recovery_numbers().await;
    let rows = desktop_local::pending_outbox_rows(&mut conn).unwrap_or_default();
    let mut blocked_prescriptions = std::collections::HashSet::new();
    for row in rows {
        let id = row
            .get("id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let operation = row
            .get("operation")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let attempts = row
            .get("attempts")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let payload: serde_json::Value = row
            .get("payloadJson")
            .and_then(serde_json::Value::as_str)
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or(serde_json::Value::Null);
        if operation.contains("prescription") {
            let profile = desktop_local::get_meta(&mut conn, "session_profile").ok().flatten()
                .and_then(|value| serde_json::from_str::<Value>(&value).ok());
            let actor = profile.as_ref().and_then(|value| value.pointer("/profile/id")).and_then(Value::as_str);
            if actor.is_none() || actor != payload.get("createdBy").and_then(Value::as_str) {
                let _ = desktop_local::mark_outbox_failed(&mut conn, &id, "La operación pertenece a otra identidad.");
                continue;
            }
        }
        if operation == "create_prescription" {
            if let Err(error) = desktop_local::authorize_create_replay(&mut conn, &payload) {
                let _ = desktop_local::mark_outbox_failed(&mut conn, &id, &error);
                continue;
            }
        }
        if operation.contains("prescription") {
            let prescription_id = payload_text(&payload, "prescriptionId");
            if blocked_prescriptions.contains(&prescription_id) { continue; }
            let current = match http::get_json_typed(&format!("/api/prescriptions/{prescription_id}")).await {
                Ok(current) => current,
                Err(http::RequestError::Network(_)) => return,
                Err(_) if operation == "create_prescription" => Value::Null,
                Err(error) => {
                    let _ = desktop_local::mark_outbox_failed(&mut conn, &id, error.message());
                    blocked_prescriptions.insert(prescription_id);
                    continue;
                }
            };
            let prepared = match desktop_local::prepare_draft_replay(&mut conn, &row, &current) {
                Ok(Some(prepared)) => prepared,
                _ => continue,
            };
            let payload = prepared.get("payloadJson").and_then(Value::as_str)
                .and_then(|text| serde_json::from_str::<Value>(text).ok()).unwrap_or(Value::Null);
            match replay_prescription_outbox(&operation, &payload).await {
                Ok(response) => {
                    if desktop_local::acknowledge_draft_replay(&mut conn, &prepared, &response).is_err() {
                        return;
                    }
                }
                Err(http::RequestError::DraftConflict { current, .. }) => {
                    let _ = desktop_local::record_draft_conflict(&mut conn, &prescription_id, &current);
                }
                Err(error) => {
                    blocked_prescriptions.insert(prescription_id);
                    if finish_prescription_replay(&mut conn, &id, attempts, Err(error)) {
                        return;
                    }
                }
            }
            continue;
        }
        match replay_outbox_row(&operation, &payload).await {
            Ok(()) => {
                let _ = desktop_local::mark_outbox_synced(&mut conn, &id);
            }
            Err(error)
                if error.starts_with("No se pudo contactar")
                    || error.starts_with("No se pudo leer la respuesta") =>
            {
                let _ = desktop_local::mark_outbox_retry(&mut conn, &id, attempts, &error);
                return;
            }
            Err(error) => {
                let _ = desktop_local::mark_outbox_failed(&mut conn, &id, &error);
            }
        }
    }
}

#[cfg(feature = "desktop")]
static SYNC_LOOP_STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "desktop")]
fn sync_cursor() -> i64 {
    desktop_local::open_local_db()
        .and_then(|mut conn| desktop_local::get_meta(&mut conn, "sync_cursor"))
        .ok()
        .flatten()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

#[cfg(feature = "desktop")]
async fn refresh_sync_cache(cursor: i64) {
    let mut conn = match desktop_local::open_local_db() {
        Ok(conn) => conn,
        Err(_) => return,
    };
    let _ = desktop_local::set_meta(&mut conn, "sync_cursor", &cursor.to_string());
    if let Ok(status) = api::fetch_rx_block_status().await {
        if let Some(block_id) = status.block_id.as_deref() {
            let clinic_id = desktop_local::rx_block_clinic_id(&mut conn, block_id)
                .ok()
                .flatten()
                .unwrap_or_default();
            let value = serde_json::json!({
                "id": block_id,
                "clinic_id": clinic_id,
                "device_id": status.device_id,
                "start_number": status.start_number,
                "end_number": status.end_number,
                "consumed": status.consumed,
                "status": if status.exhausted { "exhausted" } else { "active" },
                "created_by": "",
            });
            let _ = desktop_local::cache_rx_block_status(&mut conn, &value);
        }
    }
    let _ = desktop_local::set_meta(
        &mut conn,
        "last_synced_at",
        &chrono::Utc::now().to_rfc3339(),
    );
}

#[cfg(feature = "desktop")]
async fn poll_sync_state() {
    let cursor = sync_cursor();
    if let Ok(state) = api::fetch_sync_state(cursor).await {
        refresh_sync_cache(state.cursor).await;
    }
}

#[cfg(feature = "desktop")]
async fn run_sse_once() -> Result<(), String> {
    let cursor = sync_cursor();
    let mut response = http::sse_response(&format!("/api/sync/events?since={cursor}")).await?;
    let mut buffer = String::new();
    loop {
        let chunk = response
            .chunk()
            .await
            .map_err(|error| format!("No se pudo leer la respuesta del servidor: {error}"))?;
        let Some(chunk) = chunk else {
            return Ok(());
        };
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(position) = buffer.find('\n') {
            let line = buffer[..position].trim_end().to_owned();
            buffer.drain(..=position);
            if let Some(data) = line.strip_prefix("data: ") {
                if let Ok(event) = serde_json::from_str::<api::SyncEvent>(data) {
                    refresh_sync_cache(event.cursor).await;
                }
            }
        }
    }
}

#[cfg(feature = "desktop")]
fn start_sync_loop() {
    if SYNC_LOOP_STARTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    spawn(async move {
        loop {
            match run_sse_once().await {
                Ok(()) => {}
                Err(_) => {
                    poll_sync_state().await;
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                }
            }
        }
    });
}

#[cfg(not(feature = "desktop"))]
fn populate_local_cache(_profile: &Me) {}

#[cfg(feature = "desktop")]
fn sign_prescription_offline(
    prescription: &api::Prescription,
    profile: &Me,
) -> Result<api::Prescription, String> {
    let mut conn = desktop_local::open_local_db()?;
    let doctor_id = profile
        .doctor
        .as_ref()
        .map(|doctor| doctor.id.clone())
        .ok_or_else(|| "El perfil no tiene ficha de médico.".to_owned())?;
    let actor_id = profile.profile.id.clone();
    let device_id = crate::device::device_id();
    desktop_local::offline_sign(
        &mut conn,
        &prescription.id,
        &device_id,
        &doctor_id,
        &actor_id,
    )?;
    let mut found = desktop_local::get_prescription(&mut conn, &prescription.id)?
        .ok_or("Receta no encontrada en la caché local.")?;
    found["items"] = serde_json::json!(desktop_local::local_prescription_items(&mut conn, &prescription.id)?);
    serde_json::from_value(found).map_err(|_| "No se pudo leer la receta firmada.".to_owned())
}

#[cfg(feature = "desktop")]
fn update_prescription_offline(
    prescription: &api::Prescription,
    profile: &Me,
    diagnosis: &str,
    validity: &str,
    recetario_type: &str,
    validity_days: Option<i32>,
    warning_signs: &str,
    instructions: &str,
) -> Result<api::Prescription, String> {
    let mut conn = desktop_local::open_local_db()?;
    desktop_local::update_local_prescription(
        &mut conn,
        &prescription.id,
        diagnosis,
        validity,
        recetario_type,
        validity_days,
        warning_signs,
        instructions,
        &profile.profile.id,
    )?;
    let mut updated = prescription.clone();
    updated.diagnosis = {
        let trimmed = diagnosis.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    };
    updated.validity = {
        let trimmed = validity.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    };
    updated.recetario_type = {
        let trimmed = recetario_type.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    };
    updated.validity_days = validity_days;
    updated.warning_signs = {
        let trimmed = warning_signs.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    };
    updated.instructions = {
        let trimmed = instructions.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    };
    Ok(updated)
}

#[cfg(feature = "desktop")]
fn upsert_prescription_item_offline(
    prescription: &api::Prescription,
    profile: &Me,
    form: &api::PrescriptionItemForm,
) -> Result<(), String> {
    let mut conn = desktop_local::open_local_db()?;
    let quantity_number = form.quantity_number.trim().parse::<i32>().ok();
    desktop_local::upsert_local_prescription_item(
        &mut conn,
        &prescription.id,
        form.id.as_deref(),
        &form.med_name,
        &form.dose,
        &form.route,
        &form.frequency,
        &form.duration,
        &form.quantity,
        quantity_number,
        &form.notes,
        &profile.profile.id,
    )?;
    Ok(())
}

async fn sign_prescription_dispatch(
    id: &str,
    acknowledge_warnings: bool,
    fallback: Option<(api::Prescription, Me)>,
) -> Result<api::Prescription, String> {
    if http::is_server_reachable().await {
        let revision = fallback.as_ref().map(|(prescription, _)| prescription.revision)
            .ok_or_else(|| "Vuelve a abrir la receta antes de firmar.".to_owned())?;
        #[cfg(feature = "desktop")]
        {
            let mut conn = desktop_local::open_local_db()?;
            if desktop_local::draft_conflict_state(&mut conn, id)?.is_some_and(|state| {
                matches!(state.get("state").and_then(Value::as_str), Some("conflict" | "legacy_review" | "resolving" | "recovery"))
            }) {
                return Err("Resuelve el conflicto y revisa el borrador antes de firmar.".to_owned());
            }
            reconcile_recovery_numbers().await?;
        }
        return api::sign_prescription(id, acknowledge_warnings, revision).await;
    }
    #[cfg(feature = "desktop")]
    {
        let Some((prescription, profile)) = fallback else {
            return Err("Sin conexión.".to_owned());
        };
        return sign_prescription_offline(&prescription, &profile);
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = fallback;
        Err("Sin conexión.".to_owned())
    }
}
#[cfg(feature = "desktop")]
fn update_patient_offline(
    patient_id: &str,
    form: &api::PatientForm,
    profile: &Me,
) -> Result<api::Patient, String> {
    let mut conn = desktop_local::open_local_db()?;
    desktop_local::update_local_patient(
        &mut conn,
        patient_id,
        &serde_json::json!({
            "fullName": form.full_name,
            "nationalId": form.national_id,
            "birthDate": form.birth_date,
            "sex": form.sex,
            "phone": form.phone,
            "notes": form.notes,
            "medicalRecordNo": form.medical_record_no,
            "allergies": form.allergies,
        }),
        &profile.profile.id,
    )?;
    Ok(api::Patient {
        id: patient_id.to_owned(),
        full_name: form.full_name.clone(),
        national_id: (!form.national_id.is_empty()).then(|| form.national_id.clone()),
        birth_date: (!form.birth_date.is_empty()).then(|| form.birth_date.clone()),
        sex: (!form.sex.is_empty()).then(|| form.sex.clone()),
        phone: (!form.phone.is_empty()).then(|| form.phone.clone()),
        notes: (!form.notes.is_empty()).then(|| form.notes.clone()),
        medical_record_no: (!form.medical_record_no.is_empty())
            .then(|| form.medical_record_no.clone()),
        allergies: (!form.allergies.is_empty()).then(|| form.allergies.clone()),
        created_at: String::new(),
        updated_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    })
}

async fn update_patient_dispatch(
    patient_id: &str,
    form: &api::PatientForm,
    fallback: Option<Me>,
) -> Result<api::Patient, String> {
    if http::is_server_reachable().await {
        return api::update_patient(patient_id, form).await;
    }
    #[cfg(feature = "desktop")]
    {
        let Some(profile) = fallback else {
            return Err("Sin conexión.".to_owned());
        };
        return update_patient_offline(patient_id, form, &profile);
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = fallback;
        Err("Sin conexión.".to_owned())
    }
}

#[cfg(feature = "desktop")]
fn cache_template_value(template: &api::Template) -> Value {
    serde_json::json!({
        "id": template.id,
        "owner_type": template.owner_type,
        "owner_id": template.owner_id,
        "name": template.name,
        "current_version_id": template.current_version_id,
        "status": template.status,
        "client_id": Value::Null,
        "created_at": template.created_at,
        "updated_at": template.updated_at,
        "created_by": Value::Null,
    })
}

#[cfg(feature = "desktop")]
fn cache_version_value(template_id: &str, version: &api::TemplateVersion) -> Value {
    serde_json::json!({
        "id": version.id,
        "template_id": template_id,
        "version_no": version.version_no,
        "doc_json": version.doc_json,
        "variables_spec": version.variables_spec,
        "theme": version.theme,
        "status": version.status,
        "created_at": version.created_at,
        "updated_at": version.updated_at,
        "created_by": Value::Null,
    })
}

#[cfg(feature = "desktop")]
fn cache_template_for_offline(conn: &mut diesel::sqlite::SqliteConnection, template: &api::Template) {
    let _ = desktop_local::cache_template(conn, &cache_template_value(template));
    let mut versions = template.versions.clone();
    if let Some(current) = template.current_version.as_ref() {
        if !versions.iter().any(|version| version.id == current.id) {
            versions.push(current.clone());
        }
    }
    for version in &versions {
        let _ = desktop_local::cache_template_version(
            conn,
            &cache_version_value(&template.id, version),
        );
        let _ = desktop_local::upsert_pinned_assets(
            conn,
            &version.id,
            &desktop_local::doc_asset_ids(&version.doc_json),
        );
    }
}

#[cfg(feature = "desktop")]
fn local_draft_for(template_id: &str) -> Option<desktop_local::LocalTemplateDraft> {
    let mut conn = desktop_local::open_local_db().ok()?;
    desktop_local::load_template_draft(&mut conn, template_id)
        .ok()
        .flatten()
}

#[cfg(feature = "desktop")]
fn is_transport_error(error: &str) -> bool {
    error.starts_with("No se pudo contactar")
        || error.starts_with("No se pudo leer la respuesta")
        || error.starts_with("La solicitud falló")
}

#[cfg(feature = "desktop")]
async fn save_local_template_to_server(
    template: &api::Template,
    profile: &Me,
) -> Result<(String, api::TemplateVersion), String> {
    let draft = local_draft_for(&template.id)
        .ok_or_else(|| "No hay un borrador local para guardar.".to_owned())?;
    if draft.actor_id != profile.profile.id {
        return Err("El borrador local pertenece a otra sesión.".to_owned());
    }
    let (link, client_created) = {
        let mut conn = desktop_local::open_local_db()?;
        (
            desktop_local::server_template_link(&mut conn, &draft.template_id)?,
            desktop_local::local_template_is_client_created(&mut conn, &draft.template_id)?,
        )
    };
    let server_template_id = match link {
        Some(id) => id,
        None if client_created => {
            let created = api::create_template_with_client_id(
                &template.name,
                &template.owner_type,
                &template.id,
            )
            .await
            .map_err(|error| {
                if is_transport_error(&error) {
                    "Sin conexión. El borrador local se conserva.".to_owned()
                } else {
                    error
                }
            })?;
            if let Ok(mut conn) = desktop_local::open_local_db() {
                let _ = desktop_local::reconcile_template_creation(
                    &mut conn,
                    &template.id,
                    &created,
                );
            }
            created.id
        }
        None => template.id.clone(),
    };
    let current = api::fetch_template(&server_template_id)
        .await
        .map_err(|error| {
            if is_transport_error(&error) {
                "Sin conexión. El borrador local se conserva.".to_owned()
            } else {
                error
            }
        })?;
    if current.status == "archived" {
        return Err(
            "La plantilla está archivada en el servidor. El borrador local se conserva.".to_owned(),
        );
    }
    let version = match draft.base_version_id.as_deref() {
        Some(base_id) => {
            let found = current
                .versions
                .iter()
                .find(|version| version.id == base_id)
                .ok_or_else(|| {
                    "El borrador del servidor ya no está disponible. El borrador local se conserva."
                        .to_owned()
                })?;
            if draft.base_updated_at.as_deref() != Some(found.updated_at.as_str()) {
                return Err(
                    "El borrador del servidor cambió desde tu copia local. Conserva tu copia y revisa antes de volver a guardar."
                        .to_owned(),
                );
            }
            match found.status.as_str() {
                "draft" => {
                    api::update_template_version(
                        &server_template_id,
                        base_id,
                        &draft.doc_json,
                        &draft.theme,
                    )
                    .await
                }
                "published" => {
                    if current.current_version_id.as_deref() != Some(base_id) {
                        return Err(
                            "La versión vigente del servidor cambió desde tu copia local. Conserva tu copia y revisa antes de volver a guardar."
                                .to_owned(),
                        );
                    }
                    if current
                        .versions
                        .iter()
                        .any(|version| version.status == "draft")
                    {
                        return Err(
                            "El servidor ya tiene un borrador distinto. Conserva tu copia local y revisa la versión."
                                .to_owned(),
                        );
                    }
                    api::create_template_version(
                        &server_template_id,
                        &draft.doc_json,
                        &draft.theme,
                    )
                    .await
                }
                _ => Err(
                    "El borrador del servidor se publicó o archivó. El borrador local se conserva."
                        .to_owned(),
                ),
            }
        }
        None => {
            if current
                .versions
                .iter()
                .any(|version| version.status == "draft")
            {
                return Err(
                    "El servidor ya tiene un borrador distinto. Conserva tu copia local y revisa la versión."
                        .to_owned(),
                );
            }
            api::create_template_version(&server_template_id, &draft.doc_json, &draft.theme).await
        }
    }
    .map_err(|error| {
        if is_transport_error(&error) {
            "Sin conexión. El borrador local se conserva.".to_owned()
        } else {
            error
        }
    })?;
    {
        let mut conn = desktop_local::open_local_db()?;
        desktop_local::mark_template_draft_synced(
            &mut conn,
            &draft.template_id,
            &server_template_id,
            &version.id,
            &version.updated_at,
        )?;
        let _ = desktop_local::cache_template_version(
            &mut conn,
            &cache_version_value(&server_template_id, &version),
        );
    }
    Ok((server_template_id, version))
}

#[cfg(feature = "desktop")]
fn create_template_offline(
    name: &str,
    owner_type: &str,
    profile: &Me,
) -> Result<api::Template, String> {
    let owner_id = if owner_type == "clinic" {
        profile
            .clinic
            .as_ref()
            .map(|clinic| clinic.id.clone())
            .ok_or_else(|| "Sin clínica asignada.".to_owned())?
    } else {
        profile
            .doctor
            .as_ref()
            .map(|doctor| doctor.id.clone())
            .ok_or_else(|| "El perfil no tiene ficha de médico.".to_owned())?
    };
    let mut conn = desktop_local::open_local_db()?;
    let created = desktop_local::create_local_template(
        &mut conn,
        name,
        owner_type,
        &owner_id,
        &profile.profile.id,
    )?;
    Ok(api::Template {
        id: created.id,
        owner_type: owner_type.to_owned(),
        owner_id,
        name: name.trim().to_owned(),
        status: "draft".to_owned(),
        current_version_id: None,
        current_version: None,
        versions: Vec::new(),
        created_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        updated_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    })
}

async fn create_template_dispatch_with_preset(
    name: &str,
    owner_type: &str,
    fallback: Option<Me>,
    preset: Option<&str>,
) -> Result<api::Template, String> {
    if http::is_server_reachable().await {
        return api::create_template_with_preset(name, owner_type, preset).await;
    }
    #[cfg(feature = "desktop")]
    {
        let Some(profile) = fallback else {
            return Err("Sin conexión.".to_owned());
        };
        return create_template_offline(name, owner_type, &profile);
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = fallback;
        Err("Sin conexión.".to_owned())
    }
}

#[cfg(feature = "desktop")]
fn publish_template_offline(
    template: &api::Template,
    version_id: &str,
    profile: &Me,
) -> Result<api::Template, String> {
    let mut conn = desktop_local::open_local_db()?;
    desktop_local::publish_local_template(
        &mut conn,
        &template.id,
        version_id,
        &profile.profile.id,
    )?;
    let mut published = template.clone();
    published.status = "published".to_owned();
    published.current_version_id = Some(version_id.to_owned());
    Ok(published)
}

async fn publish_template_dispatch(
    template_id: &str,
    version_id: &str,
    fallback: Option<(api::Template, Me)>,
) -> Result<api::Template, String> {
    if http::is_server_reachable().await {
        return api::publish_template(template_id, version_id).await;
    }
    #[cfg(feature = "desktop")]
    {
        let Some((template, profile)) = fallback else {
            return Err("Sin conexión.".to_owned());
        };
        return publish_template_offline(&template, version_id, &profile);
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = fallback;
        Err("Sin conexión.".to_owned())
    }
}

#[cfg(feature = "desktop")]
fn void_prescription_offline(
    prescription: &api::Prescription,
    profile: &Me,
    reason: &str,
) -> Result<api::Prescription, String> {
    let mut conn = desktop_local::open_local_db()?;
    desktop_local::offline_void(&mut conn, &prescription.id, reason, &profile.profile.id)?;
    let mut voided = prescription.clone();
    voided.status = "voided".to_owned();
    voided.voided_at = Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    voided.void_reason = Some(reason.trim().to_owned());
    Ok(voided)
}

async fn void_prescription_dispatch(
    id: &str,
    reason: &str,
    fallback: Option<(api::Prescription, Me)>,
) -> Result<api::Prescription, String> {
    if http::is_server_reachable().await {
        return api::void_prescription(id, reason).await;
    }
    #[cfg(feature = "desktop")]
    {
        let Some((prescription, profile)) = fallback else {
            return Err("Sin conexión.".to_owned());
        };
        return void_prescription_offline(&prescription, &profile, reason);
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = fallback;
        Err("Sin conexión.".to_owned())
    }
}

#[cfg(feature = "desktop")]
fn supersede_prescription_offline(
    prescription: &api::Prescription,
    profile: &Me,
) -> Result<api::Prescription, String> {
    let mut conn = desktop_local::open_local_db()?;
    let doctor_id = profile
        .doctor
        .as_ref()
        .map(|doctor| doctor.id.clone())
        .ok_or_else(|| "El perfil no tiene ficha de médico.".to_owned())?;
    let actor_id = profile.profile.id.clone();
    let device_id = crate::device::device_id();
    let result = desktop_local::offline_supersede(
        &mut conn,
        &prescription.id,
        &device_id,
        &doctor_id,
        &actor_id,
    )?;
    let mut found = desktop_local::get_prescription(&mut conn, &result.id)?
        .ok_or("Receta no encontrada en la caché local.")?;
    found["items"] = serde_json::json!(desktop_local::local_prescription_items(&mut conn, &result.id)?);
    serde_json::from_value(found).map_err(|_| "No se pudo leer la corrección firmada.".to_owned())
}

async fn supersede_prescription_dispatch(
    id: &str,
    fallback: Option<(api::Prescription, Me)>,
) -> Result<api::Prescription, String> {
    if http::is_server_reachable().await {
        return api::supersede_prescription(id).await;
    }
    #[cfg(feature = "desktop")]
    {
        let Some((prescription, profile)) = fallback else {
            return Err("Sin conexión.".to_owned());
        };
        return supersede_prescription_offline(&prescription, &profile);
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = fallback;
        Err("Sin conexión.".to_owned())
    }
}
#[component]
fn App() -> Element {
    let mut user = use_signal(|| None::<SessionUser>);
    let mut actor = use_signal(|| None::<Me>);
    let mut checked = use_signal(|| false);
    let mut sync = use_signal(|| SyncStatus {
        online: true,
        pending: 0,
        failed: 0,
    });
    use_context_provider(|| user);
    use_context_provider(|| actor);
    use_context_provider(|| checked);
    use_context_provider(|| sync);

    use_effect(move || {
        spawn(async move {
            let persisted = restore_local_session();
            let reachable = http::is_server_reachable().await;
            let (session, profile) = if reachable {
                let live = auth::fetch_session().await;
                match live {
                    Some(found) => {
                        let _ = api::register_current_device().await;
                        let live_profile = api::fetch_me().await.ok();
                        #[cfg(feature = "desktop")]
                        refresh_local_profile(&found, live_profile.as_ref());
                        if let Some(live_profile) = &live_profile {
                            populate_local_cache(live_profile);
                        }
                        (Some(found), live_profile)
                    }
                    None => {
                        #[cfg(feature = "desktop")]
                        clear_persisted_session();
                        (None, None)
                    }
                }
            } else {
                match persisted {
                    Some((found, found_profile)) => (Some(found), found_profile),
                    None => (None, None),
                }
            };
            let status = probe_sync_status().await;
            sync.set(status);
            actor.set(profile);
            user.set(session);
            checked.set(true);
        });
    });

    #[cfg(not(feature = "desktop"))]
    let stylesheet = rsx! { document::Link { rel: "stylesheet", href: MAIN_CSS } };
    #[cfg(feature = "desktop")]
    let stylesheet = rsx! { document::Style { "{MAIN_CSS}" } };

    rsx! {
        document::Title { "intermed.ec" }
        document::Link { rel: "icon", r#type: "image/x-icon", href: FAVICON }
        document::Link { rel: "icon", r#type: "image/svg+xml", href: FAVICON_SVG }
        {stylesheet}
        Router::<Route> {}
    }
}

#[component]
fn Home() -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let navigator = use_navigator();
    let session = user();
    let profile = actor();
    let (cta_route, cta_label) = match (&session, &profile) {
        (None, _) => (Route::AuthPage {}, "Emitir receta"),
        (Some(_), Some(profile)) if profile.can_create_prescriptions() => (
            Route::PrescriptionNew {
                patient_id: None,
                template_id: None,
            },
            "Emitir receta",
        ),
        (Some(_), Some(profile)) if profile.role.is_some() => {
            (Route::Prescriptions { status: None }, "Ver recetas")
        }
        _ => (Route::SettingsProfile {}, "Completar perfil"),
    };
    rsx! {
        div { id: "home-page",
            Hero {
                title: "Recetas claras, verificables y listas para firmar.".to_owned(),
                subtitle: "intermed.ec reúne pacientes, plantillas y recetas en un espacio sereno, pensado para el trabajo clínico en Ecuador.".to_owned(),
                div {
                    img {
                        class: "ui-brand-splash",
                        src: asset!("/assets/intermed-cream-splash-colored.svg"),
                        alt: "intermed.ec",
                    }
                    ActionRow {
                        ButtonLink { to: cta_route.clone(), variant: ButtonVariant::Primary, active_class: None, "{cta_label}" }
                        LinkAction {
                            href: "#verificar".to_owned(),
                            variant: ButtonVariant::Secondary,
                            target: None,
                            rel: None,
                            "Verificar una receta"
                        }
                    }
                    p { class: "ui-microcopy", "Diseñado para clínicas y consultorios · Datos protegidos" }
                    div { class: "ui-hero-visual",
                        A4PreviewCard { accent: AccentTone::Mint, tag: Some("Verificable".to_owned()),
                            A4Mock { kind: A4MockKind::Medication }
                        }
                        ul { class: "ui-hero-shot-chips",
                            li { "PDF listo para imprimir" }
                            li { "QR verificable" }
                            li { "A4 a escala real" }
                        }
                    }
                    TrustSecurityRow {}
                }
            }
            SectionBand { tone: SurfaceTone::Cream,
                div {
                    SectionHeader {
                        title: "Todo lo que tu consultorio necesita".to_owned(),
                        subtitle: Some("Pacientes, plantillas y recetas verificables en un flujo simple, sin fricción.".to_owned()),
                    }
                    div { class: "ui-features",
                        article { class: "ui-feature",
                            span { class: "ui-feature-icon",
                                Icon { name: IconName::Users, size: 22 }
                            }
                            h3 { class: "ui-feature-title", "Pacientes" }
                            p { class: "ui-feature-body", "Busca por nombre o cédula, evita duplicados y mantén el historial de recetas junto a cada paciente." }
                        }
                        article { class: "ui-feature",
                            span { class: "ui-feature-icon",
                                Icon { name: IconName::FileText, size: 22 }
                            }
                            h3 { class: "ui-feature-title", "Plantillas propias" }
                            p { class: "ui-feature-body", "Logo, membrete y variables para que cada receta lleve la identidad de tu consultorio. Las versiones publicadas son inmutables." }
                        }
                        article { class: "ui-feature",
                            span { class: "ui-feature-icon",
                                Icon { name: IconName::Qr, size: 22 }
                            }
                            h3 { class: "ui-feature-title", "Recetas verificables" }
                            p { class: "ui-feature-body", "Vista previa A4 a escala real, PDF para imprimir y un código verificable que no expone datos del paciente." }
                        }
                        article { class: "ui-feature",
                            span { class: "ui-feature-icon",
                                Icon { name: IconName::Shield, size: 22 }
                            }
                            h3 { class: "ui-feature-title", "Datos protegidos" }
                            p { class: "ui-feature-body", "Roles por miembro del consultorio, auditoría y sesiones seguras. La verificación pública nunca muestra datos del paciente." }
                        }
                    }
                }
            }
            SectionBand { id: Some("como-funciona".to_owned()), tone: SurfaceTone::Paper,
                div {
                    SectionHeader {
                        title: "Cómo funciona".to_owned(),
                        subtitle: Some("Del paciente a la receta firmada en tres pasos.".to_owned()),
                    }
                    div { class: "ui-steps",
                        NumberedStepCard {
                            number: 1,
                            title: "Elige el paciente".to_owned(),
                            body: "Busca por nombre o cédula, o crea la ficha en segundos. El historial de recetas queda junto al paciente.".to_owned(),
                            accent: AccentTone::Mint,
                            mock: A4MockKind::Patient,
                            tag: None
                        }
                        NumberedStepCard {
                            number: 2,
                            title: "Completa la receta".to_owned(),
                            body: "Tu plantilla con tus variables: diagnóstico, instrucciones y medicamentos, escritos en un formulario simple.".to_owned(),
                            accent: AccentTone::Cream,
                            mock: A4MockKind::Medication,
                            tag: None
                        }
                        NumberedStepCard {
                            number: 3,
                            title: "Firma y verifica".to_owned(),
                            body: "Vista previa A4, PDF listo para imprimir y un QR que cualquiera puede verificar sin exponer datos del paciente.".to_owned(),
                            accent: AccentTone::Blossom,
                            mock: A4MockKind::Verification,
                            tag: Some("Verificable".to_owned())
                        }
                    }
                    p { class: "ui-steps-note", "Vistas de ejemplo del formato A4." }
                }
            }
            SectionBand { id: Some("verificar".to_owned()), tone: SurfaceTone::Mint,
                div { class: "ui-verify-inline",
                    SectionHeader {
                        title: "Verifica una receta".to_owned(),
                        subtitle: Some("Ingresa el código impreso junto al QR. La página muestra únicamente el médico, la fecha y el número de la receta: nunca los datos del paciente.".to_owned()),
                    }
                    Card {
                        VerificationCodeForm {
                            button_variant: ButtonVariant::Secondary,
                            error_id: "home-verification-code-error",
                            on_submit: move |code| {
                                navigator.push(Route::Verify { code });
                            },
                        }
                    }
                    TrustSecurityRow {}
                }
            }
            SectionBand { tone: SurfaceTone::Paper,
                div { class: "ui-closing",
                    h2 { class: "ui-section-title", "Tu consultorio, listo para firmar." }
                    ActionRow {
                        ButtonLink {
                            to: cta_route.clone(),
                            variant: ButtonVariant::Secondary,
                            active_class: None,
                            "{cta_label}"
                        }
                    }
                    TrustSecurityRow {}
                }
            }
            Footer { surface: FooterSurface::Home }
        }
    }
}
#[component]
fn Verify(code: String) -> Element {
    let navigator = use_navigator();
    let mut result = use_signal(|| None::<api::VerificationResult>);
    let mut message = use_signal(String::new);
    let mut loaded = use_signal(|| false);
    let mut requested = use_signal(|| code.clone());

    use_effect(move || {
        let load_code = requested();
        spawn(async move {
            loaded.set(false);
            message.set(String::new());
            result.set(None);
            match api::fetch_verification(&load_code).await {
                Ok(found) => result.set(Some(found)),
                Err(error) => message.set(error),
            }
            loaded.set(true);
        });
    });

    rsx! {
        div { id: "verify-page", class: "ui-public",
            header { class: "ui-public-head",
                LogoLockup {}
                PillBadge {}
            }
            main { class: "ui-public-main ui-stack",
                h1 { class: "ui-visually-hidden", "Verificación de receta" }
                div { class: "ui-verify-inline",
                    if !loaded() {
                        LoadingState { label: "Verificando receta…".to_owned() }
                    } else if let Some(verification) = result() {
                        VerificationResultCard { verification }
                    } else if !message().is_empty() {
                        Notice { tone: NoticeTone::Error,
                            p { "{message()}" }
                        }
                    }
                }
                SectionCard { title: "Verificar otra receta".to_owned(), description: None,
                    div { class: "ui-stack",
                        VerificationCodeForm {
                            error_id: "verify-reentry-code-error",
                            on_submit: move |value: String| {
                                requested.set(value.clone());
                                navigator.replace(Route::Verify { code: value });
                            },
                        }
                        TrustSecurityRow {}
                    }
                }
            }
            Footer { surface: FooterSurface::Verify }
        }
    }
}

#[component]
fn DevUi() -> Element {
    #[cfg(debug_assertions)]
    return ui::DevUiGallery();
    #[cfg(not(debug_assertions))]
    return rsx! { div { class: "ui-card", "Esta vista solo existe en compilaciones de desarrollo." } };
}

#[component]
fn AuthPage() -> Element {
    let mut user = use_context::<Signal<Option<SessionUser>>>();
    let mut actor = use_context::<Signal<Option<Me>>>();
    let mut checked = use_context::<Signal<bool>>();
    let navigator = use_navigator();
    let mut sign_up_mode = use_signal(|| false);
    let mut name = use_signal(String::new);
    let mut email = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut error = use_signal(String::new);
    let mut submitting = use_signal(|| false);
    let mut mfa_ticket = use_signal(String::new);
    let mut mfa_code = use_signal(String::new);
    let mut mfa_setup_ticket = use_signal(String::new);
    let mut mfa_secret = use_signal(String::new);
    let mut mfa_uri = use_signal(String::new);
    let mut recovery_codes = use_signal(Vec::<String>::new);
    let mut recovery_mode = use_signal(|| false);
    let mut recovery_code = use_signal(String::new);
    let current = user();

    if !recovery_codes().is_empty() {
        return rsx! {
            PageShell { id: "auth-page".to_owned(),
                div { class: "ui-auth-shell",
                    div { class: "ui-auth-head",
                        h1 { class: "ui-auth-title", "Guarda tus códigos de recuperación" }
                    }
                    Card {
                        div { class: "ui-stack",
                            HintText { text: "Estos códigos se muestran una sola vez. Guárdalos en un lugar seguro y sin conexión. Si los pierdes, la recuperación requiere verificación de identidad fuera de línea.".to_owned() }
                            pre { class: "ui-break",
                                for code in recovery_codes() {
                                    "{code}\n"
                                }
                            }
                            HintText { text: "Cada código funciona una sola vez. No los compartas ni los guardes en este equipo.".to_owned() }
                            ActionRow {
                                Button {
                                    variant: ButtonVariant::Primary,
                                    onclick: move |_| {
                                        recovery_codes.set(Vec::new());
                                        navigator.push(Route::Dashboard {});
                                    },
                                    "He guardado mis códigos"
                                }
                            }
                        }
                    }
                }
                Footer { surface: FooterSurface::Auth }
            }
        };
    }

    if let Some(session) = current {
        return rsx! {
            PageShell { id: "auth-page".to_owned(),
                PageHeader { title: "Sesión iniciada".to_owned(), subtitle: None }
                Card {
                    div { class: "ui-stack",
                        DetailGrid {
                            DetailItem { label: "Nombre".to_owned(), "{session.name}" }
                            DetailItem { label: "Correo".to_owned(), "{session.email}" }
                        }
                        ActionRow {
                            ButtonLink {
                                to: Route::Dashboard {},
                                variant: ButtonVariant::Secondary,
                                active_class: None,
                                "Panel"
                            }
                            Button {
                                variant: ButtonVariant::Ghost,
                                onclick: move |_| {
                                    spawn(async move {
                                        let _ = auth::sign_out().await;
                                        clear_persisted_session();
                                        actor.set(None);
                                        user.set(None);
                                        navigator.push(Route::Home {});
                                    });
                                },
                                "Cerrar sesión"
                            }
                        }
                    }
                }
            }
        };
    }

    let apply_session = move |value: Value| async move {
        #[cfg(feature = "desktop")]
        let token = http::current_session_token();
        #[cfg(not(feature = "desktop"))]
        let token: Option<String> = None;
        let codes = auth::recovery_codes(&value);
        let from_response = auth::parse_session_user(&value);
        let refreshed = auth::fetch_session().await;
        let session = refreshed.or(from_response);
        let profile = match session {
            Some(_) => {
                let _ = api::register_current_device().await;
                api::fetch_me().await.ok()
            }
            None => None,
        };
        if let Some(found) = &session {
            #[cfg(feature = "desktop")]
            persist_local_session(token.clone(), found, profile.as_ref());
            #[cfg(not(feature = "desktop"))]
            {
                let _ = found;
                let _ = &token;
            }
        }
        actor.set(profile);
        user.set(session.clone());
        checked.set(true);
        submitting.set(false);
        if session.is_none() {
            error.set("No se pudo iniciar la sesión.".to_string());
            return;
        }
        if !codes.is_empty() {
            recovery_codes.set(codes);
            mfa_ticket.set(String::new());
            mfa_setup_ticket.set(String::new());
            return;
        }
        navigator.push(Route::Dashboard {});
    };

    let submit = move |_| {
        if submitting() {
            return;
        }
        let name_value = name().trim().to_string();
        let email_value = email().trim().to_string();
        let password_value = password();
        if email_value.is_empty()
            || password_value.is_empty()
            || (sign_up_mode() && name_value.is_empty())
        {
            error.set("Completa todos los campos.".to_string());
            return;
        }
        error.set(String::new());
        submitting.set(true);
        spawn(async move {
            let result = if sign_up_mode() {
                auth::sign_up(&name_value, &email_value, &password_value).await
            } else {
                auth::sign_in(&email_value, &password_value).await
            };
            match result {
                Ok(value) => {
                    if auth::is_mfa_setup_required(&value) {
                        if let Some(ticket) = auth::mfa_setup_ticket(&value) {
                            mfa_setup_ticket.set(ticket);
                            mfa_secret.set(String::new());
                            mfa_uri.set(String::new());
                            mfa_code.set(String::new());
                        }
                        submitting.set(false);
                        return;
                    }
                    if auth::is_mfa_required(&value) {
                        if let Some(ticket) = auth::mfa_ticket(&value) {
                            mfa_ticket.set(ticket);
                        }
                        submitting.set(false);
                        return;
                    }
                    apply_session(value).await;
                }
                Err(message) => {
                    submitting.set(false);
                    error.set(message);
                }
            }
        });
    };

    let verify_mfa = move |_| {
        if submitting() {
            return;
        }
        let ticket = mfa_ticket();
        let code = mfa_code().trim().to_string();
        if ticket.is_empty() || code.is_empty() {
            error.set("Ingresa el código de verificación.".to_string());
            return;
        }
        error.set(String::new());
        submitting.set(true);
        spawn(async move {
            match auth::verify_mfa(&ticket, &code).await {
                Ok(value) => {
                    apply_session(value).await;
                }
                Err(message) => {
                    submitting.set(false);
                    error.set(message);
                }
            }
        });
    };

    let start_enrollment = move |_| {
        if submitting() {
            return;
        }
        let ticket = mfa_setup_ticket();
        if ticket.is_empty() {
            return;
        }
        error.set(String::new());
        submitting.set(true);
        spawn(async move {
            match auth::enroll_mfa(&ticket).await {
                Ok(value) => {
                    if let Some(secret) = http::string_field(&value, &["secret"]) {
                        mfa_secret.set(secret);
                    }
                    if let Some(uri) = http::string_field(&value, &["uri"]) {
                        mfa_uri.set(uri);
                    }
                    submitting.set(false);
                }
                Err(message) => {
                    submitting.set(false);
                    error.set(message);
                }
            }
        });
    };

    let confirm_enrollment = move |_| {
        if submitting() {
            return;
        }
        let ticket = mfa_setup_ticket();
        let code = mfa_code().trim().to_string();
        if ticket.is_empty() || code.is_empty() {
            error.set("Ingresa el código de verificación.".to_string());
            return;
        }
        error.set(String::new());
        submitting.set(true);
        spawn(async move {
            match auth::confirm_mfa(&ticket, &code).await {
                Ok(value) => {
                    apply_session(value).await;
                }
                Err(message) => {
                    submitting.set(false);
                    error.set(message);
                }
            }
        });
    };

    let cancel_enrollment = move |_| {
        let ticket = mfa_setup_ticket();
        if !ticket.is_empty() {
            spawn(async move {
                let _ = auth::cancel_mfa(&ticket).await;
            });
        }
        mfa_setup_ticket.set(String::new());
        mfa_secret.set(String::new());
        mfa_uri.set(String::new());
        mfa_code.set(String::new());
        error.set(String::new());
    };

    let recover = move |_| {
        if submitting() {
            return;
        }
        let email_value = email().trim().to_string();
        let password_value = password();
        let code_value = recovery_code().trim().to_string();
        if email_value.is_empty() || password_value.is_empty() || code_value.is_empty() {
            error.set("Completa todos los campos.".to_string());
            return;
        }
        error.set(String::new());
        submitting.set(true);
        spawn(async move {
            match auth::recover_mfa(&email_value, &password_value, &code_value).await {
                Ok(value) => {
                    if let Some(ticket) = auth::mfa_setup_ticket(&value) {
                        mfa_setup_ticket.set(ticket);
                    }
                    recovery_mode.set(false);
                    recovery_code.set(String::new());
                    password.set(String::new());
                    mfa_secret.set(String::new());
                    mfa_uri.set(String::new());
                    mfa_code.set(String::new());
                    submitting.set(false);
                }
                Err(message) => {
                    submitting.set(false);
                    error.set(message);
                }
            }
        });
    };

    let password_autocomplete = if sign_up_mode() {
        "new-password"
    } else {
        "current-password"
    };

    rsx! {
        PageShell { id: "auth-page".to_owned(),
            div { class: "ui-auth-shell",
                div { class: "ui-auth-head",
                    h1 { class: "ui-auth-title",
                        if !mfa_setup_ticket().is_empty() || recovery_mode() {
                            "Protege tu cuenta"
                        } else if sign_up_mode() {
                            "Crea tu cuenta"
                        } else {
                            "Bienvenido de nuevo"
                        }
                    }
                }
                if !mfa_setup_ticket().is_empty() {
                    Card {
                        div { class: "ui-stack",
                            HintText { text: "La verificación en dos pasos es obligatoria para tu rol. Debes configurarla antes de continuar.".to_owned() }
                            if mfa_secret().is_empty() {
                                ActionRow {
                                    Button {
                                        variant: ButtonVariant::Primary,
                                        disabled: submitting(),
                                        loading: submitting(),
                                        onclick: start_enrollment,
                                        if submitting() { "Procesando..." } else { "Comenzar configuración" }
                                    }
                                    Button {
                                        variant: ButtonVariant::Secondary,
                                        disabled: submitting(),
                                        onclick: cancel_enrollment,
                                        "Cancelar"
                                    }
                                }
                            } else {
                                p { class: "ui-break", "Secreto: {mfa_secret}" }
                                p { class: "ui-break", "URI: {mfa_uri}" }
                                HintText { text: "Escanea el URI o copia el secreto en tu aplicación de autenticación. Estos datos se muestran una sola vez.".to_owned() }
                                TextField {
                                    label: "Código de verificación".to_owned(),
                                    value: mfa_code(),
                                    oninput: move |next| mfa_code.set(next),
                                    placeholder: String::new(),
                                    hint: None,
                                    error: None,
                                    autocomplete: "one-time-code".to_owned(),
                                    spellcheck: false,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: None,
                                    max: None,
                                    step: None,
                                    wide: true,
                                    hide_label: false,
                                }
                                ActionRow {
                                    Button {
                                        variant: ButtonVariant::Primary,
                                        disabled: submitting() || mfa_code().trim().is_empty(),
                                        loading: submitting(),
                                        onclick: confirm_enrollment,
                                        if submitting() { "Procesando..." } else { "Confirmar activación" }
                                    }
                                    Button {
                                        variant: ButtonVariant::Secondary,
                                        disabled: submitting(),
                                        onclick: cancel_enrollment,
                                        "Cancelar"
                                    }
                                }
                            }
                            if !error().is_empty() {
                                ErrorText { text: error() }
                            }
                        }
                    }
                } else if !mfa_ticket().is_empty() {
                    Card {
                        FormGrid { columns: FormColumns::One,
                            TextField {
                                label: "Código de verificación".to_owned(),
                                value: mfa_code(),
                                oninput: move |next| mfa_code.set(next),
                                placeholder: String::new(),
                                hint: None,
                                error: None,
                                autocomplete: "one-time-code".to_owned(),
                                spellcheck: false,
                                required: false,
                                disabled: false,
                                readonly: false,
                                min: None,
                                max: None,
                                step: None,
                                wide: true,
                                hide_label: false,
                            }
                        }
                        if !error().is_empty() {
                            ErrorText { text: error() }
                        }
                        ActionRow {
                            Button {
                                variant: ButtonVariant::Primary,
                                disabled: submitting(),
                                loading: submitting(),
                                onclick: verify_mfa,
                                if submitting() {
                                    "Procesando..."
                                } else {
                                    "Verificar código"
                                }
                            }
                            Button {
                                variant: ButtonVariant::Secondary,
                                disabled: submitting(),
                                onclick: move |_| {
                                    mfa_ticket.set(String::new());
                                    error.set(String::new());
                                },
                                "Volver"
                            }
                        }
                    }
                } else if recovery_mode() {
                    Card {
                        div { class: "ui-stack",
                            HintText { text: "Usa uno de los códigos de recuperación que guardaste al activar la verificación. Se consumirá y deberás configurar un nuevo autenticador.".to_owned() }
                            FormGrid { columns: FormColumns::One,
                                TextField {
                                    label: "Correo".to_owned(),
                                    value: email(),
                                    oninput: move |next| email.set(next),
                                    input_type: "email".to_owned(),
                                    autocomplete: "email".to_owned(),
                                }
                                TextField {
                                    label: "Contraseña".to_owned(),
                                    value: password(),
                                    oninput: move |next| password.set(next),
                                    input_type: "password".to_owned(),
                                    autocomplete: "current-password".to_owned(),
                                }
                                TextField {
                                    label: "Código de recuperación".to_owned(),
                                    value: recovery_code(),
                                    oninput: move |next| recovery_code.set(next),
                                    autocomplete: "one-time-code".to_owned(),
                                }
                            }
                            if !error().is_empty() {
                                ErrorText { text: error() }
                            }
                            ActionRow {
                                Button {
                                    variant: ButtonVariant::Primary,
                                    disabled: submitting(),
                                    loading: submitting(),
                                    onclick: recover,
                                    if submitting() { "Procesando..." } else { "Usar código de recuperación" }
                                }
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    disabled: submitting(),
                                    onclick: move |_| {
                                        recovery_mode.set(false);
                                        recovery_code.set(String::new());
                                        error.set(String::new());
                                    },
                                    "Volver"
                                }
                            }
                        }
                    }
                } else {
                    div { class: "ui-segmented", aria_label: "Tipo de acceso",
                        Button {
                            variant: ButtonVariant::Ghost,
                            disabled: submitting(),
                            extra_class: (if sign_up_mode() { "" } else { "is-active" }).to_owned(),
                            onclick: move |_| {
                                sign_up_mode.set(false);
                                error.set(String::new());
                            },
                            "Iniciar sesión"
                        }
                        Button {
                            variant: ButtonVariant::Ghost,
                            disabled: submitting(),
                            extra_class: (if sign_up_mode() { "is-active" } else { "" }).to_owned(),
                            onclick: move |_| {
                                sign_up_mode.set(true);
                                error.set(String::new());
                            },
                            "Crear cuenta"
                        }
                    }
                    Card {
                        FormGrid { columns: FormColumns::One,
                            if sign_up_mode() {
                                TextField {
                                    label: "Nombre".to_owned(),
                                    value: name(),
                                    oninput: move |next| name.set(next),
                                    placeholder: String::new(),
                                    hint: None,
                                    error: None,
                                    autocomplete: "name".to_owned(),
                                    spellcheck: true,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: None,
                                    max: None,
                                    step: None,
                                    wide: true,
                                    hide_label: false,
                                }
                            }
                            TextField {
                                label: "Correo".to_owned(),
                                value: email(),
                                oninput: move |next| email.set(next),
                                input_type: "email".to_owned(),
                                placeholder: String::new(),
                                hint: None,
                                error: None,
                                autocomplete: "email".to_owned(),
                                spellcheck: false,
                                required: false,
                                disabled: false,
                                readonly: false,
                                min: None,
                                max: None,
                                step: None,
                                wide: true,
                                hide_label: false,
                            }
                            TextField {
                                label: "Contraseña".to_owned(),
                                value: password(),
                                oninput: move |next| password.set(next),
                                input_type: "password".to_owned(),
                                placeholder: String::new(),
                                hint: None,
                                error: None,
                                autocomplete: password_autocomplete.to_owned(),
                                spellcheck: false,
                                required: false,
                                disabled: false,
                                readonly: false,
                                min: None,
                                max: None,
                                step: None,
                                wide: true,
                                hide_label: false,
                            }
                        }
                        if !error().is_empty() {
                            ErrorText { text: error() }
                        }
                        ActionRow {
                            Button {
                                variant: ButtonVariant::Primary,
                                disabled: submitting(),
                                loading: submitting(),
                                onclick: submit,
                                if submitting() {
                                    "Procesando..."
                                } else if sign_up_mode() {
                                    "Crear cuenta"
                                } else {
                                    "Iniciar sesión"
                                }
                            }
                            if !sign_up_mode() {
                                Button {
                                    variant: ButtonVariant::Ghost,
                                    disabled: submitting(),
                                    onclick: move |_| {
                                        recovery_mode.set(true);
                                        error.set(String::new());
                                    },
                                    "¿Perdiste tu autenticador?"
                                }
                            }
                        }
                    }
                }
            }
            Footer { surface: FooterSurface::Auth }
        }
    }
}

#[component]
fn Dashboard() -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let sync = use_context::<Signal<SyncStatus>>();
    let navigator = use_navigator();
    let mut rows = use_signal(Vec::<api::Prescription>::new);
    let mut rx_message = use_signal(String::new);
    let mut rx_loaded = use_signal(|| false);
    let mut rx_started = use_signal(|| false);

    use_effect(move || {
        if checked() && user().is_none() {
            navigator.replace(Route::AuthPage {});
        }
    });

    use_effect(move || {
        if rx_started() || !checked() || user().is_none() {
            return;
        }
        let Some(profile) = actor() else {
            return;
        };
        if !profile.can_read_prescriptions() {
            rx_started.set(true);
            return;
        }
        rx_started.set(true);
        spawn(async move {
            match api::fetch_prescriptions("", "", "").await {
                Ok(found) => {
                    rows.set(found);
                    rx_message.set(String::new());
                }
                Err(error) => {
                    rx_message.set(if error.message().is_empty() {
                        "No se pudieron cargar las recetas.".to_owned()
                    } else {
                        error.to_string()
                    });
                }
            }
            rx_loaded.set(true);
        });
    });

    if !checked() {
        return rsx! {
            PageShell { id: "dashboard-page".to_owned(),
                LoadingState {}
            }
        };
    }

    let Some(session) = user() else {
        return rsx! {
            PageShell { id: "dashboard-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    let profile = actor();
    let has_role = profile
        .as_ref()
        .is_some_and(|profile| profile.can_read_prescriptions());
    let can_create = profile
        .as_ref()
        .is_some_and(|profile| profile.can_create_prescriptions());
    let can_write = profile
        .as_ref()
        .is_some_and(|profile| profile.can_write_patients());
    let can_templates = profile
        .as_ref()
        .is_some_and(|profile| profile.can_manage_templates());
    let is_admin = profile
        .as_ref()
        .is_some_and(|profile| profile.is_administrator());
    let subtitle = if profile.is_some() {
        session.name.clone()
    } else {
        session.email.clone()
    };
    let status = sync();
    let show_sync = has_role && (status.pending > 0 || status.failed > 0);
    let recent = rows()
        .into_iter()
        .take(5)
        .map(|row| {
            let mut meta = vec![
                prescription_status_label(&row.status).to_owned(),
                format_date(&row.created_at),
            ];
            if let Some(number) = row.rx_number {
                meta.push(format!("No. {number}"));
            }
            (row.id, row.patient_name, meta, row.status)
        })
        .collect::<Vec<_>>();
    let drafts = rows()
        .into_iter()
        .filter(|row| row.status == "draft")
        .take(5)
        .map(|row| {
            let mut meta = vec![
                prescription_status_label(&row.status).to_owned(),
                format_date(&row.created_at),
            ];
            if let Some(number) = row.rx_number {
                meta.push(format!("No. {number}"));
            }
            (row.id, row.patient_name, meta, row.status)
        })
        .collect::<Vec<_>>();

    rsx! {
        PageShell { id: "dashboard-page".to_owned(),
            PageHeader { title: "Panel".to_owned(), subtitle: Some(subtitle) }
            SectionCard { title: "Sesión".to_owned(), description: None,
                DetailGrid {
                    DetailItem { label: "Nombre".to_owned(), "{session.name}" }
                    DetailItem { label: "Correo".to_owned(), "{session.email}" }
                    DetailItem { label: "Rol".to_owned(),
                        if let Some(profile) = &profile {
                            if profile.role.is_some() {
                                Badge { tone: BadgeTone::Mint, "{role_label(profile.role.as_deref())}" }
                            } else {
                                Badge { tone: BadgeTone::Neutral, "Sin rol" }
                            }
                        } else {
                            Badge { tone: BadgeTone::Neutral, "Sin rol" }
                        }
                    }
                    DetailItem { label: "Clínica".to_owned(),
                        if let Some(clinic) = profile.as_ref().and_then(|profile| profile.clinic.as_ref()) {
                            "{clinic.name}"
                        } else {
                            "Sin clínica asignada."
                        }
                    }
                }
            }
            Card {
                div { class: "ui-actions",
                    if !has_role {
                        ButtonLink {
                            to: Route::SettingsProfile {},
                            variant: ButtonVariant::Secondary,
                            active_class: None,
                            extra_class: String::new(),
                            "Completar perfil"
                        }
                    } else {
                        if can_create {
                            ButtonLink {
                                to: Route::PrescriptionNew { patient_id: None, template_id: None },
                                variant: ButtonVariant::Secondary,
                                active_class: None,
                                extra_class: String::new(),
                                "Nueva receta"
                            }
                        }
                        if can_write {
                            ButtonLink {
                                to: Route::PatientNew {},
                                variant: ButtonVariant::Secondary,
                                active_class: None,
                                extra_class: String::new(),
                                "Nuevo paciente"
                            }
                        }
                        if can_templates {
                            ButtonLink {
                                to: Route::TemplateNew {},
                                variant: ButtonVariant::Secondary,
                                active_class: None,
                                extra_class: String::new(),
                                "Nueva plantilla"
                            }
                        }
                        if is_admin {
                            ButtonLink {
                                to: Route::SettingsUsers {},
                                variant: ButtonVariant::Secondary,
                                active_class: None,
                                extra_class: String::new(),
                                "Usuarios y roles"
                            }
                            ButtonLink {
                                to: Route::SettingsClinic {},
                                variant: ButtonVariant::Secondary,
                                active_class: None,
                                extra_class: String::new(),
                                "Clínica y biblioteca"
                            }
                            ButtonLink {
                                to: Route::Audit {},
                                variant: ButtonVariant::Secondary,
                                active_class: None,
                                extra_class: String::new(),
                                "Auditoría"
                            }
                            ButtonLink {
                                to: Route::SettingsProfile {},
                                variant: ButtonVariant::Secondary,
                                active_class: None,
                                extra_class: String::new(),
                                "Mi perfil"
                            }
                        }
                    }
                }
            }
            if has_role {
                SectionCard { title: "Recetas recientes".to_owned(), description: None,
                    if !rx_loaded() {
                        LoadingState { label: "Cargando recetas...".to_owned() }
                    } else if !rx_message().is_empty() {
                        ErrorText { text: rx_message() }
                    } else if recent.is_empty() {
                        EmptyState {
                            title: "Sin recetas recientes".to_owned(),
                            description: "Todavía no hay recetas en esta clínica.".to_owned()
                        }
                    } else {
                        for (id, name, meta, row_status) in recent {
                            ListRow {
                                key: "{id}",
                                title: name,
                                meta,
                                badge: Some(rsx! {
                                    PrescriptionStatusBadge { status: row_status }
                                }),
                                ButtonLink {
                                    to: Route::PrescriptionDetail { id },
                                    variant: ButtonVariant::Secondary,
                                    active_class: None,
                                    extra_class: String::new(),
                                    "Abrir"
                                }
                            }
                        }
                    }
                    if rx_loaded() && rx_message().is_empty() {
                        ButtonLink {
                            to: Route::Prescriptions { status: None },
                            variant: ButtonVariant::Secondary,
                            active_class: None,
                            extra_class: String::new(),
                            "Ver todas"
                        }
                    }
                }
            }
            if can_create {
                SectionCard { title: "Borradores".to_owned(), description: None,
                    if !rx_loaded() {
                        LoadingState { label: "Cargando recetas...".to_owned() }
                    } else if !rx_message().is_empty() {
                        ErrorText { text: rx_message() }
                    } else if drafts.is_empty() {
                        EmptyState {
                            title: "Sin borradores".to_owned(),
                            description: "No hay borradores en curso.".to_owned()
                        }
                    } else {
                        for (id, name, meta, row_status) in drafts {
                            ListRow {
                                key: "{id}",
                                title: name,
                                meta,
                                badge: Some(rsx! {
                                    PrescriptionStatusBadge { status: row_status }
                                }),
                                ButtonLink {
                                    to: Route::PrescriptionDetail { id },
                                    variant: ButtonVariant::Secondary,
                                    active_class: None,
                                    extra_class: String::new(),
                                    "Abrir"
                                }
                            }
                        }
                    }
                }
            }
            if show_sync {
                SectionCard { title: "Sincronización".to_owned(), description: None,
                    div { class: "ui-stack",
                        Badge { tone: BadgeTone::Cream, "Provisional" }
                        span { "{status.label()}" }
                            Link {
                                class: "ui-sync-link",
                                to: Route::Prescriptions { status: Some("pending_sync".to_owned()) },
                                if status.pending == 1 {
                                    "· 1 pendiente"
                                } else {
                                    "· {status.pending} pendientes"
                                }
                            }
                        if status.failed > 0 {
                            Link {
                                class: "ui-sync-link",
                                to: Route::Prescriptions { status: Some("failed".to_owned()) },
                                "{status.failed} con error"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(debug_assertions)]
fn gallery_settings_link() -> Element {
    rsx! {
        ButtonLink {
            to: Route::DevUi {},
            variant: ButtonVariant::Secondary,
            active_class: None,
            extra_class: "ui-link-card".to_owned(),
            "Sistema de diseño"
        }
    }
}

#[cfg(not(debug_assertions))]
fn gallery_settings_link() -> Element {
    rsx! {}
}

#[component]
fn Settings() -> Element {
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let navigator = use_navigator();

    use_effect(move || {
        if checked() {
            match actor() {
                None => {
                    navigator.replace(Route::AuthPage {});
                }
                Some(profile) if !profile.is_administrator() => {
                    navigator.replace(Route::SettingsProfile {});
                }
                _ => {}
            }
        }
    });

    let profile = actor();
    if !checked() || profile.is_none() {
        return rsx! {
            PageShell { id: "settings-page".to_owned(),
                LoadingState {}
            }
        };
    }
    match profile {
        Some(profile) if profile.is_administrator() => rsx! {
            PageShell { id: "settings-page".to_owned(),
                PageHeader {
                    title: "Configuración".to_owned(),
                    subtitle: Some("Administra el acceso del personal y tu perfil.".to_owned()),
                }
                nav { aria_label: "Configuración",
                    div { class: "ui-link-grid",
                    ButtonLink {
                        to: Route::SettingsUsers {},
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: "ui-link-card".to_owned(),
                        "Usuarios y roles"
                    }
                    ButtonLink {
                        to: Route::SettingsClinic {},
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: "ui-link-card".to_owned(),
                        "Clínica y biblioteca"
                    }
                    ButtonLink {
                        to: Route::SettingsProfile {},
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: "ui-link-card".to_owned(),
                        "Mi perfil"
                    }
                    if profile.is_administrator() {
                        ButtonLink {
                            to: Route::Audit {},
                            variant: ButtonVariant::Secondary,
                            active_class: None,
                            extra_class: "ui-link-card".to_owned(),
                            "Auditoría"
                        }
                    }
                    {gallery_settings_link()}
                    }
                }
            }
        },
        _ => rsx! {
            PageShell { id: "settings-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        },
    }
}

#[component]
fn SettingsClinic() -> Element {
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let sync = use_context::<Signal<SyncStatus>>();
    let navigator = use_navigator();
    let mut name = use_signal(String::new);
    let mut address = use_signal(String::new);
    let mut phone = use_signal(String::new);
    let mut llm_url = use_signal(String::new);
    let mut timezone = use_signal(String::new);
    let mut retention_days = use_signal(String::new);
    let mut message = use_signal(String::new);
    let mut status = use_signal(String::new);
    let mut saving = use_signal(|| false);
    let mut uploading = use_signal(|| false);
    let mut deleting = use_signal(|| None::<String>);
    let mut generation = use_signal(|| 0_u32);
    let mut settings = use_signal(|| None::<api::ClinicSettings>);
    let mut library = use_signal(|| None::<api::AssetLibrary>);

    use_effect(move || {
        let _ = generation();
        if !checked() {
            return;
        }
        match actor() {
            None => {
                navigator.replace(Route::AuthPage {});
                return;
            }
            Some(profile) if !profile.is_administrator() => {
                navigator.replace(Route::SettingsProfile {});
                return;
            }
            _ => {}
        }
        spawn(async move {
            match api::fetch_clinic_settings().await {
                Ok(found) => {
                    name.set(found.name.clone());
                    address.set(found.address.clone().unwrap_or_default());
                    phone.set(found.phone.clone().unwrap_or_default());
                    llm_url.set(found.llm_url_template.clone().unwrap_or_default());
                    timezone.set(found.timezone.clone());
                    retention_days.set(found.retention_days.to_string());
                    settings.set(Some(found));
                }
                Err(_) => {
                    message.set("No se pudo cargar la configuración de la clínica.".to_owned())
                }
            }
            match api::fetch_assets().await {
                Ok(loaded) => library.set(Some(loaded)),
                Err(_) => message.set("No se pudo cargar la biblioteca de imágenes.".to_owned()),
            }
        });
    });

    if !checked() || actor().is_none() {
        return rsx! {
            PageShell { id: "settings-page".to_owned(),
                LoadingState {}
            }
        };
    }
    if let Some(profile) = actor() {
        if !profile.is_administrator() {
            return rsx! {
                PageShell { id: "settings-page".to_owned(),
                    LoadingState { label: "Redirigiendo...".to_owned() }
                }
            };
        }
    }

    let clinic = settings();
    let logo_url = clinic
        .as_ref()
        .and_then(|clinic| clinic.logo.as_ref())
        .and_then(|logo| logo.url.clone());
    let library_state = library();
    let (library_assets, used, limit) = match library_state {
        Some(loaded) => (loaded.assets, loaded.quota.used, loaded.quota.limit),
        None => (Vec::new(), 0, 0),
    };
    let online = sync().online;

    let on_logo_upload = move |event: FormEvent| {
        let Some(file) = event.files().first().cloned() else {
            return;
        };
        if uploading() {
            return;
        }
        uploading.set(true);
        let file_name = file.name();
        spawn(async move {
            if !http::is_server_reachable().await {
                message.set("Subir imágenes requiere conexión.".to_owned());
                uploading.set(false);
                return;
            }
            match file.read_bytes().await {
                Ok(bytes) => match api::upload_logo(file_name, bytes.to_vec()).await {
                    Ok(_) => {
                        status.set("Logo actualizado.".to_owned());
                        generation += 1;
                    }
                    Err(error) => message.set(error),
                },
                Err(_) => message.set("No se pudo leer el archivo.".to_owned()),
            }
            uploading.set(false);
        });
    };
    let on_library_upload = move |event: FormEvent| {
        let Some(file) = event.files().first().cloned() else {
            return;
        };
        if uploading() {
            return;
        }
        uploading.set(true);
        let file_name = file.name();
        spawn(async move {
            if !http::is_server_reachable().await {
                message.set("Subir imágenes requiere conexión.".to_owned());
                uploading.set(false);
                return;
            }
            match file.read_bytes().await {
                Ok(bytes) => match api::upload_asset(file_name, bytes.to_vec()).await {
                    Ok(_) => {
                        status.set("Imagen agregada a la biblioteca.".to_owned());
                        generation += 1;
                    }
                    Err(error) => message.set(error),
                },
                Err(_) => message.set("No se pudo leer el archivo.".to_owned()),
            }
            uploading.set(false);
        });
    };
    let on_library_delete = move |asset_id: String| {
        deleting.set(Some(asset_id.clone()));
        spawn(async move {
            match api::delete_asset(&asset_id).await {
                Ok(()) => {
                    status.set("Imagen eliminada.".to_owned());
                    generation += 1;
                }
                Err(error) => message.set(error),
            }
            deleting.set(None);
        });
    };

    rsx! {
        PageShell { id: "settings-page".to_owned(),
            PageHeader {
                title: "Clínica".to_owned(),
                subtitle: Some("Datos de la clínica, logo y biblioteca de imágenes.".to_owned()),
                ButtonLink {
                    to: Route::Settings {},
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Volver"
                }
            }
            if !message().is_empty() {
                ErrorText { text: message() }
            }
            if !status().is_empty() {
                HintText { text: status() }
            }
            SectionCard { title: "Datos de la clínica".to_owned(), description: None,
                FormGrid { columns: FormColumns::Two,
                    TextField {
                        label: "Nombre".to_owned(),
                        value: name(),
                        oninput: move |next| name.set(next),
                    }
                    TextField {
                        label: "Dirección".to_owned(),
                        value: address(),
                        oninput: move |next| address.set(next),
                    }
                    TextField {
                        label: "Teléfono".to_owned(),
                        value: phone(),
                        oninput: move |next| phone.set(next),
                    }
                    TextField {
                        label: "Zona horaria".to_owned(),
                        value: timezone(),
                        oninput: move |next| timezone.set(next),
                        placeholder: "America/Guayaquil".to_owned(),
                    }
                    TextField {
                        label: "Días de retención".to_owned(),
                        value: retention_days(),
                        oninput: move |next| retention_days.set(next),
                        input_type: "number".to_owned(),
                        inputmode: "numeric".to_owned(),
                        min: "1".to_owned(),
                    }
                    TextField {
                        label: "Plantilla del enlace LLM".to_owned(),
                        value: llm_url(),
                        oninput: move |next| llm_url.set(next),
                        placeholder: "https://chat.openai.com/?q=".to_owned(),
                        wide: true,
                    }
                }
                ActionRow {
                    Button {
                        variant: ButtonVariant::Primary,
                        disabled: saving(),
                        onclick: move |_| {
                            if saving() {
                                return;
                            }
                            let Ok(retention) = retention_days().trim().parse::<i32>() else {
                                message.set("La retención debe ser un número positivo de días.".to_owned());
                                return;
                            };
                            saving.set(true);
                            let value = name();
                            let street = address();
                            let telephone = phone();
                            let llm = llm_url();
                            let zone = timezone();
                            spawn(async move {
                                match api::update_clinic_settings(&value, &street, &telephone, &llm, &zone, retention).await {
                                    Ok(_) => {
                                        status.set("Datos de la clínica actualizados.".to_owned());
                                        generation += 1;
                                    }
                                    Err(error) => message.set(error),
                                }
                                saving.set(false);
                            });
                        },
                        if saving() { "Guardando..." } else { "Guardar datos" }
                    }
                }
            }
            SectionCard { title: "Logo".to_owned(), description: None,
                if let Some(url) = logo_url {
                    img { class: "ui-asset-preview", src: "{url}", alt: "Logo de la clínica" }
                } else {
                    HintText { text: "La clínica todavía no tiene logo.".to_owned() }
                }
                FileField {
                    label: "Subir logo (JPEG o PNG, máximo 10 MB)".to_owned(),
                    accept: "image/jpeg,image/png".to_owned(),
                    disabled: !online || uploading(),
                    hint: if !online {
                        Some("Subir imágenes requiere conexión.".to_owned())
                    } else {
                        None
                    },
                    on_change: on_logo_upload,
                }
            }
            SectionCard { title: "Biblioteca de imágenes".to_owned(), description: None,
                ImageLibrary {
                    assets: library_assets,
                    used,
                    limit,
                    uploading: uploading(),
                    deleting: deleting(),
                    online,
                    on_delete: on_library_delete,
                    on_upload: on_library_upload,
                }
            }
            SectionCard { title: "Exportación de datos".to_owned(), description: None,
                if let Some(retention_until) = clinic.as_ref().and_then(|value| value.server_retention_until.clone()) {
                    HintText { text: format!("Retención en servidor hasta: {retention_until}") }
                }
                if let Some(grace) = clinic.as_ref().and_then(|value| value.data_grace_ends_at.clone()) {
                    HintText { text: format!("Fin del período de gracia para exportación: {grace}") }
                }
                HintText { text: "Exporte los datos de la clínica (JSON: pacientes, recetas y medicamentos) antes de que finalice el período de gracia. La exportación queda registrada en la auditoría.".to_owned() }
                ActionRow {
                    if online {
                        LinkAction {
                            href: "/api/clinic/export".to_owned(),
                            variant: ButtonVariant::Secondary,
                            "Exportar datos (JSON)"
                        }
                    } else {
                        Button {
                            variant: ButtonVariant::Secondary,
                            disabled: true,
                            "Exportar datos (JSON)"
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn SettingsUsers() -> Element {
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let navigator = use_navigator();
    let mut users = use_signal(Vec::<api::UserRow>::new);
    let mut devices = use_signal(Vec::<api::DeviceRow>::new);
    let refresh = use_signal(|| 0);
    let mut message = use_signal(String::new);
    let busy = use_signal(|| None::<String>);
    let mut confirming = use_signal(|| None::<String>);

    use_effect(move || {
        let _ = refresh();
        if !checked() {
            return;
        }
        let Some(profile) = actor() else {
            navigator.replace(Route::AuthPage {});
            return;
        };
        if !profile.is_administrator() {
            return;
        }
        spawn(async move {
            match api::fetch_users().await {
                Ok(rows) => users.set(rows),
                Err(_) => {
                    message.set("No se pudieron cargar los usuarios y dispositivos.".to_owned())
                }
            }
            match api::fetch_devices().await {
                Ok(rows) => devices.set(rows),
                Err(_) => {
                    message.set("No se pudieron cargar los usuarios y dispositivos.".to_owned())
                }
            }
        });
    });

    let profile = actor();
    if !checked() {
        return rsx! {
            PageShell { id: "settings-page".to_owned(),
                LoadingState {}
            }
        };
    }
    if profile.is_none() {
        return rsx! {
            PageShell { id: "settings-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    }
    if !profile
        .as_ref()
        .is_some_and(|profile| profile.is_administrator())
    {
        return rsx! {
            PageShell { id: "settings-page".to_owned(),
                PageHeader {
                    title: "Usuarios y roles".to_owned(),
                    subtitle: Some("Asigna un rol o deshabilita el acceso de cada persona.".to_owned()),
                }
                Notice { tone: NoticeTone::Error,
                    p { strong { "Acceso denegado" } }
                    p { "Solo el administrador puede gestionar usuarios y roles." }
                }
                ButtonLink {
                    to: Route::SettingsProfile {},
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Ir a mi perfil"
                }
            }
        };
    }

    let rows = users();
    let device_rows = devices();
    rsx! {
        PageShell { id: "settings-page".to_owned(),
            PageHeader {
                title: "Usuarios y roles".to_owned(),
                subtitle: Some("Asigna un rol o deshabilita el acceso de cada persona.".to_owned()),
            }
            if !message().is_empty() {
                ErrorText { text: message() }
            }
            SectionCard { title: "Personal".to_owned(), description: None,
                if rows.is_empty() {
                    EmptyState {
                        title: "Sin usuarios".to_owned(),
                        description: "No hay usuarios para mostrar.".to_owned(),
                    }
                } else {
                    DataTable {
                        columns: vec![
                            "Persona".to_owned(),
                            "Correo".to_owned(),
                            "Alta".to_owned(),
                            "Estado".to_owned(),
                            "Rol".to_owned(),
                            "Acciones".to_owned(),
                        ],
                        caption: Some("Personal".to_owned()),
                        tbody {
                            for row in rows {
                                tr {
                                    key: "{row.profile_id}",
                                    td { "{row.display_name}" }
                                    td { "{row.email}" }
                                    td { "{format_date(&row.created_at)}" }
                                    td { AccountStatusBadge { status: row.status.clone() } }
                                    td {
                                        SelectField {
                                            label: "Rol".to_owned(),
                                            hide_label: true,
                                            disabled: busy().as_deref() == Some(format!("role:{}", row.profile_id).as_str()),
                                            hint: if busy().as_deref() == Some(format!("role:{}", row.profile_id).as_str()) { Some("Guardando rol...".to_owned()) } else { None },
                                            value: row.role.clone().unwrap_or_default(),
                                            onchange: {
                                                let profile_id = row.profile_id.clone();
                                                let mut refresh = refresh;
                                                let mut message = message;
                                                let mut busy = busy;
                                                move |value: String| {
                                                    if value.is_empty() {
                                                        return;
                                                    }
                                                    let profile_id = profile_id.clone();
                                                    busy.set(Some(format!("role:{profile_id}")));
                                                    spawn(async move {
                                                        match api::set_role(&profile_id, &value).await {
                                                            Ok(()) => refresh += 1,
                                                            Err(error) => message.set(error),
                                                        }
                                                        busy.set(None);
                                                    });
                                                }
                                            },
                                            option { value: "", disabled: true, "Sin rol" }
                                            option { value: "administrator", "Administrador" }
                                            option { value: "doctor", "Doctor" }
                                            option { value: "nursing", "Enfermería" }
                                            option { value: "secretary", "Secretaría" }
                                        }
                                    }
                                    td {
                                        div { class: "ui-actions",
                                            if row.role.is_some() {
                                                if confirming().as_deref() == Some(format!("remove:{}", row.profile_id).as_str()) {
                                                    ConfirmPanel {
                                                        message: "La persona pierde el acceso a esta clínica.".to_owned(),
                                                        confirm_label: "Confirmar eliminación".to_owned(),
                                                        cancel_label: "Cancelar".to_owned(),
                                                        busy: busy().as_deref() == Some(format!("remove:{}", row.profile_id).as_str()),
                                                        busy_label: "Quitando...".to_owned(),
                                                        on_cancel: move |_| confirming.set(None),
                                                        on_confirm: {
                                                            let profile_id = row.profile_id.clone();
                                                            let mut refresh = refresh;
                                                            let mut message = message;
                                                            let mut busy = busy;
                                                            let mut confirming = confirming;
                                                            move |_| {
                                                                let profile_id = profile_id.clone();
                                                                busy.set(Some(format!("remove:{profile_id}")));
                                                                spawn(async move {
                                                                    match api::remove_member(&profile_id).await {
                                                                        Ok(()) => refresh += 1,
                                                                        Err(error) => message.set(error),
                                                                    }
                                                                    busy.set(None);
                                                                    confirming.set(None);
                                                                });
                                                            }
                                                        },
                                                        span {}
                                                    }
                                                } else {
                                                    Button {
                                                        variant: ButtonVariant::Danger,
                                                        disabled: busy().as_deref() == Some(format!("remove:{}", row.profile_id).as_str()) || confirming().is_some(),
                                                        onclick: {
                                                            let profile_id = row.profile_id.clone();
                                                            let mut confirming = confirming;
                                                            move |_| confirming.set(Some(format!("remove:{profile_id}")))
                                                        },
                                                        "Quitar del equipo"
                                                    }
                                                }
                                            }
                                            if row.status == "active" {
                                                if confirming().as_deref() == Some(format!("disable:{}", row.profile_id).as_str()) {
                                                    ConfirmPanel {
                                                        message: "La cuenta no podrá iniciar sesión.".to_owned(),
                                                        confirm_label: "Confirmar deshabilitación".to_owned(),
                                                        cancel_label: "Cancelar".to_owned(),
                                                        busy: busy().as_deref() == Some(format!("disable:{}", row.profile_id).as_str()),
                                                        busy_label: "Deshabilitando...".to_owned(),
                                                        on_cancel: move |_| confirming.set(None),
                                                        on_confirm: {
                                                            let profile_id = row.profile_id.clone();
                                                            let mut refresh = refresh;
                                                            let mut message = message;
                                                            let mut busy = busy;
                                                            let mut confirming = confirming;
                                                            move |_| {
                                                                let profile_id = profile_id.clone();
                                                                busy.set(Some(format!("disable:{profile_id}")));
                                                                spawn(async move {
                                                                    match api::disable_profile(&profile_id, true).await {
                                                                        Ok(()) => refresh += 1,
                                                                        Err(error) => message.set(error),
                                                                    }
                                                                    busy.set(None);
                                                                    confirming.set(None);
                                                                });
                                                            }
                                                        },
                                                        span {}
                                                    }
                                                } else {
                                                    Button {
                                                        variant: ButtonVariant::Danger,
                                                        disabled: busy().as_deref() == Some(format!("disable:{}", row.profile_id).as_str()) || confirming().is_some(),
                                                        onclick: {
                                                            let profile_id = row.profile_id.clone();
                                                            let mut confirming = confirming;
                                                            move |_| confirming.set(Some(format!("disable:{profile_id}")))
                                                        },
                                                        "Deshabilitar"
                                                    }
                                                }
                                            } else {
                                                Button {
                                                    variant: ButtonVariant::Secondary,
                                                    disabled: busy().as_deref() == Some(format!("enable:{}", row.profile_id).as_str()),
                                                    onclick: {
                                                        let profile_id = row.profile_id.clone();
                                                        let mut refresh = refresh;
                                                        let mut message = message;
                                                        let mut busy = busy;
                                                        move |_| {
                                                            let profile_id = profile_id.clone();
                                                            busy.set(Some(format!("enable:{profile_id}")));
                                                            spawn(async move {
                                                                match api::disable_profile(&profile_id, false).await {
                                                                    Ok(()) => refresh += 1,
                                                                    Err(error) => message.set(error),
                                                                }
                                                                busy.set(None);
                                                            });
                                                        }
                                                    },
                                                    if busy().as_deref() == Some(format!("enable:{}", row.profile_id).as_str()) { "Habilitando..." } else { "Habilitar" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            SectionCard { title: "Dispositivos".to_owned(), description: Some("Equipos registrados y su último acceso.".to_owned()),
                if device_rows.is_empty() {
                    EmptyState {
                        title: "Sin dispositivos".to_owned(),
                        description: "No hay equipos registrados.".to_owned(),
                    }
                } else {
                    DataTable {
                        columns: vec![
                            "Equipo".to_owned(),
                            "Plataforma".to_owned(),
                            "Versión".to_owned(),
                            "Última conexión".to_owned(),
                            "Estado".to_owned(),
                            "Acciones".to_owned(),
                        ],
                        caption: Some("Dispositivos".to_owned()),
                        tbody {
                            for device in device_rows {
                                tr {
                                    key: "{device.id}",
                                    td { "{device.profile_name} · {device_name_label(&device)}" }
                                    td { "{platform_label(&device.platform)}" }
                                    td { "{device.app_version.clone().unwrap_or_else(|| \"—\".to_owned())}" }
                                    td { "{last_seen_label(device.last_seen_at.as_deref())}" }
                                    td { DeviceStatusBadge { revoked: device.revoked_at.is_some() } }
                                    td {
                                        if device.revoked_at.is_none() {
                                            if confirming().as_deref() == Some(format!("revoke:{}", device.id).as_str()) {
                                                ConfirmPanel {
                                                    message: "El dispositivo perderá su sesión.".to_owned(),
                                                    confirm_label: "Confirmar revocación".to_owned(),
                                                    cancel_label: "Cancelar".to_owned(),
                                                    busy: busy().as_deref() == Some(format!("revoke:{}", device.id).as_str()),
                                                    busy_label: "Revocando...".to_owned(),
                                                    on_cancel: move |_| confirming.set(None),
                                                    on_confirm: {
                                                        let device_id = device.id.clone();
                                                        let mut refresh = refresh;
                                                        let mut message = message;
                                                        let mut busy = busy;
                                                        let mut confirming = confirming;
                                                        move |_| {
                                                            let device_id = device_id.clone();
                                                            busy.set(Some(format!("revoke:{device_id}")));
                                                            spawn(async move {
                                                                match api::revoke_device(&device_id).await {
                                                                    Ok(()) => refresh += 1,
                                                                    Err(error) => message.set(error),
                                                                }
                                                                busy.set(None);
                                                                confirming.set(None);
                                                            });
                                                        }
                                                    },
                                                    span {}
                                                }
                                            } else {
                                                Button {
                                                    variant: ButtonVariant::Danger,
                                                    disabled: busy().as_deref() == Some(format!("revoke:{}", device.id).as_str()) || confirming().is_some(),
                                                    onclick: {
                                                        let device_id = device.id.clone();
                                                        let mut confirming = confirming;
                                                        move |_| confirming.set(Some(format!("revoke:{device_id}")))
                                                    },
                                                    "Revocar"
                                                }
                                            }
                                        } else {
                                            "—"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn SettingsProfile() -> Element {
    let mut actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let navigator = use_navigator();
    let mut initialized = use_signal(|| false);
    let mut display_name = use_signal(String::new);
    let mut specialty = use_signal(String::new);
    let mut license_no = use_signal(String::new);
    let mut national_id = use_signal(String::new);
    let mut phone = use_signal(String::new);
    let mut email = use_signal(String::new);
    let mut message = use_signal(String::new);
    let mut saving = use_signal(|| false);
    let mut mfa_enabled = use_signal(|| false);
    let mut mfa_message = use_signal(String::new);
    let mut mfa_codes = use_signal(Vec::<String>::new);
    let mut current_password = use_signal(String::new);
    let mut new_password = use_signal(String::new);
    let mut password_message = use_signal(String::new);
    let mut mfa_busy = use_signal(String::new);
    let mut password_busy = use_signal(|| false);
    let mut message_error = use_signal(|| false);
    let mut mfa_message_error = use_signal(|| false);
    let mut password_message_error = use_signal(|| false);

    use_effect(move || {
        if initialized() {
            return;
        }
        if !checked() {
            return;
        }
        let Some(profile) = actor() else {
            navigator.replace(Route::AuthPage {});
            return;
        };
        display_name.set(profile.profile.display_name);
        if let Some(doctor) = profile.doctor {
            specialty.set(doctor.specialty.unwrap_or_default());
            license_no.set(doctor.license_no.unwrap_or_default());
            national_id.set(doctor.national_id.unwrap_or_default());
            phone.set(doctor.phone.unwrap_or_default());
            email.set(doctor.email.unwrap_or_default());
        }
        spawn(async move {
            if let Ok(enabled) = auth::mfa_status().await {
                mfa_enabled.set(enabled);
            }
        });
        initialized.set(true);
    });

    let current = actor();
    if !checked() {
        return rsx! {
            PageShell { id: "settings-page".to_owned(),
                LoadingState {}
            }
        };
    }
    let Some(profile) = current else {
        return rsx! {
            PageShell { id: "settings-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    let is_doctor = profile.is_doctor();
    let is_admin = profile.is_administrator();
    let subtitle = match profile.clinic {
        Some(clinic) => format!(
            "Clínica: {} · Rol: {}",
            clinic.name,
            role_label(profile.role.as_deref())
        ),
        None => "Sin clínica asignada. Un administrador debe asignarte un rol.".to_string(),
    };

    rsx! {
        PageShell { id: "settings-page".to_owned(),
            PageHeader {
                title: "Mi perfil".to_owned(),
                subtitle: Some(subtitle),
            }
            SectionCard { title: "Datos del perfil".to_owned(), description: None,
                FormGrid { columns: FormColumns::Two,
                    TextField {
                        label: "Nombre visible".to_owned(),
                        value: display_name(),
                        oninput: move |next| display_name.set(next),
                    }
                    if is_doctor {
                        TextField {
                            label: "Especialidad".to_owned(),
                            value: specialty(),
                            oninput: move |next| specialty.set(next),
                        }
                        TextField {
                            label: "Número de licencia".to_owned(),
                            value: license_no(),
                            oninput: move |next| license_no.set(next),
                        }
                        TextField {
                            label: "Cédula".to_owned(),
                            value: national_id(),
                            oninput: move |next| national_id.set(next),
                        }
                        TextField {
                            label: "Teléfono".to_owned(),
                            value: phone(),
                            oninput: move |next| phone.set(next),
                        }
                        TextField {
                            label: "Correo".to_owned(),
                            value: email(),
                            oninput: move |next| email.set(next),
                            input_type: "email".to_owned(),
                        }
                    }
                }
                if !message().is_empty() {
                    if message_error() {
                        ErrorText { text: message() }
                    } else {
                        HintText { text: message() }
                    }
                }
                ActionRow {
                    Button {
                        variant: ButtonVariant::Primary,
                        disabled: saving(),
                        onclick: move |_| {
                            if saving() {
                                return;
                            }
                            saving.set(true);
                            message.set(String::new());
                            spawn(async move {
                                let result = api::update_profile(
                                    &display_name(),
                                    &specialty(),
                                    &license_no(),
                                    &national_id(),
                                    &phone(),
                                    &email(),
                                )
                                .await;
                                saving.set(false);
                                match result {
                                    Ok(updated) => {
                                        actor.set(Some(updated));
                                        message.set("Perfil guardado.".to_string());
                                        message_error.set(false);
                                    }
                                    Err(error) => {
                                        message.set(error);
                                        message_error.set(true);
                                    }
                                }
                            });
                        },
                        if saving() { "Guardando..." } else { "Guardar" }
                    }
                }
            }
            div { class: "ui-columns",
                if is_doctor || is_admin {
                    SectionCard { title: "Verificación en dos pasos".to_owned(), description: None,
                        HintText {
                            text: if mfa_enabled() {
                                "Activada. Es obligatoria para tu rol y se pedirá el código en cada inicio de sesión.".to_owned()
                            } else {
                                "Obligatoria para tu rol. Cierra sesión y vuelve a entrar para configurarla antes de usar la aplicación.".to_owned()
                            }
                        }
                        if mfa_enabled() {
                            HintText { text: "Los códigos de recuperación permiten volver a entrar si pierdes el autenticador. Regenerarlos invalida todos los códigos anteriores.".to_owned() }
                            if !mfa_codes().is_empty() {
                                pre { class: "ui-break",
                                    for code in mfa_codes() {
                                        "{code}\n"
                                    }
                                }
                                HintText { text: "Se muestran una sola vez. Guárdalos sin conexión y no los compartas.".to_owned() }
                            }
                            ActionRow {
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    disabled: mfa_busy() == "codes",
                                    onclick: move |_| {
                                        if mfa_busy() == "codes" {
                                            return;
                                        }
                                        mfa_busy.set("codes".to_string());
                                        spawn(async move {
                                            match auth::regenerate_recovery_codes().await {
                                                Ok(codes) => {
                                                    mfa_codes.set(codes);
                                                    mfa_message.set("Nuevos códigos de recuperación generados.".to_string());
                                                    mfa_message_error.set(false);
                                                }
                                                Err(error) => {
                                                    mfa_message.set(error);
                                                    mfa_message_error.set(true);
                                                }
                                            }
                                            mfa_busy.set(String::new());
                                        });
                                    },
                                    if mfa_busy() == "codes" { "Generando..." } else { "Regenerar códigos de recuperación" }
                                }
                            }
                        }
                        if !mfa_message().is_empty() {
                            if mfa_message_error() {
                                ErrorText { text: mfa_message() }
                            } else {
                                HintText { text: mfa_message() }
                            }
                        }
                    }
                }
                SectionCard { title: "Cambiar contraseña".to_owned(), description: None,
                    HintText { text: "Al cambiarla se invalidan las demás sesiones.".to_owned() }
                    FormGrid { columns: FormColumns::Two,
                        TextField {
                            label: "Contraseña actual".to_owned(),
                            value: current_password(),
                            oninput: move |next| current_password.set(next),
                            input_type: "password".to_owned(),
                            autocomplete: "current-password".to_owned(),
                        }
                        TextField {
                            label: "Nueva contraseña".to_owned(),
                            value: new_password(),
                            oninput: move |next| new_password.set(next),
                            input_type: "password".to_owned(),
                            autocomplete: "new-password".to_owned(),
                        }
                    }
                    ActionRow {
                        Button {
                            variant: ButtonVariant::Secondary,
                            disabled: current_password().is_empty() || new_password().is_empty() || password_busy(),
                            onclick: move |_| {
                                if current_password().is_empty() || new_password().is_empty() || password_busy() {
                                    return;
                                }
                                password_busy.set(true);
                                spawn(async move {
                                    match auth::change_password(&current_password(), &new_password()).await {
                                        Ok(_) => {
                                            current_password.set(String::new());
                                            new_password.set(String::new());
                                            password_message.set("Contraseña cambiada. Sesión renovada.".to_string());
                                            password_message_error.set(false);
                                        }
                                        Err(error) => {
                                            password_message.set(error);
                                            password_message_error.set(true);
                                        }
                                    }
                                    password_busy.set(false);
                                });
                            },
                            if password_busy() { "Cambiando..." } else { "Cambiar contraseña" }
                        }
                    }
                    if !password_message().is_empty() {
                        if password_message_error() {
                            ErrorText { text: password_message() }
                        } else {
                            HintText { text: password_message() }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Audit() -> Element {
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let navigator = use_navigator();
    let mut action = use_signal(String::new);
    let mut entity = use_signal(String::new);
    let mut q = use_signal(String::new);
    let mut rows = use_signal(Vec::<api::AuditRow>::new);
    let mut message = use_signal(String::new);
    let mut generation = use_signal(|| 0_u32);
    let mut loaded = use_signal(|| false);

    use_effect(move || {
        let _ = generation();
        if !checked() {
            return;
        }
        match actor() {
            None => {
                navigator.replace(Route::AuthPage {});
                return;
            }
            Some(profile) if !profile.is_administrator() => {
                return;
            }
            _ => {}
        }
        let action_value = action();
        let entity_value = entity();
        let q_value = q();
        loaded.set(false);
        spawn(async move {
            match api::fetch_audit(&action_value, &entity_value, &q_value).await {
                Ok(found) => {
                    message.set(String::new());
                    rows.set(found);
                }
                Err(error) => message.set(if error.is_empty() {
                    "No se pudo cargar la auditoría.".to_owned()
                } else {
                    error
                }),
            }
            loaded.set(true);
        });
    });

    if !checked() || actor().is_none() {
        return rsx! {
            PageShell { id: "audit-page".to_owned(),
                LoadingState {}
            }
        };
    }
    let is_admin = actor().is_some_and(|profile| profile.is_administrator());
    if !is_admin {
        return rsx! {
            PageShell { id: "audit-page".to_owned(),
                Notice { tone: NoticeTone::Error,
                    h1 { "Acceso denegado" }
                    p { "Solo el administrador puede ver la auditoría." }
                }
            }
        };
    }

    rsx! {
        PageShell { id: "audit-page".to_owned(),
            PageHeader {
                title: "Auditoría".to_owned(),
                subtitle: Some("Registro de solo anexación con retención de 5 años. Filtra por acción, entidad o texto.".to_owned()),
            }
            FilterBar {
                TextField {
                    label: "Acción".to_owned(),
                    value: action(),
                    oninput: move |next| action.set(next),
                    placeholder: "Acción (p. ej. sensitive_read)".to_owned(),
                }
                TextField {
                    label: "Entidad".to_owned(),
                    value: entity(),
                    oninput: move |next| entity.set(next),
                    placeholder: "Entidad (p. ej. patient)".to_owned(),
                }
                TextField {
                    label: "Buscar".to_owned(),
                    value: q(),
                    oninput: move |next| q.set(next),
                    placeholder: "Buscar en entidad o metadatos".to_owned(),
                }
                Button {
                    variant: ButtonVariant::Primary,
                    disabled: !loaded(),
                    onclick: move |_| generation.set(generation() + 1),
                    if !loaded() { "Filtrando..." } else { "Filtrar" }
                }
            }
            if !message().is_empty() {
                ErrorText { text: message() }
            }
            if !loaded() {
                LoadingState {}
            } else if rows().is_empty() {
                EmptyState {
                    title: "Sin eventos".to_owned(),
                    description: "No hay eventos para estos filtros.".to_owned(),
                }
            } else {
                DataTable {
                    columns: vec![
                        "Fecha".to_owned(),
                        "Actor".to_owned(),
                        "Acción".to_owned(),
                        "Entidad".to_owned(),
                        "ID entidad".to_owned(),
                        "Metadatos".to_owned(),
                    ],
                    caption: Some("Eventos de auditoría".to_owned()),
                    tbody {
                        for row in rows() {
                            tr {
                                key: "{row.id}",
                                td { "{format_timestamp(&row.at)}" }
                                td { "{row.actor_name.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| row.actor_id.clone().filter(|id| !id.is_empty()).unwrap_or_else(|| char::from_u32(0x2014).unwrap().to_string()))}" }
                                td { "{row.action}" }
                                td { "{row.entity}" }
                                td { "{row.entity_id}" }
                                td { code { class: "ui-mono", "{row.metadata}" } }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Patients() -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let navigator = use_navigator();
    let mut query = use_signal(String::new);
    let mut patients = use_signal(Vec::<api::Patient>::new);
    let mut message = use_signal(String::new);
    let mut loaded = use_signal(|| false);

    use_effect(move || {
        if !checked() {
            return;
        }
        if user().is_none() {
            navigator.replace(Route::AuthPage {});
            return;
        }
        let Some(profile) = actor() else {
            return;
        };
        if !profile.can_read_patients() {
            return;
        }
        let term = query();
        spawn(async move {
            match api::fetch_patients(&term).await {
                Ok(found) => {
                    message.set(String::new());
                    patients.set(found);
                }
                Err(error) => {
                    message.set(error);
                    #[cfg(feature = "desktop")]
                    if let Ok(mut conn) = desktop_local::open_local_db() {
                        if let Ok(found) = desktop_local::list_patients(&mut conn) {
                            let mut mapped = Vec::new();
                            for value in found {
                                if let Ok(patient) = serde_json::from_value::<api::Patient>(value) {
                                    mapped.push(patient);
                                }
                            }
                            patients.set(mapped);
                        }
                    }
                }
            }
            loaded.set(true);
        });
    });

    if !checked() {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                LoadingState {}
            }
        };
    }
    let Some(profile) = actor() else {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    if !profile.can_read_patients() {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                PageHeader {
                    title: "Acceso denegado".to_owned(),
                    subtitle: Some("Necesitas un rol en la clínica para consultar pacientes.".to_owned()),
                }
            }
        };
    }
    let empty_description = if query().trim().is_empty() {
        String::new()
    } else {
        "No hay pacientes para esta búsqueda.".to_owned()
    };

    rsx! {
        PageShell { id: "patients-page".to_owned(),
            PageHeader {
                title: "Pacientes".to_owned(),
                subtitle: Some("Busca por nombre o cédula dentro de tu clínica.".to_owned()),
                if profile.can_write_patients() {
                    ButtonLink {
                        to: Route::PatientNew {},
                        variant: ButtonVariant::Primary,
                        active_class: None,
                        extra_class: String::new(),
                        "Nuevo paciente"
                    }
                }
            }
            SearchField {
                label: "Buscar paciente".to_owned(),
                placeholder: "Nombre o cédula".to_owned(),
                value: query(),
                oninput: move |next| query.set(next),
                wide: true,
            }
            if !message().is_empty() {
                ErrorText { text: "No se pudieron cargar los pacientes.".to_owned() }
            }
            if !loaded() {
                LoadingState { label: "Cargando pacientes...".to_owned() }
            } else if patients().is_empty() {
                EmptyState {
                    title: "Sin pacientes".to_owned(),
                    description: empty_description,
                }
            } else {
                div { class: "ui-list",
                    for patient in patients() {
                        ListRow {
                            key: "{patient.id}",
                            title: patient.full_name.clone(),
                            meta: vec![
                                format!("Cédula: {}", patient.national_id.clone().unwrap_or_else(|| "—".to_owned())),
                                format!("Nacimiento: {}", patient.birth_date.as_deref().map(format_date).unwrap_or_else(|| "—".to_owned())),
                            ],
                            badge: None,
                            ButtonLink {
                                to: Route::PatientDetail { id: patient.id.clone() },
                                variant: ButtonVariant::Secondary,
                                active_class: None,
                                extra_class: String::new(),
                                "Ver ficha"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn submit_new_patient(
    mut saving: Signal<bool>,
    mut message: Signal<String>,
    mut warning_ids: Signal<Vec<String>>,
    navigator: Navigator,
    sync: Signal<SyncStatus>,
    form: api::PatientForm,
    confirm: bool,
    profile: Me,
) {
    let _ = &profile;
    let _ = &sync;
    if saving() {
        return;
    }
    if form.full_name.trim().is_empty() {
        message.set("Ingresa el nombre del paciente.".to_string());
        return;
    }
    if !form.birth_date.is_empty() && !valid_birth_date(&form.birth_date) {
        message.set("Ingresa una fecha de nacimiento válida.".to_string());
        return;
    }
    saving.set(true);
    message.set(String::new());
    spawn(async move {
        if !http::is_server_reachable().await {
            #[cfg(feature = "desktop")]
            {
                saving.set(false);
                match desktop_local::open_local_db().and_then(|mut conn| {
                    desktop_local::create_local_patient(
                        &mut conn,
                        &serde_json::json!({
                            "clinicId": profile.clinic.as_ref().map(|clinic| clinic.id.clone()).unwrap_or_default(),
                            "fullName": form.full_name,
                            "nationalId": form.national_id,
                            "birthDate": form.birth_date,
                            "sex": form.sex,
                            "phone": form.phone,
                            "notes": form.notes,
                        }),
                        &profile.profile.id,
                    )
                }) {
                    Ok(created) => {
                        let mut sync = sync;
                        sync.set(probe_sync_status().await);
                        navigator.push(Route::PatientDetail { id: created.id });
                    }
                    Err(error) => message.set(error),
                }
                return;
            }
        }
        match api::create_patient(&form, confirm).await {
            Ok(api::PatientCreateOutcome::Created(patient)) => {
                saving.set(false);
                navigator.push(Route::PatientDetail { id: patient.id });
            }
            Ok(api::PatientCreateOutcome::LikelyDuplicate(ids)) => {
                saving.set(false);
                warning_ids.set(ids);
            }
            Err(error) => {
                saving.set(false);
                message.set(error);
            }
        }
    });
}

#[component]
fn PatientNew() -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let sync = use_context::<Signal<SyncStatus>>();
    let navigator = use_navigator();
    let mut full_name = use_signal(String::new);
    let mut national_id = use_signal(String::new);
    let mut birth_date = use_signal(String::new);
    let mut sex = use_signal(String::new);
    let mut phone = use_signal(String::new);
    let mut notes = use_signal(String::new);
    let mut medical_record_no = use_signal(String::new);
    let mut allergies = use_signal(String::new);
    let warning_ids = use_signal(Vec::<String>::new);
    let message = use_signal(String::new);
    let saving = use_signal(|| false);

    use_effect(move || {
        if checked() && user().is_none() {
            navigator.replace(Route::AuthPage {});
        }
    });

    if !checked() {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                LoadingState {}
            }
        };
    }
    let Some(profile) = actor() else {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    if !profile.can_write_patients() {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                PageHeader {
                    title: "Nuevo paciente".to_owned(),
                    subtitle: Some("Los datos se guardan en la clínica actual.".to_owned()),
                    ButtonLink {
                        to: Route::Patients {},
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: String::new(),
                        "Cancelar"
                    }
                }
                Notice { tone: NoticeTone::Error,
                    p { strong { "Acceso denegado" } }
                    p { "Solo doctor, enfermería y secretaría pueden crear pacientes." }
                }
                ButtonLink {
                    to: Route::Patients {},
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Volver a pacientes"
                }
            }
        };
    }

    let form = move || api::PatientForm {
        full_name: full_name(),
        national_id: national_id(),
        birth_date: birth_date(),
        sex: sex(),
        phone: phone(),
        notes: notes(),
        medical_record_no: medical_record_no(),
        allergies: allergies(),
    };

    let profile_for_duplicate = profile.clone();

    rsx! {
        PageShell { id: "patients-page".to_owned(),
            PageHeader {
                title: "Nuevo paciente".to_owned(),
                subtitle: Some("Los datos se guardan en la clínica actual.".to_owned()),
                ButtonLink {
                    to: Route::Patients {},
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Cancelar"
                }
            }
            Card {
                FormGrid { columns: FormColumns::Two,
                    TextField {
                        label: "Nombres y apellidos".to_owned(),
                        value: full_name(),
                        oninput: move |next| full_name.set(next),
                        placeholder: String::new(),
                        hint: None,
                        error: None,
                        autocomplete: "name".to_owned(),
                        spellcheck: true,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: None,
                        max: None,
                        step: None,
                        wide: true,
                        hide_label: false,
                    }
                    TextField {
                        label: "Cédula".to_owned(),
                        value: national_id(),
                        oninput: move |next| national_id.set(next),
                        placeholder: String::new(),
                        hint: None,
                        error: None,
                        autocomplete: "off".to_owned(),
                        spellcheck: false,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: None,
                        max: None,
                        step: None,
                        wide: false,
                        hide_label: false,
                    }
                    TextField {
                        label: "Fecha de nacimiento".to_owned(),
                        value: birth_date(),
                        oninput: move |next| birth_date.set(next),
                        input_type: "date".to_owned(),
                        placeholder: String::new(),
                        hint: None,
                        error: None,
                        autocomplete: "bday".to_owned(),
                        spellcheck: false,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: None,
                        max: None,
                        step: Some("1".to_owned()),
                        wide: false,
                        hide_label: false,
                    }
                    SelectField {
                        label: "Sexo".to_owned(),
                        value: sex(),
                        onchange: move |next| sex.set(next),
                        wide: false,
                        hint: None,
                        error: None,
                        disabled: false,
                        hide_label: false,
                        option { value: "", "Sin especificar" }
                        option { value: "female", "Femenino" }
                        option { value: "male", "Masculino" }
                        option { value: "other", "Otro" }
                        option { value: "unspecified", "Prefiere no decir" }
                    }
                    TextField {
                        label: "Teléfono".to_owned(),
                        value: phone(),
                        oninput: move |next| phone.set(next),
                        input_type: "tel".to_owned(),
                        placeholder: String::new(),
                        hint: None,
                        error: None,
                        autocomplete: "tel".to_owned(),
                        spellcheck: false,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: None,
                        max: None,
                        step: None,
                        wide: false,
                        hide_label: false,
                    }
                    TextField {
                        label: "Historia clínica (HCL)".to_owned(),
                        value: medical_record_no(),
                        oninput: move |next| medical_record_no.set(next),
                        placeholder: String::new(),
                        hint: None,
                        error: None,
                        autocomplete: "off".to_owned(),
                        spellcheck: false,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: None,
                        max: None,
                        step: None,
                        wide: false,
                        hide_label: false,
                    }
                    TextAreaField {
                        label: "Alergias".to_owned(),
                        value: allergies(),
                        oninput: move |next| allergies.set(next),
                        placeholder: String::new(),
                        wide: true,
                        hint: None,
                        error: None,
                        required: false,
                        disabled: false,
                        readonly: false,
                        hide_label: false,
                        rows: None,
                    }
                    TextAreaField {
                        label: "Notas".to_owned(),
                        value: notes(),
                        oninput: move |next| notes.set(next),
                        placeholder: String::new(),
                        wide: true,
                        hint: None,
                        error: None,
                        required: false,
                        disabled: false,
                        readonly: false,
                        hide_label: false,
                        rows: None,
                    }
                }
            }
            if !warning_ids().is_empty() {
                Notice { tone: NoticeTone::Warning,
                    div {
                        p { strong { "Posible paciente duplicado" } }
                        p { "Ya existe un paciente con un nombre similar en esta clínica." }
                        for duplicate_id in warning_ids() {
                            ButtonLink {
                                to: Route::PatientDetail { id: duplicate_id },
                                variant: ButtonVariant::Secondary,
                                active_class: None,
                                extra_class: String::new(),
                                "Ver ficha"
                            }
                        }
                        Button {
                            variant: ButtonVariant::Danger,
                            disabled: saving(),
                            onclick: move |_| {
                                submit_new_patient(
                                    saving,
                                    message,
                                    warning_ids,
                                    navigator,
                                    sync,
                                    form(),
                                    true,
                                    profile_for_duplicate.clone(),
                                );
                            },
                            "Crear de todas formas"
                        }
                    }
                }
            }
            if !message().is_empty() {
                ErrorText { text: message() }
            }
            ActionRow {
                Button {
                    variant: ButtonVariant::Primary,
                    disabled: saving(),
                    loading: saving(),
                    onclick: move |_| {
                        submit_new_patient(
                            saving,
                            message,
                            warning_ids,
                            navigator,
                            sync,
                            form(),
                            false,
                            profile.clone(),
                        );
                    },
                    if saving() {
                        "Guardando..."
                    } else {
                        "Guardar paciente"
                    }
                }
            }
        }
    }
}

#[component]
fn PatientDetail(id: String) -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let navigator = use_navigator();
    let mut patient = use_signal(|| None::<api::Patient>);
    let mut message = use_signal(String::new);
    let mut confirm_delete = use_signal(|| false);
    let mut deleting = use_signal(|| false);
    let mut history = use_signal(Vec::<api::Prescription>::new);
    let mut history_message = use_signal(String::new);
    let mut history_loaded = use_signal(|| false);
    let load_id = id.clone();

    use_effect(move || {
        if !checked() {
            return;
        }
        if user().is_none() {
            navigator.replace(Route::AuthPage {});
            return;
        }
        if actor().is_none() {
            return;
        }
        let load_id = load_id.clone();
        let history_id = load_id.clone();
        spawn(async move {
            match api::fetch_patient(&load_id).await {
                Ok(found) => patient.set(Some(found)),
                Err(_error) => {
                    #[cfg(feature = "desktop")]
                    if let Ok(mut conn) = desktop_local::open_local_db() {
                        if let Ok(found) = desktop_local::list_patients(&mut conn) {
                            for value in found {
                                if value.get("id").and_then(Value::as_str) == Some(load_id.as_str())
                                {
                                    if let Ok(mapped) =
                                        serde_json::from_value::<api::Patient>(value)
                                    {
                                        patient.set(Some(mapped));
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    message.set("No se pudo cargar la ficha del paciente.".to_string());
                }
            }
            match api::fetch_prescriptions(&history_id, "", "").await {
                Ok(found) => {
                    history.set(found);
                    history_message.set(String::new());
                }
                Err(_error) => {
                    #[cfg(feature = "desktop")]
                    if let Ok(mut conn) = open_cache_for_network_error(&_error).await {
                        if let Ok(found) = desktop_local::list_prescriptions(&mut conn, "") {
                            let mut mapped = Vec::new();
                            for value in found {
                                if value.get("patientId").and_then(Value::as_str)
                                    == Some(history_id.as_str())
                                {
                                    if let Ok(prescription) =
                                        serde_json::from_value::<api::Prescription>(value)
                                    {
                                        mapped.push(prescription);
                                    }
                                }
                            }
                            history.set(mapped);
                        }
                    }
                    history_message.set("No se pudieron cargar las recetas.".to_string());
                }
            }
            history_loaded.set(true);
        });
    });

    if !checked() {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                LoadingState {}
            }
        };
    }
    let Some(profile) = actor() else {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    if !profile.can_read_patients() {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                PageHeader {
                    title: "Acceso denegado".to_owned(),
                    subtitle: Some("No tienes permiso para ver esta ficha.".to_owned()),
                }
            }
        };
    }
    let Some(patient) = patient() else {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                if message().is_empty() {
                    LoadingState {}
                } else {
                    ErrorText { text: message() }
                    ButtonLink {
                        to: Route::Patients {},
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: String::new(),
                        "Volver a pacientes"
                    }
                }
            }
        };
    };

    rsx! {
        PageShell { id: "patients-page".to_owned(),
            PageHeader {
                title: patient.full_name.clone(),
                subtitle: Some("Ficha del paciente".to_owned()),
                if profile.can_write_patients() {
                    ButtonLink {
                        to: Route::PatientEdit { id: patient.id.clone() },
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: String::new(),
                        "Editar"
                    }
                } else {
                    Badge { tone: BadgeTone::Neutral, "Solo lectura" }
                }
                if profile.can_create_prescriptions() {
                    ButtonLink {
                        to: Route::PrescriptionNew {
                            patient_id: Some(patient.id.clone()),
                            template_id: None,
                        },
                        variant: ButtonVariant::Primary,
                        active_class: None,
                        extra_class: String::new(),
                        "Nueva receta"
                    }
                }
            }
            if !message().is_empty() {
                ErrorText { text: message() }
            }
            Card {
                DetailGrid {
                    DetailItem {
                        label: "Cédula".to_owned(),
                        "{patient.national_id.clone().unwrap_or_else(|| \"—\".to_owned())}"
                    }
                    DetailItem { label: "Fecha de nacimiento".to_owned(), "{optional_date(patient.birth_date.as_deref())}" }
                    DetailItem { label: "Sexo".to_owned(), "{sex_label(patient.sex.as_deref())}" }
                    DetailItem {
                        label: "Teléfono".to_owned(),
                        "{patient.phone.clone().unwrap_or_else(|| \"—\".to_owned())}"
                    }
                    DetailItem {
                        label: "Notas".to_owned(),
                        wide: true,
                        "{patient.notes.clone().unwrap_or_else(|| \"—\".to_owned())}"
                    }
                }
            }
            SectionCard { title: "Historial de recetas".to_owned(), description: None,
                if !history_loaded() {
                    LoadingState { label: "Cargando recetas...".to_owned() }
                }
                if history_loaded() && !history_message().is_empty() {
                    ErrorText { text: history_message() }
                }
                if history_loaded() && history().is_empty() && history_message().is_empty() {
                    EmptyState {
                        title: "Sin recetas".to_owned(),
                        description: "Este paciente todavía no tiene recetas.".to_owned(),
                    }
                }
                if history_loaded() && !history().is_empty() {
                    div { class: "ui-list",
                        for row in history() {
                            ListRow {
                                key: "{row.id}",
                                title: row.patient_name.clone(),
                                meta: {
                                    let mut parts = vec![
                                        prescription_status_label(&row.status).to_owned(),
                                        format_date(&row.created_at),
                                    ];
                                    if let Some(number) = row.rx_number {
                                        parts.push(format!("No. {number}"));
                                    }
                                    parts
                                },
                                badge: Some(rsx! {
                                    PrescriptionStatusBadge { status: row.status.clone() }
                                }),
                                ButtonLink {
                                    to: Route::PrescriptionDetail { id: row.id.clone() },
                                    variant: ButtonVariant::Secondary,
                                    active_class: None,
                                    extra_class: String::new(),
                                    "Abrir"
                                }
                            }
                        }
                    }
                }
            }
            if confirm_delete() {
                ConfirmPanel {
                    message: "¿Eliminar este paciente? La ficha se oculta de la búsqueda y queda registrada en auditoría.".to_owned(),
                    confirm_label: "Confirmar eliminación".to_owned(),
                    cancel_label: "Cancelar".to_owned(),
                    busy: deleting(),
                    busy_label: "Eliminando...".to_owned(),
                    on_cancel: move |_| confirm_delete.set(false),
                    on_confirm: move |_| {
                        if deleting() {
                            return;
                        }
                        deleting.set(true);
                        let patient_id = patient.id.clone();
                        spawn(async move {
                            match api::delete_patient(&patient_id).await {
                                Ok(()) => {
                                    navigator.push(Route::Patients {});
                                }
                                Err(_error) => {
                                    deleting.set(false);
                                    message.set("No se pudo eliminar el paciente.".to_string());
                                }
                            }
                        });
                    },
                    span {}
                }
            } else if profile.can_write_patients() {
                ActionRow {
                    Button {
                        variant: ButtonVariant::Danger,
                        onclick: move |_| confirm_delete.set(true),
                        "Eliminar paciente"
                    }
                }
            }
            ActionRow {
                ButtonLink {
                    to: Route::Patients {},
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Volver a pacientes"
                }
            }
        }
    }
}

fn submit_edit_patient(
    mut saving: Signal<bool>,
    mut message: Signal<String>,
    navigator: Navigator,
    patient_id: String,
    form: api::PatientForm,
    profile: Me,
    sync: Signal<SyncStatus>,
) {
    if saving() {
        return;
    }
    if form.full_name.trim().is_empty() {
        message.set("Ingresa el nombre del paciente.".to_string());
        return;
    }
    if !form.birth_date.is_empty() && !valid_birth_date(&form.birth_date) {
        message.set("Ingresa una fecha de nacimiento válida.".to_string());
        return;
    }
    saving.set(true);
    message.set(String::new());
    spawn(async move {
        match update_patient_dispatch(&patient_id, &form, Some(profile)).await {
            Ok(patient) => {
                saving.set(false);
                let mut sync = sync;
                sync.set(probe_sync_status().await);
                navigator.push(Route::PatientDetail { id: patient.id });
            }
            Err(error) => {
                saving.set(false);
                message.set(error);
            }
        }
    });
}

#[component]
fn PatientEdit(id: String) -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let sync = use_context::<Signal<SyncStatus>>();
    let navigator = use_navigator();
    let mut full_name = use_signal(String::new);
    let mut national_id = use_signal(String::new);
    let mut birth_date = use_signal(String::new);
    let mut sex = use_signal(String::new);
    let mut phone = use_signal(String::new);
    let mut notes = use_signal(String::new);
    let mut medical_record_no = use_signal(String::new);
    let mut allergies = use_signal(String::new);
    let mut message = use_signal(String::new);
    let saving = use_signal(|| false);
    let mut initialized = use_signal(|| false);
    let patient_id = id.clone();

    use_effect({
        let patient_id = patient_id.clone();
        move || {
            if initialized() || !checked() {
                return;
            }
            if user().is_none() {
                navigator.replace(Route::AuthPage {});
                return;
            }
            let patient_id = patient_id.clone();
            spawn(async move {
                match api::fetch_patient(&patient_id).await {
                    Ok(patient) => {
                        full_name.set(patient.full_name);
                        national_id.set(patient.national_id.unwrap_or_default());
                        birth_date.set(patient.birth_date.unwrap_or_default());
                        sex.set(patient.sex.unwrap_or_default());
                        phone.set(patient.phone.unwrap_or_default());
                        notes.set(patient.notes.unwrap_or_default());
                        medical_record_no.set(patient.medical_record_no.unwrap_or_default());
                        allergies.set(patient.allergies.unwrap_or_default());
                        initialized.set(true);
                    }
                    Err(_error) => {
                        #[cfg(feature = "desktop")]
                        if let Ok(mut conn) = desktop_local::open_local_db() {
                            if let Ok(found) = desktop_local::list_patients(&mut conn) {
                                for value in found {
                                    if value.get("id").and_then(Value::as_str)
                                        == Some(patient_id.as_str())
                                    {
                                        if let Ok(mapped) =
                                            serde_json::from_value::<api::Patient>(value)
                                        {
                                            full_name.set(mapped.full_name);
                                            national_id.set(mapped.national_id.unwrap_or_default());
                                            birth_date.set(mapped.birth_date.unwrap_or_default());
                                            sex.set(mapped.sex.unwrap_or_default());
                                            phone.set(mapped.phone.unwrap_or_default());
                                            notes.set(mapped.notes.unwrap_or_default());
                                            medical_record_no
                                                .set(mapped.medical_record_no.unwrap_or_default());
                                            allergies.set(mapped.allergies.unwrap_or_default());
                                            initialized.set(true);
                                        }
                                        break;
                                    }
                                }
                            }
                        }
                        if !initialized() {
                            message.set("No se pudo leer el paciente.".to_string());
                        }
                    }
                }
            });
        }
    });

    if !checked() {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                LoadingState {}
            }
        };
    }
    let Some(profile) = actor() else {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    if !profile.can_write_patients() {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                PageHeader {
                    title: "Editar paciente".to_owned(),
                    subtitle: None,
                    ButtonLink {
                        to: Route::PatientDetail { id: patient_id.clone() },
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: String::new(),
                        "Cancelar"
                    }
                }
                Notice { tone: NoticeTone::Error,
                    p { strong { "Acceso denegado" } }
                    p { "Solo doctor, enfermería y secretaría pueden editar pacientes." }
                }
                ButtonLink {
                    to: Route::PatientDetail { id: patient_id.clone() },
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Ver ficha"
                }
            }
        };
    }

    let form = move || api::PatientForm {
        full_name: full_name(),
        national_id: national_id(),
        birth_date: birth_date(),
        sex: sex(),
        phone: phone(),
        notes: notes(),
        medical_record_no: medical_record_no(),
        allergies: allergies(),
    };
    if !initialized() && message().is_empty() {
        return rsx! {
            PageShell { id: "patients-page".to_owned(),
                PageHeader {
                    title: "Editar paciente".to_owned(),
                    subtitle: Some("Los cambios se auditan en la ficha del paciente.".to_owned()),
                    ButtonLink {
                        to: Route::PatientDetail { id: patient_id.clone() },
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: String::new(),
                        "Cancelar"
                    }
                }
                LoadingState { label: "Cargando...".to_owned() }
            }
        };
    }

    rsx! {
        PageShell { id: "patients-page".to_owned(),
            PageHeader {
                title: "Editar paciente".to_owned(),
                subtitle: Some("Los cambios se auditan en la ficha del paciente.".to_owned()),
                ButtonLink {
                    to: Route::PatientDetail { id: patient_id.clone() },
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Cancelar"
                }
            }
            if !initialized() && message().is_empty() {
                LoadingState { label: "Cargando...".to_owned() }
            }
            Card {
                FormGrid { columns: FormColumns::Two,
                    TextField {
                        label: "Nombres y apellidos".to_owned(),
                        value: full_name(),
                        oninput: move |next| full_name.set(next),
                        placeholder: String::new(),
                        hint: None,
                        error: None,
                        autocomplete: "name".to_owned(),
                        spellcheck: true,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: None,
                        max: None,
                        step: None,
                        wide: true,
                        hide_label: false,
                    }
                    TextField {
                        label: "Cédula".to_owned(),
                        value: national_id(),
                        oninput: move |next| national_id.set(next),
                        placeholder: String::new(),
                        hint: None,
                        error: None,
                        autocomplete: "off".to_owned(),
                        spellcheck: false,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: None,
                        max: None,
                        step: None,
                        wide: false,
                        hide_label: false,
                    }
                    TextField {
                        label: "Fecha de nacimiento".to_owned(),
                        value: birth_date(),
                        oninput: move |next| birth_date.set(next),
                        input_type: "date".to_owned(),
                        placeholder: String::new(),
                        hint: None,
                        error: None,
                        autocomplete: "bday".to_owned(),
                        spellcheck: false,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: None,
                        max: None,
                        step: Some("1".to_owned()),
                        wide: false,
                        hide_label: false,
                    }
                    SelectField {
                        label: "Sexo".to_owned(),
                        value: sex(),
                        onchange: move |next| sex.set(next),
                        wide: false,
                        hint: None,
                        error: None,
                        disabled: false,
                        hide_label: false,
                        option { value: "", "Sin especificar" }
                        option { value: "female", "Femenino" }
                        option { value: "male", "Masculino" }
                        option { value: "other", "Otro" }
                        option { value: "unspecified", "Prefiere no decir" }
                    }
                    TextField {
                        label: "Teléfono".to_owned(),
                        value: phone(),
                        oninput: move |next| phone.set(next),
                        input_type: "tel".to_owned(),
                        placeholder: String::new(),
                        hint: None,
                        error: None,
                        autocomplete: "tel".to_owned(),
                        spellcheck: false,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: None,
                        max: None,
                        step: None,
                        wide: false,
                        hide_label: false,
                    }
                    TextField {
                        label: "Historia clínica (HCL)".to_owned(),
                        value: medical_record_no(),
                        oninput: move |next| medical_record_no.set(next),
                        placeholder: String::new(),
                        hint: None,
                        error: None,
                        autocomplete: "off".to_owned(),
                        spellcheck: false,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: None,
                        max: None,
                        step: None,
                        wide: false,
                        hide_label: false,
                    }
                    TextAreaField {
                        label: "Alergias".to_owned(),
                        value: allergies(),
                        oninput: move |next| allergies.set(next),
                        placeholder: String::new(),
                        wide: true,
                        hint: None,
                        error: None,
                        required: false,
                        disabled: false,
                        readonly: false,
                        hide_label: false,
                        rows: None,
                    }
                    TextAreaField {
                        label: "Notas".to_owned(),
                        value: notes(),
                        oninput: move |next| notes.set(next),
                        placeholder: String::new(),
                        wide: true,
                        hint: None,
                        error: None,
                        required: false,
                        disabled: false,
                        readonly: false,
                        hide_label: false,
                        rows: None,
                    }
                }
            }
            if !message().is_empty() {
                ErrorText { text: message() }
            }
            ActionRow {
                Button {
                    variant: ButtonVariant::Primary,
                    disabled: saving(),
                    loading: saving(),
                    onclick: move |_| {
                        submit_edit_patient(
                            saving,
                            message,
                            navigator,
                            patient_id.clone(),
                            form(),
                            profile.clone(),
                            sync,
                        );
                    },
                    if saving() {
                        "Guardando..."
                    } else {
                        "Guardar cambios"
                    }
                }
            }
        }
    }
}

#[component]
fn Templates() -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let navigator = use_navigator();
    let mut templates = use_signal(Vec::<api::Template>::new);
    let mut message = use_signal(String::new);
    let mut loaded = use_signal(|| false);
    let refresh = use_signal(|| 0);

    use_effect(move || {
        let _ = refresh();
        if !checked() {
            return;
        }
        if user().is_none() {
            navigator.replace(Route::AuthPage {});
            return;
        }
        spawn(async move {
            match http::get_json_typed("/api/templates").await {
                Ok(value) => match serde_json::from_value::<Vec<api::Template>>(value["templates"].clone()) {
                    Ok(rows) => {
                        message.set(String::new());
                        templates.set(rows);
                    }
                    Err(_) => message.set("No se pudo leer la lista de plantillas.".to_owned()),
                },
                Err(_error) => {
                    #[cfg(feature = "desktop")]
                    if let Ok(mut conn) = open_cache_for_network_error(&_error).await {
                        match desktop_local::list_templates(&mut conn).and_then(|rows| {
                            rows.into_iter()
                                .map(|row| serde_json::from_value(row).map_err(|error| error.to_string()))
                                .collect::<Result<Vec<api::Template>, String>>()
                        }) {
                            Ok(rows) => {
                                templates.set(rows);
                                message.set(String::new());
                                loaded.set(true);
                                return;
                            }
                            Err(_) => {}
                        }
                    }
                    message.set("No se pudo cargar la lista de plantillas.".to_owned());
                }
            }
            loaded.set(true);
        });
    });

    if !checked() || user().is_none() {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                LoadingState { label: if checked() { "Redirigiendo...".to_owned() } else { "Cargando...".to_owned() } }
            }
        };
    }
    let Some(profile) = actor() else {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    if !profile.can_manage_templates() {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                PageHeader {
                    title: "Acceso denegado".to_owned(),
                    subtitle: Some("Solo doctor y administrador pueden gestionar plantillas.".to_owned()),
                }
            }
        };
    }
    if !loaded() {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                PageHeader {
                    title: "Plantillas".to_owned(),
                    subtitle: Some("Plantillas del médico y maestras de la clínica, con su versión vigente.".to_owned()),
                    ButtonLink {
                        to: Route::TemplateNew {},
                        variant: ButtonVariant::Primary,
                        active_class: None,
                        extra_class: String::new(),
                        "Nueva plantilla"
                    }
                }
                LoadingState {}
            }
        };
    }
    let rows = templates();

    rsx! {
        PageShell { id: "templates-page".to_owned(),
            PageHeader {
                title: "Plantillas".to_owned(),
                subtitle: Some("Plantillas del médico y maestras de la clínica, con su versión vigente.".to_owned()),
                ButtonLink {
                    to: Route::TemplateNew {},
                    variant: ButtonVariant::Primary,
                    active_class: None,
                    extra_class: String::new(),
                    "Nueva plantilla"
                }
            }
            if !message().is_empty() {
                ErrorText { text: message() }
            }
            if rows.is_empty() && message().is_empty() {
                EmptyState { title: "Todavía no hay plantillas.".to_owned(), description: String::new() }
            } else {
                div { class: "ui-list",
                    for template in rows {
                        ListRow {
                            key: "{template.id}",
                            title: template.name.clone(),
                            meta: vec![
                                template_owner_label(&template.owner_type).to_owned(),
                                template_status_label(&template.status).to_owned(),
                                template
                                    .current_version
                                    .as_ref()
                                    .map(|version| format!(
                                        "Versión vigente: {} ({})",
                                        version.version_no,
                                        version_status_label(&version.status)
                                    ))
                                    .unwrap_or_else(|| "Sin versión publicada.".to_owned()),
                            ],
                            badge: Some(rsx! {
                                TemplateStatusBadge { status: template.status.clone() }
                            }),
                            if template.status != "archived" {
                                if profile.can_create_prescriptions() && template.status == "published" {
                                    if let Some(version) = template.current_version.as_ref().filter(|version| version.status == "published") {
                                        ButtonLink {
                                            to: Route::PrescriptionNew { patient_id: None, template_id: Some(version.id.clone()) },
                                            variant: ButtonVariant::Secondary,
                                            active_class: None,
                                            extra_class: String::new(),
                                            "Usar para receta"
                                        }
                                    }
                                }
                                ButtonLink {
                                    to: Route::TemplateEdit { id: template.id.clone() },
                                    variant: ButtonVariant::Secondary,
                                    active_class: None,
                                    extra_class: String::new(),
                                    "Editar"
                                }
                                ButtonLink {
                                    to: Route::TemplatePreview { id: template.id.clone() },
                                    variant: ButtonVariant::Secondary,
                                    active_class: None,
                                    extra_class: String::new(),
                                    "Vista previa"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn vigencia_label(current: &api::Prescription) -> String {
    if let Some(days) = current.validity_days {
        return format!("{days} {}", if days == 1 { "día" } else { "días" });
    }
    current.validity.clone().unwrap_or_else(|| "—".to_string())
}

#[component]
fn TemplateNew() -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let navigator = use_navigator();
    let mut name = use_signal(String::new);
    let mut preset = use_signal(|| "blank".to_owned());
    let mut message = use_signal(String::new);
    let mut saving = use_signal(|| false);

    use_effect(move || {
        if checked() && user().is_none() {
            navigator.replace(Route::AuthPage {});
        }
    });

    if !checked() || user().is_none() {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                LoadingState { label: if checked() { "Redirigiendo...".to_owned() } else { "Cargando...".to_owned() } }
            }
        };
    }
    let Some(profile) = actor() else {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    if !profile.can_manage_templates() {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                PageHeader {
                    title: "Nueva plantilla".to_owned(),
                    subtitle: Some("Se crea un borrador; el contenido se define en el editor.".to_owned()),
                }
                Notice { tone: NoticeTone::Error,
                    p { strong { "Acceso denegado" } }
                    p { "Solo doctor y administrador pueden crear plantillas." }
                }
                ButtonLink {
                    to: Route::Templates {},
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Volver a plantillas"
                }
            }
        };
    }
    let owner = if profile.is_administrator() {
        "Maestra de la clínica"
    } else {
        "Plantilla del médico"
    };

    rsx! {
        PageShell { id: "templates-page".to_owned(),
            PageHeader {
                title: "Nueva plantilla".to_owned(),
                subtitle: Some("Se crea un borrador; el contenido se define en el editor.".to_owned()),
                ButtonLink {
                    to: Route::Templates {},
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Cancelar"
                }
            }
            Card {
                FormGrid { columns: FormColumns::One,
                    TextField {
                        label: "Nombre".to_owned(),
                        value: name(),
                        oninput: move |value| name.set(value),
                        placeholder: "Nombre de la plantilla".to_owned(),
                        hint: None,
                        error: None,
                        autocomplete: "off".to_owned(),
                        spellcheck: true,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: None,
                        max: None,
                        step: None,
                        wide: false,
                        hide_label: false,
                    }
                    SelectField {
                        label: "Tipo de plantilla".to_owned(),
                        value: preset(),
                        onchange: move |value: String| preset.set(value),
                        wide: false,
                        hint: None,
                        error: None,
                        disabled: false,
                        hide_label: false,
                        option { value: "blank", "En blanco (una columna)" }
                        option { value: "hvq", "HVQ — Recetario ambulatorio (2 paneles)" }
                    }
                }
                HintText { text: format!("Tipo: {owner}") }
            }
            if !message().is_empty() {
                ErrorText { text: message() }
            }
            ActionRow {
                Button {
                    variant: ButtonVariant::Primary,
                    disabled: saving(),
                    loading: saving(),
                    onclick: move |_| {
                        if saving() {
                            return;
                        }
                        let value = name().trim().to_owned();
                        if value.is_empty() {
                            message.set("Escribe el nombre de la plantilla.".to_owned());
                            return;
                        }
                        let owner_type = if profile.is_administrator() {
                            "clinic"
                        } else {
                            "doctor"
                        };
                        saving.set(true);
                        let profile = profile.clone();
                        message.set(String::new());
                        spawn(async move {
                            let preset_value = preset();
                            match create_template_dispatch_with_preset(&value, owner_type, Some(profile.clone()), Some(&preset_value)).await {
                                Ok(template) => {
                                    navigator.push(Route::TemplateEdit { id: template.id });
                                }
                                Err(error) => {
                                    saving.set(false);
                                    message.set(error);
                                }
                            }
                        });
                    },
                    if saving() { "Creando..." } else { "Crear plantilla" }
                }
            }
        }
    }
}

#[component]
fn TemplateEdit(id: String) -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let navigator = use_navigator();
    let mut template = use_signal(|| None::<api::Template>);
    let mut saved_draft = use_signal(|| None::<String>);
    let mut confirming_archive = use_signal(|| false);
    let mut publishing = use_signal(|| false);
    let mut archiving = use_signal(|| false);
    let mut message = use_signal(String::new);
    let mut generation = use_signal(|| 0);
    let mut local_unsynced = use_signal(|| false);
    let local_doc = use_signal(|| None::<String>);
    let local_margin_mm = use_signal(|| None::<u32>);
    let local_base_version = use_signal(|| None::<String>);
    let local_base_updated_at = use_signal(|| None::<String>);
    let local_base_status = use_signal(|| None::<String>);
    #[cfg(feature = "desktop")]
    let (mut local_doc, mut local_margin_mm, mut local_base_version, mut local_base_updated_at, mut local_base_status) =
        (local_doc, local_margin_mm, local_base_version, local_base_updated_at, local_base_status);
    let mut saving_server = use_signal(|| false);
    let load_id = id.clone();
    let template_id = id.clone();

    use_effect(move || {
        let _ = generation();
        if !checked() {
            return;
        }
        if user().is_none() {
            navigator.replace(Route::AuthPage {});
            return;
        }
        template.set(None);
        let load_id = load_id.clone();
        #[cfg(feature = "desktop")]
        {
            local_doc.set(None);
            local_margin_mm.set(None);
            local_base_version.set(None);
            local_base_updated_at.set(None);
            local_base_status.set(None);
            local_unsynced.set(false);
            match desktop_local::open_local_db()
                .and_then(|mut conn| desktop_local::load_template_draft(&mut conn, &load_id))
            {
                Ok(Some(draft)) => {
                    local_unsynced.set(draft.unsynced);
                    local_margin_mm.set(Some(forms::template_theme_margin(Some(&draft.theme))));
                    local_doc.set(Some(draft.doc_json));
                    local_base_version.set(draft.base_version_id);
                    local_base_updated_at.set(draft.base_updated_at);
                    local_base_status.set(draft.base_status);
                }
                Ok(None) => {}
                Err(error) => {
                    message.set(format!("No se pudo leer el borrador local: {error}"));
                    return;
                }
            }
        }
        spawn(async move {
            match api::fetch_template(&load_id).await {
                Ok(found) => {
                    let draft = found
                        .versions
                        .iter()
                        .find(|version| version.status == "draft")
                        .map(|version| version.id.clone());
                    saved_draft.set(draft);
                    #[cfg(feature = "desktop")]
                    if let Ok(mut conn) = desktop_local::open_local_db() {
                        cache_template_for_offline(&mut conn, &found);
                    }
                    template.set(Some(found));
                }
                Err(error) => {
                    #[cfg(feature = "desktop")]
                    if !is_transport_error(&error) {
                        message.set(error);
                        return;
                    }
                    #[cfg(feature = "desktop")]
                    if let Ok(mut conn) = desktop_local::open_local_db() {
                        if let Ok(Some(value)) =
                            desktop_local::get_local_template(&mut conn, &load_id)
                        {
                            if let Ok(mut mapped) = serde_json::from_value::<api::Template>(value) {
                                if mapped.versions.is_empty() {
                                    if let Ok(versions) =
                                        desktop_local::list_template_versions(&mut conn, &load_id)
                                    {
                                        for version in versions {
                                            let version_id = version
                                                .get("id")
                                                .and_then(Value::as_str)
                                                .unwrap_or_default()
                                                .to_owned();
                                            if version_id.is_empty() {
                                                continue;
                                            }
                                            if let Ok(Some(full)) =
                                                desktop_local::get_template_version(
                                                    &mut conn,
                                                    &version_id,
                                                )
                                            {
                                                if let Ok(parsed) =
                                                    serde_json::from_value::<api::TemplateVersion>(
                                                        full,
                                                    )
                                                {
                                                    mapped.versions.push(parsed);
                                                }
                                            }
                                        }
                                    }
                                }
                                let draft = mapped
                                    .versions
                                    .iter()
                                    .find(|version| version.status == "draft")
                                    .map(|version| version.id.clone());
                                saved_draft.set(draft);
                                template.set(Some(mapped));
                            }
                        }
                    }
                    if template().is_none() {
                        message.set(
                            if error.starts_with("No se pudo contactar")
                                || error.starts_with("No se pudo leer la respuesta")
                                || error.starts_with("La solicitud falló")
                            {
                                "No se pudo cargar la plantilla.".to_owned()
                            } else {
                                error
                            },
                        );
                    }
                }
            }
        });
    });

    if !checked() || user().is_none() {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                LoadingState { label: if checked() { "Redirigiendo...".to_owned() } else { "Cargando...".to_owned() } }
            }
        };
    }
    let Some(profile) = actor() else {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    if !profile.can_manage_templates() {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                PageHeader {
                    title: "Acceso denegado".to_owned(),
                    subtitle: Some("Solo doctor y administrador pueden editar plantillas.".to_owned()),
                    ButtonLink {
                        to: Route::Templates {},
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: String::new(),
                        "Volver a plantillas"
                    }
                }
            }
        };
    }
    let Some(model) = template() else {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                if message().is_empty() {
                    LoadingState {}
                } else {
                    ErrorText { text: message() }
                    ButtonLink {
                        to: Route::Templates {},
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: String::new(),
                        "Volver a plantillas"
                    }
                }
            }
        };
    };
    let draft = model
        .versions
        .iter()
        .find(|version| version.status == "draft");
    let base = draft
        .or(model.current_version.as_ref())
        .or(model.versions.first());
    let server_base_updated_at = base.map(|version| version.updated_at.clone());
    let server_base_status = base.map(|version| version.status.clone());
    let initial_doc = local_doc()
        .or_else(|| base.map(|version| version.doc_json.clone()))
        .unwrap_or_else(forms::default_document_json);
    if let Err(error) = forms::parse_document(&initial_doc) {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                ErrorText { text: error }
                ButtonLink {
                    to: Route::Templates {},
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Volver a plantillas"
                }
            }
        };
    }
    let initial_margin = local_margin_mm().unwrap_or_else(|| {
        base.map(|version| forms::template_theme_margin(version.theme.as_deref()))
            .unwrap_or(15)
    });
    let version_id = local_base_version().or_else(|| draft.map(|version| version.id.clone()));
    let base_updated_at = local_base_updated_at().or(server_base_updated_at);
    let base_status = local_base_status().or(server_base_status);
    let archived = model.status == "archived";
    let profile_for_server = profile.clone();

    rsx! {
        PageShell { id: "templates-page".to_owned(),
            PageHeader {
                title: model.name.clone(),
                subtitle: Some(format!(
                    "{} · {}",
                    template_owner_label(&model.owner_type),
                    template_status_label(&model.status)
                )),
                ButtonLink {
                    to: Route::TemplatePreview { id: model.id.clone() },
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Vista previa"
                }
                ButtonLink {
                    to: Route::Templates {},
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Volver"
                }
            }
            if archived {
                Notice { tone: NoticeTone::Warning,
                    p { "La plantilla está archivada y no admite cambios." }
                }
            } else {
                div { class: "ui-stack", key: "{model.id}-{generation}",
                    forms::TemplateDocumentForm {
                    template_id: template_id.clone(),
                    version_id,
                    initial_doc,
                    initial_margin_mm: initial_margin,
                    owner_type: model.owner_type.clone(),
                    owner_id: model.owner_id.clone(),
                    actor_id: profile.profile.id.clone(),
                    base_updated_at,
                    base_status,
                    can_upload_image: (profile.is_doctor()
                        && model.owner_type == "doctor"
                        && profile.doctor.as_ref().is_some_and(|doctor| doctor.id == model.owner_id))
                        || (profile.is_administrator()
                            && model.owner_type == "clinic"
                            && profile.clinic.as_ref().is_some_and(|clinic| clinic.id == model.owner_id)),
                    on_saved: move |(version_id, _, _)| {
                        saved_draft.set(Some(version_id));
                        local_unsynced.set(false);
                        message.set("Borrador guardado.".to_owned());
                    },
                    on_local_saved: move |_| {
                        local_unsynced.set(true);
                        message.set("Borrador guardado localmente.".to_owned());
                    },
                    }
                }
                if local_unsynced() {
                    Notice { tone: NoticeTone::Warning,
                        p { strong { "Borrador local sin guardar en el servidor." } }
                        p { "Esta copia no está publicada ni es definitiva. Guárdala en el servidor antes de publicar." }
                    }
                }
                ActionRow {
                    if cfg!(feature = "desktop") && local_unsynced() {
                        Button {
                            variant: ButtonVariant::Secondary,
                            disabled: saving_server(),
                            loading: saving_server(),
                            onclick: move |_| {
                                if saving_server() {
                                    return;
                                }
                                let Some(current) = template() else {
                                    return;
                                };
                                let profile = profile_for_server.clone();
                                saving_server.set(true);
                                spawn(async move {
                                    #[cfg(feature = "desktop")]
                                    {
                                        match save_local_template_to_server(&current, &profile).await {
                                            Ok((server_id, version)) => {
                                                saving_server.set(false);
                                                local_unsynced.set(false);
                                                local_base_version.set(Some(version.id.clone()));
                                                local_base_updated_at.set(Some(version.updated_at.clone()));
                                                local_base_status.set(Some(version.status.clone()));
                                                saved_draft.set(Some(version.id));
                                                message.set("Borrador guardado en el servidor.".to_owned());
                                                if server_id != current.id {
                                                    navigator.push(Route::TemplateEdit { id: server_id });
                                                } else {
                                                    generation += 1;
                                                }
                                            }
                                            Err(error) => {
                                                saving_server.set(false);
                                                message.set(error);
                                            }
                                        }
                                    }
                                    #[cfg(not(feature = "desktop"))]
                                    {
                                        let _ = (&current, &profile);
                                        saving_server.set(false);
                                    }
                                });
                            },
                            if saving_server() { "Guardando en servidor..." } else { "Guardar en servidor" }
                        }
                    }
                    Button {
                        variant: ButtonVariant::Primary,
                        disabled: saved_draft().is_none() || publishing() || local_unsynced(),
                        loading: publishing(),
                        onclick: {
                            let template_id = template_id.clone();
                            move |_| {
                                if publishing() {
                                    return;
                                }
                                let Some(version_id) = saved_draft() else {
                                    return;
                                };
                                let template_id = template_id.clone();
                                let profile = profile.clone();
                                publishing.set(true);
                                spawn(async move {
                                    match publish_template_dispatch(&template_id, &version_id, template().map(|found| (found, profile.clone()))).await {
                                        Ok(published) => {
                                            publishing.set(false);
                                            saved_draft.set(None);
                                            generation += 1;
                                            template.set(Some(published));
                                            message.set("Versión publicada e inmutable.".to_owned());
                                        }
                                        Err(error) => {
                                            publishing.set(false);
                                            message.set(if error.starts_with("No se pudo contactar") || error.starts_with("No se pudo leer la respuesta") || error.starts_with("La solicitud falló") {
                                                "No se pudo publicar la versión.".to_owned()
                                            } else {
                                                error
                                            });
                                        }
                                    }
                                });
                            }
                        },
                        if publishing() { "Publicando..." } else { "Publicar versión" }
                    }
                    Button {
                        variant: ButtonVariant::Secondary,
                        disabled: !matches!(model.status.as_str(), "draft" | "published"),
                        onclick: move |_| {
                            generation += 1;
                        },
                        "Recargar"
                    }
                    Button {
                        variant: ButtonVariant::Danger,
                        onclick: move |_| confirming_archive.set(true),
                        "Archivar plantilla"
                    }
                }
                if confirming_archive() {
                    ConfirmPanel {
                        message: "La plantilla archivada no admite cambios.".to_owned(),
                        confirm_label: "Confirmar archivo".to_owned(),
                        cancel_label: "Cancelar".to_owned(),
                        busy: archiving(),
                        busy_label: "Archivando...".to_owned(),
                        on_cancel: move |_| confirming_archive.set(false),
                        on_confirm: move |_| {
                            if archiving() {
                                return;
                            }
                            let template_id = template_id.clone();
                            archiving.set(true);
                            spawn(async move {
                                match api::archive_template(&template_id).await {
                                    Ok(archived) => {
                                        archiving.set(false);
                                        saved_draft.set(None);
                                        confirming_archive.set(false);
                                        generation += 1;
                                        template.set(Some(archived));
                                        message.set("Plantilla archivada.".to_owned());
                                    }
                                    Err(error) => {
                                        archiving.set(false);
                                        message.set(if error.starts_with("No se pudo contactar") || error.starts_with("No se pudo leer la respuesta") || error.starts_with("La solicitud falló") {
                                            "No se pudo archivar la plantilla.".to_owned()
                                        } else {
                                            error
                                        });
                                    }
                                }
                            });
                        },
                        span {}
                    }
                }
            }
            if !message().is_empty() {
                if matches!(message().as_str(), "Borrador guardado." | "Borrador guardado localmente." | "Borrador guardado en el servidor." | "Versión publicada e inmutable." | "Plantilla archivada.") {
                    Notice { tone: NoticeTone::Success,
                        p { "{message()}" }
                    }
                } else {
                    ErrorText { text: message() }
                }
            }
        }
    }
}

#[component]
fn TemplatePreview(id: String) -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let navigator = use_navigator();
    let mut template = use_signal(|| None::<api::Template>);
    let mut selected = use_signal(|| None::<String>);
    let mut margin = use_signal(|| 15_u32);
    let mut margin_text = use_signal(|| "15".to_owned());
    let mut message = use_signal(String::new);
    let mut image_sources = use_signal(Vec::<(String, String)>::new);
    let local_doc = use_signal(|| None::<String>);
    let local_margin_mm = use_signal(|| None::<u32>);
    let local_unsynced = use_signal(|| false);
    let cached_images = use_signal(Vec::<(String, String)>::new);
    #[cfg(feature = "desktop")]
    let (mut local_doc, mut local_margin_mm, mut local_unsynced, mut cached_images) =
        (local_doc, local_margin_mm, local_unsynced, cached_images);
    let load_id = id.clone();

    use_effect(move || {
        if !checked() {
            return;
        }
        if user().is_none() {
            navigator.replace(Route::AuthPage {});
            return;
        }
        let load_id = load_id.clone();
        #[cfg(feature = "desktop")]
        let local_state = match desktop_local::open_local_db().and_then(|mut conn| {
            let Some(draft) = desktop_local::load_template_draft(&mut conn, &load_id)? else {
                return Ok(None);
            };
            let template_value = desktop_local::get_local_template(&mut conn, &load_id)?;
            let images = desktop_local::cached_template_image_sources(&mut conn, &draft.doc_json)?;
            Ok(Some((draft, template_value, images)))
        }) {
            Ok(state) => state,
            Err(error) => {
                message.set(format!("No se pudo leer la copia local: {error}"));
                return;
            }
        };
        spawn(async move {
            match api::fetch_template(&load_id).await {
                Ok(found) => {
                    #[cfg(feature = "desktop")]
                    if let Some((draft, _, images)) = local_state.as_ref() {
                        let draft_margin = forms::template_theme_margin(Some(&draft.theme));
                        local_unsynced.set(draft.unsynced);
                        local_margin_mm.set(Some(draft_margin));
                        local_doc.set(Some(draft.doc_json.clone()));
                        cached_images.set(images.clone());
                        selected.set(Some("__local".to_owned()));
                        margin.set(draft_margin);
                        margin_text.set(draft_margin.to_string());
                    }
                    if selected().is_none() {
                        let chosen = found.current_version.as_ref().or(found.versions.first());
                        selected.set(chosen.map(|version| version.id.clone()));
                        let initial_margin = chosen
                            .map(|version| forms::template_theme_margin(version.theme.as_deref()))
                            .unwrap_or(15);
                        margin.set(initial_margin);
                        margin_text.set(initial_margin.to_string());
                    }
                    template.set(Some(found));
                }
                Err(error) => {
                    #[cfg(feature = "desktop")]
                    if !is_transport_error(&error) {
                        message.set(error);
                        return;
                    }
                    #[cfg(feature = "desktop")]
                    if let Some((draft, Some(template_value), images)) = local_state {
                        if let Ok(mapped) = serde_json::from_value::<api::Template>(template_value)
                        {
                            let draft_margin = forms::template_theme_margin(Some(&draft.theme));
                            local_unsynced.set(draft.unsynced);
                            local_margin_mm.set(Some(draft_margin));
                            local_doc.set(Some(draft.doc_json.clone()));
                            cached_images.set(images);
                            selected.set(Some("__local".to_owned()));
                            margin.set(draft_margin);
                            margin_text.set(draft_margin.to_string());
                            template.set(Some(mapped));
                            return;
                        }
                    }
                    message.set(
                        if error.starts_with("No se pudo contactar")
                            || error.starts_with("No se pudo leer la respuesta")
                            || error.starts_with("La solicitud falló")
                        {
                            "No se pudo cargar la vista previa.".to_owned()
                        } else {
                            error
                        },
                    );
                }
            }
        });
    });

    use_effect(move || {
        let Some(version_id) = selected() else {
            return;
        };
        if version_id == "__local" {
            image_sources.set(cached_images());
            return;
        }
        let Some(found) = template() else {
            return;
        };
        let Some(doc_json) = found
            .versions
            .iter()
            .find(|version| version.id == version_id)
            .map(|version| version.doc_json.clone())
            .or_else(|| {
                found
                    .current_version
                    .as_ref()
                    .map(|version| version.doc_json.clone())
            })
        else {
            return;
        };
        spawn(async move {
            if let Ok(library) = api::fetch_assets().await {
                let referenced: Vec<String> = forms::parse_document(&doc_json)
                    .map(|document| {
                        let mut ids: Vec<String> =
                            document.letterhead.logo_asset_id.into_iter().collect();
                        ids.extend(
                            document
                                .images
                                .iter()
                                .filter_map(|slot| slot.asset_id.clone()),
                        );
                        ids
                    })
                    .unwrap_or_default();
                image_sources.set(
                    library
                        .assets
                        .into_iter()
                        .filter(|asset| {
                            (asset.kind == "logo" || asset.kind == "image")
                                && asset.status == "ready"
                                && referenced.iter().any(|id| id == &asset.id)
                        })
                        .filter_map(|asset| asset.url.map(|url| (asset.id, url)))
                        .collect(),
                );
            }
        });
    });

    if !checked() || user().is_none() {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                LoadingState { label: if checked() { "Redirigiendo...".to_owned() } else { "Cargando...".to_owned() } }
            }
        };
    }
    let Some(profile) = actor() else {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    if !profile.can_manage_templates() {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                Notice { tone: NoticeTone::Error,
                    p { strong { "Acceso denegado" } }
                    p { "Solo doctor y administrador pueden ver la vista previa." }
                }
            }
        };
    }
    let Some(model) = template() else {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                PageHeader { title: "Vista previa A4".to_owned(), subtitle: None }
                if message().is_empty() {
                    LoadingState {}
                } else {
                    ErrorText { text: message() }
                    ButtonLink {
                        to: Route::Templates {},
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: String::new(),
                        "Volver a plantillas"
                    }
                }
            }
        };
    };
    let draft_doc = local_doc();
    let selected_local = selected().as_deref() == Some("__local")
        || (selected().is_none() && draft_doc.is_some());
    let version = if selected_local {
        None
    } else {
        selected()
            .and_then(|id| {
                model
                    .versions
                    .iter()
                    .find(|version| version.id == id)
                    .cloned()
            })
            .or(model.current_version.clone())
            .or_else(|| model.versions.first().cloned())
    };
    if version.is_none() && draft_doc.is_none() {
        return rsx! {
            PageShell { id: "templates-page".to_owned(),
                PageHeader {
                    title: format!("Vista previa A4 — {}", model.name),
                    subtitle: Some("Valores de ejemplo.".to_owned()),
                }
                EmptyState { title: "La plantilla todavía no tiene versiones para previsualizar.".to_owned(), description: String::new() }
                ButtonLink {
                    to: Route::TemplateEdit { id: model.id.clone() },
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Abrir editor"
                }
            }
        };
    }
    let effective_doc = if selected_local {
        draft_doc.clone().unwrap_or_default()
    } else {
        version
            .as_ref()
            .map(|version| version.doc_json.clone())
            .unwrap_or_default()
    };
    let effective_margin = if selected_local {
        local_margin_mm().unwrap_or_else(|| margin())
    } else {
        margin()
    };
    let effective_images = if selected_local {
        cached_images()
    } else {
        image_sources()
    };
    let warnings = forms::parse_document(&effective_doc)
        .map(|document| forms::document_warnings(&document))
        .unwrap_or_default();
    let warnings_joined = warnings.join(", ");
    let versions = model.versions.clone();
    let versions_for_select = versions.clone();
    let versions_for_margin = versions.clone();
    let local_label = if local_unsynced() {
        "Borrador local sin sincronizar"
    } else {
        "Borrador local"
    };

    rsx! {
        PageShell { id: "templates-page".to_owned(),
            PageHeader {
                title: format!("Vista previa A4 — {}", model.name),
                subtitle: Some("Valores de ejemplo.".to_owned()),
                ButtonLink {
                    to: Route::Templates {},
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Volver a plantillas"
                }
                ButtonLink {
                    to: Route::TemplateEdit { id: model.id.clone() },
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Abrir editor"
                }
            }
            Card {
                FormGrid { columns: FormColumns::Two,
                    SelectField {
                        label: "Versión".to_owned(),
                        value: selected().unwrap_or_default(),
                        onchange: move |value| {
                            if value == "__local" {
                                let theme_margin = local_margin_mm().unwrap_or(15);
                                margin.set(theme_margin);
                                margin_text.set(theme_margin.to_string());
                            } else if let Some(version) = versions_for_select.iter().find(|version| version.id == value) {
                                let theme_margin = forms::template_theme_margin(version.theme.as_deref());
                                margin.set(theme_margin);
                                margin_text.set(theme_margin.to_string());
                            }
                            selected.set(Some(value));
                        },
                        wide: false,
                        hint: None,
                        error: None,
                        disabled: false,
                        hide_label: false,
                        if draft_doc.is_some() {
                            option { value: "__local", "{local_label}" }
                        }
                        for version in versions {
                            option {
                                value: "{version.id}",
                                "Versión {version.version_no} — {version_status_label(&version.status)}"
                            }
                        }
                    }
                    TextField {
                        label: "Márgenes (mm)".to_owned(),
                        value: margin_text(),
                        oninput: move |value: String| {
                            if let Ok(parsed) = value.parse::<u32>() {
                                let clamped = parsed.clamp(5, 40);
                                margin.set(clamped);
                                margin_text.set(clamped.to_string());
                            } else {
                                margin_text.set(value);
                            }
                        },
                        onblur: move |_| {
                            if margin_text().parse::<u32>().is_err() {
                                let fallback = if selected().as_deref() == Some("__local") {
                                    local_margin_mm().unwrap_or(15)
                                } else {
                                    versions_for_margin
                                        .iter()
                                        .find(|version| Some(&version.id) == selected().as_ref())
                                        .map(|version| forms::template_theme_margin(version.theme.as_deref()))
                                        .unwrap_or(15)
                                };
                                margin.set(fallback);
                                margin_text.set(fallback.to_string());
                            }
                        },
                        input_type: "number".to_owned(),
                        placeholder: String::new(),
                        hint: None,
                        error: None,
                        autocomplete: "off".to_owned(),
                        spellcheck: false,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: Some("5".to_owned()),
                        max: Some("40".to_owned()),
                        step: Some("1".to_owned()),
                        wide: false,
                        hide_label: false,
                    }
                }
            }
            if selected_local && local_unsynced() {
                Notice { tone: NoticeTone::Warning,
                    div {
                        p { strong { "Borrador local sin sincronizar" } }
                        p { "Esta vista previa no está publicada ni es definitiva. Usa imágenes disponibles en la caché local." }
                    }
                }
            }
            if !warnings.is_empty() {
                Notice { tone: NoticeTone::Warning,
                    div {
                        p { strong { "Variables no válidas" } }
                        p { "Variables no válidas: {warnings_joined}" }
                        p { class: "ui-hint", "En la proyección se marcan como texto de advertencia, nunca como {{clave}}." }
                    }
                }
            }
            div { class: "ui-preview-canvas",
                forms::A4Preview {
                    doc_json: effective_doc,
                    values: forms::sample_values(),
                    margin_mm: effective_margin,
                    image_sources: effective_images,
                }
            }
        }
    }
}

fn valid_birth_date(value: &str) -> bool {
    chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok()
}

fn llm_explain_url(template: Option<&str>, medication: &str) -> Option<String> {
    let name = medication.trim();
    if name.is_empty() {
        return None;
    }
    let encoded = crate::http::encode_query(name);
    match template.map(str::trim).filter(|value| !value.is_empty()) {
        Some(template) => Some(
            template
                .replace("{med}", &encoded)
                .replace("{medication}", &encoded),
        ),
        None => Some(format!("https://chat.openai.com/?q={encoded}")),
    }
}

fn new_prescription_item_form() -> api::PrescriptionItemForm {
    api::PrescriptionItemForm::default()
}

#[component]
fn Prescriptions(status: Option<String>) -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    #[allow(unused_variables)]
    let sync = use_context::<Signal<SyncStatus>>();
    let navigator = use_navigator();
    let mut rows = use_signal(Vec::<api::Prescription>::new);
    let mut query = use_signal(String::new);
    let mut status = use_signal(|| status.clone().unwrap_or_default());
    let mut date = use_signal(String::new);
    let mut message = use_signal(String::new);
    #[allow(unused_mut)]
    let mut failed_rows = use_signal(Vec::<(String, String)>::new);
    let mut loading = use_signal(|| true);
    let mut loaded = use_signal(|| false);

    use_effect(move || {
        if !checked() {
            return;
        }
        if user().is_none() {
            navigator.replace(Route::AuthPage {});
            return;
        }
        let selected_status = status();
        let selected_date = date();
        loading.set(true);
        failed_rows.set(Vec::new());
        spawn(async move {
            #[cfg(feature = "desktop")]
            if selected_status == "pending_sync" {
                if let Ok(mut conn) = desktop_local::open_local_db() {
                    if let Ok(found) = desktop_local::list_prescriptions(&mut conn, "pending_sync")
                    {
                        let mut mapped = Vec::new();
                        for value in found {
                            if let Ok(prescription) =
                                serde_json::from_value::<api::Prescription>(value)
                            {
                                mapped.push(prescription);
                            }
                        }
                        rows.set(mapped);
                        message.set(String::new());
                        loading.set(false);
                        loaded.set(true);
                        return;
                    }
                }
            }
            #[cfg(feature = "desktop")]
            if selected_status == "failed" {
                if let Ok(mut conn) = desktop_local::open_local_db() {
                    if let Ok(found) = desktop_local::list_prescriptions(&mut conn, "failed") {
                        let mut mapped = Vec::new();
                        for value in found {
                            if let Ok(prescription) =
                                serde_json::from_value::<api::Prescription>(value)
                            {
                                mapped.push(prescription);
                            }
                        }
                        rows.set(mapped);
                        let mut errors = Vec::new();
                        if let Ok(all) = desktop_local::outbox_rows(&mut conn) {
                            let actor = desktop_local::get_meta(&mut conn, "session_profile").ok().flatten()
                                .and_then(|value| serde_json::from_str::<Value>(&value).ok())
                                .and_then(|value| value.pointer("/profile/id").and_then(Value::as_str).map(str::to_owned));
                            for value in all {
                                if value.get("status").and_then(serde_json::Value::as_str)
                                    == Some("failed")
                                {
                                    let operation = value
                                        .get("operation")
                                        .and_then(Value::as_str)
                                        .unwrap_or_default()
                                        .to_owned();
                                    let mut detail = value
                                        .get("lastError")
                                        .and_then(Value::as_str)
                                        .unwrap_or_default()
                                        .to_owned();
                                    if operation.contains("prescription") {
                                        let payload = value.get("payloadJson").and_then(Value::as_str)
                                            .and_then(|text| serde_json::from_str::<Value>(text).ok())
                                            .unwrap_or(Value::Null);
                                        if actor.as_deref().is_none() || actor.as_deref() != payload.get("createdBy").and_then(Value::as_str) {
                                            continue;
                                        }
                                        let prescription_id = payload.get("prescriptionId").and_then(Value::as_str)
                                            .or_else(|| value.get("entityId").and_then(Value::as_str))
                                            .unwrap_or_default();
                                        if desktop_local::get_prescription(&mut conn, prescription_id).ok().flatten().is_none() {
                                            detail = "La operación de receta no pudo sincronizarse.".to_owned();
                                        }
                                    }
                                    errors.push((operation, detail));
                                }
                            }
                        }
                        failed_rows.set(errors);
                        loading.set(false);
                        loaded.set(true);
                        return;
                    }
                }
            }
            match api::fetch_prescriptions("", &selected_status, &selected_date).await {
                Ok(found) => {
                    rows.set(found);
                    message.set(String::new());
                }
                Err(error) => {
                    message.set(if error.message().is_empty() {
                        "No se pudieron cargar las recetas.".to_owned()
                    } else {
                        error.to_string()
                    });
                    #[cfg(feature = "desktop")]
                    if let Ok(mut conn) = open_cache_for_network_error(&error).await {
                        if let Ok(found) = desktop_local::list_prescriptions(&mut conn, "") {
                            let mut mapped = Vec::new();
                            for value in found {
                                if let Ok(prescription) =
                                    serde_json::from_value::<api::Prescription>(value)
                                {
                                    mapped.push(prescription);
                                }
                            }
                            rows.set(mapped);
                        }
                    }
                }
            }
            loading.set(false);
            loaded.set(true);
        });
    });

    if !checked() || user().is_none() {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                LoadingState {}
            }
        };
    }
    let Some(profile) = actor() else {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    if !profile.can_read_prescriptions() {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                h1 { "Acceso denegado" }
                p { "Necesitas un rol en la clínica para consultar recetas." }
            }
        };
    }
    let search = query().trim().to_lowercase();
    let visible = rows()
        .into_iter()
        .filter(|row| search.is_empty() || row.patient_name.to_lowercase().contains(&search))
        .collect::<Vec<_>>();
    let retention_days = profile
        .clinic
        .as_ref()
        .and_then(|clinic| clinic.retention_days)
        .unwrap_or(30);
    #[cfg(feature = "desktop")]
    let desktop_offline = !sync().online;
    #[cfg(not(feature = "desktop"))]
    let desktop_offline = false;
    let selected_view = status();
    let local_view = selected_view == "pending_sync" || selected_view == "failed";
    let is_expired = |row: &api::Prescription| -> bool {
        if local_view || !desktop_offline {
            return false;
        }
        if !matches!(row.status.as_str(), "signed" | "superseded" | "voided") {
            return false;
        }
        let age_days = match chrono::DateTime::parse_from_rfc3339(&row.created_at)
            .map(|parsed| parsed.with_timezone(&chrono::Utc))
        {
            Ok(created) => (chrono::Utc::now() - created).num_days(),
            Err(_) => {
                match chrono::NaiveDate::parse_from_str(
                    row.created_at.get(..10).unwrap_or(&row.created_at),
                    "%Y-%m-%d",
                ) {
                    Ok(date) => (chrono::Utc::now().date_naive() - date).num_days(),
                    Err(_) => return false,
                }
            }
        };
        age_days > retention_days
    };
    let filtered = !query().trim().is_empty() || !status().is_empty() || !date().is_empty();

    rsx! {
        PageShell { id: "prescriptions-page".to_owned(),
            PageHeader {
                title: "Recetas".to_owned(),
                subtitle: Some("Historial con filtros por paciente, fecha y estado.".to_owned()),
                if profile.can_create_prescriptions() {
                    ButtonLink {
                        to: Route::PrescriptionNew { patient_id: None, template_id: None },
                        variant: ButtonVariant::Primary,
                        active_class: None,
                        extra_class: String::new(),
                        "Nueva receta"
                    }
                }
            }
            DraftConflictLinks {}
            FilterBar {
                SearchField {
                    label: "Paciente".to_owned(),
                    value: query(),
                    oninput: move |value| query.set(value),
                    placeholder: "Nombre del paciente".to_owned(),
                    wide: false,
                }
                SelectField {
                    label: "Estado".to_owned(),
                    value: status(),
                    onchange: move |value| status.set(value),
                    wide: false,
                    hint: None,
                    error: None,
                    disabled: false,
                    hide_label: false,
                    option { value: "", "Todos los estados" }
                    option { value: "draft", "Borradores" }
                    option { value: "signed", "Firmadas" }
                    option { value: "superseded", "Reemplazadas" }
                    option { value: "voided", "Anuladas" }
                    option { value: "pending_sync", "Pendientes de sincronización" }
                    option { value: "failed", "Con error de sincronización" }
                }
                TextField {
                    label: "Fecha".to_owned(),
                    value: date(),
                    oninput: move |value: String| date.set(value),
                    input_type: "date".to_owned(),
                    placeholder: String::new(),
                    wide: false,
                    hint: None,
                    error: None,
                    autocomplete: "off".to_owned(),
                    spellcheck: false,
                    required: false,
                    disabled: false,
                    readonly: false,
                    min: None,
                    max: None,
                    step: None,
                    hide_label: false,
                }
            }
            if !loaded() {
                LoadingState { label: "Cargando recetas...".to_owned() }
            }
            if loaded() && !message().is_empty() {
                ErrorText { text: message() }
            }
            if loaded() {
                if visible.is_empty() && message().is_empty() {
                    EmptyState {
                        title: "Sin recetas".to_owned(),
                        description: if filtered {
                            "No hay recetas para estos filtros.".to_owned()
                        } else {
                            "Todavía no hay recetas en esta clínica.".to_owned()
                        }
                    }
                } else {
                    for row in visible {
                        ListRow {
                            key: "{row.id}",
                            title: row.patient_name.clone(),
                            meta: {
                                let mut parts = vec![
                                    prescription_status_label(&row.status).to_owned(),
                                    format_date(&row.created_at),
                                ];
                                if let Some(number) = row.rx_number {
                                    parts.push(format!("No. {number}"));
                                }
                                parts
                            },
                            badge: Some(rsx! {
                                PrescriptionStatusBadge { status: row.status.clone() }
                                if selected_view == "pending_sync" {
                                    Badge { tone: BadgeTone::Cream, "Provisional · PENDIENTE DE SINCRONIZACIÓN" }
                                }
                            }),
                            ButtonLink {
                                to: Route::PrescriptionDetail { id: row.id.clone() },
                                variant: ButtonVariant::Secondary,
                                active_class: None,
                                extra_class: String::new(),
                                "Abrir"
                            }
                            if matches!(row.status.as_str(), "signed" | "superseded" | "voided") {
                                if is_expired(&row) {
                                    a {
                                        class: "ui-button ui-button--secondary",
                                        aria_disabled: "true",
                                        tabindex: "-1",
                                        "Descargar PDF"
                                    }
                                    a {
                                        class: "ui-button ui-button--secondary",
                                        aria_disabled: "true",
                                        tabindex: "-1",
                                        "Imprimir"
                                    }
                                    HintText { text: "Requiere conexión para regenerar esta receta.".to_owned() }
                                } else {
                                    LinkAction {
                                        href: format!("/api/prescriptions/{}/pdf", row.id),
                                        variant: ButtonVariant::Secondary,
                                        target: None,
                                        rel: None,
                                        extra_class: String::new(),
                                        "Descargar PDF"
                                    }
                                    LinkAction {
                                        href: format!("/api/prescriptions/{}/pdf", row.id),
                                        variant: ButtonVariant::Secondary,
                                        target: Some("_blank".to_owned()),
                                        rel: Some("noopener noreferrer".to_owned()),
                                        extra_class: String::new(),
                                        "Imprimir"
                                    }
                                }
                            }
                        }
                    }
                }
                if !failed_rows().is_empty() {
                    SectionCard {
                        title: "Errores de sincronización".to_owned(),
                        description: None,
                        for (at, (operation, detail)) in failed_rows().into_iter().enumerate() {
                            ListRow {
                                key: "{at}",
                                title: operation,
                                meta: vec![detail],
                                badge: None,
                                span {}
                            }
                        }
                    }
                }
            }
        }
    }
}

fn eligible_prescription_version(template: &api::Template) -> Option<&api::TemplateVersion> {
    template.current_version.as_ref().filter(|version| {
        template.status != "archived"
            && version.status == "published"
            && template.current_version_id.as_deref() == Some(version.id.as_str())
            && version.template_id == template.id
    })
}

#[component]
fn PrescriptionNew(patient_id: Option<String>, template_id: Option<String>) -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    #[cfg(feature = "desktop")]
    let mut sync = use_context::<Signal<SyncStatus>>();
    let navigator = use_navigator();
    let mut patients = use_signal(Vec::<api::Patient>::new);
    let mut templates = use_signal(Vec::<api::Template>::new);
    let mut selected_patient = use_signal(String::new);
    let mut selected_template = use_signal(String::new);
    let mut route_query = use_signal(|| (patient_id.clone(), template_id.clone()));
    let mut patient_chosen = use_signal(|| false);
    let mut template_chosen = use_signal(|| false);
    let mut patient_normalized = use_signal(|| false);
    let mut template_normalized = use_signal(|| false);
    let mut diagnosis_edited = use_signal(|| false);
    let mut diagnosis = use_signal(String::new);
    let mut recetario_type = use_signal(|| "ambulatorio".to_owned());
    let mut validity_days = use_signal(String::new);
    let mut warning_signs = use_signal(String::new);
    let mut instructions = use_signal(String::new);
    let mut message = use_signal(String::new);
    let mut saving = use_signal(|| false);
    let mut loading_started = use_signal(|| false);
    let mut patients_loaded = use_signal(|| false);
    let mut templates_loaded = use_signal(|| false);
    let loaded = use_memo(move || patients_loaded() && templates_loaded());
    let mut patient_error = use_signal(String::new);
    let mut template_error = use_signal(String::new);
    let prefill = use_memo(move || {
        let version_id = selected_template();
        if version_id.is_empty() {
            return Ok(None);
        }
        let templates = templates.read();
        let version = templates
            .iter()
            .filter_map(eligible_prescription_version)
            .find(|version| version.id == version_id)
            .ok_or_else(|| "La plantilla ya no está disponible. Selecciona otra plantilla.".to_owned())?;
        let document = forms::prescription_prefill(&version.doc_json, &version.variables_spec)
            .map_err(|_| "No se pudo cargar la plantilla. Selecciona otra plantilla o pide que corrijan su contenido.".to_owned())?;
        let keys = version.variables_spec.as_array().unwrap().iter()
            .map(|key| key.as_str().unwrap().to_owned()).collect::<Vec<_>>();
        Ok::<_, String>(Some((document, keys)))
    });

    use_effect(use_reactive((&patient_id, &template_id), move |query| {
        route_query.set(query);
        patient_chosen.set(false);
        template_chosen.set(false);
        patient_normalized.set(false);
        template_normalized.set(false);
        selected_patient.set(String::new());
        selected_template.set(String::new());
        message.set(String::new());
    }));

    use_effect(move || {
        if loading_started() || !checked() {
            return;
        }
        if user().is_none() {
            navigator.replace(Route::AuthPage {});
            return;
        }
        let Some(current_profile) = actor() else {
            return;
        };
        if !current_profile.can_create_prescriptions() {
            return;
        }
        loading_started.set(true);
        spawn(async move {
            if let Ok(found) = api::fetch_patients("").await {
                patients.set(found)
            } else {
                #[cfg(feature = "desktop")]
                {
                    if let Ok(mut conn) = desktop_local::open_local_db() {
                        if let Ok(found) = desktop_local::list_patients(&mut conn) {
                            let mut mapped = Vec::new();
                            for value in found {
                                if let Ok(patient) = serde_json::from_value::<api::Patient>(value) {
                                    mapped.push(patient);
                                }
                            }
                            patients.set(mapped);
                        } else {
                            patient_error.set("No se pudieron cargar los pacientes.".to_owned());
                        }
                    } else {
                        patient_error.set("No se pudieron cargar los pacientes.".to_owned());
                    }
                }
                #[cfg(not(feature = "desktop"))]
                patient_error.set("No se pudieron cargar los pacientes.".to_owned());
            }
            patients_loaded.set(true);
        });
        spawn(async move {
            if let Ok(found) = api::fetch_templates().await {
                templates.set(found)
            } else {
                #[cfg(feature = "desktop")]
                {
                    if let Ok(mut conn) = desktop_local::open_local_db() {
                        if let Ok(found) = desktop_local::list_templates(&mut conn) {
                            let mut mapped = Vec::new();
                            for value in found {
                                if let Ok(template) = serde_json::from_value::<api::Template>(value)
                                {
                                    mapped.push(template);
                                }
                            }
                            templates.set(mapped);
                        } else {
                            template_error.set("No se pudieron cargar las plantillas.".to_owned());
                        }
                    } else {
                        template_error.set("No se pudieron cargar las plantillas.".to_owned());
                    }
                }
                #[cfg(not(feature = "desktop"))]
                template_error.set("No se pudieron cargar las plantillas.".to_owned());
            }
            templates_loaded.set(true);
        });
    });

    use_effect(move || {
        let (patient_query, template_query) = route_query();
        if patients_loaded() && !patient_normalized() {
            patient_normalized.set(true);
            if !patient_chosen() {
                let query = patient_query.as_deref().unwrap_or_default();
                selected_patient.set(
                    patients.read().iter().find(|patient| patient.id == query)
                        .map(|patient| patient.id.clone()).unwrap_or_default(),
                );
            }
        }
        if templates_loaded() && !template_normalized() {
            template_normalized.set(true);
            if !template_chosen() {
                let query = template_query.as_deref().unwrap_or_default();
                selected_template.set(
                    templates.read().iter().find_map(|template| {
                        let version = eligible_prescription_version(template)?;
                        (template.id == query || version.id == query).then(|| version.id.clone())
                    }).unwrap_or_default(),
                );
            }
        }
    });

    use_effect(move || {
        let selected = prefill();
        if !diagnosis_edited() {
            diagnosis.set(selected.ok().flatten().map(|(document, _)| document.diagnosis).unwrap_or_default());
        }
    });

    if !checked() || user().is_none() {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                LoadingState {}
            }
        };
    }
    let Some(profile) = actor() else {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    if !profile.can_create_prescriptions() {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                PageHeader {
                    title: "Nueva receta".to_owned(),
                    subtitle: None
                }
                Notice { tone: NoticeTone::Error,
                    p { strong { "Acceso denegado" } }
                    p { "Solo doctor o enfermería pueden crear recetas." }
                }
                ButtonLink {
                    to: Route::Prescriptions { status: None },
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Volver a recetas"
                }
            }
        };
    }

    let published = templates()
        .into_iter()
        .filter(|template| eligible_prescription_version(template).is_some())
        .collect::<Vec<_>>();
    let selection_prefill = prefill();
    let prefill_error = selection_prefill.as_ref().err().cloned();
    let (prefill_medications, prefill_variables) = selection_prefill.ok().flatten()
        .map(|(document, keys)| (document.medications, keys)).unwrap_or_default();
    let patients_empty = loaded() && patient_error().is_empty() && patients().is_empty();
    let published_empty = loaded() && template_error().is_empty() && published.is_empty();

    rsx! {
        PageShell { id: "prescriptions-page".to_owned(),
            PageHeader {
                title: "Nueva receta".to_owned(),
                subtitle: Some("Paciente y plantilla publicada.".to_owned()),
                ButtonLink {
                    to: Route::Prescriptions { status: None },
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Cancelar"
                }
            }
            Card {
                FormGrid { columns: FormColumns::Two,
                    SelectField {
                        label: "Paciente".to_owned(),
                        value: selected_patient(),
                        onchange: move |value| {
                            patient_chosen.set(true);
                            selected_patient.set(value);
                            message.set(String::new());
                        },
                        wide: false,
                        hint: if patients_empty {
                            Some("No hay pacientes disponibles.".to_owned())
                        } else {
                            None
                        },
                        error: if patient_error().is_empty() {
                            None
                        } else {
                            Some(patient_error())
                        },
                        disabled: false,
                        hide_label: false,
                        option { value: "", "Selecciona un paciente" }
                        for patient in patients() {
                            option { value: "{patient.id}", "{patient.full_name}" }
                        }
                    }
                    SelectField {
                        label: "Plantilla".to_owned(),
                        value: selected_template(),
                        onchange: move |value| {
                            template_chosen.set(true);
                            selected_template.set(value);
                            message.set(String::new());
                        },
                        wide: false,
                        hint: if published_empty {
                            Some("No hay plantillas publicadas.".to_owned())
                        } else {
                            None
                        },
                        error: if template_error().is_empty() {
                            None
                        } else {
                            Some(template_error())
                        },
                        disabled: false,
                        hide_label: false,
                        option { value: "", "Selecciona una plantilla" }
                        for template in published {
                            option {
                                value: "{template.current_version_id.clone().unwrap_or_default()}",
                                "{template.name}"
                            }
                        }
                    }
                    TextAreaField {
                        label: "Diagnóstico".to_owned(),
                        value: diagnosis(),
                        oninput: move |value: String| {
                            diagnosis_edited.set(true);
                            diagnosis.set(value);
                        },
                        placeholder: String::new(),
                        wide: false,
                        hint: None,
                        error: None,
                        required: false,
                        disabled: false,
                        readonly: false,
                        hide_label: false,
                        rows: None,
                    }
                    SelectField {
                        label: "Tipo de recetario".to_owned(),
                        value: recetario_type(),
                        onchange: move |value: String| recetario_type.set(value),
                        wide: false,
                        hint: None,
                        error: None,
                        disabled: false,
                        hide_label: false,
                        option { value: "ambulatorio", "Ambulatorio" }
                    }
                    SelectField {
                        label: "Vigencia".to_owned(),
                        value: validity_days(),
                        onchange: move |value: String| validity_days.set(value),
                        wide: false,
                        hint: None,
                        error: None,
                        disabled: false,
                        hide_label: false,
                        option { value: "", "Sin vigencia" }
                        option { value: "1", "1 día" }
                        option { value: "3", "3 días" }
                    }
                    TextAreaField {
                        label: "Signos de alarma".to_owned(),
                        value: warning_signs(),
                        oninput: move |value: String| warning_signs.set(value),
                        placeholder: String::new(),
                        wide: false,
                        hint: None,
                        error: None,
                        required: false,
                        disabled: false,
                        readonly: false,
                        hide_label: false,
                        rows: None,
                    }
                    TextAreaField {
                        label: "Recomendaciones no farmacológicas".to_owned(),
                        value: instructions(),
                        oninput: move |value: String| instructions.set(value),
                        placeholder: String::new(),
                        wide: true,
                        hint: None,
                        error: None,
                        required: false,
                        disabled: false,
                        readonly: false,
                        hide_label: false,
                        rows: None,
                    }
                }
                if !prefill_medications.is_empty() {
                    div { class: "ui-stack",
                        HintText { text: "Medicamentos de la plantilla:".to_owned() }
                        for medication in prefill_medications.iter().filter(|medication| !medication.name.trim().is_empty()) {
                            p {
                                "{forms::medication_line(&medication).unwrap_or_default()}"
                            }
                        }
                    }
                }
                if !prefill_variables.is_empty() {
                    div { class: "ui-stack",
                        HintText { text: "Variables de la plantilla:".to_owned() }
                        for key in prefill_variables {
                            p { "{forms::variable_label(&key)} — {key}" }
                        }
                    }
                }
            }
            if let Some(error) = prefill_error {
                ErrorText { text: error }
            }
            if !message().is_empty() {
                ErrorText { text: message() }
            }
            ActionRow {
                Button {
                    disabled: saving() || prefill.read().is_err(),
                    loading: saving(),
                    onclick: move |_| {
                        if saving() {
                            return;
                        }
                        let patient = selected_patient();
                        let template = selected_template();
                        if !patients.read().iter().any(|found| found.id == patient)
                            || !templates.read().iter().filter_map(eligible_prescription_version).any(|version| version.id == template)
                        {
                            message.set("Selecciona paciente y plantilla.".to_string());
                            return;
                        }
                        match &*prefill.read() {
                            Ok(Some(_)) => {}
                            _ => {
                                message.set("No se pudo cargar la plantilla. Selecciona otra plantilla.".to_owned());
                                return;
                            }
                        }
                        saving.set(true);
                        message.set(String::new());
                        let diagnosis = diagnosis();
                        let validity = match validity_days().as_str() {
                            "1" => "1 DIA".to_owned(),
                            "3" => "3 DIAS".to_owned(),
                            _ => String::new(),
                        };
                        let recetario_type = recetario_type();
                        let validity_days = validity_days();
                        let warning_signs = warning_signs();
                        let instructions = instructions();
                        let profile_clone = profile.clone();
                        let _ = &profile_clone;
                        spawn(async move {
                            if !http::is_server_reachable().await {
                                #[cfg(feature = "desktop")]
                                {
                                    saving.set(false);
                                    match desktop_local::open_local_db().and_then(|mut conn| {
                                        desktop_local::create_local_prescription_with_fields(
                                            &mut conn,
                                            &patient,
                                            &template,
                                            &profile_clone.clinic.as_ref().map(|clinic| clinic.id.clone()).unwrap_or_default(),
                                            profile_clone.doctor.as_ref().map(|doctor| doctor.id.clone()).as_deref(),
                                            &diagnosis,
                                            &validity,
                                            &instructions,
                                            &profile_clone.profile.id,
                                            &recetario_type,
                                            validity_days.parse::<i32>().ok(),
                                            &warning_signs,
                                        )
                                    }) {
                                        Ok(created) => {
                                            sync.set(probe_sync_status().await);
                                            navigator.push(Route::PrescriptionDetail { id: created.id });
                                        }
                                        Err(error) => message.set(error),
                                    }
                                    return;
                                }
                            }
                            match api::create_prescription(
                                &patient,
                                &template,
                                "",
                                &diagnosis,
                                &validity,
                                &recetario_type,
                                &validity_days,
                                &warning_signs,
                                &instructions,
                            )
                            .await
                            {
                                Ok(prescription) => {
                                    saving.set(false);
                                    navigator.push(Route::PrescriptionDetail {
                                        id: prescription.id,
                                    });
                                }
                                Err(error) => {
                                    saving.set(false);
                                    message.set(error);
                                }
                            }
                        });
                    },
                    if saving() { "Creando..." } else { "Crear borrador" }
                }
            }
        }
    }
}

fn reload_prescription(
    mut prescription: Signal<Option<api::Prescription>>,
    mut items: Signal<Vec<api::PrescriptionItemForm>>,
    mut message: Signal<String>,
    id: String,
) {
    spawn(async move {
        match api::fetch_prescription(&id).await {
            Ok(found) => {
                items.set(
                    found
                        .items
                        .iter()
                        .map(|item| api::PrescriptionItemForm {
                            id: Some(item.id.clone()),
                            med_name: item.med_name.clone(),
                            dose: item.dose.clone().unwrap_or_default(),
                            route: item.route.clone().unwrap_or_default(),
                            frequency: item.frequency.clone().unwrap_or_default(),
                            duration: item.duration.clone().unwrap_or_default(),
                            quantity: item.quantity.clone().unwrap_or_default(),
                            quantity_number: item
                                .quantity_number
                                .map(|n| n.to_string())
                                .unwrap_or_default(),
                            notes: item.notes.clone().unwrap_or_default(),
                        })
                        .collect(),
                );
                prescription.set(Some(found));
            }
            Err(error) => {
                #[cfg(feature = "desktop")]
                if let Ok(mut conn) = open_cache_for_network_error(&error).await {
                    if let Ok(found) = desktop_local::list_prescriptions(&mut conn, "") {
                        for value in found {
                            if value.get("id").and_then(Value::as_str) != Some(id.as_str()) {
                                continue;
                            }
                            if let Ok(mapped) = serde_json::from_value::<api::Prescription>(value) {
                                let local_items =
                                    desktop_local::local_prescription_items(&mut conn, &id)
                                        .ok()
                                        .unwrap_or_default();
                                items.set(
                                    local_items
                                        .into_iter()
                                        .map(|item| api::PrescriptionItemForm {
                                            id: item
                                                .get("id")
                                                .and_then(Value::as_str)
                                                .map(str::to_owned),
                                            med_name: item
                                                .get("medName")
                                                .and_then(Value::as_str)
                                                .unwrap_or_default()
                                                .to_owned(),
                                            dose: item
                                                .get("dose")
                                                .and_then(Value::as_str)
                                                .unwrap_or_default()
                                                .to_owned(),
                                            route: item
                                                .get("route")
                                                .and_then(Value::as_str)
                                                .unwrap_or_default()
                                                .to_owned(),
                                            frequency: item
                                                .get("frequency")
                                                .and_then(Value::as_str)
                                                .unwrap_or_default()
                                                .to_owned(),
                                            duration: item
                                                .get("duration")
                                                .and_then(Value::as_str)
                                                .unwrap_or_default()
                                                .to_owned(),
                                            quantity: item
                                                .get("quantity")
                                                .and_then(Value::as_str)
                                                .unwrap_or_default()
                                                .to_owned(),
                                            quantity_number: item
                                                .get("quantityNumber")
                                                .and_then(Value::as_str)
                                                .unwrap_or_default()
                                                .to_owned(),
                                            notes: item
                                                .get("notes")
                                                .and_then(Value::as_str)
                                                .unwrap_or_default()
                                                .to_owned(),
                                        })
                                        .collect(),
                                );
                                prescription.set(Some(mapped));
                            }
                            break;
                        }
                    }
                }
                if prescription().is_none() {
                    message.set(error.to_string());
                }
            }
        }
    });
}

#[cfg(feature = "desktop")]
fn offline_preview_variables(
    prescription: &Value,
    patient: Option<&Value>,
    clinic: Option<&Value>,
    profile: &Me,
    issued_at: &str,
    medications: &[forms::MedicationBlock],
) -> Vec<api::PreviewVariable> {
    use chrono::Datelike;

    let missing = "—".to_owned();
    let field = |row: Option<&Value>, key: &str| {
        row.and_then(|value| value.get(key))
            .and_then(Value::as_str)
            .unwrap_or("—")
            .to_owned()
    };
    let ecuador = chrono::FixedOffset::west_opt(5 * 3600).unwrap();
    let issued = chrono::DateTime::parse_from_rfc3339(issued_at)
        .ok()
        .map(|moment| moment.with_timezone(&ecuador));
    let date = issued
        .as_ref()
        .map(|moment| moment.format("%d-%m-%Y").to_string())
        .unwrap_or_else(|| issued_at.to_owned());
    let time = issued
        .as_ref()
        .map(|moment| moment.format("%H:%M").to_string())
        .unwrap_or_else(|| issued_at.to_owned());
    let birth = patient
        .and_then(|row| row.get("birthDate"))
        .and_then(Value::as_str)
        .and_then(|value| chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").ok());
    let on = chrono::NaiveDate::parse_from_str(&date, "%d-%m-%Y").ok();
    let ages = birth
        .zip(on)
        .filter(|(birth, on)| birth <= on)
        .map(|(birth, on)| {
            let before_birthday = (on.month(), on.day()) < (birth.month(), birth.day());
            let years = on.year() - birth.year() - i32::from(before_birthday);
            let mut cursor = birth
                .with_year(on.year() - i32::from(before_birthday))
                .unwrap_or(birth);
            let mut months = 0;
            while let Some(next) = cursor.checked_add_months(chrono::Months::new(1)) {
                if next > on {
                    break;
                }
                cursor = next;
                months += 1;
            }
            (
                format!("{years} años"),
                format!("{years}a {months}m {}d", (on - cursor).num_days()),
            )
        });
    let doctor = profile.doctor.as_ref().filter(|doctor| {
        prescription.get("doctorId").and_then(Value::as_str) == Some(doctor.id.as_str())
    });
    let doctor_field = |value: Option<&str>| value.unwrap_or("—").to_owned();
    let contact = doctor
        .map(|doctor| {
            [doctor.phone.as_deref(), doctor.email.as_deref()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ")
        })
        .unwrap_or_default();
    let number = prescription
        .get("rxNumber")
        .and_then(Value::as_i64)
        .map(|number| format!("{number:06}"))
        .unwrap_or_else(|| "PENDIENTE".to_owned());
    let recetario = field(Some(prescription), "recetarioType");
    let validity = prescription
        .get("validityDays")
        .and_then(Value::as_i64)
        .map(|days| format!("{days} DIA{}", if days == 1 { "" } else { "S" }))
        .unwrap_or_else(|| missing.clone());
    let medication_names = medications
        .iter()
        .map(|item| item.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    [
        (
            "patient.name",
            patient
                .map(|_| field(patient, "fullName"))
                .unwrap_or_else(|| "Paciente eliminado".to_owned()),
        ),
        ("patient.national_id", field(patient, "nationalId")),
        (
            "patient.age",
            ages.as_ref()
                .map(|age| age.0.clone())
                .unwrap_or_else(|| missing.clone()),
        ),
        (
            "patient.age_detail",
            ages.map(|age| age.1).unwrap_or_else(|| missing.clone()),
        ),
        ("patient.sex", field(patient, "sex")),
        ("patient.hcl", field(patient, "medicalRecordNo")),
        ("patient.allergies", field(patient, "allergies")),
        (
            "doctor.name",
            doctor
                .map(|_| profile.profile.display_name.clone())
                .unwrap_or_else(|| missing.clone()),
        ),
        (
            "doctor.specialty",
            doctor_field(doctor.and_then(|value| value.specialty.as_deref())),
        ),
        (
            "doctor.national_id",
            doctor_field(doctor.and_then(|value| value.national_id.as_deref())),
        ),
        (
            "doctor.license_no",
            doctor_field(doctor.and_then(|value| value.license_no.as_deref())),
        ),
        ("doctor.contact", contact),
        (
            "clinic.name",
            clinic
                .map(|_| field(clinic, "name"))
                .or_else(|| {
                    profile
                        .clinic
                        .as_ref()
                        .filter(|value| {
                            prescription.get("clinicId").and_then(Value::as_str)
                                == Some(value.id.as_str())
                        })
                        .map(|value| value.name.clone())
                })
                .unwrap_or_else(|| missing.clone()),
        ),
        ("clinic.address", field(clinic, "address")),
        ("clinic.phone", field(clinic, "phone")),
        ("prescription.number", number),
        ("prescription.date", date),
        ("prescription.time", time),
        (
            "prescription.recetario_type",
            if recetario.trim().is_empty() {
                missing.clone()
            } else {
                recetario.to_uppercase()
            },
        ),
        ("prescription.validity", validity),
        (
            "prescription.diagnosis",
            field(Some(prescription), "diagnosis"),
        ),
        (
            "prescription.warning_signs",
            field(Some(prescription), "warningSigns"),
        ),
        (
            "prescription.instructions",
            field(Some(prescription), "instructions"),
        ),
        (
            "medications[]",
            if medication_names.is_empty() {
                missing
            } else {
                medication_names
            },
        ),
    ]
    .into_iter()
    .map(|(key, value)| api::PreviewVariable {
        key: key.to_owned(),
        value,
    })
    .collect()
}

#[cfg(feature = "desktop")]
fn build_local_preview(
    mut conn: &mut diesel::sqlite::SqliteConnection,
    load_id: &str,
    current_profile: &Me,
) -> Result<Option<api::PrescriptionPreview>, String> {
    let Some(found) = desktop_local::get_prescription(&mut conn, load_id)? else {
        return Ok(None);
    };
    if found.get("status").and_then(Value::as_str) != Some("draft") {
        return desktop_local::issued_snapshot_preview(conn, &found).map(Some);
    }
                            let status = found
                                .get("status")
                                .and_then(Value::as_str)
                                .unwrap_or("draft")
                                .to_owned();
                            let rx_number = found
                                .get("rxNumber")
                                .and_then(Value::as_i64)
                                .map(|value| value as i32);
                            let version_id = found
                                .get("templateVersionId")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_owned();
                            let version =
                                desktop_local::get_template_version(&mut conn, &version_id)
                                    .ok()
                                    .flatten();
                            let doc_json = version
                                .as_ref()
                                .and_then(|version| version.get("docJson"))
                                .and_then(Value::as_str)
                                .map(str::to_owned)
                                .unwrap_or_else(forms::default_document_json);
                            let margin_mm = forms::template_theme_margin(
                                version
                                    .as_ref()
                                    .and_then(|version| version.get("theme"))
                                    .and_then(Value::as_str),
                            );
                            let patient_id = found
                                .get("patientId")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_owned();
                            let patient = desktop_local::list_patients(&mut conn)
                                .ok()
                                .unwrap_or_default()
                                .into_iter()
                                .find(|patient| {
                                    patient.get("id").and_then(Value::as_str)
                                        == Some(patient_id.as_str())
                                });
                            let clinic =
                                found
                                    .get("clinicId")
                                    .and_then(Value::as_str)
                                    .and_then(|id| {
                                        desktop_local::get_clinic(&mut conn, id).ok().flatten()
                                    });
                            let issued_at = found
                                .get("signedAt")
                                .and_then(Value::as_str)
                                .or_else(|| found.get("createdAt").and_then(Value::as_str))
                                .unwrap_or_default()
                                .to_owned();
                            let medications: Vec<forms::MedicationBlock> =
                                desktop_local::local_prescription_items(&mut conn, &load_id)
                                    .ok()
                                    .unwrap_or_default()
                                    .into_iter()
                                    .map(|item| forms::MedicationBlock {
                                        name: item
                                            .get("medName")
                                            .and_then(Value::as_str)
                                            .unwrap_or_default()
                                            .to_owned(),
                                        dose: item
                                            .get("dose")
                                            .and_then(Value::as_str)
                                            .unwrap_or_default()
                                            .to_owned(),
                                        route: item
                                            .get("route")
                                            .and_then(Value::as_str)
                                            .unwrap_or_default()
                                            .to_owned(),
                                        frequency: item
                                            .get("frequency")
                                            .and_then(Value::as_str)
                                            .unwrap_or_default()
                                            .to_owned(),
                                        duration: item
                                            .get("duration")
                                            .and_then(Value::as_str)
                                            .unwrap_or_default()
                                            .to_owned(),
                                        quantity: item
                                            .get("quantity")
                                            .and_then(Value::as_str)
                                            .unwrap_or_default()
                                            .to_owned(),
                                        quantity_number: item
                                            .get("quantityNumber")
                                            .and_then(Value::as_i64)
                                            .map(|value| value as i32),
                                        notes: item
                                            .get("notes")
                                            .and_then(Value::as_str)
                                            .unwrap_or_default()
                                            .to_owned(),
                                    })
                                    .collect();
                            let variables = offline_preview_variables(
                                &found,
                                patient.as_ref(),
                                clinic.as_ref(),
                                &current_profile,
                                &issued_at,
                                &medications,
                            );
                            let local_preview = api::PrescriptionPreview {
                                id: load_id.to_owned(),
                                status,
                                rx_number,
                                verification_code: None,
                                issued_at,
                                provisional: true,
                                doc_json,
                                margin_mm,
                                variables,
                                medications,
                                qr_data_url: None,
                                image_sources: Vec::new(),
                            };
    Ok(Some(local_preview))
}

#[component]
fn PrescriptionPreview(id: String) -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let mut sync = use_context::<Signal<SyncStatus>>();
    let navigator = use_navigator();
    let mut preview = use_signal(|| None::<api::PrescriptionPreview>);
    let mut prescription = use_signal(|| None::<api::Prescription>);
    let mut message = use_signal(String::new);
    let mut signing = use_signal(|| false);
    let mut needs_ack = use_signal(|| false);
    let mut hint_text = use_signal(String::new);
    let prescription_id = id.clone();

    use_effect(move || {
        if !checked() {
            return;
        }
        if user().is_none() {
            navigator.replace(Route::AuthPage {});
            return;
        }
        let Some(current_profile) = actor() else {
            return;
        };
        if !current_profile.can_read_prescriptions() {
            return;
        }
        let load_id = prescription_id.clone();
        spawn(async move {
            match api::fetch_prescription(&load_id).await {
                Ok(found) => prescription.set(Some(found)),
                Err(_error) => {
                #[cfg(feature = "desktop")]
                if let Ok(mut conn) = open_cache_for_network_error(&_error).await {
                    if let Ok(Some(found)) = desktop_local::get_prescription(&mut conn, &load_id) {
                        if let Ok(parsed) = serde_json::from_value(found) {
                            prescription.set(Some(parsed));
                        }
                    }
                }
                }
            }
            match api::fetch_prescription_preview(&load_id).await {
                Ok(found) => preview.set(Some(found)),
                Err(error) => {
                    #[cfg(feature = "desktop")]
                    if let Ok(mut conn) = open_cache_for_network_error(&error).await {
                        match build_local_preview(&mut conn, &load_id, &current_profile) {
                            Ok(Some(local_preview)) => {
                                preview.set(Some(local_preview));
                                message.set(String::new());
                            }
                            Err(local_error) => {
                                message.set(local_error);
                                return;
                            }
                            Ok(None) => {}
                        }
                    }
                    if preview().is_none() {
                        message.set(if error.message().is_empty() {
                            "No se pudo cargar la vista previa.".to_owned()
                        } else {
                            error.to_string()
                        });
                    }
                }
            }
        });
    });

    if !checked() || user().is_none() {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                LoadingState {}
            }
        };
    }
    let Some(profile) = actor() else {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    if !profile.can_read_prescriptions() {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                Notice { tone: NoticeTone::Error,
                    p { strong { "Acceso denegado" } }
                    p { "No tienes permiso para ver esta receta." }
                }
            }
        };
    }
    let Some(current) = preview() else {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                PageHeader { title: "Vista previa A4".to_owned(), subtitle: None }
                if message().is_empty() {
                    LoadingState { label: "Cargando vista previa...".to_owned() }
                } else {
                    ErrorText {
                        text: if message().is_empty() {
                            "No se pudo cargar la vista previa.".to_owned()
                        } else {
                            message()
                        }
                    }
                    ButtonLink {
                        to: Route::Prescriptions { status: None },
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: String::new(),
                        "Volver a recetas"
                    }
                }
            }
        };
    };
    let is_draft = current.status == "draft";
    let can_sign = is_draft && profile.can_sign_prescriptions();
    let profile_for_ack = profile.clone();
    let subtitle = {
        let status_label = match current.status.as_str() {
            "draft" | "signed" | "superseded" | "voided" | "pending_sync" => {
                prescription_status_label(&current.status).to_owned()
            }
            _ => "Desconocida".to_owned(),
        };
        let mut parts = vec![status_label];
        if let Some(number) = current.rx_number {
            parts.push(format!("No. {number}"));
        }
        parts.push(current.issued_at.clone());
        parts.join(" · ")
    };
    let patient_name = current
        .variables
        .iter()
        .find(|variable| variable.key == "patient.name")
        .map(|variable| variable.value.clone())
        .unwrap_or_else(|| "Receta".to_owned());
    let values: Vec<(String, String)> = current
        .variables
        .iter()
        .map(|variable| (variable.key.clone(), variable.value.clone()))
        .collect();
    let image_sources: Vec<(String, String)> = current
        .image_sources
        .iter()
        .map(|source| (source.asset_id.clone(), source.data_url.clone()))
        .collect();
    let meta = forms::DocumentMeta {
        verification_code: current.verification_code.clone(),
        rx_number: current.rx_number,
        issued_at: Some(current.issued_at.clone()),
        provisional: current.provisional,
        qr_data_url: current.qr_data_url.clone(),
    };
    let pdf_url = format!("/api/prescriptions/{}/pdf", current.id);
    let preview_id = current.id.clone();
    let pdf_doc = current.doc_json.clone();
    let pdf_values = values.clone();
    let pdf_meds = current.medications.clone();
    let pdf_rx = current.rx_number;
    let pdf_issued = current.issued_at.clone();
    let pdf_margin = current.margin_mm;

    rsx! {
        PageShell { id: "prescriptions-page".to_owned(),
            PageHeader {
                title: format!("Vista previa A4 — {patient_name}"),
                subtitle: Some(subtitle),
                ButtonLink {
                    to: Route::PrescriptionDetail { id: current.id.clone() },
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Volver a la receta"
                }
            }
            ActionRow {
                if can_sign {
                    Button {
                        variant: ButtonVariant::Primary,
                        disabled: signing(),
                        loading: signing(),
                        onclick: {
                            let preview_id = preview_id.clone();
                            move |_| {
                                if signing() {
                                    return;
                                }
                                signing.set(true);
                                        needs_ack.set(false);
                                        let preview_id = preview_id.clone();
                                        let offline = prescription()
                                            .map(|found| (found, profile.clone()));
                                        spawn(async move {
                                            match sign_prescription_dispatch(
                                                &preview_id, false, offline,
                                            )
                                            .await
                                            {
                                                Ok(signed) => {
                                                    signing.set(false);
                                                    sync.set(probe_sync_status().await);
                                                    prescription.set(Some(signed));
                                                }
                                                Err(error) => {
                                                    signing.set(false);
                                                    if error.contains("variables desconocidas") {
                                                        needs_ack.set(true);
                                                    }
                                                    message.set(error);
                                                }
                                            }
                                        });
                                    }
                                },
                                if signing() { "Firmando..." } else { "Firmar y emitir" }
                            }
                            if needs_ack() {
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    onclick: {
                                        let preview_id = preview_id.clone();
                                        move |_| {
                                            let preview_id = preview_id.clone();
                                            let offline = prescription().map(|found| {
                                                (found, profile_for_ack.clone())
                                            });
                                            spawn(async move {
                                                match sign_prescription_dispatch(
                                                    &preview_id, true, offline,
                                                )
                                                .await
                                                {
                                                    Ok(signed) => {
                                                        needs_ack.set(false);
                                                        sync.set(probe_sync_status().await);
                                                        prescription.set(Some(signed));
                                                    }
                                                    Err(error) => message.set(error),
                                                }
                                            });
                                        }
                                    },
                                    "Firmar reconociendo las advertencias"
                                }
                            }
                    } else if !is_draft {
                        LinkAction {
                            href: pdf_url.clone(),
                            variant: ButtonVariant::Primary,
                            target: None,
                            rel: None,
                            "Descargar PDF"
                        }
                        LinkAction {
                            href: pdf_url.clone(),
                            variant: ButtonVariant::Secondary,
                            target: Some("_blank".to_owned()),
                            rel: Some("noopener noreferrer".to_owned()),
                            "Imprimir"
                        }
                        if cfg!(feature = "desktop") || current.provisional {
                            Button {
                                variant: ButtonVariant::Secondary,
                                onclick: move |_| {
                                    let inputs_doc = pdf_doc.clone();
                                    let inputs_values = pdf_values.clone();
                                    let inputs_meds = pdf_meds.clone();
                                    let inputs_number = pdf_rx;
                                    let inputs_issued = pdf_issued.clone();
                                    let inputs_margin = pdf_margin;
                                    let inputs_title = format!("Receta-{preview_id}.pdf");
                                    #[cfg(feature = "desktop")]
                                    let local_pdf_id = preview_id.clone();
                                    spawn(async move {
                                        #[cfg(any(feature = "server", feature = "desktop"))]
                                        {
                                            let cached_assets: Vec<(String, Vec<u8>)> = Vec::new();
                                            let input = pdf::PdfInput {
                                                doc_json: inputs_doc,
                                                values: inputs_values,
                                                medications: inputs_meds,
                                                assets: cached_assets,
                                                margin_mm: inputs_margin,
                                                rx_number: inputs_number,
                                                issued_at: Some(inputs_issued),
                                                mode: pdf::RenderMode::Provisional,
                                                title: inputs_title,
                                            };
                                            #[cfg(feature = "desktop")]
                                            let rendered = desktop_local::open_local_db().and_then(|mut conn| {
                                                desktop_local::render_prescription_pdf(&mut conn, &local_pdf_id, &input)
                                            });
                                            #[cfg(not(feature = "desktop"))]
                                            let rendered = pdf::render(&input);
                                            match rendered {
                                                Ok(bytes) => {
                                                    #[cfg(feature = "desktop")]
                                                    {
                                                        let path = desktop_local::app_data_dir()
                                                            .join(&input.title);
                                                        match std::fs::write(&path, &bytes) {
                                                            Ok(()) => hint_text.set(format!(
                                                                "PDF guardado en {}.",
                                                                path.display()
                                                            )),
                                                            Err(error) => message.set(format!(
                                                                "No se pudo guardar el PDF provisional: {error}"
                                                            )),
                                                        }
                                                    }
                                                    #[cfg(not(feature = "desktop"))]
                                                    hint_text.set(format!(
                                                        "PDF provisional generado ({} bytes) con marca PENDIENTE DE SINCRONIZACIÓN.",
                                                        bytes.len()
                                                    ));
                                                }
                                                Err(error) => message.set(error),
                                            }
                                        }
                                    });
                                },
                                "PDF local"
                            }
                        }
                        {
                            #[cfg(target_arch = "wasm32")]
                            rsx! {
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    onclick: {
                                        let pdf_url = pdf_url.clone();
                                        move |_| {
                                            let pdf_url = pdf_url.clone();
                                            spawn(async move {
                                                if let Some(window) = web_sys::window() {
                                                    let origin = window
                                                        .location()
                                                        .origin()
                                                        .unwrap_or_default();
                                                    let data = web_sys::ShareData::new();
                                                    data.set_title("Receta médica");
                                                    data.set_url(&format!("{origin}{pdf_url}"));
                                                    let _ = window.navigator().share_with_data(&data);
                                                }
                                            });
                                        }
                                    },
                                    "Compartir"
                                }
                            }
                        }
                    }
                }
            if current.provisional {
                Notice { tone: NoticeTone::Warning,
                    p { "Documento provisional: se muestra sin QR escaneable hasta sincronizar." }
                }
            }
            if !hint_text().is_empty() {
                HintText { text: hint_text() }
            }
            if !message().is_empty() {
                ErrorText { text: message() }
            }
            div {
                class: "ui-preview-canvas",
                forms::A4Preview {
                    doc_json: current.doc_json.clone(),
                    values,
                    margin_mm: current.margin_mm,
                    medications: Some(current.medications.clone()),
                    meta: Some(meta),
                    image_sources,
                }
            }
        }
    }
}

#[component]
fn PrescriptionDetail(id: String) -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let mut sync = use_context::<Signal<SyncStatus>>();
    let navigator = use_navigator();
    let mut prescription = use_signal(|| None::<api::Prescription>);
    let mut items = use_signal(Vec::<api::PrescriptionItemForm>::new);
    let mut block = use_signal(|| None::<api::RxBlockStatus>);
    let mut allocating = use_signal(|| false);
    let mut message = use_signal(String::new);
    let mut draft_diagnosis = use_signal(String::new);
    let mut draft_legacy_validity = use_signal(String::new);
    let mut draft_recetario_type = use_signal(|| "ambulatorio".to_owned());
    let mut draft_validity_days = use_signal(String::new);
    let mut draft_warning_signs = use_signal(String::new);
    let mut draft_instructions = use_signal(String::new);
    let mut initialized = use_signal(|| false);
    let mut saving = use_signal(|| false);
    let mut signing = use_signal(|| false);
    let mut needs_ack = use_signal(|| false);
    let mut void_reason = use_signal(String::new);
    let mut show_void = use_signal(|| false);
    let mut voiding = use_signal(|| false);
    let mut prescription_id = use_signal(|| id.clone());

    use_effect(use_reactive((&id,), move |(current_id,)| {
        prescription_id.set(current_id);
        prescription.set(None);
        items.set(Vec::new());
        initialized.set(false);
        message.set(String::new());
    }));

    use_effect(move || {
        if let Some(found) = prescription() {
            draft_diagnosis.set(found.diagnosis.unwrap_or_default());
            draft_legacy_validity.set(found.validity.unwrap_or_default());
            draft_recetario_type.set(found.recetario_type.unwrap_or_else(|| "ambulatorio".to_owned()));
            draft_validity_days.set(found.validity_days.map(|days| days.to_string()).unwrap_or_default());
            draft_warning_signs.set(found.warning_signs.unwrap_or_default());
            draft_instructions.set(found.instructions.unwrap_or_default());
        }
    });

    use_effect(move || {
        if !checked() {
            return;
        }
        if user().is_none() {
            navigator.replace(Route::AuthPage {});
            return;
        }
        let Some(current_profile) = actor() else {
            return;
        };
        if !current_profile.can_read_prescriptions() {
            return;
        }
        let load_id = prescription_id();
        spawn(async move {
            let result = api::fetch_prescription(&load_id).await;
            if prescription_id.peek().as_str() != load_id { return; }
            match result {
                Ok(found) => {
                    items.set(
                        found
                            .items
                            .iter()
                            .map(|item| api::PrescriptionItemForm {
                                id: Some(item.id.clone()),
                                med_name: item.med_name.clone(),
                                dose: item.dose.clone().unwrap_or_default(),
                                route: item.route.clone().unwrap_or_default(),
                                frequency: item.frequency.clone().unwrap_or_default(),
                                duration: item.duration.clone().unwrap_or_default(),
                                quantity: item.quantity.clone().unwrap_or_default(),
                                quantity_number: item
                                    .quantity_number
                                    .map(|n| n.to_string())
                                    .unwrap_or_default(),
                                notes: item.notes.clone().unwrap_or_default(),
                            })
                            .collect(),
                    );
                    prescription.set(Some(found));
                }
                Err(error) => {
                    #[cfg(feature = "desktop")]
                    if let Ok(mut conn) = open_cache_for_network_error(&error).await {
                        if let Ok(found) = desktop_local::list_prescriptions(&mut conn, "") {
                            for value in found {
                                if value.get("id").and_then(Value::as_str) != Some(load_id.as_str())
                                {
                                    continue;
                                }
                                if let Ok(mapped) =
                                    serde_json::from_value::<api::Prescription>(value)
                                {
                                    let local_items = desktop_local::local_prescription_items(
                                        &mut conn, &load_id,
                                    )
                                    .ok()
                                    .unwrap_or_default();
                                    items.set(
                                        local_items
                                            .into_iter()
                                            .map(|item| api::PrescriptionItemForm {
                                                id: item
                                                    .get("id")
                                                    .and_then(Value::as_str)
                                                    .map(str::to_owned),
                                                med_name: item
                                                    .get("medName")
                                                    .and_then(Value::as_str)
                                                    .unwrap_or_default()
                                                    .to_owned(),
                                                dose: item
                                                    .get("dose")
                                                    .and_then(Value::as_str)
                                                    .unwrap_or_default()
                                                    .to_owned(),
                                                route: item
                                                    .get("route")
                                                    .and_then(Value::as_str)
                                                    .unwrap_or_default()
                                                    .to_owned(),
                                                frequency: item
                                                    .get("frequency")
                                                    .and_then(Value::as_str)
                                                    .unwrap_or_default()
                                                    .to_owned(),
                                                duration: item
                                                    .get("duration")
                                                    .and_then(Value::as_str)
                                                    .unwrap_or_default()
                                                    .to_owned(),
                                                quantity: item
                                                    .get("quantity")
                                                    .and_then(Value::as_str)
                                                    .unwrap_or_default()
                                                    .to_owned(),
                                                quantity_number: item
                                                    .get("quantityNumber")
                                                    .and_then(Value::as_str)
                                                    .unwrap_or_default()
                                                    .to_owned(),
                                                notes: item
                                                    .get("notes")
                                                    .and_then(Value::as_str)
                                                    .unwrap_or_default()
                                                    .to_owned(),
                                            })
                                            .collect(),
                                    );
                                    prescription.set(Some(mapped));
                                }
                                break;
                            }
                        }
                    }
                    if prescription().is_none() {
                        message.set(error.to_string());
                    }
                }
            }
            if let Ok(status) = api::fetch_rx_block_status().await {
                block.set(Some(status));
            }
            initialized.set(true);
        });
    });

    if !checked() || user().is_none() {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                LoadingState {}
            }
        };
    }
    let Some(profile) = actor() else {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                LoadingState { label: "Redirigiendo...".to_owned() }
            }
        };
    };
    if !profile.can_read_prescriptions() {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                Notice { tone: NoticeTone::Error,
                    p { strong { "Acceso denegado" } }
                    p { "No tienes permiso para ver esta receta." }
                }
                ButtonLink {
                    to: Route::Prescriptions { status: None },
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Volver a recetas"
                }
            }
        };
    }
    let Some(current) = prescription() else {
        return rsx! {
            PageShell { id: "prescriptions-page".to_owned(),
                if message().is_empty() && !initialized() {
                    LoadingState {}
                } else {
                    ErrorText { text: message() }
                    ButtonLink {
                        to: Route::Prescriptions { status: None },
                        variant: ButtonVariant::Secondary,
                        active_class: None,
                        extra_class: String::new(),
                        "Volver a recetas"
                    }
                }
            }
        };
    };
    let is_draft = current.status == "draft";
    let profile_for_ack = profile.clone();
    let profile_for_allocate = profile.clone();
    let profile_for_supersede = profile.clone();
    let profile_for_void = profile.clone();
    let _ = sync();
    #[cfg(feature = "desktop")]
    let unresolved_conflict = desktop_local::open_local_db()
        .and_then(|mut conn| desktop_local::draft_conflict_state(&mut conn, &current.id))
        .map(|state| state.is_some_and(|state| {
            matches!(state.get("state").and_then(Value::as_str), Some("conflict" | "legacy_review" | "resolving" | "recovery"))
        })).unwrap_or(true);
    #[cfg(not(feature = "desktop"))]
    let unresolved_conflict = false;
    let can_edit = is_draft && !unresolved_conflict && profile.can_create_prescriptions();
    let can_sign = is_draft && !unresolved_conflict
        && profile.can_sign_prescriptions()
        && current.doctor_id.as_ref().is_none_or(|owner| {
            profile
                .doctor
                .as_ref()
                .is_some_and(|doctor| &doctor.id == owner)
        });
    let can_transition = !is_draft
        && current.status == "signed"
        && profile.can_sign_prescriptions()
        && current.doctor_id.as_ref().is_some_and(|owner| {
            profile
                .doctor
                .as_ref()
                .is_some_and(|doctor| &doctor.id == owner)
        });
    let block_state = block();
    let is_nursing = profile.role.as_deref() == Some("nursing");
    let block_exhausted = block_state.as_ref().is_some_and(|status| status.exhausted);
    let subtitle = {
        let mut parts = vec![prescription_status_label(&current.status).to_owned()];
        if let Some(number) = current.rx_number {
            parts.push(format!("No. {number}"));
        }
        parts.push(format_date(&current.created_at));
        parts.join(" · ")
    };
    let llm_template = profile
        .clinic
        .as_ref()
        .and_then(|clinic| clinic.llm_url_template.clone());

    rsx! {
        PageShell { id: "prescriptions-page".to_owned(),
            PageHeader {
                title: current.patient_name.clone(),
                subtitle: Some(subtitle),
                ButtonLink {
                    to: Route::PrescriptionPreview { id: current.id.clone() },
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Vista previa A4"
                }
                ButtonLink {
                    to: Route::Prescriptions { status: None },
                    variant: ButtonVariant::Secondary,
                    active_class: None,
                    extra_class: String::new(),
                    "Volver"
                }
            }
            DraftConflictPanel {
                id: current.id.clone(),
                actor_id: profile.profile.id.clone(),
                on_resolved: move |_| reload_prescription(prescription, items, message, prescription_id()),
            }
            RxBlockIndicator {
                status: block_state.clone(),
                allocating: allocating(),
                on_allocate: move |_| {
                    if allocating() {
                        return;
                    }
                    allocating.set(true);
                    let profile_clone = profile_for_allocate.clone();
                    let _ = &profile_clone;
                    spawn(async move {
                        match api::allocate_rx_block().await {
                            Ok(info) => {
                                let _ = &info;
                                #[cfg(feature = "desktop")]
                                {
                                    if let Ok(mut conn) = desktop_local::open_local_db() {
                                        let value = serde_json::json!({
                                            "id": info.id,
                                            "clinic_id": profile_clone.clinic.as_ref().map(|clinic| clinic.id.clone()).unwrap_or_default(),
                                            "device_id": info.device_id,
                                            "start_number": info.start_number,
                                            "end_number": info.end_number,
                                            "consumed": info.consumed,
                                            "status": info.status,
                                            "allocated_at": info.allocated_at,
                                            "created_at": info.allocated_at,
                                            "updated_at": info.allocated_at,
                                            "created_by": profile_clone.profile.id,
                                        });
                                        let _ = desktop_local::cache_rx_block(&mut conn, &value);
                                        let _ = desktop_local::set_meta(&mut conn, "active_rx_block", &info.id);
                                    }
                                }
                                if let Ok(status) = api::fetch_rx_block_status().await {
                                    block.set(Some(status));
                                }
                            }
                            Err(error) => message.set(error),
                        }
                        allocating.set(false);
                    });
                }
            }
            if !message().is_empty() {
                ErrorText { text: message() }
            }
            if can_edit {
                Card {
                    FormGrid { columns: FormColumns::Two,
                        TextAreaField {
                            label: "Diagnóstico".to_owned(),
                            value: draft_diagnosis(),
                            oninput: move |value: String| draft_diagnosis.set(value),
                            placeholder: String::new(),
                            wide: false,
                            hint: None,
                            error: None,
                            required: false,
                            disabled: false,
                            readonly: false,
                            hide_label: false,
                            rows: Some(2),
                        }
                        SelectField {
                            label: "Tipo de recetario".to_owned(),
                            value: draft_recetario_type(),
                            onchange: move |value: String| draft_recetario_type.set(value),
                            wide: false,
                            hint: None,
                            error: None,
                            disabled: false,
                            hide_label: false,
                            option { value: "ambulatorio", "Ambulatorio" }
                        }
                        SelectField {
                            label: "Vigencia".to_owned(),
                            value: draft_validity_days(),
                            onchange: move |value: String| draft_validity_days.set(value),
                            wide: false,
                            hint: None,
                            error: None,
                            disabled: false,
                            hide_label: false,
                            option { value: "", "Sin vigencia" }
                            option { value: "1", "1 día" }
                            option { value: "3", "3 días" }
                        }
                        TextAreaField {
                            label: "Signos de alarma".to_owned(),
                            value: draft_warning_signs(),
                            oninput: move |value: String| draft_warning_signs.set(value),
                            placeholder: String::new(),
                            wide: false,
                            hint: None,
                            error: None,
                            required: false,
                            disabled: false,
                            readonly: false,
                            hide_label: false,
                            rows: Some(2),
                        }
                        TextAreaField {
                            label: "Recomendaciones no farmacológicas".to_owned(),
                            value: draft_instructions(),
                            oninput: move |value: String| draft_instructions.set(value),
                            placeholder: String::new(),
                            wide: true,
                            hint: None,
                            error: None,
                            required: false,
                            disabled: false,
                            readonly: false,
                            hide_label: false,
                            rows: Some(4),
                        }
                    }
                }
                ActionRow {
                    if can_sign {
                        Button {
                            variant: ButtonVariant::Primary,
                            disabled: signing(),
                            loading: signing(),
                            onclick: {
                                let profile = profile.clone();
                                move |_| {
                                    if signing() {
                                        return;
                                    }
                                    signing.set(true);
                                    needs_ack.set(false);
                                    let id = prescription_id();
                                    let offline = prescription().map(|found| {
                                        (found, actor().unwrap_or(profile.clone()))
                                    });
                                    spawn(async move {
                                        match sign_prescription_dispatch(&id, false, offline).await {
                                            Ok(signed) => {
                                                signing.set(false);
                                                sync.set(probe_sync_status().await);
                                                prescription.set(Some(signed));
                                            }
                                            Err(error) => {
                                                signing.set(false);
                                                if error.contains("variables desconocidas") {
                                                    needs_ack.set(true);
                                                }
                                                message.set(error);
                                            }
                                        }
                                    });
                                }
                            },
                            if signing() { "Firmando..." } else { "Firmar receta" }
                        }
                    }
                    Button {
                        variant: if can_sign || !is_nursing {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Primary
                        },
                        disabled: saving(),
                        loading: saving(),
                        onclick: {
                            let current = current.clone();
                            let profile = profile.clone();
                            move |_| {
                                if saving() {
                                    return;
                                }
                                saving.set(true);
                                let current = current.clone();
                                let profile = profile.clone();
                                #[cfg(not(feature = "desktop"))]
                                let _ = &profile;
                                let diagnosis = draft_diagnosis();
                                let validity = match draft_validity_days().as_str() {
                                    "1" => "1 DIA".to_owned(),
                                    "3" => "3 DIAS".to_owned(),
                                    _ => draft_legacy_validity(),
                                };
                                let recetario_type = draft_recetario_type();
                                let validity_days = draft_validity_days();
                                let warning_signs = draft_warning_signs();
                                let instructions = draft_instructions();
                                spawn(async move {
                                    match api::update_prescription(
                                        &current.id,
                                        current.revision,
                                        &diagnosis,
                                        &validity,
                                        &recetario_type,
                                        &validity_days,
                                        &warning_signs,
                                        &instructions,
                                    )
                                    .await
                                    {
                                        Ok(updated) => {
                                            saving.set(false);
                                            prescription.set(Some(updated));
                                        }
                                        Err(error) => {
                                            #[cfg(feature = "desktop")]
                                            if matches!(error, http::RequestError::Network(_) | http::RequestError::DraftConflict { .. }) {
                                            match update_prescription_offline(
                                                &current,
                                                &profile,
                                                &diagnosis,
                                                &validity,
                                                &recetario_type,
                                                validity_days.trim().parse::<i32>().ok(),
                                                &warning_signs,
                                                &instructions,
                                            ) {
                                                Ok(updated) => {
                                                    if let http::RequestError::DraftConflict { ref current, .. } = error {
                                                        if let Ok(mut conn) = desktop_local::open_local_db() {
                                                            let _ = desktop_local::record_draft_conflict(&mut conn, &updated.id, current);
                                                        }
                                                    }
                                                    saving.set(false);
                                                    prescription.set(Some(updated));
                                                    sync.set(probe_sync_status().await);
                                                    return;
                                                }
                                                Err(_) => {}
                                            }
                                            }
                                            saving.set(false);
                                            message.set(error.to_string());
                                        }
                                    }
                                });
                            }
                        },
                        if saving() { "Guardando..." } else { "Guardar borrador" }
                    }
                    if can_sign && needs_ack() {
                        Button {
                            variant: ButtonVariant::Secondary,
                            onclick: {
                                let profile = profile_for_ack.clone();
                                move |_| {
                                    let id = prescription_id();
                                    let offline =
                                        prescription().map(|found| (found, actor().unwrap_or(profile.clone())));
                                    spawn(async move {
                                        match sign_prescription_dispatch(&id, true, offline).await {
                                            Ok(signed) => {
                                                needs_ack.set(false);
                                                prescription.set(Some(signed));
                                            }
                                            Err(error) => message.set(error),
                                        }
                                    });
                                }
                            },
                            "Firmar reconociendo las advertencias"
                        }
                    }
                }
                if can_sign && block_exhausted {
                    HintText {
                        text: "Sin números disponibles: reserva un bloque para firmar.".to_owned()
                    }
                }
            } else {
                Card {
                    DetailGrid {
                        DetailItem {
                            label: "Diagnóstico".to_owned(),
                            "{current.diagnosis.clone().unwrap_or_else(|| \"—\".to_string())}"
                        }
                        DetailItem {
                            label: "Tipo de recetario".to_owned(),
                            "{current.recetario_type.clone().unwrap_or_else(|| \"—\".to_string())}"
                        }
                        DetailItem {
                            label: "Vigencia".to_owned(),
                            "{vigencia_label(&current)}"
                        }
                        DetailItem {
                            label: "Signos de alarma".to_owned(),
                            wide: true,
                            "{current.warning_signs.clone().unwrap_or_else(|| \"—\".to_string())}"
                        }
                        DetailItem {
                            label: "Recomendaciones no farmacológicas".to_owned(),
                            wide: true,
                            "{current.instructions.clone().unwrap_or_else(|| \"—\".to_string())}"
                        }
                        if let Some(verification) = current.verification.as_ref() {
                            DetailItem {
                                label: "Código de verificación".to_owned(),
                                "{verification.code}"
                            }
                            DetailItem {
                                label: "Estado del código".to_owned(),
                                "{match verification.status.as_str() {
                                    "valid" => "Válido",
                                    "voided" => "Anulado",
                                    "superseded" => "Reemplazado",
                                    _ => "Desconocido",
                                }}"
                            }
                        }
                        if let Some(reason) = current.void_reason.as_ref() {
                            DetailItem {
                                label: "Motivo de anulación".to_owned(),
                                wide: true,
                                "{reason}"
                            }
                        }
                    }
                }
            }
            SectionCard {
                title: "Medicamentos".to_owned(),
                description: None,
                if items().is_empty() {
                    EmptyState {
                        title: "Sin medicamentos.".to_owned(),
                        description: String::new()
                    }
                }
                for (index, item) in items().into_iter().enumerate() {
                    div {
                        key: "{index}",
                        class: "ui-item-card",
                        if can_edit {
                            FormGrid { columns: FormColumns::Two,

                                TextField {
                                    label: "Medicamento".to_owned(),
                                    value: item.med_name.clone(),
                                    oninput: move |value: String| {
                                        items.with_mut(|list| {
                                            if let Some(entry) = list.get_mut(index) {
                                                entry.med_name = value;
                                            }
                                        });
                                    },
                                    input_type: "text".to_owned(),
                                    placeholder: String::new(),
                                    wide: false,
                                    hint: None,
                                    error: None,
                                    autocomplete: "off".to_owned(),
                                    spellcheck: false,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: None,
                                    max: None,
                                    step: None,
                                    hide_label: false,
                                }
                                TextField {
                                    label: "Dosis".to_owned(),
                                    value: item.dose.clone(),
                                    oninput: move |value: String| {
                                        items.with_mut(|list| {
                                            if let Some(entry) = list.get_mut(index) {
                                                entry.dose = value;
                                            }
                                        });
                                    },
                                    input_type: "text".to_owned(),
                                    placeholder: String::new(),
                                    wide: false,
                                    hint: None,
                                    error: None,
                                    autocomplete: "off".to_owned(),
                                    spellcheck: false,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: None,
                                    max: None,
                                    step: None,
                                    hide_label: false,
                                }
                                TextField {
                                    label: "Vía".to_owned(),
                                    value: item.route.clone(),
                                    oninput: move |value: String| {
                                        items.with_mut(|list| {
                                            if let Some(entry) = list.get_mut(index) {
                                                entry.route = value;
                                            }
                                        });
                                    },
                                    input_type: "text".to_owned(),
                                    placeholder: String::new(),
                                    wide: false,
                                    hint: None,
                                    error: None,
                                    autocomplete: "off".to_owned(),
                                    spellcheck: false,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: None,
                                    max: None,
                                    step: None,
                                    hide_label: false,
                                }
                                TextField {
                                    label: "Frecuencia".to_owned(),
                                    value: item.frequency.clone(),
                                    oninput: move |value: String| {
                                        items.with_mut(|list| {
                                            if let Some(entry) = list.get_mut(index) {
                                                entry.frequency = value;
                                            }
                                        });
                                    },
                                    input_type: "text".to_owned(),
                                    placeholder: String::new(),
                                    wide: false,
                                    hint: None,
                                    error: None,
                                    autocomplete: "off".to_owned(),
                                    spellcheck: false,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: None,
                                    max: None,
                                    step: None,
                                    hide_label: false,
                                }
                                TextField {
                                    label: "Duración".to_owned(),
                                    value: item.duration.clone(),
                                    oninput: move |value: String| {
                                        items.with_mut(|list| {
                                            if let Some(entry) = list.get_mut(index) {
                                                entry.duration = value;
                                            }
                                        });
                                    },
                                    input_type: "text".to_owned(),
                                    placeholder: String::new(),
                                    wide: false,
                                    hint: None,
                                    error: None,
                                    autocomplete: "off".to_owned(),
                                    spellcheck: false,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: None,
                                    max: None,
                                    step: None,
                                    hide_label: false,
                                }
                                TextField {
                                    label: "Cantidad".to_owned(),
                                    value: item.quantity.clone(),
                                    oninput: move |value: String| {
                                        items.with_mut(|list| {
                                            if let Some(entry) = list.get_mut(index) {
                                                entry.quantity = value;
                                            }
                                        });
                                    },
                                    input_type: "text".to_owned(),
                                    placeholder: String::new(),
                                    wide: false,
                                    hint: None,
                                    error: None,
                                    autocomplete: "off".to_owned(),
                                    spellcheck: false,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: None,
                                    max: None,
                                    step: None,
                                    hide_label: false,
                                }
                                TextField {
                                    label: "Cantidad (número)".to_owned(),
                                    value: item.quantity_number.clone(),
                                    oninput: move |value: String| {
                                        items.with_mut(|list| {
                                            if let Some(entry) = list.get_mut(index) {
                                                entry.quantity_number = value;
                                            }
                                        });
                                    },
                                    input_type: "number".to_owned(),
                                    placeholder: String::new(),
                                    wide: false,
                                    hint: None,
                                    error: None,
                                    autocomplete: "off".to_owned(),
                                    spellcheck: false,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: Some("0".to_owned()),
                                    max: None,
                                    step: Some("1".to_owned()),
                                    hide_label: false,
                                }
                                TextField {
                                    label: "Notas".to_owned(),
                                    value: item.notes.clone(),
                                    oninput: move |value: String| {
                                        items.with_mut(|list| {
                                            if let Some(entry) = list.get_mut(index) {
                                                entry.notes = value;
                                            }
                                        });
                                    },
                                    input_type: "text".to_owned(),
                                    placeholder: String::new(),
                                    wide: true,
                                    hint: None,
                                    error: None,
                                    autocomplete: "off".to_owned(),
                                    spellcheck: false,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: None,
                                    max: None,
                                    step: None,
                                    hide_label: false,
                                }
                            }
                            ActionRow {
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    onclick: {
                                        let id = prescription_id();
                                        let form = item.clone();
                                        let current = current.clone();
                                        let profile = profile.clone();
                                        move |_| {
                                            let id = id.clone();
                                            let form = form.clone();
                                            let current = current.clone();
                                            let profile = profile.clone();
                                            #[cfg(not(feature = "desktop"))]
                                            {
                                                let _ = &current;
                                                let _ = &profile;
                                            }
                                            spawn(async move {
                                                match api::upsert_prescription_item(&id, &form, current.revision).await {
                                                    Ok(_) => reload_prescription(
                                                        prescription,
                                                        items,
                                                        message,
                                                        id,
                                                    ),
                                                    Err(error) => {
                                                        #[cfg(feature = "desktop")]
                                                        if matches!(error, http::RequestError::Network(_) | http::RequestError::DraftConflict { .. }) {
                                                        match upsert_prescription_item_offline(
                                                            &current, &profile, &form,
                                                        ) {
                                                            Ok(()) => {
                                                                if let http::RequestError::DraftConflict { ref current, .. } = error {
                                                                    if let Ok(mut conn) = desktop_local::open_local_db() {
                                                                        let _ = desktop_local::record_draft_conflict(&mut conn, &id, current);
                                                                    }
                                                                }
                                                                sync.set(probe_sync_status().await);
                                                                reload_prescription(
                                                                    prescription,
                                                                    items,
                                                                    message,
                                                                    id,
                                                                );
                                                                return;
                                                            }
                                                            Err(_) => {}
                                                        }
                                                        }
                                                        message.set(error.to_string());
                                                    }
                                                }
                                            });
                                        }
                                    },
                                    "Guardar medicamento"
                                }
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    disabled: index == 0,
                                    onclick: {
                                        let id = prescription_id();
                                        let revision = current.revision;
                                        let actor_id = profile.profile.id.clone();
                                        move |_| {
                                            let mut order = items()
                                                .iter()
                                                .filter_map(|entry| entry.id.clone())
                                                .collect::<Vec<_>>();
                                            if index == 0 || order.len() <= index {
                                                return;
                                            }
                                            order.swap(index, index - 1);
                                            let id = id.clone();
                                            let actor_id = actor_id.clone();
                                            spawn(async move {
                                                match reorder_prescription_dispatch(&id, &order, revision, &actor_id).await {
                                                    Ok(_) => reload_prescription(
                                                        prescription,
                                                        items,
                                                        message,
                                                        id,
                                                    ),
                                                    Err(error) => message.set(error.to_string()),
                                                }
                                            });
                                        }
                                    },
                                    "Subir"
                                }
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    disabled: index + 1 >= items().len(),
                                    onclick: {
                                        let id = prescription_id();
                                        let revision = current.revision;
                                        let actor_id = profile.profile.id.clone();
                                        move |_| {
                                            let mut order = items()
                                                .iter()
                                                .filter_map(|entry| entry.id.clone())
                                                .collect::<Vec<_>>();
                                            if index + 1 >= order.len() {
                                                return;
                                            }
                                            order.swap(index, index + 1);
                                            let id = id.clone();
                                            let actor_id = actor_id.clone();
                                            spawn(async move {
                                                match reorder_prescription_dispatch(&id, &order, revision, &actor_id).await {
                                                    Ok(_) => reload_prescription(
                                                        prescription,
                                                        items,
                                                        message,
                                                        id,
                                                    ),
                                                    Err(error) => message.set(error.to_string()),
                                                }
                                            });
                                        }
                                    },
                                    "Bajar"
                                }
                                Button {
                                    variant: ButtonVariant::Danger,
                                    onclick: {
                                        let id = prescription_id();
                                        let revision = current.revision;
                                        let actor_id = profile.profile.id.clone();
                                        let item_id = item.id.clone().unwrap_or_default();
                                        move |_| {
                                            if item_id.is_empty() {
                                                return;
                                            }
                                            let id = id.clone();
                                            let item_id = item_id.clone();
                                            let actor_id = actor_id.clone();
                                            spawn(async move {
                                                match delete_prescription_item_dispatch(&id, &item_id, revision, &actor_id).await {
                                                    Ok(_) => reload_prescription(
                                                        prescription,
                                                        items,
                                                        message,
                                                        id,
                                                    ),
                                                    Err(error) => message.set(error.to_string()),
                                                }
                                            });
                                        }
                                    },
                                    "Eliminar"
                                }
                            }
                        } else {
                            DetailGrid {
                                DetailItem {
                                    label: "Medicamento".to_owned(),
                                    "{item.med_name}"
                                }
                                DetailItem {
                                    label: "Dosis".to_owned(),
                                    "{item.dose}"
                                }
                                DetailItem {
                                    label: "Vía".to_owned(),
                                    "{item.route}"
                                }
                                DetailItem {
                                    label: "Frecuencia".to_owned(),
                                    "{item.frequency}"
                                }
                                DetailItem {
                                    label: "Duración".to_owned(),
                                    "{item.duration}"
                                }
                                DetailItem {
                                    label: "Cantidad".to_owned(),
                                    "{item.quantity}"
                                }
                                DetailItem {
                                    label: "Cantidad (número)".to_owned(),
                                    "{item.quantity_number}"
                                }
                                DetailItem {
                                    label: "Notas".to_owned(),
                                    wide: true,
                                    "{item.notes}"
                                }
                            }
                        }
                        if let Some(url) = llm_explain_url(llm_template.as_deref(), &item.med_name) {
                            LlmExplainLink { href: url }
                        }
                    }
                }
                if can_edit {
                    ActionRow {
                        Button {
                            variant: ButtonVariant::Secondary,
                            onclick: move |_| {
                                items.with_mut(|list| list.push(new_prescription_item_form()));
                            },
                            "Agregar medicamento"
                        }
                    }
                }
            }
            if can_transition {
                ActionRow {
                    Button {
                        variant: ButtonVariant::Secondary,
                        onclick: move |_| {
                            let id = prescription_id();
                            let profile = profile_for_supersede.clone();
                            spawn(async move {
                                match supersede_prescription_dispatch(&id, prescription().map(|found| (found, profile.clone()))).await {
                                    Ok(corrected) => {
                                        navigator.push(Route::PrescriptionDetail {
                                            id: corrected.id,
                                        });
                                    }
                                    Err(error) => message.set(error),
                                }
                            });
                        },
                        "Reemplazar (corrección)"
                    }
                    Button {
                        variant: ButtonVariant::Danger,
                        onclick: move |_| show_void.set(true),
                        "Anular"
                    }
                }
                if show_void() {
                    ConfirmPanel {
                        message: "La receta quedará anulada.".to_owned(),
                        confirm_label: "Confirmar anulación".to_owned(),
                        cancel_label: "Cancelar".to_owned(),
                        busy: void_reason().trim().is_empty() || voiding(),
                        busy_label: "Confirmar anulación".to_owned(),
                        on_confirm: move |_| {
                            if void_reason().trim().is_empty() {
                                message.set("Escribe el motivo de anulación.".to_owned());
                                return;
                            }
                            voiding.set(true);
                            message.set(String::new());
                            let id = prescription_id();
                            let reason = void_reason();
                            let profile = profile_for_void.clone();
                            spawn(async move {
                                match void_prescription_dispatch(&id, &reason, prescription().map(|found| (found, profile.clone()))).await {
                                    Ok(voided) => {
                                        voiding.set(false);
                                        show_void.set(false);
                                        prescription.set(Some(voided));
                                    }
                                    Err(error) => {
                                        voiding.set(false);
                                        message.set(error);
                                    }
                                }
                            });
                        },
                        on_cancel: move |_| show_void.set(false),
                        TextField {
                            label: "Motivo de anulación".to_owned(),
                            value: void_reason(),
                            oninput: move |value: String| void_reason.set(value),
                            input_type: "text".to_owned(),
                            placeholder: String::new(),
                            wide: true,
                            hint: None,
                            error: None,
                            autocomplete: "off".to_owned(),
                            spellcheck: false,
                            required: true,
                            disabled: false,
                            readonly: false,
                            min: None,
                            max: None,
                            step: None,
                            hide_label: false,
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn DraftConflictLinks() -> Element {
    #[cfg(feature = "desktop")]
    {
        let sync = use_context::<Signal<SyncStatus>>();
        let _ = sync();
        let conflicts = desktop_local::open_local_db()
            .and_then(|mut conn| desktop_local::list_draft_conflicts(&mut conn)).unwrap_or_default();
        return rsx! {
            if !conflicts.is_empty() {
                Notice { tone: NoticeTone::Warning,
                    p { "Hay conflictos o copias locales de recuperación. Tus datos siguen guardados." }
                    for conflict in conflicts {
                        if let Some(id) = conflict.get("prescriptionId").and_then(Value::as_str) {
                            ButtonLink {
                                to: Route::PrescriptionDetail { id: id.to_owned() },
                                variant: ButtonVariant::Secondary,
                                if conflict.get("state").and_then(Value::as_str) == Some("clean") {
                                    "Inspeccionar copia de recuperación"
                                } else {
                                    "Revisar conflicto"
                                }
                            }
                        }
                    }
                }
            }
        };
    }
    #[cfg(not(feature = "desktop"))]
    rsx! {}
}

#[component]
fn ConflictDraftValues(title: String, draft: Value) -> Element {
    let text = |key: &str| draft.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
    let diagnosis = text("diagnosis");
    let validity = text("validity");
    let kind = text("recetarioType");
    let warnings = text("warningSigns");
    let instructions = text("instructions");
    let validity_days = draft.get("validityDays").filter(|value| !value.is_null()).map(Value::to_string).unwrap_or_default();
    let medications = draft.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    rsx! {
        SectionCard { title, description: None,
            dl {
                dt { "Diagnóstico" } dd { "{diagnosis}" }
                dt { "Validez" } dd { "{validity}" }
                dt { "Días de validez" } dd { "{validity_days}" }
                dt { "Tipo de recetario" } dd { "{kind}" }
                dt { "Signos de alarma" } dd { "{warnings}" }
                dt { "Instrucciones" } dd { "{instructions}" }
            }
            ol {
                for medication in medications {
                    li {
                        for (key, label) in [("medName","Medicamento"),("dose","Dosis"),("route","Vía"),("frequency","Frecuencia"),("duration","Duración"),("quantity","Cantidad"),("notes","Notas")] {
                            p { strong { "{label}: " } "{medication.get(key).and_then(Value::as_str).unwrap_or(\"\")}" }
                        }
                        p { strong { "Cantidad (número): " } "{medication.get(\"quantityNumber\").filter(|value| !value.is_null()).map(Value::to_string).unwrap_or_default()}" }
                    }
                }
            }
        }
    }
}

#[component]
fn DraftConflictPanel(id: String, actor_id: String, on_resolved: EventHandler<()>) -> Element {
    #[cfg(feature = "desktop")]
    {
        let mut sync = use_context::<Signal<SyncStatus>>();
        let _ = sync();
        let mut generation = use_signal(|| 0u64);
        let _ = generation();
        let mut message = use_signal(String::new);
        let mut confirm_server = use_signal(|| false);
        let mut busy = use_signal(|| false);
        let navigator = use_navigator();
        let state = desktop_local::open_local_db()
            .and_then(|mut conn| desktop_local::draft_conflict_state(&mut conn, &id)).ok().flatten();
        let Some(state) = state else { return rsx! {}; };
        let clean = state.get("state").and_then(Value::as_str) == Some("clean");
        let identity_mismatch = state.get("identityMismatch").and_then(Value::as_bool).unwrap_or(false);
        if clean && state.get("recovery").is_none_or(Value::is_null) { return rsx! {}; }
        let authoritative = state.pointer("/current/status").and_then(Value::as_str).is_some_and(|status| status != "draft");
        let current = state.get("current").cloned().unwrap_or(Value::Null);
        let local = if clean { state.pointer("/recovery/local") } else { state.get("local") }.cloned().unwrap_or(Value::Null);
        let recovery_history = state.get("recoveryHistory").and_then(Value::as_array).cloned().unwrap_or_default();
        let consumed_number = state.pointer("/recovery/consumedRxNumber").filter(|value| !value.is_null()).map(Value::to_string).unwrap_or_default();
        return rsx! {
            section { class: "ui-stack", "aria-label": "Conflicto de borrador",
                Notice { tone: NoticeTone::Warning,
                    h2 { if clean { "Copia local de recuperación" } else { "Revisa las dos versiones" } }
                    if authoritative {
                        p { "La receta del servidor ya fue emitida y es la única autorizada. Tu copia local es solo para recuperación, sin QR activo." }
                        p { "El número provisional consumido no se reutiliza. Las operaciones y la firma anteriores no se enviarán." }
                    } else if identity_mismatch {
                        p { "Esta carga antigua tiene otra identidad en el servidor. Compara ambas copias y copia los cambios a un nuevo borrador; no se reemplazará ninguna." }
                    } else if clean {
                        p { "La elección ya se aplicó. Conservamos la copia anterior para inspección y recuperación, sin emitirla ni firmarla." }
                    } else {
                        p { "Otro cliente cambió este borrador o falta una revisión base fiable. Nada se reemplaza hasta que elijas." }
                    }
                }
                ConflictDraftValues { title: "Versión local guardada".to_owned(), draft: local }
                ConflictDraftValues { title: (if clean { "Versión del servidor al revisar" } else { "Versión actual del servidor" }).to_owned(), draft: current.clone() }
                if !consumed_number.is_empty() {
                    p { "Número provisional consumido: {consumed_number}. No es un número de emisión autorizado." }
                }
                for recovery in recovery_history {
                    ConflictDraftValues { title: "Copia anterior de recuperación (no emitida)".to_owned(), draft: recovery.get("local").cloned().unwrap_or(Value::Null) }
                }
                if !message().is_empty() { p { role: "status", "{message()}" } }
                ActionRow {
                    if !authoritative && !clean && !identity_mismatch {
                        Button { variant: ButtonVariant::Primary, disabled: busy(), onclick: {
                            let id = id.clone();
                            move |_| {
                                let id = id.clone();
                                busy.set(true);
                                spawn(async move {
                                    let request = desktop_local::open_local_db()
                                        .and_then(|mut conn| desktop_local::begin_draft_resolution(&mut conn, &id, "local"));
                                    let result = match request {
                                        Ok(request) => http::put_json_typed(&format!("/api/prescriptions/{id}/draft-resolution"), request).await,
                                        Err(error) => Err(http::RequestError::Response(error)),
                                    };
                                    match result {
                                        Ok(response) => {
                                            match desktop_local::open_local_db().and_then(|mut conn| desktop_local::commit_draft_resolution(&mut conn, &id, &response)) {
                                                Ok(_) => { message.set("Versión local aplicada. Revisa el borrador antes de firmar.".to_owned()); on_resolved.call(()); }
                                                Err(error) => message.set(error),
                                            }
                                        }
                                        Err(http::RequestError::DraftConflict { current, .. }) => {
                                            if let Ok(mut conn) = desktop_local::open_local_db() {
                                                let _ = desktop_local::record_draft_conflict(&mut conn, &id, &current);
                                            }
                                            message.set("El servidor volvió a cambiar. Revisa las nuevas versiones y elige otra vez.".to_owned());
                                        }
                                        Err(error) => message.set(error.to_string()),
                                    }
                                    busy.set(false);
                                    generation += 1;
                                    sync.set(probe_sync_status().await);
                                });
                            }
                        }, "Aplicar versión local" }
                        Button { variant: ButtonVariant::Secondary, disabled: busy(), onclick: move |_| confirm_server.set(true), "Usar versión del servidor" }
                    }
                    Button { variant: ButtonVariant::Secondary, disabled: busy(), onclick: {
                        let id = id.clone();
                        let actor_id = actor_id.clone();
                        move |_| {
                            match desktop_local::open_local_db().and_then(|mut conn| desktop_local::copy_draft_recovery(&mut conn, &id, &actor_id)) {
                                Ok(created) => {
                                    busy.set(true);
                                    spawn(async move {
                                        drain_outbox().await;
                                        navigator.push(Route::PrescriptionDetail { id: created.id });
                                        busy.set(false);
                                    });
                                }
                                Err(error) => message.set(error),
                            }
                        }
                    }, "Copiar cambios a un nuevo borrador" }
                    Button { variant: ButtonVariant::Secondary, disabled: busy(), onclick: move |_| {
                        confirm_server.set(false);
                        message.set("Revisión cancelada. Ambas versiones siguen guardadas.".to_owned());
                    }, "Cancelar" }
                }
                if confirm_server() {
                    div { role: "group", "aria-label": "Confirmar versión del servidor",
                        p { "¿Confirmas usar la versión del servidor y retirar los cambios pendientes de este borrador?" }
                        Button { variant: ButtonVariant::Secondary, disabled: busy(), onclick: {
                            let id = id.clone();
                            move |_| {
                                let id = id.clone();
                                let current = current.clone();
                                busy.set(true);
                                spawn(async move {
                                    let result = http::get_json_typed(&format!("/api/prescriptions/{id}")).await;
                                    match result {
                                        Ok(fresh) if fresh == current => {
                                            match desktop_local::open_local_db().and_then(|mut conn| desktop_local::resolve_draft_use_server(&mut conn, &id, &fresh)) {
                                                Ok(_) => { confirm_server.set(false); on_resolved.call(()); }
                                                Err(error) => message.set(error),
                                            }
                                        }
                                        Ok(fresh) => {
                                            if let Ok(mut conn) = desktop_local::open_local_db() {
                                                let _ = desktop_local::record_draft_conflict(&mut conn, &id, &fresh);
                                            }
                                            confirm_server.set(false);
                                            message.set("El servidor cambió. Revisa la versión nueva antes de confirmar.".to_owned());
                                        }
                                        Err(error) => message.set(error.to_string()),
                                    }
                                    busy.set(false);
                                    generation += 1;
                                    sync.set(probe_sync_status().await);
                                });
                            }
                        }, "Confirmar versión del servidor" }
                    }
                }
            }
        };
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = (id, actor_id, on_resolved);
        rsx! {}
    }
}

async fn reorder_prescription_dispatch(id: &str, order: &[String], revision: Option<i64>, actor_id: &str) -> Result<(), String> {
    match api::reorder_prescription_items(id, order, revision).await {
        Ok(_) => Ok(()),
        Err(error) => {
            #[cfg(feature = "desktop")]
            if matches!(error, http::RequestError::Network(_) | http::RequestError::DraftConflict { .. }) {
                let mut conn = desktop_local::open_local_db()?;
                desktop_local::reorder_local_prescription_items(&mut conn, id, order, actor_id)?;
                if let http::RequestError::DraftConflict { current, .. } = error {
                    desktop_local::record_draft_conflict(&mut conn, id, &current)?;
                }
                return Ok(());
            }
            let _ = actor_id;
            Err(error.to_string())
        }
    }
}

async fn delete_prescription_item_dispatch(id: &str, item_id: &str, revision: Option<i64>, actor_id: &str) -> Result<(), String> {
    match api::delete_prescription_item(id, item_id, revision).await {
        Ok(_) => Ok(()),
        Err(error) => {
            #[cfg(feature = "desktop")]
            if matches!(error, http::RequestError::Network(_) | http::RequestError::DraftConflict { .. }) {
                let mut conn = desktop_local::open_local_db()?;
                desktop_local::delete_local_prescription_item(&mut conn, id, item_id, actor_id)?;
                if let http::RequestError::DraftConflict { current, .. } = error {
                    desktop_local::record_draft_conflict(&mut conn, id, &current)?;
                }
                return Ok(());
            }
            let _ = actor_id;
            Err(error.to_string())
        }
    }
}

#[cfg(feature = "desktop")]
async fn reconcile_recovery_numbers() -> Result<(), String> {
    let burns = {
        let mut conn = desktop_local::open_local_db()?;
        desktop_local::pending_recovery_number_burns(&mut conn)?
    };
    for burn in burns {
        let block_id = payload_text(&burn, "rxBlockId");
        let number = payload_number(&burn, "rxNumber") as i32;
        http::post_json(&format!("/api/rx/blocks/{block_id}/burn"), serde_json::json!({"throughNumber": number})).await?;
        let mut conn = desktop_local::open_local_db()?;
        desktop_local::acknowledge_recovery_number_burn(&mut conn, &payload_text(&burn, "prescriptionId"), &block_id, number)?;
    }
    Ok(())
}
