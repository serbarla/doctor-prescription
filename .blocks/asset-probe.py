#!/usr/bin/env python3
# /// block
# name = "asset-probe"
# summary = "Probe image library; spec48 mode verifies disposable doctor upload authorization and storage invariants."
# effects = "external"
# example = ["--base", "http://127.0.0.1:8080"]
# matches = ['/api/assets', '/api/clinic/logo', '/api/clinic']
#
# [returns]
# keys = ["ok", "checks", "base", "uncovered"]
# doc = "Default mode preserves the administrator image-library probe. spec48 creates disposable clinics and real MFA accounts, verifies role/template scope, formats, metadata, shared quota, concurrency, draft/publish validation, pins, private signed reads and audit invariants, then removes clinics/assets and disables fixture profiles while retaining immutable audits. Optional outage-base must use the same disposable database with unavailable object storage."
#
# [params]
# base = { type = "str", required = true, help = "server origin, e.g. http://127.0.0.1:8080" }
# email = { type = "str", default = "probe@example.com", help = "administrator account email" }
# password = { type = "str", default = "ProbePass123!", help = "administrator account password" }
# name = { type = "str", default = "Probe Tester", help = "display name used when the account is created" }
# mode = { type = "str", default = "default", help = "default or spec48 manual API verification" }
# database = { type = "str", default = "", help = "disposable SQLite database used by base; required for spec48" }
# outage_base = { type = "str", default = "", help = "optional isolated failing-storage server using the same disposable database" }
# fixtures_dir = { type = "str", default = "", help = "optional directory for synthetic PNG/JPEG native picker fixtures" }
#
# [provenance]
# created = "2026-11-12"
# source = "promoted: spec 06-F verification flow"
#
# [stamp]
# verified = "ebcc7d4b9b4e"
# ///
"""Probe the persona-sanus image library and print one JSON verdict."""
import argparse
import base64
import http.cookiejar
import json
import struct
import sys
import urllib.error
import urllib.request
import uuid
from concurrent.futures import ThreadPoolExecutor
import datetime
from pathlib import Path
import sqlite3
import urllib.parse
import zlib

JPEG = base64.b64decode(
    "/9j/4AAQSkZJRgABAQEAYABgAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0a"
    "HBwgJC4nICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/wAALCAABAAEBAREA/8QAFAABAAAAAAAA"
    "AAAAAAAAAAAACf/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AKp//2Q=="
)
PNG = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
)
CHECKS = [
    "signin", "admin_me", "library_list", "upload_image", "metadata",
    "quota_exceeded", "oversized_rejected", "webp_rejected", "svg_rejected",
    "signed_url_ttl", "signed_url_serves", "signed_url_tampered", "private_bucket",
    "logo_upload", "logo_excluded_from_quota", "template_publish_pins",
    "pinned_delete_refused",
]


def opener(jar):
    """Return a urllib opener that carries the session cookie jar."""
    return urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))

import hashlib
import hmac
import time

MFA_SECRETS_PATH = "/tmp/persona-probe-mfa-secrets.json"


def totp_code(secret, offset_steps=0):
    """Compute the current TOTP code for a base32 secret with stdlib only."""
    key = base64.b32decode(secret.upper() + "=" * (-len(secret) % 8))
    counter = int(time.time()) // 30 + offset_steps
    digest = hmac.new(key, counter.to_bytes(8, "big"), hashlib.sha1).digest()
    offset = digest[-1] & 0x0F
    value = int.from_bytes(digest[offset:offset + 4], "big") & 0x7FFFFFFF
    return f"{value % 1000000:06d}"


def complete_mfa(base, jar, email, ticket):
    """Complete MFA with the secret persona-probe stored; True on a session."""
    try:
        with open(MFA_SECRETS_PATH) as handle:
            secret = json.load(handle).get(email, "")
    except (OSError, ValueError):
        return False
    if not secret or not ticket:
        return False
    status, _, _ = http_json(
        base, "POST", "/api/auth/mfa/verify", jar,
        {"ticket": ticket, "code": totp_code(secret, 1)},
    )
    return status == 200


def http_call(base, method, path, jar, body=None, headers=None):
    """Send one request; return (status, parsed JSON, headers dict)."""
    all_headers = {"Origin": base}
    if headers:
        all_headers.update(headers)
    req = urllib.request.Request(base + path, data=body, headers=all_headers, method=method)
    try:
        with opener(jar).open(req, timeout=60) as res:
            raw = res.read()
            try:
                parsed = json.loads(raw or b"{}")
            except ValueError:
                parsed = {}
            return res.status, parsed, dict(res.headers)
    except urllib.error.HTTPError as exc:
        raw = exc.read()
        try:
            parsed = json.loads(raw or b"{}")
        except ValueError:
            parsed = {}
        return exc.code, parsed, dict(exc.headers)
    except OSError:
        return None, {}, {}


