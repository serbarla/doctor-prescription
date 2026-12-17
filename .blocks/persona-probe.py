#!/usr/bin/env python3
# /// block
# name = "persona-probe"
# summary = "Probe persona-sanus auth, roles, patients, devices, templates, prescriptions, and HVQ."
# effects = "external"
# example = ["--base", "http://127.0.0.1:8080", "--email", "probe@example.com", "--password", "ProbePass123!"]
# matches = ['/api/auth/sign-up', '/api/auth/(sign-in|sign-out|get-session)', '/api/me', '/api/settings/users', '/api/patients', '/api/devices', '/api/templates', '/api/prescriptions', '/api/verify', '/api/sync', '/api/audit', '/api/auth/mfa/*', '/api/auth/change-password']
#
# [returns]
# keys = ["ok", "checks", "base", "patient_id", "template_id", "prescription_id", "rx_number", "code"]
# doc = "checks maps probe names to booleans. Prescription flows use synthetic patients and templates; rx checks draft replay, ordered items, explicit server issuance, stale revision refusal, issuance and correction retries, and void; sync checks idempotent draft mutations without auto-issuance, explicit issuance, verification, and sync channels; hvq checks HVQ clinical fields and preview; verify checks the unauthenticated verification statuses, lack of PHI, and rate limit."
#
# [params]
# base = { type = "str", required = true, help = "server origin, e.g. http://127.0.0.1:8080" }
# email = { type = "str", default = "probe@example.com", help = "account email for the probe flow" }
# password = { type = "str", default = "ProbePass123!", help = "account password for the probe flow" }
# name = { type = "str", default = "Probe Tester", help = "display name used by signup (full flow only)" }
# flow = { type = "enum", values = ["full", "signin", "roles", "patients", "devices", "templates", "rx", "hvq", "verify", "sync", "security"], default = "full", help = "workflow to probe; use rx, hvq, sync and verify on a disposable synthetic stack" }
# db = { type = "path", default = "", help = "disposable loopback server SQLite file for staff and cross-clinic fixtures; defaults to DATABASE_URL" }
#
# [provenance]
# created = "2026-11-11"
# source = "promoted: session verification flow"
#
# [stamp]
# verified = "f2d5774c5e93"
# ///
"""Probe one running persona-sanus server and print a small JSON verdict."""
import argparse
import datetime
import http.cookiejar
import json
import os
import sqlite3
import sys
import urllib.parse
import urllib.request
import urllib.error
import uuid
from contextlib import closing
import base64
import hashlib
SECURITY = [
    "signup_admin", "token_hidden_before_mfa", "mfa_completed", "doctor_mfa",
    "nursing_no_mfa", "uniform_errors", "foreign_origin_rejected",
    "missing_origin_accepted", "security_headers", "password_change_rotates",
    "audit_listed", "audit_admin_only", "rate_limited",
]
MFA_SECRETS_PATH = "/tmp/persona-probe-mfa-secrets.json"
import hmac
import time
import re

FULL = ["home", "login", "dashboard", "signup", "enroll", "session", "signout", "session_after_signout", "signin"]
SIGNIN = ["signin", "session"]
ROLES = [
    "signup_admin", "admin_me", "staff_signin", "member_no_clinic",
    "assign_role", "member_session_revoked", "member_signin", "member_forbidden", "member_role",
]
PATIENTS = [
    "signup_admin", "admin_me", "assign_roles", "doctor_me", "secretary_me",
    "create_patient", "search_by_name", "search_by_national_id",
    "update_patient", "read_updated", "secretary_write", "admin_read_only",
    "duplicate_national_id", "likely_duplicate_warning",
    "confirm_duplicate_creates", "cross_clinic_hidden", "soft_delete_hides",
]
DEVICES = [
    "signup_admin", "register_device", "link_session", "list_devices",
    "revoke_device", "revoked_session_rejected", "revoked_device_listed",
    "revoked_registration_rejected", "fresh_signin_relink", "idempotent_replay",
]
RX = [
    "signup_admin", "admin_me", "doctor_signin", "assign_doctor", "doctor_me",
    "register_device",
    "create_patient", "create_template", "save_template_version",
    "publish_template", "create_draft", "add_item_one", "add_item_two",
    "reorder_items", "stale_revision_refused", "sign_prescription",
    "verification_created", "replay_create_idempotent",
    "replay_sign_idempotent", "supersede", "replay_supersede_idempotent",
    "superseded_number", "superseded_code", "old_superseded", "old_code_superseded",
    "create_third", "sign_third", "void_third", "void_status",
    "old_code_voided",
]
VERIFY = [
    "rx_fixtures", "valid_status", "valid_fields", "voided_status",
    "superseded_status", "not_found_status", "no_phi", "rate_limited",
]
SYNC = [
    "signup_admin", "admin_me", "doctor_signin", "assign_doctor", "doctor_me",
    "register_device", "create_patient", "create_template", "save_template_version",
    "publish_template", "create_draft", "replay_create_idempotent", "draft_edit",
    "add_item", "replay_draft_changes", "draft_stays_unissued", "explicit_issue",
    "replay_sign_idempotent", "verification_valid", "sync_state_ok", "sync_events_stream",
]
TEMPLATES = [
    "signup_admin", "admin_me", "create_template", "doctor_signin",
    "assign_doctor_role", "doctor_create", "doctor_forbidden_clinic",
    "save_draft", "edit_draft", "publish_version", "immutable_refused",
    "current_version", "variables_spec", "archive_template", "archived_refused",
]
VARIABLES = [
    "patient.name", "patient.national_id", "patient.age", "patient.age_detail",
    "patient.sex", "patient.hcl", "patient.allergies",
    "doctor.name", "doctor.specialty", "doctor.national_id", "doctor.license_no",
    "doctor.contact", "clinic.name", "clinic.address", "clinic.phone",
    "prescription.number", "prescription.date", "prescription.time",
    "prescription.recetario_type", "prescription.validity", "prescription.diagnosis",
    "prescription.warning_signs", "prescription.instructions", "medications[]",
]
HVQ = [
    "signup_admin", "admin_me", "doctor_signin", "assign_doctor", "doctor_me", "doctor_license",
    "create_template", "save_hvq_version", "publish_hvq", "create_patient",
    "patient_hcl_allergies", "create_draft", "add_item_one", "add_item_two",
    "sign_prescription", "edad_regex", "hvq_fields",
]


def http_get(base, path, jar):
    """Return (status, first 4000 bytes of body) for a GET."""
    req = urllib.request.Request(base + path)
    try:
        with urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(jar)
        ).open(req, timeout=10) as res:
            return res.status, res.read(4000)
    except urllib.error.HTTPError as exc:
        return exc.code, exc.read(4000)
    except OSError:
        return None, b""


def http_json(base, method, path, jar, payload=None):
    """Send JSON with a same-origin Origin header; return (status, parsed body)."""
    body = json.dumps(payload).encode() if payload is not None else None
    headers = {"Origin": base}
    if body is not None:
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(
        base + path,
        data=body,
        headers=headers,
        method=method,
    )
    try:
        with urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(jar)
        ).open(req, timeout=10) as res:
            return res.status, json.loads(res.read() or b"{}")
    except urllib.error.HTTPError as exc:
        try:
            return exc.code, json.loads(exc.read() or b"{}")
        except ValueError:
            return exc.code, {}
    except OSError:
        return None, {}


def http_post(base, path, jar, payload):
    """POST JSON with a same-origin Origin header; return (status, parsed body)."""
    return http_json(base, "POST", path, jar, payload)


def get_json(base, path, jar):
    """GET a JSON endpoint; return (status, parsed dict or {}) — null sessions become {}."""
    status, raw = http_get(base, path, jar)
    try:
        parsed = json.loads(raw or b"null")
    except ValueError:
        return status, {}
    return status, parsed if isinstance(parsed, dict) else {}


def has_session_cookie(jar):
    """Return True when the jar holds a non-empty persona_session cookie."""
    return any(
        cookie.name == "persona_session" and bool(cookie.value)
        for cookie in jar
    )


def cookie_session_ok(status, data, jar):
    """Return True on 200 with no token in the body and a session cookie set."""
    return status == 200 and "token" not in data and has_session_cookie(jar)

def load_mfa_secrets():
    """Return stored MFA secrets from the shared probe file."""
    try:
        with open(MFA_SECRETS_PATH) as handle:
            data = json.load(handle)
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def store_mfa_secret(email, secret):
    """Persist a secret so later probe processes can complete MFA."""
    secrets = load_mfa_secrets()
    secrets[email] = secret
    with open(MFA_SECRETS_PATH, "w") as handle:
        json.dump(secrets, handle)


def totp_code(secret, offset_steps=0):
    """Compute the current TOTP code for a base32 secret with stdlib only."""
    key = base64.b32decode(secret.upper() + "=" * (-len(secret) % 8))
    counter = int(time.time()) // 30 + offset_steps
    digest = hmac.new(key, counter.to_bytes(8, "big"), hashlib.sha1).digest()
    offset = digest[-1] & 0x0F
    value = int.from_bytes(digest[offset:offset + 4], "big") & 0x7FFFFFFF
    return f"{value % 1000000:06d}"


def complete_mfa(base, jar, email, ticket):
    """Verify the stored secret for email; True when a session cookie lands."""
    secret = load_mfa_secrets().get(email, "")
    if not secret or not ticket:
        return False
    for offset in (-1, 0, 1):
        status, data = http_post(
            base, "/api/auth/mfa/verify", jar,
            {"ticket": ticket, "code": totp_code(secret, offset)},
        )
        if cookie_session_ok(status, data, jar):
            return True
        if status != 401:
            return False
    return False


