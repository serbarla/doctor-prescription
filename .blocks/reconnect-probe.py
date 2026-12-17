#!/usr/bin/env python3
# /// block
# name = "reconnect-probe"
# summary = "Replay desktop drafts on reconnect; verify explicit issuance, the final PDF, and its QR."
# effects = "network"
# example = ["--port", "8123"]
# matches = ['/api/prescriptions/:id/pdf', '/api/devices/register']
#
# [returns]
# keys = ["ok", "checks", "prescription_id", "rx_number", "code", "qr_payload", "gui_screenshot"]
# doc = "On macOS, seed synthetic drafts and a patient mutation in an isolated desktop store, verify oldest-first server replay without issuance, then explicitly issue one acknowledged draft and inspect and verify its PDF QR. The optional screenshot path is retained only with --data-dir."
#
# [params]
# port = { type = "int", default = 8123, min = 1, max = 65535, help = "port the throwaway server listens on" }
# password = { type = "str", default = "ProbePass123!", help = "password shared by the probe accounts" }
# binary = { type = "path", default = "persona-sanus/target/debug/persona-sanus", help = "desktop binary built with --no-default-features --features desktop" }
# server-binary = { type = "path", default = "persona-sanus/target/dx/persona-sanus/release/web/server", help = "release server binary built by dx build --release --fullstack" }
# data-dir = { type = "path", default = "", help = "parent directory for a fresh probe store and GUI screenshot; a throwaway directory is used otherwise" }
# timeout = { type = "int", default = 90, min = 5, max = 600, help = "seconds to wait for the GUI drain" }
#
# [provenance]
# created = "2026-11-13"
# source = "spec 11-K divergence 1"
# ///
"""Verify desktop draft reconnect and explicit online issuance against an isolated stack."""
import hashlib
import http.cookiejar
import importlib.util
import json
import os
import secrets
import signal
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.request
import uuid

GRACE = 5
A4 = (595.28, 841.89)


def load_block(name):
    """Load a sibling block module by file name and return it."""
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), name)
    spec = importlib.util.spec_from_file_location(name[:-3].replace("-", "_"), path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def rfc3339(moment):
    """Format a unix timestamp as RFC3339 UTC with Z suffix."""
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(moment))


def session_token(jar):
    """Return the persona_session cookie value or empty string."""
    for cookie in jar:
        if cookie.name == "persona_session" and cookie.value:
            return cookie.value
    return ""


def wait_health(base, proc, timeout):
    """Poll the health endpoint until it answers 200."""
    deadline = time.time() + timeout
    while time.time() < deadline and proc.poll() is None:
        try:
            with urllib.request.urlopen(base + "/health", timeout=2) as response:
                if response.status == 200:
                    return True
        except Exception:
            time.sleep(0.5)
    return False


