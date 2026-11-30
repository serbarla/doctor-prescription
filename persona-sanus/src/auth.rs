use serde_json::{json, Value};

use crate::http::{get_json, post_json, string_field};

#[derive(Debug, Clone, PartialEq)]
pub struct SessionUser {
    pub id: String,
    pub email: String,
    pub name: String,
}

pub fn parse_session_user(value: &Value) -> Option<SessionUser> {
    if value.is_null() {
        return None;
    }
    let candidate = match value.get("user") {
        Some(user) if user.is_object() => user,
        _ if value.get("id").is_some() || value.get("email").is_some() => value,
        _ => return None,
    };
    let email = string_field(candidate, &["email"])?;
    let id = string_field(candidate, &["id", "userId", "_id"]).unwrap_or_else(|| email.clone());
    let name = string_field(candidate, &["name", "displayName"]).unwrap_or_else(|| email.clone());
    Some(SessionUser { id, email, name })
}

pub async fn fetch_session() -> Option<SessionUser> {
    match get_json("/api/auth/get-session").await {
        Ok(value) => parse_session_user(&value),
        Err(_) => None,
    }
}

pub async fn sign_up(name: &str, email: &str, password: &str) -> Result<Value, String> {
    post_json(
        "/api/auth/sign-up/email",
        json!({
            "name": name,
            "email": email,
            "password": password,
            "rememberMe": true
        }),
    )
    .await
}
pub async fn sign_in(email: &str, password: &str) -> Result<Value, String> {
    post_json(
        "/api/auth/sign-in/email",
        json!({
            "email": email,
            "password": password,
            "rememberMe": true
        }),
    )
    .await
}
pub async fn sign_out() -> Result<(), String> {
    post_json("/api/auth/sign-out", json!({})).await?;
    Ok(())
}

pub fn is_mfa_required(value: &Value) -> bool {
    value
        .get("mfaRequired")
        .and_then(|flag| flag.as_bool())
        .unwrap_or(false)
}

pub fn mfa_ticket(value: &Value) -> Option<String> {
    string_field(value, &["mfaTicket"])
}

pub fn is_mfa_setup_required(value: &Value) -> bool {
    value
        .get("mfaSetupRequired")
        .and_then(|flag| flag.as_bool())
        .unwrap_or(false)
}

pub fn mfa_setup_ticket(value: &Value) -> Option<String> {
    string_field(value, &["mfaSetupTicket"])
}

pub fn recovery_codes(value: &Value) -> Vec<String> {
    value
        .get("recoveryCodes")
        .and_then(|codes| codes.as_array())
        .map(|codes| {
            codes
                .iter()
                .filter_map(|code| code.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

pub async fn verify_mfa(ticket: &str, code: &str) -> Result<Value, String> {
    post_json(
        "/api/auth/mfa/verify",
        json!({ "ticket": ticket, "code": code }),
    )
    .await
}

pub async fn enroll_mfa(ticket: &str) -> Result<Value, String> {
    post_json("/api/auth/mfa/enroll", json!({ "ticket": ticket })).await
}

pub async fn confirm_mfa(ticket: &str, code: &str) -> Result<Value, String> {
    post_json(
        "/api/auth/mfa/confirm",
        json!({ "ticket": ticket, "code": code }),
    )
    .await
}

pub async fn cancel_mfa(ticket: &str) -> Result<Value, String> {
    post_json("/api/auth/mfa/cancel", json!({ "ticket": ticket })).await
}

pub async fn recover_mfa(email: &str, password: &str, code: &str) -> Result<Value, String> {
    post_json(
        "/api/auth/mfa/recover",
        json!({ "email": email, "password": password, "recoveryCode": code }),
    )
    .await
}

pub async fn regenerate_recovery_codes() -> Result<Vec<String>, String> {
    let value = post_json("/api/auth/mfa/recovery-codes", json!({})).await?;
    Ok(recovery_codes(&value))
}

pub async fn mfa_status() -> Result<bool, String> {
    let value = get_json("/api/auth/mfa/status").await?;
    Ok(value
        .get("enabled")
        .and_then(|flag| flag.as_bool())
        .unwrap_or(false))
}

pub async fn change_password(current: &str, new: &str) -> Result<Value, String> {
    post_json(
        "/api/auth/change-password",
        json!({ "currentPassword": current, "newPassword": new }),
    )
    .await
}
