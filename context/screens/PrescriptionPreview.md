# intermed.ec — PrescriptionPreview (`/prescriptions/:id/preview`)

| Field | Value |
|---|---|
| Source | `context/sitemap.md` §1.2 (`/prescriptions/:id/preview`, A4 preview), §2 (roles per route), §3 flows 1, 2, 5, §5 (conventions); `context/PRD.md` §5.2 FR-013/FR-014, §5.4 FR-022 and FR-030–FR-034, §5.5 FR-040–FR-043, D-01, D-04, D-06, D-21; `context/Design.md` (Tokens — Colors, Tokens — Typography, Tokens — Spacing & Shapes, Primary Action Button, Outlined Secondary Button, A4 Preview Card, Green Pill Badge, Elevation); `UI_COMPONENT_LIBRARY_REUSABLE_UI_PLAN.md` step 15, Page adoption row `PrescriptionPreview` (line 230), primitives `PageShell`, `PageHeader`, `ActionRow`, `Button`, `LinkAction`, `Notice`, `ErrorText`, `HintText`, `LoadingState`, `PrescriptionStatusBadge`, `.ui-preview-canvas`; `context/screens/INDEX.md` §2.3 |
| Component | `PrescriptionPreview` in `persona-sanus/src/main.rs`; shared UI, `forms::A4Preview`, and existing platform PDF actions |
| Route | `/prescriptions/:id/preview` — authenticated; `Route::PrescriptionPreview { id: String }` at `persona-sanus/src/main.rs:93-94`. A signed-out visitor is replaced with `Route::AuthPage {}`. No query params; the route id is the only URL value |
| Layout | Inside `#[layout(Navbar)]`; `PageShell id="prescriptions-page"`. Paper header/actions, Cream canvas, Blossom draft notice |
| Locale | `es-EC` on every string. `receta`, `cédula` keep Ecuador spelling. Dates `DD-MM-AAAA`, 24-hour time (`%d-%m-%Y %H:%M`) |
| Status | Route implemented under [68-BP](../../specs/done/68-BP-online-first-prescriptions.md). See its acceptance checklist for browser and desktop evidence. |

> **First prescription (83-CE):** Draft review is `3 de 3 · Revisar y emitir`. Successful issuance shows `Receta emitida` and the assigned number. `Abrir PDF para imprimir` is the primary action on web and opens the authorized issued PDF inline in a new tab; `Imprimir` is primary on desktop and hands the issued PDF to native print. Download is secondary. History reuses the same issued document.

## 1. Purpose

An authorized clinician opens one prescription as a document, not as an editor, and does four jobs in order:

1. Inspect the true-scale A4 projection: layout, entered clinical text and, for an issued record, pinned images, QR, number, issue date and readable code.
2. Explicitly issue an acknowledged, conflict-free draft online as an authorized doctor, preserving the unknown-variable warning and acknowledgment flow. The server assigns the issue number and time.
3. Obtain an issued copy through the existing platform actions. Authorized desktop copies synced from the server remain available offline within retention.
4. View or explicitly open/print an unissued draft offline on desktop. Draft output does not become a prescription on reconnect.

It never renders prescription edit controls, diagnosis or instruction inputs, medication reordering, void or supersede actions, template version pickers, image-library controls, or LLM links; those belong to the detail, history, template, and clinic screens. It never claims the browser projection is byte-identical to the renderer: `forms::A4Preview` is the projection, `pdf::render` is authoritative (FR-022, D-01). It never renders a PDF on load, in the background, or as a silent write; every render sits behind an explicit action (FR-031), and no PDF is stored.

No PHI enters the route URL, share payload, QR payload, or audit metadata. The route carries only the opaque id, and web share carries a static title and download URL. The issued filename follows FR-032 and never appears in a route, query, share title, or log. No billing, signature/stamp imagery, rich text, or formatting toolbar is rendered; the printed blank signature rule remains text.

## 2. Structure

One column: page header, one action row, conditional feedback, then the document canvas. The A4 sheet is the only large surface and is not nested in a second card. Region order is fixed for every role and status; §2.1–§2.4 change which controls and feedback appear, never the order.

