use std::env;
use std::path::Path;
use std::thread;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, CustomizeConnection, Pool};
use diesel::sql_types::{BigInt, Nullable, Text};
use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};

use crate::schema::{
    assets, audit_log, clinic_members, clinics, devices, doctors, mfa_recovery_codes, mfa_tickets,
    patients, prescription_draft_operations, prescription_items, prescriptions, profiles,
    rx_counters, sessions, template_version_assets, template_versions, templates, user_mfa, users,
    verification_codes,
};

pub const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");

pub type DbPool = Pool<ConnectionManager<SqliteConnection>>;

const PRAGMAS: &str = "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000; PRAGMA synchronous = NORMAL;";
#[allow(dead_code)]
const LOCK_ATTEMPTS: u32 = 6;
#[allow(dead_code)]
const LOCK_RETRY_DELAY: Duration = Duration::from_millis(25);

#[derive(Debug)]
pub(crate) struct ConnectionPragmas;

impl CustomizeConnection<SqliteConnection, diesel::r2d2::Error> for ConnectionPragmas {
    fn on_acquire(
        &self,
        conn: &mut SqliteConnection,
    ) -> std::result::Result<(), diesel::r2d2::Error> {
        conn.batch_execute(PRAGMAS)
            .map_err(diesel::r2d2::Error::QueryError)
    }
}

#[allow(dead_code)]
fn is_locked(error: &diesel::result::Error) -> bool {
    match error {
        diesel::result::Error::DatabaseError(_, info) => {
            let message = info.message().to_lowercase();
            message.contains("database is locked") || message.contains("database table is locked")
        }
        _ => false,
    }
}

#[allow(dead_code)]
fn backoff(attempt: u32) {
    thread::sleep(LOCK_RETRY_DELAY * attempt);
}

#[allow(dead_code)]
pub fn write_transaction<T, F>(
    connection: &mut SqliteConnection,
    mut operation: F,
) -> QueryResult<T>
where
    F: FnMut(&mut SqliteConnection) -> QueryResult<T>,
{
    let mut attempt = 0;
    loop {
        let result = connection
            .transaction::<T, diesel::result::Error, _>(|connection| operation(connection));
        match result {
            Ok(value) => return Ok(value),
            Err(error) if is_locked(&error) && attempt < LOCK_ATTEMPTS => {
                attempt += 1;
                backoff(attempt);
            }
            Err(error) => return Err(error),
        }
    }
}

pub fn immediate_transaction<T, E, F>(
    connection: &mut SqliteConnection,
    mut operation: F,
) -> Result<T, E>
where
    E: From<diesel::result::Error>,
    F: FnMut(&mut SqliteConnection) -> Result<T, E>,
{
    let mut attempt = 0;
    loop {
        if let Err(error) = connection.batch_execute("BEGIN IMMEDIATE") {
            if is_locked(&error) && attempt < LOCK_ATTEMPTS {
                attempt += 1;
                backoff(attempt);
                continue;
            }
            return Err(E::from(error));
        }
        match operation(connection) {
            Ok(value) => match connection.batch_execute("COMMIT") {
                Ok(()) => return Ok(value),
                Err(error) => {
                    let _ = connection.batch_execute("ROLLBACK");
                    if is_locked(&error) && attempt < LOCK_ATTEMPTS {
                        attempt += 1;
                        backoff(attempt);
                        continue;
                    }
                    return Err(E::from(error));
                }
            },
            Err(error) => {
                let _ = connection.batch_execute("ROLLBACK");
                return Err(error);
            }
        }
    }
}

#[derive(Debug, Queryable, Selectable)]
#[diesel(table_name = users)]
pub struct User {
    pub id: String,
    pub email: String,
    pub password_hash: String,
    pub display_name: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = users)]
pub struct NewUser<'a> {
    pub id: &'a str,
    pub email: &'a str,
    pub password_hash: &'a str,
    pub display_name: &'a str,
    pub created_at: &'a str,
    pub updated_at: &'a str,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = sessions)]
pub struct NewSession<'a> {
    pub id: &'a str,
    pub token_hash: &'a str,
    pub user_id: &'a str,
    pub expires_at: &'a str,
    pub created_at: &'a str,
    pub device_id: Option<&'a str>,
    pub mfa_pending: i32,
    pub mfa_verified: i32,
}

#[derive(Debug, Queryable, Selectable)]
#[diesel(table_name = sessions)]
pub struct SessionRow {
    pub id: String,
    pub user_id: String,
    pub expires_at: String,
    pub device_id: Option<String>,
    pub mfa_pending: i32,
    pub mfa_verified: i32,
    pub active_clinic_id: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = devices)]
pub struct Device {
    pub id: String,
    pub profile_id: String,
    pub name: Option<String>,
    pub platform: String,
    pub app_version: Option<String>,
    pub last_seen_at: Option<String>,
    pub revoked_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = devices)]
pub struct NewDevice<'a> {
    pub id: &'a str,
    pub profile_id: &'a str,
    pub name: Option<&'a str>,
    pub platform: &'a str,
    pub app_version: Option<&'a str>,
    pub last_seen_at: Option<&'a str>,
    pub revoked_at: Option<&'a str>,
    pub created_at: &'a str,
    pub updated_at: &'a str,
    pub created_by: Option<&'a str>,
}

#[allow(dead_code)]
#[derive(Debug, Queryable, Selectable)]
#[diesel(table_name = profiles)]
pub struct Profile {
    pub id: String,
    pub auth_user_id: String,
    pub display_name: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
    pub account_kind: Option<String>,
    pub national_id: Option<String>,
    pub birth_date: Option<String>,
    pub phone: Option<String>,
    pub identity_status: Option<String>,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = profiles)]
pub struct NewProfile<'a> {
    pub id: &'a str,
    pub auth_user_id: &'a str,
    pub display_name: &'a str,
    pub status: &'a str,
    pub created_at: &'a str,
    pub updated_at: &'a str,
    pub created_by: Option<&'a str>,
}

#[allow(dead_code)]
#[derive(Debug, Queryable, Selectable)]
#[diesel(table_name = clinics)]
pub struct Clinic {
    pub id: String,
    pub name: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub logo_asset_id: Option<String>,
    pub timezone: String,
    pub llm_url_template: Option<String>,
    pub retention_days: i32,
    pub server_retention_until: String,
    pub data_grace_ends_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
    pub legal_identifier: Option<String>,
    pub identifier_status: Option<String>,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = clinics)]
pub struct NewClinic<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub address: Option<&'a str>,
    pub phone: Option<&'a str>,
    pub logo_asset_id: Option<&'a str>,
    pub timezone: &'a str,
    pub llm_url_template: Option<&'a str>,
    pub retention_days: i32,
    pub server_retention_until: &'a str,
    pub data_grace_ends_at: Option<&'a str>,
    pub created_at: &'a str,
    pub updated_at: &'a str,
    pub created_by: Option<&'a str>,
}

#[allow(dead_code)]
#[derive(Debug, Queryable, Selectable)]
#[diesel(table_name = clinic_members)]
pub struct ClinicMember {
    pub clinic_id: String,
    pub profile_id: String,
    pub role: String,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
    pub status: String,
    pub solo_owner: bool,
}

impl ClinicMember {
    pub fn can_administer(&self) -> bool {
        self.role == "administrator" || self.solo_owner
    }
}

#[derive(Debug, Insertable)]
#[diesel(table_name = clinic_members)]
pub struct NewClinicMember<'a> {
    pub clinic_id: &'a str,
    pub profile_id: &'a str,
    pub role: &'a str,
    pub created_at: &'a str,
    pub updated_at: &'a str,
    pub created_by: Option<&'a str>,
}

#[allow(dead_code)]
#[derive(Debug, Queryable, Selectable)]
#[diesel(table_name = doctors)]
pub struct Doctor {
    pub id: String,
    pub profile_id: String,
    pub specialty: Option<String>,
    pub license_no: Option<String>,
    pub national_id: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
    pub license_status: Option<String>,
    pub identity_status: Option<String>,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = doctors)]
pub struct NewDoctor<'a> {
    pub id: &'a str,
    pub profile_id: &'a str,
    pub specialty: Option<&'a str>,
    pub license_no: Option<&'a str>,
    pub national_id: Option<&'a str>,
    pub phone: Option<&'a str>,
    pub email: Option<&'a str>,
    pub created_at: &'a str,
    pub updated_at: &'a str,
    pub created_by: Option<&'a str>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = patients)]
pub struct Patient {
    pub id: String,
    pub clinic_id: String,
    pub full_name: String,
    pub national_id: Option<String>,
    pub birth_date: Option<String>,
    pub sex: Option<String>,
    pub phone: Option<String>,
    pub notes: Option<String>,
    pub medical_record_no: Option<String>,
    pub allergies: Option<String>,
    pub client_id: Option<String>,
    pub deleted_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = patients)]
pub struct NewPatient<'a> {
    pub id: &'a str,
    pub clinic_id: &'a str,
    pub full_name: &'a str,
    pub national_id: Option<&'a str>,
    pub birth_date: Option<&'a str>,
    pub sex: Option<&'a str>,
    pub phone: Option<&'a str>,
    pub notes: Option<&'a str>,
    pub medical_record_no: Option<&'a str>,
    pub allergies: Option<&'a str>,
    pub client_id: Option<&'a str>,
    pub deleted_at: Option<&'a str>,
    pub created_at: &'a str,
    pub updated_at: &'a str,
    pub created_by: Option<&'a str>,
}

