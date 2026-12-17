use diesel::connection::SimpleConnection;
use diesel::r2d2::{ConnectionManager, Pool};
use diesel::SqliteConnection;
use diesel::{ExpressionMethods, QueryDsl, RunQueryDsl};
use diesel_migrations::MigrationHarness;

use crate::db;
use crate::service::{
    self, ActorContext, PrescriptionInput, PrescriptionItemInput, PrescriptionUpdate,
};

pub(super) async fn fixture() -> db::DbPool {
    fixture_with_pool(
        Pool::builder()
            .max_size(1)
            .build(ConnectionManager::<SqliteConnection>::new(":memory:"))
            .unwrap(),
    )
    .await
}

pub(super) async fn fixture_with_pool(pool: db::DbPool) -> db::DbPool {
    {
        let mut conn = pool.get().unwrap();
        conn.run_pending_migrations(db::MIGRATIONS).unwrap();
        conn.batch_execute("\
            INSERT INTO clinics(id,name,server_retention_until,created_at,updated_at) VALUES ('c','Clinic','2099','2026','2026'),('other','Other','2099','2026','2026');\
            INSERT INTO users(id,email,password_hash,display_name,created_at,updated_at) VALUES ('a','a','x','A','2026','2026'),('b','b','x','B','2026','2026'),('n','n','x','N','2026','2026'),('s','s','x','S','2026','2026'),('admin','admin','x','Admin','2026','2026'),('missing','missing','x','Missing','2026','2026'),('x','x','x','X','2026','2026');\
            INSERT INTO profiles(id,auth_user_id,display_name,created_at,updated_at) SELECT id,id,display_name,'2026','2026' FROM users;\
            INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at) VALUES ('c','a','doctor','2026','2026'),('c','b','doctor','2026','2026'),('c','n','nursing','2026','2026'),('c','s','secretary','2026','2026'),('c','admin','administrator','2026','2026'),('c','missing','doctor','2026','2026'),('other','x','doctor','2026','2026');\
            INSERT INTO doctors(id,profile_id,created_at,updated_at) VALUES ('da','a','2026','2026'),('db','b','2026','2026'),('dx','x','2026','2026');\
            INSERT INTO patients(id,clinic_id,full_name,created_at,updated_at) VALUES ('p','c','Patient','2026','2026'),('px','other','Other','2026','2026');\
            INSERT INTO prescriptions(id,patient_id,clinic_id,doctor_id,status,diagnosis,client_id,created_at,updated_at) VALUES ('draft-a','p','c','da','draft','private A','client-a','2026-01','2026'),('draft-b','p','c','db','draft','private B','client-b','2026-02','2026'),('unassigned','p','c',NULL,'draft','handoff','client-n','2026-03','2026'),('signed-a','p','c','da','signed','issued A','client-sa','2026-04','2026'),('void-b','p','c','db','voided','issued B','client-vb','2026-05','2026'),('foreign','px','other','dx','signed','foreign','client-x','2026-06','2026');\
            INSERT INTO prescription_items(id,prescription_id,position,med_name,created_at,updated_at) VALUES ('item-b','draft-b',1,'medicine','2026','2026');\
            INSERT INTO user_mfa(user_id,secret,enabled,created_at,updated_at,last_step) SELECT id,'JBSWY3DPEHPK3PXP',1,'2026','2026',0 FROM users WHERE id IN ('a','b','admin','missing','x');\
        ").unwrap();
        conn.batch_execute("INSERT INTO templates(id,owner_type,owner_id,name,status,created_at,updated_at) VALUES ('t','clinic','c','Template','published','2026','2026'); INSERT INTO devices(id,profile_id,platform,created_at,updated_at) VALUES ('device-a','a','web','2026','2026'),('device-b','b','web','2026','2026');").unwrap();
        diesel::sql_query("INSERT INTO template_versions(id,template_id,version_no,doc_json,variables_spec,status,created_at,updated_at) VALUES ('v','t',1,?,'[]','published','2026','2026')")
            .bind::<diesel::sql_types::Text, _>(crate::forms::default_document_json())
            .execute(&mut *conn).unwrap();
        conn.batch_execute("UPDATE templates SET current_version_id='v' WHERE id='t'; UPDATE prescriptions SET template_version_id='v' WHERE clinic_id='c'; UPDATE prescriptions SET status='draft' WHERE id='signed-a';").unwrap();
        for id in ["a", "b", "n", "s", "admin", "missing", "x"] {
            diesel::sql_query("INSERT INTO sessions(id,token_hash,user_id,expires_at,created_at,device_id,mfa_pending,mfa_verified) VALUES (?,?,?,?,?,?,0,?)")
                .bind::<diesel::sql_types::Text, _>(id)
                .bind::<diesel::sql_types::Text, _>(crate::auth_server::hash_token(id))
                .bind::<diesel::sql_types::Text, _>(id)
                .bind::<diesel::sql_types::Text, _>("2099-01-01T00:00:00Z")
                .bind::<diesel::sql_types::Text, _>("2026")
                .bind::<diesel::sql_types::Nullable<diesel::sql_types::Text>, _>(match id { "a" => Some("device-a"), "b" => Some("device-b"), _ => None })
                .bind::<diesel::sql_types::Integer, _>(i32::from(!matches!(id, "n" | "s")))
                .execute(&mut *conn).unwrap();
        }
    }
    let mut author = actor(&pool, "a");
    author.device_id = Some("device-a".to_owned());
    service::sign_prescription(
        &pool,
        &author,
        "signed-a".to_owned(),
        service::PrescriptionSignInput {
            expected_revision: 0,
            acknowledge_warnings: true,
        },
    )
    .await
    .unwrap();
    pool
}

pub(super) fn actor(pool: &db::DbPool, id: &str) -> ActorContext {
    let mut conn = pool.get().unwrap();
    let user = db::find_user_by_email(&mut conn, id).unwrap().unwrap();
    let profile = db::find_profile_by_auth_user_id(&mut conn, id)
        .unwrap()
        .unwrap();
    let member = db::find_membership(&mut conn, if id == "x" { "other" } else { "c" }, id).unwrap();
    let clinic = db::find_clinic_by_id(&mut conn, &member.as_ref().unwrap().clinic_id).unwrap();
    let doctor = db::find_doctor_by_profile_id(&mut conn, id).unwrap();
    ActorContext {
        user,
        session_id: String::new(),
        device_id: None,
        profile,
        clinic,
        member,
        doctor,
    }
}

fn update() -> PrescriptionUpdate {
    PrescriptionUpdate {
        expected_revision: 0,
        operation_id: None,
        diagnosis: Some("changed".into()),
        validity: None,
        recetario_type: None,
        validity_days: None,
        warning_signs: None,
        instructions: None,
    }
}

fn item() -> PrescriptionItemInput {
    PrescriptionItemInput {
        expected_revision: 0,
        operation_id: None,
        item_id: Some("item-b".into()),
        med_name: "changed".into(),
        dose: None,
        route: None,
        frequency: None,
        duration: None,
        quantity: None,
        quantity_number: None,
        notes: None,
    }
}