| Order | Region | `id` / class | Band tone | Contents |
|---|---|---|---|---|
| — | Navbar (layout) | `header.ui-navbar`, inner `.ui-navbar-inner` | Paper | Owned by `context/screens/done/Header.md`; identity, sync indicator and sign-out only |
| 1 | Page shell and stack | `#prescriptions-page` · `.ui-page` > `.ui-container.ui-stack` | Paper | Page width and vertical rhythm; one root for every state |
| 2 | Page header | `header.ui-page-head`, `h1.ui-page-title`, `p.ui-page-subtitle`, `.ui-page-head-actions` | Paper | Patient-specific A4 title, status/number/date subtitle, Secondary back action |
| 3 | Action row | `.ui-actions` | Paper | At most one primary: online issue or print. Existing platform PDF controls, web share, and explicit warning acknowledgment appear as applicable |
| 4 | Draft notice | `.ui-notice.ui-notice--warning` | Blossom | Explains offline desktop draft output |
| 5 | Message region | `.ui-error-text` · `.ui-hint-text` | Paper | Load, issue, or render failure; connection and draft-sync hints |
| 6 | Preview canvas | `.ui-preview-canvas` | Cream | Horizontally scrollable, 24px padded container holding every A4 page |
| 7 | A4 sheet | `.a4-pages` > `.a4-page` | Paper | 210×297 mm page at the payload margin; header, optional images, body, footer meta, QR area, page number |
| 8 | A4 variable warning | `.a4-warnings` | Paper | Ember text under the pages when header or footer variables are invalid |

The table above is the whole page. There is no toolbar, sidebar, metadata grid, medication list, audit panel, or document history. The navbar band is not repeated copy (§3.1). The preview canvas is the document's only container; the sheet carries the paper tone and the sole shadow. Orders 6–8 sit inside the canvas, not in sibling bands.

### 2.1 Role state

The server authorizes every preview by clinic, role, status, and doctor identity. Doctors can view their own prescriptions and unassigned drafts; nursing can view clinic prescriptions; secretaries can view issued prescriptions; administrators can view clinic prescriptions read-only. Only a doctor may sign an accessible draft.


### 2.2 Prescription status state

`draft`: authorized doctors can issue only online on an acknowledged, conflict-free draft revision. A draft has no issue number, issue time, or verification code. On desktop offline, use the draft marker and text-only placeholders in §3.5 and the existing desktop open/print actions. Never link a draft to the issued PDF endpoint or web share.

`signed`, `superseded`, and `voided`: show the immutable issued snapshot, original server number and issue date, readable code, QR and available pinned images. Preserve issued PDF actions, including desktop offline availability when the required authorized data is cached. No sign action or substitution from current branding/templates. Unknown status is not eligible for issued actions.

### 2.3 Surface state

For issued records, web/wasm renders download, print, and share. Share opens the browser sheet with a static title and absolute download URL, no PHI or local file. Cancellation, rejection or lack of support yields no message or navigation.

Desktop uses the existing app-managed viewer, native print dialog, and native destination chooser for saving issued copies. Offline draft open/print invokes the same action path with draft-only output. Only transport failure permits a fallback to authorized cached data; refusals never fall back. Missing or expired issued data requires reconnecting.

### 2.4 Denied, loading, empty, and error state

Session check in flight: the shell root renders `LoadingState` with the shortest label; no header, actions, or canvas.

No session: no page content renders; the effect replaces the route with the auth page.

Actor unresolved after the check: the minimal root renders the redirect label; no fetch result is drawn.

No role or no read permission: a static `Notice` Error with the access-denied title and body. No page header, subtitle, canvas, actions, or data fetch. This is presentation only; the preview endpoint independently refuses.

Preview fetch in flight: root plus `LoadingState`; no notice, action row, or sheet. Never leave stale clinical content beneath a spinner.

Preview fetch failed with no local fallback: `ErrorText` carrying the API message and the single back link to prescription history. No title, status, actions, or sheet; this is the no-current branch.

An authorized cache hit after a desktop transport failure displays the matching draft or issued preview. Without a hit, show the error and reconnect guidance.

`A4Preview` document parse or validation failure: header and actions still render; the canvas contains only the document error text. The page does not blank the patient header or substitute a sample document.

No medication lines: the sheet still renders header, footer meta, QR area, and page number. There is no empty-state card on the canvas.

## 3. Copy text

Every string is user-visible `es-EC`, quoted with final punctuation. Structural punctuation is copy. All prescription numbers use `No.`.