def signin_with_mfa(base, jar, email, password):
    """Sign in, completing MFA when the account requires it."""
    status, data = http_post(
        base, "/api/auth/sign-in/email", jar,
        {"email": email, "password": password, "rememberMe": True},
    )
    if data.get("mfaRequired"):
        return complete_mfa(base, jar, email, data.get("mfaTicket", ""))
    return cookie_session_ok(status, data, jar)


def enroll_mfa(base, jar, email, password):
    """Enroll and confirm TOTP for the signed-in account; True on success."""
    status, data = http_post(base, "/api/auth/mfa/enroll", jar, {"password": password})
    secret, ticket = data.get("secret"), data.get("ticket")
    if status != 200 or not secret or not ticket:
        return False
    status, data = http_post(
        base, "/api/auth/mfa/confirm", jar,
        {"ticket": ticket, "code": totp_code(secret, -1)},
    )
    if not cookie_session_ok(status, data, jar):
        return False
    if (data.get("session") or {}).get("assurance") != "mfa_verified":
        return False
    store_mfa_secret(email, secret)
    return True

def role_accounts(flow):
    """Return the deterministic admin/member emails for the roles flow."""
    return (f"probe-{flow}-admin@example.com", f"probe-{flow}-member@example.com")


def signup_clinic(base, jar, email, password, name):
    status, data = http_post(base, "/api/auth/sign-up", jar, {
        "kind": "clinic", "name": name, "email": email, "password": password,
        "clinic_legal_name": name, "clinic_id": f"probe-{uuid.uuid4().hex}",
        "address": "Synthetic fixture, Quito", "phone": "+593999000001",
    })
    if status == 201 and not (
        data.get("kind") == "clinic"
        and data.get("mfa_enrollment_optional") is True
        and (data.get("user") or {}).get("id")
        and "token" not in data
        and has_session_cookie(jar)
    ):
        raise RuntimeError("Clinic registration returned an invalid response")
    return status, data


def signup_or_signin(base, jar, email, password, name):
    """Register a clinic fixture; sign in when the deterministic email exists."""
    status, _ = signup_clinic(base, jar, email, password, name)
    return status == 201 or (status == 409 and signin_with_mfa(base, jar, email, password))


def fixture_connection(base, db_path):
    if urllib.parse.urlsplit(base).hostname not in ("127.0.0.1", "::1", "localhost"):
        raise ValueError("Staff fixtures require a disposable loopback stack")
    path = resolve_db_path(db_path)
    if not path or not os.path.isfile(path):
        raise ValueError("Staff fixtures require the disposable server SQLite file (--db or DATABASE_URL)")
    connection = sqlite3.connect(path, timeout=10)
    connection.execute("PRAGMA foreign_keys = ON")
    return connection


def require_fixture_admin(connection, admin_user_id, clinic_id):
    if not connection.execute(
        "SELECT 1 FROM profiles p JOIN clinic_members m ON m.profile_id=p.id "
        "WHERE p.auth_user_id=? AND m.clinic_id=? AND m.role='administrator' AND m.status='active'",
        (admin_user_id, clinic_id),
    ).fetchone():
        raise ValueError("Disposable SQLite file does not match the authenticated administrator")


def seed_legacy_staff(connection, admin_user_id, clinic_id, email, name, *, credential_user_id=None):
    require_fixture_admin(connection, admin_user_id, clinic_id)
    timestamp = now_iso()
    email = email.strip().lower()
    existing = connection.execute(
        "SELECT p.id,p.account_kind,p.status FROM users u JOIN profiles p ON p.auth_user_id=u.id "
        "WHERE u.email=?", (email,),
    ).fetchone()
    if existing:
        profile_id, kind, status = existing
        if kind is not None or status != "active" or connection.execute(
            "SELECT 1 FROM clinic_members WHERE profile_id=? AND clinic_id<>?",
            (profile_id, clinic_id),
        ).fetchone():
            raise ValueError("Synthetic staff email belongs to an incompatible account")
        return profile_id
    user_id, profile_id = str(uuid.uuid4()), str(uuid.uuid4())
    cursor = connection.execute(
        "INSERT INTO users(id,email,password_hash,display_name,created_at,updated_at) "
        "SELECT ?,?,password_hash,?,?,? FROM users WHERE id=?",
        (user_id, email, name, timestamp, timestamp, credential_user_id or admin_user_id),
    )
    if cursor.rowcount != 1:
        raise ValueError("Fixture credential source does not exist")
    connection.execute(
        "INSERT INTO profiles(id,auth_user_id,display_name,created_at,updated_at) VALUES (?,?,?,?,?)",
        (profile_id, user_id, name, timestamp, timestamp),
    )
    return profile_id


def staff_profile(base, db_path, admin_jar, email, name):
    status, admin = get_json(base, "/api/me", admin_jar)
    session_status, session = get_json(base, "/api/auth/get-session", admin_jar)
    if status != 200 or admin.get("role") != "administrator" or session_status != 200:
        raise ValueError("Synthetic staff provisioning requires the current clinic administrator")
    with closing(fixture_connection(base, db_path)) as connection, connection:
        profile_id = seed_legacy_staff(connection, session["user"]["id"], admin["clinic"]["id"], email, name)
    status, result = get_json(base, "/api/settings/users", admin_jar)
    if status != 200 or not any(user.get("profileId") == profile_id for user in result.get("users", [])):
        raise ValueError("Synthetic staff is not visible to the clinic administrator")
    return profile_id


def probe_roles(base, password, flow, db_path):
    """Exercise clinic registration, membership, assignment, and server-side refusal."""
    checks = {}
    admin_email, member_email = role_accounts(flow)
    admin_name = "Probe Administrator"
    member_name = "Probe Member"
    admin_jar = http.cookiejar.CookieJar()
    member_jar = http.cookiejar.CookieJar()

    checks["signup_admin"] = signup_or_signin(
        base, admin_jar, admin_email, password, admin_name
    )
    status, admin_me = get_json(base, "/api/me", admin_jar)
    checks["admin_me"] = (
        status == 200
        and admin_me.get("role") == "administrator"
        and isinstance(admin_me.get("clinic"), dict)
    )

    member_profile = staff_profile(base, db_path, admin_jar, member_email, member_name)
    checks["staff_signin"] = signin_with_mfa(base, member_jar, member_email, password)
    status, member_me = get_json(base, "/api/me", member_jar)
    if status == 200 and member_me.get("role"):
        remove_status, _ = http_post(
            base, "/api/settings/users/remove", admin_jar,
            {"profileId": member_profile},
        )
        checks["staff_signin"] = remove_status == 200 and signin_with_mfa(
            base, member_jar, member_email, password
        )
        status, member_me = get_json(base, "/api/me", member_jar)
    checks["member_no_clinic"] = (
        status == 200
        and member_me.get("role") is None
        and member_me.get("clinic") is None
    )

    status, _ = http_post(
        base, "/api/settings/users/role", admin_jar,
        {"profileId": member_profile, "role": "secretary"},
    )
    checks["assign_role"] = status == 200
    status, _ = get_json(base, "/api/me", member_jar)
    checks["member_session_revoked"] = status == 401
    checks["member_signin"] = signin_with_mfa(base, member_jar, member_email, password)

    status, _ = http_post(
        base, "/api/settings/users/role", member_jar,
        {"profileId": member_profile, "role": "doctor"},
    )
    checks["member_forbidden"] = status == 403

    status, member_me = get_json(base, "/api/me", member_jar)
    checks["member_role"] = (
        status == 200
        and member_me.get("role") == "secretary"
        and isinstance(member_me.get("clinic"), dict)
    )

    ok = all(checks.get(item) for item in ROLES)
    verdict = {
        "ok": ok,
        "checks": {item: bool(checks.get(item)) for item in ROLES},
        "base": base,
    }
    if not ok:
        verdict["error"] = "one or more role checks failed"
    return verdict


def patient_accounts(flow):
    """Return the deterministic admin/staff emails for the patients flow."""
    return {
        role: f"probe-{flow}-{role}@example.com"
        for role in ("admin", "doctor", "secretary")
    }


def now_iso():
    """Return the current UTC timestamp in the server's RFC3339 format."""
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def assign_role(base, admin_jar, profile_id, role):
    """Assign a clinic role as the administrator; return True on success."""
    if not profile_id:
        return False
    status, _ = http_post(
        base,
        "/api/settings/users/role",
        admin_jar,
        {"profileId": profile_id, "role": role},
    )
    return status == 200


def cleanup_patient(base, jar, national_id):
    """Soft-delete any previous fixture patient with this cédula."""
    path = "/api/patients?q=" + urllib.parse.quote(national_id)
    status, data = get_json(base, path, jar)
    if status != 200:
        return
    for patient in data.get("patients", []):
        http_json(base, "DELETE", f"/api/patients/{patient.get('id')}", jar)


def patient_ids(base, jar, query):
    """Return the ids from one search response."""
    path = "/api/patients?q=" + urllib.parse.quote(query)
    status, data = get_json(base, path, jar)
    if status != 200:
        return set()
    return {
        patient.get("id")
        for patient in data.get("patients", [])
        if patient.get("id")
    }


def resolve_db_path(explicit):
    """Resolve the server SQLite file from the flag or DATABASE_URL."""
    if explicit:
        return os.path.abspath(explicit)
    url = os.environ.get("DATABASE_URL", "")
    if url:
        path = url
        for prefix in ("sqlite://", "sqlite:"):
            if path.startswith(prefix):
                path = path[len(prefix):]
                break
        path = path.split("?")[0]
        if path and path != ":memory:":
            return os.path.abspath(path)
    return None


