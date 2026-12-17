use axum::http::{header, Method, StatusCode};
use axum::Router;
use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sql_types::Text;
use serde_json::{json, Value};

use crate::mfa_enforcement_tests::{app, call, count, fixture, seed_legacy, sign_in, state, Reply};

const PATIENT: &str = "patient@example.invalid";
const DOCTOR: &str = "doctor@example.invalid";
const CLINIC: &str = "clinic@example.invalid";

fn payload(kind: &str, email: &str) -> Value {
    let details = match kind {
        "patient" => json!({"cedula":" 0000000001 ", "birth_date":" 2000-02-29 "}),
        "solo_doctor" => {
            json!({"cedula":" 0000000002 ", "medical_license_number":" SYN-1 ", "specialty":" Medicina familiar "})
        }
        "clinic" => {
            json!({"clinic_legal_name":" Clínica sintética ", "clinic_id":" SYN-C ", "address":" Quito "})
        }
        _ => unreachable!(),
    };
    let mut body = json!({"kind":kind, "name":" Synthetic ", "email":email, "password":"CorrectHorse9", "phone":" +593 2 555 0100 "});
    body.as_object_mut()
        .unwrap()
        .extend(details.as_object().unwrap().clone());
    body
}

async fn signup(app: &Router, body: Value) -> Reply {
    call(app, Method::POST, "/api/auth/sign-up", Some(body), None).await
}

async fn get(app: &Router, path: &str, token: &str) -> Reply {
    call(app, Method::GET, path, None, Some(token)).await
}

fn token(reply: &Reply) -> &str {
    reply.token.as_deref().expect("missing session cookie")
}

fn assert_no_resources(pool: &crate::db::DbPool) {
    for table in [
        "users",
        "profiles",
        "clinics",
        "clinic_members",
        "doctors",
        "sessions",
        "audit_log",
    ] {
        assert_eq!(
            count(pool, &format!("SELECT COUNT(*) AS count FROM {table}")),
            0,
            "{table}"
        );
    }
}

#[tokio::test]
async fn contracts_and_password_only_sessions() {
    let fixture = fixture();
    let mut state = state(&fixture);
    state.cookie_secure = true;
    let app = app(state);
    for (kind, email, role, owner) in [
        ("patient", PATIENT, Value::Null, false),
        ("solo_doctor", DOCTOR, json!("doctor"), true),
        ("clinic", CLINIC, json!("administrator"), false),
    ] {
        let reply = signup(&app, payload(kind, &format!(" {} ", email.to_uppercase()))).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        let id = reply.body["user"]["id"].as_str().unwrap();
        assert!(uuid::Uuid::parse_str(id).is_ok());
        assert_eq!(
            reply.body,
            json!({"user":{"id":id,"name":"Synthetic","email":email},"kind":kind,"mfa_enrollment_optional":true})
        );
        assert_eq!(reply.headers[header::CACHE_CONTROL], "no-store");
        let cookie = reply.headers[header::SET_COOKIE].to_str().unwrap();
        for attribute in ["HttpOnly", "Secure", "SameSite=Lax", "Path=/"] {
            assert!(cookie.split(';').any(|part| part.trim() == attribute));
        }
        let session = get(&app, "/api/auth/get-session", token(&reply)).await;
        assert_eq!(session.body["session"]["assurance"], "password_only");
        let me = get(&app, "/api/me", token(&reply)).await;
        assert_eq!(me.body["accountKind"], kind);
        assert_eq!(me.body["soloOwner"], owner);
        assert_eq!(me.body["role"], role);
        assert_eq!(me.body["doctor"].is_object(), owner);
        assert_eq!(
            me.body["practices"].as_array().unwrap().len(),
            usize::from(kind != "patient")
        );
    }
    for query in [
        "SELECT COUNT(*) AS count FROM profiles WHERE account_kind='patient' AND national_id='0000000001' AND birth_date='2000-02-29' AND phone='+593 2 555 0100' AND identity_status='unverified'",
        "SELECT COUNT(*) AS count FROM doctors WHERE national_id='0000000002' AND license_no='SYN-1' AND specialty='Medicina familiar' AND identity_status='unverified' AND license_status='unverified'",
        "SELECT COUNT(*) AS count FROM clinics WHERE legal_identifier='SYN-C' AND identifier_status='unverified' AND name='Clínica sintética' AND address='Quito' AND phone='+593 2 555 0100'",
    ] {
        assert_eq!(count(&fixture.pool, query), 1);
    }
}