### 3.1 Chrome reference

The navbar is not this page's copy. Labels, session states, sync strings, and sign-out belong to `context/screens/done/Header.md` §3. This page supplies no public footer band and adds no chrome string.

### 3.2 Page header

| Element | Copy |
|---|---|
| Document title (`h1`) | `Vista previa A4 — {patient_name}` |
| Fallback for `{patient_name}` | `Receta` |
| Status label (`draft`) | `Borrador` |
| Status label (`signed`) | `Firmada` |
| Status label (`superseded`) | `Reemplazada` |
| Status label (`voided`) | `Anulada` |
| Status label (other) | `Desconocida` |
| Number fragment | `No. {rx_number}` |
| Subtitle separator | ` · ` |
| Header secondary action | `Volver a la receta` |

Subtitle order is status, number when issued, then server issue date when issued. A draft reads `Borrador` without an invented issue date.

### 3.3 Action row

| Element | Copy | Role / target |
|---|---|---|
| Sign and issue | `Firmar y emitir` | Primary, authorized draft online with current revision acknowledged and conflict-free; first request does not acknowledge warnings |
| Sign busy | `Firmando...` | Same control, disabled and `aria-busy="true"` while in flight |
| Acknowledge-warnings sign | `Firmar reconociendo las advertencias` | Secondary, draft and sign role, revealed only after the warning conflict |
| Download | `Descargar PDF` | Issued only; web uses `GET /api/prescriptions/{id}/pdf`, desktop uses its existing save chooser |
| Print | `Abrir PDF para imprimir` (web) · `Imprimir` (desktop) | Primary for issued copies; web opens the issued PDF inline in a new tab, desktop uses native print. Offline draft output is secondary and unissued. |
| Open | `Abrir PDF` | Secondary desktop action, including offline drafts; opens in the app-managed viewer |
| Share | `Compartir` | Secondary wasm only; Web Share sheet |
| Share title | `Receta médica` | `ShareData.title`; not visible on the page |
| Final filename | `{PatientName}-receta-{DD-MM-AAAA}-{DoctorName}.pdf` | Server `Content-Disposition` (FR-032) |

Sign and issued download never coexist. Open, print, share and warning acknowledgment stay Secondary. The header back action leaves the page.

### 3.4 Notices and messages

| Element | Copy |
|---|---|
| Offline draft notice | `Borrador sin emitir. No es una receta verificable.` |
| Pending draft sync or conflict | See `PrescriptionDetail.md` §3.2 |
| Load fallback, preview | `No se pudo cargar la vista previa.` |
| Parse fallback, preview | `No se pudo leer la vista previa.` |
| Parse fallback, prescription | `No se pudo leer la receta.` |
| Parse fallback, signed row | `No se pudo leer la receta firmada.` |
| Issue unavailable or result unconfirmed | See `PrescriptionDetail.md` §3.2 |
| Warning-acknowledgement message | `La plantilla tiene variables desconocidas.` |
| Document parse failure | `El documento no tiene el formato estructurado esperado.` |
| Header/footer variable warning | `Variables no válidas en la cabecera o el pie: {keys}` |
| Render failure | renderer or API error, unchanged |

The acknowledgment control appears only when the returned message contains `variables desconocidas`; the screen never guesses from a warning count. `{keys}` is the renderer's comma-separated list of unresolved keys.

### 3.5 Sheet text

| Element | Copy |
|---|---|
| Meta with number and date | `Receta No. {number:06} · {date}` |
| Meta with date only | `Fecha de emisión: {date}` |
| Offline draft marker | `BORRADOR — NO EMITIDO` |
| Readable code | `Código de verificación: {code}` |
| Printed signature rule | `Firma: ______________________________` |
| Medication line | `• {name} · {dose} · {route} · {frequency} · {duration} · {quantity} · {notes}` |
| Draft QR placeholder | `Código QR` |
| Draft image slots | `Logo` · `Imagen de la clínica` (or matching generic slot label) |
| QR image alternative | `Código QR de verificación` |
| Logo image alternative | `Logo de la clínica` |
| Image missing-data fallback | `Imagen: {caption}` |
| Page number | `Página {page} de {total}` |

The medication line and signature rule are renderer strings. The medication line drops empty fields and is omitted when both name and dose are empty. Letterhead, body, footer, and medication values are authorized clinical data, not copy.