#[tokio::test]
async fn lists_and_direct_reads_obey_roles_and_identity() {
    let pool = fixture().await;
    for (id, expected) in [
        ("a", vec!["signed-a", "unassigned", "draft-a"]),
        ("b", vec!["void-b", "unassigned", "draft-b"]),
        ("s", vec!["void-b", "signed-a"]),
        (
            "n",
            vec!["void-b", "signed-a", "unassigned", "draft-b", "draft-a"],
        ),
        (
            "admin",
            vec!["void-b", "signed-a", "unassigned", "draft-b", "draft-a"],
        ),
    ] {
        let actor = actor(&pool, id);
        let rows =
            service::list_prescriptions(&pool, &actor, Some("p".into()), None, Some("2026".into()))
                .await
                .unwrap();
        assert_eq!(
            rows.iter()
                .map(|r| r.prescription.id.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        for rx in [
            "draft-a",
            "draft-b",
            "unassigned",
            "signed-a",
            "void-b",
            "foreign",
        ] {
            assert_eq!(
                service::get_prescription(&pool, &actor, rx.into())
                    .await
                    .is_ok(),
                expected.contains(&rx)
            );
        }
    }
    let missing = actor(&pool, "missing");
    assert!(
        service::list_prescriptions(&pool, &missing, None, None, None)
            .await
            .is_err()
    );
    assert!(
        service::get_prescription(&pool, &missing, "unassigned".into())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn mutations_replay_and_documents_do_not_cross_doctor_boundary() {
    let pool = fixture().await;
    let a = actor(&pool, "a");
    assert!(
        service::update_prescription(&pool, &a, "draft-b".into(), update())
            .await
            .is_err()
    );
    assert!(
        service::upsert_prescription_item(&pool, &a, "draft-b".into(), item())
            .await
            .is_err()
    );
    assert!(service::delete_prescription_item(
        &pool,
        &a,
        "draft-b".into(),
        "item-b".into(),
        0,
        None
    )
    .await
    .is_err());
    assert!(service::reorder_prescription_items(
        &pool,
        &a,
        "draft-b".into(),
        vec!["item-b".into()],
        0,
        None
    )
    .await
    .is_err());
    assert!(
        service::prescription_document(&pool, &a, "draft-b".into(), true)
            .await
            .is_err()
    );
    let replay = PrescriptionInput {
        prescription_id: None,
        patient_id: "p".into(),
        template_version_id: "unused".into(),
        client_id: Some("client-b".into()),
        diagnosis: None,
        validity: None,
        recetario_type: None,
        validity_days: None,
        warning_signs: None,
        instructions: None,
        seed_template_medications: None,
    };
    assert!(service::create_prescription(&pool, &a, replay)
        .await
        .is_err());
    assert!(
        service::update_prescription(&pool, &a, "unassigned".into(), update())
            .await
            .is_ok()
    );
    let n = actor(&pool, "n");
    assert!(
        service::update_prescription(&pool, &n, "draft-b".into(), update())
            .await
            .is_ok()
    );
    let s = actor(&pool, "s");
    assert!(
        service::update_prescription(&pool, &s, "draft-b".into(), update())
            .await
            .is_err()
    );
    let mut conn = pool.get().unwrap();
    let saved = db::find_prescription_by_id(&mut conn, "c", "draft-b")
        .unwrap()
        .unwrap();
    assert_eq!(saved.diagnosis.as_deref(), Some("changed"));
    let saved_item = db::find_prescription_item(&mut conn, "draft-b", "item-b")
        .unwrap()
        .unwrap();
    assert_eq!(saved_item.med_name, "medicine");
}

fn headers(id: &str) -> axum::http::HeaderMap {
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("persona_session={id}").parse().unwrap(),
    );
    headers
}

fn state(pool: &db::DbPool) -> crate::auth_server::AppState {
    crate::auth_server::AppState {
        pool: pool.clone(),
        cookie_secure: false,
        assets: None,
    }
}

async fn body(response: axum::response::Response) -> Vec<u8> {
    axum::body::to_bytes(response.into_body(), 2_000_000)
        .await
        .unwrap()
        .to_vec()
}

#[tokio::test]
async fn http_detail_preview_pdf_and_mutations_enforce_authorization() {
    use axum::extract::{Path, Query, State};
    use axum::Json;
    use serde_json::json;
    let pool = fixture().await;
    let state = state(&pool);
    let a = headers("a");
    let query =
        serde_json::from_value(json!({"patientId":"p","status":"draft","date":"2026"})).unwrap();
    let response =
        crate::api_server::list_prescriptions(State(state.clone()), a.clone(), Query(query))
            .await
            .unwrap();
    let list = String::from_utf8(body(response).await).unwrap();
    assert!(list.contains("draft-a") && list.contains("unassigned") && !list.contains("draft-b"));
    for id in ["draft-b", "foreign", "not-present"] {
        assert!(matches!(
            crate::api_server::get_prescription(
                State(state.clone()),
                a.clone(),
                Path(id.to_owned())
            )
            .await,
            Err(crate::auth_server::AuthError::NotFound(_))
        ));
        assert!(matches!(
            crate::pdf_server::prescription_preview(
                State(state.clone()),
                a.clone(),
                Path(id.to_owned())
            )
            .await,
            Err(crate::auth_server::AuthError::NotFound(_))
        ));
        assert!(matches!(
            crate::pdf_server::prescription_pdf(
                State(state.clone()),
                a.clone(),
                Path(id.to_owned())
            )
            .await,
            Err(crate::auth_server::AuthError::NotFound(_))
        ));
    }
    let preview = crate::pdf_server::prescription_preview(
        State(state.clone()),
        a.clone(),
        Path("unassigned".into()),
    )
    .await
    .unwrap();
    assert!(String::from_utf8(body(preview).await)
        .unwrap()
        .contains("handoff"));
    for who in ["a", "s"] {
        let pdf = crate::pdf_server::prescription_pdf(
            State(state.clone()),
            headers(who),
            Path("signed-a".into()),
        )
        .await
        .unwrap();
        assert_eq!(
            pdf.headers().get(axum::http::header::CONTENT_TYPE).unwrap(),
            "application/pdf"
        );
        assert!(body(pdf).await.starts_with(b"%PDF-"));
    }
    let req =
        serde_json::from_value(json!({"expectedRevision":0,"diagnosis":"forbidden"})).unwrap();
    assert!(crate::api_server::update_prescription(
        State(state.clone()),
        a.clone(),
        Path("draft-b".into()),
        Json(req)
    )
    .await
    .is_err());
    let req = serde_json::from_value(json!({"expectedRevision":0,"medName":"forbidden"})).unwrap();
    assert!(crate::api_server::upsert_prescription_item(
        State(state.clone()),
        a.clone(),
        Path("draft-b".into()),
        Json(req)
    )
    .await
    .is_err());
    let req = serde_json::from_value(json!({"expectedRevision":0})).unwrap();
    assert!(crate::api_server::delete_prescription_item(
        State(state.clone()),
        a.clone(),
        Path(("draft-b".into(), "item-b".into())),
        Json(req)
    )
    .await
    .is_err());
    let req = serde_json::from_value(json!({"expectedRevision":0,"itemIds":["item-b"]})).unwrap();
    assert!(crate::api_server::reorder_prescription_items(
        State(state.clone()),
        a.clone(),
        Path("draft-b".into()),
        Json(req)
    )
    .await
    .is_err());
    let req = serde_json::from_value(
        json!({"patientId":"p","templateVersionId":"v","clientId":"client-b"}),
    )
    .unwrap();
    assert!(
        crate::api_server::create_prescription(State(state.clone()), a.clone(), Json(req))
            .await
            .is_err()
    );
    let req =
        serde_json::from_value(json!({"expectedRevision":0,"acknowledgeWarnings":true})).unwrap();
    assert!(crate::api_server::sign_prescription(
        State(state.clone()),
        a.clone(),
        Path("draft-b".into()),
        Json(req)
    )
    .await
    .is_err());
    let req = serde_json::from_value(json!({"voidReason":"reason"})).unwrap();
    assert!(crate::api_server::void_prescription(
        State(state.clone()),
        a.clone(),
        Path("void-b".into()),
        Json(req)
    )
    .await
    .is_err());
    let req = serde_json::from_value(
        json!({"clientId":"replacement","expectedRevision":0,"acknowledgeWarnings":true}),
    )
    .unwrap();
    assert!(crate::api_server::supersede_prescription(
        State(state.clone()),
        a,
        Path("void-b".into()),
        Json(req)
    )
    .await
    .is_err());
}

#[tokio::test]
async fn handoff_sign_and_transitions_are_owner_only() {
    use axum::extract::{Path, State};
    use axum::Json;
    use serde_json::json;
    let pool = fixture().await;
    let state = state(&pool);
    let req =
        serde_json::from_value(json!({"expectedRevision":0,"acknowledgeWarnings":true})).unwrap();
    assert!(crate::api_server::sign_prescription(
        State(state.clone()),
        headers("n"),
        Path("unassigned".into()),
        Json(req)
    )
    .await
    .is_err());
    let req =
        serde_json::from_value(json!({"expectedRevision":0,"acknowledgeWarnings":true})).unwrap();
    let signed = crate::api_server::sign_prescription(
        State(state.clone()),
        headers("a"),
        Path("unassigned".into()),
        Json(req),
    )
    .await
    .unwrap();
    let signed = String::from_utf8(body(signed).await).unwrap();
    assert!(signed.contains("signed"));
    assert!(crate::api_server::get_prescription(
        State(state.clone()),
        headers("b"),
        Path("unassigned".into())
    )
    .await
    .is_err());
    let req = serde_json::from_value(json!({"voidReason":"reason"})).unwrap();
    assert!(crate::api_server::void_prescription(
        State(state.clone()),
        headers("n"),
        Path("unassigned".into()),
        Json(req)
    )
    .await
    .is_err());
    let req = serde_json::from_value(
        json!({"clientId":"replacement","expectedRevision":0,"acknowledgeWarnings":true}),
    )
    .unwrap();
    assert!(crate::api_server::supersede_prescription(
        State(state.clone()),
        headers("b"),
        Path("unassigned".into()),
        Json(req)
    )
    .await
    .is_err());
    let req = serde_json::from_value(
        json!({"clientId":"replacement","expectedRevision":0,"acknowledgeWarnings":true}),
    )
    .unwrap();
    assert!(crate::api_server::supersede_prescription(
        State(state.clone()),
        headers("a"),
        Path("unassigned".into()),
        Json(req)
    )
    .await
    .is_ok());
    let mut conn = pool.get().unwrap();
    let original = db::find_prescription_by_id(&mut conn, "c", "unassigned")
        .unwrap()
        .unwrap();
    assert_eq!(original.status, "superseded");
    assert_eq!(original.doctor_id.as_deref(), Some("da"));
    let replacement = db::find_prescription_by_client_id(&mut conn, "c", "replacement")
        .unwrap()
        .unwrap();
    assert_eq!(replacement.doctor_id.as_deref(), Some("da"));
}

#[tokio::test]
async fn sync_payload_and_stream_do_not_disclose_prescription_identifiers() {
    use axum::extract::{Path, Query, State};
    use axum::Json;
    use tokio_stream::StreamExt;
    let pool = fixture().await;
    let state = state(&pool);
    let b = actor(&pool, "b");
    service::get_prescription(&pool, &b, "draft-b".into())
        .await
        .unwrap();
    let issue = serde_json::from_value(
        serde_json::json!({"expectedRevision":0,"acknowledgeWarnings":true}),
    )
    .unwrap();
    crate::api_server::sign_prescription(
        State(state.clone()),
        headers("b"),
        Path("draft-b".into()),
        Json(issue),
    )
    .await
    .unwrap();
    let response = crate::sync_server::sync_state(
        State(state.clone()),
        headers("a"),
        Query(crate::sync_server::SyncQuery { since: Some(0) }),
    )
    .await
    .unwrap();
    let text = String::from_utf8(body(response).await).unwrap();
    assert!(!text.contains("draft-b") && !text.contains("private B"));
    let response = crate::sync_server::sync_events(
        State(state),
        headers("a"),
        Query(crate::sync_server::SyncQuery { since: Some(1) }),
    )
    .await
    .unwrap();
    let mut stream = response.into_body().into_data_stream();
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let text = String::from_utf8(frame.to_vec()).unwrap();
    assert!(text.contains("event: change"));
    assert!(!text.contains("draft-b") && !text.contains("private B"));
}

#[tokio::test]
async fn authorization_is_applied_before_the_history_limit() {
    let pool = fixture().await;
    {
        let mut conn = pool.get().unwrap();
        conn.batch_execute("WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<205) INSERT INTO prescriptions(id,patient_id,clinic_id,doctor_id,status,client_id,created_at,updated_at) SELECT 'extra-'||n,'p','c','db','draft','extra-client-'||n,'2027','2027' FROM seq;").unwrap();
    }
    let a = actor(&pool, "a");
    let rows = service::list_prescriptions(&pool, &a, Some("p".into()), Some("draft".into()), None)
        .await
        .unwrap();
    let ids = rows
        .iter()
        .map(|row| row.prescription.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(ids, vec!["unassigned", "draft-a"]);
}

#[tokio::test]
async fn void_replay_is_not_available_to_other_roles() {
    use axum::extract::{Path, State};
    use axum::Json;
    use serde_json::json;
    let pool = fixture().await;
    let state = state(&pool);
    let req = serde_json::from_value(json!({"voidReason":"reason"})).unwrap();
    assert!(crate::api_server::void_prescription(
        State(state.clone()),
        headers("a"),
        Path("signed-a".into()),
        Json(req)
    )
    .await
    .is_ok());
    for id in ["b", "n", "s", "admin"] {
        let req = serde_json::from_value(json!({"voidReason":"reason"})).unwrap();
        assert!(crate::api_server::void_prescription(
            State(state.clone()),
            headers(id),
            Path("signed-a".into()),
            Json(req)
        )
        .await
        .is_err());
    }
    let mut conn = pool.get().unwrap();
    assert_eq!(
        db::find_prescription_by_id(&mut conn, "c", "signed-a")
            .unwrap()
            .unwrap()
            .status,
        "voided"
    );
    assert_eq!(
        db::find_verification_code_by_prescription(&mut conn, "signed-a")
            .unwrap()
            .unwrap()
            .status,
        "voided"
    );
}

#[tokio::test]
async fn public_verification_remains_minimal() {
    use axum::extract::{Path, State};
    let pool = fixture().await;
    let code = {
        let mut connection = pool.get().unwrap();
        db::find_verification_code_by_prescription(&mut connection, "signed-a")
            .unwrap()
            .unwrap()
            .code
    };
    let response = crate::verify_server::verify(State(state(&pool)), Path(code))
        .await
        .unwrap();
    let text = String::from_utf8(body(response).await).unwrap();
    assert!(!text.contains("issued A"));
    assert!(!text.contains("Patient"));
    assert!(!text.contains("signed-a"));
}

pub(super) fn http_router(pool: &db::DbPool) -> axum::Router {
    let state = state(pool);
    crate::api_server::router(state.clone())
        .merge(crate::pdf_server::router(state.clone()))
        .merge(crate::sync_server::router(state))
}

pub(super) async fn dispatch(
    app: &axum::Router,
    who: Option<&str>,
    method: axum::http::Method,
    path: &str,
    data: Option<serde_json::Value>,
) -> axum::response::Response {
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    let mut request = Request::builder().method(method).uri(path);
    if let Some(who) = who {
        request = request.header(axum::http::header::COOKIE, format!("persona_session={who}"));
    }
    let payload = if let Some(data) = data {
        request = request.header(axum::http::header::CONTENT_TYPE, "application/json");
        Body::from(data.to_string())
    } else {
        Body::empty()
    };
    app.clone().oneshot(request.body(payload).unwrap()).await.unwrap()
}

pub(super) async fn router_fixture(pool: &db::DbPool) -> (String, tokio::task::JoinHandle<()>) {
    let router = http_router(pool);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{address}"), task)
}

pub(super) async fn request(
    base: &str,
    who: &str,
    method: reqwest::Method,
    path: &str,
    data: Option<serde_json::Value>,
) -> (reqwest::StatusCode, Vec<u8>) {
    let client = reqwest::Client::new();
    let mut req = client
        .request(method, format!("{base}{path}"))
        .header(reqwest::header::COOKIE, format!("persona_session={who}"));
    if let Some(data) = data {
        req = req.json(&data);
    }
    let response = req.send().await.unwrap();
    let status = response.status();
    (status, response.bytes().await.unwrap().to_vec())
}

#[tokio::test]
async fn linked_patients_cannot_use_staff_prescription_sync_or_cache_routes() {
    use axum::http::{header, Method, StatusCode};
    use serde_json::{json, Value};

    use crate::schema::audit_log;

    let pool = fixture().await;
    crate::patient_prescription_access_tests::seed_portal_accounts(&pool);
    let app = http_router(&pool);
    crate::patient_prescription_access_tests::link_record(&app, "a", "p").await;

    let portal = dispatch(
        &app,
        Some("portal-a"),
        Method::GET,
        "/api/portal/prescriptions/signed-a",
        None,
    )
    .await;
    assert_eq!(portal.status(), StatusCode::OK);
    assert_eq!(portal.headers()[header::CACHE_CONTROL], "no-store");

    let denials = || {
        audit_log::table
            .filter(audit_log::action.eq("deny_patient_portal_access"))
            .select((audit_log::entity, audit_log::entity_id, audit_log::metadata_json))
            .load::<(String, String, Option<String>)>(&mut *pool.get().unwrap())
            .unwrap()
    };
    let before = denials().len();
    let reads = [
        "/api/patients",
        "/api/patients/p",
        "/api/patients/p/portal-links",
        "/api/prescriptions",
        "/api/prescriptions/signed-a",
        "/api/prescriptions/signed-a/preview",
        "/api/prescriptions/signed-a/pdf",
        "/api/pdf/config",
        "/api/devices",
        "/api/sync/state",
        "/api/sync/events",
    ];
    for path in &reads {
        let response = dispatch(&app, Some("portal-a"), Method::GET, path, None).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "GET {path}");
    }

    let writes = [
        (
            Method::POST,
            "/api/devices/register",
            json!({"deviceId":"portal-device","platform":"desktop"}),
        ),
        (
            Method::PUT,
            "/api/prescriptions/draft-a",
            json!({"expectedRevision":0,"diagnosis":"portal write"}),
        ),
    ];
    let expected = reads.len() + writes.len();
    for (method, path, payload) in writes {
        let response = dispatch(&app, Some("portal-a"), method.clone(), path, Some(payload)).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{method} {path}");
    }
    let audit = denials();
    assert_eq!(audit.len(), before + expected);
    assert!(audit.iter().all(|event| event == &audit[0]), "{audit:?}");
    for (entity, id, metadata) in audit {
        assert_eq!((&entity[..], &id[..]), ("patient_portal", "denied"));
        if let Some(metadata) = metadata {
            for private in ["/api/", "signed-a", "draft-a", "portal-device", "portal write"] {
                assert!(!metadata.contains(private), "denial disclosed {private}: {metadata}");
            }
        }
    }

    let profile = dispatch(&app, Some("portal-a"), Method::GET, "/api/me", None).await;
    assert_eq!(profile.status(), StatusCode::OK);
    let profile: Value = serde_json::from_slice(&body(profile).await).unwrap();
    assert_eq!(profile["accountKind"], "patient");
    assert_eq!(profile["practices"], json!([]));
    for key in ["clinic", "role", "doctor"] {
        assert_eq!(profile[key], Value::Null, "{key}");
    }

    let staff = dispatch(&app, Some("a"), Method::GET, "/api/prescriptions/draft-a", None).await;
    assert_eq!(staff.status(), StatusCode::OK);
    let staff: Value = serde_json::from_slice(&body(staff).await).unwrap();
    assert_eq!(staff["diagnosis"], "private A");
}

#[tokio::test]
async fn pdf_fidelity_missing_pinned_image_is_an_authorized_http_error() {
    use sha2::{Digest, Sha256};
    let pool = fixture().await;
    let document =
        service::prescription_document(&pool, &actor(&pool, "a"), "signed-a".into(), false)
            .await
            .unwrap();
    let mut snapshot = document.issued_snapshot.unwrap();
    let mut template: crate::forms::TemplateDocument =
        serde_json::from_str(&snapshot.doc_json).unwrap();
    template.letterhead.logo_asset_id = Some("fixture-image".into());
    snapshot.doc_json = serde_json::to_string(&template).unwrap();
    snapshot.doc_sha256 = format!("{:x}", Sha256::digest(snapshot.doc_json.as_bytes()));
    snapshot.assets = vec![crate::api::IssuedSnapshotAsset {
        id: "fixture-image".into(),
        sha256: format!("{:x}", Sha256::digest(b"fixture")),
    }];
    pool.get()
        .unwrap()
        .batch_execute("DROP TRIGGER prescriptions_issued_snapshot_immutable")
        .unwrap();
    diesel::sql_query("UPDATE prescriptions SET issued_snapshot = ? WHERE id = 'signed-a'")
        .bind::<diesel::sql_types::Text, _>(serde_json::to_string(&snapshot).unwrap())
        .execute(&mut *pool.get().unwrap())
        .unwrap();
    let (base, server) = router_fixture(&pool).await;
    let (status, body) = request(
        &base,
        "a",
        reqwest::Method::GET,
        "/api/prescriptions/signed-a/pdf",
        None,
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!body.starts_with(b"%PDF-"));
    assert!(String::from_utf8(body)
        .unwrap()
        .contains("imágenes originales"));
    let (status, _) = request(
        &base,
        "b",
        reqwest::Method::GET,
        "/api/prescriptions/signed-a/pdf",
        None,
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::NOT_FOUND);
    let (status, _) = request(
        &base,
        "a",
        reqwest::Method::GET,
        "/api/prescriptions/draft-a/pdf",
        None,
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::UNPROCESSABLE_ENTITY);
    server.abort();
}

#[tokio::test]
async fn pdf_fidelity_incomplete_issued_variables_fail_before_delivery() {
    let pool = fixture().await;
    let mut snapshot =
        service::prescription_document(&pool, &actor(&pool, "a"), "signed-a".into(), false)
            .await
            .unwrap()
            .issued_snapshot
            .unwrap();
    pool.get()
        .unwrap()
        .batch_execute("DROP TRIGGER prescriptions_issued_snapshot_immutable")
        .unwrap();
    let (base, server) = router_fixture(&pool).await;
    snapshot
        .variables
        .iter_mut()
        .find(|(key, _)| key == "patient.name")
        .unwrap()
        .1
        .clear();
    for empty in [false, true] {
        if empty {
            snapshot.variables.clear();
        }
        diesel::sql_query("UPDATE prescriptions SET issued_snapshot = ? WHERE id = 'signed-a'")
            .bind::<diesel::sql_types::Text, _>(serde_json::to_string(&snapshot).unwrap())
            .execute(&mut *pool.get().unwrap())
            .unwrap();
        for suffix in ["pdf", "preview"] {
            let (status, body) = request(
                &base,
                "a",
                reqwest::Method::GET,
                &format!("/api/prescriptions/signed-a/{suffix}"),
                None,
            )
            .await;
            assert_eq!(status, reqwest::StatusCode::UNPROCESSABLE_ENTITY);
            assert!(String::from_utf8(body).unwrap().contains("incompleto"));
        }
    }
    server.abort();
}

#[tokio::test]
async fn pdf_fidelity_overlong_verification_returns_http_errors() {
    let pool = fixture().await;
    diesel::sql_query("UPDATE verification_codes SET code = ? WHERE prescription_id = 'signed-a'")
        .bind::<diesel::sql_types::Text, _>("x".repeat(10000))
        .execute(&mut *pool.get().unwrap())
        .unwrap();
    let (base, server) = router_fixture(&pool).await;
    for suffix in ["pdf", "preview"] {
        let (status, body) = request(
            &base,
            "a",
            reqwest::Method::GET,
            &format!("/api/prescriptions/signed-a/{suffix}"),
            None,
        )
        .await;
        assert_eq!(status, reqwest::StatusCode::UNPROCESSABLE_ENTITY);
        assert!(!body.starts_with(b"%PDF-"));
        let message = String::from_utf8(body).unwrap();
        assert!(message.contains(if suffix == "pdf" {
            "área imprimible"
        } else {
            "verificación"
        }));
    }
    server.abort();
}

#[tokio::test]
async fn pdf_fidelity_authorized_download_keeps_issued_content_after_publication() {
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};

    let pool = fixture().await;
    let code = db::find_verification_code_by_prescription(&mut pool.get().unwrap(), "signed-a")
        .unwrap()
        .unwrap()
        .code;
    let (base, server) = router_fixture(&pool).await;
    let download_text = async || {
        let (status, bytes) = request(
            &base,
            "a",
            Method::GET,
            "/api/prescriptions/signed-a/pdf",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let pdf =
            printpdf::PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
        pdf.pages
            .iter()
            .flat_map(|page| page.extract_text(&pdf.resources))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let original = download_text().await;
    for expected in ["issued A", "Receta No. 000001", code.as_str()] {
        assert!(original.contains(expected), "missing {expected}");
    }

    let mut replacement = crate::forms::TemplateDocument::default();
    replacement.letterhead.clinic_details = "Nueva plantilla sintética".into();
    let (status, version) = request(
        &base,
        "admin",
        Method::POST,
        "/api/templates/t/versions",
        Some(json!({"docJson": serde_json::to_string(&replacement).unwrap()})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let version: Value = serde_json::from_slice(&version).unwrap();
    let (status, _) = request(
        &base,
        "admin",
        Method::POST,
        "/api/templates/t/publish",
        Some(json!({"versionId": version["id"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(download_text().await, original);
    server.abort();
}

#[tokio::test]
async fn router_dispatch_enforces_reads_filters_and_identity_changes() {
    use reqwest::{Method, StatusCode};
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    for (who, visible, hidden) in [
        ("a", "draft-a", "draft-b"),
        ("b", "draft-b", "draft-a"),
        ("n", "draft-b", "foreign"),
        ("admin", "draft-b", "foreign"),
        ("s", "signed-a", "draft-a"),
        ("x", "foreign", "signed-a"),
    ] {
        let (status, text) = request(&base, who, Method::GET, "/api/prescriptions", None).await;
        assert_eq!(status, StatusCode::OK);
        let text = String::from_utf8(text).unwrap();
        assert!(
            text.contains(visible) && !text.contains(hidden),
            "{who}: {text}"
        );
        let (status, _) = request(
            &base,
            who,
            Method::GET,
            &format!("/api/prescriptions/{visible}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, denied) = request(
            &base,
            who,
            Method::GET,
            &format!("/api/prescriptions/{hidden}"),
            None,
        )
        .await;
        let (missing_status, missing) = request(
            &base,
            who,
            Method::GET,
            "/api/prescriptions/not-present",
            None,
        )
        .await;
        assert_eq!((status, denied), (missing_status, missing));
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    for path in [
        "/api/prescriptions?patientId=p&status=draft&date=2026-02",
        "/api/prescriptions?patientId=px",
        "/api/prescriptions?status=voided",
    ] {
        let (status, text) = request(&base, "a", Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK);
        let text = String::from_utf8(text).unwrap();
        assert!(!text.contains("draft-b") && !text.contains("void-b") && !text.contains("foreign"));
    }
    for suffix in ["", "/preview", "/pdf"] {
        let path = format!("/api/prescriptions/draft-b{suffix}");
        let absent = format!("/api/prescriptions/not-present{suffix}");
        let denied = request(&base, "a", Method::GET, &path, None).await;
        let missing = request(&base, "a", Method::GET, &absent, None).await;
        assert_eq!(denied, missing);
        assert_eq!(denied.0, StatusCode::NOT_FOUND);
        assert!(!denied.1.starts_with(b"%PDF-"));
    }
    for who in ["a", "s"] {
        let (status, pdf) = request(
            &base,
            who,
            Method::GET,
            "/api/prescriptions/signed-a/pdf",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(pdf.starts_with(b"%PDF-"));
    }
    let (status, _) = request(&base, "missing", Method::GET, "/api/prescriptions", None).await;
    assert!(!status.is_success());
    let (status, _) = request(
        &base,
        "missing",
        Method::GET,
        "/api/prescriptions/unassigned",
        None,
    )
    .await;
    assert!(!status.is_success());
    {
        let mut conn = pool.get().unwrap();
        conn.batch_execute("UPDATE clinic_members SET role='secretary' WHERE profile_id='a';")
            .unwrap();
    }
    let (status, _) = request(&base, "a", Method::GET, "/api/prescriptions/draft-a", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = request(&base, "a", Method::GET, "/api/prescriptions/void-b", None).await;
    assert_eq!(status, StatusCode::OK);
    server.abort();
}

#[tokio::test]
async fn router_dispatch_rejects_mutations_and_replay_without_changes() {
    use reqwest::Method;
    use serde_json::json;
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    for (method, path, data) in [
        (
            Method::PUT,
            "/api/prescriptions/draft-b",
            Some(json!({"expectedRevision":0,"diagnosis":"forbidden"})),
        ),
        (
            Method::POST,
            "/api/prescriptions/draft-b/items",
            Some(json!({"expectedRevision":0,"itemId":"item-b","medName":"forbidden"})),
        ),
        (
            Method::DELETE,
            "/api/prescriptions/draft-b/items/item-b",
            Some(json!({"expectedRevision":0})),
        ),
        (
            Method::POST,
            "/api/prescriptions/draft-b/items/reorder",
            Some(json!({"expectedRevision":0,"itemIds":["item-b"]})),
        ),
        (
            Method::POST,
            "/api/prescriptions/draft-b/sign",
            Some(json!({"expectedRevision":0,"acknowledgeWarnings":true})),
        ),
        (
            Method::POST,
            "/api/prescriptions/void-b/void",
            Some(json!({"voidReason":"forbidden"})),
        ),
        (
            Method::POST,
            "/api/prescriptions/void-b/supersede",
            Some(
                json!({"clientId":"bad-replacement","expectedRevision":0,"acknowledgeWarnings":true}),
            ),
        ),
        (
            Method::POST,
            "/api/prescriptions",
            Some(
                json!({"patientId":"p","templateVersionId":"v","clientId":"client-b","diagnosis":"forbidden"}),
            ),
        ),
    ] {
        let (status, response) = request(&base, "a", method, path, data).await;
        assert!(!status.is_success(), "{path}");
        let text = String::from_utf8_lossy(&response);
        assert!(
            !text.contains("private B") && !text.contains("medicine") && !text.contains("issued B")
        );
    }
    for who in ["s", "admin", "missing", "x"] {
        for (method, path, data) in [
            (
                Method::PUT,
                "/api/prescriptions/draft-a",
                json!({"expectedRevision":0,"diagnosis":"forbidden"}),
            ),
            (
                Method::POST,
                "/api/prescriptions/draft-a/items",
                json!({"expectedRevision":0,"medName":"forbidden"}),
            ),
            (
                Method::POST,
                "/api/prescriptions/draft-a/sign",
                json!({"expectedRevision":0,"acknowledgeWarnings":true}),
            ),
            (
                Method::POST,
                "/api/prescriptions/signed-a/void",
                json!({"voidReason":"forbidden"}),
            ),
            (
                Method::POST,
                "/api/prescriptions/signed-a/supersede",
                json!({"clientId":"bad-replacement","expectedRevision":0,"acknowledgeWarnings":true}),
            ),
            (
                Method::POST,
                "/api/prescriptions",
                json!({"patientId":"p","templateVersionId":"v","clientId":"client-a"}),
            ),
        ] {
            let (status, _) = request(&base, who, method, path, Some(data)).await;
            assert!(!status.is_success(), "{who}: {path}");
        }
    }
    {
        let mut conn = pool.get().unwrap();
        let draft = db::find_prescription_by_id(&mut conn, "c", "draft-b")
            .unwrap()
            .unwrap();
        assert_eq!(draft.diagnosis.as_deref(), Some("private B"));
        assert_eq!(draft.status, "draft");
        assert_eq!(draft.rx_number, None);
        let item = db::find_prescription_item(&mut conn, "draft-b", "item-b")
            .unwrap()
            .unwrap();
        assert_eq!(item.med_name, "medicine");
        assert_eq!(item.position, 1);
        assert_eq!(
            db::find_prescription_by_id(&mut conn, "c", "void-b")
                .unwrap()
                .unwrap()
                .status,
            "voided"
        );
        assert!(
            db::find_prescription_by_client_id(&mut conn, "c", "bad-replacement")
                .unwrap()
                .is_none()
        );
    }
    server.abort();
}

#[tokio::test]
async fn router_dispatch_supports_nursing_draft_handoff_and_owner_replay() {
    use reqwest::{Method, StatusCode};
    use serde_json::json;
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    let create = json!({"patientId":"p","templateVersionId":"v","clientId":"nursing-new","diagnosis":"nursing draft"});
    let (status, created) = request(
        &base,
        "n",
        Method::POST,
        "/api/prescriptions",
        Some(create.clone()),
    )
    .await;
    assert!(status.is_success());
    let created: serde_json::Value = serde_json::from_slice(&created).unwrap();
    let id = created["id"].as_str().unwrap();
    let path = format!("/api/prescriptions/{id}");
    let (status, _) = request(
        &base,
        "n",
        Method::PUT,
        &path,
        Some(json!({"expectedRevision":0,"diagnosis":"handoff updated"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = request(
        &base,
        "n",
        Method::POST,
        &format!("{path}/items"),
        Some(json!({"expectedRevision":1,"itemId":"handoff-item","medName":"medicine"})),
    )
    .await;
    assert!(status.is_success());
    let (status, _) = request(
        &base,
        "n",
        Method::POST,
        &format!("{path}/items/reorder"),
        Some(json!({"expectedRevision":2,"itemIds":["handoff-item"]})),
    )
    .await;
    assert!(status.is_success());
    let (status, _) = request(
        &base,
        "n",
        Method::DELETE,
        &format!("{path}/items/handoff-item"),
        Some(json!({"expectedRevision":3})),
    )
    .await;
    assert!(status.is_success());
    let (status, _) = request(
        &base,
        "n",
        Method::POST,
        &format!("{path}/items"),
        Some(json!({"expectedRevision":4,"itemId":"handoff-item","medName":"medicine"})),
    )
    .await;
    assert!(status.is_success());
    let (status, _) = request(
        &base,
        "n",
        Method::POST,
        &format!("{path}/sign"),
        Some(json!({"expectedRevision":5,"acknowledgeWarnings":true})),
    )
    .await;
    assert!(!status.is_success());
    let (status, _) = request(
        &base,
        "a",
        Method::POST,
        &format!("{path}/sign"),
        Some(json!({"expectedRevision":5,"acknowledgeWarnings":true})),
    )
    .await;
    assert!(status.is_success());
    let (status, _) = request(
        &base,
        "b",
        Method::POST,
        "/api/prescriptions",
        Some(create.clone()),
    )
    .await;
    assert!(!status.is_success());
    let (status, _) = request(&base, "a", Method::POST, "/api/prescriptions", Some(create)).await;
    assert!(status.is_success());
    let (status, _) = request(&base, "b", Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = request(&base, "s", Method::GET, &format!("{path}/pdf"), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = request(
        &base,
        "n",
        Method::PUT,
        &path,
        Some(json!({"expectedRevision":5,"diagnosis":"forbidden"})),
    )
    .await;
    assert!(!status.is_success());
    let supersede =
        json!({"clientId":"handoff-replacement","expectedRevision":5,"acknowledgeWarnings":true});
    let (status, _) = request(
        &base,
        "b",
        Method::POST,
        &format!("{path}/supersede"),
        Some(supersede.clone()),
    )
    .await;
    assert!(!status.is_success());
    let (status, replacement) = request(
        &base,
        "a",
        Method::POST,
        &format!("{path}/supersede"),
        Some(supersede.clone()),
    )
    .await;
    assert!(status.is_success());
    let (status, replay) = request(
        &base,
        "a",
        Method::POST,
        &format!("{path}/supersede"),
        Some(supersede),
    )
    .await;
    assert!(status.is_success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&replacement).unwrap()["id"],
        serde_json::from_slice::<serde_json::Value>(&replay).unwrap()["id"]
    );
    {
        let mut conn = pool.get().unwrap();
        let saved = db::find_prescription_by_id(&mut conn, "c", id)
            .unwrap()
            .unwrap();
        assert_eq!(saved.doctor_id.as_deref(), Some("da"));
        assert_eq!(saved.status, "superseded");
        assert_eq!(saved.diagnosis.as_deref(), Some("handoff updated"));
    }
    server.abort();
}

#[tokio::test]
async fn sensitive_read_audit_records_only_authorized_access_without_clinical_data() {
    let pool = fixture().await;
    let doctor = actor(&pool, "a");
    service::list_prescriptions(&pool, &doctor, None, None, None)
        .await
        .unwrap();
    service::get_prescription(&pool, &doctor, "draft-a".into())
        .await
        .unwrap();
    service::prescription_document(&pool, &doctor, "signed-a".into(), true)
        .await
        .unwrap();
    assert!(service::get_prescription(&pool, &doctor, "draft-b".into())
        .await
        .is_err());
    let mut conn = pool.get().unwrap();
    let rows = db::list_audit(
        &mut conn,
        "c",
        Some("sensitive_read"),
        Some("prescription"),
        None,
        100,
    )
    .unwrap();
    for id in ["list", "draft-a", "signed-a"] {
        assert!(rows
            .iter()
            .any(|row| row.entity_id == id && row.actor_id.as_deref() == Some("a")));
    }
    assert!(!rows.iter().any(|row| row.entity_id == "draft-b"));
    for row in rows {
        let metadata = row.metadata_json.unwrap_or_default();
        assert!(
            !metadata.contains("private")
                && !metadata.contains("medicine")
                && !metadata.contains("Patient")
        );
    }
}

fn draft_conflict_resolution(expected_revision: i64, operation_id: &str) -> serde_json::Value {
    serde_json::json!({
        "expectedRevision": expected_revision,
        "operationId": operation_id,
        "draft": {
            "diagnosis": "Selected local diagnosis",
            "validity": "Selected validity",
            "recetarioType": "ambulatorio",
            "validityDays": 3,
            "warningSigns": "Selected warnings",
            "instructions": "Selected instructions",
            "items": [
                {"id":"item-b","position":2,"medName":"Retained medication","dose":"2","route":"oral","frequency":"daily","duration":"3 days","quantity":"6","quantityNumber":6,"notes":"Retained notes"},
                {"itemId":"selected-new","position":1,"medName":"Selected medication","dose":null,"route":null,"frequency":null,"duration":null,"quantity":null,"quantityNumber":null,"notes":null}
            ]
        }
    })
}

#[tokio::test]
async fn draft_conflict_all_mutations_compare_revisions_and_retry_original_ack() {
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    let root = "/api/prescriptions/draft-b";
    let mut acknowledged = Vec::new();
    for (index, (method, suffix, data)) in [
        (Method::PUT, "", json!({"expectedRevision":0,"operationId":"header-ack","diagnosis":"First client"})),
        (Method::POST, "/items", json!({"expectedRevision":1,"operationId":"add-ack","itemId":"added","medName":"Added medication"})),
        (Method::POST, "/items", json!({"expectedRevision":2,"operationId":"edit-ack","itemId":"added","medName":"Edited medication","quantityNumber":2})),
        (Method::POST, "/items/reorder", json!({"expectedRevision":3,"operationId":"reorder-ack","itemIds":["added","item-b"]})),
        (Method::DELETE, "/items/item-b", json!({"expectedRevision":4,"operationId":"delete-ack"})),
    ].into_iter().enumerate() {
        let path = format!("{root}{suffix}");
        let (status, bytes) = request(&base, "n", method.clone(), &path, Some(data.clone())).await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
        let saved: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved["revision"], index as i64 + 1);
        acknowledged.push((method, path, data, saved));
    }
    for (method, path, data, saved) in &acknowledged {
        let (status, bytes) = request(&base, "n", method.clone(), path, Some(data.clone())).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), *saved);
    }
    let (status, bytes) = request(
        &base,
        "n",
        Method::PUT,
        root,
        Some(
            json!({"expectedRevision":0,"operationId":"header-ack","diagnosis":"Reused identity"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(serde_json::from_slice::<Value>(&bytes)
        .unwrap()
        .get("current")
        .is_none());
    for (method, suffix, data) in [
        (
            Method::PUT,
            "",
            json!({"expectedRevision":0,"diagnosis":"Stale second client"}),
        ),
        (
            Method::POST,
            "/items",
            json!({"expectedRevision":0,"itemId":"stale-new","medName":"Stale medication"}),
        ),
        (
            Method::POST,
            "/items",
            json!({"expectedRevision":0,"itemId":"added","medName":"Stale update"}),
        ),
        (
            Method::DELETE,
            "/items/added",
            json!({"expectedRevision":0}),
        ),
        (
            Method::POST,
            "/items/reorder",
            json!({"expectedRevision":0,"itemIds":["added"]}),
        ),
    ] {
        let (status, bytes) =
            request(&base, "b", method, &format!("{root}{suffix}"), Some(data)).await;
        assert_eq!(status, StatusCode::CONFLICT);
        let conflict: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(conflict["code"], "draft_conflict");
        assert_eq!(conflict["current"]["revision"], 5);
        assert_eq!(conflict["current"]["diagnosis"], "First client");
        assert_eq!(conflict["current"]["items"].as_array().unwrap().len(), 1);
        assert_eq!(conflict["current"]["items"][0]["id"], "added");
        assert_eq!(
            conflict["current"]["items"][0]["medName"],
            "Edited medication"
        );
    }
    let (status, bytes) = request(&base, "b", Method::GET, root, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        acknowledged.last().unwrap().3
    );
    server.abort();
}

#[tokio::test]
async fn draft_conflict_resolution_is_complete_atomic_and_lost_ack_safe() {
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    let root = "/api/prescriptions/draft-b";
    let endpoint = format!("{root}/draft-resolution");
    let (status, _) = request(
        &base,
        "n",
        Method::POST,
        &format!("{root}/items"),
        Some(json!({"expectedRevision":0,"itemId":"to-delete","medName":"Delete me"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, bytes) = request(
        &base,
        "b",
        Method::PUT,
        &endpoint,
        Some(draft_conflict_resolution(0, "stale-selection")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let conflict: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(conflict["current"]["revision"], 1);
    assert_eq!(conflict["current"]["items"].as_array().unwrap().len(), 2);
    let selected = draft_conflict_resolution(1, "selected-operation");
    let (status, bytes) = request(&base, "b", Method::PUT, &endpoint, Some(selected.clone())).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let saved: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(saved["revision"], 2);
    for (key, value) in selected["draft"].as_object().unwrap() {
        if key != "items" {
            assert_eq!(&saved[key], value, "{key}");
        }
    }
    assert_eq!(saved["items"].as_array().unwrap().len(), 2);
    assert_eq!(saved["items"][0]["id"], "selected-new");
    assert_eq!(saved["items"][1]["id"], "item-b");
    assert_eq!(saved["items"][1]["quantityNumber"], 6);
    assert_eq!(saved["items"][1]["notes"], "Retained notes");
    let (status, _) = request(
        &base,
        "n",
        Method::PUT,
        root,
        Some(json!({"expectedRevision":2,"diagnosis":"Later third-party change"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, replay) = request(&base, "b", Method::PUT, &endpoint, Some(selected)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&replay).unwrap(), saved);
    let (status, bytes) = request(
        &base,
        "b",
        Method::PUT,
        &endpoint,
        Some(draft_conflict_resolution(2, "new-selection")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let current: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(current["current"]["revision"], 3);
    assert_eq!(current["current"]["diagnosis"], "Later third-party change");
    let (status, _) = request(&base, "b", Method::PUT, &endpoint,
        Some(json!({"expectedRevision":3,"operationId":"clear-items","draft":{"diagnosis":null,"validity":null,"recetarioType":"ambulatorio","validityDays":null,"warningSigns":null,"instructions":null,"items":[]}}))).await;
    assert_eq!(status, StatusCode::OK);
    let mut connection = pool.get().unwrap();
    let final_draft = db::find_prescription_by_id(&mut connection, "c", "draft-b")
        .unwrap()
        .unwrap();
    assert_eq!(final_draft.revision, 4);
    assert!(final_draft.diagnosis.is_none());
    assert!(db::list_prescription_items(&mut connection, "draft-b")
        .unwrap()
        .is_empty());
    server.abort();
}

#[tokio::test]
async fn draft_conflict_validation_and_storage_failures_roll_back_every_write() {
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    let root = "/api/prescriptions/draft-b";
    let (_, bytes) = request(&base, "b", Method::GET, root, None).await;
    let original: Value = serde_json::from_slice(&bytes).unwrap();
    for field in [
        "duplicate-id",
        "duplicate-position",
        "missing-position",
        "empty-medication",
        "quantity",
        "foreign-id",
    ] {
        let mut selected = draft_conflict_resolution(0, field);
        match field {
            "duplicate-id" => {
                selected["draft"]["items"][1]["itemId"] = json!("item-b");
            }
            "duplicate-position" => {
                selected["draft"]["items"][0]["position"] = json!(1);
            }
            "missing-position" => {
                selected["draft"]["items"][0]["position"] = json!(3);
            }
            "empty-medication" => {
                selected["draft"]["items"][0]["medName"] = json!(" ");
            }
            "quantity" => {
                selected["draft"]["items"][0]["quantityNumber"] = json!(-1);
            }
            "foreign-id" => {
                pool.get().unwrap().batch_execute("INSERT INTO prescription_items(id,prescription_id,position,med_name,created_at,updated_at) VALUES ('foreign-item','draft-a',1,'Other draft medicine','2026','2026');").unwrap();
                selected["draft"]["items"][1]["itemId"] = json!("foreign-item");
            }
            _ => unreachable!(),
        }
        let (status, _) = request(
            &base,
            "b",
            Method::PUT,
            &format!("{root}/draft-resolution"),
            Some(selected),
        )
        .await;
        assert!(!status.is_success(), "{field}");
        let (_, bytes) = request(&base, "b", Method::GET, root, None).await;
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            original,
            "{field}"
        );
    }
    let (status, _) = request(
        &base,
        "b",
        Method::POST,
        &format!("{root}/items/reorder"),
        Some(json!({"expectedRevision":0,"itemIds":["item-b","item-b"]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    pool.get().unwrap().batch_execute("CREATE TRIGGER fail_draft_ack BEFORE INSERT ON prescription_draft_operations BEGIN SELECT RAISE(ABORT,'ack failure'); END;").unwrap();
    let (status, _) = request(
        &base,
        "b",
        Method::PUT,
        &format!("{root}/draft-resolution"),
        Some(draft_conflict_resolution(0, "failed-ack")),
    )
    .await;
    assert!(!status.is_success());
    let (_, bytes) = request(&base, "b", Method::GET, root, None).await;
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), original);
    let mut connection = pool.get().unwrap();
    assert!(
        db::find_prescription_draft_operation(&mut connection, "draft-b", "b", "failed-ack")
            .unwrap()
            .is_none()
    );
    assert!(
        db::find_prescription_draft_operation(&mut connection, "draft-b", "b", "foreign-id")
            .unwrap()
            .is_none()
    );
    server.abort();
}

#[tokio::test]
async fn draft_conflict_signed_races_preserve_issued_snapshot_number_and_code() {
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    let root = "/api/prescriptions/draft-b";
    let selected = draft_conflict_resolution(0, "before-sign");
    let (status, bytes) = request(
        &base,
        "b",
        Method::PUT,
        &format!("{root}/draft-resolution"),
        Some(selected.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let acknowledged: Value = serde_json::from_slice(&bytes).unwrap();
    let (status, stale) = request(
        &base,
        "b",
        Method::POST,
        &format!("{root}/sign"),
        Some(json!({"expectedRevision":0,"acknowledgeWarnings":true})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        serde_json::from_slice::<Value>(&stale).unwrap()["code"],
        "draft_conflict"
    );
    {
        let mut connection = pool.get().unwrap();
        assert_eq!(
            db::find_rx_counter(&mut connection, "c")
                .unwrap()
                .unwrap()
                .last_rx_number,
            1
        );
    }
    let (status, signed) = request(
        &base,
        "b",
        Method::POST,
        &format!("{root}/sign"),
        Some(json!({"expectedRevision":1,"acknowledgeWarnings":true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let signed: Value = serde_json::from_slice(&signed).unwrap();
    assert_eq!(signed["status"], "signed");
    assert!(signed["issuedSnapshot"].is_object());
    let (status, retry) = request(
        &base,
        "b",
        Method::PUT,
        &format!("{root}/draft-resolution"),
        Some(selected),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&retry).unwrap(),
        acknowledged
    );
    for (method, suffix, data) in [
        (
            Method::PUT,
            "/draft-resolution",
            draft_conflict_resolution(1, "after-sign"),
        ),
        (
            Method::PUT,
            "",
            json!({"expectedRevision":1,"diagnosis":"Overwrite issued"}),
        ),
        (
            Method::POST,
            "/items",
            json!({"expectedRevision":1,"itemId":"issued-overwrite","medName":"Overwrite issued"}),
        ),
        (
            Method::DELETE,
            "/items/item-b",
            json!({"expectedRevision":1}),
        ),
        (
            Method::POST,
            "/items/reorder",
            json!({"expectedRevision":1,"itemIds":["item-b","selected-new"]}),
        ),
    ] {
        let (status, bytes) =
            request(&base, "b", method, &format!("{root}{suffix}"), Some(data)).await;
        assert_eq!(status, StatusCode::CONFLICT);
        let conflict: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(conflict["code"], "draft_conflict");
        assert_eq!(conflict["current"], signed);
    }
    let (status, bytes) = request(&base, "b", Method::GET, root, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), signed);
    for (target, who, suffix, data, expected_status) in [
        (
            root,
            "b",
            "/supersede",
            json!({"clientId":"draft-conflict-replacement","expectedRevision":1,"acknowledgeWarnings":true}),
            "superseded",
        ),
        (
            "/api/prescriptions/signed-a",
            "a",
            "/void",
            json!({"voidReason":"Synthetic cancellation"}),
            "voided",
        ),
    ] {
        let (_, before) = request(&base, who, Method::GET, target, None).await;
        let before: Value = serde_json::from_slice(&before).unwrap();
        let (status, _) = request(
            &base,
            who,
            Method::POST,
            &format!("{target}{suffix}"),
            Some(data),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, bytes) = request(
            &base,
            who,
            Method::PUT,
            &format!("{target}/draft-resolution"),
            Some(draft_conflict_resolution(1, suffix)),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        let conflict: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(conflict["current"]["status"], expected_status);
        assert_eq!(
            conflict["current"]["issuedSnapshot"],
            before["issuedSnapshot"]
        );
        assert_eq!(conflict["current"]["rxNumber"], before["rxNumber"]);
        assert_eq!(
            conflict["current"]["verification"]["code"],
            before["verification"]["code"]
        );
    }
    server.abort();
}

#[tokio::test]
async fn draft_conflict_authorization_precedes_conflict_content_and_replay() {
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    let root = "/api/prescriptions/draft-b";
    let (status, _) = request(&base, "b", Method::PUT, root,
        Some(json!({"expectedRevision":0,"operationId":"private-ack","diagnosis":"Private acknowledged content"}))).await;
    assert_eq!(status, StatusCode::OK);
    for who in ["", "a", "x", "s", "admin", "missing"] {
        for (method, suffix, data) in [
            (
                Method::PUT,
                "/draft-resolution",
                draft_conflict_resolution(0, "private-resolution"),
            ),
            (
                Method::PUT,
                "",
                json!({"expectedRevision":0,"operationId":"private-ack","diagnosis":"Private acknowledged content"}),
            ),
            (
                Method::POST,
                "/items",
                json!({"expectedRevision":0,"medName":"Unauthorized medication"}),
            ),
            (
                Method::DELETE,
                "/items/item-b",
                json!({"expectedRevision":0}),
            ),
            (
                Method::POST,
                "/items/reorder",
                json!({"expectedRevision":0,"itemIds":["item-b"]}),
            ),
        ] {
            let (status, bytes) =
                request(&base, who, method, &format!("{root}{suffix}"), Some(data)).await;
            assert!(!status.is_success(), "{who}: {suffix}");
            assert_ne!(status, StatusCode::CONFLICT, "{who}: {suffix}");
            let error: Value = serde_json::from_slice(&bytes).unwrap();
            assert!(error.get("current").is_none(), "{who}: {suffix}");
            let text = String::from_utf8_lossy(&bytes);
            assert!(!text.contains("Private acknowledged content") && !text.contains("medicine"));
        }
    }
    let (_, bytes) = request(&base, "b", Method::GET, root, None).await;
    let saved: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(saved["revision"], 1);
    assert_eq!(saved["diagnosis"], "Private acknowledged content");
    server.abort();
}

#[tokio::test]
async fn draft_conflict_expected_revision_is_mandatory_and_create_replay_keeps_identity() {
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    let create = json!({"patientId":"p","templateVersionId":"v","clientId":"draft-conflict-create","diagnosis":"Created draft"});
    let (status, bytes) = request(
        &base,
        "b",
        Method::POST,
        "/api/prescriptions",
        Some(create.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let original: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(original["revision"], 0);
    let root = format!("/api/prescriptions/{}", original["id"].as_str().unwrap());
    let (status, bytes) = request(
        &base,
        "b",
        Method::PUT,
        &root,
        Some(json!({"expectedRevision":0,"diagnosis":"Newer draft"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let updated: Value = serde_json::from_slice(&bytes).unwrap();
    let (status, replay) =
        request(&base, "b", Method::POST, "/api/prescriptions", Some(create)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&replay).unwrap(), updated);
    for (method, suffix, data) in [
        (Method::PUT, "", json!({"diagnosis":"Missing revision"})),
        (
            Method::POST,
            "/items",
            json!({"medName":"Missing revision"}),
        ),
        (Method::DELETE, "/items/missing", json!({})),
        (Method::POST, "/items/reorder", json!({"itemIds":[]})),
        (Method::POST, "/sign", json!({"acknowledgeWarnings":true})),
        (
            Method::PUT,
            "/draft-resolution",
            json!({"operationId":"missing-revision","draft":{"items":[]}}),
        ),
    ] {
        let (status, _) = request(&base, "b", method, &format!("{root}{suffix}"), Some(data)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{suffix}");
    }
    let (status, bytes) = request(&base, "b", Method::GET, &root, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), updated);
    server.abort();
}

#[tokio::test]
async fn draft_conflict_acknowledgment_survives_database_reopen_and_later_writes() {
    use serde_json::Value;
    let source = fixture().await;
    let path = std::env::temp_dir().join(format!(
        "persona-draft-conflict-{}.sqlite",
        uuid::Uuid::now_v7()
    ));
    {
        let mut connection = source.get().unwrap();
        diesel::sql_query("VACUUM INTO ?")
            .bind::<diesel::sql_types::Text, _>(path.to_string_lossy().as_ref())
            .execute(&mut *connection)
            .unwrap();
    }
    drop(source);
    let open = || {
        Pool::builder()
            .max_size(1)
            .build(ConnectionManager::<SqliteConnection>::new(
                path.to_string_lossy().into_owned(),
            ))
            .unwrap()
    };
    let pool = open();
    let selected = draft_conflict_resolution(0, "persisted-resolution");
    let author = actor(&pool, "b");
    let response = service::resolve_prescription_draft(
        &pool,
        &author,
        "draft-b".into(),
        serde_json::from_value(selected.clone()).unwrap(),
    )
    .await
    .unwrap();
    let acknowledged = crate::api_server::prescription_detail_json(&response);
    let mut edit = update();
    edit.expected_revision = 1;
    edit.operation_id = Some("persisted-header".into());
    let later = service::update_prescription(&pool, &actor(&pool, "n"), "draft-b".into(), edit)
        .await
        .unwrap();
    assert_eq!(later.prescription.revision, 2);
    drop(pool);
    let pool = open();
    let replay = service::resolve_prescription_draft(
        &pool,
        &actor(&pool, "b"),
        "draft-b".into(),
        serde_json::from_value(selected).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(
        crate::api_server::prescription_detail_json(&replay),
        acknowledged
    );
    let mut edit = update();
    edit.expected_revision = 1;
    edit.operation_id = Some("persisted-header".into());
    let replay = service::update_prescription(&pool, &actor(&pool, "n"), "draft-b".into(), edit)
        .await
        .unwrap();
    assert_eq!(replay.prescription.revision, 2);
    assert_eq!(
        crate::api_server::prescription_detail_json(&replay),
        crate::api_server::prescription_detail_json(&later)
    );
    let current = service::get_prescription(&pool, &actor(&pool, "b"), "draft-b".into())
        .await
        .unwrap();
    let current: Value = crate::api_server::prescription_detail_json(&current);
    assert_eq!(current["revision"], 2);
    assert_eq!(current["diagnosis"], "changed");
    drop(pool);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn draft_conflict_migration_keeps_issued_history_and_initializes_revision() {
    let pool = fixture().await;
    let before = service::get_prescription(&pool, &actor(&pool, "a"), "signed-a".into())
        .await
        .unwrap();
    {
        let mut connection = pool.get().unwrap();
        while connection
            .applied_migrations()
            .unwrap()
            .iter()
            .any(|version| version.to_string() == "20261130000000")
        {
            connection.revert_last_migration(db::MIGRATIONS).unwrap();
        }
        connection.run_pending_migrations(db::MIGRATIONS).unwrap();
    }
    let after = service::get_prescription(&pool, &actor(&pool, "a"), "signed-a".into())
        .await
        .unwrap();
    assert_eq!(after.prescription.revision, 0);
    assert_eq!(
        after.prescription.issued_snapshot,
        before.prescription.issued_snapshot
    );
    assert_eq!(after.prescription.rx_number, before.prescription.rx_number);
    assert_eq!(
        after.verification.unwrap().code,
        before.verification.unwrap().code
    );
    let draft = service::get_prescription(&pool, &actor(&pool, "b"), "draft-b".into())
        .await
        .unwrap();
    assert_eq!(draft.prescription.revision, 0);
    assert_eq!(draft.items[0].id, "item-b");
}

#[tokio::test]
async fn draft_conflict_resolution_receipt_rejects_changed_payload_or_revision() {
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    let endpoint = "/api/prescriptions/draft-b/draft-resolution";
    let selected = draft_conflict_resolution(0, "bound-resolution");
    let (status, bytes) = request(&base, "b", Method::PUT, endpoint, Some(selected.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let acknowledged: Value = serde_json::from_slice(&bytes).unwrap();
    for field in ["revision", "header", "item"] {
        let mut changed = selected.clone();
        match field {
            "revision" => changed["expectedRevision"] = json!(1),
            "header" => changed["draft"]["diagnosis"] = json!("Unrelated local choice"),
            "item" => changed["draft"]["items"][0]["medName"] = json!("Unrelated medication"),
            _ => unreachable!(),
        }
        let (status, bytes) = request(&base, "b", Method::PUT, endpoint, Some(changed)).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(serde_json::from_slice::<Value>(&bytes)
            .unwrap()
            .get("current")
            .is_none());
    }
    let (_, bytes) = request(&base, "b", Method::GET, "/api/prescriptions/draft-b", None).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        acknowledged
    );
    server.abort();
}

#[tokio::test]
async fn online_first_prescriptions_rejects_old_inputs_and_has_no_block_routes() {
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    for (method, path) in [
        (Method::POST, "/api/rx/blocks"),
        (Method::POST, "/api/rx/blocks/retired/burn"),
        (Method::GET, "/api/rx/block-status"),
    ] {
        assert_eq!(
            request(&base, "b", method, path, Some(json!({}))).await.0,
            StatusCode::NOT_FOUND
        );
    }
    let (status, bytes) = request(&base, "b", Method::GET, "/api/sync/state", None).await;
    assert_eq!(status, StatusCode::OK);
    let state: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(state.get("rxBlock").is_none());
    assert!(state["events"].is_array());

    let sign = "/api/prescriptions/draft-b/sign";
    let correction = "/api/prescriptions/signed-a/supersede";
    for (doctor, path, body) in [
        ("b", sign, json!({"acknowledgeWarnings":true})),
        ("b", sign, json!({"expectedRevision":null})),
        (
            "a",
            correction,
            json!({"clientId":"old-client","acknowledgeWarnings":true}),
        ),
        ("a", correction, json!({"expectedRevision":0})),
    ] {
        assert_eq!(
            request(&base, doctor, Method::POST, path, Some(body))
                .await
                .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    for (field, value) in [
        ("rxNumber", json!(700)),
        ("rx_number", json!(700)),
        ("rxBlockId", json!("reserved")),
        ("rx_block_id", json!("reserved")),
        ("issuedSnapshot", json!({"issuedAt":"2026-01-01T00:00:00Z"})),
        ("issued_snapshot", Value::Null),
        ("newPrescriptionId", json!("client-selected")),
    ] {
        for (doctor, path, mut body) in [
            (
                "b",
                sign,
                json!({"expectedRevision":0,"acknowledgeWarnings":true}),
            ),
            (
                "a",
                correction,
                json!({"clientId":"old-client","expectedRevision":0,"acknowledgeWarnings":true}),
            ),
        ] {
            body[field] = value.clone();
            assert_eq!(
                request(&base, doctor, Method::POST, path, Some(body))
                    .await
                    .0,
                StatusCode::UNPROCESSABLE_ENTITY,
                "{field}"
            );
        }
    }
    let (status, bytes) = request(
        &base,
        "b",
        Method::GET,
        "/api/prescriptions/draft-b/preview",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let preview: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(preview["issuedAt"], "");
    assert!(preview.get("provisional").is_none());
    assert!(
        preview["rxNumber"].is_null()
            && preview["verificationCode"].is_null()
            && preview["qrDataUrl"].is_null()
    );
    assert_eq!(
        request(
            &base,
            "b",
            Method::GET,
            "/api/prescriptions/draft-b/pdf",
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (_, after_read) = request(&base, "b", Method::GET, "/api/sync/state", None).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&after_read).unwrap()["cursor"],
        state["cursor"]
    );

    let update = json!({"expectedRevision":0,"diagnosis":"Synthetic draft edit"});
    assert_eq!(
        request(
            &base,
            "b",
            Method::PUT,
            "/api/prescriptions/draft-b",
            Some(update)
        )
        .await
        .0,
        StatusCode::OK
    );
    let (_, after_edit) = request(&base, "b", Method::GET, "/api/sync/state", None).await;
    assert!(
        serde_json::from_slice::<Value>(&after_edit).unwrap()["cursor"]
            .as_i64()
            .unwrap()
            > state["cursor"].as_i64().unwrap()
    );
    for (who, revision) in [("a", 1), ("n", 1), ("x", 1), ("b", 0)] {
        let (status, _) = request(
            &base,
            who,
            Method::POST,
            sign,
            Some(json!({"expectedRevision":revision,"acknowledgeWarnings":true})),
        )
        .await;
        assert!(!status.is_success(), "{who} at revision {revision}");
    }
    {
        let mut conn = pool.get().unwrap();
        let draft = db::find_prescription_by_id(&mut conn, "c", "draft-b")
            .unwrap()
            .unwrap();
        assert!(
            draft.issued_snapshot.is_none()
                && draft.rx_number.is_none()
                && draft.signed_at.is_none()
        );
        assert!(
            db::find_verification_code_by_prescription(&mut conn, "draft-b")
                .unwrap()
                .is_none()
        );
        assert_eq!(
            db::find_rx_counter(&mut conn, "c")
                .unwrap()
                .unwrap()
                .last_rx_number,
            1
        );
        assert_eq!(
            crate::schema::audit_log::table
                .filter(crate::schema::audit_log::action.eq("sign_prescription"))
                .count()
                .get_result::<i64>(&mut *conn)
                .unwrap(),
            1
        );
        let version = db::find_template_version_by_id(&mut conn, "v")
            .unwrap()
            .unwrap();
        let mut document = crate::forms::parse_document(&version.doc_json).unwrap();
        document.letterhead.doctor_details = "{{unknown.variable}}".to_owned();
        diesel::sql_query("UPDATE template_versions SET doc_json=? WHERE id='v'")
            .bind::<diesel::sql_types::Text, _>(serde_json::to_string(&document).unwrap())
            .execute(&mut *conn)
            .unwrap();
    }
    let (status, bytes) = request(
        &base,
        "b",
        Method::POST,
        sign,
        Some(json!({"expectedRevision":1,"acknowledgeWarnings":false})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["code"],
        "unacknowledged_warnings"
    );

    let earliest = crate::auth_server::now();
    let (status, bytes) = request(
        &base,
        "b",
        Method::POST,
        sign,
        Some(json!({"expectedRevision":1,"acknowledgeWarnings":true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let issued: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(issued["rxNumber"], 2);
    assert!(issued.get("rxBlockId").is_none());
    assert!(issued["issuedSnapshot"].get("rxBlockId").is_none());
    assert_eq!(issued["issuedSnapshot"]["issuedAt"], issued["signedAt"]);
    let signed_at = issued["signedAt"].as_str().unwrap();
    assert!(earliest.as_str() <= signed_at && signed_at <= crate::auth_server::now().as_str());
    pool.get()
        .unwrap()
        .batch_execute("UPDATE devices SET revoked_at='2026' WHERE id='device-b';")
        .unwrap();
    assert_eq!(
        request(
            &base,
            "b",
            Method::POST,
            sign,
            Some(json!({"expectedRevision":1,"acknowledgeWarnings":true}))
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    server.abort();
}

pub(super) fn prepare_other_draft(pool: &db::DbPool) {
    pool.get().unwrap().batch_execute("
        INSERT INTO templates(id,owner_type,owner_id,name,status,created_at,updated_at)
            VALUES ('tx','clinic','other','Template','published','2026','2026');
        INSERT INTO template_versions(id,template_id,version_no,doc_json,variables_spec,status,created_at,updated_at)
            SELECT 'vx','tx',version_no,doc_json,variables_spec,status,created_at,updated_at FROM template_versions WHERE id='v';
        UPDATE prescriptions SET status='draft',template_version_id='vx' WHERE id='foreign';
    ").unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn online_first_prescriptions_concurrent_issues_and_duplicate_submissions() {
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};
    struct TestDb(std::path::PathBuf);
    impl Drop for TestDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let file = TestDb(std::env::temp_dir().join(format!(
        "persona-online-first-{}.sqlite",
        uuid::Uuid::now_v7()
    )));
    let pool = fixture_with_pool(
        Pool::builder()
            .max_size(4)
            .connection_customizer(Box::new(db::ConnectionPragmas))
            .build(ConnectionManager::<SqliteConnection>::new(
                file.0.to_str().unwrap(),
            ))
            .unwrap(),
    )
    .await;
    prepare_other_draft(&pool);
    let (base, server) = router_fixture(&pool).await;
    let issue = |doctor, path| {
        request(
            &base,
            doctor,
            Method::POST,
            path,
            Some(json!({"expectedRevision":0,"acknowledgeWarnings":true})),
        )
    };
    let (a, b, replay, independent) = tokio::join!(
        issue("a", "/api/prescriptions/draft-a/sign"),
        issue("b", "/api/prescriptions/draft-b/sign"),
        issue("a", "/api/prescriptions/draft-a/sign"),
        issue("x", "/api/prescriptions/foreign/sign"),
    );
    let decode = |(status, bytes): (StatusCode, Vec<u8>)| {
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        serde_json::from_slice::<Value>(&bytes).unwrap()
    };
    let (a, b, replay, independent) = (decode(a), decode(b), decode(replay), decode(independent));
    assert_eq!(a, replay);
    let mut numbers = [
        a["rxNumber"].as_i64().unwrap(),
        b["rxNumber"].as_i64().unwrap(),
    ];
    numbers.sort_unstable();
    assert_eq!(numbers, [2, 3]);
    assert_eq!(independent["rxNumber"], 1);
    assert_ne!(a["verification"]["code"], b["verification"]["code"]);
    assert_ne!(
        independent["verification"]["code"],
        a["verification"]["code"]
    );
    let mut conn = pool.get().unwrap();
    let audit = crate::schema::audit_log::table
        .filter(crate::schema::audit_log::action.eq("sign_prescription"))
        .count()
        .get_result::<i64>(&mut *conn)
        .unwrap();
    assert_eq!(audit, 4);
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn online_first_prescriptions_recovers_after_committed_response_is_lost() {
    use axum::body::Body;
    use axum::extract::Request;
    use axum::middleware::{from_fn, Next};
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};

    let pool = fixture().await;
    let router = crate::api_server::router(state(&pool)).layer(from_fn(
        |request: Request, next: Next| async move {
            let drop_body = request.headers().contains_key("x-test-drop-response");
            let response = next.run(request).await;
            if drop_body && response.status().is_success() {
                let (parts, _) = response.into_parts();
                let body = tokio_stream::iter([Err::<axum::body::Bytes, _>(
                    std::io::Error::other("synthetic lost response"),
                )]);
                return axum::response::Response::from_parts(parts, Body::from_stream(body));
            }
            response
        },
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    for (path, input, number) in [
        (
            "/api/prescriptions/draft-a/sign",
            json!({"expectedRevision":0,"acknowledgeWarnings":true}),
            2,
        ),
        (
            "/api/prescriptions/signed-a/supersede",
            json!({"expectedRevision":0,"acknowledgeWarnings":true,"clientId":"retry-after-loss"}),
            3,
        ),
    ] {
        let dropped = reqwest::Client::new()
            .post(format!("{base}{path}"))
            .header(reqwest::header::COOKIE, "persona_session=a")
            .header("x-test-drop-response", "1")
            .json(&input);
        assert!(matches!(
            crate::http::send_typed(dropped).await,
            Err(crate::http::RequestError::Network(_))
        ));
        let (id, code) = {
            let mut conn = pool.get().unwrap();
            let committed = if number == 2 {
                db::find_prescription_by_id(&mut conn, "c", "draft-a")
                    .unwrap()
                    .unwrap()
            } else {
                db::find_prescription_by_client_id(&mut conn, "c", "retry-after-loss")
                    .unwrap()
                    .unwrap()
            };
            assert_eq!(committed.rx_number, Some(number));
            let code = db::find_verification_code_by_prescription(&mut conn, &committed.id)
                .unwrap()
                .unwrap()
                .code;
            (committed.id, code)
        };
        let (status, bytes) = request(&base, "a", Method::POST, path, Some(input.clone())).await;
        assert_eq!(status, StatusCode::OK);
        let issued: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(issued["rxNumber"], number);
        assert_eq!(issued["id"], id);
        assert_eq!(issued["verification"]["code"], code);
        assert_eq!(
            request(&base, "a", Method::POST, path, Some(input)).await,
            (status, bytes)
        );
    }
    let mut conn = pool.get().unwrap();
    assert_eq!(
        db::find_rx_counter(&mut conn, "c")
            .unwrap()
            .unwrap()
            .last_rx_number,
        3
    );
    assert_eq!(
        crate::schema::verification_codes::table
            .count()
            .get_result::<i64>(&mut *conn)
            .unwrap(),
        3
    );
    server.abort();
}

#[tokio::test]
async fn online_first_prescriptions_correction_replays_and_lifecycle_failures_roll_back() {
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    let root = "/api/prescriptions/signed-a";
    let correction = "/api/prescriptions/signed-a/supersede";
    let void = "/api/prescriptions/signed-a/void";
    let payload = json!({"clientId":"correction-key","expectedRevision":0,"acknowledgeWarnings":true,"diagnosis":"Corrected synthetic diagnosis"});
    let (_, bytes) = request(&base, "a", Method::GET, root, None).await;
    let before: Value = serde_json::from_slice(&bytes).unwrap();
    pool.get()
        .unwrap()
        .batch_execute(
            "
        CREATE TRIGGER fail_lifecycle_audit BEFORE INSERT ON audit_log
        WHEN NEW.action IN ('supersede_prescription','void_prescription')
        BEGIN SELECT RAISE(ABORT,'synthetic lifecycle failure'); END;
    ",
        )
        .unwrap();
    assert_eq!(
        request(&base, "a", Method::POST, correction, Some(payload.clone()))
            .await
            .0,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        request(
            &base,
            "a",
            Method::POST,
            void,
            Some(json!({"voidReason":"Synthetic"}))
        )
        .await
        .0,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let (_, bytes) = request(&base, "a", Method::GET, root, None).await;
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), before);
    {
        let mut conn = pool.get().unwrap();
        assert_eq!(
            db::find_rx_counter(&mut conn, "c")
                .unwrap()
                .unwrap()
                .last_rx_number,
            1
        );
        assert!(
            db::find_prescription_by_client_id(&mut conn, "c", "correction-key")
                .unwrap()
                .is_none()
        );
        assert_eq!(
            crate::schema::verification_codes::table
                .count()
                .get_result::<i64>(&mut *conn)
                .unwrap(),
            1
        );
        conn.batch_execute("DROP TRIGGER fail_lifecycle_audit;")
            .unwrap();
    }
    let mut stale = payload.clone();
    stale["expectedRevision"] = json!(1);
    let (status, bytes) = request(&base, "a", Method::POST, correction, Some(stale)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["code"],
        "draft_conflict"
    );
    let (status, bytes) =
        request(&base, "a", Method::POST, correction, Some(payload.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let replacement: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(replacement["rxNumber"], 2);
    assert_eq!(replacement["diagnosis"], "Corrected synthetic diagnosis");
    assert_eq!(replacement["supersedesId"], "signed-a");
    let mut different = payload.clone();
    different["diagnosis"] = json!("Do not replace the committed correction");
    assert_eq!(
        request(&base, "a", Method::POST, correction, Some(different))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (status, bytes) = request(&base, "a", Method::POST, correction, Some(payload)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        replacement
    );
    for (issued, expected) in [(&before, "superseded"), (&replacement, "valid")] {
        let code = issued["verification"]["code"].as_str().unwrap();
        let public = service::verify_code(&pool, code).await.unwrap();
        assert_eq!(public.status, expected);
        assert_eq!(
            public.rx_number,
            issued["rxNumber"].as_i64().map(|number| number as i32)
        );
    }
    let replacement_void = format!(
        "/api/prescriptions/{}/void",
        replacement["id"].as_str().unwrap()
    );
    assert_eq!(
        request(
            &base,
            "a",
            Method::POST,
            &replacement_void,
            Some(json!({"voidReason":"Synthetic"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let code = replacement["verification"]["code"].as_str().unwrap();
    assert_eq!(
        service::verify_code(&pool, code).await.unwrap().status,
        "voided"
    );
    let (status, bytes) = request(
        &base,
        "a",
        Method::POST,
        "/api/prescriptions/draft-a/sign",
        Some(json!({"expectedRevision":0,"acknowledgeWarnings":true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["rxNumber"],
        3
    );
    server.abort();
}

#[tokio::test]
async fn draft_conflict_create_preserves_explicit_local_uuid_and_rejects_identity_reuse() {
    use reqwest::{Method, StatusCode};
    use serde_json::{json, Value};
    let pool = fixture().await;
    let (base, server) = router_fixture(&pool).await;
    let local_id = uuid::Uuid::now_v7().to_string();
    let create = json!({"prescriptionId":local_id,"clientId":local_id,"patientId":"p","templateVersionId":"v","diagnosis":"Local create"});
    let (status, bytes) = request(
        &base,
        "b",
        Method::POST,
        "/api/prescriptions",
        Some(create.clone()),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let created: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(created["id"], local_id);
    assert_eq!(created["clientId"], local_id);
    assert_eq!(created["revision"], 0);
    let path = format!("/api/prescriptions/{local_id}");
    let (status, bytes) = request(&base, "b", Method::POST, &format!("{path}/items"),
        Some(json!({"expectedRevision":0,"itemId":"local-create-item","medName":"Queued dependent medication"}))).await;
    assert_eq!(status, StatusCode::OK);
    let mutated: Value = serde_json::from_slice(&bytes).unwrap();
    let (status, bytes) = request(
        &base,
        "b",
        Method::POST,
        "/api/prescriptions",
        Some(create.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), mutated);
    let mut mismatched = create.clone();
    mismatched["prescriptionId"] = json!(uuid::Uuid::now_v7().to_string());
    let (status, bytes) = request(
        &base,
        "b",
        Method::POST,
        "/api/prescriptions",
        Some(mismatched),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let mismatch: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(mismatch["code"], "draft_conflict");
    assert_eq!(mismatch["current"], mutated);
    let mut collision = create.clone();
    collision["clientId"] = json!("different-creation");
    for who in ["a", "b", "x"] {
        let (status, bytes) = request(
            &base,
            who,
            Method::POST,
            "/api/prescriptions",
            Some(collision.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        let error: Value = serde_json::from_slice(&bytes).unwrap();
        assert!(error.get("current").is_none());
        assert!(!String::from_utf8_lossy(&bytes).contains("Local create"));
    }
    let (status, bytes) =
        request(&base, "a", Method::POST, "/api/prescriptions", Some(create)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!String::from_utf8_lossy(&bytes).contains("Local create"));
    for invalid in ["not-a-uuid".to_owned(), uuid::Uuid::new_v4().to_string()] {
        let (status, _) = request(&base, "b", Method::POST, "/api/prescriptions",
            Some(json!({"prescriptionId":invalid,"clientId":invalid,"patientId":"p","templateVersionId":"v"}))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let online_client_id = uuid::Uuid::now_v7().to_string();
    let online = json!({"clientId":online_client_id,"patientId":"p","templateVersionId":"v"});
    let (status, bytes) = request(
        &base,
        "b",
        Method::POST,
        "/api/prescriptions",
        Some(online.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let generated: Value = serde_json::from_slice(&bytes).unwrap();
    assert_ne!(generated["id"], online_client_id);
    assert_eq!(generated["clientId"], online_client_id);
    let (status, bytes) =
        request(&base, "b", Method::POST, "/api/prescriptions", Some(online)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), generated);
    server.abort();
}

#[tokio::test]
async fn shared_prescription_creation_rechecks_approval_on_replay_but_issued_snapshot_stays_readable() {
    use axum::http::{Method, StatusCode};
    use serde_json::{json, Value};

    use crate::approved_template_sharing_tests::{
        doctor_template, install_private_assets, publish, PRIVATE_ASSET,
    };

    let pool = fixture().await;
    let app = http_router(&pool);
    let author = actor(&pool, "a");
    let admin = actor(&pool, "admin");
    let outsider = actor(&pool, "x");
    install_private_assets(&pool);
    let template = doctor_template(&pool, &author, "prescription-shared-template").await;
    let first = publish(&pool, &author, &template, "Issued fixture letterhead", Some(PRIVATE_ASSET)).await;
    let foreign_template = doctor_template(&pool, &outsider, "prescription-foreign-template").await;
    let foreign = publish(&pool, &outsider, &foreign_template, "Foreign author letterhead", None).await;
    let share = crate::template_sharing::submit_template_share(&pool, &author, first.id.clone()).await.unwrap();
    let create_path = "/api/prescriptions";
    let payload = json!({"patientId":"p", "templateVersionId":first.id, "clientId":"shared-rx", "diagnosis":"Synthetic shared issue"});

    for (who, data) in [
        ("b", payload.clone()),
        ("b", json!({"patientId":"p", "templateVersionId":foreign.id,"clientId":"foreign-rx"})),
        ("x", json!({"patientId":"px", "templateVersionId":first.id,"clientId":"foreign-rx"})),
    ] {
        let denied = dispatch(&app, Some(who), Method::POST, create_path, Some(data)).await;
        assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    }
    let forged_replay = dispatch(
        &app, Some("b"), Method::POST, create_path,
        Some(json!({"patientId":"p", "templateVersionId":first.id,"clientId":"client-b"})),
    ).await;
    assert_eq!(forged_replay.status(), StatusCode::CONFLICT);
    assert!(!String::from_utf8_lossy(&body(forged_replay).await).contains("private B"));

    let mut owner_payload = payload.clone();
    owner_payload["clientId"] = json!("owner-without-approval");
    let owner = dispatch(&app, Some("a"), Method::POST, create_path, Some(owner_payload)).await;
    assert_eq!(owner.status(), StatusCode::OK);

    crate::template_sharing::transition_template_share(&pool, &admin, share.id.clone(), "approve".into()).await.unwrap();
    let later = publish(&pool, &author, &template, "Unapproved replacement letterhead", None).await;
    let mut later_payload = payload.clone();
    later_payload["templateVersionId"] = json!(later.id);
    let mut nursing_payload = payload.clone();
    nursing_payload["clientId"] = json!("nursing-not-allowed");
    for (who, data) in [("b", later_payload.clone()), ("n", nursing_payload)] {
        let denied = dispatch(&app, Some(who), Method::POST, create_path, Some(data)).await;
        assert!(matches!(denied.status(), StatusCode::FORBIDDEN | StatusCode::NOT_FOUND));
    }
    let nursing_master = dispatch(
        &app, Some("n"), Method::POST, create_path,
        Some(json!({"patientId":"p", "templateVersionId":"v", "clientId":"nursing-master-still-allowed"})),
    ).await;
    assert_eq!(nursing_master.status(), StatusCode::OK);

    let created = dispatch(&app, Some("b"), Method::POST, create_path, Some(payload.clone())).await;
    assert_eq!(created.status(), StatusCode::OK);
    let created: Value = serde_json::from_slice(&body(created).await).unwrap();
    assert_eq!(created["templateVersionId"], first.id);
    let replay = dispatch(&app, Some("b"), Method::POST, create_path, Some(payload.clone())).await;
    assert_eq!(replay.status(), StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&body(replay).await).unwrap(), created);
    let forged = dispatch(&app, Some("b"), Method::POST, create_path, Some(later_payload)).await;
    assert!(matches!(forged.status(), StatusCode::NOT_FOUND | StatusCode::CONFLICT));
    let identity_replay = dispatch(&app, Some("a"), Method::POST, create_path, Some(payload.clone())).await;
    assert_eq!(identity_replay.status(), StatusCode::NOT_FOUND);

    let mut draft_payload = payload.clone();
    draft_payload["clientId"] = json!("shared-draft-rx");
    let draft = dispatch(&app, Some("b"), Method::POST, create_path, Some(draft_payload.clone())).await;
    assert_eq!(draft.status(), StatusCode::OK);
    let draft: Value = serde_json::from_slice(&body(draft).await).unwrap();
    let id = created["id"].as_str().unwrap();
    let path = format!("/api/prescriptions/{id}");
    let signed = dispatch(
        &app, Some("b"), Method::POST, &format!("{path}/sign"),
        Some(json!({"expectedRevision":0,"acknowledgeWarnings":true})),
    ).await;
    assert_eq!(signed.status(), StatusCode::OK);
    let signed: Value = serde_json::from_slice(&body(signed).await).unwrap();
    assert_eq!(signed["templateVersionId"], first.id);
    let snapshot = &signed["issuedSnapshot"];
    assert!(snapshot.is_object());
    assert!(snapshot.to_string().contains("Issued fixture letterhead"));
    assert!(snapshot.to_string().contains(PRIVATE_ASSET));
    let prescriber = actor(&pool, "b");
    let issued = service::prescription_document(&pool, &prescriber, id.into(), false).await.unwrap();
    assert_eq!(issued.asset_ids, vec![PRIVATE_ASSET.to_owned()]);

    crate::template_sharing::transition_template_share(&pool, &admin, share.id, "revoke".into()).await.unwrap();
    let mut new_payload = payload.clone();
    new_payload["clientId"] = json!("new-after-revoke");
    for data in [draft_payload, new_payload] {
        let denied = dispatch(&app, Some("b"), Method::POST, create_path, Some(data)).await;
        assert!(matches!(denied.status(), StatusCode::FORBIDDEN | StatusCode::NOT_FOUND));
        assert!(!String::from_utf8_lossy(&body(denied).await).contains("Synthetic shared issue"));
    }
    for who in ["b", "n"] {
        let read = dispatch(&app, Some(who), Method::GET, &path, None).await;
        assert_eq!(read.status(), StatusCode::OK);
        let read: Value = serde_json::from_slice(&body(read).await).unwrap();
        assert_eq!(read["templateVersionId"], first.id);
        assert_eq!(read["issuedSnapshot"], *snapshot);
    }
    let replay = dispatch(&app, Some("b"), Method::POST, create_path, Some(payload)).await;
    assert_eq!(replay.status(), StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&body(replay).await).unwrap()["issuedSnapshot"], *snapshot);
    let draft_id = draft["id"].as_str().unwrap();
    let attempt_to_issue = dispatch(
        &app, Some("b"), Method::POST, &format!("/api/prescriptions/{draft_id}/sign"),
        Some(json!({"expectedRevision":0,"acknowledgeWarnings":true})),
    ).await;
    assert!(matches!(attempt_to_issue.status(), StatusCode::FORBIDDEN | StatusCode::NOT_FOUND));
    let after = service::prescription_document(&pool, &prescriber, id.into(), false).await.unwrap();
    assert_eq!(after.issued_snapshot, issued.issued_snapshot);
    assert_eq!(after.asset_ids, issued.asset_ids);
    assert_eq!(after.doc_json, issued.doc_json);
    for who in ["a", "x"] {
        let denied = dispatch(&app, Some(who), Method::GET, &path, None).await;
        assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    }
    let mut conn = pool.get().unwrap();
    assert_eq!(db::list_template_version_asset_ids(&mut conn, &first.id).unwrap(), vec![PRIVATE_ASSET.to_owned()]);
    for (clinic, client) in [("c", "new-after-revoke"), ("c", "nursing-not-allowed"), ("c", "foreign-rx"), ("other", "foreign-rx")] {
        assert!(db::find_prescription_by_client_id(&mut conn, clinic, client).unwrap().is_none());
    }
}
