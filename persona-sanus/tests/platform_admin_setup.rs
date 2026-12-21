#![cfg(all(feature = "server", any(target_os = "macos", target_os = "linux")))]

use diesel::{connection::SimpleConnection, prelude::*, sql_types::{BigInt, Text}};
use reqwest::{cookie::Jar, header, Client, RequestBuilder, Response};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::{
    fs,
    net::TcpListener,
    path::PathBuf,
    process::{Child, Command, Output, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

const BIN: &str = env!("CARGO_BIN_EXE_persona-sanus");
const ARM: &str = "--platform-admin-setup";
const RECOVER: &str = "--platform-admin-recover";
const SETUP: &str = "/admin/setup";
const CONFIRM: &str = "/admin/setup/confirm";
const LOGIN: &str = "/admin/login";
const VERIFY: &str = "/admin/login/verify";
const ADMIN: &str = "/admin";
const STATUS: &str = "/admin/status";
const LOGOUT: &str = "/admin/logout";
const FLOW: &str = "persona_platform_flow";
const SESSION: &str = "persona_platform_session";
const CLINICAL_SESSION: &str = "persona_session";
const EMAIL: &str = "operator82@example.invalid";
const PASSWORD: &str = "Spec82InitialSynthetic9!";
const NEW_PASSWORD: &str = "Spec82RecoveredSynthetic7!";
const CLINICAL_PASSWORD: &str = "Spec82ClinicalSynthetic8!";
const CLINIC: &str = "Synthetic Clinic 82";
const DOCTOR: &str = "Synthetic Doctor 82";
const PATIENT: &str = "Synthetic Patient 82";
const PUBLIC_ORIGIN: &str = "https://platform82.example.invalid";
const FOREIGN_ORIGIN: &str = "https://clinical82.example.invalid";

struct Server {
    child: Option<Child>,
    dir: PathBuf,
    base: String,
    port: u16,
    auth_limit: u32,
    secure: bool,
}

impl Server {
    fn new(auth_limit: u32) -> Self {
        let dir = std::env::temp_dir().join(format!("persona-platform-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let port = TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        Self { child: None, dir, base: format!("http://127.0.0.1:{port}"), port, auth_limit, secure: false }
    }

    fn configure(&self, command: &mut Command) {
        command
            .env_clear()
            .env("DATABASE_URL", format!("sqlite://{}", self.database().display()))
            .env("PERSONA_ENV", if self.secure { "production" } else { "test" })
            .env("PERSONA_WEB_ORIGINS", format!("{FOREIGN_ORIGIN},{PUBLIC_ORIGIN}"))
            .env("AUTH_RATE_LIMIT_PER_MINUTE", self.auth_limit.to_string())
            .env("IP", "127.0.0.1")
            .env("PORT", self.port.to_string())
            .current_dir(&self.dir)
            .stdin(Stdio::null());
        if self.secure {
            command.env("PUBLIC_BASE_URL", PUBLIC_ORIGIN).env("PERSONA_COOKIE_SECURE", "true");
        }
    }

    async fn restart(&mut self) {
        self.stop();
        let mut command = Command::new(BIN);
        self.configure(&mut command);
        self.child = Some(command.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
        let browser = self.browser();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(self.child.as_mut().unwrap().try_wait().unwrap().is_none(), "isolated server exited");
            if let Ok(health) = browser.get("/health").send().await {
                assert_eq!(health.status(), 200);
                assert_eq!(health.json::<Value>().await.unwrap(), json!({"ok":true,"foreign_keys":true,"journal_mode":"wal"}));
                return;
            }
            assert!(Instant::now() < deadline, "isolated server never became healthy");
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            child.kill().ok();
            child.wait().ok();
        }
    }

    fn cli(&self, flag: &str, terminal: bool) -> Output {
        let _reserved = self.child.is_none().then(|| TcpListener::bind(("127.0.0.1", self.port)).unwrap());
        let mut command = Command::new(if terminal { "/usr/bin/script" } else { BIN });
        self.configure(&mut command);
        if terminal {
            #[cfg(target_os = "macos")]
            command.args(["-q", "/dev/null", BIN, flag]);
            #[cfg(target_os = "linux")]
            command.env("SHELL", "/bin/sh").env("PERSONA_TEST_BINARY", BIN).args([
                "-q", "-e", "-c", &format!("exec \"$PERSONA_TEST_BINARY\" {flag}"), "/dev/null",
            ]);
            let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
                .spawn().expect("could not start the PTY script utility");
            let _stdin = child.stdin.take().unwrap();
            child.wait_with_output().expect("could not capture interactive installer output")
        } else {
            command.arg(flag).output().expect("could not execute installer CLI")
        }
    }

    fn rejected_cli(&self, flag: &str, terminal: bool) {
        let output = self.cli(flag, terminal);
        assert!(!output.status.success(), "installer unexpectedly succeeded: {flag}");
        for stream in [&output.stdout, &output.stderr] {
            let output = String::from_utf8_lossy(stream);
            assert!(!output.contains("Código:") && !output.split(|c: char| !c.is_ascii_hexdigit()).any(|word| word.len() >= 64), "installer disclosed a code on failure");
        }
    }

    fn issue(&self, flag: &str, kind: &str) -> String {
        let issued = now();
        let output = self.cli(flag, true);
        assert!(output.status.success(), "interactive installer failed: {flag}");
        let stdout = std::str::from_utf8(&output.stdout).expect("installer output was not UTF-8");
        let mut lines = stdout.lines();
        let code = lines.next().and_then(|line| line.strip_prefix("Código: ")).expect("installer did not print a code line");
        assert!(lines.next().is_none() && output.stderr.is_empty(), "installer printed extra output");
        assert!(code.len() == 64 && code.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)), "installer code was not 256-bit lowercase hex");
        let mut db = self.db();
        let digest = hex::encode(Sha256::digest(code));
        let expiry = diesel::sql_query("SELECT expires_at AS value FROM platform_codes WHERE token_hash = ? AND kind = ?")
            .bind::<Text, _>(digest).bind::<Text, _>(kind).get_result::<Number>(&mut db)
            .expect("the installer did not persist the code digest").value;
        assert!((issued + 900..=now() + 900).contains(&expiry), "installer code did not have a 15-minute lifetime");
        assert_eq!(number(self, "SELECT COUNT(*) AS value FROM platform_codes"), 1);
        code.to_owned()
    }

    fn database(&self) -> PathBuf {
        self.dir.join("server.db")
    }

    fn db(&self) -> SqliteConnection {
        let mut db = SqliteConnection::establish(self.database().to_str().unwrap()).unwrap();
        db.batch_execute("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000").unwrap();
        db
    }

    fn browser(&self) -> Browser {
        Browser {
            client: Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none())
                .cookie_provider(Arc::new(Jar::default())).timeout(Duration::from_secs(5)).build().unwrap(),
            base: self.base.clone(),
            origin: if self.secure { PUBLIC_ORIGIN.to_owned() } else { self.base.clone() },
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
        fs::remove_dir_all(&self.dir).ok();
    }
}

struct Browser {
    client: Client,
    base: String,
    origin: String,
}

impl Browser {
    fn get(&self, path: &str) -> RequestBuilder {
        self.client.get(format!("{}{path}", self.base))
    }

    fn form(&self, path: &str, fields: &[(&str, &str)]) -> RequestBuilder {
        self.client.post(format!("{}{path}", self.base)).form(fields)
    }

    async fn admin(&self, path: &str, status: u16) -> Response {
        expect_status(send(self.get(path)).await, path, status)
    }

    async fn post(&self, path: &str, fields: &[(&str, &str)], status: u16) -> Response {
        expect_status(send(self.form(path, fields).header(header::ORIGIN, &self.origin)).await, path, status)
    }

    async fn json(&self, path: &str, body: Value, status: u16) -> Response {
        expect_status(send(self.client.post(format!("{}{path}", self.base)).json(&body)).await, path, status)
    }
}

async fn send(request: RequestBuilder) -> Response {
    request.send().await.expect("isolated HTTP request failed")
}

fn no_store(response: &Response) {
    assert_eq!(response.headers().get(header::CACHE_CONTROL).and_then(|value| value.to_str().ok()), Some("no-store"));
}

fn expect_status(response: Response, path: &str, status: u16) -> Response {
    assert_eq!(response.status(), status, "{path}");
    if path.starts_with(ADMIN) {
        no_store(&response);
    }
    response
}

fn location(response: &Response, path: &str) {
    assert_eq!(response.headers().get(header::LOCATION).and_then(|value| value.to_str().ok()), Some(path));
}

fn set_cookie<'a>(response: &'a Response, name: &str) -> Option<(&'a str, &'a str)> {
    response.headers().get_all(header::SET_COOKIE).iter().find_map(|value| {
        let (pair, attributes) = value.to_str().ok()?.split_once(';')?;
        let (key, token) = pair.split_once('=')?;
        (key == name).then_some((token, attributes))
    })
}

fn platform_cookie(response: &Response, name: &str, secure: bool, max_age: Option<u32>) -> String {
    let (token, attributes) = set_cookie(response, name).expect("missing platform cookie");
    let has = |flag| attributes.split(';').any(|attribute| attribute.trim().eq_ignore_ascii_case(flag));
    assert!(has("Path=/admin") && has("HttpOnly") && has("SameSite=Strict"), "unsafe platform cookie scope");
    assert_eq!(has("Secure"), secure);
    assert!(!attributes.split(';').any(|attribute| attribute.trim().to_ascii_lowercase().starts_with("domain=")));
    if let Some(seconds) = max_age {
        assert!(has(&format!("Max-Age={seconds}")), "wrong platform cookie lifetime");
    }
    if max_age != Some(0) {
        assert!(!token.is_empty(), "empty platform cookie");
    }
    token.to_owned()
}

fn no_platform_session(response: &Response) {
    assert!(set_cookie(response, SESSION).is_none_or(|(token, _)| token.is_empty()), "response issued a platform session");
}

fn cookie(name: &str, token: &str) -> String {
    format!("{name}={token}")
}

async fn denied(browser: &Browser) {
    location(&browser.admin(ADMIN, 303).await, LOGIN);
    browser.admin(STATUS, 401).await;
}

async fn denied_token(browser: &Browser, token: &str) {
    let response = send(browser.get(ADMIN).header(header::COOKIE, cookie(SESSION, token))).await;
    location(&expect_status(response, ADMIN, 303), LOGIN);
    expect_status(send(browser.get(STATUS).header(header::COOKIE, cookie(SESSION, token))).await, STATUS, 401);
}

async fn setup_page(browser: &Browser, armed: bool) {
    let body = browser.admin(SETUP, 200).await.text().await.unwrap();
    assert_eq!(body.contains("name=\"code\""), armed, "wrong setup gate state");
}

async fn enroll(browser: &Browser, code: &str) -> String {
    let response = browser.post(SETUP, &[("code", code)], 200).await;
    no_platform_session(&response);
    platform_cookie(&response, FLOW, false, None);
    let body = response.text().await.unwrap();
    assert!(!body.contains(code), "enrollment echoed the installer code");
    body.split_once("<code id=\"platform-secret\">").and_then(|(_, rest)| rest.split_once("</code>"))
        .expect("missing manual authenticator key").0.to_owned()
}

async fn begin_login(browser: &Browser, password: &str, status: u16, secure: bool) -> Option<String> {
    let response = browser.post(LOGIN, &[("email", EMAIL), ("password", password)], status).await;
    no_platform_session(&response);
    (status == 200).then(|| platform_cookie(&response, FLOW, secure, None))
}

async fn login(browser: &Browser, password: &str, secret: &str, secure: bool) -> String {
    let flow = begin_login(browser, password, 200, secure).await.unwrap();
    let code = totp(secret, step());
    let mut request = browser.form(VERIFY, &[("code", &code)]).header(header::ORIGIN, &browser.origin);
    if secure {
        request = request.header(header::COOKIE, cookie(FLOW, &flow));
    }
    let response = expect_status(send(request).await, VERIFY, 303);
    location(&response, ADMIN);
    platform_cookie(&response, FLOW, secure, Some(0));
    platform_cookie(&response, SESSION, secure, Some(28_800))
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn step() -> i64 {
    now() / 30
}

fn totp(secret: &str, counter: i64) -> String {
    totp_with::<Sha1>(secret, counter)
}

fn totp_with<H: Digest>(secret: &str, counter: i64) -> String {
    let mut key = [0u8; 64];
    let mut bits = 0u16;
    let mut remaining = 0;
    let mut length = 0;
    for digit in secret.bytes().take_while(|&digit| digit != b'=') {
        let value = match digit {
            b'A'..=b'Z' => digit - b'A',
            b'2'..=b'7' => digit - b'2' + 26,
            _ => panic!("invalid Base32 enrollment secret"),
        };
        bits = (bits << 5) | u16::from(value);
        remaining += 5;
        if remaining >= 8 {
            remaining -= 8;
            key[length] = (bits >> remaining) as u8;
            length += 1;
        }
    }
    assert!(length >= 16, "authenticator key had less than 128 bits");
    let mut inner = H::new();
    inner.update(key.map(|byte| byte ^ 0x36));
    inner.update(counter.to_be_bytes());
    let mut outer = H::new();
    outer.update(key.map(|byte| byte ^ 0x5c));
    outer.update(inner.finalize());
    let digest = outer.finalize();
    let offset = usize::from(digest[digest.len() - 1] & 15);
    let code = u32::from_be_bytes(digest[offset..offset + 4].try_into().unwrap()) & 0x7fff_ffff;
    format!("{:06}", code % 1_000_000)
}

fn nearby_totps(secret: &str, counter: i64) -> Vec<String> {
    (counter - 2..=counter + 2)
        .flat_map(|step| [totp(secret, step), totp_with::<Sha256>(secret, step)])
        .collect()
}

fn wrong_totp(secret: &str) -> String {
    let nearby = nearby_totps(secret, step());
    (0..).map(|code| format!("{code:06}")).find(|code| !nearby.contains(code)).unwrap()
}

#[derive(QueryableByName)]
struct Number {
    #[diesel(sql_type = BigInt)]
    value: i64,
}

#[derive(QueryableByName)]
struct StringValue {
    #[diesel(sql_type = Text)]
    value: String,
}

fn number(server: &Server, sql: &str) -> i64 {
    diesel::sql_query(sql).get_result::<Number>(&mut server.db()).unwrap().value
}

fn strings(server: &Server, sql: &str) -> Vec<String> {
    diesel::sql_query(sql).load::<StringValue>(&mut server.db()).unwrap().into_iter().map(|row| row.value).collect()
}

fn sql(server: &Server, sql: &str) {
    server.db().batch_execute(sql).unwrap();
}

fn no_accounts_or_sessions(server: &Server) {
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_admins"), 0);
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_sessions"), 0);
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_audit WHERE action = 'setup_completed'"), 0);
}

fn allow_same_clock_step(server: &Server) {
    sql(server, "UPDATE platform_admins SET last_step = MIN(last_step, unixepoch() / 30) - 1");
}

async fn register(server: &Server, kind: &str, email: &str, name: &str, fields: Value) -> (Browser, String) {
    let browser = server.browser();
    let mut body = json!({"kind":kind,"name":name,"email":email,"password":CLINICAL_PASSWORD,"phone":"+59325550100"});
    body.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    let response = browser.json("/api/auth/sign-up", body, 201).await;
    let (token, _) = set_cookie(&response, CLINICAL_SESSION).expect("missing clinical session cookie");
    (browser, token.to_owned())
}

async fn setup(server: &mut Server) -> (String, Vec<String>) {
    server.rejected_cli(ARM, true);
    server.restart().await;
    let anonymous = server.browser();
    setup_page(&anonymous, false).await;
    anonymous.post(SETUP, &[("code", &"0".repeat(64))], 401).await;
    denied(&anonymous).await;
    server.rejected_cli(RECOVER, true);
    server.rejected_cli(ARM, false);

    let (clinic, _) = register(server, "clinic", EMAIL, CLINIC, json!({"clinic_legal_name":CLINIC,"clinic_id":CLINIC,"address":"Quito"})).await;
    setup_page(&clinic, false).await;
    clinic.post(SETUP, &[("code", &"0".repeat(64))], 401).await;
    denied(&clinic).await;
    no_accounts_or_sessions(server);
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_codes"), 0);

    let expired = server.issue(ARM, "setup");
    let expiry = number(server, "SELECT expires_at AS value FROM platform_codes");
    server.restart().await;
    assert_eq!(number(server, "SELECT expires_at AS value FROM platform_codes"), expiry);
    setup_page(&anonymous, true).await;
    no_platform_session(&anonymous.post(SETUP, &[], 401).await);
    no_platform_session(&anonymous.post(SETUP, &[("code", &"0".repeat(64))], 401).await);
    let expired_browser = server.browser();
    let expired_secret = enroll(&expired_browser, &expired).await;
    sql(server, "UPDATE platform_codes SET expires_at = unixepoch() - 1");
    anonymous.post(SETUP, &[("code", &expired)], 401).await;
    expired_browser.post(CONFIRM, &[("email", EMAIL), ("password", PASSWORD), ("code", &totp(&expired_secret, step()))], 401).await;

    let rotated = server.issue(ARM, "setup");
    let rotated_browser = server.browser();
    let rotated_secret = enroll(&rotated_browser, &rotated).await;
    let winning = server.issue(ARM, "setup");
    assert!(rotated != winning, "setup reissue reused a code");
    anonymous.post(SETUP, &[("code", &rotated)], 401).await;
    rotated_browser.post(CONFIRM, &[("email", EMAIL), ("password", PASSWORD), ("code", &totp(&rotated_secret, step()))], 401).await;
    no_accounts_or_sessions(server);
    for origin in [None, Some(FOREIGN_ORIGIN)] {
        let mut request = anonymous.form(SETUP, &[("code", &winning)]);
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin).header("x-forwarded-host", "clinical82.example.invalid").header("x-forwarded-proto", "https");
        }
        expect_status(send(request).await, SETUP, 403);
    }
    let first = server.browser();
    let first_secret = enroll(&first, &winning).await;
    denied(&first).await;
    begin_login(&anonymous, PASSWORD, 401, false).await;
    let factor = totp(&first_secret, step());
    anonymous.post(CONFIRM, &[("email", EMAIL), ("password", PASSWORD), ("code", &factor)], 401).await;
    first.post(CONFIRM, &[("email", "not-an-email"), ("password", PASSWORD), ("code", &factor)], 400).await;
    first.post(CONFIRM, &[("email", EMAIL), ("password", PASSWORD), ("code", &wrong_totp(&first_secret))], 401).await;
    no_accounts_or_sessions(server);

    let contender = server.browser();
    let secret = enroll(&contender, &winning).await;
    let factor = totp(&secret, step());
    let fields = [("email", EMAIL), ("password", PASSWORD), ("code", factor.as_str())];
    expect_status(send(contender.form(CONFIRM, &fields).header(header::ORIGIN, FOREIGN_ORIGIN)).await, CONFIRM, 403);
    sql(server, "CREATE TRIGGER reject_platform_completion BEFORE INSERT ON platform_audit WHEN NEW.action = 'setup_completed' BEGIN SELECT RAISE(ABORT, 'synthetic completion fault'); END");
    let fault = send(contender.form(CONFIRM, &fields).header(header::ORIGIN, &contender.origin)).await;
    assert!(fault.status().is_server_error(), "audit write failure did not fail enrollment closed");
    no_store(&fault);
    no_platform_session(&fault);
    no_accounts_or_sessions(server);
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_codes"), 1);
    sql(server, "DROP TRIGGER reject_platform_completion");

    let rival = server.browser();
    let rival_secret = enroll(&rival, &winning).await;
    let counter = step();
    let factor = totp(&secret, counter);
    let rival_factor = totp(&rival_secret, counter);
    let complete = |browser: &Browser, factor: &str| {
        send(browser.form(CONFIRM, &[("email", EMAIL), ("password", PASSWORD), ("code", factor)])
            .header(header::ORIGIN, &browser.origin))
    };
    let (one, two) = tokio::join!(complete(&contender, &factor), complete(&rival, &rival_factor));
    let mut statuses = [one.status().as_u16(), two.status().as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [303, 401], "concurrent setup confirmations did not have exactly one winner");
    for response in [&one, &two] {
        no_store(response);
        no_platform_session(response);
        if response.status() == 303 {
            location(response, LOGIN);
        }
    }
    let (winner, secret, factor, losing_secret) = if one.status() == 303 {
        (&contender, secret, factor, rival_secret)
    } else {
        (&rival, rival_secret, rival_factor, secret)
    };
    denied(&contender).await;
    denied(&rival).await;
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_audit WHERE action = 'setup_completed'"), 1);
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_admins"), 1);
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_sessions"), 0);

    let replay = server.browser();
    begin_login(&replay, PASSWORD, 200, false).await;
    no_platform_session(&replay.post(VERIFY, &[("code", &factor)], 401).await);
    denied(&replay).await;
    server.restart().await;
    setup_page(&anonymous, false).await;
    server.rejected_cli(ARM, true);
    anonymous.post(SETUP, &[("code", &winning)], 401).await;
    expect_status(complete(winner, &factor).await, CONFIRM, 401);
    (secret, vec![expired, rotated, winning, expired_secret, rotated_secret, first_secret, losing_secret])
}

