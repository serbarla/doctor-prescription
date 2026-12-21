#[cfg(not(target_arch = "wasm32"))]
use std::sync::{LazyLock, RwLock};

use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

#[derive(PartialEq)]
pub(crate) struct PracticeScope {
    pub profile_id: String,
    pub clinic_id: String,
}

static PRACTICE: std::sync::RwLock<Option<Arc<PracticeScope>>> = std::sync::RwLock::new(None);

pub(crate) fn set_practice(profile: Option<&crate::api::Me>) {
    *PRACTICE.write().unwrap() = profile.filter(|me| !me.is_patient()).and_then(|me| {
        let clinic = me.clinic.as_ref()?;
        Some(Arc::new(PracticeScope {
            profile_id: me.profile.id.clone(),
            clinic_id: clinic.id.clone(),
        }))
    });
}

pub(crate) fn practice() -> Option<Arc<PracticeScope>> {
    PRACTICE.read().unwrap().clone()
}

const UNREACHABLE: &str = "No se pudo contactar con el servidor.";
const UNREADABLE: &str = "No se pudo leer la respuesta del servidor.";

#[cfg(target_arch = "wasm32")]
pub fn api_base() -> String {
    web_sys::window()
        .and_then(|window| window.location().origin().ok())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn api_base() -> String {
    std::env::var("PERSONA_SERVER_ORIGIN")
        .unwrap_or_else(|_| "http://127.0.0.1:8080".to_owned())
        .trim_end_matches('/')
        .to_owned()
}

#[cfg(not(target_arch = "wasm32"))]
static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .cookie_store(true)
        .build()
        .unwrap_or_default()
});
#[cfg(not(target_arch = "wasm32"))]
static SESSION_TOKEN: LazyLock<RwLock<Option<String>>> = LazyLock::new(|| RwLock::new(None));
#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub fn set_session_token(token: Option<String>) {
    if let Ok(mut guard) = SESSION_TOKEN.write() {
        *guard = token;
    }
}
#[cfg(not(target_arch = "wasm32"))]
pub fn current_session_token() -> Option<String> {
    SESSION_TOKEN.read().ok().and_then(|guard| guard.clone())
}

#[cfg(not(target_arch = "wasm32"))]
fn client() -> reqwest::Client {
    CLIENT.clone()
}

#[cfg(target_arch = "wasm32")]
fn client() -> reqwest::Client {
    reqwest::Client::new()
}

fn url(path: &str) -> String {
    format!("{}{}", api_base(), path)
}

fn with_credentials(builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    let builder = match practice() {
        Some(scope) => builder
            .header("X-Practice-Id", &scope.clinic_id)
            .header("X-Profile-Id", &scope.profile_id),
        None => builder,
    };
    with_session(builder)
}

fn with_session(builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    #[cfg(target_arch = "wasm32")]
    return builder.fetch_credentials_include();
    #[cfg(not(target_arch = "wasm32"))]
    match current_session_token() {
        Some(token) => builder.header("Cookie", format!("persona_session={token}")),
        None => builder,
    }
}

pub fn string_field(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        match value.get(key) {
            Some(Value::String(text)) if !text.is_empty() => return Some(text.clone()),
            Some(Value::Number(number)) => return Some(number.to_string()),
            _ => {}
        }
    }
    None
}

fn error_message(value: &Value, status: reqwest::StatusCode) -> String {
    if let Some(message) = string_field(value, &["message", "error", "code"]) {
        return message;
    }
    if let Some(error) = value.get("error") {
        if let Some(message) = string_field(error, &["message", "code"]) {
            return message;
        }
    }
    format!("La solicitud falló ({})", status.as_u16())
}

#[derive(Debug, Clone)]
pub enum RequestError {
    Network(String),
    Response(String),
    Fields(BTreeMap<String, String>),
    DraftConflict {
        message: String,
        #[cfg(feature = "desktop")]
        current: Value,
    },
}

impl RequestError {
    pub fn message(&self) -> &str {
        match self {
            Self::Network(message) | Self::Response(message) => message,
            Self::Fields(_) => "Revisa los campos indicados.",
            Self::DraftConflict { message, .. } => message,
        }
    }
}

