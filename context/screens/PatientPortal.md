# intermed.ec — PatientPortal (`/portal`, `/portal/prescriptions/:id`)

| Field | Value |
|---|---|
| Source | `context/sitemap.md` §1.2a, §3 flows 11–12 and §5; `context/PRD.md` registration and patient access target; `context/Design.md` Tokens, Form Input, Primary Action Button, Layout and Elevation |
| Component | Patient portal and prescription detail, implemented baseline under 76-BX and 78-BZ |
| Route | `/portal` and `/portal/prescriptions/:id`; online authenticated patient only, server-authorized per accepted link and eligible issued record |
| Layout | Separate patient surface, not the staff shell; one main landmark and a single-column page with cards |
| Locale | `es-EC`; dates `DD-MM-AAAA`, 24-hour time |
| Status | ✅ Synthetic browser and macOS evidence in [78-BZ](../../specs/done/78-BZ-registration-end-to-end.md). Not approved for real-data pilot delivery; proof of identity/representative authority and secure access are release gates. |

## 1. Purpose

1. Let a patient review clinician-initiated record-link requests and explicitly accept or decline each one.
2. Show only issued prescriptions authorized through accepted links; open an authorized issued detail or PDF online.
3. Explain empty, inaccessible and offline states without exposing another person's data.

Never show drafts, staff navigation or APIs, sync/outbox, desktop cached records, billing, rich text, signature or stamp images. A demographic match never grants access and a request is not acceptance.

## 2. Structure

| Order | Region | id / class | Band tone | Contents |
|---|---|---|---|---|
| 1 | Patient header | `#portal-header` | Paper | Product identity, account and sign-out; no staff navigation |
| 2 | Main heading | `#portal-main` | Paper | `h1` and status or error announcement |
| 3 | Requests | `#portal-requests` | Paper | Pending request cards with clinician and practice identity, accept and decline |
| 4 | Linked records | `#portal-links` | Paper | Accepted links and authorized issued prescription list |
| 5 | Prescription detail | `#portal-prescription` | Paper | Issued prescription data and authorized PDF action, only on detail route |

### 2.1 State groups

The list route shows requests and issued prescriptions, each with its own loading or empty state. The detail route replaces the lists with one server-authorized issued record and a back link. Acceptance and decline update only after server confirmation; a stale or unavailable request gives a non-disclosing error. Offline neither route exposes previously loaded or cached clinical content as current and no action is queued.

## 3. Copy text

| Region / state | Copy (`es-EC`) |
|---|---|
| Heading | `Portal del paciente` |
| Requests heading | `Solicitudes de vinculación` |
| Request identity | `Profesional de salud`, `Consultorio` |
| Request actions | `Aceptar vinculación`, `Rechazar vinculación` |
| Accepted | `Vinculación aceptada.` |
| Declined | `Solicitud rechazada.` |
| No requests | `No tienes solicitudes de vinculación pendientes.` |
| Linked records | `Mis vinculaciones` |
| No links | `Aún no tienes vinculaciones aceptadas.` |
| Prescriptions | `Mis recetas`, `Ver receta`, `Descargar PDF` |
| No prescriptions | `No tienes recetas disponibles.` |
| Detail | `Receta emitida`, `Profesional de salud`, `Fecha de emisión`, `Número de receta`, `Volver al portal` |
| Loading / busy | `Cargando...`, `Procesando...` |
| Offline | `Necesitas conexión a internet para acceder al portal.` |
| Unavailable or unauthorized | `Esta información no está disponible.` |
| Error | `No se pudo completar la solicitud. Inténtalo de nuevo.` |
| Sign-out | `Cerrar sesión` |

## 4. Displayed information

### 4.1 Sources

Pending request identity and status come from the authenticated patient's server-authorized clinician-initiated link requests. Accepted links and issued prescription list come from the server after patient acceptance. Detail and PDF derive from the authorized issued record and its frozen issuance data, not a staff endpoint or local cache. Display only what the patient is authorized to see.