pub struct PatientFields<'a> {
    pub full_name: &'a str,
    pub national_id: Option<&'a str>,
    pub birth_date: Option<&'a str>,
    pub sex: Option<&'a str>,
    pub phone: Option<&'a str>,
    pub notes: Option<&'a str>,
    pub medical_record_no: Option<&'a str>,
    pub allergies: Option<&'a str>,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = audit_log)]
pub struct NewAuditLog<'a> {
    pub id: &'a str,
    pub actor_id: Option<&'a str>,
    pub action: &'a str,
    pub entity: &'a str,
    pub entity_id: &'a str,
    pub metadata_json: Option<&'a str>,
    pub at: &'a str,
}

pub fn database_url() -> String {
    env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://app.db".to_owned())
}

pub fn database_path() -> String {
    let database_url = database_url();
    let path = database_url
        .strip_prefix("sqlite://")
        .or_else(|| database_url.strip_prefix("sqlite:"))
        .unwrap_or(&database_url);
    path.split('?').next().unwrap_or(path).to_owned()
}

pub fn connect() -> Result<DbPool> {
    let database_url = database_url();
    ensure_parent_dir(&database_path())?;
    let manager = ConnectionManager::<SqliteConnection>::new(database_url);
    let pool = Pool::builder()
        .max_size(8)
        .connection_customizer(Box::new(ConnectionPragmas))
        .build(manager)
        .context("could not open the SQLite database")?;
    run_migrations(&pool)?;
    Ok(pool)
}

pub(crate) fn open_existing() -> Result<SqliteConnection> {
    if !Path::new(&database_path()).is_file() {
        anyhow::bail!("Application database does not exist; start the service first.");
    }
    let mut connection = SqliteConnection::establish(&database_url())?;
    connection.batch_execute("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
    Ok(connection)
}

fn ensure_parent_dir(database_url: &str) -> Result<()> {
    let path = database_url
        .strip_prefix("sqlite://")
        .or_else(|| database_url.strip_prefix("sqlite:"))
        .unwrap_or(database_url);
    let path = path.split('?').next().unwrap_or(path);
    if path.is_empty() || path == ":memory:" {
        return Ok(());
    }
    if let Some(parent) = Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!(
                    "could not create the database directory {}",
                    parent.display()
                )
            })?;
        }
    }
    Ok(())
}

fn run_migrations(pool: &DbPool) -> Result<()> {
    let mut pooled = pool.get()?;
    let connection: &mut SqliteConnection = &mut pooled;
    connection
        .run_pending_migrations(MIGRATIONS)
        .map(|_| ())
        .map_err(|error| anyhow!("database migrations failed: {error}"))
}

pub fn find_user_by_email(
    connection: &mut SqliteConnection,
    email: &str,
) -> QueryResult<Option<User>> {
    users::table
        .filter(users::email.eq(email))
        .select(User::as_select())
        .first(connection)
        .optional()
}

pub fn find_user_by_id(connection: &mut SqliteConnection, id: &str) -> QueryResult<Option<User>> {
    users::table
        .filter(users::id.eq(id))
        .select(User::as_select())
        .first(connection)
        .optional()
}

pub fn insert_user(connection: &mut SqliteConnection, user: &NewUser<'_>) -> QueryResult<usize> {
    diesel::insert_into(users::table)
        .values(user)
        .execute(connection)
}

pub fn insert_session(
    connection: &mut SqliteConnection,
    session: &NewSession<'_>,
) -> QueryResult<usize> {
    diesel::insert_into(sessions::table)
        .values(session)
        .execute(connection)
}

pub fn find_session_by_token_hash(
    connection: &mut SqliteConnection,
    token_hash: &str,
) -> QueryResult<Option<SessionRow>> {
    sessions::table
        .filter(sessions::token_hash.eq(token_hash))
        .select(SessionRow::as_select())
        .first(connection)
        .optional()
}

pub(crate) fn session_has_practice(
    connection: &mut SqliteConnection,
    id: &str,
    clinic: &str,
    now: &str,
) -> QueryResult<bool> {
    diesel::select(diesel::dsl::exists(
        sessions::table.find(id)
            .filter(sessions::active_clinic_id.eq(clinic))
            .filter(sessions::expires_at.gt(now)),
    )).get_result(connection)
}

pub fn set_session_practice(
    connection: &mut SqliteConnection,
    session_id: &str,
    clinic_id: Option<&str>,
) -> QueryResult<usize> {
    diesel::update(sessions::table.find(session_id))
        .set(sessions::active_clinic_id.eq(clinic_id))
        .execute(connection)
}

pub fn delete_role_sessions(
    connection: &mut SqliteConnection,
    user_id: &str,
    clinic_id: &str,
) -> QueryResult<usize> {
    diesel::delete(
        sessions::table.filter(sessions::user_id.eq(user_id)).filter(
            sessions::active_clinic_id
                .eq(clinic_id)
                .or(sessions::active_clinic_id.is_null()),
        ),
    )
    .execute(connection)
}

pub fn link_session_device(
    connection: &mut SqliteConnection,
    session_id: &str,
    device_id: &str,
) -> QueryResult<usize> {
    diesel::update(sessions::table.filter(sessions::id.eq(session_id)))
        .set(sessions::device_id.eq(Some(device_id)))
        .execute(connection)
}

pub fn delete_sessions_by_device(
    connection: &mut SqliteConnection,
    device_id: &str,
) -> QueryResult<usize> {
    diesel::delete(sessions::table.filter(sessions::device_id.eq(Some(device_id))))
        .execute(connection)
}

pub fn find_device_by_id(
    connection: &mut SqliteConnection,
    id: &str,
) -> QueryResult<Option<Device>> {
    devices::table
        .filter(devices::id.eq(id))
        .select(Device::as_select())
        .first(connection)
        .optional()
}

pub fn insert_device(
    connection: &mut SqliteConnection,
    device: &NewDevice<'_>,
) -> QueryResult<usize> {
    diesel::insert_into(devices::table)
        .values(device)
        .execute(connection)
}

pub fn update_device_seen(
    connection: &mut SqliteConnection,
    id: &str,
    name: Option<&str>,
    app_version: Option<&str>,
    seen_at: &str,
) -> QueryResult<usize> {
    diesel::update(devices::table.filter(devices::id.eq(id)))
        .set((
            devices::name.eq(name),
            devices::app_version.eq(app_version),
            devices::last_seen_at.eq(Some(seen_at)),
            devices::updated_at.eq(seen_at),
        ))
        .execute(connection)
}

pub fn revoke_device(
    connection: &mut SqliteConnection,
    id: &str,
    revoked_at: &str,
) -> QueryResult<usize> {
    diesel::update(devices::table.filter(devices::id.eq(id)))
        .set((
            devices::revoked_at.eq(Some(revoked_at)),
            devices::updated_at.eq(revoked_at),
        ))
        .execute(connection)
}

pub fn list_devices_by_profile(
    connection: &mut SqliteConnection,
    profile_id: &str,
) -> QueryResult<Vec<Device>> {
    devices::table
        .filter(devices::profile_id.eq(profile_id))
        .select(Device::as_select())
        .order(devices::created_at.asc())
        .load(connection)
}

pub fn list_devices_by_clinic(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    actor_id: &str,
) -> QueryResult<Vec<(Device, String)>> {
    let others = diesel::alias!(crate::schema::clinic_members as other_memberships);
    devices::table
        .inner_join(profiles::table.on(profiles::id.eq(devices::profile_id)))
        .inner_join(clinic_members::table.on(clinic_members::profile_id.eq(profiles::id)))
        .filter(clinic_members::clinic_id.eq(clinic_id))
        .filter(clinic_members::status.eq("active"))
        .filter(profiles::status.eq("active"))
        .filter(profiles::id.eq(actor_id).or(profiles::id.ne_all(
            others
                .filter(others.field(clinic_members::clinic_id).ne(clinic_id))
                .select(others.field(clinic_members::profile_id)),
        )))
        .select((Device::as_select(), profiles::display_name))
        .order((profiles::display_name.asc(), devices::created_at.asc()))
        .load(connection)
}

pub fn delete_session_by_token_hash(
    connection: &mut SqliteConnection,
    token_hash: &str,
) -> QueryResult<usize> {
    diesel::delete(sessions::table.filter(sessions::token_hash.eq(token_hash))).execute(connection)
}

pub fn delete_expired_sessions(connection: &mut SqliteConnection, now: &str) -> QueryResult<usize> {
    diesel::delete(sessions::table.filter(sessions::expires_at.lt(now))).execute(connection)
}
pub fn list_stale_pending_assets(
    connection: &mut SqliteConnection,
    cutoff: &str,
) -> QueryResult<Vec<Asset>> {
    assets::table
        .filter(assets::status.eq("pending"))
        .filter(assets::created_at.lt(cutoff))
        .select(Asset::as_select())
        .load(connection)
}

pub fn list_clinics_past_grace(
    connection: &mut SqliteConnection,
    now: &str,
) -> QueryResult<Vec<Clinic>> {
    clinics::table
        .filter(clinics::data_grace_ends_at.is_not_null())
        .filter(clinics::data_grace_ends_at.le(now))
        .select(Clinic::as_select())
        .load(connection)
}

pub fn patients_by_clinic(
    connection: &mut SqliteConnection,
    clinic_id: &str,
) -> QueryResult<Vec<Patient>> {
    patients::table
        .filter(patients::clinic_id.eq(clinic_id))
        .select(Patient::as_select())
        .order(patients::created_at.asc())
        .load(connection)
}

