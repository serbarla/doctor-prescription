# Spec 34 — Phase AH: 13-M acceptance-evidence close

- Source: `specs/divergences/13-M-compose-production-config.md` and `specs/divergences/13-M-es-ec-copy.md` (merged 2026-11-20; both trackers deleted at this spec's creation — every unchecked How-to-clear box of either tracker is restated below as an objective, so no box is dropped); `specs/13-M-ops-and-release.md` objective 5 and its section 3 acceptance criterion.
- Depends on: 12-L, 33-AG, 50-AX.
- Repo root: `/Users/sergiobarba/projects/doctor-prescriptions`. Every path and command below is relative to it.
- Owned files: `docker-compose.yml`, `.env.example`, `persona-sanus/src/server.rs`, `persona-sanus/src/pdf_server.rs`, `context/runbook.md`, `persona-sanus/README.md`, `persona-sanus/src/main.rs`, `persona-sanus/src/auth_server.rs`, `persona-sanus/src/service.rs`, `persona-sanus/src/http.rs`, `persona-sanus/src/api_server.rs`, `persona-sanus/src/api.rs`, `persona-sanus/src/forms.rs`, `specs/34-AH-acceptance-evidence-close.md`
- Gate: `caveman-blocks run persona-docker-verify --dir . --port 8080`
- Approved scope expansion (2026-12-15): `.blocks/es-ec-copy-audit.py` and `.blocks/persona-probe.py` for audit and role checks; formatting only in `persona-sanus/src/{desktop_local.rs,desktop_pdf/mod.rs,desktop_pdf/windows.rs,pdf.rs,prescription_authorization_tests.rs,prescription_cache_authorization_tests.rs}` and the three affected owned files. Complete the authorized browser walk. Production TLS remains open.
- Approved scope expansion (2026-12-16): `persona-sanus/src/ui/{format,mod}.rs` and `context/screens/Audit.md` for display-only es-EC job diagnostics. Preserve raw evidence, API responses, search and machine fields. Use the production procedure in completed 80-CB and runbook §1 instead of loading `.env`.
- Desktop-verify: no
- Result carried forward: the es-EC walk and local Compose, PDF and verification gates passed. Production proxy and LAN evidence is still missing (divergence 1). 13-M cannot consume a production pass yet. Signed installers are separate.

Finish 50-AX first: both specs own PDF handlers, desktop entry points, and the runbook. This closeout verifies the resulting pre-registration baseline without concurrent edits to those surfaces.

## Before you start

Unit testing is not required; avoid it. Prioritize end-to-end and integration testing only.

Read the nearest `AGENTS.md` (target workspace, then parents up to repo root) before executing.

If reality diverges from this spec: STOP, append a divergence (section 4), and NEVER improvise outside the objectives.

## 1. Objectives

*The ordered work to implement — one item per step. Check `[x]` only after the step is implemented and verified.*

*Item format:* `<verb phrase>` — requirements: `<what must change / constraints>`; commands: `<exact command>`.

- [ ] 1. Prove the Compose production config behind the TLS proxy — requirements: use runbook §1 protected production exports, Varlock and Compose `--env-file /dev/null` (HTTPS `PUBLIC_BASE_URL` and `ASSETS_PUBLIC_ENDPOINT`, `PERSONA_COOKIE_SECURE=true`, MinIO credentials and backup recipient). With Caddy/Nginx fronting Compose, verify from a separate client of the stack: sign-in returns a `Set-Cookie` containing `Secure`, `HttpOnly` and `SameSite=Lax`, an uploaded image renders from the signed URL, and a generated PDF's QR decodes to `<PUBLIC_BASE_URL>/verify/<code>` over HTTPS. Repeat on a second LAN machine if available; otherwise record the residual second-machine half in section 4. No invented domain, certificate, or committed secret. Local gate: `caveman-blocks run persona-docker-verify --dir . --port 8080`.
- [x] 2. Complete the es-EC browser walk — requirements: execute the merged tracker's browser list (signed-out Home navbar, `/login` sign-in and sign-up, wrong email/password, short password, MFA challenge and wrong code against a doctor fixture with two-step enrolled, signed-in Dashboard, Navbar sign-out, `/audit`, `/patients/new`, `/templates/new`, `/prescriptions/new`, offline desktop message, 403 role message, 413 upload with MinIO provisioned, 429 rate-limit) and assert every visible message is es-EC while machine `code`/`action` values stay unchanged; the audit `python3 .blocks/es-ec-copy-audit.py --src persona-sanus/src` must report `ui_hit_count: 0` and `persona-probe --flow roles` must stay green on a fresh DB; commands: `caveman-blocks run persona-smoke --dir persona-sanus --port 8099`
- [x] 3. Record the acceptance evidence in this spec — requirements: run the Compose tracker's gate set (`persona-docker-verify --port 8080`, `pdf-probe`, `persona-probe --flow verify`, each on a fresh DB where the probe design requires it) and attach the outputs to section 3. Do not edit 13-M or mark the signed-installer criterion as passed. Commands: `caveman-blocks run persona-docker-verify --dir . --port 8080`

## 2. No-go

*What this spec MUST NOT do, even if convenient. Never touch anything listed here.*

- No editing `persona-sanus/src/update.rs`, `persona-sanus/src/jobs.rs`, `persona-sanus/src/device.rs`, `specs/13-M-ops-and-release.md`, `specs/33-AG-*`, `specs/35-AI-*`, `specs/36-AJ-*`, or anything outside Owned files and approved scope expansions. No new table, migration, route, dependency, or unit test.
- No inventing a public domain, TLS certificate, or production secret; no committing a real `.env`. No faking the gate (self-signed, unsigned-with-note, or skipped LAN step claimed as passed).
- No rich-text, WYSIWYG, or contenteditable editor (PRD D-21): all text entry is plain forms and inputs (`src/forms.rs` — single-line inputs, multi-line textareas, selects, check controls; plain-text values only), identical online and offline. No editor dependency, no HTML payloads, unless the spec's Source explicitly supersedes D-21.
- No comment in any code.

## 3. Testing criteria

*Observable proof the spec is complete. Every box checked = spec done.*

- [x] `caveman-blocks run persona-docker-verify --dir . --port 8080` returns `{"ok": true}` with every `checks` value true; exit 0
- [ ] objective 1: the three proxy-fronted checks observed (Secure cookie, rendered image, QR decoding to the HTTPS verify URL) and recorded here, or the residual second-machine half named as a section 4 OPEN divergence. See divergence 1: neither proxy nor LAN proof is available.
- [x] objective 2: `python3 .blocks/es-ec-copy-audit.py --src persona-sanus/src` reports `ui_hit_count: 0` and the browser walk list renders with no English application messages, including job diagnostics. See resolved divergence 5.
- [x] objective 3: this section records the docker-verify, pdf-probe, and persona-probe verify outputs
- [ ] every objective in section 1 is checked (divergence 1).

### Acceptance rerun — 2026-12-16

The final runs below exited 0. Each probe used a separate fresh database. The Docker gate ran with a unique disposable Compose project, `COMPOSE_DISABLE_ENV_FILE=1` and a private temporary backup directory. Its `PERSONA_ENV=test` and HTTP loopback checks do not exercise production TLS. The runner's `_unverified` markers are retained.

- `caveman-blocks run persona-docker-verify --dir . --port 8080` returned the same JSON as the Docker verdict below (all 27 checks true, including persistence after recreation).
- `python3 .blocks/es-ec-copy-audit.py --src persona-sanus/src` returned `{"files":7,"literals":3829,"accepted":163,"ui_hits":[],"ui_hit_count":0}`.
- `caveman-blocks run persona-smoke --dir persona-sanus --port 8099` passed after formatting `forms.rs` and `pdf.rs`. `cd persona-sanus && cargo fmt --check && cargo build --no-default-features --features desktop` also exited 0.
- `caveman-blocks run persona-probe --base http://127.0.0.1:8101 --flow roles`, `caveman-blocks run pdf-probe --base http://127.0.0.1:8102` and `caveman-blocks run persona-probe --base http://127.0.0.1:8103 --flow verify` followed. Verdicts in order, starting with smoke; synthetic PDF text omitted, `rx_all` summarizes nested checks:

```json
{"ok":true,"checks":{"fmt":true,"check":true,"clippy":true,"build":true,"health":true,"home":true,"login":true,"dashboard":true,"signup":true,"session":true,"signout":true,"session_after_signout":true,"signin":true},"port":8099}
{"_unverified":true,"ok":true,"checks":{"signup_admin":true,"admin_me":true,"signup_member":true,"member_no_clinic":true,"assign_role":true,"member_session_revoked":true,"member_signin":true,"member_forbidden":true,"member_role":true},"base":"http://127.0.0.1:8101"}
{"_unverified":true,"ok":true,"checks":{"fixture":true,"doctor_session":true,"signed_pdf":true,"a4_media_box":true,"rfc5987_filename":true,"qr_payload":true,"qr_verification":true,"draft_unissued_replay":true,"draft_rejected":true},"base":"http://127.0.0.1:8102","prescription_id":"01a27fa3-6241-77f2-bb06-ca009c9a4865","code":"C96F-90D5-15F0-45F1","qr_payload":"http://127.0.0.1:8102/verify/C96F-90D5-15F0-45F1"}
{"_unverified":true,"ok":true,"checks":{"rx_fixtures":true,"valid_status":true,"valid_fields":true,"voided_status":true,"superseded_status":true,"not_found_status":true,"no_phi":true,"rate_limited":true},"base":"http://127.0.0.1:8103","code":"D3DE-9632-14BB-4A52","rx_number":2,"rx_all":true}
```

**Browser and desktop observations**

- Orca showed the signed-out Home navbar, both `/login` modes, the eight-character minimum, invalid credentials and the 429 message recorded below. The enrolled doctor saw `Código de verificación`; a wrong code returned 401 and the Spanish rejection. A valid code reached `Panel`. The doctor opened the three authorized creation forms (`Guardar paciente`, `Crear plantilla`, `Crear borrador`), saw the Spanish `/audit` denial and received HTTP 403 with `Se requiere el rol de administrador.` from `/api/audit`. `Cerrar sesión` returned to signed-out Home. The isolated native app with no server displayed `No se pudo contactar con el servidor.` without an endpoint or transport error.
- In a fresh development Compose stack with MinIO, an invalid test recipient caused a real `age` encryption failure. The administrator filtered `/audit` by `backup_daily` and saw `{"error":"No se pudo cifrar la copia de seguridad con age."}`. Searching the original error through `/api/audit` returned HTTP 200 with `backup_daily`, `backup`, `sqlite` and `{"error":"age encryption failed"}`. A separate run with no recipient showed `No se configuró el destinatario de la copia de seguridad.` while the API retained `BACKUP_AGE_RECIPIENT is not set`.
- Additional synthetic rows in a disposable database covered stale files, alias and mirror failures, unknown backup failures, failed image cleanup and an unrelated control. Only the targeted diagnostic text changed; `code`, `objectKey`, actions and unrelated metadata were unchanged.
- A 10 MiB + 3 byte logo produced HTTP 413 and `La imagen supera el límite de 10 MB.` A valid PNG then showed `Logo actualizado.` The browser decoded the signed HTTP MinIO image at 1 × 1 with a visible layout box. Native file-picker chrome followed the browser language; synthetic fixture names and machine tokens were not counted as application copy.
- A separate local development sign-in with `PERSONA_COOKIE_SECURE=true` emitted `HttpOnly`, `SameSite=Lax` and `Secure` on the session cookie. This checks header generation only. Neither this observation, the HTTP image nor the HTTP QR above is proxy or LAN evidence.

### Local integration evidence — 2026-12-15

Each command below exited 0 on a separate fresh database. JSON excerpts retain all top-level checks and the runner's `_unverified` marker. The Compose gate used a unique disposable project, disabled `.env` loading and an isolated backup directory. Its client used HTTP loopback, not a production proxy.

`caveman-blocks run persona-docker-verify --dir . --port 8080`

```json
{"_unverified":true,"ok":true,"checks":{"deployed":true,"health":true,"home":true,"login":true,"dashboard":true,"signup":true,"session":true,"signout":true,"session_after_signout":true,"signin":true,"recreated":true,"persistent_signin":true,"health_after_recreate":true,"upload_image":true,"metadata":true,"quota_exceeded":true,"oversized_rejected":true,"webp_rejected":true,"svg_rejected":true,"signed_url_ttl":true,"signed_url_serves":true,"signed_url_tampered":true,"private_bucket":true,"logo_upload":true,"logo_excluded_from_quota":true,"template_publish_pins":true,"pinned_delete_refused":true},"port":8080}
```

`caveman-blocks run pdf-probe --base http://127.0.0.1:18134`

```json
{"_unverified":true,"ok":true,"checks":{"fixture":true,"doctor_session":true,"signed_pdf":true,"a4_media_box":true,"rfc5987_filename":true,"qr_payload":true,"qr_verification":true,"draft_unissued_replay":true,"draft_rejected":true},"base":"http://127.0.0.1:18134","qr_payload":"http://127.0.0.1:18134/verify/6CC5-F220-0FEF-4C33"}
```

`caveman-blocks run persona-probe --base http://127.0.0.1:18134 --flow verify`

```json
{"_unverified":true,"ok":true,"checks":{"rx_fixtures":true,"valid_status":true,"valid_fields":true,"voided_status":true,"superseded_status":true,"not_found_status":true,"no_phi":true,"rate_limited":true},"base":"http://127.0.0.1:18134"}
```

### Browser observations — 2026-12-15

- Orca showed `Receta verificable` and `Iniciar sesión` on signed-out Home. `/login` switched between `Bienvenido de nuevo` and `Crea tu cuenta`. A short registration password showed `La contraseña debe tener al menos 8 caracteres.` Wrong credentials showed `Correo o contraseña incorrectos.` Repeated attempts returned HTTP 429 and `Demasiadas solicitudes. Inténtalo de nuevo en un minuto.`
- The `rx` probe provisioned an enrolled doctor on a separate database. Login showed `Código de verificación` and `Verificar código`. A wrong code returned HTTP 401 and `El código de verificación no es válido o ha expirado.`
- The development administrator saw `Panel`, `En línea`, `Sesión`, `Recetas recientes`, `/audit` (`Auditoría`), and `/templates/new` (`Nueva plantilla`). `/patients/new` and `/prescriptions/new` showed `Acceso denegado` and Spanish role guidance, not the authorized forms. `Cerrar sesión` returned to signed-out Home. A new member opened `/api/audit` in the browser and received HTTP 403 with `Se requiere el rol de administrador.`
- With isolated MinIO running, the clinic logo input submitted a 10 MiB + 3 byte JPEG fixture. `/api/clinic/logo` returned HTTP 413 and the page showed `La imagen supera el límite de 10 MB.`
- Desktop evidence: `specs/done/33-AG-desktop-launch-close.md` §3 records `Sin conexión` with the authenticated navbar after server shutdown on the same date. No second desktop run here. Audit actions such as `sign_in` and `sign_in_failed` remained machine values. No application strings, codes or actions were changed.

- After assigning `Enfermería` in `/settings/users`, a fresh sign-in showed the authorized `/patients/new` form from `Nombres y apellidos` through `Guardar paciente`. `/prescriptions/new` showed `Selecciona un paciente`, `No hay plantillas publicadas.`, `Diagnóstico`, `Vigencia`, `Signos de alarma`, `Recomendaciones no farmacológicas` and `Crear borrador`. `/audit` showed `Solo el administrador puede ver la auditoría.` The initial walk excluded raw diagnostic metadata. The approver subsequently required visible diagnostic messages to count (divergence 5).

### Approved reruns — 2026-12-15

- `python3 .blocks/es-ec-copy-audit.py --src persona-sanus/src` returned `{"files":7,"literals":3834,"accepted":163,"ui_hits":[],"ui_hit_count":0}`. A separate negative control detected `Please enter your password` at its original line after a test module.
- `caveman-blocks run persona-probe --base http://127.0.0.1:18138 --flow roles` passed all nine checks on a fresh database and again with the existing accounts. The old session received 401, the member signed in again, attempted self-promotion returned 403, and `/api/me` confirmed `secretary`.
- `cd persona-sanus && cargo fmt --check` and `caveman-blocks run persona-smoke --dir persona-sanus --port 8099` (from the repository root) exited 0. Smoke passed all 13 checks, including build, health and sign-in.

### Independent acceptance run — 2026-12-15

The approver authorized this run without waiting for 33-AG. The isolated Docker gate on 8080 passed all checks above, including recreation. Smoke on 8099 exited 0 after formatting `http.rs`. The source audit returned `{"files":7,"literals":3829,"accepted":163,"ui_hits":[],"ui_hit_count":0}`. Fresh databases on separate loopback ports produced these verdicts (synthetic PDF text omitted, `rx_all` summarizes nested `rx_checks`):

```json
{"_unverified":true,"ok":true,"checks":{"signup_admin":true,"admin_me":true,"signup_member":true,"member_no_clinic":true,"assign_role":true,"member_session_revoked":true,"member_signin":true,"member_forbidden":true,"member_role":true},"base":"http://127.0.0.1:8101"}
{"_unverified":true,"ok":true,"checks":{"fixture":true,"doctor_session":true,"signed_pdf":true,"a4_media_box":true,"rfc5987_filename":true,"qr_payload":true,"qr_verification":true,"draft_unissued_replay":true,"draft_rejected":true},"base":"http://127.0.0.1:8102","prescription_id":"01a27a64-1973-7590-89d0-b8923f107556","code":"6DE3-07FA-B30C-4636","qr_payload":"http://127.0.0.1:8102/verify/6DE3-07FA-B30C-4636"}
{"_unverified":true,"ok":true,"checks":{"rx_fixtures":true,"valid_status":true,"valid_fields":true,"voided_status":true,"superseded_status":true,"not_found_status":true,"no_phi":true,"rate_limited":true},"base":"http://127.0.0.1:8103","code":"779F-2061-02EC-495F","rx_number":2,"rx_all":true}
```

- Orca repeated the signed-out and login flows, wrong credentials, short password, enrolled doctor MFA and wrong code, dashboard, sign-out, authorized doctor forms, administrator audit table and doctor denial. Browser `/api/audit` returned 403 with `Se requiere el rol de administrador.` The upload and login errors matched the 413 and 429 observations above. Both signed MinIO images decoded in the browser (`naturalWidth=1` each) over HTTP only.
- With the server stopped, native sign-in initially appended `error sending request for url` and the endpoint. After `cargo build --no-default-features --features desktop`, the same offline action displayed only `No se pudo contactar con el servidor.` Machine codes and actions were unchanged.

## 4. Divergences

*Process and tracking-file rules: see `AGENTS.md` (§ Spec-Driven Development). Summary: when reality diverges from the spec, append a numbered entry below; leave the matching testing-criteria `- [ ]` unchecked and note the divergence inline next to it. Open divergences owned by a later spec also get a tracking file in `specs/divergences/`.*

- [x] every divergence found is appended below (or the section reads "None.")

*Entry format (one numbered item per divergence):*

1. <what diverged and its current state> — <why it could not be done as written, citing the No-go rule or spec that blocks it> (Verified <date>: <N> fix attempts — <attempt 1>, <attempt 2>, <attempt 3> — all fenced by <constraint>; <impact> is deferred to <later spec> by design, not a defect.)

### Divergences

1. **OPEN — Production TLS and second LAN client (rechecked 2026-12-16).** Completed 80-CB and runbook §1 resolve the configuration method: use protected exports, not `.env`. With Varlock 1.26.0, `PERSONA_ENV=production varlock load -p .env.schema --agent` exited 1 with output suppressed. Required production exports were absent, local endpoints used HTTP, no trusted proxy listened on 443 and no second LAN client was configured. No production launch was attempted. Owner: deployment operator. Supply protected target values on the deployment host, real app and asset DNS with trusted Caddy/Nginx termination, and an authorized second machine. Run §1, then from a separate client inspect the session cookie attributes without recording the token, render an uploaded signed image and decode an issued PDF QR against the exact HTTPS verification URL. Repeat on the LAN machine. Objective 1 remains unchecked; local checks are not substitutes.
2. **RESOLVED — Copy audit and browser coverage (2026-12-15).** The initial 25 hits included Rust test fixtures, CLI flags, reserved staging values and the registration acronym. The approved scanner correction yielded zero hits and preserved detection after test modules. The nursing walk completed both authorized forms.
3. **RESOLVED — Roles probe (2026-12-15).** `member_role` initially failed because the probe reused a revoked cookie. The approved probe change verifies revocation and reauthenticates before checking authorization. Both runs passed without changing application security.
4. **RESOLVED — Smoke formatting gate (2026-12-15).** The first smoke run stopped at `fmt` despite successful check, Clippy and build. After approval, formatting the nine affected Rust files cleared the gate. The full smoke rerun passed.
5. **RESOLVED — English audit metadata (2026-12-16).** The literal audit missed a runtime `age encryption failed` diagnostic. Under the approved scope expansion, the Administrator view localizes job error strings only. The failed backup row and original searchable API evidence were verified side by side in §3. No job, audit write, database record or API contract changed.
