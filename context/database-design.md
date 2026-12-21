# intermed.ec — Database Design

| Field | Value |
|---|---|
| Source | `context/PRD.md` §5.2/§5.5/§5.7/§5.8/§6 and D-22; `context/sitemap.md` |
| Engine | SQLite (single node), accessed via Diesel 2.3 (`sqlite`, `r2d2`) |
| Server DB | `app.db` (local) / `/data/app.db` under Docker (`persona-data` volume) |
| Desktop DB | separate local cache SQLite + outbox queue |
| Identity | App-owned auth module: `users` (Argon2 password hash) and `sessions` (SHA-256 hashed opaque tokens), created by the initial Diesel migration |

The prescription schema and outbox follow [68-BP](../specs/done/68-BP-online-first-prescriptions.md). Use fresh, disposable development stores for the cutover; see the runbook.

**Status boundary:** §2.1 records the implemented registration/access baseline established by 78-BZ. The DDL below is historical, not a complete dump of the migrated schema. §2.2 records approved D-24 invariants, not a new schema or shipped enforcement.

## 1. Design decisions

| Decision | Choice | Rationale |
|---|---|---|
| App profile table name | **`profiles`**, not `users` | `users` belongs to the auth module (credentials + session owner). The PRD §6 `users` table **collides**; renamed to `profiles` and linked via `auth_user_id` → `users.id`. This is the one forced deviation from §6. |
| Entity IDs | `TEXT` UUID v7 (time-ordered) | Desktop can mint IDs for supported local writes, including drafts. Entity IDs are independent of the server-assigned prescription number. |
| Timestamps | `TEXT`, UTC ISO-8601/RFC3339 (`2026-11-11T12:34:56Z`) | Shared with the auth tables; sorts lexicographically for range queries (30-day retention, audit). |
| Dates only | `TEXT` `YYYY-MM-DD` | `patients.birth_date`. |
| Enums | `TEXT` + `CHECK` | SQLite has no enum type. |
| Booleans | `INTEGER 0/1` (`plans.active`, `subscriptions.cancel_at_period_end`; v1.1 only) | SQLite has no boolean type. |
| Foreign keys | enabled via `PRAGMA foreign_keys = ON` | **Required per connection** — the r2d2 connection customizer in `src/db.rs` sets it on every acquire. |
| Immutability | authorized service layer; `audit_log` by DB trigger | Signed/published prescriptions immutable in the service layer (PRD §3); `audit_log_no_update`/`audit_log_no_delete` triggers make the audit table append-only in the DB. The `canceled` asset purge never updates prescription rows. |
| PHI | never in URLs, QR, or `code` | `code` is an opaque random value printed on the PDF; store it plus `code_hash` for lookup. Neither carries PHI. |
| Money (v1.1) | `INTEGER` cents, USD only | PayPhone expects integer cents (`$5 = 500`, `$50 = 5000`). No floats. Prices are tax-inclusive; the IVA rate lives in `tax_rates` (seeded 15%) and the net/tax split is computed at checkout, then snapshotted into `payment_transactions`. |
| Billing unit (v1.1) | one `subscriptions` row per `clinics` row | The clinic is the tenant; all members inherit sync entitlement. The Administrator pays. `clinic_id` is `UNIQUE`. |
| Billing provider (v1.1) | **PayPhone Tokenization** (`https://docs.payphone.app/tokenizacion`): first charge via the PayPhone payment button/box returns `ctoken`; renewals `POST /api/transaction/web` | PayPhone has no automatic recurring product; a scheduler charges the stored token each period. Requires PayPhone authorization and a 10%/6-month balance hold; Visa/Mastercard only. |
| Entitlement (v1.1) | derived, not a mutable flag | `can_sync(clinic_id)` = `trialing` OR `active` OR `past_due` within `grace_ends_at`; `locked`/`canceled` block server mutations. v1 has no gate. |
| Payment data (v1.1) | `ctoken` + cardholder data, ids/status/amounts | No PAN/CVV/full card data; explicit consent recorded; provider payload stored in `payment_events` for reconciliation. |
| Payment token (v1.1) | `payment_methods.card_token` (`ctoken`) + `card_holder_enc` | The token is a bearer secret; the name is AES-256-CBC encrypted without IV; one active token per clinic, revoked on cancellation. |
| Trial (v1.1) | one per clinic, not resettable | `trial_ends_at` is set at clinic creation (+3 calendar months). v1 has no subscription row; legacy trim dates on `clinics` are not custody dates (PRD D-24). |
| Image library | 1 in v1 (free beta); v1.1: 5 while `active` or `past_due`, 1 while `trialing` or `locked`, 0 while `canceled`; ≤10 MiB each | Billing is per clinic. The v1 free beta caps the library at one image; the state tiers arrive with v1.1 (PRD D-04/D-10). |
| Branding assets | `kind='logo'`, excluded from the image-library quota; `clinics.logo_asset_id` identifies the only current logo. Replacing it soft-deletes and removes unreferenced prior logos, but preserves the rows and private objects of logos pinned by published template versions or retained prescriptions. | Historical logos remain available for authorized previews, cache sync, and PDF regeneration. An administrator can delete a retired logo only after its last reference is gone; this does not change the current logo. No signature or stamp images are stored (PRD D-06). |
| Image rendering (v1.1) | from `past_due` only the logo and one library image render; the rest show a placeholder | A lapsed clinic keeps its single free image and logo but cannot present the full library. `canceled` soft-deletes assets and renders placeholders. Not applicable in v1 (no billing states). |
| Asset storage | MinIO (Compose stack), private bucket, 15-minute signed URLs | No public objects; object keys carry no PHI; tenant-scoped counting requires `assets.clinic_id`. |
| Tax (v1.1) | `tax_rates` table, basis points, effective-dated | IVA is 15% today and may change; the rate is data, never a constant, and each transaction snapshots the rate it used. |
| Audit retention | 5 years, append-only | Matches the PRD §8 assumption; audit rows are never rewritten and no purge job runs before the window. |
| Refunds (v1.1) | same-day automatic API Reverse; later refunds manual by the Administrator | Matches PayPhone's same-day Reverse limit (FR-066); every refund writes an audit row and `status='reversed'`. |
| Text entry (D-21) | forms and inputs only; plain-text values in `TEXT` columns and structured `doc_json` | No rich-text editor, no WYSIWYG, no HTML: single-line inputs, multi-line textareas, selects, and check controls hold plain text (no formatting) online and offline; the form emits `doc_json`, and raw HTML is never stored |

## 2. Table overview

Auth module owns: `users` (`id`, `email`, `password_hash`, `display_name`, `created_at`, `updated_at`), `sessions` (`id`, `token_hash`, `user_id`, `expires_at`, `created_at`, `device_id`, `mfa_pending`, `mfa_verified`), `user_mfa` (`user_id`, `secret`, `enabled`, `created_at`, `updated_at`, `last_step`), `mfa_tickets` (`id`, `token_hash`, `user_id`, `purpose`, `expires_at`, `created_at`), and `mfa_recovery_codes` (`id`, `user_id`, `code_hash`, `created_at`, `used_at`). The initial Diesel migration drops the previous RustAuth `users`, `sessions`, `accounts`, and `verifications` tables and creates the first two; `sessions.device_id` is nullable and added by `20261112000001_add_session_device` once `devices` exists; `20261113000000_hardening_mfa_audit` creates `user_mfa`, adds `sessions.mfa_pending`, and installs the `audit_log` append-only triggers; `20261130000001_mandatory_mfa` adds `sessions.mfa_verified`, `user_mfa.last_step`, and the ticket/recovery tables, and deletes legacy doctor/administrator sessions.

