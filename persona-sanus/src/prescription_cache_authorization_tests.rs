use crate::desktop_local as local;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;
use serde_json::{json, Value};

fn database() -> SqliteConnection {
    let mut conn = SqliteConnection::establish(":memory:").unwrap();
    local::initialize_test_db(&mut conn);
    conn
}

fn identity(
    conn: &mut SqliteConnection,
    user: &str,
    role: &str,
    doctor: Option<&str>,
    clinic: &str,
) {
    local::set_meta(conn, "session_token", "token").unwrap();
    local::set_meta(conn, "session_expires_at", "2099-01-01T00:00:00Z").unwrap();
    local::set_meta(conn, "session_user", &json!({"id": user}).to_string()).unwrap();
    local::set_meta(
        conn,
        "session_profile",
        &json!({
            "profile": {"id": user}, "role": role, "clinic": {"id": clinic},
            "doctor": doctor.map(|id| json!({"id": id}))
        })
        .to_string(),
    )
    .unwrap();
}

fn prescription(id: &str, clinic: &str, doctor: Option<&str>, status: &str) -> Value {
    json!({"id": id, "patient_id": "patient", "clinic_id": clinic,
        "doctor_id": doctor, "template_version_id": "template", "status": status, "revision": 0,
        "diagnosis": format!("diagnosis-{id}"), "client_id": id,
        "recetario_type": "ambulatorio", "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z", "created_by": "author"})
}

fn cache(conn: &mut SqliteConnection, id: &str, doctor: Option<&str>, status: &str) {
    local::cache_prescription(conn, &prescription(id, "clinic", doctor, status)).unwrap();
}

fn creation_inputs(conn: &mut SqliteConnection) {
    local::cache_patient(
        conn,
        &json!({
            "id": "patient", "clinic_id": "clinic", "full_name": "Synthetic patient",
            "client_id": "patient", "created_at": "2026", "updated_at": "2026"
        }),
    )
    .unwrap();
    local::cache_template(
        conn,
        &json!({
            "id": "template-head", "owner_type": "clinic", "owner_id": "clinic",
            "name": "Synthetic template", "status": "published", "current_version_id": "template",
            "client_id": "template-head", "created_at": "2026", "updated_at": "2026"
        }),
    )
    .unwrap();
    local::cache_template_version(
        conn,
        &json!({
            "id": "template", "template_id": "template-head", "version_no": 1,
            "doc_json": crate::forms::default_document_json(), "variables_spec": "[]",
            "status": "published", "created_at": "2026", "updated_at": "2026"
        }),
    )
    .unwrap();
}

#[test]
fn online_first_prescriptions_roles_identity_and_items_fail_closed() {
    let mut conn = database();
    identity(&mut conn, "nurse", "nursing", None, "clinic");
    cache(&mut conn, "a-draft", Some("a"), "draft");
    cache(&mut conn, "b-signed", Some("b"), "signed");
    cache(&mut conn, "unassigned", None, "draft");
    local::cache_prescription_item(&mut conn, &json!({"id":"item", "prescription_id":"a-draft", "position":1, "med_name":"medicine", "created_at":"2026", "updated_at":"2026"})).unwrap();
    assert_eq!(local::list_prescriptions(&mut conn, "").unwrap().len(), 3);
    assert_eq!(
        local::local_prescription_items(&mut conn, "a-draft")
            .unwrap()
            .len(),
        1
    );
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    assert!(local::list_prescriptions(&mut conn, "").unwrap().is_empty());
    assert!(local::local_prescription_items(&mut conn, "a-draft").is_err());
    cache(&mut conn, "a-draft", Some("a"), "draft");
    cache(&mut conn, "unassigned", None, "draft");
    assert!(local::cache_prescription(
        &mut conn,
        &prescription("b-signed", "clinic", Some("b"), "signed")
    )
    .is_err());
    assert_eq!(
        local::list_prescriptions(&mut conn, "draft").unwrap().len(),
        2
    );
    assert!(local::get_prescription(&mut conn, "b-signed")
        .unwrap()
        .is_none());
    assert!(local::update_local_prescription(
        &mut conn, "a-draft", "changed", "", "", None, "", "", "doctor-a"
    )
    .is_ok());
    assert!(local::update_local_prescription(
        &mut conn, "a-draft", "bad", "", "", None, "", "", "other"
    )
    .is_err());
    identity(&mut conn, "doctor-a", "doctor", None, "clinic");
    assert!(local::list_prescriptions(&mut conn, "").unwrap().is_empty());
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "other-clinic");
    assert!(local::list_prescriptions(&mut conn, "").unwrap().is_empty());
    local::set_meta(&mut conn, "session_profile", "null").unwrap();
    assert!(local::list_prescriptions(&mut conn, "").unwrap().is_empty());
}