pub fn prescriptions_by_clinic(
    connection: &mut SqliteConnection,
    clinic_id: &str,
) -> QueryResult<Vec<Prescription>> {
    prescriptions::table
        .filter(prescriptions::clinic_id.eq(clinic_id))
        .select(Prescription::as_select())
        .order(prescriptions::created_at.asc())
        .load(connection)
}

pub fn items_by_prescription_ids(
    connection: &mut SqliteConnection,
    ids: &[String],
) -> QueryResult<Vec<PrescriptionItem>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    prescription_items::table
        .filter(prescription_items::prescription_id.eq_any(ids))
        .select(PrescriptionItem::as_select())
        .order((
            prescription_items::prescription_id.asc(),
            prescription_items::position.asc(),
        ))
        .load(connection)
}

#[derive(Debug, Default)]
pub struct TrimCounts {
    pub prescription_items: usize,
    pub verification_codes: usize,
    pub prescriptions: usize,
    pub patients: usize,
    pub template_version_assets: usize,
    pub template_versions: usize,
    pub templates: usize,
    pub assets: usize,
}

fn trim_exec(connection: &mut SqliteConnection, sql: &str, binds: &[&str]) -> QueryResult<usize> {
    match binds {
        [one, two] => diesel::sql_query(sql)
            .bind::<Text, _>(one)
            .bind::<Text, _>(two)
            .execute(connection),
        [one, two, three, four] => diesel::sql_query(sql)
            .bind::<Text, _>(one)
            .bind::<Text, _>(two)
            .bind::<Text, _>(three)
            .bind::<Text, _>(four)
            .execute(connection),
        _ => Err(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::UnableToSendCommand,
            Box::new("unsupported trim bind count".to_owned()),
        )),
    }
}

#[allow(clippy::field_reassign_with_default)]
pub fn trim_clinic(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    until: &str,
) -> QueryResult<TrimCounts> {
    let prescription_items = trim_exec(
        connection,
        "DELETE FROM prescription_items WHERE prescription_id IN (SELECT id FROM prescriptions WHERE clinic_id = ? AND created_at > ?)",
        &[clinic_id, until],
    )?;
    let verification_codes = trim_exec(
        connection,
        "DELETE FROM verification_codes WHERE prescription_id IN (SELECT id FROM prescriptions WHERE clinic_id = ? AND created_at > ?)",
        &[clinic_id, until],
    )?;
    diesel::sql_query(
        "UPDATE prescriptions SET supersedes_id = NULL WHERE clinic_id = ? AND created_at > ? AND supersedes_id IN (SELECT id FROM prescriptions WHERE clinic_id = ? AND created_at > ?)",
    )
    .bind::<Text, _>(clinic_id)
    .bind::<Text, _>(until)
    .bind::<Text, _>(clinic_id)
    .bind::<Text, _>(until)
    .execute(connection)?;
    let prescriptions = trim_exec(
        connection,
        "DELETE FROM prescriptions WHERE clinic_id = ? AND created_at > ? AND id NOT IN (SELECT supersedes_id FROM prescriptions WHERE supersedes_id IS NOT NULL AND clinic_id = ? AND created_at <= ?)",
        &[clinic_id, until, clinic_id, until],
    )?;
    let patients = trim_exec(
        connection,
        "DELETE FROM patients WHERE clinic_id = ? AND created_at > ? AND deleted_at IS NOT NULL AND NOT EXISTS (SELECT 1 FROM prescriptions WHERE patient_id = patients.id)",
        &[clinic_id, until],
    )?;
    let template_version_assets = trim_exec(
        connection,
        "DELETE FROM template_version_assets WHERE template_version_id IN (SELECT id FROM template_versions WHERE template_id IN (SELECT id FROM templates WHERE clinic_id = ?) AND created_at > ? AND id NOT IN (SELECT template_version_id FROM prescriptions WHERE template_version_id IS NOT NULL))",
        &[clinic_id, until],
    )?;
    let template_versions = trim_exec(
        connection,
        "DELETE FROM template_versions WHERE template_id IN (SELECT id FROM templates WHERE clinic_id = ?) AND created_at > ? AND id NOT IN (SELECT template_version_id FROM prescriptions WHERE template_version_id IS NOT NULL)",
        &[clinic_id, until],
    )?;
    let templates = trim_exec(
        connection,
        "DELETE FROM templates WHERE clinic_id = ? AND created_at > ? AND NOT EXISTS (SELECT 1 FROM template_versions WHERE template_id = templates.id)",
        &[clinic_id, until],
    )?;
    let assets = trim_exec(
        connection,
        "DELETE FROM assets WHERE clinic_id = ? AND created_at > ? AND deleted_at IS NOT NULL AND id NOT IN (SELECT asset_id FROM template_version_assets) AND id NOT IN (SELECT logo_asset_id FROM clinics WHERE logo_asset_id IS NOT NULL)",
        &[clinic_id, until],
    )?;
    Ok(TrimCounts {
        prescription_items,
        verification_codes,
        prescriptions,
        patients,
        template_version_assets,
        template_versions,
        templates,
        assets,
    })
}

pub fn find_clinic_by_id(
    connection: &mut SqliteConnection,
    id: &str,
) -> QueryResult<Option<Clinic>> {
    clinics::table
        .filter(clinics::id.eq(id))
        .select(Clinic::as_select())
        .first(connection)
        .optional()
}

pub fn insert_clinic(
    connection: &mut SqliteConnection,
    clinic: &NewClinic<'_>,
    legal_identifier: Option<&str>,
) -> QueryResult<usize> {
    diesel::insert_into(clinics::table)
        .values((
            clinic,
            clinics::legal_identifier.eq(legal_identifier),
            clinics::identifier_status.eq(legal_identifier.map(|_| "unverified")),
        ))
        .execute(connection)
}

pub fn find_profile_by_id(
    connection: &mut SqliteConnection,
    id: &str,
) -> QueryResult<Option<Profile>> {
    profiles::table
        .filter(profiles::id.eq(id))
        .select(Profile::as_select())
        .first(connection)
        .optional()
}

pub fn find_profile_by_auth_user_id(
    connection: &mut SqliteConnection,
    auth_user_id: &str,
) -> QueryResult<Option<Profile>> {
    profiles::table
        .filter(profiles::auth_user_id.eq(auth_user_id))
        .select(Profile::as_select())
        .first(connection)
        .optional()
}

pub fn insert_profile(
    connection: &mut SqliteConnection,
    profile: &NewProfile<'_>,
) -> QueryResult<usize> {
    diesel::insert_into(profiles::table)
        .values(profile)
        .execute(connection)
}

pub fn set_account_kind(
    connection: &mut SqliteConnection,
    id: &str,
    kind: &str,
    patient_identity: Option<(&str, &str, &str)>,
    at: &str,
) -> QueryResult<usize> {
    diesel::update(profiles::table.find(id))
        .set((
            profiles::account_kind.eq(kind),
            profiles::national_id.eq(patient_identity.map(|(id, _, _)| id)),
            profiles::birth_date.eq(patient_identity.map(|(_, date, _)| date)),
            profiles::phone.eq(patient_identity.map(|(_, _, phone)| phone)),
            profiles::identity_status.eq(patient_identity.map(|_| "unverified")),
            profiles::updated_at.eq(at),
        ))
        .execute(connection)
}

pub fn update_profile_display_name(
    connection: &mut SqliteConnection,
    id: &str,
    display_name: &str,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(profiles::table.filter(profiles::id.eq(id)))
        .set((
            profiles::display_name.eq(display_name),
            profiles::updated_at.eq(now),
        ))
        .execute(connection)
}

pub fn update_profile_status(
    connection: &mut SqliteConnection,
    id: &str,
    status: &str,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(profiles::table.filter(profiles::id.eq(id)))
        .set((profiles::status.eq(status), profiles::updated_at.eq(now)))
        .execute(connection)
}

pub fn update_user_display_name(
    connection: &mut SqliteConnection,
    id: &str,
    display_name: &str,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(users::table.filter(users::id.eq(id)))
        .set((
            users::display_name.eq(display_name),
            users::updated_at.eq(now),
        ))
        .execute(connection)
}

pub fn active_practices(
    connection: &mut SqliteConnection,
    profile_id: &str,
) -> QueryResult<Vec<Clinic>> {
    clinic_members::table
        .inner_join(clinics::table)
        .inner_join(profiles::table)
        .filter(clinic_members::profile_id.eq(profile_id))
        .filter(clinic_members::status.eq("active"))
        .filter(profiles::status.eq("active"))
        .select(Clinic::as_select())
        .order((clinics::name, clinics::id))
        .load(connection)
}

pub fn find_membership(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    profile_id: &str,
) -> QueryResult<Option<ClinicMember>> {
    clinic_members::table
        .inner_join(clinics::table)
        .inner_join(profiles::table)
        .filter(clinic_members::clinic_id.eq(clinic_id))
        .filter(clinic_members::profile_id.eq(profile_id))
        .filter(clinic_members::status.eq("active"))
        .filter(profiles::status.eq("active"))
        .select(ClinicMember::as_select())
        .first(connection)
        .optional()
}

pub fn membership_for_admin(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    profile_id: &str,
) -> QueryResult<Option<ClinicMember>> {
    clinic_members::table
        .find((clinic_id, profile_id))
        .select(ClinicMember::as_select())
        .first(connection)
        .optional()
}

pub fn has_membership(connection: &mut SqliteConnection, profile_id: &str) -> QueryResult<bool> {
    diesel::select(diesel::dsl::exists(
        clinic_members::table.filter(clinic_members::profile_id.eq(profile_id)),
    ))
    .get_result(connection)
}