def seed_foreign_patient(db_path):
    """Insert a patient in a second clinic; return its id or None."""
    if not db_path or not os.path.isfile(db_path):
        return None
    clinic_id = "probe-patients-foreign-clinic"
    patient_id = "probe-patients-foreign"
    at = now_iso()
    try:
        connection = sqlite3.connect(db_path, timeout=10)
        try:
            connection.execute("PRAGMA busy_timeout = 5000")
            connection.execute(
                "INSERT OR IGNORE INTO clinics "
                "(id, name, server_retention_until, created_at, updated_at) "
                "VALUES (?, ?, ?, ?, ?)",
                (clinic_id, "Clínica de prueba externa", at, at, at),
            )
            connection.execute(
                "INSERT OR IGNORE INTO patients "
                "(id, clinic_id, full_name, national_id, created_at, updated_at) "
                "VALUES (?, ?, ?, ?, ?, ?)",
                (
                    patient_id,
                    clinic_id,
                    "Paciente de otra clínica",
                    "9999999999",
                    at,
                    at,
                ),
            )
            connection.execute(
                "UPDATE patients SET deleted_at = NULL WHERE id = ?",
                (patient_id,),
            )
            connection.commit()
            return patient_id
        finally:
            connection.close()
    except sqlite3.Error:
        return None


def probe_patients(base, password, flow, db_path):
    """Exercise patient CRUD, scoping, roles, dedupe, and soft delete."""
    checks = {}
    emails = patient_accounts(flow)
    admin_jar = http.cookiejar.CookieJar()
    doctor_jar = http.cookiejar.CookieJar()
    secretary_jar = http.cookiejar.CookieJar()

    checks["signup_admin"] = signup_or_signin(
        base, admin_jar, emails["admin"], password, "Probe Patients Admin"
    )
    status, admin_me = get_json(base, "/api/me", admin_jar)
    checks["admin_me"] = (
        status == 200
        and admin_me.get("role") == "administrator"
        and isinstance(admin_me.get("clinic"), dict)
    )

    doctor_email = emails["doctor"]
    secretary_email = emails["secretary"]
    doctor_profile = staff_profile(base, db_path, admin_jar, doctor_email, "Probe Patients Doctor")
    secretary_profile = staff_profile(base, db_path, admin_jar, secretary_email, "Probe Patients Secretary")
    checks["assign_roles"] = assign_role(
        base, admin_jar, doctor_profile, "doctor"
    ) and assign_role(base, admin_jar, secretary_profile, "secretary")

    doctor_session = signin_with_mfa(base, doctor_jar, doctor_email, password)
    secretary_session = signin_with_mfa(base, secretary_jar, secretary_email, password)
    status, doctor_me = get_json(base, "/api/me", doctor_jar)
    checks["doctor_me"] = (
        doctor_session
        and status == 200
        and doctor_me.get("role") == "doctor"
        and isinstance(doctor_me.get("clinic"), dict)
    )
    status, secretary_me = get_json(base, "/api/me", secretary_jar)
    checks["secretary_me"] = (
        secretary_session
        and status == 200
        and secretary_me.get("role") == "secretary"
        and isinstance(secretary_me.get("clinic"), dict)
    )

    if not checks["signup_admin"] or not checks["admin_me"]:
        return {
            "ok": False,
            "checks": {item: bool(checks.get(item)) for item in PATIENTS},
            "base": base,
            "error": "administrator registration or sign-in failed",
        }

    national_id = "0102030405"
    cleanup_patient(base, doctor_jar, national_id)
    patient = {
        "fullName": "Ana María Pérez",
        "nationalId": national_id,
        "birthDate": "1990-02-03",
        "sex": "female",
        "phone": "0999999999",
        "notes": "Paciente de prueba",
    }
    status, created = http_post(base, "/api/patients", doctor_jar, patient)
    patient_id = created.get("id")
    checks["create_patient"] = (
        status == 200
        and created.get("fullName") == patient["fullName"]
        and bool(patient_id)
    )

    checks["search_by_name"] = patient_id in patient_ids(
        base, doctor_jar, "Ana María"
    )
    checks["search_by_national_id"] = patient_id in patient_ids(
        base, doctor_jar, national_id
    )

    updated = dict(patient, fullName="Ana María Pérez Ruiz", phone="0988888888")
    status, body = http_json(
        base, "PUT", f"/api/patients/{patient_id}", doctor_jar, updated
    )
    checks["update_patient"] = (
        status == 200 and body.get("phone") == "0988888888"
    )
    status, body = get_json(base, f"/api/patients/{patient_id}", doctor_jar)
    checks["read_updated"] = (
        status == 200 and body.get("fullName") == "Ana María Pérez Ruiz"
    )

    status, secretary_created = http_post(
        base,
        "/api/patients",
        secretary_jar,
        {"fullName": "Luis Secretaría", "nationalId": "0203040506"},
    )
    checks["secretary_write"] = status == 200 and bool(secretary_created.get("id"))
    if secretary_created.get("id"):
        http_json(
            base,
            "DELETE",
            f"/api/patients/{secretary_created['id']}",
            secretary_jar,
        )

    status, _ = http_json(
        base, "PUT", f"/api/patients/{patient_id}", admin_jar, updated
    )
    checks["admin_read_only"] = status == 403

    status, body = http_post(
        base,
        "/api/patients",
        doctor_jar,
        {"fullName": "Otra Persona", "nationalId": national_id},
    )
    checks["duplicate_national_id"] = (
        status == 409 and body.get("code") == "duplicate_national_id"
    )

    status, body = http_post(
        base,
        "/api/patients",
        doctor_jar,
        {"fullName": "  ANA   María  Pérez   Ruiz "},
    )
    checks["likely_duplicate_warning"] = (
        status == 200
        and body.get("warning") == "likely_duplicate"
        and patient_id in body.get("patientIds", [])
    )

    status, confirmed = http_post(
        base,
        "/api/patients",
        doctor_jar,
        {
            "fullName": "Ana María Pérez Ruiz",
            "confirmDuplicate": True,
        },
    )
    duplicate_id = confirmed.get("id")
    checks["confirm_duplicate_creates"] = (
        status == 200 and bool(duplicate_id) and duplicate_id != patient_id
    )

    foreign_id = seed_foreign_patient(resolve_db_path(db_path))
    if foreign_id:
        status, _ = get_json(base, f"/api/patients/{foreign_id}", doctor_jar)
        admin_status, _ = get_json(base, f"/api/patients/{foreign_id}", admin_jar)
        checks["cross_clinic_hidden"] = (
            status == 404
            and admin_status == 404
            and foreign_id not in patient_ids(base, doctor_jar, "otra clínica")
        )
    else:
        checks["cross_clinic_hidden"] = False

    status, _ = http_json(base, "DELETE", f"/api/patients/{patient_id}", doctor_jar)
    deleted_status, _ = get_json(base, f"/api/patients/{patient_id}", doctor_jar)
    checks["soft_delete_hides"] = (
        status == 200
        and deleted_status == 404
        and patient_id not in patient_ids(base, doctor_jar, national_id)
    )
    if duplicate_id:
        http_json(base, "DELETE", f"/api/patients/{duplicate_id}", doctor_jar)

    ok = all(checks.get(item) for item in PATIENTS)
    verdict = {
        "ok": ok,
        "checks": {item: bool(checks.get(item)) for item in PATIENTS},
        "base": base,
    }
    if not ok:
        verdict["error"] = "one or more patient checks failed"
    return verdict


def devices_by_id(body):
    """Return the device list keyed by id."""
    return {
        device.get("id"): device
        for device in body.get("devices", [])
        if device.get("id")
    }


def register_device(base, jar, device_id, name):
    """Register one device for the signed-in profile."""
    return http_post(
        base,
        "/api/devices/register",
        jar,
        {
            "deviceId": device_id,
            "platform": "web",
            "name": name,
            "appVersion": "0.1.0",
        },
    )


def sign_in_account(base, jar, email, password):
    """Sign the fixture account in, completing MFA when required."""
    return signin_with_mfa(base, jar, email, password)


def probe_devices(base, password, flow):
    """Exercise device registration, linking, revocation, and re-linking."""
    checks = {}
    email = f"probe-{flow}-admin@example.com"
    jar = http.cookiejar.CookieJar()
    checks["signup_admin"] = signup_or_signin(
        base, jar, email, password, "Probe Devices Admin"
    )
    if not checks["signup_admin"]:
        return {
            "ok": False,
            "checks": {item: False for item in DEVICES},
            "base": base,
            "error": "administrator registration or sign-in failed",
        }

    run = uuid.uuid4().hex
    revoked_device = f"probe-devices-{run}-revoked"
    active_device = f"probe-devices-{run}-active"

    status, body = register_device(base, jar, revoked_device, "Probe Device Revoked")
    checks["register_device"] = (
        status == 200
        and body.get("id") == revoked_device
        and body.get("platform") == "web"
        and bool(body.get("lastSeenAt"))
    )

    status, listed = get_json(base, "/api/devices", jar)
    devices = devices_by_id(listed)
    checks["link_session"] = status == 200 and listed.get("currentDeviceId") == revoked_device
    checks["list_devices"] = (
        status == 200
        and bool(devices.get(revoked_device, {}).get("lastSeenAt"))
        and devices.get(revoked_device, {}).get("revokedAt") is None
    )

    status, _ = http_post(
        base, "/api/devices/revoke", jar, {"deviceId": revoked_device}
    )
    checks["revoke_device"] = status == 200

    status, session = get_json(base, "/api/auth/get-session", jar)
    me_status, _ = get_json(base, "/api/me", jar)
    checks["revoked_session_rejected"] = (
        status == 200 and not session.get("session") and me_status == 401
    )

    signed_in = sign_in_account(base, jar, email, password)
    status, body = register_device(base, jar, active_device, "Probe Device Active")
    list_status, listed = get_json(base, "/api/devices", jar)
    devices = devices_by_id(listed)
    revoked = devices.get(revoked_device, {})
    checks["revoked_device_listed"] = bool(revoked.get("revokedAt"))
    checks["fresh_signin_relink"] = (
        signed_in
        and status == 200
        and body.get("id") == active_device
        and list_status == 200
        and listed.get("currentDeviceId") == active_device
        and active_device in devices
    )

    status, _ = register_device(base, jar, revoked_device, "Probe Device Revoked")
    list_status, listed = get_json(base, "/api/devices", jar)
    checks["revoked_registration_rejected"] = (
        status == 403
        and list_status == 200
        and listed.get("currentDeviceId") == active_device
    )

    http_post(base, "/api/auth/sign-out", jar, {})
    signed_in = sign_in_account(base, jar, email, password)
    status, _ = register_device(base, jar, active_device, "Probe Device Active")
    list_status, listed = get_json(base, "/api/devices", jar)
    checks["idempotent_replay"] = (
        signed_in
        and status == 200
        and list_status == 200
        and listed.get("currentDeviceId") == active_device
        and sum(
            1
            for device in listed.get("devices", [])
            if device.get("id") == active_device
        )
        == 1
    )

    ok = all(checks.get(item) for item in DEVICES)
    verdict = {
        "ok": ok,
        "checks": {item: bool(checks.get(item)) for item in DEVICES},
        "base": base,
    }
    if not ok:
        verdict["error"] = "one or more device checks failed"
    return verdict