### 4.2 Hard rules

The server checks patient session, accepted link and prescription authorization on every list, detail and PDF request; a revoked or unaccepted link grants no access. Never infer consent from an identifier or registration, never expose drafts or staff APIs, and never sync or retain portal data in a desktop cache. Protect PHI from URLs, logs and analytics; only opaque route identifiers are permitted. An unauthenticated visitor is sent to `/login`; a staff-only session cannot enter this patient surface. A denied, stale or nonexistent record gets the same unavailable copy. Access is online only.

### 4.3 Dynamic states

| State | Behavior |
|---|---|
| Loading | Announce `Cargando...`; do not display stale or unauthorized content. |
| Empty | Show the corresponding request, link or prescription empty sentence; do not invent data. |
| Pending request | Show requesting clinician and practice; explicit acceptance or decline only, with one action submitted at a time. |
| Processing | Disable the acted-on controls, announce `Procesando...`; wait for server confirmation. |
| Accepted / declined | Announce the result, remove the pending request and refresh authorized data. Decline never grants access. |
| Invalid or stale request | Show unavailable copy; refresh on explicit retry, never infer success. |
| Error | Show error and retain safe context for explicit retry; no silent retry. |
| Offline | Show the offline sentence; disable online actions and hide clinical content, with no queued consent or cached portal access. |
| Denied detail or PDF | Show unavailable copy, no record details; server enforces the guard. |

## 5. Style

### 5.1 Color

Use `--color-paper` surfaces, `--color-ink` text, `--color-deep-teal` for the primary action and focus, `--color-hairline` borders and `--color-plum` errors. Do not rely on color alone.

### 5.2 Typography

Use `--font-mint`, `--text-heading-sm` for the page heading, `--text-body` for content and `--text-body-sm` for labels; weights 400 and 500.

### 5.3 Geometry

Use the Design.md 1200px maximum content width, `--spacing-24` card padding, `--spacing-16` gaps, 24px card radius and 8px button radius; reflow to one column without horizontal scrolling.

### 5.4 Iconography and imagery

Use existing design-system icons only as supplemental cues; decorative icons are hidden from assistive technology. No clinical photos, signature or stamp images.

## 6. Accessibility

Use header, main and navigation landmarks, one `h1` and ordered section headings. Label every action with its request or prescription context; keyboard Tab follows visual order and Enter or Space activates controls. Provide visible focus, WCAG AA contrast and text as well as color for status. Announce loading and successful changes in a polite live region and errors in an alert. After an action, focus the updated section heading; on errors focus the message or first invalid control, and return focus to the invoking action on cancellation. Do not trap focus.

## 7. Implementation notes

[76-BX](../../specs/done/76-BX-patient-prescription-access.md) and [78-BZ](../../specs/done/78-BZ-registration-end-to-end.md) record the implemented online-only consent and scoped list, detail and PDF baseline with synthetic identities. An operator attestation and accepted link do not establish real-world identity or representative authority. No demographic auto-linking, draft access, staff APIs, offline portal storage or signature claims.

D-24 uses private in-person paper delivery. Keep real-data portal files inaccessible until separately approved evidence covers identity and representative authority, suitable authentication, revocation and direct file access. A portal PDF from a frozen snapshot is unsigned and is not the signed clinic copy.

## 8. Spec references

| Spec | Connection |
|---|---|
| `specs/done/71-BS-registration-context.md` | Approves the planned registration and patient-consent context; does not implement the portal. |
| `specs/done/68-BP-online-first-prescriptions.md` | Defines staff issuance and offline drafting; the online portal only exposes eligible issued records under its own authorization. |
| `specs/done/76-BX-patient-prescription-access.md`, `specs/done/78-BZ-registration-end-to-end.md` | Implemented consent and scoped access with synthetic evidence, not real-data approval. |
