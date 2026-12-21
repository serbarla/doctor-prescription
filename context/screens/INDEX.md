# intermed.ec — Screen specs index

| Field | Value |
|---|---|
| Source | `context/sitemap.md` §1.1–§1.3 (routes, non-routes), §2 (navigation by role), §3 (flows), §4 (current vs. target), §5 (conventions); `context/Design.md`; `context/PRD.md`; `context/done-plans/UI_COMPONENT_LIBRARY_REUSABLE_UI_PLAN.md` (Page adoption table); the `Route` enum at `persona-sanus/src/main.rs:62-113` |
| Purpose | Track screen specs at their actual paths under `context/screens/`; `done/` contains only the completed chrome and home documents. This index defines screen shape; planned features are distinguished from shipped code. |
| Doc status key | ✅ spec complete (sections 1–7 written) · 🟡 partial (file exists, sections incomplete) · ⬜ missing (no file) |
| Route status key | Copied verbatim from `context/sitemap.md` §1.1/§1.2 — ✅ implemented · 🟡 partial · ⬜ planned. It tracks **code**, not this doc set; the two axes are independent |
| Component column | Dioxus component and its definition location under `persona-sanus/src/` |
| Count | 25 specs in scope — 24 written, including the limited patient portal; 1 deferred (`SettingsBilling.md`, v1.1) |
| Locale | `es-EC` on every quoted label. `receta`, `cédula` keep Ecuador Spanish spelling |
| Status | Registration, portal, practice switching and template approval have synthetic baseline evidence in [78-BZ](../../specs/done/78-BZ-registration-end-to-end.md). Paper-pilot controls below are approved but unimplemented. Billing remains deferred. |
| Prescriptions | [68-BP](../../specs/done/68-BP-online-first-prescriptions.md) defines online issuance and offline desktop draft work and issued viewing. See §3 of that spec for verification evidence. |

## Approved paper-first pilot screen requirements (not implemented)

