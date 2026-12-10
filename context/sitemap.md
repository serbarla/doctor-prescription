# intermed.ec — Sitemap

| Field | Value |
|---|---|
| Source | `context/PRD.md`, including D-22 |
| Product | intermed.ec — prescription generator for doctors (Ecuador, `es-EC`) |
| Platforms | Online-first Desktop (macOS, Windows) and Web (Chromium); desktop has offline drafts and synced history |
| Router | Dioxus 0.7.1 `router` — single `Route` enum, `#[layout(Navbar)]` for authenticated shell |
| Status key | ✅ Implemented · 🟡 Partial · ⬜ Planned (PRD target) |

> Shipped v1 is a multi-user clinic for prescriptions, without a patient app. The approved registration and patient-portal target below is **planned**, not shipped, and supersedes that patient-app exclusion only for the limited portal. No EHR, clinical/medical billing or diagnosis support is added. Text entry remains plain forms (D-21); subscription billing remains deferred to v1.1, and the shipped clinic image quota remains unchanged.

Prescription routes follow [68-BP](../specs/done/68-BP-online-first-prescriptions.md): issue online; save desktop drafts and view previously synced issued records offline.

## 1. Route map

```mermaid
flowchart TD
    ROOT["/ — Home / landing"]
    LOGIN["/login — Sign in · Sign up"]
    VERIFY["/verify/:code — Public verification<br/>no auth · FR-050"]

    SHELL{{"Authenticated shell<br/>Navbar + sync status<br/>FR-043"}}
    DASH["/dashboard — Role-aware home"]
    PAT["/patients — Patients"]
    PAT_NEW["/patients/new"]
    PAT_ID["/patients/:id — Detail + Rx history"]
    PAT_EDIT["/patients/:id/edit"]
    RX["/prescriptions — History"]
    RX_NEW["/prescriptions/new — Issue"]
    RX_ID["/prescriptions/:id — Forms / detail"]
    RX_PREVIEW["/prescriptions/:id/preview — A4 preview"]
    TPL["/templates — Templates"]
    TPL_NEW["/templates/new"]
    TPL_ID["/templates/:id/edit — Template forms · images"]
    TPL_PREVIEW["/templates/:id/preview — A4 preview · images"]
    SET["/settings — Settings"]
    SET_CLINIC["/settings/clinic — clinic · image library"]
    SET_USERS["/settings/users — Admin"]
    SET_PROFILE["/settings/profile — doctor details"]
    SET_BILLING["/settings/billing — v1.1 · plan · trial"]
    AUDIT["/audit — Audit log · Admin"]

    ROOT --> LOGIN
    ROOT --> VERIFY
    LOGIN --> SHELL
    SHELL --> DASH
    SHELL --> PAT
    SHELL --> RX
    SHELL --> TPL
    SHELL --> SET
    SHELL --> AUDIT
    PAT --> PAT_NEW
    PAT --> PAT_ID
    PAT_ID --> PAT_EDIT
    PAT_ID --> RX_NEW
    RX --> RX_NEW
    RX --> RX_ID
    RX_ID --> RX_PREVIEW
    TPL --> TPL_NEW
    TPL --> TPL_ID
    TPL_ID --> TPL_PREVIEW
    TPL_ID --> RX_NEW
    SET --> SET_CLINIC
    SET --> SET_USERS
    SET --> SET_PROFILE
    SET --> SET_BILLING
```

### 1.1 Public (no auth)

| Route | Name | Roles | PRD | Status | Purpose |
|---|---|---|---|---|---|
| `/` | Home | Public verifier, unauthenticated visitor | §7 | ✅ | Landing; entry to `/login` and explanation of `/verify/:code`. No authenticated-user redirect yet (⬜). |
| `/login` | AuthPage | All staff (pre-auth) | §4 flow 1, §7 | ✅ | Sign in / sign up (Diesel-backed auth module). MFA (TOTP) for enrolled doctors/administrators and silent device registration for desktop/web clients (`devices`, §9) ship (specs 04-D, 12-L). |
| `/verify/:code` | Public verification | Public verifier (no account) | §3, §4 flow 4, §5.6 FR-050, FR-033/034 | ✅ | Scan QR target `https://<domain>/verify/{code}`. Shows "Receta auténtica — issued by Dr. …, date …, No. …" + status (`valid` / `voided` / `superseded` / `not found`). No PHI. Rate-limited per IP. Also supports re-typing the printed verification code (FR-034). Only the path form is routed; Dioxus does not match `#/verify/:code`. |
| `/dev/ui` | Component gallery | Developer (debug builds only) | — implementation detail, not PRD | ✅ debug-only | Debug-only developer surface, not a product route: the design-token and `.ui-*` component gallery. Only compiled in debug builds — release builds answer `solo existe en compilaciones de desarrollo` and expose no gallery. |