async fn login_and_isolation(server: &Server, secret: &str) -> Vec<String> {
    let stranger = server.browser();
    stranger.admin(LOGIN, 200).await;
    begin_login(&stranger, CLINICAL_PASSWORD, 401, false).await;
    no_platform_session(&stranger.post(VERIFY, &[("code", &totp(secret, step()))], 401).await);
    let login_fields = [("email", EMAIL), ("password", PASSWORD)];
    expect_status(send(stranger.form(LOGIN, &login_fields)).await, LOGIN, 403);
    expect_status(send(stranger.form(LOGIN, &login_fields).header(header::ORIGIN, FOREIGN_ORIGIN)).await, LOGIN, 403);

    let missing = server.browser();
    begin_login(&missing, PASSWORD, 200, false).await;
    denied(&missing).await;
    no_platform_session(&missing.post(VERIFY, &[], 401).await);
    let wrong = server.browser();
    begin_login(&wrong, PASSWORD, 200, false).await;
    no_platform_session(&wrong.post(VERIFY, &[("code", &wrong_totp(secret))], 401).await);
    denied(&wrong).await;

    allow_same_clock_step(server);
    begin_login(&wrong, PASSWORD, 200, false).await;
    expect_status(send(wrong.form(VERIFY, &[("code", &totp(secret, step()))]).header(header::ORIGIN, FOREIGN_ORIGIN)).await, VERIFY, 403);
    denied(&wrong).await;
    let platform = server.browser();
    let token = login(&platform, PASSWORD, secret, false).await;
    let replay = server.browser();
    begin_login(&replay, PASSWORD, 200, false).await;
    let last_step = number(server, "SELECT last_step AS value FROM platform_admins");
    no_platform_session(&replay.post(VERIFY, &[("code", &totp(secret, last_step))], 401).await);
    denied(&replay).await;

    let dashboard = platform.admin(ADMIN, 200).await.text().await.unwrap();
    assert!(dashboard.contains(EMAIL) && dashboard.contains("Disponible") && dashboard.contains("Cerrar sesión"), "platform dashboard omitted account, database health or logout");
    for private in [CLINIC, DOCTOR, PATIENT, PASSWORD, secret, &token] {
        assert!(!dashboard.contains(private), "platform dashboard disclosed clinical or authentication data");
    }
    sql(server, "UPDATE platform_sessions SET last_seen_at = unixepoch() - 1200");
    let last_seen = number(server, "SELECT last_seen_at AS value FROM platform_sessions");
    platform.admin(STATUS, 204).await;
    assert_eq!(number(server, "SELECT last_seen_at AS value FROM platform_sessions"), last_seen, "background status kept the session alive");
    sql(server, "ALTER TABLE platform_sessions RENAME TO platform_sessions_fault");
    let unavailable = platform.admin(ADMIN, 503).await.text().await.unwrap();
    assert!(!unavailable.contains(EMAIL) && !unavailable.contains("Cerrar sesión"), "database failure rendered authenticated content");
    platform.admin(STATUS, 503).await;
    sql(server, "ALTER TABLE platform_sessions_fault RENAME TO platform_sessions");
    platform.admin(ADMIN, 200).await;
    assert!(number(server, "SELECT last_seen_at AS value FROM platform_sessions") > last_seen, "dashboard did not renew idle activity");

    let clinic = server.browser();
    let signed_in = clinic.json("/api/auth/sign-in/email", json!({"email":EMAIL,"password":CLINICAL_PASSWORD}), 200).await;
    let (clinic_token, _) = set_cookie(&signed_in, CLINICAL_SESSION).expect("clinic login did not establish a session");
    expect_status(send(clinic.get("/api/clinic/export")).await, "/api/clinic/export", 200);
    let (doctor, doctor_token) = register(server, "solo_doctor", "doctor82@example.invalid", DOCTOR, json!({"cedula":"0000000002","medical_license_number":"SYNTHETIC-82","specialty":"Medicina familiar"})).await;
    expect_status(send(doctor.get("/api/patients")).await, "/api/patients", 200);
    let (patient, patient_token) = register(server, "patient", "patient82@example.invalid", PATIENT, json!({"cedula":"0000000001","birth_date":"2000-02-29"})).await;
    expect_status(send(patient.get("/api/portal/prescriptions")).await, "/api/portal/prescriptions", 200);
    expect_status(send(clinic.get("/api/sync/state")).await, "/api/sync/state", 200);
    for (other, clinical_token) in [(&clinic, clinic_token), (&doctor, &doctor_token), (&patient, &patient_token)] {
        denied(other).await;
        denied_token(&stranger, clinical_token).await;
        expect_status(send(stranger.get(STATUS).bearer_auth(clinical_token)).await, STATUS, 401);
    }
    expect_status(send(stranger.get(STATUS).bearer_auth(&token)).await, STATUS, 401);
    stranger.json("/api/auth/sign-in/email", json!({"email":EMAIL,"password":PASSWORD}), 401).await;
    for path in ["/api/patients", "/api/portal/prescriptions", "/api/sync/state", "/api/clinic/export"] {
        expect_status(send(platform.get(path)).await, path, 401);
        expect_status(send(stranger.get(path).header(header::COOKIE, cookie(SESSION, &token))).await, path, 401);
        expect_status(send(stranger.get(path).header(header::COOKIE, cookie(CLINICAL_SESSION, &token))).await, path, 401);
        expect_status(send(stranger.get(path).bearer_auth(&token)).await, path, 401);
    }

    expect_status(send(platform.form(LOGOUT, &[]).header(header::ORIGIN, FOREIGN_ORIGIN)).await, LOGOUT, 403);
    platform.admin(STATUS, 204).await;
    let logout = platform.post(LOGOUT, &[], 303).await;
    location(&logout, LOGIN);
    platform_cookie(&logout, SESSION, false, Some(0));
    denied(&platform).await;
    denied_token(&stranger, &token).await;
    let mut tokens = vec![token];
    for (almost_expired, expired) in [
        ("UPDATE platform_sessions SET last_seen_at = unixepoch() - 1740", "UPDATE platform_sessions SET last_seen_at = unixepoch() - 1800"),
        ("UPDATE platform_sessions SET created_at = unixepoch() - 28740", "UPDATE platform_sessions SET created_at = unixepoch() - 28800"),
    ] {
        allow_same_clock_step(server);
        let browser = server.browser();
        let token = login(&browser, PASSWORD, secret, false).await;
        sql(server, almost_expired);
        browser.admin(STATUS, 204).await;
        sql(server, expired);
        denied(&browser).await;
        denied_token(&stranger, &token).await;
        tokens.push(token);
    }
    tokens
}