`mfa_tickets` stores only `SHA-256(token)` under a unique index, binds each row to one user and one purpose (`challenge` or `enroll`), and expires after five minutes. `mfa_recovery_codes` stores salted SHA-256 hashes and a nullable `used_at`; plaintext codes are returned once and never persisted. `user_mfa.last_step` is the last accepted TOTP step; verification updates it only when the candidate step is greater, which blocks replay across concurrent challenges and confirmation. `sessions.mfa_verified` records that the session was minted by a valid challenge or enrollment confirmation; privileged requests require it, so old-format or unassured sessions fail closed.

App-owned tables (this design):

| Table | Purpose | PRD ref |
|---|---|---|
| `profiles` | App profile (staff) extending the auth identity | §6 `users` (renamed) |
| `clinics` | Clinic settings, branding, retention | §6 `clinics` |
| `clinic_members` | Clinic ↔ staff membership + per-clinic role | §6 `clinic_members` |
| `devices` | Registered desktop/web installs + revocation | §9, PRD §9 |
| `doctors` | Doctor medical details (license, specialty) | §6 `doctors` |
| `patients` | Patient demographics | §6 `patients` |
| `templates` | Template head record (per-doctor or clinic master) | §6 `templates` |
| `template_versions` | Immutable template versions + form-built `doc_json` | §6 `template_versions` |
| `template_version_assets` | Pins referenced assets to immutable template versions | FR-024, §5.8 FR-080–085 |
| `prescriptions` | Prescription head + state machine | §6 `prescriptions` |
| `prescription_items` | Ordered medication lines | §6 `prescription_items` |
| `verification_codes` | Hashed verification code per signed prescription | §6 `verification_codes` |
| `audit_log` | Actor/action/entity trail + sensitive reads | §6 `audit_log` |
| `assets` | Clinic/doctor logos plus the image library, in private object storage | §7, FR-020/030, §5.8 FR-080–085 |
| `rx_counters` | Highest prescription number committed at issuance per clinic; server only | FR-014, D-22 |
| `tax_rates` | Effective-dated IVA rate; 15% seeded | §5.7, §9 |
| `plans` | Seeded plan catalog ($5 monthly, $50 yearly) | §5.7 FR-060 |
| `billing_accounts` | Billing identity (legal name/tax id) + contact per clinic | §5.7 FR-063 |
| `payment_methods` | Stored card token (`ctoken`) + cardholder data + consent | §5.7 FR-071 |
| `subscriptions` | Trial/paid state, periods, grace | §5.7 FR-061 |
| `payment_transactions` | One row per collection attempt; `id` = PayPhone `clientTransactionId` | §5.7 FR-063–065 |
| `payment_events` | Idempotent confirmation payloads (first charge + renewals) | §5.7 FR-064/068 |

The seven billing tables (`tax_rates`, `plans`, `billing_accounts`, `payment_methods`, `payment_transactions`, `payment_events`) are v1.1-only. Desktop-local (not in server DB): `outbox`, `sync_meta`, `asset_cache`, `template_drafts`, `template_server_links`, plus cache mirrors of the clinical tables above. Billing/payment tables are server-only; the desktop caches only entitlement fields in `sync_meta` (v1.1).

### Platform administrator tables

| Table | Invariant |
|---|---|
| `platform_admins` | At most one identity via fixed unique slot. UUID v7 identity, email, Argon2 password hash, TOTP secret, last accepted time step and lock flag; no clinic or patient foreign key. |
| `platform_codes` | One outstanding setup or recovery code; only the SHA-256 digest, purpose and 15-minute expiry are stored. Deletion cascades to pending enrollments. |
| `platform_enrollments` | Hashed browser binding, referenced code digest, pending TOTP secret and expiry. Expires after five minutes or when the host code expires, whichever comes first. |
| `platform_challenges` | Hashed browser binding to the platform administrator after a valid password; expires after five minutes and is consumed on successful TOTP verification. |
| `platform_sessions` | Hashed session token and platform identity. Creation and last activity enforce absolute and idle expiry independently. |
| `platform_audit` | UUID v7 event ID, action, timestamp and platform actor when available. Triggers prohibit update, deletion and replacement. No clinical references or secret payloads. |

Platform expiry and activity instants use integer Unix seconds; audit timestamps use UTC RFC3339. The platform migration does not modify existing auth or clinic tables. Bootstrap and recovery completion both update credential state, consume the host code and append the audit event in one write transaction.

### 2.1 Implemented registration and access baseline

- [78-BZ](../specs/done/78-BZ-registration-end-to-end.md) records a populated migration and active-practice authorization. The historical single-profile uniqueness constraint no longer represents the target schema. Preserve IDs, memberships, role boundaries, enrolled factors and historical data in future migrations.
- Patient, solo-doctor and clinic registration no longer require first-account bootstrap. A solo practice owner holds doctor and administrative capabilities in that practice; represent those capabilities without treating all administrators as doctors. A session selects an active practice from the account's authorized memberships. All staff reads and mutations check the current membership and selected practice on the server, not a global role.
- Doctor invitations are account-bound and require acceptance. Self-declared identifiers are not evidence of authority; the baseline does not implement the separate D-24 professional verification gate.
- Model clinician-initiated patient-record links separately from clinic-owned patient records, with an explicit patient-account acceptance state and history. Only an accepted link authorizes that account to access eligible issued prescriptions for the linked record; matching demographics, an invitation or a public verification code never creates access. Patient access excludes drafts, staff APIs, sync and desktop caches.
- Preserve existing TOTP factors and recovery state. The target permits password-only sessions when no factor is enabled, optional enrollment after login, and a fresh challenge for each new session when a factor is enabled, irrespective of role. A cached offline session cannot detect remote factor changes; reconnect must enforce current server state.
- Model clinic review and approval against a specific immutable template version. Only the approved version is usable in that clinic; approval, subsequent edits and membership changes must not mutate existing version pins or issued prescription snapshots. Solo owners manage their own practice templates.
- Practice switching is online-only. Persist the originating practice with each offline cache entry, draft and pending operation; switching must neither expose nor relabel another practice's work. Reconnect reauthorizes each operation against its original practice and preserves pending work on denial or conflict.

### 2.2 D-24 issuance and archive invariants (not implemented)

- Record the authorized prescriber/practice decision and immutable issuance facts required by PRD FR-010–014/034. Keep `signed` a lifecycle state; it cannot represent observation of a physical signature. Bind the archive evidence and custody events to the original practice, issue date, number and version. Reprints must not replace signed evidence; corrections keep a linked original.
- The clinic custodian indexes and verifies the signed copy and keeps it retrievable for five years from the local prescription date. Preserve the evidence and required dependencies through trial expiry, lapse, backup restoration and verified exit handoff. Track holds and authorized, recorded disposition. Pharmacy retention, drafts, cache eviction, backups and audit retention have separate policies. Existing `server_retention_until` and `data_grace_ends_at` cannot implement this rule.
- A later approved spec must choose the archive of record and define schema, access, migrations, signed-evidence integrity, backup/restore and verified handoff. No schema change or migration is authorized here. Do not expose archive artifacts via QR, ordinary portal links or cached unsigned renders.