def template_document(body):
    """Return one schema-versioned template document for the probe."""
    return {
        "schema_version": 1,
        "letterhead": {
            "logo_asset_id": None,
            "doctor_details": "Dr. Prueba\nMedicina General",
            "clinic_details": "Clínica de prueba\nQuito",
            "colors": {"primary": "#0f6e64", "accent": "#e8b04b"},
        },
        "body": body,
        "footer": "Firma del médico\n{{doctor.name}}",
        "images": [],
        "medications": [
            {
                "name": "Paracetamol",
                "dose": "500 mg",
                "route": "oral",
                "frequency": "cada 8 horas",
                "duration": "3 días",
                "quantity": "9",
                "notes": "",
            }
        ],
    }


def probe_templates(base, password, flow, db_path):
    """Exercise template create, draft edit, publish, immutability, and archive."""
    checks = {}
    admin_email = f"probe-{flow}-admin@example.com"
    doctor_email = f"probe-{flow}-doctor@example.com"
    admin_jar = http.cookiejar.CookieJar()
    doctor_jar = http.cookiejar.CookieJar()
    run = uuid.uuid4().hex

    checks["signup_admin"] = signup_or_signin(
        base, admin_jar, admin_email, password, "Probe Templates Admin"
    )
    status, admin_me = get_json(base, "/api/me", admin_jar)
    checks["admin_me"] = (
        status == 200
        and admin_me.get("role") == "administrator"
        and isinstance(admin_me.get("clinic"), dict)
    )
    if not checks["signup_admin"] or not checks["admin_me"]:
        return {
            "ok": False,
            "checks": {item: bool(checks.get(item)) for item in TEMPLATES},
            "base": base,
            "error": "administrator registration or sign-in failed",
        }

    status, template = http_post(
        base,
        "/api/templates",
        admin_jar,
        {"name": f"Plantilla maestra {run}", "ownerType": "clinic"},
    )
    template_id = template.get("id")
    checks["create_template"] = (
        status == 200
        and bool(template_id)
        and template.get("ownerType") == "clinic"
        and template.get("status") == "draft"
    )

    doctor_profile = staff_profile(base, db_path, admin_jar, doctor_email, "Probe Templates Doctor")
    checks["assign_doctor_role"] = assign_role(
        base, admin_jar, doctor_profile, "doctor"
    )
    checks["doctor_signin"] = signin_with_mfa(base, doctor_jar, doctor_email, password)
    status, doctor_template = http_post(
        base,
        "/api/templates",
        doctor_jar,
        {"name": f"Plantilla médica {run}", "ownerType": "doctor"},
    )
    checks["doctor_create"] = (
        status == 200
        and doctor_template.get("ownerType") == "doctor"
        and bool(doctor_template.get("id"))
    )
    status, _ = http_post(
        base,
        "/api/templates",
        doctor_jar,
        {"name": f"Plantilla prohibida {run}", "ownerType": "clinic"},
    )
    checks["doctor_forbidden_clinic"] = status == 403

    doc = template_document("Paciente: {{patient.name}}")
    status, version = http_post(
        base,
        f"/api/templates/{template_id}/versions",
        admin_jar,
        {"docJson": json.dumps(doc), "theme": json.dumps({"margin_mm": 15})},
    )
    version_id = version.get("id")
    checks["save_draft"] = (
        status == 200
        and bool(version_id)
        and version.get("versionNo") == 1
        and version.get("status") == "draft"
    )

    edited = template_document("Paciente: {{patient.name}} — {{doctor.name}}")
    status, version = http_json(
        base,
        "PUT",
        f"/api/templates/{template_id}/versions/{version_id}",
        admin_jar,
        {"docJson": json.dumps(edited), "theme": json.dumps({"margin_mm": 20})},
    )
    checks["edit_draft"] = (
        status == 200
        and version.get("status") == "draft"
        and "{{doctor.name}}" in version.get("docJson", "")
    )

    status, published = http_post(
        base,
        f"/api/templates/{template_id}/publish",
        admin_jar,
        {"versionId": version_id},
    )
    published_version = published.get("currentVersion") or {}
    checks["publish_version"] = (
        status == 200
        and published.get("status") == "published"
        and published.get("currentVersionId") == version_id
        and published_version.get("status") == "published"
    )

    status, _ = http_json(
        base,
        "PUT",
        f"/api/templates/{template_id}/versions/{version_id}",
        admin_jar,
        {"docJson": json.dumps(template_document("Cambio no permitido"))},
    )
    checks["immutable_refused"] = status == 409

    status, detail = get_json(base, f"/api/templates/{template_id}", admin_jar)
    checks["current_version"] = (
        status == 200 and detail.get("currentVersionId") == version_id
    )
    checks["variables_spec"] = (
        status == 200
        and detail.get("currentVersion", {}).get("variablesSpec") == VARIABLES
    )

    status, archived = http_post(
        base, f"/api/templates/{template_id}/archive", admin_jar, {}
    )
    checks["archive_template"] = (
        status == 200 and archived.get("status") == "archived"
    )
    status, _ = http_post(
        base,
        f"/api/templates/{template_id}/versions",
        admin_jar,
        {"docJson": json.dumps(template_document("Versión tras archivo"))},
    )
    checks["archived_refused"] = status == 409

    ok = all(checks.get(item) for item in TEMPLATES)
    verdict = {
        "ok": ok,
        "checks": {item: bool(checks.get(item)) for item in TEMPLATES},
        "base": base,
    }
    if not ok:
        verdict["error"] = "one or more template checks failed"
    return verdict


def provision_prescription_doctor(base, password, email, admin_jar, doctor_jar, checks, *, db_path=""):
    profile = staff_profile(base, db_path, admin_jar, email, "Probe Doctor")
    checks["assign_doctor"] = assign_role(base, admin_jar, profile, "doctor")
    checks["doctor_signin"] = signin_with_mfa(base, doctor_jar, email, password)
    status, me = get_json(base, "/api/me", doctor_jar)
    checks["doctor_me"] = (
        status == 200 and me.get("role") == "doctor" and bool((me.get("doctor") or {}).get("id"))
    )
    return me


def is_unissued(draft):
    return draft.get("status") == "draft" and all(
        draft.get(field) is None for field in ("rxNumber", "signedAt", "verification")
    )


def issue_fields(prescription):
    return {"expectedRevision": prescription["revision"], "acknowledgeWarnings": True}


