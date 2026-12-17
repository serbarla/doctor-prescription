use crate::desktop_local as local;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const EXPIRES: &str = "2099-01-01T00:00:00Z";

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
    local::save_local_session_in(
        conn,
        "token",
        &json!({"id": user}),
        Some(&profile(user, role, doctor, clinic)),
        EXPIRES,
        "password_only",
    )
    .unwrap();
}

fn profile(user: &str, role: &str, doctor: Option<&str>, clinic: &str) -> Value {
    json!({
        "profile": {"id": user}, "role": role, "clinic": {"id": clinic},
        "doctor": doctor.map(|id| json!({"id": id}))
    })
}

#[test]
fn offline_assurance_requires_a_known_server_state_for_the_cached_token() {
    let mut conn = database();
    let user = json!({"id": "actor"});
    for role in ["doctor", "administrator", "nursing", "secretary"] {
        let practice = profile("actor", role, Some("doctor"), "clinic");
        for assurance in ["password_only", "mfa_verified"] {
            local::save_local_session_in(&mut conn, "token", &user, Some(&practice), EXPIRES, assurance)
                .unwrap();
            assert_eq!(
                local::load_local_session_in(&mut conn).unwrap().unwrap().profile,
                Some(practice.clone())
            );
            local::set_meta(&mut conn, "session_token", "other-token").unwrap();
            assert!(local::load_local_session_in(&mut conn).unwrap().is_none());
        }
    }

    for expiry in ["", "invalid", "2000-01-01T00:00:00Z"] {
        local::save_local_session_in(&mut conn, "token", &user, None, EXPIRES, "password_only")
            .unwrap();
        local::set_meta(&mut conn, "session_expires_at", expiry).unwrap();
        assert!(local::load_local_session_in(&mut conn).unwrap().is_none());
    }

    local::set_meta(&mut conn, "session_expires_at", EXPIRES).unwrap();
    local::set_meta(
        &mut conn,
        "session_assurance",
        &format!("unknown:{:x}", Sha256::digest(b"token")),
    )
    .unwrap();
    assert!(local::load_local_session_in(&mut conn).unwrap().is_none());
    assert!(local::save_local_session_in(&mut conn, "token", &user, None, EXPIRES, "unknown").is_err());
}

