# intermed.ec — PRD: Clinical Prescription Generator

| Field | Value |
|---|---|
| Product | intermed.ec — prescription generator for doctors |
| Status | Draft v0.9 — online-first prescription workflow under [68-BP](../specs/done/68-BP-online-first-prescriptions.md) |
| Platforms | Online-first Desktop (macOS, Windows) and Web (Chromium); desktop supports offline drafts and viewing of synced records |
| Current stack | Dioxus 0.7.1 (`router`, `fullstack`) + axum 0.8 + Diesel 2.3 (`sqlite`, `r2d2`) + Argon2 0.6 + `printpdf` `=0.12.9` (PDF renderer, shipped) + `qrcode-generator` 6.1.2 — `persona-sanus/Cargo.toml` |
| Backend | Single-node SQLite + app-owned identity (Argon2 passwords, hashed opaque sessions), self-hosted with Docker Compose on our own infrastructure (`docker-compose.yml`) |
| Market | Ecuador — Spanish (`es-EC`), Ley Orgánica de Protección de Datos Personales + applicable health regulations (validate with legal counsel) |
| v1 scope | Multi-user clinic: doctors + nursing/secretary staff, shared patients and templates; prescriptions only |
| Billing | **Deferred to v1.1.** v1 is a free beta with no payment provider and no entitlement gate; the v1.1 subscription uses **PayPhone Tokenization** (card-on-file, Visa/Mastercard) — §5.7, `https://docs.payphone.app/tokenizacion` |
| Storage | Image library: 1 image per clinic in v1 (free beta), 10 MB (10,485,760 bytes) each; the clinic logo is a separate branding asset and does not consume the slot. v1.1 raises the library to 5 with billing |
| Output | A4 PDF rendered in Rust by `printpdf` 0.12 on server and desktop. Issued PDFs are verifiable; offline desktop draft copies use text-only placeholders. No Chromium, headless browser, or print-to-PDF dialog. |
| Text entry | Shared plain Dioxus inputs, textareas, selects and check controls via `src/forms.rs`; no rich text (D-21). Desktop reuses them for supported offline work. |

Public product identity is exactly `intermed.ec`; the project, crate, executable, and deployment service remain `persona-sanus`. Existing environment variables, cookies, storage keys, and local data paths retain their technical names so the rebrand does not migrate or discard data. Supplied product artwork follows `context/Design.md`; clinic and doctor logos remain separate and unchanged.

## 1. Problem and solution

Small/medium clinics in Ecuador produce prescriptions on paper, in Word, or from loose templates: inconsistent format, no synced history between consultation and front desk, no way to verify authenticity, and no simple way to keep a verified history available across devices.

**Solution:** doctors use their own templates, fill an A4 prescription form, and issue it online. The server assigns a number and verification code; the doctor signs the printed PDF. On desktop, users can continue authorized draft work and view recently synced issued prescriptions offline. Draft changes sync on reconnect without issuing anything. Server sync is free in v1; billing and its gates are deferred to v1.1 (§5.7). The v1 image library supports one 10 MB image per clinic, rising to five with billing.

## 2. Goals / non-goals

**v1 goals:**
- Issue a signable prescription in < 60 s from the consultation (template → patients/medications → PDF).
- Shared forms and document layout on desktop and web; web requires connectivity. Desktop can draft and read synced records without a network connection after authorized setup.
- Every issued PDF is publicly verifiable by QR without exposing sensitive patient data; draft copies are never verifiable.
- Issuance always requires connectivity. Numbering is automatic and invisible until the server issues the prescription.
- Private image storage: one 10 MB image per clinic in v1, reusable in templates (five in v1.1).

**Non-goals v1:**
- No diagnosis support (DDX) / interaction checks, no official drug database (medications are free text — see §9), no full medical record, no sick leave/referrals/reports, no clinical/medical billing, no insurance claims, no SRI electronic invoicing, no EHR/HL7-FHIR integration, no qualified eIDAS-style signature (validate against current Ecuadorian regulations). The historical no-patient-app non-goal is superseded only for the planned patient portal described below; it does not authorize a general patient app or full medical record. Subscription billing and payment collection are designed for v1.1 (§5.7) and are not part of v1.
- No Linux desktop in v1 (macOS + Windows only).

## 3. Users and roles

| Role | Access |
|---|---|
| **Administrator** | Users, roles, clinic settings, master templates, image library, access revocation, audit, read-only clinic-wide patient/prescription history. |
| **Doctor** | Create/edit own prescriptions and patients, create and version own templates, upload images for own templates, print/save PDFs, view own history. |
| **Nursing** | Create/edit patients, create prescription drafts, edit medication fields, cannot sign or publish. |
| **Secretary** | Manage patients, reprint/save issued prescriptions, cannot edit signed clinical content. |
| **Public verifier** | No account: scans the QR → `/verify/:code` page confirming authenticity plus minimal data (doctor, date, prescription number). |

Permissions are enforced server-side in the authorized service layer (never client-side only). The shipped D-03 model has exactly one clinic per user and `clinic_members.role` as its role authority; the approved, not-yet-shipped multi-practice target in §4.1 supersedes its single-clinic restriction. Signed/published prescriptions are immutable: any correction creates a new version that references the previous one. Administrator and Doctor can upload library images (Administrator clinic-wide; Doctor for own templates); Nursing and Secretary can only view images referenced by templates they can open. Image uploads follow the flat v1 quota (FR-080, one image per clinic). Signatures are never stored as images: the doctor signs the printed prescription on paper (D-06).

### Prescription domain vocabulary

| Term | Meaning |
|---|---|
| Draft (`draft`) | Editable, unissued prescription. It may be local or server-backed; it has no issued number, issue timestamp, or verification code. |
| Issuance (`sign_prescription`) | Explicit online doctor action that atomically freezes the signed record, assigns its clinic number, and creates its verification code. Signing the paper PDF is a separate physical action. |
| Issued prescription (`signed`) | Server-authoritative record with immutable clinical content. Voiding or superseding updates lifecycle status, not the original content or number. |
| Draft sync | Upload and acknowledgment of eligible draft changes. `pending_sync` and sync errors describe the desktop outbox, not prescription lifecycle. Sync does not issue a draft. |
| Offline draft copy | A desktop A4 preview or print marked `BORRADOR — NO EMITIDO`, with text-only QR, logo, and image placeholders. It is not a prescription issued by the app. |
| Cached issued record | An authorized, read-only desktop copy of a server-issued record, including voided or superseded records. A cached copy is not a new issuance. |

## 4. Main flows

1. **Issue prescription (online):** Login → search/create patient → choose template → fill the form → review the A4 preview → *Sign and issue* → the server atomically assigns the next clinic number and verification code → download or print the final PDF → sign the paper.
2. **Prepare a draft (offline, desktop):** Create or edit the draft using available authorized local data. Preview or print a copy marked `BORRADOR — NO EMITIDO`; it has text-only QR, logo, and image placeholders. On reconnect, sync the draft and resolve any revision conflict; the doctor reviews the acknowledged draft and explicitly issues it online. A transport failure never falls back to local issuance.
3. **Personal template:** Doctor uploads a logo → fills in the letterhead/footer fields → saves template → insertable variables (`{{patient.name}}`, `{{doctor.name}}`, `{{date}}`, `{{prescription.number}}`) → A4 preview → publish (new immutable version). No signature or stamp images (D-06).
4. **Verification:** patient/printer scans the QR → web opens the verification page → sees "Receta auténtica — issued by Dr. …, date …, No. …" plus the status. No PHI.
5. **View and reprint history:** Search history and open the issued record. *Download PDF* / *Print* uses the frozen issuance inputs; output need not be byte-identical across renderer upgrades. Desktop keeps recent authorized issued records for offline viewing under FR-042; cache misses and expired records require reconnecting.
6. **Explain medication:** next to each medication line, an *"Explain with LLM"* link opens an LLM page in a new tab with the medication name pre-filled (medication only, never patient data) + disclaimer.
7. **Subscribe / renew (v1.1, not in v1):** Administrator opens *Settings → Subscription* → sees trial/status → picks $5 monthly or $50 yearly → gives explicit consent to store a card token → is redirected to the PayPhone payment button/box → pays with Visa or Mastercard → PayPhone returns the `ctoken` (card token) and cardholder data to the response URL → the server confirms the charge, stores the token, and activates the plan. Later periods are charged server-side with the stored `ctoken` — no per-period approval. The full design is retained in §5.7 and ships in v1.1.
8. **Upload images:** Administrator or Doctor opens *Clinic settings* or a template → uploads one library image (10 MB; logo is separate) → server validates the format, strips metadata, checks the quota, and stores the object in the private MinIO bucket → inserts the image into a template → publishing pins it to that immutable version. Upload is online-only. The five-image, state-based behavior belongs to v1.1 (§5.8).