#[test]
fn unsynced_work_and_outbox_survive_identity_changes() {
    let mut conn = database();
    identity(&mut conn, "a", "doctor", Some("doctor-a"), "clinic");
    creation_inputs(&mut conn);
    let created = local::create_local_prescription(
        &mut conn,
        "patient",
        "template",
        "clinic",
        Some("doctor-a"),
        "private",
        "",
        "",
        "a",
    )
    .unwrap();
    assert!(local::get_prescription(&mut conn, &created.id)
        .unwrap()
        .is_some());
    assert!(local::upsert_local_prescription_item(
        &mut conn,
        &created.id,
        None,
        "medicine",
        "",
        "",
        "",
        "",
        "",
        None,
        "",
        "a"
    )
    .is_ok());
    let before = local::outbox_rows(&mut conn).unwrap();
    identity(&mut conn, "b", "doctor", Some("doctor-b"), "clinic");
    assert!(local::get_prescription(&mut conn, &created.id)
        .unwrap()
        .is_none());
    assert!(local::update_local_prescription(
        &mut conn,
        &created.id,
        "bad",
        "",
        "",
        None,
        "",
        "",
        "b"
    )
    .is_err());
    assert_eq!(local::outbox_rows(&mut conn).unwrap(), before);
    identity(&mut conn, "a", "doctor", Some("doctor-a"), "clinic");
    assert_eq!(
        local::get_prescription(&mut conn, &created.id)
            .unwrap()
            .unwrap()["diagnosis"],
        "private"
    );
    assert_eq!(
        local::local_prescription_items(&mut conn, &created.id)
            .unwrap()
            .len(),
        1
    );
    local::mark_outbox_failed(&mut conn, &created.outbox_id, "rejected").unwrap();
    assert!(local::outbox_rows(&mut conn)
        .unwrap()
        .iter()
        .any(|row| row["id"] == created.outbox_id
            && row["status"] == "failed"
            && row["lastError"] == "rejected"));
}

#[test]
fn online_first_prescriptions_secretary_and_administrator_read_only() {
    let mut conn = database();
    identity(&mut conn, "secretary", "secretary", None, "clinic");
    assert!(
        local::cache_prescription(&mut conn, &prescription("draft", "clinic", None, "draft"))
            .is_err()
    );
    cache(&mut conn, "signed", Some("a"), "signed");
    cache(&mut conn, "voided", Some("a"), "voided");
    cache(&mut conn, "superseded", Some("b"), "superseded");
    assert_eq!(local::list_prescriptions(&mut conn, "").unwrap().len(), 3);
    assert!(local::update_local_prescription(
        &mut conn,
        "signed",
        "bad",
        "",
        "",
        None,
        "",
        "",
        "secretary"
    )
    .is_err());
    identity(&mut conn, "admin", "administrator", None, "clinic");
    cache(&mut conn, "draft", Some("b"), "draft");
    cache(&mut conn, "signed", Some("a"), "signed");
    assert_eq!(local::list_prescriptions(&mut conn, "").unwrap().len(), 2);
    assert!(local::update_local_prescription(
        &mut conn, "draft", "bad", "", "", None, "", "", "admin"
    )
    .is_err());
    assert!(local::create_local_prescription(
        &mut conn, "patient", "template", "clinic", None, "", "", "", "admin"
    )
    .is_err());
}