#[test]
fn legacy_token_can_be_revalidated_online_but_cannot_authorize_offline_work() {
    let mut conn = database();
    let user = json!({"id": "actor"});
    let practice = profile("actor", "doctor", Some("doctor"), "clinic");
    identity(&mut conn, "actor", "doctor", Some("doctor"), "clinic");
    creation_inputs(&mut conn);
    let created = local::create_local_prescription(
        &mut conn, "patient", "template", "clinic", Some("doctor"), "pending", "", "", "actor",
    )
    .unwrap();
    let pending = local::pending_outbox_rows(&mut conn).unwrap();

    diesel::sql_query("DELETE FROM sync_meta WHERE key = 'session_assurance'")
        .execute(&mut conn)
        .unwrap();
    local::set_meta(&mut conn, "session_mfa_verified", &format!("{:x}", Sha256::digest(b"token")))
        .unwrap();
    assert_eq!(
        local::read_local_session_token_in(&mut conn).unwrap().as_deref(),
        Some("token")
    );
    assert!(local::load_local_session_in(&mut conn).unwrap().is_none());
    assert!(local::get_prescription(&mut conn, &created.id).unwrap().is_none());
    assert!(local::pending_outbox_rows(&mut conn).unwrap().is_empty());
    assert!(local::update_local_prescription(
        &mut conn, &created.id, "denied", "", "", None, "", "", "actor"
    ).is_err());

    local::refresh_local_session_in(&mut conn, "token", &user, Some(&practice)).unwrap();
    assert!(local::load_local_session_in(&mut conn).unwrap().is_none());

    local::clear_local_session_in(&mut conn).unwrap();
    assert!(local::read_local_session_token_in(&mut conn).unwrap().is_none());
    assert!(local::get_meta(&mut conn, "session_mfa_verified").unwrap().is_none());
    assert!(local::pending_outbox_rows(&mut conn).unwrap().is_empty());

    local::save_local_session_in(&mut conn, "rotated", &user, Some(&practice), EXPIRES, "mfa_verified")
        .unwrap();
    let switched = profile("actor", "administrator", None, "other");
    assert!(local::refresh_local_session_in(&mut conn, "token", &user, Some(&switched)).is_err());
    assert!(local::refresh_local_session_in(
        &mut conn, "rotated", &json!({"id": "other"}), Some(&switched)
    ).is_err());
    assert_eq!(local::pending_outbox_rows(&mut conn).unwrap(), pending);
    local::refresh_local_session_in(&mut conn, "rotated", &user, Some(&switched)).unwrap();
    assert_eq!(local::load_local_session_in(&mut conn).unwrap().unwrap().profile, Some(switched));
    assert!(local::pending_outbox_rows(&mut conn).unwrap().is_empty());
    local::refresh_local_session_in(&mut conn, "rotated", &user, Some(&practice)).unwrap();
    assert_eq!(
        local::get_prescription(&mut conn, &created.id).unwrap().unwrap()["diagnosis"],
        "pending"
    );
    assert_eq!(local::pending_outbox_rows(&mut conn).unwrap(), pending);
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
    assert!(local::outbox_rows(&mut conn).unwrap().is_empty());
    assert!(local::pending_outbox_rows(&mut conn).unwrap().is_empty());
    assert!(local::mark_outbox_synced(&mut conn, &created.outbox_id).is_err());
    identity(&mut conn, "a", "doctor", Some("doctor-a"), "clinic");
    assert_eq!(local::outbox_rows(&mut conn).unwrap(), before);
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
fn populated_legacy_cache_recovers_origins_without_using_the_current_selection() {
    use diesel::connection::SimpleConnection;
    let mut conn = SqliteConnection::establish(":memory:").unwrap();
    local::initialize_legacy_test_db(&mut conn);
    identity(&mut conn, "actor", "doctor", Some("doctor"), "other");
    conn.batch_execute(
        r#"
        PRAGMA user_version=3;
        INSERT INTO patients(id,clinic_id,full_name,created_at,updated_at) VALUES
            ('patient','clinic','Local edit','2000-01-01T00:00:00Z','2026'),
            ('ambiguous','clinic','Retained','2000-01-01T00:00:00Z','2026');
        INSERT INTO templates(id,owner_type,owner_id,name,created_at,updated_at) VALUES
            ('master','clinic','clinic','Master','2026','2026'),
            ('mine','doctor','doctor','Private','2026','2026'),
            ('unknown','doctor','doctor','Unknown','2026','2026');
        INSERT INTO template_drafts(template_id,actor_id,clinic_id,owner_type,owner_id,doc_json,theme,created_at,updated_at)
            VALUES ('mine','actor','clinic','doctor','doctor','{}','{}','2026','2026');
        INSERT INTO template_versions(id,template_id,version_no,doc_json,variables_spec,created_at,updated_at)
            VALUES ('version','mine',1,'{}','[]','2026','2026');
        INSERT INTO template_version_assets VALUES ('version','asset');
        INSERT INTO assets(id,clinic_id,created_at,updated_at) VALUES ('asset','clinic','2026','2026');
        INSERT INTO asset_cache VALUES ('asset','digest',10,'unused','2026');
        INSERT INTO prescriptions(id,patient_id,doctor_id,clinic_id,client_id,diagnosis,created_at,updated_at)
            VALUES ('rx','patient','doctor','clinic','rx','Offline','2026','2026');
        INSERT INTO sync_meta VALUES
            ('prescription_scope:rx','["actor","actor","clinic","doctor","doctor"]','2026'),
            ('sync_cursor','900','2026');
        INSERT INTO outbox (id,operation,entity_type,entity_id,payload_json,status,created_at,updated_at) VALUES
            ('a','update_patient','patient','patient','{"createdBy":"actor","clinicId":"clinic","patientId":"patient","fullName":"Local edit"}','pending','2026','2026'),
            ('b','create_template','template','mine','{"createdBy":"actor","clientId":"mine","ownerType":"doctor","ownerId":"doctor"}','pending','2026','2026'),
            ('c','publish_template_version','template_version','version','{"createdBy":"actor","templateId":"mine","versionId":"version"}','failed','2026','2026'),
            ('d','upsert_prescription_item','prescription_item','item','{"createdBy":"actor","prescriptionId":"rx","itemId":"item"}','pending','2026','2026'),
            ('no-clinic','create_template','template','unknown','{"createdBy":"actor","clientId":"unknown","ownerType":"doctor","ownerId":"doctor"}','pending','2026','2026'),
            ('no-actor','update_patient','patient','ambiguous','{"clinicId":"clinic","patientId":"ambiguous"}','pending','2026','2026'),
            ('conflicting','update_patient','patient','ambiguous','{"createdBy":"actor","clinicId":"other","patientId":"ambiguous"}','pending','2026','2026'),
            ('unreadable','update_patient','patient','ambiguous','{','pending','2026','2026');
        "#,
    )
    .unwrap();
    local::initialize_test_db(&mut conn);
    assert!(local::list_templates(&mut conn).unwrap().is_empty());
    assert!(local::list_patients(&mut conn).unwrap().is_empty());
    assert!(local::cached_asset_ids(&mut conn).unwrap().is_empty());
    assert!(local::cached_pinned_asset_ids(&mut conn).unwrap().is_empty());
    assert!(local::outbox_rows(&mut conn).unwrap().is_empty());
    assert!(local::get_meta(&mut conn, "sync_cursor").unwrap().is_none());
    assert!(!local::evict_asset_cache(&mut conn, "asset").unwrap());
    identity(&mut conn, "actor", "doctor", Some("doctor"), "clinic");
    local::initialize_test_db(&mut conn);
    let rows = local::pending_outbox_rows(&mut conn).unwrap();
    assert_eq!(
        rows.iter().map(|row| row["id"].as_str().unwrap()).collect::<Vec<_>>(),
        ["a", "b", "d"]
    );
    assert!(rows.iter().all(|row| row["clinicId"] == "clinic" && row["actorId"] == "actor"));
    assert_eq!(local::pending_count(&mut conn).unwrap(), 3);
    assert_eq!(local::failed_count(&mut conn).unwrap(), 1);
    assert_eq!(local::list_patients(&mut conn).unwrap()[0]["fullName"], "Local edit");
    assert_eq!(local::cached_asset_ids(&mut conn).unwrap(), ["asset"]);
    assert_eq!(local::cached_pinned_asset_ids(&mut conn).unwrap(), ["asset"]);
    assert!(local::get_local_template(&mut conn, "master").unwrap().is_some());
    assert!(local::load_template_draft(&mut conn, "mine").unwrap().unwrap().unsynced);
    assert!(local::get_template_version(&mut conn, "version").unwrap().is_some());
    assert!(local::get_local_template(&mut conn, "unknown").unwrap().is_none());
    assert_eq!(local::draft_conflict_state(&mut conn, "rx").unwrap().unwrap()["state"], "legacy_review");
    assert!(local::mark_outbox_synced(&mut conn, "no-clinic").is_err());
    assert!(!local::evict_local_cache_row(&mut conn, "patients", "ambiguous").unwrap());
    assert!(local::cache_patient(&mut conn, &json!({
        "id": "ambiguous", "clinic_id": "clinic", "full_name": "Remote",
        "created_at": "2026", "updated_at": "2026"
    })).is_err());
    #[derive(QueryableByName)]
    struct Count {
        #[diesel(sql_type = diesel::sql_types::BigInt)]
        retained: i64,
    }
    let quarantined = diesel::sql_query(
        "SELECT COUNT(*) AS retained FROM outbox WHERE status = 'pending' AND clinic_id IS NULL \
         AND id IN ('no-actor','no-clinic','conflicting','unreadable')",
    )
    .get_result::<Count>(&mut conn)
    .unwrap();
    assert_eq!(quarantined.retained, 4);
}

#[tokio::test]
async fn switching_away_and_back_restores_only_the_original_practices_pending_work() {
    let mut conn = database();
    local::issued_snapshot_tests::seed_render_inputs(&mut conn, "actor", "doctor");
    local::set_meta(&mut conn, "sync_cursor", "17").unwrap();
    let patient_op = local::update_local_patient(
        &mut conn, "patient", &json!({"fullName": "Pending edit"}), "actor",
    ).unwrap();
    let template = local::create_local_template(&mut conn, "Private", "doctor", "doctor", "actor").unwrap();
    let document = crate::forms::default_document_json();
    let version = json!({
        "id":"private-version","template_id":template.id,"version_no":1,
        "doc_json":document,"variables_spec":"[]","status":"draft",
        "created_at":"2000-01-01T00:00:00Z","updated_at":"2026"
    });
    local::cache_template_version(&mut conn, &version).unwrap();
    local::save_template_draft(
        &mut conn, &template.id, "doctor", "doctor", &document, "{}",
        Some("private-version"), None, Some("draft"), "actor",
    ).unwrap();
    let publish_op = local::publish_local_template(
        &mut conn, &template.id, "private-version", "actor",
    ).unwrap();
    local::mark_outbox_failed(&mut conn, &publish_op, "denied").unwrap();
    let rx = local::create_local_prescription(
        &mut conn, "patient", "template", "clinic", Some("doctor"), "Offline", "", "", "actor",
    ).unwrap();
    let pending = local::pending_outbox_rows(&mut conn).unwrap();
    assert_eq!(pending.len(), 3);
    assert!(pending
        .iter()
        .all(|row| row["clinicId"] == "clinic" && row["actorId"] == "actor"));
    assert_eq!(
        crate::navbar::switch_practice("other", false).await.unwrap_err(),
        "Conéctate a internet para cambiar de consultorio."
    );
    assert_eq!(local::pending_outbox_rows(&mut conn).unwrap(), pending);
    for clinic in [Value::Null, json!({"id":"clinic"})] {
        local::set_meta(
            &mut conn,
            "session_profile",
            &json!({
                "profile":{"id":"actor"}, "clinic":clinic, "role":"doctor",
                "doctor":{"id":"doctor"}, "practices":[{"id":"other","name":"Other"}]
            })
            .to_string(),
        )
        .unwrap();
        assert!(local::pending_outbox_rows(&mut conn).unwrap().is_empty());
        assert!(local::list_patients(&mut conn).unwrap().is_empty());
        assert!(local::list_templates(&mut conn).unwrap().is_empty());
        assert!(local::get_prescription(&mut conn, &rx.id).unwrap().is_none());
    }
    identity(&mut conn, "actor", "doctor", Some("doctor"), "other");
    assert!(local::get_meta(&mut conn, "sync_cursor").unwrap().is_none());
    local::set_meta(&mut conn, "sync_cursor", "99").unwrap();
    assert!(local::list_patients(&mut conn).unwrap().is_empty());
    assert!(local::get_clinic(&mut conn, "clinic").unwrap().is_none());
    assert!(local::get_prescription(&mut conn, &rx.id).unwrap().is_none());
    assert!(local::list_templates(&mut conn).unwrap().is_empty());
    assert!(local::load_template_draft(&mut conn, &template.id).unwrap().is_none());
    assert!(local::list_template_versions(&mut conn, &template.id).unwrap().is_empty());
    assert!(local::get_template_version(&mut conn, "private-version").unwrap().is_none());
    assert!(local::cache_template_version(&mut conn, &version).is_err());
    assert!(local::update_local_patient(&mut conn, "patient", &json!({}), "actor").is_err());
    assert!(local::create_local_patient(&mut conn, &json!({"clinicId":"clinic"}), "actor").is_err());
    assert!(local::pending_outbox_rows(&mut conn).unwrap().is_empty());
    assert_eq!(local::failed_count(&mut conn).unwrap(), 0);
    assert!(local::mark_outbox_synced(&mut conn, &patient_op).is_err());
    assert!(local::mark_outbox_failed(&mut conn, &rx.outbox_id, "wrong practice").is_err());
    assert!(local::mark_outbox_retry(&mut conn, &publish_op, 1, "wrong practice").is_err());
    let other = local::create_local_patient(
        &mut conn, &json!({"clinicId":"other","fullName":"Other practice"}), "actor",
    ).unwrap();
    assert_eq!(local::pending_outbox_rows(&mut conn).unwrap()[0]["id"], other.outbox_id);
    identity(&mut conn, "second", "doctor", Some("doctor"), "clinic");
    assert_eq!(local::pending_count(&mut conn).unwrap(), 0);
    assert!(local::get_meta(&mut conn, "sync_cursor").unwrap().is_none());
    assert!(local::cache_patient(&mut conn, &json!({
        "id":"patient", "clinic_id":"clinic", "full_name":"Remote",
        "created_at":"2026","updated_at":"2026"
    })).is_err());
    identity(&mut conn, "actor", "doctor", Some("doctor"), "clinic");
    assert_eq!(local::get_meta(&mut conn, "sync_cursor").unwrap().as_deref(), Some("17"));
    assert_eq!(local::pending_outbox_rows(&mut conn).unwrap(), pending);
    assert_eq!(local::failed_count(&mut conn).unwrap(), 1);
    assert_eq!(local::list_patients(&mut conn).unwrap()[0]["fullName"], "Pending edit");
    assert_eq!(local::get_prescription(&mut conn, &rx.id).unwrap().unwrap()["diagnosis"], "Offline");
    assert!(local::cache_template_version(&mut conn, &version).is_err());
    assert!(!local::evict_local_cache_row(&mut conn, "template_versions", "private-version").unwrap());
    assert_eq!(local::get_template_version(&mut conn, "private-version").unwrap().unwrap()["status"], "published");
    assert_eq!(local::load_template_draft(&mut conn, &template.id).unwrap().unwrap().doc_json, document);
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
        std::fs::write(
            std::path::Path::new(&directory).join("cached-issued.pdf"),
            bytes,
        )
        .unwrap();
    }
    identity(&mut conn, "doctor-b", "doctor", Some("b"), "clinic");
    assert!(local::offline_pdf_action_input(&mut conn, "issued").is_err());
    assert!(local::issued_snapshot_preview(&mut conn, &row).is_err());
    local::set_meta(&mut conn, "session_profile", "null").unwrap();
    assert!(local::offline_pdf_action_input(&mut conn, "issued").is_err());
}

