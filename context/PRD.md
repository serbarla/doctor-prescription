# intermed.ec — PRD: Clinical Prescription Generator

| Field | Value |
|---|---|
| Product | intermed.ec — prescription generator for doctors |
| Status | Draft v0.9 — online-first prescription workflow under [68-BP](../specs/done/68-BP-online-first-prescriptions.md) |
| Platforms | Online-first Desktop (macOS, Windows) and Web (Chromium); desktop supports offline drafts and viewing of synced records |
| Current stack | Dioxus 0.7.1 (`router`, `fullstack`) + axum 0.8 + Diesel 2.3 (`sqlite`, `r2d2`) + Argon2 0.6 + `printpdf` `=0.12.9` (PDF renderer, shipped) + `qrcode-generator` 6.1.2 — `persona-sanus/Cargo.toml` |
| Backend | Single-node SQLite + app-owned identity (Argon2 passwords, hashed opaque sessions), self-hosted with Docker Compose on our own infrastructure (`docker-compose.yml`) |
| Market | Ecuador — Spanish (`es-EC`), Ley Orgánica de Protección de Datos Personales + applicable health regulations (validate with legal counsel) |
| v1 pilot target | Paper-first ordinary outpatient prescriptions for verified doctors in private Ecuadorian practices and clinics; synthetic data only until the [regulatory release gate](../specs/84-CF-ecuador-prescription-context-alignment.md#how-we-demonstrate-compliance) passes. |
| Billing | **Deferred to v1.1.** v1 is a free beta with no payment provider and no entitlement gate; the v1.1 subscription uses **PayPhone Tokenization** (card-on-file, Visa/Mastercard) — §5.7, `https://docs.payphone.app/tokenizacion` |
| Storage | Image library: 1 image per clinic in v1 (free beta), 10 MB (10,485,760 bytes) each; the clinic logo is a separate branding asset and does not consume the slot. v1.1 raises the library to 5 with billing |
| Output | A4 PDF rendered in Rust by `printpdf` 0.12; the pilot PDF is prepared for physical signature and stamp, not electronically signed. Offline desktop drafts use text-only placeholders. |
| Text entry | Shared plain Dioxus inputs, textareas, selects and check controls via `src/forms.rs`; no rich text (D-21). Desktop reuses them for supported offline work. |

Public product identity is exactly `intermed.ec`; the project, crate, executable, and deployment service remain `persona-sanus`. Existing environment variables, cookies, storage keys, and local data paths retain their technical names so the rebrand does not migrate or discard data. Supplied product artwork follows `context/Design.md`; clinic and doctor logos remain separate and unchanged.

> **Status boundary (D-24):** The paper-first pilot requirements are approved, not implemented or legally signed off. Existing product behavior and historical test evidence are not a declaration of compliance. No real patient use until §9 and [84-CF](../specs/84-CF-ecuador-prescription-context-alignment.md) release evidence passes.

## 1. Problem and solution

Small/medium clinics in Ecuador produce prescriptions on paper, in Word, or from loose templates: inconsistent format, no synced history between consultation and front desk, no way to verify authenticity, and no simple way to keep a verified history available across devices.

**Solution:** doctors use their own templates, fill an A4 prescription form, and issue it online. The server assigns a number and verification code; the doctor signs the printed PDF. On desktop, users can continue authorized draft work and view recently synced issued prescriptions offline. Draft changes sync on reconnect without issuing anything. Server sync is free in v1; billing and its gates are deferred to v1.1 (§5.7). The v1 image library supports one 10 MB image per clinic, rising to five with billing.

## 2. Goals / non-goals

**v1 goals:**
- Issue a signable prescription in < 60 s from the consultation (template → patients/medications → PDF).
- Shared forms and document layout on desktop and web; web requires connectivity. Desktop can draft and read synced records without a network connection after authorized setup.
- Support completed paper prescriptions and retrievable signed copies. Public QR verification is disabled for the pilot target and is not evidence of signature or dispensability.
- Issuance always requires connectivity. Numbering is automatic and invisible until the server issues the prescription.
- Private image storage: one 10 MB image per clinic in v1, reusable in templates (five in v1.1).

**Non-goals v1:**
- No electronic prescribing or signing, controlled/special prescriptions, antimicrobials, magistral preparations, inpatient or emergency workflows, or pharmacy dispensing. No diagnosis support, interaction checking, full formulary, EHR, or clinical billing. The limited patient portal exists in the baseline but is not enabled for real-data pilot delivery pending §9 approval. Subscription billing remains v1.1 (§5.7).
- No Linux desktop in v1 (macOS + Windows only).

## 3. Users and roles

| Role | Access |
|---|---|
| **Administrator** | Users, roles, clinic settings, master templates, image library, access revocation, audit, read-only clinic-wide patient/prescription history. |
| **Platform administrator** | One installation-wide operator, separate from clinic and patient accounts. Browser-only dashboard showing the signed-in account and database availability; no clinical data or tenant actions. |
| **Doctor** | Create/edit own prescriptions and patients, create and version own templates, upload images for own templates, print/save PDFs, view own history. |
| **Nursing** | Create/edit patients, create prescription drafts, edit medication fields, cannot sign or publish. |
| **Secretary** | Manage patients, reprint/save issued prescriptions, cannot edit signed clinical content. |
| **Public verifier** | Existing synthetic workflow only for the pilot baseline. A public code can identify a recognized record; it does not establish authorship, signature, document integrity or dispensability. |

Permissions are enforced server-side against current membership in the active practice (§4.1). For real issuance, a Doctor role alone is insufficient: §4.2 adds prescriber verification and stronger authentication. The clinic designates its technical custodian and uses least-privilege access to records. An administrator, nurse or secretary does not acquire prescribing authority through staff membership. Existing template image permissions and quotas are unchanged; signatures and stamps are not reusable template assets.

### Prescription domain vocabulary

| Term | Meaning |
|---|---|
| Draft (`draft`) | Editable, unissued prescription. It may be local or server-backed; it has no issued number, issue timestamp, or verification code. |
| Issuance (`sign_prescription`) | Explicit online doctor action that freezes the clinical record and assigns the next practice number. A server issuance does not sign the paper or attest that it was signed. |
| Issued app record (`signed`) | Legacy state name for immutable issued content, not physical signature evidence. Voiding or replacing changes lifecycle status, not original content or number. |
| Signed paper and clinic copy | The prescriber physically completes the printed prescription and indications with signature and stamp. The clinic holds the signed copy under its approved custody procedure. |
| Unsigned reprint | Output regenerated from frozen issuance inputs. Not a signed original or a reproduction of a signature; distinct from retrieval of the retained signed copy. |
| Draft sync | Upload and acknowledgment of eligible draft changes. `pending_sync` and sync errors describe the desktop outbox, not prescription lifecycle. Sync does not issue a draft. |
| Offline draft copy | A desktop A4 preview or print marked `BORRADOR — NO EMITIDO`, with text-only QR, logo, and image placeholders. It is not a prescription issued by the app. |
| Cached issued record | An authorized, read-only desktop copy of a server-issued record, including voided or superseded records. A cached copy is not a new issuance. |

## 4. Main flows

1. **Prepare paper prescription (pilot target):** Verified doctor in the authorized practice → complete required fields → review → issue online for printing → physically sign and stamp the prescription and indications → deliver completed paper and retain the clinic copy (§4.2).
2. **Prepare a draft (offline, desktop):** Create or edit the draft using available authorized local data. Preview or print a copy marked `BORRADOR — NO EMITIDO`; it has text-only QR, logo, and image placeholders. On reconnect, sync the draft and resolve any revision conflict; the doctor reviews the acknowledged draft and explicitly issues it online. A transport failure never falls back to local issuance.
3. **Personal template:** Doctor uploads a logo → fills in the letterhead/footer fields → saves template → insertable variables (`{{patient.name}}`, `{{doctor.name}}`, `{{date}}`, `{{prescription.number}}`) → A4 preview → publish (new immutable version). No signature or stamp images (D-06).
4. **Public lookup:** Existing synthetic behavior only; no QR or public lookup for pilot prescriptions. See FR-050.
5. **View and reprint history:** Open the issued record or generate a clearly identified unsigned reprint; retrieve the signed clinic copy separately through the archive procedure. Authorized desktop cache reads remain distinct from custody (FR-042).
6. **Explain medication:** The existing contextual external link is excluded from real-data pilot workflows (FR-012).
7. **Subscribe / renew (v1.1, not in v1):** Administrator opens *Settings → Subscription* → sees trial/status → picks $5 monthly or $50 yearly → gives explicit consent to store a card token → is redirected to the PayPhone payment button/box → pays with Visa or Mastercard → PayPhone returns the `ctoken` (card token) and cardholder data to the response URL → the server confirms the charge, stores the token, and activates the plan. Later periods are charged server-side with the stored `ctoken` — no per-period approval. The full design is retained in §5.7 and ships in v1.1.
8. **Upload images:** Administrator or Doctor opens *Clinic settings* or a template → uploads one library image (10 MB; logo is separate) → server validates the format, strips metadata, checks the quota, and stores the object in the private MinIO bucket → inserts the image into a template → publishing pins it to that immutable version. Upload is online-only. The five-image, state-based behavior belongs to v1.1 (§5.8).

9. **Activate platform administration:** The deployment host operator issues a 15-minute code. The platform administrator submits it at `/admin/setup` and enrolls a password and authenticator. Then they sign in separately at `/admin/login`. A clinic signup never grants platform authority.

### 4.1 Implemented registration and access baseline

[78-BZ](../specs/done/78-BZ-registration-end-to-end.md) records synthetic browser and macOS evidence for registration, practice switching, invitations, optional MFA, patient access and exact-version template approval. This supersedes earlier bootstrap, one-clinic and mandatory role-based enrollment descriptions. It does not verify professional, representative or patient identity or authorize real-data pilot access.

- Patients, solo doctors and clinics can register without first-account bootstrap. Self-declared details are not proof. The pilot target allows onboarding and authorized draft preparation without self-declaration granting real issuance; the independent prescriber gate is in §4.2.
- A solo doctor has both doctor and owner/administrator capabilities in their own practice, without granting other administrators clinical signing or editing rights. An account may hold memberships with different roles in multiple practices. A session selects one active practice; server authorization uses that practice and its current membership for every staff operation. Switching practices requires connectivity. Offline work, caches and pending writes remain bound to their originating practice and cannot be replayed or viewed as another practice's work; reconnect rechecks authorization before replay.
- Clinic doctor invitations are bound to the intended account and require that account's explicit acceptance; an invitation alone grants no membership. Do not treat a matching email, cédula or other demographic detail as proof of identity or authorization.
- A clinician initiates a link between a clinic patient record and a patient account; the patient must explicitly accept it before any portal access. Demographic matches alone never grant access. The portal exposes only the accepted patient's eligible issued prescription records, including their lifecycle status, not drafts, staff APIs, sync or desktop caches. Access is server-authorized and independent of public QR verification.
- Password-only sessions are permitted for any role unless that account has enabled a factor. MFA enrollment is optional after login; every new login for an enabled factor requires a fresh challenge before a full session, regardless of role. Preserve enrolled factors and recovery protections. Offline use relies only on previously authorized local state: remote MFA changes cannot be learned while disconnected and are enforced upon reconnection.
- For clinic work, a doctor submits a template version for clinic approval; only the clinic-approved immutable version is available for that clinic's use. Review and approval do not rewrite previously published versions or issued prescription snapshots; solo owners can manage their own practice templates.

### 4.2 Approved paper-first pilot contract (not implemented)

- **Authority:** Verify the doctor's identity, ACESS registration, professional scope and current authority in the issuing practice before real issuance or correction. Use documented manual verification for the pilot; a role, invitation, attested profile field or portal link is not proof. Require stronger authentication for issuance and privileged clinical access as a product safeguard; §9 owns privacy and access review.
- **Issue and correction:** Enforce FR-010–011 and FR-034 at the server, before allocating a number. Clinical data, issuer and practice authorization must match the reviewed draft. Do not acknowledge away required fields or unsupported medications. Retain online-only issuance, idempotent retries, immutable snapshots, and the original number and content on void/replacement.
- **Paper and archive:** Print both mandatory blocks for physical completion. Deliver the completed prescription and patient indications, record handoff through the clinic's approved procedure, and retain the signed clinic copy. During an outage, use the clinic's independent physical stock and accountable series; reconcile its register without backdating, reusing numbers or turning offline app drafts into issued documents. The custodian keeps provision, loss/alteration and void records and follows the agreed notification and disposal procedure.

## 5. Functional requirements

### 5.1 Patients
- FR-001: Patient CRUD (names, cédula, age/birth date, sex, phone, notes). Search by name and cédula.
- FR-002: Deduplication by cédula; warn on likely duplicate creation.
- FR-003: Staff access is purpose-limited and practice-scoped. The existing limited portal requires an accepted link (§4.1); real-data pilot portal access is disabled pending identity/representative proofing, risk-based authentication and delivery approval (§9).

### 5.2 Prescription
- FR-010: The issued document requires sequential number, issuing city, prescription date `DD/MM/AAAA`, the issuing establishment or prescriber's full name as applicable, dispensing validity, patient full name, age on that date (years and months below five), CIE diagnosis in the locally confirmed edition and explicit allergy history. The clinician can affirm no known allergies; a blank or unknown history is not that affirmation. Require warning signs and non-pharmacological advice. An explicit clinician-selected “none” for advice is allowed only where the approved clinical workflow permits it. Never default clinical information. The outpatient maximum of three days from prescription date governs dispensing, not treatment duration, lifecycle status or archive lifetime. Confirm the local civil-time cutoff before implementation.
- FR-011: For each medicine, require DCI first without acronyms/abbreviations, pharmaceutical form, strength/concentration, route, quantity in digits and words, dose/posology, frequency and duration. Use a reviewed medication allowlist and fail closed for controlled, antimicrobial, unclassified or otherwise unsupported entries. No automated prescribing.
- FR-012: Disable contextual external LLM links for the real-data pilot. Any later use requires review of purpose, disclosure, free-text content and browser metadata.
- FR-013: Lifecycle remains `draft → signed → superseded/voided` on the server. `signed` is not legal signature evidence. Void requires a reason and audit. Corrections issue a new number and preserve the original content and archive evidence.
- FR-014: For initial issuance and corrections, reject unauthorized prescribers/practices, stale drafts, missing or inconsistent required data, out-of-scope medicines and layouts that cannot render the mandatory content legibly before assigning the number. Freeze issuance inputs and audit in one server transaction. The practice/number pair is unique; retries return the original commit; denied, rolled-back and draft requests consume no numbers. App numbers are never recycled or allocated offline. Confirm the separate paper contingency series with the custodian.

### 5.3 Templates and form-based editing
- FR-020: Templates control layout and branding, not presence, content or legibility of mandatory prescription and indications blocks (FR-010–011, FR-034). Standard, private and clinic-approved layouts follow the same requirement. Published versions pin their assets; no reusable signature or stamp images (D-06).
- FR-021: Forms and inputs only (plain Dioxus form controls shared by web, macOS, and Windows, online and offline — single-line inputs, multi-line textareas, selects, check controls; plain-text values only, no formatting, no WYSIWYG editor, no rich text, D-21): letterhead fields (logo, doctor/clinic details, colors), body text, footer fields, variable insertion, image slots, and medication rows. The form emits schema-checked structured JSON persisted as `doc_json` (never raw HTML).
- FR-022: True-scale A4 preview: 210×297 mm, configurable margins, page breaks, repeated header/footer, embedded typography. The preview is a browser projection of the same structured document; the `printpdf` render (FR-030) is authoritative for the issued PDF.
- FR-023: Optional template variables may supplement the fixed clinical blocks but cannot be their only source. Warn on unknown optional variables and never render a literal `{{key}}`; unresolved or absent required content blocks issuance.
- FR-024: Publishing creates an immutable version. Clinic use requires approval of that specific version (§4.1), and neither approval nor branding can bypass mandatory content or change earlier snapshots.

### 5.4 A4 PDF, download and print
- FR-030: Reuse the shared Rust `printpdf` 0.12 pipeline for server downloads and desktop rendering (D-01). Render required content from the frozen issuance record independently of pinned template styling. No Chromium, print-to-PDF dependency or experimental `from_html`. The existing QR renderer is not used for the real-data pilot.
- FR-031: Authorized explicit print/download produces a document for physical completion. Identify unsigned outputs and reprints as such; do not claim an observed signature or release through unapproved web sharing. Apply applicable `CONFIDENCIAL` marking and private delivery (§9).
- FR-032: Use a neutral filename and PDF title without patient names, cédulas, diagnoses or medications. The `DD/MM/AAAA` prescription date is document content, not a filename requirement.
- FR-033: Pilot printouts and downloads have no public QR or code. Preserve `BORRADOR — NO EMITIDO` and text-only placeholders in offline draft output; no issued number, timestamp or verification link. Historical synthetic QR behavior is not the pilot target.
- FR-034: Render the required prescription and patient-indications blocks on all approved layouts. The prescription includes the prescriber's full name and ACESS registration. Indications repeat the patient's full name, slash-formatted prescription date and each medicine's DCI followed by dose, frequency, route and duration. Include warning signs, non-pharmacological advice, prescriber registration and permanent contact number. Each block has distinct spaces for the physical signature and stamp. Issue and print do not apply, observe or certify either.

### 5.5 Sync, offline and local retention (desktop)
- FR-040: Online-first desktop supports authorized offline draft creation/editing with available local patients and published templates, and read-only viewing of synced issued prescriptions. It does not perform issuance or other prescription lifecycle transitions offline. The cache requires OS disk encryption (FileVault/BitLocker); no app-level database encryption in v1 (D-07).
- FR-041: Desktop uses SSE on the existing axum router with a 30-second polling fallback. On reconnect, replay eligible outbox writes oldest-first using idempotent REST mutations, preserve local draft work on conflict or failure, and refresh authorized issued records for offline viewing. Connectivity never triggers signing. An issue request uses the acknowledged draft revision; if its response is lost, fetch or retry the same request rather than issue locally or allocate another number.
- FR-042: Authorized server-backed prescriptions remain in the desktop cache for the configured window (`clinics.retention_days`, default 30); older records require reconnecting and are not deleted from the server by cache eviction. Never evict a local-only draft or a draft with unacknowledged changes or conflicts.
- FR-043: Show connection, syncing, pending changes, and sync errors separately from lifecycle. Unacknowledged or conflicted drafts cannot be issued until synced and resolved. Show the online requirement before issuance, without number-reservation warnings or settings. `sync_locked` and `SINCRONIZACIÓN BLOQUEADA` belong to v1.1 (§5.7).

### 5.6 Public verification
- FR-050: Public verification is disabled for real-data pilot use. The existing synthetic code lookup is only record recognition. Any later public lookup requires a documented privacy decision, minimized metadata and audit, and no claims about a signature, true copy, licensure or dispensability. It never grants document access.

### 5.7 Subscription, trial and payments (v1.1 — not in v1)

**Scope: v1.1.** v1 is a free beta without billing tables, gates, jobs, or UI (D-04). FR-060–FR-070 are deferred; the billing design must not assume desktop issuance can happen offline.

**Plans (USD, prices shown include IVA 15%):**

| Plan | Price | Billing | Entitlement |
|---|---|---|---|
| Free trial | $0 | 3 calendar months from clinic creation; one trial per clinic | Full online sync; branding assets + 1 library image |
| Free (post-trial) | $0 | — | No online sync; access to required archives preserved; branding + 1 retained library image render; no uploads; 0 after cancellation except protected evidence |
| Monthly | $5.00 / month | First payment via PayPhone button; renewals charged with the stored `cardToken` | Online sync while active; 5-image library; archive policy independent of plan |
| Yearly | $50.00 / year (2 months free) | First payment via PayPhone button; renewals charged with the stored `cardToken` | Same as monthly, including the 5-image library; billed annually |

- **Billing unit is the clinic (tenant).** One subscription per clinic; the Administrator is the payer, their card becomes the stored payment method, and all members inherit the entitlement. Prices are tax-inclusive and the IVA rate lives in `tax_rates` (15% seeded): at 15%, $5.00 = $4.35 net + $0.65 IVA; $50.00 = $43.48 net + $6.52 IVA. The split is computed at checkout and snapshotted per transaction.
- **Trial:** starts when the clinic is created and ends after 3 calendar months. During the trial all online features work and the clinic can upload one library image (FR-080); branding assets remain available. On expiry without an active plan the clinic enters `locked` (online sync disabled, one image retained for rendering).
- **Preserve local work and archive access.** Authorized desktop draft editing, draft preview/print and cached history remain available as applicable. Commercial entitlement is independent of required archive access (FR-069); FR-050 separately governs public lookup.
- **Web is online-only:** under the deferred lock design, web is read-only over retained data and desktop keeps eligible local draft work and cached history. New issuance always requires the server; the v1.1 entitlement treatment of issuance must be resolved before billing ships (O-10). v1 has no such gate.
- **Archive access:** no trial, plan, lapse or exit removes or blocks access to required clinical evidence (FR-069). Local unacknowledged work remains protected under FR-042.
- **Renewal and dunning:** a server-initiated tokenized charge uses `POST /api/transaction/web` and the stored `ctoken`. A decline gets a 7-day `past_due` grace with sync, retries on days 0, +2, and +4, then `locked`. This changes sync entitlement only, not lawful archive access or retention.
- **Plan changes:** monthly ↔ yearly at period end; no proration. Cancellation takes effect at period end (`cancel_at_period_end`), with sync until then. Immediate/support termination enters `canceled` and behaves like `locked` for sync; neither removes archive evidence.
- **Provider: PayPhone Tokenization** (`https://docs.payphone.app/tokenizacion`). The first payment goes through the PayPhone payment button/box with a Visa or Mastercard; PayPhone returns `ctoken` (card token) plus cardholder data to the response URL. Renewals are server-initiated charges to `POST https://pay.payphonetodoesposible.com/api/transaction/web` using the stored `ctoken`, the AES-256-CBC-encrypted `cardHolder`, `documentId`, `phoneNumber`, `email`, `amount`, `clientTransactionId`, `currency=USD`, `storeId`, and the required `order` (`billTo` + `lineItems`). PayPhone states that tokenization is **not** an automatic recurring system — the app owns the per-period schedule. Only Visa and Mastercard are eligible; explicit cardholder consent is required before storing a token; tokenization must be authorized by PayPhone, which retains 10% of tokenized balances for 6 months.

- FR-060: Plan catalog is fixed in seed data: `monthly` = 500 cents, `yearly` = 5000 cents, both USD and tax-inclusive; `interval_months` 1 and 12. Plans store only the tax-inclusive amount; the IVA rate comes from the effective-dated `tax_rates` table (15% seeded).
- FR-061: A subscription row is created for every clinic with `trialing` status and `trial_ends_at` = clinic creation + 3 months. Users cannot reset the trial. Trial dates are not clinical-retention dates.
- FR-062: Enforce sync entitlement server-side: `trialing`, `active`, and `past_due` allow sync; `locked` and `canceled` return `402 sync_locked` with the upgrade URL. Required archive access and auth remain available. FR-050 governs public lookup; online issuance under deferred billing is a separate decision (O-10).
- FR-063: Checkout (first charge): the server creates a `payment_transactions` row (UUID v7 `id` used as `clientTransactionId`), computes the tax-inclusive split from the effective `tax_rates` row, and redirects the Administrator to the PayPhone payment button/box with the plan amount, an `intermed.ec <plan> — <clinic>` reference (never patient data), and an absolute HTTPS `responseUrl`. The Administrator pays with Visa or Mastercard and consents to token storage before leaving the app. PayPhone returns `id`, `clientTransactionID`, and `ctoken` to the response URL; the server confirms the transaction, stores the token (FR-071), and activates the plan. `PAYPHONE_TOKEN`, `PAYPHONE_STORE_ID`, and `PAYPHONE_CODING_PASSWORD` stay server-side.
- FR-064: Resolution: the `responseUrl` returns `id`, `clientTransactionID`, and `ctoken`; the server treats it as a hint and confirms the charge with PayPhone before changing entitlement, and a 60-second polling job covers a missing redirect. Tokenized renewals are confirmed from the `POST /api/transaction/web` response (`statusCode` `2` canceled, `3` approved, plus `status`, `transactionId`, `authorizationCode`). Replays are idempotent keyed by `payment_events.event_hash` and transaction status.
- FR-065: An approved payment activates/extends the subscription: during the trial the paid period starts at `trial_ends_at` (the remaining trial is not wasted); an early renewal starts at `current_period_end`; a lapsed/locked subscription starts now. Canceled/failed attempts are recorded and follow dunning. Duplicate callbacks and replayed polls are no-ops keyed by `payment_events.event_hash` and transaction status.
- FR-066: An erroneous approved charge is reversed through API Reverse the same day (PayPhone limit 23:59); later refunds are manual and audited. Cancelling a subscription revokes the stored `ctoken` (status `revoked`) and starts no further charges. Both paths set `payment_transactions.status='reversed'` and write `audit_log`.
- FR-067: Administrator billing page: current status, trial end, next charge, plan selection, saved card token status, consent record, last transactions, and cancel/reactivate. It must state that only Visa and Mastercard are eligible.
- FR-068: All billing transitions (checkout, approval, failure, lock, cancel, reverse, trim) are written to `audit_log`; raw provider payloads go to `payment_events`, never to logs with PHI.
- FR-069: The designated clinic custodian indexes the signed clinic copy by practice, prescription date and number, keeps it retrievable for five years from the prescription date, and verifies the signed evidence on filing and retrieval. A hold blocks disposal; eligible disposal requires approval and a record. Prove recovery and reconciled transfer with tested access on vendor exit. Trial, billing, cache eviction, draft policy, audit retention and technical backups are not custody clocks. An export offer, regenerated PDF or operational backup alone is not proof of custody. The approved policy supersedes D-09/D-12/D-19; the destructive runtime job still exists and is a real-data release blocker.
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
- FR-085: Protect pinned assets needed by published versions or retained prescriptions. Deferred plan limits may affect new uploads and non-archival previews, not alter or delete signed evidence or its required dependencies. Log uploads and deletions with metadata only.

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

The table is a historical v1 model, not a complete inventory of the migrated schema. Registration, practice memberships, patient consent and exact-version template approvals have an implemented baseline; see [database design §2.1](database-design.md#21-implemented-registration-and-access-baseline). Clinic-level trim dates are legacy job inputs, not the D-24 custody clock.

**Mutations (authorized service functions):** `register_user`, `create_clinic`, `set_member_role`, `remove_member`, `update_profile`, `update_doctor`, `register_device`, `revoke_device`, `create_patient`, `update_patient`, `soft_delete_patient`, `create_template`, `create_template_version`, `publish_template_version`, `archive_template`, `create_prescription` (draft), `update_prescription`, `upsert_prescription_item`, `sign_prescription`, `void_prescription`, `supersede_prescription`, `upload_asset`, `delete_asset`. Issuance owns number and verification-code creation; PDF rendering and local cache eviction do not mutate issued content. Billing mutations remain v1.1 (§5.7).

**Reads:** queries scoped by `clinic_id`/`doctor_id`/`patient_id` with role filters; PHI only flows to authorized roles. Sensitive-read audit: log access to patients/prescriptions (who/when/what) — a healthcare traceability requirement. Billing reads (v1.1) expose plan/status/transaction metadata only, never PHI. Image reads expose asset metadata and short-lived signed URLs only; object keys carry no PHI.

## 7. Technical architecture

| Layer | Decision |
|---|---|
| Client | Dioxus 0.7.1, single codebase for web + desktop (features `web` / `desktop`). See [sitemap](sitemap.md) for implemented routes and guards, including registration, practice selection and the limited patient portal. The portal is not approved for real-data delivery; `/settings/billing` is reserved for v1.1. |
| State | Signals/context for session, role, and sync status. Load authorized server data over `/api/*`; use desktop cache only for supported offline work and history. |
| Text entry | Forms and inputs only (plain Dioxus form controls shared by web, macOS, and Windows, online and offline — single-line inputs, multi-line textareas, selects, check controls; plain-text values only, no WYSIWYG, no rich text, D-21): letterhead/body/footer fields, variable insertion, image slots, medication rows; the form emits schema-checked structured JSON persisted as `doc_json`; raw HTML is never persisted or rendered. |
| PDF | `printpdf` 0.12 renders the PDF in Rust from the pinned `doc_json` layout model: A4 page ops, embedded TTF fonts, JPEG/PNG images, and the QR generated by `qrcode-generator` 6.1.2 and embedded as PNG. One shared renderer module in the server binary (`GET /api/prescriptions/:id/pdf`) and the desktop binary (local, offline). The A4 preview is the browser projection of the same model; no Chromium and no `from_html` (D-01). |
| Backend | Single fullstack process (axum + Dioxus serve) with embedded SQLite via Diesel (`app.db` locally; `/data/app.db` in the `persona-data` volume under Docker). App-owned identity (Argon2 passwords, hashed opaque sessions) mounted same-origin at `/api/auth/*` with `users`/`sessions` tables. Encrypted daily backups of the SQLite file ship in-process (spec 13-M); Caddy/Nginx TLS termination remains an external prerequisite. |
| Billing (v1.1) | Not implemented in v1. Provider: **PayPhone Tokenization** (`https://docs.payphone.app/tokenizacion`). First charge via the PayPhone payment button/box (Visa/Mastercard) returns `ctoken`; renewals `POST https://pay.payphonetodoesposible.com/api/transaction/web` with Bearer `PAYPHONE_TOKEN`, `storeId`, `cardToken`, AES-256-CBC `cardHolder` (`PAYPHONE_CODING_PASSWORD`), and the required `order`. Amounts in integer cents from `plans`; IVA split from `tax_rates`, snapshotted per transaction. No PAN/CVV; tokenization requires PayPhone authorization and a 10%/6-month balance hold. |
| Jobs | In-process scheduler in the single fullstack node: expired-session purge, stale/pending asset cleanup, and legacy retention trim after `data_grace_ends_at` (enabled by default; real-data release blocker, FR-069). v1.1 adds trial expiry, renewal requests, payment polling, and dunning. Jobs are idempotent and restart-safe (state lives in SQLite). |
| Sync | Desktop read cache for authorized issued records; durable outbox for eligible offline writes such as draft edits. SSE and 30-second polling fallback use the existing axum router. Web remains online-only. There is no entitlement gate in v1. |
| Assets | Private MinIO bucket for template images. v1 quota: 1 image per clinic, 10 MB; the logo uses the same store but does not consume the quota, and no signature/stamp assets exist (D-06). Uploads are server-validated (JPEG/PNG only; WebP/SVG rejected; EXIF stripped), quota-checked, and served via 15-minute signed URLs. v1.1 raises the quota by state (5 `active`/`past_due`, 1 `trialing`/`locked`, 0 `canceled`) and renders placeholders when lapsed. |
| Distribution | Signed, notarized macOS DMG and signed Windows MSI at final distribution (M5). In-app auto-update uses a signed manifest, staged rollout, and rollback to the previous version (D-08). Android enrollment and key setup do not add a native Android app to v1. |
| LLM link | The existing `clinics.llm_url_template` fills only `med_name` on explicit click. Disabled in the D-24 real-data pilot target (FR-012). |

> SQLite does not sync by itself. The desktop persists drafts and replays eligible edits idempotently; server-issued records are downloaded to the read cache. Issuance, draft revision conflicts, and `printpdf` layout fidelity are separate risks (§13).

## 8. Non-functional requirements

- **Ecuador locale/format:** `es-EC` UI and 24-hour times; use `DD/MM/AAAA` on the prescription and indications, independent of general UI formatting or neutral filenames. Billing (v1.1) is USD. Collect and include optional identity fields only as justified for their purpose.
- **Performance:** create/edit a prescription < 2 s on the national network; A4 preview < 3 s; `printpdf` render < 1 s locally or < 2 s server-side. Viewing recent cached history does not require a network response.
- **Availability:** SQLite on a Docker host (restart policies, healthchecks); RPO ≤ 24 h, RTO ≤ 4 h in v1 (no critical medical SLA). In v1.1 a PayPhone outage delays payment processing; issuance entitlement is a separate decision (O-10).
- **Accessibility:** AA contrast, keyboard navigation in the forms and PDF viewer, visible focus.
- **Compatibility:** macOS 13+, Windows 10/11 (WebView2), recent Chromium browsers (Chrome/Edge). PDF output requires no browser print path: `printpdf` produces the file on both targets; printing uses the OS viewer on desktop. Standard A4 printers; warn when the selected paper is not A4. Auto-update requires a verified signed manifest and keeps the previous version for rollback.
- **Traceability:** audit log retained for 5 years, append-only; no purge before the window.

## 9. Security, privacy and compliance (Ecuador)

- **Reference framework and evidence:** [Investigation](references/prescriptioninvestigation.md) covers LOS, MSP/ACESS prescription and confidentiality rules, ARCSA dispensing, LOPDP and its regulation, and SPDP-SPD-2026-0055-R. [How we demonstrate compliance](../specs/84-CF-ecuador-prescription-context-alignment.md#how-we-demonstrate-compliance) is the release evidence register. Require written Ecuadorian counsel review, custodian and privacy/Ops acceptance, and sanitized proof for the named release and workflow. No blanket compliance claim.
- **Minimization and governance:** Document purposes, legal bases, recipients, clinic/vendor responsibilities, processor terms, transfers, processing inventory and applicable DPO, registry and impact duties. Keep patient identifiers out of URLs, subjects, titles, filenames and logs, and clinical data out of external LLM links and analytics. Verify recovery and incident handling. Pilot public lookup, contextual LLM sharing and real-data portal delivery are disabled unless separately approved.
- Encryption: TLS 1.2+ in transit; at-rest encryption on disk/Docker volumes. The desktop cache relies on OS disk encryption (FileVault/BitLocker) as a deployment prerequisite — there is no app-level database encryption in v1 (D-07), so shared or unencrypted machines are unsupported.
- **Access:** The implemented account baseline uses optional MFA and challenges enabled factors (§4.1). The pilot needs stronger authentication for issuance and privileged clinical access, least privilege and protected audit. Before enabling portal delivery, verify patient/representative identity and authority, independent authentication and revocation, and test direct PDF access, recipient errors and minors' access. Offline cache use requires documented device, access and reconnection controls.
- Platform administration requires password and a fresh TOTP code at every login. Its sessions revoke at logout and expire after 30 minutes idle or 8 hours absolute. Only the deployment host can activate recovery, which locks the account and revokes access until the same identity enrolls a replacement password and factor. Platform audit events contain no credentials or clinical references.

- ARCO rights (access/rectification/cancellation/opposition): search, export, and deletion of patients through an audited flow; logical deletion on the server (hard delete only when no retention obligation applies).
- **Clinical documents:** Deliver completed paper privately and retain the signed copy under the custodian's procedure. An unsigned render from the immutable app snapshot is not the retained signed evidence. Apply appropriate confidentiality markings, neutral digital titles and restrictions on copying, export, indexing and unauthorized access.
- **Images:** Template assets are branding only, not patient photos or reusable signature/stamp images. Retain existing file, quota and private-storage controls. Deferred commercial limits must not alter or delete required evidence (FR-085).
- **Payment data (v1.1):** the app never receives or stores PAN, CVV, or full card numbers; PayPhone handles the instrument. Store the card token (`ctoken`), the cardholder data returned by PayPhone (email, phone, document, AES-encrypted name), transaction ids, status, and amounts. Treat the token as a bearer secret, record explicit consent before storage, and revoke it on cancellation.
- **Payment credentials (v1.1):** `PAYPHONE_TOKEN`, `PAYPHONE_STORE_ID`, and `PAYPHONE_CODING_PASSWORD` (the AES key used for `cardHolder`) live only in server-side env/secret storage, never shipped to the client; rotate on compromise. All PayPhone calls use HTTPS.
- **Callback integrity (v1.1):** the `responseUrl` and tokenized-charge responses are untrusted input; `clientTransactionId` is an opaque UUID and the server confirms every notification with PayPhone before changing entitlement. Replays are idempotent (`payment_events.event_hash`).
- **Archive boundary:** Five years from prescription date for the clinic copy (FR-069), not the pharmacy's dispensing clock, general medical-record retention, or the audit lifetime. The currently enabled-by-default trim can delete post-window records once a clinic reaches its grace boundary, regardless of the prescription's age. Follow the [runbook](runbook.md#5-retention-and-legal-prerequisites) for authorized containment; no production remediation is implied by D-24.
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
- **M4 (beta readiness):** synthetic-only verification; approve and prove paper issuance, archive, delivery and health-data controls through the 84-CF evidence register before real patient use.
- **M5 (final distribution):** only after the approved pre-release specs pass, the release owner enrolls in Apple Developer Program, Google Play Console and Microsoft Partner Center, provisions platform signing material and the production update-manifest key, and verifies signed desktop packaging, staged apply and rollback under [79-CA](../specs/79-CA-final-distribution-and-signing.md). No public desktop distribution before this gate; no native Android build or store submission is implied.

The numbered specs' `Depends on` headers govern execution order. 84-CF is a documentation prerequisite for M5, not a real-data release clearance. Add the separately approved implementation and verification specs to the M5 graph before distribution; an unchecked applicable compliance row blocks real patient use and compliance claims.

**v1.1 (billing, deferred):** `plans`/`tax_rates`/`subscriptions`/`payment_methods`/`payment_transactions`, trial, PayPhone Tokenization (payment-button first charge, `ctoken` storage/consent, `/api/transaction/web` renewals, gated on PayPhone authorization), renewal/dunning scheduler, `can_sync` gate, image library (5/1 tiers), `/settings/billing`, state-based rendering rules.

The baseline v1 surfaces were delivered under specs 01-A–14-N. [Spec 68-BP](../specs/done/68-BP-online-first-prescriptions.md) replaces the earlier prescription workflow and records the cutover acceptance evidence. The remaining distribution proof stays in 79-CA, separate from pre-release acceptance.

## 12. Acceptance criteria (v1)

- [ ] An independently verified doctor issues or corrects a complete ordinary outpatient prescription online; invalid or out-of-scope requests do not consume a number. Inspect actual paper, complete both signature/stamp areas, confirm private delivery and retrieve the signed clinic copy. 68-BP proves historical app behavior, not this control.
- [ ] Desktop drafts persist across restart, upload on reconnect without issuing, and preview/print offline with text placeholders and no QR or issue number. An authorized recent record issued online on another client syncs down and opens offline as issued. Verify against 68-BP §3.
- [ ] Concurrent issues receive unique sequential numbers per clinic. Validation failure, rollback and retry do not consume additional numbers. There is no reservation or reconciliation UI, API, or clinic setting. Verify against 68-BP §3.
- [ ] With the default 30-day window, expired server-backed records are evicted locally and regenerate from the immutable issuance snapshot after reconnect. Local-only drafts and unacknowledged edits survive. Verify against 68-BP §3; the prior eviction evidence is in `context/runbook.md` §8.
- [ ] Pilot printouts have no public code/QR, real clinical workflows expose no contextual LLM links, and filenames/titles are neutral. Drafts stay visibly unissued and unsigned reprints cannot be mistaken for signed originals.
- [x] Secretary cannot edit a signed prescription; nursing cannot sign one; everything is audited. Evidence (2026-11-20): `persona-probe --flow roles` + `--flow security` (`member_forbidden`, `audit_listed`, `audit_admin_only` passed); server guards `service.rs` `sign_prescription` (requires `Role::Doctor`) and `prescription_edit_allowed` (signed edits forbidden).
- [x] A clinic uploads one 10 MB image; a second upload and any file over 10 MB are rejected; the logo does not consume the slot; uploads are refused offline. Evidence (2026-11-20): `python3 .blocks/asset-probe.py --base http://127.0.0.1:8091` (`quota_exceeded`, `oversized_rejected`, `logo_upload`, `logo_excluded_from_quota` passed); offline refusal via the desktop asset gate.
- [x] An image referenced by a published template version or a retained prescription cannot be deleted. Evidence (2026-11-20): `asset-probe` (`template_publish_pins`, `pinned_delete_refused` passed).
- [ ] Synthetic aged issued, voided and superseded records and signed evidence survive billing lapse, restoration and exit; custody, holds and authorized disposal meet FR-069. The old trim acceptance is historical and does not satisfy this criterion.
- [ ] Desktop refuses a bad manifest signature without changing the running version; a valid staged update applies, and a failed launch restores the previous version. Local channel proof: 35-AI. Native end-to-end proof with production-signed installers: 79-CA; leave unchecked until that proof passes.

### Registration and access acceptance

- Historical synthetic registration, optional MFA, account-bound invitation and portal-link consent, practice switching, and exact-version approval: [78-BZ evidence](../specs/done/78-BZ-registration-end-to-end.md).
- [ ] Prove the separate real-issuance gate and privileged authentication. Prove private paper delivery; if later approved, independently verify portal identity, representative authority and per-document authorization before real-data access.

## 13. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| `printpdf` layout fidelity (programmatic page ops, no CSS engine) | preview ≠ issued PDF; page-break, overflow, or font defects reach the patient | one renderer module; golden A4 fixture diffed per PR; fix layout in the renderer, never with a second template; pin the crate version |
| `printpdf` HTML layout is experimental and the API moves | template-driven layout that silently changes after a dependency bump | never call `from_html`; explicit ops only; pin `printpdf` 0.12 and re-run the golden fixture on upgrade |
| PDF delivery UX | wrong or missing filename; a download that looks like a silent background write | generation only on user action; `Content-Disposition` filename (FR-032); *Print* opens the system viewer; measure first-attempt success ≥ 98% |
| Interrupted or concurrent issuance | client does not know whether the server committed; retries could duplicate issuance | single server transaction, clinic-scoped unique index, idempotent retry of the same issue, no local signing fallback (D-22) |
| Desktop auth transport | the client posts to absolute `http://127.0.0.1:8080` and `reqwest` has no cookie jar, so desktop sessions do not persist | REST under `/api/*` with a configurable origin + cookie jar + credentialed CORS (chosen — specs 02-B/04-D); blocking for M2 |
| Single-node SQLite concurrency | `SQLITE_BUSY` under the pool plus jobs | WAL, `busy_timeout`, retry policy for write transactions before M2 |
| Incomplete or out-of-scope medication entries | clinical error or wrong prescription regime | clinician review plus required medication fields and approved eligibility source (FR-011) |
| Self-hosted operations | backups, TLS, updates are our responsibility | runbook, encrypted daily file backup, RPO ≤ 24 h, RTO ≤ 4 h |
| Legacy destructive trim | loss of the clinic copy or required evidence before lawful disposal | containment under the runbook, custody independent of billing and recovery evidence before real-data use (FR-069) |
| Image cost/abuse | orphaned objects and decoder attacks | 1 × 10 MB cap in v1, magic-byte + decode limits, quota inside `BEGIN IMMEDIATE`, orphan cleanup, private bucket |
| Image privacy | EXIF/GPS or PHI in files | EXIF stripping, JPEG/PNG only, no PHI in object keys, 15-minute signed URLs |
| Auto-update supply chain | a rogue release could exfiltrate PHI | signed manifest, server-side key custody, staged rollout, rollback, previous version retained |
| Unfinished or misleading paper output | unsigned output mistaken for a valid prescription | distinguish unsigned artifacts, require physical completion and test the paper workflow with clinic and pharmacies (O-01) |
| Deferred billing (v1.1) | PayPhone tokenization requires prior authorization; 10% of tokenized balances is held 6 months; Visa/Mastercard only; token custody and consent; decline handling | apply for authorization before M4; store tokens as secrets with recorded consent; dunning on declines; the §5.7 design is retained |

## 14. Decision log

| ID | Date | Decision | Rationale | Consequence |
|---|---|---|---|---|
| D-01 | 2026-11-11 | Render A4 PDFs with `printpdf` in both server and desktop binaries, not via Chromium or a print-to-PDF dialog | One shared layout and renderer; offline desktop generation does not require WebView printing | The issued endpoint returns real PDF bytes with the documented filename. The desktop can hand those bytes to native PDF and print actions. |
| D-02 | 2026-11-11 | Superseded by D-22 | Historical numbering decision; not the current contract | See spec 07-G for implementation history |
| D-03 | 2026-11-11 | Historical one-clinic decision | removed the early role ambiguity | Superseded by implemented D-23; membership role remains practice-scoped. |
| D-04 | 2026-11-11 | Billing is deferred to v1.1; v1 is a free beta | billing must not block launch; the provider also requires authorization | no billing tables, gates, jobs, or UI in v1; §5.7 retained as the v1.1 design |
| D-05 | 2026-11-11 | Historical proposed asset purge on cancellation | original billing design | Superseded for required archive evidence by D-24 and FR-085. |
| D-06 | 2026-11-11 | No signature or stamp images; the doctor signs the printed paper | signatures are physical, not digital | `assets.kind` is `logo` or `image`; footer carries a printed signature line |
| D-07 | 2026-11-11 | Desktop cache relies on OS disk encryption (FileVault/BitLocker) | avoids SQLCipher build and key-recovery complexity | shared or unencrypted machines are unsupported; documented prerequisite |
| D-08 | 2026-11-11 | Auto-update ships in v1 | a desktop app without updates strands beta users on fixed bugs | Signed manifest verification in M3; production signing, staged apply, and rollback proof in M5. |
| D-09 | 2026-11-11 | Historical three-month server window plus export grace | original free-beta design | Superseded for clinical evidence by D-24. |
| D-10 | 2026-11-11 | One library image per clinic in v1 | free beta; the 5-image library arrives with billing | logo is excluded; v1.1 restores the state-based quota |
| D-11 | 2026-11-11 | Sync uses SSE from the existing axum router with a 30-second polling fallback | request/response HTTP cannot push and a second socket server is unwanted | one server process; polling covers proxies that break SSE |
| D-12 | 2026-11-11 | Historical free-beta job defaults to trim | original free-beta design | Superseded as clinical policy by D-24; existing runtime remains unchanged and unsafe for clinical custody. |
| D-13 | 2026-11-11 | Historical public opaque-code lookup | Original verification design | Superseded for the pilot by D-24 and FR-050; baseline lookup is synthetic only. |
| D-14 | 2026-11-11 | Subscription provider is PayPhone Tokenization (`ctoken` + `POST /api/transaction/web`), replacing API Sale's one-off-per-period model | card-on-file removes the per-period approval; PayPhone still requires authorization | requires merchant authorization + 10%/6-month balance hold; Visa/Mastercard only; the app schedules renewals |
| D-15 | 2026-11-11 | Store the verification `code` in plaintext beside `code_hash` | the code is printed and QR-encoded on every issued PDF, so it is public by design; a hash alone makes reprints unable to reproduce the issued QR | `verification_codes.code` is required; `code_hash` remains the lookup key; reprints reuse the stored code |
| D-16 | 2026-11-11 | A supersede creates a new row with its own `rx_number` and verification code | keeps numbering and codes unambiguous per issued document and preserves `uq_prescriptions_rx` | the replaced row keeps its number and becomes `superseded`; its code reports `superseded` |
| D-17 | 2026-11-11 | `prescriptions.doctor_id` may be NULL on a nursing draft | nursing cannot sign, so the doctor is unknown until signing; `created_by` already records the author | a table CHECK requires a doctor for any non-draft row; signing sets `doctor_id` and `signed_at` |
| D-18 | 2026-11-11 | The Administrator has read-only clinic-wide patient/prescription access | matches the sitemap and lets the clinic owner audit clinical activity without granting edit rights | Administrator never signs or edits clinical content; every read is audited |
| D-19 | 2026-11-11 | Historical clinic-level trim dates | old job used clinic age | Superseded for clinical custody by D-24; legacy columns are not the legal clock. |
| D-20 | 2026-11-11 | Numbering-related device registration superseded by D-22 | Devices remain an authentication and revocation concern | No device setup specific to issuance |
| D-21 | 2026-11-12 | No rich-text editor: prescriptions and templates are edited with plain forms and inputs on web, macOS, and Windows, online and offline | the planned WYSIWYG editor (taino-edit) compiles only to wasm32 and cannot run in the native desktop binary; a native fallback would fork the UX the PRD promises to keep identical | taino-edit is removed from the stack; editing is form fields (single-line inputs, multi-line textareas, selects, check controls; plain-text values only) shared by all three targets and both connectivity states via `src/forms.rs`; the form emits `doc_json`; no rich text, no editor dependency, no contenteditable, ever |
| D-22 | 2026-12-04 | Issue online only; the server assigns the number and verification code. Desktop drafts sync and issued records remain viewable offline | No clinician manages numbering; no offline issuance or reconciliation | Draft-only offline output uses text placeholders. Development cutover does not require pre-change prescription compatibility (68-BP) |
| D-23 | 2026-12-08 | Self-service registration, multi-practice membership, optional MFA, limited patient portal and template approval | supersedes bootstrap, one-clinic and mandatory role-based enrollment | Implemented baseline with synthetic evidence (§4.1); no real-world proofing. |
| D-24 | 2026-12-18 | Paper-first private outpatient pilot for ordinary, non-controlled medicines and verified doctors | separate app issuance, actual signature and archive; protect health data | Approved context target, not implemented. Supersedes conflicting D-05/D-09/D-12/D-13/D-19 terms for the pilot; preserves online-only issuance and paper signing. Release requires 84-CF evidence. |

## 15. Open questions

| ID | Question | Owner | Blocks |
|---|---|---|---|
| O-01 | Complete MSP amendment; confirm site applicability, paper signature/stamp/ink, civil-time expiry, contingency numbering and signed-copy custody. Verify CIE edition and eligible medication source with clinical lead. | Ecuadorian counsel + clinic lead | Real-data use |
| O-03 | Which desktop path prints a `printpdf`-rendered PDF file: open it in the default viewer or call a native print shell? | Engineering spike | M1 desktop print |
| O-05 | PayPhone tokenization authorization (application + review) and acceptance of the 10%/6-month balance hold | Business | v1.1 |
| O-07 | Backup retention window, encryption-key custody, and a tested restore drill | Ops + Security | M3 |
| O-08 | Production auto-update key custody, rotation, and rollback drill | Security | M5 only; 35-AI uses disposable test keys. |
| O-10 | When deferred billing restricts server writes, what is the entitlement policy for online issuance? v1 has no gate | Product | v1.1 billing only |

---
*Note: the repository already contains the Dioxus + router + fullstack base with working Diesel-backed authentication (sign-up/sign-in, `/login`, client-checked `/dashboard`) and a Docker Compose deployment — this PRD is implemented on top of it, not as a new project.*