### 1.2 Authenticated shell

All routes below sit under `#[layout(Navbar)]`: persistent nav (Dashboard, Patients, Prescriptions, Templates, Settings), session/role context, and sync indicators — `online / offline / syncing / pending uploads (count)` (FR-043). Permissions enforced server-side in the authorized service layer, never client-only (§3). Signed/published prescriptions are immutable everywhere below.

| Route | Name | Roles | PRD | Status | Purpose |
|---|---|---|---|---|---|
| `/dashboard` | Dashboard | Administrator, Doctor, Nursing, Secretary | §7 (base) | ✅ | Role-aware home: session identity, quick actions (New prescription, New patient, New template), recent prescriptions, drafts, and pending-sync widget (desktop). Auth-checked; signed-out users redirect to `/login`. |
| `/patients` | Patients — list | Doctor, Nursing, Secretary, Administrator | §5.1 FR-001/003 | ✅ | Search by name and cédula; list scoped by `clinic_id`. Entry to create/detail. |
| `/patients/new` | Patients — create | Doctor, Nursing, Secretary | FR-001/002 | ✅ | Create patient (names, cédula, age/birth date, sex, phone, notes). Deduplication warning on cédula / likely duplicate. |
| `/patients/:id` | Patient detail | Doctor, Nursing, Secretary (role-filtered); Administrator (read-only) | FR-001/003, §4 flow 5 | ✅ | Demographics, edit/delete actions, *New prescription*, and the patient-scoped prescription history are implemented. Actions: *New prescription*, *Edit* (not for the read-only Administrator). |
| `/patients/:id/edit` | Patient edit | Doctor, Nursing, Secretary | FR-001 | ✅ | Update patient fields. Audited (§6 sensitive-read audit). |
| `/prescriptions` | Prescriptions — history | Doctor (own), Nursing, Secretary (reprint), Administrator | §4 flow 5, FR-042 | ✅ | Search by patient, date, or lifecycle. Desktop shows pending draft writes separately and keeps authorized recent issued records for read-only offline viewing. Reconnect for records outside the cache. |
| `/prescriptions/new` | Create prescription draft | Doctor, Nursing | §4 flows 1–2, FR-010 | ✅ | Create a draft from `?patient_id=` and `?template_id=` or the pickers; prefill from the published template. Desktop can create an authorized draft offline using available local data. No number is assigned here. |
| `/prescriptions/:id` | Prescription forms / detail | Doctor (own; issue), Nursing (draft fields only), Secretary (read + reprint), Administrator (read) | FR-010–014 | ✅ | Edit eligible drafts, including offline on desktop. The doctor issues, voids or supersedes online only. Issued content is immutable. Per-medication *Explain with LLM* remains an explicit external link (FR-012). |
| `/prescriptions/:id/preview` | A4 preview | Same as `/prescriptions/:id` | FR-022, FR-030–034 | ✅ | A4 projection of the shared renderer. *Sign and issue* requires an acknowledged draft and a live server. Offline desktop draft preview/print shows `BORRADOR — NO EMITIDO` and text-only QR, logo, and image placeholders. Cached issued previews use frozen content and original verification data. |
| `/templates` | Templates — list | Doctor (own + clinic master), Administrator (master) | FR-020/024 | ✅ | List per-doctor templates and clinic master templates; status and current version. Actions: *New template*, *Use for prescription*. |
| `/templates/new` | Template create | Doctor, Administrator | §4 flow 3, FR-020 | ✅ | Create template: letterhead (clinic logo via `asset_id`, doctor/clinic details, colors) + body + footer (printed signature line, QR, contact). Clinics can insert the 1 library image (v1 quota; 5 in v1.1). No signature or stamp images (D-06). |
| `/templates/:id/edit` | Template forms | Owner doctor; Administrator for master | FR-020/021/023, FR-080–085 | ✅ | Forms and inputs only (no rich text — D-21): letterhead fields, body text (textarea), footer fields, variable insertion, image slots, medication blocks — plain-text values, online and offline. Insert images from the clinic library; the upload prompt appears when the v1 quota (1 image) blocks an upload. Variables: `patient.{name,national_id,age}`, `doctor.{name,specialty,national_id,contact}`, `clinic.{name,address,phone}`, `prescription.{number,date,diagnosis}`, `medications[]`. Unknown variables warn pre-signing. Stored as versioned `doc_json` built from form fields, never HTML. *Publish* pins every referenced `asset_id` and creates an immutable version (FR-024). |
| `/templates/:id/preview` | Template A4 preview | Owner doctor, Administrator | FR-022 | ✅ | True-scale A4 preview with sample variable values, repeated header/footer, margins/page breaks, and the pinned images before publishing. |
| `/settings` | Settings — index | All authenticated | §3, §5.5 | ✅ | Hub linking clinic, users, profile, and (Administrator, v1.1) billing. Redirects to `/settings/profile` for non-admin roles. |
| `/settings/clinic` | Clinic settings | Administrator | §6 `clinics`, FR-042, FR-080–085 | ✅ | Clinic name/address/phone/logo, timezone, `llm_url_template`, local retention days (default 30). Image library: upload/delete 1 image (10 MB; 5 only in v1.1), quota/usage, clinic logo (does not consume the slot). |
| `/settings/users` | Users & roles | Administrator | §3, §6 `profiles`/`clinic_members` | ✅ | Manage staff, change roles (Administrator/Doctor/Nursing/Secretary), disable/remove, revoke access, manage registered devices (`devices` + `sessions.device_id`, §9). |
| `/settings/profile` | My profile | Doctor, all staff | §6 `doctors` | ✅ | Display name, specialty, license no. (`license_no`), cédula (`national_id`), phone/email. TOTP enrolment and password change (spec 12-L). No signature/stamp asset (D-06). |
| `/settings/billing` (v1.1) | Subscription & billing | Administrator | §5.7 FR-060–072, §5.8 FR-080–085, §6 `plans`/`tax_rates`/`payment_methods`/`subscriptions`/`payment_transactions` | ⬜ v1.1 | Not in v1. Trial/status (`trialing`/`active`/`past_due`/`locked`/`canceled`), trial end, next charge, plan picker ($5 monthly / $50 yearly), consent + redirect to the PayPhone payment button (Visa/Mastercard), saved card-token status, transaction history, cancel/reactivate, image-library availability and usage (5 `active`/`past_due`, 1 `trialing`/`locked`, 0 `canceled`). Stores the `ctoken` after consent; later charges use the token; shows the 7-day grace before sync locks. Never blocks clinical work. |
| `/audit` | Audit log | Administrator | §3, §6 `audit_log`, §8 | ✅ | Filters by action/entity/query; actor/action/entity audit trail, sensitive-read log (who/when/what on patients/prescriptions), verification log (FR-050). Retained 5 years; append-only enforced by DB triggers (§8). |