#[test]
fn online_first_prescriptions_nursing_handoff_stays_draft_and_issued_cache_is_read_only() {
    let mut conn = database();
    identity(&mut conn, "nurse", "nursing", None, "clinic");
    cache(&mut conn, "handoff", None, "draft");
    let nursing_update = local::update_local_prescription(
        &mut conn, "handoff", "nursing", "", "", None, "", "", "nurse",
    )
    .unwrap();
    assert!(local::has_unacknowledged_draft_changes(&mut conn, "handoff").unwrap());
    let operation = local::outbox_rows(&mut conn)
        .unwrap()
        .into_iter()
        .find(|row| row["id"] == nursing_update)
        .unwrap();
    let mut acknowledged = local::get_prescription(&mut conn, "handoff")
        .unwrap()
        .unwrap();
    acknowledged["revision"] = json!(1);
    local::acknowledge_draft_replay(&mut conn, &operation, &acknowledged).unwrap();
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    let mut handoff = prescription("handoff", "clinic", None, "draft");
    handoff["revision"] = json!(1);
    local::cache_prescription(&mut conn, &handoff).unwrap();
    let draft = local::get_prescription(&mut conn, "handoff")
        .unwrap()
        .unwrap();
    assert_eq!(draft["status"], "draft");
    assert!(
        draft["doctorId"].is_null()
            && draft["rxNumber"].is_null()
            && draft["verification"].is_null()
    );
    assert!(local::offline_pdf_action_input(&mut conn, "handoff").is_err());
    assert!(!local::has_unacknowledged_draft_changes(&mut conn, "handoff").unwrap());
    let issued = local::issued_snapshot_tests::server_issued("handoff", "a", "signed");
    local::observe_server_draft(&mut conn, &issued).unwrap();
    assert!(local::update_local_prescription(
        &mut conn, "handoff", "bad", "", "", None, "", "", "doctor-a"
    )
    .is_err());
    assert!(local::upsert_local_prescription_item(
        &mut conn, "handoff", None, "bad", "", "", "", "", "", None, "", "doctor-a"
    )
    .is_err());
    assert!(local::pending_outbox_rows(&mut conn).unwrap().is_empty());
}

#[test]
fn online_first_prescriptions_pending_and_failed_item_operations_protect_drafts() {
    let mut conn = database();
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    cache(&mut conn, "draft", Some("a"), "draft");
    let item = local::upsert_local_prescription_item(
        &mut conn, "draft", None, "medicine", "", "", "", "", "", None, "", "doctor-a",
    )
    .unwrap();
    assert!(local::has_pending_outbox(&mut conn, "draft").unwrap());
    let rows = local::outbox_rows(&mut conn).unwrap();
    let operation = rows.iter().find(|row| row["entityId"] == item).unwrap();
    let outbox_id = operation["id"].as_str().unwrap();
    local::mark_outbox_failed(&mut conn, outbox_id, "rejected").unwrap();
    assert!(local::has_pending_outbox(&mut conn, "draft").unwrap());
    diesel::sql_query(
        "UPDATE prescriptions SET synced_at = '2026-01-01T00:00:00Z' WHERE id = 'draft'",
    )
    .execute(&mut conn)
    .unwrap();
    assert!(!local::evict_local_cache_row(&mut conn, "prescriptions", "draft").unwrap());
    assert_eq!(
        local::local_prescription_items(&mut conn, "draft")
            .unwrap()
            .len(),
        1
    );
    let mut acknowledged = local::get_prescription(&mut conn, "draft")
        .unwrap()
        .unwrap();
    acknowledged["revision"] = json!(1);
    local::acknowledge_draft_replay(&mut conn, operation, &acknowledged).unwrap();
    assert!(!local::has_pending_outbox(&mut conn, "draft").unwrap());
}

