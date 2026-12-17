use axum::body::to_bytes;
use axum::http::{header, Method, StatusCode};
use axum::response::Response;
use axum::Router;
use chrono::{DateTime, TimeDelta, Utc};
use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, Pool};
use diesel::sql_types::Text;
use serde_json::{json, Value};

use crate::db::{self, DbPool};
use crate::prescription_authorization_tests::{
    dispatch, fixture, fixture_with_pool, http_router, prepare_other_draft,
};
use crate::schema::audit_log;

const PATIENT: &str = "portal-a";
const OTHER_PATIENT: &str = "portal-b";
const EMAIL: &str = "portal-a@example.invalid";
const LINKS: &str = "/api/portal/links";
const RX: &str = "/api/portal/prescriptions";

pub(super) fn seed_portal_accounts(pool: &DbPool) {
    let mut conn = pool.get().unwrap();
    conn.batch_execute("\
        UPDATE patients SET full_name='Synthetic Same Name', national_id='0000000123', birth_date='2000-01-02' WHERE id IN ('p','px');\
        UPDATE users SET email='staff@example.invalid' WHERE id='b';\
        UPDATE profiles SET account_kind='solo_doctor' WHERE id='b';\
        INSERT INTO users(id,email,password_hash,display_name,created_at,updated_at) VALUES\
            ('portal-a','portal-a@example.invalid','x','Synthetic Same Name','2026','2026'),\
            ('portal-b','portal-b@example.invalid','x','Synthetic Same Name','2026','2026'),\
            ('portal-disabled','portal-disabled@example.invalid','x','Synthetic Disabled','2026','2026');\
        INSERT INTO profiles(id,auth_user_id,display_name,status,account_kind,national_id,birth_date,created_at,updated_at)\
            SELECT 'profile-' || id,id,display_name,CASE WHEN id='portal-disabled' THEN 'disabled' ELSE 'active' END,\
              'patient','0000000123','2000-01-02','2026','2026' FROM users WHERE id LIKE 'portal-%';\
    ").unwrap();
    for id in [PATIENT, OTHER_PATIENT, "portal-disabled"] {
        diesel::sql_query("INSERT INTO sessions(id,token_hash,user_id,expires_at,created_at,mfa_pending,mfa_verified) VALUES (?,?,?,'2099-01-01T00:00:00Z','2026',0,0)")
            .bind::<Text, _>(id)
            .bind::<Text, _>(crate::auth_server::hash_token(id))
            .bind::<Text, _>(id)
            .execute(&mut *conn)
            .unwrap();
    }
}

async fn send(
    app: &Router,
    who: Option<&str>,
    method: Method,
    path: &str,
    data: Option<Value>,
    status: StatusCode,
) -> Response {
    let response = dispatch(app, who, method.clone(), path, data).await;
    assert_eq!(response.status(), status, "{method} {path} for {who:?}");
    if path.starts_with("/api/portal/") || path.contains("/portal-links") {
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "no-store",
            "{path}"
        );
    }
    response
}

async fn read_json(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 2_000_000).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn get(app: &Router, who: &str, path: &str) -> Value {
    read_json(send(app, Some(who), Method::GET, path, None, StatusCode::OK).await).await
}

async fn post(app: &Router, who: &str, path: &str, data: Value) -> Value {
    read_json(send(app, Some(who), Method::POST, path, Some(data), StatusCode::OK).await).await
}

async fn deny_action(app: &Router, who: &str, path: &str) {
    send(
        app,
        Some(who),
        Method::POST,
        path,
        Some(json!({})),
        StatusCode::NOT_FOUND,
    )
    .await;
}

async fn deny_rx(app: &Router, who: &str, id: &str) {
    for suffix in ["", "/pdf"] {
        send(
            app,
            Some(who),
            Method::GET,
            &format!("{RX}/{id}{suffix}"),
            None,
            StatusCode::NOT_FOUND,
        )
        .await;
    }
}