def launch_gui(binary, base, data_dir, home, cwd):
    """Launch the desktop binary detached with the probe origin and data dir."""
    env = dict(
        os.environ,
        HOME=home,
        PERSONA_SERVER_ORIGIN=base,
        PERSONA_LOCAL_DATA_DIR=data_dir,
    )
    proc = subprocess.Popen(
        [binary],
        cwd=cwd,
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    return proc


def stop_gui(proc):
    """SIGTERM the GUI process group without raising."""
    try:
        os.killpg(os.getpgid(proc.pid), signal.SIGTERM)
    except (ProcessLookupError, PermissionError):
        return
    try:
        proc.wait(timeout=GRACE)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(os.getpgid(proc.pid), signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            pass


def screenshot_window(pid, path):
    script = """
ObjC.import('CoreGraphics');
function run(argv) {
    var windows = ObjC.deepUnwrap($.CGWindowListCopyWindowInfo(1, 0));
    var window = windows.find(w => w.kCGWindowOwnerPID === Number(argv[0]) && w.kCGWindowLayer === 0);
    return window ? String(window.kCGWindowNumber) : '';
}
"""
    result = subprocess.run(
        ["osascript", "-l", "JavaScript", "-e", script, str(pid)],
        capture_output=True, text=True, timeout=10,
    )
    window = result.stdout.strip()
    if result.returncode != 0 or not window.isdigit():
        return False
    shot = subprocess.run(
        ["screencapture", "-o", "-x", "-l", window, path],
        capture_output=True, timeout=30,
    )
    return shot.returncode == 0 and os.path.isfile(path) and os.path.getsize(path) > 0


def uuid7():
    return str(uuid.UUID(int=(
        ((time.time_ns() // 1_000_000) << 80) | (7 << 76)
        | (secrets.randbits(12) << 64) | (2 << 62) | secrets.randbits(62)
    )))


def outbox_statuses(db_path):
    with sqlite3.connect(db_path) as conn:
        return conn.execute("SELECT operation, status FROM outbox ORDER BY created_at").fetchall()


def wait_drained(db_path, timeout):
    """Poll until every outbox row is synced; return statuses list."""
    deadline = time.time() + timeout
    rows = []
    while time.time() < deadline:
        try:
            rows = outbox_statuses(db_path)
        except sqlite3.OperationalError:
            rows = []
        if rows and (all(status == "synced" for _, status in rows)
                     or any(status == "failed" for _, status in rows)):
            return rows
        time.sleep(1)
    return rows


def seed_local_db(db_path, meta, rows, drafts, edit, item):
    with sqlite3.connect(db_path) as conn:
        at = rfc3339(time.time())
        identity = json.loads(meta["session_profile"])
        scope = json.dumps([
            json.loads(meta["session_user"])["id"],
            identity["profile"]["id"],
            identity["clinic"]["id"],
            identity["role"],
            identity["doctor"]["id"],
        ], separators=(",", ":"))
        for draft in drafts:
            id_ = draft["prescriptionId"]
            meta[f"draft_sync:{id_}"] = json.dumps(
                {"state": "pending", "base": None, "baseRevision": None, "localOnly": True}
            )
            meta[f"prescription_scope:{id_}"] = scope
            conn.execute(
                "INSERT INTO prescriptions (id, patient_id, doctor_id, clinic_id, template_version_id,"
                " diagnosis, validity, instructions, client_id, created_at, updated_at, created_by)"
                " VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                (
                    id_, draft["patientId"], draft["doctorId"], draft["clinicId"], draft["templateVersionId"],
                    edit["diagnosis"] if id_ == edit["prescriptionId"] else draft["diagnosis"],
                    draft["validity"], draft["instructions"], draft["clientId"], at, at, draft["createdBy"],
                ),
            )
        conn.execute(
            "INSERT INTO prescription_items (id, prescription_id, position, med_name, dose,"
            " created_at, updated_at, created_by) VALUES (?, ?, 1, ?, ?, ?, ?, ?)",
            (item["itemId"], item["prescriptionId"], item["medName"], item["dose"], at, at, item["createdBy"]),
        )
        for key, value in meta.items():
            conn.execute(
                "INSERT OR REPLACE INTO sync_meta (key, value, updated_at) VALUES (?, ?, ?)",
                (key, value, rfc3339(time.time())),
            )
        base = time.time()
        for index, (operation, entity_type, entity_id, payload) in enumerate(rows):
            at = rfc3339(base + index)
            conn.execute(
                "INSERT INTO outbox (id, operation, entity_type, entity_id, payload_json,"
                " status, attempts, next_retry_at, last_error, created_at, updated_at)"
                " VALUES (?, ?, ?, ?, ?, 'pending', 0, NULL, NULL, ?, ?)",
                (
                    uuid7(),
                    operation,
                    entity_type,
                    entity_id,
                    json.dumps(payload),
                    at,
                    at,
                ),
            )


def audit_actions(db_path, patient_client_id, first_id, second_id, item_id):
    with sqlite3.connect(db_path) as conn:
        patient = conn.execute("SELECT id FROM patients WHERE client_id = ?", (patient_client_id,)).fetchone()
        return conn.execute(
            "SELECT action, entity_id FROM audit_log WHERE entity_id IN (?, ?, ?, ?)"
            " AND action IN ('create_patient', 'create_prescription', 'update_prescription',"
            " 'upsert_prescription_item', 'sign_prescription') ORDER BY rowid",
            (patient[0] if patient else None, first_id, second_id, item_id),
        ).fetchall()


def probe(port, password, binary, server_binary, data_dir, timeout):
    """Run the full reconnect verification; return the verdict dict."""
    checks = {}
    base = f"http://127.0.0.1:{port}"
    app_dir = os.path.abspath("persona-sanus")
    binary = os.path.abspath(binary)
    server_binary = os.path.abspath(server_binary)
    if data_dir:
        os.makedirs(data_dir, exist_ok=True)
        data_dir = os.path.abspath(tempfile.mkdtemp(prefix="reconnect-desktop-", dir=data_dir))
        own_data_dir = None
    else:
        own_data_dir = tempfile.TemporaryDirectory(prefix="reconnect-desktop-")
        data_dir = own_data_dir.name
    screenshot = os.path.join(data_dir, "gui.png")
    verdict_extra = {
        "prescription_id": None,
        "rx_number": None,
        "code": None,
        "qr_payload": None,
        "gui_screenshot": "",
    }
    probe_mod = load_block("persona-probe.py")
    pdf_mod = load_block("pdf-probe.py")
    tmpdir = tempfile.TemporaryDirectory(prefix="reconnect-server-")
    database_url = f"sqlite://{tmpdir.name}/server.db"
    gui = None
    server = None

    try:
        probe_mod.MFA_SECRETS_PATH = os.path.join(tmpdir.name, "mfa-secrets.json")
        checks["binaries"] = os.path.isfile(binary) and os.path.isfile(server_binary)
        if not checks["binaries"]:
            return {"ok": False, "checks": checks, "error": "binary missing", **verdict_extra}
        with socket.socket() as port_check:
            port_check.bind(("127.0.0.1", port))
        env = dict(
            os.environ,
            DATABASE_URL=database_url,
            PERSONA_ENV="",
            PERSONA_COOKIE_SECURE="false",
            RUSTAUTH_SECRET=secrets.token_hex(24),
            IP="127.0.0.1",
            PORT=str(port),
            PUBLIC_BASE_URL=base,
        )
        server = subprocess.Popen(
            [server_binary],
            cwd=app_dir,
            env=env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        checks["health"] = wait_health(base, server, 60)
        if not checks["health"]:
            checks["seed"] = checks["gui_window"] = checks["drain"] = False
            return {"ok": False, "checks": checks, "error": "server never healthy", **verdict_extra}

        run = uuid.uuid4().hex
        admin_email = f"probe-reconnect-admin_{run[:8]}@example.com"
        doctor_email = f"probe-reconnect-doctor_{run[:8]}@example.com"
        admin_jar = http.cookiejar.CookieJar()
        doctor_jar = http.cookiejar.CookieJar()
        checks["signup_admin"] = probe_mod.signup_or_signin(
            base, admin_jar, admin_email, password, "Probe Reconnect Admin"
        )
        me = probe_mod.provision_prescription_doctor(
            base, password, doctor_email, admin_jar, doctor_jar, checks,
            db_path=database_url,
        )
        if not all(checks[key] for key in ("signup_admin", "doctor_signin", "assign_doctor", "doctor_me")):
            checks["seed"] = checks["gui_window"] = checks["drain"] = False
            return {"ok": False, "checks": checks, "error": "account provisioning failed", **verdict_extra}

        home = os.path.join(tmpdir.name, "home")
        device_dir = os.path.join(home, "Library", "Application Support", "PersonaSanus")
        os.makedirs(device_dir)
        device_id = uuid7()
        with open(os.path.join(device_dir, "device_id"), "w") as handle:
            handle.write(device_id)
        status, device = probe_mod.http_post(base, "/api/devices/register", doctor_jar, {
            "deviceId": device_id, "platform": "macos", "name": "Probe Reconnect Device",
        })
        checks["register_device"] = status == 200 and device.get("id") == device_id
        status, patient = probe_mod.http_post(
            base, "/api/patients", doctor_jar,
            {"fullName": f"Paciente Reconexión {run[:6]}", "nationalId": f"9{int(run[:12], 16) % 10**9:09d}"},
        )
        patient_id = patient.get("id")
        checks["seed_patient"] = status == 200 and bool(patient_id)
        status, template = probe_mod.http_post(
            base, "/api/templates", admin_jar,
            {"name": f"Plantilla Reconexión {run[:6]}", "ownerType": "clinic"},
        )
        template_id = template.get("id")
        doc = probe_mod.template_document(
            "Paciente: {{patient.name}}\nNúmero de receta: {{prescription.number}}"
        )
        status, version = probe_mod.http_post(
            base, f"/api/templates/{template_id}/versions", admin_jar,
            {"docJson": json.dumps(doc), "theme": json.dumps({"margin_mm": 15})},
        )
        version_id = version.get("id")
        status, published = probe_mod.http_post(
            base, f"/api/templates/{template_id}/publish", admin_jar,
            {"versionId": version_id},
        )
        checks["seed_template"] = (
            status == 200 and published.get("currentVersionId") == version_id
        )

        def make_draft(id_):
            return {
                "prescriptionId": id_,
                "patientId": patient_id,
                "templateVersionId": version_id,
                "clientId": id_,
                "clinicId": me["clinic"]["id"],
                "doctorId": me["doctor"]["id"],
                "createdBy": me["profile"]["id"],
                "diagnosis": "Diagnóstico sintético inicial",
                "validity": "3 días",
                "instructions": "Tomar con alimentos.",
                "seedTemplateMedications": False,
            }

        if not all(checks[name] for name in ("register_device", "seed_patient", "seed_template")):
            return {"ok": False, "checks": checks, "error": "fixture seeding failed", **verdict_extra}
        id_a, id_b = uuid7(), uuid7()
        payload_a, payload_b = make_draft(id_a), make_draft(id_b)
        token = session_token(doctor_jar)
        status, session = probe_mod.get_json(base, "/api/auth/get-session", doctor_jar)
        user_json = (session or {}).get("user")
        session_meta = (session or {}).get("session") or {}
        assurance = session_meta.get("assurance")
        expires_at = session_meta.get("expiresAt")
        checks["session"] = (
            status == 200 and bool(token) and isinstance(user_json, dict)
            and assurance in ("password_only", "mfa_verified") and bool(expires_at)
        )
        if not checks["session"]:
            return {"ok": False, "checks": checks, "error": "missing server session assurance", **verdict_extra}

        local_db = os.path.join(data_dir, "desktop-local.sqlite")
        gui = launch_gui(binary, base, data_dir, home, app_dir)
        deadline = time.time() + 30
        while time.time() < deadline and gui.poll() is None and not os.path.isfile(local_db):
            time.sleep(0.5)
        stop_gui(gui)
        gui = None
        checks["schema_boot"] = os.path.isfile(local_db)
        if not checks["schema_boot"]:
            checks["seed"] = checks["gui_window"] = checks["drain"] = False
            return {"ok": False, "checks": checks, "error": "first GUI boot created no local DB", **verdict_extra}

        patient_client_id = uuid7()
        edit = {
            "prescriptionId": id_a,
            "createdBy": me["profile"]["id"],
            "diagnosis": "Diagnóstico sintético editado sin conexión",
            "validity": payload_a["validity"],
            "instructions": payload_a["instructions"],
        }
        item = {
            "prescriptionId": id_a,
            "createdBy": me["profile"]["id"],
            "itemId": uuid7(),
            "medName": "Paracetamol",
            "dose": "500 mg",
        }
        rows = [
            ("create_patient", "patient", patient_client_id, {
                "fullName": f"Paciente Cola {run[:6]}",
                "nationalId": f"8{int(run[:12], 16) % 10**9:09d}",
                "clientId": patient_client_id,
            }),
            ("create_prescription", "prescription", id_a, payload_a),
            ("update_prescription", "prescription", id_a, edit),
            ("upsert_prescription_item", "prescription_item", item["itemId"], item),
            ("create_prescription", "prescription", id_b, payload_b),
        ]
        seed_local_db(
            local_db,
            {
                "session_token": token,
                "session_assurance": f"{assurance}:{hashlib.sha256(token.encode()).hexdigest()}",
                "session_user": json.dumps(user_json),
                "session_profile": json.dumps(me),
                "session_expires_at": expires_at,
            },
            rows, (payload_a, payload_b), edit, item,
        )
        checks["seed"] = outbox_statuses(local_db) == [(row[0], "pending") for row in rows]

        gui = launch_gui(binary, base, data_dir, home, app_dir)
        drained = wait_drained(local_db, timeout)
        checks["gui_window"] = gui.poll() is None
        checks["screenshot"] = checks["gui_window"] and screenshot_window(gui.pid, screenshot)
        checks["drain"] = drained == [(row[0], "synced") for row in rows]
        stop_gui(gui)
        gui = None

        server_db = os.path.join(tmpdir.name, "server.db")
        actions = audit_actions(server_db, patient_client_id, id_a, id_b, item["itemId"])
        checks["oldest_first"] = (
            len(actions) == len(rows)
            and [op for op, _ in actions] == [row[0] for row in rows]
            and [id_ for _, id_ in actions[1:]] == [id_a, id_a, item["itemId"], id_b]
        )
        path = f"/api/prescriptions/{id_a}"
        status, detail_a = probe_mod.http_json(base, "GET", path, doctor_jar)
        status_b, detail_b = probe_mod.http_json(base, "GET", f"/api/prescriptions/{id_b}", doctor_jar)
        checks["draft_a_acknowledged"] = (
            status == 200 and probe_mod.is_unissued(detail_a)
            and detail_a.get("clientId") == id_a and detail_a.get("diagnosis") == edit["diagnosis"]
            and [(row.get("id"), row.get("medName"), row.get("dose")) for row in detail_a.get("items", [])]
            == [(item["itemId"], item["medName"], item["dose"])]
        )
        checks["draft_b_acknowledged"] = (
            status_b == 200 and probe_mod.is_unissued(detail_b)
            and detail_b.get("clientId") == id_b and detail_b.get("diagnosis") == payload_b["diagnosis"]
        )
        if not all(checks.values()):
            return {"ok": False, "checks": checks, "error": "reconnect did not acknowledge both drafts", **verdict_extra}

        draft_pdf_status, _, _ = pdf_mod.open_url(base, f"{path}/pdf", doctor_jar)
        checks["draft_pdf_rejected"] = draft_pdf_status == 422
        issue = probe_mod.issue_fields(detail_a)
        status, signed = probe_mod.http_post(base, f"{path}/sign", doctor_jar, issue)
        number = signed.get("rxNumber")
        code = (signed.get("verification") or {}).get("code")
        checks["explicit_issue"] = (
            status == 200 and signed.get("id") == id_a and signed.get("status") == "signed"
            and number == 1 and bool(code) and bool(signed.get("signedAt"))
        )
        status, replay = probe_mod.http_post(base, f"{path}/sign", doctor_jar, issue)
        checks["issue_replay"] = (
            status == 200 and replay == signed
            and audit_actions(server_db, patient_client_id, id_a, id_b, item["itemId"])
            == [*actions, ("sign_prescription", id_a)]
        )
        status, verified = probe_mod.get_json(base, f"/api/verify/{code}", http.cookiejar.CookieJar())
        checks["verification_valid"] = (
            status == 200 and verified.get("status") == "valid" and verified.get("rxNumber") == number
        )
        verdict_extra.update(prescription_id=id_a, rx_number=number, code=code)
        if own_data_dir is None and checks["screenshot"]:
            verdict_extra["gui_screenshot"] = screenshot

        status, headers, pdf = pdf_mod.open_url(
            base, f"/api/prescriptions/{id_a}/pdf", doctor_jar
        )
        checks["pdf_ok"] = status == 200 and pdf.startswith(b"%PDF-")
        box = pdf_mod.media_box(pdf) if checks["pdf_ok"] else None
        checks["pdf_a4"] = bool(box) and all(
            abs(actual - target) <= 1 for actual, target in zip(box, A4)
        )
        checks["pdf_filename"] = bool(pdf_mod.disposition_filename(headers))
        expected = f"{base}/verify/{code}"
        payload = pdf_mod.issued_qr_payload(pdf, expected, 10) if checks["pdf_ok"] else ""
        verdict_extra["qr_payload"] = payload
        checks["pdf_qr"] = bool(code) and payload == expected
        checks["pdf_number_text"] = checks["explicit_issue"] and (
            f"Número de receta: {number:06d}" in " ".join(pdf_mod.extract_pdf_text(pdf).split())
        )

        ok = all(checks.values())
        verdict = {"ok": ok, "checks": checks, **verdict_extra}
        if not ok:
            verdict["error"] = "one or more reconnect checks failed"
        return verdict
    except Exception as error:
        return {"ok": False, "checks": checks, "error": str(error), **verdict_extra}
    finally:
        if gui is not None:
            stop_gui(gui)
        if server is not None and server.poll() is None:
            server.terminate()
            try:
                server.wait(timeout=GRACE)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()
        if own_data_dir is not None:
            own_data_dir.cleanup()
        tmpdir.cleanup()


def main():
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8123)
    parser.add_argument("--password", default="ProbePass123!")
    parser.add_argument("--binary", default="persona-sanus/target/debug/persona-sanus")
    parser.add_argument(
        "--server-binary",
        default="persona-sanus/target/dx/persona-sanus/release/web/server",
    )
    parser.add_argument("--data-dir", default="")
    parser.add_argument("--timeout", type=int, default=90)
    args = parser.parse_args()
    result = probe(
        args.port, args.password, args.binary,
        args.server_binary, args.data_dir, args.timeout,
    )
    print(json.dumps(result))
    sys.exit(0 if result.get("ok") else 1)


if __name__ == "__main__":
    main()