#[test]
fn legacy_rows_require_reauthorization_without_deleting_work() {
    let mut conn = database();
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    cache(&mut conn, "legacy", Some("a"), "draft");
    diesel::sql_query("DELETE FROM sync_meta WHERE key = 'prescription_scope:legacy'")
        .execute(&mut conn)
        .unwrap();
    let outbox = local::enqueue_outbox(
        &mut conn,
        "update_prescription",
        "prescription",
        "legacy",
        &json!({"prescriptionId":"legacy"}),
    )
    .unwrap();
    assert!(local::get_prescription(&mut conn, "legacy")
        .unwrap()
        .is_none());
    assert!(local::has_pending_outbox(&mut conn, "legacy").unwrap());
    assert!(local::outbox_rows(&mut conn)
        .unwrap()
        .iter()
        .any(|row| row["id"] == outbox));
    let operation = local::outbox_rows(&mut conn)
        .unwrap()
        .into_iter()
        .find(|row| row["id"] == outbox)
        .unwrap();
    let acknowledged = json!({
        "id":"legacy", "patientId":"patient", "clinicId":"clinic", "doctorId":"a",
        "templateVersionId":"template", "status":"draft", "revision":1,
        "diagnosis":"diagnosis-legacy", "clientId":"legacy", "recetarioType":"ambulatorio",
        "createdAt":"2026-01-01T00:00:00Z", "updatedAt":"2026-01-01T00:00:00Z",
        "createdBy":"author", "items":[]
    });
    local::acknowledge_draft_replay(&mut conn, &operation, &acknowledged).unwrap();
    assert_eq!(
        local::get_prescription(&mut conn, "legacy")
            .unwrap()
            .unwrap()["diagnosis"],
        "diagnosis-legacy"
    );
    identity(&mut conn, "doctor-b", "doctor", Some("b"), "clinic");
    assert!(local::get_prescription(&mut conn, "legacy")
        .unwrap()
        .is_none());
}

#[test]
fn refresh_never_overwrites_pending_or_failed_local_changes() {
    let mut conn = database();
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    cache(&mut conn, "draft", Some("a"), "draft");
    let item = local::upsert_local_prescription_item(
        &mut conn,
        "draft",
        None,
        "local medicine",
        "",
        "",
        "",
        "",
        "",
        None,
        "",
        "doctor-a",
    )
    .unwrap();
    let operation = local::outbox_rows(&mut conn)
        .unwrap()
        .into_iter()
        .find(|row| row["entityId"] == item)
        .unwrap();
    let outbox_id = operation["id"].as_str().unwrap();
    let mut remote = prescription("draft", "clinic", Some("a"), "draft");
    remote["diagnosis"] = json!("remote");
    remote["revision"] = json!(2);
    assert_eq!(
        local::list_prescriptions(&mut conn, "pending_sync")
            .unwrap()
            .len(),
        1
    );
    assert!(local::cache_prescription(&mut conn, &remote).is_err());
    assert_eq!(
        local::local_prescription_items(&mut conn, "draft").unwrap()[0]["medName"],
        "local medicine"
    );
    local::mark_outbox_failed(&mut conn, outbox_id, "server rejected").unwrap();
    assert_eq!(
        local::list_prescriptions(&mut conn, "failed")
            .unwrap()
            .len(),
        1
    );
    assert!(local::cache_prescription(&mut conn, &remote).is_err());
    assert_eq!(
        local::get_prescription(&mut conn, "draft")
            .unwrap()
            .unwrap()["diagnosis"],
        "diagnosis-draft"
    );
    let mut acknowledged = local::get_prescription(&mut conn, "draft")
        .unwrap()
        .unwrap();
    acknowledged["revision"] = json!(1);
    identity(&mut conn, "nurse", "nursing", None, "clinic");
    assert!(local::cache_prescription(&mut conn, &remote).is_err());
    assert!(local::get_prescription(&mut conn, "draft")
        .unwrap()
        .is_none());
    assert!(local::acknowledge_draft_replay(&mut conn, &operation, &acknowledged).is_err());
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    local::acknowledge_draft_replay(&mut conn, &operation, &acknowledged).unwrap();
    identity(&mut conn, "nurse", "nursing", None, "clinic");
    local::cache_prescription(&mut conn, &remote).unwrap();
    assert_eq!(
        local::get_prescription(&mut conn, "draft")
            .unwrap()
            .unwrap()["diagnosis"],
        "remote"
    );
}