### 4.1 Approved registration and access target (planned, not shipped)

This decision supersedes the first-account bootstrap and D-03's one-clinic restriction, §9's mandatory doctor/administrator MFA, and the patient-app non-goal only for the limited portal below. Existing shipped behavior and historical evidence remain unchanged until implementation. Other non-goals remain in force.

- A patient can register an account for the patient portal; a solo doctor can register and create a personal practice; a clinic registrant can create a clinic and administer it. Registration does not depend on being the first account. Self-declared identifiers, professional licenses and clinic details are unverified: no external identity, license or clinic verification, real-world proofing or email delivery is claimed, and an unverified identifier never blocks clinical access.
- A solo doctor has both doctor and owner/administrator capabilities in their own practice, without granting other administrators clinical signing or editing rights. An account may hold memberships with different roles in multiple practices. A session selects one active practice; server authorization uses that practice and its current membership for every staff operation. Switching practices requires connectivity. Offline work, caches and pending writes remain bound to their originating practice and cannot be replayed or viewed as another practice's work; reconnect rechecks authorization before replay.
- Clinic doctor invitations are bound to the intended account and require that account's explicit acceptance; an invitation alone grants no membership. Do not treat a matching email, cédula or other demographic detail as proof of identity or authorization.
- A clinician initiates a link between a clinic patient record and a patient account; the patient must explicitly accept it before any portal access. Demographic matches alone never grant access. The portal exposes only the accepted patient's eligible issued prescription records, including their lifecycle status, not drafts, staff APIs, sync or desktop caches. Access is server-authorized and independent of public QR verification.
- Password-only sessions are permitted for any role unless that account has enabled a factor. MFA enrollment is optional after login; every new login for an enabled factor requires a fresh challenge before a full session, regardless of role. Preserve enrolled factors and recovery protections. Offline use relies only on previously authorized local state: remote MFA changes cannot be learned while disconnected and are enforced upon reconnection.
- For clinic work, a doctor submits a template version for clinic approval; only the clinic-approved immutable version is available for that clinic's use. Review and approval do not rewrite previously published versions or issued prescription snapshots; solo owners can manage their own practice templates.

Required future verification uses synthetic accounts and records only: exercise all three registration paths, account-bound invitation acceptance, consent before prescription access, multiple memberships and online practice switching; confirm offline drafts remain practice-bound and remote MFA changes take effect on reconnect. Test password-only and factor-enabled logins, fresh challenges, and clinic template review without real credentials, secrets or PHI. These are planned browser and desktop workflows, not observed results.

## 5. Functional requirements

### 5.1 Patients
- FR-001: Patient CRUD (names, cédula, age/birth date, sex, phone, notes). Search by name and cédula.
- FR-002: Deduplication by cédula; warn on likely duplicate creation.
- FR-003: A patient's prescription history is visible only to authorized roles in the clinic. Planned exception: the limited patient portal exposes eligible issued records only after explicit patient acceptance of a clinician-initiated link (§4.1).

### 5.2 Prescription
- FR-010: Create a draft from patient + template; edit diagnosis, instructions, ordered medications, validity and recommendations. Issue date/time is assigned by the server at issuance (FR-014).
- FR-011: Each medication: name (free text), dose, route, frequency, duration, quantity, notes (all free text, no validation against an official database).
- FR-012: Per-medication "Explain with LLM" link (per clinic via `clinics.llm_url_template`; default: generic chat). Opens with the drug name only; never with PHI. The app never sends data to any LLM by itself.
- FR-013: Lifecycle: `draft → signed → superseded/voided`. Only the server can issue, void, or issue a replacement; offline work leaves the prescription a draft. Issued clinical content is immutable. Voiding requires a reason and audit event. A replacement receives a new number and verification code; the original retains both and becomes `superseded`.
- FR-014: The server assigns the next number per clinic as part of a single `BEGIN IMMEDIATE` issuance transaction with the issued record, document snapshot, verification code, and audit. The unique clinic/number index prevents duplicates. Drafts, rolled-back attempts and retries of an already-issued request do not consume numbers. Numbers are never recycled; users and devices do not reserve, configure, or reconcile them.

### 5.3 Templates and form-based editing
- FR-020: Per-doctor templates (and clinic master templates): letterhead (logo, doctor/clinic details, colors) + body + footer (printed doctor name/license, a blank space where the doctor signs on paper, QR, contact). Images uploaded to asset storage referenced by `asset_id`. Clinics can insert the library image(s) up to their v1 quota (FR-080); publishing pins every referenced asset to the version. No signature or stamp images are stored (D-06).
- FR-021: Forms and inputs only (plain Dioxus form controls shared by web, macOS, and Windows, online and offline — single-line inputs, multi-line textareas, selects, check controls; plain-text values only, no formatting, no WYSIWYG editor, no rich text, D-21): letterhead fields (logo, doctor/clinic details, colors), body text, footer fields, variable insertion, image slots, and medication rows. The form emits schema-checked structured JSON persisted as `doc_json` (never raw HTML).
- FR-022: True-scale A4 preview: 210×297 mm, configurable margins, page breaks, repeated header/footer, embedded typography. The preview is a browser projection of the same structured document; the `printpdf` render (FR-030) is authoritative for the issued PDF.
- FR-023: Supported v1 variables: `patient.{name,national_id,age}`, `doctor.{name,specialty,national_id,contact}`, `clinic.{name,address,phone}`, `prescription.{number,date,diagnosis}`, `medications[]`. Unknown variables → pre-signing warning, never a literal `{{key}}` in the PDF.
- FR-024: Publishing a template creates an immutable version; already-issued prescriptions keep the version they used. Planned clinic use additionally requires approval of the specific immutable version (§4.1).