#[test]
fn pdf_fidelity_incomplete_identity_cannot_render_cached_issued_document() {
    let mut conn = database();
    identity(&mut conn, "doctor-a", "doctor", Some("a"), "clinic");
    local::issued_snapshot_tests::trusted_origin(&mut conn);
    let issued = local::issued_snapshot_tests::server_issued("issued", "a", "signed");
    let mut row = local::observe_server_draft(&mut conn, &issued).unwrap();
    let variables = row["issuedSnapshot"]["variables"].as_array_mut().unwrap();
    let doctor = variables
        .iter_mut()
        .find(|pair| pair[0] == "doctor.name")
        .unwrap();
    doctor[1] = json!("");
    diesel::sql_query("UPDATE prescriptions SET issued_snapshot_json = ? WHERE id = 'issued'")
        .bind::<diesel::sql_types::Text, _>(row["issuedSnapshot"].to_string())
        .execute(&mut conn)
        .unwrap();
    assert!(local::offline_pdf_action_input(&mut conn, "issued")
        .unwrap_err()
        .contains("incompleto"));
    assert!(local::issued_snapshot_preview(&mut conn, &row)
        .unwrap_err()
        .contains("incompleto"));
}

#[test]
fn pdf_fidelity_online_first_prescriptions_missing_or_corrupt_pinned_image_fails_without_document()
{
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
    diesel::sql_query("INSERT INTO asset_cache (asset_id, clinic_id, sha256, bytes, local_path, fetched_at) VALUES (?, 'clinic', ?, ?, ?, ?)")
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
        practices: Vec::new(),
        role: Some("doctor".into()),
        doctor: None,
        account_kind: None,
        solo_owner: false,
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