#[test]
fn create_replay_cannot_reassign_local_work_after_identity_or_role_change() {
    let mut conn = database();
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    creation_inputs(&mut conn);
    let created = local::create_local_prescription(
        &mut conn,
        "patient",
        "template",
        "clinic",
        Some("a"),
        "private",
        "",
        "",
        "doctor-a",
    )
    .unwrap();
    let row = local::outbox_rows(&mut conn)
        .unwrap()
        .into_iter()
        .find(|row| row["id"] == created.outbox_id)
        .unwrap();
    let payload: Value = serde_json::from_str(row["payloadJson"].as_str().unwrap()).unwrap();
    assert!(local::authorize_create_replay(&mut conn, &payload).is_ok());
    local::set_meta(
        &mut conn,
        "session_user",
        &json!({"id": "different-user"}).to_string(),
    )
    .unwrap();
    assert!(local::authorize_create_replay(&mut conn, &payload).is_err());
    identity(&mut conn, "doctor-a", "doctor", Some("b"), "clinic");
    assert!(local::authorize_create_replay(&mut conn, &payload).is_err());
    identity(&mut conn, "doctor-a", "nursing", None, "clinic");
    assert!(local::authorize_create_replay(&mut conn, &payload).is_err());
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "other-clinic");
    assert!(local::authorize_create_replay(&mut conn, &payload).is_err());
    identity(&mut conn, "doctor-b", "doctor", Some("a"), "clinic");
    assert!(local::authorize_create_replay(&mut conn, &payload).is_err());
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    assert_eq!(
        local::get_prescription(&mut conn, &created.id)
            .unwrap()
            .unwrap()["diagnosis"],
        "private"
    );
    assert_eq!(
        local::outbox_rows(&mut conn).unwrap()[0]["status"],
        "pending"
    );
}

#[tokio::test]
async fn online_first_prescriptions_server_refusal_cannot_be_mistaken_for_network_failure() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let body = r#"{"message":"No se pudo contactar con el servidor: denied"}"#;
        for (length, message) in [(body.len(), body), (100, "{")] {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 2048];
            let _ = stream.read(&mut request).unwrap();
            write!(stream, "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{message}").unwrap();
        }
    });
    let request = reqwest::Client::new().get(format!("http://{address}/"));
    let error = crate::http::send_typed(request).await.unwrap_err();
    let truncated =
        crate::http::send_typed(reqwest::Client::new().get(format!("http://{address}/")))
            .await
            .unwrap_err();
    server.join().unwrap();
    assert!(matches!(error, crate::http::RequestError::Response(_)));
    let mut conn = database();
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    creation_inputs(&mut conn);
    let created = local::create_local_prescription(
        &mut conn,
        "patient",
        "template",
        "clinic",
        Some("a"),
        "private",
        "",
        "",
        "doctor-a",
    )
    .unwrap();
    assert!(!crate::finish_prescription_replay(
        &mut conn,
        &created.outbox_id,
        0,
        Err(error.clone())
    ));
    let row = local::outbox_rows(&mut conn)
        .unwrap()
        .into_iter()
        .find(|row| row["id"] == created.outbox_id)
        .unwrap();
    assert_eq!(row["status"], "failed");
    assert!(row["lastError"].as_str().unwrap().contains("denied"));
    local::issued_snapshot_tests::trusted_origin(&mut conn);
    let issued = local::issued_snapshot_tests::server_issued("issued", "a", "signed");
    local::observe_server_draft(&mut conn, &issued).unwrap();
    assert!(local::offline_pdf_action_input(&mut conn, "issued").is_ok());
    assert!(crate::open_cache_for_network_error(&error).await.is_err());
    assert!(
        matches!(&truncated, crate::http::RequestError::Response(message) if message.contains("403"))
    );
    assert!(crate::open_cache_for_network_error(&truncated)
        .await
        .is_err());
}