async fn recovery(server: &mut Server, previous: &str) -> Vec<String> {
    let before = strings(server, "SELECT CAST(id AS TEXT) AS value FROM platform_admins");
    allow_same_clock_step(server);
    let current = server.browser();
    let token = login(&current, PASSWORD, previous, false).await;
    let pending = server.browser();
    begin_login(&pending, PASSWORD, 200, false).await;
    server.rejected_cli(RECOVER, false);
    current.admin(STATUS, 204).await;

    let expired = server.issue(RECOVER, "recovery");
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_sessions"), 0);
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_challenges"), 0);
    let anonymous = server.browser();
    denied_token(&anonymous, &token).await;
    pending.post(VERIFY, &[("code", &totp(previous, step()))], 401).await;
    begin_login(&anonymous, PASSWORD, 401, false).await;
    sql(server, "UPDATE platform_codes SET expires_at = unixepoch() - 1");
    server.restart().await;
    anonymous.post(SETUP, &[("code", &expired)], 401).await;
    begin_login(&anonymous, PASSWORD, 401, false).await;

    let rotated = server.issue(RECOVER, "recovery");
    let stale = server.browser();
    let stale_secret = enroll(&stale, &rotated).await;
    let replacement = server.issue(RECOVER, "recovery");
    assert!(rotated != replacement, "recovery reissue reused a code");
    anonymous.post(SETUP, &[("code", &rotated)], 401).await;
    stale.post(CONFIRM, &[("password", NEW_PASSWORD), ("code", &totp(&stale_secret, step()))], 401).await;
    let replacement_browser = server.browser();
    let secret = enroll(&replacement_browser, &replacement).await;
    assert!(secret != previous, "recovery did not replace the authenticator key");
    denied(&replacement_browser).await;
    let recovered = replacement_browser.post(CONFIRM, &[("password", NEW_PASSWORD), ("code", &totp(&secret, step()))], 303).await;
    location(&recovered, LOGIN);
    no_platform_session(&recovered);
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_sessions"), 0);
    assert!(strings(server, "SELECT CAST(id AS TEXT) AS value FROM platform_admins") == before, "recovery changed platform identity");
    assert!(strings(server, "SELECT email AS value FROM platform_admins") == [EMAIL], "recovery changed platform email");
    server.rejected_cli(ARM, true);
    setup_page(&anonymous, false).await;
    anonymous.post(SETUP, &[("code", &replacement)], 401).await;
    begin_login(&anonymous, PASSWORD, 401, false).await;
    denied(&replacement_browser).await;

    allow_same_clock_step(server);
    let old_factor = server.browser();
    begin_login(&old_factor, NEW_PASSWORD, 200, false).await;
    let counter = step();
    let new_codes = nearby_totps(&secret, counter);
    let old_code = (counter..=counter + 1).map(|counter| totp(previous, counter)).find(|code| !new_codes.contains(code)).unwrap();
    old_factor.post(VERIFY, &[("code", &old_code)], 401).await;
    denied(&old_factor).await;

    server.secure = true;
    server.restart().await;
    allow_same_clock_step(server);
    let production = server.browser();
    expect_status(send(production.form(LOGIN, &[("email", EMAIL), ("password", NEW_PASSWORD)]).header(header::ORIGIN, &server.base)).await, LOGIN, 403);
    let new_token = login(&production, NEW_PASSWORD, &secret, true).await;
    expect_status(send(production.get(ADMIN).header(header::COOKIE, cookie(SESSION, &new_token))).await, ADMIN, 200);
    vec![expired, rotated, replacement, stale_secret, secret, token, new_token]
}