def probe_rx(base, password, flow, db_path):
    """Exercise draft replay, ordered items, issuance, correction, and void."""
    checks = {}
    run = uuid.uuid4().hex
    admin_email = "probe-rx-admin@example.com"
    doctor_email = f"probe-{flow}-doctor@example.com"
    admin_jar = http.cookiejar.CookieJar()
    doctor_jar = http.cookiejar.CookieJar()
    verdict_extra = {
        "patient_id": None,
        "template_id": None,
        "prescription_id": None,
        "rx_number": None,
        "code": None,
        "valid_code": None,
        "voided_code": None,
    }

    checks["signup_admin"] = signup_or_signin(
        base, admin_jar, admin_email, password, "Probe Rx Admin"
    )
    status, admin_me = get_json(base, "/api/me", admin_jar)
    checks["admin_me"] = (
        status == 200
        and admin_me.get("role") == "administrator"
        and isinstance(admin_me.get("clinic"), dict)
    )
    if not checks["signup_admin"] or not checks["admin_me"]:
        return {
            "ok": False,
            "checks": {item: False for item in RX},
            "base": base,
            "error": "administrator registration or sign-in failed",
            **verdict_extra,
        }

    provision_prescription_doctor(base, password, doctor_email, admin_jar, doctor_jar, checks, db_path=db_path)
    if not checks["doctor_me"]:
        return {
            "ok": False,
            "checks": {item: bool(checks.get(item)) for item in RX},
            "base": base,
            "error": "doctor bootstrap failed",
            **verdict_extra,
        }

    device_id = f"probe-rx-{run}"
    status, device = register_device(base, doctor_jar, device_id, "Probe Rx Device")
    checks["register_device"] = status == 200 and device.get("id") == device_id

    status, patient = http_post(
        base,
        "/api/patients",
        doctor_jar,
        {
            "fullName": f"Paciente Rx {run}",
            "nationalId": f"9{int(run[:12], 16) % 10**9:09d}",
        },
    )
    patient_id = patient.get("id")
    verdict_extra["patient_id"] = patient_id
    checks["create_patient"] = status == 200 and bool(patient_id)

    status, template = http_post(
        base,
        "/api/templates",
        admin_jar,
        {"name": f"Plantilla Rx {run}", "ownerType": "clinic"},
    )
    template_id = template.get("id")
    verdict_extra["template_id"] = template_id
    checks["create_template"] = status == 200 and bool(template_id)

    doc = template_document("Paciente: {{patient.name}}")
    status, version = http_post(
        base,
        f"/api/templates/{template_id}/versions",
        admin_jar,
        {"docJson": json.dumps(doc), "theme": json.dumps({"margin_mm": 15})},
    )
    version_id = version.get("id")
    checks["save_template_version"] = status == 200 and bool(version_id)
    status, published = http_post(
        base,
        f"/api/templates/{template_id}/publish",
        admin_jar,
        {"versionId": version_id},
    )
    checks["publish_template"] = (
        status == 200 and published.get("currentVersionId") == version_id
    )

    client_id = f"rx-{run}-one"
    draft_payload = {
        "patientId": patient_id,
        "templateVersionId": version_id,
        "clientId": client_id,
        "diagnosis": "Diagnóstico de prueba",
        "validity": "3 días",
        "instructions": "Tomar con alimentos.",
    }
    status, draft = http_post(base, "/api/prescriptions", doctor_jar, draft_payload)
    prescription_id = draft.get("id")
    checks["create_draft"] = (
        status == 200
        and bool(prescription_id)
        and is_unissued(draft)
        and draft.get("clientId") == client_id
    )
    status, replay = http_post(base, "/api/prescriptions", doctor_jar, draft_payload)
    checks["replay_create_idempotent"] = (
        status == 200 and bool(prescription_id) and replay == draft
    )

    item_one_id = str(uuid.uuid4())

    status, item_one = http_post(
        base,
        f"/api/prescriptions/{prescription_id}/items",
        doctor_jar,
        {
            "itemId": item_one_id,
            "expectedRevision": draft.get("revision"),
            "medName": "Paracetamol",
            "dose": "500 mg",
            "route": "oral",
            "frequency": "cada 8 horas",
            "duration": "3 días",
            "quantity": "9",
        },
    )
    checks["add_item_one"] = status == 200 and any(
        item.get("id") == item_one_id for item in item_one.get("items", [])
    )
    item_two_id = str(uuid.uuid4())
    status, item_two = http_post(
        base,
        f"/api/prescriptions/{prescription_id}/items",
        doctor_jar,
        {
            "itemId": item_two_id,
            "expectedRevision": item_one.get("revision"),
            "medName": "Ibuprofeno",
            "dose": "400 mg",
            "route": "oral",
            "frequency": "cada 12 horas",
            "duration": "2 días",
            "quantity": "4",
        },
    )
    checks["add_item_two"] = status == 200 and any(
        item.get("id") == item_two_id for item in item_two.get("items", [])
    )
    seeded_ids = [
        item["id"] for item in item_two.get("items", [])
        if item.get("id") not in (item_one_id, item_two_id)
    ]
    reorder_ids = [item_two_id, item_one_id, *seeded_ids]
    status, ordered = http_post(
        base,
        f"/api/prescriptions/{prescription_id}/items/reorder",
        doctor_jar,
        {"itemIds": reorder_ids, "expectedRevision": item_two.get("revision")},
    )
    items = ordered.get("items", [])
    checks["reorder_items"] = (
        status == 200
        and [item.get("id") for item in items] == reorder_ids
        and [item.get("position") for item in items]
        == list(range(1, len(reorder_ids) + 1))
    )

    path = f"/api/prescriptions/{prescription_id}"
    issue = issue_fields(ordered)
    status, _ = http_post(
        base, f"{path}/sign", doctor_jar,
        {**issue, "expectedRevision": issue["expectedRevision"] - 1},
    )
    detail_status, still_draft = http_json(base, "GET", path, doctor_jar)
    checks["stale_revision_refused"] = (
        status == 409 and detail_status == 200 and still_draft == ordered and is_unissued(still_draft)
    )
    status, signed = http_post(base, f"{path}/sign", doctor_jar, issue)
    rx_number = signed.get("rxNumber")
    verification = signed.get("verification") or {}
    code = verification.get("code")
    verification_status = verification.get("status")
    verdict_extra["prescription_id"] = prescription_id
    verdict_extra["rx_number"] = rx_number
    verdict_extra["code"] = code
    checks["sign_prescription"] = (
        status == 200
        and signed.get("id") == prescription_id
        and signed.get("status") == "signed"
        and isinstance(rx_number, int)
        and rx_number > 0
        and bool(signed.get("signedAt"))
    )
    checks["verification_created"] = (
        bool(code)
        and code != verification.get("codeHash")
        and verification_status == "valid"
    )

    status, replay_sign = http_post(base, f"{path}/sign", doctor_jar, issue)
    checks["replay_sign_idempotent"] = status == 200 and replay_sign == signed

    correction = {
        **issue_fields(signed),
        "clientId": f"rx-{run}-two",
        "diagnosis": "Diagnóstico sintético corregido",
        "validity": "5 días",
        "instructions": "Instrucciones sintéticas corregidas.",
    }
    status, corrected = http_post(base, f"{path}/supersede", doctor_jar, correction)
    corrected_id = corrected.get("id")
    corrected_number = corrected.get("rxNumber")
    corrected_code = (corrected.get("verification") or {}).get("code")
    verdict_extra["valid_code"] = corrected_code
    checks["supersede"] = (
        status == 200
        and bool(corrected_id)
        and corrected_id != prescription_id
        and corrected.get("status") == "signed"
        and corrected.get("supersedesId") == prescription_id
        and all(corrected.get(field) == correction[field] for field in ("diagnosis", "validity", "instructions"))
        and (corrected.get("verification") or {}).get("status") == "valid"
    )
    checks["superseded_number"] = (
        isinstance(corrected_number, int)
        and isinstance(rx_number, int)
        and corrected_number == rx_number + 1
    )
    checks["superseded_code"] = (
        bool(corrected_code) and corrected_code != code
    )
    status, replay_correction = http_post(base, f"{path}/supersede", doctor_jar, correction)
    checks["replay_supersede_idempotent"] = status == 200 and replay_correction == corrected
    status, old = http_json(base, "GET", path, doctor_jar)
    checks["old_superseded"] = (
        status == 200
        and old.get("status") == "superseded"
        and (old.get("verification") or {}).get("status") == "superseded"
    )
    checks["old_code_superseded"] = (
        (old.get("verification") or {}).get("code") == code
    )

    status, third = http_post(
        base,
        "/api/prescriptions",
        doctor_jar,
        {
            "patientId": patient_id,
            "templateVersionId": version_id,
            "clientId": f"rx-{run}-three",
        },
    )
    third_id = third.get("id")
    checks["create_third"] = status == 200 and bool(third_id)
    status, third_with_item = http_post(
        base,
        f"/api/prescriptions/{third_id}/items",
        doctor_jar,
        {"medName": "Loratadina", "dose": "10 mg", "expectedRevision": third.get("revision")},
    )
    status, third_signed = http_post(
        base,
        f"/api/prescriptions/{third_id}/sign",
        doctor_jar,
        issue_fields(third_with_item),
    )
    third_code = (third_signed.get("verification") or {}).get("code")
    verdict_extra["voided_code"] = third_code
    checks["sign_third"] = (
        status == 200
        and third_signed.get("status") == "signed"
        and isinstance(corrected_number, int)
        and third_signed.get("rxNumber") == corrected_number + 1
        and bool(third_code)
    )

    status, voided = http_post(
        base,
        f"/api/prescriptions/{third_id}/void",
        doctor_jar,
        {"voidReason": "Error de dosificación"},
    )
    checks["void_third"] = (
        status == 200
        and voided.get("status") == "voided"
        and voided.get("voidReason") == "Error de dosificación"
    )
    status, third_after = http_json(base, "GET", f"/api/prescriptions/{third_id}", doctor_jar)
    checks["void_status"] = (
        status == 200
        and third_after.get("status") == "voided"
        and (third_after.get("verification") or {}).get("status") == "voided"
    )
    status, old_after = http_json(base, "GET", path, doctor_jar)
    checks["old_code_voided"] = (
        status == 200 and (old_after.get("verification") or {}).get("status") == "superseded"
    )

    ok = all(checks.get(item) for item in RX)
    verdict = {
        "ok": ok,
        "checks": {item: bool(checks.get(item)) for item in RX},
        "base": base,
        **verdict_extra,
    }
    if not ok:
        verdict["error"] = "one or more prescription checks failed"
    return verdict


def hvq_preset_document():
    """Return the v2 HVQ preset document (mirrors hvq_preset_document in forms.rs)."""
    patient_fields = [
        "recetario_type", "issue_date", "issue_time", "patient_national_id",
        "patient_hcl", "patient_name", "patient_age",
    ]

    def panel(title, sections):
        return {"title": title, "sections": sections}

    letterhead = [{"type": "letterhead"}]
    patient = [{"type": "patient_fields", "fields": patient_fields}]
    validity = [{"type": "validity", "label_1_day": "1 DIA", "label_3_days": "3 DIAS"}]
    return {
        "schema_version": 2,
        "page": {"orientation": "landscape", "panel_count": 2},
        "letterhead": {
            "logo_asset_id": None,
            "doctor_details": "{{doctor.name}}\n{{doctor.specialty}}",
            "clinic_details": "{{clinic.name}}\n{{clinic.address}}\nTelf.: {{clinic.phone}}",
            "form_code": "5-189113",
            "colors": {"primary": "#111111", "accent": "#111111"},
        },
        "panels": [
            panel(
                "MEDICACIÓN:",
                letterhead + patient + validity
                + [
                    {"type": "diagnosis", "show_allergies": True},
                    {
                        "type": "medication_table",
                        "style": "full",
                        "header_captions": [
                            "DATOS DEL MEDICAMENTO (DENOMINACIÓN COMÚN INTERNACIONAL (DCI), FORMA FARMACÉUTICA Y CONCENTRACIÓN/DISPOSITIVO MÉDICO (TAMAÑO, CALIBRE, VOLUMEN...))",
                            "CANTIDAD (EN NÚMEROS Y LETRAS)",
                            "DOSIS / POSOLOGÍA",
                            "VÍA DE ADMINISTRACIÓN",
                            "FRECUENCIA DE LA ADMINISTRACIÓN",
                            "DURACIÓN DEL TRATAMIENTO",
                        ],
                        "show_observations": False,
                    },
                    {"type": "reception_block"},
                    {"type": "prescriber_block"},
                    {"type": "signature_qr"},
                ],
            ),
            panel(
                "INDICACIONES:",
                letterhead + patient + validity
                + [
                    {"type": "warning_signs"},
                    {"type": "recommendations"},
                    {"type": "indication_list", "show_observations": True},
                    {"type": "prescriber_block"},
                    {"type": "signature_qr"},
                ],
            ),
        ],
        "images": [],
        "medications": [],
    }