## 3. Entity-relationship diagram

```mermaid
erDiagram
    profiles ||--o{ clinic_members : "member of"
    profiles ||--o{ devices : "registers"
    profiles ||--o| doctors : "is a"
    clinics ||--o{ clinic_members : "has staff"
    clinics ||--o{ patients : "owns"
    clinics ||--o{ templates : "master owner"
    clinics ||--o{ prescriptions : "issues in"
    clinics ||--o| rx_counters : "numbers"
    doctors ||--o{ templates : "owns"
    doctors ||--o{ prescriptions : "authors"
    patients ||--o{ prescriptions : "has"
    templates ||--o{ template_versions : "versions"
    template_versions ||--o{ prescriptions : "used by"
    template_versions ||--o{ template_version_assets : "pins"
    assets ||--o{ template_version_assets : "referenced by"
    prescriptions ||--o{ prescription_items : "contains"
    prescriptions ||--o{ verification_codes : "verifies"
    prescriptions ||--o| prescriptions : "supersedes"
    profiles ||--o{ audit_log : "acts"
    clinics ||--o| assets : "logo"
    clinics ||--o{ assets : "image library"
    clinics ||--o{ payment_methods : "stores card token"
    payment_methods ||--o{ payment_transactions : "charges"
    clinics ||--o| billing_accounts : "pays via"
    clinics ||--o| subscriptions : "subscribes"
    plans ||--o{ subscriptions : "prices"
    plans ||--o{ payment_transactions : "bills"
    subscriptions ||--o{ payment_transactions : "attempts"
    payment_transactions ||--o{ payment_events : "receives"
```

Auth relationship: `profiles.auth_user_id` → `users.id` (1:1). `sessions.device_id` → `devices.id` is intentionally not an FK in the auth migration; the app validates the device on session load.

## 4. Enumerated values

| Field | Values |
|---|---|
| `clinic_members.role` | `administrator`, `doctor`, `nursing`, `secretary` |
| `profiles.status` | `active`, `disabled` |
| `patients.sex` | `male`, `female`, `other`, `unspecified` |
| `templates.owner_type` | `doctor`, `clinic` |
| `templates.status`, `template_versions.status` | `draft`, `published`, `archived` |
| `prescriptions.status` | `draft`, `signed`, `superseded`, `voided` |
| `verification_codes.status` | `valid`, `voided`, `superseded` |
| `assets.kind` | `logo`, `image` (no signature/stamp — D-06) |
| `assets.status` | `pending`, `ready` |
| `assets.content_type` | `image/jpeg`, `image/png` |
| `devices.platform` | `macos`, `windows`, `web` |
| `outbox.operation` | `create_patient`, `update_patient`, `create_template`, `publish_template_version`, `create_prescription`, `update_prescription`, `upsert_prescription_item`, `delete_prescription_item`, `reorder_prescription_items`; prescription writes are draft-only |
| `outbox.status` | `pending`, `failed`, `synced` (`synced` set client-side on server ack; kept as history) |
| `tax_rates.name` | `IVA` |
| `plans.code` | `monthly`, `yearly` |
| `subscriptions.status` | `trialing`, `active`, `past_due`, `locked`, `canceled` |
| `payment_transactions.status` | `pending`, `approved`, `canceled`, `failed`, `reversed` |
| `payment_transactions.status_code` | `1` pending, `2` canceled/rejected, `3` approved (PayPhone); `NULL` before response |
| `payment_methods.status` | `active`, `revoked` |
| `payment_methods.provider`, `payment_events.provider` | `payphone` |

The `tax_rates`, `plans`, `subscriptions`, `payment_methods`, `payment_transactions`, and `payment_events` enumerations are v1.1-only. Tax rates are stored as basis points: `1500` = 15.00%. The applicable rate is the latest `tax_rates` row whose `effective_from <= now`.

State machine (FR-013): `draft → signed → superseded/voided`; every transition out of `draft` and every issued lifecycle change is performed online by the server. A correction atomically issues the new record and sets the old record to `superseded`. Voiding requires `void_reason` and does not reuse the number.

## 5. Schema (existing SQLite DDL)