impl std::fmt::Display for RequestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn capture_session_cookie(response: &reqwest::Response) {
    for value in response
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
    {
        if let Some(pair) = value.split(';').next() {
            if let Some((name, token)) = pair.split_once('=') {
                if name.trim() == "persona_session" {
                    let token = (!token.trim().is_empty()).then(|| token.trim().to_owned());
                    #[cfg(feature = "desktop")]
                    if token != current_session_token() {
                        crate::desktop_local::clear_local_session();
                    }
                    set_session_token(token);
                }
            }
        }
    }
}

pub(crate) async fn send_typed(builder: reqwest::RequestBuilder) -> Result<Value, RequestError> {
    let scope = practice();
    let response = builder
        .send()
        .await
        .map_err(|_| RequestError::Network(UNREACHABLE.to_owned()))?;
    #[cfg(not(target_arch = "wasm32"))]
    capture_session_cookie(&response);
    let status = response.status();
    let value: Value = match response.text().await {
        Ok(text) => serde_json::from_str(&text).unwrap_or(Value::Null),
        Err(_) if !status.is_success() => Value::Null,
        Err(_) => return Err(RequestError::Network(UNREADABLE.to_owned())),
    };
    if scope != practice() {
        return Err(RequestError::Response("El consultorio activo cambió.".to_owned()));
    }
    #[cfg(feature = "desktop")]
    let mut value = value;
    if status.is_success() {
        Ok(value)
    } else if status == reqwest::StatusCode::CONFLICT
        && value.get("code").and_then(Value::as_str) == Some("draft_conflict")
        && value.get("current").is_some_and(Value::is_object)
    {
        Err(RequestError::DraftConflict {
            message: error_message(&value, status),
            #[cfg(feature = "desktop")]
            current: value["current"].take(),
        })
    } else {
        let error = &value["error"];
        let fields = match error["code"].as_str() {
            Some("validation_error") => error["fields"].as_object().map(|fields| {
                fields
                    .iter()
                    .filter_map(|(key, text)| Some((key.clone(), text.as_str()?.to_owned())))
                    .collect()
            }),
            Some("email_in_use") => Some(BTreeMap::from([(
                "email".to_owned(),
                error_message(&value, status),
            )])),
            _ => None,
        };
        match fields {
            Some(fields) => Err(RequestError::Fields(fields)),
            None => Err(RequestError::Response(error_message(&value, status))),
        }
    }
}

async fn send(builder: reqwest::RequestBuilder) -> Result<Value, String> {
    send_typed(builder).await.map_err(|error| error.to_string())
}

pub async fn get_json_typed(path: &str) -> Result<Value, RequestError> {
    send_typed(with_credentials(client().get(url(path)))).await
}

pub async fn get_json(path: &str) -> Result<Value, String> {
    send(with_credentials(client().get(url(path)))).await
}

pub(crate) fn opaque_segment(id: &str) -> Result<&str, RequestError> {
    if !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        Ok(id)
    } else {
        Err(RequestError::Response("Identificador no válido.".to_owned()))
    }
}

#[cfg(feature = "desktop")]
pub(crate) async fn portal_pdf(id: &str) -> Result<impl AsRef<[u8]>, RequestError> {
    let path = crate::api::portal_pdf_path(id)?;
    let response = binary_response(with_session(client().get(url(&path)))).await?;
    if !response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .is_some_and(|value| value.as_bytes().starts_with(b"application/pdf"))
    {
        return Err(RequestError::Response("La respuesta no contiene un PDF.".to_owned()));
    }
    response
        .bytes()
        .await
        .map_err(|_| RequestError::Network(UNREADABLE.to_owned()))
}

#[cfg(feature = "desktop")]
pub(crate) async fn prescription_pdf(id: &str) -> Result<(Vec<u8>, String), RequestError> {
    #[cfg(all(test, feature = "server"))]
    if let Ok(request) = regeneration_tests::ENDPOINT.try_with(|(client, base)| {
        pdf_request(client, base, id)
            .header(reqwest::header::COOKIE, "persona_session=fixture-token")
    }) {
        return prescription_pdf_request(request).await;
    }
    prescription_pdf_request(with_credentials(pdf_request(&client(), &api_base(), id))).await
}

#[cfg(feature = "desktop")]
fn pdf_request(client: &reqwest::Client, base: &str, id: &str) -> reqwest::RequestBuilder {
    client.get(format!("{base}/api/prescriptions/{id}/pdf"))
}

