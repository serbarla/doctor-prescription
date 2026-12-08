#[cfg(not(target_arch = "wasm32"))]
use std::sync::{LazyLock, RwLock};

use serde_json::Value;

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

#[cfg(target_arch = "wasm32")]
fn with_credentials(builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    builder.fetch_credentials_include()
}
#[cfg(not(target_arch = "wasm32"))]
fn with_credentials(builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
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
    format!("La solicitud falló ({status})")
}

#[derive(Debug, Clone)]
pub enum RequestError {
    Network(String),
    Response(String),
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
                    let token = token.trim().to_owned();
                    set_session_token(if token.is_empty() { None } else { Some(token) });
                }
            }
        }
    }
}

pub(crate) async fn send_typed(builder: reqwest::RequestBuilder) -> Result<Value, RequestError> {
    let response = builder.send().await.map_err(|error| {
        RequestError::Network(format!("No se pudo contactar con el servidor: {error}"))
    })?;
    #[cfg(not(target_arch = "wasm32"))]
    capture_session_cookie(&response);
    let status = response.status();
    let value: Value = match response.text().await {
        Ok(text) => serde_json::from_str(&text).unwrap_or(Value::Null),
        Err(_) if !status.is_success() => Value::Null,
        Err(error) => {
            return Err(RequestError::Network(format!(
                "No se pudo leer la respuesta del servidor: {error}"
            )))
        }
    };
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
        Err(RequestError::Response(error_message(&value, status)))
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
#[cfg(feature = "desktop")]
pub(crate) async fn prescription_pdf(id: &str) -> Result<(Vec<u8>, String), RequestError> {
    let response = with_credentials(client().get(url(&format!("/api/prescriptions/{id}/pdf"))))
        .send()
        .await
        .map_err(|error| {
            RequestError::Network(format!("No se pudo contactar con el servidor: {error}"))
        })?;
    if !response.status().is_success() {
        let status = response.status();
        let value = response.json::<Value>().await.unwrap_or(Value::Null);
        return Err(RequestError::Response(error_message(&value, status)));
    }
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
        .map_err(|error| {
            RequestError::Network(format!(
                "No se pudo leer la respuesta del servidor: {error}"
            ))
        })?
        .to_vec();
    Ok((bytes, filename))
}
#[cfg(feature = "desktop")]
pub async fn get_bytes(url_str: &str) -> Result<Vec<u8>, String> {
    let response = client()
        .get(url_str)
        .send()
        .await
        .map_err(|error| format!("No se pudo contactar con el servidor: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("La solicitud falló ({status}"));
    }
    response
        .bytes()
        .await
        .map(|bytes| bytes.to_vec())
        .map_err(|error| format!("No se pudo leer la respuesta del servidor: {error}"))
}
#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
pub async fn sse_response(path: &str) -> Result<reqwest::Response, String> {
    let response = with_credentials(client().get(url(path)))
        .send()
        .await
        .map_err(|error| format!("No se pudo contactar con el servidor: {error}"))?;
    if !response.status().is_success() {
        return Err(format!("La solicitud falló ({})", response.status()));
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

pub async fn delete_json_body(path: &str, body: Value) -> Result<Value, RequestError> {
    send_typed(with_credentials(client().delete(url(path)).json(&body))).await
}

pub async fn post_file(path: &str, file_name: String, bytes: Vec<u8>) -> Result<Value, String> {
    let part = reqwest::multipart::Part::bytes(bytes).file_name(file_name);
    let form = reqwest::multipart::Form::new().part("file", part);
    send(with_credentials(client().post(url(path)).multipart(form))).await
}

#[cfg(target_arch = "wasm32")]
pub async fn is_server_reachable() -> bool {
    true
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn is_server_reachable() -> bool {
    client()
        .get(url("/health"))
        .timeout(std::time::Duration::from_secs(2))
        .send()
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