#[test]
fn pdf_fidelity_online_first_prescriptions_cached_issued_pdf_preserves_authorized_inputs() {
    let mut conn = database();
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    assert!(local::offline_pdf_action_input(&mut conn, "issued").is_err());
    let mut issued = local::issued_snapshot_tests::server_issued("issued", "a", "signed");
    let verification = std::mem::take(&mut issued["verification"]);
    let row = local::observe_server_draft(&mut conn, &issued).unwrap();
    local::issued_snapshot_tests::trusted_origin(&mut conn);
    assert!(local::offline_pdf_action_input(&mut conn, "issued")
        .unwrap_err()
        .contains("código"));
    assert!(local::issued_snapshot_preview(&mut conn, &row)
        .unwrap_err()
        .contains("código"));
    issued["verification"] = verification;
    let row = local::observe_server_draft(&mut conn, &issued).unwrap();
    local::set_meta(
        &mut conn,
        "pdf_public_base",
        &json!({"server":"https://wrong-api.invalid","base":"https://example.test"}).to_string(),
    )
    .unwrap();
    assert!(local::offline_pdf_action_input(&mut conn, "issued")
        .unwrap_err()
        .contains("configuración"));
    assert!(local::issued_snapshot_preview(&mut conn, &row)
        .unwrap_err()
        .contains("configuración"));
    local::issued_snapshot_tests::trusted_origin(&mut conn);
    let (input, _) = local::offline_pdf_action_input(&mut conn, "issued").unwrap();
    let bytes = crate::pdf::render(&input).unwrap();
    let pdf = printpdf::PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
    let text = pdf
        .pages
        .iter()
        .flat_map(|page| page.extract_text(&pdf.resources))
        .collect::<Vec<_>>()
        .join(" ");
    for expected in [
        "Frozen clinical content",
        "Fixture medicine",
        "Receta No. 000100",
        "AAAA-BBBB-CCCC-DDDD",
    ] {
        assert!(text.contains(expected), "missing {expected}");
    }
    if let Some(directory) = std::env::var_os("PDF_FIDELITY_OUTPUT_DIR") {
        std::fs::write(std::path::Path::new(&directory).join("cached-issued.pdf"), bytes).unwrap();
    }
    identity(&mut conn, "doctor-b", "doctor", Some("b"), "clinic");
    assert!(local::offline_pdf_action_input(&mut conn, "issued").is_err());
    assert!(local::issued_snapshot_preview(&mut conn, &row).is_err());
    local::set_meta(&mut conn, "session_profile", "null").unwrap();
    assert!(local::offline_pdf_action_input(&mut conn, "issued").is_err());
}