#[cfg(feature = "desktop")]
async fn binary_response(request: reqwest::RequestBuilder) -> Result<reqwest::Response, RequestError> {
    let response = request
        .send()
        .await
        .map_err(|_| RequestError::Network(UNREACHABLE.to_owned()))?;
    if !response.status().is_success() {
        let status = response.status();
        let value = response.json::<Value>().await.unwrap_or(Value::Null);
        return Err(RequestError::Response(error_message(&value, status)));
    }
    Ok(response)
}

#[cfg(feature = "desktop")]
async fn prescription_pdf_request(
    request: reqwest::RequestBuilder,
) -> Result<(Vec<u8>, String), RequestError> {
    let response = binary_response(request).await?;
    let header = response
        .headers()
        .get(reqwest::header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let encoded = header
        .split("filename*=UTF-8''")
        .nth(1)
        .and_then(|s| s.split(';').next())
        .ok_or_else(|| RequestError::Response("Falta el nombre del PDF.".to_owned()))?;
    let mut decoded = Vec::with_capacity(encoded.len());
    let mut chars = encoded.bytes();
    while let Some(byte) = chars.next() {
        if byte == b'%' {
            let first = chars.next().and_then(|b| (b as char).to_digit(16));
            let second = chars.next().and_then(|b| (b as char).to_digit(16));
            decoded.push(
                (first
                    .zip(second)
                    .map(|(a, b)| a * 16 + b)
                    .ok_or_else(|| RequestError::Response("Nombre de PDF inválido.".to_owned()))?)
                    as u8,
            );
        } else {
            decoded.push(byte);
        }
    }
    let filename = String::from_utf8(decoded)
        .map_err(|_| RequestError::Response("Nombre de PDF inválido.".to_owned()))?;
    let bytes = response
        .bytes()
        .await
        .map_err(|_| RequestError::Network(UNREADABLE.to_owned()))?
        .to_vec();
    Ok((bytes, filename))
}
#[cfg(feature = "desktop")]
pub(crate) async fn get_authenticated_bytes(path: &str) -> Result<impl AsRef<[u8]>, String> {
    let scope = practice();
    let response = binary_response(with_credentials(client().get(url(path))))
        .await
        .map_err(|error| error.to_string())?;
    let bytes = response.bytes().await.map_err(|_| UNREADABLE.to_owned())?;
    if scope != practice() {
        return Err("El consultorio activo cambió.".to_owned());
    }
    Ok(bytes)
}

#[cfg(feature = "desktop")]
pub async fn get_bytes(url_str: &str) -> Result<Vec<u8>, String> {
    let response = client()
        .get(url_str)
        .send()
        .await
        .map_err(|_| UNREACHABLE.to_owned())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("La solicitud falló ({})", status.as_u16()));
    }
    response
        .bytes()
        .await
        .map(|bytes| bytes.to_vec())
        .map_err(|_| UNREADABLE.to_owned())
}
#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
pub async fn sse_response(path: &str) -> Result<reqwest::Response, String> {
    let response = with_credentials(client().get(url(path)))
        .send()
        .await
        .map_err(|_| UNREACHABLE.to_owned())?;
    if !response.status().is_success() {
        return Err(format!(
            "La solicitud falló ({})",
            response.status().as_u16()
        ));
    }
    Ok(response)
}