### 1.2a Approved registration and access target — planned, not shipped

The existing `/login` and staff routes retain their shipped status above; these are target contracts, not evidence of implementation. Server authorization checks the session, enabled-factor assurance and current membership on every protected request. An unverified email, cédula, professional license or clinic identifier never blocks clinical access and is never represented as externally verified.

| Route or surface | Guard and target behavior | Status |
|---|---|---|
| `/login` registration modes | Public online registration: `Paciente`, `Médico independiente`, `Clínica`; collect account credentials and relevant self-declared profile or clinic details. Solo doctor owns their practice with doctor and owner administration permissions; clinic registration creates its owner. No first-account bootstrap or mandatory factor. | ⬜ planned |
| `/invitations/:id` | Online authenticated invitee only; an invitation is bound to the intended existing or newly registered doctor account, not transferable by demographic match. Show clinic and role before explicit acceptance; wrong account, expired or revoked invitation cannot join. | ⬜ planned |
| Practice selector in authenticated staff shell | Only active memberships; session selects one active practice and server scopes all staff operations to it. Selection and switching require online authorization. Offline work remains bound to its original practice; never transfer queued work or cached data on switching. | ⬜ planned |
| `/portal` | Authenticated patient only, online; pending clinician-initiated record-link requests and accepted links, with explicit patient accept or decline. No demographic match grants access. | ⬜ planned |
| `/portal/prescriptions/:id` | Authenticated patient, online; server checks an accepted link and authorization for that issued prescription on every view and PDF request. Never expose drafts, staff APIs, sync or desktop caches. | ⬜ planned |
| `/settings/profile` security section | After login any account may enable MFA; password-only session is valid unless a factor is enabled. Enabled factors require a fresh challenge at login; factor changes require online authorization. Remote changes cannot be learned offline, so an offline cached session cannot claim current factor status. | ⬜ planned |
| Template editor, preview and clinic review | A doctor submits a proposed immutable version for clinic review; an authorized clinic owner or administrator approves or rejects it. Only an approved version is available for clinic use; approval never mutates earlier versions or issued prescriptions. | ⬜ planned |

