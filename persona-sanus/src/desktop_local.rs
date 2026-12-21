use chrono::{DateTime, SecondsFormat, Utc};
use diesel::prelude::*;
use diesel::sql_types::{BigInt, Integer, Nullable, Text};
use diesel::sqlite::SqliteConnection;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use uuid::Uuid;

const SCHEMA: &str = r"
CREATE TABLE IF NOT EXISTS clinics (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  address TEXT,
  phone TEXT,
  logo_asset_id TEXT,
  timezone TEXT NOT NULL DEFAULT 'America/Guayaquil',
  llm_url_template TEXT,
  retention_days INTEGER NOT NULL DEFAULT 30,
  server_retention_until TEXT,
  data_grace_ends_at TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  created_by TEXT
);
CREATE TABLE IF NOT EXISTS patients (
  id TEXT PRIMARY KEY,
  clinic_id TEXT NOT NULL,
  full_name TEXT NOT NULL,
  national_id TEXT,
  birth_date TEXT,
  sex TEXT,
  phone TEXT,
  notes TEXT,
  medical_record_no TEXT,
  allergies TEXT,
  client_id TEXT,
  deleted_at TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  created_by TEXT
);
CREATE TABLE IF NOT EXISTS templates (
  id TEXT PRIMARY KEY,
  owner_type TEXT NOT NULL,
  owner_id TEXT NOT NULL,
  name TEXT NOT NULL,
  current_version_id TEXT,
  status TEXT NOT NULL DEFAULT 'draft',
  client_id TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  created_by TEXT
);
CREATE TABLE IF NOT EXISTS template_versions (
  id TEXT PRIMARY KEY,
  template_id TEXT NOT NULL,
  version_no INTEGER NOT NULL,
  doc_json TEXT NOT NULL,
  variables_spec TEXT NOT NULL,
  theme TEXT,
  status TEXT NOT NULL DEFAULT 'draft',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  created_by TEXT
);
CREATE TABLE IF NOT EXISTS template_version_assets (
  template_version_id TEXT NOT NULL,
  asset_id TEXT NOT NULL,
  PRIMARY KEY (template_version_id, asset_id)
);
CREATE TABLE IF NOT EXISTS template_drafts (
  template_id TEXT NOT NULL,
  actor_id TEXT NOT NULL,
  clinic_id TEXT NOT NULL,
  owner_type TEXT NOT NULL,
  owner_id TEXT NOT NULL,
  server_template_id TEXT,
  base_version_id TEXT,
  base_updated_at TEXT,
  base_status TEXT,
  doc_json TEXT NOT NULL,
  theme TEXT NOT NULL,
  unsynced INTEGER NOT NULL DEFAULT 1,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  PRIMARY KEY (template_id, actor_id)
);
CREATE TABLE IF NOT EXISTS template_server_links (
  local_template_id TEXT PRIMARY KEY,
  server_template_id TEXT NOT NULL,
  created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS assets (
  id TEXT PRIMARY KEY,
  clinic_id TEXT NOT NULL,
  object_key TEXT,
  owner_type TEXT,
  owner_id TEXT,
  kind TEXT NOT NULL DEFAULT 'image',
  original_name TEXT,
  content_type TEXT,
  size_bytes INTEGER,
  sha256 TEXT,
  width INTEGER,
  height INTEGER,
  status TEXT NOT NULL DEFAULT 'ready',
  deleted_at TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  created_by TEXT
);
CREATE TABLE IF NOT EXISTS prescriptions (
  id TEXT PRIMARY KEY,
  patient_id TEXT NOT NULL,
  doctor_id TEXT,
  clinic_id TEXT NOT NULL,
  template_version_id TEXT,
  status TEXT NOT NULL DEFAULT 'draft',
  revision INTEGER,
  rx_number INTEGER,
  diagnosis TEXT,
  validity TEXT,
  recetario_type TEXT NOT NULL DEFAULT 'ambulatorio',
  validity_days INTEGER,
  warning_signs TEXT,
  instructions TEXT,
  signed_at TEXT,
  issued_snapshot_json TEXT,
  verification_json TEXT,
  synced_at TEXT,
  voided_at TEXT,
  void_reason TEXT,
  client_id TEXT NOT NULL,
  supersedes_id TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  created_by TEXT
);
CREATE TABLE IF NOT EXISTS prescription_items (
  id TEXT PRIMARY KEY,
  prescription_id TEXT NOT NULL,
  position INTEGER NOT NULL,
  med_name TEXT NOT NULL,
  dose TEXT,
  route TEXT,
  frequency TEXT,
  duration TEXT,
  quantity TEXT,
  quantity_number INTEGER,
  notes TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  created_by TEXT
);
CREATE TABLE IF NOT EXISTS outbox (
  id TEXT PRIMARY KEY,
  operation TEXT NOT NULL CHECK (operation IN (
    'create_patient','update_patient','create_template',
    'publish_template_version','create_prescription',
    'update_prescription','upsert_prescription_item','delete_prescription_item',
    'reorder_prescription_items')),
  entity_type TEXT NOT NULL,
  entity_id TEXT NOT NULL,
  payload_json TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','failed','synced')),
  attempts INTEGER NOT NULL DEFAULT 0,
  next_retry_at TEXT,
  last_error TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_outbox_pending ON outbox (status, created_at);
CREATE TABLE IF NOT EXISTS sync_meta (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS asset_cache (
  asset_id TEXT PRIMARY KEY,
  sha256 TEXT NOT NULL,
  bytes INTEGER NOT NULL,
  local_path TEXT NOT NULL,
  fetched_at TEXT NOT NULL
);
";

#[cfg(test)]
pub(crate) fn initialize_legacy_test_db(conn: &mut SqliteConnection) {
    use diesel::connection::SimpleConnection;
    conn.batch_execute(SCHEMA).unwrap();
}

#[cfg(test)]
pub(crate) fn initialize_test_db(conn: &mut SqliteConnection) {
    initialize_local_db(conn).unwrap();
}

#[derive(Debug, Clone, QueryableByName)]
struct JsonRow {
    #[diesel(sql_type = Text)]
    row_json: String,
}

#[derive(Debug, Clone, QueryableByName)]
struct IntRow {
    #[diesel(sql_type = BigInt)]
    value: i64,
}

#[derive(Debug, Clone, QueryableByName)]
struct TextRow {
    #[diesel(sql_type = Text)]
    value: String,
}

#[derive(Debug, Clone, QueryableByName)]
struct OptRow {
    #[diesel(sql_type = Nullable<Text>)]
    value: Option<String>,
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn app_data_dir() -> PathBuf {
    if let Ok(value) = std::env::var("PERSONA_LOCAL_DATA_DIR") {
        if !value.trim().is_empty() {
            return PathBuf::from(value);
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join("Library/Application Support/PersonaSanus");
    }
    #[cfg(target_os = "windows")]
    if let Ok(roaming) = std::env::var("APPDATA") {
        return PathBuf::from(roaming).join("PersonaSanus");
    }
    PathBuf::new()
}

fn exec(conn: &mut SqliteConnection, sql: &str) -> Result<(), String> {
    diesel::sql_query(sql)
        .execute(conn)
        .map(|_| ())
        .map_err(|error| error.to_string())
}
fn immediate<T, F>(conn: &mut SqliteConnection, mut operation: F) -> Result<T, String>
where
    F: FnMut(&mut SqliteConnection) -> Result<T, String>,
{
    use diesel::connection::SimpleConnection;
    let mut attempt = 0;
    loop {
        if let Err(error) = conn.batch_execute("BEGIN IMMEDIATE") {
            let message = error.to_string().to_lowercase();
            let locked = message.contains("database is locked")
                || message.contains("database table is locked")
                || message.contains("busy");
            if locked && attempt < 12 {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(25 * attempt));
                continue;
            }
            return Err(message);
        }
        match operation(conn) {
            Ok(value) => match conn.batch_execute("COMMIT") {
                Ok(()) => return Ok(value),
                Err(error) => {
                    let _ = conn.batch_execute("ROLLBACK");
                    return Err(error.to_string());
                }
            },
            Err(error) => {
                let _ = conn.batch_execute("ROLLBACK");
                return Err(error);
            }
        }
    }
}

pub fn cache_dir() -> PathBuf {
    app_data_dir().join("asset-cache")
}

fn outbox_needs_migration(conn: &mut SqliteConnection) -> Result<bool, String> {
    let rows = diesel::sql_query(
        "SELECT sql AS value FROM sqlite_master WHERE type = 'table' AND name = 'outbox'",
    )
    .load::<OptRow>(conn)
    .map_err(|error| error.to_string())?;
    Ok(rows
        .into_iter()
        .next()
        .and_then(|row| row.value)
        .is_some_and(|sql| {
            !sql.contains("'synced'") || !sql.contains("'delete_prescription_item'")
        }))
}

fn migrate_outbox(conn: &mut SqliteConnection) -> Result<(), String> {
    immediate(conn, |conn| {
        exec(conn, "ALTER TABLE outbox RENAME TO outbox_old")?;
        exec(
        conn,
        "CREATE TABLE outbox (id TEXT PRIMARY KEY, operation TEXT NOT NULL CHECK (operation IN ('create_patient','update_patient','create_template','publish_template_version','create_prescription','update_prescription','upsert_prescription_item','delete_prescription_item','reorder_prescription_items')), entity_type TEXT NOT NULL, entity_id TEXT NOT NULL, payload_json TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','failed','synced')), attempts INTEGER NOT NULL DEFAULT 0, next_retry_at TEXT, last_error TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
    )?;
        exec(
        conn,
        "INSERT INTO outbox (id, operation, entity_type, entity_id, payload_json, status, attempts, next_retry_at, last_error, created_at, updated_at) SELECT id, operation, entity_type, entity_id, payload_json, status, attempts, next_retry_at, last_error, created_at, updated_at FROM outbox_old",
    )?;
        exec(conn, "DROP TABLE outbox_old")?;
        exec(
            conn,
            "CREATE INDEX IF NOT EXISTS idx_outbox_pending ON outbox (status, created_at)",
        )
    })
}

pub fn open_local_db() -> Result<SqliteConnection, String> {
    let dir = app_data_dir();
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| error.to_string())?;
    }
    let path = dir.join("desktop-local.sqlite");
    let mut conn =
        SqliteConnection::establish(&path.to_string_lossy()).map_err(|error| error.to_string())?;
    exec(&mut conn, "PRAGMA foreign_keys=ON")?;
    exec(&mut conn, "PRAGMA journal_mode=WAL")?;
    exec(&mut conn, "PRAGMA busy_timeout=5000")?;
    initialize_local_db(&mut conn)?;
    evict_expired(&mut conn)?;
    Ok(conn)
}

fn initialize_local_db(conn: &mut SqliteConnection) -> Result<(), String> {
    use diesel::connection::SimpleConnection;
    let version = |conn: &mut SqliteConnection| {
        diesel::sql_query("SELECT user_version AS value FROM pragma_user_version")
            .get_result::<IntRow>(conn)
            .map(|row| row.value)
            .map_err(|error| error.to_string())
    };
    if version(conn)? >= 4 {
        return Ok(());
    }
    conn.batch_execute(SCHEMA)
        .map_err(|error| error.to_string())?;
    let _ = conn.batch_execute(
        "ALTER TABLE patients ADD COLUMN medical_record_no TEXT; \
         ALTER TABLE patients ADD COLUMN allergies TEXT; \
         ALTER TABLE prescriptions ADD COLUMN recetario_type TEXT NOT NULL DEFAULT 'ambulatorio'; \
         ALTER TABLE prescriptions ADD COLUMN validity_days INTEGER; \
         ALTER TABLE prescriptions ADD COLUMN warning_signs TEXT; \
         ALTER TABLE prescription_items ADD COLUMN quantity_number INTEGER;",
    );
    if outbox_needs_migration(conn)? {
        migrate_outbox(conn)?;
    }
    migrate_draft_conflicts(conn)?;
    immediate(conn, |conn| {
        if version(conn)? >= 4 {
            return Ok(());
        }
        conn.batch_execute(
            "ALTER TABLE templates ADD COLUMN clinic_id TEXT;
             ALTER TABLE asset_cache ADD COLUMN clinic_id TEXT;
             ALTER TABLE outbox ADD COLUMN clinic_id TEXT;
             ALTER TABLE outbox ADD COLUMN actor_id TEXT;
             CREATE INDEX idx_outbox_scope ON outbox(clinic_id, actor_id, status, created_at);

             WITH origins(id, clinic) AS (
                 SELECT id, owner_id FROM templates WHERE owner_type = 'clinic'
                 UNION ALL SELECT template_id, clinic_id FROM template_drafts
                 UNION ALL SELECT server_template_id, clinic_id FROM template_drafts
                 UNION ALL SELECT v.template_id, p.clinic_id FROM template_versions v
                     JOIN prescriptions p ON p.template_version_id = v.id
             )
             UPDATE templates SET clinic_id = (
                 SELECT MIN(clinic) FROM origins WHERE origins.id = templates.id
                 HAVING COUNT(DISTINCT clinic) = 1
             );

             WITH origins(id, clinic) AS (
                 SELECT id, clinic_id FROM assets
                 UNION ALL SELECT json_extract(a.value, '$.id'), p.clinic_id
                     FROM prescriptions p, json_each(p.issued_snapshot_json, '$.assets') a
             )
             UPDATE asset_cache SET clinic_id = (
                 SELECT MIN(clinic) FROM origins WHERE origins.id = asset_cache.asset_id
                 HAVING COUNT(DISTINCT clinic) = 1
             );

             WITH work AS (
                 SELECT id, operation, entity_id,
                     CASE WHEN json_valid(payload_json) THEN payload_json END AS payload
                 FROM outbox
             ), origins AS (
                 SELECT w.id, json_extract(payload, '$.createdBy') AS actor,
                     json_extract(payload, '$.clinicId') AS declared,
                     CASE w.operation
                         WHEN 'create_patient' THEN p.clinic_id
                         WHEN 'update_patient' THEN p.clinic_id
                         WHEN 'create_template' THEN t.clinic_id
                         WHEN 'publish_template_version' THEN t.clinic_id
                         ELSE r.clinic_id
                     END AS clinic
                 FROM work w
                 LEFT JOIN patients p ON p.id = w.entity_id
                     AND p.id = COALESCE(json_extract(payload, '$.patientId'), json_extract(payload, '$.clientId'), w.entity_id)
                 LEFT JOIN template_versions v ON v.id = w.entity_id
                     AND v.id = json_extract(payload, '$.versionId')
                 LEFT JOIN templates t ON t.id = CASE WHEN w.operation = 'create_template' THEN w.entity_id ELSE v.template_id END
                     AND t.id = COALESCE(json_extract(payload, '$.templateId'), json_extract(payload, '$.clientId'), w.entity_id)
                     AND t.owner_id = COALESCE(json_extract(payload, '$.ownerId'), t.owner_id)
                     AND t.owner_type = COALESCE(json_extract(payload, '$.ownerType'), t.owner_type)
                 LEFT JOIN prescriptions r ON r.id = COALESCE(json_extract(payload, '$.prescriptionId'), w.entity_id)
                     AND w.entity_id = COALESCE(json_extract(payload, '$.itemId'), r.id)
                 LEFT JOIN sync_meta s ON s.key = 'prescription_scope:' || r.id
                 WHERE s.value IS NULL OR CASE WHEN json_valid(s.value) THEN
                     json_extract(s.value, '$[1]') = json_extract(payload, '$.createdBy')
                     AND json_extract(s.value, '$[2]') = r.clinic_id END
             )
             UPDATE outbox SET clinic_id = origins.clinic, actor_id = origins.actor
             FROM origins WHERE outbox.id = origins.id
                 AND typeof(origins.actor) = 'text' AND origins.actor <> ''
                 AND origins.clinic <> '' AND (declared IS NULL OR declared = origins.clinic);
             PRAGMA user_version=4;",
        )
        .map_err(|error| error.to_string())
    })
}

fn json_rows(conn: &mut SqliteConnection, sql: &str) -> Result<Vec<Value>, String> {
    let rows: Vec<JsonRow> = diesel::sql_query(sql)
        .load(conn)
        .map_err(|error| error.to_string())?;
    rows.into_iter()
        .map(|row| serde_json::from_str(&row.row_json).map_err(|error| error.to_string()))
        .collect()
}

fn sql_scalar(value: &Value) -> String {
    match value {
        Value::Null => "NULL".to_owned(),
        Value::Bool(flag) => {
            if *flag {
                "1".to_owned()
            } else {
                "0".to_owned()
            }
        }
        Value::Number(number) => number.to_string(),
        Value::String(text) => format!("'{}'", text.replace('\'', "''")),
        Value::Array(_) | Value::Object(_) => format!(
            "'{}'",
            serde_json::to_string(value)
                .unwrap_or_default()
                .replace('\'', "''")
        ),
    }
}

fn upsert_json(
    conn: &mut SqliteConnection,
    table: &str,
    columns: &[&str],
    value: &Value,
) -> Result<(), String> {
    let mut insert_columns = String::new();
    let mut insert_values = String::new();
    for (index, column) in columns.iter().enumerate() {
        if index > 0 {
            insert_columns.push_str(", ");
            insert_values.push_str(", ");
        }
        insert_columns.push_str(column);
        insert_values.push_str(&sql_scalar(&value[*column]));
    }
    let mut updates = String::new();
    for column in columns.iter().filter(|column| **column != "id") {
        if !updates.is_empty() {
            updates.push_str(", ");
        }
        updates.push_str(&format!("{column} = excluded.{column}"));
    }
    let guard = match table {
        "templates" => " WHERE clinic_id = excluded.clinic_id AND owner_id = excluded.owner_id AND owner_type = excluded.owner_type",
        "patients" | "assets" | "prescriptions" => " WHERE clinic_id = excluded.clinic_id",
        "template_versions" => " WHERE template_id = excluded.template_id",
        "prescription_items" => " WHERE prescription_id = excluded.prescription_id",
        _ => "",
    };
    let source = if matches!(table, "patients" | "templates" | "template_versions") {
        let id = value["id"].as_str().ok_or("Registro inválido.")?;
        let key = format!("'{}'", id.replace('\'', "''"));
        format!("SELECT {insert_values} WHERE NOT EXISTS ({})", pending_operations(&key))
    } else {
        format!("VALUES ({insert_values})")
    };
    let sql = format!(
        "INSERT INTO {table} ({insert_columns}) {source} ON CONFLICT(id) DO UPDATE SET {updates}{guard}"
    );
    if diesel::sql_query(sql)
        .execute(conn)
        .map_err(|error| error.to_string())?
        != 1
    {
        return Err("El registro no está disponible o tiene cambios locales pendientes.".to_owned());
    }
    Ok(())
}

fn meta_key<'a>(
    conn: &mut SqliteConnection,
    key: &'a str,
) -> Result<std::borrow::Cow<'a, str>, String> {
    if !matches!(key, "sync_cursor" | "last_synced_at" | "image_quota") {
        return Ok(key.into());
    }
    let scope = current_draft_scope(conn)?;
    Ok(format!("{key}:{}", json!([scope.clinic_id, scope.actor_id])).into())
}