#[test]
fn pdf_fidelity_online_first_prescriptions_missing_or_corrupt_pinned_image_fails_without_document() {
    use sha2::{Digest, Sha256};
    let mut conn = database();
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    local::issued_snapshot_tests::trusted_origin(&mut conn);
    let mut issued = local::issued_snapshot_tests::server_issued("issued", "a", "signed");
    let mut snapshot: crate::api::IssuedSnapshot =
        serde_json::from_value(issued["issuedSnapshot"].clone()).unwrap();
    let mut template: crate::forms::TemplateDocument =
        serde_json::from_str(&snapshot.doc_json).unwrap();
    template.letterhead.logo_asset_id = Some("fixture-image".into());
    snapshot.doc_json = serde_json::to_string(&template).unwrap();
    snapshot.doc_sha256 = format!("{:x}", Sha256::digest(snapshot.doc_json.as_bytes()));
    let bytes = b"not an image";
    let digest = format!("{:x}", Sha256::digest(bytes));
    snapshot.assets = vec![crate::api::IssuedSnapshotAsset {
        id: "fixture-image".into(),
        sha256: digest.clone(),
    }];
    issued["issuedSnapshot"] = json!(snapshot);
    let row = local::observe_server_draft(&mut conn, &issued).unwrap();
    assert_eq!(
        local::cached_pinned_asset_ids(&mut conn).unwrap(),
        ["fixture-image"]
    );
    let missing = local::offline_pdf_action_input(&mut conn, "issued").unwrap_err();
    assert!(missing.contains("imagen"));
    assert!(local::issued_snapshot_preview(&mut conn, &row)
        .unwrap_err()
        .contains("imagen"));
    let path = std::env::temp_dir().join(format!("pdf-fidelity-{}", uuid::Uuid::now_v7()));
    std::fs::write(&path, bytes).unwrap();
    diesel::sql_query("INSERT INTO asset_cache (asset_id, sha256, bytes, local_path, fetched_at) VALUES (?, ?, ?, ?, ?)")
        .bind::<diesel::sql_types::Text, _>("fixture-image")
        .bind::<diesel::sql_types::Text, _>(&digest)
        .bind::<diesel::sql_types::Integer, _>(bytes.len() as i32)
        .bind::<diesel::sql_types::Text, _>(path.to_string_lossy().as_ref())
        .bind::<diesel::sql_types::Text, _>("2026")
        .execute(&mut conn).unwrap();
    let corrupt = local::offline_pdf_action_input(&mut conn, "issued")
        .and_then(|(input, _)| crate::pdf::render(&input))
        .unwrap_err();
    assert!(corrupt.contains("imagen"));
    assert!(local::issued_snapshot_preview(&mut conn, &row)
        .unwrap_err()
        .contains("imagen"));
    std::fs::write(&path, b"changed").unwrap();
    let mismatch = local::offline_pdf_action_input(&mut conn, "issued").unwrap_err();
    assert!(mismatch.contains("no coincide"));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn online_first_prescriptions_draft_preview_obeys_identity_changes() {
    let mut conn = database();
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    creation_inputs(&mut conn);
    cache(&mut conn, "draft", Some("a"), "draft");
    let profile = crate::api::Me {
        profile: crate::api::ProfileSummary {
            id: "doctor-a".into(),
            display_name: "Doctor A".into(),
            status: "active".into(),
        },
        clinic: None,
        role: Some("doctor".into()),
        doctor: None,
    };
    let preview = crate::build_local_preview(&mut conn, "draft", &profile)
        .unwrap()
        .unwrap();
    assert_eq!(preview.id, "draft");
    assert!(preview.rx_number.is_none() && preview.verification_code.is_none());
    assert!(preview.issued_at.is_empty());
    assert!(preview
        .variables
        .iter()
        .any(|variable| variable.key == "patient.name" && variable.value == "Synthetic patient"));
    assert!(preview
        .variables
        .iter()
        .any(|variable| variable.value.contains("diagnosis-draft")));
    identity(&mut conn, "doctor-b", "doctor", Some("b"), "clinic");
    assert!(crate::build_local_preview(&mut conn, "draft", &profile)
        .unwrap()
        .is_none());
    identity(&mut conn, "doctor-a", "nursing", None, "clinic");
    assert!(crate::build_local_preview(&mut conn, "draft", &profile)
        .unwrap()
        .is_none());
    local::set_meta(&mut conn, "session_profile", "null").unwrap();
    assert!(crate::build_local_preview(&mut conn, "draft", &profile)
        .unwrap()
        .is_none());
}