Patient sessions do not enter staff routes, and staff membership alone does not grant access to the patient portal. Signed-out protected navigation goes to `/login`; denied or stale access shows a non-disclosing error, not another person's data. The patient portal uses its own online-only surface rather than staff navigation or offline sync.

### 1.3 Non-routes (actions, external, print)

| Surface | Trigger | PRD | Notes |
|---|---|---|---|
| Explain with LLM | *Explain with LLM* link per medication line in `/prescriptions/:id` | FR-012, §4 flow 6 | **Not a route.** Opens external LLM page in a new tab via `clinics.llm_url_template` (e.g. `https://chat.openai.com/?q={med}`) with medication name only — never PHI; app never sends data itself. Shows disclaimer. |
| PDF download / print / share | Prescription A4 preview and issued history | FR-030–034 | The issued endpoint `GET /api/prescriptions/:id/pdf` renders `application/pdf` on demand and rejects drafts. Desktop uses the same renderer for authorized cached issued documents and clearly marked offline draft copies. Web share applies to issued PDFs. |
| Image upload / delete | `/settings/clinic` (Administrator) or `/templates/:id/edit` (Doctor, own) | §5.8 FR-080–085 | Online-only uploads. v1: 1 library image per clinic, 10 MB, JPEG/PNG, private MinIO and signed URLs. The logo does not consume the slot. Pinned assets cannot be deleted while referenced. Cached images support template previews and cached issued records, not offline draft prescription copies. Billing-driven image tiers and placeholders are v1.1. |
| Sync / outbox status | Navbar indicator + dashboard widget (desktop) | FR-040–043 | Pending draft changes link to `/prescriptions?status=pending_sync`. Reconnect uploads eligible draft changes and downloads authorized issued history; it does not issue a draft. `sync_locked` is v1.1 behavior. |
| PayPhone checkout (v1.1) | *Subscribe* / *Renew* on `/settings/billing` | §5.7 FR-063/071 | **Not a route, not in v1.** Server creates the transaction and redirects to the PayPhone payment button/box (Visa/Mastercard) with an HTTPS `responseUrl`; the response returns `ctoken` plus cardholder data, stored in `payment_methods` after consent. No card form in intermed.ec. |
| PayPhone confirmation (v1.1) | Provider → `responseUrl` (first charge) or `/api/transaction/web` response (renewal) | §5.7 FR-064, §9 | **Not a route, not in v1.** Treated as a hint; the server confirms the charge with PayPhone, records `payment_events`, and applies entitlement idempotently. |
| Renewal / retention jobs | In-process scheduler (single node) | §5.7 FR-061/065/069/072, §7 Jobs | v1: retention trim after `data_grace_ends_at` (on in v1, D-12), session purge, orphan cleanup. v1.1: trial expiry, tokenized charges (`/api/transaction/web`) at `next_charge_at`, dunning retries. |
| Auth API | `/api/auth/*` | README, §7 Backend | Auth module endpoints (`sign-up/email`, `sign-in/email`, `get-session`, `sign-out`) mounted same-origin; not Dioxus routes. |

## 2. Navigation by role