### 5.4 A4 PDF, download, print, QR
- FR-030: Single pipeline: `printpdf` 0.12 renders the PDF in Rust from the pinned structured document (`template_versions.doc_json`) plus the variable set, page by page at A4 (210×297 mm) with explicit placement ops — text, shapes, embedded TTF fonts, JPEG/PNG images, and the QR generated by `qrcode-generator` 6.1.2 as an embedded PNG. The renderer is one shared module linked into both the `server` build (web: `GET /api/prescriptions/:id/pdf`) and the `desktop` build (local rendering, so PDF generation works offline — D-01). No Chromium, no headless browser, no print-to-PDF dialog, and never printpdf's experimental HTML layout (`from_html`) for issued output.
- FR-031: Output: *Save as PDF* downloads the rendered bytes with `Content-Disposition: attachment`; *Print* hands the same bytes to the system viewer/print dialog; *Share* uses the Web Share API on web. Generation runs only on an explicit user action — never as a silent background download or write.
- FR-032: **File name:** `{PatientName}-{receta}-{localized_date}-{DoctorName}.pdf`. Example: `Juan Perez-receta-10-11-2026-Dr Ana Ruiz.pdf`. Sanitize `/ \ : * ? " < > |`, collapse whitespace, cap at 120 characters without truncating key fields; applied to the `Content-Disposition` filename (and to the title of the opened PDF document).
- FR-033: Every issued PDF carries an opaque per-version QR at `https://<domain>/verify/{code}` with no PHI. An offline desktop draft preview or print is marked `BORRADOR — NO EMITIDO`; QR, logo and image slots use text-only placeholders such as `Código QR`, `Logo`, and `Imagen de la clínica`, even when assets are cached. It has no verification link/code, issued number, or issue timestamp. A cached issued record keeps its own QR and pinned images; it is not a draft.
- FR-034: An issued PDF shows the prescription number, QR, readable verification code, issue date/time, and a printed signature line for the doctor to sign on paper.

### 5.5 Sync, offline and local retention (desktop)
- FR-040: Online-first desktop supports authorized offline draft creation/editing with available local patients and published templates, and read-only viewing of synced issued prescriptions. It does not perform issuance or other prescription lifecycle transitions offline. The cache requires OS disk encryption (FileVault/BitLocker); no app-level database encryption in v1 (D-07).
- FR-041: Desktop uses SSE on the existing axum router with a 30-second polling fallback. On reconnect, replay eligible outbox writes oldest-first using idempotent REST mutations, preserve local draft work on conflict or failure, and refresh authorized issued records for offline viewing. Connectivity never triggers signing. An issue request uses the acknowledged draft revision; if its response is lost, fetch or retry the same request rather than issue locally or allocate another number.
- FR-042: Authorized server-backed prescriptions remain in the desktop cache for the configured window (`clinics.retention_days`, default 30); older records require reconnecting and are not deleted from the server by cache eviction. Never evict a local-only draft or a draft with unacknowledged changes or conflicts.
- FR-043: Show connection, syncing, pending changes, and sync errors separately from lifecycle. Unacknowledged or conflicted drafts cannot be issued until synced and resolved. Show the online requirement before issuance, without number-reservation warnings or settings. `sync_locked` and `SINCRONIZACIÓN BLOQUEADA` belong to v1.1 (§5.7).

### 5.6 Public verification
- FR-050: The public endpoint maps an opaque code to status (valid / voided / superseded / not found), doctor, date, and prescription number; no PHI. Drafts have no code or public verification record. Apply per-IP rate limits and audit without storing raw IPs beyond what the law allows.

### 5.7 Subscription, trial and payments (v1.1 — not in v1)

**Scope: v1.1.** v1 is a free beta without billing tables, gates, jobs, or UI (D-04). FR-060–FR-070 are deferred; the billing design must not assume desktop issuance can happen offline.

**Plans (USD, prices shown include IVA 15%):**

| Plan | Price | Billing | Entitlement |
|---|---|---|---|
| Free trial | $0 | 3 calendar months from clinic creation; one trial per clinic | Full online sync; server keeps the trial-period data; branding assets + 1 library image |
| Free (post-trial) | $0 | — | No online sync; app otherwise unaffected; server access limited to the original first 3 months; branding + 1 retained library image render; no uploads; 0 after cancellation |
| Monthly | $5.00 / month | First payment via PayPhone button; renewals charged with the stored `cardToken` | Online sync while active; unlimited server retention; 5-image library |
| Yearly | $50.00 / year (2 months free) | First payment via PayPhone button; renewals charged with the stored `cardToken` | Same as monthly, including the 5-image library; billed annually |

- **Billing unit is the clinic (tenant).** One subscription per clinic; the Administrator is the payer, their card becomes the stored payment method, and all members inherit the entitlement. Prices are tax-inclusive and the IVA rate lives in `tax_rates` (15% seeded): at 15%, $5.00 = $4.35 net + $0.65 IVA; $50.00 = $43.48 net + $6.52 IVA. The split is computed at checkout and snapshotted per transaction.
- **Trial:** starts when the clinic is created and ends after 3 calendar months. During the trial all online features work and the clinic can upload one library image (FR-080); branding assets remain available. On expiry without an active plan the clinic enters `locked` (online sync disabled, one image retained for rendering).
- **Preserve local clinical work and public verification.** Authorized desktop draft editing, draft preview/print, cached issued history, and verification of already-issued prescriptions remain available as applicable. Sync, new server writes, and library uploads beyond the free image have separate entitlement rules. Branding renders until cancellation; from `past_due` only one library image renders.
- **Web is online-only:** under the deferred lock design, web is read-only over retained data and desktop keeps eligible local draft work and cached history. New issuance always requires the server; the v1.1 entitlement treatment of issuance must be resolved before billing ships (O-10). v1 has no such gate.
- **Free-tier server retention:** the first 3 months of the clinic's data (`clinics.server_retention_until`) stay on the server. Data created afterwards survives the 30-day export grace and becomes eligible for trimming (FR-069, only when the job is enabled). Local rows with no server copy are never evicted by the 30-day cache rule (FR-042).
- **Renewal and dunning:** a renewal is a server-initiated tokenized charge (`POST /api/transaction/web`) using the stored `ctoken`. A declined charge gets a 7-day `past_due` grace with sync, retries on days 0, +2, and +4, then `locked`. After a lapse, server data beyond the free window is kept for a 30-day export grace (`data_grace_ends_at`) before trimming; the first 3 months are never deleted and legal sign-off remains a production prerequisite (§9).
- **Plan changes:** monthly ↔ yearly at period end; no proration. The user's cancellation takes effect at period end (`cancel_at_period_end`), and sync continues until then. `canceled` is the terminal state for an immediate/support termination: it behaves like `locked` for sync entitlement and deletes image assets.
- **Provider: PayPhone Tokenization** (`https://docs.payphone.app/tokenizacion`). The first payment goes through the PayPhone payment button/box with a Visa or Mastercard; PayPhone returns `ctoken` (card token) plus cardholder data to the response URL. Renewals are server-initiated charges to `POST https://pay.payphonetodoesposible.com/api/transaction/web` using the stored `ctoken`, the AES-256-CBC-encrypted `cardHolder`, `documentId`, `phoneNumber`, `email`, `amount`, `clientTransactionId`, `currency=USD`, `storeId`, and the required `order` (`billTo` + `lineItems`). PayPhone states that tokenization is **not** an automatic recurring system — the app owns the per-period schedule. Only Visa and Mastercard are eligible; explicit cardholder consent is required before storing a token; tokenization must be authorized by PayPhone, which retains 10% of tokenized balances for 6 months.