### 3.6 Loading, access, and accessible names

| Element | Copy |
|---|---|
| Session-check loading label | `Cargando...` |
| Actor-resolution label | `Redirigiendo...` |
| Preview loading label | `Cargando vista previa...` |
| Access-denied title | `Acceso denegado` |
| Access-denied body | `No tienes permiso para ver esta receta.` |
| Error-state back link | `Volver a recetas` |
| Canvas accessible name | `Vista previa de la receta` |
| Page-number visually hidden prefix | `Página` |

The QR and logo alternatives are §3.5. The canonical back action label is §3.2; the error-state link is the one above.

## 4. Displayed information

### 4.1 What the screen shows

| Element | Source | Value shown |
|---|---|---|
| Document title | `preview` signal, `api::PrescriptionPreview.variables` entry with key `patient.name`; fallback at `main.rs:5144-5149` | The authorized patient's full name, or `Receta` when the pinned set lacks the entry |
| Status label | `preview.status` through `prescription_status_label` (`main.rs:4329-4337`), target `PrescriptionStatusBadge` | The status label from §3.2 |
| Number and issue date | Authorized issued snapshot | Clinic number and server issue timestamp; omitted on drafts |
| Back target | `preview.id` | Detail route for the same prescription |
| Sign eligibility | Existing role and draft authorization, connection, current revision acknowledgment and conflict state | Unavailable when disconnected, pending, or conflicted |
| Acknowledgment control | local `needs_ack`, set when the sign error contains `variables desconocidas` | Secondary acknowledgment control after a warning conflict |
| Sheet structure and values | `preview.doc_json` through `forms::parse_document`, every `preview.variables` pair keyed by `key` | Pinned version's letterhead, body, footer, images, colors; resolved variable text |
| Medications | `preview.medications` (`Vec<MedicationBlock>`) | Medication lines in body order |
| Page margin | `preview.margin_mm`, clamped 5–40 in `paginate_document` | Per-page padding on the 210 mm sheet |
| Logo and images | Authorized pinned image data | Actual available pinned assets for issued records; offline drafts use text-only placeholders even when assets are cached |
| QR and readable code | Authorized issued snapshot and verification data | Actual QR and readable code on issued records; offline draft QR slot is text only and carries no verification data |
| Page count | computed `layout.pages.len()` in `forms::paginate_document` | Current page and total |
| Variable warnings | `resolve_text` warnings over letterhead doctor, clinic, and footer | List of unresolved keys |
| Download URL | `preview.id` formatted as `/api/prescriptions/{id}/pdf` | Current prescription's PDF endpoint |
| Share URL | browser origin plus the download URL | Absolute download URL; no PHI |

Drafts use actual saved clinical content, medications and layout; issued records use the immutable authorized snapshot on both platforms. A cache hit does not change the document's lifecycle.

### 4.2 Hard rules

- The server is the authorization boundary. The client gates (`can_read_prescriptions`, then `can_sign_prescriptions` plus `draft`) only select controls; they never grant read, sign, or PDF access. A refusal renders the API error and does not alter the sheet or navigate.
- Signed, superseded, and voided documents are immutable here. The screen renders the pinned `doc_json` and its variables and offers no edit, reorder, re-sign, void, supersede, version-regenerate, or template-pin control. Corrections happen on the detail route.
- A4 is a projection: 210×297 mm, configured margin, page breaks, repeated header and footer, embedded sheet typography. `pdf::render` is authoritative for the issued PDF. Never state or imply byte-identical output; never add a client-side PDF renderer (D-01; FR-022, FR-030).
- Web streams the issued PDF. Desktop reuses the existing renderer and native actions; preserve authorization, retention and cached issued PDF behavior. Do not add a second renderer, viewer, or stored copy.
- No automatic PDF action on load, issue, or sync. Open, print, download and share are explicit.
- Offline desktop draft preview and explicitly opened or printed draft PDFs show `BORRADOR — NO EMITIDO` and text-only labels for each rendered QR, logo and image slot, including repeated slots. Even with cached assets, omit real image bytes, QR data, verification code/link, final number and issue time. Keep actual clinical text and layout. Reconnect syncs edits only; the issued PDF endpoint rejects drafts.
- The QR payload is the verification URL only and the image comes from `qr_data_url`; never encode patient name, cédula, diagnosis, medication, or prescription id. Never render a verification seal or a code the payload does not carry.
- No PHI in the URL: the route carries only the opaque id; share is a static title plus that URL. The FR-032 filename carries patient and doctor names server-side and is never constructed into a route, query, share title, or log line.
- At most one filled action: online issue or issued download. Acknowledgment, open, print and share are Secondary.
- No signature or stamp image, upload, slot, preview, or metadata (D-06). The footer's printed signature rule is text; the doctor signs paper. No signature-styled control exists here.
- No billing, price, trial, plan, entitlement, or `sync_locked` copy or state (D-04). This page has no plan surface.
- No rich text, `contenteditable`, formatting toolbar, or HTML document source (D-21). The sheet is generated from structured `doc_json` plus plain values.
- Never claim share or print success, generation, synchronization, or a number the payload does not carry. Errors stay inline; there is no toast, modal, or silent page replacement.
- No new route, endpoint, role, permission, PDF renderer or native integration. Preserve desktop action cancellation, document lifetime and cleanup.
- The route param is the only identifier. Missing or blank id, unknown id, and foreign-clinic id are server errors rendered in the message region, not a local empty document.