| Destination | Administrator | Doctor | Nursing | Secretary | Public verifier |
|---|:---:|:---:|:---:|:---:|:---:|
| `/` | ✓ | ✓ | ✓ | ✓ | ✓ |
| `/login` | ✓ | ✓ | ✓ | ✓ | — |
| `/verify/:code` | ✓ | ✓ | ✓ | ✓ | ✓ |
| `/dashboard` | ✓ | ✓ | ✓ | ✓ | — |
| `/patients` (+ `/new`, `/:id`, `/:id/edit`) | read | ✓ | ✓ | ✓ | — |
| `/prescriptions` (history) | ✓ | own | ✓ | ✓ reprint | — |
| `/prescriptions/new` | — | ✓ | draft only | — | — |
| `/prescriptions/:id` (forms) | read | own, sign | draft fields | read + reprint | — |
| `/prescriptions/:id/preview` | ✓ | ✓ | draft preview | ✓ | — |
| `/templates` (+ `/new`, `/:id/edit`, `/:id/preview`) | master | own + master | — | — | — |
| Image library (upload/delete) | ✓ clinic | ✓ own | — | — | — |
| `/settings/clinic` | ✓ | — | — | — | — |
| `/settings/users` | ✓ | — | — | — | — |
| `/settings/profile` | ✓ | ✓ | ✓ | ✓ | — |
| `/settings/billing` (v1.1) | ✓ | — | — | — | — |
| `/audit` | ✓ | — | — | — | — |

Rules (§3, FR-013): nursing cannot sign or publish; secretary cannot edit signed clinical content; the Administrator reads clinical history but never signs or edits it; signing locks editing — corrections create a new version via *Supersede* on `/prescriptions/:id`.

## 3. Primary flows across the sitemap

```mermaid
flowchart LR
    L["/login"] --> D["/dashboard"]
    D --> P["/patients<br/>search / create"]
    P --> N["/prescriptions/new<br/>patient + template"]
    T["/templates"] --> N
    N --> E["/prescriptions/:id<br/>form-based editing"]
    E --> V["/prescriptions/:id/preview<br/>A4 draft preview"]
    V -->|online and explicit| I["Server issues · number and code"]
    I --> PDF["Download PDF / Print<br/>QR → /verify/:code"]
    PDF --> PUB["/verify/:code<br/>public, no PHI"]
    E -. "per medication" .-> LLM["External LLM tab<br/>med name only"]
    S["Desktop offline draft<br/>text placeholders"] -->|reconnect · draft upload| E
    I -->|desktop cache sync| H["Offline view of issued history"]
```

1. **Issue (online)** — `/login` → `/patients` (search/create) → `/prescriptions/new` → `/prescriptions/:id` → `/prescriptions/:id/preview` → *Sign and issue* → *Download PDF* / *Print*. Target < 60 s (§2).
2. **Draft (offline, desktop)** — create or edit using authorized cached data. Preview or print an unissued draft copy with text placeholders. Reconnect, sync the changes and resolve any conflict before explicitly issuing online; reconnect never issues automatically.
3. **Personal template** — `/templates/new` → `/templates/:id/edit` (logo, letterhead/footer, variables) → `/templates/:id/preview` → *Publish* (immutable version).
4. **Verification** — QR on PDF → `/verify/:code` → "Receta auténtica" + doctor/date/number + status.
5. **View and reprint history** — `/prescriptions` → open the read-only record or regenerate its PDF from the frozen issuance inputs. Desktop can view recent synced issued records offline and requires connection on cache miss or expiry.
6. **Explain medication** — `/prescriptions/:id` → external LLM tab (medication name only).
7. **Subscribe / renew (v1.1, not in v1)** — `/settings/billing` → choose $5 monthly / $50 yearly → consent to store a card token → PayPhone payment button/box with a Visa or Mastercard → `ctoken` returned and stored → sync entitlement updates and the local backlog uploads. Each later period is charged with the stored token; a decline gives 7 days of `past_due` with sync, then `locked`. Billing is deferred (PRD D-04, D-14).
8. **Post-trial free use (v1.1)** — under the deferred lock design, web reads retained data while desktop keeps eligible offline draft and viewing features. Issuance always requires the server; the v1.1 entitlement decision remains open (PRD O-10). No billing gate in v1.
9. **Image upload** — `/settings/clinic` or `/templates/:id/edit` uploads the single v1 library image (10 MB) → server validates and stores it in the private MinIO bucket → the image is inserted into a template → *Publish* pins it to the immutable version. The five-image state tiers are v1.1.
10. **Planned registration and invitation** — choose `Paciente`, `Médico independiente` or `Clínica` at `/login`; register online, then select an active practice where applicable. A doctor signs in to the account addressed by `/invitations/:id` and explicitly accepts the displayed clinic membership. Switching practices is online only; offline drafts remain in their originating practice.
11. **Planned patient consent and prescriptions** — a clinician initiates a link; the authenticated patient reviews and explicitly accepts or declines it at `/portal`. Only an accepted link permits authorized issued prescription and PDF access at `/portal/prescriptions/:id`; drafts and offline caches remain inaccessible.
12. **Planned security and template review** — optional post-login MFA enrollment; enabled factors require a fresh login challenge. A doctor submits a template version and the authorized clinic reviewer approves or rejects it; published history remains immutable.