- FR-060: Plan catalog is fixed in seed data: `monthly` = 500 cents, `yearly` = 5000 cents, both USD and tax-inclusive; `interval_months` 1 and 12. Plans store only the tax-inclusive amount; the IVA rate comes from the effective-dated `tax_rates` table (15% seeded).
- FR-061: A subscription row is created for every clinic with `trialing` status and `trial_ends_at` = clinic creation + 3 months. Retention boundaries stay on `clinics` (`server_retention_until`, `data_grace_ends_at`). Users cannot reset the trial.
- FR-062: Enforce sync entitlement server-side: `trialing`, `active`, and `past_due` allow sync; `locked` and `canceled` return `402 sync_locked` with the upgrade URL. Reads of retained data, auth and public verification remain allowed. Online issuance under deferred billing is a separate product decision (O-10).
- FR-063: Checkout (first charge): the server creates a `payment_transactions` row (UUID v7 `id` used as `clientTransactionId`), computes the tax-inclusive split from the effective `tax_rates` row, and redirects the Administrator to the PayPhone payment button/box with the plan amount, an `intermed.ec <plan> — <clinic>` reference (never patient data), and an absolute HTTPS `responseUrl`. The Administrator pays with Visa or Mastercard and consents to token storage before leaving the app. PayPhone returns `id`, `clientTransactionID`, and `ctoken` to the response URL; the server confirms the transaction, stores the token (FR-071), and activates the plan. `PAYPHONE_TOKEN`, `PAYPHONE_STORE_ID`, and `PAYPHONE_CODING_PASSWORD` stay server-side.
- FR-064: Resolution: the `responseUrl` returns `id`, `clientTransactionID`, and `ctoken`; the server treats it as a hint and confirms the charge with PayPhone before changing entitlement, and a 60-second polling job covers a missing redirect. Tokenized renewals are confirmed from the `POST /api/transaction/web` response (`statusCode` `2` canceled, `3` approved, plus `status`, `transactionId`, `authorizationCode`). Replays are idempotent keyed by `payment_events.event_hash` and transaction status.
- FR-065: An approved payment activates/extends the subscription: during the trial the paid period starts at `trial_ends_at` (the remaining trial is not wasted); an early renewal starts at `current_period_end`; a lapsed/locked subscription starts now. Canceled/failed attempts are recorded and follow dunning. Duplicate callbacks and replayed polls are no-ops keyed by `payment_events.event_hash` and transaction status.
- FR-066: An erroneous approved charge is reversed through API Reverse the same day (PayPhone limit 23:59); later refunds are manual and audited. Cancelling a subscription revokes the stored `ctoken` (status `revoked`) and starts no further charges. Both paths set `payment_transactions.status='reversed'` and write `audit_log`.
- FR-067: Administrator billing page: current status, trial end, next charge, plan selection, saved card token status, consent record, last transactions, and cancel/reactivate. It must state that only Visa and Mastercard are eligible.
- FR-068: All billing transitions (checkout, approval, failure, lock, cancel, reverse, trim) are written to `audit_log`; raw provider payloads go to `payment_events`, never to logs with PHI.
- FR-069: Retention trimming runs by default in v1 (D-12): after `data_grace_ends_at` it trims server rows created after `server_retention_until`, never touching the first 3 months, with an export offered first. In v1.1 the same job is restricted to `locked`/`canceled` clinics and keys off `clinics.server_retention_until`. It deletes children before parents and never removes a row still referenced by a retained record; no encrypted archive is kept, and counsel sign-off remains a production prerequisite.
- FR-070: Billing failures never destroy local data: the outbox is not evicted, and the desktop shows `SINCRONIZACIÓN BLOQUEADA — renueva para sincronizar` with offline PDF/print still available.
- FR-071: Token storage: only after explicit consent, store the PayPhone `ctoken`, the returned cardholder data (`email`, `phoneNumber`, `document`, name encrypted AES-256-CBC without IV with `PAYPHONE_CODING_PASSWORD`), and `consented_at` in `payment_methods`. Never store PAN, CVV, or full card numbers; at most one active token per clinic; revoke on cancellation.
- FR-072: Renewals: the scheduler charges the stored token with `POST https://pay.payphonetodoesposible.com/api/transaction/web` (Bearer `PAYPHONE_TOKEN`) with `cardToken`, `cardHolder`, `documentId`, `phoneNumber`, `email`, `amount`, `amountWithoutTax`, `tax`, `clientTransactionId`, `currency=USD`, `storeId`, `optionalParameter`, and the required `order` (`billTo` + `lineItems`). `amount = amountWithoutTax + amountWithTax + tax + service + tip`; at 15%, monthly is `amount=500`, `amountWithoutTax=435`, `tax=65`; yearly is `amount=5000`, `amountWithoutTax=4348`, `tax=652`.

### 5.8 Images (1 in v1; state-based in v1.1)

Images in this section are template/branding content, not clinical attachments. Patient photos and signature/stamp images are out of scope; the doctor signs the printed prescription on paper.

- FR-080: **v1 quota is flat: 1 library image per clinic**, at most **10 MB (10,485,760 bytes; 10 MiB)** in private object storage. The clinic logo does not count (FR-084). Uploads are online-only and are never queued. Cached images support template previews and cached issued records; offline prescription drafts use text-only placeholders (FR-033). An upload over quota returns `409 image_quota_exceeded`. v1.1 replaces this with the state-based quota (5 `active`/`past_due`, 1 `trialing`/`locked`, 0 `canceled`, `402 image_upload_requires_plan`).
- FR-081: Accepted formats are JPEG and PNG. WebP and SVG are rejected. The server verifies magic bytes, decodes the image, strips EXIF/GPS metadata, enforces the 10 MB cap while streaming, and stores `content_type`, `size_bytes`, `sha256`, `width`, and `height`.
- FR-082: The quota counts non-deleted `assets.kind='image'` rows for the clinic: **1 in v1**, 5 `active`/`past_due`, 1 `trialing`/`locked`, 0 `canceled` in v1.1. The logo (`kind='logo'`) is excluded. Deleting an image frees the slot only when no published template version or retained prescription depends on it.
- FR-083: Objects live in a private MinIO bucket under `clinics/{clinic_id}/images/{asset_id}`. There are no public object URLs; reads use signed URLs valid for 15 minutes. Object keys contain no names, cédulas, or other PHI.
- FR-084: Branding assets are clinic/doctor **logos only** (`kind='logo'`). They use the same storage and validation but do **not** count against the library quota. A replacement becomes the clinic's only current logo without deleting prior logos protected by FR-085. Signatures and stamps are not stored at all: the doctor signs the printed paper (D-06). Logos render in every state until the clinic is `canceled` (v1.1).
- FR-085: **v1:** an image referenced by a published template version or a retained prescription cannot be deleted until those records are archived or removed; there is no cancellation state. **v1.1:** from `past_due`/`locked`, only the logo and one library image render and the rest show placeholders while online; `canceled` purges **every** object — library images and logos — and renders placeholders while published-version pins stay intact (D-05, an accepted limitation: re-downloaded historical PDFs are not visually identical). Upload and delete write `audit_log` rows (`asset_upload`, `asset_delete`) with metadata only.

## 6. Data model (SQLite)

Tables follow the standard `id`, `created_at`, `updated_at`, `created_by` shape except `clinic_members` and `template_version_assets` (composite primary keys), `rx_counters` (`clinic_id` primary key), `audit_log` (`at`, no `created_at`/`updated_at`), and `payment_events` (no `updated_at`/`created_by`); the auth module owns the identity schema (`users`, `sessions`) and `profiles.auth_user_id` links the app profile to the identity:

| Table | Key fields |
|---|---|
| `profiles` | `display_name`, `status`, `auth_user_id` (role lives only in `clinic_members`) |
| `devices` | `profile_id`, `name`, `platform`, `app_version`, `last_seen_at`, `revoked_at` |
| `doctors` | `profile_id`, `specialty`, `license_no`, `national_id`, `phone`, `email` (no signature/stamp image — D-06) |
| `clinics` | `name`, `address`, `phone`, `logo_asset_id`, `timezone`, `llm_url_template`, `retention_days=30`, `server_retention_until` (creation + 3 months), `data_grace_ends_at` (v1: creation + 30 days; v1.1: set at lock) |
| `assets` | `clinic_id`, `kind(logo, image)`, `object_key`, `content_type`, `size_bytes`, `sha256`, `width`, `height`, `status(pending, ready)`, `deleted_at` |
| `clinic_members` | `clinic_id`, `profile_id`, `role` |
| `patients` | `clinic_id`, `full_name`, `national_id`, `birth_date`, `sex`, `phone`, `notes` |
| `templates` | `owner_type(doctor, clinic)`, `owner_id`, `name`, `current_version_id`, `status` |
| `template_versions` | `template_id`, `version_no`, `doc_json` (form), `variables_spec`, `theme`, `status` |
| `template_version_assets` | `template_version_id`, `asset_id` (pins images to published versions) |
| `prescriptions` | `patient_id`, `doctor_id` (nullable on a draft), `clinic_id`, `template_version_id`, `status`, `rx_number` and `signed_at` (assigned by the server at issuance), `validity`, `diagnosis`, `instructions`, draft revision, immutable issuance snapshot, `voided_at`, `void_reason`, `client_id` (idempotency), `supersedes_id`, `synced_at`, `created_by` |
| `prescription_items` | `prescription_id`, `position`, `med_name`, `dose`, `route`, `frequency`, `duration`, `quantity`, `notes` |
| `verification_codes` | `prescription_id`, `code` (printed on the PDF; reprints reuse it), `code_hash`, `status`, `created_at` |
| `rx_counters` | `clinic_id`, `last_rx_number` (highest number committed at issuance) |
| `tax_rates` (v1.1) | `name`, `rate_bps`, `effective_from` |
| `plans` (v1.1) | `code(monthly, yearly)`, `amount_cents` (tax-inclusive), `currency`, `interval_months`, `active` |
| `payment_methods` (v1.1) | `clinic_id`, `provider`, `card_token`, `card_holder_enc` (AES-256-CBC), `holder_email`, `holder_phone`, `holder_document`, `status(active, revoked)`, `consented_at` |
| `billing_accounts` (v1.1) | `clinic_id`, `legal_name`, `tax_id`, `email`, `phone_number`, `country_code` |
| `subscriptions` (v1.1) | `clinic_id`, `plan_code`, `status`, `trial_ends_at`, `current_period_start/end`, `next_charge_at`, `grace_ends_at`, `cancel_at_period_end` |
| `payment_transactions` (v1.1) | `clinic_id`, `subscription_id`, `payment_method_id`, `plan_code`, `provider`, `provider_transaction_id`, `authorization_code`, `amount_cents`, `net_cents`, `tax_cents`, `tax_rate_bps`, `status`, `status_code`, `phone_number`, `period_start/end`, `requested_at`, `resolved_at` |
| `payment_events` (v1.1) | `event_hash` (idempotency), `transaction_id`, `payload_json`, `processed_at` |
| `audit_log` | `actor_id`, `action`, `entity`, `entity_id`, `metadata_json`, `at` |

`sessions.device_id` (nullable, auth-owned) links a session to `devices`; revoking a device invalidates its sessions.

The existing v1 design creates every table above except the seven marked (v1.1). Retention dates stay on `clinics` so the 3-month server rule exists without a subscription row (D-09). Planned registration, memberships, patient consent and template approval require additive model changes described in `database-design.md`; this table is not a claim those changes have shipped.

**Mutations (authorized service functions):** `register_user`, `create_clinic`, `set_member_role`, `remove_member`, `update_profile`, `update_doctor`, `register_device`, `revoke_device`, `create_patient`, `update_patient`, `soft_delete_patient`, `create_template`, `create_template_version`, `publish_template_version`, `archive_template`, `create_prescription` (draft), `update_prescription`, `upsert_prescription_item`, `sign_prescription`, `void_prescription`, `supersede_prescription`, `upload_asset`, `delete_asset`. Issuance owns number and verification-code creation; PDF rendering and local cache eviction do not mutate issued content. Billing mutations remain v1.1 (§5.7).

**Reads:** queries scoped by `clinic_id`/`doctor_id`/`patient_id` with role filters; PHI only flows to authorized roles. Sensitive-read audit: log access to patients/prescriptions (who/when/what) — a healthcare traceability requirement. Billing reads (v1.1) expose plan/status/transaction metadata only, never PHI. Image reads expose asset metadata and short-lived signed URLs only; object keys carry no PHI.

## 7. Technical architecture

| Layer | Decision |
|---|---|
| Client | Dioxus 0.7.1, single codebase for web + desktop (features `web` / `desktop`). Existing v1 routes include `/`, `/login`, `/dashboard`, `/patients*`, `/prescriptions*` (incl. `:id/preview`), `/templates*`, `/settings*`, `/audit`, `/verify/:code`; `/settings/billing` is reserved for v1.1. Registration, practice selection and the limited patient portal are planned, not shipped; see `sitemap.md` for target routes and guards. |
| State | Signals/context for session, role, and sync status. Load authorized server data over `/api/*`; use desktop cache only for supported offline work and history. |
| Text entry | Forms and inputs only (plain Dioxus form controls shared by web, macOS, and Windows, online and offline — single-line inputs, multi-line textareas, selects, check controls; plain-text values only, no WYSIWYG, no rich text, D-21): letterhead/body/footer fields, variable insertion, image slots, medication rows; the form emits schema-checked structured JSON persisted as `doc_json`; raw HTML is never persisted or rendered. |
| PDF | `printpdf` 0.12 renders the PDF in Rust from the pinned `doc_json` layout model: A4 page ops, embedded TTF fonts, JPEG/PNG images, and the QR generated by `qrcode-generator` 6.1.2 and embedded as PNG. One shared renderer module in the server binary (`GET /api/prescriptions/:id/pdf`) and the desktop binary (local, offline). The A4 preview is the browser projection of the same model; no Chromium and no `from_html` (D-01). |
| Backend | Single fullstack process (axum + Dioxus serve) with embedded SQLite via Diesel (`app.db` locally; `/data/app.db` in the `persona-data` volume under Docker). App-owned identity (Argon2 passwords, hashed opaque sessions) mounted same-origin at `/api/auth/*` with `users`/`sessions` tables. Encrypted daily backups of the SQLite file ship in-process (spec 13-M); Caddy/Nginx TLS termination remains an external prerequisite. |
| Billing (v1.1) | Not implemented in v1. Provider: **PayPhone Tokenization** (`https://docs.payphone.app/tokenizacion`). First charge via the PayPhone payment button/box (Visa/Mastercard) returns `ctoken`; renewals `POST https://pay.payphonetodoesposible.com/api/transaction/web` with Bearer `PAYPHONE_TOKEN`, `storeId`, `cardToken`, AES-256-CBC `cardHolder` (`PAYPHONE_CODING_PASSWORD`), and the required `order`. Amounts in integer cents from `plans`; IVA split from `tax_rates`, snapshotted per transaction. No PAN/CVV; tokenization requires PayPhone authorization and a 10%/6-month balance hold. |
| Jobs | In-process scheduler in the single fullstack node: expired-session purge, stale/pending asset cleanup, and retention trimming after `data_grace_ends_at` (on in v1, D-12). v1.1 adds trial expiry, renewal requests, payment polling, and dunning. Jobs are idempotent and restart-safe (state lives in SQLite). |
| Sync | Desktop read cache for authorized issued records; durable outbox for eligible offline writes such as draft edits. SSE and 30-second polling fallback use the existing axum router. Web remains online-only. There is no entitlement gate in v1. |
| Assets | Private MinIO bucket for template images. v1 quota: 1 image per clinic, 10 MB; the logo uses the same store but does not consume the quota, and no signature/stamp assets exist (D-06). Uploads are server-validated (JPEG/PNG only; WebP/SVG rejected; EXIF stripped), quota-checked, and served via 15-minute signed URLs. v1.1 raises the quota by state (5 `active`/`past_due`, 1 `trialing`/`locked`, 0 `canceled`) and renders placeholders when lapsed. |
| Distribution | Signed, notarized macOS DMG and signed Windows MSI at final distribution (M5). In-app auto-update uses a signed manifest, staged rollout, and rollback to the previous version (D-08). Android enrollment and key setup do not add a native Android app to v1. |
| LLM link | `clinics.llm_url_template`, e.g. `https://chat.openai.com/?q={med}` — filled only with `med_name`, explicit user click. |