fn audit(server: &Server, credentials: &[String]) {
    let expected = [
        "setup_activated", "setup_activated", "setup_activated", "setup_completed",
        "login_succeeded", "login_succeeded", "login_succeeded", "login_succeeded",
        "recovery_activated", "recovery_activated", "recovery_activated", "recovery_completed", "login_succeeded",
    ];
    assert_eq!(strings(server, "SELECT action AS value FROM platform_audit ORDER BY rowid"), expected);
    assert_eq!(strings(server, "SELECT name AS value FROM pragma_table_info('platform_audit') ORDER BY name"), ["action", "actor_id", "at", "id"]);
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_audit WHERE action <> 'setup_activated' AND actor_id = (SELECT id FROM platform_admins)"), 10);
    assert_eq!(number(server, "SELECT COUNT(*) AS value FROM platform_audit WHERE at IS NULL OR CAST(at AS TEXT) = ''"), 0);
    let audit = strings(server, "SELECT group_concat(id || ':' || action || ':' || coalesce(actor_id, '') || ':' || at) AS value FROM platform_audit").join("");
    for sensitive in [PASSWORD, NEW_PASSWORD, CLINICAL_PASSWORD, CLINIC, DOCTOR, PATIENT, EMAIL].into_iter().chain(credentials.iter().map(String::as_str)) {
        assert!(!audit.contains(sensitive), "platform audit contained sensitive authentication or clinic data");
    }
    for mutation in [
        "UPDATE platform_audit SET at = '2030-01-01T00:00:00Z'",
        "DELETE FROM platform_audit",
        "INSERT OR REPLACE INTO platform_audit (id, action, actor_id, at) SELECT id, action, actor_id, '2030-01-01T00:00:00Z' FROM platform_audit LIMIT 1",
    ] {
        assert!(server.db().batch_execute(mutation).is_err(), "platform audit was mutable");
    }
}

