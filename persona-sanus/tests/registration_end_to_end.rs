#![cfg(feature = "server")]

use reqwest::{cookie::Jar, Client, Method, Response};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

const PASSWORD: &str = "Spec78Synthetic9!";
const DOCTOR_EMAIL: &str = "doctor78@example.invalid";
const SIGN_IN: &str = "/api/auth/sign-in/email";
const SESSION: &str = "/api/auth/get-session";
const ME: &str = "/api/me";
const INVITATIONS: &str = "/api/doctor-invitations";

struct Server {
    child: Option<Child>,
    dir: PathBuf,
    base: String,
    port: u16,
}

impl Server {
    async fn start() -> Self {
        Self::start_with_db(|_| {}).await
    }

    async fn start_with_db(seed: impl FnOnce(&Path)) -> Self {
        let dir =
            std::env::temp_dir().join(format!("persona-registration-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let port = TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut server = Self {
            child: None,
            dir,
            base: format!("http://127.0.0.1:{port}"),
            port,
        };
        seed(&server.dir.join("server.db"));
        server.restart().await;
        server
    }

    async fn restart(&mut self) {
        assert!(self.child.is_none());
        let database = self.dir.join("server.db");
        let mut command = Command::new(env!("CARGO_BIN_EXE_persona-sanus"));
        command
            .env_clear()
            .env("DATABASE_URL", format!("sqlite://{}", database.display()))
            .env("PERSONA_ENV", "test")
            .env("IP", "127.0.0.1")
            .env("PORT", self.port.to_string())
            .current_dir(&self.dir)
            .stdout(Stdio::null());
        if let Some(system_root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", system_root);
        }
        self.child = Some(command.spawn().unwrap());
        let api = self.client();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(
                self.child.as_mut().unwrap().try_wait().unwrap().is_none(),
                "isolated server exited before becoming healthy"
            );
            if let Ok(response) = api.client.get(format!("{}/health", api.base)).send().await {
                assert_eq!(response.status(), 200);
                let health = response.json::<Value>().await.unwrap();
                assert_eq!(
                    health,
                    json!({"ok":true,"foreign_keys":true,"journal_mode":"wal"})
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "isolated server never became healthy"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn client(&self) -> Api {
        Api::new(self, None)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

struct Api {
    client: Client,
    base: String,
}

impl Api {
    fn new(server: &Server, token: Option<&str>) -> Self {
        let jar = Arc::new(Jar::default());
        if let Some(token) = token {
            jar.add_cookie_str(
                &format!("persona_session={token}; Path=/"),
                &server.base.parse().unwrap(),
            );
        }
        Self {
            client: Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .cookie_provider(jar)
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap(),
            base: server.base.clone(),
        }
    }

    fn with_token(server: &Server, token: &str) -> Self {
        Self::new(server, Some(token))
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        status: u16,
    ) -> Response {
        let mut request = self
            .client
            .request(method.clone(), format!("{}{path}", self.base));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), status, "{method} {path}");
        response
    }

    async fn get(&self, path: &str, status: u16) -> Value {
        self.request(Method::GET, path, None, status)
            .await
            .json()
            .await
            .unwrap()
    }

    async fn post(&self, path: &str, body: Value, status: u16) -> Value {
        self.request(Method::POST, path, Some(body), status)
            .await
            .json()
            .await
            .unwrap()
    }
}

async fn register(server: &Server, kind: &str, email: &str, name: &str) -> Api {
    let api = server.client();
    let mut body =
        json!({"kind":kind,"name":name,"email":email,"password":PASSWORD,"phone":"+59325550100"});
    let fields = match kind {
        "patient" => json!({"cedula":"0000000001","birth_date":"2000-02-29"}),
        "solo_doctor" => {
            json!({"cedula":"0000000002","medical_license_number":"SYNTHETIC-78","specialty":"Medicina familiar"})
        }
        "clinic" => json!({"clinic_legal_name":name,"clinic_id":name,"address":"Quito"}),
        _ => unreachable!(),
    };
    body.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    let registered = api.post("/api/auth/sign-up", body, 201).await;
    assert_eq!(registered["kind"], kind);
    assert_eq!(registered["mfa_enrollment_optional"], true);
    assert_eq!(
        api.get(SESSION, 200).await["session"]["assurance"],
        "password_only"
    );
    api
}

async fn select(api: &Api, practice: &str, status: u16) -> Value {
    api.post(
        "/api/practices/select",
        json!({"clinicId":practice}),
        status,
    )
    .await
}

fn totp(secret: &str, counter: i64) -> String {
    let mut key = [0u8; 64];
    let mut bits = 0u16;
    let mut remaining = 0;
    let mut length = 0;
    for digit in secret.bytes().take_while(|&digit| digit != b'=') {
        let value = match digit {
            b'A'..=b'Z' => digit - b'A',
            b'2'..=b'7' => digit - b'2' + 26,
            _ => panic!("invalid base32 enrollment secret"),
        };
        bits = (bits << 5) | u16::from(value);
        remaining += 5;
        if remaining >= 8 {
            remaining -= 8;
            key[length] = (bits >> remaining) as u8;
            length += 1;
        }
    }
    let mut inner = Sha1::new();
    inner.update(key.map(|byte| byte ^ 0x36));
    inner.update(counter.to_be_bytes());
    let mut outer = Sha1::new();
    outer.update(key.map(|byte| byte ^ 0x5c));
    outer.update(inner.finalize());
    let digest = outer.finalize();
    let offset = usize::from(digest[19] & 15);
    let code = u32::from_be_bytes(digest[offset..offset + 4].try_into().unwrap()) & 0x7fff_ffff;
    format!("{:06}", code % 1_000_000)
}

async fn exercise_mfa(server: &Server, doctor: &Api) {
    let credentials = json!({"email":DOCTOR_EMAIL,"password":PASSWORD});
    doctor.post("/api/auth/sign-out", json!({}), 200).await;
    assert_eq!(
        doctor.post(SIGN_IN, credentials.clone(), 200).await["session"]["assurance"],
        "password_only"
    );
    assert_eq!(
        doctor.get("/api/auth/mfa/status", 200).await["enabled"],
        false
    );
    let enroll = doctor
        .post("/api/auth/mfa/enroll", json!({"password":PASSWORD}), 200)
        .await;
    let secret = enroll["secret"]
        .as_str()
        .expect("missing enrollment secret");
    let mut now = chrono::Utc::now().timestamp();
    if now % 30 >= 27 {
        tokio::time::sleep(Duration::from_secs((30 - now % 30) as u64)).await;
        now = chrono::Utc::now().timestamp();
    }
    let confirmed = doctor
        .post(
            "/api/auth/mfa/confirm",
            json!({
                "ticket":enroll["ticket"], "code":totp(secret, now / 30 - 1),
            }),
            200,
        )
        .await;
    let recovery = confirmed["recoveryCodes"].as_array().unwrap();
    assert_eq!(recovery.len(), 10);
    assert_eq!(
        doctor.get(SESSION, 200).await["session"]["assurance"],
        "mfa_verified"
    );
    let challenge_client = server.client();
    let challenge = challenge_client
        .post(SIGN_IN, credentials.clone(), 200)
        .await;
    assert_eq!(challenge["mfaRequired"], true);
    challenge_client.get(ME, 401).await;
    let verification = json!({
        "ticket":challenge["mfaTicket"], "code":totp(secret, chrono::Utc::now().timestamp() / 30),
    });
    challenge_client
        .post("/api/auth/mfa/verify", verification.clone(), 200)
        .await;
    server
        .client()
        .post("/api/auth/mfa/verify", verification, 401)
        .await;
    assert_eq!(
        challenge_client.get(SESSION, 200).await["session"]["assurance"],
        "mfa_verified"
    );
    let recovery = json!({"email":DOCTOR_EMAIL,"password":PASSWORD,"recoveryCode":recovery[0]});
    let fresh = server.client();
    assert_eq!(
        fresh
            .post("/api/auth/mfa/recover", recovery.clone(), 200)
            .await,
        json!({"success":true})
    );
    fresh.get(ME, 401).await;
    doctor.get(ME, 401).await;
    challenge_client.get(ME, 401).await;
    fresh.post("/api/auth/mfa/recover", recovery, 401).await;
    assert_eq!(
        doctor.post(SIGN_IN, credentials, 200).await["session"]["assurance"],
        "password_only"
    );
    assert_eq!(
        doctor.get("/api/auth/mfa/status", 200).await["enabled"],
        false
    );
}

#[tokio::test]
async fn registered_accounts_share_only_with_active_practice_and_consent() {
    let server = Server::start().await;
    let patient = register(
        &server,
        "patient",
        "patient78@example.invalid",
        "Synthetic Patient",
    )
    .await;
    let doctor = register(&server, "solo_doctor", DOCTOR_EMAIL, "Synthetic Doctor").await;
    let admin = register(
        &server,
        "clinic",
        "clinic78@example.invalid",
        "Synthetic Clinic",
    )
    .await;
    let other = register(
        &server,
        "clinic",
        "other78@example.invalid",
        "Second Synthetic Clinic",
    )
    .await;
    assert_eq!(patient.get(ME, 200).await["clinic"], Value::Null);
    patient.get("/api/patients", 403).await;
    let solo_me = doctor.get(ME, 200).await;
    assert_eq!(solo_me["role"], "doctor");
    assert_eq!(solo_me["soloOwner"], true);
    let solo = solo_me["clinic"]["id"].as_str().unwrap();
    let clinic_me = admin.get(ME, 200).await;
    assert_eq!(clinic_me["role"], "administrator");
    let clinic = clinic_me["clinic"]["id"].as_str().unwrap();
    let other_me = other.get(ME, 200).await;
    let other_clinic = other_me["clinic"]["id"].as_str().unwrap();
    exercise_mfa(&server, &doctor).await;

    admin
        .post(
            "/api/settings/users/invitations",
            json!({"email":DOCTOR_EMAIL}),
            200,
        )
        .await;
    let pending = doctor.get(INVITATIONS, 200).await;
    assert_eq!(pending.as_array().unwrap().len(), 1);
    assert_eq!(patient.get(INVITATIONS, 200).await, json!([]));
    select(&doctor, clinic, 403).await;
    let before = doctor.get(ME, 200).await;
    assert_eq!(before["clinic"]["id"], solo);
    assert_eq!(before["practices"].as_array().unwrap().len(), 1);
    let accept = format!(
        "{INVITATIONS}/{}/accept",
        pending[0]["id"].as_str().unwrap()
    );
    doctor.post(&accept, json!({}), 200).await;
    assert_eq!(doctor.get(INVITATIONS, 200).await, json!([]));
    let joined = select(&doctor, clinic, 200).await;
    assert_eq!(joined["role"], "doctor");
    assert_eq!(joined["soloOwner"], false);
    assert_eq!(joined["practices"].as_array().unwrap().len(), 2);
    for forbidden in [other_clinic, "01900000-0000-7000-8000-000000000078"] {
        select(&doctor, forbidden, 403).await;
        assert_eq!(doctor.get(ME, 200).await["clinic"]["id"], clinic);
    }
    assert_eq!(
        doctor
            .client
            .get(format!("{}/api/patients", doctor.base))
            .header("X-Practice-Id", other_clinic)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(select(&doctor, solo, 200).await["soloOwner"], true);
    assert_eq!(select(&doctor, clinic, 200).await["clinic"]["id"], clinic);

    clinical(&server, &patient, &doctor, &admin, solo, clinic).await;
}

async fn clinical(
    server: &Server,
    patient: &Api,
    doctor: &Api,
    admin: &Api,
    solo: &str,
    clinic: &str,
) {
    use reqwest::{header, Method};

    const RX: &str = "/api/prescriptions";
    const PORTAL_RX: &str = "/api/portal/prescriptions";
    const LINKS: &str = "/api/portal/links";
    const TEMPLATES: &str = "/api/templates";
    const SHARES: &str = "/api/template-shares";
    const MEDICINE: &str = "Synthetic medicine";
    const FIRST: &str = "Synthetic approved edition";
    const LATER: &str = "Synthetic unapproved edition";
    const SOLO: &str = "Synthetic solo edition";
    const CLINIC_DIAGNOSIS: &str = "Synthetic clinic diagnosis";
    const SOLO_DIAGNOSIS: &str = "Synthetic solo diagnosis";

    fn id(row: &Value) -> &str {
        row["id"].as_str().expect("missing record ID")
    }

    async fn publish(author: &Api, path: &str, marker: &str, number: u64) -> Value {
        let doc = json!({
            "schema_version": 2,
            "page": {"orientation":"portrait", "panel_count":1},
            "letterhead": {
                "doctor_details":"{{doctor.name}}", "clinic_details":marker,
                "colors":{"primary":"#0f6e64", "accent":"#e8b04b"}
            },
            "panels":[{"title":"", "sections":[
                {"type":"letterhead"},
                {"type":"free_text", "title":"", "text":"Patient: {{patient.name}}"},
                {"type":"diagnosis", "show_allergies":false},
                {"type":"signature_qr"}
            ]}],
            "medications":[{
                "name":MEDICINE, "dose":"1 mg", "route":"oral", "frequency":"daily",
                "duration":"2 days", "quantity":"2", "quantity_number":2, "notes":""
            }]
        });
        let version = author
            .post(
                &format!("{path}/versions"),
                json!({"docJson":doc.to_string()}),
                200,
            )
            .await;
        assert_eq!(version["versionNo"], number);
        let published = author
            .post(
                &format!("{path}/publish"),
                json!({"versionId":id(&version)}),
                200,
            )
            .await;
        assert_eq!(published["currentVersionId"], id(&version));
        assert_eq!(published["currentVersion"]["status"], "published");
        version
    }

    fn rx_input(record: &Value, version: &Value, diagnosis: &str) -> Value {
        json!({"patientId":id(record), "templateVersionId":id(version), "diagnosis":diagnosis})
    }

    fn sign_input(draft: &Value) -> Value {
        let revision = draft["revision"].as_i64().expect("missing draft revision");
        json!({"expectedRevision":revision, "acknowledgeWarnings":true})
    }

    async fn issue(doctor: &Api, record: &Value, version: &Value, diagnosis: &str) -> Value {
        let draft = doctor
            .post(RX, rx_input(record, version, diagnosis), 200)
            .await;
        let issued = doctor
            .post(
                &format!("{RX}/{}/sign", id(&draft)),
                sign_input(&draft),
                200,
            )
            .await;
        assert_eq!(issued["id"], id(&draft));
        assert_eq!(issued["status"], "signed");
        assert_eq!(issued["templateVersionId"], id(version));
        assert_eq!(issued["issuedSnapshot"]["templateVersionId"], id(version));
        assert!(
            issued["issuedSnapshot"]["docJson"] == version["docJson"],
            "issued snapshot has the wrong template content"
        );
        issued
    }

    async fn deny_portal_rx(api: &Api, rx: &Value) {
        for suffix in ["", "/pdf"] {
            let response = api
                .request(
                    Method::GET,
                    &format!("{PORTAL_RX}/{}{suffix}", id(rx)),
                    None,
                    404,
                )
                .await;
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        }
    }

    fn summary(rx: &Value, practice: &Value) -> Value {
        assert_eq!(rx["clinicId"], practice["clinic"]["id"]);
        assert!(rx["rxNumber"].as_u64().is_some_and(|number| number > 0));
        chrono::DateTime::parse_from_rfc3339(rx["signedAt"].as_str().unwrap())
            .expect("invalid issuance time");
        json!({
            "id":id(rx), "clinicName":practice["clinic"]["name"], "status":"signed",
            "rxNumber":rx["rxNumber"], "issuedAt":rx["signedAt"]
        })
    }

    async fn portal_pdf(patient: &Api, summary: &Value, diagnosis: &str, marker: &str) {
        let path = format!("{PORTAL_RX}/{}", id(summary));
        let detail = patient.get(&path, 200).await;
        let mut expected = summary.clone();
        expected["diagnosis"] = json!(diagnosis);
        expected["instructions"] = Value::Null;
        expected["warningSigns"] = Value::Null;
        expected["medications"] = json!([{
            "name":MEDICINE, "dose":"1 mg", "route":"oral", "frequency":"daily", "duration":"2 days",
            "quantity":"2", "quantity_number":2, "notes":""
        }]);
        assert!(
            detail == expected,
            "portal detail does not match the issued prescription"
        );
        let pdf = patient
            .request(Method::GET, &format!("{path}/pdf"), None, 200)
            .await;
        assert_eq!(pdf.headers()[header::CONTENT_TYPE], "application/pdf");
        assert_eq!(pdf.headers()[header::CACHE_CONTROL], "no-store");
        let bytes = pdf.bytes().await.expect("could not read PDF");
        assert!(bytes.starts_with(b"%PDF-"));
        let parsed = printpdf::PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new())
            .unwrap_or_else(|_| panic!("could not parse issued PDF"));
        let text = parsed
            .pages
            .iter()
            .flat_map(|page| page.extract_text(&parsed.resources))
            .collect::<Vec<_>>()
            .join(" ");
        let number = summary["rxNumber"].as_u64().unwrap();
        assert!(
            text.contains(&format!("Receta No. {number:06}")),
            "PDF has the wrong prescription number"
        );
        assert!(text.contains(diagnosis), "PDF has the wrong diagnosis");
        assert!(
            text.contains(marker) && !text.contains(LATER),
            "PDF has the wrong template edition"
        );
    }

    async fn assert_template_hidden(doctor: &Api, path: &str, template: &Value) {
        doctor.get(path, 404).await;
        let templates = doctor.get(TEMPLATES, 200).await;
        assert!(templates["templates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["id"] != template["id"]));
    }

    async fn request_link(doctor: &Api, patient: &Api, path: &str, email: &str) -> Value {
        assert_eq!(
            doctor
                .post(path, json!({"email":email, "identityVerified":true}), 200)
                .await,
            json!({"ok":true})
        );
        assert_eq!(doctor.get(path, 200).await, json!([]));
        let mut links = patient.get(LINKS, 200).await;
        let links = links.as_array_mut().unwrap();
        links.retain(|link| link["status"] == "pending");
        assert_eq!(links.len(), 1, "expected one unconsented link");
        links.pop().unwrap()
    }

    let author_email = "clinical-author@example.invalid";
    let author = register(
        server,
        "solo_doctor",
        author_email,
        "Synthetic Template Author",
    )
    .await;
    let wrong_patient = register(
        server,
        "patient",
        "clinical-nonrecipient@example.invalid",
        "Synthetic Unlinked Portal Patient",
    )
    .await;
    let session = patient.get("/api/auth/get-session", 200).await;
    let email = session["user"]["email"]
        .as_str()
        .expect("missing patient account email");
    let patient_name = session["user"]["name"]
        .as_str()
        .expect("missing patient account name");
    let clinic_practice = doctor.get("/api/me", 200).await;
    assert_eq!(clinic_practice["clinic"]["id"], clinic);

    assert_eq!(
        admin
            .post(
                "/api/settings/users/invitations",
                json!({"email":author_email}),
                200
            )
            .await,
        json!({"ok":true})
    );
    let incoming = author.get("/api/doctor-invitations", 200).await;
    let [invitation] = incoming.as_array().unwrap().as_slice() else {
        panic!("expected one template author invitation");
    };
    assert_eq!(
        author
            .post(
                &format!("/api/doctor-invitations/{}/accept", id(invitation)),
                json!({}),
                200
            )
            .await,
        json!({"ok":true})
    );
    assert_eq!(select(&author, clinic, 200).await["clinic"]["id"], clinic);

    let record = doctor
        .post("/api/patients", json!({"fullName":patient_name}), 200)
        .await;
    let unrelated_record = doctor
        .post(
            "/api/patients",
            json!({"fullName":"Synthetic Unlinked Clinical Record"}),
            200,
        )
        .await;
    let template = author
        .post(
            TEMPLATES,
            json!({"name":"Synthetic shared prescription", "ownerType":"doctor"}),
            200,
        )
        .await;
    let template_path = format!("{TEMPLATES}/{}", id(&template));
    let first = publish(&author, &template_path, FIRST, 1).await;
    let share = author
        .post(SHARES, json!({"version_id":id(&first)}), 200)
        .await;
    assert_eq!(share["status"], "pending");
    assert_eq!(share["versionId"], id(&first));
    let share_path = format!("{SHARES}/{}", id(&share));
    assert_template_hidden(doctor, &template_path, &template).await;
    doctor
        .post(RX, rx_input(&record, &first, CLINIC_DIAGNOSIS), 404)
        .await;

    let approved = admin
        .post(&share_path, json!({"action":"approve"}), 200)
        .await;
    assert_eq!(approved["status"], "approved");
    assert_eq!(approved["versionId"], id(&first));
    let shared = doctor.get(&template_path, 200).await;
    assert_eq!(shared["shared"], true);
    assert_eq!(shared["currentVersionId"], id(&first));
    let issued = issue(doctor, &record, &first, CLINIC_DIAGNOSIS).await;
    let unrelated = issue(
        doctor,
        &unrelated_record,
        &first,
        "Synthetic unrelated diagnosis",
    )
    .await;
    let clinic_row = summary(&issued, &clinic_practice);
    let clinic_only = json!([clinic_row]);

    let clinic_links = format!("/api/patients/{}/portal-links", id(&record));
    doctor
        .post(
            &clinic_links,
            json!({"email":email, "identityVerified":false}),
            400,
        )
        .await;
    assert_eq!(patient.get(LINKS, 200).await, json!([]));
    let clinic_link = request_link(doctor, patient, &clinic_links, email).await;
    assert_eq!(clinic_link["clinicName"], clinic_row["clinicName"]);
    assert_eq!(patient.get(PORTAL_RX, 200).await, json!([]));
    deny_portal_rx(patient, &issued).await;
    assert_eq!(wrong_patient.get(LINKS, 200).await, json!([]));
    let clinic_accept = format!("{LINKS}/{}/accept", id(&clinic_link));
    wrong_patient.post(&clinic_accept, json!({}), 404).await;
    assert_eq!(
        patient.post(&clinic_accept, json!({}), 200).await,
        json!({"ok":true})
    );
    assert_eq!(patient.get(PORTAL_RX, 200).await, clinic_only);
    portal_pdf(patient, &clinic_row, CLINIC_DIAGNOSIS, FIRST).await;
    deny_portal_rx(patient, &unrelated).await;
    assert_eq!(wrong_patient.get(PORTAL_RX, 200).await, json!([]));
    deny_portal_rx(&wrong_patient, &issued).await;

    let later = publish(&author, &template_path, LATER, 2).await;
    assert_ne!(id(&first), id(&later));
    let shared = doctor.get(&template_path, 200).await;
    assert_eq!(shared["currentVersionId"], id(&first));
    let [visible] = shared["versions"].as_array().unwrap().as_slice() else {
        panic!("only the approved template version should be visible");
    };
    assert_eq!(visible["id"], id(&first));
    assert!(
        visible["docJson"] == first["docJson"],
        "shared view changed approved content"
    );
    doctor
        .post(RX, rx_input(&record, &later, "Synthetic later draft"), 404)
        .await;
    let draft = doctor
        .post(
            RX,
            rx_input(&record, &first, "Synthetic unissued draft"),
            200,
        )
        .await;
    assert_eq!(draft["status"], "draft");
    assert_eq!(draft["templateVersionId"], id(&first));
    assert_eq!(patient.get(PORTAL_RX, 200).await, clinic_only);
    deny_portal_rx(patient, &draft).await;

    let solo_practice = select(doctor, solo, 200).await;
    assert_eq!(solo_practice["clinic"]["id"], solo);
    doctor.get(&clinic_links, 404).await;
    let solo_record = doctor
        .post("/api/patients", json!({"fullName":patient_name}), 200)
        .await;
    assert_ne!(id(&record), id(&solo_record));
    assert_template_hidden(doctor, &template_path, &template).await;
    doctor
        .post(RX, rx_input(&solo_record, &first, SOLO_DIAGNOSIS), 404)
        .await;
    let solo_template = doctor
        .post(
            TEMPLATES,
            json!({"name":"Synthetic solo prescription", "ownerType":"doctor"}),
            200,
        )
        .await;
    let solo_version = publish(
        doctor,
        &format!("{TEMPLATES}/{}", id(&solo_template)),
        SOLO,
        1,
    )
    .await;
    let solo_issued = issue(doctor, &solo_record, &solo_version, SOLO_DIAGNOSIS).await;
    let solo_row = summary(&solo_issued, &solo_practice);
    let solo_links = format!("/api/patients/{}/portal-links", id(&solo_record));
    let solo_link = request_link(doctor, patient, &solo_links, email).await;
    assert_eq!(solo_link["clinicName"], solo_row["clinicName"]);
    assert_eq!(patient.get(PORTAL_RX, 200).await, clinic_only);
    deny_portal_rx(patient, &solo_issued).await;
    assert_eq!(
        patient
            .post(
                &format!("{LINKS}/{}/accept", id(&solo_link)),
                json!({}),
                200
            )
            .await,
        json!({"ok":true})
    );
    let both = patient.get(PORTAL_RX, 200).await;
    let rows = both.as_array().unwrap();
    assert!(
        rows.len() == 2 && rows.contains(&clinic_row) && rows.contains(&solo_row),
        "portal list did not combine both consented clinics"
    );
    portal_pdf(patient, &solo_row, SOLO_DIAGNOSIS, SOLO).await;
    deny_portal_rx(&wrong_patient, &solo_issued).await;
    let solo_revoke = format!("{solo_links}/{}/revoke", id(&solo_link));
    assert_eq!(
        doctor.post(&solo_revoke, json!({}), 200).await,
        json!({"ok":true})
    );
    assert_eq!(patient.get(PORTAL_RX, 200).await, clinic_only);
    deny_portal_rx(patient, &solo_issued).await;

    assert_eq!(select(doctor, clinic, 200).await["clinic"]["id"], clinic);
    let revoked = admin
        .post(&share_path, json!({"action":"revoke"}), 200)
        .await;
    assert_eq!(revoked["status"], "revoked");
    assert_template_hidden(doctor, &template_path, &template).await;
    doctor
        .post(
            RX,
            rx_input(&record, &first, "Synthetic post-revocation draft"),
            404,
        )
        .await;
    doctor
        .post(
            &format!("{RX}/{}/sign", id(&draft)),
            sign_input(&draft),
            404,
        )
        .await;
    let pinned = doctor.get(&format!("{RX}/{}", id(&issued)), 200).await;
    assert_eq!(pinned["templateVersionId"], id(&first));
    assert!(
        pinned["issuedSnapshot"] == issued["issuedSnapshot"],
        "issued snapshot changed after publication and revocation"
    );
    portal_pdf(patient, &clinic_row, CLINIC_DIAGNOSIS, FIRST).await;

    let clinic_revoke = format!("{LINKS}/{}/revoke", id(&clinic_link));
    assert_eq!(
        patient.post(&clinic_revoke, json!({}), 200).await,
        json!({"ok":true})
    );
    assert_eq!(patient.get(PORTAL_RX, 200).await, json!([]));
    deny_portal_rx(patient, &issued).await;
    patient.post(&clinic_accept, json!({}), 404).await;
}

mod migration_and_offline {
    use super::{select, Api, Server};
    use diesel::{connection::SimpleConnection, prelude::*, sql_types::Text, SqliteConnection};
    use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};
    use reqwest::{Method, RequestBuilder};
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};
    use std::{path::Path, time::Duration};

    const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");
    const VERIFIED: &str = "legacy-verified-token";
    const UNASSIGNED: &str = "legacy-unassigned-token";
    const UNVERIFIED: &str = "legacy-unverified-token";
    const ORIGINAL: &str = "/api/prescriptions/legacy-draft";
    const OTHER: &str = "/api/prescriptions/other-draft";

    #[derive(QueryableByName)]
    struct StoredJson {
        #[diesel(sql_type = Text)]
        value: String,
    }

    fn seed_legacy_db(path: &Path) {
        let mut conn = SqliteConnection::establish(path.to_str().unwrap()).unwrap();
        conn.batch_execute("PRAGMA foreign_keys=ON;").unwrap();
        for migration in conn.pending_migrations(MIGRATIONS).unwrap() {
            if migration.name().version().to_string().as_str() > "20261204000000" {
                break;
            }
            conn.run_migration(migration.as_ref()).unwrap();
        }
        conn.batch_execute(
            r#"
            INSERT INTO clinics(id,name,server_retention_until,created_at,updated_at) VALUES
                ('legacy-clinic','Synthetic Original','2099-01-01T00:00:00Z','2026','2026'),
                ('other-clinic','Synthetic Other','2099-01-01T00:00:00Z','2026','2026');
            INSERT INTO users(id,email,password_hash,display_name,created_at,updated_at) VALUES
                ('legacy-user','legacy-doctor@example.invalid','unused','Synthetic Doctor','2026','2026'),
                ('unassigned-user','legacy-unassigned@example.invalid','unused','Synthetic Unassigned','2026','2026');
            INSERT INTO profiles(id,auth_user_id,display_name,created_at,updated_at) VALUES
                ('legacy-profile','legacy-user','Synthetic Doctor','2026','2026'),
                ('unassigned-profile','unassigned-user','Synthetic Unassigned','2026','2026');
            INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at)
                VALUES ('legacy-clinic','legacy-profile','doctor','2026','2026');
            INSERT INTO doctors(id,profile_id,license_no,created_at,updated_at)
                VALUES ('legacy-doctor','legacy-profile','SYNTH-LICENSE','2026','2026');
            INSERT INTO devices(id,profile_id,platform,created_at,updated_at)
                VALUES ('legacy-device','legacy-profile','macos','2026','2026');
            INSERT INTO user_mfa(user_id,secret,enabled,last_step,created_at,updated_at)
                VALUES ('legacy-user','JBSWY3DPEHPK3PXP',1,17,'2026','2026');
            INSERT INTO mfa_recovery_codes(id,user_id,code_hash,created_at)
                VALUES ('legacy-recovery','legacy-user','synthetic-hash','2026');
            INSERT INTO patients(id,clinic_id,full_name,created_at,updated_at,created_by) VALUES
                ('legacy-patient','legacy-clinic','Synthetic Original Patient','2026','2026','legacy-profile'),
                ('other-patient','other-clinic','Synthetic Other Patient','2026','2026',NULL);
            INSERT INTO templates(id,owner_type,owner_id,name,created_at,updated_at)
                VALUES ('legacy-template','doctor','legacy-doctor','Synthetic Template','2026','2026');
            INSERT INTO template_versions(id,template_id,version_no,doc_json,variables_spec,created_at,updated_at)
                VALUES ('legacy-version','legacy-template',1,'{}','[]','2026','2026');
            INSERT INTO assets(id,clinic_id,object_key,owner_type,owner_id,content_type,size_bytes,sha256,status,created_at,updated_at)
                VALUES ('legacy-asset','legacy-clinic','synthetic/key','doctor','legacy-doctor','image/png',42,'synthetic-digest','ready','2026','2026');
            INSERT INTO template_version_assets(template_version_id,asset_id)
                VALUES ('legacy-version','legacy-asset');
            INSERT INTO prescriptions(id,patient_id,clinic_id,doctor_id,template_version_id,status,client_id,rx_number,diagnosis,issued_snapshot,created_at,updated_at,created_by) VALUES
                ('legacy-issued','legacy-patient','legacy-clinic','legacy-doctor','legacy-version','signed','legacy-issued',23,'Historical diagnosis','{"clinicId":"legacy-clinic"}','2026','2026','legacy-profile'),
                ('legacy-draft','legacy-patient','legacy-clinic','legacy-doctor','legacy-version','draft','legacy-draft',NULL,'Original draft',NULL,'2026','2026','legacy-profile'),
                ('other-draft','other-patient','other-clinic','legacy-doctor',NULL,'draft','other-draft',NULL,'Other draft',NULL,'2026','2026','legacy-profile');
            INSERT INTO prescription_items(id,prescription_id,position,med_name,created_at,updated_at)
                VALUES ('legacy-item','legacy-issued',1,'Synthetic historical medication','2026','2026');
            INSERT INTO audit_log(id,actor_id,action,entity,entity_id,at)
                VALUES ('legacy-audit','legacy-profile','sign_prescription','prescription','legacy-issued','2026');
            "#,
        )
        .unwrap();
        for (id, token, user, device, verified) in [
            (
                "legacy-session",
                VERIFIED,
                "legacy-user",
                Some("legacy-device"),
                1,
            ),
            ("unassigned-session", UNASSIGNED, "unassigned-user", None, 0),
            ("unverified-session", UNVERIFIED, "legacy-user", None, 0),
        ] {
            diesel::sql_query(
                "INSERT INTO sessions(id,token_hash,user_id,device_id,expires_at,created_at,mfa_verified) \
                 VALUES (?, ?, ?, ?, '2099-01-01T00:00:00Z', '2026', ?)",
            )
            .bind::<Text, _>(id)
            .bind::<Text, _>(hex::encode(Sha256::digest(token.as_bytes())))
            .bind::<Text, _>(user)
            .bind::<diesel::sql_types::Nullable<Text>, _>(device)
            .bind::<diesel::sql_types::Integer, _>(verified)
            .execute(&mut conn)
            .unwrap();
        }

        conn.run_pending_migrations(MIGRATIONS).unwrap();
        for (query, expected) in [
            (
                "SELECT json_array(user_id,secret,enabled,last_step) AS value FROM user_mfa",
                json!(["legacy-user", "JBSWY3DPEHPK3PXP", 1, 17]),
            ),
            (
                "SELECT json_array(id,user_id,code_hash,used_at) AS value FROM mfa_recovery_codes",
                json!(["legacy-recovery", "legacy-user", "synthetic-hash", null]),
            ),
            (
                "SELECT json_array(id,device_id,active_clinic_id,mfa_verified) AS value FROM sessions WHERE id='legacy-session'",
                json!(["legacy-session", "legacy-device", "legacy-clinic", 1]),
            ),
            (
                "SELECT json_array(id,clinic_id,owner_type,owner_id,object_key,sha256,size_bytes,status) AS value FROM assets",
                json!(["legacy-asset", "legacy-clinic", "doctor", "legacy-doctor", "synthetic/key", "synthetic-digest", 42, "ready"]),
            ),
            (
                "SELECT json_array(t.id,t.clinic_id,t.owner_id,v.id,a.asset_id) AS value FROM templates t JOIN template_versions v ON v.template_id=t.id JOIN template_version_assets a ON a.template_version_id=v.id",
                json!(["legacy-template", "legacy-clinic", "legacy-doctor", "legacy-version", "legacy-asset"]),
            ),
            (
                "SELECT json_array(p.created_by,json(p.issued_snapshot),a.clinic_id) AS value FROM prescriptions p JOIN audit_practices a ON a.audit_id='legacy-audit' WHERE p.id='legacy-issued'",
                json!(["legacy-profile", {"clinicId":"legacy-clinic"}, "legacy-clinic"]),
            ),
        ] {
            let row = diesel::sql_query(query).get_result::<StoredJson>(&mut conn).unwrap();
            assert_eq!(serde_json::from_str::<Value>(&row.value).unwrap(), expected, "{query}");
        }
        conn.batch_execute(
            "INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at) \
             VALUES ('other-clinic','legacy-profile','doctor','2026','2026');",
        )
        .unwrap();
    }

    fn original_practice_replay(
        api: &Api,
        path: &str,
        profile: &Value,
        edit: &Value,
    ) -> RequestBuilder {
        api.client
            .put(format!("{}{path}", api.base))
            .header("X-Practice-Id", profile["clinic"]["id"].as_str().unwrap())
            .header("X-Profile-Id", profile["profile"]["id"].as_str().unwrap())
            .json(edit)
    }

    #[tokio::test]
    async fn populated_migration_preserves_legacy_data_and_scopes_disconnected_replay() {
        let mut server = Server::start_with_db(seed_legacy_db).await;
        let api = Api::with_token(&server, VERIFIED);
        let auth = api.get("/api/auth/get-session", 200).await;
        assert_eq!(auth["session"]["id"], "legacy-session");
        assert_eq!(auth["session"]["assurance"], "mfa_verified");
        assert_eq!(auth["user"]["id"], "legacy-user");
        let unassigned = Api::with_token(&server, UNASSIGNED)
            .get("/api/me", 200)
            .await;
        assert_eq!(unassigned["profile"]["id"], "unassigned-profile");
        assert!(unassigned["clinic"].is_null());
        assert_eq!(unassigned["practices"], json!([]));
        assert!(Api::with_token(&server, UNVERIFIED)
            .get("/api/auth/get-session", 200)
            .await
            .is_null());

        let original = api.get("/api/me", 200).await;
        assert_eq!(original["clinic"]["id"], "legacy-clinic");
        assert_eq!(original["profile"]["id"], "legacy-profile");
        assert_eq!(original["doctor"]["id"], "legacy-doctor");
        assert_eq!(original["role"], "doctor");
        let patient = api.get("/api/patients/legacy-patient", 200).await;
        assert_eq!(patient["id"], "legacy-patient");
        assert_eq!(patient["fullName"], "Synthetic Original Patient");
        let history = api.get("/api/prescriptions/legacy-issued", 200).await;
        assert_eq!(history["clinicId"], "legacy-clinic");
        assert_eq!(history["patientId"], "legacy-patient");
        assert_eq!(history["doctorId"], "legacy-doctor");
        assert_eq!(history["templateVersionId"], "legacy-version");
        assert_eq!(history["status"], "signed");
        assert_eq!(history["rxNumber"], 23);
        assert_eq!(history["diagnosis"], "Historical diagnosis");
        assert_eq!(
            history["items"][0]["medName"],
            "Synthetic historical medication"
        );
        let draft = api.get(ORIGINAL, 200).await;
        assert_eq!(draft["diagnosis"], "Original draft");
        assert_eq!(draft["revision"], 0);
        api.get(OTHER, 404).await;

        server.stop();
        let edit = json!({
            "operationId":"legacy-offline-edit", "expectedRevision":draft["revision"],
            "diagnosis":"Disconnected synthetic diagnosis", "recetarioType":"ambulatorio"
        });
        assert!(original_practice_replay(&api, ORIGINAL, &original, &edit)
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .is_err());
        server.restart().await;
        let api = Api::with_token(&server, VERIFIED);
        assert_eq!(
            api.get("/api/me", 200).await["clinic"]["id"],
            original["clinic"]["id"]
        );
        assert_eq!(api.get(ORIGINAL, 200).await["revision"], 0);
        assert_eq!(
            select(&api, "other-clinic", 200).await["clinic"]["id"],
            "other-clinic"
        );
        api.get("/api/patients/legacy-patient", 404).await;
        api.get("/api/prescriptions/legacy-issued", 404).await;
        api.request(Method::PUT, ORIGINAL, Some(edit.clone()), 404)
            .await;
        for path in [ORIGINAL, OTHER] {
            let refused = original_practice_replay(&api, path, &original, &edit)
                .send()
                .await
                .unwrap();
            assert_eq!(refused.status().as_u16(), 403, "stale replay to {path}");
        }
        let other = api.get(OTHER, 200).await;
        assert_eq!(other["diagnosis"], "Other draft");
        assert_eq!(other["revision"], 0);

        assert_eq!(
            select(&api, "legacy-clinic", 200).await["clinic"]["id"],
            "legacy-clinic"
        );
        assert_eq!(
            api.get(ORIGINAL, 200).await["diagnosis"],
            draft["diagnosis"]
        );
        for _ in 0..2 {
            let response = original_practice_replay(&api, ORIGINAL, &original, &edit)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status().as_u16(), 200);
            let applied = response.json::<Value>().await.unwrap();
            assert_eq!(applied["id"], "legacy-draft");
            assert_eq!(applied["clinicId"], "legacy-clinic");
            assert_eq!(applied["patientId"], "legacy-patient");
            assert_eq!(applied["revision"], 1);
            assert_eq!(applied["diagnosis"], edit["diagnosis"]);
            assert_eq!(applied["status"], "draft");
            assert!(applied["rxNumber"].is_null());
        }
        assert_eq!(api.get(ORIGINAL, 200).await["revision"], 1);
        assert_eq!(
            api.get("/api/prescriptions/legacy-issued", 200).await,
            history
        );
        select(&api, "other-clinic", 200).await;
        assert_eq!(api.get(OTHER, 200).await, other);
    }
}