def probe_hvq(base, password, flow, db_path):
    """Exercise the HVQ preset template, HCL/allergies patient, signed HVQ rx."""
    checks = {}
    run = uuid.uuid4().hex
    admin_email = "probe-rx-admin@example.com"
    doctor_email = f"probe-{flow}-doctor@example.com"
    admin_jar = http.cookiejar.CookieJar()
    doctor_jar = http.cookiejar.CookieJar()
    verdict_extra = {
        "patient_id": None,
        "template_id": None,
        "prescription_id": None,
        "rx_number": None,
        "code": None,
    }

    checks["signup_admin"] = signup_or_signin(
        base, admin_jar, admin_email, password, "Probe HVQ Admin"
    )
    status, admin_me = get_json(base, "/api/me", admin_jar)
    checks["admin_me"] = (
        status == 200
        and admin_me.get("role") == "administrator"
        and isinstance(admin_me.get("clinic"), dict)
    )
    if not checks["signup_admin"] or not checks["admin_me"]:
        return {
            "ok": False,
            "checks": {item: False for item in HVQ},
            "base": base,
            "error": "administrator registration or sign-in failed",
            **verdict_extra,
        }

    doctor_me = provision_prescription_doctor(
        base, password, doctor_email, admin_jar, doctor_jar, checks, db_path=db_path
    )
    doctor = doctor_me.get("doctor") or {}
    status, updated_doctor = http_post(
        base, "/api/settings/profile", doctor_jar,
        {
            "displayName": (doctor_me.get("profile") or {}).get("displayName", "Probe HVQ Doctor"),
            "specialty": doctor.get("specialty"),
            "licenseNo": "1803693264",
            "nationalId": doctor.get("nationalId"),
            "phone": doctor.get("phone"),
            "email": doctor.get("email"),
        },
    )
    checks["doctor_license"] = (
        status == 200 and (updated_doctor.get("doctor") or {}).get("licenseNo") == "1803693264"
    )

    status, template = http_post(
        base, "/api/templates", admin_jar,
        {"name": f"HVQ Recetario {run}", "ownerType": "clinic"},
    )
    template_id = template.get("id")
    verdict_extra["template_id"] = template_id
    checks["create_template"] = status == 200 and bool(template_id)

    status, version = http_post(
        base, f"/api/templates/{template_id}/versions", admin_jar,
        {"docJson": json.dumps(hvq_preset_document()), "theme": json.dumps({"margin_mm": 8})},
    )
    version_id = version.get("id")
    checks["save_hvq_version"] = status == 200 and bool(version_id)

    status, published = http_post(
        base, f"/api/templates/{template_id}/publish", admin_jar,
        {"versionId": version_id},
    )
    checks["publish_hvq"] = (
        status == 200 and published.get("currentVersionId") == version_id
    )

    status, patient = http_post(
        base, "/api/patients", doctor_jar,
        {
            "fullName": f"Paciente Sintético HVQ {run[:8]}",
            "nationalId": f"9{int(run[:12], 16) % 10**9:09d}",
            "medicalRecordNo": "722846-774928",
            "allergies": "Penicilina",
            "birthDate": "2006-04-15",
            "sex": "female",
        },
    )
    patient_id = patient.get("id")
    verdict_extra["patient_id"] = patient_id
    checks["create_patient"] = status == 200 and bool(patient_id)
    checks["patient_hcl_allergies"] = (
        patient.get("medicalRecordNo") == "722846-774928"
        and patient.get("allergies") == "Penicilina"
    )

    status, draft = http_post(
        base, "/api/prescriptions", doctor_jar,
        {
            "patientId": patient_id,
            "templateVersionId": version_id,
            "clientId": f"hvq-{run}-one",
            "diagnosis": "ALOPECIA AREATA (CIE-10: L63)\nDERMATITIS NUMULAR (CIE-10: L30.0)",
            "validityDays": 3,
            "warningSigns": "Fiebre mayor a 38.5 °C",
            "instructions": "Reposo e hidratación",
        },
    )
    prescription_id = draft.get("id")
    checks["create_draft"] = status == 200 and bool(prescription_id) and is_unissued(draft)

    item_one_id = str(uuid.uuid4())
    status, item_one = http_post(
        base, f"/api/prescriptions/{prescription_id}/items", doctor_jar,
        {
            "expectedRevision": draft.get("revision"),
            "itemId": item_one_id,
            "medName": "Prednisona 20mg",
            "dose": "20 miligramos",
            "route": "vía oral",
            "frequency": "cada 12 horas",
            "duration": "30 días",
            "quantityNumber": 40,
            "notes": "Aplicar poca cantidad",
        },
    )
    checks["add_item_one"] = status == 200 and any(
        item.get("id") == item_one_id for item in item_one.get("items", [])
    )

    item_two_id = str(uuid.uuid4())
    status, item_two = http_post(
        base, f"/api/prescriptions/{prescription_id}/items", doctor_jar,
        {
            "expectedRevision": item_one.get("revision"),
            "itemId": item_two_id,
            "medName": "Gluconato de Zinc 50mg",
            "dose": "1 tableta",
            "route": "vía oral",
            "frequency": "cada 24 horas",
            "duration": "90 días",
            "quantityNumber": 40,
            "notes": "1 tableta despues de la merienda",
        },
    )
    checks["add_item_two"] = status == 200 and any(
        item.get("id") == item_two_id for item in item_two.get("items", [])
    )

    status, signed = http_post(
        base, f"/api/prescriptions/{prescription_id}/sign", doctor_jar,
        issue_fields(item_two),
    )
    verdict_extra["prescription_id"] = prescription_id
    verdict_extra["rx_number"] = signed.get("rxNumber")
    verdict_extra["code"] = (signed.get("verification") or {}).get("code")
    checks["sign_prescription"] = (
        status == 200 and signed.get("status") == "signed"
        and isinstance(signed.get("rxNumber"), int) and bool(verdict_extra["code"])
    )
    checks["hvq_fields"] = (
        signed.get("validityDays") == 3
        and signed.get("warningSigns") == "Fiebre mayor a 38.5 °C"
        and signed.get("instructions") == "Reposo e hidratación"
    )

    _req = urllib.request.Request(
        base + f"/api/prescriptions/{prescription_id}/preview"
    )
    try:
        with urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(doctor_jar)
        ).open(_req, timeout=10) as _res:
            _preview = json.loads(_res.read() or b"{}")
    except Exception:
        _preview = {}
    preview_variables = {
        item.get("key"): item.get("value")
        for item in _preview.get("variables", [])
        if isinstance(item, dict)
    }
    checks["edad_regex"] = bool(
        re.search(r"\d+a \d+m \d+d", preview_variables.get("patient.age_detail", ""))
    )

    ok = all(checks.get(item) for item in HVQ)
    verdict = {
        "ok": ok,
        "checks": {item: bool(checks.get(item)) for item in HVQ},
        "base": base,
        **verdict_extra,
    }
    if not ok:
        verdict["error"] = "one or more HVQ checks failed"
    return verdict