#[tokio::test]
async fn solo_owner_can_administer_and_prescribe_but_clinic_administrator_cannot_prescribe() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let doctor = signup(&app, payload("solo_doctor", DOCTOR)).await;
    let clinic = signup(&app, payload("clinic", CLINIC)).await;
    let doctor_token = token(&doctor);
    let clinic_token = token(&clinic);
    let updated = call(
        &app,
        Method::PUT,
        "/api/clinic",
        Some(json!({"name":"Consultorio sintético"})),
        Some(doctor_token),
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);
    assert_eq!(updated.body["name"], "Consultorio sintético");
    let me = get(&app, "/api/me", doctor_token).await;
    let clinic_id = me.body["clinic"]["id"].as_str().unwrap();
    {
        let mut connection = fixture.pool.get().unwrap();
        for table in ["patients", "templates"] {
            let sql = if table == "patients" {
                "INSERT INTO patients(id,clinic_id,full_name,created_at,updated_at) VALUES ('p',?,'Synthetic','2026','2026')"
            } else {
                "INSERT INTO templates(id,owner_type,owner_id,name,status,created_at,updated_at) VALUES ('t','clinic',?,'Synthetic','published','2026','2026')"
            };
            diesel::sql_query(sql)
                .bind::<Text, _>(clinic_id)
                .execute(&mut *connection)
                .unwrap();
        }
        diesel::sql_query("INSERT INTO template_versions(id,template_id,version_no,doc_json,variables_spec,status,created_at,updated_at) VALUES ('v','t',1,?,'[]','published','2026','2026')")
            .bind::<Text, _>(crate::forms::default_document_json()).execute(&mut *connection).unwrap();
        connection
            .batch_execute("UPDATE templates SET current_version_id='v' WHERE id='t'")
            .unwrap();
    }
    let body = json!({"patientId":"p","templateVersionId":"v","clientId":"synthetic-draft","diagnosis":"Synthetic"});
    let denied = call(
        &app,
        Method::POST,
        "/api/prescriptions",
        Some(body.clone()),
        Some(clinic_token),
    )
    .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN, "{}", denied.body);
    let draft = call(
        &app,
        Method::POST,
        "/api/prescriptions",
        Some(body),
        Some(doctor_token),
    )
    .await;
    assert!(draft.status.is_success(), "{}", draft.body);
    let id = draft.body["id"].as_str().unwrap();
    let path = format!("/api/prescriptions/{id}/sign");
    let body = json!({"expectedRevision":0,"acknowledgeWarnings":true});
    assert_eq!(
        call(
            &app,
            Method::POST,
            &path,
            Some(body.clone()),
            Some(clinic_token)
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
    let signed = call(&app, Method::POST, &path, Some(body), Some(doctor_token)).await;
    assert_eq!(signed.status, StatusCode::OK, "{}", signed.body);
    assert_eq!(signed.body["status"], "signed");
}

#[tokio::test]
async fn matching_demographics_never_link_patient_or_grant_staff_access() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let clinic = signup(&app, payload("clinic", CLINIC)).await;
    let me = get(&app, "/api/me", token(&clinic)).await;
    diesel::sql_query("INSERT INTO patients(id,clinic_id,full_name,national_id,notes,created_at,updated_at) VALUES ('matching',?,'Synthetic','0000000001',?,'2026','2026')")
        .bind::<Text, _>(me.body["clinic"]["id"].as_str().unwrap())
        .bind::<Text, _>(PATIENT).execute(&mut *fixture.pool.get().unwrap()).unwrap();
    let patient = signup(&app, payload("patient", PATIENT)).await;
    let patient_me = get(&app, "/api/me", token(&patient)).await;
    let profile = patient_me.body["profile"]["id"].as_str().unwrap();
    let roster = get(&app, "/api/settings/users", token(&clinic)).await;
    assert_eq!(roster.status, StatusCode::OK);
    assert!(!roster.body["users"]
        .as_array()
        .unwrap()
        .iter()
        .any(|user| user["profileId"] == profile));
    let assign = call(
        &app,
        Method::POST,
        "/api/settings/users/role",
        Some(json!({"profileId":profile,"role":"doctor"})),
        Some(token(&clinic)),
    )
    .await;
    assert_eq!(assign.status, StatusCode::NOT_FOUND);
    assert_eq!(
        count(
            &fixture.pool,
            "SELECT COUNT(*) AS count FROM clinic_members"
        ),
        1
    );
    for path in ["/api/patients/matching", "/api/prescriptions"] {
        assert_eq!(
            get(&app, path, token(&patient)).await.status,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(count(&fixture.pool, "SELECT COUNT(*) AS count FROM patients WHERE id='matching' AND national_id='0000000001'"), 1);
}

#[tokio::test]
async fn field_errors_and_password_whitespace() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let mut missing = payload("patient", PATIENT);
    missing.as_object_mut().unwrap().remove("name");
    for (body, fields) in [
        (
            json!({}),
            vec!["kind", "name", "email", "password", "phone"],
        ),
        (missing, vec!["name"]),
        (
            json!({"kind":" unknown ","name":"  ","email":"not @ email","password":"1234567","phone":"letters"}),
            vec!["kind", "name", "email", "password", "phone"],
        ),
        (
            {
                let mut body = payload("patient", PATIENT);
                body["birth_date"] = json!("2023-02-29");
                body["cedula"] = json!(123);
                body
            },
            vec!["birth_date", "cedula"],
        ),
        (
            {
                let mut body = payload("patient", PATIENT);
                body["birth_date"] = json!("2000-2-29");
                body
            },
            vec!["birth_date"],
        ),
        (
            {
                let mut body = payload("solo_doctor", DOCTOR);
                body["medical_license_number"] = json!(" ");
                body["specialty"] = json!(" ");
                body
            },
            vec!["medical_license_number", "specialty"],
        ),
        (
            {
                let mut body = payload("clinic", CLINIC);
                body["clinic_id"] = json!(" ");
                body["address"] = json!(" ");
                body["clinic_legal_name"] = json!(" ");
                body
            },
            vec!["clinic_id", "address", "clinic_legal_name"],
        ),
    ] {
        let reply = signup(&app, body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.body);
        assert_eq!(reply.body["error"]["code"], "validation_error");
        let errors = reply.body["error"]["fields"].as_object().unwrap();
        assert_eq!(errors.len(), fields.len(), "{}", reply.body);
        for field in fields {
            assert!(
                errors
                    .get(field)
                    .and_then(Value::as_str)
                    .is_some_and(|message| !message.is_empty()),
                "{}",
                reply.body
            );
        }
        assert!(reply.token.is_none());
    }
    assert_no_resources(&fixture.pool);
    let mut body = payload("patient", PATIENT);
    body["password"] = json!(" CorrectHorse9 ");
    assert_eq!(signup(&app, body).await.status, StatusCode::CREATED);
    assert_eq!(
        sign_in(&app, PATIENT).await.status,
        StatusCode::UNAUTHORIZED
    );
    let reply = call(
        &app,
        Method::POST,
        "/api/auth/sign-in/email",
        Some(json!({"email":PATIENT,"password":" CorrectHorse9 "})),
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.token.is_some());
}

#[tokio::test]
async fn concurrent_normalized_duplicates_commit_only_one_registration() {
    let fixture = fixture();
    let app = app(state(&fixture));
    let (first, second) = tokio::join!(
        signup(&app, payload("solo_doctor", DOCTOR)),
        signup(&app, payload("solo_doctor", " DOCTOR@EXAMPLE.INVALID ")),
    );
    let (winner, duplicate) = if first.status == StatusCode::CREATED {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(winner.status, StatusCode::CREATED, "{}", winner.body);
    assert_eq!(duplicate.status, StatusCode::CONFLICT);
    assert_eq!(
        duplicate.body,
        json!({"error":{"code":"email_in_use","message":"Este correo ya está registrado."}})
    );
    assert!(duplicate.token.is_none());
    assert_eq!(
        signup(&app, payload("clinic", DOCTOR)).await.status,
        StatusCode::CONFLICT
    );
    for table in [
        "users",
        "profiles",
        "clinics",
        "clinic_members",
        "doctors",
        "sessions",
    ] {
        assert_eq!(
            count(
                &fixture.pool,
                &format!("SELECT COUNT(*) AS count FROM {table}")
            ),
            1,
            "{table}"
        );
    }
}

#[tokio::test]
async fn session_insert_failure_rolls_back_entire_registration() {
    let fixture = fixture();
    let app = app(state(&fixture));
    fixture.pool.get().unwrap().batch_execute("CREATE TRIGGER fail_signup_session BEFORE INSERT ON sessions BEGIN SELECT RAISE(ABORT, 'fixture failure'); END").unwrap();
    let reply = signup(&app, payload("solo_doctor", DOCTOR)).await;
    assert_eq!(
        reply.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        reply.body
    );
    assert!(reply.token.is_none());
    assert!(!reply.body.to_string().contains("fixture failure"));
    assert_no_resources(&fixture.pool);
    fixture
        .pool
        .get()
        .unwrap()
        .batch_execute("DROP TRIGGER fail_signup_session")
        .unwrap();
    assert_eq!(
        signup(&app, payload("solo_doctor", DOCTOR)).await.status,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn legacy_account_signs_in_and_onboards_without_replacing_identity() {
    let fixture = fixture();
    let app = app(state(&fixture));
    assert_eq!(
        signup(&app, payload("clinic", CLINIC)).await.status,
        StatusCode::CREATED
    );
    let (user, profile) = seed_legacy(&fixture.pool, DOCTOR);
    diesel::sql_query("INSERT INTO doctors(id,profile_id,created_at,updated_at) VALUES ('historical-doctor',?,'2026','2026')")
        .bind::<Text, _>(&profile).execute(&mut *fixture.pool.get().unwrap()).unwrap();
    let session = sign_in(&app, DOCTOR).await;
    assert_eq!(session.status, StatusCode::OK);
    let session_token = token(&session);
    let before = get(&app, "/api/me", session_token).await;
    assert_eq!(before.body["accountKind"], Value::Null);
    assert_eq!(before.body["practices"], json!([]));
    let mut body = payload("solo_doctor", DOCTOR);
    for field in ["name", "email", "password"] {
        body.as_object_mut().unwrap().remove(field);
    }
    let path = "/api/auth/onboard";
    assert_eq!(
        call(&app, Method::POST, path, Some(body.clone()), None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    let onboarded = call(
        &app,
        Method::POST,
        path,
        Some(body.clone()),
        Some(session_token),
    )
    .await;
    assert_eq!(onboarded.status, StatusCode::OK, "{}", onboarded.body);
    assert_eq!(onboarded.body["user"]["id"], user);
    let after = get(&app, "/api/me", session_token).await;
    assert_eq!(after.body["profile"]["id"], profile);
    assert_eq!(after.body["doctor"]["id"], "historical-doctor");
    assert_eq!(after.body["soloOwner"], true);
    assert_eq!(
        call(&app, Method::POST, path, Some(body), Some(session_token))
            .await
            .status,
        StatusCode::CONFLICT
    );
    assert_eq!(
        count(&fixture.pool, "SELECT COUNT(*) AS count FROM clinics"),
        2
    );
}