def http_json(base, method, path, jar, payload=None):
    """Send JSON; return (status, parsed JSON, headers)."""
    body = json.dumps(payload).encode() if payload is not None else None
    headers = {"Content-Type": "application/json"} if body is not None else None
    return http_call(base, method, path, jar, body, headers)


def multipart(field, filename, content_type, data):
    """Build a one-file multipart body; return (body, content-type header)."""
    boundary = "----persona" + uuid.uuid4().hex
    body = b"--" + boundary.encode() + b"\r\n"
    body += (
        f'Content-Disposition: form-data; name="{field}"; filename="{filename}"\r\n'
    ).encode()
    body += f"Content-Type: {content_type}\r\n\r\n".encode()
    body += data + b"\r\n--" + boundary.encode() + b"--\r\n"
    return body, "multipart/form-data; boundary=" + boundary


def upload(base, path, jar, data, filename="probe.jpg", content_type="image/jpeg"):
    """Upload one file; return (status, parsed JSON)."""
    body, content_type_header = multipart("file", filename, content_type, data)
    status, parsed, _ = http_call(
        base, "POST", path, jar, body, {"Content-Type": content_type_header}
    )
    return status, parsed


def sign_in(base, email, password, name, jar):
    """Sign in, creating the administrator account when it does not exist yet."""
    status, data, _ = http_json(
        base, "POST", "/api/auth/sign-in/email", jar,
        {"email": email, "password": password},
    )
    if status == 200:
        if data.get("mfaRequired"):
            return complete_mfa(base, jar, email, data.get("mfaTicket", ""))
        return True
    status, _, _ = http_json(
        base, "POST", "/api/auth/sign-up/email", jar,
        {"name": name, "email": email, "password": password},
    )
    return status == 200


def get_asset_url(base, jar, asset_id):
    """Return the signed URL payload for one asset."""
    status, parsed, _ = http_json(base, "GET", f"/api/assets/{asset_id}/url", jar)
    if status != 200:
        return None
    return parsed


def document_json(image_id, logo_id):
    """Build a valid structured template document pinning both assets."""
    return json.dumps(
        {
            "schema_version": 1,
            "letterhead": {
                "logo_asset_id": logo_id,
                "doctor_details": "Dr. Probe\nMedicina general",
                "clinic_details": "Clínica Probe\nQuito",
                "colors": {"primary": "#0f6e64", "accent": "#e8b04b"},
            },
            "body": "Paciente: {{patient.name}}",
            "footer": "Firma del médico",
            "images": [{"asset_id": image_id, "caption": "Imagen de biblioteca"}],
            "medications": [],
        }
    )


def fetch_asset(url):
    """GET a presigned URL without cookies; return (status, content-type)."""
    req = urllib.request.Request(url, method="GET")
    try:
        with urllib.request.urlopen(req, timeout=30) as res:
            res.read(64)
            return res.status, res.headers.get("content-type", "")
    except urllib.error.HTTPError as exc:
        return exc.code, exc.headers.get("content-type", "")
    except OSError:
        return None, ""