```sql
PRAGMA foreign_keys = ON;

CREATE TABLE profiles (
  id           TEXT PRIMARY KEY,                                      -- UUID v7
  auth_user_id TEXT NOT NULL UNIQUE,                                  -- -> users.id (auth module; no cross-module FK)
  display_name TEXT NOT NULL,
  status       TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','disabled')),
  created_at   TEXT NOT NULL,
  updated_at   TEXT NOT NULL,
  created_by   TEXT REFERENCES profiles(id)                           -- NULL for bootstrap admin
);

CREATE TABLE assets (
  id            TEXT PRIMARY KEY,
  clinic_id     TEXT NOT NULL REFERENCES clinics(id) ON DELETE CASCADE,
  object_key    TEXT NOT NULL UNIQUE,
  owner_type    TEXT NOT NULL CHECK (owner_type IN ('doctor','clinic')),
  owner_id      TEXT NOT NULL,
  kind          TEXT NOT NULL DEFAULT 'image' CHECK (kind IN ('logo','image')),
  original_name TEXT,
  content_type  TEXT NOT NULL CHECK (content_type IN ('image/jpeg','image/png')),
  size_bytes    INTEGER NOT NULL CHECK (size_bytes > 0 AND size_bytes <= 10485760),
  sha256        TEXT NOT NULL,
  width         INTEGER CHECK (width IS NULL OR width > 0),
  height        INTEGER CHECK (height IS NULL OR height > 0),
  status        TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','ready')),
  deleted_at    TEXT,
  created_at    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  created_by    TEXT REFERENCES profiles(id)
);
CREATE INDEX idx_assets_clinic_kind ON assets (clinic_id, kind, deleted_at);
CREATE INDEX idx_assets_owner ON assets (owner_type, owner_id);

CREATE TABLE clinics (
  id               TEXT PRIMARY KEY,
  name             TEXT NOT NULL,
  address          TEXT,
  phone            TEXT,
  logo_asset_id    TEXT REFERENCES assets(id),
  timezone         TEXT NOT NULL DEFAULT 'America/Guayaquil',
  llm_url_template TEXT,                                              -- e.g. https://chat.openai.com/?q={med}
  retention_days   INTEGER NOT NULL DEFAULT 30,
  server_retention_until TEXT NOT NULL,                               -- creation + 3 calendar months (D-09)
  data_grace_ends_at     TEXT,                                        -- v1: server_retention_until + 30 days; v1.1: set at lock
  created_at       TEXT NOT NULL,
  updated_at       TEXT NOT NULL,
  created_by       TEXT REFERENCES profiles(id)
);

CREATE TABLE clinic_members (
  clinic_id  TEXT NOT NULL REFERENCES clinics(id) ON DELETE CASCADE,
  profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  role       TEXT NOT NULL CHECK (role IN ('administrator','doctor','nursing','secretary')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  created_by TEXT REFERENCES profiles(id),
  PRIMARY KEY (clinic_id, profile_id)
);
CREATE UNIQUE INDEX uq_clinic_members_profile ON clinic_members (profile_id);   -- D-03: one clinic per user in v1

CREATE TABLE devices (
  id           TEXT PRIMARY KEY,
  profile_id   TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  name         TEXT,
  platform     TEXT NOT NULL CHECK (platform IN ('macos','windows','web')),
  app_version  TEXT,
  last_seen_at TEXT,
  revoked_at   TEXT,                                                  -- set on revoke; sessions stop
  created_at   TEXT NOT NULL,
  updated_at   TEXT NOT NULL,
  created_by   TEXT REFERENCES profiles(id)
);
CREATE INDEX idx_devices_profile ON devices (profile_id, revoked_at);

CREATE TABLE doctors (
  id                 TEXT PRIMARY KEY,
  profile_id         TEXT NOT NULL UNIQUE REFERENCES profiles(id) ON DELETE CASCADE,
  specialty          TEXT,
  license_no         TEXT,
  national_id        TEXT,                                           -- cédula; backs doctor.national_id (FR-023)
  phone              TEXT,
  email              TEXT,
  created_at         TEXT NOT NULL,
  updated_at         TEXT NOT NULL,
  created_by         TEXT REFERENCES profiles(id)
);

CREATE TABLE patients (
  id          TEXT PRIMARY KEY,
  clinic_id   TEXT NOT NULL REFERENCES clinics(id),
  full_name   TEXT NOT NULL,
  national_id TEXT,                                                   -- 10-digit cédula
  birth_date  TEXT,                                                   -- YYYY-MM-DD
  sex         TEXT CHECK (sex IN ('male','female','other','unspecified')),
  phone       TEXT,
  notes       TEXT,
  client_id   TEXT UNIQUE,                                            -- outbox replay idempotency (spec 11-K)
  deleted_at  TEXT,                                                   -- logical delete (ARCO)
  created_at  TEXT NOT NULL,
  updated_at  TEXT NOT NULL,
  created_by  TEXT REFERENCES profiles(id)
);
CREATE UNIQUE INDEX uq_patients_national_id
  ON patients (clinic_id, national_id)
  WHERE national_id IS NOT NULL AND deleted_at IS NULL;               -- FR-002 dedup
CREATE INDEX idx_patients_clinic_name ON patients (clinic_id, full_name);

CREATE TABLE templates (
  id                TEXT PRIMARY KEY,
  owner_type        TEXT NOT NULL CHECK (owner_type IN ('doctor','clinic')),
  owner_id          TEXT NOT NULL,                                    -- doctors.id or clinics.id
  name              TEXT NOT NULL,
  current_version_id TEXT REFERENCES template_versions(id),           -- set on publish
  status            TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','published','archived')),
  client_id         TEXT UNIQUE,                                      -- outbox replay idempotency (spec 11-K)
  created_at        TEXT NOT NULL,
  updated_at        TEXT NOT NULL,
  created_by        TEXT REFERENCES profiles(id)
);
CREATE INDEX idx_templates_owner ON templates (owner_type, owner_id);

CREATE TABLE template_versions (
  id             TEXT PRIMARY KEY,
  template_id    TEXT NOT NULL REFERENCES templates(id) ON DELETE CASCADE,
  version_no     INTEGER NOT NULL,
  doc_json       TEXT NOT NULL,                                       -- structured JSON built from form fields, plain text only (never raw HTML)
  variables_spec TEXT NOT NULL,                                       -- JSON: known variables
  theme          TEXT,                                                -- JSON: colors/fonts/margins
  status         TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','published','archived')),
  created_at     TEXT NOT NULL,
  updated_at     TEXT NOT NULL,
  created_by     TEXT REFERENCES profiles(id),
  UNIQUE (template_id, version_no)
);

CREATE TABLE template_version_assets (
  template_version_id TEXT NOT NULL REFERENCES template_versions(id) ON DELETE CASCADE,
  asset_id            TEXT NOT NULL REFERENCES assets(id),
  PRIMARY KEY (template_version_id, asset_id)
);
CREATE INDEX idx_template_version_assets_asset ON template_version_assets (asset_id);

CREATE TABLE prescriptions (
  id                  TEXT PRIMARY KEY,
  patient_id          TEXT NOT NULL REFERENCES patients(id),
  doctor_id           TEXT REFERENCES doctors(id),                    -- NULL on a nursing draft; created_by is the author
  clinic_id           TEXT NOT NULL REFERENCES clinics(id),
  template_version_id TEXT REFERENCES template_versions(id),
  status              TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','signed','superseded','voided')),
  rx_number           INTEGER,                                        -- assigned by the server at issuance; NULL on drafts
  diagnosis           TEXT,
  validity            TEXT,                                           -- validity/recommendations (FR-010)
  instructions        TEXT,                                           -- general instructions (plain text from a form textarea, D-21)
  signed_at           TEXT,                                           -- server issue timestamp; NULL on drafts
  synced_at           TEXT,                                           -- cache server acknowledgment, not issuance state
  voided_at           TEXT,
  void_reason         TEXT,
  client_id           TEXT NOT NULL UNIQUE,                           -- idempotency (FR-041)
  supersedes_id       TEXT REFERENCES prescriptions(id),              -- points at the version this replaces
  created_at          TEXT NOT NULL,
  updated_at          TEXT NOT NULL,
  created_by          TEXT REFERENCES profiles(id),
  CHECK (status = 'draft' OR doctor_id IS NOT NULL)
);
CREATE UNIQUE INDEX uq_prescriptions_rx
  ON prescriptions (clinic_id, rx_number)
  WHERE rx_number IS NOT NULL;
CREATE INDEX idx_prescriptions_patient ON prescriptions (patient_id, created_at);
CREATE INDEX idx_prescriptions_doctor  ON prescriptions (doctor_id, created_at);
CREATE INDEX idx_prescriptions_status  ON prescriptions (clinic_id, status, created_at);

CREATE TABLE prescription_items (
  id              TEXT PRIMARY KEY,
  prescription_id TEXT NOT NULL REFERENCES prescriptions(id) ON DELETE CASCADE,
  position        INTEGER NOT NULL,                                   -- draggable order
  med_name        TEXT NOT NULL,                                      -- free text, no drug DB
  dose            TEXT,
  route           TEXT,
  frequency       TEXT,
  duration        TEXT,
  quantity        TEXT,
  notes           TEXT,
  created_at      TEXT NOT NULL,
  updated_at      TEXT NOT NULL,
  created_by      TEXT REFERENCES profiles(id),
  UNIQUE (prescription_id, position)
);

CREATE TABLE verification_codes (
  id              TEXT PRIMARY KEY,
  prescription_id TEXT NOT NULL UNIQUE REFERENCES prescriptions(id) ON DELETE CASCADE,
  code            TEXT NOT NULL,                                      -- opaque value printed on the PDF; required for reprints
  code_hash       TEXT NOT NULL UNIQUE,                               -- lookup key (SHA-256 of code)
  status          TEXT NOT NULL DEFAULT 'valid' CHECK (status IN ('valid','voided','superseded')),
  created_at      TEXT NOT NULL,
  updated_at      TEXT NOT NULL,
  created_by      TEXT REFERENCES profiles(id)
);

CREATE TABLE audit_log (
  id            TEXT PRIMARY KEY,                                     -- append-only; no updated_at
  actor_id      TEXT REFERENCES profiles(id),
  action        TEXT NOT NULL,                                        -- e.g. sign_prescription, sensitive_read
  entity        TEXT NOT NULL,                                        -- e.g. patient, prescription
  entity_id     TEXT NOT NULL,
  metadata_json TEXT,
  at            TEXT NOT NULL
);
CREATE INDEX idx_audit_entity ON audit_log (entity, entity_id);
CREATE INDEX idx_audit_actor  ON audit_log (actor_id, at);
CREATE INDEX idx_audit_at     ON audit_log (at);

CREATE TABLE rx_counters (
  clinic_id       TEXT PRIMARY KEY REFERENCES clinics(id) ON DELETE CASCADE,
  last_rx_number  INTEGER NOT NULL DEFAULT 0                          -- highest number committed at issuance
);

-- v1.1 billing schema: these tables are not created in v1 (PRD D-04)
CREATE TABLE tax_rates (
  id             TEXT PRIMARY KEY,
  name           TEXT NOT NULL CHECK (name = 'IVA'),
  rate_bps       INTEGER NOT NULL CHECK (rate_bps >= 0 AND rate_bps <= 10000),
  effective_from TEXT NOT NULL,
  created_at     TEXT NOT NULL,
  UNIQUE (name, effective_from)
);
CREATE INDEX idx_tax_rates_lookup ON tax_rates (name, effective_from);

INSERT INTO tax_rates (id, name, rate_bps, effective_from, created_at)
VALUES ('0192f0c0-0000-7000-8000-000000000001', 'IVA', 1500, '2026-11-11T00:00:00Z',
        strftime('%Y-%m-%dT%H:%M:%SZ','now'));

CREATE TABLE plans (
  code            TEXT PRIMARY KEY CHECK (code IN ('monthly','yearly')),
  name            TEXT NOT NULL,
  amount_cents    INTEGER NOT NULL CHECK (amount_cents > 0),          -- tax-inclusive
  currency        TEXT NOT NULL DEFAULT 'USD' CHECK (currency = 'USD'),
  interval_months INTEGER NOT NULL CHECK (interval_months IN (1,12)),
  active          INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1)),
  created_at      TEXT NOT NULL,
  updated_at      TEXT NOT NULL
);

INSERT INTO plans (code, name, amount_cents, currency, interval_months, active, created_at, updated_at)
VALUES
  ('monthly','Mensual', 500,  'USD', 1,  1,
   strftime('%Y-%m-%dT%H:%M:%SZ','now'), strftime('%Y-%m-%dT%H:%M:%SZ','now')),
  ('yearly', 'Anual',   5000, 'USD', 12, 1,
   strftime('%Y-%m-%dT%H:%M:%SZ','now'), strftime('%Y-%m-%dT%H:%M:%SZ','now'));

CREATE TABLE billing_accounts (
  id           TEXT PRIMARY KEY,
  clinic_id    TEXT NOT NULL UNIQUE REFERENCES clinics(id) ON DELETE CASCADE,
  legal_name   TEXT,
  tax_id       TEXT,                                                  -- RUC/cédula for receipts
  email        TEXT NOT NULL,
  phone_number TEXT NOT NULL,                                         -- PayPhone Personal, e.g. 0984111222
  country_code TEXT NOT NULL DEFAULT '593' CHECK (country_code = '593'),
  address      TEXT,
  created_at   TEXT NOT NULL,
  updated_at   TEXT NOT NULL,
  created_by   TEXT REFERENCES profiles(id)
);

CREATE TABLE payment_methods (
  id              TEXT PRIMARY KEY,
  clinic_id       TEXT NOT NULL REFERENCES clinics(id) ON DELETE CASCADE,
  provider        TEXT NOT NULL DEFAULT 'payphone' CHECK (provider = 'payphone'),
  card_token      TEXT NOT NULL,                                      -- ctoken from the first approved charge
  card_holder_enc TEXT NOT NULL,                                      -- AES-256-CBC name, no IV
  holder_email    TEXT NOT NULL,
  holder_phone    TEXT NOT NULL,
  holder_document TEXT NOT NULL,
  status          TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','revoked')),
  consented_at    TEXT NOT NULL,                                      -- explicit token-storage consent
  created_at      TEXT NOT NULL,
  updated_at      TEXT NOT NULL,
  created_by      TEXT REFERENCES profiles(id)
);
CREATE UNIQUE INDEX uq_payment_methods_active ON payment_methods (clinic_id) WHERE status = 'active';

CREATE TABLE subscriptions (
  id                   TEXT PRIMARY KEY,
  clinic_id            TEXT NOT NULL UNIQUE REFERENCES clinics(id) ON DELETE CASCADE,
  plan_code            TEXT REFERENCES plans(code),
  status               TEXT NOT NULL DEFAULT 'trialing'
                         CHECK (status IN ('trialing','active','past_due','locked','canceled')),
  trial_ends_at        TEXT NOT NULL,                                 -- clinic creation + 3 calendar months
  current_period_start TEXT,
  current_period_end   TEXT,
  next_charge_at       TEXT,
  grace_ends_at        TEXT,                                          -- past_due deadline (7 days)
  cancel_at_period_end INTEGER NOT NULL DEFAULT 0 CHECK (cancel_at_period_end IN (0,1)),
  started_at           TEXT,                                          -- first approved payment
  ended_at             TEXT,
  created_at           TEXT NOT NULL,
  updated_at           TEXT NOT NULL,
  created_by           TEXT REFERENCES profiles(id),
  CHECK (status <> 'active' OR plan_code IS NOT NULL),
  CHECK (status <> 'active' OR current_period_end IS NOT NULL)
);
CREATE INDEX idx_subscriptions_due   ON subscriptions (status, next_charge_at);
CREATE INDEX idx_subscriptions_trial ON subscriptions (status, trial_ends_at);

CREATE TABLE payment_transactions (
  id                      TEXT PRIMARY KEY,                           -- UUID v7 = PayPhone clientTransactionId
  clinic_id               TEXT NOT NULL REFERENCES clinics(id),
  subscription_id         TEXT NOT NULL REFERENCES subscriptions(id),
  payment_method_id       TEXT REFERENCES payment_methods(id),        -- null on the first charge
  plan_code               TEXT NOT NULL REFERENCES plans(code),
  provider                TEXT NOT NULL DEFAULT 'payphone' CHECK (provider = 'payphone'),
  provider_transaction_id INTEGER UNIQUE,                             -- PayPhone transactionId
  authorization_code      TEXT,                                       -- PayPhone authorizationCode
  amount_cents            INTEGER NOT NULL CHECK (amount_cents > 0),
  net_cents               INTEGER NOT NULL CHECK (net_cents >= 0),
  tax_cents               INTEGER NOT NULL CHECK (tax_cents >= 0),
  tax_rate_bps            INTEGER NOT NULL CHECK (tax_rate_bps >= 0 AND tax_rate_bps <= 10000), -- IVA at request time
  currency                TEXT NOT NULL DEFAULT 'USD' CHECK (currency = 'USD'),
  status                  TEXT NOT NULL DEFAULT 'pending'
                            CHECK (status IN ('pending','approved','canceled','failed','reversed')),
  status_code             INTEGER CHECK (status_code IN (1,2,3)),     -- 1 pending, 2 canceled, 3 approved
  phone_number            TEXT NOT NULL,
  reference               TEXT,
  period_start            TEXT,
  period_end              TEXT,
  requested_at            TEXT NOT NULL,
  resolved_at             TEXT,
  created_at              TEXT NOT NULL,
  updated_at              TEXT NOT NULL,
  created_by              TEXT REFERENCES profiles(id),
  CHECK (net_cents + tax_cents = amount_cents)
);
CREATE INDEX idx_payment_tx_clinic  ON payment_transactions (clinic_id, requested_at);
CREATE INDEX idx_payment_tx_pending ON payment_transactions (status, requested_at);
CREATE UNIQUE INDEX uq_payment_tx_pending
  ON payment_transactions (subscription_id)
  WHERE status = 'pending';                                           -- at most one in-flight request

CREATE TABLE payment_events (
  id             TEXT PRIMARY KEY,
  provider       TEXT NOT NULL DEFAULT 'payphone' CHECK (provider = 'payphone'),
  event_hash     TEXT NOT NULL UNIQUE,                                -- sha256("payphone:{transaction_id}:{status_code}")
  transaction_id TEXT REFERENCES payment_transactions(id),
  payload_json   TEXT NOT NULL,                                      -- verified GET response, never PHI
  processed_at   TEXT,
  created_at     TEXT NOT NULL
);
CREATE INDEX idx_payment_events_tx ON payment_events (transaction_id, created_at);
```

