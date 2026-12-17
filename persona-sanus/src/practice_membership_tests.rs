use diesel::connection::SimpleConnection;
use diesel::sql_types::Text;
use diesel::{Connection, RunQueryDsl, SqliteConnection};
use diesel_migrations::MigrationHarness;
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};

use crate::db;
use crate::prescription_authorization_tests::{
    fixture, prepare_other_draft, request, router_fixture,
};

const SELECT: &str = "/api/practices/select";

async fn two_practices() -> db::DbPool {
    let pool = fixture().await;
    pool.get()
        .unwrap()
        .batch_execute(
            "INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at)
         VALUES ('other','a','doctor','2026','2026');",
        )
        .unwrap();
    pool
}

async fn get(base: &str, who: &str, path: &str) -> Value {
    let (status, body) = request(base, who, Method::GET, path, None).await;
    assert_eq!(status, StatusCode::OK, "{who}: {path}");
    serde_json::from_slice(&body).unwrap()
}

async fn select(base: &str, who: &str, clinic: &str) -> Value {
    let data = json!({"clinicId": clinic});
    let (status, body) = request(base, who, Method::POST, SELECT, Some(data)).await;
    assert_eq!(status, StatusCode::OK);
    let me: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(me["clinic"]["id"], clinic);
    me
}