def probe_sync(base, password, flow, db_path):
    """Replay draft mutations and verify that only explicit issuance assigns a number."""
    checks = {}
    run = uuid.uuid4().hex
    admin_email = "probe-rx-admin@example.com"
    doctor_email = f"probe-{flow}-doctor@example.com"
    admin_jar = http.cookiejar.CookieJar()
    doctor_jar = http.cookiejar.CookieJar()
    verdict_extra = {
        "patient_id": None,
        "template_id": None,
        "prescription_id": None,
        "rx_number": None,
        "code": None,
    }

    checks["signup_admin"] = signup_or_signin(
        base, admin_jar, admin_email, password, "Probe Sync Admin"
    )
    status, admin_me = get_json(base, "/api/me", admin_jar)
    checks["admin_me"] = (
        status == 200
        and admin_me.get("role") == "administrator"
        and isinstance(admin_me.get("clinic"), dict)
    )
    if not checks["signup_admin"] or not checks["admin_me"]:
        return {
            "ok": False,
            "checks": {item: False for item in SYNC},
            "base": base,
            "error": "administrator registration or sign-in failed",
            **verdict_extra,
        }

    provision_prescription_doctor(base, password, doctor_email, admin_jar, doctor_jar, checks, db_path=db_path)

    device_id = f"probe-sync-{run}"
    status, device = register_device(base, doctor_jar, device_id, "Probe Sync Device")
    checks["register_device"] = status == 200 and device.get("id") == device_id

    status, patient = http_post(
        base, "/api/patients", doctor_jar,
        {"fullName": f"Paciente Sync {run}", "nationalId": f"9{int(run[:12], 16) % 10**9:09d}"},
    )
    patient_id = patient.get("id")
    verdict_extra["patient_id"] = patient_id
    checks["create_patient"] = status == 200 and bool(patient_id)

    status, template = http_post(
        base, "/api/templates", admin_jar,
        {"name": f"Plantilla Sync {run}", "ownerType": "clinic"},
    )
    template_id = template.get("id")
    verdict_extra["template_id"] = template_id
    checks["create_template"] = status == 200 and bool(template_id)

    doc = template_document("Paciente: {{patient.name}}")
    status, version = http_post(
        base, f"/api/templates/{template_id}/versions", admin_jar,
        {"docJson": json.dumps(doc), "theme": json.dumps({"margin_mm": 15})},
    )
    version_id = version.get("id")
    checks["save_template_version"] = status == 200 and bool(version_id)
    status, published = http_post(
        base, f"/api/templates/{template_id}/publish", admin_jar,
        {"versionId": version_id},
    )
    checks["publish_template"] = (
        status == 200 and published.get("currentVersionId") == version_id
    )

    draft_payload = {
        "patientId": patient_id,
        "templateVersionId": version_id,
        "clientId": f"sync-{run}",
        "diagnosis": "Diagnóstico de sincronización",
        "validity": "3 días",
        "seedTemplateMedications": False,
    }
    status, draft = http_post(base, "/api/prescriptions", doctor_jar, draft_payload)
    prescription_id = draft.get("id")
    checks["create_draft"] = status == 200 and bool(prescription_id) and is_unissued(draft)
    status, replay = http_post(base, "/api/prescriptions", doctor_jar, draft_payload)
    checks["replay_create_idempotent"] = status == 200 and bool(prescription_id) and replay == draft

    path = f"/api/prescriptions/{prescription_id}"
    edit = {
        "expectedRevision": draft.get("revision"),
        "operationId": str(uuid.uuid4()),
        "diagnosis": "Diagnóstico sintético actualizado",
        "validity": "3 días",
        "instructions": "Tomar con alimentos.",
    }
    status, edited = http_json(base, "PUT", path, doctor_jar, edit)
    checks["draft_edit"] = status == 200 and edited.get("diagnosis") == edit["diagnosis"]
    status, replay_edit = http_json(base, "PUT", path, doctor_jar, edit)

    item = {
        "expectedRevision": edited.get("revision"),
        "operationId": str(uuid.uuid4()),
        "itemId": str(uuid.uuid4()),
        "medName": "Paracetamol",
        "dose": "500 mg",
    }
    item_status, with_item = http_post(base, f"{path}/items", doctor_jar, item)
    checks["add_item"] = item_status == 200 and [
        (row.get("id"), row.get("medName"), row.get("dose")) for row in with_item.get("items", [])
    ] == [(item["itemId"], item["medName"], item["dose"])]
    replay_status, replay_item = http_post(base, f"{path}/items", doctor_jar, item)
    checks["replay_draft_changes"] = (
        status == 200 and replay_edit == edited
        and replay_status == 200 and replay_item == with_item
    )

    status, acknowledged = http_json(base, "GET", path, doctor_jar)
    list_status, listing = http_json(base, "GET", f"/api/prescriptions?patientId={patient_id}", doctor_jar)
    checks["draft_stays_unissued"] = (
        status == 200 and acknowledged == with_item and is_unissued(acknowledged)
        and list_status == 200
        and [row.get("id") for row in listing.get("prescriptions", [])] == [prescription_id]
    )
    issue = issue_fields(acknowledged)
    status, signed = http_post(base, f"{path}/sign", doctor_jar, issue)
    rx_number = signed.get("rxNumber")
    code = (signed.get("verification") or {}).get("code")
    verdict_extra.update(prescription_id=prescription_id, rx_number=rx_number, code=code)
    checks["explicit_issue"] = (
        status == 200 and signed.get("id") == prescription_id and signed.get("status") == "signed"
        and isinstance(rx_number, int) and rx_number > 0 and bool(signed.get("signedAt")) and bool(code)
    )
    status, replay_sign = http_post(base, f"{path}/sign", doctor_jar, issue)
    checks["replay_sign_idempotent"] = status == 200 and replay_sign == signed
    if code:
        status, verification = get_json(
            base, f"/api/verify/{urllib.parse.quote(code, safe='')}", http.cookiejar.CookieJar()
        )
        checks["verification_valid"] = (
            status == 200 and verification.get("status") == "valid"
            and verification.get("rxNumber") == rx_number
        )

    status, state = get_json(base, "/api/sync/state?since=999999999", doctor_jar)
    checks["sync_state_ok"] = (
        status == 200
        and isinstance(state.get("cursor"), int)
        and state.get("events") == []
        and set(state) == {"serverTime", "cursor", "version", "events"}
    )
    if checks["sync_state_ok"]:
        cursor = state["cursor"]
        status, state_since = get_json(
            base, f"/api/sync/state?since={cursor - 1}", doctor_jar
        )
        events = state_since.get("events", [])
        checks["sync_state_ok"] = (
            status == 200
            and len(events) == 1
            and events[0].get("cursor") == cursor
            and events[0].get("action") == "change"
            and events[0].get("entityId") == ""
            and "patientName" not in json.dumps(events[0])
            and "diagnosis" not in json.dumps(events[0])
        )

    stream_ok = False
    req = urllib.request.Request(base + "/api/sync/events")
    try:
        with urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(doctor_jar)
        ).open(req, timeout=6) as res:
            stream_ok = (
                res.status == 200
                and "text/event-stream" in res.headers.get("Content-Type", "")
            )
            if stream_ok:
                for _ in range(5):
                    line = res.readline()
                    if b"keepalive" in line:
                        break
                else:
                    stream_ok = False
    except OSError:
        stream_ok = False
    checks["sync_events_stream"] = stream_ok

    ok = all(checks.get(item) for item in SYNC)
    verdict = {
        "ok": ok,
        "checks": {item: bool(checks.get(item)) for item in SYNC},
        "base": base,
        **verdict_extra,
    }
    if not ok:
        verdict["error"] = "one or more sync checks failed"
    return verdict


PHI_KEYS = [
    "patientName", "patientId", "patientNationalId", "nationalId", "cedula",
    "diagnosis", "medications", "medName", "codeHash", "notes",
]


def probe_verify(base, password, db_path):
    """Run the rx fixtures, then check the public verification endpoint unauthenticated."""
    checks = {}
    fixtures = probe_rx(base, password, "verify", db_path)
    checks["rx_fixtures"] = bool(fixtures.get("ok"))
    valid_code = fixtures.get("valid_code")
    superseded_code = fixtures.get("code")
    voided_code = fixtures.get("voided_code")
    if not checks["rx_fixtures"] or not valid_code or not superseded_code or not voided_code:
        return {
            "ok": False,
            "checks": {item: False for item in VERIFY},
            "base": base,
            "rx_checks": fixtures.get("checks"),
            "error": "rx fixtures failed",
        }
    jar = http.cookiejar.CookieJar()

    def verify(code):
        path = "/api/verify/" + urllib.parse.quote(code, safe="")
        return get_json(base, path, jar)

    status, valid = verify(valid_code)
    checks["valid_status"] = status == 200 and valid.get("status") == "valid"
    checks["valid_fields"] = (
        valid.get("status") == "valid"
        and bool(valid.get("doctorName"))
        and bool(valid.get("issuedAt"))
        and isinstance(valid.get("rxNumber"), int)
        and valid.get("rxNumber", 0) > 0
    )
    status, voided = verify(voided_code)
    checks["voided_status"] = status == 200 and voided.get("status") == "voided"
    status, superseded = verify(superseded_code)
    checks["superseded_status"] = (
        status == 200 and superseded.get("status") == "superseded"
    )
    status, missing = verify("AAAA-0000-0000-0000")
    checks["not_found_status"] = (
        status == 200
        and missing.get("status") == "not found"
        and missing.get("doctorName") is None
        and missing.get("rxNumber") is None
    )
    bodies = [valid, voided, superseded, missing]
    checks["no_phi"] = all(
        not any(key in body for key in PHI_KEYS)
        and "Paciente Rx" not in json.dumps(body)
        and "Diagnóstico de prueba" not in json.dumps(body)
        and "Paracetamol" not in json.dumps(body)
        for body in bodies
    )
    limited = False
    for _ in range(40):
        status, _ = verify("AAAA-0000-0000-0000")
        if status == 429:
            limited = True
            break
    checks["rate_limited"] = limited
    ok = all(checks.get(item) for item in VERIFY)
    verdict = {
        "ok": ok,
        "checks": {item: bool(checks.get(item)) for item in VERIFY},
        "base": base,
        "rx_checks": fixtures.get("checks"),
        "code": valid_code,
        "rx_number": valid.get("rxNumber"),
    }
    if not ok:
        verdict["error"] = "one or more verification checks failed"
    return verdict


def get_headers(base, path, jar):
    """Return (status, headers dict) for a GET."""
    req = urllib.request.Request(base + path)
    try:
        with urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(jar)
        ).open(req, timeout=10) as res:
            return res.status, dict(res.headers.items())
    except urllib.error.HTTPError as exc:
        return exc.code, dict(exc.headers.items())


def raw_post(base, path, payload, jar, origin=None):
    """POST JSON with an explicit Origin, or none when origin is None."""
    body = json.dumps(payload).encode()
    req = urllib.request.Request(base + path, data=body, method="POST")
    req.add_header("Content-Type", "application/json")
    if origin is not None:
        req.add_header("Origin", origin)
    try:
        with urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(jar)
        ).open(req, timeout=10) as res:
            return res.status, json.loads(res.read() or b"{}")
    except urllib.error.HTTPError as exc:
        try:
            return exc.code, json.loads(exc.read() or b"{}")
        except ValueError:
            return exc.code, {}