fn staff_links(record: &str) -> String {
    format!("/api/patients/{record}/portal-links")
}

async fn invite(app: &Router, staff: &str, record: &str, email: &str) {
    assert_eq!(
        post(
            app,
            staff,
            &staff_links(record),
            json!({"email":email,"identityVerified":true}),
        )
        .await,
        json!({"ok":true})
    );
}

fn link_id(row: &Value) -> &str {
    row["id"].as_str().unwrap()
}

pub(super) async fn link_record(app: &Router, staff: &str, record: &str) -> String {
    invite(app, staff, record, EMAIL).await;
    let links = get(app, PATIENT, LINKS).await;
    let pending: Vec<_> = links
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["status"] == "pending")
        .collect();
    assert_eq!(pending.len(), 1);
    let id = link_id(pending[0]).to_owned();
    assert_eq!(
        post(app, PATIENT, &format!("{LINKS}/{id}/accept"), json!({})).await,
        json!({"ok":true})
    );
    id
}

fn actions(pool: &DbPool, action: &str) -> Vec<(String, String, Option<String>)> {
    audit_log::table
        .filter(audit_log::action.eq(action))
        .select((audit_log::entity, audit_log::entity_id, audit_log::metadata_json))
        .load(&mut *pool.get().unwrap())
        .unwrap()
}