pub fn has_other_membership(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    profile_id: &str,
) -> QueryResult<bool> {
    diesel::select(diesel::dsl::exists(
        clinic_members::table
            .filter(clinic_members::profile_id.eq(profile_id))
            .filter(clinic_members::clinic_id.ne(clinic_id)),
    ))
    .get_result(connection)
}

pub fn update_membership_status(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    profile_id: &str,
    status: &str,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(clinic_members::table.find((clinic_id, profile_id)))
        .set((clinic_members::status.eq(status), clinic_members::updated_at.eq(now)))
        .execute(connection)
}

pub fn insert_clinic_member(
    connection: &mut SqliteConnection,
    member: &NewClinicMember<'_>,
    solo_owner: bool,
) -> QueryResult<usize> {
    diesel::insert_into(clinic_members::table)
        .values((member, clinic_members::solo_owner.eq(solo_owner)))
        .execute(connection)
}

pub fn update_clinic_member_role(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    profile_id: &str,
    role: &str,
    solo_owner: bool,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(
        clinic_members::table
            .filter(clinic_members::clinic_id.eq(clinic_id))
            .filter(clinic_members::profile_id.eq(profile_id)),
    )
    .set((
        clinic_members::role.eq(role),
        clinic_members::solo_owner.eq(solo_owner),
        clinic_members::updated_at.eq(now),
    ))
    .execute(connection)
}

pub fn delete_clinic_member(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    profile_id: &str,
) -> QueryResult<usize> {
    diesel::delete(
        clinic_members::table
            .filter(clinic_members::clinic_id.eq(clinic_id))
            .filter(clinic_members::profile_id.eq(profile_id)),
    )
    .execute(connection)
}

pub fn count_administrators(
    connection: &mut SqliteConnection,
    clinic_id: &str,
) -> QueryResult<i64> {
    clinic_members::table
        .inner_join(profiles::table)
        .filter(clinic_members::clinic_id.eq(clinic_id))
        .filter(clinic_members::role.eq("administrator").or(clinic_members::solo_owner.eq(true)))
        .filter(clinic_members::status.eq("active"))
        .filter(profiles::status.eq("active"))
        .count()
        .get_result(connection)
}

pub fn find_doctor_by_profile_id(
    connection: &mut SqliteConnection,
    profile_id: &str,
) -> QueryResult<Option<Doctor>> {
    doctors::table
        .filter(doctors::profile_id.eq(profile_id))
        .select(Doctor::as_select())
        .first(connection)
        .optional()
}

pub fn insert_doctor(
    connection: &mut SqliteConnection,
    doctor: &NewDoctor<'_>,
) -> QueryResult<usize> {
    diesel::insert_into(doctors::table)
        .values((
            doctor,
            doctors::license_status.eq(doctor.license_no.map(|_| "unverified")),
            doctors::identity_status.eq(doctor.national_id.map(|_| "unverified")),
        ))
        .execute(connection)
}

pub struct DoctorFields<'a> {
    pub specialty: Option<&'a str>,
    pub license_no: Option<&'a str>,
    pub national_id: Option<&'a str>,
    pub phone: Option<&'a str>,
    pub email: Option<&'a str>,
}

pub fn update_doctor(
    connection: &mut SqliteConnection,
    id: &str,
    fields: &DoctorFields<'_>,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(doctors::table.filter(doctors::id.eq(id)))
        .set((
            doctors::specialty.eq(fields.specialty),
            doctors::license_no.eq(fields.license_no),
            doctors::license_status.eq(fields.license_no.map(|_| "unverified")),
            doctors::national_id.eq(fields.national_id),
            doctors::identity_status.eq(fields.national_id.map(|_| "unverified")),
            doctors::phone.eq(fields.phone),
            doctors::email.eq(fields.email),
            doctors::updated_at.eq(now),
        ))
        .execute(connection)
}

pub fn insert_audit(
    connection: &mut SqliteConnection,
    entry: &NewAuditLog<'_>,
) -> QueryResult<usize> {
    diesel::insert_into(audit_log::table)
        .values(entry)
        .execute(connection)
}

#[allow(dead_code)]
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = user_mfa)]
pub struct UserMfa {
    pub user_id: String,
    pub secret: String,
    pub enabled: i32,
    pub created_at: String,
    pub updated_at: String,
    pub last_step: i64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = mfa_tickets)]
pub struct MfaTicket {
    pub id: String,
    pub token_hash: String,
    pub user_id: String,
    pub purpose: String,
    pub expires_at: String,
    pub created_at: String,
    pub session_id: Option<String>,
    pub setup_secret: Option<String>,
}

#[derive(Insertable)]
#[diesel(table_name = mfa_tickets)]
pub struct NewMfaTicket<'a> {
    pub id: &'a str,
    pub token_hash: &'a str,
    pub user_id: &'a str,
    pub purpose: &'a str,
    pub expires_at: &'a str,
    pub created_at: &'a str,
    pub session_id: Option<&'a str>,
    pub setup_secret: Option<&'a str>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = mfa_recovery_codes)]
pub struct MfaRecoveryCode {
    pub id: String,
    pub user_id: String,
    pub code_hash: String,
    pub created_at: String,
    pub used_at: Option<String>,
}

pub fn find_user_mfa(
    connection: &mut SqliteConnection,
    user_id: &str,
) -> QueryResult<Option<UserMfa>> {
    crate::schema::user_mfa::table
        .filter(crate::schema::user_mfa::user_id.eq(user_id))
        .select(UserMfa::as_select())
        .first(connection)
        .optional()
}

pub fn has_enabled_mfa(connection: &mut SqliteConnection, user_id: &str) -> QueryResult<bool> {
    diesel::select(diesel::dsl::exists(
        user_mfa::table
            .filter(user_mfa::user_id.eq(user_id))
            .filter(user_mfa::enabled.eq(1)),
    ))
    .get_result(connection)
}

pub fn activate_user_mfa(
    connection: &mut SqliteConnection,
    user_id: &str,
    secret: &str,
    step: i64,
    now: &str,
) -> QueryResult<usize> {
    diesel::sql_query(
        "INSERT INTO user_mfa (user_id, secret, enabled, created_at, updated_at, last_step) \
         VALUES (:user_id, :secret, 1, :now, :now, :step) \
         ON CONFLICT(user_id) DO UPDATE SET secret = excluded.secret, \
         enabled = 1, updated_at = excluded.updated_at, last_step = excluded.last_step",
    )
    .bind::<Text, _>(user_id)
    .bind::<Text, _>(secret)
    .bind::<Text, _>(now)
    .bind::<BigInt, _>(step)
    .execute(connection)
}

pub fn delete_user_mfa(connection: &mut SqliteConnection, user_id: &str) -> QueryResult<usize> {
    diesel::sql_query("DELETE FROM user_mfa WHERE user_id = :user_id")
        .bind::<Text, _>(user_id)
        .execute(connection)
}

pub fn mark_user_mfa_step(
    connection: &mut SqliteConnection,
    user_id: &str,
    step: i64,
) -> QueryResult<usize> {
    diesel::sql_query(
        "UPDATE user_mfa SET last_step = :step WHERE user_id = :user_id AND last_step < :step",
    )
    .bind::<BigInt, _>(step)
    .bind::<Text, _>(user_id)
    .execute(connection)
}

pub fn insert_mfa_ticket(
    connection: &mut SqliteConnection,
    ticket: &NewMfaTicket<'_>,
) -> QueryResult<usize> {
    diesel::insert_into(mfa_tickets::table)
        .values(ticket)
        .execute(connection)
}

pub fn find_mfa_ticket_by_hash(
    connection: &mut SqliteConnection,
    token_hash: &str,
) -> QueryResult<Option<MfaTicket>> {
    mfa_tickets::table
        .filter(mfa_tickets::token_hash.eq(token_hash))
        .select(MfaTicket::as_select())
        .first(connection)
        .optional()
}

pub fn delete_mfa_ticket_by_hash(
    connection: &mut SqliteConnection,
    token_hash: &str,
) -> QueryResult<usize> {
    diesel::delete(mfa_tickets::table.filter(mfa_tickets::token_hash.eq(token_hash)))
        .execute(connection)
}

pub fn delete_mfa_tickets_by_user(
    connection: &mut SqliteConnection,
    user_id: &str,
) -> QueryResult<usize> {
    diesel::delete(mfa_tickets::table.filter(mfa_tickets::user_id.eq(user_id))).execute(connection)
}

pub fn delete_expired_mfa_tickets(
    connection: &mut SqliteConnection,
    at: &str,
) -> QueryResult<usize> {
    diesel::delete(mfa_tickets::table.filter(mfa_tickets::expires_at.lt(at))).execute(connection)
}

pub fn insert_recovery_code(
    connection: &mut SqliteConnection,
    id: &str,
    user_id: &str,
    code_hash: &str,
    created_at: &str,
) -> QueryResult<usize> {
    diesel::sql_query(
        "INSERT INTO mfa_recovery_codes (id, user_id, code_hash, created_at) \
         VALUES (:id, :user_id, :code_hash, :created_at)",
    )
    .bind::<Text, _>(id)
    .bind::<Text, _>(user_id)
    .bind::<Text, _>(code_hash)
    .bind::<Text, _>(created_at)
    .execute(connection)
}

pub fn list_unused_recovery_codes(
    connection: &mut SqliteConnection,
    user_id: &str,
) -> QueryResult<Vec<MfaRecoveryCode>> {
    mfa_recovery_codes::table
        .filter(mfa_recovery_codes::user_id.eq(user_id))
        .filter(mfa_recovery_codes::used_at.is_null())
        .select(MfaRecoveryCode::as_select())
        .load(connection)
}