## 6. Constraints & invariants

Historical constraints below are superseded where §2.1 records migrated registration/access behavior; §2.2 remains an unimplemented release requirement.

- **Server-assigned `rx_number` (FR-014, D-22):** within `BEGIN IMMEDIATE`, initialize the clinic counter if absent, increase it by one, and persist the issued prescription, immutable document snapshot, verification code and audit. `uq_prescriptions_rx` enforces uniqueness within the clinic. Drafts have no number, issue time, or code. Failures roll back the increment; replay returns the committed result without allocating a new number. Only the server holds the counter. Retention and lifecycle changes never make a number reusable.
- **Corrections (FR-013, FR-024):** a supersede uses the same server issuance transaction, assigns the new row its own number and code, and records `supersedes_id`. The replaced row keeps its number, snapshot, and code; verification reports `superseded`.
- **Draft attribution (FR-010):** `prescriptions.doctor_id` is NULL on a nursing draft and `created_by` records the author; the table CHECK blocks any non-draft row without a doctor. Signing sets `doctor_id` and `signed_at`.
- **Idempotency (FR-041):** `prescriptions.client_id` is client-generated and `UNIQUE`; `patients.client_id` and `templates.client_id` follow the same rule (nullable UNIQUE columns shipped directly in `create_app_schema`; spec 11-K needed no separate migration). A replayed upload matches on `client_id` and is a no-op/return of the existing row — never a duplicate. `template_versions.id` is client-minted, so a publish replay conflicts on the primary key and returns the existing version; updates carry full state and are naturally idempotent.
- **Image quota (FR-080–082):** v1 allows 1 non-deleted `assets` row with `kind='image'` per clinic; the v1.1 tiers are `active`/`past_due` = 5, `trialing`/`locked` = 1, `canceled` = 0. Each `size_bytes <= 10485760`. The service counts and inserts in one `BEGIN IMMEDIATE` transaction; a `pending` row reserves the slot, and a failed upload deletes it. Exceeding the quota returns `409 image_quota_exceeded`.
- **Image upload entitlement (v1.1, FR-080):** uploads require `trialing`, `active`, or `past_due` before `grace_ends_at`; `locked` and `canceled` return `402 image_upload_requires_plan`. Reads of retained images stay allowed. v1 has no gate: uploads are limited only by the 1-image quota and the Administrator/Doctor role. The logo never counts against the library quota.
- **Image rendering on lapse (v1.1):** from `past_due`, only the logo and the single free `kind='image'` asset render; additional library images render a built-in placeholder. `locked` behaves the same. On `canceled`, every asset is soft-deleted (`deleted_at`), objects are removed, and all references render placeholders — including the logo (D-05); `template_version_assets` rows are kept so published versions stay structurally intact.
- **Image validation and lifecycle (FR-081/083):** magic-byte JPEG/PNG only (WebP and SVG rejected); decode dimensions; strip EXIF/GPS; cap the stream at 10 MiB; store `content_type`, `size_bytes`, `sha256`, `width`, `height`. Insert `pending` → PUT to the private bucket → mark `ready`; a cleanup job removes stale `pending` rows and objects. Signed GET URLs live 15 minutes; object keys carry no PHI.
- **Image deletion (FR-082/085):** block deletion while any `template_version_assets` row points at the asset for a published version, or while a retained prescription references that version. Otherwise set `deleted_at`, then delete the object. The v1.1 `canceled` transition bypasses the reference block, soft-deletes metadata, and removes the object (D-05).
- **Asset/clinic insertion order:** because `assets.clinic_id` references `clinics` while `clinics.logo_asset_id` references `assets`, create the clinic with `logo_asset_id = NULL`, insert the asset, then update the clinic. Foreign keys are immediate, so the order matters. Likewise, insert a template with `current_version_id = NULL`, insert its first `template_versions` row, then set `current_version_id` on publish.
- **Immutable signed data (FR-013):** no UPDATE path for a `signed` prescription except the `void`/`supersede` transitions. Enforced in the service layer; the audit row and new version carry the history. Asset purges never touch prescription rows.
- **Verification code (FR-033/034):** `verification_codes.code` stores the opaque value that is printed and QR-encoded; `code_hash` is the unique lookup key. Reprints read the stored `code`, so the issued QR stays valid. The code carries no PHI and is public by design once printed.
- **Verification status:** `verification_codes.status` mirrors the prescription: `signed → valid`, `voided → voided`, `superseded → superseded` (updated in the same transaction as the prescription transition). Public result `not found` = no matching `code_hash` row (FR-050).
- **Soft delete (ARCO):** `patients.deleted_at` for logical deletion; hard delete only when no retention obligation applies (§9).
- **One subscription per clinic (v1.1):** `subscriptions.clinic_id` is `UNIQUE`; the row is created in the same transaction as the clinic with `status='trialing'` and `trial_ends_at = created_at + 3 calendar months`. v1 creates no subscription row; retention dates stay on `clinics` (`server_retention_until`, `data_grace_ends_at`).
- **Entitlement is derived from time, not only status (v1.1, `can_sync`):** allow when `status='trialing' AND now < trial_ends_at`, or `status IN ('active','past_due') AND now < COALESCE(grace_ends_at, current_period_end + 7 days)`. `locked`/`canceled` deny. v1 has no gate; every authenticated clinic may sync.
- **Device revocation:** `devices.revoked_at` marks an install as untrusted. Session validation rejects a `sessions.device_id` whose device is revoked or missing; revocation is audited. Nullable session device linkage and registration are independent of prescription numbering.
- **Audit retention:** `audit_log` is append-only and retained for 5 years. No purge job runs before the window; export/archive, never in-place rewrite. Billing and asset transitions keep writing rows regardless of clinic state.
- **Payment state machine:** `pending → approved | canceled | failed`, and `approved → reversed` only. `uq_payment_tx_pending` allows at most one in-flight request per subscription; a new request requires the previous one to be resolved or expired.
- **`clientTransactionId`:** `payment_transactions.id` (UUID v7) is sent verbatim to PayPhone and never reused. `provider_transaction_id` is `UNIQUE`; null until the POST returns a `transactionId`.
- **Card token storage (FR-071):** `payment_methods.card_token` is the PayPhone `ctoken`; `card_holder_enc` is the cardholder name encrypted AES-256-CBC without IV with `PAYPHONE_CODING_PASSWORD`; `holder_email`, `holder_phone`, and `holder_document` come from the confirming charge. At most one `status='active'` row per clinic (`uq_payment_methods_active`); `consented_at` is required; cancellation sets `status='revoked'`. No PAN/CVV is ever stored.
- **Tax and amount snapshot:** at request time, copy `amount_cents` from `plans`, select the latest `tax_rates` row with `effective_from <= now`, and compute `net_cents = round(amount_cents * 10000 / (10000 + rate_bps))`, `tax_cents = amount_cents - net_cents`; store `tax_rate_bps`, `net_cents`, and `tax_cents` on the transaction so later price or IVA changes never rewrite history. At 15%, `$5 = 435 + 65` and `$50 = 4348 + 652`. The charge sends `amount=amount_cents`, `amountWithoutTax=net_cents`, `tax=tax_cents` (so `amount = amountWithoutTax + tax`).
- **Idempotent resolution (FR-064/065):** the `responseUrl` (first charge) and the `/api/transaction/web` response (renewal) are hints; the server confirms with PayPhone, then writes one `payment_events` row per resolved status (`2` canceled or `3` approved; `event_hash = sha256("payphone:{transaction_id}:{status_code}")`). A duplicate callback, duplicate charge, or replay finds the hash/status and is a no-op. A mismatched or unknown id is ignored and audited.
- **Activation:** on an approved tokenized charge, `period_start` = `trial_ends_at` while `trialing`, `current_period_end` for an early renewal, otherwise now; `period_end = period_start + plans.interval_months`, `next_charge_at = period_end`, `grace_ends_at = period_end + 7 days`, `status='active'`, and `ended_at` is cleared; `clinics.data_grace_ends_at` is cleared while the clinic is active. On failure, `status='past_due'` until `grace_ends_at`, then `locked`; `clinics.data_grace_ends_at` is set to now + 30 days at lock time.
- **Refunds (FR-066):** an erroneous approved charge within the same day is reversed through API Reverse; later refunds are manual by the Administrator. Both write `payment_transactions.status='reversed'`, set `resolved_at`, and add an `audit_log` row. Cancellation sets `payment_methods.status='revoked'`. No card data is ever stored.
- **Legacy trim versus clinical retention:** the current job uses `now >= clinics.data_grace_ends_at` and `created_at > clinics.server_retention_until`, without a minimum prescription age. It can delete items and verification codes. Clinical retention is governed by FR-069/D-24 and §2.2, not those columns. An export offer does not prevent deletion.
- **Billing audit:** every state transition writes `audit_log` with `entity='subscription'|'payment_method'|'payment_transaction'` and no PHI. Payer phone/tax id belong to billing, not clinical records.

