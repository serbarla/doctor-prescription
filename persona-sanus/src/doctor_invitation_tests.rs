use axum::Router;
use diesel::connection::SimpleConnection;
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};

use crate::auth_server::hash_token;
use crate::db;
use crate::mfa_enforcement_tests::{app, call, count, fixture, state, Fixture, Reply};

const OUTGOING: &str = "/api/settings/users/invitations";
const INCOMING: &str = "/api/doctor-invitations";
const ROSTER: &str = "/api/settings/users";
const DOCTOR: &str = "doctor@example.invalid";

fn setup() -> (Fixture, Router) {
    let fixture = fixture();
    let mut conn = fixture.pool.get().unwrap();
    conn.batch_execute("
        INSERT INTO clinics (id,name,server_retention_until,created_at,updated_at) VALUES
          ('c','Synthetic Clinic','2099','2026','2026'), ('solo','Synthetic Solo','2099','2026','2026'),
          ('other','Synthetic Other','2099','2026','2026');
        INSERT INTO users (id,email,password_hash,display_name,created_at,updated_at) VALUES
          ('admin','clinic@example.invalid','x','Clinic Admin','2026','2026'),
          ('other-admin','other@example.invalid','x','Other Admin','2026','2026'),
          ('doctor','doctor@example.invalid','x','Solo Doctor','2026','2026'),
          ('peer','peer@example.invalid','x','Peer Doctor','2026','2026'),
          ('disabled','disabled@example.invalid','x','Disabled Doctor','2026','2026'),
          ('patient','patient@example.invalid','x','Patient','2026','2026'),
          ('unaffiliated','unaffiliated@example.invalid','x','Legacy','2026','2026');
        INSERT INTO profiles (id,auth_user_id,display_name,created_at,updated_at,account_kind)
          SELECT id,id,display_name,'2026','2026',CASE id
            WHEN 'doctor' THEN 'solo_doctor' WHEN 'patient' THEN 'patient' ELSE NULL END FROM users;
        UPDATE profiles SET status='disabled' WHERE id='disabled';
        INSERT INTO doctors (id,profile_id,created_at,updated_at)
          SELECT id,id,'2026','2026' FROM profiles WHERE id IN ('doctor','peer','disabled');
        INSERT INTO clinic_members (clinic_id,profile_id,role,solo_owner,created_at,updated_at) VALUES
          ('c','admin','administrator',0,'2026','2026'),
          ('other','other-admin','administrator',0,'2026','2026'),
          ('solo','doctor','doctor',1,'2026','2026'),
          ('other','doctor','doctor',0,'2026','2026'),
          ('other','peer','doctor',0,'2026','2026');
    ").unwrap();
    for (id, clinic) in [
        ("admin", Some("c")),
        ("other-admin", Some("other")),
        ("doctor", Some("solo")),
        ("peer", Some("other")),
        ("disabled", None),
        ("patient", None),
    ] {
        db::insert_session(
            &mut conn,
            &db::NewSession {
                id,
                token_hash: &hash_token(id),
                user_id: id,
                expires_at: "2099-01-01T00:00:00Z",
                created_at: "2026",
                device_id: None,
                mfa_pending: 0,
                mfa_verified: 0,
            },
        )
        .unwrap();
        db::set_session_practice(&mut conn, id, clinic).unwrap();
    }
    drop(conn);
    let app = app(state(&fixture));
    (fixture, app)
}

async fn get(app: &Router, path: &str, session: &str) -> Value {
    let reply = call(app, Method::GET, path, None, Some(session)).await;
    assert_eq!(reply.status, StatusCode::OK, "{path}: {}", reply.body);
    reply.body
}

async fn post(app: &Router, path: &str, session: &str, data: Value) -> Reply {
    call(app, Method::POST, path, Some(data), Some(session)).await
}

async fn invite(app: &Router, email: &str) -> Reply {
    post(app, OUTGOING, "admin", json!({"email": email})).await
}

async fn pending(app: &Router) -> Value {
    let invitations = get(app, INCOMING, "doctor").await;
    let [record] = invitations.as_array().unwrap().as_slice() else {
        panic!("expected one pending invitation: {invitations}");
    };
    record.clone()
}

async fn action(app: &Router, path: &str, id: &Value, verb: &str, session: &str) -> StatusCode {
    post(
        app,
        &format!("{path}/{}/{verb}", id.as_str().unwrap()),
        session,
        json!({}),
    )
    .await
    .status
}

fn doctor_memberships(fixture: &Fixture) -> i64 {
    count(
        &fixture.pool,
        "SELECT COUNT(*) AS count FROM clinic_members WHERE profile_id='doctor'",
    )
}

#[tokio::test]
async fn normalized_exact_email_is_blind_and_does_not_grant_pending_access() {
    let (fixture, app) = setup();
    let valid = invite(&app, "  DOCTOR@EXAMPLE.INVALID  ").await;
    assert_eq!(
        (valid.status, &valid.body),
        (StatusCode::OK, &json!({"ok":true}))
    );
    for email in [
        "missing@example.invalid",
        "doctor@elsewhere.invalid",
        "patient@example.invalid",
        "disabled@example.invalid",
        "unaffiliated@example.invalid",
    ] {
        let reply = invite(&app, email).await;
        assert_eq!(
            (reply.status, reply.body),
            (valid.status, valid.body.clone())
        );
    }
    let original = pending(&app).await;
    let created =
        chrono::DateTime::parse_from_rfc3339(original["createdAt"].as_str().unwrap()).unwrap();
    let expiry =
        chrono::DateTime::parse_from_rfc3339(original["expiresAt"].as_str().unwrap()).unwrap();
    assert_eq!(expiry - created, chrono::Duration::days(7));
    let duplicate = invite(&app, DOCTOR).await;
    assert_eq!(
        (duplicate.status, duplicate.body),
        (valid.status, valid.body)
    );
    assert_eq!(pending(&app).await, original);
    assert_eq!(
        count(
            &fixture.pool,
            "SELECT COUNT(*) AS count FROM doctor_invitations"
        ),
        1
    );
    assert_eq!(get(&app, INCOMING, "peer").await, json!([]));
    assert_eq!(get(&app, INCOMING, "patient").await, json!([]));
    assert_eq!(get(&app, INCOMING, "admin").await, json!([]));
    let outgoing = get(&app, OUTGOING, "admin").await;
    assert_eq!(
        outgoing,
        json!([{"id":original["id"],"createdAt":original["createdAt"],"expiresAt":original["expiresAt"]}])
    );
    assert_eq!(get(&app, OUTGOING, "other-admin").await, json!([]));
    assert_eq!(doctor_memberships(&fixture), 2);
    assert_eq!(
        post(
            &app,
            "/api/practices/select",
            "doctor",
            json!({"clinicId":"c"})
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
    let users = get(&app, ROSTER, "admin").await;
    assert_eq!(users["users"].as_array().unwrap().len(), 1);
    assert_eq!(users["users"][0]["profileId"], "admin");
    assert_eq!(
        count(
            &fixture.pool,
            "SELECT COUNT(*) AS count FROM audit_log WHERE action='create_doctor_invitation'"
        ),
        1
    );
}

#[tokio::test]
async fn concurrent_acceptance_preserves_other_practices_and_removal_revokes_replay() {
    let (fixture, app) = setup();
    assert_eq!(invite(&app, DOCTOR).await.status, StatusCode::OK);
    let id = pending(&app).await["id"].clone();
    let (one, two) = tokio::join!(
        action(&app, INCOMING, &id, "accept", "doctor"),
        action(&app, INCOMING, &id, "accept", "doctor")
    );
    assert_eq!((one, two), (StatusCode::OK, StatusCode::OK));
    assert_eq!(
        action(&app, INCOMING, &id, "accept", "doctor").await,
        StatusCode::OK
    );
    assert_eq!(
        action(&app, INCOMING, &id, "decline", "doctor").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(get(&app, INCOMING, "doctor").await, json!([]));
    let me = get(&app, "/api/me", "doctor").await;
    assert_eq!(me["clinic"]["id"], "solo");
    assert_eq!(me["soloOwner"], true);
    assert_eq!(me["practices"].as_array().unwrap().len(), 3);
    assert_eq!(doctor_memberships(&fixture), 3);
    let selected = post(
        &app,
        "/api/practices/select",
        "doctor",
        json!({"clinicId":"c"}),
    )
    .await;
    assert_eq!(selected.status, StatusCode::OK);
    assert_eq!(selected.body["role"], "doctor");
    assert_eq!(selected.body["soloOwner"], false);
    assert_eq!(
        post(
            &app,
            &format!("{ROSTER}/remove"),
            "admin",
            json!({"profileId":"doctor"})
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::GET, "/api/patients", None, Some("doctor"))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        action(&app, INCOMING, &id, "accept", "doctor").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(doctor_memberships(&fixture), 2);
    let audit = get(&app, "/api/audit", "admin").await;
    let rows = audit["audit"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for (kind, entity, key) in [
        ("create_doctor_invitation", "doctor_invitation", id.clone()),
        ("accept_doctor_invitation", "doctor_invitation", id),
        ("remove_member", "clinic_member", json!("doctor")),
    ] {
        let row = rows.iter().find(|r| r["action"] == kind).unwrap();
        assert_eq!(row["entity"], entity);
        assert_eq!(row["entityId"], key);
        assert_eq!(row["metadata"], json!({"clinic_id":"c"}));
    }
    assert_eq!(
        get(&app, "/api/audit", "other-admin").await["audit"],
        json!([])
    );
}

#[tokio::test]
async fn invalid_transitions_are_terminal_and_authorization_is_clinic_bound() {
    let (fixture, app) = setup();
    for (session, expected) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some("patient"), StatusCode::FORBIDDEN),
        (Some("doctor"), StatusCode::OK),
        (Some("disabled"), StatusCode::FORBIDDEN),
    ] {
        let reply = call(
            &app,
            Method::POST,
            OUTGOING,
            Some(json!({"email":DOCTOR})),
            session,
        )
        .await;
        assert_eq!(reply.status, expected);
    }
    assert_eq!(
        post(&app, OUTGOING, "peer", json!({"email":DOCTOR}))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        post(
            &app,
            OUTGOING,
            "admin",
            json!({"email":DOCTOR,"clinicId":"other"})
        )
        .await
        .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(invite(&app, DOCTOR).await.status, StatusCode::OK);
    let id = pending(&app).await["id"].clone();
    for (who, expected) in [
        ("peer", StatusCode::NOT_FOUND),
        ("admin", StatusCode::NOT_FOUND),
        ("disabled", StatusCode::FORBIDDEN),
        ("forged-session", StatusCode::UNAUTHORIZED),
    ] {
        assert_eq!(action(&app, INCOMING, &id, "accept", who).await, expected);
    }
    assert_eq!(
        action(&app, INCOMING, &json!("forged-id"), "accept", "doctor").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        action(&app, OUTGOING, &id, "cancel", "other-admin").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        action(&app, OUTGOING, &id, "cancel", "peer").await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        action(&app, INCOMING, &id, "decline", "doctor").await,
        StatusCode::OK
    );
    assert_eq!(
        action(&app, INCOMING, &id, "decline", "doctor").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        action(&app, INCOMING, &id, "accept", "doctor").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        action(&app, OUTGOING, &id, "cancel", "admin").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(invite(&app, DOCTOR).await.status, StatusCode::OK);
    let next = pending(&app).await["id"].clone();
    assert_ne!(id, next);
    assert_eq!(
        action(&app, OUTGOING, &next, "cancel", "admin").await,
        StatusCode::OK
    );
    assert_eq!(
        action(&app, OUTGOING, &next, "cancel", "admin").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        action(&app, INCOMING, &next, "accept", "doctor").await,
        StatusCode::NOT_FOUND
    );
    for operation in ["role", "remove", "disable"] {
        let path = format!("{ROSTER}/{operation}");
        let body = |profile: &str| match operation {
            "role" => json!({"profileId":profile,"role":"doctor"}),
            "disable" => json!({"profileId":profile,"disabled":true}),
            _ => json!({"profileId":profile}),
        };
        for profile in ["peer", "doctor", "unaffiliated", "forged"] {
            assert_eq!(
                post(&app, &path, "admin", body(profile)).await.status,
                StatusCode::NOT_FOUND
            );
        }
        assert_eq!(
            post(&app, &path, "admin", body("admin")).await.status,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(doctor_memberships(&fixture), 2);
    let audit = get(&app, "/api/audit", "admin").await;
    for (verb, key) in [
        ("decline_doctor_invitation", id),
        ("cancel_doctor_invitation", next),
    ] {
        let rows = audit["audit"].as_array().unwrap();
        let matching: Vec<_> = rows.iter().filter(|r| r["action"] == verb).collect();
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0]["entityId"], key);
        assert_eq!(matching[0]["metadata"], json!({"clinic_id":"c"}));
    }
}

#[tokio::test]
async fn expired_disabled_removed_and_stale_invitations_never_grant_membership() {
    let (fixture, app) = setup();
    let sql = |input| fixture.pool.get().unwrap().batch_execute(input).unwrap();
    assert_eq!(invite(&app, DOCTOR).await.status, StatusCode::OK);
    let expired = pending(&app).await["id"].clone();
    sql("UPDATE doctor_invitations SET expires_at='2000-01-01T00:00:00Z'");
    assert_eq!(get(&app, INCOMING, "doctor").await, json!([]));
    for (path, who, verb) in [
        (INCOMING, "doctor", "accept"),
        (INCOMING, "doctor", "decline"),
        (OUTGOING, "admin", "cancel"),
    ] {
        assert_eq!(
            action(&app, path, &expired, verb, who).await,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(invite(&app, DOCTOR).await.status, StatusCode::OK);
    let disabled = pending(&app).await["id"].clone();
    assert_ne!(disabled, expired);
    sql("UPDATE profiles SET status='disabled' WHERE id='doctor'");
    assert_eq!(
        action(&app, INCOMING, &disabled, "accept", "doctor").await,
        StatusCode::FORBIDDEN
    );
    sql("UPDATE profiles SET status='active' WHERE id='doctor'");
    assert_eq!(
        action(&app, INCOMING, &disabled, "accept", "doctor").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(invite(&app, DOCTOR).await.status, StatusCode::OK);
    let stale = pending(&app).await["id"].clone();
    sql("INSERT INTO clinic_members (clinic_id,profile_id,role,created_at,updated_at) VALUES ('c','doctor','nursing','2026','2026')");
    assert_eq!(
        action(&app, INCOMING, &stale, "accept", "doctor").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        post(
            &app,
            &format!("{ROSTER}/remove"),
            "admin",
            json!({"profileId":"doctor"})
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(
        action(&app, INCOMING, &stale, "accept", "doctor").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(invite(&app, DOCTOR).await.status, StatusCode::OK);
    let removed = pending(&app).await["id"].clone();
    sql("DELETE FROM clinics WHERE id='c'");
    assert_eq!(
        action(&app, INCOMING, &removed, "accept", "doctor").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(doctor_memberships(&fixture), 2);
}

#[tokio::test]
async fn concurrent_cancellation_and_acceptance_have_one_winner() {
    let (fixture, app) = setup();
    let (one, two) = tokio::join!(invite(&app, DOCTOR), invite(&app, DOCTOR));
    assert_eq!((one.status, two.status), (StatusCode::OK, StatusCode::OK));
    assert_eq!(
        count(
            &fixture.pool,
            "SELECT COUNT(*) AS count FROM doctor_invitations"
        ),
        1
    );
    let id = pending(&app).await["id"].clone();
    let (accept, cancel) = tokio::join!(
        action(&app, INCOMING, &id, "accept", "doctor"),
        action(&app, OUTGOING, &id, "cancel", "admin")
    );
    match (accept, cancel) {
        (StatusCode::OK, StatusCode::NOT_FOUND) => assert_eq!(doctor_memberships(&fixture), 3),
        (StatusCode::NOT_FOUND, StatusCode::OK) => assert_eq!(doctor_memberships(&fixture), 2),
        other => panic!("expected one winner: {other:?}"),
    }
}