#[tokio::test]
async fn identity_attestation_non_enumeration_and_pending_lifecycle() {
    let pool = fixture().await;
    seed_portal_accounts(&pool);
    let app = http_router(&pool);
    let staff = staff_links("p");
    let attempt = "request_patient_portal_link";
    for payload in [json!({"email":EMAIL}), json!({"email":EMAIL,"identityVerified":false})] {
        send(&app, Some("a"), Method::POST, &staff, Some(payload), StatusCode::BAD_REQUEST).await;
    }
    assert_eq!(get(&app, PATIENT, LINKS).await, json!([]));
    assert_eq!(get(&app, OTHER_PATIENT, LINKS).await, json!([]));
    assert!(actions(&pool, attempt).is_empty());
    deny_rx(&app, PATIENT, "signed-a").await;

    for (actor, path, status) in [
        ("x", staff.as_str(), StatusCode::NOT_FOUND),
        ("a", "/api/patients/missing-record/portal-links", StatusCode::NOT_FOUND),
        ("admin", staff.as_str(), StatusCode::FORBIDDEN),
        (PATIENT, staff.as_str(), StatusCode::FORBIDDEN),
    ] {
        send(&app, Some(actor), Method::POST, path, Some(json!({"email":EMAIL,"identityVerified":true})), status).await;
    }

    let mut first_attempt = None;
    for (index, address) in [
        "portal-a+not-exact@example.invalid",
        "portal-disabled@example.invalid",
        "staff@example.invalid",
        "  PORTAL-A@EXAMPLE.INVALID  ",
    ].into_iter().enumerate() {
        invite(&app, "n", "p", address).await;
        assert_eq!(get(&app, "s", &staff).await, json!([]));
        let events = actions(&pool, attempt);
        assert_eq!(events.len(), index + 1);
        let first = &*first_attempt.get_or_insert_with(|| events[0].clone());
        assert_eq!((&first.0[..], &first.1[..]), ("patient", "p"));
        assert!(
            events.iter().all(|event| event == first),
            "request outcome leaked via audit: {events:?}"
        );
        let count = if index == 3 { 1 } else { 0 };
        assert_eq!(actions(&pool, "create_patient_portal_link").len(), count);
        let rows = get(&app, PATIENT, LINKS).await;
        assert_eq!(rows.as_array().unwrap().len(), count);
    }
    for who in ["portal-disabled", "b"] {
        send(&app, Some(who), Method::GET, LINKS, None, StatusCode::FORBIDDEN).await;
    }
    assert_eq!(get(&app, OTHER_PATIENT, LINKS).await, json!([]));
    let rows = get(&app, PATIENT, LINKS).await;
    let pending = &rows[0];
    let id = link_id(pending);
    assert_eq!(*pending, json!({"id":id,"createdAt":pending["createdAt"],"expiresAt":pending["expiresAt"],"clinicName":"Clinic","status":"pending"}));
    let at = |key: &str| DateTime::parse_from_rfc3339(pending[key].as_str().unwrap()).unwrap();
    assert_eq!(at("expiresAt") - at("createdAt"), TimeDelta::days(7));
    assert_eq!(get(&app, PATIENT, RX).await, json!([]));
    deny_rx(&app, PATIENT, "signed-a").await;

    let set_times = |created: DateTime<Utc>| {
        diesel::sql_query("UPDATE patient_portal_links SET created_at=?, expires_at=? WHERE id=?")
            .bind::<Text, _>(created.to_rfc3339())
            .bind::<Text, _>((created + TimeDelta::days(7)).to_rfc3339())
            .bind::<Text, _>(id)
            .execute(&mut *pool.get().unwrap())
            .unwrap();
    };
    set_times(Utc::now() - TimeDelta::days(1));
    let aged = get(&app, PATIENT, LINKS).await;
    invite(&app, "s", "p", EMAIL).await;
    assert_eq!(get(&app, PATIENT, LINKS).await, aged);
    assert_eq!(actions(&pool, "create_patient_portal_link").len(), 1);
    for action in ["accept", "reject", "revoke"] {
        deny_action(&app, OTHER_PATIENT, &format!("{LINKS}/{id}/{action}")).await;
        deny_action(&app, PATIENT, &format!("{LINKS}/forged-link/{action}")).await;
    }
    set_times(Utc::now() - TimeDelta::days(8));
    assert_eq!(get(&app, PATIENT, LINKS).await, json!([]));
    for action in ["accept", "reject", "revoke"] {
        deny_action(&app, PATIENT, &format!("{LINKS}/{id}/{action}")).await;
    }
    deny_rx(&app, PATIENT, "signed-a").await;

    invite(&app, "a", "p", EMAIL).await;
    let fresh = get(&app, PATIENT, LINKS).await;
    let fresh_id = link_id(&fresh[0]);
    assert_ne!(fresh_id, id);
    pool.get().unwrap()
        .batch_execute("UPDATE profiles SET status='disabled' WHERE id='profile-portal-a'")
        .unwrap();
    let accept = format!("{LINKS}/{fresh_id}/accept");
    send(
        &app, Some(PATIENT), Method::POST, &accept, Some(json!({})), StatusCode::FORBIDDEN,
    ).await;
    pool.get().unwrap()
        .batch_execute("UPDATE profiles SET status='active' WHERE id='profile-portal-a'")
        .unwrap();
    deny_action(&app, PATIENT, &accept).await;
    let revoked = get(&app, PATIENT, LINKS).await;
    assert_eq!(revoked[0]["id"], fresh_id);
    assert_eq!(revoked[0]["status"], "revoked");

    invite(&app, "a", "p", EMAIL).await;
    let links = get(&app, PATIENT, LINKS).await;
    let pending = links.as_array().unwrap().iter().find(|row| row["status"] == "pending").unwrap();
    let rejected = link_id(pending);
    assert_eq!(
        post(&app, PATIENT, &format!("{LINKS}/{rejected}/reject"), json!({})).await,
        json!({"ok":true})
    );
    assert_eq!(get(&app, PATIENT, LINKS).await, revoked);
    deny_action(&app, PATIENT, &format!("{LINKS}/{rejected}/accept")).await;

    invite(&app, "a", "p", EMAIL).await;
    let links = get(&app, PATIENT, LINKS).await;
    let pending = links.as_array().unwrap().iter().find(|row| row["status"] == "pending").unwrap();
    let removed = link_id(pending);
    pool.get().unwrap()
        .batch_execute("UPDATE patients SET deleted_at='2026-01-01T00:00:00Z' WHERE id='p'")
        .unwrap();
    deny_action(&app, PATIENT, &format!("{LINKS}/{removed}/accept")).await;
    assert_eq!(get(&app, PATIENT, RX).await, json!([]));
    deny_rx(&app, PATIENT, "signed-a").await;
    assert_eq!(actions(&pool, "reject_patient_portal_link").len(), 1);
    for action in ["create_patient_portal_link", "reject_patient_portal_link"] {
        let path = format!("/api/audit?action={action}");
        assert_eq!(get(&app, "admin", &path).await, json!({"audit":[]}));
    }
    assert!(actions(&pool, "accept_patient_portal_link").is_empty());
}

