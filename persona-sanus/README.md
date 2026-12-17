# persona-sanus

intermed.ec: online-first Dioxus prescription app for Ecuador (`es-EC`). The fullstack server runs in one process with app-owned authentication and SQLite (`app.db`) through Diesel. Desktop supports offline drafts and viewing of synced issued prescriptions.

The public product name is exactly `intermed.ec`; `persona-sanus` remains the project, crate, executable, directory, and deployment service name. Existing `PERSONA_*` environment variables, `persona_session` cookie, storage keys, device identity, and local data paths keep their names, including any existing `PersonaSanus` app-data directory. No cache, outbox, or authentication data migration is required by branding.

Brand artwork lives in `assets/`: `logo-intermed-transparent-color.svg` is the default on light surfaces; use the supplied black or white logo variants for appropriate contrasting surfaces without recoloring any artwork. SVG view fragments may crop the wordmark's canvas whitespace without changing the original. The browser uses the supplied `intermed-favicon.svg` / `intermed-favicon.ico`, and Home displays `intermed-cream-splash-colored.svg` alongside the clinical A4 preview. Existing palette, typography, and clinic/doctor logos stay unchanged; the design contract is [context/Design.md](../context/Design.md).

```
persona-sanus/
├─ assets/          # App assets
├─ migrations/      # Diesel migrations (embedded in the server binary)
├─ src/
│  ├─ main.rs          # Entry point: Dioxus UI + fullstack server `main`, routes
│  ├─ api.rs           # Typed REST client for the app pages
│  ├─ api_server.rs    # `/api/*` handlers (patients, templates, prescriptions, assets, clinic, settings, devices, audit)
│  ├─ assets.rs        # S3/MinIO client, image validation, signed URLs
│  ├─ auth.rs          # Browser client for the auth API
│  ├─ auth_server.rs   # Argon2 password hashing, opaque sessions, MFA, auth handlers
│  ├─ db.rs            # Diesel connection pool, models and queries
│  ├─ desktop_local.rs # Desktop local SQLite cache + outbox
│  ├─ dev_db.rs        # Debug-only `/dev/db` SQLite browser
│  ├─ device.rs        # Device registration and revocation
│  ├─ forms.rs         # Template form components (`doc_json`)
│  ├─ http.rs          # Base-URL split and shared transport errors
│  ├─ jobs.rs          # In-process scheduler: purge, cleanup, retention trim, daily backup, update manifest
│  ├─ pdf.rs           # A4 `printpdf` renderer (server + desktop)
│  ├─ pdf_server.rs    # `GET /api/prescriptions/:id/pdf`
│  ├─ schema.rs        # Diesel table definitions
│  ├─ server.rs        # Server-only: axum router = Dioxus app + API routes, CORS, security headers
│  ├─ service.rs       # Authorized service layer (roles, clinic scoping, audit)
│  ├─ sync_server.rs   # `/api/sync/*`: cursor and SSE change notifications
│  ├─ ui/              # Shared design-token UI primitives
│  ├─ update.rs        # Desktop update check, manifest verification, staged apply + rollback
│  └─ verify_server.rs # Public `/api/verify/:code`, per-IP limiter
├─ app.db           # The single SQLite database (created on first run)
├─ Cargo.toml       # Default features: web + server (fullstack)
└─ Dockerfile
```

Auth routes (`/api/auth/...`) and the app itself are served from one origin on `http://127.0.0.1:8080`. Sessions use an `HttpOnly`, `SameSite=Lax` cookie (`persona_session`); tokens are random, stored only as a SHA-256 hash, and expire after 30 days. Same-origin use needs no CORS setup; to serve another web origin, set `PERSONA_WEB_ORIGINS` to enable credentialed CORS for it.

Diesel applies the embedded migrations at startup. The first migration replaces the previous RustAuth schema: its `users`, `sessions`, `accounts`, and `verifications` tables are dropped and recreated, so accounts created before this change must sign up again.

## Run locally

For optional validation, run these commands from the **repository root** with Node 22 and npm. Install the pinned CLI on the host only. Use a clean shell without deployment secrets.

```sh
npm install -g varlock@1.26.0
varlock --version
(umask 077; cp -n .env.example .env.local)
varlock load -p .env.schema -p .env.local --agent >/dev/null
varlock run -p .env.schema -p .env.local --inject vars -- sh -c 'cd persona-sanus && exec dx serve --fullstack'
```

Create `.env.local` only if absent. Edit it privately. Exported variables override `.env.local`, which overrides the schema. Explicit paths skip automatic discovery, including `.env` and environment-specific files. Resolve configuration at the root before changing directories so relative SQLite paths stay under the crate. For desktop, replace `dx serve --fullstack` inside the quotes with `cargo run --no-default-features --features desktop`. Use a separate desktop environment without server credentials. Varlock does not isolate plaintext files or inherited variables from agents or processes with access.

Without the wrapper, run the following direct commands from `persona-sanus/`:

```bash
dx serve --fullstack
```

Open `http://127.0.0.1:8080` and choose patient, independent doctor, or clinic registration at `/login`. Patients land at `/portal`; independent doctors and clinic administrators land at `/dashboard`. MFA enrollment is optional. Existing accounts without a practice can sign in and complete onboarding without creating another account.

### Desktop

```bash
cargo run --no-default-features --features desktop
```

Desktop embeds `assets/main.css` at compile time, using the same styling and responsive breakpoints as web without a separately staged CSS file. Rebuild the desktop client after changing the stylesheet. Set `PERSONA_SERVER_ORIGIN` when the API is not at `http://127.0.0.1:8080`.

A doctor issues only while online. The server assigns the next clinic number and verification code without any setup. Desktop can edit eligible drafts offline and sync them without issuing. Offline draft preview and print show **BORRADOR — NO EMITIDO** and text-only QR, logo, and image placeholders. Synced issued records remain viewable offline within the cache window with frozen content and original verification data.

**Known desktop build warning:** Dioxus desktop's Cocoa dependency pulls in `block 0.1.6`, which Cargo flags as future-incompatible. When updating Dioxus desktop, its Cocoa dependencies, or the Rust toolchain, rerun `cargo check --no-default-features --features desktop --tests` from `persona-sanus/`. If Cargo still reports the warning, inspect it with `cargo report future-incompatibilities` and adopt a reviewed upstream fix when available. See [closed spec 63-BK](../specs/closed/63-BK-compiler-warnings.md).

### Serve over the network

Bind `dx serve` to a non-loopback address to reach it from another device (for example, a Tailscale interface):

```bash
dx serve --fullstack --addr 100.97.159.42 --port 8080
```

Then open `http://100.97.159.42:8080` from a browser on the same network. The dev SQLite browser at `/dev/db` is also reachable from that bound address when running under `dx serve`.

Debug builds also mount a read-only SQLite browser at `http://127.0.0.1:8080/dev/db` (`src/dev_db.rs`). It lists the live schema, paginates every table, shows the DDL, and runs read-only SQL against `DATABASE_URL`.

| Surface | Purpose |
|---|---|
| `/dev/db` | Browser UI |
| `/dev/db/api/tables` | Tables and views from `sqlite_master` |
| `/dev/db/api/table?name=…&limit=…&offset=…` | Paginated table rows and column metadata (max 500 rows) |
| `/dev/db/api/query?sql=…` | Read-only SQL console (max 500 rows, one statement) |

Guards:

- Only compiled with `debug_assertions`; `dx serve --release --fullstack` and release binaries return 404.
- Loopback peer addresses only, unless `dx serve` bound to a non-loopback address, in which case the bound address is also allowed; other non-loopback connections return 403.
- SQLite is opened with `SQLITE_OPEN_READONLY`.
- Writes are rejected via `sqlite3_stmt_readonly`; multiple statements are rejected.
- GET only; no write endpoint is mounted.

## Component library

Shared components live in `src/ui/` (design-token contract and reusable `.ui-*` primitives), and the styles live in `assets/main.css`. Debug builds expose the component gallery at `/dev/ui`; release builds do not expose the gallery — `/dev/ui` answers with the development-only notice.

## Operational surfaces

Product and operations documentation lives in the repository root: the runbook is [context/runbook.md](../context/runbook.md) and the full configuration reference is [context/architecture.md](../context/architecture.md) §14. Highlights:

- **MFA**: optional for every role. Enable TOTP from **Mi perfil** by re-entering your password and confirming a code. Activation rotates the current session and revokes all other sessions and login tickets. Every new login then requires a fresh challenge. Existing factors and recovery codes survive the upgrade.
+- **MFA recovery**: recovery codes are shown once, stored hashed, and usable once. A password and recovery code remove the factor and revoke all sessions and tickets. Sign in again with the password; re-enrollment is optional. The local operator command `persona-sanus --recover-mfa --user <id> --operator <id> --approval <ref>` requires exclusive database access, independent operator identification, and documented approval. It revokes sessions and tickets and records a secret-free audit event. It cannot remove an enabled factor or grant access without a challenge. If both the authenticator and all recovery codes are lost, the command cannot restore access.
+- **Desktop offline authentication**: only an unexpired cached session with server-confirmed assurance bound to its token can resume offline. Role and practice do not grant assurance. Older caches without this proof require online validation. A disconnected desktop cannot learn about remote factor changes or revocations. On reconnection it revalidates the session before syncing. Rejected sessions lose cached authentication, not drafts or queued work.
- **Devices**: registration and revocation via `/api/devices*`, enforced through `sessions.device_id`.
- **`/dev/db`**: debug-only SQLite browser (see above); never shipped in release.
- **Backups**: encrypted daily `VACUUM INTO` snapshot plus MinIO `mc mirror`, scheduled by `src/jobs.rs`; failures are recorded in `audit_log` (`backup_daily`). Restore, key custody, and known backup gaps: [context/runbook.md](../context/runbook.md) §2–§3.
- **Retention**: export-first trim after `data_grace_ends_at` (on in v1, `RETENTION_TRIM_ENABLED=true`), export at `/settings/clinic`; prerequisites in [context/runbook.md](../context/runbook.md) §5.
- **Sync**: `/api/sync/state` and `/api/sync/events` (SSE) notify desktop of changes. Desktop replays eligible draft writes through authorized REST calls and downloads authorized issued records for offline viewing. Draft sync is not issuance.
- **Public verification**: `/verify/:code` (UI) and `/api/verify/:code`, rate-limited per IP, no PHI.
- **Auto-update**: desktop installs check the ed25519-signed manifest from `GET /api/updates/manifest` (`UPDATE_MANIFEST_URL`); staging, rollout, and rollback semantics in [context/runbook.md](../context/runbook.md) §6.

Environment variables (all optional in development; the full table with scopes and notes is §14 of [context/architecture.md](../context/architecture.md)):

| Variable | Default | Purpose |
|---|---|---|
| `DATABASE_URL` | `sqlite://app.db` | SQLite database path |
| `PERSONA_ENV` | unset (Compose: `development`) | Exact `development` or `staging` enables the shared synthetic administrator; all other values deny that reserved account |
| `PERSONA_COOKIE_SECURE` | `false` | Set to `true` behind HTTPS so the session cookie gets `Secure` |
| `IP` / `PORT` | `127.0.0.1` / `8080` | Bind address (Compose and the image set `IP=0.0.0.0`) |
| `PUBLIC_BASE_URL` | `http://127.0.0.1:8080` fallback | Absolute base for QR/verification links; must be overridden in production |
| `PERSONA_WEB_ORIGINS` | `` (same-origin only) | Comma-separated web origins allowed by credentialed CORS |
| `PERSONA_SERVER_ORIGIN` | `http://127.0.0.1:8080` | Native (desktop) API origin; the wasm client uses relative paths |
| `ASSETS_BUCKET` / `ASSETS_ENDPOINT` / `ASSETS_REGION` | — / — / `us-east-1` | Object storage (MinIO) for clinic images |
| `ASSETS_ACCESS_KEY_ID` / `ASSETS_SECRET_ACCESS_KEY` | — | Object storage credentials; never shipped to clients |
| `ASSETS_SIGNED_URL_TTL_SECONDS` / `ASSETS_PUBLIC_ENDPOINT` | `900` / `ASSETS_ENDPOINT` | Signed GET URL lifetime; browser-reachable endpoint base |
| `BACKUP_DIR` / `BACKUP_AGE_RECIPIENT` / `BACKUP_INTERVAL_SECONDS` | `./backups` / — / `86400` | Backup target dir; `age1…` recipient required for backups |
| `JOBS_INTERVAL_SECONDS` / `RETENTION_TRIM_ENABLED` | `3600` / `true` | Scheduler cadence; retention trim switch |
| `AUTH_RATE_LIMIT_PER_MINUTE` / `VERIFY_RATE_LIMIT_PER_MINUTE` | `20` / `10` | Per-IP rate limits for auth and public verification |
| `UPDATE_MANIFEST_URL` / `UPDATE_PUBLIC_KEY` / `UPDATE_SIGNING_KEY` | — | Desktop auto-update client/server keys |
| `UPDATE_MANIFEST_VERSION` / `UPDATE_MANIFEST_DOWNLOAD_URL` / `UPDATE_MANIFEST_ROLLOUT` | — / — / `100` | Served update manifest fields; explicitly set rollout `0` to disable |
| `PERSONA_DEVICE_ID` / `PERSONA_LOCAL_DATA_DIR` | — / app-data dir | Desktop rollout-bucket identity; local cache location |

Object storage (`ASSETS_*`) is required for image features (clinic library, template images, logo). The backup recipient (`BACKUP_AGE_RECIPIENT`) is required for backups: without it the daily backup job skips with an `audit_log` row.

### Issued-document history and privacy

Issued snapshots contain private clinical data: resolved patient, prescriber and clinic values, ordered medications, issue time and number, and pinned document, theme and asset identities. Protect server backups, desktop databases and draft outboxes as clinical records. Keep TLS, encrypted server volumes and desktop FileVault/BitLocker enabled. Snapshots are not public verification payloads; QR codes remain opaque and contain no patient data. Image bytes remain in private object storage or the desktop asset cache.

Draft previews use current data. Issued reprints must use the frozen issuance inputs; voiding or superseding changes lifecycle status, not historical clinical content. Regeneration does not promise byte-identical PDFs or a digital signature. The doctor signs paper.

For the development-only 68-BP cutover, use an unused `DATABASE_URL` and a separate empty `PERSONA_LOCAL_DATA_DIR` with synthetic data. Pre-cutover prescriptions and pending issuance work are not inputs to the new model. Leave existing stores alone unless they have been explicitly identified as disposable; normal startup must not reset them. Never reconstruct an original issued document from current patient, doctor, clinic or template values.

## Run with Docker Compose

For isolated local development, use the root setup above, then run from the repository root:

```sh
varlock run -p .env.schema -p .env.local --inject vars -- docker compose --env-file /dev/null -f docker-compose.yml config --quiet
varlock run -p .env.schema -p .env.local --inject vars -- docker compose --env-file /dev/null -f docker-compose.yml up --build
```

`--env-file /dev/null` prevents Compose from filling gaps from `.env`. Keep explicit service `environment` mappings; never attach the whole file via `env_file`. Only the app and MinIO share asset credentials. Unset variables retain Compose defaults. Bare `docker compose up --build` bypasses validation and can read `.env`.

Starts the fullstack app on port 8080 with SQLite persisted in the `persona-data` volume (`/data/app.db`). MinIO ports bind to `127.0.0.1` only. The image also carries a standalone bind contract (`IP=0.0.0.0`, `EXPOSE 8080`), so `docker run -p 8080:8080 <image>` reaches `/health` without Compose env.

Production: follow [runbook §1](../context/runbook.md) with actual target values. Neither the local example nor `caveman-blocks run varlock-verify --dir .` validates a deployment.

Development and staging inspection: set `PERSONA_ENV=development` or `PERSONA_ENV=staging` in a separate, synthetic-data-only environment. Compose defaults to `development`. Startup provisions `admin@admin.com` / `admin` with full Administrator permissions in its own empty **Staging Demo Clinic**. This shared account alone uses password-only access; ordinary administrators and doctors still require MFA. Existing seed data and changed passwords survive restarts without resetting. An unrelated account using that email or a malformed reserved seed aborts startup with a conflict; resolve it operationally rather than overwriting the account. Unset, `production`, and unknown environment values deny the reserved account and its existing sessions. Never enable this account against production or patient data.

## Offline draft conflicts

Draft edits use server-issued revisions. Desktop keeps the acknowledged base, ordered pending operations and local content across reconnects and restarts. If the server and desktop draft diverge, review the differences instead of overwriting either version. Test 68-BP with matching server and desktop builds and fresh development stores.

If an older upload already created a different server identity before acknowledgment was lost, neither record is overwritten. Review both versions and use **Copiar cambios a un nuevo borrador** to recover intended changes under a fresh identity.

Open **Recetas** and choose **Revisar conflicto**. Compare the complete local and server versions, including medication order and removed medications. **Aplicar versión local** submits the complete local draft against the displayed server revision. **Usar versión del servidor** requires confirmation before retiring superseded pending edits. **Cancelar** preserves both versions. If the server changes again, review the new conflict and choose again. A network interruption preserves the pending choice for a safe retry.

An issued, voided or superseded server prescription remains authoritative. Unsent draft changes stay private and unissued. **Copiar cambios a un nuevo borrador** creates a fresh unsigned draft through the normal authorization rules. Sync it, review it, then issue it explicitly online; there is no queued issuance.

Conflict and recovery copies remain in private desktop storage and are not removed by normal cache retention. The existing FileVault/BitLocker and session requirements still apply. Do not delete the local database or outbox to resolve a conflict.