pub fn set_meta(conn: &mut SqliteConnection, key: &str, value: &str) -> Result<(), String> {
    let key = meta_key(conn, key)?;
    diesel::sql_query(
        "INSERT INTO sync_meta (key, value, updated_at) VALUES (:key, :value, :updated_at) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind::<Text, _>(key.as_ref())
    .bind::<Text, _>(value)
    .bind::<Text, _>(now().as_str())
    .execute(conn)
    .map(|_| ())
    .map_err(|error| error.to_string())
}

pub fn get_meta(conn: &mut SqliteConnection, key: &str) -> Result<Option<String>, String> {
    let key = meta_key(conn, key)?;
    let rows = diesel::sql_query("SELECT value AS value FROM sync_meta WHERE key = :key")
        .bind::<Text, _>(key.as_ref())
        .load::<OptRow>(conn)
        .map_err(|error| error.to_string())?;
    Ok(rows.into_iter().next().and_then(|row| row.value))
}
pub struct LocalSession {
    pub token: String,
    pub user: Value,
    pub profile: Option<Value>,
}
pub fn save_local_session(
    token: &str,
    user: &Value,
    profile: Option<&Value>,
    expires_at: &str,
    assurance: &str,
) -> Result<(), String> {
    save_local_session_in(&mut open_local_db()?, token, user, profile, expires_at, assurance)
}

pub(crate) fn save_local_session_in(
    conn: &mut SqliteConnection,
    token: &str,
    user: &Value,
    profile: Option<&Value>,
    expires_at: &str,
    assurance: &str,
) -> Result<(), String> {
    if token.is_empty() || session_user_id(user).is_none() || !unexpired(expires_at) {
        return Err("Sesión local inválida.".to_owned());
    }
    let proof = assurance_proof(assurance, token).ok_or("Sesión local inválida.")?;
    immediate(conn, |conn| {
        set_meta(conn, "session_token", token)?;
        set_meta(conn, "session_user", &user.to_string())?;
        set_session_profile(conn, profile)?;
        set_meta(conn, "session_expires_at", expires_at)?;
        set_meta(conn, "session_assurance", &proof)?;
        delete_meta(conn, "session_mfa_verified")
    })
}

fn assurance_proof(assurance: &str, token: &str) -> Option<String> {
    matches!(assurance, "password_only" | "mfa_verified")
        .then(|| format!("{assurance}:{:x}", Sha256::digest(token.as_bytes())))
}

fn session_user_id(user: &Value) -> Option<&str> {
    user["id"].as_str().filter(|id| !id.is_empty())
}

fn unexpired(expires_at: &str) -> bool {
    DateTime::parse_from_rfc3339(expires_at).is_ok_and(|when| when > Utc::now())
}

fn set_session_profile(conn: &mut SqliteConnection, profile: Option<&Value>) -> Result<(), String> {
    match profile {
        Some(profile) => set_meta(conn, "session_profile", &profile.to_string()),
        None => delete_meta(conn, "session_profile"),
    }
}

pub fn refresh_local_session(
    token: &str,
    user: &Value,
    profile: Option<&Value>,
) -> Result<(), String> {
    refresh_local_session_in(&mut open_local_db()?, token, user, profile)
}

pub(crate) fn refresh_local_session_in(
    conn: &mut SqliteConnection,
    token: &str,
    user: &Value,
    profile: Option<&Value>,
) -> Result<(), String> {
    immediate(conn, |conn| {
        let saved = get_meta(conn, "session_user")?
            .and_then(|s| serde_json::from_str::<Value>(&s).ok());
        if read_local_session_token_in(conn)?.as_deref() != Some(token)
            || session_user_id(user).is_none()
            || saved.as_ref().and_then(session_user_id) != session_user_id(user)
        {
            return Err("La sesión cambió durante la sincronización.".to_owned());
        }
        set_session_profile(conn, profile)
    })
}

pub fn read_local_session_token() -> Option<String> {
    read_local_session_token_in(&mut open_local_db().ok()?).ok().flatten()
}

pub(crate) fn read_local_session_token_in(conn: &mut SqliteConnection) -> Result<Option<String>, String> {
    Ok(get_meta(conn, "session_token")?.filter(|token| !token.is_empty()))
}

pub fn load_local_session() -> Option<LocalSession> {
    load_local_session_in(&mut open_local_db().ok()?).ok().flatten()
}

#[derive(QueryableByName)]
struct SessionRow {
    #[diesel(sql_type = Nullable<Text>)]
    token: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    user_json: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    profile_json: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    expires_at: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    proof: Option<String>,
}

pub(crate) fn load_local_session_in(
    conn: &mut SqliteConnection,
) -> Result<Option<LocalSession>, String> {
    let row = diesel::sql_query(
        "SELECT (SELECT value FROM sync_meta WHERE key = 'session_token') AS token, \
                (SELECT value FROM sync_meta WHERE key = 'session_user') AS user_json, \
                (SELECT value FROM sync_meta WHERE key = 'session_profile') AS profile_json, \
                (SELECT value FROM sync_meta WHERE key = 'session_expires_at') AS expires_at, \
                (SELECT value FROM sync_meta WHERE key = 'session_assurance') AS proof",
    )
    .get_result::<SessionRow>(conn)
    .map_err(|error| error.to_string())?;
    Ok((|| {
        let token = row.token.filter(|token| !token.is_empty())?;
        if !row.expires_at.as_deref().is_some_and(unexpired) {
            return None;
        }
        let proof = row.proof?;
        let (assurance, _) = proof.split_once(':')?;
        if assurance_proof(assurance, &token)? != proof {
            return None;
        }
        let user = serde_json::from_str(row.user_json.as_deref()?).ok()?;
        session_user_id(&user)?;
        let profile = row.profile_json.as_deref().and_then(|s| serde_json::from_str(s).ok());
        Some(LocalSession { token, user, profile })
    })())
}

pub fn clear_local_session() {
    if let Ok(mut conn) = open_local_db() {
        let _ = clear_local_session_in(&mut conn);
    }
}

pub(crate) fn clear_local_session_in(conn: &mut SqliteConnection) -> Result<(), String> {
    exec(
        conn,
        "DELETE FROM sync_meta WHERE key IN ('session_token', 'session_user', 'session_profile', \
         'session_expires_at', 'session_assurance', 'session_mfa_verified')",
    )
}
fn delete_meta(conn: &mut SqliteConnection, key: &str) -> Result<(), String> {
    diesel::sql_query("DELETE FROM sync_meta WHERE key = :key")
        .bind::<Text, _>(key)
        .execute(conn)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub fn cache_clinic(conn: &mut SqliteConnection, clinic: &Value) -> Result<(), String> {
    require_clinic(conn, &clinic["id"])?;
    upsert_json(
        conn,
        "clinics",
        &[
            "id",
            "name",
            "address",
            "phone",
            "logo_asset_id",
            "timezone",
            "llm_url_template",
            "retention_days",
            "server_retention_until",
            "data_grace_ends_at",
            "created_at",
            "updated_at",
            "created_by",
        ],
        clinic,
    )
}

pub(crate) fn cache_patient_record(
    conn: &mut SqliteConnection,
    patient: &crate::api::Patient,
    scope: &crate::http::PracticeScope,
) -> Result<(), String> {
    cache_patient(conn, &json!({
        "id": patient.id,
        "clinic_id": scope.clinic_id,
        "full_name": patient.full_name,
        "national_id": patient.national_id,
        "birth_date": patient.birth_date,
        "sex": patient.sex,
        "phone": patient.phone,
        "notes": patient.notes,
        "medical_record_no": patient.medical_record_no,
        "allergies": patient.allergies,
        "client_id": Value::Null,
        "deleted_at": Value::Null,
        "created_at": patient.created_at,
        "updated_at": patient.updated_at,
        "created_by": scope.profile_id,
    }))
}

pub fn cache_patient(conn: &mut SqliteConnection, patient: &Value) -> Result<(), String> {
    require_clinic(conn, &patient["clinic_id"])?;
    upsert_json(
        conn,
        "patients",
        &[
            "id",
            "clinic_id",
            "full_name",
            "national_id",
            "birth_date",
            "sex",
            "phone",
            "notes",
            "medical_record_no",
            "allergies",
            "client_id",
            "deleted_at",
            "created_at",
            "updated_at",
            "created_by",
        ],
        patient,
    )
}

pub fn cache_template(conn: &mut SqliteConnection, template: &Value) -> Result<(), String> {
    let scope = current_draft_scope(conn)?;
    if template
        .get("clinic_id")
        .is_some_and(|id| id != &scope.clinic_id)
        || !template_allowed(
            &scope,
            template["owner_type"].as_str().unwrap_or_default(),
            template["owner_id"].as_str().unwrap_or_default(),
        )
    {
        return Err("Plantilla no disponible en esta práctica.".to_owned());
    }
    let mut template = template.clone();
    template["clinic_id"] = Value::String(scope.clinic_id);
    upsert_json(
        conn,
        "templates",
        &[
            "id",
            "clinic_id",
            "owner_type",
            "owner_id",
            "name",
            "current_version_id",
            "status",
            "client_id",
            "created_at",
            "updated_at",
            "created_by",
        ],
        &template,
    )
}

pub fn cache_template_version(conn: &mut SqliteConnection, version: &Value) -> Result<(), String> {
    let template_id = version["template_id"].as_str().ok_or("Plantilla inválida.")?;
    if !template_access(conn, template_id, false)? {
        return Err("Plantilla no disponible en esta práctica.".to_owned());
    }
    upsert_json(
        conn,
        "template_versions",
        &[
            "id",
            "template_id",
            "version_no",
            "doc_json",
            "variables_spec",
            "theme",
            "status",
            "created_at",
            "updated_at",
            "created_by",
        ],
        version,
    )
}

pub fn cache_prescription(conn: &mut SqliteConnection, prescription: &Value) -> Result<(), String> {
    let id = prescription
        .get("id")
        .and_then(Value::as_str)
        .ok_or("Receta inválida.")?;
    if has_pending_outbox(conn, id)? {
        return Err("La receta tiene cambios locales pendientes.".to_owned());
    }
    cache_prescription_unchecked(conn, prescription)?;
    if let Some(revision) = prescription.get("revision").and_then(Value::as_i64) {
        let mut state = load_draft_state(conn, id)?;
        state["baseRevision"] = json!(revision);
        state["state"] = json!("clean");
        save_draft_state(conn, id, &state)?;
    }
    Ok(())
}

fn cache_prescription_unchecked(
    conn: &mut SqliteConnection,
    prescription: &Value,
) -> Result<(), String> {
    let identity = local_identity(conn)?.ok_or_else(|| "Sesión local no disponible.".to_owned())?;
    let row = json!({"clinicId": prescription.get("clinic_id"), "doctorId": prescription.get("doctor_id"), "status": prescription.get("status")});
    if !permitted(&identity, &row, "read") {
        return Err("Receta no encontrada en la caché local.".to_owned());
    }
    let id = prescription
        .get("id")
        .and_then(Value::as_str)
        .ok_or("Receta inválida.")?;
    let mut prescription = prescription.clone();
    let existing =
        diesel::sql_query("SELECT issued_snapshot_json AS value FROM prescriptions WHERE id = ?")
            .bind::<Text, _>(id)
            .load::<OptRow>(conn)
            .map_err(|error| error.to_string())?
            .into_iter()
            .next()
            .and_then(|row| row.value);
    let incoming = prescription
        .get("issued_snapshot")
        .filter(|value| !value.is_null())
        .cloned();
    let parsed = incoming
        .as_ref()
        .map(|snapshot| serde_json::from_value::<crate::api::IssuedSnapshot>(snapshot.clone()))
        .transpose()
        .map_err(|_| "La instantánea de emisión es inválida.".to_owned())?;
    if let Some(snapshot) = &parsed {
        snapshot.validate_structure()?;
        if snapshot.prescription_id != id
            || snapshot.clinic_id
                != prescription
                    .get("clinic_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            || snapshot.patient_id
                != prescription
                    .get("patient_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            || prescription.get("rx_number").and_then(Value::as_i64)
                != Some(i64::from(snapshot.rx_number))
            || prescription.get("signed_at").and_then(Value::as_str)
                != Some(snapshot.issued_at.as_str())
        {
            return Err("La instantánea no corresponde a la receta.".to_owned());
        }
    }
    if let Some(existing) = existing {
        let original: crate::api::IssuedSnapshot = serde_json::from_str(&existing)
            .map_err(|_| "La instantánea de emisión es inválida.".to_owned())?;
        if parsed.as_ref() != Some(&original) {
            return Err("La instantánea emitida no coincide con el documento guardado.".to_owned());
        }
    }
    prescription["issued_snapshot_json"] = incoming.unwrap_or(Value::Null);
    prescription["verification_json"] = prescription
        .get("verification")
        .cloned()
        .unwrap_or(Value::Null);
    upsert_json(
        conn,
        "prescriptions",
        &[
            "id",
            "patient_id",
            "doctor_id",
            "clinic_id",
            "template_version_id",
            "status",
            "revision",
            "rx_number",
            "diagnosis",
            "validity",
            "recetario_type",
            "validity_days",
            "warning_signs",
            "instructions",
            "signed_at",
            "issued_snapshot_json",
            "verification_json",
            "synced_at",
            "voided_at",
            "void_reason",
            "client_id",
            "supersedes_id",
            "created_at",
            "updated_at",
            "created_by",
        ],
        &prescription,
    )?;
    let scope = local_scope(conn)?.ok_or("Sesión local no disponible.")?;
    set_meta(conn, &format!("prescription_scope:{id}"), &scope)
}

pub fn cache_asset_meta(conn: &mut SqliteConnection, asset: &Value) -> Result<(), String> {
    require_clinic(conn, &asset["clinic_id"])?;
    upsert_json(
        conn,
        "assets",
        &[
            "id",
            "clinic_id",
            "object_key",
            "owner_type",
            "owner_id",
            "kind",
            "original_name",
            "content_type",
            "size_bytes",
            "sha256",
            "width",
            "height",
            "status",
            "deleted_at",
            "created_at",
            "updated_at",
            "created_by",
        ],
        asset,
    )
}

pub fn cache_prescription_item(conn: &mut SqliteConnection, item: &Value) -> Result<(), String> {
    let prescription_id = item
        .get("prescription_id")
        .and_then(Value::as_str)
        .ok_or("Medicamento inválido.")?;
    if get_prescription(conn, prescription_id)?.is_none() {
        return Err("Receta no encontrada en la caché local.".to_owned());
    }
    if has_pending_outbox(conn, prescription_id)? {
        return Err("La receta tiene cambios locales pendientes.".to_owned());
    }
    cache_prescription_item_unchecked(conn, item)
}

fn cache_prescription_item_unchecked(
    conn: &mut SqliteConnection,
    item: &Value,
) -> Result<(), String> {
    upsert_json(
        conn,
        "prescription_items",
        &[
            "id",
            "prescription_id",
            "position",
            "med_name",
            "dose",
            "route",
            "frequency",
            "duration",
            "quantity",
            "quantity_number",
            "notes",
            "created_at",
            "updated_at",
            "created_by",
        ],
        item,
    )
}

pub fn has_pending_outbox(conn: &mut SqliteConnection, entity_id: &str) -> Result<bool, String> {
    Ok(pending_outbox_for(conn, entity_id)? || draft_state_protected(conn, entity_id)?)
}

pub(crate) fn has_unacknowledged_draft_changes(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<bool, String> {
    let state = load_draft_state(conn, id)?;
    Ok(pending_outbox_for(conn, id)?
        || state
            .get("state")
            .and_then(Value::as_str)
            .is_some_and(|state| state != "clean")
        || state
            .get("pendingChoice")
            .is_some_and(|value| !value.is_null()))
}

fn require_clinic(conn: &mut SqliteConnection, clinic: &Value) -> Result<(), String> {
    if clinic.as_str() != Some(current_draft_scope(conn)?.clinic_id.as_str()) {
        return Err("El registro no pertenece a esta práctica.".to_owned());
    }
    Ok(())
}

fn pending_operations(key: &str) -> String {
    format!(
        "SELECT 1 FROM outbox WHERE status IN ('pending', 'failed') AND \
         (entity_id = {key} OR CASE WHEN json_valid(payload_json) THEN \
          json_extract(payload_json, '$.prescriptionId') = {key} OR json_extract(payload_json, '$.templateId') = {key} END \
          OR (entity_type = 'prescription_item' AND entity_id IN \
              (SELECT id FROM prescription_items WHERE prescription_id = {key})))"
    )
}

fn pending_outbox_for(conn: &mut SqliteConnection, entity_id: &str) -> Result<bool, String> {
    diesel::sql_query(format!("SELECT EXISTS({}) AS value", pending_operations("?1")))
        .bind::<Text, _>(entity_id)
        .get_result::<IntRow>(conn)
        .map(|row| row.value != 0)
        .map_err(|error| error.to_string())
}

fn check_pending_owner(
    conn: &mut SqliteConnection,
    entity_id: &str,
    scope: &DraftScope,
) -> Result<(), String> {
    let foreign = diesel::sql_query(format!(
        "SELECT EXISTS({} AND (clinic_id IS NOT ?2 OR actor_id IS NOT ?3)) AS value",
        pending_operations("?1")
    ))
    .bind::<Text, _>(entity_id)
    .bind::<Text, _>(&scope.clinic_id)
    .bind::<Text, _>(&scope.actor_id)
    .get_result::<IntRow>(conn)
    .map_err(|error| error.to_string())?;
    if foreign.value != 0 {
        return Err("No se pudo confirmar el origen de los cambios pendientes.".to_owned());
    }
    Ok(())
}

pub fn list_patients(conn: &mut SqliteConnection) -> Result<Vec<Value>, String> {
    let Some(scope) = active_scope(conn)? else {
        return Ok(Vec::new());
    };
    json_rows(
        conn,
        &format!("SELECT json_object('id', id, 'clinicId', clinic_id, 'fullName', full_name, \
         'nationalId', national_id, 'birthDate', birth_date, 'sex', sex, 'phone', phone, \
         'notes', notes, 'medicalRecordNo', medical_record_no, 'allergies', allergies, \
         'createdAt', created_at, 'updatedAt', updated_at, 'createdBy', created_by) AS row_json \
         FROM patients WHERE deleted_at IS NULL AND clinic_id = '{}' \
         AND NOT EXISTS (SELECT 1 FROM outbox o WHERE o.entity_id = patients.id AND o.status <> 'synced' \
             AND (o.clinic_id IS NOT patients.clinic_id OR o.actor_id IS NOT '{}')) ORDER BY full_name",
            scope.clinic_id.replace('\'', "''"), scope.actor_id.replace('\'', "''")),
    )
}

pub fn get_clinic(conn: &mut SqliteConnection, id: &str) -> Result<Option<Value>, String> {
    if active_scope(conn)?.is_none_or(|scope| scope.clinic_id != id) {
        return Ok(None);
    }
    let rows = json_rows(
        conn,
        &format!(
            "SELECT json_object('name', name, 'address', address, 'phone', phone) AS row_json \
             FROM clinics WHERE id = '{}'",
            id.replace('\'', "''")
        ),
    )?;
    Ok(rows.into_iter().next())
}

pub fn list_templates(conn: &mut SqliteConnection) -> Result<Vec<Value>, String> {
    let Some(scope) = active_scope(conn)? else {
        return Ok(Vec::new());
    };
    let rows = json_rows(
        conn,
        &format!("SELECT json_object('id', templates.id, 'ownerType', templates.owner_type, 'ownerId', templates.owner_id, \
         'name', templates.name, 'currentVersionId', templates.current_version_id, 'status', templates.status, \
         'createdAt', templates.created_at, 'updatedAt', templates.updated_at, \
         'currentVersion', CASE WHEN template_versions.id IS NULL OR EXISTS (SELECT 1 FROM outbox WHERE operation = 'publish_template_version' AND entity_id = template_versions.id AND status IN ('pending', 'failed')) THEN NULL ELSE json_object('id', template_versions.id, 'templateId', template_versions.template_id, 'versionNo', template_versions.version_no, 'docJson', template_versions.doc_json, 'variablesSpec', CASE WHEN json_valid(template_versions.variables_spec) THEN json_extract(template_versions.variables_spec, '$') ELSE template_versions.variables_spec END, 'theme', template_versions.theme, 'status', template_versions.status, 'createdAt', template_versions.created_at, 'updatedAt', template_versions.updated_at) END, \
         'versions', json_array()) AS row_json \
         FROM templates LEFT JOIN template_versions ON template_versions.id = templates.current_version_id \
         AND template_versions.template_id = templates.id WHERE templates.clinic_id = '{}' ORDER BY templates.name",
            scope.clinic_id.replace('\'', "''")),
    )?;
    Ok(rows
        .into_iter()
        .filter(|row| {
            let owner_type = row
                .get("ownerType")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let owner_id = row
                .get("ownerId")
                .and_then(Value::as_str)
                .unwrap_or_default();
            template_allowed(&scope, owner_type, owner_id)
        })
        .collect())
}

pub fn list_template_versions(
    conn: &mut SqliteConnection,
    template_id: &str,
) -> Result<Vec<Value>, String> {
    if !template_access(conn, template_id, false)? {
        return Ok(Vec::new());
    }
    json_rows(
        conn,
        &format!(
            "SELECT json_object('id', id, 'templateId', template_id, 'versionNo', version_no, \
             'status', status, 'createdAt', created_at) AS row_json \
             FROM template_versions WHERE template_id = '{}' ORDER BY version_no",
            template_id.replace('\'', "''")
        ),
    )
}

fn local_identity(conn: &mut SqliteConnection) -> Result<Option<Value>, String> {
    Ok(load_local_session_in(conn)?
        .and_then(|session| session.profile)
        .filter(valid_session_profile))
}

fn valid_session_profile(profile: &Value) -> bool {
    let clinic = profile.pointer("/clinic/id").and_then(Value::as_str);
    profile["accountKind"].as_str() != Some("patient")
        && clinic.is_some_and(|id| !id.is_empty())
        && profile
            .pointer("/profile/id")
            .and_then(Value::as_str)
            .is_some_and(|id| !id.is_empty())
        && profile
            .pointer("/profile/status")
            .is_none_or(|status| status == "active")
        && profile.get("practices").is_none_or(|practices| {
            practices
                .as_array()
                .is_some_and(|rows| rows.iter().any(|row| row["id"].as_str() == clinic))
        })
        && matches!(
            profile["role"].as_str(),
            Some("doctor" | "nursing" | "secretary" | "administrator")
        )
}

fn local_scope(conn: &mut SqliteConnection) -> Result<Option<String>, String> {
    let Some(LocalSession { user, profile: Some(identity), .. }) = load_local_session_in(conn)? else {
        return Ok(None);
    };
    if !valid_session_profile(&identity) {
        return Ok(None);
    }
    Ok(Some(
        json!([
            user.get("id"),
            identity.pointer("/profile/id"),
            identity.pointer("/clinic/id"),
            identity.get("role"),
            identity.pointer("/doctor/id")
        ])
        .to_string(),
    ))
}

pub(crate) fn authorize_create_replay(
    conn: &mut SqliteConnection,
    payload: &Value,
) -> Result<(), String> {
    let identity = local_identity(conn)?.ok_or("Sesión local no disponible.")?;
    let actor = payload.get("createdBy").and_then(Value::as_str);
    let doctor = payload.get("doctorId").and_then(Value::as_str);
    let clinic = payload.get("clinicId").and_then(Value::as_str);
    let recorded_scope = payload
        .get("clientId")
        .and_then(Value::as_str)
        .map(|id| get_meta(conn, &format!("prescription_scope:{id}")))
        .transpose()?
        .flatten();
    if recorded_scope.is_some() && recorded_scope != local_scope(conn)? {
        return Err("La operación pertenece a otra identidad o función.".to_owned());
    }
    let valid = actor.is_some()
        && actor == identity.pointer("/profile/id").and_then(Value::as_str)
        && clinic.is_some()
        && clinic == identity.pointer("/clinic/id").and_then(Value::as_str)
        && match identity.get("role").and_then(Value::as_str) {
            Some("doctor") => {
                doctor.is_some() && doctor == identity.pointer("/doctor/id").and_then(Value::as_str)
            }
            Some("nursing") => doctor.is_none(),
            _ => false,
        };
    if valid {
        Ok(())
    } else {
        Err("La operación pertenece a otra identidad o función.".to_owned())
    }
}

fn permitted(identity: &Value, row: &Value, action: &str) -> bool {
    let field = |v: &Value, name: &str| {
        v.get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let clinic = identity
        .pointer("/clinic/id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let actor = identity
        .pointer("/profile/id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let role = identity
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let doctor = identity
        .pointer("/doctor/id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let status = field(row, "status");
    let owner = row.get("doctorId").and_then(Value::as_str);
    if clinic.is_empty() || actor.is_empty() || field(row, "clinicId") != clinic {
        return false;
    }
    let read = match role {
        "doctor" => {
            !doctor.is_empty() && (owner == Some(doctor) || (owner.is_none() && status == "draft"))
        }
        "nursing" | "administrator" => true,
        "secretary" => matches!(status.as_str(), "signed" | "voided" | "superseded"),
        _ => false,
    };
    read && match action {
        "read" => true,
        "edit" => status == "draft" && matches!(role, "doctor" | "nursing"),
        _ => false,
    }
}

fn authorize_edit(conn: &mut SqliteConnection, row: &Value, actor_id: &str) -> Result<(), String> {
    let identity = local_identity(conn)?
        .ok_or_else(|| "Receta no encontrada en la caché local.".to_owned())?;
    if identity.pointer("/profile/id").and_then(Value::as_str) != Some(actor_id)
        || !permitted(&identity, row, "edit")
    {
        return Err("Receta no encontrada en la caché local.".to_owned());
    }
    Ok(())
}

pub fn list_prescriptions(conn: &mut SqliteConnection, status: &str) -> Result<Vec<Value>, String> {
    let Some(identity) = local_identity(conn)? else {
        return Ok(Vec::new());
    };
    let filter = if status.is_empty() {
        String::new()
    } else if matches!(status, "pending_sync" | "failed") {
        let status = if status == "failed" { "failed" } else { "pending" };
        format!(
            " WHERE EXISTS (SELECT 1 FROM outbox WHERE status = '{status}' AND \
             clinic_id = prescriptions.clinic_id AND actor_id = {} AND \
             (entity_id = prescriptions.id OR CASE WHEN json_valid(payload_json) THEN \
                json_extract(payload_json, '$.prescriptionId') = prescriptions.id END))",
            sql_scalar(&identity["profile"]["id"])
        )
    } else {
        format!(" WHERE status = '{}'", status.replace('\'', "''"))
    };
    let rows = json_rows(
        conn,
        &format!(
            "SELECT json_object('id', id, 'patientId', patient_id, 'patientName', \
             COALESCE((SELECT full_name FROM patients WHERE patients.id = prescriptions.patient_id \
                AND patients.clinic_id = prescriptions.clinic_id), 'Paciente'), \
             'doctorId', doctor_id, 'clinicId', clinic_id, 'templateVersionId', template_version_id, \
             'status', status, 'revision', revision, 'rxNumber', rx_number, \
             'diagnosis', diagnosis, 'validity', validity, 'recetarioType', recetario_type, 'validityDays', validity_days, 'warningSigns', warning_signs, 'instructions', instructions, \
             'signedAt', signed_at, 'issuedSnapshot', json(issued_snapshot_json), 'verification', json(verification_json), 'syncedAt', synced_at, 'voidedAt', voided_at, 'voidReason', void_reason, \
             'clientId', client_id, 'supersedesId', supersedes_id, 'createdAt', created_at, \
             'updatedAt', updated_at, 'createdBy', created_by, 'items', json_array()) AS row_json \
             FROM (SELECT * FROM prescriptions WHERE clinic_id = '{}') AS prescriptions{filter} ORDER BY created_at DESC",
            identity["clinic"]["id"].as_str().unwrap_or_default().replace('\'', "''")
        ),
    )?;
    let Some(scope) = local_scope(conn)? else {
        return Ok(Vec::new());
    };
    let mut allowed = Vec::new();
    for row in rows {
        let id = row.get("id").and_then(Value::as_str).unwrap_or_default();
        if permitted(&identity, &row, "read")
            && get_meta(conn, &format!("prescription_scope:{id}"))?.as_deref()
                == Some(scope.as_str())
        {
            allowed.push(row);
        }
    }
    Ok(allowed)
}

pub fn get_prescription(conn: &mut SqliteConnection, id: &str) -> Result<Option<Value>, String> {
    let rows = list_prescriptions(conn, "")?;
    let Some(mut row) = rows
        .into_iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
    else {
        return Ok(None);
    };
    row["items"] = json!(read_local_items(conn, id)?);
    Ok(Some(row))
}

const HISTORY_UNAVAILABLE: &str =
    "El documento emitido no está disponible en la caché. Conéctate para descargarlo.";

fn issued_snapshot_from_row(found: &Value) -> Result<crate::api::IssuedSnapshot, String> {
    if !matches!(
        found.get("status").and_then(Value::as_str),
        Some("signed" | "voided" | "superseded")
    ) {
        return Err(HISTORY_UNAVAILABLE.to_owned());
    }
    let snapshot = found
        .get("issuedSnapshot")
        .filter(|value| !value.is_null())
        .ok_or_else(|| HISTORY_UNAVAILABLE.to_owned())?;
    let snapshot: crate::api::IssuedSnapshot = serde_json::from_value(snapshot.clone())
        .map_err(|_| "La instantánea de emisión es inválida.".to_owned())?;
    snapshot.validate_structure()?;
    Ok(snapshot)
}

fn read_pinned_image(
    conn: &mut SqliteConnection,
    asset: &crate::api::IssuedSnapshotAsset,
) -> Result<Vec<u8>, String> {
    let missing = "Falta una imagen fijada. Conéctate para descargarla.";
    let scope = current_draft_scope(conn)?;
    let path = diesel::sql_query(
        "SELECT local_path AS value FROM asset_cache WHERE asset_id = ? AND sha256 = ? AND clinic_id = ?",
    )
    .bind::<Text, _>(&asset.id)
    .bind::<Text, _>(&asset.sha256)
    .bind::<Text, _>(scope.clinic_id)
    .load::<TextRow>(conn)
    .map_err(|error| error.to_string())?
    .into_iter()
    .next()
    .ok_or(missing)?;
    let bytes = std::fs::read(path.value).map_err(|_| missing)?;
    if hex::encode(Sha256::digest(&bytes)) != asset.sha256 {
        return Err("La imagen fijada no coincide con la emisión. Descárgala de nuevo.".to_owned());
    }
    Ok(bytes)
}

fn issued_snapshot_assets(
    conn: &mut SqliteConnection,
    snapshot: &crate::api::IssuedSnapshot,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    snapshot
        .assets
        .iter()
        .map(|asset| Ok((asset.id.clone(), read_pinned_image(conn, asset)?)))
        .collect()
}

pub(crate) fn uncached_issued_assets(
    conn: &mut SqliteConnection,
    row: &Value,
) -> Result<Vec<crate::api::IssuedSnapshotAsset>, String> {
    if row["status"].as_str() == Some("draft") {
        return Ok(Vec::new());
    }
    let mut assets = issued_snapshot_from_row(row)?.assets;
    assets.retain(|asset| read_pinned_image(conn, asset).is_err());
    Ok(assets)
}

pub(crate) fn cache_issued_preview_images(
    conn: &mut SqliteConnection,
    assets: &[crate::api::IssuedSnapshotAsset],
    sources: &[crate::api::PreviewImageSource],
    dir: &std::path::Path,
) -> Result<(), String> {
    use base64::Engine;
    for asset in assets {
        let encoded = sources
            .iter()
            .find(|source| source.asset_id == asset.id)
            .and_then(|source| {
                source
                    .data_url
                    .strip_prefix("data:image/png;base64,")
                    .or_else(|| source.data_url.strip_prefix("data:image/jpeg;base64,"))
            })
            .ok_or("Falta una imagen fijada en la respuesta del servidor.")?;
        if encoded.len() > 4 * MAX_ASSET_BYTES.div_ceil(3) {
            return Err("La imagen supera el límite de 10 MB.".to_owned());
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|_| "No se puede leer una imagen fijada.")?;
        cache_image_in(conn, &asset.id, &bytes, &asset.sha256, dir)?;
    }
    Ok(())
}

fn issued_verification<'a>(
    conn: &mut SqliteConnection,
    found: &'a Value,
) -> Result<(&'a str, String), String> {
    let code = found
        .pointer("/verification/code")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or("Falta el código de verificación. Conéctate para actualizar la receta.")?;
    if code.len() != 19
        || !code.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 4 | 9 | 14) {
                byte == b'-'
            } else {
                byte.is_ascii_digit() || (b'A'..=b'F').contains(&byte)
            }
        })
    {
        return Err(
            "El código de verificación es inválido. Conéctate para actualizar la receta."
                .to_owned(),
        );
    }
    let config = get_meta(conn, "pdf_public_base")?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .ok_or("Falta la configuración de verificación. Conéctate para actualizarla.")?;
    let base = config
        .get("base")
        .and_then(Value::as_str)
        .filter(|_| {
            config.get("server").and_then(Value::as_str) == Some(crate::http::api_base().as_str())
        })
        .ok_or("Falta la configuración de verificación. Conéctate para actualizarla.")?;
    let parsed =
        reqwest::Url::parse(base).map_err(|_| "La configuración de verificación es inválida.")?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("La configuración de verificación es inválida.".to_owned());
    }
    Ok((
        code,
        format!("{}/verify/{code}", base.trim_end_matches('/')),
    ))
}

pub(crate) fn offline_pdf_action_input(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<(crate::pdf::PdfInput, String), String> {
    let row = get_prescription(conn, id)?.ok_or(HISTORY_UNAVAILABLE)?;
    let snapshot = issued_snapshot_from_row(&row)?;
    let (code, verify_url) = issued_verification(conn, &row)?;
    let value = |key: &str| {
        snapshot
            .variables
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
            .unwrap_or("")
    };
    let filename = crate::pdf::filename(
        value("patient.name"),
        value("prescription.date"),
        value("doctor.name"),
    );
    Ok((
        crate::pdf::PdfInput {
            assets: issued_snapshot_assets(conn, &snapshot)?,
            margin_mm: crate::forms::template_theme_margin(snapshot.theme.as_deref()),
            doc_json: snapshot.doc_json,
            values: snapshot.variables,
            medications: snapshot.medications,
            rx_number: Some(snapshot.rx_number),
            issued_at: Some(snapshot.issued_at),
            mode: crate::pdf::RenderMode::Final {
                code: code.to_owned(),
                verify_url,
            },
            title: filename.trim_end_matches(".pdf").to_owned(),
        },
        filename,
    ))
}

pub(crate) fn issued_snapshot_preview(
    conn: &mut SqliteConnection,
    found: &Value,
) -> Result<crate::api::PrescriptionPreview, String> {
    use base64::Engine;
    let found = get_prescription(
        conn,
        found
            .get("id")
            .and_then(Value::as_str)
            .ok_or(HISTORY_UNAVAILABLE)?,
    )?
    .ok_or(HISTORY_UNAVAILABLE)?;
    let snapshot = issued_snapshot_from_row(&found)?;
    let (code, verify_url) = issued_verification(conn, &found)?;
    let assets = issued_snapshot_assets(conn, &snapshot)?;
    for (_, bytes) in &assets {
        if printpdf::RawImage::decode_from_bytes(bytes, &mut Vec::new()).is_err() {
            return Err("No se puede leer una imagen fijada. Descárgala de nuevo.".to_owned());
        }
    }
    let data_url = |kind: &str, bytes: &[u8]| {
        format!(
            "data:{kind};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )
    };
    let qr = crate::pdf::qr_png(&verify_url)
        .ok_or("No se pudo generar el código de verificación. Intente nuevamente.")?;
    let image_sources = assets
        .iter()
        .map(|(id, bytes)| crate::api::PreviewImageSource {
            asset_id: id.clone(),
            data_url: data_url(
                if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
                    "image/jpeg"
                } else {
                    "image/png"
                },
                bytes,
            ),
        })
        .collect();
    Ok(crate::api::PrescriptionPreview {
        id: snapshot.prescription_id,
        status: found
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("signed")
            .to_owned(),
        rx_number: Some(snapshot.rx_number),
        verification_code: Some(code.to_owned()),
        issued_at: snapshot.issued_at,
        doc_json: snapshot.doc_json,
        margin_mm: crate::forms::template_theme_margin(snapshot.theme.as_deref()),
        variables: snapshot
            .variables
            .into_iter()
            .map(|(key, value)| crate::api::PreviewVariable { key, value })
            .collect(),
        medications: snapshot.medications,
        qr_data_url: Some(data_url("image/png", &qr)),
        image_sources,
    })
}

pub fn get_template_version(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<Option<Value>, String> {
    let rows = json_rows(
        conn,
        &format!(
            "SELECT json_object('id', id, 'templateId', template_id, 'versionNo', version_no, \
             'docJson', doc_json, 'variablesSpec', variables_spec, 'theme', theme, \
             'status', status, 'createdAt', created_at) AS row_json \
             FROM template_versions WHERE id = '{}'",
            id.replace('\'', "''")
        ),
    )?;
    let Some(version) = rows.into_iter().next() else {
        return Ok(None);
    };
    let template_id = version["templateId"].as_str().ok_or("Plantilla inválida.")?;
    Ok(template_access(conn, template_id, false)?.then_some(version))
}

pub(crate) fn get_prescription_template_version(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<Option<Value>, String> {
    let identity = local_identity(conn)?;
    if identity
        .as_ref()
        .and_then(|identity| identity.pointer("/clinic/id"))
        .and_then(Value::as_str)
        .is_some_and(|clinic_id| id == crate::forms::standard_prescription_version_id(clinic_id))
    {
        let doc_json = serde_json::to_string(&crate::forms::standard_prescription_document())
            .map_err(|error| error.to_string())?;
        return Ok(Some(json!({"docJson": doc_json, "theme": null})));
    }
    get_template_version(conn, id)
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocalTemplateDraft {
    pub template_id: String,
    pub actor_id: String,
    pub clinic_id: String,
    pub owner_type: String,
    pub owner_id: String,
    pub server_template_id: Option<String>,
    pub base_version_id: Option<String>,
    pub base_updated_at: Option<String>,
    pub base_status: Option<String>,
    pub doc_json: String,
    pub theme: String,
    pub unsynced: bool,
    pub updated_at: String,
}

struct DraftScope {
    actor_id: String,
    clinic_id: String,
    role: String,
    doctor_id: String,
    solo_owner: bool,
}

fn active_scope(conn: &mut SqliteConnection) -> Result<Option<DraftScope>, String> {
    Ok(local_identity(conn)?.map(|identity| DraftScope {
        actor_id: identity["profile"]["id"].as_str().unwrap_or_default().to_owned(),
        clinic_id: identity["clinic"]["id"].as_str().unwrap_or_default().to_owned(),
        role: identity["role"].as_str().unwrap_or_default().to_owned(),
        doctor_id: identity["doctor"]["id"].as_str().unwrap_or_default().to_owned(),
        solo_owner: identity["soloOwner"].as_bool() == Some(true),
    }))
}

fn current_draft_scope(conn: &mut SqliteConnection) -> Result<DraftScope, String> {
    active_scope(conn)?.ok_or_else(|| "Sesión local no disponible.".to_owned())
}

fn draft_owner_allowed(scope: &DraftScope, owner_type: &str, owner_id: &str) -> bool {
    match owner_type {
        "doctor" => {
            scope.role == "doctor" && !scope.doctor_id.is_empty() && scope.doctor_id == owner_id
        }
        "clinic" => (scope.role == "administrator" || scope.solo_owner) && scope.clinic_id == owner_id,
        _ => false,
    }
}

fn template_allowed(scope: &DraftScope, owner_type: &str, owner_id: &str) -> bool {
    draft_owner_allowed(scope, owner_type, owner_id)
        || (owner_type == "clinic"
            && owner_id == scope.clinic_id
            && matches!(scope.role.as_str(), "doctor" | "nursing"))
}

fn template_access(
    conn: &mut SqliteConnection,
    id: &str,
    write: bool,
) -> Result<bool, String> {
    let Some(scope) = active_scope(conn)? else {
        return Ok(false);
    };
    let rows = json_rows(
        conn,
        &format!(
            "SELECT json_object('type', owner_type, 'owner', owner_id) AS row_json \
             FROM templates WHERE id = '{}' AND clinic_id = '{}'",
            id.replace('\'', "''"),
            scope.clinic_id.replace('\'', "''")
        ),
    )?;
    Ok(rows.first().is_some_and(|row| {
        let kind = row["type"].as_str().unwrap_or_default();
        let owner = row["owner"].as_str().unwrap_or_default();
        if write {
            draft_owner_allowed(&scope, kind, owner)
        } else {
            template_allowed(&scope, kind, owner)
        }
    }))
}

fn draft_from_value(value: &Value) -> LocalTemplateDraft {
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    LocalTemplateDraft {
        template_id: text("templateId"),
        actor_id: text("actorId"),
        clinic_id: text("clinicId"),
        owner_type: text("ownerType"),
        owner_id: text("ownerId"),
        server_template_id: value
            .get("serverTemplateId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        base_version_id: value
            .get("baseVersionId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        base_updated_at: value
            .get("baseUpdatedAt")
            .and_then(Value::as_str)
            .map(str::to_owned),
        base_status: value
            .get("baseStatus")
            .and_then(Value::as_str)
            .map(str::to_owned),
        doc_json: text("docJson"),
        theme: text("theme"),
        unsynced: value.get("unsynced").and_then(Value::as_i64) != Some(0),
        updated_at: text("updatedAt"),
    }
}

fn draft_row(
    conn: &mut SqliteConnection,
    template_id: &str,
    actor_id: &str,
) -> Result<Option<LocalTemplateDraft>, String> {
    let rows = json_rows(
        conn,
        &format!(
            "SELECT json_object('templateId', template_id, 'actorId', actor_id, 'clinicId', clinic_id, \
             'ownerType', owner_type, 'ownerId', owner_id, 'serverTemplateId', server_template_id, \
             'baseVersionId', base_version_id, 'baseUpdatedAt', base_updated_at, 'baseStatus', base_status, \
             'docJson', doc_json, 'theme', theme, 'unsynced', unsynced, 'updatedAt', updated_at) AS row_json \
             FROM template_drafts WHERE template_id = '{}' AND actor_id = '{}'",
            template_id.replace('\'', "''"),
            actor_id.replace('\'', "''")
        ),
    )?;
    Ok(rows.first().map(draft_from_value))
}

pub fn save_template_draft(
    conn: &mut SqliteConnection,
    template_id: &str,
    owner_type: &str,
    owner_id: &str,
    doc_json: &str,
    theme: &str,
    base_version_id: Option<&str>,
    base_updated_at: Option<&str>,
    base_status: Option<&str>,
    actor_id: &str,
) -> Result<LocalTemplateDraft, String> {
    if template_id.trim().is_empty() {
        return Err("No se pudo identificar la plantilla.".to_owned());
    }
    if crate::forms::parse_document(doc_json).is_err() {
        return Err("El documento de la plantilla no se pudo leer.".to_owned());
    }
    immediate(conn, |conn| {
        let scope = current_draft_scope(conn)?;
        if scope.actor_id != actor_id {
            return Err("El borrador local pertenece a otra sesión.".to_owned());
        }
        if !draft_owner_allowed(&scope, owner_type, owner_id)
            || !template_access(conn, template_id, true)?
        {
            return Err("No puedes editar plantillas de otra clínica o función.".to_owned());
        }
        let mut target_id = template_id.to_owned();
        let mut existing = draft_row(conn, template_id, &scope.actor_id)?;
        if existing.is_none() {
            let local_id = diesel::sql_query(
                "SELECT local_template_id AS value FROM template_server_links WHERE server_template_id = ?",
            )
            .bind::<Text, _>(template_id)
            .load::<OptRow>(conn)
            .map_err(|error| error.to_string())?
            .into_iter()
            .next()
            .and_then(|row| row.value);
            if let Some(local_id) = local_id {
                if let Some(found) = draft_row(conn, &local_id, &scope.actor_id)? {
                    target_id = local_id;
                    existing = Some(found);
                }
            }
        }
        if let Some(existing) = existing.as_ref() {
            if existing.clinic_id != scope.clinic_id
                || existing.owner_type != owner_type
                || existing.owner_id != owner_id
            {
                return Err("El borrador local pertenece a otra identidad.".to_owned());
            }
        }
        let server_template_id = if target_id != template_id {
            Some(template_id.to_owned())
        } else {
            existing
                .as_ref()
                .and_then(|draft| draft.server_template_id.clone())
                .or(server_template_link(conn, template_id)?)
        };
        let (base_version_id, base_updated_at, base_status) = match existing.as_ref() {
            Some(draft) => (
                draft.base_version_id.clone(),
                draft.base_updated_at.clone(),
                draft.base_status.clone(),
            ),
            None => (
                base_version_id.map(str::to_owned),
                base_updated_at.map(str::to_owned),
                base_status.map(str::to_owned),
            ),
        };
        let at = now();
        diesel::sql_query(
            "INSERT INTO template_drafts (template_id, actor_id, clinic_id, owner_type, owner_id, \
             server_template_id, base_version_id, base_updated_at, base_status, doc_json, theme, \
             unsynced, created_at, updated_at) \
             VALUES (:template_id, :actor_id, :clinic_id, :owner_type, :owner_id, :server_template_id, \
             :base_version_id, :base_updated_at, :base_status, :doc_json, :theme, 1, :created_at, :updated_at) \
             ON CONFLICT(template_id, actor_id) DO UPDATE SET clinic_id = excluded.clinic_id, \
             owner_type = excluded.owner_type, owner_id = excluded.owner_id, \
             server_template_id = excluded.server_template_id, base_version_id = excluded.base_version_id, \
             base_updated_at = excluded.base_updated_at, base_status = excluded.base_status, \
             doc_json = excluded.doc_json, theme = excluded.theme, unsynced = 1, updated_at = excluded.updated_at",
        )
        .bind::<Text, _>(target_id.as_str())
        .bind::<Text, _>(scope.actor_id.as_str())
        .bind::<Text, _>(scope.clinic_id.as_str())
        .bind::<Text, _>(owner_type)
        .bind::<Text, _>(owner_id)
        .bind::<Nullable<Text>, _>(server_template_id.as_deref())
        .bind::<Nullable<Text>, _>(base_version_id.as_deref())
        .bind::<Nullable<Text>, _>(base_updated_at.as_deref())
        .bind::<Nullable<Text>, _>(base_status.as_deref())
        .bind::<Text, _>(doc_json)
        .bind::<Text, _>(theme)
        .bind::<Text, _>(at.as_str())
        .bind::<Text, _>(at.as_str())
        .execute(conn)
        .map_err(|error| error.to_string())?;
        draft_row(conn, &target_id, &scope.actor_id)?
            .ok_or_else(|| "No se pudo leer el borrador local guardado.".to_owned())
    })
}

pub fn load_template_draft(
    conn: &mut SqliteConnection,
    template_id: &str,
) -> Result<Option<LocalTemplateDraft>, String> {
    let scope = match current_draft_scope(conn) {
        Ok(scope) => scope,
        Err(_) => return Ok(None),
    };
    let mut found = draft_row(conn, template_id, &scope.actor_id)?;
    if found.is_none() {
        let local_id = diesel::sql_query(
            "SELECT local_template_id AS value FROM template_server_links WHERE server_template_id = ?",
        )
        .bind::<Text, _>(template_id)
        .load::<OptRow>(conn)
        .map_err(|error| error.to_string())?
        .into_iter()
        .next()
        .and_then(|row| row.value);
        if let Some(local_id) = local_id {
            found = draft_row(conn, &local_id, &scope.actor_id)?;
        }
    }
    Ok(found.filter(|draft| {
        draft.clinic_id == scope.clinic_id
            && draft_owner_allowed(&scope, &draft.owner_type, &draft.owner_id)
    }))
}

pub fn server_template_link(
    conn: &mut SqliteConnection,
    local_template_id: &str,
) -> Result<Option<String>, String> {
    if !template_access(conn, local_template_id, true)? {
        return Ok(None);
    }
    let rows = diesel::sql_query(
        "SELECT server_template_id AS value FROM template_server_links WHERE local_template_id = ?",
    )
    .bind::<Text, _>(local_template_id)
    .load::<OptRow>(conn)
    .map_err(|error| error.to_string())?;
    Ok(rows.into_iter().next().and_then(|row| row.value))
}

pub fn local_template_is_client_created(
    conn: &mut SqliteConnection,
    template_id: &str,
) -> Result<bool, String> {
    if !template_access(conn, template_id, true)? {
        return Ok(false);
    }
    let rows = diesel::sql_query("SELECT client_id AS value FROM templates WHERE id = ?")
        .bind::<Text, _>(template_id)
        .load::<OptRow>(conn)
        .map_err(|error| error.to_string())?;
    Ok(rows.into_iter().next().and_then(|row| row.value).as_deref() == Some(template_id))
}

pub fn get_local_template(
    conn: &mut SqliteConnection,
    template_id: &str,
) -> Result<Option<Value>, String> {
    let rows = list_templates(conn)?;
    if let Some(found) = rows
        .iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(template_id))
    {
        return Ok(Some(found.clone()));
    }
    let local_id = diesel::sql_query(
        "SELECT local_template_id AS value FROM template_server_links WHERE server_template_id = ?",
    )
    .bind::<Text, _>(template_id)
    .load::<OptRow>(conn)
    .map_err(|error| error.to_string())?
    .into_iter()
    .next()
    .and_then(|row| row.value);
    let Some(local_id) = local_id else {
        return Ok(None);
    };
    let mut found = rows
        .into_iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(local_id.as_str()));
    if let Some(found) = found.as_mut() {
        found["id"] = json!(template_id);
    }
    Ok(found)
}

pub fn mark_template_draft_synced(
    conn: &mut SqliteConnection,
    template_id: &str,
    server_template_id: &str,
    version_id: &str,
    version_updated_at: &str,
) -> Result<(), String> {
    let scope = current_draft_scope(conn)?;
    let at = now();
    diesel::sql_query(
        "UPDATE template_drafts SET server_template_id = :server_template_id, \
         base_version_id = :version_id, base_updated_at = :version_updated_at, base_status = 'draft', \
         unsynced = 0, updated_at = :updated_at \
         WHERE template_id = :template_id AND actor_id = :actor_id AND clinic_id = :clinic_id",
    )
    .bind::<Text, _>(server_template_id)
    .bind::<Text, _>(version_id)
    .bind::<Text, _>(version_updated_at)
    .bind::<Text, _>(at.as_str())
    .bind::<Text, _>(template_id)
    .bind::<Text, _>(scope.actor_id.as_str())
    .bind::<Text, _>(scope.clinic_id.as_str())
    .execute(conn)
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn reconcile_template_creation(
    conn: &mut SqliteConnection,
    local_template_id: &str,
    server: &crate::api::Template,
) -> Result<(), String> {
    immediate(conn, |conn| {
        let scope = current_draft_scope(conn)?;
        if !template_access(conn, local_template_id, true)?
            || !draft_owner_allowed(&scope, &server.owner_type, &server.owner_id)
        {
            return Err("Plantilla no disponible en esta práctica.".to_owned());
        }
        diesel::sql_query(
            "INSERT INTO template_server_links (local_template_id, server_template_id, created_at) \
             VALUES (:local_id, :server_id, :created_at) \
             ON CONFLICT(local_template_id) DO UPDATE SET server_template_id = excluded.server_template_id",
        )
        .bind::<Text, _>(local_template_id)
        .bind::<Text, _>(server.id.as_str())
        .bind::<Text, _>(now().as_str())
        .execute(conn)
        .map_err(|error| error.to_string())?;
        cache_template(
            conn,
            &json!({
                "id": server.id,
                "owner_type": server.owner_type,
                "owner_id": server.owner_id,
                "name": server.name,
                "current_version_id": server.current_version_id,
                "status": server.status,
                "client_id": local_template_id,
                "created_at": server.created_at,
                "updated_at": server.updated_at,
                "created_by": Value::Null,
            }),
        )?;
        for version in &server.versions {
            cache_template_version(
                conn,
                &json!({
                    "id": version.id,
                    "template_id": server.id,
                    "version_no": version.version_no,
                    "doc_json": version.doc_json,
                    "variables_spec": version.variables_spec,
                    "theme": version.theme,
                    "status": version.status,
                    "created_at": version.created_at,
                    "updated_at": version.updated_at,
                    "created_by": Value::Null,
                }),
            )?;
        }
        diesel::sql_query(
            "UPDATE template_drafts SET server_template_id = :server_id \
             WHERE template_id = :local_id AND actor_id = ? AND clinic_id = ?",
        )
        .bind::<Text, _>(server.id.as_str())
        .bind::<Text, _>(local_template_id)
        .bind::<Text, _>(&scope.actor_id)
        .bind::<Text, _>(&scope.clinic_id)
        .execute(conn)
        .map_err(|error| error.to_string())?;
        Ok(())
    })
}

pub fn cached_template_image_sources(
    conn: &mut SqliteConnection,
    doc_json: &str,
) -> Result<Vec<(String, String)>, String> {
    use base64::Engine;
    let scope = current_draft_scope(conn)?;
    let mut sources = Vec::new();
    for asset_id in doc_asset_ids(doc_json) {
        let rows = json_rows(
            conn,
            &format!(
                "SELECT json_object('path', asset_cache.local_path, 'sha256', asset_cache.sha256, \
                 'contentType', assets.content_type) AS row_json \
                 FROM asset_cache JOIN assets ON assets.id = asset_cache.asset_id \
                 WHERE asset_cache.asset_id = '{}' AND assets.clinic_id = '{}' \
                 AND asset_cache.clinic_id = assets.clinic_id \
                 AND assets.status = 'ready' AND assets.deleted_at IS NULL",
                asset_id.replace('\'', "''"),
                scope.clinic_id.replace('\'', "''")
            ),
        )?;
        let Some(row) = rows.into_iter().next() else {
            continue;
        };
        let Some(path) = row.get("path").and_then(Value::as_str) else {
            continue;
        };
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if let Some(expected) = row.get("sha256").and_then(Value::as_str) {
            if expected.len() == 64 && hex::encode(Sha256::digest(&bytes)) != expected {
                continue;
            }
        }
        let content_type = row
            .get("contentType")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let kind = if content_type.starts_with("image/") {
            content_type
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            "image/jpeg"
        } else {
            "image/png"
        };
        sources.push((
            asset_id,
            format!(
                "data:{kind};base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&bytes)
            ),
        ));
    }
    Ok(sources)
}

fn outbox_count(conn: &mut SqliteConnection, status: &str) -> Result<i64, String> {
    let Some(scope) = active_scope(conn)? else {
        return Ok(0);
    };
    diesel::sql_query(
        "SELECT COUNT(*) AS value FROM outbox WHERE clinic_id = ? AND actor_id = ? AND status = ?",
    )
    .bind::<Text, _>(scope.clinic_id)
    .bind::<Text, _>(scope.actor_id)
    .bind::<Text, _>(status)
    .get_result::<IntRow>(conn)
    .map(|row| row.value)
    .map_err(|error| error.to_string())
}

pub fn pending_count(conn: &mut SqliteConnection) -> Result<i64, String> {
    outbox_count(conn, "pending")
}

pub fn failed_count(conn: &mut SqliteConnection) -> Result<i64, String> {
    outbox_count(conn, "failed")
}

pub fn enqueue_outbox(
    conn: &mut SqliteConnection,
    operation: &str,
    entity_type: &str,
    entity_id: &str,
    payload_json: &Value,
) -> Result<String, String> {
    let scope = current_draft_scope(conn)?;
    if payload_json
        .get("createdBy")
        .is_some_and(|id| id != &scope.actor_id)
        || payload_json
            .get("clinicId")
            .is_some_and(|id| id != &scope.clinic_id)
    {
        return Err("La operación pertenece a otra identidad o práctica.".to_owned());
    }
    let id = Uuid::now_v7().to_string();
    let prescription_id = payload_json
        .get("prescriptionId")
        .and_then(Value::as_str)
        .or_else(|| (entity_type == "prescription").then_some(entity_id));
    let mut payload_json = payload_json.clone();
    if let Some(prescription_id) = prescription_id.filter(|_| is_draft_operation(operation)) {
        check_pending_owner(conn, prescription_id, &scope)?;
        let clinic = diesel::sql_query("SELECT clinic_id AS value FROM prescriptions WHERE id = ?")
            .bind::<Text, _>(prescription_id)
            .get_result::<TextRow>(conn)
            .map_err(|error| error.to_string())?;
        if clinic.value != scope.clinic_id {
            return Err("La receta pertenece a otra práctica.".to_owned());
        }
        let mut state = load_draft_state(conn, prescription_id)?;
        payload_json["expectedRevision"] =
            state.get("baseRevision").cloned().unwrap_or(Value::Null);
        payload_json["operationId"] = json!(id);
        state["local"] = local_draft_value(conn, prescription_id)?.unwrap_or(Value::Null);
        if state.get("state").and_then(Value::as_str) == Some("clean") {
            state["state"] = json!("pending");
        }
        save_draft_state(conn, prescription_id, &state)?;
    }
    let payload = serde_json::to_string(&payload_json).map_err(|error| error.to_string())?;
    let at = now();
    diesel::sql_query(
        "INSERT INTO outbox (id, clinic_id, actor_id, operation, entity_type, entity_id, payload_json, status, attempts, next_retry_at, last_error, created_at, updated_at) \
         VALUES (:id, :clinic_id, :actor_id, :operation, :entity_type, :entity_id, :payload_json, 'pending', 0, NULL, NULL, :created_at, :updated_at)",
    )
    .bind::<Text, _>(id.as_str())
    .bind::<Text, _>(scope.clinic_id)
    .bind::<Text, _>(scope.actor_id)
    .bind::<Text, _>(operation)
    .bind::<Text, _>(entity_type)
    .bind::<Text, _>(entity_id)
    .bind::<Text, _>(payload.as_str())
    .bind::<Text, _>(at.as_str())
    .bind::<Text, _>(at.as_str())
    .execute(conn)
    .map(|_| ())
    .map_err(|error| error.to_string())?;
    Ok(id)
}

pub fn mark_outbox_failed(
    conn: &mut SqliteConnection,
    id: &str,
    error_message: &str,
) -> Result<(), String> {
    let scope = current_draft_scope(conn)?;
    diesel::sql_query(
        "UPDATE outbox SET status = 'failed', attempts = attempts + 1, last_error = ?, updated_at = ? \
         WHERE id = ? AND clinic_id = ? AND actor_id = ?",
    )
    .bind::<Text, _>(error_message)
    .bind::<Text, _>(now())
    .bind::<Text, _>(id)
    .bind::<Text, _>(scope.clinic_id)
    .bind::<Text, _>(scope.actor_id)
    .execute(conn)
    .map_err(|error| error.to_string())
    .and_then(require_operation)
}

fn require_operation(affected: usize) -> Result<(), String> {
    if affected != 1 {
        return Err("Operación no encontrada en esta práctica.".to_owned());
    }
    Ok(())
}

fn scoped_outbox(conn: &mut SqliteConnection, pending: bool) -> Result<Vec<Value>, String> {
    let Some(scope) = active_scope(conn)? else {
        return Ok(Vec::new());
    };
    let filter = if pending {
        format!(
            "AND status = 'pending' AND (next_retry_at IS NULL OR next_retry_at <= '{}')",
            now()
        )
    } else {
        String::new()
    };
    json_rows(
        conn,
        &format!(
            "SELECT json_object('id', id, 'operation', operation, 'entityType', entity_type, \
             'clinicId', clinic_id, 'actorId', actor_id, 'entityId', entity_id, \
             'payloadJson', payload_json, 'status', status, 'attempts', attempts, \
             'nextRetryAt', next_retry_at, 'lastError', last_error, 'createdAt', created_at) AS row_json \
             FROM outbox WHERE clinic_id = '{}' AND actor_id = '{}' {filter} ORDER BY created_at, id",
            scope.clinic_id.replace('\'', "''"),
            scope.actor_id.replace('\'', "''")
        ),
    )
}

pub fn outbox_rows(conn: &mut SqliteConnection) -> Result<Vec<Value>, String> {
    scoped_outbox(conn, false)
}

pub fn pending_outbox_rows(conn: &mut SqliteConnection) -> Result<Vec<Value>, String> {
    scoped_outbox(conn, true)
}

pub fn mark_outbox_synced(conn: &mut SqliteConnection, id: &str) -> Result<(), String> {
    let scope = current_draft_scope(conn)?;
    diesel::sql_query(
        "UPDATE outbox SET status = 'synced', last_error = NULL, next_retry_at = NULL, updated_at = ? \
         WHERE id = ? AND clinic_id = ? AND actor_id = ?",
    )
    .bind::<Text, _>(now())
    .bind::<Text, _>(id)
    .bind::<Text, _>(scope.clinic_id)
    .bind::<Text, _>(scope.actor_id)
    .execute(conn)
    .map_err(|error| error.to_string())
    .and_then(require_operation)
}

pub fn mark_outbox_retry(
    conn: &mut SqliteConnection,
    id: &str,
    attempts: i64,
    error_message: &str,
) -> Result<(), String> {
    let backoff_minutes = attempts.clamp(1, 8);
    let retry_at = Utc::now() + chrono::Duration::minutes(backoff_minutes);
    let scope = current_draft_scope(conn)?;
    diesel::sql_query(
        "UPDATE outbox SET status = 'pending', attempts = attempts + 1, next_retry_at = ?, last_error = ?, \
         updated_at = ? WHERE id = ? AND clinic_id = ? AND actor_id = ?",
    )
    .bind::<Text, _>(retry_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
    .bind::<Text, _>(error_message)
    .bind::<Text, _>(now())
    .bind::<Text, _>(id)
    .bind::<Text, _>(scope.clinic_id)
    .bind::<Text, _>(scope.actor_id)
    .execute(conn)
    .map_err(|error| error.to_string())
    .and_then(require_operation)
}

pub fn clear_prescription_items(
    conn: &mut SqliteConnection,
    prescription_id: &str,
) -> Result<(), String> {
    if get_prescription(conn, prescription_id)?.is_none() {
        return Err("Receta no encontrada en la caché local.".to_owned());
    }
    if has_pending_outbox(conn, prescription_id)? {
        return Err("La receta tiene cambios locales pendientes.".to_owned());
    }
    clear_prescription_items_unchecked(conn, prescription_id)
}

fn clear_prescription_items_unchecked(
    conn: &mut SqliteConnection,
    prescription_id: &str,
) -> Result<(), String> {
    exec(
        conn,
        &format!(
            "DELETE FROM prescription_items WHERE prescription_id = '{}'",
            prescription_id.replace('\'', "''")
        ),
    )
}

pub fn evict_local_cache_row(
    conn: &mut SqliteConnection,
    table: &str,
    row_id: &str,
) -> Result<bool, String> {
    let allowed = [
        "patients",
        "prescriptions",
        "templates",
        "template_versions",
        "assets",
    ];
    if !allowed.contains(&table) {
        return Err(format!("Tabla no evictible: {table}"));
    }
    let scope = current_draft_scope(conn)?;
    let clinic = if table == "template_versions" {
        "(SELECT clinic_id FROM templates WHERE id = template_versions.template_id)"
    } else {
        "clinic_id"
    };
    let created = diesel::sql_query(format!(
        "SELECT created_at AS value FROM {table} WHERE id = ? AND {clinic} = ?"
    ))
    .bind::<Text, _>(row_id)
    .bind::<Text, _>(&scope.clinic_id)
    .get_result::<TextRow>(conn)
    .optional()
    .map_err(|error| error.to_string())?;
    let Some(TextRow { value: created_raw }) = created else {
        return Ok(false);
    };
    if has_pending_outbox(conn, row_id)? {
        return Ok(false);
    }
    let retention = retention_days(conn, &scope.clinic_id)?;
    let created = created_raw
        .parse::<DateTime<Utc>>()
        .map_err(|error| error.to_string())?;
    let cutoff = Utc::now() - chrono::Duration::days(retention);
    if created >= cutoff {
        return Ok(false);
    }
    if table == "assets" && asset_referenced(conn, row_id)? {
        return Ok(false);
    }
    if matches!(table, "templates" | "template_versions" | "patients") {
        let dependency = match table {
            "templates" => "SELECT 1 FROM template_drafts WHERE template_id = ?1 OR server_template_id = ?1 \
                            UNION ALL SELECT 1 FROM template_versions WHERE template_id = ?1",
            "template_versions" => "SELECT 1 FROM template_drafts WHERE base_version_id = ?1 \
                                    UNION ALL SELECT 1 FROM prescriptions WHERE template_version_id = ?1",
            _ => "SELECT 1 FROM prescriptions WHERE patient_id = ?1",
        };
        if diesel::sql_query(format!("SELECT EXISTS({dependency}) AS value"))
            .bind::<Text, _>(row_id)
            .get_result::<IntRow>(conn)
            .map_err(|error| error.to_string())?
            .value != 0
        {
            return Ok(false);
        }
    }
    if table == "prescriptions" {
        let unsynced = diesel::sql_query(&format!(
            "SELECT COUNT(*) AS value FROM prescriptions WHERE id = '{}' AND synced_at IS NULL",
            row_id.replace('\'', "''")
        ))
        .load::<IntRow>(conn)
        .map_err(|error| error.to_string())?;
        if unsynced.iter().any(|row| row.value > 0) {
            return Ok(false);
        }
    }
    exec(
        conn,
        &format!(
            "DELETE FROM {table} WHERE id = '{}'",
            row_id.replace('\'', "''")
        ),
    )?;
    Ok(true)
}

fn retention_days(conn: &mut SqliteConnection, clinic_id: &str) -> Result<i64, String> {
    let rows = diesel::sql_query(
        "SELECT retention_days AS value FROM clinics WHERE id = ?",
    )
    .bind::<Text, _>(clinic_id)
    .load::<IntRow>(conn)
    .map_err(|error| error.to_string())?;
    Ok(rows.into_iter().next().map(|row| row.value).unwrap_or(30))
}

pub fn evict_expired(conn: &mut SqliteConnection) -> Result<i64, String> {
    let Some(identity) = local_identity(conn)? else {
        return Ok(0);
    };
    let rows = diesel::sql_query(
        "SELECT p.id AS value FROM prescriptions p LEFT JOIN clinics c ON c.id = p.clinic_id
         WHERE p.clinic_id = ? AND p.synced_at IS NOT NULL AND julianday(p.created_at) < julianday('now') - COALESCE(c.retention_days, 30)",
    )
        .bind::<Text, _>(identity["clinic"]["id"].as_str().ok_or("Sin práctica activa.")?)
        .load::<TextRow>(conn)
        .map_err(|error| error.to_string())?;
    let mut evicted = 0;
    for row in rows {
        if immediate(conn, |conn| {
            evict_local_cache_row(conn, "prescriptions", &row.value)
        })? {
            evicted += 1;
        }
    }
    Ok(evicted)
}

pub fn asset_referenced(conn: &mut SqliteConnection, asset_id: &str) -> Result<bool, String> {
    let scope = current_draft_scope(conn)?;
    let references = diesel::sql_query(
        "SELECT EXISTS(SELECT 1 FROM template_version_assets a JOIN template_versions v ON a.template_version_id = v.id \
         JOIN templates t ON v.template_id = t.id WHERE a.asset_id = ?1 AND t.clinic_id = ?2 \
         UNION ALL SELECT 1 FROM prescriptions p, json_each(p.issued_snapshot_json, '$.assets') a \
         WHERE p.clinic_id = ?2 AND json_extract(a.value, '$.id') = ?1 \
         UNION ALL SELECT 1 FROM template_drafts WHERE clinic_id = ?2 AND instr(doc_json, ?1) > 0) AS value",
    )
    .bind::<Text, _>(asset_id)
    .bind::<Text, _>(scope.clinic_id)
    .get_result::<IntRow>(conn)
    .map_err(|error| error.to_string())?;
    Ok(references.value > 0)
}

pub const MAX_ASSET_BYTES: usize = 10 * 1024 * 1024;

pub fn cache_image(
    conn: &mut SqliteConnection,
    asset_id: &str,
    bytes: &[u8],
    expected_sha256: &str,
) -> Result<PathBuf, String> {
    cache_image_in(conn, asset_id, bytes, expected_sha256, &cache_dir())
}

fn cache_image_in(
    conn: &mut SqliteConnection,
    asset_id: &str,
    bytes: &[u8],
    expected_sha256: &str,
    dir: &std::path::Path,
) -> Result<PathBuf, String> {
    if bytes.len() > MAX_ASSET_BYTES {
        return Err("La imagen supera el límite de 10 MB.".to_owned());
    }
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hex::encode(hasher.finalize());
    if !expected_sha256.is_empty() && digest != expected_sha256 {
        return Err("SHA-256 de la imagen no coincide.".to_owned());
    }
    let scope = current_draft_scope(conn)?;
    let allowed = diesel::sql_query(
        "SELECT EXISTS(SELECT 1 FROM assets WHERE id = ?1 AND clinic_id = ?2 \
         UNION ALL SELECT 1 FROM prescriptions p, json_each(p.issued_snapshot_json, '$.assets') a \
         WHERE p.clinic_id = ?2 AND json_extract(a.value, '$.id') = ?1 AND json_extract(a.value, '$.sha256') = ?3) \
         AND NOT EXISTS(SELECT 1 FROM asset_cache WHERE asset_id = ?1 AND clinic_id IS NOT ?2) AS value",
    )
    .bind::<Text, _>(asset_id)
    .bind::<Text, _>(&scope.clinic_id)
    .bind::<Text, _>(&digest)
    .get_result::<IntRow>(conn)
    .map_err(|error| error.to_string())?;
    if allowed.value == 0 {
        return Err("Imagen no disponible en esta práctica.".to_owned());
    }
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let path = dir.join(format!("{asset_id}.bin"));
    std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
    let at = now();
    diesel::sql_query(
        "INSERT INTO asset_cache (asset_id, clinic_id, sha256, bytes, local_path, fetched_at) \
         VALUES (:asset_id, :clinic_id, :sha256, :bytes, :local_path, :fetched_at) \
         ON CONFLICT(asset_id) DO UPDATE SET sha256 = excluded.sha256, bytes = excluded.bytes, \
         local_path = excluded.local_path, fetched_at = excluded.fetched_at WHERE clinic_id = excluded.clinic_id",
    )
    .bind::<Text, _>(asset_id)
    .bind::<Text, _>(scope.clinic_id)
    .bind::<Text, _>(digest.as_str())
    .bind::<Integer, _>(&(bytes.len() as i32))
    .bind::<Text, _>(path.to_string_lossy().as_ref())
    .bind::<Text, _>(at.as_str())
    .execute(conn)
    .map(|_| ())
    .map_err(|error| error.to_string())?;
    Ok(path)
}

pub fn evict_asset_cache(conn: &mut SqliteConnection, asset_id: &str) -> Result<bool, String> {
    if asset_referenced(conn, asset_id)? {
        return Ok(false);
    }
    let scope = current_draft_scope(conn)?;
    let path = diesel::sql_query(
        "DELETE FROM asset_cache WHERE asset_id = ? AND clinic_id = ? RETURNING local_path AS value",
    )
    .bind::<Text, _>(asset_id)
    .bind::<Text, _>(scope.clinic_id)
    .get_result::<TextRow>(conn)
    .optional()
    .map_err(|error| error.to_string())?;
    if let Some(path) = path {
        let _ = std::fs::remove_file(path.value);
        return Ok(true);
    }
    Ok(false)
}

pub fn cached_asset_ids(conn: &mut SqliteConnection) -> Result<Vec<String>, String> {
    let Some(scope) = active_scope(conn)? else {
        return Ok(Vec::new());
    };
    let rows = diesel::sql_query("SELECT asset_id AS value FROM asset_cache WHERE clinic_id = ?")
        .bind::<Text, _>(scope.clinic_id)
        .load::<TextRow>(conn)
        .map_err(|error| error.to_string())?;
    Ok(rows.into_iter().map(|row| row.value).collect())
}

pub fn doc_asset_ids(doc_json: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    if let Ok(document) = crate::forms::parse_document(doc_json) {
        for image in document.images {
            if let Some(asset_id) = image.asset_id {
                ids.push(asset_id);
            }
        }
        if let Some(logo) = document.letterhead.logo_asset_id {
            ids.push(logo);
        }
    }
    ids.sort();
    ids.dedup();
    ids
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocalCreatePatient {
    pub id: String,
    pub outbox_id: String,
}

pub fn create_local_patient(
    conn: &mut SqliteConnection,
    form: &Value,
    actor_id: &str,
) -> Result<LocalCreatePatient, String> {
    immediate(conn, |conn| {
        let scope = patient_write_scope(conn, actor_id)?;
        if form["clinicId"] != scope.clinic_id {
            return Err("El paciente no pertenece a esta práctica.".to_owned());
        }
        create_local_patient_inner(conn, form, actor_id, &scope.clinic_id)
    })
}

fn patient_write_scope(conn: &mut SqliteConnection, actor_id: &str) -> Result<DraftScope, String> {
    let scope = current_draft_scope(conn)?;
    if scope.actor_id != actor_id || scope.role == "administrator" {
        return Err("No puedes editar pacientes de esta práctica.".to_owned());
    }
    Ok(scope)
}

fn create_local_patient_inner(
    conn: &mut SqliteConnection,
    form: &Value,
    actor_id: &str,
    clinic_id: &str,
) -> Result<LocalCreatePatient, String> {
    let national_id = form["nationalId"].as_str().unwrap_or_default().trim();
    if !national_id.is_empty() {
        let exists = diesel::sql_query(
            "SELECT EXISTS(SELECT 1 FROM patients WHERE clinic_id = ? AND trim(national_id) = ? AND deleted_at IS NULL) AS value",
        )
        .bind::<Text, _>(clinic_id)
        .bind::<Text, _>(national_id)
        .get_result::<IntRow>(conn)
        .map_err(|error| error.to_string())?;
        if exists.value != 0 {
            return Err("Ya existe un paciente con esta cédula en la clínica.".to_owned());
        }
    }
    let id = Uuid::now_v7().to_string();
    let at = now();
    let payload = json!({
        "clinicId": clinic_id,
        "fullName": form.get("fullName").and_then(Value::as_str).unwrap_or_default(),
        "nationalId": national_id,
        "birthDate": form.get("birthDate").and_then(Value::as_str).unwrap_or_default(),
        "sex": form.get("sex").and_then(Value::as_str).unwrap_or_default(),
        "phone": form.get("phone").and_then(Value::as_str).unwrap_or_default(),
        "notes": form.get("notes").and_then(Value::as_str).unwrap_or_default(),
        "medicalRecordNo": form.get("medicalRecordNo").and_then(Value::as_str).unwrap_or_default(),
        "allergies": form.get("allergies").and_then(Value::as_str).unwrap_or_default(),
        "clientId": id,
        "createdBy": actor_id,
    });
    diesel::sql_query(
        "INSERT INTO patients (id, clinic_id, full_name, national_id, birth_date, sex, phone, notes, medical_record_no, allergies, client_id, deleted_at, created_at, updated_at, created_by) \
         VALUES (:id, :clinic_id, :full_name, :national_id, :birth_date, :sex, :phone, :notes, :medical_record_no, :allergies, :client_id, NULL, :created_at, :updated_at, :created_by)",
    )
    .bind::<Text, _>(id.as_str())
    .bind::<Text, _>(clinic_id)
    .bind::<Text, _>(form.get("fullName").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(national_id)
    .bind::<Text, _>(form.get("birthDate").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(form.get("sex").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(form.get("phone").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(form.get("notes").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(form.get("medicalRecordNo").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(form.get("allergies").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(id.as_str())
    .bind::<Text, _>(at.as_str())
    .bind::<Text, _>(at.as_str())
    .bind::<Text, _>(actor_id)
    .execute(conn)
    .map_err(|error| error.to_string())?;
    let outbox_id = enqueue_outbox(conn, "create_patient", "patient", &id, &payload)?;
    Ok(LocalCreatePatient { id, outbox_id })
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocalCreatePrescription {
    pub id: String,
    pub outbox_id: String,
}

pub fn create_local_prescription(
    conn: &mut SqliteConnection,
    patient_id: &str,
    template_version_id: &str,
    clinic_id: &str,
    doctor_id: Option<&str>,
    diagnosis: &str,
    validity: &str,
    instructions: &str,
    actor_id: &str,
) -> Result<LocalCreatePrescription, String> {
    let diagnosis = (!diagnosis.trim().is_empty()).then_some(diagnosis);
    immediate(conn, |conn| {
        create_local_prescription_inner(
            conn,
            patient_id,
            template_version_id,
            clinic_id,
            doctor_id,
            diagnosis,
            validity,
            instructions,
            actor_id,
            "ambulatorio",
            None,
            "",
            true,
        )
    })
}

pub fn create_local_prescription_with_fields(
    conn: &mut SqliteConnection,
    patient_id: &str,
    template_version_id: &str,
    clinic_id: &str,
    doctor_id: Option<&str>,
    diagnosis: &str,
    validity: &str,
    instructions: &str,
    actor_id: &str,
    recetario_type: &str,
    validity_days: Option<i32>,
    warning_signs: &str,
) -> Result<LocalCreatePrescription, String> {
    immediate(conn, |conn| {
        create_local_prescription_inner(
            conn,
            patient_id,
            template_version_id,
            clinic_id,
            doctor_id,
            Some(diagnosis),
            validity,
            instructions,
            actor_id,
            recetario_type,
            validity_days,
            warning_signs,
            true,
        )
    })
}

fn create_local_prescription_inner(
    conn: &mut SqliteConnection,
    patient_id: &str,
    template_version_id: &str,
    clinic_id: &str,
    doctor_id: Option<&str>,
    diagnosis: Option<&str>,
    validity: &str,
    instructions: &str,
    actor_id: &str,
    recetario_type: &str,
    validity_days: Option<i32>,
    warning_signs: &str,
    seed_template_medications: bool,
) -> Result<LocalCreatePrescription, String> {
    let identity = local_identity(conn)?
        .ok_or_else(|| "Receta no encontrada en la caché local.".to_owned())?;
    let row = json!({"clinicId": clinic_id, "doctorId": doctor_id, "status": "draft"});
    authorize_edit(conn, &row, actor_id)?;
    let role = identity.get("role").and_then(Value::as_str);
    let current_doctor = identity.pointer("/doctor/id").and_then(Value::as_str);
    if (role == Some("doctor") && (current_doctor.is_none() || doctor_id != current_doctor))
        || (role == Some("nursing") && doctor_id.is_some())
    {
        return Err("Receta no encontrada en la caché local.".to_owned());
    }
    let patient = diesel::sql_query("SELECT COUNT(*) AS value FROM patients WHERE id = ? AND clinic_id = ? AND deleted_at IS NULL \
        AND NOT EXISTS (SELECT 1 FROM outbox o WHERE o.entity_id = patients.id AND o.status <> 'synced' \
            AND (o.clinic_id IS NOT patients.clinic_id OR o.actor_id IS NOT ?))")
        .bind::<Text, _>(patient_id)
        .bind::<Text, _>(clinic_id)
        .bind::<Text, _>(actor_id)
        .load::<IntRow>(conn)
        .map_err(|error| error.to_string())?;
    if patient.iter().all(|row| row.value == 0) {
        return Err("Selecciona un paciente disponible en la caché local.".to_owned());
    }
    let document = if template_version_id == crate::forms::standard_prescription_version_id(clinic_id) {
        crate::forms::standard_prescription_document()
    } else {
        let eligible = diesel::sql_query(
            "SELECT COUNT(*) AS value FROM templates JOIN template_versions ON template_versions.template_id = templates.id AND templates.current_version_id = template_versions.id \
             WHERE template_versions.id = ?1 AND template_versions.status = 'published' AND templates.status != 'archived' \
             AND templates.clinic_id = ?2 AND ((templates.owner_type = 'clinic' AND templates.owner_id = ?2) OR (templates.owner_type = 'doctor' AND templates.owner_id = ?3))",
        )
        .bind::<Text, _>(template_version_id)
        .bind::<Text, _>(clinic_id)
        .bind::<Nullable<Text>, _>(doctor_id)
        .load::<IntRow>(conn)
        .map_err(|error| error.to_string())?;
        if eligible.iter().all(|row| row.value == 0)
            || has_pending_outbox(conn, template_version_id)?
        {
            return Err(
                "Selecciona una versión publicada actual disponible en la caché local.".to_owned(),
            );
        }
        let version = get_template_version(conn, template_version_id)?
            .ok_or("Versión no encontrada en la caché local.")?;
        let variables_spec: Value = serde_json::from_str(
            version["variablesSpec"]
                .as_str()
                .ok_or("Las variables de la plantilla no son válidas.")?,
        )
        .map_err(|_| "Las variables de la plantilla no son válidas.".to_owned())?;
        crate::forms::prescription_prefill(
            version["docJson"]
                .as_str()
                .ok_or("El documento de la plantilla no es válido.")?,
            &variables_spec,
        )?
    };
    let recetario_type = match recetario_type.trim() {
        "" | "ambulatorio" => "ambulatorio",
        _ => return Err("Tipo de recetario no válido.".to_owned()),
    };
    if !matches!(validity_days, None | Some(1) | Some(3)) {
        return Err("La vigencia debe ser de 1 o 3 días.".to_owned());
    }
    let id = Uuid::now_v7().to_string();
    let at = now();
    let diagnosis = diagnosis
        .map(|value| value.trim().chars().take(2000).collect::<String>())
        .or_else(|| clean_local_text(&document.diagnosis, 2000));
    let validity = clean_local_text(validity, 200);
    let warning_signs = clean_local_text(warning_signs, 2000);
    let instructions = clean_local_text(instructions, 8000);
    diesel::sql_query(
        "INSERT INTO prescriptions (id, patient_id, doctor_id, clinic_id, template_version_id, diagnosis, validity, recetario_type, validity_days, warning_signs, instructions, client_id, created_at, updated_at, created_by) \
         VALUES (:id, :patient_id, :doctor_id, :clinic_id, :template_version_id, :diagnosis, :validity, :recetario_type, :validity_days, :warning_signs, :instructions, :client_id, :created_at, :updated_at, :created_by)",
    )
    .bind::<Text, _>(id.as_str())
    .bind::<Text, _>(patient_id)
    .bind::<Nullable<Text>, _>(doctor_id)
    .bind::<Text, _>(clinic_id)
    .bind::<Text, _>(template_version_id)
    .bind::<Nullable<Text>, _>(diagnosis.as_deref())
    .bind::<Nullable<Text>, _>(validity.as_deref())
    .bind::<Text, _>(recetario_type)
    .bind::<Nullable<Integer>, _>(validity_days)
    .bind::<Nullable<Text>, _>(warning_signs.as_deref())
    .bind::<Nullable<Text>, _>(instructions.as_deref())
    .bind::<Text, _>(id.as_str())
    .bind::<Text, _>(at.as_str())
    .bind::<Text, _>(at.as_str())
    .bind::<Text, _>(actor_id)
    .execute(conn)
    .map_err(|error| error.to_string())?;
    let scope = local_scope(conn)?.ok_or("Sesión local no disponible.")?;
    set_meta(conn, &format!("prescription_scope:{id}"), &scope)?;
    save_draft_state(
        conn,
        &id,
        &json!({"state":"pending","base":null,"baseRevision":null,"localOnly":true}),
    )?;
    let outbox_id = enqueue_outbox(
        conn,
        "create_prescription",
        "prescription",
        &id,
        &json!({
            "prescriptionId": id,
            "patientId": patient_id,
            "templateVersionId": template_version_id,
            "clinicId": clinic_id,
            "doctorId": doctor_id,
            "diagnosis": diagnosis,
            "validity": validity,
            "recetarioType": recetario_type,
            "validityDays": validity_days,
            "warningSigns": warning_signs,
            "instructions": instructions,
            "clientId": id,
            "createdBy": actor_id,
            "seedTemplateMedications": false,
        }),
    )?;
    if seed_template_medications {
        for medication in &document.medications {
            if medication.name.trim().is_empty() {
                continue;
            }
            if medication
                .quantity_number
                .is_some_and(|number| !(0..=100_000).contains(&number))
            {
                return Err("La cantidad no es válida.".to_owned());
            }
            upsert_local_prescription_item_inner(
                conn,
                &id,
                None,
                &medication.name,
                &medication.dose,
                &medication.route,
                &medication.frequency,
                &medication.duration,
                &medication.quantity,
                medication.quantity_number,
                &medication.notes,
                actor_id,
            )?;
        }
    }
    Ok(LocalCreatePrescription { id, outbox_id })
}

fn clean_local_text(value: &str, limit: usize) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.chars().take(limit).collect())
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalPrescriptionDraft<'a> {
    diagnosis: Option<&'a str>,
    validity: Option<&'a str>,
    recetario_type: Option<&'a str>,
    validity_days: Option<i32>,
    warning_signs: Option<&'a str>,
    instructions: Option<&'a str>,
    #[serde(borrow)]
    items: Vec<LocalPrescriptionDraftItem<'a>>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalPrescriptionDraftItem<'a> {
    id: &'a str,
    position: i32,
    med_name: &'a str,
    dose: Option<&'a str>,
    route: Option<&'a str>,
    frequency: Option<&'a str>,
    duration: Option<&'a str>,
    quantity: Option<&'a str>,
    quantity_number: Option<i32>,
    notes: Option<&'a str>,
}

pub(crate) fn save_local_prescription_draft(
    conn: &mut SqliteConnection,
    id: &str,
    draft: &Value,
    actor_id: &str,
) -> Result<Value, String> {
    let mut draft = <LocalPrescriptionDraft<'_> as serde::Deserialize>::deserialize(draft)
        .map_err(|_| "El borrador no es válido.".to_owned())?;
    let recetario_type = match draft.recetario_type.unwrap_or_default().trim() {
        "" | "ambulatorio" => "ambulatorio",
        _ => return Err("Tipo de recetario no válido.".to_owned()),
    };
    if !matches!(draft.validity_days, None | Some(1) | Some(3)) {
        return Err("La vigencia debe ser de 1 o 3 días.".to_owned());
    }

    draft.items.sort_unstable_by_key(|item| item.position);
    let mut ids = std::collections::HashSet::with_capacity(draft.items.len());
    for (index, item) in draft.items.iter().enumerate() {
        if item.id.trim().is_empty()
            || item.id.len() > 200
            || !ids.insert(item.id)
            || item.position as usize != index + 1
        {
            return Err("Identidad u orden de medicamentos no válido.".to_owned());
        }
        let name = item.med_name.trim();
        if name.is_empty() || name.chars().count() > 500 {
            return Err("Escribe un nombre de medicamento de hasta 500 caracteres.".to_owned());
        }
        if item
            .quantity_number
            .is_some_and(|number| !(0..=100_000).contains(&number))
        {
            return Err("La cantidad no es válida.".to_owned());
        }
    }

    immediate(conn, |conn| {
        ensure_draft_editable(conn, id)?;
        let prescription =
            get_prescription(conn, id)?.ok_or("Receta no encontrada en la caché local.")?;
        authorize_edit(conn, &prescription, actor_id)?;
        ensure_draft_base(conn, id)?;
        let at = now();
        write_local_prescription_header(
            conn,
            id,
            clean_local_text(draft.diagnosis.unwrap_or_default(), 2000).as_deref(),
            clean_local_text(draft.validity.unwrap_or_default(), 200).as_deref(),
            recetario_type,
            draft.validity_days,
            clean_local_text(draft.warning_signs.unwrap_or_default(), 2000).as_deref(),
            clean_local_text(draft.instructions.unwrap_or_default(), 8000).as_deref(),
            &at,
        )?;

        diesel::sql_query(
            "DELETE FROM prescription_items WHERE prescription_id = ? \
             AND id NOT IN (SELECT value FROM json_each(?))",
        )
        .bind::<Text, _>(id)
        .bind::<Text, _>(serde_json::to_string(&ids).map_err(|error| error.to_string())?)
        .execute(conn)
        .map_err(|error| error.to_string())?;
        for item in &draft.items {
            let affected = diesel::sql_query(
                "INSERT INTO prescription_items (id, prescription_id, position, med_name, dose, route, frequency, duration, quantity, quantity_number, notes, created_at, updated_at, created_by) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12, ?13) \
                 ON CONFLICT(id) DO UPDATE SET position = excluded.position, med_name = excluded.med_name, \
                    dose = excluded.dose, route = excluded.route, frequency = excluded.frequency, duration = excluded.duration, \
                    quantity = excluded.quantity, quantity_number = excluded.quantity_number, notes = excluded.notes, \
                    updated_at = excluded.updated_at \
                 WHERE prescription_items.prescription_id = excluded.prescription_id",
            )
            .bind::<Text, _>(item.id)
            .bind::<Text, _>(id)
            .bind::<Integer, _>(item.position)
            .bind::<Text, _>(item.med_name.trim())
            .bind::<Nullable<Text>, _>(clean_local_text(item.dose.unwrap_or_default(), 500))
            .bind::<Nullable<Text>, _>(clean_local_text(item.route.unwrap_or_default(), 500))
            .bind::<Nullable<Text>, _>(clean_local_text(item.frequency.unwrap_or_default(), 500))
            .bind::<Nullable<Text>, _>(clean_local_text(item.duration.unwrap_or_default(), 500))
            .bind::<Nullable<Text>, _>(clean_local_text(item.quantity.unwrap_or_default(), 500))
            .bind::<Nullable<Integer>, _>(item.quantity_number)
            .bind::<Nullable<Text>, _>(clean_local_text(item.notes.unwrap_or_default(), 1000))
            .bind::<Text, _>(at.as_str())
            .bind::<Text, _>(actor_id)
            .execute(conn)
            .map_err(|error| error.to_string())?;
            if affected != 1 {
                return Err("Identidad de medicamento inválida.".to_owned());
            }
        }

        let saved = get_prescription(conn, id)?.ok_or("Receta no encontrada en la caché local.")?;
        enqueue_outbox(
            conn,
            "update_prescription",
            "prescription",
            id,
            &json!({
                "prescriptionId": id,
                "createdBy": actor_id,
                "draft": resolution_draft(&saved),
            }),
        )?;
        Ok(saved)
    })
}

#[cfg(test)]
pub fn update_local_prescription(
    conn: &mut SqliteConnection,
    prescription_id: &str,
    diagnosis: &str,
    validity: &str,
    recetario_type: &str,
    validity_days: Option<i32>,
    warning_signs: &str,
    instructions: &str,
    actor_id: &str,
) -> Result<String, String> {
    immediate(conn, |conn| {
        update_local_prescription_inner(
            conn,
            prescription_id,
            diagnosis,
            validity,
            recetario_type,
            validity_days,
            warning_signs,
            instructions,
            actor_id,
        )
    })
}

#[cfg(test)]
fn update_local_prescription_inner(
    conn: &mut SqliteConnection,
    prescription_id: &str,
    diagnosis: &str,
    validity: &str,
    recetario_type: &str,
    validity_days: Option<i32>,
    warning_signs: &str,
    instructions: &str,
    actor_id: &str,
) -> Result<String, String> {
    ensure_draft_editable(conn, prescription_id)?;
    ensure_draft_base(conn, prescription_id)?;
    let prescription = get_prescription(conn, prescription_id)?
        .ok_or_else(|| "Receta no encontrada en la caché local.".to_owned())?;
    authorize_edit(conn, &prescription, actor_id)?;
    if prescription.get("status").and_then(Value::as_str) != Some("draft") {
        return Err("La receta no se puede editar.".to_owned());
    }
    let diagnosis: String = diagnosis.trim().chars().take(2000).collect();
    let validity = clean_local_text(validity, 200);
    let recetario_type = recetario_type.trim();
    let recetario_type = if recetario_type.is_empty() {
        "ambulatorio"
    } else {
        recetario_type
    };
    let warning_signs = clean_local_text(warning_signs, 2000);
    let instructions = clean_local_text(instructions, 8000);
    write_local_prescription_header(
        conn,
        prescription_id,
        Some(&diagnosis),
        validity.as_deref(),
        recetario_type,
        validity_days,
        warning_signs.as_deref(),
        instructions.as_deref(),
        &now(),
    )?;
    let client_id = prescription
        .get("clientId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    enqueue_outbox(
        conn,
        "update_prescription",
        "prescription",
        prescription_id,
        &json!({
            "prescriptionId": prescription_id,
            "diagnosis": diagnosis,
            "validity": validity,
            "recetarioType": recetario_type,
            "validityDays": validity_days,
            "warningSigns": warning_signs,
            "instructions": instructions,
            "clientId": client_id,
            "createdBy": actor_id,
        }),
    )
}

fn write_local_prescription_header(
    conn: &mut SqliteConnection,
    id: &str,
    diagnosis: Option<&str>,
    validity: Option<&str>,
    recetario_type: &str,
    validity_days: Option<i32>,
    warning_signs: Option<&str>,
    instructions: Option<&str>,
    at: &str,
) -> Result<(), String> {
    diesel::sql_query(
        "UPDATE prescriptions SET diagnosis = :diagnosis, validity = :validity, recetario_type = :recetario_type, validity_days = :validity_days, warning_signs = :warning_signs, instructions = :instructions, synced_at = NULL, updated_at = :updated_at WHERE id = :id",
    )
    .bind::<Nullable<Text>, _>(diagnosis)
    .bind::<Nullable<Text>, _>(validity)
    .bind::<Text, _>(recetario_type)
    .bind::<Nullable<Integer>, _>(validity_days)
    .bind::<Nullable<Text>, _>(warning_signs)
    .bind::<Nullable<Text>, _>(instructions)
    .bind::<Text, _>(at)
    .bind::<Text, _>(id)
    .execute(conn)
    .map(|_| ())
    .map_err(|error| error.to_string())
}

#[cfg(test)]
pub fn upsert_local_prescription_item(
    conn: &mut SqliteConnection,
    prescription_id: &str,
    item_id: Option<&str>,
    med_name: &str,
    dose: &str,
    route: &str,
    frequency: &str,
    duration: &str,
    quantity: &str,
    quantity_number: Option<i32>,
    notes: &str,
    actor_id: &str,
) -> Result<String, String> {
    immediate(conn, |conn| {
        upsert_local_prescription_item_inner(
            conn,
            prescription_id,
            item_id,
            med_name,
            dose,
            route,
            frequency,
            duration,
            quantity,
            quantity_number,
            notes,
            actor_id,
        )
    })
}

fn upsert_local_prescription_item_inner(
    conn: &mut SqliteConnection,
    prescription_id: &str,
    item_id: Option<&str>,
    med_name: &str,
    dose: &str,
    route: &str,
    frequency: &str,
    duration: &str,
    quantity: &str,
    quantity_number: Option<i32>,
    notes: &str,
    actor_id: &str,
) -> Result<String, String> {
    ensure_draft_editable(conn, prescription_id)?;
    ensure_draft_base(conn, prescription_id)?;
    let prescription = get_prescription(conn, prescription_id)?
        .ok_or_else(|| "Receta no encontrada en la caché local.".to_owned())?;
    authorize_edit(conn, &prescription, actor_id)?;
    if prescription.get("status").and_then(Value::as_str) != Some("draft") {
        return Err("La receta no se puede editar.".to_owned());
    }
    let med_name = med_name.trim().to_owned();
    if med_name.is_empty() {
        return Err("Escribe el nombre del medicamento.".to_owned());
    }
    let dose = clean_local_text(dose, 500);
    let route = clean_local_text(route, 500);
    let frequency = clean_local_text(frequency, 500);
    let duration = clean_local_text(duration, 500);
    let quantity = clean_local_text(quantity, 500);
    let notes = clean_local_text(notes, 1000);
    let at = now();
    let existing = item_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let id = match existing.clone() {
        Some(item_id) => {
            let count = diesel::sql_query(&format!(
                "SELECT COUNT(*) AS value FROM prescription_items WHERE id = '{}' AND prescription_id = '{}'",
                item_id.replace('\'', "''"),
                prescription_id.replace('\'', "''")
            ))
            .load::<IntRow>(conn)
            .map_err(|error| error.to_string())?;
            if count.iter().all(|row| row.value == 0) {
                return Err("Medicamento no encontrado.".to_owned());
            }
            diesel::sql_query(
                "UPDATE prescription_items SET med_name = :med_name, dose = :dose, route = :route, frequency = :frequency, duration = :duration, quantity = :quantity, quantity_number = :quantity_number, notes = :notes, updated_at = :updated_at WHERE id = :id",
            )
            .bind::<Text, _>(med_name.as_str())
            .bind::<Nullable<Text>, _>(dose.as_deref())
            .bind::<Nullable<Text>, _>(route.as_deref())
            .bind::<Nullable<Text>, _>(frequency.as_deref())
            .bind::<Nullable<Text>, _>(duration.as_deref())
            .bind::<Nullable<Text>, _>(quantity.as_deref())
            .bind::<Nullable<Integer>, _>(quantity_number)
            .bind::<Nullable<Text>, _>(notes.as_deref())
            .bind::<Text, _>(at.as_str())
            .bind::<Text, _>(item_id.as_str())
            .execute(conn)
            .map_err(|error| error.to_string())?;
            item_id
        }
        None => {
            let generated = Uuid::now_v7().to_string();
            let position = diesel::sql_query(&format!(
                "SELECT COALESCE(MAX(position), 0) + 1 AS value FROM prescription_items WHERE prescription_id = '{}'",
                prescription_id.replace('\'', "''")
            ))
            .load::<IntRow>(conn)
            .map_err(|error| error.to_string())?;
            let next = position
                .into_iter()
                .next()
                .map(|row| row.value)
                .unwrap_or(1);
            diesel::sql_query(
                "INSERT INTO prescription_items (id, prescription_id, position, med_name, dose, route, frequency, duration, quantity, quantity_number, notes, created_at, updated_at, created_by) VALUES (:id, :prescription_id, :position, :med_name, :dose, :route, :frequency, :duration, :quantity, :quantity_number, :notes, :created_at, :updated_at, :created_by)",
            )
            .bind::<Text, _>(generated.as_str())
            .bind::<Text, _>(prescription_id)
            .bind::<Integer, _>(&(next as i32))
            .bind::<Text, _>(med_name.as_str())
            .bind::<Nullable<Text>, _>(dose.as_deref())
            .bind::<Nullable<Text>, _>(route.as_deref())
            .bind::<Nullable<Text>, _>(frequency.as_deref())
            .bind::<Nullable<Text>, _>(duration.as_deref())
            .bind::<Nullable<Text>, _>(quantity.as_deref())
            .bind::<Nullable<Integer>, _>(quantity_number)
            .bind::<Nullable<Text>, _>(notes.as_deref())
            .bind::<Text, _>(at.as_str())
            .bind::<Text, _>(at.as_str())
            .bind::<Text, _>(actor_id)
            .execute(conn)
            .map_err(|error| error.to_string())?;
            generated
        }
    };
    enqueue_outbox(
        conn,
        "upsert_prescription_item",
        "prescription_item",
        &id,
        &json!({
            "prescriptionId": prescription_id,
            "itemId": id,
            "medName": med_name,
            "dose": dose,
            "route": route,
            "frequency": frequency,
            "duration": duration,
            "quantity": quantity,
            "quantityNumber": quantity_number,
            "notes": notes,
            "createdBy": actor_id,
        }),
    )?;
    Ok(id)
}

pub fn local_prescription_items(
    conn: &mut SqliteConnection,
    prescription_id: &str,
) -> Result<Vec<Value>, String> {
    if get_prescription(conn, prescription_id)?.is_none() {
        return Err("Receta no encontrada en la caché local.".to_owned());
    }
    read_local_items(conn, prescription_id)
}

fn read_local_items(
    conn: &mut SqliteConnection,
    prescription_id: &str,
) -> Result<Vec<Value>, String> {
    json_rows(
        conn,
        &format!(
            "SELECT json_object('id', id, 'prescriptionId', prescription_id, 'position', position, \
             'medName', med_name, 'dose', dose, 'route', route, 'frequency', frequency, \
             'duration', duration, 'quantity', quantity, 'quantityNumber', quantity_number, 'notes', notes) AS row_json \
             FROM prescription_items WHERE prescription_id = '{}' ORDER BY position",
            prescription_id.replace('\'', "''")
        ),
    )
}

pub fn cached_pinned_asset_ids(conn: &mut SqliteConnection) -> Result<Vec<String>, String> {
    let Some(scope) = active_scope(conn)? else {
        return Ok(Vec::new());
    };
    let rows = diesel::sql_query("SELECT a.asset_id AS value FROM template_version_assets a \
        JOIN template_versions v ON v.id = a.template_version_id JOIN templates t ON t.id = v.template_id \
        WHERE t.clinic_id = ?1 UNION \
        SELECT json_extract(a.value, '$.id') AS value FROM prescriptions p, json_each(p.issued_snapshot_json, '$.assets') a \
        WHERE p.clinic_id = ?1")
        .bind::<Text, _>(scope.clinic_id)
        .load::<TextRow>(conn)
        .map_err(|error| error.to_string())?;
    Ok(rows.into_iter().map(|row| row.value).collect())
}

pub fn upsert_pinned_assets(
    conn: &mut SqliteConnection,
    version_id: &str,
    asset_ids: &[String],
) -> Result<(), String> {
    if asset_ids.is_empty() {
        return Ok(());
    }
    if get_template_version(conn, version_id)?.is_none() || pending_outbox_for(conn, version_id)? {
        return Err("Versión no disponible en esta práctica.".to_owned());
    }
    for asset_id in asset_ids {
        diesel::sql_query(
            "INSERT OR IGNORE INTO template_version_assets (template_version_id, asset_id) VALUES (:version_id, :asset_id)",
        )
        .bind::<Text, _>(version_id)
        .bind::<Text, _>(asset_id.as_str())
        .execute(conn)
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}
#[derive(Debug, Clone, PartialEq)]
pub struct LocalCreateTemplate {
    pub id: String,
    pub outbox_id: String,
}

pub fn create_local_template(
    conn: &mut SqliteConnection,
    name: &str,
    owner_type: &str,
    owner_id: &str,
    actor_id: &str,
) -> Result<LocalCreateTemplate, String> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err("Escribe el nombre de la plantilla.".to_owned());
    }
    immediate(conn, |conn| {
        let scope = current_draft_scope(conn)?;
        if scope.actor_id != actor_id || !draft_owner_allowed(&scope, owner_type, owner_id) {
            return Err("No puedes crear plantillas para esta práctica.".to_owned());
        }
        let id = Uuid::now_v7().to_string();
        let at = now();
        cache_template(
            conn,
            &json!({
                "id": id, "owner_type": owner_type, "owner_id": owner_id, "name": name,
                "status": "draft", "client_id": id, "created_at": at, "updated_at": at,
                "created_by": actor_id,
            }),
        )?;
        let outbox_id = enqueue_outbox(
            conn,
            "create_template",
            "template",
            &id,
            &json!({
                "name": name, "ownerType": owner_type, "ownerId": owner_id,
                "clientId": id, "createdBy": actor_id,
            }),
        )?;
        Ok(LocalCreateTemplate { id, outbox_id })
    })
}

pub fn publish_local_template(
    conn: &mut SqliteConnection,
    template_id: &str,
    version_id: &str,
    actor_id: &str,
) -> Result<String, String> {
    immediate(conn, |conn| {
        if current_draft_scope(conn)?.actor_id != actor_id
            || !template_access(conn, template_id, true)?
        {
            return Err("No puedes publicar esta plantilla.".to_owned());
        }
        publish_local_template_inner(conn, template_id, version_id, actor_id)
    })
}

fn publish_local_template_inner(
    conn: &mut SqliteConnection,
    template_id: &str,
    version_id: &str,
    actor_id: &str,
) -> Result<String, String> {
    let version = get_template_version(conn, version_id)?
        .ok_or_else(|| "Versión no encontrada en la caché local.".to_owned())?;
    if version.get("templateId").and_then(Value::as_str) != Some(template_id) {
        return Err("La versión no pertenece a esta plantilla.".to_owned());
    }
    if version.get("status").and_then(Value::as_str) != Some("draft") {
        return Err("Solo un borrador puede publicarse.".to_owned());
    }
    let at = now();
    diesel::sql_query(
        "UPDATE template_versions SET status = 'published', updated_at = :updated_at WHERE id = :id",
    )
    .bind::<Text, _>(at.as_str())
    .bind::<Text, _>(version_id)
    .execute(conn)
    .map_err(|error| error.to_string())?;
    diesel::sql_query(
        "UPDATE templates SET current_version_id = :version_id, status = 'published', updated_at = :updated_at WHERE id = :id",
    )
    .bind::<Text, _>(version_id)
    .bind::<Text, _>(at.as_str())
    .bind::<Text, _>(template_id)
    .execute(conn)
    .map_err(|error| error.to_string())?;
    enqueue_outbox(
        conn,
        "publish_template_version",
        "template_version",
        version_id,
        &json!({
            "templateId": template_id,
            "versionId": version_id,
            "createdBy": actor_id,
        }),
    )
}

pub fn update_local_patient(
    conn: &mut SqliteConnection,
    patient_id: &str,
    form: &Value,
    actor_id: &str,
) -> Result<String, String> {
    immediate(conn, |conn| {
        let scope = patient_write_scope(conn, actor_id)?;
        if form.get("clinicId").is_some_and(|id| id != &scope.clinic_id) {
            return Err("El paciente no pertenece a esta práctica.".to_owned());
        }
        update_local_patient_inner(conn, patient_id, form, actor_id, &scope.clinic_id)
    })
}

fn update_local_patient_inner(
    conn: &mut SqliteConnection,
    patient_id: &str,
    form: &Value,
    actor_id: &str,
    clinic_id: &str,
) -> Result<String, String> {
    let national_id = form
        .get("nationalId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let at = now();
    let changed = diesel::sql_query(
        "UPDATE patients SET full_name = :full_name, national_id = :national_id, birth_date = :birth_date, sex = :sex, phone = :phone, notes = :notes, medical_record_no = :medical_record_no, allergies = :allergies, updated_at = :updated_at \
         WHERE id = :id AND clinic_id = :clinic_id AND deleted_at IS NULL \
         AND NOT EXISTS (SELECT 1 FROM outbox o WHERE o.entity_id = patients.id AND o.status <> 'synced' \
             AND (o.clinic_id IS NOT patients.clinic_id OR o.actor_id IS NOT :actor_id))",
    )
    .bind::<Text, _>(form.get("fullName").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(national_id)
    .bind::<Text, _>(form.get("birthDate").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(form.get("sex").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(form.get("phone").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(form.get("notes").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(form.get("medicalRecordNo").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(form.get("allergies").and_then(Value::as_str).unwrap_or_default())
    .bind::<Text, _>(at.as_str())
    .bind::<Text, _>(patient_id)
    .bind::<Text, _>(clinic_id)
    .bind::<Text, _>(actor_id)
    .execute(conn)
    .map_err(|error| error.to_string())?;
    if changed != 1 {
        return Err("Paciente no encontrado en la caché local.".to_owned());
    }
    enqueue_outbox(
        conn,
        "update_patient",
        "patient",
        patient_id,
        &json!({
            "patientId": patient_id,
            "clinicId": clinic_id,
            "fullName": form.get("fullName").and_then(Value::as_str).unwrap_or_default(),
            "nationalId": national_id,
            "birthDate": form.get("birthDate").and_then(Value::as_str).unwrap_or_default(),
            "sex": form.get("sex").and_then(Value::as_str).unwrap_or_default(),
            "phone": form.get("phone").and_then(Value::as_str).unwrap_or_default(),
            "notes": form.get("notes").and_then(Value::as_str).unwrap_or_default(),
            "medicalRecordNo": form.get("medicalRecordNo").and_then(Value::as_str).unwrap_or_default(),
            "allergies": form.get("allergies").and_then(Value::as_str).unwrap_or_default(),
            "createdBy": actor_id,
        }),
    )
}

#[cfg(test)]
pub(crate) mod issued_snapshot_tests {
    use super::*;

    pub(crate) fn seed_render_inputs(conn: &mut SqliteConnection, actor: &str, doctor: &str) {
        save_local_session_in(conn, "fixture-token", &json!({"id": actor}), Some(&json!({
            "profile": {"id": actor, "displayName": "Fixture Doctor", "status": "active"},
            "role": "doctor", "doctor": {"id": doctor, "specialty": "Fixture specialty",
                "licenseNo": "FIXTURE", "nationalId": "fixture-doctor", "phone": "fixture-phone", "email": "fixture@example.invalid"},
            "clinic": {"id": "clinic", "name": "Fixture Clinic", "timezone": "America/Guayaquil"}
        })), "2099-01-01T00:00:00Z", "password_only").unwrap();
        cache_clinic(conn, &json!({
            "id": "clinic", "name": "Fixture Clinic", "address": "Fixture Address", "phone": "Fixture Phone",
            "timezone": "America/Guayaquil", "retention_days": 30,
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"
        })).unwrap();
        cache_patient(conn, &json!({
            "id": "patient", "clinic_id": "clinic", "full_name": "Fixture Patient", "birth_date": "2000-01-01",
            "national_id": "fixture-patient", "sex": "fixture-sex", "medical_record_no": "fixture-record",
            "allergies": "fixture-allergy", "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"
        })).unwrap();
        cache_template(
            conn,
            &json!({
                "id": "parent-template", "owner_type": "clinic", "owner_id": "clinic",
                "name": "Fixture Template", "current_version_id": "template", "status": "published",
                "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"
            }),
        )
        .unwrap();
        cache_template_version(
            conn,
            &json!({
                "id": "template", "template_id": "parent-template", "version_no": 1,
                "doc_json": crate::forms::default_document_json(), "variables_spec": "[]",
                "theme": "{\"marginMm\":14}", "status": "published",
                "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"
            }),
        )
        .unwrap();
    }

    pub(crate) fn server_issued(id: &str, doctor: &str, status: &str) -> Value {
        let doc_json = crate::forms::default_document_json();
        let theme = "{\"marginMm\":14}";
        let issued_at = "2026-01-01T15:00:00Z";
        let variables = crate::forms::TEMPLATE_VARIABLES.map(|key| {
            let value = match key {
                "patient.name" => "Fixture Patient",
                "doctor.name" => "Fixture Doctor",
                "clinic.name" => "Fixture Clinic",
                "prescription.number" => "000100",
                "prescription.date" => "01-01-2026",
                "prescription.time" => "10:00",
                "prescription.diagnosis" => "Frozen clinical content",
                _ => "—",
            };
            (key, value)
        });
        let snapshot = json!({
            "version": 1, "prescriptionId": id, "clientId": id, "clinicId": "clinic",
            "patientId": "patient", "patientBirthDate": null, "doctorId": doctor, "actorId": "actor",
            "deviceId": "server-device", "templateVersionId": "template", "rxNumber": 100,
            "issuedAt": issued_at, "docSha256": hex::encode(Sha256::digest(doc_json.as_bytes())),
            "docJson": doc_json, "theme": theme, "themeSha256": hex::encode(Sha256::digest(theme)),
            "assets": [], "variables": variables, "medications": [{"name":"Fixture medicine",
                "dose":"Fixture dose","route":"","frequency":"","duration":"","quantity":"","notes":""}]
        });
        json!({
            "id": id, "patientId": "patient", "doctorId": doctor, "clinicId": "clinic",
            "templateVersionId": "template", "status": status, "revision": 1, "clientId": id,
            "diagnosis": "Frozen clinical content", "rxNumber": 100, "signedAt": issued_at,
            "createdAt": now(), "updatedAt": issued_at, "createdBy": "actor", "items": [],
            "verification": {"code": "AAAA-BBBB-CCCC-DDDD", "status": if status == "signed" { "valid" } else { status }},
            "issuedSnapshot": snapshot
        })
    }

    pub(crate) fn trusted_origin(conn: &mut SqliteConnection) {
        set_meta(
            conn,
            "pdf_public_base",
            &json!({"server": crate::http::api_base(), "base": "https://example.test"}).to_string(),
        )
        .unwrap();
    }

    #[test]
    fn offline_pdf_actions_online_first_prescriptions_cached_issued_document_survives_restart_and_expires(
    ) {
        let path = std::env::temp_dir().join(format!("issued-snapshot-{}.sqlite", Uuid::now_v7()));
        let mut conn = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
        initialize_test_db(&mut conn);
        seed_render_inputs(&mut conn, "actor", "doctor");
        trusted_origin(&mut conn);
        let mut server = server_issued("issued", "doctor", "signed");
        let mut snapshot: crate::api::IssuedSnapshot =
            serde_json::from_value(server["issuedSnapshot"].clone()).unwrap();
        let mut document = crate::forms::parse_document(&snapshot.doc_json).unwrap();
        document.letterhead.logo_asset_id = Some("pinned-logo".into());
        snapshot.doc_json = serde_json::to_string(&document).unwrap();
        snapshot.doc_sha256 = hex::encode(Sha256::digest(snapshot.doc_json.as_bytes()));
        let image = crate::pdf::qr_png("synthetic logo").unwrap();
        let image_hash = hex::encode(Sha256::digest(&image));
        snapshot.assets.push(crate::api::IssuedSnapshotAsset {
            id: "pinned-logo".into(),
            sha256: image_hash.clone(),
        });
        server["issuedSnapshot"] = json!(snapshot);
        let row = observe_server_draft(&mut conn, &server).unwrap();
        let image_dir = path.with_extension("assets");
        let source = |bytes: &[u8]| {
            use base64::Engine;
            crate::api::PreviewImageSource {
                asset_id: "pinned-logo".into(),
                data_url: format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(bytes)
                ),
            }
        };
        assert!(issued_snapshot_preview(&mut conn, &row).is_err());
        assert!(offline_pdf_action_input(&mut conn, "issued").is_err());
        let missing = uncached_issued_assets(&mut conn, &row).unwrap();
        assert!(cache_issued_preview_images(&mut conn, &missing, &[], &image_dir).is_err());
        assert!(
            cache_issued_preview_images(&mut conn, &missing, &[source(b"wrong")], &image_dir)
                .is_err()
        );
        let sources = [source(&image)];
        cache_issued_preview_images(&mut conn, &missing, &sources, &image_dir).unwrap();
        let image_path = image_dir.join("pinned-logo.bin");
        for corrupt in [false, true] {
            if corrupt {
                std::fs::write(&image_path, b"corrupt").unwrap();
            } else {
                std::fs::remove_file(&image_path).unwrap();
            }
            assert!(issued_snapshot_preview(&mut conn, &row).is_err());
            assert!(offline_pdf_action_input(&mut conn, "issued").is_err());
            let missing = uncached_issued_assets(&mut conn, &row).unwrap();
            cache_issued_preview_images(&mut conn, &missing, &sources, &image_dir).unwrap();
            assert!(uncached_issued_assets(&mut conn, &row).unwrap().is_empty());
        }
        let expected = issued_snapshot_preview(&mut conn, &row).unwrap();
        assert_eq!(expected.rx_number, Some(100));
        assert_eq!(expected.issued_at, "2026-01-01T15:00:00Z");
        assert_eq!(expected.medications[0].name, "Fixture medicine");
        assert!(expected
            .variables
            .iter()
            .any(|variable| variable.value == "Frozen clinical content"));
        assert!(expected.qr_data_url.is_some());
        assert_eq!(expected.image_sources[0].asset_id, "pinned-logo");
        drop(conn);
        let mut conn = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
        exec(&mut conn, "UPDATE patients SET full_name = 'Changed'").unwrap();
        exec(
            &mut conn,
            "UPDATE template_versions SET doc_json = '{}', theme = '{}'",
        )
        .unwrap();
        assert_eq!(issued_snapshot_preview(&mut conn, &row).unwrap(), expected);
        assert!(update_local_prescription(
            &mut conn,
            "issued",
            "edit",
            "",
            "ambulatorio",
            None,
            "",
            "",
            "actor"
        )
        .is_err());
        for status in ["superseded", "voided"] {
            let mut transition = server.clone();
            transition["status"] = json!(status);
            transition["verification"]["status"] = json!(status);
            let row = observe_server_draft(&mut conn, &transition).unwrap();
            let mut transitioned = expected.clone();
            transitioned.status = status.to_owned();
            assert_eq!(
                issued_snapshot_preview(&mut conn, &row).unwrap(),
                transitioned
            );
            let (input, filename) = offline_pdf_action_input(&mut conn, "issued").unwrap();
            assert!(
                matches!(&input.mode, crate::pdf::RenderMode::Final { code, verify_url }
                if code == "AAAA-BBBB-CCCC-DDDD" && verify_url == "https://example.test/verify/AAAA-BBBB-CCCC-DDDD")
            );
            assert!(filename.contains("Fixture Patient-receta-01-01-2026"));
            assert_eq!(
                input.assets,
                vec![("pinned-logo".to_owned(), image.clone())]
            );
            assert!(crate::pdf::render(&input).unwrap().starts_with(b"%PDF-"));
        }
        let mut changed = server;
        changed["issuedSnapshot"]["medications"][0]["name"] = json!("Changed medication");
        assert!(observe_server_draft(&mut conn, &changed).is_err());
        enqueue_outbox(
            &mut conn,
            "update_patient",
            "patient",
            "patient",
            &json!({"fullName": "Pending"}),
        )
        .unwrap();
        let outbox = outbox_rows(&mut conn).unwrap();
        assert_eq!(
            get_prescription(&mut conn, "issued").unwrap().unwrap()["rxNumber"],
            100
        );
        assert_eq!(evict_expired(&mut conn).unwrap(), 0);
        exec(
            &mut conn,
            "UPDATE prescriptions SET created_at = '2000-01-01T00:00:00Z'",
        )
        .unwrap();
        assert_eq!(evict_expired(&mut conn).unwrap(), 1);
        assert!(offline_pdf_action_input(&mut conn, "issued").is_err());
        assert!(issued_snapshot_preview(&mut conn, &row).is_err());
        assert_eq!(outbox_rows(&mut conn).unwrap(), outbox);
        drop(conn);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(image_path).unwrap();
        std::fs::remove_dir(image_dir).unwrap();
    }
}

fn is_draft_operation(operation: &str) -> bool {
    matches!(
        operation,
        "create_prescription"
            | "update_prescription"
            | "upsert_prescription_item"
            | "delete_prescription_item"
            | "reorder_prescription_items"
    )
}

fn load_draft_state(conn: &mut SqliteConnection, id: &str) -> Result<Value, String> {
    get_meta(conn, &format!("draft_sync:{id}"))?
        .map(|value| serde_json::from_str(&value).map_err(|error| error.to_string()))
        .transpose()
        .map(|value| value.unwrap_or_else(|| json!({"state":"clean"})))
}

fn save_draft_state(conn: &mut SqliteConnection, id: &str, state: &Value) -> Result<(), String> {
    set_meta(conn, &format!("draft_sync:{id}"), &state.to_string())
}

fn draft_state_protected(conn: &mut SqliteConnection, id: &str) -> Result<bool, String> {
    let state = load_draft_state(conn, id)?;
    Ok(state
        .get("state")
        .and_then(Value::as_str)
        .is_some_and(|state| state != "clean")
        || state.get("recovery").is_some_and(|value| !value.is_null())
        || state
            .get("pendingChoice")
            .is_some_and(|value| !value.is_null()))
}

fn local_draft_value(conn: &mut SqliteConnection, id: &str) -> Result<Option<Value>, String> {
    get_prescription(conn, id)
}

fn ensure_draft_base(conn: &mut SqliteConnection, id: &str) -> Result<(), String> {
    let mut state = load_draft_state(conn, id)?;
    if state.get("base").is_none_or(Value::is_null) && state.get("localOnly") != Some(&json!(true))
    {
        let row = local_draft_value(conn, id)?.ok_or("Receta no encontrada en la caché local.")?;
        if state.get("baseRevision").and_then(Value::as_i64).is_some() {
            state["base"] = row;
        } else {
            state["state"] = json!("legacy_review");
            state["local"] = row;
        }
        save_draft_state(conn, id, &state)?;
    }
    Ok(())
}

fn ensure_draft_editable(conn: &mut SqliteConnection, id: &str) -> Result<(), String> {
    let state = load_draft_state(conn, id)?;
    if matches!(
        state.get("state").and_then(Value::as_str),
        Some("conflict" | "resolving" | "recovery")
    ) {
        return Err("Resuelve el conflicto antes de modificar esta receta.".to_owned());
    }
    Ok(())
}

fn migrate_draft_conflicts(conn: &mut SqliteConnection) -> Result<(), String> {
    immediate(conn, |conn| {
        let present = diesel::sql_query("SELECT COUNT(*) AS value FROM pragma_table_info('prescriptions') WHERE name = 'revision'")
            .load::<IntRow>(conn).map_err(|error| error.to_string())?;
        if present.iter().all(|row| row.value == 0) {
            exec(
                conn,
                "ALTER TABLE prescriptions ADD COLUMN revision INTEGER",
            )?;
        }
        let rows = diesel::sql_query("SELECT DISTINCT COALESCE(CASE WHEN json_valid(payload_json) THEN json_extract(payload_json, '$.prescriptionId') END, CASE WHEN entity_type = 'prescription' THEN entity_id END) AS value FROM outbox WHERE status IN ('pending','failed') AND operation IN ('create_prescription','update_prescription','upsert_prescription_item','delete_prescription_item','reorder_prescription_items')")
            .load::<OptRow>(conn).map_err(|error| error.to_string())?;
        for id in rows.into_iter().filter_map(|row| row.value) {
            if get_meta(conn, &format!("draft_sync:{id}"))?.is_none() {
                save_draft_state(
                    conn,
                    &id,
                    &json!({"state":"legacy_review","base":null,"baseRevision":null}),
                )?;
            }
        }
        Ok(())
    })
}

fn related_outbox(conn: &mut SqliteConnection, id: &str) -> Result<Vec<Value>, String> {
    let rows = outbox_rows(conn)?;
    Ok(rows
        .into_iter()
        .filter(|row| {
            if row.get("status").and_then(Value::as_str) == Some("synced") {
                return false;
            }
            let payload = row
                .get("payloadJson")
                .and_then(Value::as_str)
                .and_then(|value| serde_json::from_str::<Value>(value).ok())
                .unwrap_or(Value::Null);
            row.get("entityId").and_then(Value::as_str) == Some(id)
                || payload.get("prescriptionId").and_then(Value::as_str) == Some(id)
        })
        .collect())
}

fn authorize_server_draft(conn: &mut SqliteConnection, current: &Value) -> Result<String, String> {
    let id = current
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or("Receta inválida.")?;
    let identity = local_identity(conn)?.ok_or("Sesión local no disponible.")?;
    let scope = local_scope(conn)?;
    let active = current_draft_scope(conn)?;
    check_pending_owner(conn, id, &active)?;
    if !permitted(&identity, current, "read")
        || get_meta(conn, &format!("prescription_scope:{id}"))?
            .is_some_and(|recorded| Some(recorded) != scope)
    {
        return Err("Receta no encontrada en la caché local.".to_owned());
    }
    if current
        .get("revision")
        .and_then(Value::as_i64)
        .is_none_or(|revision| revision < 0)
        || !current.get("items").is_some_and(Value::is_array)
    {
        return Err("La respuesta de la receta está incompleta.".to_owned());
    }
    Ok(id.to_owned())
}

fn install_server_draft(conn: &mut SqliteConnection, current: &Value) -> Result<(), String> {
    let id = authorize_server_draft(conn, current)?;
    let mut row = json!({});
    for (camel, snake) in [
        ("id", "id"),
        ("patientId", "patient_id"),
        ("doctorId", "doctor_id"),
        ("clinicId", "clinic_id"),
        ("templateVersionId", "template_version_id"),
        ("status", "status"),
        ("revision", "revision"),
        ("rxNumber", "rx_number"),
        ("diagnosis", "diagnosis"),
        ("validity", "validity"),
        ("recetarioType", "recetario_type"),
        ("validityDays", "validity_days"),
        ("warningSigns", "warning_signs"),
        ("instructions", "instructions"),
        ("signedAt", "signed_at"),
        ("issuedSnapshot", "issued_snapshot"),
        ("verification", "verification"),
        ("voidedAt", "voided_at"),
        ("voidReason", "void_reason"),
        ("clientId", "client_id"),
        ("supersedesId", "supersedes_id"),
        ("createdAt", "created_at"),
        ("updatedAt", "updated_at"),
        ("createdBy", "created_by"),
    ] {
        row[snake] = current.get(camel).cloned().unwrap_or(Value::Null);
    }
    if row["recetario_type"].is_null() {
        row["recetario_type"] = json!("ambulatorio");
    }
    if row["client_id"].is_null() {
        row["client_id"] = json!(id);
    }
    row["synced_at"] = json!(now());
    cache_prescription_unchecked(conn, &row)?;
    clear_prescription_items_unchecked(conn, &id)?;
    for item in current["items"]
        .as_array()
        .ok_or("Medicamentos inválidos.")?
    {
        let item_id = item
            .get("id")
            .and_then(Value::as_str)
            .ok_or("Medicamento inválido.")?;
        if item
            .get("prescriptionId")
            .and_then(Value::as_str)
            .is_some_and(|value| value != id)
        {
            return Err("El medicamento no corresponde a la receta.".to_owned());
        }
        let collision = diesel::sql_query(
            "SELECT prescription_id AS value FROM prescription_items WHERE id = ?",
        )
        .bind::<Text, _>(item_id)
        .load::<TextRow>(conn)
        .map_err(|error| error.to_string())?;
        if collision.iter().any(|row| row.value != id) {
            return Err("Identidad de medicamento inválida.".to_owned());
        }
        cache_prescription_item_unchecked(
            conn,
            &json!({
                "id":item_id,"prescription_id":id,"position":item["position"],"med_name":item["medName"],
                "dose":item["dose"],"route":item["route"],"frequency":item["frequency"],"duration":item["duration"],
                "quantity":item["quantity"],"quantity_number":item["quantityNumber"],"notes":item["notes"],
                "created_at":current["createdAt"],"updated_at":current["updatedAt"],"created_by":current["createdBy"]
            }),
        )?;
    }
    Ok(())
}

fn preserve_recovery(
    conn: &mut SqliteConnection,
    id: &str,
    state: &mut Value,
    reason: &str,
) -> Result<(), String> {
    let candidate = match state.get("local").filter(|value| !value.is_null()) {
        Some(local) => local.clone(),
        None => local_draft_value(conn, id)?.ok_or("Receta no encontrada en la caché local.")?,
    };
    if let Some(existing) = state
        .get("recovery")
        .filter(|value| !value.is_null())
        .cloned()
    {
        if existing.get("local") == Some(&candidate) {
            return Ok(());
        }
        if !state.get("recoveryHistory").is_some_and(Value::is_array) {
            state["recoveryHistory"] = json!([]);
        }
        state["recoveryHistory"]
            .as_array_mut()
            .ok_or("Recuperación inválida.")?
            .push(existing);
    }
    let local = candidate;
    state["recovery"] = json!({
        "authoritative":false,"issued":false,"label":"Copia local de recuperación; no emitida",
        "reason":reason,"local":local,"operations":related_outbox(conn,id)?,
        "createdAt":now()
    });
    Ok(())
}

fn record_draft_conflict_inner(
    conn: &mut SqliteConnection,
    id: &str,
    current: &Value,
) -> Result<(), String> {
    let current_id = authorize_server_draft(conn, current)?;
    if current_id != id {
        let local =
            local_draft_value(conn, id)?.ok_or("Receta no encontrada en la caché local.")?;
        if current.get("clientId") != local.get("clientId")
            || local.get("clientId").and_then(Value::as_str) != Some(id)
            || current.get("clinicId") != local.get("clinicId")
            || current.get("patientId") != local.get("patientId")
        {
            return Err("La receta del servidor no corresponde al borrador local.".to_owned());
        }
        let mut state = load_draft_state(conn, id)?;
        state["identityReviewJournal"] =
            json!({"pendingChoice":state.get("pendingChoice"),"inflight":state.get("inflight")});
        state["local"] = local;
        state["current"] = current.clone();
        state["state"] = json!("legacy_review");
        state["identityMismatch"] = json!(true);
        preserve_recovery(conn,id,&mut state,"La creación anterior tiene otra identidad en el servidor. Conserva esta copia y copia su contenido a un borrador nuevo; no se sobrescribirá ninguna receta.")?;
        state["pendingChoice"] = Value::Null;
        state["inflight"] = Value::Null;
        return save_draft_state(conn, id, &state);
    }
    let mut state = load_draft_state(conn, id)?;
    if state.get("state").and_then(Value::as_str) != Some("recovery") {
        state["local"] =
            local_draft_value(conn, id)?.ok_or("Receta no encontrada en la caché local.")?;
    }
    state["current"] = current.clone();
    if state
        .get("pendingChoice")
        .is_some_and(|value| !value.is_null())
        || state.get("inflight").is_some_and(|value| !value.is_null())
    {
        let rejected = json!({"pendingChoice":state.get("pendingChoice"),"inflight":state.get("inflight"),"currentRevision":current["revision"]});
        if !state.get("rejectedChoices").is_some_and(Value::is_array) {
            state["rejectedChoices"] = json!([]);
        }
        state["rejectedChoices"]
            .as_array_mut()
            .ok_or("Diario de elecciones inválido.")?
            .push(rejected);
    }
    state["pendingChoice"] = Value::Null;
    state["inflight"] = Value::Null;
    state["state"] = json!("conflict");
    if current.get("status").and_then(Value::as_str) != Some("draft") {
        preserve_recovery(conn, id, &mut state, "La receta del servidor ya está emitida; los cambios del borrador local no se aplicaron.")?;
        state["state"] = json!("recovery");
        state["base"] = current.clone();
        state["baseRevision"] = current["revision"].clone();
        save_draft_state(conn, id, &state)?;
        install_server_draft(conn, current)?;
    }
    save_draft_state(conn, id, &state)
}

pub fn record_draft_conflict(
    conn: &mut SqliteConnection,
    id: &str,
    current: &Value,
) -> Result<(), String> {
    immediate(conn, |conn| record_draft_conflict_inner(conn, id, current))
}

pub fn draft_conflict_state(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<Option<Value>, String> {
    let Some(local) = get_prescription(conn, id)? else {
        return Ok(None);
    };
    let mut state = load_draft_state(conn, id)?;
    if !matches!(
        state.get("state").and_then(Value::as_str),
        Some("conflict" | "legacy_review" | "resolving" | "recovery")
    ) && !state.get("recovery").is_some_and(|value| !value.is_null())
    {
        return Ok(None);
    }
    state["prescriptionId"] = json!(id);
    if state.get("local").is_none_or(Value::is_null) {
        state["local"] = local;
    }
    Ok(Some(state))
}

pub fn list_draft_conflicts(conn: &mut SqliteConnection) -> Result<Vec<Value>, String> {
    let mut conflicts = Vec::new();
    for row in list_prescriptions(conn, "")? {
        if let Some(state) =
            draft_conflict_state(conn, row["id"].as_str().ok_or("Receta inválida.")?)?
        {
            conflicts.push(state);
        }
    }
    Ok(conflicts)
}

pub fn observe_server_draft(conn: &mut SqliteConnection, current: &Value) -> Result<Value, String> {
    immediate(conn, |conn| {
        let id = authorize_server_draft(conn, current)?;
        let mut state = load_draft_state(conn, &id)?;
        let active_pending = pending_outbox_for(conn, &id)?;
        let unresolved = matches!(
            state.get("state").and_then(Value::as_str),
            Some("conflict" | "legacy_review" | "resolving" | "recovery")
        );
        if active_pending || unresolved {
            let journal_pending = state
                .get("pendingChoice")
                .is_some_and(|value| !value.is_null())
                || state.get("inflight").is_some_and(|value| !value.is_null());
            if journal_pending && current.get("status").and_then(Value::as_str) == Some("draft") {
                state["observedCurrent"] = current.clone();
                save_draft_state(conn, &id, &state)?;
                return local_draft_value(conn, &id)?
                    .ok_or("Receta no encontrada en la caché local.".to_owned());
            }
            if state.get("state").and_then(Value::as_str) == Some("legacy_review")
                && current.get("status").and_then(Value::as_str) == Some("draft")
            {
                state["current"] = current.clone();
                state["local"] = local_draft_value(conn, &id)?.unwrap_or(Value::Null);
                save_draft_state(conn, &id, &state)?;
                return local_draft_value(conn, &id)?
                    .ok_or("Receta no encontrada en la caché local.".to_owned());
            }
            let authoritative = current.get("status").and_then(Value::as_str) != Some("draft");
            let already_reconciled = state.get("base") == Some(current)
                && !matches!(
                    state.get("state").and_then(Value::as_str),
                    Some("conflict" | "legacy_review" | "resolving" | "recovery")
                );
            if !already_reconciled
                && (authoritative
                    || state.get("baseRevision").and_then(Value::as_i64)
                        != current.get("revision").and_then(Value::as_i64))
            {
                record_draft_conflict_inner(conn, &id, current)?;
            } else if state.get("state").and_then(Value::as_str) == Some("legacy_review") {
                state["current"] = current.clone();
                state["local"] = local_draft_value(conn, &id)?.unwrap_or(Value::Null);
                save_draft_state(conn, &id, &state)?;
            }
            return local_draft_value(conn, &id)?
                .ok_or("Receta no encontrada en la caché local.".to_owned());
        }
        install_server_draft(conn, current)?;
        state["state"] = json!("clean");
        state["base"] = current.clone();
        state["baseRevision"] = current["revision"].clone();
        state["local"] = current.clone();
        save_draft_state(conn, &id, &state)?;
        local_draft_value(conn, &id)?.ok_or("Receta no encontrada en la caché local.".to_owned())
    })
}

fn replay_prescription_id(row: &Value, payload: &Value) -> Option<String> {
    payload
        .get("prescriptionId")
        .and_then(Value::as_str)
        .or_else(|| {
            (row.get("entityType").and_then(Value::as_str) == Some("prescription"))
                .then(|| row.get("entityId").and_then(Value::as_str))
                .flatten()
        })
        .map(str::to_owned)
}

fn require_replay_scope(conn: &mut SqliteConnection, row: &Value) -> Result<(), String> {
    let scope = current_draft_scope(conn)?;
    if row["clinicId"] != scope.clinic_id || row["actorId"] != scope.actor_id {
        return Err("La operación pertenece a otra identidad o práctica.".to_owned());
    }
    let id = row["id"].as_str().ok_or("Operación inválida.")?;
    let operation = diesel::sql_query(
        "SELECT entity_id AS value FROM outbox WHERE id = ? AND clinic_id = ? AND actor_id = ? AND operation = ?",
    )
    .bind::<Text, _>(id)
    .bind::<Text, _>(&scope.clinic_id)
    .bind::<Text, _>(&scope.actor_id)
    .bind::<Text, _>(row["operation"].as_str().ok_or("Operación inválida.")?)
    .get_result::<TextRow>(conn)
    .map_err(|error| error.to_string())?;
    if row["entityId"] != operation.value {
        return Err("Operación inválida.".to_owned());
    }
    Ok(())
}

pub fn prepare_draft_replay(
    conn: &mut SqliteConnection,
    row: &Value,
    current: &Value,
) -> Result<Option<Value>, String> {
    immediate(conn, |conn| {
        require_replay_scope(conn, row)?;
        let operation = row
            .get("operation")
            .and_then(Value::as_str)
            .ok_or("Operación inválida.")?;
        let mut payload: Value = serde_json::from_str(
            row.get("payloadJson")
                .and_then(Value::as_str)
                .ok_or("Operación inválida.")?,
        )
        .map_err(|error| error.to_string())?;
        if !is_draft_operation(operation) {
            return Err("La operación no corresponde a un borrador.".to_owned());
        }
        let id = replay_prescription_id(row, &payload).ok_or("Receta inválida.")?;
        let local =
            get_prescription(conn, &id)?.ok_or("Receta no encontrada en la caché local.")?;
        let identity = local_identity(conn)?.ok_or("Sesión local no disponible.")?;
        if !permitted(&identity, &local, "read") {
            return Err("Receta no encontrada en la caché local.".to_owned());
        }
        let mut state = load_draft_state(conn, &id)?;
        if state.pointer("/inflight/rowId") == row.get("id")
            && state.get("inflight").is_some_and(Value::is_object)
            && state.get("state").and_then(Value::as_str) != Some("recovery")
        {
            let mut prepared = row.clone();
            prepared["payloadJson"] = json!(state["inflight"]["payload"].to_string());
            return Ok(Some(prepared));
        }
        if state.get("state").and_then(Value::as_str) == Some("legacy_review") {
            if !current.is_null() {
                authorize_server_draft(conn, current)?;
                if current.get("status").and_then(Value::as_str) != Some("draft") {
                    record_draft_conflict_inner(conn, &id, current)?;
                } else {
                    state["current"] = current.clone();
                    state["local"] = local;
                    save_draft_state(conn, &id, &state)?;
                }
            }
            return Ok(None);
        }
        if matches!(
            state.get("state").and_then(Value::as_str),
            Some("conflict" | "resolving" | "recovery")
        ) {
            return Ok(None);
        }
        if operation == "create_prescription" {
            if payload
                .get("prescriptionId")
                .and_then(Value::as_str)
                .is_some_and(|requested| requested != id)
            {
                return Err(
                    "La identidad del borrador no coincide con la creación pendiente.".to_owned(),
                );
            }
            payload["prescriptionId"] = json!(id);
            authorize_create_replay(conn, &payload)?;
            if !current.is_null() {
                authorize_server_draft(conn, current)?;
                if current.get("id").and_then(Value::as_str) != Some(id.as_str()) {
                    return Err("Receta inválida.".to_owned());
                }
                if current.get("status").and_then(Value::as_str) != Some("draft")
                    || current
                        .get("revision")
                        .and_then(Value::as_i64)
                        .is_some_and(|revision| revision > 0)
                {
                    record_draft_conflict_inner(conn, &id, current)?;
                    return Ok(None);
                }
            }
        } else {
            if current.is_null() {
                return Err("No se pudo comprobar la receta del servidor.".to_owned());
            }
            authorize_server_draft(conn, current)?;
            if current.get("id").and_then(Value::as_str) != Some(id.as_str()) {
                return Err("Receta inválida.".to_owned());
            }
            if current.get("status").and_then(Value::as_str) != Some("draft") {
                record_draft_conflict_inner(conn, &id, current)?;
                return Ok(None);
            }
            if state.get("baseRevision").and_then(Value::as_i64).is_none() {
                state["state"] = json!("legacy_review");
                state["local"] = local;
                state["current"] = current.clone();
                save_draft_state(conn, &id, &state)?;
                return Ok(None);
            }
            if state.get("baseRevision") != current.get("revision") {
                record_draft_conflict_inner(conn, &id, current)?;
                return Ok(None);
            }
            payload["expectedRevision"] = current["revision"].clone();
        }
        payload["operationId"] = row["id"].clone();
        state["inflight"] = json!({"rowId":row["id"],"payload":payload});
        save_draft_state(conn, &id, &state)?;
        let mut prepared = row.clone();
        prepared["payloadJson"] = json!(payload.to_string());
        Ok(Some(prepared))
    })
}

pub fn acknowledge_draft_replay(
    conn: &mut SqliteConnection,
    row: &Value,
    response: &Value,
) -> Result<(), String> {
    immediate(conn, |conn| {
        require_replay_scope(conn, row)?;
        if !row
            .get("operation")
            .and_then(Value::as_str)
            .is_some_and(is_draft_operation)
        {
            return Err("La operación no corresponde a un borrador.".to_owned());
        }
        let payload: Value = serde_json::from_str(
            row.get("payloadJson")
                .and_then(Value::as_str)
                .ok_or("Operación inválida.")?,
        )
        .map_err(|error| error.to_string())?;
        let id = replay_prescription_id(row, &payload).ok_or("Receta inválida.")?;
        if authorize_server_draft(conn, response)? != id {
            return Err("Receta inválida.".to_owned());
        }
        let operation_id = row
            .get("id")
            .and_then(Value::as_str)
            .ok_or("Operación inválida.")?;
        let statuses = diesel::sql_query("SELECT status AS value FROM outbox WHERE id = ?")
            .bind::<Text, _>(operation_id)
            .load::<TextRow>(conn)
            .map_err(|error| error.to_string())?;
        if statuses.iter().any(|row| row.value == "synced") {
            return Ok(());
        }
        if statuses.is_empty() {
            return Err("Operación no encontrada.".to_owned());
        }
        if response.get("status").and_then(Value::as_str) != Some("draft")
            || (row.get("operation").and_then(Value::as_str) == Some("create_prescription")
                && response
                    .get("revision")
                    .and_then(Value::as_i64)
                    .is_some_and(|revision| revision > 0))
        {
            return record_draft_conflict_inner(conn, &id, response);
        }
        let mut state = load_draft_state(conn, &id)?;
        if matches!(
            state.get("state").and_then(Value::as_str),
            Some("conflict" | "legacy_review" | "resolving" | "recovery")
        ) {
            return Err("La receta tiene un conflicto pendiente.".to_owned());
        }
        mark_outbox_synced(
            conn,
            row.get("id")
                .and_then(Value::as_str)
                .ok_or("Operación inválida.")?,
        )?;
        state["base"] = response.clone();
        state["baseRevision"] = response["revision"].clone();
        state["localOnly"] = json!(false);
        state["inflight"] = Value::Null;
        let remaining = related_outbox(conn, &id)?;
        state["state"] = json!(if remaining.is_empty() {
            "clean"
        } else {
            "pending"
        });
        save_draft_state(conn, &id, &state)?;
        if remaining.is_empty() {
            install_server_draft(conn, response)?;
            state["local"] = response.clone();
        } else {
            diesel::sql_query("UPDATE prescriptions SET revision = ? WHERE id = ?")
                .bind::<BigInt, _>(response["revision"].as_i64().ok_or("Revisión inválida.")?)
                .bind::<Text, _>(&id)
                .execute(conn)
                .map_err(|error| error.to_string())?;
        }
        save_draft_state(conn, &id, &state)
    })
}

fn resolution_draft(local: &Value) -> Value {
    let mut draft = json!({});
    for field in [
        "diagnosis",
        "validity",
        "recetarioType",
        "validityDays",
        "warningSigns",
        "instructions",
    ] {
        draft[field] = local.get(field).cloned().unwrap_or(Value::Null);
    }
    let items = local
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    let mut selected = json!({});
                    for field in [
                        "id",
                        "position",
                        "medName",
                        "dose",
                        "route",
                        "frequency",
                        "duration",
                        "quantity",
                        "quantityNumber",
                        "notes",
                    ] {
                        selected[field] = item.get(field).cloned().unwrap_or(Value::Null);
                    }
                    selected
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    draft["items"] = json!(items);
    draft
}

pub fn begin_draft_resolution(
    conn: &mut SqliteConnection,
    id: &str,
    choice: &str,
) -> Result<Value, String> {
    immediate(conn, |conn| {
        let local = get_prescription(conn, id)?.ok_or("Receta no encontrada en la caché local.")?;
        let mut editable = local.clone();
        editable["status"] = json!("draft");
        let identity = local_identity(conn)?.ok_or("Sesión local no disponible.")?;
        if !permitted(&identity, &editable, "edit") {
            return Err("No tienes permiso para resolver esta receta.".to_owned());
        }
        let mut state = load_draft_state(conn, id)?;
        if state.get("identityMismatch") == Some(&json!(true)) {
            return Err("Esta copia anterior tiene otra identidad en el servidor. Copia su contenido a un borrador nuevo.".to_owned());
        }
        if let Some(pending) = state.get("pendingChoice").filter(|value| !value.is_null()) {
            if pending.get("choice").and_then(Value::as_str) == Some(choice) {
                return Ok(pending["request"].clone());
            }
            return Err("Hay una elección pendiente de confirmación del servidor.".to_owned());
        }
        if !matches!(
            state.get("state").and_then(Value::as_str),
            Some("conflict" | "legacy_review")
        ) {
            return Err("No hay un conflicto de borrador para resolver.".to_owned());
        }
        let current = state
            .get("current")
            .cloned()
            .ok_or("Actualiza la receta antes de elegir.")?;
        authorize_server_draft(conn, &current)?;
        if current.get("status").and_then(Value::as_str) != Some("draft") {
            return Err("La receta emitida del servidor es definitiva.".to_owned());
        }
        if choice != "local" {
            return Err("Elección inválida.".to_owned());
        }
        let local = state
            .get("local")
            .filter(|value| !value.is_null())
            .unwrap_or(&local);
        let request = json!({"expectedRevision":current["revision"],"operationId":Uuid::now_v7().to_string(),"draft":resolution_draft(local)});
        let operations: Vec<Value> = related_outbox(conn, id)?
            .into_iter()
            .filter(|row| {
                row.get("operation")
                    .and_then(Value::as_str)
                    .is_some_and(is_draft_operation)
            })
            .map(|row| row["id"].clone())
            .collect();
        state["pendingChoice"] =
            json!({"choice":choice,"request":request,"operationIds":operations});
        state["state"] = json!("resolving");
        save_draft_state(conn, id, &state)?;
        Ok(request)
    })
}

fn retire_draft_operations(
    conn: &mut SqliteConnection,
    id: &str,
    selected: Option<&Value>,
) -> Result<(), String> {
    for row in related_outbox(conn, id)? {
        if row
            .get("operation")
            .and_then(Value::as_str)
            .is_some_and(is_draft_operation)
            && selected.is_none_or(|ids| ids.as_array().is_some_and(|ids| ids.contains(&row["id"])))
        {
            mark_outbox_synced(conn, row["id"].as_str().ok_or("Operación inválida.")?)?;
        }
    }
    Ok(())
}

pub fn commit_draft_resolution(
    conn: &mut SqliteConnection,
    id: &str,
    response: &Value,
) -> Result<(), String> {
    immediate(conn, |conn| {
        if authorize_server_draft(conn, response)? != id {
            return Err("Receta inválida.".to_owned());
        }
        let mut state = load_draft_state(conn, id)?;
        if state.get("pendingChoice").is_none_or(Value::is_null)
            && state.pointer("/lastAcknowledgedChoice/response") == Some(response)
        {
            return Ok(());
        }
        let pending = state
            .get("pendingChoice")
            .filter(|value| !value.is_null())
            .cloned()
            .ok_or("No hay una elección pendiente.")?;
        if response.get("status").and_then(Value::as_str) != Some("draft") {
            return record_draft_conflict_inner(conn, id, response);
        }
        let expected = pending
            .pointer("/request/expectedRevision")
            .and_then(Value::as_i64)
            .ok_or("Revisión inválida.")?;
        if response.get("revision").and_then(Value::as_i64) != expected.checked_add(1) {
            return Err("La respuesta no corresponde a la elección pendiente.".to_owned());
        }
        if resolution_draft(response) != pending["request"]["draft"] {
            return Err("La respuesta no coincide con el borrador elegido.".to_owned());
        }
        preserve_recovery(
            conn,
            id,
            &mut state,
            "Contenido local conservado tras una elección explícita.",
        )?;
        retire_draft_operations(conn, id, pending.get("operationIds"))?;
        state["lastAcknowledgedChoice"] = json!({"request":pending["request"],"response":response});
        state["pendingChoice"] = Value::Null;
        state["state"] = json!("clean");
        state["base"] = response.clone();
        state["baseRevision"] = response["revision"].clone();
        state["local"] = response.clone();
        save_draft_state(conn, id, &state)?;
        install_server_draft(conn, response)
    })
}

pub fn resolve_draft_use_server(
    conn: &mut SqliteConnection,
    id: &str,
    current: &Value,
) -> Result<(), String> {
    immediate(conn, |conn| {
        if authorize_server_draft(conn, current)? != id {
            return Err("Receta inválida.".to_owned());
        }
        let mut state = load_draft_state(conn, id)?;
        if state
            .get("pendingChoice")
            .is_some_and(|value| !value.is_null())
        {
            return Err("Confirma la elección pendiente antes de cambiarla.".to_owned());
        }
        if state.get("current") != Some(current) {
            record_draft_conflict_inner(conn, id, current)?;
            return Ok(());
        }
        if current.get("status").and_then(Value::as_str) != Some("draft") {
            return record_draft_conflict_inner(conn, id, current);
        }
        let identity = local_identity(conn)?.ok_or("Sesión local no disponible.")?;
        if !permitted(&identity, current, "edit") {
            return Err("No tienes permiso para resolver esta receta.".to_owned());
        }
        preserve_recovery(
            conn,
            id,
            &mut state,
            "Se eligió usar el servidor; los cambios locales no son una receta emitida.",
        )?;
        retire_draft_operations(conn, id, None)?;
        state["state"] = json!("clean");
        state["base"] = current.clone();
        state["baseRevision"] = current["revision"].clone();
        state["local"] = current.clone();
        state["inflight"] = Value::Null;
        save_draft_state(conn, id, &state)?;
        install_server_draft(conn, current)
    })
}

pub fn cancel_draft_resolution(conn: &mut SqliteConnection, id: &str) -> Result<(), String> {
    get_prescription(conn, id)?.ok_or("Receta no encontrada en la caché local.")?;
    Ok(())
}

#[cfg(test)]
pub fn delete_local_prescription_item(
    conn: &mut SqliteConnection,
    id: &str,
    item_id: &str,
    actor: &str,
) -> Result<String, String> {
    immediate(conn, |conn| {
        ensure_draft_editable(conn, id)?;
        ensure_draft_base(conn, id)?;
        let local = get_prescription(conn, id)?.ok_or("Receta no encontrada en la caché local.")?;
        authorize_edit(conn, &local, actor)?;
        let deleted = diesel::sql_query(
            "DELETE FROM prescription_items WHERE id = ? AND prescription_id = ?",
        )
        .bind::<Text, _>(item_id)
        .bind::<Text, _>(id)
        .execute(conn)
        .map_err(|error| error.to_string())?;
        if deleted != 1 {
            return Err("Medicamento no encontrado.".to_owned());
        }
        for (position, item) in read_local_items(conn, id)?.into_iter().enumerate() {
            diesel::sql_query(
                "UPDATE prescription_items SET position = ? WHERE id = ? AND prescription_id = ?",
            )
            .bind::<Integer, _>((position + 1) as i32)
            .bind::<Text, _>(item["id"].as_str().ok_or("Medicamento inválido.")?)
            .bind::<Text, _>(id)
            .execute(conn)
            .map_err(|error| error.to_string())?;
        }
        enqueue_outbox(
            conn,
            "delete_prescription_item",
            "prescription_item",
            item_id,
            &json!({"prescriptionId":id,"itemId":item_id,"createdBy":actor}),
        )
    })
}

#[cfg(test)]
pub fn reorder_local_prescription_items(
    conn: &mut SqliteConnection,
    id: &str,
    item_ids: &[String],
    actor: &str,
) -> Result<String, String> {
    immediate(conn, |conn| {
        ensure_draft_editable(conn, id)?;
        ensure_draft_base(conn, id)?;
        let local = get_prescription(conn, id)?.ok_or("Receta no encontrada en la caché local.")?;
        authorize_edit(conn, &local, actor)?;
        let items = read_local_items(conn, id)?;
        let unique: std::collections::HashSet<&str> = item_ids.iter().map(String::as_str).collect();
        if unique.len() != items.len()
            || unique.len() != item_ids.len()
            || items
                .iter()
                .any(|item| !unique.contains(item["id"].as_str().unwrap_or_default()))
        {
            return Err("Incluye todos los medicamentos una sola vez.".to_owned());
        }
        for (position, item_id) in item_ids.iter().enumerate() {
            diesel::sql_query("UPDATE prescription_items SET position = ?, updated_at = ? WHERE id = ? AND prescription_id = ?")
                .bind::<Integer,_>((position + 1) as i32).bind::<Text,_>(now())
                .bind::<Text,_>(item_id).bind::<Text,_>(id).execute(conn).map_err(|error| error.to_string())?;
        }
        enqueue_outbox(
            conn,
            "reorder_prescription_items",
            "prescription",
            id,
            &json!({"prescriptionId":id,"itemIds":item_ids,"createdBy":actor}),
        )
    })
}

pub fn copy_draft_recovery(
    conn: &mut SqliteConnection,
    id: &str,
    actor: &str,
) -> Result<LocalCreatePrescription, String> {
    immediate(conn, |conn| {
        get_prescription(conn, id)?.ok_or("Receta no encontrada en la caché local.")?;
        let state = load_draft_state(conn, id)?;
        let source = state
            .pointer("/recovery/local")
            .ok_or("No hay una copia local de recuperación.")?;
        let identity = local_identity(conn)?.ok_or("Sesión local no disponible.")?;
        let doctor = match identity.get("role").and_then(Value::as_str) {
            Some("doctor") => identity.pointer("/doctor/id").and_then(Value::as_str),
            Some("nursing") => None,
            _ => return Err("No tienes permiso para crear borradores.".to_owned()),
        };
        let text = |field: &str| {
            source
                .get(field)
                .and_then(Value::as_str)
                .unwrap_or_default()
        };
        let created = create_local_prescription_inner(
            conn,
            text("patientId"),
            text("templateVersionId"),
            text("clinicId"),
            doctor,
            Some(text("diagnosis")),
            text("validity"),
            text("instructions"),
            actor,
            text("recetarioType"),
            source
                .get("validityDays")
                .and_then(Value::as_i64)
                .and_then(|days| i32::try_from(days).ok()),
            text("warningSigns"),
            false,
        )?;
        for item in source
            .get("items")
            .and_then(Value::as_array)
            .ok_or("Medicamentos inválidos.")?
        {
            let text = |field: &str| item.get(field).and_then(Value::as_str).unwrap_or_default();
            upsert_local_prescription_item_inner(
                conn,
                &created.id,
                None,
                text("medName"),
                text("dose"),
                text("route"),
                text("frequency"),
                text("duration"),
                text("quantity"),
                item.get("quantityNumber")
                    .and_then(Value::as_i64)
                    .and_then(|quantity| i32::try_from(quantity).ok()),
                text("notes"),
                actor,
            )?;
        }
        Ok(created)
    })
}

#[cfg(test)]
mod draft_conflict_tests {
    use super::*;

    fn fixture() -> (PathBuf, SqliteConnection, Value) {
        let path = std::env::temp_dir().join(format!("draft-conflict-{}.sqlite", Uuid::now_v7()));
        let mut conn = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
        initialize_test_db(&mut conn);
        issued_snapshot_tests::seed_render_inputs(&mut conn, "actor", "doctor");
        let current = json!({
            "id":"draft","patientId":"patient","doctorId":"doctor","clinicId":"clinic","templateVersionId":"template",
            "status":"draft","revision":0,"rxNumber":null,"diagnosis":"Base","validity":null,
            "recetarioType":"ambulatorio","validityDays":3,"warningSigns":null,"instructions":null,
            "signedAt":null,"issuedSnapshot":null,"verification":null,"clientId":"draft",
            "createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z","createdBy":"actor",
            "items":[
                {"id":"one","prescriptionId":"draft","position":1,"medName":"First","dose":null,"route":null,
                 "frequency":null,"duration":null,"quantity":null,"quantityNumber":1,"notes":null},
                {"id":"two","prescriptionId":"draft","position":2,"medName":"Second","dose":null,"route":null,
                 "frequency":null,"duration":null,"quantity":null,"quantityNumber":2,"notes":null}
            ]
        });
        observe_server_draft(&mut conn, &current).unwrap();
        (path, conn, current)
    }

    fn edit(conn: &mut SqliteConnection, id: &str, diagnosis: &str) {
        update_local_prescription(
            conn,
            id,
            diagnosis,
            "",
            "ambulatorio",
            Some(3),
            "",
            "",
            "actor",
        )
        .unwrap();
    }

    fn remove(path: PathBuf, conn: SqliteConnection) {
        drop(conn);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn offline_patient_creation_refuses_a_cached_duplicate_cedula() {
        let (path, mut conn, _) = fixture();
        let first = json!({"clinicId": "clinic", "fullName": "Synthetic A", "nationalId": "0100001001"});
        create_local_patient(&mut conn, &first, "actor").unwrap();
        let second = json!({"clinicId": "clinic", "fullName": "Synthetic B", "nationalId": " 0100001001 "});
        assert!(create_local_patient(&mut conn, &second, "actor").unwrap_err().contains("Ya existe un paciente"));
        assert!(list_patients(&mut conn).unwrap().iter().all(|patient| patient["fullName"] != "Synthetic B"));
        remove(path, conn);
    }

    #[test]
    fn standard_prescription_is_available_only_for_the_active_clinic() {
        let (path, mut conn, _) = fixture();
        let standard = crate::forms::standard_prescription_version_id("clinic");
        let foreign = crate::forms::standard_prescription_version_id("other-clinic");
        let create = |conn: &mut SqliteConnection, version| {
            create_local_prescription(
                conn, "patient", version, "clinic", Some("doctor"), "", "", "", "actor",
            )
        };
        assert!(create(&mut conn, &foreign).is_err());
        assert!(get_prescription_template_version(&mut conn, &foreign)
            .unwrap()
            .is_none());

        let created = create(&mut conn, &standard).unwrap();
        let draft = get_prescription(&mut conn, &created.id).unwrap().unwrap();
        assert_eq!(draft["templateVersionId"], standard);
        assert!(draft["diagnosis"].is_null());
        assert_eq!(draft["items"], json!([]));
        let version = get_prescription_template_version(&mut conn, &standard)
            .unwrap()
            .unwrap();
        assert_eq!(
            version["docJson"],
            serde_json::to_string(&crate::forms::standard_prescription_document()).unwrap()
        );
        remove(path, conn);
    }

    #[test]
    fn full_offline_prescription_save_commits_header_items_and_outbox_together() {
        let (path, mut conn, _) = fixture();
        let original = get_prescription(&mut conn, "draft").unwrap().unwrap();
        let draft = json!({
            "diagnosis": " Offline diagnosis ", "validityDays": 1,
            "warningSigns": "Warning", "instructions": "Instructions",
            "items": [
                {"id":"new", "position":2, "medName":"New", "dose":"Dose", "quantityNumber":3},
                {"id":"two", "position":1, "medName":" Renamed ", "notes":"Notes"}
            ]
        });

        exec(&mut conn, "CREATE TRIGGER reject_save BEFORE INSERT ON outbox BEGIN SELECT RAISE(ABORT, 'outbox unavailable'); END").unwrap();
        assert!(save_local_prescription_draft(&mut conn, "draft", &draft, "actor")
            .unwrap_err()
            .contains("outbox unavailable"));
        assert_eq!(get_prescription(&mut conn, "draft").unwrap().unwrap(), original);
        assert!(outbox_rows(&mut conn).unwrap().is_empty());
        exec(&mut conn, "DROP TRIGGER reject_save").unwrap();

        let saved = save_local_prescription_draft(&mut conn, "draft", &draft, "actor").unwrap();
        assert_eq!(saved["diagnosis"], "Offline diagnosis");
        assert_eq!(saved["validityDays"], 1);
        assert_eq!(saved["items"][0]["id"], "two");
        assert_eq!(saved["items"][0]["medName"], "Renamed");
        assert_eq!(saved["items"][0]["notes"], "Notes");
        assert_eq!(saved["items"][1]["id"], "new");
        assert_eq!(saved["items"][1]["quantityNumber"], 3);
        assert_eq!(saved["revision"], 0);
        assert_eq!(saved["status"], "draft");
        assert!(saved["rxNumber"].is_null());
        let outbox = outbox_rows(&mut conn).unwrap();
        assert_eq!(outbox.len(), 1);
        assert_eq!(outbox[0]["operation"], "update_prescription");
        let payload: Value = serde_json::from_str(outbox[0]["payloadJson"].as_str().unwrap()).unwrap();
        assert_eq!(payload["prescriptionId"], "draft");
        assert_eq!(payload["expectedRevision"], 0);
        assert_eq!(payload["operationId"], outbox[0]["id"]);
        assert_eq!(payload["draft"]["items"][0]["id"], "two");
        assert_eq!(payload["draft"]["items"][1]["dose"], "Dose");
        assert_eq!(payload["draft"]["warningSigns"], "Warning");
        remove(path, conn);
    }

    #[test]
    fn offline_pdf_actions_unacknowledged_aged_drafts_remain_renderable_and_unissued() {
        for status in ["pending", "failed"] {
            let (path, mut conn, _) = fixture();
            edit(&mut conn, "draft", "Offline diagnosis");
            if status == "failed" {
                let row = outbox_rows(&mut conn).unwrap().remove(0);
                mark_outbox_failed(&mut conn, row["id"].as_str().unwrap(), "Offline failure")
                    .unwrap();
            }
            exec(
                &mut conn,
                "UPDATE prescriptions SET created_at = '2000-01-01T00:00:00Z', synced_at = '2000-01-01T00:00:00Z' WHERE id = 'draft'",
            )
            .unwrap();
            let outbox = outbox_rows(&mut conn).unwrap();
            assert_eq!(outbox[0]["status"], status);
            assert!(has_unacknowledged_draft_changes(&mut conn, "draft").unwrap());
            assert_eq!(evict_expired(&mut conn).unwrap(), 0);
            drop(conn);
            let mut conn = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
            assert_eq!(evict_expired(&mut conn).unwrap(), 0);
            let draft = get_prescription(&mut conn, "draft").unwrap().unwrap();
            assert_eq!(draft["status"], "draft");
            assert_eq!(draft["diagnosis"], "Offline diagnosis");
            assert!(draft["rxNumber"].is_null());
            assert!(draft["signedAt"].is_null());
            assert!(draft["issuedSnapshot"].is_null());
            assert!(draft["verification"].is_null());
            assert!(offline_pdf_action_input(&mut conn, "draft").is_err());
            let profile = crate::api::Me {
                practices: Vec::new(),
                profile: crate::api::ProfileSummary {
                    id: "actor".into(),
                    display_name: "Fixture Doctor".into(),
                    status: "active".into(),
                },
                clinic: None,
                role: Some("doctor".into()),
                doctor: None,
                account_kind: None,
                solo_owner: false,
            };
            let preview = crate::build_local_preview(&mut conn, "draft", &profile)
                .unwrap()
                .unwrap();
            assert_eq!(preview.status, "draft");
            assert!(preview.rx_number.is_none());
            assert!(preview.verification_code.is_none());
            assert!(preview.issued_at.is_empty());
            assert!(preview.qr_data_url.is_none());
            assert!(preview
                .variables
                .iter()
                .any(|variable| variable.value == "Offline diagnosis"));
            assert_eq!(preview.medications[0].name, "First");
            let input = crate::pdf::PdfInput {
                doc_json: preview.doc_json,
                values: preview
                    .variables
                    .into_iter()
                    .map(|variable| (variable.key, variable.value))
                    .collect(),
                medications: preview.medications,
                assets: Vec::new(),
                margin_mm: preview.margin_mm,
                rx_number: None,
                issued_at: None,
                mode: crate::pdf::RenderMode::Draft,
                title: "Borrador-receta".to_owned(),
            };
            assert!(crate::pdf::render(&input).unwrap().starts_with(b"%PDF-"));
            assert_eq!(outbox_rows(&mut conn).unwrap(), outbox);
            let after = get_prescription(&mut conn, "draft").unwrap().unwrap();
            assert_eq!(after["status"], "draft");
            assert!(after["rxNumber"].is_null());
            assert!(after["signedAt"].is_null());
            assert!(after["issuedSnapshot"].is_null());
            assert!(after["verification"].is_null());
            remove(path, conn);
        }
    }

    #[test]
    fn online_first_prescriptions_conflict_restart_preserves_both_versions_and_operations() {
        let (path, mut conn, mut server) = fixture();
        edit(&mut conn, "draft", "Offline");
        delete_local_prescription_item(&mut conn, "draft", "one", "actor").unwrap();
        let before = outbox_rows(&mut conn).unwrap();
        server["revision"] = json!(1);
        server["diagnosis"] = json!("Online");
        let local = observe_server_draft(&mut conn, &server).unwrap();
        assert_eq!(local["diagnosis"], "Offline");
        assert_eq!(local["items"].as_array().unwrap().len(), 1);
        assert_eq!(local["items"][0]["id"], "two");
        assert_eq!(outbox_rows(&mut conn).unwrap(), before);
        let state = draft_conflict_state(&mut conn, "draft").unwrap().unwrap();
        assert!(has_unacknowledged_draft_changes(&mut conn, "draft").unwrap());
        assert_eq!(state["base"]["diagnosis"], "Base");
        assert_eq!(state["current"]["diagnosis"], "Online");
        cancel_draft_resolution(&mut conn, "draft").unwrap();
        assert_eq!(
            draft_conflict_state(&mut conn, "draft").unwrap().unwrap(),
            state
        );
        assert!(!evict_local_cache_row(&mut conn, "prescriptions", "draft").unwrap());
        assert!(clear_prescription_items(&mut conn, "draft").is_err());
        assert!(cache_prescription_item(
            &mut conn,
            &json!({"id":"injected","prescription_id":"draft"})
        )
        .is_err());
        drop(conn);
        let mut conn = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
        migrate_draft_conflicts(&mut conn).unwrap();
        assert_eq!(
            draft_conflict_state(&mut conn, "draft").unwrap().unwrap(),
            state
        );
        assert_eq!(outbox_rows(&mut conn).unwrap(), before);
        remove(path, conn);
    }

    #[test]
    fn online_first_prescriptions_ordered_replay_advances_base_without_replacing_later_work() {
        let (path, mut conn, mut server) = fixture();
        edit(&mut conn, "draft", "First queued");
        reorder_local_prescription_items(
            &mut conn,
            "draft",
            &["two".to_owned(), "one".to_owned()],
            "actor",
        )
        .unwrap();
        edit(&mut conn, "draft", "Last queued");
        let rows = pending_outbox_rows(&mut conn).unwrap();
        let prepared = prepare_draft_replay(&mut conn, &rows[0], &server)
            .unwrap()
            .unwrap();
        let payload: Value =
            serde_json::from_str(prepared["payloadJson"].as_str().unwrap()).unwrap();
        assert_eq!(payload["expectedRevision"], 0);
        assert_eq!(payload["operationId"], rows[0]["id"]);
        server["revision"] = json!(1);
        server["diagnosis"] = json!("First queued");
        acknowledge_draft_replay(&mut conn, &prepared, &server).unwrap();
        assert_eq!(
            get_prescription(&mut conn, "draft").unwrap().unwrap()["diagnosis"],
            "Last queued"
        );
        let next = prepare_draft_replay(&mut conn, &rows[1], &server)
            .unwrap()
            .unwrap();
        let payload: Value = serde_json::from_str(next["payloadJson"].as_str().unwrap()).unwrap();
        assert_eq!(payload["expectedRevision"], 1);
        server["revision"] = json!(2);
        server["items"].as_array_mut().unwrap().reverse();
        server["items"][0]["position"] = json!(1);
        server["items"][1]["position"] = json!(2);
        acknowledge_draft_replay(&mut conn, &next, &server).unwrap();
        let last = prepare_draft_replay(&mut conn, &rows[2], &server)
            .unwrap()
            .unwrap();
        server["revision"] = json!(3);
        server["diagnosis"] = json!("Last queued");
        acknowledge_draft_replay(&mut conn, &last, &server).unwrap();
        acknowledge_draft_replay(&mut conn, &last, &server).unwrap();
        assert!(!has_unacknowledged_draft_changes(&mut conn, "draft").unwrap());
        let draft = get_prescription(&mut conn, "draft").unwrap().unwrap();
        assert_eq!(draft["status"], "draft");
        assert!(draft["rxNumber"].is_null() && draft["verification"].is_null());
        assert_eq!(
            get_prescription(&mut conn, "draft").unwrap().unwrap()["items"],
            server["items"]
        );
        assert!(draft_conflict_state(&mut conn, "draft").unwrap().is_none());
        assert!(pending_outbox_rows(&mut conn).unwrap().is_empty());
        remove(path, conn);
    }

    #[test]
    fn draft_conflict_stops_only_dependent_prescription_and_retains_lost_ack_identity() {
        let (path, mut conn, mut server) = fixture();
        edit(&mut conn, "draft", "Offline");
        let row = pending_outbox_rows(&mut conn).unwrap().remove(0);
        let prepared = prepare_draft_replay(&mut conn, &row, &server)
            .unwrap()
            .unwrap();
        server["revision"] = json!(2);
        server["diagnosis"] = json!("Later server");
        observe_server_draft(&mut conn, &server).unwrap();
        drop(conn);
        let mut conn = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
        assert_eq!(
            prepare_draft_replay(&mut conn, &row, &server)
                .unwrap()
                .unwrap(),
            prepared
        );
        let mut acknowledged = server.clone();
        acknowledged["revision"] = json!(1);
        acknowledged["diagnosis"] = json!("Offline");
        acknowledge_draft_replay(&mut conn, &prepared, &acknowledged).unwrap();
        observe_server_draft(&mut conn, &server).unwrap();
        assert_eq!(
            get_prescription(&mut conn, "draft").unwrap().unwrap()["diagnosis"],
            "Later server"
        );
        acknowledge_draft_replay(&mut conn, &prepared, &acknowledged).unwrap();
        assert_eq!(
            get_prescription(&mut conn, "draft").unwrap().unwrap()["revision"],
            2
        );
        edit(&mut conn, "draft", "Again offline");
        let mut other = server.clone();
        other["id"] = json!("independent");
        other["clientId"] = json!("independent");
        other["items"] = json!([]);
        observe_server_draft(&mut conn, &other).unwrap();
        edit(&mut conn, "independent", "Independent edit");
        server["revision"] = json!(3);
        for row in pending_outbox_rows(&mut conn).unwrap() {
            if row["entityId"] == "draft" {
                assert!(prepare_draft_replay(&mut conn, &row, &server)
                    .unwrap()
                    .is_none());
            } else {
                assert!(prepare_draft_replay(&mut conn, &row, &other)
                    .unwrap()
                    .is_some());
            }
        }
        assert!(outbox_rows(&mut conn)
            .unwrap()
            .iter()
            .filter(|row| row["status"] != "synced")
            .all(|row| row["status"] == "pending"));
        remove(path, conn);
    }

    #[test]
    fn draft_conflict_local_resolution_journal_survives_restart_and_commits_complete_choice() {
        let (path, mut conn, mut server) = fixture();
        edit(&mut conn, "draft", "Selected local");
        delete_local_prescription_item(&mut conn, "draft", "one", "actor").unwrap();
        server["revision"] = json!(1);
        server["diagnosis"] = json!("Server alternative");
        observe_server_draft(&mut conn, &server).unwrap();
        let choice = begin_draft_resolution(&mut conn, "draft", "local").unwrap();
        assert_eq!(choice["draft"]["items"][0]["id"], "two");
        assert_eq!(choice["draft"]["items"][0]["position"], 1);
        let before = outbox_rows(&mut conn).unwrap();
        let mut later = server.clone();
        later["revision"] = json!(3);
        observe_server_draft(&mut conn, &later).unwrap();
        cancel_draft_resolution(&mut conn, "draft").unwrap();
        drop(conn);
        let mut conn = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
        assert_eq!(
            begin_draft_resolution(&mut conn, "draft", "local").unwrap(),
            choice
        );
        assert_eq!(outbox_rows(&mut conn).unwrap(), before);
        let mut response = server.clone();
        for (key, value) in choice["draft"].as_object().unwrap() {
            response[key] = value.clone();
        }
        response["items"][0]["prescriptionId"] = json!("draft");
        response["revision"] = json!(2);
        let mut invalid = response.clone();
        invalid["diagnosis"] = json!("Unexpected response");
        assert!(commit_draft_resolution(&mut conn, "draft", &invalid).is_err());
        assert_eq!(outbox_rows(&mut conn).unwrap(), before);
        commit_draft_resolution(&mut conn, "draft", &response).unwrap();
        assert_eq!(
            get_prescription(&mut conn, "draft").unwrap().unwrap()["diagnosis"],
            "Selected local"
        );
        assert!(pending_outbox_rows(&mut conn).unwrap().is_empty());
        observe_server_draft(&mut conn, &later).unwrap();
        commit_draft_resolution(&mut conn, "draft", &response).unwrap();
        assert_eq!(
            get_prescription(&mut conn, "draft").unwrap().unwrap()["revision"],
            3
        );
        remove(path, conn);
    }

    #[test]
    fn draft_conflict_server_choice_is_explicit_and_second_change_requires_fresh_choice() {
        let (path, mut conn, mut server) = fixture();
        edit(&mut conn, "draft", "Offline");
        server["revision"] = json!(1);
        server["diagnosis"] = json!("Server");
        observe_server_draft(&mut conn, &server).unwrap();
        let first = begin_draft_resolution(&mut conn, "draft", "local").unwrap();
        server["revision"] = json!(2);
        record_draft_conflict(&mut conn, "draft", &server).unwrap();
        let second = begin_draft_resolution(&mut conn, "draft", "local").unwrap();
        assert_ne!(first["operationId"], second["operationId"]);
        assert_eq!(second["expectedRevision"], 2);
        record_draft_conflict(&mut conn, "draft", &server).unwrap();
        resolve_draft_use_server(&mut conn, "draft", &server).unwrap();
        assert_eq!(
            get_prescription(&mut conn, "draft").unwrap().unwrap()["diagnosis"],
            "Server"
        );
        assert!(pending_outbox_rows(&mut conn).unwrap().is_empty());
        assert_eq!(
            draft_conflict_state(&mut conn, "draft").unwrap().unwrap()["recovery"]["local"]
                ["diagnosis"],
            "Offline"
        );
        assert!(!has_unacknowledged_draft_changes(&mut conn, "draft").unwrap());
        assert!(!evict_local_cache_row(&mut conn, "prescriptions", "draft").unwrap());
        remove(path, conn);
    }

    #[test]
    fn draft_conflict_legacy_migration_requires_review_and_preserves_outbox() {
        let (path, mut conn, server) = fixture();
        delete_meta(&mut conn, "draft_sync:draft").unwrap();
        exec(&mut conn, "ALTER TABLE prescriptions DROP COLUMN revision").unwrap();
        exec(&mut conn,"INSERT INTO outbox (id,clinic_id,actor_id,operation,entity_type,entity_id,payload_json,status,created_at,updated_at) VALUES ('legacy','clinic','actor','update_prescription','prescription','draft','{\"prescriptionId\":\"draft\",\"diagnosis\":\"Legacy\"}','pending','2026-01-01','2026-01-01')").unwrap();
        let before = outbox_rows(&mut conn).unwrap();
        migrate_draft_conflicts(&mut conn).unwrap();
        migrate_draft_conflicts(&mut conn).unwrap();
        assert!(prepare_draft_replay(&mut conn, &before[0], &server)
            .unwrap()
            .is_none());
        assert_eq!(outbox_rows(&mut conn).unwrap(), before);
        assert_eq!(
            draft_conflict_state(&mut conn, "draft").unwrap().unwrap()["state"],
            "legacy_review"
        );
        assert!(begin_draft_resolution(&mut conn, "draft", "local").is_ok());
        remove(path, conn);
    }

    #[test]
    fn online_first_prescriptions_local_creation_and_medications_survive_restart_and_replay() {
        let (path, mut conn, _) = fixture();
        let created = create_local_prescription(
            &mut conn,
            "patient",
            "template",
            "clinic",
            Some("doctor"),
            "Created",
            "",
            "",
            "actor",
        )
        .unwrap();
        let item = upsert_local_prescription_item(
            &mut conn,
            &created.id,
            None,
            "Added",
            "",
            "",
            "",
            "",
            "",
            Some(1),
            "",
            "actor",
        )
        .unwrap();
        edit(&mut conn, &created.id, "Changed offline");
        let expected = get_prescription(&mut conn, &created.id).unwrap().unwrap();
        drop(conn);
        let mut conn = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
        assert_eq!(
            get_prescription(&mut conn, &created.id).unwrap().unwrap(),
            expected
        );
        assert!(!evict_local_cache_row(&mut conn, "prescriptions", &created.id).unwrap());
        assert!(has_unacknowledged_draft_changes(&mut conn, &created.id).unwrap());
        let rows = pending_outbox_rows(&mut conn).unwrap();
        let queued: Value = serde_json::from_str(rows[0]["payloadJson"].as_str().unwrap()).unwrap();
        assert_eq!(queued["prescriptionId"], created.id);
        assert_eq!(queued["clientId"], created.id);
        assert!(rows.iter().all(|row| row
            .get("operation")
            .and_then(Value::as_str)
            .is_some_and(is_draft_operation)));
        let prepared = prepare_draft_replay(&mut conn, &rows[0], &Value::Null)
            .unwrap()
            .unwrap();
        let request: Value =
            serde_json::from_str(prepared["payloadJson"].as_str().unwrap()).unwrap();
        assert_eq!(request["prescriptionId"], created.id);
        assert_eq!(request["clientId"], created.id);
        let mut response = get_prescription(&mut conn, &created.id).unwrap().unwrap();
        assert_eq!(response["id"], request["prescriptionId"]);
        response["revision"] = json!(0);
        response["diagnosis"] = json!("Created");
        response["items"] = json!([]);
        assert_eq!(
            prepare_draft_replay(&mut conn, &rows[0], &response)
                .unwrap()
                .unwrap(),
            prepared
        );
        acknowledge_draft_replay(&mut conn, &prepared, &response).unwrap();
        assert_eq!(
            get_prescription(&mut conn, &created.id).unwrap().unwrap()["items"][0]["id"],
            item
        );
        let next = prepare_draft_replay(&mut conn, &rows[1], &response)
            .unwrap()
            .unwrap();
        let payload: Value = serde_json::from_str(next["payloadJson"].as_str().unwrap()).unwrap();
        assert_eq!(payload["expectedRevision"], 0);
        assert_eq!(payload["itemId"], item);
        response["revision"] = json!(1);
        response["items"] = expected["items"].clone();
        acknowledge_draft_replay(&mut conn, &next, &response).unwrap();
        let edit = prepare_draft_replay(&mut conn, &rows[2], &response)
            .unwrap()
            .unwrap();
        response["revision"] = json!(2);
        response["diagnosis"] = json!("Changed offline");
        acknowledge_draft_replay(&mut conn, &edit, &response).unwrap();
        acknowledge_draft_replay(&mut conn, &edit, &response).unwrap();
        assert!(!has_unacknowledged_draft_changes(&mut conn, &created.id).unwrap());
        assert!(pending_outbox_rows(&mut conn).unwrap().is_empty());
        let draft = get_prescription(&mut conn, &created.id).unwrap().unwrap();
        assert_eq!(draft["diagnosis"], "Changed offline");
        assert_eq!(draft["status"], "draft");
        assert!(
            draft["rxNumber"].is_null()
                && draft["signedAt"].is_null()
                && draft["verification"].is_null()
        );
        remove(path, conn);
    }

    #[test]
    fn online_first_prescriptions_server_issue_preserves_offline_draft_recovery() {
        let (path, mut conn, _) = fixture();
        edit(&mut conn, "draft", "Unsent local");
        let local = get_prescription(&mut conn, "draft").unwrap().unwrap();
        let mut server = issued_snapshot_tests::server_issued("draft", "doctor", "signed");
        server["diagnosis"] = json!("Authoritative");
        let pending = outbox_rows(&mut conn).unwrap();
        let authoritative = observe_server_draft(&mut conn, &server).unwrap();
        assert_eq!(authoritative["rxNumber"], 100);
        assert_eq!(authoritative["diagnosis"], "Authoritative");
        assert_eq!(authoritative["verification"]["code"], "AAAA-BBBB-CCCC-DDDD");
        assert_eq!(outbox_rows(&mut conn).unwrap(), pending);
        assert!(begin_draft_resolution(&mut conn, "draft", "local").is_err());
        let state = draft_conflict_state(&mut conn, "draft").unwrap().unwrap();
        assert_eq!(state["recovery"]["local"], local);
        assert_eq!(state["recovery"]["issued"], false);
        drop(conn);
        let mut conn = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
        exec(
            &mut conn,
            "UPDATE prescriptions SET created_at = '2000-01-01T00:00:00Z' WHERE id = 'draft'",
        )
        .unwrap();
        assert_eq!(evict_expired(&mut conn).unwrap(), 0);
        assert!(!evict_local_cache_row(&mut conn, "prescriptions", "draft").unwrap());
        for row in &pending {
            assert!(prepare_draft_replay(&mut conn, row, &server)
                .unwrap()
                .is_none());
        }
        let copied = copy_draft_recovery(&mut conn, "draft", "actor").unwrap();
        let copy = get_prescription(&mut conn, &copied.id).unwrap().unwrap();
        assert_ne!(copy["id"], server["id"]);
        assert_eq!(copy["status"], "draft");
        assert!(copy["rxNumber"].is_null());
        assert!(copy["issuedSnapshot"].is_null());
        assert!(copy["verification"].is_null());
        assert_eq!(copy["diagnosis"], "Unsent local");
        assert_ne!(copy["items"][0]["id"], local["items"][0]["id"]);
        assert!(related_outbox(&mut conn, &copied.id)
            .unwrap()
            .iter()
            .all(|row| row
                .get("operation")
                .and_then(Value::as_str)
                .is_some_and(is_draft_operation)));
        remove(path, conn);
    }
}

#[cfg(test)]
mod draft_conflict_signed_choice_tests {
    use super::*;

    #[test]
    fn online_first_prescriptions_issue_racing_resolution_preserves_pending_choice_and_local_edits()
    {
        let mut conn = SqliteConnection::establish(":memory:").unwrap();
        initialize_test_db(&mut conn);
        issued_snapshot_tests::seed_render_inputs(&mut conn, "actor", "doctor");
        let mut server = json!({
            "id":"race","patientId":"patient","doctorId":"doctor","clinicId":"clinic","templateVersionId":"template",
            "status":"draft","revision":0,"recetarioType":"ambulatorio","diagnosis":"Base","items":[],
            "clientId":"race","createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z","createdBy":"actor"
        });
        observe_server_draft(&mut conn, &server).unwrap();
        update_local_prescription(
            &mut conn,
            "race",
            "Local",
            "",
            "ambulatorio",
            None,
            "",
            "",
            "actor",
        )
        .unwrap();
        server["revision"] = json!(1);
        observe_server_draft(&mut conn, &server).unwrap();
        begin_draft_resolution(&mut conn, "race", "local").unwrap();
        let pending = outbox_rows(&mut conn).unwrap();
        let server = issued_snapshot_tests::server_issued("race", "doctor", "signed");
        commit_draft_resolution(&mut conn, "race", &server).unwrap();
        let state = draft_conflict_state(&mut conn, "race").unwrap().unwrap();
        assert_eq!(state["state"], "recovery");
        assert_eq!(state["recovery"]["local"]["diagnosis"], "Local");
        assert_eq!(
            get_prescription(&mut conn, "race").unwrap().unwrap()["verification"]["code"],
            "AAAA-BBBB-CCCC-DDDD"
        );
        assert_eq!(outbox_rows(&mut conn).unwrap(), pending);
        assert!(begin_draft_resolution(&mut conn, "race", "local").is_err());
    }

    #[test]
    fn draft_conflict_legacy_create_identity_mismatch_preserves_review_and_fresh_copy_after_restart(
    ) {
        let path = std::env::temp_dir().join(format!("legacy-identity-{}.sqlite", Uuid::now_v7()));
        let mut conn = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
        initialize_test_db(&mut conn);
        issued_snapshot_tests::seed_render_inputs(&mut conn, "actor", "doctor");
        for status in ["draft", "signed"] {
            let created = create_local_prescription(
                &mut conn,
                "patient",
                "template",
                "clinic",
                Some("doctor"),
                "Legacy local",
                "",
                "",
                "actor",
            )
            .unwrap();
            upsert_local_prescription_item(
                &mut conn,
                &created.id,
                None,
                "Legacy medicine",
                "",
                "",
                "",
                "",
                "",
                Some(1),
                "",
                "actor",
            )
            .unwrap();
            let local = get_prescription(&mut conn, &created.id).unwrap().unwrap();
            let mut current = local.clone();
            let server_id = Uuid::now_v7().to_string();
            current["id"] = json!(server_id);
            current["revision"] = json!(0);
            current["status"] = json!(status);
            current["diagnosis"] = json!("Server legacy creation");
            current["items"][0]["prescriptionId"] = json!(server_id);
            let pending = outbox_rows(&mut conn).unwrap();
            record_draft_conflict(&mut conn, &created.id, &current).unwrap();
            let state = draft_conflict_state(&mut conn, &created.id)
                .unwrap()
                .unwrap();
            assert_eq!(state["state"], "legacy_review");
            assert_eq!(state["identityMismatch"], true);
            assert_eq!(state["current"]["id"], server_id);
            assert_eq!(state["recovery"]["local"], local);
            assert_eq!(
                get_prescription(&mut conn, &created.id).unwrap().unwrap(),
                local
            );
            assert!(get_prescription(&mut conn, &server_id).unwrap().is_none());
            assert_eq!(outbox_rows(&mut conn).unwrap(), pending);
            assert!(begin_draft_resolution(&mut conn, &created.id, "local").is_err());
            assert!(resolve_draft_use_server(&mut conn, &created.id, &current).is_err());
            assert!(!evict_local_cache_row(&mut conn, "prescriptions", &created.id).unwrap());
            drop(conn);
            conn = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
            assert_eq!(
                draft_conflict_state(&mut conn, &created.id)
                    .unwrap()
                    .unwrap(),
                state
            );
            let copy = copy_draft_recovery(&mut conn, &created.id, "actor").unwrap();
            let copied = get_prescription(&mut conn, &copy.id).unwrap().unwrap();
            assert_ne!(copied["id"], local["id"]);
            assert_ne!(copied["id"], current["id"]);
            assert_eq!(copied["status"], "draft");
            assert_eq!(copied["diagnosis"], "Legacy local");
            assert_eq!(copied["items"][0]["medName"], "Legacy medicine");
            assert!(copied["issuedSnapshot"].is_null());
            assert!(related_outbox(&mut conn, &copy.id)
                .unwrap()
                .iter()
                .all(|row| row
                    .get("operation")
                    .and_then(Value::as_str)
                    .is_some_and(is_draft_operation)));
        }
        drop(conn);
        std::fs::remove_file(path).unwrap();
    }
}