[PRD §§4.2 and 5](../PRD.md#42-approved-paper-first-pilot-contract-not-implemented) govern the target. Existing screen specs describe the baseline where this differs. [83-CE](../../specs/83-CE-first-prescription-walkthrough.md) records the implemented first-prescription walkthrough with participant validation still open. Its standard layout, issuance labels, onboarding and synthetic QR flow are not D-24 enforcement. This overlay does not rewrite its shared screen contracts or authorize their cutover.

| Existing screens | Rule for later implementation |
|---|---|
| `AuthPage`, `SettingsProfile`, `SettingsUsers` | Separate account setup and staff membership from verification of prescribing authority. Show what is unverified; do not imply a role or password alone permits real issuance. |
| `PatientNew`, `PatientEdit` | Capture full name and birth date for age on prescription date. Review the selected patient's identity before issuance; demographic matches alone do not grant access. |
| `PrescriptionNew`, `PrescriptionDetail` | Review the patient, issuing practice and prescriber, CIE diagnosis, explicit allergies, each FR-011 medicine field, warnings and advice. Distinguish draft from issue-ready; explain missing fields, wrong practice and ineligible medicines without losing draft input. Only an explicitly reviewed online issue or correction can allocate a number; reconnect only syncs drafts. |
| `PrescriptionPreview`, `Prescriptions` | Show both complete blocks. Distinguish output awaiting physical signature/stamp, unsigned reprint, and access to the retained signed copy. No public QR or contextual external LLM link in the pilot. |
| `Templates`, `TemplateNew`, `TemplateEdit`, `TemplatePreview` | Branding and immutable version approval cannot remove or obscure mandatory content. A synthetic layout preview is not compliance proof. |
| `Verify`, `PatientPortal` | Existing synthetic surfaces are not real-data pilot delivery paths. No code is a signature, no accepted link proves real-world identity, and neither condition grants broader access. |
| `SettingsClinic`, `Audit` | Separate clinic archive and custody actions from temporary desktop cache and technical audit. A clinic JSON export does not establish signed-copy custody. |

## 1. Rules for this doc set

### 1.1 Naming

- File name = the Dioxus component of the `Route` enum, PascalCase: `/prescriptions/:id/preview` → `PrescriptionPreview.md`. Route params never appear in a file name.
- Frozen exceptions: `Header.md` is the `Navbar` component (`navbar.rs`); `Footer.md` is the shipped `Footer` component in `footer.rs`. Do not rename either.
- One file per screen. No `Patients-list.md` / `Patients-detail.md` splits, no per-role files, no `.md` for a component or a CSS class — components are specified inside the screen file that uses them.

### 1.2 Shape (identical for every file)

1. H1 `intermed.ec — <Name> (<route or surface>)`, then the header field table. Rows: `Source`, `Component`, `Route` (chrome files use `Rendered on` / `Not rendered on` instead), `Layout`, `Locale`, `Status`. `Source` names the sitemap sections, the PRD sections/FRs, and the `Design.md` blocks the file draws on.
2. `## 1. Purpose` — what the screen is for, in ordered jobs, plus what it must never render (PHI rules, billing copy per D-04, signature/stamp images per D-06, rich text per D-21).
3. `## 2. Structure` — ordered region table: order, region, `id` / class, band tone, contents. Subsection per state group (per role, per status, per surface).
4. `## 3. Copy text` — every user-facing string verbatim in `es-EC`, punctuation included, in tables keyed by region.
5. `## 4. Displayed information` — `4.1` what the screen shows and where each value comes from; `4.2` hard rules (PHI, immutability, guard behaviour); `4.3` dynamic states (loading, empty, error, offline, status transitions).
6. `## 5. Style` — `5.1` Color, `5.2` Typography, `5.3` Geometry, `5.4` Iconography and imagery, always token-referenced (`--font-mint`, `--spacing-24`, …), never a free-form hex outside `context/Design.md`.
7. `## 6. Accessibility` — landmarks, heading order, tab order, focus, labels, contrast.
8. `## 7. Implementation notes` — current shipped code and what changes, the exact verify commands (`cargo check`, `dx build --release --fullstack`, `curl`, `caveman-blocks run persona-smoke …`), and the closing **Do not add** list.

9. `## 8. Spec references` — a table keyed by spec, naming the `specs/done/` UI spec file (paths never `specs/NN-…` once done) that supplies each UI element or adopts this screen, phrased from that spec §7/§8 result (`15-O`–`25-Y`).
### 1.3 Authority order (never restate, always reference)

| Question | Owner |
|---|---|
| Route, roles, guard, status | `context/sitemap.md` |
| Feature scope, v1 vs. v1.1, FR ids | `context/PRD.md` |
| Online issue and desktop prescription behavior | `specs/done/68-BP-online-first-prescriptions.md` |
| Tokens, palette, type, elevation, do/don't | `context/Design.md` |
| Component names, `PageShell` ids, the one primary action per page | `context/done-plans/UI_COMPONENT_LIBRARY_REUSABLE_UI_PLAN.md` |
| Region order, copy strings, geometry, states | the screen file itself |

A screen file never introduces a route, an endpoint, a table, a column, or a role. Chrome strings belong to `Header.md` / `Footer.md`; a page file points at them (`Home.md` §3.1) instead of repeating them. Shared primitives are defined once in the UI plan and only *used* by screen files.

## 2. Index

### 2.1 Shell chrome (no route)

| Screen doc | Surface | Component · source | Route status | Screen spec |
|---|---|---|---|:---:|
| `done/Header.md` | `Navbar` band — `/`, `/login`, and every shell route; not `/verify/:code` | `Navbar` · `navbar.rs` | ✅ | ✅ |
| `done/Footer.md` | Public footer band (`/`, `/login`, `/verify/:code`) | `Footer` · `footer.rs` | ✅ | ✅ |

### 2.2 Public, no auth (sitemap §1.1)

| Screen doc | Route | Component · `main.rs` | Route status | Screen spec |
|---|---|---|:---:|:---:|
| `done/Home.md` | `/` | `Home` · `:1368` | ✅ | ✅ |
| `AuthPage.md` | `/login` | `AuthPage` · `:1633` | ✅ | ✅ |
| `Verify.md` | `/verify/:code` | `Verify` · `:1465` | ✅ | ✅ |

### 2.3 Authenticated shell (sitemap §1.2)

| Screen doc | Route | Component · `main.rs` | Route status | Screen spec |
|---|---|---|:---:|:---:|
| `Dashboard.md` | `/dashboard` | `Dashboard` · `:1986` | ✅ | ✅ |
| `Patients.md` | `/patients` | `Patients` · `:3548` | ✅ | ✅ |
| `PatientNew.md` | `/patients/new` | `PatientNew` · `:3761` | ✅ | ✅ |
| `PatientDetail.md` | `/patients/:id` | `PatientDetail` · `:4059` | ✅ | ✅ |
| `PatientEdit.md` | `/patients/:id/edit` | `PatientEdit` · `:4367` | ✅ | ✅ |
| `Prescriptions.md` | `/prescriptions` | `Prescriptions` · `:5642` | ✅ | ✅ |
| `PrescriptionNew.md` | `/prescriptions/new` | `PrescriptionNew` · `:5990` | ✅ | ✅ |
| `PrescriptionDetail.md` | `/prescriptions/:id` | `PrescriptionDetail` · `:7020` | ✅ | ✅ |
| `PrescriptionPreview.md` | `/prescriptions/:id/preview` | `PrescriptionPreview` · `:6544` | ✅ | ✅ |
| `Templates.md` | `/templates` | `Templates` · `:4704` | ✅ | ✅ |
| `TemplateNew.md` | `/templates/new` | `TemplateNew` · `:4862` | ✅ | ✅ |
| `TemplateEdit.md` | `/templates/:id/edit` | `TemplateEdit` · `:5013` | ✅ | ✅ |
| `TemplatePreview.md` | `/templates/:id/preview` | `TemplatePreview` · `:5332` | ✅ | ✅ |
| `Settings.md` | `/settings` | `Settings` · `:2319` | ✅ | ✅ |
| `SettingsClinic.md` | `/settings/clinic` | `SettingsClinic` · `:2399` | ✅ | ✅ |
| `SettingsUsers.md` | `/settings/users` | `SettingsUsers` · `:2706` | ✅ | ✅ |
| `SettingsProfile.md` | `/settings/profile` | `SettingsProfile` · `:3058` | ✅ | ✅ |
| `SettingsBilling.md` | `/settings/billing` (v1.1) | not routed | ⬜ v1.1 | ⬜ |
| `Audit.md` | `/audit` | `Audit` · `:3409` | ✅ | ✅ |

### 2.4 Implemented limited patient portal and invitation

| Screen doc | Route | Component | Route status | Screen spec |
|---|---|---|:---:|:---:|
| `PatientPortal.md` | `/portal`, `/portal/prescriptions/:id` | Patient portal; real-data pilot release withheld | ✅ | ✅ |
| `AuthPage.md` | `/invitations/:id` | Account-bound invitation acceptance | ✅ | ✅ |

## 3. Where `context/sitemap.md` lags the code

Resolved. `/verify/:code`, `/settings`, `/settings/users`, `/settings/profile`, and `/audit` all read ✅ in the sitemap §1.1/§1.2; the `— see §3` markers in §2 are dropped. The sitemap stays the authority — if a route's status cell drifts again, fix the sitemap cell first, then §2 here.

## 4. Backlog — specs to write, in order

Ordered by the primary flows of `context/sitemap.md` §3, so each file lands before the code work that needs it. Copy the §1.2 shape, then check the box and update the matching §2 row.

**Wave 1 — issue path (flows 1–2, PRD target < 60 s)**

- [x] 1. `PrescriptionNew.md` — draft creation and pickers.
- [x] 2. `PrescriptionDetail.md` — draft editing and issued detail.
- [x] 3. `PrescriptionPreview.md` — A4 preview and PDF actions.
- [x] 4. `AuthPage.md` — shipped authentication, registration and account-bound invitation baseline; D-24 authority checks are planned.
- [x] 5. `Dashboard.md` — role-aware blocks and pending sync.
- [x] 6. `Patients.md` — search and duplicate warnings.
- [x] 7. `PatientNew.md` — create form.
- [x] 8. `PatientDetail.md` — demographics and prescription history.
- [x] 9. `PatientEdit.md` — patient fields.

**Wave 2 — history and retention (flow 5, M2 states)**

- [x] 10. `Prescriptions.md` — lifecycle filters, pending/failed draft sync, authorized cached issued history, retention and issued PDF actions.

**Wave 3 — templates (flow 3)**

- [x] 11. `Templates.md` — template list.
- [x] 12. `TemplateNew.md` — create template.
- [x] 13. `TemplateEdit.md` — forms and version publishing.
- [x] 14. `TemplatePreview.md` — A4 preview.

**Wave 4 — public verification (flow 4)**

- [x] 15. `Verify.md` — public verification.

**Wave 5 — admin and trust (M0/M3)**

- [x] 16. `Settings.md` — settings hub.
- [x] 17. `SettingsClinic.md` — clinic settings and image library.
- [x] 18. `SettingsUsers.md` — staff and devices.
- [x] 19. `SettingsProfile.md` — profile and MFA.
- [x] 20. `Audit.md` — audit trail.

**Wave 6 — deferred, do not open yet**

- [ ] 21. `SettingsBilling.md` — v1.1 only (PRD D-04, D-14). Blocked: no billing table set is live and `/settings/billing` is unrouted. Write it only when the v1.1 billing spec opens; until then v1 surfaces must render no price, trial, or plan copy.

## 5. Surfaces with no spec of their own

Sitemap §1.3 non-routes fold into the screen that hosts them; no separate file, and none of them is a route.

| Surface | Folded into | Why |
|---|---|---|
| *Explain with LLM* per medication | `PrescriptionDetail.md` | Opens an external tab with the medication name only; no PHI, no page |
| PDF · Open · Print · Share | `PrescriptionPreview.md` (+ `Prescriptions.md`) | Web serves issued PDF; desktop reuses its viewer and native actions. Offline draft output belongs to preview and is never issued |
| Image upload / delete | `SettingsClinic.md` and `TemplateEdit.md` | Both hosts share the same quota, format, and MinIO rules |
| Sync / outbox indicator | `done/Header.md` (+ `Dashboard.md`) | FR-043 lives in the shell; pending changes are drafts |
| PayPhone checkout + confirmation | `SettingsBilling.md` (v1.1) | External payment button; no card form in intermed.ec |
| Renewal / retention / purge jobs | `context/runbook.md`, `context/architecture.md` | In-process scheduler, no surface |
| Auth API (`/api/auth/*`) | `context/architecture.md` | Endpoints, not Dioxus routes |
| `/dev/ui` design-system gallery | `context/done-plans/UI_COMPONENT_LIBRARY_REUSABLE_UI_PLAN.md` step 9/18 | Debug-only, no role, not a product route; sitemap §1.3 gets the row, not a screen file |
| `/dev/db` SQLite browser | `persona-sanus/src/dev_db.rs` | Loopback-only axum tool in debug builds; never a Dioxus screen |

## 6. Maintenance

- A screen spec lands: fill the file per §1.2, check its §4 box, set its §2 row to ✅, update the `Count` and `Status` rows.
- A route is added, renamed, or dropped: fix `context/sitemap.md` first, then §2 of this file. The `Route` enum in `main.rs` is the tie-breaker for what exists.
- A §3 lag is cleared: update the sitemap status cell and remove the marker.
- Keep §1.1/§1.2/§5 as the only normative sections; everything else is state and goes stale on purpose.
- Verify table integrity after editing: `caveman-blocks run markdown-table-check --path context/screens/INDEX.md`.