struct TestDb(std::path::PathBuf);

impl Drop for TestDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn simultaneous_acceptance_is_idempotent_and_bound_to_the_account() {
    let file = TestDb(std::env::temp_dir().join(format!("persona-portal-{}.sqlite", uuid::Uuid::now_v7())));
    let pool = fixture_with_pool(Pool::builder()
        .max_size(4)
        .connection_customizer(Box::new(db::ConnectionPragmas))
        .build(ConnectionManager::<SqliteConnection>::new(file.0.to_str().unwrap()))
        .unwrap()).await;
    seed_portal_accounts(&pool);
    let app = http_router(&pool);
    invite(&app, "a", "p", EMAIL).await;
    let pending = get(&app, PATIENT, LINKS).await;
    let id = link_id(&pending[0]);
    let path = format!("{LINKS}/{id}/accept");
    let (first, second, ()) = tokio::join!(
        post(&app, PATIENT, &path, json!({})),
        post(&app, PATIENT, &path, json!({})),
        deny_action(&app, OTHER_PATIENT, &path),
    );
    assert_eq!(first, json!({"ok":true}));
    assert_eq!(second, first);
    deny_action(&app, OTHER_PATIENT, &path).await;
    deny_action(&app, PATIENT, &format!("{LINKS}/{id}/reject")).await;
    let mut accepted = pending;
    accepted[0]["status"] = json!("accepted");
    assert_eq!(get(&app, PATIENT, LINKS).await, accepted);
    assert_eq!(get(&app, "n", &staff_links("p")).await, accepted);
    assert_eq!(get(&app, OTHER_PATIENT, LINKS).await, json!([]));
    deny_rx(&app, OTHER_PATIENT, "signed-a").await;
    assert_eq!(actions(&pool, "accept_patient_portal_link").len(), 1);
}