> SQLite does not sync by itself. The desktop persists drafts and replays eligible edits idempotently; server-issued records are downloaded to the read cache. Issuance, draft revision conflicts, and `printpdf` layout fidelity are separate risks (§13).

## 8. Non-functional requirements

- **Ecuador locale/format:** 100% `es-EC` UI; `DD-MM-AAAA` dates in filenames and UI (`es-EC`), 24-hour time; clinical records carry no currency. Billing (v1.1) is USD (ISO 4217) displayed `es-EC`. The 10-digit cédula is the preferred identifier.
- **Performance:** create/edit a prescription < 2 s on the national network; A4 preview < 3 s; `printpdf` render < 1 s locally or < 2 s server-side. Viewing recent cached history does not require a network response.
- **Availability:** SQLite on a Docker host (restart policies, healthchecks); RPO ≤ 24 h, RTO ≤ 4 h in v1 (no critical medical SLA). In v1.1 a PayPhone outage delays payment processing; issuance entitlement is a separate decision (O-10).
- **Accessibility:** AA contrast, keyboard navigation in the forms and PDF viewer, visible focus.
- **Compatibility:** macOS 13+, Windows 10/11 (WebView2), recent Chromium browsers (Chrome/Edge). PDF output requires no browser print path: `printpdf` produces the file on both targets; printing uses the OS viewer on desktop. Standard A4 printers; warn when the selected paper is not A4. Auto-update requires a verified signed manifest and keeps the previous version for rollback.
- **Traceability:** audit log retained for 5 years, append-only; no purge before the window.

## 9. Security, privacy and compliance (Ecuador)

- **Reference framework:** Ley Orgánica de Protección de Datos Personales (2021) and its regulations, MSP/ACESS rules on clinical records. **Required action:** local legal review before production — this PRD is not a substitute for legal advice (e.g. retention periods, consent criteria, legitimacy of public verification).
- Minimization: PHI (patient, diagnosis, medications) never travels to an external LLM, into a QR, or into URLs. URLs use only an opaque `code`; never names/cédulas.
- Encryption: TLS 1.2+ in transit; at-rest encryption on disk/Docker volumes. The desktop cache relies on OS disk encryption (FileVault/BitLocker) as a deployment prerequisite — there is no app-level database encryption in v1 (D-07), so shared or unencrypted machines are unsupported.
- Access: shipped doctor/administrator access requires MFA (M3); sessions expire and devices are registered and revocable (`devices` + `sessions.device_id`, desktop and web). The approved target supersedes mandatory role-based MFA: password-only unless a factor is enabled, optional enrollment after login and a fresh challenge for each login with an enabled factor (§4.1). Offline clients cannot learn remote MFA changes until reconnecting.
- ARCO rights (access/rectification/cancellation/opposition): search, export, and deletion of patients through an audited flow; logical deletion on the server (hard delete only when no retention obligation applies).
- PHI in PDFs: generated PDFs are the doctor's responsibility (shared devices → warning + auto-cleanup on desktop after print). The app stores no PDF bytes on the server; regeneration is from the immutable document.
- **Images:** uploads are template/branding content, not patient photos, and no signature/stamp images exist (D-06). JPEG/PNG only (WebP and SVG rejected); magic-byte validation, decode limits, EXIF/GPS stripping, 10 MB cap; v1 quota is 1 library image per clinic (logo excluded); private MinIO bucket with 15-minute signed URLs and no PHI in object keys. v1.1 adds the state-based quota and the `past_due`/`canceled` placeholder behavior; `canceled` purges every object, so re-downloaded historical PDFs are not visually identical (D-05).
- **Payment data (v1.1):** the app never receives or stores PAN, CVV, or full card numbers; PayPhone handles the instrument. Store the card token (`ctoken`), the cardholder data returned by PayPhone (email, phone, document, AES-encrypted name), transaction ids, status, and amounts. Treat the token as a bearer secret, record explicit consent before storage, and revoke it on cancellation.
- **Payment credentials (v1.1):** `PAYPHONE_TOKEN`, `PAYPHONE_STORE_ID`, and `PAYPHONE_CODING_PASSWORD` (the AES key used for `cardHolder`) live only in server-side env/secret storage, never shipped to the client; rotate on compromise. All PayPhone calls use HTTPS.
- **Callback integrity (v1.1):** the `responseUrl` and tokenized-charge responses are untrusted input; `clientTransactionId` is an opaque UUID and the server confirms every notification with PayPhone before changing entitlement. Replays are idempotent (`payment_events.event_hash`).
- **Server retention vs. health-record law (D-12):** every clinic keeps a 3-month server window (`server_retention_until` = creation + 3 months; v1 sets `data_grace_ends_at` = that instant + 30 days); at month 3 an export is offered, then data created beyond the window is trimmed after the grace. v1.1 sets `data_grace_ends_at` at lock time and clears it while the clinic is active. Enforcement is on in v1 (D-12): the trim job runs by default, so a free-beta clinic loses server records older than ~4 months unless it exports them. In v1.1, trimming applies only to `locked`/`canceled` clinics (FR-069); `active`/`trialing` retain indefinitely. Counsel sign-off on prescription retention remains a production prerequisite, and no encrypted archive is kept in v1 — add one before production if mandatory retention is confirmed.
- **Trial abuse (v1.1):** one trial per clinic, tied to clinic creation; monitor duplicate tax ids/phones and manual resets. This is a commercial control, not a security boundary.
- **Offline draft copies:** no issued number, verification code, or real branding assets appear in the draft preview/print. Mark it `BORRADOR — NO EMITIDO`. Keep local draft data private under the same authorization and retention protections as other clinical data.
- **Auto-update:** desktop updates ship only from our signed manifest over HTTPS; the signing key is server-side, the client verifies signature and version before applying, and the previous version is retained for rollback. An update never carries clinical data.

## 10. Success metrics

- End-to-end issue time < 60 s (90th percentile).
- % of pending desktop draft changes acknowledged within 5 s after reconnect.
- % of issued PDFs successfully verified on first scan > 98%.
- Adoption: ≥ 5 active doctors/week within 3 months; > 80% of active doctors create a personal template.
- ≥ 98% of first issued PDF renders produce a usable A4 document with a readable QR. Retrying an issue request must not create an extra prescription or number.
- v1.1 metrics (deferred): trial → paid conversion ≥ 25%; involuntary churn < 5%; recovery within the grace ≥ 60%.

## 11. v1 roadmap

- **M0 (foundation):** auth + roles, patient CRUD, SQLite service layer, Docker Compose deployment.
- **M1 (forms + PDF):** templates + forms and inputs + variables + A4 preview + `printpdf` A4 renderer + filename + QR + logo/one-image upload.
- **M2 (desktop continuity):** authorized offline drafts, draft sync/conflict handling, offline viewing of synced issued prescriptions, 30-day cache retention, and on-demand regeneration. Online-only issuance and text-only offline draft previews/prints are tracked by 68-BP.
- **M3 (hardening):** audit, MFA, encrypted backups, credential-free auto-update channel verification with test-only keys (D-08), QA with real A4 printers. Device registration/revocation and verification rate limiting land earlier (specs 04-D and 09-I).
- **M4 (beta readiness):** retention/export job (on in v1, D-12), session purge, orphan cleanup, runbook, beta telemetry, and controlled testing without publisher credentials.
- **M5 (final distribution):** only after the approved pre-release specs pass, the release owner enrolls in Apple Developer Program, Google Play Console and Microsoft Partner Center, provisions platform signing material and the production update-manifest key, and verifies signed desktop packaging, staged apply and rollback under [79-CA](../specs/79-CA-final-distribution-and-signing.md). No public desktop distribution before this gate; no native Android build or store submission is implied.

