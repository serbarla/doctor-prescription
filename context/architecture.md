# intermed.ec — Architecture

| Field | Value |
|---|---|
| Source | `context/PRD.md` (especially D-22), `context/database-design.md`, `context/sitemap.md` |
| Baseline | Working tree 2026-11-17 — specs 01-A–12-L and 14-N done; 13-M shipped with open divergences in `specs/divergences/` |
| Runtime | Dioxus 0.7.1 requirement, locked 0.7.10 (`router`, `fullstack`) · axum 0.8 · Diesel 2.3 (`sqlite`, `r2d2`) · Argon2 0.6 · `qrcode-generator` 6.1.2 (`std`, `qr`, `image`) for QR PNG output · `printpdf` 0.12.9 (`default-features = false`, `text_layout`, `jpeg`, `png`) · icons 0.19 (`dioxus`) |
| Topology | One fullstack node: server binary + wasm bundle; one SQLite file on local disk |
| Datastore | `app.db` locally · `/data/app.db` in Docker (`persona-data` volume) |
| Public surface | `:8080` — Dioxus pages incl. `/verify/:code`, `/api/auth/*` (incl. `mfa/*`), `/health`, `/api/patients*`, `/api/templates*`, `/api/prescriptions*` (incl. `:id/pdf`, `:id/preview`), `/api/assets*`, `/api/clinic*`, `/api/verify/:code`, `/api/sync/*` (SSE), `/api/devices*`, `/api/settings/*`, `/api/audit`, `/api/me`, `/api/updates/manifest`. |
| Build | `dx build --release --fullstack` → `target/dx/persona-sanus/release/web/{server,public}` |
| Status key | ✅ Implemented · 🟡 Partial · ⬜ Planned |

This document records how the PRD, sitemap, and database design are realized in the `persona-sanus` crate, and what is missing before v1. It adds no product scope.

See [68-BP](../specs/done/68-BP-online-first-prescriptions.md) for prescription cutover acceptance and PRD §3 for the prescription vocabulary.

### Implemented registration and access baseline

[78-BZ](../specs/done/78-BZ-registration-end-to-end.md) records synthetic browser and desktop evidence. Older bootstrap, one-clinic and mandatory role-based MFA descriptions are historical; this baseline is not proof of real-world identity or regulatory readiness.

- Registration supports a patient account, a solo doctor establishing a practice, and clinic registration. A solo doctor has owner permissions in that practice; clinic staff join through the appropriate membership process. Doctor invitations are bound to the intended account and cannot grant membership to a different account.
- An account may hold multiple practice memberships. The session selects an active practice; server authorization checks the selected membership and role for every request. Practice switching requires connectivity. Offline work and its outbox remain bound to the practice where they originated and must never be replayed under another practice.
- A valid password establishes a session when no factor is enabled. MFA is optional and can be enabled after login. Every login for an account with an enabled factor requires a fresh challenge before normal access, regardless of role. Existing enrolled factors are preserved. A disconnected desktop cannot learn remote MFA changes or revocations; it may only resume an eligible previously authorized session under the offline policy, and must reconcile with the server on reconnect.
- Baseline registration records unverified identifiers. The D-24 pilot adds a separate, documented professional and practice authorization gate before real issuance; implementation is pending.
- A clinician initiates a link to a specific patient record; the patient explicitly accepts it before the account receives access. Demographic matches alone never grant access. Patient portal authorization is separate from staff authorization and exposes only the accepted patient's eligible issued prescriptions, never drafts, staff APIs, sync, or desktop caches.
- A doctor can publish an owned immutable template version; shared use in a clinic requires that clinic's approval of the exact version. Previously issued prescriptions retain their pins after approval is withdrawn or revoked.

### Approved pilot boundary (D-24; not implemented)

The authorized service owns the real-issuance and correction gate (current practice, confirmed prescriber, stronger authentication, completeness and eligible medication). The same server decision precedes allocation in the existing issuance transaction. The renderer consumes frozen, mandatory content regardless of template branding. A server `signed` row, regenerated output, or verification code is not a paper signature or the signed archive copy. Desktop continues drafting and reading eligible caches; it cannot issue while offline.