pub fn count_unused_recovery_codes(
    connection: &mut SqliteConnection,
    user_id: &str,
) -> QueryResult<i64> {
    mfa_recovery_codes::table
        .filter(mfa_recovery_codes::user_id.eq(user_id))
        .filter(mfa_recovery_codes::used_at.is_null())
        .count()
        .get_result(connection)
}

pub fn consume_recovery_code(
    connection: &mut SqliteConnection,
    id: &str,
    at: &str,
) -> QueryResult<usize> {
    diesel::sql_query(
        "UPDATE mfa_recovery_codes SET used_at = :at WHERE id = :id AND used_at IS NULL",
    )
    .bind::<Text, _>(at)
    .bind::<Text, _>(id)
    .execute(connection)
}

pub fn delete_recovery_codes_by_user(
    connection: &mut SqliteConnection,
    user_id: &str,
) -> QueryResult<usize> {
    diesel::delete(mfa_recovery_codes::table.filter(mfa_recovery_codes::user_id.eq(user_id)))
        .execute(connection)
}

pub fn delete_sessions_by_user(
    connection: &mut SqliteConnection,
    user_id: &str,
) -> QueryResult<usize> {
    diesel::delete(sessions::table.filter(sessions::user_id.eq(user_id))).execute(connection)
}

pub fn update_user_password(
    connection: &mut SqliteConnection,
    user_id: &str,
    password_hash: &str,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(users::table.filter(users::id.eq(user_id)))
        .set((
            users::password_hash.eq(password_hash),
            users::updated_at.eq(now),
        ))
        .execute(connection)
}

#[allow(dead_code)]
#[derive(Debug, Clone, QueryableByName)]
#[diesel(table_name = audit_log)]
pub struct AuditRow {
    pub id: String,
    pub actor_id: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    pub actor_name: Option<String>,
    pub action: String,
    pub entity: String,
    pub entity_id: String,
    pub metadata_json: Option<String>,
    pub at: String,
}

#[allow(clippy::too_many_arguments)]
pub fn list_audit(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    action: Option<&str>,
    entity: Option<&str>,
    query: Option<&str>,
    limit: i64,
) -> QueryResult<Vec<AuditRow>> {
    diesel::sql_query(
        "SELECT a.id, a.actor_id, COALESCE(p.display_name, u.display_name) AS actor_name, \
         a.action, a.entity, a.entity_id, a.metadata_json, a.at FROM audit_log a \
         LEFT JOIN profiles p ON p.id = a.actor_id \
         LEFT JOIN users u ON u.id = a.actor_id \
         JOIN audit_practices m ON m.audit_id = a.id WHERE m.clinic_id = :clinic_id \
         AND (:action IS NULL OR a.action = :action) \
         AND (:entity IS NULL OR a.entity = :entity) \
         AND (:query IS NULL OR a.entity_id LIKE '%' || :query || '%' \
           OR a.action LIKE '%' || :query || '%' OR COALESCE(a.metadata_json, '') LIKE '%' || :query || '%') \
         ORDER BY a.at DESC, a.rowid DESC LIMIT :limit",
    )
    .bind::<Text, _>(clinic_id)
    .bind::<Nullable<Text>, _>(action)
    .bind::<Nullable<Text>, _>(entity)
    .bind::<Nullable<Text>, _>(query)
    .bind::<BigInt, _>(limit)
    .load::<AuditRow>(connection)
}
#[derive(Debug, Clone, QueryableByName)]
#[diesel(table_name = audit_log)]
pub struct SyncEvent {
    #[diesel(sql_type = BigInt)]
    pub cursor: i64,
    pub at: String,
}

pub fn list_sync_events(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    since: i64,
) -> QueryResult<Vec<SyncEvent>> {
    diesel::sql_query(
        "SELECT a.rowid AS cursor, a.at \
         FROM audit_log a INNER JOIN audit_practices m ON m.audit_id = a.id \
         WHERE m.clinic_id = :clinic_id AND a.rowid > :since AND a.action <> 'sensitive_read' \
         ORDER BY a.rowid ASC LIMIT 200",
    )
    .bind::<Text, _>(clinic_id)
    .bind::<BigInt, _>(since)
    .load::<SyncEvent>(connection)
}

pub fn sync_cursor(connection: &mut SqliteConnection, clinic_id: &str) -> QueryResult<i64> {
    #[derive(QueryableByName)]
    struct CursorRow {
        #[diesel(sql_type = Nullable<BigInt>)]
        cursor: Option<i64>,
    }
    let row = diesel::sql_query(
        "SELECT MAX(a.rowid) AS cursor FROM audit_log a \
         INNER JOIN audit_practices m ON m.audit_id = a.id \
         WHERE m.clinic_id = :clinic_id AND a.action <> 'sensitive_read'",
    )
    .bind::<Text, _>(clinic_id)
    .get_result::<CursorRow>(connection)?;
    Ok(row.cursor.unwrap_or(0))
}

pub fn find_patient_by_id(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    id: &str,
) -> QueryResult<Option<Patient>> {
    patients::table
        .filter(patients::clinic_id.eq(clinic_id))
        .filter(patients::id.eq(id))
        .filter(patients::deleted_at.is_null())
        .select(Patient::as_select())
        .first(connection)
        .optional()
}

pub fn find_patient_by_client_id(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    client_id: &str,
) -> QueryResult<Option<Patient>> {
    patients::table
        .filter(patients::clinic_id.eq(clinic_id))
        .filter(patients::client_id.eq(Some(client_id)))
        .filter(patients::deleted_at.is_null())
        .select(Patient::as_select())
        .first(connection)
        .optional()
}

pub fn find_patient_id_by_national_id(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    national_id: &str,
) -> QueryResult<Option<String>> {
    patients::table
        .filter(patients::clinic_id.eq(clinic_id))
        .filter(patients::national_id.eq(Some(national_id)))
        .filter(patients::deleted_at.is_null())
        .select(patients::id)
        .first(connection)
        .optional()
}

pub fn list_patient_names(
    connection: &mut SqliteConnection,
    clinic_id: &str,
) -> QueryResult<Vec<(String, String)>> {
    patients::table
        .filter(patients::clinic_id.eq(clinic_id))
        .filter(patients::deleted_at.is_null())
        .select((patients::id, patients::full_name))
        .load(connection)
}

pub fn search_patients(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    query: Option<&str>,
    limit: i64,
) -> QueryResult<Vec<Patient>> {
    let mut statement = patients::table
        .filter(patients::clinic_id.eq(clinic_id))
        .filter(patients::deleted_at.is_null())
        .into_boxed();
    if let Some(query) = query {
        let pattern = format!("%{query}%");
        statement = statement.filter(
            patients::full_name
                .like(pattern)
                .or(patients::national_id.eq(Some(query))),
        );
    }
    statement
        .select(Patient::as_select())
        .order(patients::full_name.asc())
        .limit(limit)
        .load(connection)
}

pub fn insert_patient(
    connection: &mut SqliteConnection,
    patient: &NewPatient<'_>,
) -> QueryResult<usize> {
    diesel::insert_into(patients::table)
        .values(patient)
        .execute(connection)
}

pub fn update_patient(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    id: &str,
    fields: &PatientFields<'_>,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(
        patients::table
            .filter(patients::clinic_id.eq(clinic_id))
            .filter(patients::id.eq(id))
            .filter(patients::deleted_at.is_null()),
    )
    .set((
        patients::full_name.eq(fields.full_name),
        patients::national_id.eq(fields.national_id),
        patients::birth_date.eq(fields.birth_date),
        patients::sex.eq(fields.sex),
        patients::phone.eq(fields.phone),
        patients::notes.eq(fields.notes),
        patients::medical_record_no.eq(fields.medical_record_no),
        patients::allergies.eq(fields.allergies),
        patients::updated_at.eq(now),
    ))
    .execute(connection)
}

pub fn soft_delete_patient(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    id: &str,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(
        patients::table
            .filter(patients::clinic_id.eq(clinic_id))
            .filter(patients::id.eq(id))
            .filter(patients::deleted_at.is_null()),
    )
    .set((
        patients::deleted_at.eq(Some(now)),
        patients::updated_at.eq(now),
    ))
    .execute(connection)
}

pub fn list_profiles_with_membership(
    connection: &mut SqliteConnection,
    clinic_id: &str,
) -> QueryResult<Vec<(Profile, String, String, String)>> {
    profiles::table
        .inner_join(clinic_members::table)
        .inner_join(users::table.on(users::id.eq(profiles::auth_user_id)))
        .filter(clinic_members::clinic_id.eq(clinic_id))
        .select((
            Profile::as_select(),
            clinic_members::role,
            users::email,
            clinic_members::status,
        ))
        .order(profiles::display_name.asc())
        .load(connection)
}

#[allow(dead_code)]
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = templates)]
pub struct Template {
    pub id: String,
    pub clinic_id: Option<String>,
    pub owner_type: String,
    pub owner_id: String,
    pub name: String,
    pub current_version_id: Option<String>,
    pub status: String,
    pub client_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = templates)]
pub struct NewTemplate<'a> {
    pub id: &'a str,
    pub clinic_id: &'a str,
    pub owner_type: &'a str,
    pub owner_id: &'a str,
    pub name: &'a str,
    pub current_version_id: Option<&'a str>,
    pub status: &'a str,
    pub client_id: Option<&'a str>,
    pub created_at: &'a str,
    pub updated_at: &'a str,
    pub created_by: Option<&'a str>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = template_versions)]