def probe(base, email, password, name):
    """Run the image-library probe and return the checks map."""
    checks = {}
    jar = http.cookiejar.CookieJar()
    checks["signin"] = sign_in(base, email, password, name, jar)

    status, me, _ = http_json(base, "GET", "/api/me", jar)
    checks["admin_me"] = status == 200 and me.get("role") == "administrator"
    if not checks["signin"] or not checks["admin_me"]:
        return checks

    status, library, _ = http_json(base, "GET", "/api/assets", jar)
    checks["library_list"] = status == 200 and isinstance(library.get("assets"), list)
    if not checks["library_list"]:
        return checks

    images = [asset for asset in library["assets"] if asset.get("kind") == "image"]
    image = images[0] if images else None
    if image is None:
        status, created = upload(base, "/api/assets", jar, JPEG)
        checks["upload_image"] = status == 201
        if status != 201:
            return checks
        image = created
    else:
        checks["upload_image"] = image.get("status") == "ready"
    checks["metadata"] = (
        (image.get("width") or 0) > 0
        and (image.get("height") or 0) > 0
        and len(image.get("sha256") or "") == 64
    )
    image_id = image.get("id")

    status, rejected = upload(base, "/api/assets", jar, JPEG)
    checks["quota_exceeded"] = (
        status == 409 and rejected.get("code") == "image_quota_exceeded"
    )

    oversized = b"\xff\xd8\xff" + b"\x00" * 10485760
    status, rejected = upload(base, "/api/assets", jar, oversized)
    checks["oversized_rejected"] = (
        400 <= (status or 0) < 500 and rejected.get("code") == "image_too_large"
    )

    webp = b"RIFF" + struct.pack("<I", 4) + b"WEBP" + b"VP8 " + b"\x00" * 16
    status, rejected = upload(base, "/api/assets", jar, webp, "probe.webp", "image/webp")
    checks["webp_rejected"] = (
        400 <= (status or 0) < 500 and rejected.get("code") == "unsupported_media_type"
    )

    svg = b'<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"></svg>'
    status, rejected = upload(base, "/api/assets", jar, svg, "probe.svg", "image/svg+xml")
    checks["svg_rejected"] = (
        400 <= (status or 0) < 500 and rejected.get("code") == "unsupported_media_type"
    )

    signed = get_asset_url(base, jar, image_id) or {}
    url = signed.get("url") or ""
    checks["signed_url_ttl"] = "X-Amz-Expires=900" in url and signed.get("expiresIn") == 900
    status, content_type = fetch_asset(url) if url else (None, "")
    checks["signed_url_serves"] = status == 200 and content_type.startswith("image/")
    tampered = url.replace("X-Amz-Expires=900", "X-Amz-Expires=1")
    status, _ = fetch_asset(tampered) if tampered and tampered != url else (None, "")
    checks["signed_url_tampered"] = status in (400, 403)
    status, _ = fetch_asset(url.split("?", 1)[0]) if url else (None, "")
    checks["private_bucket"] = status == 403

    status, logo = upload(base, "/api/clinic/logo", jar, PNG, "logo.png", "image/png")
    checks["logo_upload"] = status == 201 and logo.get("kind") == "logo"
    logo_id = logo.get("id") if status == 201 else None
    status, library, _ = http_json(base, "GET", "/api/assets", jar)
    quota = library.get("quota") or {}
    clinic_status, clinic, _ = http_json(base, "GET", "/api/clinic", jar)
    current_logo = (clinic.get("logo") or {}).get("id")
    checks["logo_excluded_from_quota"] = (
        status == clinic_status == 200 and quota.get("used") == 1 and quota.get("limit") == 1
        and logo_id is not None and current_logo == logo_id
        and any(asset.get("kind") == "logo" and asset.get("id") == logo_id for asset in library.get("assets", []))
    )

    name_suffix = uuid.uuid4().hex[:8]
    status, template, _ = http_json(
        base, "POST", "/api/templates", jar, {"name": f"Probe {name_suffix}"}
    )
    template_id = template.get("id") if status == 200 else None
    version_id = None
    if template_id:
        status, version, _ = http_json(
            base, "POST", f"/api/templates/{template_id}/versions", jar,
            {"docJson": document_json(image_id, logo_id), "theme": "{\"margin_mm\":15}"},
        )
        if status == 200:
            version_id = version.get("id")
    if template_id and version_id:
        status, _, _ = http_json(
            base, "POST", f"/api/templates/{template_id}/publish", jar,
            {"versionId": version_id},
        )
        checks["template_publish_pins"] = status == 200
        status, refused, _ = http_json(base, "DELETE", f"/api/assets/{image_id}", jar)
        checks["pinned_delete_refused"] = (
            status == 409 and refused.get("code") == "asset_in_use"
        )
    else:
        checks["template_publish_pins"] = False
        checks["pinned_delete_refused"] = False
    return checks


def synthetic_png():
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(
            ">I", zlib.crc32(kind + data) & 0xffffffff
        )
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(b"\x00\x10\x80\x70\x10\x80\x70" * 2))
        + chunk(b"IEND", b"")
    )