## 7. Desktop cache and draft storage (FR-040–043)

The desktop keeps a **separate** SQLite database for authorized cached entities, durable local draft work and these local-only tables. Issued records sync down as read-only history. The server's `rx_counters` table has no desktop mirror.

```sql
CREATE TABLE outbox (
  id            TEXT PRIMARY KEY,                                    -- = client_id (UUID v7)
  operation     TEXT NOT NULL CHECK (operation IN (
                  'create_patient','update_patient','create_template',
                  'publish_template_version','create_prescription',
                  'update_prescription','upsert_prescription_item',
                  'delete_prescription_item','reorder_prescription_items')),
  entity_type   TEXT NOT NULL,
  entity_id     TEXT NOT NULL,
  payload_json  TEXT NOT NULL,
  status        TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','failed','synced')),
  attempts      INTEGER NOT NULL DEFAULT 0,
  next_retry_at TEXT,
  last_error    TEXT,
  created_at    TEXT NOT NULL,
  updated_at    TEXT NOT NULL
);

CREATE TABLE sync_meta (
  key        TEXT PRIMARY KEY,                                       -- e.g. last_synced_at, server_generation
  value      TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE asset_cache (
  asset_id   TEXT PRIMARY KEY,
  sha256     TEXT NOT NULL,
  bytes      INTEGER NOT NULL,
  local_path TEXT NOT NULL,
  fetched_at TEXT NOT NULL
);

CREATE TABLE template_drafts (
  template_id        TEXT NOT NULL,
  actor_id           TEXT NOT NULL,
  clinic_id          TEXT NOT NULL,
  owner_type         TEXT NOT NULL,
  owner_id           TEXT NOT NULL,
  server_template_id TEXT,
  base_version_id    TEXT,
  base_updated_at    TEXT,
  base_status        TEXT,
  doc_json           TEXT NOT NULL,
  theme              TEXT NOT NULL,
  unsynced           INTEGER NOT NULL DEFAULT 1,
  created_at         TEXT NOT NULL,
  updated_at         TEXT NOT NULL,
  PRIMARY KEY (template_id, actor_id)
);

CREATE TABLE template_server_links (
  local_template_id  TEXT PRIMARY KEY,
  server_template_id TEXT NOT NULL,
  created_at         TEXT NOT NULL
);
```