#[tokio::test]
async fn prescription_page_size_is_bounded() {
    let pool = fixture().await;
    seed_portal_accounts(&pool);
    pool.get().unwrap().batch_execute("\
        WITH RECURSIVE sequence(n) AS (VALUES (1) UNION ALL SELECT n+1 FROM sequence WHERE n<101)\
        INSERT INTO prescriptions(id,patient_id,clinic_id,doctor_id,status,rx_number,client_id,signed_at,created_at,updated_at)\
        SELECT 'page-'||n,'p','c','da','signed',100+n,'portal-page-'||n,'2000-01-01T00:00:00Z','2000','2000' FROM sequence;\
    ").unwrap();
    let app = http_router(&pool);
    link_record(&app, "a", "p").await;
    let default_page = get(&app, PATIENT, RX).await;
    let large_page = get(&app, PATIENT, &format!("{RX}?limit=101")).await;
    let rows = large_page.as_array().unwrap();
    assert_eq!(rows.len(), 100);
    assert_eq!(default_page.as_array().unwrap().as_slice(), &rows[..25]);
    assert_eq!(get(&app, PATIENT, &format!("{RX}?limit=1&offset=99")).await, json!([rows[99]]));
    assert_eq!(get(&app, PATIENT, &format!("{RX}?limit=1&offset=100")).await.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn issued_prescriptions_are_filtered_before_pagination_and_reauthorized_on_each_read() {
    let pool = fixture().await;
    seed_portal_accounts(&pool);
    prepare_other_draft(&pool);
    pool.get().unwrap().batch_execute("\
        DELETE FROM prescriptions WHERE id='void-b';\
        UPDATE prescriptions SET diagnosis='Synthetic diagnosis', instructions='Synthetic instructions' WHERE id='draft-b';\
        UPDATE prescription_items SET med_name='Synthetic medicine', dose='1 mg', route='oral', frequency='daily', duration='2 days', quantity='2 tablets', notes='Synthetic medication notes' WHERE id='item-b';\
        INSERT INTO patients(id,clinic_id,full_name,created_at,updated_at) VALUES ('unlinked','c','Synthetic unrelated','2026','2026');\
        INSERT INTO prescriptions(id,patient_id,clinic_id,doctor_id,status,rx_number,diagnosis,client_id,signed_at,created_at,updated_at)\
        VALUES ('newer-unlinked','unlinked','c','da','signed',900,'Unrelated diagnosis','portal-newer','2090-01-01T00:00:00Z','2090','2090');\
    ").unwrap();
    let app = http_router(&pool);
    let sign = json!({"expectedRevision":0,"acknowledgeWarnings":true});
    post(&app, "a", "/api/prescriptions/draft-a/sign", sign.clone()).await;
    let replacement = post(&app, "a", "/api/prescriptions/draft-a/supersede", json!({"clientId":"portal-replacement","expectedRevision":0,"acknowledgeWarnings":true})).await;
    post(&app, "b", "/api/prescriptions/draft-b/sign", sign.clone()).await;
    post(&app, "b", "/api/prescriptions/draft-b/void", json!({"voidReason":"Synthetic void reason"})).await;
    post(&app, "x", "/api/prescriptions/foreign/sign", sign).await;
    let replacement_id = replacement["id"].as_str().unwrap();

    for who in [Some("a"), None] {
        let status = if who.is_some() { StatusCode::FORBIDDEN } else { StatusCode::UNAUTHORIZED };
        send(&app, who, Method::GET, RX, None, status).await;
    }
    let first_link = link_record(&app, "s", "p").await;
    let same_clinic = get(&app, PATIENT, RX).await;
    assert_eq!(same_clinic.as_array().unwrap().len(), 4);
    for id in ["foreign", "newer-unlinked", "unassigned", "forged-prescription"] {
        deny_rx(&app, PATIENT, id).await;
    }
    let other_link = link_record(&app, "x", "px").await;
    let list = get(&app, PATIENT, RX).await;
    let rows = list.as_array().unwrap();
    assert_eq!(rows.len(), 5);
    let expected = [
        ("signed-a", "signed", "Clinic"),
        (replacement_id, "signed", "Clinic"),
        ("draft-a", "superseded", "Clinic"),
        ("draft-b", "voided", "Clinic"),
        ("foreign", "signed", "Other"),
    ];
    for (id, status, clinic) in expected {
        let row = rows.iter().find(|row| row["id"] == id).unwrap();
        let detail = get(&app, PATIENT, &format!("{RX}/{id}")).await;
        assert_eq!(*row, json!({"id":id,"clinicName":clinic,"status":status,"rxNumber":row["rxNumber"],"issuedAt":row["issuedAt"]}));
        assert!(row["rxNumber"].as_i64().unwrap() > 0);
        DateTime::parse_from_rfc3339(row["issuedAt"].as_str().unwrap()).unwrap();
        assert_eq!(detail, json!({"id":id,"clinicName":clinic,"status":status,"rxNumber":row["rxNumber"],"issuedAt":row["issuedAt"],"diagnosis":detail["diagnosis"],"instructions":detail["instructions"],"warningSigns":detail["warningSigns"],"medications":detail["medications"]}));
        if id == "draft-b" {
            assert_eq!(detail["diagnosis"], "Synthetic diagnosis");
            assert_eq!(detail["instructions"], "Synthetic instructions");
            assert!(detail["warningSigns"].is_null());
            assert_eq!(detail["medications"], json!([{"name":"Synthetic medicine","dose":"1 mg","route":"oral","frequency":"daily","duration":"2 days","quantity":"2 tablets","quantity_number":null,"notes":"Synthetic medication notes"}]));
        }
        let pdf = send(&app, Some(PATIENT), Method::GET, &format!("{RX}/{id}/pdf"), None, StatusCode::OK).await;
        assert_eq!(pdf.headers()[header::CONTENT_TYPE], "application/pdf");
        let bytes = to_bytes(pdf.into_body(), 2_000_000).await.unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        let pdf = printpdf::PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
        let text = pdf.pages.iter()
            .flat_map(|page| page.extract_text(&pdf.resources))
            .collect::<Vec<_>>()
            .join(" ");
        let diagnosis = detail["diagnosis"].as_str().unwrap();
        let rx_number = row["rxNumber"].as_i64().unwrap();
        assert!(text.contains(diagnosis), "wrong {id} PDF diagnosis: {text}");
        assert!(text.contains(&format!("Receta No. {rx_number:06}")), "wrong {id} PDF number: {text}");
    }
    for (offset, row) in rows.iter().enumerate() {
        assert_eq!(get(&app, PATIENT, &format!("{RX}?limit=1&offset={offset}")).await, json!([row]));
    }
    assert_eq!(get(&app, PATIENT, &format!("{RX}?limit=1&offset=5")).await, json!([]));
    assert_eq!(get(&app, OTHER_PATIENT, RX).await, json!([]));
    deny_rx(&app, OTHER_PATIENT, "foreign").await;

    deny_action(&app, "a", &format!("{}/{other_link}/revoke", staff_links("p"))).await;
    deny_action(&app, "a", &format!("{}/{first_link}/revoke", staff_links("unlinked"))).await;
    assert_eq!(post(&app, "x", &format!("{}/{other_link}/revoke", staff_links("px")), json!({})).await, json!({"ok":true}));
    deny_rx(&app, PATIENT, "foreign").await;
    deny_action(&app, PATIENT, &format!("{LINKS}/{other_link}/accept")).await;
    assert_eq!(get(&app, PATIENT, RX).await, same_clinic);
    assert_eq!(get(&app, "x", &staff_links("px")).await, json!([]));

    assert_eq!(post(&app, PATIENT, &format!("{LINKS}/{first_link}/revoke"), json!({})).await, json!({"ok":true}));
    assert_eq!(get(&app, PATIENT, RX).await, json!([]));
    deny_action(&app, PATIENT, &format!("{LINKS}/{first_link}/accept")).await;
    for id in ["signed-a", "draft-a", "draft-b", replacement_id] {
        deny_rx(&app, PATIENT, id).await;
    }
    assert_eq!(get(&app, "a", &staff_links("p")).await, json!([]));
    let history = get(&app, PATIENT, LINKS).await;
    let history = history.as_array().unwrap();
    assert_eq!(history.len(), 2);
    for id in [&first_link, &other_link] {
        let link = history.iter().find(|row| link_id(row) == id.as_str()).unwrap();
        assert_eq!(link["status"], "revoked");
    }
    for (action, minimum) in [
        ("request_patient_portal_link", 2),
        ("accept_patient_portal_link", 2),
        ("revoke_patient_portal_link", 2),
        ("read_patient_portal_list", 1),
        ("read_patient_portal_prescription", 5),
        ("read_patient_portal_pdf", 5),
        ("deny_patient_portal_access", 1),
    ] {
        let events = actions(&pool, action);
        assert!(events.len() >= minimum, "missing audit events for {action}: {events:?}");
        for (entity, id, metadata) in events {
            if action == "deny_patient_portal_access" {
                assert_eq!((&entity[..], &id[..]), ("patient_portal", "denied"));
            }
            let payload = format!("{entity} {id} {metadata:?}");
            for private in ["Synthetic", "0000000123", "2000-01-02", "@example.invalid", "newer-unlinked", "forged-prescription"] {
                assert!(!payload.contains(private), "{action} disclosed {private}: {payload}");
            }
        }
    }
}