pub struct TemplateVersion {
    pub id: String,
    pub template_id: String,
    pub version_no: i32,
    pub doc_json: String,
    pub variables_spec: String,
    pub theme: Option<String>,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = template_versions)]
pub struct NewTemplateVersion<'a> {
    pub id: &'a str,
    pub template_id: &'a str,
    pub version_no: i32,
    pub doc_json: &'a str,
    pub variables_spec: &'a str,
    pub theme: Option<&'a str>,
    pub status: &'a str,
    pub created_at: &'a str,
    pub updated_at: &'a str,
    pub created_by: Option<&'a str>,
}

pub fn list_templates_by_owner(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    owner_type: &str,
    owner_id: &str,
) -> QueryResult<Vec<Template>> {
    templates::table
        .filter(templates::clinic_id.eq(clinic_id))
        .filter(templates::owner_type.eq(owner_type))
        .filter(templates::owner_id.eq(owner_id))
        .select(Template::as_select())
        .order(templates::created_at.desc())
        .load(connection)
}

pub fn find_template_by_id(
    connection: &mut SqliteConnection,
    id: &str,
) -> QueryResult<Option<Template>> {
    templates::table
        .filter(templates::id.eq(id))
        .select(Template::as_select())
        .first(connection)
        .optional()
}

pub fn find_template_by_client_id(
    connection: &mut SqliteConnection,
    client_id: &str,
) -> QueryResult<Option<Template>> {
    templates::table
        .filter(templates::client_id.eq(Some(client_id)))
        .select(Template::as_select())
        .first(connection)
        .optional()
}

pub fn insert_template(
    connection: &mut SqliteConnection,
    template: &NewTemplate<'_>,
) -> QueryResult<usize> {
    diesel::insert_into(templates::table)
        .values(template)
        .execute(connection)
}

pub fn find_template_version(
    connection: &mut SqliteConnection,
    template_id: &str,
    id: &str,
) -> QueryResult<Option<TemplateVersion>> {
    template_versions::table
        .filter(template_versions::template_id.eq(template_id))
        .filter(template_versions::id.eq(id))
        .select(TemplateVersion::as_select())
        .first(connection)
        .optional()
}

pub fn find_template_version_by_id(
    connection: &mut SqliteConnection,
    id: &str,
) -> QueryResult<Option<TemplateVersion>> {
    template_versions::table
        .filter(template_versions::id.eq(id))
        .select(TemplateVersion::as_select())
        .first(connection)
        .optional()
}

pub fn list_template_versions(
    connection: &mut SqliteConnection,
    template_id: &str,
) -> QueryResult<Vec<TemplateVersion>> {
    template_versions::table
        .filter(template_versions::template_id.eq(template_id))
        .select(TemplateVersion::as_select())
        .order(template_versions::version_no.desc())
        .load(connection)
}

pub fn latest_template_version_no(
    connection: &mut SqliteConnection,
    template_id: &str,
) -> QueryResult<Option<i32>> {
    template_versions::table
        .filter(template_versions::template_id.eq(template_id))
        .select(diesel::dsl::max(template_versions::version_no))
        .first(connection)
}

pub fn insert_template_version(
    connection: &mut SqliteConnection,
    version: &NewTemplateVersion<'_>,
) -> QueryResult<usize> {
    diesel::insert_into(template_versions::table)
        .values(version)
        .execute(connection)
}

pub fn update_template_version_draft(
    connection: &mut SqliteConnection,
    id: &str,
    doc_json: &str,
    variables_spec: &str,
    theme: Option<&str>,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(
        template_versions::table
            .filter(template_versions::id.eq(id))
            .filter(template_versions::status.eq("draft")),
    )
    .set((
        template_versions::doc_json.eq(doc_json),
        template_versions::variables_spec.eq(variables_spec),
        template_versions::theme.eq(theme),
        template_versions::updated_at.eq(now),
    ))
    .execute(connection)
}

pub fn publish_template_version_row(
    connection: &mut SqliteConnection,
    id: &str,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(
        template_versions::table
            .filter(template_versions::id.eq(id))
            .filter(template_versions::status.eq("draft")),
    )
    .set((
        template_versions::status.eq("published"),
        template_versions::updated_at.eq(now),
    ))
    .execute(connection)
}

pub fn set_template_published(
    connection: &mut SqliteConnection,
    id: &str,
    current_version_id: &str,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(templates::table.filter(templates::id.eq(id)))
        .set((
            templates::current_version_id.eq(Some(current_version_id)),
            templates::status.eq("published"),
            templates::updated_at.eq(now),
        ))
        .execute(connection)
}

pub fn archive_template_row(
    connection: &mut SqliteConnection,
    id: &str,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(templates::table.filter(templates::id.eq(id)))
        .set((
            templates::status.eq("archived"),
            templates::updated_at.eq(now),
        ))
        .execute(connection)
}

#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = assets)]
pub struct Asset {
    pub id: String,
    pub clinic_id: String,
    pub object_key: String,
    pub owner_type: String,
    pub owner_id: String,
    pub kind: String,
    pub original_name: Option<String>,
    pub content_type: String,
    pub size_bytes: i32,
    pub sha256: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub status: String,
    pub deleted_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = assets)]
pub struct NewAsset<'a> {
    pub id: &'a str,
    pub clinic_id: &'a str,
    pub object_key: &'a str,
    pub owner_type: &'a str,
    pub owner_id: &'a str,
    pub kind: &'a str,
    pub original_name: Option<&'a str>,
    pub content_type: &'a str,
    pub size_bytes: i32,
    pub sha256: &'a str,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub status: &'a str,
    pub deleted_at: Option<&'a str>,
    pub created_at: &'a str,
    pub updated_at: &'a str,
    pub created_by: Option<&'a str>,
}

#[derive(QueryableByName)]
struct AssetReferenceCount {
    #[diesel(sql_type = BigInt)]
    ref_count: i64,
}

pub fn insert_asset(connection: &mut SqliteConnection, asset: &NewAsset<'_>) -> QueryResult<usize> {
    diesel::insert_into(assets::table)
        .values(asset)
        .execute(connection)
}

pub fn find_asset_by_id(connection: &mut SqliteConnection, id: &str) -> QueryResult<Option<Asset>> {
    assets::table
        .filter(assets::id.eq(id))
        .filter(assets::deleted_at.is_null())
        .select(Asset::as_select())
        .first(connection)
        .optional()
}

pub fn list_assets_by_clinic(
    connection: &mut SqliteConnection,
    clinic_id: &str,
) -> QueryResult<Vec<Asset>> {
    assets::table
        .filter(assets::clinic_id.eq(clinic_id))
        .filter(assets::deleted_at.is_null())
        .select(Asset::as_select())
        .order(assets::created_at.desc())
        .load(connection)
}

pub fn list_assets_by_kind(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    kind: &str,
) -> QueryResult<Vec<Asset>> {
    assets::table
        .filter(assets::clinic_id.eq(clinic_id))
        .filter(assets::kind.eq(kind))
        .filter(assets::deleted_at.is_null())
        .select(Asset::as_select())
        .order(assets::created_at.desc())
        .load(connection)
}

pub fn count_assets_by_kind(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    kind: &str,
) -> QueryResult<i64> {
    assets::table
        .filter(assets::clinic_id.eq(clinic_id))
        .filter(assets::kind.eq(kind))
        .filter(assets::deleted_at.is_null())
        .count()
        .get_result(connection)
}

pub fn mark_asset_ready(
    connection: &mut SqliteConnection,
    id: &str,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(assets::table.filter(assets::id.eq(id)))
        .set((assets::status.eq("ready"), assets::updated_at.eq(now)))
        .execute(connection)
}

pub fn soft_delete_asset(
    connection: &mut SqliteConnection,
    id: &str,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(assets::table.filter(assets::id.eq(id)))
        .set((assets::deleted_at.eq(Some(now)), assets::updated_at.eq(now)))
        .execute(connection)
}

pub fn hard_delete_asset(connection: &mut SqliteConnection, id: &str) -> QueryResult<usize> {
    diesel::delete(assets::table.filter(assets::id.eq(id))).execute(connection)
}

pub fn count_asset_references(
    connection: &mut SqliteConnection,
    asset_id: &str,
) -> QueryResult<i64> {
    diesel::sql_query(
        "SELECT ((SELECT COUNT(*) FROM template_version_assets tva JOIN template_versions tv ON tv.id = tva.template_version_id WHERE tva.asset_id = ? AND tv.status = 'published') + (SELECT COUNT(*) FROM prescriptions p JOIN template_version_assets tva ON tva.template_version_id = p.template_version_id WHERE tva.asset_id = ?)) AS ref_count",
    )
    .bind::<Text, _>(asset_id)
    .bind::<Text, _>(asset_id)
    .get_result::<AssetReferenceCount>(connection)
    .map(|row| row.ref_count)
}

pub fn list_template_version_asset_ids(
    connection: &mut SqliteConnection,
    template_version_id: &str,
) -> QueryResult<Vec<String>> {
    template_version_assets::table
        .filter(template_version_assets::template_version_id.eq(template_version_id))
        .select(template_version_assets::asset_id)
        .load(connection)
}

pub fn insert_template_version_asset(
    connection: &mut SqliteConnection,
    template_version_id: &str,
    asset_id: &str,
) -> QueryResult<usize> {
    diesel::insert_into(template_version_assets::table)
        .values((
            template_version_assets::template_version_id.eq(template_version_id),
            template_version_assets::asset_id.eq(asset_id),
        ))
        .on_conflict_do_nothing()
        .execute(connection)
}