- **Images offline (FR-040):** cache assets for supported template previews and synced issued records, verify their digest, and retain them while referenced. The cap is 10 MiB per asset. Offline prescription drafts render text-only labels instead of the bytes. New image uploads are online-only; the outbox carries no image bytes.
- **Retention (FR-042):** cache evicts **server-backed** prescriptions older than `clinics.retention_days` (default 30). Eviction removes only local rows, never server data; re-download on demand. Rows with no server copy (local `synced_at IS NULL` or still in `outbox`) are never evicted — they are the only copy.
- **Durable template drafts (spec 47-AU):** save the validated document, theme/margin, actor/clinic ownership and original server version/revision atomically. Repeated saves update one actor-scoped draft without mutating published versions or queuing a version save. Cache refresh and eviction retain the draft and its template row, including a linked server-template row. Explicit authorized server save alone clears `unsynced`; conflicts and failures preserve the prior durable copy and outbox. Initialization is additive and retains existing cache and pending/failed operations.
- **Entitlement cache (v1.1):** `sync_meta` stores `entitlement_status`, `entitlement_checked_at`, `trial_ends_at`, `server_retention_until`, `image_quota`, `image_render_limit`, and `sync_locked_reason` for offline UI. In v1 there is no entitlement to cache.
- **Session persistence (offline restart):** `sync_meta` stores `session_token`, `session_user`, `session_profile`, `session_expires_at`, and `session_mfa_verified` (SHA-256 of the token, recorded only after a successful privileged server login and authorized profile lookup). The opaque token is stored plaintext in the app-data dir (`0700`); OS disk encryption is required. A previously MFA-authenticated, unexpired session may resume offline without reauthentication. Privileged legacy caches without the matching assurance marker are rejected; empty or invalid expiry is rejected. The marker is local metadata, not a server credential or proof against local disk tampering. Reachable server refusal or sign-out clears all authentication keys. Remote role changes and device/session revocation cannot be detected while disconnected; the server remains authoritative on reconnect.
- **Draft sync state is client-derived.** Keep the acknowledged draft revision, unacknowledged operations, and any conflict copy. `pending_sync` and `failed` describe draft writes; only a server acknowledgment clears pending work. Never put issue, void or supersede in the outbox. Network loss does not alter prescription lifecycle.
- **PDFs are not stored** on the server or in the local cache. `printpdf` uses frozen issuance inputs for cached issued output, or draft fields/layout and text-only placeholders for an offline draft copy. No `pdf_blob`/`pdf_path` column exists.
- **`sync_locked` (v1.1):** the outbox keeps growing while billing is locked; rows are never discarded. After renewal, drain oldest-first with the existing `client_id` idempotency; show size/count so the user knows what is pending. v1 never locks sync.
- **Conflict and retention (FR-041/042):** issued data is server-authoritative. Draft revision conflicts preserve both alternatives. Evict only server-backed records outside the configured retention window with no pending edit or conflict; never evict a local-only draft.