The numbered specs' `Depends on` headers govern execution order. Add any new pre-release work to the M5 dependency graph before starting distribution.

**v1.1 (billing, deferred):** `plans`/`tax_rates`/`subscriptions`/`payment_methods`/`payment_transactions`, trial, PayPhone Tokenization (payment-button first charge, `ctoken` storage/consent, `/api/transaction/web` renewals, gated on PayPhone authorization), renewal/dunning scheduler, `can_sync` gate, image library (5/1 tiers), `/settings/billing`, state-based rendering rules.

The baseline v1 surfaces were delivered under specs 01-A–14-N. [Spec 68-BP](../specs/done/68-BP-online-first-prescriptions.md) replaces the earlier prescription workflow and records the cutover acceptance evidence. The remaining distribution proof stays in 79-CA, separate from pre-release acceptance.

## 12. Acceptance criteria (v1)

- [ ] A doctor issues online, including from an acknowledged desktop draft, and prints an A4 PDF with the pinned logo and a verifiable QR. Verify against 68-BP §3; prior release evidence is historical.
- [ ] Desktop drafts persist across restart, upload on reconnect without issuing, and preview/print offline with text placeholders and no QR or issue number. An authorized recent record issued online on another client syncs down and opens offline as issued. Verify against 68-BP §3.
- [ ] Concurrent issues receive unique sequential numbers per clinic. Validation failure, rollback and retry do not consume additional numbers. There is no reservation or reconciliation UI, API, or clinic setting. Verify against 68-BP §3.
- [ ] With the default 30-day window, expired server-backed records are evicted locally and regenerate from the immutable issuance snapshot after reconnect. Local-only drafts and unacknowledged edits survive. Verify against 68-BP §3; the prior eviction evidence is in `context/runbook.md` §8.
- [ ] The issued QR resolves to the authorized public result without patient data; an offline draft preview/print has no scannable QR or verification link. Verify against 68-BP §3.
- [x] Medication shows an LLM link with the drug name only. Evidence (2026-11-20, code + setting): `main.rs` `llm_explain_url` copies only the trimmed medication name into the clinic template (`clinics.llm_url_template`); no other prescription fields reach the link.
- [x] The print title follows `{Patient}-receta-{dd-mm-aaaa}-{Doctor}.pdf` in `es-EC`. Evidence (2026-11-20): `pdf-probe` (`rfc5987_filename` passed on `/api/prescriptions/:id/pdf` `Content-Disposition`).
- [x] Secretary cannot edit a signed prescription; nursing cannot sign one; everything is audited. Evidence (2026-11-20): `persona-probe --flow roles` + `--flow security` (`member_forbidden`, `audit_listed`, `audit_admin_only` passed); server guards `service.rs` `sign_prescription` (requires `Role::Doctor`) and `prescription_edit_allowed` (signed edits forbidden).
- [x] A clinic uploads one 10 MB image; a second upload and any file over 10 MB are rejected; the logo does not consume the slot; uploads are refused offline. Evidence (2026-11-20): `python3 .blocks/asset-probe.py --base http://127.0.0.1:8091` (`quota_exceeded`, `oversized_rejected`, `logo_upload`, `logo_excluded_from_quota` passed); offline refusal via the desktop asset gate.
- [x] An image referenced by a published template version or a retained prescription cannot be deleted. Evidence (2026-11-20): `asset-probe` (`template_publish_pins`, `pinned_delete_refused` passed).
- [x] Server retention enforces the 3-month window: export is offered at month 3, and trimming runs after the 30-day grace for data created beyond the window. Evidence (2026-11-20): `sqlite-schema-check` on the booted DB (`server_retention_until` = creation + 3 months, `data_grace_ends_at` = +30 days); export at `/settings/clinic`; trim verified in `specs/13-M-ops-and-release.md` §3 (objective 2).
- [ ] Desktop refuses a bad manifest signature without changing the running version; a valid staged update applies, and a failed launch restores the previous version. Local channel proof: 35-AI. Native end-to-end proof with production-signed installers: 79-CA; leave unchecked until that proof passes.

### Planned registration and access acceptance (not yet verified)

- [ ] Patient, solo-doctor and clinic registration work without first-account bootstrap or external verification; unverified identifiers do not block clinical access.
- [ ] A solo owner has doctor and practice-administration permissions; multiple memberships retain their separate roles, session selection and online switching. Offline work stays with its original practice and is reauthorized on reconnect.
- [ ] Only the intended account can accept a doctor invitation. A patient sees eligible issued prescriptions only after accepting a clinician-initiated link; demographic matches grant nothing, and drafts, staff APIs, sync and desktop caches are excluded.
- [ ] Password-only login works for accounts without an enabled factor; optional post-login enrollment preserves existing factors and every enabled-factor login requires a fresh challenge. Verify remote factor changes on reconnect, not while offline.
- [ ] Clinic review approves an immutable template version for use without altering prior versions or issued prescriptions. Preserve existing IDs, ownership, factors and history through the transition.
- [ ] Exercise these flows in browser and desktop with synthetic data, including offline/reconnect and accessible keyboard/focus states; no secrets or real PHI.

## 13. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| `printpdf` layout fidelity (programmatic page ops, no CSS engine) | preview ≠ issued PDF; page-break, overflow, or font defects reach the patient | one renderer module; golden A4 fixture diffed per PR; fix layout in the renderer, never with a second template; pin the crate version |
| `printpdf` HTML layout is experimental and the API moves | template-driven layout that silently changes after a dependency bump | never call `from_html`; explicit ops only; pin `printpdf` 0.12 and re-run the golden fixture on upgrade |
| PDF delivery UX | wrong or missing filename; a download that looks like a silent background write | generation only on user action; `Content-Disposition` filename (FR-032); *Print* opens the system viewer; measure first-attempt success ≥ 98% |
| Interrupted or concurrent issuance | client does not know whether the server committed; retries could duplicate issuance | single server transaction, clinic-scoped unique index, idempotent retry of the same issue, no local signing fallback (D-22) |
| Desktop auth transport | the client posts to absolute `http://127.0.0.1:8080` and `reqwest` has no cookie jar, so desktop sessions do not persist | REST under `/api/*` with a configurable origin + cookie jar + credentialed CORS (chosen — specs 02-B/04-D); blocking for M2 |
| Single-node SQLite concurrency | `SQLITE_BUSY` under the pool plus jobs | WAL, `busy_timeout`, retry policy for write transactions before M2 |
| Free-text medications | spelling/dose errors carry clinical risk | visible disclaimer + mandatory doctor verification; Phase 2 catalog |
| Self-hosted operations | backups, TLS, updates are our responsibility | runbook, encrypted daily file backup, RPO ≤ 24 h, RTO ≤ 4 h |
| 3-month server retention vs. clinical-record law | destroying records that must be kept, or keeping a window that contradicts the 5-year audit rule | export-before-trim; counsel sign-off before production; encrypted archive if mandatory retention is confirmed |
| Image cost/abuse | orphaned objects and decoder attacks | 1 × 10 MB cap in v1, magic-byte + decode limits, quota inside `BEGIN IMMEDIATE`, orphan cleanup, private bucket |
| Image privacy | EXIF/GPS or PHI in files | EXIF stripping, JPEG/PNG only, no PHI in object keys, 15-minute signed URLs |
| Auto-update supply chain | a rogue release could exfiltrate PHI | signed manifest, server-side key custody, staged rollout, rollback, previous version retained |
| Legal validity of PDF/QR | printed reprint may not satisfy MSP/ACESS expectations | doctor signs the printed paper; counsel review (§15 O-01) |
| Deferred billing (v1.1) | PayPhone tokenization requires prior authorization; 10% of tokenized balances is held 6 months; Visa/Mastercard only; token custody and consent; decline handling | apply for authorization before M4; store tokens as secrets with recorded consent; dunning on declines; the §5.7 design is retained |