pub fn set_clinic_branding(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    name: &str,
    address: Option<&str>,
    phone: Option<&str>,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(clinics::table.filter(clinics::id.eq(clinic_id)))
        .set((
            clinics::name.eq(name),
            clinics::address.eq(address),
            clinics::phone.eq(phone),
            clinics::updated_at.eq(now),
        ))
        .execute(connection)
}

pub fn set_clinic_logo(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    asset_id: Option<&str>,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(clinics::table.filter(clinics::id.eq(clinic_id)))
        .set((
            clinics::logo_asset_id.eq(asset_id),
            clinics::updated_at.eq(now),
        ))
        .execute(connection)
}

#[allow(dead_code)]
#[derive(Debug, Clone, Queryable, Selectable, serde::Serialize, serde::Deserialize)]
#[diesel(table_name = prescriptions)]
pub struct Prescription {
    pub id: String,
    pub patient_id: String,
    pub doctor_id: Option<String>,
    pub clinic_id: String,
    pub template_version_id: Option<String>,
    pub status: String,
    pub rx_number: Option<i32>,
    pub diagnosis: Option<String>,
    pub validity: Option<String>,
    pub recetario_type: String,
    pub validity_days: Option<i32>,
    pub warning_signs: Option<String>,
    pub instructions: Option<String>,
    pub signed_at: Option<String>,
    pub synced_at: Option<String>,
    pub voided_at: Option<String>,
    pub void_reason: Option<String>,
    pub client_id: String,
    pub supersedes_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
    pub issued_snapshot: Option<String>,
    pub revision: i64,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = prescriptions)]
pub struct NewPrescription<'a> {
    pub id: &'a str,
    pub patient_id: &'a str,
    pub doctor_id: Option<&'a str>,
    pub clinic_id: &'a str,
    pub template_version_id: Option<&'a str>,
    pub status: &'a str,
    pub rx_number: Option<i32>,
    pub diagnosis: Option<&'a str>,
    pub validity: Option<&'a str>,
    pub recetario_type: &'a str,
    pub validity_days: Option<i32>,
    pub warning_signs: Option<&'a str>,
    pub instructions: Option<&'a str>,
    pub signed_at: Option<&'a str>,
    pub synced_at: Option<&'a str>,
    pub voided_at: Option<&'a str>,
    pub void_reason: Option<&'a str>,
    pub client_id: &'a str,
    pub supersedes_id: Option<&'a str>,
    pub created_at: &'a str,
    pub updated_at: &'a str,
    pub created_by: Option<&'a str>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Queryable, Selectable, serde::Serialize, serde::Deserialize)]
#[diesel(table_name = prescription_items)]
pub struct PrescriptionItem {
    pub id: String,
    pub prescription_id: String,
    pub position: i32,
    pub med_name: String,
    pub dose: Option<String>,
    pub route: Option<String>,
    pub frequency: Option<String>,
    pub duration: Option<String>,
    pub quantity: Option<String>,
    pub quantity_number: Option<i32>,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = prescription_items)]
pub struct NewPrescriptionItem<'a> {
    pub id: &'a str,
    pub prescription_id: &'a str,
    pub position: i32,
    pub med_name: &'a str,
    pub dose: Option<&'a str>,
    pub route: Option<&'a str>,
    pub frequency: Option<&'a str>,
    pub duration: Option<&'a str>,
    pub quantity: Option<&'a str>,
    pub quantity_number: Option<i32>,
    pub notes: Option<&'a str>,
    pub created_at: &'a str,
    pub updated_at: &'a str,
    pub created_by: Option<&'a str>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Queryable, Selectable, serde::Serialize, serde::Deserialize)]
#[diesel(table_name = verification_codes)]
pub struct VerificationCode {
    pub id: String,
    pub prescription_id: String,
    pub code: String,
    pub code_hash: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
}

#[derive(Debug, Insertable)]
#[diesel(table_name = verification_codes)]
pub struct NewVerificationCode<'a> {
    pub id: &'a str,
    pub prescription_id: &'a str,
    pub code: &'a str,
    pub code_hash: &'a str,
    pub status: &'a str,
    pub created_at: &'a str,
    pub updated_at: &'a str,
    pub created_by: Option<&'a str>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = rx_counters)]
pub struct RxCounter {
    pub clinic_id: String,
    pub last_rx_number: i32,
}

pub fn find_prescription_by_id(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    id: &str,
) -> QueryResult<Option<Prescription>> {
    prescriptions::table
        .filter(prescriptions::clinic_id.eq(clinic_id))
        .filter(prescriptions::id.eq(id))
        .select(Prescription::as_select())
        .first(connection)
        .optional()
}

pub fn find_prescription_by_client_id(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    client_id: &str,
) -> QueryResult<Option<Prescription>> {
    prescriptions::table
        .filter(prescriptions::clinic_id.eq(clinic_id))
        .filter(prescriptions::client_id.eq(client_id))
        .select(Prescription::as_select())
        .first(connection)
        .optional()
}

#[allow(clippy::too_many_arguments)]
pub fn list_prescriptions(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    doctor_id: Option<&str>,
    issued_only: bool,
    patient_id: Option<&str>,
    status: Option<&str>,
    date: Option<&str>,
    limit: i64,
) -> QueryResult<Vec<Prescription>> {
    let mut statement = prescriptions::table
        .filter(prescriptions::clinic_id.eq(clinic_id))
        .into_boxed();
    if let Some(doctor_id) = doctor_id {
        statement = statement.filter(
            prescriptions::doctor_id
                .eq(Some(doctor_id))
                .or(prescriptions::doctor_id
                    .is_null()
                    .and(prescriptions::status.eq("draft"))),
        );
    }
    if issued_only {
        statement =
            statement.filter(prescriptions::status.eq_any(["signed", "voided", "superseded"]));
    }
    if let Some(patient_id) = patient_id {
        statement = statement.filter(prescriptions::patient_id.eq(patient_id));
    }
    if let Some(status) = status {
        statement = statement.filter(prescriptions::status.eq(status));
    }
    if let Some(date) = date {
        statement = statement.filter(prescriptions::created_at.like(format!("{date}%")));
    }
    statement
        .select(Prescription::as_select())
        .order(prescriptions::created_at.desc())
        .limit(limit)
        .load(connection)
}

pub fn insert_prescription(
    connection: &mut SqliteConnection,
    prescription: &NewPrescription<'_>,
) -> QueryResult<usize> {
    diesel::insert_into(prescriptions::table)
        .values(prescription)
        .execute(connection)
}

pub fn advance_prescription_revision(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    id: &str,
    expected_revision: i64,
    at: &str,
) -> QueryResult<usize> {
    diesel::update(
        prescriptions::table
            .filter(prescriptions::clinic_id.eq(clinic_id))
            .filter(prescriptions::id.eq(id))
            .filter(prescriptions::status.eq("draft"))
            .filter(prescriptions::revision.eq(expected_revision)),
    )
    .set((
        prescriptions::revision.eq(prescriptions::revision + 1_i64),
        prescriptions::updated_at.eq(at),
    ))
    .execute(connection)
}

pub fn find_prescription_draft_operation(
    connection: &mut SqliteConnection,
    prescription_id: &str,
    actor_id: &str,
    operation_id: &str,
) -> QueryResult<Option<(String, String)>> {
    prescription_draft_operations::table
        .filter(prescription_draft_operations::prescription_id.eq(prescription_id))
        .filter(prescription_draft_operations::actor_id.eq(actor_id))
        .filter(prescription_draft_operations::operation_id.eq(operation_id))
        .select((
            prescription_draft_operations::request_json,
            prescription_draft_operations::response_json,
        ))
        .first(connection)
        .optional()
}

pub fn insert_prescription_draft_operation(
    connection: &mut SqliteConnection,
    prescription_id: &str,
    actor_id: &str,
    operation_id: &str,
    request_json: &str,
    response_json: &str,
) -> QueryResult<usize> {
    diesel::insert_into(prescription_draft_operations::table)
        .values((
            prescription_draft_operations::prescription_id.eq(prescription_id),
            prescription_draft_operations::actor_id.eq(actor_id),
            prescription_draft_operations::operation_id.eq(operation_id),
            prescription_draft_operations::request_json.eq(request_json),
            prescription_draft_operations::response_json.eq(response_json),
        ))
        .execute(connection)
}

#[allow(clippy::too_many_arguments)]
pub fn update_prescription_draft(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    id: &str,
    diagnosis: Option<&str>,
    validity: Option<&str>,
    recetario_type: &str,
    validity_days: Option<i32>,
    warning_signs: Option<&str>,
    instructions: Option<&str>,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(
        prescriptions::table
            .filter(prescriptions::clinic_id.eq(clinic_id))
            .filter(prescriptions::id.eq(id))
            .filter(prescriptions::status.eq("draft")),
    )
    .set((
        prescriptions::diagnosis.eq(diagnosis),
        prescriptions::validity.eq(validity),
        prescriptions::recetario_type.eq(recetario_type),
        prescriptions::validity_days.eq(validity_days),
        prescriptions::warning_signs.eq(warning_signs),
        prescriptions::instructions.eq(instructions),
        prescriptions::updated_at.eq(now),
    ))
    .execute(connection)
}