### 4.3 Dynamic states

| State | Screen behaviour |
|---|---|
| Session check in flight (`checked == false`) | Shell root only, `LoadingState` with `Cargando...`; no header, actions, or canvas |
| No session | Effect replaces the route with the auth page; no preview content renders |
| Actor unresolved (`actor == None`) | Shell root only, label `Redirigiendo...`; no navigation and no fetch result drawn |
| No role or read permission | `Notice` Error, `Acceso denegado` plus `No tienes permiso para ver esta receta.`; no canvas, no actions |
| Preview fetch in flight | Root plus `LoadingState` with `Cargando vista previa...`; no actions and no empty sheet |
| Draft, doctor | Assigned owner or doctor reviewing an unassigned draft can issue only online on a synchronized, acknowledged revision; another doctor's assigned draft is denied |
| Draft, doctor, sign busy | Sign control disabled, label `Firmando...`, `aria-busy`; no second dispatch from it; canvas stays; failure replaces the busy state |
| Draft, doctor, warning conflict | Sign error message plus acknowledgment secondary control; sign primary stays enabled; acknowledgment re-dispatches with acknowledgment true |
| Draft, other authorized reader | Read-only canvas and back action; no sign. Desktop offline draft open/print uses draft-only output |
| Signed, superseded or voided | Immutable issued snapshot, actual server metadata, code, QR and available pinned assets; existing issued PDF actions where available |
| Unknown status | `Desconocida`; no issue or issued PDF action |
| Offline desktop draft | Draft notice and `BORRADOR — NO EMITIDO` with text-only QR/logo/image placeholders; open and print use the same marked output |
| Offline desktop issued | Authorized cached records open read-only with real issue metadata, pinned content and assets, QR, and issued PDF support; reconnect if missing or expired |
| Native action or render failure | `ErrorText`; no partial output or false success |
| Preview load error, no local fallback | `ErrorText` with the server or API message, or the load fallback; `Volver a recetas`; no title, actions, or canvas |
| Transport error, authorized cache hit | Show matching draft or issued content; never substitute a draft for an issued record |
| Preview parse or validation error | Header and action row render; canvas is replaced by the document error text; retry means leaving and reopening, not an in-page button |
| Issue success | Confirmed server result refreshes the issued sheet without auto-opening a PDF |
| Disconnect after issue request | Keep result unconfirmed; fetch state or retry the same request. Never sign locally or enqueue a transition |
| Sign failure | Sign leaves busy state; message shows the API error; draft status and eligibility remain; the acknowledgment control appears only for the unknown-variables conflict |
| Download, open or print | Web opens the issued endpoint; desktop invokes existing native actions. Honor cancellation; opening a dialog is not physical print success |
| Share | Wasm opens the Web Share sheet with `Receta médica` and the absolute download URL; cancel, reject, or unsupported exits silently. Desktop has no share control |
| Narrow viewport or zoom | Canvas scrolls horizontally; the sheet keeps 210 mm width and is never scaled, reflowed, or cropped by the page |

## 5. Style

Every value is a `context/Design.md` token declared in `persona-sanus/assets/main.css` `:root`. The A4 document keeps its own print geometry and embedded fonts; the surrounding shell uses the product tokens only.