## 14. Decision log

| ID | Date | Decision | Rationale | Consequence |
|---|---|---|---|---|
| D-01 | 2026-11-11 | Render A4 PDFs with `printpdf` in both server and desktop binaries, not via Chromium or a print-to-PDF dialog | One shared layout and renderer; offline desktop generation does not require WebView printing | The issued endpoint returns real PDF bytes with the documented filename. The desktop can hand those bytes to native PDF and print actions. |
| D-02 | 2026-11-11 | Superseded by D-22 | Historical numbering decision; not the current contract | See spec 07-G for implementation history |
| D-03 | 2026-11-11 | Historical shipped decision: one clinic per user; `clinic_members.role` is the only role authority | removed the clinic switcher and the `profiles.role` ambiguity from v1 | The single-clinic restriction is superseded for the planned multi-practice target in §4.1; membership role remains scoped to each practice. |
| D-04 | 2026-11-11 | Billing is deferred to v1.1; v1 is a free beta | billing must not block launch; the provider also requires authorization | no billing tables, gates, jobs, or UI in v1; §5.7 retained as the v1.1 design |
| D-05 | 2026-11-11 | On cancellation (v1.1) every object is purged and reprints render placeholders | simplest storage lifecycle, explicitly chosen | historical reprints lose logo/images; recorded limitation in FR-085 |
| D-06 | 2026-11-11 | No signature or stamp images; the doctor signs the printed paper | signatures are physical, not digital | `assets.kind` is `logo` or `image`; footer carries a printed signature line |
| D-07 | 2026-11-11 | Desktop cache relies on OS disk encryption (FileVault/BitLocker) | avoids SQLCipher build and key-recovery complexity | shared or unencrypted machines are unsupported; documented prerequisite |
| D-08 | 2026-11-11 | Auto-update ships in v1 | a desktop app without updates strands beta users on fixed bugs | Signed manifest verification in M3; production signing, staged apply, and rollback proof in M5. |
| D-09 | 2026-11-11 | Keep the 3-month server window + 30-day export grace | user decision, reconciled with the counsel prerequisite in §9 | retention dates live on `clinics`; enforcement decided in D-12 |
| D-10 | 2026-11-11 | One library image per clinic in v1 | free beta; the 5-image library arrives with billing | logo is excluded; v1.1 restores the state-based quota |
| D-11 | 2026-11-11 | Sync uses SSE from the existing axum router with a 30-second polling fallback | request/response HTTP cannot push and a second socket server is unwanted | one server process; polling covers proxies that break SSE |
| D-12 | 2026-11-11 | Free-beta retention is enforced: 3-month window + 30-day export grace, then trim | user decision (resolves O-09) | the trim job runs by default in v1; export is offered first; counsel sign-off still required before production |
| D-13 | 2026-11-11 | Public verification is opaque-code only; no second factor | user decision (resolves O-02) | FR-050 unchanged; the QR/typed code reveal the minimal record (doctor, date, number) |
| D-14 | 2026-11-11 | Subscription provider is PayPhone Tokenization (`ctoken` + `POST /api/transaction/web`), replacing API Sale's one-off-per-period model | card-on-file removes the per-period approval; PayPhone still requires authorization | requires merchant authorization + 10%/6-month balance hold; Visa/Mastercard only; the app schedules renewals |
| D-15 | 2026-11-11 | Store the verification `code` in plaintext beside `code_hash` | the code is printed and QR-encoded on every issued PDF, so it is public by design; a hash alone makes reprints unable to reproduce the issued QR | `verification_codes.code` is required; `code_hash` remains the lookup key; reprints reuse the stored code |
| D-16 | 2026-11-11 | A supersede creates a new row with its own `rx_number` and verification code | keeps numbering and codes unambiguous per issued document and preserves `uq_prescriptions_rx` | the replaced row keeps its number and becomes `superseded`; its code reports `superseded` |
| D-17 | 2026-11-11 | `prescriptions.doctor_id` may be NULL on a nursing draft | nursing cannot sign, so the doctor is unknown until signing; `created_by` already records the author | a table CHECK requires a doctor for any non-draft row; signing sets `doctor_id` and `signed_at` |
| D-18 | 2026-11-11 | The Administrator has read-only clinic-wide patient/prescription access | matches the sitemap and lets the clinic owner audit clinical activity without granting edit rights | Administrator never signs or edits clinical content; every read is audited |
| D-19 | 2026-11-11 | `clinics` is the only retention authority in v1 and v1.1 | removes the duplicated `subscriptions` deadlines that left the v1 trim job undefined | v1 sets `data_grace_ends_at` at clinic creation; v1.1 sets it at lock and clears it while active; subscriptions keeps billing dates only |
| D-20 | 2026-11-11 | Numbering-related device registration superseded by D-22 | Devices remain an authentication and revocation concern | No device setup specific to issuance |
| D-21 | 2026-11-12 | No rich-text editor: prescriptions and templates are edited with plain forms and inputs on web, macOS, and Windows, online and offline | the planned WYSIWYG editor (taino-edit) compiles only to wasm32 and cannot run in the native desktop binary; a native fallback would fork the UX the PRD promises to keep identical | taino-edit is removed from the stack; editing is form fields (single-line inputs, multi-line textareas, selects, check controls; plain-text values only) shared by all three targets and both connectivity states via `src/forms.rs`; the form emits `doc_json`; no rich text, no editor dependency, no contenteditable, ever |
| D-22 | 2026-12-04 | Issue online only; the server assigns the number and verification code. Desktop drafts sync and issued records remain viewable offline | No clinician manages numbering; no offline issuance or reconciliation | Draft-only offline output uses text placeholders. Development cutover does not require pre-change prescription compatibility (68-BP) |
| D-23 | 2026-12-08 | Approved target: independent patient, solo-doctor and clinic registration; multi-practice membership; optional MFA; limited patient portal | Replaces bootstrap, D-03's single-clinic limit, mandatory privileged MFA and the patient-app non-goal only for the requested portal | Planned, not shipped. Patient acceptance is required for clinician-initiated links; practice-bound offline work and existing identity, factors and history are preserved (§4.1). |

## 15. Open questions

| ID | Question | Owner | Blocks |
|---|---|---|---|
| O-01 | Ecuadorian counsel sign-off: prescription retention, legal validity of the PDF/QR, and acceptance of a printed signature applied after printing | Legal | Production (not M0–M2) |
| O-03 | Which desktop path prints a `printpdf`-rendered PDF file: open it in the default viewer or call a native print shell? | Engineering spike | M1 desktop print |
| O-05 | PayPhone tokenization authorization (application + review) and acceptance of the 10%/6-month balance hold | Business | v1.1 |
| O-07 | Backup retention window, encryption-key custody, and a tested restore drill | Ops + Security | M3 |
| O-08 | Production auto-update key custody, rotation, and rollback drill | Security | M5 only; 35-AI uses disposable test keys. |
| O-10 | When deferred billing restricts server writes, what is the entitlement policy for online issuance? v1 has no gate | Product | v1.1 billing only |

---
*Note: the repository already contains the Dioxus + router + fullstack base with working Diesel-backed authentication (sign-up/sign-in, `/login`, client-checked `/dashboard`) and a Docker Compose deployment — this PRD is implemented on top of it, not as a new project.*