## 4. Current vs. target

Current Dioxus `Route` enum (`src/main.rs`) carries every v1 route: `/`, `/verify/:code`, `/login`, `/dashboard`, `/patients*`, `/settings*`, `/audit`, `/templates*`, `/prescriptions*` (`?status` filter, `new?patient_id&template_id`, `:id`, `:id/preview`). Only `/settings/billing` is unrouted (v1.1). Delivery against the PRD roadmap (§11):

The numbered specs' `Depends on` headers govern execution order.

| Milestone | Sitemap delivered |
|---|---|
| M0 — foundation | `/login` ✅, `/dashboard` ✅ (role-aware: session, quick actions, recent, drafts, sync widget), `/patients*` ✅ (Rx history spec 07-G), `/settings/users` ✅, roles + authorized service layer ✅, Docker Compose deployment ✅ |
| M1 — forms + PDF | `/templates*` ✅, `/prescriptions/new` ✅, `/prescriptions/:id` ✅, `/prescriptions/:id/preview` ✅, `/verify/:code` ✅, `printpdf` A4 renderer + QR ✅, logo/one-image upload ✅ (specs 05-E–08-H) |
| M2 — desktop continuity | Desktop cache/outbox, SSE/polling and retention are present. Online-only issuance, draft print placeholders, and offline viewing verification are tracked in 68-BP. |
| M3 — hardening | `/audit` ✅, MFA on `/login` ✅, device registration/revocation ✅ (spec 04-D), `/settings/clinic` ✅ (spec 06-F), verification rate limiting ✅ (spec 09-I); update channel implemented, credential-free probe tracked in 35-AI |
| M4 — beta readiness | Retention/export job ✅ (on in v1, D-12), session purge ✅, orphan cleanup ✅, runbook ✅; beta telemetry ⬜ |
| M5 — final distribution | Publisher enrollment, signing credentials and signed desktop installer proof ⬜ (79-CA); no new route or native Android surface. |
| v1.1 — billing (deferred) | `/settings/billing`, trial + `sync_locked` state in the shell, PayPhone Tokenization (payment button, `ctoken`, renewals), renewal/dunning jobs, image library (5/1 tiers × 10 MB), `tax_rates`-based IVA snapshot, quota + signed URLs |

## 5. Conventions

- **Naming:** resource-plural paths (`/patients`, `/prescriptions`, `/templates`); create = `/new`, detail/edit nested under `/:id`. Prescription creation accepts `?patient_id=&template_id=` so patient detail and template list can deep-link in.
- **No PHI in URLs:** only opaque ids and the verification `code` (FR-033, §9). Never names, cédulas, diagnoses, or medications in paths/query — the LLM link carries the medication name to the external site only on explicit click.
- **Locale:** all labels/dates `es-EC`, `DD-MM-AAAA`, 24-hour time (§8). `receta` and `cédula` keep Ecuador Spanish spelling.
- **Money (v1.1):** billing is USD, displayed `es-EC`; API amounts are integer cents (`$5 = 500`, `$50 = 5000`), tax-inclusive with the IVA split computed from `tax_rates` (15% seeded) and snapshotted per transaction. Never send cents as floats. No billing surface ships in v1.
- **Billing access (v1.1):** only the Administrator can open `/settings/billing` or start checkout; other roles see status/`sync_locked` but cannot change the plan. No card data is ever stored by intermed.ec — the card is entered on PayPhone's payment button, and only the `ctoken` plus cardholder data are stored after consent.
- **Images:** v1 allows 1 library image per clinic (10 MB); v1.1 adds 5 for `active`/`past_due`, 1 for `trialing`/`locked`, 0 for `canceled`. JPEG/PNG only (WebP/SVG rejected); private MinIO bucket with 15-minute signed URLs; no PHI in object keys or URLs; the clinic logo does not consume the quota, and no signature/stamp images exist (PRD D-06). v1.1 `canceled` soft-deletes and renders placeholders.
- **Deep links:** QR encodes the absolute `/verify/{code}` URL; the typed code uses the same `/verify/:code` path. There is no hash form.