## 8. Migrations

The registration target requires a separate, non-destructive migration plan (§2.1); the fresh-store prescription cutover below does not authorize resetting identities, ownership, enrolled factors or history for registration.

- Diesel migrations live under `persona-sanus/migrations/` and are embedded in the server binary with `embed_migrations!`.
- `src/db.rs` runs `run_pending_migrations` on startup, before the pool serves requests.
- The initial migration (`20261111000000_create_auth`) replaces the previous RustAuth schema with the app-owned `users` and `sessions` tables.
- `20261112000001_add_session_device` adds nullable `sessions.device_id` after `devices` exists (spec 04-D); the nullable UNIQUE `client_id` columns on `patients` and `templates` (spec 11-K) shipped directly in `create_app_schema`, so no separate sync migration exists.
- `20261113000000_hardening_mfa_audit` (spec 12-L) creates `user_mfa`, adds `sessions.mfa_pending`, and installs the `audit_log_no_update`/`audit_log_no_delete` triggers.
- `20261130000001_mandatory_mfa` (spec 46-AT) adds `sessions.mfa_verified` and `user_mfa.last_step`, creates `mfa_tickets` and `mfa_recovery_codes`, and deletes every session whose user has a doctor or administrator membership so the rollout cannot inherit unassured privileged access. Enabled TOTP secrets are preserved; pending unenrolled setups are invalidated. The reversible `down.sql` drops the new tables and columns. **Rollback relaxes enforcement:** after reverting, operators must revoke doctor/administrator sessions manually.
- `20261204000000_online_first_prescriptions` removes device number reservations and their columns; only `rx_counters` remains for issuance. Use fresh isolated server and desktop stores for the development cutover. There is no pre-cutover prescription compatibility bridge or automatic reset.
- **v1.1:** a dedicated `*_create_billing` migration runs after the app-schema migration: `tax_rates` (with the 15% seed), `plans` (tax-inclusive amounts only), `billing_accounts`, `payment_methods`, `subscriptions`, `payment_transactions`, `payment_events`, and the partial indexes. It also backfills one `trialing` subscription per existing clinic. v1 does not create these tables.
- **Backfill policy (v1.1):** existing clinics get `trial_ends_at = migration_time + 3 calendar months` (grandfathering) so the migration never locks a live clinic. New clinics use `created_at + 3 calendar months`. Retention boundaries remain on `clinics` (`server_retention_until`, `data_grace_ends_at`); the migration clears `clinics.data_grace_ends_at` for backfilled `trialing` clinics so no trim runs while they are active.
- Seed prices and the seed tax rate live in the v1.1 migration, not in runtime code, so a fresh DB and an upgraded DB start with the same catalog.

## 9. Resolved decisions and external prerequisites

**Closed on 2026-11-11:**

- **`users` → `profiles` rename** is the only difference from the PRD v0.7 §6 table list; the database introduces no tables beyond §6.
- **`assets` table** is in PRD v0.7 §6; it tracks object keys/ownership because §7 references `asset_id` (logo) with signed URLs. The image library extends it with `clinic_id`, `kind`, `status`, dimensions, and soft delete; `template_version_assets` pins references. Signature/stamp kinds are removed (D-06).
- **Devices and IVA** are independent of numbering: `devices` backs revocation; `tax_rates` keeps IVA data-driven (v1.1).
- **Object storage:** MinIO in the Compose stack, private bucket, versioning plus encrypted daily backup, least-privilege credentials, signed GET URLs valid for 15 minutes. The bucket holds template/branding images only; no PHI.
- **Image policy:** JPEG/PNG only; WebP and SVG rejected; magic-byte validation, dimension decode, EXIF/GPS stripping, 10 MiB cap; no patient photos; no content moderation in v1.
- **Image packaging and lapse behavior (v1.1):** `active` and `past_due` get 5 library images; `trialing` and `locked` get 1; `canceled` gets 0; v1 is flat 1. The logo is excluded. From `past_due`, only the logo and one library image render and the rest show a placeholder; `locked` keeps that image; `canceled` soft-deletes assets, removes objects (including the logo), and renders placeholders while keeping published-version pins intact (D-05).
- **Devices and MFA:** revocation remains tied to `sessions.device_id`. The migrated account model in §2.1 supersedes 46-AT's mandatory role-based enrollment, not existing factors or recovery state. D-24 action assurance remains unimplemented.
- **Audit retention:** 5 years, append-only, no purge before the window.
- **Verification rate limiting:** per-IP limit at the HTTP layer (spec 09-I; roadmap M3); verification attempts are audited without storing raw IPs. No schema change.
- **PayPhone Tokenization (v1.1):** the first charge goes through the PayPhone payment button/box and returns `ctoken`; renewals POST `/api/transaction/web` with the stored token. PayPhone states tokenization is not automatic recurring, so the scheduler owns the cadence. Requires merchant authorization and a 10%/6-month balance hold; Visa/Mastercard only; explicit consent before token storage. None of it ships in v1.
- **IVA:** `tax_rates` is the source of truth (15% seeded, effective-dated); `plans` stores only the tax-inclusive `amount_cents`; the split is computed at checkout and snapshotted per transaction with `tax_rate_bps`. SRI invoicing stays out of scope.
- **Trial start for existing clinics (v1.1):** migration time + 3 calendar months (grandfathering). In v1, `clinics.server_retention_until` uses `created_at + 3 calendar months`.
- **Legacy retention trim (D-12):** remains enabled by default in code; superseded as policy by D-24. No tested signed-copy archive is implied.
- **Refunds:** same-day API Reverse is automatic; later refunds are manual by the Administrator, recorded as `status='reversed'` plus an audit row.
- **Billing tables (v1.1)** are in PRD §6 marked v1.1 and are not created in v1; the only deviation remains `users` → `profiles`.

**Prescription numbering update:** PRD D-22 and spec 68-BP supersede the original numbering assumptions. Only the server assigns a prescription number, when an issue or replacement commits.

**External prerequisites (not schema blockers):**

- Ecuadorian counsel sign-off on prescription retention before production (audit is fixed at 5 years, PRD §9).
- PayPhone tokenization authorization (application + review) and acceptance of the 10%/6-month balance hold before v1.1.
- Accountant sign-off on the 15% IVA and the tax-inclusive split.

*Note: the r2d2 connection customizer in `src/db.rs` enables `PRAGMA foreign_keys = ON`, WAL, a 5000 ms busy timeout, and `synchronous = NORMAL` on every pooled connection before any query runs.*