def spec48_probe(base, database, outage_base):
    checks = {}
    uncovered = []
    run = uuid.uuid4().hex
    accounts = {}
    clinics = [str(uuid.uuid4()), str(uuid.uuid4())]
    password = uuid.uuid4().hex + "aA1!"
    connection = sqlite3.connect(database, timeout=20)
    connection.execute("PRAGMA foreign_keys = ON")
    connection.row_factory = sqlite3.Row
    now = datetime.datetime.now(datetime.timezone.utc).isoformat()
    retention = (datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(days=1)).isoformat()

    def record(name, ok, status=None, data=None):
        checks[name] = {"ok": bool(ok)}
        if status is not None:
            checks[name]["status"] = status
        if isinstance(data, dict) and data.get("code"):
            checks[name]["code"] = data["code"]

    def require(name, ok, status=None):
        record(name, ok, status)
        if not ok:
            raise RuntimeError(name)

    def state():
        assets = connection.execute(
            "SELECT id,status,deleted_at FROM assets WHERE clinic_id IN (?,?) ORDER BY id",
            clinics,
        ).fetchall()
        audits = connection.execute(
            "SELECT count(*) FROM audit_log WHERE action='asset_upload' "
            "AND actor_id IN (SELECT profile_id FROM clinic_members WHERE clinic_id IN (?,?))",
            clinics,
        ).fetchone()[0]
        return [tuple(row) for row in assets], audits

    def send_upload(name, actor, path="/api/assets", data=JPEG, filename="synthetic.jpg",
                    content_type="image/jpeg", expected=201, code=None, origin=base):
        before = state()
        jar = accounts[actor]["jar"] if actor else http.cookiejar.CookieJar()
        status, result = upload(origin, path, jar, data, filename, content_type)
        record(name, status == expected and (code is None or result.get("code") == code),
               status, result)
        if expected != 201:
            record(name + "_no_orphan_or_audit", state() == before)
        else:
            asset_id = result.get("id")
            audit_count = connection.execute(
                "SELECT count(*) FROM audit_log WHERE action='asset_upload' AND entity_id=?",
                (asset_id,),
            ).fetchone()[0]
            record(name + "_ready_audited", result.get("status") == "ready" and audit_count == 1)
        return status, result

    def request(actor, method, path, payload=None):
        return http_json(base, method, path, accounts[actor]["jar"], payload)[:2]

    def template(actor, name):
        status, result = request(actor, "POST", "/api/templates", {"name": name})
        require("create_" + name, status == 200 and bool(result.get("id")), status)
        return result["id"]

    def version(actor, template_id, asset_id, logo_id=None):
        return request(actor, "POST", f"/api/templates/{template_id}/versions", {
            "docJson": document_json(asset_id, logo_id), "theme": '{"margin_mm":15}',
        })

    def delete(actor, asset_id, name):
        status, result = request(actor, "DELETE", f"/api/assets/{asset_id}")
        record(name, status == 200, status, result)
        return status

    def read_bytes(url):
        try:
            with urllib.request.urlopen(url, timeout=30) as response:
                return response.status, response.read()
        except urllib.error.HTTPError as exc:
            return exc.code, b""
        except OSError:
            return None, b""

    try:
        for actor in ("admin", "doctor", "other_doctor", "nursing", "secretary", "foreign_admin"):
            jar = http.cookiejar.CookieJar()
            email = f"spec48-{run}-{actor}@example.invalid"
            accounts[actor] = {"jar": jar, "email": email}
            status, signup, _ = http_json(base, "POST", "/api/auth/sign-up/email", jar, {
                "name": "Synthetic " + actor, "email": email, "password": password,
                "rememberMe": True,
            })
            row = connection.execute(
                "SELECT p.id,p.auth_user_id FROM profiles p JOIN users u "
                "ON u.id=p.auth_user_id WHERE u.email=?", (email,),
            ).fetchone()
            if row:
                accounts[actor].update(profile_id=row["id"], user_id=row["auth_user_id"])
            require("signup_" + actor, status == 200 and row is not None, status)

        with connection:
            for clinic_id, actor in zip(clinics, ("admin", "foreign_admin")):
                profile_id = accounts[actor]["profile_id"]
                connection.execute(
                    "INSERT INTO clinics(id,name,server_retention_until,created_at,updated_at,created_by) "
                    "VALUES(?,?,?,?,?,?)",
                    (clinic_id, "Synthetic spec48", retention, now, now, profile_id),
                )
                connection.execute(
                    "INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at,created_by) "
                    "VALUES(?,?,'administrator',?,?,?)",
                    (clinic_id, profile_id, now, now, profile_id),
                )

        for actor in accounts:
            if actor not in ("admin", "foreign_admin"):
                role = "doctor" if actor == "other_doctor" else actor
                status, _ = request("admin", "POST", "/api/settings/users/role", {
                    "profileId": accounts[actor]["profile_id"], "role": role,
                })
                require("assign_" + actor, status == 200, status)
            if actor in ("admin", "doctor", "other_doctor", "foreign_admin"):
                status, signin = request(actor, "POST", "/api/auth/sign-in/email", {
                    "email": accounts[actor]["email"], "password": password,
                })
                assurance = (signin.get("session") or {}).get("assurance")
                require("signin_enrollment_" + actor, status == 200 and assurance == "password_only", status)
                status, enrollment = request(actor, "POST", "/api/auth/mfa/enroll", {"password": password})
                secret, ticket = enrollment.get("secret"), enrollment.get("ticket")
                require("enroll_" + actor, status == 200 and bool(secret and ticket), status)
                status, activated = request(actor, "POST", "/api/auth/mfa/confirm", {
                    "ticket": ticket, "code": totp_code(secret),
                })
                assurance = (activated.get("session") or {}).get("assurance")
                require("mfa_" + actor, status == 200 and assurance == "mfa_verified", status)
            else:
                status, _ = request(actor, "POST", "/api/auth/sign-in/email", {
                    "email": accounts[actor]["email"], "password": password,
                })
                require("signin_" + actor, status == 200, status)
            status, me = request(actor, "GET", "/api/me")
            expected_role = "administrator" if actor.endswith("admin") else (
                "doctor" if actor == "other_doctor" else actor
            )
            require("role_" + actor, status == 200 and me.get("role") == expected_role, status)
            accounts[actor]["me"] = me

        own = template("doctor", "own")
        other = template("other_doctor", "other")
        master = template("admin", "master")
        own_path = f"/api/assets?templateId={own}"
        for actor in ("nursing", "secretary", None):
            label = actor or "unauthenticated"
            send_upload(label + "_direct_denied", actor, expected=403 if actor else 401)
            send_upload(label + "_editor_denied", actor, own_path, expected=403 if actor else 401)
        send_upload("doctor_master_denied", "doctor", f"/api/assets?templateId={master}", expected=404)
        send_upload("doctor_other_denied", "doctor", f"/api/assets?templateId={other}", expected=404)
        send_upload("doctor_logo_denied", "doctor", "/api/clinic/logo", expected=403)

        invalids = [
            ("invalid_png", b"\x89PNG\r\n\x1a\nnot an image", "synthetic.png", "image/png", 415, "unsupported_media_type"),
            ("empty", b"", "synthetic.png", "image/png", 400, None),
            ("webp", b"RIFF" + struct.pack("<I", 4) + b"WEBPVP8 " + bytes(16), "synthetic.webp", "image/webp", 415, "unsupported_media_type"),
            ("svg", b'<svg xmlns="http://www.w3.org/2000/svg"/>', "synthetic.svg", "image/svg+xml", 415, "unsupported_media_type"),
            ("oversize", b"\xff\xd8\xff" + bytes(10485758), "synthetic.jpg", "image/jpeg", 413, "image_too_large"),
        ]
        for name, data, filename, content_type, expected, code in invalids:
            send_upload(name + "_rejected", "doctor", own_path, data, filename, content_type, expected, code)
        del invalids

        status, foreign = send_upload("foreign_clinic_upload", "foreign_admin")
        require("foreign_fixture", status == 201, status)
        foreign_id = foreign["id"]
        status, _ = request("doctor", "GET", f"/api/assets/{foreign_id}/url")
        record("foreign_signed_read_denied", status == 404, status)

        spoofed_path = own_path + f"&clinicId={clinics[1]}&ownerId={clinics[1]}&ownerType=clinic"
        status, image = send_upload("doctor_own_png", "doctor", spoofed_path, synthetic_png(),
                                   "synthetic.png", "image/png")
        require("own_fixture", status == 201, status)
        image_id = image["id"]
        row = connection.execute("SELECT * FROM assets WHERE id=?", (image_id,)).fetchone()
        record("server_derived_owner", row["clinic_id"] == clinics[0]
               and row["owner_type"] == "doctor"
               and row["owner_id"] == accounts["doctor"]["me"]["doctor"]["id"])
        record("png_decoded_metadata", image.get("width") == 2 and image.get("height") == 2
               and image.get("contentType") == "image/png" and len(image.get("sha256", "")) == 64)
        for actor in ("doctor", "other_doctor", "admin"):
            send_upload(actor + "_shared_quota", actor, expected=409, code="image_quota_exceeded")
        status, logo = send_upload("admin_logo", "admin", "/api/clinic/logo", synthetic_png(),
                                  "synthetic-logo.png", "image/png")
        require("logo_fixture", status == 201, status)
        status, library = request("admin", "GET", "/api/assets")
        record("logo_excluded_shared_quota", status == 200 and library.get("quota") == {"used": 1, "limit": 1},
               status)
        delete("doctor", image_id, "unpinned_delete")
        status, _ = request("doctor", "GET", f"/api/assets/{image_id}/url")
        record("deleted_signed_read_denied", status == 404, status)

        metadata = b"Exif\x00\x00SYNTHETIC_SPEC48_METADATA"
        tagged_jpeg = JPEG[:2] + b"\xff\xe1" + struct.pack(">H", len(metadata) + 2) + metadata + JPEG[2:]
        status, stripped = send_upload("reused_slot_metadata_jpeg", "doctor", own_path, tagged_jpeg)
        require("metadata_fixture", status == 201, status)
        signed = get_asset_url(base, accounts["doctor"]["jar"], stripped["id"]) or {}
        url = signed.get("url", "")
        status, clean = read_bytes(url) if url else (None, b"")
        record("jpeg_metadata_stripped", status == 200 and b"SYNTHETIC_SPEC48_METADATA" not in clean
               and b"Exif\x00\x00" not in clean and clean.startswith(b"\xff\xd8\xff")
               and hashlib.sha256(clean).hexdigest() == stripped.get("sha256")
               and len(clean) == stripped.get("sizeBytes")
               and stripped.get("width") == 1 and stripped.get("height") == 1, status)
        delete("doctor", stripped["id"], "metadata_unpinned_delete")

        with ThreadPoolExecutor(max_workers=2) as executor:
            futures = [
                executor.submit(upload, base, "/api/assets", accounts[actor]["jar"], JPEG)
                for actor in ("doctor", "other_doctor")
            ]
            concurrent = [future.result() for future in futures]
        codes = sorted(status or 0 for status, _ in concurrent)
        record("atomic_concurrent_quota", codes == [201, 409]
               and all(data.get("code") == "image_quota_exceeded" for status, data in concurrent if status == 409))
        checks["atomic_concurrent_quota"]["statuses"] = codes
        winners = [data for status, data in concurrent if status == 201]
        require("concurrent_fixture", len(winners) == 1)
        winner = winners[0]
        record("concurrent_single_ready_audit",
               connection.execute("SELECT count(*) FROM assets WHERE clinic_id=? AND kind='image' AND deleted_at IS NULL",
                                  (clinics[0],)).fetchone()[0] == 1
               and connection.execute("SELECT count(*) FROM audit_log WHERE action='asset_upload' AND entity_id=?",
                                      (winner["id"],)).fetchone()[0] == 1)
        delete("admin", winner["id"], "concurrent_winner_delete")
        status, admin_image = send_upload("admin_master_upload", "admin", f"/api/assets?templateId={master}")
        require("admin_fixture", status == 201, status)
        status, retained_version = version("doctor", own, admin_image["id"])
        require("retained_version_fixture", status == 200, status)
        patient_id = str(uuid.uuid4())
        prescription_id = str(uuid.uuid4())
        with connection:
            connection.execute("UPDATE template_versions SET status='archived' WHERE id=?",
                               (retained_version["id"],))
            connection.execute("INSERT INTO template_version_assets(template_version_id,asset_id) VALUES(?,?)",
                               (retained_version["id"], admin_image["id"]))
            connection.execute(
                "INSERT INTO patients(id,clinic_id,full_name,created_at,updated_at,created_by) VALUES(?,?,?,?,?,?)",
                (patient_id, clinics[0], "Synthetic retained fixture", now, now, accounts["doctor"]["profile_id"]),
            )
            connection.execute(
                "INSERT INTO prescriptions(id,patient_id,doctor_id,clinic_id,template_version_id,status,"
                "rx_number,signed_at,client_id,created_at,updated_at,created_by) "
                "VALUES(?,?,?,?,?,'signed',1,?,?,?,?,?)",
                (prescription_id, patient_id, accounts["doctor"]["me"]["doctor"]["id"], clinics[0],
                 retained_version["id"], now, run + "-retained", now, now, accounts["doctor"]["profile_id"]),
            )
        record("retained_only_no_published_pin", connection.execute(
            "SELECT count(*) FROM template_version_assets a JOIN template_versions v "
            "ON v.id=a.template_version_id WHERE a.asset_id=? AND v.status='published'",
            (admin_image["id"],),
        ).fetchone()[0] == 0)
        before = state()
        status, result = request("admin", "DELETE", f"/api/assets/{admin_image['id']}")
        record("retained_prescription_delete_refused", status == 409 and result.get("code") == "asset_in_use",
               status, result)
        record("retained_prescription_delete_no_mutation", state() == before)
        send_upload("retained_prescription_keeps_quota", "doctor", own_path, expected=409,
                    code="image_quota_exceeded")
        status, readable = request("doctor", "GET", f"/api/assets/{admin_image['id']}/url")
        record("retained_prescription_asset_readable", status == 200 and bool(readable.get("url")), status)
        with connection:
            connection.execute("DELETE FROM prescriptions WHERE id=?", (prescription_id,))
            connection.execute("DELETE FROM patients WHERE id=?", (patient_id,))
            connection.execute("DELETE FROM template_version_assets WHERE template_version_id=?",
                               (retained_version["id"],))
        delete("admin", admin_image["id"], "admin_unpinned_delete")

        pending_id = str(uuid.uuid4())
        with connection:
            connection.execute(
                "INSERT INTO assets(id,clinic_id,object_key,owner_type,owner_id,kind,content_type,"
                "size_bytes,sha256,width,height,status,created_at,updated_at,created_by) "
                "VALUES(?,?,?,'clinic',?,'image','image/png',1,?,1,1,'pending',?,?,?)",
                (pending_id, clinics[0], f"clinics/{clinics[0]}/images/{pending_id}", clinics[0],
                 "0" * 64, now, now, accounts["admin"]["profile_id"]),
            )
        for label, invalid_id in (("cross_clinic", foreign_id), ("deleted", image_id), ("pending", pending_id)):
            before_pins = connection.execute("SELECT count(*) FROM template_version_assets").fetchone()[0]
            before_versions = connection.execute(
                "SELECT count(*) FROM template_versions WHERE template_id=?", (own,),
            ).fetchone()[0]
            before_audits = connection.execute(
                "SELECT count(*) FROM audit_log WHERE actor_id=? AND action='create_template_version'",
                (accounts["doctor"]["profile_id"],),
            ).fetchone()[0]
            status, result = version("doctor", own, invalid_id)
            record(label + "_draft_create_denied", status == 400, status, result)
            record(label + "_no_created_version_or_audit", connection.execute(
                "SELECT count(*) FROM template_versions WHERE template_id=?", (own,),
            ).fetchone()[0] == before_versions and connection.execute(
                "SELECT count(*) FROM audit_log WHERE actor_id=? AND action='create_template_version'",
                (accounts["doctor"]["profile_id"],),
            ).fetchone()[0] == before_audits)
            status, draft = version("doctor", own, None)
            require(label + "_clean_draft_fixture", status == 200, status)
            status, result = request("doctor", "PUT", f"/api/templates/{own}/versions/{draft['id']}", {
                "docJson": document_json(invalid_id, None), "theme": '{"margin_mm":15}',
            })
            record(label + "_draft_update_denied", status == 400, status, result)
            record(label + "_draft_unchanged", connection.execute(
                "SELECT doc_json FROM template_versions WHERE id=?", (draft["id"],),
            ).fetchone()[0] == draft["docJson"])
            with connection:
                connection.execute("UPDATE template_versions SET doc_json=? WHERE id=?",
                                   (document_json(invalid_id, None), draft["id"]))
            status, result = request("doctor", "POST", f"/api/templates/{own}/publish",
                                     {"versionId": draft["id"]})
            draft_status = connection.execute("SELECT status FROM template_versions WHERE id=?",
                                             (draft["id"],)).fetchone()[0]
            record(label + "_publish_denied", status == 400 and draft_status == "draft", status, result)
            record(label + "_no_pin", connection.execute(
                "SELECT count(*) FROM template_version_assets").fetchone()[0] == before_pins)
            record(label + "_no_publish_audit", connection.execute(
                "SELECT count(*) FROM audit_log WHERE action='publish_template_version' AND entity_id=?",
                (draft["id"],)).fetchone()[0] == 0)
            status, _ = request("doctor", "GET", f"/api/assets/{invalid_id}/url")
            record(label + "_read_denied", status == 404, status)
        with connection:
            connection.execute("DELETE FROM assets WHERE id=?", (pending_id,))

        if outage_base:
            status, result = send_upload("storage_outage_rejected", "doctor", own_path, expected=503,
                                         code="storage_unavailable", origin=outage_base)
            if status != 503:
                uncovered.append("Storage outage instance did not return the expected 503.")
        else:
            uncovered.append("Storage outage not exercised: pass --outage-base for an isolated server sharing --database; live storage was not interrupted.")

        status, pinned = send_upload("doctor_publish_image", "doctor", own_path)
        require("publish_fixture", status == 201, status)
        status, draft = version("doctor", own, pinned["id"], logo["id"])
        require("publish_version", status == 200, status)
        status, _ = request("doctor", "POST", f"/api/templates/{own}/publish", {"versionId": draft["id"]})
        pins = connection.execute(
            "SELECT asset_id FROM template_version_assets WHERE template_version_id=?", (draft["id"],),
        ).fetchall()
        record("published_image_and_logo_pinned", status == 200
               and {row[0] for row in pins} == {pinned["id"], logo["id"]}, status)
        for actor in ("doctor", "admin"):
            before = state()
            status, result = request(actor, "DELETE", f"/api/assets/{pinned['id']}")
            record(actor + "_pinned_delete_refused", status == 409 and result.get("code") == "asset_in_use",
                   status, result)
            record(actor + "_pinned_delete_no_mutation", state() == before)
        send_upload("pinned_slot_not_freed", "admin", expected=409, code="image_quota_exceeded")
        status, published = request("doctor", "GET", f"/api/templates/{own}")
        record("published_reference_retained", status == 200
               and published.get("currentVersionId") == draft["id"], status)
        for actor in ("admin", "doctor", "other_doctor", "nursing", "secretary"):
            status, readable = request(actor, "GET", f"/api/assets/{pinned['id']}/url")
            record(actor + "_existing_library_read", status == 200 and bool(readable.get("url")), status)
        status, _, _ = http_json(base, "GET", f"/api/assets/{pinned['id']}/url", http.cookiejar.CookieJar())
        record("unauthenticated_signed_read_denied", status == 401, status)
        signed = get_asset_url(base, accounts["doctor"]["jar"], pinned["id"]) or {}
        url = signed.get("url", "")
        query = urllib.parse.parse_qs(urllib.parse.urlsplit(url).query)
        record("signed_url_900_second_ttl", signed.get("expiresIn") == 900
               and query.get("X-Amz-Expires") == ["900"])
        status, _ = fetch_asset(url) if url else (None, "")
        record("published_private_signed_read", status == 200, status)
        status, _ = fetch_asset(url.split("?", 1)[0]) if url else (None, "")
        record("unsigned_private_read_denied", status == 403, status)
        status, _ = fetch_asset(url.replace("X-Amz-Expires=900", "X-Amz-Expires=1")) if url else (None, "")
        record("signed_ttl_tampering_denied", status in (400, 403), status)
        key = connection.execute("SELECT object_key FROM assets WHERE id=?", (pinned["id"],)).fetchone()[0]
        parts = key.split("/")
        opaque = len(parts) == 4 and parts[0] == "clinics" and parts[2] == "images"
        if opaque:
            try:
                opaque = all(str(uuid.UUID(part)) == part for part in (parts[1], parts[3]))
            except ValueError:
                opaque = False
        record("opaque_object_key", opaque and parts[1] == clinics[0] and parts[3] == pinned["id"])
    except Exception as exc:
        record("execution_completed", False)
        uncovered.append("Probe stopped at " + (str(exc) if isinstance(exc, RuntimeError) else type(exc).__name__))
    finally:
        try:
            profiles = [account["profile_id"] for account in accounts.values() if "profile_id" in account]
            users = [account["user_id"] for account in accounts.values() if "user_id" in account]
            with connection:
                for clinic_id in clinics:
                    connection.execute("DELETE FROM prescriptions WHERE clinic_id=?", (clinic_id,))
                    connection.execute("DELETE FROM patients WHERE clinic_id=?", (clinic_id,))
                for profile_id in profiles:
                    connection.execute(
                        "DELETE FROM template_version_assets WHERE template_version_id IN "
                        "(SELECT v.id FROM template_versions v JOIN templates t ON t.id=v.template_id WHERE t.created_by=?)",
                        (profile_id,),
                    )
                    connection.execute("UPDATE templates SET current_version_id=NULL WHERE created_by=?", (profile_id,))
                    connection.execute("DELETE FROM templates WHERE created_by=?", (profile_id,))
            cleanup_ok = True
            for clinic_id, actor in zip(clinics, ("admin", "foreign_admin")):
                assets = connection.execute("SELECT id FROM assets WHERE clinic_id=? AND deleted_at IS NULL",
                                            (clinic_id,)).fetchall()
                for asset in assets:
                    status, _ = request(actor, "DELETE", f"/api/assets/{asset[0]}")
                    cleanup_ok = cleanup_ok and status == 200
            with connection:
                for clinic_id in clinics:
                    connection.execute("UPDATE clinics SET logo_asset_id=NULL WHERE id=?", (clinic_id,))
                    connection.execute("DELETE FROM assets WHERE clinic_id=?", (clinic_id,))
                    connection.execute("DELETE FROM clinics WHERE id=?", (clinic_id,))
                for profile_id in profiles:
                    connection.execute("DELETE FROM doctors WHERE profile_id=?", (profile_id,))
                for profile_id in profiles:
                    connection.execute("UPDATE profiles SET status='disabled' WHERE id=?", (profile_id,))
                for user_id in users:
                    connection.execute("DELETE FROM users WHERE id=?", (user_id,))
            record("disposable_cleanup", cleanup_ok)
        except Exception as exc:
            record("disposable_cleanup", False)
            uncovered.append("Disposable cleanup failed: " + type(exc).__name__)
        connection.close()
    ok = bool(checks) and all(check["ok"] for check in checks.values()) and not uncovered
    result = {"ok": ok, "mode": "spec48", "base": base, "checks": checks, "uncovered": uncovered}
    if not ok:
        result["error"] = "manual verification failed or has uncovered criteria"
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True)
    parser.add_argument("--email", default="probe@example.com")
    parser.add_argument("--password", default="ProbePass123!")
    parser.add_argument("--name", default="Probe Tester")
    parser.add_argument("--mode", choices=("default", "spec48"), default="default")
    parser.add_argument("--database", default="")
    parser.add_argument("--outage-base", default="")
    parser.add_argument("--fixtures-dir", default="")
    args = parser.parse_args()
    if args.fixtures_dir:
        directory = Path(args.fixtures_dir)
        directory.mkdir(parents=True, exist_ok=True)
        (directory / "spec48-synthetic.png").write_bytes(synthetic_png())
        (directory / "spec48-synthetic.jpg").write_bytes(JPEG)
    if args.mode == "spec48":
        if not args.database or not Path(args.database).is_file():
            return {"ok": False, "error": "spec48 requires an existing disposable --database"}
        return spec48_probe(args.base.rstrip("/"), args.database, args.outage_base.rstrip("/"))
    checks = probe(args.base, args.email, args.password, args.name)
    verdict = {
        "ok": all(checks.get(name) for name in CHECKS),
        "checks": {name: bool(checks.get(name)) for name in CHECKS},
        "base": args.base,
    }
    if not verdict["ok"]:
        verdict["error"] = "one or more checks failed"
    return verdict


if __name__ == "__main__":
    try:
        result = main()
    except Exception as exc:
        print(json.dumps({"error": str(exc)}))
        sys.exit(1)
    print(json.dumps(result))
    sys.exit(0 if result.get("ok") else 1)