def probe_security(base, password, flow, db_path):
    """Check token hygiene, uniform errors, Origin, headers, MFA, rotation, audit, rate limit."""
    checks = {}
    admin_email = f"probe-{flow}-admin@example.com"
    doctor_email = f"probe-{flow}-doctor@example.com"
    nursing_email = f"probe-{flow}-nursing@example.com"
    admin_jar = http.cookiejar.CookieJar()
    doctor_jar = http.cookiejar.CookieJar()
    nursing_jar = http.cookiejar.CookieJar()

    checks["signup_admin"] = signup_or_signin(
        base, admin_jar, admin_email, password, "Probe Security Admin"
    )
    _, session = get_json(base, "/api/auth/get-session", admin_jar)
    if (session.get("session") or {}).get("assurance") != "mfa_verified":
        enroll_mfa(base, admin_jar, admin_email, password)
    fresh_admin = http.cookiejar.CookieJar()
    status, data = http_post(
        base, "/api/auth/sign-in/email", fresh_admin,
        {"email": admin_email, "password": password, "rememberMe": True},
    )
    checks["token_hidden_before_mfa"] = (
        data.get("mfaRequired") is True
        and "token" not in data
        and not has_session_cookie(fresh_admin)
    )
    checks["mfa_completed"] = complete_mfa(
        base, fresh_admin, admin_email, data.get("mfaTicket", "")
    )
    unknown_status, unknown_data = http_post(
        base, "/api/auth/sign-in/email", http.cookiejar.CookieJar(),
        {"email": "probe-security-unknown@example.com", "password": password},
    )
    wrong_status, wrong_data = http_post(
        base, "/api/auth/sign-in/email", http.cookiejar.CookieJar(),
        {"email": admin_email, "password": "WrongPass123!"},
    )
    checks["uniform_errors"] = (
        unknown_status == wrong_status and unknown_data == wrong_data
    )
    foreign_status, _ = raw_post(
        base, "/api/auth/sign-in/email",
        {"email": nursing_email, "password": password},
        http.cookiejar.CookieJar(), origin="https://evil.example",
    )
    checks["foreign_origin_rejected"] = foreign_status == 403
    missing_status, _ = raw_post(
        base, "/api/auth/sign-in/email",
        {"email": admin_email, "password": password},
        http.cookiejar.CookieJar(), origin=None,
    )
    checks["missing_origin_accepted"] = missing_status == 200
    _, headers = get_headers(base, "/login", http.cookiejar.CookieJar())
    lowered = {key.lower(): value for key, value in headers.items()}
    checks["security_headers"] = (
        "wasm-unsafe-eval" in lowered.get("content-security-policy", "")
        and lowered.get("x-content-type-options") == "nosniff"
        and "referrer-policy" in lowered
    )
    doctor_profile = staff_profile(base, db_path, admin_jar, doctor_email, "Probe Security Doctor")
    doctor_assigned = assign_role(base, admin_jar, doctor_profile, "doctor")
    doctor_signed_in = signin_with_mfa(base, doctor_jar, doctor_email, password)
    _, session = get_json(base, "/api/auth/get-session", doctor_jar)
    doctor_enrolled = doctor_assigned and doctor_signed_in and (
        (session.get("session") or {}).get("assurance") == "mfa_verified"
        or enroll_mfa(base, doctor_jar, doctor_email, password)
    )
    fresh_doctor = http.cookiejar.CookieJar()
    status, data = http_post(
        base, "/api/auth/sign-in/email", fresh_doctor,
        {"email": doctor_email, "password": password, "rememberMe": True},
    )
    checks["doctor_mfa"] = (
        doctor_enrolled
        and data.get("mfaRequired") is True
        and complete_mfa(base, fresh_doctor, doctor_email, data.get("mfaTicket", ""))
    )
    nursing_profile = staff_profile(base, db_path, admin_jar, nursing_email, "Probe Security Nursing")
    nursing_assigned = assign_role(base, admin_jar, nursing_profile, "nursing")
    status, data = http_post(
        base, "/api/auth/sign-in/email", nursing_jar,
        {"email": nursing_email, "password": password, "rememberMe": True},
    )
    me_status, nursing_me = get_json(base, "/api/me", nursing_jar)
    checks["nursing_no_mfa"] = (
        nursing_assigned
        and not data.get("mfaRequired")
        and cookie_session_ok(status, data, nursing_jar)
        and me_status == 200
        and nursing_me.get("role") == "nursing"
    )
    second_doctor = http.cookiejar.CookieJar()
    second_signed_in = signin_with_mfa(base, second_doctor, doctor_email, password)
    change_status, _ = http_post(
        base, "/api/auth/change-password", doctor_jar,
        {"currentPassword": password, "newPassword": password},
    )
    _, second_session = get_json(base, "/api/auth/get-session", second_doctor)
    _, first_session = get_json(base, "/api/auth/get-session", doctor_jar)
    checks["password_change_rotates"] = (
        second_signed_in
        and change_status == 200
        and not second_session.get("session")
        and bool(first_session.get("session"))
    )
    signin_status, signin_data = get_json(base, "/api/audit?action=sign_in", admin_jar)
    verify_status, verify_data = get_json(base, "/api/audit?action=mfa_verify", admin_jar)
    change_status, change_data = get_json(base, "/api/audit?action=change_password", admin_jar)
    audit_status = signin_status
    actions = [row.get("action") for row in signin_data.get("audit", [])]
    actions += [row.get("action") for row in verify_data.get("audit", [])]
    actions += [row.get("action") for row in change_data.get("audit", [])]
    checks["audit_listed"] = (
        signin_status == 200
        and verify_status == 200
        and change_status == 200
        and ("sign_in" in actions or "mfa_verify" in actions)
        and "change_password" in actions
    )
    forbidden_status, _ = get_json(base, "/api/audit", doctor_jar)
    checks["audit_admin_only"] = forbidden_status == 403
    limited = False
    for _ in range(60):
        status, _ = http_post(
            base, "/api/auth/sign-in/email", http.cookiejar.CookieJar(),
            {"email": "probe-security-unknown@example.com", "password": password},
        )
        if status == 429:
            limited = True
            break
    checks["rate_limited"] = limited
    ok = all(checks.get(item) for item in SECURITY)
    verdict = {
        "ok": ok,
        "checks": {item: bool(checks.get(item)) for item in SECURITY},
        "base": base,
    }
    if not ok:
        verdict["error"] = "one or more security checks failed"
    return verdict

def probe(base, email, password, name, flow, db_path=""):
    """Run the page + auth probes against base; return the verdict dict."""
    if flow == "roles":
        return probe_roles(base, password, flow, db_path)
    if flow == "patients":
        return probe_patients(base, password, flow, db_path)
    if flow == "devices":
        return probe_devices(base, password, flow)
    if flow == "templates":
        return probe_templates(base, password, flow, db_path)
    if flow == "rx":
        return probe_rx(base, password, flow, db_path)
    if flow == "hvq":
        return probe_hvq(base, password, flow, db_path)
    if flow == "verify":
        return probe_verify(base, password, db_path)
    if flow == "sync":
        return probe_sync(base, password, flow, db_path)
    if flow == "security":
        return probe_security(base, password, flow, db_path)

    checks = {}
    jar = http.cookiejar.CookieJar()

    def signin():
        return signin_with_mfa(base, jar, email, password)

    if flow == "signin":
        checks["signin"] = signin()
        status, data = get_json(base, "/api/auth/get-session", jar)
        checks["session"] = status == 200 and bool(data.get("session"))
        ordered = SIGNIN
    else:
        status, body = http_get(base, "/", jar)
        checks["home"] = status == 200 and b"<title>intermed.ec</title>" in body
        status, _ = http_get(base, "/login", jar)
        checks["login"] = status == 200
        status, _ = http_get(base, "/dashboard", jar)
        checks["dashboard"] = status == 200
        signup_status, _ = signup_clinic(base, jar, email, password, name)
        status, data = get_json(base, "/api/auth/get-session", jar)
        checks["signup"] = (
            signup_status == 201 and status == 200
            and (data.get("session") or {}).get("assurance") == "password_only"
        )
        checks["enroll"] = checks["signup"] and enroll_mfa(base, jar, email, password)
        status, data = get_json(base, "/api/auth/get-session", jar)
        checks["session"] = status == 200 and (data.get("session") or {}).get("assurance") == "mfa_verified"
        status, data = http_post(base, "/api/auth/sign-out", jar, {})
        checks["signout"] = status == 200 and data.get("success") is True
        status, data = get_json(base, "/api/auth/get-session", jar)
        checks["session_after_signout"] = status == 200 and data in (None, {})
        checks["signin"] = signin()
        ordered = FULL

    ok = all(checks.get(item) for item in ordered)
    verdict = {"ok": ok, "checks": {item: bool(checks.get(item)) for item in ordered}, "base": base}
    if not ok:
        verdict["error"] = "one or more checks failed"
    return verdict


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True)
    parser.add_argument("--email", default="probe@example.com")
    parser.add_argument("--password", default="ProbePass123!")
    parser.add_argument("--name", default="Probe Tester")
    parser.add_argument(
        "--flow",
        choices=["full", "signin", "roles", "patients", "devices", "templates", "rx", "hvq", "verify", "sync", "security"],
        default="full",
    )
    parser.add_argument("--db", default="")
    args = parser.parse_args()
    return probe(
        args.base, args.email, args.password, args.name, args.flow, args.db
    )


if __name__ == "__main__":
    try:
        result = main()
    except Exception as exc:
        print(json.dumps({"error": str(exc)}))
        sys.exit(1)
    print(json.dumps(result))
    sys.exit(0 if result.get("ok") else 1)