### 5.1 Color

| Use | Value | Token |
|---|---|---|
| Page canvas, header and action band | `#ffffff` | `--color-paper` |
| Page title, subtitle, action labels | `#061d29` | `--color-ink` |
| Back action text and outline | `#425d6d` | `--color-mist` |
| Hairline between header, actions, and canvas | `#e5e7eb` | `--color-hairline` |
| Primary sign/download fill | `#006e75` | `--color-deep-teal` |
| Primary hover fill | `#0b978e` | `--color-bright-teal` |
| Preview canvas wash | `#fffded` | `--color-cream` |
| Draft notice surface | `#ffc3e6` | `--color-blossom` |
| Notice and error text | `#4d0037` | `--color-plum` |
| Focus ring | `#006e75` | `--color-deep-teal` |
| Focus halo | `rgba(185,255,232,0.55)` | mint glass at 55% |

The A4 sheet itself is Paper. Its letterhead colors come from the pinned `doc_json` (`theme` / `letterhead.colors`), not from this page's tokens; the spec must not recolor a doctor's document. Never `#000000` on the shell. No chromatic border: the canvas seam and card edges are `--color-hairline` only.

Measured contrast: Ink/Paper 17.28:1 · Mist/Paper 6.96:1 · Paper/Deep Teal 6.02:1 · Plum/Blossom 10.36:1. The draft marker is Plum text on Paper, not colour alone.

### 5.2 Typography

| Element | Family | Weight | Size / line-height |
|---|---|---|---|
| Page title (`h1`) | `--font-mint` | 500 | 22px / 1.22, Ink |
| Subtitle | `--font-mint` | 400 | 14px / 1.5, Mist |
| Primary sign/download label | `--font-mint` | 500 | 16px / 1.22 |
| Secondary action label | `--font-mint` | 500 | 16px / 1.22 |
| Draft notice | `--font-mint` | 400 | 14px / 1.5, Plum; title 500 |
| `ErrorText` / `HintText` | `--font-mint` | 400 | 14px / 1.5, Plum / Mist |
| Canvas accessible name | visually hidden | 400 | 14px |
| A4 document | embedded document typography | — | 210 × 297 mm projection |

No `--font-grenette` on the shell: this is an application surface, not a marketing opener. The document's own typography is the pinned template's; it is not page chrome and must not be restyled by this screen.

### 5.3 Geometry

- 4px base. `PageShell`: 48px top, 80px bottom, 24px inline; `.ui-container` max 1200px; `.ui-stack` 24px gap. The canvas width is the available container width, not a fixed 1200px.
- Page header: flex row, space-between, align start, wrap, 16px gap; subtitle 4px below the title; the Secondary back action sits at the far end with the shared button box, 12px × 24px padding, 8px radius.
- Action row: `ActionRow`, 12px gap, wraps, 16px top margin; Primary and Secondary share the 8px radius and 12px × 24px box; one Primary maximum. The acknowledgment control joins the row only after the conflict.
- Draft notice: 24px radius, 20px padding, 12px icon gap, 20px Alert glyph; full card width.
- Preview canvas: 24px padding, 24px radius, Cream `#fffded`; horizontally scrollable when the sheet is wider than the viewport; no nested card, no second shadow.
- A4 sheet: 210 mm × 297 mm, 8px radius, Paper, `--shadow-paper`, `aspect-ratio: 210 / 297`; margin from `preview.margin_mm` (5–40 mm clamp), repeated header/footer, page breaks from `forms::paginate_document`; pages stack with a 16px gap. The sheet is never scaled to fit: 1 mm stays 1 mm, so a 210 mm page is roughly 794 CSS px at 96 dpi.
- Status and number line: 14px Mist, separated by ` · `; the number uses the same 6-digit padding as the PDF (`{number:06}`).
- Elevation: flat shell; the single `--shadow-paper` belongs to the A4 sheet. No button, notice, or canvas shadow.
- Responsive: below 760px the header stacks its back action under the title; the action row wraps; the canvas keeps horizontal scroll and 24px padding; 320px never forces the sheet to shrink or crops its right edge without a scroll affordance.

### 5.4 Iconography and imagery

Line icons only, 1.5px stroke, 20px default. Controls use text labels. Actual logo and QR images are authorized issued sheet content with §3.5 alt text. Draft placeholder labels never imitate an image or QR glyph.