#[tokio::test]
async fn platform_admin_setup_login_isolation_and_recovery() {
    let mut server = Server::new(180);
    let (secret, mut credentials) = setup(&mut server).await;
    credentials.extend(login_and_isolation(&server, &secret).await);
    credentials.extend(recovery(&mut server, &secret).await);
    credentials.push(secret);
    audit(&server, &credentials);
}

#[tokio::test]
async fn platform_auth_throttles_setup_recovery_and_login() {
    let mut server = Server::new(2);
    server.restart().await;
    let browser = server.browser();
    for spoofed_ip in ["198.51.100.1", "198.51.100.2"] {
        let request = browser.form(SETUP, &[("code", &"0".repeat(64))]).header(header::ORIGIN, &browser.origin)
            .header("X-Forwarded-For", spoofed_ip);
        expect_status(send(request).await, SETUP, 401);
    }
    let issued = server.issue(ARM, "setup");
    no_platform_session(&browser.post(SETUP, &[("code", &issued)], 429).await);
    no_platform_session(&browser.post(LOGIN, &[("email", EMAIL), ("password", PASSWORD)], 429).await);
    no_accounts_or_sessions(&server);

    server.restart().await;
    let secret = enroll(&browser, &issued).await;
    browser.post(CONFIRM, &[("email", EMAIL), ("password", PASSWORD), ("code", &totp(&secret, step()))], 303).await;
    let recovered = server.issue(RECOVER, "recovery");
    no_platform_session(&browser.post(SETUP, &[("code", &recovered)], 429).await);
    server.restart().await;
    enroll(&browser, &recovered).await;
}