pub fn mark_prescription_signed(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    id: &str,
    doctor_id: &str,
    rx_number: i32,
    signed_at: &str,
) -> QueryResult<usize> {
    diesel::update(
        prescriptions::table
            .filter(prescriptions::clinic_id.eq(clinic_id))
            .filter(prescriptions::id.eq(id))
            .filter(prescriptions::status.eq("draft")),
    )
    .set((
        prescriptions::status.eq("signed"),
        prescriptions::doctor_id.eq(Some(doctor_id)),
        prescriptions::rx_number.eq(Some(rx_number)),
        prescriptions::signed_at.eq(Some(signed_at)),
        prescriptions::updated_at.eq(signed_at),
    ))
    .execute(connection)
}

pub fn bind_issued_snapshot(
    connection: &mut SqliteConnection,
    id: &str,
    snapshot: &str,
) -> QueryResult<usize> {
    diesel::update(
        prescriptions::table
            .filter(prescriptions::id.eq(id))
            .filter(prescriptions::issued_snapshot.is_null())
            .filter(prescriptions::status.ne("draft")),
    )
    .set(prescriptions::issued_snapshot.eq(snapshot))
    .execute(connection)
}

pub fn mark_prescription_voided(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    id: &str,
    reason: &str,
    at: &str,
) -> QueryResult<usize> {
    diesel::update(
        prescriptions::table
            .filter(prescriptions::clinic_id.eq(clinic_id))
            .filter(prescriptions::id.eq(id))
            .filter(prescriptions::status.eq("signed")),
    )
    .set((
        prescriptions::status.eq("voided"),
        prescriptions::voided_at.eq(Some(at)),
        prescriptions::void_reason.eq(Some(reason)),
        prescriptions::updated_at.eq(at),
    ))
    .execute(connection)
}

pub fn mark_prescription_superseded(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    id: &str,
    at: &str,
) -> QueryResult<usize> {
    diesel::update(
        prescriptions::table
            .filter(prescriptions::clinic_id.eq(clinic_id))
            .filter(prescriptions::id.eq(id))
            .filter(prescriptions::status.eq("signed")),
    )
    .set((
        prescriptions::status.eq("superseded"),
        prescriptions::updated_at.eq(at),
    ))
    .execute(connection)
}

pub fn list_prescription_items(
    connection: &mut SqliteConnection,
    prescription_id: &str,
) -> QueryResult<Vec<PrescriptionItem>> {
    prescription_items::table
        .filter(prescription_items::prescription_id.eq(prescription_id))
        .select(PrescriptionItem::as_select())
        .order(prescription_items::position.asc())
        .load(connection)
}

pub fn find_prescription_item(
    connection: &mut SqliteConnection,
    prescription_id: &str,
    id: &str,
) -> QueryResult<Option<PrescriptionItem>> {
    prescription_items::table
        .filter(prescription_items::prescription_id.eq(prescription_id))
        .filter(prescription_items::id.eq(id))
        .select(PrescriptionItem::as_select())
        .first(connection)
        .optional()
}

pub fn insert_prescription_item(
    connection: &mut SqliteConnection,
    item: &NewPrescriptionItem<'_>,
) -> QueryResult<usize> {
    diesel::insert_into(prescription_items::table)
        .values(item)
        .execute(connection)
}

pub struct PrescriptionItemFields<'a> {
    pub position: i32,
    pub med_name: &'a str,
    pub dose: Option<&'a str>,
    pub route: Option<&'a str>,
    pub frequency: Option<&'a str>,
    pub duration: Option<&'a str>,
    pub quantity: Option<&'a str>,
    pub quantity_number: Option<i32>,
    pub notes: Option<&'a str>,
}

pub fn update_prescription_item(
    connection: &mut SqliteConnection,
    prescription_id: &str,
    id: &str,
    fields: &PrescriptionItemFields<'_>,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(
        prescription_items::table
            .filter(prescription_items::prescription_id.eq(prescription_id))
            .filter(prescription_items::id.eq(id)),
    )
    .set((
        prescription_items::position.eq(fields.position),
        prescription_items::med_name.eq(fields.med_name),
        prescription_items::dose.eq(fields.dose),
        prescription_items::route.eq(fields.route),
        prescription_items::frequency.eq(fields.frequency),
        prescription_items::duration.eq(fields.duration),
        prescription_items::quantity.eq(fields.quantity),
        prescription_items::quantity_number.eq(fields.quantity_number),
        prescription_items::notes.eq(fields.notes),
        prescription_items::updated_at.eq(now),
    ))
    .execute(connection)
}

pub fn update_prescription_item_position(
    connection: &mut SqliteConnection,
    prescription_id: &str,
    id: &str,
    position: i32,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(
        prescription_items::table
            .filter(prescription_items::prescription_id.eq(prescription_id))
            .filter(prescription_items::id.eq(id)),
    )
    .set((
        prescription_items::position.eq(position),
        prescription_items::updated_at.eq(now),
    ))
    .execute(connection)
}

pub fn delete_prescription_item(
    connection: &mut SqliteConnection,
    prescription_id: &str,
    id: &str,
) -> QueryResult<usize> {
    diesel::delete(
        prescription_items::table
            .filter(prescription_items::prescription_id.eq(prescription_id))
            .filter(prescription_items::id.eq(id)),
    )
    .execute(connection)
}

pub fn delete_prescription_items(
    connection: &mut SqliteConnection,
    prescription_id: &str,
) -> QueryResult<usize> {
    diesel::delete(
        prescription_items::table.filter(prescription_items::prescription_id.eq(prescription_id)),
    )
    .execute(connection)
}

pub fn find_verification_code_by_prescription(
    connection: &mut SqliteConnection,
    prescription_id: &str,
) -> QueryResult<Option<VerificationCode>> {
    verification_codes::table
        .filter(verification_codes::prescription_id.eq(prescription_id))
        .select(VerificationCode::as_select())
        .first(connection)
        .optional()
}

pub fn find_verification_code_by_hash(
    connection: &mut SqliteConnection,
    code_hash: &str,
) -> QueryResult<Option<VerificationCode>> {
    verification_codes::table
        .filter(verification_codes::code_hash.eq(code_hash))
        .select(VerificationCode::as_select())
        .first(connection)
        .optional()
}

pub fn find_prescription_any(
    connection: &mut SqliteConnection,
    id: &str,
) -> QueryResult<Option<Prescription>> {
    prescriptions::table
        .filter(prescriptions::id.eq(id))
        .select(Prescription::as_select())
        .first(connection)
        .optional()
}

pub fn insert_verification_code(
    connection: &mut SqliteConnection,
    code: &NewVerificationCode<'_>,
) -> QueryResult<usize> {
    diesel::insert_into(verification_codes::table)
        .values(code)
        .execute(connection)
}

pub fn set_verification_code_status(
    connection: &mut SqliteConnection,
    prescription_id: &str,
    status: &str,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(
        verification_codes::table.filter(verification_codes::prescription_id.eq(prescription_id)),
    )
    .set((
        verification_codes::status.eq(status),
        verification_codes::updated_at.eq(now),
    ))
    .execute(connection)
}

pub fn find_rx_counter(
    connection: &mut SqliteConnection,
    clinic_id: &str,
) -> QueryResult<Option<RxCounter>> {
    rx_counters::table
        .filter(rx_counters::clinic_id.eq(clinic_id))
        .select(RxCounter::as_select())
        .first(connection)
        .optional()
}

pub fn insert_rx_counter(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    last_rx_number: i32,
) -> QueryResult<usize> {
    diesel::insert_into(rx_counters::table)
        .values((
            rx_counters::clinic_id.eq(clinic_id),
            rx_counters::last_rx_number.eq(last_rx_number),
        ))
        .execute(connection)
}

pub fn set_rx_counter(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    last_rx_number: i32,
) -> QueryResult<usize> {
    diesel::update(rx_counters::table.filter(rx_counters::clinic_id.eq(clinic_id)))
        .set(rx_counters::last_rx_number.eq(last_rx_number))
        .execute(connection)
}

pub fn find_doctor_by_id(
    connection: &mut SqliteConnection,
    id: &str,
) -> QueryResult<Option<Doctor>> {
    doctors::table
        .filter(doctors::id.eq(id))
        .select(Doctor::as_select())
        .first(connection)
        .optional()
}

pub fn find_patient_any(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    id: &str,
) -> QueryResult<Option<Patient>> {
    patients::table
        .filter(patients::clinic_id.eq(clinic_id))
        .filter(patients::id.eq(id))
        .select(Patient::as_select())
        .first(connection)
        .optional()
}

pub fn set_clinic_llm_url(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    llm_url_template: Option<&str>,
    now: &str,
) -> QueryResult<usize> {
    diesel::update(clinics::table.filter(clinics::id.eq(clinic_id)))
        .set((
            clinics::llm_url_template.eq(llm_url_template),
            clinics::updated_at.eq(now),
        ))
        .execute(connection)
}

pub fn set_clinic_timezone_retention(
    connection: &mut SqliteConnection,
    clinic_id: &str,
    timezone: Option<&str>,
    retention_days: Option<i32>,
    now: &str,
) -> QueryResult<usize> {
    let mut updated = 0;
    if let Some(timezone) = timezone {
        updated += diesel::update(clinics::table.filter(clinics::id.eq(clinic_id)))
            .set((clinics::timezone.eq(timezone), clinics::updated_at.eq(now)))
            .execute(connection)?;
    }
    if let Some(retention_days) = retention_days {
        updated += diesel::update(clinics::table.filter(clinics::id.eq(clinic_id)))
            .set((
                clinics::retention_days.eq(retention_days),
                clinics::updated_at.eq(now),
            ))
            .execute(connection)?;
    }
    Ok(updated)
}