async fn assert_unselected(base: &str, who: &str) -> Value {
    let me = get(base, who, "/api/me").await;
    assert_eq!(me.get("clinic"), Some(&Value::Null));
    assert_eq!(me.get("role"), Some(&Value::Null));
    for path in [
        "/api/patients",
        "/api/prescriptions/signed-a/pdf",
        "/api/sync/state",
    ] {
        let (status, _) = request(base, who, Method::GET, path, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
    me
}

#[tokio::test]
async fn ambiguous_login_requires_selection_and_each_session_retains_its_own_role() {
    let pool = two_practices().await;
    {
        let mut conn = pool.get().unwrap();
        conn.batch_execute(
            "UPDATE clinic_members SET role='administrator' WHERE clinic_id='other' AND profile_id='a';",
        ).unwrap();
        diesel::sql_query(
            "INSERT INTO sessions(id,token_hash,user_id,expires_at,created_at,mfa_verified)
             SELECT 'second',?,user_id,expires_at,created_at,mfa_verified FROM sessions WHERE id='a'",
        )
        .bind::<Text, _>(crate::auth_server::hash_token("second"))
        .execute(&mut *conn)
        .unwrap();
    }
    let (base, server) = router_fixture(&pool).await;
    let me = assert_unselected(&base, "second").await;
    let practices = me["practices"].as_array().unwrap();
    assert_eq!(practices.len(), 2);
    assert!(practices.contains(&json!({"id":"c", "name":"Clinic"})));
    assert!(practices.contains(&json!({"id":"other", "name":"Other"})));

    let second = select(&base, "second", "other").await;
    assert_eq!(second["role"], "administrator");
    assert_eq!(get(&base, "second", "/api/me").await, second);
    let first = get(&base, "a", "/api/me").await;
    assert_eq!(first["clinic"]["id"], "c");
    assert_eq!(first["role"], "doctor");
    let users = get(&base, "second", "/api/settings/users").await;
    let users = users["users"].as_array().unwrap();
    assert!(users.iter().any(|u| u["profileId"] == "x"));
    assert!(!users.iter().any(|u| u["profileId"] == "b"));
    assert_eq!(select(&base, "second", "c").await["role"], "doctor");
    let (status, _) = request(&base, "second", Method::GET, "/api/settings/users", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    server.abort();
}

#[tokio::test]
async fn same_doctor_can_only_read_selected_patients_templates_prescriptions_pdfs_and_sync() {
    let pool = two_practices().await;
    prepare_other_draft(&pool);
    pool.get()
        .unwrap()
        .batch_execute("UPDATE prescriptions SET doctor_id='da' WHERE id='foreign';")
        .unwrap();
    let (base, server) = router_fixture(&pool).await;
    select(&base, "a", "other").await;
    let (status, _) = request(
        &base,
        "a",
        Method::POST,
        "/api/prescriptions/foreign/sign",
        Some(json!({"expectedRevision":0,"acknowledgeWarnings":true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let issued_cursor = |id: &str| {
        diesel::sql_query(
            "SELECT rowid AS cursor,at FROM audit_log WHERE action='sign_prescription' AND entity_id=?",
        )
        .bind::<Text, _>(id)
        .get_result::<db::SyncEvent>(&mut *pool.get().unwrap())
        .unwrap()
        .cursor
    };
    let c = issued_cursor("signed-a");
    let other = issued_cursor("foreign");
    for (clinic, patient, template, visible, hidden, own_cursor, hidden_cursor) in [
        ("other", "px", "tx", "foreign", "signed-a", other, c),
        ("c", "p", "t", "signed-a", "foreign", c, other),
    ] {
        if clinic == "c" {
            select(&base, "a", clinic).await;
        }
        for (entity, id) in [("patients", patient), ("templates", template)] {
            let data = get(&base, "a", &format!("/api/{entity}")).await;
            let rows = data[entity].as_array().unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["id"], id);
        }
        let path = format!("/api/prescriptions/{visible}");
        let detail = get(&base, "a", &path).await;
        assert_eq!(detail["clinicId"], clinic);
        assert_eq!(detail["patientId"], patient);
        let (status, pdf) = request(&base, "a", Method::GET, &format!("{path}/pdf"), None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(pdf.starts_with(b"%PDF-"));
        for suffix in ["", "/preview", "/pdf"] {
            let path = format!("/api/prescriptions/{hidden}{suffix}");
            let (status, body) = request(&base, "a", Method::GET, &path, None).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert!(!body.starts_with(b"%PDF-"));
        }
        let sync = get(&base, "a", "/api/sync/state").await;
        let events = sync["events"].as_array().unwrap();
        assert!(events.iter().any(|e| e["cursor"] == own_cursor));
        assert!(!events.iter().any(|e| e["cursor"] == hidden_cursor));
        assert_eq!(sync["cursor"], events.last().unwrap()["cursor"]);
    }
    server.abort();
}

#[tokio::test]
async fn doctor_template_and_idempotency_key_stay_in_the_creating_practice() {
    let pool = two_practices().await;
    let (base, server) = router_fixture(&pool).await;
    let data = json!({"name":"Private template","ownerType":"doctor","clientId":"local-template"});
    let (status, body) = request(
        &base,
        "a",
        Method::POST,
        "/api/templates",
        Some(data.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let created: Value = serde_json::from_slice(&body).unwrap();
    let path = format!("/api/templates/{}", created["id"].as_str().unwrap());
    select(&base, "a", "other").await;
    let templates = get(&base, "a", "/api/templates").await;
    assert!(!templates["templates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["id"] == created["id"]));
    assert_eq!(
        request(&base, "a", Method::GET, &path, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(&base, "a", Method::POST, "/api/templates", Some(data))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    select(&base, "a", "c").await;
    assert_eq!(get(&base, "a", &path).await["name"], "Private template");
    server.abort();
}

#[tokio::test]
async fn switch_closes_old_stream_and_rejects_stale_practice_headers_before_writing() {
    let pool = two_practices().await;
    let (base, server) = router_fixture(&pool).await;
    let client = reqwest::Client::new();
    let scoped = |method, path: &str| {
        client
            .request(method, format!("{base}{path}"))
            .header(reqwest::header::COOKIE, "persona_session=a")
            .header("X-Practice-Id", "c")
    };
    let stream = scoped(Method::GET, "/api/sync/events")
        .send()
        .await
        .unwrap();
    assert_eq!(stream.status(), StatusCode::OK);
    select(&base, "a", "other").await;
    for path in ["/api/patients", "/api/sync/state", "/api/sync/events"] {
        let response = scoped(Method::GET, path).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
    }
    let response = scoped(Method::POST, "/api/patients")
        .json(&json!({"fullName":"Stale edit"}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    for who in ["a", "b"] {
        let data = get(&base, who, "/api/patients?q=Stale").await;
        assert_eq!(data["patients"], json!([]));
    }
    let tail = tokio::time::timeout(std::time::Duration::from_secs(5), stream.text())
        .await
        .expect("previous practice stream stayed open")
        .unwrap();
    assert!(!tail.contains("event: change"));
    server.abort();
}

#[tokio::test]
async fn forged_selection_leaves_session_unchanged_and_stale_session_cannot_grant_access() {
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    for (who, clinic) in [("b", "other"), ("a", "unknown")] {
        let data = json!({"clinicId":clinic});
        let (status, _) = request(&base, who, Method::POST, SELECT, Some(data)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(get(&base, who, "/api/me").await["clinic"]["id"], "c");
    }
    pool.get()
        .unwrap()
        .batch_execute("UPDATE sessions SET active_clinic_id='other' WHERE id='b';")
        .unwrap();
    assert_unselected(&base, "b").await;
    server.abort();
}

#[tokio::test]
async fn disabled_and_deleted_selections_require_explicit_reselection() {
    for change in [
        "UPDATE clinic_members SET status='disabled' WHERE profile_id='a' AND clinic_id='other';",
        "DELETE FROM clinic_members WHERE profile_id='a' AND clinic_id='other';",
    ] {
        let pool = two_practices().await;
        let (base, server) = router_fixture(&pool).await;
        select(&base, "a", "other").await;
        pool.get().unwrap().batch_execute(change).unwrap();
        let me = assert_unselected(&base, "a").await;
        assert_eq!(me["practices"], json!([{"id":"c","name":"Clinic"}]));
        let data = json!({"clinicId":"other"});
        let (status, _) = request(&base, "a", Method::POST, SELECT, Some(data)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        select(&base, "a", "c").await;
        server.abort();
    }
}

#[tokio::test]
async fn only_active_administrators_of_this_practice_count_for_last_admin_protection() {
    let pool = fixture().await;
    pool.get().unwrap().batch_execute(
        "INSERT INTO clinic_members(clinic_id,profile_id,role,status,created_at,updated_at) VALUES
         ('other','admin','administrator','active','2026','2026'),
         ('c','x','administrator','disabled','2026','2026');",
    ).unwrap();
    let (base, server) = router_fixture(&pool).await;
    for (action, data) in [
        ("remove", json!({"profileId":"admin"})),
        ("disable", json!({"profileId":"admin","disabled":true})),
        ("role", json!({"profileId":"admin","role":"nursing"})),
    ] {
        let path = format!("/api/settings/users/{action}");
        let (status, _) = request(&base, "admin", Method::POST, &path, Some(data)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{action}");
    }
    let me = get(&base, "admin", "/api/me").await;
    assert_eq!(me["clinic"]["id"], "c");
    assert_eq!(me["role"], "administrator");
    server.abort();
}

#[test]
fn populated_migration_keeps_unique_sessions_factors_assets_and_historical_ownership() {
    let mut conn = SqliteConnection::establish(":memory:").unwrap();
    conn.batch_execute("PRAGMA foreign_keys=ON;").unwrap();
    for migration in conn.pending_migrations(db::MIGRATIONS).unwrap() {
        if migration.name().version().to_string().as_str() > "20261204000000" {
            break;
        }
        conn.run_migration(migration.as_ref()).unwrap();
    }
    conn.batch_execute(
        "INSERT INTO clinics(id,name,server_retention_until,created_at,updated_at) VALUES
           ('c','Clinic','2099','2026','2026'),('other','Other','2099','2026','2026');
         INSERT INTO users(id,email,password_hash,display_name,created_at,updated_at) VALUES
           ('u','u','x','U','2026','2026'),('none','none','x','None','2026','2026');
         INSERT INTO profiles(id,auth_user_id,display_name,created_at,updated_at) VALUES
           ('a','u','A','2026','2026'),('bare','none','Bare','2026','2026');
         INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at)
           VALUES ('c','a','doctor','2026','2026');
         INSERT INTO doctors(id,profile_id,created_at,updated_at) VALUES ('da','a','2026','2026');
         INSERT INTO devices(id,profile_id,platform,created_at,updated_at) VALUES ('d','a','web','2026','2026');
         INSERT INTO sessions(id,token_hash,user_id,device_id,expires_at,created_at,mfa_verified) VALUES
           ('s','tok','u','d','2099','2026',1),('s2','other-token','none',NULL,'2099','2026',0);
         INSERT INTO user_mfa(user_id,secret,enabled,created_at,updated_at,last_step)
           VALUES ('u','synthetic',1,'2026','2026',17);
         INSERT INTO mfa_recovery_codes(id,user_id,code_hash,created_at) VALUES ('code','u','hash','2026');
         INSERT INTO patients(id,clinic_id,full_name,created_at,updated_at) VALUES ('p','c','P','2026','2026');
         INSERT INTO assets(id,clinic_id,object_key,owner_type,owner_id,content_type,size_bytes,sha256,status,created_at,updated_at)
           VALUES ('asset','c','key','doctor','da','image/png',42,'digest','ready','2026','2026');
         INSERT INTO templates(id,owner_type,owner_id,name,created_at,updated_at)
           VALUES ('t','doctor','da','Template','2026','2026');
         INSERT INTO prescriptions(id,patient_id,clinic_id,doctor_id,status,client_id,rx_number,issued_snapshot,created_at,updated_at)
           VALUES ('rx','p','c','da','signed','client',23,'{\"clinicId\":\"c\"}','2026','2026');
         INSERT INTO audit_log(id,actor_id,action,entity,entity_id,at)
           VALUES ('audit','a','sign_prescription','prescription','rx','2026');",
    ).unwrap();
    conn.run_pending_migrations(db::MIGRATIONS).unwrap();
    let add = "INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at)
               VALUES ('other','a','doctor','2026','2026');";
    conn.batch_execute(add).unwrap();
    assert!(conn.batch_execute(add).is_err());
    let original = db::find_membership(&mut conn, "c", "a").unwrap().unwrap();
    assert_eq!(original.role, "doctor");
    let session = db::find_session_by_token_hash(&mut conn, "tok")
        .unwrap()
        .unwrap();
    assert_eq!(session.id, "s");
    assert_eq!(session.active_clinic_id.as_deref(), Some("c"));
    assert_eq!(session.device_id.as_deref(), Some("d"));
    assert_eq!(session.mfa_verified, 1);
    let bare = db::find_session_by_token_hash(&mut conn, "other-token")
        .unwrap()
        .unwrap();
    assert_eq!(bare.active_clinic_id, None);
    let factor = db::find_user_mfa(&mut conn, "u").unwrap().unwrap();
    assert_eq!(factor.secret, "synthetic");
    assert_eq!((factor.enabled, factor.last_step), (1, 17));
    let codes = db::list_unused_recovery_codes(&mut conn, "u").unwrap();
    assert_eq!(codes[0].id, "code");
    assert_eq!(codes[0].code_hash, "hash");
    let asset = db::find_asset_by_id(&mut conn, "asset").unwrap().unwrap();
    assert_eq!(asset.clinic_id, "c");
    assert_eq!(asset.owner_id, "da");
    assert_eq!(asset.object_key, "key");
    let template = db::find_template_by_id(&mut conn, "t").unwrap().unwrap();
    assert_eq!(template.clinic_id.as_deref(), Some("c"));
    assert_eq!(template.owner_id, "da");
    let rx = db::find_prescription_by_id(&mut conn, "c", "rx")
        .unwrap()
        .unwrap();
    assert_eq!(rx.rx_number, Some(23));
    assert_eq!(rx.patient_id, "p");
    assert_eq!(rx.doctor_id.as_deref(), Some("da"));
    assert_eq!(rx.issued_snapshot.as_deref(), Some(r#"{"clinicId":"c"}"#));
    let audit = db::list_audit(&mut conn, "c", None, None, None, 10).unwrap();
    assert_eq!(audit[0].id, "audit");
    assert!(db::list_audit(&mut conn, "other", None, None, None, 10)
        .unwrap()
        .is_empty());
}