#[cfg(feature = "desktop")]
pub(crate) async fn save_patient_export(id: &str) -> Result<(), String> {
    let response = with_credentials(client().post(url(&format!("/api/patients/{id}/export"))))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let filename = response
        .headers()
        .get(reqwest::header::CONTENT_DISPOSITION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("attachment; filename=\""))
        .and_then(|value| value.strip_suffix('"'))
        .and_then(|value| value.strip_suffix(".json"))
        .and_then(|value| uuid::Uuid::parse_str(value).ok())
        .ok_or_else(|| "Nombre de archivo no válido.".to_owned())?;
    let bytes = response.bytes().await.map_err(|e| e.to_string())?;
    if let Some(file) = rfd::AsyncFileDialog::new()
        .set_file_name(format!("{filename}.json"))
        .save_file()
        .await
    {
        file.write(&bytes).await.map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub async fn post_json(path: &str, body: Value) -> Result<Value, String> {
    send(with_credentials(client().post(url(path)).json(&body))).await
}

#[allow(dead_code)]
pub async fn post_json_typed(path: &str, body: Value) -> Result<Value, RequestError> {
    send_typed(with_credentials(client().post(url(path)).json(&body))).await
}

#[allow(dead_code)]
pub async fn put_json_typed(path: &str, body: Value) -> Result<Value, RequestError> {
    send_typed(with_credentials(client().put(url(path)).json(&body))).await
}

pub async fn put_json(path: &str, body: Value) -> Result<Value, String> {
    send(with_credentials(client().put(url(path)).json(&body))).await
}

pub async fn delete_json(path: &str) -> Result<Value, String> {
    send(with_credentials(client().delete(url(path)))).await
}

#[cfg(feature = "desktop")]
pub async fn delete_json_body(path: &str, body: Value) -> Result<Value, RequestError> {
    send_typed(with_credentials(client().delete(url(path)).json(&body))).await
}

pub async fn post_file(path: &str, file_name: String, bytes: Vec<u8>) -> Result<Value, String> {
    let part = reqwest::multipart::Part::bytes(bytes).file_name(file_name);
    let form = reqwest::multipart::Form::new().part("file", part);
    send(with_credentials(client().post(url(path)).multipart(form))).await
}

pub async fn is_server_reachable() -> bool {
    let request = client().get(url("/health"));
    #[cfg(not(target_arch = "wasm32"))]
    let request = request.timeout(std::time::Duration::from_secs(2));
    request.send()
        .await
        .map(|response| response.status().is_success())
        .unwrap_or(false)
}

pub fn encode_query(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char)
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

#[cfg(all(test, feature = "desktop", feature = "server"))]
pub(crate) mod regeneration_tests {
    use super::*;
    use diesel::connection::SimpleConnection;
    use diesel::r2d2::{ConnectionManager, Pool};
    use diesel::{Connection, RunQueryDsl, SqliteConnection};
    use diesel_migrations::MigrationHarness;
    use serde_json::json;

    tokio::task_local! {
        pub(super) static ENDPOINT: (reqwest::Client, String);
    }

    tokio::task_local! {
        pub(crate) static CACHE: std::cell::RefCell<SqliteConnection>;
    }

    #[tokio::test]
    async fn offline_pdf_actions_evicted_issued_document_regenerates_from_server() {
        let pool = Pool::builder()
            .max_size(1)
            .build(ConnectionManager::<SqliteConnection>::new(":memory:"))
            .unwrap();
        {
            let mut conn = pool.get().unwrap();
            conn.run_pending_migrations(crate::db::MIGRATIONS).unwrap();
            conn.batch_execute("\
                INSERT INTO clinics(id,name,server_retention_until,created_at,updated_at) VALUES ('clinic','Fixture Clinic','2099','2026','2026');\
                INSERT INTO users(id,email,password_hash,display_name,created_at,updated_at) VALUES ('actor','actor','x','Fixture Doctor','2026','2026');\
                INSERT INTO profiles(id,auth_user_id,display_name,created_at,updated_at) VALUES ('actor','actor','Fixture Doctor','2026','2026');\
                INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at) VALUES ('clinic','actor','doctor','2026','2026');\
                INSERT INTO doctors(id,profile_id,created_at,updated_at) VALUES ('doctor','actor','2026','2026');\
                INSERT INTO patients(id,clinic_id,full_name,created_at,updated_at) VALUES ('patient','clinic','Fixture Patient','2026','2026');\
                INSERT INTO templates(id,owner_type,owner_id,name,status,created_at,updated_at) VALUES ('parent-template','clinic','clinic','Fixture Template','published','2026','2026');\
                INSERT INTO devices(id,profile_id,platform,created_at,updated_at) VALUES ('device','actor','web','2026','2026');\
                INSERT INTO user_mfa(user_id,secret,enabled,created_at,updated_at,last_step) VALUES ('actor','JBSWY3DPEHPK3PXP',1,'2026','2026',0);\
                INSERT INTO prescriptions(id,patient_id,clinic_id,doctor_id,status,diagnosis,client_id,created_at,updated_at) VALUES ('issued','patient','clinic','doctor','draft','Frozen clinical content','issued','2000-01-01T00:00:00Z','2026');\
            ").unwrap();
            diesel::sql_query("INSERT INTO template_versions(id,template_id,version_no,doc_json,variables_spec,status,created_at,updated_at) VALUES ('template','parent-template',1,?,'[]','published','2026','2026')")
                .bind::<diesel::sql_types::Text, _>(crate::forms::default_document_json())
                .execute(&mut *conn).unwrap();
            conn.batch_execute("UPDATE templates SET current_version_id='template' WHERE id='parent-template'; UPDATE prescriptions SET template_version_id='template' WHERE id='issued'").unwrap();
            diesel::sql_query("INSERT INTO sessions(id,token_hash,user_id,expires_at,created_at,device_id,mfa_pending,mfa_verified) VALUES ('session',?,'actor','2099-01-01T00:00:00Z','2026','device',0,1)")
                .bind::<diesel::sql_types::Text, _>(crate::auth_server::hash_token("fixture-token"))
                .execute(&mut *conn).unwrap();
        }
        let actor = {
            let mut conn = pool.get().unwrap();
            let member = crate::db::find_membership(&mut conn, "clinic", "actor").unwrap();
            crate::service::ActorContext {
                user: crate::db::find_user_by_email(&mut conn, "actor")
                    .unwrap()
                    .unwrap(),
                session_id: "session".into(),
                device_id: Some("device".into()),
                profile: crate::db::find_profile_by_auth_user_id(&mut conn, "actor")
                    .unwrap()
                    .unwrap(),
                clinic: crate::db::find_clinic_by_id(&mut conn, "clinic").unwrap(),
                member,
                doctor: crate::db::find_doctor_by_profile_id(&mut conn, "actor").unwrap(),
            }
        };
        crate::service::sign_prescription(
            &pool,
            &actor,
            "issued".into(),
            crate::service::PrescriptionSignInput {
                expected_revision: 0,
                acknowledge_warnings: true,
            },
        )
        .await
        .unwrap();
        let state = crate::auth_server::AppState {
            pool: pool.clone(),
            cookie_secure: false,
            assets: None,
        };
        let router =
            crate::api_server::router(state.clone()).merge(crate::pdf_server::router(state));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = reqwest::Client::new();
        let detail: Value = client
            .get(format!("{base}/api/prescriptions/issued"))
            .header(reqwest::header::COOKIE, "persona_session=fixture-token")
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        let number = detail["rxNumber"].as_i64().unwrap();
        let mut local = SqliteConnection::establish(":memory:").unwrap();
        crate::desktop_local::initialize_test_db(&mut local);
        crate::desktop_local::issued_snapshot_tests::seed_render_inputs(
            &mut local, "actor", "doctor",
        );
        crate::desktop_local::issued_snapshot_tests::trusted_origin(&mut local);
        crate::desktop_local::observe_server_draft(&mut local, &detail).unwrap();
        assert!(crate::desktop_local::offline_pdf_action_input(&mut local, "issued").is_ok());
        crate::desktop_local::enqueue_outbox(
            &mut local,
            "update_patient",
            "patient",
            "patient",
            &json!({"fullName":"Pending"}),
        )
        .unwrap();
        let outbox = crate::desktop_local::outbox_rows(&mut local).unwrap();
        assert_eq!(crate::desktop_local::evict_expired(&mut local).unwrap(), 1);
        assert!(crate::desktop_local::offline_pdf_action_input(&mut local, "issued").is_err());
        let (bytes, filename) = CACHE
            .scope(std::cell::RefCell::new(local), async {
                let miss = crate::desktop_pdf::acquire("issued", None, false)
                    .await
                    .unwrap_err();
                assert!(miss.contains("Conéctate"));
                let document = ENDPOINT
                    .scope(
                        (client, base),
                        crate::desktop_pdf::acquire("issued", None, true),
                    )
                    .await
                    .unwrap();
                CACHE.with(|cache| {
                    let mut local = cache.borrow_mut();
                    assert!(
                        crate::desktop_local::offline_pdf_action_input(&mut local, "issued")
                            .is_err()
                    );
                    assert_eq!(
                        crate::desktop_local::outbox_rows(&mut local).unwrap(),
                        outbox
                    );
                });
                document
            })
            .await;
        assert!(filename.ends_with(".pdf"));
        let pdf =
            printpdf::PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
        let text = pdf
            .pages
            .iter()
            .flat_map(|page| page.extract_text(&pdf.resources))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(text.contains("Frozen clinical content"));
        assert!(text.contains(&format!("{number:06}")));
        let persisted =
            crate::db::find_prescription_by_id(&mut pool.get().unwrap(), "clinic", "issued")
                .unwrap()
                .unwrap();
        assert_eq!(persisted.rx_number.map(i64::from), Some(number));
        server.abort();
    }
}