The designated clinic custodian keeps the indexed, verified signed copy for five years from the prescription date (FR-069). Holds override disposal eligibility; approved disposition is recorded. Secure paper delivery and custody are independent of sync, billing, cache, draft, pharmacy, audit and backup lifetimes. Preserve access to signed evidence and dependencies through lapse, tested recovery and reconciled exit handoff. Archive storage or interfaces require a separate owned spec. The pilot excludes public QR lookup, real-data portal documents and contextual LLM links until separately approved. See the [PRD pilot contract](PRD.md#42-approved-paper-first-pilot-contract-not-implemented) and [84-CF](../specs/84-CF-ecuador-prescription-context-alignment.md).

## 1. System shape

The server process is the unit of deployment. There is no separate API service, message broker, or second clinical datastore. Every component that must be transactional with clinical data runs in the same process and writes the same SQLite file (PRD §7, DB §1).

| Area | Status | Evidence |
|---|---|---|
| Fullstack shell: SSR, hydration, assets, `/` `/login` `/dashboard` | ✅ | `src/main.rs`, `src/server.rs` |
| App-owned auth: sign-up, sign-in, get-session, sign-out | ✅ | `src/auth_server.rs`, `src/db.rs` |
| Session cookie, SHA-256 token storage, 30-day expiry | ✅ | `src/auth_server.rs` |
| SQLite pool + embedded migrations applied at boot | ✅ | `src/db.rs` |
| Auth schema (`users`, `sessions`) | ✅ | `migrations/20261111000000_create_auth` |
| App schema (`profiles`, `devices`, `assets`, clinical tables, `audit_log`; billing is v1.1) | ✅ | `migrations/20261112000000_create_app_schema` |
| Roles, clinic membership, server-side authorization | ✅ | `src/service.rs`, `clinic_members` |
| Patients | ✅ | `src/service.rs`, `/api/patients*` |
| Templates, versions, publish/archive | ✅ | `src/service.rs`, `/api/templates*` |
| Prescriptions, items, verification | ✅ | PRD §5.4–§5.6 |
| Templates forms and inputs (forms on web + desktop, online and offline, D-21) | ✅ | `src/forms.rs` |
| A4 PDF + QR | ✅ | `src/pdf.rs`, `src/pdf_server.rs`, PRD §5.4 |
| Desktop cache + outbox + sync | ✅ | `src/desktop_local.rs`, `src/sync_server.rs`, specs 10-J/11-K |
| Online-only issuance and desktop draft/issued cache split | ✅ | [68-BP](../specs/done/68-BP-online-first-prescriptions.md) synthetic evidence; does not prove paper completion or custody |
| Billing + scheduler (v1.1) | ⬜ | PRD §5.7, D-04 |
| Image library (1 image in v1; MinIO, 15-min signed URLs) | ✅ | `src/assets.rs`, `/api/assets*` |
| Branding asset upload (logo only) | ✅ | `/api/clinic/logo`, `/settings/clinic` |
| Audit, MFA, rate limiting, backups | ✅ | `src/jobs.rs`, `src/verify_server.rs`, `migrations/20261113000000_hardening_mfa_audit`, `migrations/20261130000001_mandatory_mfa`, specs 12-L/13-M/46-AT; client-IP trust via `PERSONA_TRUSTED_PROXY_CIDRS` (§14) |

```mermaid
flowchart LR
    subgraph clients["Clients"]
        WEB["Web · Chromium<br/>wasm bundle"]
        DESK["Desktop · macOS/Windows<br/>WebView · 🟡"]
    end

    subgraph node["persona-sanus node :8080"]
        ROUTER["axum Router"]
        SSR["Dioxus SSR + hydration<br/>App · Router"]
        AUTH["/api/auth/*<br/>Argon2 · opaque sessions"]
        HEALTH["/health"]
        SVC["Authorized service layer<br/>✅"]
        JOBS["In-process scheduler<br/>✅"]
        POOL["Diesel r2d2 pool<br/>max_size = 8"]
    end

    DB[("SQLite<br/>app.db")]
    OBJ[["MinIO private bucket<br/>images · 15-min signed URLs<br/>✅"]]
    PAY["PayPhone Tokenization<br/>⬜ v1.1"]

    WEB -->|HTTPS| ROUTER
    DESK -->|HTTPS| ROUTER
    ROUTER --> SSR
    ROUTER --> AUTH
    ROUTER --> HEALTH
    ROUTER --> SVC
    AUTH --> POOL
    SVC --> POOL
    JOBS --> POOL
    POOL --> DB
    SVC -. "upload / signed URLs" .-> OBJ
    JOBS -. "collection + status" .-> PAY
    JOBS -. "orphan cleanup" .-> OBJ
```

## 2. Compile-time split (Cargo features)

| Feature | Pulls in | Produces | Used by |
|---|---|---|---|
| `default = ["web", "server"]` | both below | fullstack dev/prod build | `dx serve`, Docker |
| `web` | `dioxus/web`, `chrono` (`clock`), `uuid` | wasm client | browser |
| `server` | `dioxus/server`, `axum` (`multipart`), `tokio` (`macros`, `rt-multi-thread`, `net`, `time`, `sync`), `tokio-stream`, `diesel` (`sqlite`, `r2d2`), `diesel_migrations`, `libsqlite3-sys` (`bundled`), `argon2`, `sha2`, `hex`, `uuid` (`v4`, `v7`), `chrono` (`clock`), `unicode-casefold`, `unicode-normalization`, `anyhow`, `qrcode-generator`, `printpdf` (`default-features = false`, `text_layout`, `jpeg`, `png`), `tower-http` (`cors`, `set-header`), `image` (`jpeg`, `png`), `ed25519-dalek`, `base64` | native server binary | node |
| `desktop` | `dioxus/desktop`, `qrcode-generator`, `printpdf` (`default-features = false`, `text_layout`, `jpeg`, `png`), `diesel` (`sqlite`, `r2d2`), `libsqlite3-sys` (`bundled`), `sha2`, `hex`, `ed25519-dalek`, `base64`, `chrono`, `uuid`, `tokio`; `reqwest` (`cookies`) is unconditional — the local cache, outbox, and update channel ship (spec 10-J) | native WebView app | macOS/Windows |
| `mobile` | `dioxus/mobile` | declared, not v1 | — |

`reqwest` and `serde_json` are unconditional and compile on both sides.

`icons` 0.19 is the sole icon library used by the shared `src/ui/` client layer; `persona-sanus/src/ui/icon.rs` wraps `icons::DioxusIcon` and no other icon source (CDN, webfont, or inline path) is permitted.

Rules:

- Server modules are gated in `src/main.rs`: `auth_server`, `db`, `schema`, `server`, and `pdf_server` compile under `feature = "server"`; `pdf` compiles under `server` or `desktop`. The non-server `main` launches `dioxus::launch(App)`; the server `main` is `#[tokio::main]`.
- `printpdf` never enters the `web` feature: the wasm bundle must not carry a PDF engine. `default-features = false` drops printpdf's `html` layout (azul CSS/XML stack); `text_layout` is still required because font embedding goes through it, and `jpeg`/`png` add the image decoders used for logos, library images, and the QR PNG. Never call `PdfDocument::from_html`.
- `qrcode-generator` 6.1.2 ([upstream](https://github.com/magiclen/qrcode-generator), MIT) is the only QR encoder. It is optional, enabled by `server` and `desktop`, and uses `default-features = false` plus `std`/`qr`/`image` so the renderer can call `Renderer::to_png_vec()`. It never enters `web`: QR symbols are generated where the PDF is rendered and embedded as PNG; the payload is `{PUBLIC_BASE_URL}/verify/{code}` with no PHI. Do not add a second QR crate or hand-roll the matrix.
- Text entry is plain Dioxus forms and inputs only (PRD D-21) — no WYSIWYG editor, no rich text, no editor dependency, no JS bridge, no contenteditable, and no target gate: single-line inputs, multi-line textareas, selects, and check controls carry plain-text values only (no formatting), and the same `src/forms.rs` components compile on `web`, `desktop`, and server-side render, so the desktop binary does the same plain-text entry offline against the local cache/outbox as the web does online. The forms emit schema-checked structured JSON (`doc_json`) and never produce raw HTML.
- Diesel, Argon2, and axum types must never appear in shared signatures. `SessionUser` is a plain struct in `src/auth.rs` precisely so the client can hold session state without pulling in the server stack.
- `libsqlite3-sys` uses `bundled`: SQLite is compiled with the crate, so the runtime image needs no system `libsqlite3`.
- `uuid` `v7` supplies sortable entity ids; `v4` supplies session-token entropy (DB §1).
- The Dockerfile consumes the fixed Dioxus output path; changing the build profile or crate layout requires updating it.

## 3. Module map

| Module | Side | Owns | Must not |
|---|---|---|---|
| `src/main.rs` | shared | `Route` enum, `App`, `AuthPage`, `Dashboard`, server entry point | contain SQL, crypto, or HTTP handlers |
| `src/navbar.rs` | shared | `Navbar` route layout, including session-aware navigation, sync status, and sign-out | define routes or reusable UI primitives |
| `src/footer.rs` | shared | public `Footer` component and `FooterSurface` presentation matrix | read session state or define reusable UI primitives |
| `src/auth.rs` | client | auth HTTP calls, `SessionUser`, response parsing | import server modules |
| `src/forms.rs` | client (shared) | template form component, A4 preview projection reused by prescriptions, `doc_json` (de)serialization and validation, variable/medication/image fields | contain server code; persist or emit raw HTML |
| `src/ui/` | client (shared) | shared client module that owns the design-token contract and reusable UI primitives (`.ui-*` component and utility layer, `format_*` helpers) | no SQL, HTTP handlers, storage, or business rules |
| `src/auth_server.rs` | server | handlers, validation, Argon2, tokens, cookies, `with_conn` | build UI or HTML |
| `src/db.rs` | server | pool, embedded migrations, SQL, models | emit HTTP responses |
| `src/assets.rs` | server | S3/SigV4 client, private-bucket readiness, image decode/EXIF strip, presigned GET URLs | build UI; hold a database transaction across network I/O |
| `src/pdf.rs` | server + desktop | `printpdf` renderer: layout model → page ops, fonts, images, QR PNG via `qrcode-generator`, A4 page boxes; pure, deterministic, no I/O | SQL, HTTP, UI, `from_html` |
| `src/pdf_server.rs` | server | `GET /api/prescriptions/:id/pdf`, authorization, `Content-Disposition` filename, load pinned version + variables | layout or drawing logic |
| `src/schema.rs` | server | Diesel `table!` definitions | drift from migrations |
| `src/server.rs` | server | axum composition, `AppState`, `/health`, origin guard, security headers, CORS | query the database directly |
| `src/service.rs` | server | authorized service layer: role and clinic scoping, mutation invariants, audit writes | be bypassed by a handler; hold network I/O in a transaction |
| `src/api.rs` + `src/api_server.rs` | client + server | typed REST calls for the app pages; `/api/*` handlers (patients, templates, prescriptions, assets, clinic, settings, devices, audit, me) | contain SQL or layout logic |
| `src/sync_server.rs` | server | `GET /api/sync/state`, `GET /api/sync/events` (SSE); cursor and change notifications | issue from the outbox or duplicate service logic |
| `src/verify_server.rs` | server | public `/api/verify/:code`, per-IP limiter | return PHI |
| `src/device.rs` | client + server | device registration and revocation flow | skip `sessions.device_id` checks |
| `src/jobs.rs` | server | scheduler: session purge, stale pending-asset cleanup, retention trim, daily backup; serves the signed update manifest | run on the reactor; discard job errors |
| `src/update.rs` | desktop + server | desktop update check, manifest signature and version verification, staged apply with `.prev` rollback | carry clinical data |
| `src/http.rs` | client | base-URL split (relative wasm / configured native origin) and shared transport errors | hardcode an origin |
| `src/desktop_local.rs` | desktop | SQLite read cache, local drafts, eligible outbox mutations, asset cache | issue prescriptions or assign numbers |
| `src/dev_db.rs` | server | loopback-only SQLite browser in debug builds (`/dev/db`, spec 14-N) | ship in release |
| `migrations/` | server | schema history | be edited after release |

Dependency direction: UI/`auth` → HTTP; `server` → `auth_server`/`api_server` → `service` → `db` → `schema`. No upward imports. Extend this seam rather than adding ad-hoc pools, routers, or SQL from handlers: `server::router` wires state, `auth_server`/`api_server` speak HTTP, `service` owns the invariants, `db` is the only place with server SQL; on the desktop side `desktop_local` is the only place with local-cache SQL.

Server components shipped with the same split rather than new top-level patterns:

| Component | Module | Responsibility | Gate | Status |
|---|---|---|---|---|
| Authorized service layer | `src/service.rs` | mutations/reads with session, role, clinic membership (entitlement is v1.1) | every app write | ✅ |
| Sync API | `src/sync_server.rs` | sync cursor and SSE change notifications; desktop replays eligible writes through authorized REST handlers | v1: none; v1.1: `can_sync` | ✅ transport; 68-BP changes the prescription payload |
| Billing (v1.1) | — | PayPhone tokenization client (`ctoken` capture, `/api/transaction/web` charges), consent, entitlement transitions | administrator | ⬜ v1.1 |
| Jobs | `src/jobs.rs` | Legacy trim (enabled by default, not clinical policy), session purge, asset cleanup, daily backup; deferred billing jobs separate | server-only, single node | ✅ baseline; D-24 custody controls not implemented |
| Assets | `src/assets.rs`, `src/api_server.rs` | image library 1 per clinic in v1 (5/1/0 in v1.1), logo excluded, validation, quota, 15-min signed URLs | role + quota (v1); clinic state (v1.1) | ✅ |
| PDF renderer | `src/pdf.rs`, `src/pdf_server.rs` | `printpdf` A4 rendering from the pinned `doc_json` + variables, shared by server and desktop | server + desktop | ✅ |
| Public verification | `src/verify_server.rs` | opaque code → minimal public record, per-IP limit | public | ✅ |
| Update channel | `src/update.rs`, `src/jobs.rs` | signed manifest issuance (`version\|rolloutPercent\|url\|sha256`) and client verification/staging with installer digest check and HTTPS-only transport | desktop | ✅ implemented; credential-free probe blocked in 35-AI; signed installer apply and rollback unverified in 79-CA |

Publisher enrollment, platform signing material, and the production manifest key are final-distribution inputs only (PRD M5, spec 79-CA). Local desktop builds and probes do not use them. Windows Partner Center enrollment is separate from direct MSI signing. Android developer enrollment and upload-key provisioning do not enable the `mobile` feature or add an Android runtime target.

## 4. Startup and request lifecycle

Boot order:

1. `dioxus::cli_config::fullstack_address_or_localhost()` resolves the bind address. Defaults are `127.0.0.1:8080`; `IP` and `PORT` override them (Compose sets `IP=0.0.0.0`).
2. `server::router` reads `PERSONA_COOKIE_SECURE` (`1` or case-insensitive `true`).
3. `db::connect` reads `DATABASE_URL` (default `sqlite://app.db`), creates the parent directory, and builds an r2d2 pool with `max_size = 8` and a connection customizer that sets the SQLite pragmas on every acquire.
4. Embedded migrations run on a pooled connection before any request is served; a migration failure aborts startup.
5. `AppState { pool, cookie_secure }` is built; auth routes take the state; `/health` reads `PRAGMA foreign_keys` and `PRAGMA journal_mode` from a pooled connection and returns `{"ok":true,"foreign_keys":true,"journal_mode":"wal"}`; the Dioxus app is mounted with `ServeConfig::new()`.
6. `axum::serve` uses `into_make_service_with_connect_info::<SocketAddr>()`, preserving the peer address for future rate limiting and audit.

Per request:

- axum extracts the payload; the handler validates it.
- All request database work goes through `with_conn`: `spawn_blocking` → `pool.get()` → closure. The pool customizer has already applied the pragmas on acquire, so every path gets foreign keys, WAL, the busy timeout, and `synchronous = NORMAL`. Password hashing and verification use separate `spawn_blocking` tasks because they do not need a connection.
- `AuthError` maps validation to `400`, duplicate email to `409`, bad credentials to `401`, and everything else to `500` with `{"message": …}`.
- `get_session` is a read that writes: it deletes expired sessions before looking up the token. Under sustained traffic that serializes a write per session check; move purging to the scheduler once sync traffic lands.

## 5. Identity, sessions, auth API

| Method | Path | Credential | Request | Response |
|---|---|---|---|---|
| `POST` | `/api/auth/sign-up` | none | `kind`, `name`, `email`, `password`, and kind-specific fields | `201 {user, kind, mfa_enrollment_optional}` + password-only `Set-Cookie`; `400` with field errors; `409` for an email already in use |
| `POST` | `/api/auth/onboard` | `persona_session` cookie | `kind` and kind-specific fields | Completes registration for a legacy account without a practice; preserves the account and session |
| `POST` | `/api/auth/sign-in/email` | none | `email`, `password` | `200` with session cookie if no factor is enabled, otherwise a fresh MFA challenge; `401` generic |
| `GET` | `/api/auth/get-session` | `persona_session` cookie | — | `200 {session, user}` or `null`; enabled factors require a verified session |
| `POST` | `/api/auth/sign-out` | `persona_session` cookie | — | `200 {success:true}` + expired cookie |
| `POST` | `/api/auth/mfa/enroll` | short-lived enrollment ticket | `ticket` | `200 {secret, uri, enabled:false}`; refuses an enabled factor with `409` |
| `POST` | `/api/auth/mfa/confirm` | short-lived enrollment ticket | `ticket`, `code` | one-use confirmation: enables the factor, returns a fresh normal session cookie and `recoveryCodes` once |
| `POST` | `/api/auth/mfa/verify` | short-lived challenge ticket | `ticket`, `code` | one-use challenge: returns a fresh normal session cookie; `recoveryCodes` once for accounts without codes |
| `POST` | `/api/auth/mfa/recover` | password + recovery code | `email`, `password`, `recoveryCode` | consumes one code, revokes sessions/tickets, removes the factor, returns `{mfaSetupRequired, mfaSetupTicket, user}`; no session |
| `POST` | `/api/auth/mfa/recovery-codes` | fully MFA-verified `persona_session` | — | replaces and returns new recovery codes once |
| `POST` | `/api/auth/mfa/setup-status` · `mfa/cancel` | short-lived ticket | `ticket` | status or cancellation of the restricted enrollment state |
| `GET` | `/api/auth/mfa/status` | `persona_session` cookie | — | `{enabled, required}` |
| `POST` | `/api/auth/change-password` | `persona_session` cookie | current + new password | `200` after verifying the current password; rotates the session and deletes outstanding tickets |
| `GET` | `/health` | none | — | `200 {"ok":true,"foreign_keys":true,"journal_mode":"wal"}` |

New TOTP enrollments use HMAC-SHA-1 for compatibility with manual authenticator setup. Verification also accepts legacy HMAC-SHA-256 codes for existing factors; both algorithms share the same replay-protected time step and rate limits. Accepting both algorithms increases the number of valid guesses per attempt.

```mermaid
sequenceDiagram
    participant U as Browser / WebView
    participant H as axum / auth_server
    participant P as Diesel pool
    participant D as SQLite

    U->>H: POST /api/auth/sign-in/email
    H->>H: validate password in spawn_blocking
    H->>P: read role + enabled factor
    P-->>H: doctor/administrator without an enabled factor
    H->>D: INSERT mfa_tickets(purpose = enroll)
    H-->>U: 200 mfaSetupRequired + mfaSetupTicket, no session cookie
    U->>H: POST /api/auth/mfa/enroll {ticket}
    H->>D: INSERT user_mfa(enabled = 0), return secret once
    U->>H: POST /api/auth/mfa/confirm {ticket, code}
    H->>D: BEGIN IMMEDIATE, check ticket, consume TOTP step, enable factor
    H->>D: INSERT sessions(mfa_verified = 1), consume ticket, INSERT recovery code hashes
    P-->>H: commit
    H-->>U: 200 user + recoveryCodes once, Set-Cookie persona_session
    U->>H: GET /api/auth/get-session with cookie
    H->>P: resolve_actor checks role + enabled factor + sessions.mfa_verified
    H-->>U: 200 session + user
```

Rules:

- Entity ids are UUID v7 text. Email is trimmed and lowercased before storage; the column is `UNIQUE COLLATE NOCASE`.
- Passwords require at least 8 characters and are hashed with Argon2 defaults. `user_json` omits `password_hash`; the hash never leaves the server.
- A session token is two concatenated UUID v4 values (64 hex characters). Only `SHA-256(token)` is stored, under a unique index, so a database leak yields no usable token.
- Sessions expire after 30 days. The cookie is `persona_session; Path=/; HttpOnly; SameSite=Lax; Max-Age=2592000`, plus `Secure` when `PERSONA_COOKIE_SECURE` is true.
- Sign-out deletes only the presented session; revoking a device invalidates the sessions carrying its `sessions.device_id`.
- **Account factors (D-23; 78-BZ).** Password-only login is available when no factor is enabled; enabled factors require a fresh challenge. This replaces spec 46-AT's mandatory enrollment by role. D-24 separately requires stronger assurance before real issuance and privileged clinical access. Historical enrollment and recovery descriptions below do not define the D-24 gate.
- **Synthetic development and staging administrator (specs 53-BA, 66-BN).** The shared demo account is for isolated synthetic environments only; do not use it as clinical authorization. The old 46-AT enrollment rules were superseded by D-23.
- **Authorized offline resumption (spec 47-AU amendment).** Desktop may restore a previously MFA-authenticated, unexpired cached session without a new challenge after restart. Legacy privileged caches without token-bound local assurance are denied. First login, enrollment, challenge and recovery still require the server. A reachable server refusal clears cached authentication; remote revocation and membership changes cannot be detected while disconnected. Local assurance metadata relies on app-data permissions and OS disk encryption, not on server-verifiable offline credentials.
- For a factor-enabled account, password login returns a short-lived, purpose-bound challenge ticket before granting a full session. Enrollment and challenge tickets are user-bound and single-use; they are not session cookies.
- TOTP steps are recorded in `user_mfa.last_step` with a conditional update, so a code replayed across concurrent challenges or enrollment confirmation fails. Recovery codes are 10 single-use values shown once, stored as salted SHA-256 hashes; registration requires a fully MFA-verified session and invalidates the old set.
- Recovery uses password + one unused recovery code, atomically consumes the code, revokes every session and ticket, deletes the factor, and returns only an enrollment ticket. There is no password-only disable endpoint. Lost factor **and** lost codes require the operator-only offline command below; it does not verify identity itself.
- `/api/auth/change-password` rotates the session, deletes outstanding tickets, and preserves `mfa_verified` only from a fully verified privileged actor.
- **Operator recovery (offline, local only):** on the server host with exclusive database access, run `cargo run --no-default-features --features server -- --recover-mfa --user <user-id> --operator <operator-id> --approval <reference>` (or the built binary with the same flags). Independent identity verification and written approval happen outside the command. The command takes a `BEGIN EXCLUSIVE` lock with `PRAGMA locking_mode=EXCLUSIVE`, clears the factor and recovery codes, revokes all sessions/tickets, appends a secret-free `operator_mfa_recovery` audit event, and exits non-zero without partial changes on failure. The next password login enters restricted enrollment, never a normal session.
- **Rollout and rollback:** `20261130000001_mandatory_mfa` deletes existing doctor/administrator sessions (including sessions created before assurance was tracked), preserves enabled TOTP secrets, and invalidates pending setups. Its `down.sql` drops the ticket/recovery tables and the assurance columns; rolling back **relaxes enforcement** and leaves privileged sessions without assurance, so operators must revoke privileged sessions after any rollback.
- Email verification, self-service password reset, and account lockout do not exist. Auth and verification traffic carry per-IP limits (`AUTH_RATE_LIMIT_PER_MINUTE`, `VERIFY_RATE_LIMIT_PER_MINUTE`) keyed by the client IP from `PERSONA_TRUSTED_PROXY_CIDRS` (§14) — the socket peer unless the peer is a trusted proxy supplying `X-Forwarded-For`.

Security findings in the current implementation:

| Finding | Evidence | Impact | Action |
|---|---|---|---|
| Token returned in the JSON body as well as the cookie | `session_response` | an XSS can read a credential that `HttpOnly` otherwise protects | closed: `session_response` returns the user only and sets the `HttpOnly` cookie; the desktop client reads the token from `Set-Cookie` |
| Account enumeration | sign-up returns `409`; sign-in skipped Argon2 for unknown emails | email discovery and timing signal | closed: sign-in burns a dummy Argon2 hash for unknown emails with a uniform `401`, and `AUTH_RATE_LIMIT_PER_MINUTE` limits the endpoints (spec 12-L); sign-up keeps `409` — enumeration is inherent to account creation (accepted residual) |
| No CSRF token or `Origin` check | cookie auth with JSON `POST` | `SameSite=Lax` mitigates, but lacks defense in depth | closed: `server::origin_guard` rejects state-changing `Origin` headers outside `PERSONA_WEB_ORIGINS`, `x-forwarded-host`/`Host`, or the `dx serve` proxy's loopback devserver origin (spec 12-L) |
| No security headers or CORS layer | router composition | no CSP/HSTS surface; a browser-served second origin would fail without CORS | closed: CSP, `nosniff`, `Referrer-Policy`, `X-Frame-Options`, optional HSTS, and credentialed CORS (spec 12-L) |

Debug builds permit JavaScript `unsafe-eval` in CSP because the Dioxus development bundle requires dynamic function construction for hydration. Release builds retain `wasm-unsafe-eval` without JavaScript `unsafe-eval`. This distinction is compile-time, not controlled by deployment environment variables; deployed production artifacts must use release builds.

### Platform administrator

`platform_admin` mounts server-rendered Axum forms outside the Dioxus shell and clinic CORS routes. `/admin/setup` supports first activation and host-authorized recovery; `/admin/login` verifies password before a separate TOTP challenge. Enrollment and challenge cookies carry short-lived opaque tokens, not session authority. Enrollment consumes the host code and records the accepted TOTP step in the same SQLite transaction as the credential change and audit event. Login checks the step monotonically and atomically consumes its challenge before issuing a session.

Only `persona_platform_session` can authorize `/admin` and `/admin/status`; clinic and portal cookies and bearer tokens have no platform authority. The platform cookie is HttpOnly, SameSite=Strict, scoped to `/admin`, and Secure in production. Every protected request checks the server-side session and account lock. Status checks do not renew idle time. A database error renders a generic unavailable state, never account information. All admin responses are `no-store`. Form mutations require the exact same `Origin`; setup, recovery and login use the existing per-client IP auth limit with trusted proxy handling.

The installer commands open the configured, already migrated SQLite database without starting HTTP. They issue a hashed, rotating 15-minute code and append a platform event. Recovery also locks the account and revokes all platform sessions and challenges in the same transaction. See the runbook for terminal handling and snapshot restore.

## 6. Data access contract

Storage conventions follow DB §1: UUID v7 `TEXT` ids, RFC3339 UTC timestamps, `YYYY-MM-DD` dates, `TEXT` + `CHECK` enums, integer cents for USD, and booleans as `INTEGER 0/1`.

Connection rules:

1. **Foreign keys.** SQLite requires `PRAGMA foreign_keys = ON` per connection. `db::ConnectionPragmas`, an r2d2 `CustomizeConnection`, sets it on every acquire, so no query path can bypass it; `/health` exposes the effective value through the pool.
2. **Concurrency.** The customizer sets `journal_mode = WAL`, `busy_timeout = 5000`, and `synchronous = NORMAL`. `db::write_transaction` (deferred `BEGIN`) and `db::immediate_transaction` (raw `BEGIN IMMEDIATE`) retry `database is locked` with bounded attempts. Issuance and quota paths use `immediate_transaction`, not their own `BEGIN IMMEDIATE` or retry loop.
3. **Blocking work.** Diesel calls and Argon2 run in `spawn_blocking`. Never hold a pooled connection or a Dioxus signal lock across `.await`; `clippy.toml` already rejects the signal-lock case.
4. **Transactions.** Multi-row invariants belong in one transaction: sign-up (user + session), issuance (clinic counter, issued prescription and document snapshot, verification code, audit), payment resolution (event + transaction + subscription, v1.1), and retention trim. Use the `db` helpers instead of Diesel `transaction()` when the transaction must take the write lock up front.
5. **Migrations.** Append-only and embedded. Planned order: `create_auth` ✅ → app schema ✅ → `sessions.device_id` ✅ (spec 04-D) → billing ⬜ v1.1 (DB §8). Update `src/schema.rs` in the same change as each migration; startup applies pending migrations before serving.
6. **Scoping.** Clinic and role filters belong in the service layer, never in client-supplied query parameters. The dashboard and route guards are not an authorization boundary.
   Prescription reads and mutations also enforce ownership and lifecycle status. Doctors see their own rows and unassigned drafts; nursing reads clinic rows and edits drafts; secretaries read issued rows; administrators read clinic-wide. Only the owning doctor signs an assigned draft or transitions an issued row; a doctor may sign an unassigned draft. Desktop cache reads additionally require matching identity and role provenance. Legacy rows without provenance remain hidden until authorized online; unsynced work and its outbox are preserved.
7. **Assets.** Uploads reserve a `pending` row and count it against the v1 quota (1 library image per clinic) in a `BEGIN IMMEDIATE` transaction, then upload and mark it `ready`; failures delete the row and object. Deletion checks `template_version_assets` and retained prescriptions before touching the object. The 5/1/0 state quota and the cancellation purge are v1.1 (PRD §5.8, D-05).

The connection pragmas live in the r2d2 customizer in `db.rs`; `database-design.md` matches that.

## 7. Client and route shell

`App` provides two context signals: `Option<SessionUser>` and a `checked` flag. A single `use_effect` calls `fetch_session` after mount. `Navbar` reads the session for sign-out; `Dashboard` redirects to `/login` with `navigator.replace` once the check completes and no session exists.

| Route | Layout | Guard | Status |
|---|---|---|---|
| `/` | `Navbar` | none | ✅ |
| `/login` | `Navbar` | none; signed-in users see their session | ✅ |
| `/dashboard` | `Navbar` | client-side redirect when signed out | ✅ |
| `/patients*` | `Navbar` | role- and session-dependent (sitemap §1.2) | ✅ (CRUD + prescription history) |
| `/templates*` | `Navbar` | doctor or administrator (sitemap §1.2) | ✅ |
| `/settings*` | `Navbar` | role- and session-dependent (sitemap §1.2) | ✅ (clinic image library in spec 06-F) |
| `/prescriptions*` | `Navbar` | role- and session-dependent (sitemap §1.2) | ✅ (forms and inputs, items, sign, void, supersede, A4 preview, PDF) |
| `/audit`, `/verify/:code` | shell / standalone | role- and session-dependent (sitemap §1.2); `/verify/:code` public | ✅ |

Rules and current limits:

- The `#[layout(Navbar)]` on `Home` (`main.rs:51`) is never closed with `#[end_layout]`, so `Navbar` wraps every route declared after it — `/`, `/login`, and the whole authenticated shell. `Verify` is declared before the marker (`main.rs:49-50`), so `/verify/:code` renders without the band. The sitemap separates public routes from the authenticated shell; add `#[end_layout]` and a second layout group when the shell gains nav sections and sync indicators.
- The redirect is client-side only. SSR still renders the page shell for an unauthenticated request, and any future PHI load must be authorized in the service layer behind the REST handler. Never rely on the redirect for data protection (PRD §3).
- The session fetch is a `use_effect`, so the first SSR paint is signed-out and flips after hydration. Data pages load through the authorized `/api/*` endpoints (`use_resource` or SSR-side fetch) so the first render carries the authorized result instead of an unauthenticated stub.
- UI code must copy signal values before awaiting. Holding `WriteLock` or `GenerationalRef` across `.await` is flagged by the `clippy.toml` configuration.
- No JavaScript interop: text entry is plain Dioxus forms and inputs (PRD D-21) — no WYSIWYG editor, no rich text, no bridge, no contenteditable. Single-line inputs, multi-line textareas, selects, and check controls hold plain-text values only, online and offline. The forms emit schema-checked structured JSON (`doc_json`) and raw HTML is never persisted or rendered.

Auth transport is resolved in spec 04-D:

| Runtime | Behavior | Result |
|---|---|---|
| Web on the same host and port | relative `/api/*` base; `fetch_credentials_include` | works on the development machine and behind TLS |
| Web behind TLS or a domain | relative base | same-origin requests preserve the cookie |
| Desktop (native) | `reqwest` cookie store; `PERSONA_SERVER_ORIGIN` | the session cookie is stored and sent, so auth persists |
| Remote desktop | configurable origin | calls the configured server, not a loopback constant |

Decision: application data is exposed as REST under `/api/*` with the session cookie (chosen — specs 02-B/04-D). The client splits the base URL (relative on wasm, configurable origin + cookie jar on native), the session cookie stays `SameSite=Lax`, and the server allows credentialed CORS for the web origins listed in `PERSONA_WEB_ORIGINS` (native `reqwest` is not a browser and needs no CORS). The server stays authoritative: every read and write is authorized in the service layer. This must be in place before shipping desktop or terminating TLS.

## 8. Target domains and their contracts

| Domain | Server contract | Stores | Gate | Status | PRD |
|---|---|---|---|---|---|
| Profile and membership | session → profile, role, clinic membership, doctor details | `users`, `sessions`, `profiles`, `clinic_members`, `doctors` | session | ✅ | §3, DB §2 |
| Patients | CRUD, cédula dedupe, soft delete | `patients` | role + clinic | ✅ | FR-001–003 |
| Templates | draft, publish immutable version, pin assets | `templates`, `template_versions`, `template_version_assets`, `assets` | doctor owner or administrator | ✅ | FR-020–024 |
| Images | upload/delete, v1 quota (1), 15-min signed URLs, template pinning; placeholder rendering is v1.1 | `assets`, `template_version_assets` | role + quota | ✅ | FR-080–085 |
| Prescriptions | `draft → signed → superseded/voided`; the server assigns numbers at issuance | `prescriptions`, `prescription_items`, `rx_counters`, `verification_codes` | Doctor issues; Nursing drafts; Secretary reads/reprints; Administrator reads clinic-wide | 🟡 68-BP cutover pending | FR-010–014 |
| Verification | opaque code → public status, no PHI | `verification_codes` | public, rate limited | ✅ | FR-050 |
| Audit | append-only actor/action/entity and sensitive reads (DB triggers block update/delete) | `audit_log` | administrator read | ✅ | PRD §6 |
| Sync | idempotent draft uploads and authorized issued-record downloads; SSE notifications | client cache + outbox | v1: none; v1.1: `can_sync` | 🟡 68-BP prescription contract pending | FR-040–043 |
| Billing (v1.1) | plan, trial, subscription, transactions, events | billing tables (not in v1) | administrator | ⬜ v1.1 | FR-060–070 |

`users` is auth-owned. The app profile is `profiles`, linked by `auth_user_id`, because the two names collide in PRD §6 (DB §1). UI labels such as "Users" map to profiles plus `clinic_members`, not to the auth table.

## 9. Desktop continuity and online issuance

```mermaid
flowchart LR
    D["Desktop draft · local or cached"] --> Q["Outbox · draft changes"]
    Q -->|reconnect| A["Server draft · acknowledged revision"]
    Q -->|revision conflict| C["Keep local and server drafts for review"]
    C -->|resolved| A
    A -->|explicit doctor action · online| I["One write transaction · counter, snapshot, code, audit"]
    I --> H["Server-issued record"]
    H -->|authorized cache download| V["Offline history, detail and A4 view · read-only"]
```

- Desktop replays eligible draft mutations oldest-first with stable operation identity, `attempts`, `next_retry_at`, and a visible failure state. Replays do not duplicate server records. Sync writes never issue, void, or supersede prescriptions.
- Compare draft revisions on the server. Keep the local working draft and queued edits across restart, failed upload, or conflict. The doctor may issue only after draft edits are acknowledged and conflicts resolved.
- Validate the doctor, clinic, draft revision, and acknowledgment of warnings on the server. In one `BEGIN IMMEDIATE` transaction, increment the clinic counter once, freeze the issued document, create the code, and audit. A correction records the replacement and changes the original's lifecycle status in the same transaction. No device reserves numbers or submits an issued snapshot.
- If the issue response is lost, fetch the authoritative state or retry the same request. A committed issue returns the same result; a failed or offline request never queues a lifecycle write or invents a local issue.
- Desktop downloads authorized issued records and their frozen render inputs. Do not use the cache to bypass an explicit server refusal. Cache misses and expired records require connection.
- v1 has no entitlement gate. Deferred v1.1 sync re-evaluates `can_sync` for gated writes; see PRD O-10 for the unresolved issuance policy.
- Server wins for signed data. Only an in-progress draft prompts for a conflict choice.
- Eviction applies only to server-backed rows outside `clinics.retention_days` (default 30). Keep local-only drafts, unacknowledged edits, conflicts, and recovery copies.
- Desktop template drafts are separate durable, actor/clinic-scoped records, not cached published versions. Local Save validates and atomically stores the document, theme/margin and captured server baseline without queuing a version mutation. Draft-backed template rows and their linked server identities are protected from cache eviction.
- The **template** editor and preview prefer the saved local template draft. They can render cached referenced images and use placeholders when bytes are missing. Malformed documents and cache-read failures show an error instead of an editable default. Web remains online-only. Offline **prescription** drafts use text-only image and QR placeholders (§11).
- Explicit template server save compares the captured version identity and revision before using the existing authorized version API. Conflicts, missing or archived versions, transport failures and refusals preserve local content. Only successful server save clears the unsynced marker; a local-only or changed draft cannot publish. Existing outbox rows are retained.
- `pending_sync` is derived from the outbox, not a prescription lifecycle state or a PDF mode. A synchronized draft is still a draft; issued content remains server-authoritative.

Sync pushes over SSE from the existing axum router, with a 30-second polling fallback (PRD D-11). Do not add a second socket server.

## 10. Images and storage (1 image in v1; state-based in v1.1)

In v1 the library holds one 10 MB image per clinic; the clinic logo is a separate branding asset and does not count. The v1.1 billing entitlement restores the state-based library below: 5 images while `active` or `past_due`, 1 while `trialing` or `locked`, and 0 while `canceled`.

| Entitlement | Library uploads | Rendering |
|---|---|---|
| `trialing` | 1 | 1 library image + branding |
| `active` | 5 | all + branding |
| `past_due` within grace | 5 | 1 library image + branding; the rest show a placeholder |
| `locked` | 0 | 1 retained library image + branding |
| `canceled` | 0 | placeholders only; assets are soft-deleted |

| Rule | Value | Enforced at |
|---|---|---|
| Images per clinic | v1: 1; v1.1: 5 for `active`/`past_due`, 1 for `trialing`/`locked`, 0 for `canceled` (non-deleted `kind='image'` rows) | service transaction (count + insert) |
| Size per image | 10 MB (10,485,760 bytes) | stream cap + DB CHECK |
| Formats | JPEG, PNG (WebP and SVG rejected) | magic-byte sniff + decoder |
| Branding assets | logo only, excluded from the quota (no signature/stamp — D-06) | service |
| Storage key | `clinics/{clinic_id}/images/{asset_id}` | upload service |
| Access | private MinIO bucket; 15-minute signed GET URLs | bucket policy + signer |

```mermaid
sequenceDiagram
    participant U as Client
    participant S as Server
    participant D as SQLite
    participant B as MinIO bucket

    U->>S: upload image, at most 10 MB
    S->>S: session, role, quota check (v1: 1)
    S->>D: BEGIN IMMEDIATE, count image assets
    alt quota full
        S-->>U: 409 image_quota_exceeded
    else slot available
        S->>D: insert asset pending
        S->>S: sniff MIME, decode, strip EXIF, sha256
        S->>B: PUT object
        S->>D: mark ready
        S-->>U: 201 asset_id + signed GET URL
    end
```

Rules:

- v1 allows 1 library image per clinic; `active`/`past_due` (5), `trialing`/`locked` (1), and `canceled` (0) are the v1.1 gate. `locked`/`canceled` never accept uploads, and from `past_due` only the logo and one image render (v1.1).
- Uploads are server-proxied in v1: the 10 MiB cap, magic-byte MIME check, image decode, and EXIF/GPS strip happen before the object is marked `ready`. No presigned browser PUT.
- Reserve a `pending` row in a `BEGIN IMMEDIATE` transaction before the PUT, so the state quota cannot be raced. A failed upload deletes the row and object; a cleanup job removes `pending` rows older than one hour.
- The MinIO bucket is private, served only through 15-minute signed GET URLs. Object keys and URLs carry no PHI.
- Publishing a template writes `template_version_assets`. Deleting an image is blocked while any published version or retained prescription references it; delete the object last. The `canceled` soft-delete and object purge are v1.1 and leave pins intact with placeholder rendering (D-05).
- Cache pinned images for supported offline template previews and cached issued-document rendering; verify SHA-256 and cap each file at its 10 MiB upload cap. Never evict an asset referenced by a retained cached template or issued record. Offline prescription draft output uses text-only placeholders instead of these bytes.
- Uploads are online-only in v1: the desktop caches existing images but does not queue image files in the outbox.
- Upload and delete (including the cancellation purge) write `audit_log` rows (`asset_upload`, `asset_delete`) with metadata only.

## 11. PDF, QR, verification

Pipeline:

1. `GET /api/prescriptions/:id/pdf` authorizes the session, role, and clinic. It renders server-issued records (`signed`, `superseded`, `voided`) and rejects drafts (`422`).
2. Use the immutable issuance snapshot, pinned asset bytes, and original `verification_codes.code` for an issued document. Do not substitute current clinical data, templates, or images.
3. `pdf::render` builds a `PdfDocument` and one `PdfPage` per A4 sheet (210×297 mm) with explicit ops: embedded TTF text runs, rules, image XObjects, and the QR PNG. Page breaks, repeated header/footer, and margins are computed by the renderer — there is no CSS engine.
4. Issued output embeds an opaque QR at `https://<domain>/verify/{code}` without PHI. Offline desktop draft preview/print uses the draft's real clinical fields and layout, the `BORRADOR — NO EMITIDO` marker, and text-only labels for QR and image slots. It never uses cached logo/image bytes, a verification value/link, or a final number/timestamp.
5. Web serves issued bytes with the documented `Content-Disposition` filename (FR-032). Desktop uses the same renderer in-process for authorized cached issued documents and eligible offline draft copies. PDF actions remain explicit; neither the server nor the desktop cache stores generated PDF bytes.
6. Regeneration uses the pinned version and the same renderer build, so a reprint reproduces the issued content (not guaranteed byte-identical across renderer upgrades).

Constraints:

- One layout model (`doc_json`) for the forms, the preview, and the PDF. The preview is the browser projection; the PDF render is authoritative. Fix fidelity in `src/pdf.rs`, never with a second template.
- `src/pdf.rs` is pure: no SQL, no filesystem, no clock beyond the passed issue timestamp. Input is the layout model + pinned asset bytes + variables, so desktop and server produce the same document and the golden fixture stays stable.
- The runtime image (`debian:bookworm-slim`) gets no Chromium and no host fonts: the renderer embeds TTF bytes (`include_bytes!` or bundled assets), so output does not depend on the host's font set.
- PDFs are never stored. There is no `pdf_blob` column; the route streams a fresh render from immutable data.
- Rendering is CPU-bound: call it inside `spawn_blocking`, never on the reactor.
- The public verification page will be unauthenticated and rate-limited. Its response is limited to status, doctor, date, and prescription number; "not found" means no matching `code_hash` row.

## 12. Billing and entitlement (v1.1 — not in v1)

**Not implemented in v1.** v1 ships with no billing tables, entitlement gate, or scheduler; retention dates live on `clinics` (`server_retention_until`, `data_grace_ends_at`). The design below is the v1.1 plan (PRD D-04).

- One subscription per clinic, created with the clinic. The trial is set at creation; retention boundaries live only on `clinics` and are not user-editable (FR-061).
- Plan amounts are seeded tax-inclusive; the IVA rate is effective-dated in `tax_rates`, and each transaction snapshots `tax_rate_bps`, `net_cents`, and `tax_cents` (DB §8). Later price or IVA changes never rewrite history.
- Checkout (first charge) inserts a `payment_transactions` row whose UUID v7 is the PayPhone `clientTransactionId`, then redirects to the PayPhone payment button/box (Visa/Mastercard) with the plan amount, reference, and an HTTPS `responseUrl`. PayPhone returns `id`, `clientTransactionID`, and `ctoken`; the server confirms the charge and stores the token after consent (`payment_methods`). Renewals POST `/api/transaction/web` with the stored `ctoken` and an AES-256-CBC `cardHolder`. PayPhone states tokenization is not automatic recurring — the app schedules charges.
- `can_sync` is derived from status plus time, not a mutable flag. It allows `trialing` before `trial_ends_at` and `active`/`past_due` before the grace deadline. `locked` and `canceled` deny writes with `402 sync_locked`.
- Keep authorized desktop draft work, cached issued viewing and reprints, auth, and public verification available independently of billing. The entitlement policy for online issuance under v1.1 is unresolved (PRD O-10); no gate ships in v1.
- One in-flight pending transaction per subscription. Renewals are tokenized charges; a decline gets a 7-day `past_due` grace with retries on days 0, +2, and +4 before `locked`. Only Visa and Mastercard are eligible, and explicit consent is required before storing the token.
- After a lapse, data beyond the free window is exportable for 30 days before the trim. The trim job runs by default (D-12) and never deletes the first 3 months; counsel sign-off remains a production prerequisite (PRD §9).
- The image library is state-based: `active` uploads 5 and renders all; `past_due` uploads 5 but renders 1; `trialing` uploads 1; `locked` uploads none but renders 1; `canceled` uploads none and soft-deletes assets.
- v1.1 checkout work is gated on PayPhone authorizing the merchant for tokenization (application + review) and accepting the 10%/6-month balance hold.
- Same-day API Reverse is automated; later refunds are manual by the Administrator and audited (`payment_transactions.status='reversed'`).

```mermaid
sequenceDiagram
    participant ADM as Administrator
    participant UI as Settings / billing
    participant S as Server
    participant PP as PayPhone

    ADM->>UI: select plan, accept token storage
    UI->>S: start checkout
    S->>S: insert pending transaction, id = clientTransactionId
    S-->>UI: redirect to PayPhone payment button/box
    UI->>PP: pay with Visa/Mastercard
    PP-->>S: responseUrl with id, clientTransactionID, ctoken
    S->>PP: confirm charge
    PP-->>S: statusCode 3 approved + cardholder data
    S->>S: store payment_method + payment_events + subscription active
    S-->>UI: entitlement active, outbox drains
    Note over S,PP: Renewals POST /api/transaction/web with the stored ctoken
```

## 13. Jobs and single-node operations

| Job | Trigger | Writes | Idempotency | Status |
|---|---|---|---|---|
| Asset cleanup | `JOBS_INTERVAL_SECONDS` (default 3600) | delete `pending` assets older than one hour and their objects | age + object key | ✅ (object-failure atomicity gap: `specs/divergences/13-M-stale-asset-cleanup.md`) |
| Trial expiry (v1.1) | scheduler | `subscriptions` trialing→locked, audit | compare timestamps | ⬜ v1.1 |
| Renewal request (v1.1) | `next_charge_at` | pending transaction + tokenized charge (`/api/transaction/web`) | one pending per subscription | ⬜ v1.1 |
| Payment confirmation (v1.1) | 60 s while pending | `payment_events`, activation | event hash + status | ⬜ v1.1 |
| Dunning (v1.1) | days 0/+2/+4, then lock | `past_due` → `locked` | status transitions | ⬜ v1.1 |
| Retention trim | after `data_grace_ends_at` | delete beyond the 3-month window; `clinics` export offered first at `/settings/clinic` | recompute deadline | ✅ (on in v1, D-12; `RETENTION_TRIM_ENABLED`) |
| Session purge | `JOBS_INTERVAL_SECONDS` | delete expired sessions | by `expires_at` | ✅ (plus lazy reject on get-session) |
| Backup | `BACKUP_INTERVAL_SECONDS` (default 86400) | `VACUUM INTO` snapshot encrypted with `age`, plus MinIO `mc` mirror | date-stamped | ✅ (mirror-check gap: `13-M-backup-minio-mirror.md`) |

Single-node invariant: in-process scheduler + SQLite + a filesystem volume means exactly one writer replica. Two replicas would split the database and could double-charge a clinic. Horizontal scaling requires an external database and job locking, which is out of v1 scope. Compose restarts the container (`unless-stopped`) and probes `/health` every 5 seconds; TLS must terminate outside the container and is not shipped in Compose.

The [eHost VPS deployment procedure](../deploy/README.md) replaces the runbook's source-build launch on that host. GitHub-hosted runners verify and publish the web and MinIO images; the VPS pulls those digests and keeps its SQLite and MinIO volumes. Host Caddy serves the app and signed asset reads on separate HTTPS hosts, with Docker publishes restricted to loopback. Operator bootstrap, public acceptance and capacity measurements remain tracked in [81-CC](../specs/81-CC-github-actions-vps-deploy.md).

## 14. Configuration

Root `.env.schema` is an optional host-side Varlock 1.26.0 preflight, not a Rust loader. See [local commands](../persona-sanus/README.md#run-locally) and [production commands](runbook.md#1-deploy). It supplies no defaults. `@sensitive` marks credentials, private paths, device identity and proxy configuration; other entries are non-secret. OS `HOME`/`APPDATA`, Dioxus `DIOXUS_DEVSERVER_IP`/`DIOXUS_DEVSERVER_PORT` and test-only `PDF_FIDELITY_OUTPUT_DIR` are not deployment inputs.

Compose interpolates environment, cookies, public URLs, web origins, asset credentials, backup recipient, host backup path, retention and both intervals. It fixes the app bind, database, bucket (`persona-assets`), internal endpoint (`http://minio:9000`), region, TTL and container backup path. Local credentials default to `persona` / `persona-secret` only for synthetic use. Other settings, including proxy CIDRs, limits and update signing, require explicit service mappings to reach a container. Never forward the entire host environment.

Production preflight targets the deployed Compose stack, including storage and encrypted backups. It requires HTTPS DNS bases (no IP literals, localhost, userinfo, query or fragment), secure cookies, non-default credentials and a public age recipient. It does not check DNS, TLS, credential strength, filesystem access, key validity, numeric overflow for seconds, or feature completeness. Rust still handles SQLite paths, CIDRs, origins, storage initialization, update transport/version checks and release startup guards. `age` checks the recipient. Direct local runs may omit all optional features.

| Variable | Default | Scope | Notes |
|---|---|---|---|
| `PERSONA_ENV` | unset | server | Compose defaults to `development`; only `development` and `staging` enable the synthetic administrator (§5). Deploy with `production`. |
| `PERSONA_BACKUP_DIR` | `./backups` | Compose host | bind source for `/backups` |
| `DATABASE_URL` | `sqlite://app.db` | server | Compose uses `sqlite:///data/app.db` |
| `PERSONA_COOKIE_SECURE` | `false` | server | `1` or `true`; enable behind TLS |
| `IP` | `127.0.0.1` | server | Compose sets `0.0.0.0` |
| `PORT` | `8080` | server | Compose maps `8080:8080` |
| `PUBLIC_BASE_URL` | `http://127.0.0.1:8080` fallback | server | ✅ absolute base for QR/verification links, e.g. `https://rx.example.com`; the loopback fallback must be overridden for any real deployment (`specs/divergences/13-M-compose-production-config.md`) |
| `PAYPHONE_TOKEN` | — | server | ⬜ v1.1 secret, never shipped to clients |
| `PAYPHONE_STORE_ID` | — | server | ⬜ v1.1 |
| `PAYPHONE_CODING_PASSWORD` | — | server | ⬜ v1.1 AES-256-CBC key for `cardHolder` |
| `RETENTION_TRIM_ENABLED` | `true` | server | Legacy destructive runtime default, not clinical policy. See [runbook containment](runbook.md#5-retention-and-legal-prerequisites) before real-data use. |
| `UPDATE_MANIFEST_URL` | — | desktop | ✅ signed auto-update manifest (D-08); HTTPS-only in release builds, loopback-HTTP dev exception behind `PERSONA_UPDATE_ALLOW_INSECURE_HTTP` — see runbook §6 |
| `UPDATE_PUBLIC_KEY` | — | desktop | ✅ base64 ed25519 public key that verifies the manifest |
| `UPDATE_SIGNING_KEY` | — | server | ✅ base64 ed25519 seed that signs the served manifest (`GET /api/updates/manifest`) |
| `UPDATE_MANIFEST_VERSION` · `UPDATE_MANIFEST_DOWNLOAD_URL` · `UPDATE_MANIFEST_ROLLOUT` · `UPDATE_MANIFEST_SHA256` | — / — / `100` / — | server | Set rollout `0` explicitly before enabling signing. The client checks the signed hex SHA-256 after download. |
| `PERSONA_UPDATE_ALLOW_INSECURE_HTTP` | unset | desktop | debug builds only: `1` or `true` allows `http` manifest/artifact URLs on loopback hosts; release builds always require HTTPS |
| `JOBS_INTERVAL_SECONDS` | `3600` | server | ✅ session purge, stale asset cleanup, retention trim cadence |
| `BACKUP_INTERVAL_SECONDS` | `86400` | server | ✅ daily backup cadence |
| `BACKUP_DIR` | `./backups` | server | Compose sets `/backups`; `VACUUM INTO` + `mc mirror` targets |
| `BACKUP_AGE_RECIPIENT` | — | server | `age1…` recipient that encrypts each snapshot; unset skips the backup |
| `PERSONA_DEVICE_ID` | — | desktop | test override for the rollout-bucket identity; when unset or empty the client uses the persisted `device::device_id()` and never passes an empty string into rollout evaluation |
| `PERSONA_LOCAL_DATA_DIR` | app-data dir | desktop | local cache SQLite + asset cache location |
| `ASSETS_BUCKET` | — | server | ✅ private bucket name |
| `ASSETS_ENDPOINT` | — | server | ✅ S3-compatible endpoint |
| `ASSETS_REGION` | `us-east-1` | server | ✅ |
| `ASSETS_ACCESS_KEY_ID` | — | server | ✅ secret, never shipped |
| `ASSETS_SECRET_ACCESS_KEY` | — | server | ✅ secret, never shipped |
| `ASSETS_SIGNED_URL_TTL_SECONDS` | `900` | server | ✅ 15-minute GET URLs |
| `ASSETS_PUBLIC_ENDPOINT` | `ASSETS_ENDPOINT` | server | ✅ browser-reachable base for signed URLs (Compose: host-published MinIO port, not `http://minio:9000`) |
| `PERSONA_WEB_ORIGINS` | `` (same-origin only) | server | ✅ comma-separated web origins allowed by credentialed CORS (spec 04-D); the same-origin fallback compares the request `Origin` against `x-forwarded-host`/`Host` (proxy-aware, so a TLS terminator that rewrites `Host` still passes), and a request proxied by `dx serve` may carry a loopback `Origin` on `DIOXUS_DEVSERVER_PORT` because the dev proxy rewrites `Host` to the backend's ephemeral port |
| `PERSONA_SERVER_ORIGIN` | `http://127.0.0.1:8080` | client | native API origin; the wasm client always uses relative paths (spec 04-D) |
| `VERIFY_RATE_LIMIT_PER_MINUTE` | `10` | server | ✅ public verification per-IP limit (spec 09-I) |
| `AUTH_RATE_LIMIT_PER_MINUTE` | `20` | server | ✅ auth-endpoint per-IP limit (spec 12-L) |
| `PERSONA_TRUSTED_PROXY_CIDRS` | `` (trust none) | server | comma-separated CIDRs of the TLS terminator; only a peer inside a CIDR may supply `X-Forwarded-For`, parsed right-to-left skipping trusted hops; empty means the socket peer is always the client IP |


MinIO runs as a Compose service; `ASSETS_ENDPOINT` points at it and the bucket stays private. The LLM URL is per clinic in `clinics.llm_url_template` (DB §5), not a process environment variable. PRD FR-012 agrees (`clinics.llm_url_template`); seed it from configuration if an environment default is wanted.

## 15. Security boundaries

| Boundary | Control | Status |
|---|---|---|
| Image upload | magic-byte JPEG/PNG, decode limits, EXIF strip, private MinIO bucket, 15-min signed URLs, v1 quota 1 × 10 MB (v1.1: 5/1/0) | ✅ spec 06-F |
| Browser ↔ node | TLS outside the container; `Secure` cookie flag | 🟡 flag configurable, TLS is external and absent from Compose |
| Session | `HttpOnly`, `SameSite=Lax`, SHA-256 token hash | ✅ |
| CSRF | `SameSite=Lax` + JSON handlers + `Origin` guard on `POST`/`PUT`/`PATCH`/`DELETE` (`PERSONA_WEB_ORIGINS`, forwarded `Host`, or the `dx serve` loopback devserver origin) | ✅ |
| Authorization | server-side clinic/role checks in the service layer | ✅ (`src/service.rs`; route guards stay UX) |
| PHI minimization | no PHI in URLs, QR, logs, or provider payloads | ✅ (verify returns status/doctor/date/number only; object keys and QR carry no PHI) |
| PHI at rest | SQLite file and desktop cache; OS disk encryption required (D-07) | ⬜ ops |
| Secrets | `PAYPHONE_TOKEN`, `PAYPHONE_STORE_ID`, `PAYPHONE_CODING_PASSWORD` (v1.1) | ⬜ |
| Card token | `ctoken` stored after consent; AES-256-CBC `cardHolder`; no PAN/CVV; revoked on cancel (v1.1) | ⬜ |
| Audit | sensitive reads; append-only enforced by DB triggers; billing transitions are v1.1 | ✅ |
| Abuse controls | rate limits on auth and `/verify/:code`; PayPhone polling is v1.1 | ✅ |
| Device control and MFA | `devices` registered and revocable through `sessions.device_id`; mandatory TOTP MFA for doctors/administrators, purpose-bound tickets, one-use recovery codes, operator-only offline recovery | ✅ |

## 16. Invariants

| Invariant | Enforced at |
|---|---|
| Images: v1 1 per clinic; v1.1 5 `active`/`past_due`, 1 `trialing`/`locked`, 0 `canceled`; ≤10 MiB each; logo excluded | service + DB CHECK (✅) |
| Assets pinned by published versions are never deleted while referenced; the v1.1 cancellation purge soft-deletes and leaves pins | service + `template_version_assets` (✅) |
| One node, one SQLite file; the desktop cache is a replica, not an authority | deployment + `db.rs` |
| The server authorizes; client guards are UX only | service layer (✅) |
| Replayed client mutations are no-ops | `client_id` UNIQUE on `patients`, `templates`, `prescriptions` (✅) |
| Signed prescriptions are immutable; only void/supersede transition them | service layer (✅) |
| A supersede gets a new `rx_number` and verification code; the replaced row keeps its own and becomes `superseded` | transaction + `uq_prescriptions_rx` (✅) |
| The printed/QR verification code is recoverable for reprints (`code` + `code_hash`) | schema (✅) |
| A nursing draft may lack a doctor; any non-draft row requires one | table CHECK + service layer (✅) |
| The server assigns the next clinic `rx_number` only on a committed issue; no local lifecycle write or number reservation | issuance transaction + `rx_counters` + partial unique index (68-BP target) |
| Money is integer cents; transactions snapshot the plan amounts (v1.1) | schema + service layer (⬜) |
| PHI never appears in a URL, QR, log, or provider payload | service/output layer (✅) |
| The outbox is never discarded; only server-backed cache rows expire | desktop cache (✅ — acked rows flip to `synced` and stay as history) |
| Foreign keys are enabled per connection; blocking work stays off the reactor | pool customizer ✅ |
| Migrations are append-only, embedded, and applied before serving | `db.rs` ✅ |

## 17. Risks and open decisions

| # | Risk | Evidence | Severity | Action |
|---|---|---|---|---|
| 1 | ~~Auth client targets loopback and does not carry cookies on desktop~~ resolved | `src/http.rs`, `PERSONA_SERVER_ORIGIN` | — | relative base on wasm, configurable native origin, cookie jar, and credentialed CORS (spec 04-D) |
| 2 | ~~No server-side authorization; only a client redirect~~ resolved | `src/service.rs`, `src/api_server.rs` (spec 02-B) | — | every read/write authorized in the service layer; route guards remain UX |
| 3 | SQLite concurrency was unconfigured | ~~no WAL or busy timeout~~ resolved | — | pool customizer sets WAL/busy timeout/synchronous; `db` write helpers retry `database is locked` |
| 4 | Sync push transport | ~~undefined~~ resolved | — | SSE + 30 s polling fallback (PRD D-11); no second socket server |
| 5 | ~~Idempotency exists only for prescriptions~~ resolved | nullable UNIQUE `client_id` on `patients`, `templates`, `prescriptions` (`create_app_schema`, spec 11-K) | — | replays match on `client_id` and return the existing row |
| 6 | PDF rendering location | ~~undecided~~ resolved | — | `printpdf` in the server and desktop binaries (PRD D-01); shared `src/pdf.rs`; no `from_html` |
| 7 | Scheduler and SQLite assume one replica | in-process jobs | P1 | keep one node; document the scale-out prerequisites |
| 8 | Retention trim conflicts with health-record law | PRD §9 | P1 | enforced in v1 (D-12); export before trim; counsel sign-off before production |
| 9 | ~~Account enumeration and no auth rate limiting~~ resolved | dummy Argon2 hash, uniform `401`, `AUTH_RATE_LIMIT_PER_MINUTE` (spec 12-L) | — | client-IP trust via `PERSONA_TRUSTED_PROXY_CIDRS` (§14) |
| 10 | No observability layer; backup failure paths have tracked gaps | no tracing/metrics layer; `13-M-backup-minio-mirror.md` | P2 | structured logs, metrics; fix the backup divergences |
| 11 | Destructive initial migration drops legacy auth tables | `20261111000000_create_auth/up.sql` | P2 | documented in DB §8: pre-existing accounts must sign up again |
| 12 | ~~`users` name collision resolved as `profiles`~~ resolved | applied in `create_app_schema` | — | `profiles.auth_user_id` links the identity |
| 13 | ~~Image quota race or orphaned objects~~ resolved | `BEGIN IMMEDIATE` reserve + pending row, hourly stale cleanup (`src/assets.rs`, `src/jobs.rs`, spec 06-F) | — | cleanup audit atomicity tracked in `13-M-stale-asset-cleanup.md` |
| 14 | ~~Malicious/oversized image or EXIF/GPS leakage~~ resolved | magic-byte JPEG/PNG, decode limits, EXIF strip, 10 MiB stream cap (`src/assets.rs`) | — | reject WebP/SVG; `asset-probe` covers the path |
| 15 | ~~Bucket credentials or public object exposure~~ resolved | private MinIO bucket, 15-minute signed GET URLs | — | checked-in dev credentials + published ports are a production-config gap: `13-M-compose-production-config.md` |
| 16 | ~~Image deletion or cancellation breaks an issued PDF~~ resolved | `template_version_assets` pin + reference guard in `delete_asset` (spec 06-F) | — | v1.1 cancellation accepts placeholders (PRD D-05) |
| 17 | IVA changes misstate historical charges (v1.1) | `tax_rates` effective-dated | P2 | snapshot `tax_rate_bps`, `net_cents`, and `tax_cents` per transaction |
| 18 | ~~Device revocation not enforceable until `sessions.device_id` lands~~ resolved | `20261112000001_add_session_device`, `src/device.rs` (spec 04-D) | — | revocation rejects the session's device on load |
| 19 | Concurrency or an interrupted issue response could duplicate issuance | PRD D-22 / 68-BP | P1 | Serialize the clinic counter update with issuance, enforce uniqueness, and make the same request idempotent |
| 20 | `printpdf` layout fidelity with manual page ops (no CSS engine), and an upstream crate whose HTML layout is experimental | `src/pdf.rs` shipped; no golden A4 fixture in the repo yet | P1 | golden A4 fixture diffed per PR; explicit ops only, never `from_html`; pin `printpdf` `=0.12.9` and re-run the fixture on upgrade |
| 21 | Auto-update key compromise or bad release | manifest verification and staging are implemented; native signed apply and rollback are not verified | P1 | Keep public rollout disabled until 79-CA passes; key custody in runbook §3. |
| 22 | PayPhone tokenization gated on merchant authorization; 10% of tokenized balances held 6 months; Visa/Mastercard only; `ctoken` is a bearer secret | `docs.payphone.app/tokenizacion` | P1 | apply before M4; consent + encrypted `cardHolder`; revoke on cancel; dunning on declines |

## 18. Verification

Repository policy is end-to-end and integration testing; unit tests are not required (AGENTS.md). Run these from the repository root; they use the existing blocks:

| Change | Gate |
|---|---|
| Any Rust or UI change | `persona-smoke` |
| Compose build, boot, health, auth persistence | `persona-docker-verify` |
| Auth endpoints and public pages | `persona-probe --flow full` |
| Server reachability | `wait-health` |
| Schema design or migration SQL | `sqlite-schema-check` |
| Image upload, quota, signed URL | `asset-probe` |
| PDF route and A4 output | `pdf-probe`: `200`, `application/pdf`, `%PDF-` magic, `MediaBox` floats within ±1 pt of 595.28×841.89 (A4 in points), sanitized `Content-Disposition`, QR decodes to `/verify/`, draft 422 |
| Online-first prescriptions | `specs/done/68-BP-online-first-prescriptions.md` §3: server and desktop gates plus browser/desktop workflow; legacy probe output is not acceptance evidence |

```bash
python3 .blocks/persona-smoke.py --dir persona-sanus --port 8091
python3 .blocks/persona-docker-verify.py --dir . --port 8080
python3 .blocks/persona-probe.py --base http://127.0.0.1:8080 --flow full
python3 .blocks/asset-probe.py --base http://127.0.0.1:8080
python3 .blocks/pdf-probe.py --base http://127.0.0.1:8080
python3 .blocks/wait-health.py --url http://127.0.0.1:8080/health --expect 200 --timeout 60
python3 .blocks/sqlite-schema-check.py --path context/database-design.md --query "select name from sqlite_master where type = 'table' order by name"
```

`sqlite-schema-check` executes the DDL block in memory, so it validates the design before a migration exists; it does not inspect the live `app.db`.

## 19. Source-of-truth precedence and drift

When documents disagree, use this order:

| Topic | Authoritative source |
|---|---|
| Product behavior, roles, functional requirements | `PRD.md` |
| Tables, ids, retention, billing state | `database-design.md` |
| Routes and per-route roles | `sitemap.md` |
| What exists today | code + migrations |

Known drift to reconcile in implementation:

1. The sitemap places `/` and `/login` outside the authenticated shell; the current `Route` enum applies `Navbar` to all routes.
2. The `/dashboard` guard is client-side only, with no server middleware; server-side authorization is the service layer's job (spec 02-B).
3. The database design shows the approved target. Current prescription and desktop schemas still need the 68-BP cutover; billing is v1.1.
4. The PRD decision log (§14) supersedes earlier statements in this document and in the DB/sitemap about PDF rendering, billing scope, numbering, roles, image quota, verification codes, asset kinds, and the editing model (D-21); where they differ, the PRD decision log wins.
5. The v1.1 provider is PayPhone **Tokenization** (`ctoken` + `/api/transaction/web`), not API Sale; PRD §5.7/FR-063–072 and DB §1/§5 are authoritative.
