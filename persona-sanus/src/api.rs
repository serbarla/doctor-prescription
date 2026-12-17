use crate::device;
use crate::http::{
    delete_json, encode_query, get_json, get_json_typed, opaque_segment, post_file, post_json,
    post_json_typed, put_json, RequestError,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSummary {
    pub id: String,
    pub display_name: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClinicSummary {
    pub id: String,
    pub name: String,
    pub timezone: String,
    #[serde(default)]
    pub llm_url_template: Option<String>,
    #[serde(default)]
    pub retention_days: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorSummary {
    pub id: String,
    pub specialty: Option<String>,
    pub license_no: Option<String>,
    pub national_id: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Practice {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    Patient,
    SoloDoctor,
    Clinic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub profile: ProfileSummary,
    #[serde(default)]
    pub practices: Vec<Practice>,
    pub clinic: Option<ClinicSummary>,
    pub role: Option<String>,
    pub doctor: Option<DoctorSummary>,
    #[serde(default)]
    pub account_kind: Option<AccountKind>,
    #[serde(default)]
    pub solo_owner: bool,
}

impl Me {
    pub fn is_patient(&self) -> bool {
        self.account_kind == Some(AccountKind::Patient)
    }

    pub fn needs_onboarding(&self) -> bool {
        self.account_kind.is_none() && self.role.is_none() && self.practices.is_empty()
    }

    pub fn is_administrator(&self) -> bool {
        self.solo_owner || self.role.as_deref() == Some("administrator")
    }

    pub fn is_doctor(&self) -> bool {
        self.role.as_deref() == Some("doctor")
    }

    pub fn can_read_patients(&self) -> bool {
        self.role.is_some()
    }

    pub fn can_write_patients(&self) -> bool {
        matches!(
            self.role.as_deref(),
            Some("doctor" | "nursing" | "secretary")
        )
    }

    pub fn can_manage_templates(&self) -> bool {
        matches!(self.role.as_deref(), Some("administrator" | "doctor"))
    }

    pub fn can_create_prescriptions(&self) -> bool {
        matches!(self.role.as_deref(), Some("doctor" | "nursing"))
    }

    pub fn can_sign_prescriptions(&self) -> bool {
        self.role.as_deref() == Some("doctor")
    }

    pub fn can_read_prescriptions(&self) -> bool {
        self.role.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Patient {
    pub id: String,
    pub full_name: String,
    pub national_id: Option<String>,
    pub birth_date: Option<String>,
    pub sex: Option<String>,
    pub phone: Option<String>,
    pub notes: Option<String>,
    pub medical_record_no: Option<String>,
    pub allergies: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PatientForm {
    pub full_name: String,
    pub national_id: String,
    pub birth_date: String,
    pub sex: String,
    pub phone: String,
    pub notes: String,
    pub medical_record_no: String,
    pub allergies: String,
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum PatientCreateOutcome {
    Created(Patient),
    LikelyDuplicate(Vec<String>),
}

#[derive(Debug, Deserialize)]
struct PatientsResponse {
    patients: Vec<Patient>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PortalLinkStatus {
    Pending,
    Accepted,
    Revoked,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PortalLink {
    pub id: String,
    pub created_at: String,
    pub expires_at: String,
    pub clinic_name: String,
    pub status: PortalLinkStatus,
}

#[derive(Clone, Copy)]
pub(crate) enum PortalLinkAction {
    Accept,
    Reject,
    Revoke,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PortalPrescriptionSummary {
    pub id: String,
    pub clinic_name: String,
    pub status: String,
    pub rx_number: Option<i32>,
    pub issued_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PortalPrescription {
    #[serde(flatten)]
    pub summary: PortalPrescriptionSummary,
    pub diagnosis: Option<String>,
    pub instructions: Option<String>,
    pub warning_signs: Option<String>,
    pub medications: Vec<crate::forms::MedicationBlock>,
}

async fn portal_get<T: serde::de::DeserializeOwned>(path: &str) -> Result<T, RequestError> {
    serde_json::from_value(get_json_typed(path).await?)
        .map_err(|_| RequestError::Response("No se pudo leer la respuesta del portal.".to_owned()))
}

fn record_portal_path(patient_id: &str) -> Result<String, RequestError> {
    Ok(format!(
        "/api/patients/{}/portal-links",
        opaque_segment(patient_id)?
    ))
}

pub(crate) async fn fetch_record_portal_links(
    patient_id: &str,
) -> Result<Vec<PortalLink>, RequestError> {
    portal_get(&record_portal_path(patient_id)?).await
}

pub(crate) async fn request_record_portal_link(
    patient_id: &str,
    email: &str,
    identity_verified: bool,
) -> Result<(), RequestError> {
    post_json_typed(
        &record_portal_path(patient_id)?,
        json!({"email": email.trim(), "identityVerified": identity_verified}),
    )
    .await
    .map(|_| ())
}

pub(crate) async fn revoke_record_portal_link(
    patient_id: &str,
    link_id: &str,
) -> Result<(), RequestError> {
    let path = record_portal_path(patient_id)?;
    let link_id = opaque_segment(link_id)?;
    post_json_typed(&format!("{path}/{link_id}/revoke"), json!({}))
        .await
        .map(|_| ())
}

pub(crate) async fn fetch_portal_links() -> Result<Vec<PortalLink>, RequestError> {
    portal_get("/api/portal/links").await
}

pub(crate) async fn update_portal_link(
    link_id: &str,
    action: PortalLinkAction,
) -> Result<(), RequestError> {
    let id = opaque_segment(link_id)?;
    let action = match action {
        PortalLinkAction::Accept => "accept",
        PortalLinkAction::Reject => "reject",
        PortalLinkAction::Revoke => "revoke",
    };
    post_json_typed(&format!("/api/portal/links/{id}/{action}"), json!({}))
        .await
        .map(|_| ())
}

pub(crate) async fn fetch_portal_prescriptions(
    limit: u32,
    offset: u32,
) -> Result<Vec<PortalPrescriptionSummary>, RequestError> {
    portal_get(&format!(
        "/api/portal/prescriptions?limit={limit}&offset={offset}"
    ))
    .await
}

fn portal_prescription_path(id: &str) -> Result<String, RequestError> {
    Ok(format!("/api/portal/prescriptions/{}", opaque_segment(id)?))
}

pub(crate) async fn fetch_portal_prescription(id: &str) -> Result<PortalPrescription, RequestError> {
    portal_get(&portal_prescription_path(id)?).await
}

#[cfg(any(feature = "desktop", target_arch = "wasm32", test))]
pub(crate) fn portal_pdf_path(id: &str) -> Result<String, RequestError> {
    Ok(format!("{}/pdf", portal_prescription_path(id)?))
}

#[cfg(test)]
mod portal_path_tests {
    use super::*;

    #[test]
    fn direct_route_id_cannot_retarget_a_portal_request() {
        for id in [
            "", ".", "..", ".%2e", "%2e%2e", "../staff", "a/b", "a\\b", "%2F",
            "%252f", "a?limit=1", "a#b", " a", "a\tb", "á",
        ] {
            assert!(portal_pdf_path(id).is_err(), "{id:?}");
            assert!(record_portal_path(id).is_err(), "{id:?}");
        }
        assert_eq!(
            portal_pdf_path("0192a11b-4ad8-772b-bcae-3a5578a2fea8").unwrap(),
            "/api/portal/prescriptions/0192a11b-4ad8-772b-bcae-3a5578a2fea8/pdf"
        );
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrescriptionItem {
    pub id: String,
    pub prescription_id: String,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationCode {
    pub code: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IssuedSnapshotAsset {
    pub id: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IssuedSnapshot {
    pub version: u32,
    pub prescription_id: String,
    pub client_id: String,
    pub clinic_id: String,
    pub patient_id: String,
    pub patient_birth_date: Option<String>,
    pub doctor_id: String,
    pub actor_id: String,
    pub device_id: String,
    pub template_version_id: String,
    pub rx_number: i32,
    pub issued_at: String,
    pub doc_json: String,
    pub doc_sha256: String,
    pub theme: Option<String>,
    pub theme_sha256: String,
    pub assets: Vec<IssuedSnapshotAsset>,
    pub variables: Vec<(String, String)>,
    pub medications: Vec<crate::forms::MedicationBlock>,
}

#[cfg(any(feature = "server", feature = "desktop"))]
impl IssuedSnapshot {
    pub fn validate_structure(&self) -> Result<(), String> {
        use chrono::Datelike;
        use sha2::{Digest, Sha256};
        let invalid = || {
            "El documento emitido está incompleto o no coincide con sus datos fijados.".to_owned()
        };
        let hash = |value: &str| format!("{:x}", Sha256::digest(value.as_bytes()));
        if self.version != 1
            || self.rx_number < 1
            || [
                &self.prescription_id,
                &self.client_id,
                &self.clinic_id,
                &self.patient_id,
                &self.doctor_id,
                &self.actor_id,
                &self.template_version_id,
            ]
            .iter()
            .any(|value| value.trim().is_empty() || value.len() > 200)
            || self.device_id.len() > 200
            || self.doc_sha256 != hash(&self.doc_json)
            || self.theme_sha256 != hash(self.theme.as_deref().unwrap_or(""))
            || self.variables.len() != crate::forms::TEMPLATE_VARIABLES.len()
            || self
                .variables
                .iter()
                .zip(crate::forms::TEMPLATE_VARIABLES)
                .any(|((key, value), expected)| key != expected || value.len() > 16000)
        {
            return Err(invalid());
        }
        let document = crate::forms::parse_document(&self.doc_json)?;
        let mut ids: Vec<_> = document
            .images
            .into_iter()
            .filter_map(|image| image.asset_id)
            .collect();
        ids.extend(document.letterhead.logo_asset_id);
        ids.sort();
        ids.dedup();
        if self.assets.iter().map(|asset| &asset.id).ne(ids.iter())
            || self.assets.iter().any(|asset| {
                asset.sha256.len() != 64
                    || !asset.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
        {
            return Err(invalid());
        }
        let instant =
            chrono::DateTime::parse_from_rfc3339(&self.issued_at).map_err(|_| invalid())?;
        let local =
            instant.with_timezone(&chrono::FixedOffset::west_opt(5 * 3600).ok_or_else(invalid)?);
        if ["patient.name", "doctor.name", "clinic.name"]
            .iter()
            .any(|key| {
                self.variables
                    .iter()
                    .find(|(name, _)| name == *key)
                    .is_none_or(|(_, value)| value.trim().is_empty() || value == "—")
            })
        {
            return Err(invalid());
        }
        let value = |key: &str| {
            self.variables
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str())
                .unwrap_or("")
        };
        if value("prescription.number") != format!("{:06}", self.rx_number)
            || value("prescription.date") != local.format("%d-%m-%Y").to_string()
            || value("prescription.time") != local.format("%H:%M").to_string()
        {
            return Err(invalid());
        }
        let (age, detail) = if let Some(raw) = self.patient_birth_date.as_deref() {
            let birth =
                chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|_| invalid())?;
            let on = local.date_naive();
            if birth > on {
                return Err(invalid());
            }
            let mut years = on.year() - birth.year();
            if (on.month(), on.day()) < (birth.month(), birth.day()) {
                years -= 1;
            }
            let mut cursor = birth
                .with_year(
                    on.year() - i32::from((on.month(), on.day()) < (birth.month(), birth.day())),
                )
                .unwrap_or(birth);
            let mut months = 0;
            while let Some(next) = cursor
                .checked_add_months(chrono::Months::new(1))
                .filter(|next| *next <= on)
            {
                cursor = next;
                months += 1;
            }
            (
                format!("{years} años"),
                format!("{years}a {months}m {}d", (on - cursor).num_days()),
            )
        } else {
            ("—".to_owned(), "—".to_owned())
        };
        if value("patient.age") != age
            || value("patient.age_detail") != detail
            || self.medications.iter().any(|item| {
                item.name.trim().is_empty()
                    || [
                        &item.name,
                        &item.dose,
                        &item.route,
                        &item.frequency,
                        &item.duration,
                        &item.quantity,
                        &item.notes,
                    ]
                    .iter()
                    .any(|text| text.len() > 16000)
            })
        {
            return Err(invalid());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Prescription {
    pub id: String,
    pub patient_id: String,
    pub patient_name: String,
    pub doctor_id: Option<String>,
    pub clinic_id: String,
    pub template_version_id: Option<String>,
    pub status: String,
    #[serde(default)]
    pub revision: Option<i64>,
    pub rx_number: Option<i32>,
    pub diagnosis: Option<String>,
    pub validity: Option<String>,
    pub recetario_type: Option<String>,
    pub validity_days: Option<i32>,
    pub warning_signs: Option<String>,
    pub instructions: Option<String>,
    pub signed_at: Option<String>,
    pub voided_at: Option<String>,
    pub void_reason: Option<String>,
    pub client_id: String,
    pub supersedes_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
    #[serde(default)]
    pub items: Vec<PrescriptionItem>,
    #[serde(default)]
    pub verification: Option<VerificationCode>,
    #[serde(default)]
    pub issued_snapshot: Option<IssuedSnapshot>,
}

#[derive(Debug, Deserialize)]
struct PrescriptionsResponse {
    prescriptions: Vec<Prescription>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct PrescriptionItemForm {
    pub id: Option<String>,
    pub med_name: String,
    pub dose: String,
    pub route: String,
    pub frequency: String,
    pub duration: String,
    pub quantity: String,
    pub quantity_number: String,
    pub notes: String,
}

pub async fn fetch_prescriptions(
    patient_id: &str,
    status: &str,
    date: &str,
) -> Result<Vec<Prescription>, crate::http::RequestError> {
    let mut params = Vec::new();
    if !patient_id.trim().is_empty() {
        params.push(format!("patientId={}", encode_query(patient_id)));
    }
    if !status.trim().is_empty() {
        params.push(format!("status={}", encode_query(status)));
    }
    if !date.trim().is_empty() {
        params.push(format!("date={}", encode_query(date)));
    }
    let path = if params.is_empty() {
        "/api/prescriptions".to_owned()
    } else {
        format!("/api/prescriptions?{}", params.join("&"))
    };
    let value = crate::http::get_json_typed(&path).await?;
    let response: PrescriptionsResponse = serde_json::from_value(value).map_err(|_| {
        crate::http::RequestError::Response("No se pudo leer el historial de recetas.".to_owned())
    })?;
    Ok(response.prescriptions)
}

pub async fn fetch_prescription(id: &str) -> Result<Prescription, crate::http::RequestError> {
    let value = crate::http::get_json_typed(&format!("/api/prescriptions/{id}")).await?;
    decode_prescription(value)
}

fn decode_prescription(value: Value) -> Result<Prescription, crate::http::RequestError> {
    #[cfg(feature = "desktop")]
    let value = {
        let mut conn =
            crate::desktop_local::open_local_db().map_err(crate::http::RequestError::Response)?;
        crate::desktop_local::observe_server_draft(&mut conn, &value)
            .map_err(crate::http::RequestError::Response)?
    };
    serde_json::from_value(value)
        .map_err(|_| crate::http::RequestError::Response("No se pudo leer la receta.".to_owned()))
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PreviewVariable {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewImageSource {
    pub asset_id: String,
    pub data_url: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrescriptionPreview {
    pub id: String,
    pub status: String,
    pub rx_number: Option<i32>,
    pub verification_code: Option<String>,
    pub issued_at: String,
    pub doc_json: String,
    pub margin_mm: u32,
    pub variables: Vec<PreviewVariable>,
    pub medications: Vec<crate::forms::MedicationBlock>,
    pub qr_data_url: Option<String>,
    pub image_sources: Vec<PreviewImageSource>,
}

pub async fn fetch_prescription_preview(
    id: &str,
) -> Result<PrescriptionPreview, crate::http::RequestError> {
    #[cfg(feature = "desktop")]
    let session = crate::http::current_session_token();
    let preview = request_prescription_preview(id).await?;
    #[cfg(feature = "desktop")]
    if let Some(session) = session {
        use crate::desktop_local as local;
        let _ = local::open_local_db().and_then(|mut conn| {
            if local::get_meta(&mut conn, "session_token")?.as_deref() == Some(session.as_str())
                && crate::http::current_session_token().as_deref() == Some(session.as_str())
            {
                if let Some(row) = local::get_prescription(&mut conn, id)? {
                    let missing = local::uncached_issued_assets(&mut conn, &row)?;
                    local::cache_issued_preview_images(
                        &mut conn,
                        &missing,
                        &preview.image_sources,
                        &local::cache_dir(),
                    )?;
                }
            }
            Ok(())
        });
    }
    Ok(preview)
}

pub(crate) async fn request_prescription_preview(
    id: &str,
) -> Result<PrescriptionPreview, crate::http::RequestError> {
    let value = crate::http::get_json_typed(&format!("/api/prescriptions/{id}/preview")).await?;
    serde_json::from_value(value).map_err(|_| {
        crate::http::RequestError::Response("No se pudo leer la vista previa.".to_owned())
    })
}

fn parse_optional_i32(value: &str) -> Option<i32> {
    value.trim().parse::<i32>().ok()
}

#[allow(clippy::too_many_arguments)]
pub async fn create_prescription(
    patient_id: &str,
    template_version_id: &str,
    client_id: &str,
    diagnosis: &str,
    validity: &str,
    recetario_type: &str,
    validity_days: &str,
    warning_signs: &str,
    instructions: &str,
) -> Result<Prescription, String> {
    let value = post_json(
        "/api/prescriptions",
        json!({
            "patientId": patient_id,
            "templateVersionId": template_version_id,
            "clientId": client_id,
            "diagnosis": diagnosis,
            "validity": validity,
            "recetarioType": recetario_type,
            "validityDays": parse_optional_i32(validity_days),
            "warningSigns": warning_signs,
            "instructions": instructions,
        }),
    )
    .await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer la receta.".to_owned())
}

#[allow(clippy::too_many_arguments)]
pub async fn update_prescription(
    id: &str,
    expected_revision: Option<i64>,
    diagnosis: &str,
    validity: &str,
    recetario_type: &str,
    validity_days: &str,
    warning_signs: &str,
    instructions: &str,
) -> Result<Prescription, crate::http::RequestError> {
    let value = crate::http::put_json_typed(
        &format!("/api/prescriptions/{id}"),
        json!({
            "expectedRevision": expected_revision,
            "diagnosis": diagnosis,
            "validity": validity,
            "recetarioType": recetario_type,
            "validityDays": parse_optional_i32(validity_days),
            "warningSigns": warning_signs,
            "instructions": instructions,
        }),
    )
    .await?;
    decode_prescription(value)
}

fn item_body(form: &PrescriptionItemForm) -> Value {
    json!({
        "itemId": form.id,
        "medName": form.med_name,
        "dose": form.dose,
        "route": form.route,
        "frequency": form.frequency,
        "duration": form.duration,
        "quantity": form.quantity,
        "quantityNumber": parse_optional_i32(&form.quantity_number),
        "notes": form.notes,
    })
}

pub async fn upsert_prescription_item(
    prescription_id: &str,
    form: &PrescriptionItemForm,
    expected_revision: Option<i64>,
) -> Result<Prescription, crate::http::RequestError> {
    let mut body = item_body(form);
    body["expectedRevision"] = expected_revision.into();
    let value =
        crate::http::post_json_typed(&format!("/api/prescriptions/{prescription_id}/items"), body)
            .await?;
    decode_prescription(value)
}

pub async fn delete_prescription_item(
    prescription_id: &str,
    item_id: &str,
    expected_revision: Option<i64>,
) -> Result<Prescription, crate::http::RequestError> {
    crate::http::delete_json_body(
        &format!("/api/prescriptions/{prescription_id}/items/{item_id}"),
        json!({"expectedRevision": expected_revision}),
    )
    .await
    .and_then(decode_prescription)
}

pub async fn reorder_prescription_items(
    prescription_id: &str,
    item_ids: &[String],
    expected_revision: Option<i64>,
) -> Result<Prescription, crate::http::RequestError> {
    let value = crate::http::post_json_typed(
        &format!("/api/prescriptions/{prescription_id}/items/reorder"),
        json!({ "itemIds": item_ids, "expectedRevision": expected_revision }),
    )
    .await?;
    decode_prescription(value)
}

pub async fn sign_prescription(
    id: &str,
    acknowledge_warnings: bool,
    expected_revision: Option<i64>,
) -> Result<Prescription, crate::http::RequestError> {
    let value = crate::http::post_json_typed(
        &format!("/api/prescriptions/{id}/sign"),
        json!({ "acknowledgeWarnings": acknowledge_warnings, "expectedRevision": expected_revision }),
    )
    .await?;
    decode_prescription(value)
}

pub async fn void_prescription(id: &str, reason: &str) -> Result<Prescription, String> {
    let value = post_json(
        &format!("/api/prescriptions/{id}/void"),
        json!({ "voidReason": reason }),
    )
    .await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer la receta.".to_owned())
}

pub async fn supersede_prescription(
    id: &str,
    client_id: &str,
    acknowledge_warnings: bool,
    expected_revision: Option<i64>,
) -> Result<Prescription, crate::http::RequestError> {
    let value = crate::http::post_json_typed(
        &format!("/api/prescriptions/{id}/supersede"),
        json!({
            "clientId": client_id,
            "acknowledgeWarnings": acknowledge_warnings,
            "expectedRevision": expected_revision,
        }),
    )
    .await?;
    decode_prescription(value)
}

#[cfg(feature = "desktop")]
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncEvent {
    pub cursor: i64,
    pub action: String,
    pub entity: String,
    pub entity_id: String,
    #[serde(default)]
    pub at: String,
}

#[cfg(feature = "desktop")]
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    pub cursor: i64,
    #[serde(default)]
    pub events: Vec<SyncEvent>,
}

#[cfg(feature = "desktop")]
pub async fn fetch_sync_state(since: i64) -> Result<SyncState, String> {
    let value = get_json(&format!("/api/sync/state?since={since}")).await?;
    serde_json::from_value(value)
        .map_err(|_| "No se pudo leer el estado de sincronización.".to_owned())
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserRow {
    pub profile_id: String,
    pub display_name: String,
    pub email: String,
    pub role: String,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
struct UsersResponse {
    users: Vec<UserRow>,
}

const OUTGOING_INVITATIONS: &str = "/api/settings/users/invitations";
const INCOMING_INVITATIONS: &str = "/api/doctor-invitations";

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DoctorInvitation {
    pub id: String,
    pub created_at: String,
    pub expires_at: String,
    pub clinic_name: Option<String>,
}

pub(crate) async fn doctor_invitations(outgoing: bool) -> Result<Vec<DoctorInvitation>, String> {
    let path = if outgoing { OUTGOING_INVITATIONS } else { INCOMING_INVITATIONS };
    serde_json::from_value(get_json(path).await?)
        .map_err(|_| "No se pudieron leer las invitaciones.".to_owned())
}

pub(crate) async fn invite_doctor(email: &str) -> Result<(), String> {
    post_json(OUTGOING_INVITATIONS, json!({ "email": email })).await.map(|_| ())
}

pub(crate) async fn cancel_doctor_invitation(id: &str) -> Result<(), String> {
    post_json(&format!("{OUTGOING_INVITATIONS}/{id}/cancel"), json!({})).await.map(|_| ())
}

pub(crate) async fn respond_to_doctor_invitation(id: &str, accept: bool) -> Result<(), String> {
    let action = if accept { "accept" } else { "decline" };
    post_json(&format!("{INCOMING_INVITATIONS}/{id}/{action}"), json!({})).await.map(|_| ())
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRow {
    pub id: String,
    pub profile_id: String,
    pub profile_name: String,
    pub name: Option<String>,
    pub platform: String,
    pub app_version: Option<String>,
    pub last_seen_at: Option<String>,
    pub revoked_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
struct DevicesResponse {
    devices: Vec<DeviceRow>,
}

pub async fn register_current_device() -> Result<(), String> {
    post_json(
        "/api/devices/register",
        json!({
            "deviceId": device::device_id(),
            "platform": device::platform(),
            "name": device::name(),
            "appVersion": env!("CARGO_PKG_VERSION"),
        }),
    )
    .await
    .map(|_| ())
}

pub async fn fetch_devices() -> Result<Vec<DeviceRow>, String> {
    let value = get_json("/api/devices").await?;
    let response: DevicesResponse = serde_json::from_value(value)
        .map_err(|_| "No se pudo leer la lista de dispositivos.".to_owned())?;
    Ok(response.devices)
}

pub async fn revoke_device(device_id: &str) -> Result<(), String> {
    post_json("/api/devices/revoke", json!({ "deviceId": device_id }))
        .await
        .map(|_| ())
}

pub async fn select_practice(clinic_id: &str) -> Result<Me, crate::http::RequestError> {
    let value = crate::http::post_json_typed(
        "/api/practices/select",
        json!({ "clinicId": clinic_id }),
    )
    .await?;
    serde_json::from_value(value).map_err(|_| {
        crate::http::RequestError::Response("No se pudo leer el perfil.".to_owned())
    })
}

pub async fn fetch_me() -> Result<Me, String> {
    let value = get_json("/api/me").await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer el perfil.".to_owned())
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditRow {
    pub id: String,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    pub action: String,
    pub entity: String,
    pub entity_id: String,
    pub metadata: Value,
    pub at: String,
}

#[derive(Debug, Deserialize)]
struct AuditResponse {
    audit: Vec<AuditRow>,
}

pub async fn fetch_audit(action: &str, entity: &str, q: &str) -> Result<Vec<AuditRow>, String> {
    let mut params = Vec::new();
    if !action.trim().is_empty() {
        params.push(format!("action={}", encode_query(action)));
    }
    if !entity.trim().is_empty() {
        params.push(format!("entity={}", encode_query(entity)));
    }
    if !q.trim().is_empty() {
        params.push(format!("q={}", encode_query(q)));
    }
    let path = if params.is_empty() {
        "/api/audit".to_owned()
    } else {
        format!("/api/audit?{}", params.join("&"))
    };
    let value = get_json(&path).await?;
    let response: AuditResponse = serde_json::from_value(value)
        .map_err(|_| "No se pudo leer el registro de auditoría.".to_owned())?;
    Ok(response.audit)
}

pub async fn fetch_users() -> Result<Vec<UserRow>, String> {
    let value = get_json("/api/settings/users").await?;
    let response: UsersResponse = serde_json::from_value(value)
        .map_err(|_| "No se pudo leer la lista de usuarios.".to_owned())?;
    Ok(response.users)
}

pub async fn set_role(profile_id: &str, role: &str) -> Result<(), String> {
    post_json(
        "/api/settings/users/role",
        json!({ "profileId": profile_id, "role": role }),
    )
    .await
    .map(|_| ())
}

pub async fn remove_member(profile_id: &str) -> Result<(), String> {
    post_json(
        "/api/settings/users/remove",
        json!({ "profileId": profile_id }),
    )
    .await
    .map(|_| ())
}

pub async fn disable_profile(profile_id: &str, disabled: bool) -> Result<(), String> {
    post_json(
        "/api/settings/users/disable",
        json!({ "profileId": profile_id, "disabled": disabled }),
    )
    .await
    .map(|_| ())
}

pub async fn update_profile(
    display_name: &str,
    specialty: &str,
    license_no: &str,
    national_id: &str,
    phone: &str,
    email: &str,
) -> Result<Me, String> {
    let value = post_json(
        "/api/settings/profile",
        json!({
            "displayName": display_name,
            "specialty": specialty,
            "licenseNo": license_no,
            "nationalId": national_id,
            "phone": phone,
            "email": email
        }),
    )
    .await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer el perfil.".to_owned())
}

fn patient_body(form: &PatientForm) -> Value {
    json!({
        "fullName": form.full_name,
        "nationalId": form.national_id,
        "birthDate": form.birth_date,
        "sex": form.sex,
        "phone": form.phone,
        "notes": form.notes,
        "medicalRecordNo": form.medical_record_no,
        "allergies": form.allergies,
    })
}

pub async fn fetch_patients(query: &str) -> Result<Vec<Patient>, String> {
    let query = query.trim();
    let path = if query.is_empty() {
        "/api/patients".to_owned()
    } else {
        format!("/api/patients?q={}", encode_query(query))
    };
    let value = get_json(&path).await?;
    let response: PatientsResponse = serde_json::from_value(value)
        .map_err(|_| "No se pudieron cargar los pacientes.".to_owned())?;
    Ok(response.patients)
}

pub async fn fetch_patient(id: &str) -> Result<Patient, String> {
    let value = get_json(&format!("/api/patients/{id}")).await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer el paciente.".to_owned())
}

pub async fn create_patient(
    form: &PatientForm,
    confirm_duplicate: bool,
) -> Result<PatientCreateOutcome, String> {
    let mut body = patient_body(form);
    if confirm_duplicate {
        body["confirmDuplicate"] = json!(true);
    }
    let value = post_json("/api/patients", body).await?;
    if value.get("warning").and_then(|warning| warning.as_str()) == Some("likely_duplicate") {
        let ids = value
            .get("patientIds")
            .and_then(|ids| ids.as_array())
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| id.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        return Ok(PatientCreateOutcome::LikelyDuplicate(ids));
    }
    serde_json::from_value(value)
        .map(PatientCreateOutcome::Created)
        .map_err(|_| "No se pudo leer el paciente.".to_owned())
}

#[cfg(feature = "desktop")]
pub async fn create_patient_with_client_id(
    form: &PatientForm,
    client_id: &str,
) -> Result<PatientCreateOutcome, String> {
    let mut body = patient_body(form);
    body["clientId"] = json!(client_id);
    body["confirmDuplicate"] = json!(true);
    let value = post_json("/api/patients", body).await?;
    if value.get("warning").and_then(|warning| warning.as_str()) == Some("likely_duplicate") {
        let ids = value
            .get("patientIds")
            .and_then(|ids| ids.as_array())
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| id.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        return Ok(PatientCreateOutcome::LikelyDuplicate(ids));
    }
    serde_json::from_value(value)
        .map(PatientCreateOutcome::Created)
        .map_err(|_| "No se pudo leer el paciente.".to_owned())
}

pub async fn update_patient(id: &str, form: &PatientForm) -> Result<Patient, String> {
    let value = put_json(&format!("/api/patients/{id}"), patient_body(form)).await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer el paciente.".to_owned())
}

pub async fn delete_patient(id: &str) -> Result<(), String> {
    delete_json(&format!("/api/patients/{id}"))
        .await
        .map(|_| ())
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateVersion {
    pub id: String,
    pub template_id: String,
    pub version_no: i32,
    pub doc_json: String,
    pub variables_spec: Value,
    pub theme: Option<String>,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: String,
    pub owner_type: String,
    pub owner_id: String,
    #[serde(default)]
    pub shared: bool,
    pub name: String,
    pub status: String,
    pub current_version_id: Option<String>,
    pub current_version: Option<TemplateVersion>,
    #[serde(default)]
    pub versions: Vec<TemplateVersion>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
struct TemplatesResponse {
    templates: Vec<Template>,
}

pub async fn fetch_templates() -> Result<Vec<Template>, RequestError> {
    let value = get_json_typed("/api/templates").await?;
    let response: TemplatesResponse = serde_json::from_value(value).map_err(|_| {
        RequestError::Response("No se pudo leer la lista de plantillas.".to_owned())
    })?;
    Ok(response.templates)
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateShare {
    pub id: String,
    pub version_id: String,
    pub template_name: String,
    pub version_no: i32,
    pub status: String,
    pub can_review: bool,
    pub can_withdraw: bool,
}

#[derive(Deserialize)]
struct TemplateSharesResponse {
    shares: Vec<TemplateShare>,
}

pub async fn fetch_template_shares() -> Result<Vec<TemplateShare>, String> {
    let value = get_json("/api/template-shares").await?;
    let response: TemplateSharesResponse = serde_json::from_value(value)
        .map_err(|_| "No se pudo leer la lista de solicitudes.".to_owned())?;
    Ok(response.shares)
}

pub async fn submit_template_share(version_id: &str) -> Result<(), String> {
    post_json("/api/template-shares", json!({ "version_id": version_id }))
        .await
        .map(|_| ())
}

pub async fn transition_template_share(id: &str, action: &str) -> Result<(), String> {
    let id = opaque_segment(id).map_err(|error| error.to_string())?;
    post_json(
        &format!("/api/template-shares/{id}"),
        json!({ "action": action }),
    )
    .await
    .map(|_| ())
}

pub async fn fetch_template(id: &str) -> Result<Template, String> {
    let value = get_json(&format!("/api/templates/{id}")).await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer la plantilla.".to_owned())
}
pub async fn create_template_with_preset(
    name: &str,
    owner_type: &str,
    preset: Option<&str>,
) -> Result<Template, String> {
    let mut body = json!({ "name": name, "ownerType": owner_type });
    if let Some(preset) = preset {
        body["preset"] = json!(preset);
    }
    let value = post_json("/api/templates", body).await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer la plantilla.".to_owned())
}
#[cfg(feature = "desktop")]
pub async fn create_template_with_client_id(
    name: &str,
    owner_type: &str,
    client_id: &str,
) -> Result<Template, String> {
    let value = post_json(
        "/api/templates",
        json!({ "name": name, "ownerType": owner_type, "clientId": client_id }),
    )
    .await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer la plantilla.".to_owned())
}

pub async fn create_template_version(
    template_id: &str,
    doc_json: &str,
    theme: &str,
) -> Result<TemplateVersion, String> {
    let value = post_json(
        &format!("/api/templates/{template_id}/versions"),
        json!({ "docJson": doc_json, "theme": theme }),
    )
    .await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer la versión.".to_owned())
}

pub async fn update_template_version(
    template_id: &str,
    version_id: &str,
    doc_json: &str,
    theme: &str,
) -> Result<TemplateVersion, String> {
    let value = put_json(
        &format!("/api/templates/{template_id}/versions/{version_id}"),
        json!({ "docJson": doc_json, "theme": theme }),
    )
    .await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer la versión.".to_owned())
}

pub async fn publish_template(template_id: &str, version_id: &str) -> Result<Template, String> {
    let value = post_json(
        &format!("/api/templates/{template_id}/publish"),
        json!({ "versionId": version_id }),
    )
    .await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer la plantilla.".to_owned())
}

pub async fn archive_template(template_id: &str) -> Result<Template, String> {
    let value = post_json(&format!("/api/templates/{template_id}/archive"), json!({})).await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer la plantilla.".to_owned())
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetRow {
    pub id: String,
    pub kind: String,
    pub original_name: Option<String>,
    pub content_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub status: String,
    pub url: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetQuota {
    pub limit: i64,
    pub used: i64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetLibrary {
    pub assets: Vec<AssetRow>,
    pub quota: AssetQuota,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClinicSettings {
    pub id: String,
    pub name: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub timezone: String,
    #[serde(default)]
    pub retention_days: i32,
    #[serde(default)]
    pub llm_url_template: Option<String>,
    #[serde(default)]
    pub server_retention_until: Option<String>,
    #[serde(default)]
    pub data_grace_ends_at: Option<String>,
    pub logo: Option<AssetRow>,
}

pub async fn fetch_assets() -> Result<AssetLibrary, String> {
    let value = get_json("/api/assets").await?;
    serde_json::from_value(value)
        .map_err(|_| "No se pudo leer la biblioteca de imágenes.".to_owned())
}

pub(crate) async fn template_image_source(asset_id: &str) -> Result<String, String> {
    let asset_id = opaque_segment(asset_id).map_err(|error| error.to_string())?;
    let value = get_json(&format!("/api/assets/{asset_id}/url")).await?;
    let source = value["url"]
        .as_str()
        .ok_or_else(|| "No se pudo leer la dirección de la imagen.".to_owned())?;
    #[cfg(feature = "desktop")]
    if source == format!("/api/assets/{asset_id}/content") {
        use base64::{engine::general_purpose::STANDARD, Engine as _};

        let content_type = value["asset"]["contentType"]
            .as_str()
            .ok_or_else(|| "No se pudo leer el tipo de imagen.".to_owned())?;
        let bytes = crate::http::get_authenticated_bytes(source).await?;
        let mut data_url = format!("data:{content_type};base64,");
        STANDARD.encode_string(bytes, &mut data_url);
        return Ok(data_url);
    }
    Ok(source.to_owned())
}

pub async fn upload_asset(file_name: String, bytes: Vec<u8>) -> Result<AssetRow, String> {
    let value = post_file("/api/assets", file_name, bytes).await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer la imagen subida.".to_owned())
}

pub async fn upload_template_image(
    template_id: &str,
    file_name: String,
    bytes: Vec<u8>,
) -> Result<AssetRow, String> {
    let value = post_file(
        &format!("/api/assets?templateId={}", encode_query(template_id)),
        file_name,
        bytes,
    )
    .await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer la imagen subida.".to_owned())
}

pub async fn upload_logo(file_name: String, bytes: Vec<u8>) -> Result<AssetRow, String> {
    let value = post_file("/api/clinic/logo", file_name, bytes).await?;
    serde_json::from_value(value).map_err(|_| "No se pudo leer el logo subido.".to_owned())
}

pub async fn delete_asset(asset_id: &str) -> Result<(), String> {
    delete_json(&format!("/api/assets/{asset_id}"))
        .await
        .map(|_| ())
}

pub async fn fetch_clinic_settings() -> Result<ClinicSettings, String> {
    let value = get_json("/api/clinic").await?;
    serde_json::from_value(value)
        .map_err(|_| "No se pudo leer la configuración de la clínica.".to_owned())
}

pub async fn update_clinic_settings(
    name: &str,
    address: &str,
    phone: &str,
    llm_url_template: &str,
    timezone: &str,
    retention_days: i32,
) -> Result<ClinicSettings, String> {
    let value = put_json(
        "/api/clinic",
        json!({
            "name": name,
            "address": address,
            "phone": phone,
            "llmUrlTemplate": llm_url_template,
            "timezone": timezone,
            "retentionDays": retention_days,
        }),
    )
    .await?;
    serde_json::from_value(value)
        .map_err(|_| "No se pudo leer la configuración de la clínica.".to_owned())
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationResult {
    pub status: String,
    pub doctor_name: Option<String>,
    pub issued_at: Option<String>,
    pub rx_number: Option<i32>,
}

pub async fn fetch_verification(code: &str) -> Result<VerificationResult, String> {
    let path = format!("/api/verify/{}", encode_query(code));
    let value = get_json(&path).await?;
    serde_json::from_value(value).map_err(|_| "No se pudo verificar la receta.".to_owned())
}