## 6. Accessibility

- Landmarks: the shell navbar is the banner (`Header.md`); `PageShell` is the page content. The header is a labelled `header`, the action row a plain group, the canvas a labelled region (`aria-label` `Vista previa de la receta`), and the A4 pages are document content inside it. Do not mark each page as a separate landmark.
- Headings: exactly one `h1`, `Vista previa A4 — {patient_name}`, from `PageHeader`. There is no `h2` on this page; if a help/notice block is added, it needs a real heading level, not a styled paragraph. No skipped level.
- Tab order: back → applicable primary → acknowledgment if present → platform open/print/share → canvas when keyboard scrolling is needed. Sheet pages, images and QR are not focusable.
- Focus: shared utility — `outline: 1px solid var(--color-deep-teal); outline-offset: 2px; box-shadow: 0 0 0 3px rgba(185,255,232,0.55);` — on every action substitutes and on the scrollable canvas when it is focusable. Visible against Paper and Cream.
- Names: each action is its visible label; no icon-only control. `aria-busy="true"` on the sign control while `signing`; the label becomes `Firmando...`. The download and print links announce their target file. The share button names the share sheet, not "share" alone in a way that hides the PDF target.
- Status: draft notice and `BORRADOR — NO EMITIDO` are real text. Colour never carries draft, issue, or error state alone.
- Errors: load/render/sign failures are `ErrorText` with `role="alert"`; they are inserted, not focus-moved. The header keeps the authorized patient name only after the payload resolved; a failed load renders no invented name.
- Expose lifecycle, number and issue date when issued, readable code, draft marker where applicable, and page count as accessible text. QR alt text is `Código QR de verificación` and does not replace the readable code.
- Web download and print use anchors. Desktop native actions and share use labelled buttons. Keyboard activation works without a pointer; no focus trap.
- Reduced motion: no page animation; the shared spinner is the only motion and stops under `prefers-reduced-motion: reduce`.
- Zoom/reflow: at 200% and 320px the header/actions reflow; the A4 sheet does not reflow into a fake responsive document, but the canvas scrolls in both axes with keyboard access and a visible focus ring. The page never clips the sheet without a way to scroll.

## 7. Implementation notes

The A4 preview uses the shared document layout. Online issuance refreshes the issued preview; offline draft PDF actions use the same draft marker and text-only slots as the sheet.

Use `specs/done/68-BP-online-first-prescriptions.md` §3 to verify draft preview and native PDF actions offline with logo/image bytes already cached, explicit issue after reconnect, and offline viewing of a server-issued record with actual metadata, QR and available pinned assets. Retain applicable native-action and issued-render requirements of 50-AX and 65-BM without their pre-68-BP issuance assumptions.

- Do not add a second primary, automatic PDF action, alternate PDF integration, or draft access through the issued endpoint. No fake codes, numbers, issue times or success claims, PHI in URLs/QR/share/logs, edit or lifecycle-transition controls (except issue), signature/stamp imagery or billing here.

## 8. Spec references

| Spec | Connection |
|---|---|
| `specs/done/15-O-ui-tokens-actions-and-formatting.md` | `15-O` supplies the tokens, `Button`, `LinkAction`, and format helpers (`prescription_status_label`) the preview actions use. |
| `specs/done/16-P-ui-forms-feedback-and-layout.md` | `16-P` supplies `PageShell`, `PageHeader`, `ActionRow`, `Notice`, `ErrorText`, `HintText`, and `LoadingState` the sign/download states render. |
| `specs/done/18-R-ui-domain-and-billing.md` | `18-R` builds `PrescriptionStatusBadge` vocabulary only; this page renders the status as `PageHeader` subtitle text, not a badge, and shows no `SyncStatusIndicator` (FR-043 lives in the navbar). |
| `specs/done/23-W-ui-prescriptions.md` | Historical preview surface and one-primary rule; its issuance guidance is superseded by 68-BP. |
| `specs/done/68-BP-online-first-prescriptions.md` | Online issue, offline draft copy, and read-only synced issued preview. |
| `specs/done/25-Y-ui-legacy-css-cleanup-and-docs.md` | `25-Y` removes legacy page-ID selectors so the adopted preview runs only on `.ui-*` classes. |

