# intermed.ec — TemplateEdit (`/templates/:id/edit`)

| Field | Value |
|---|---|
| Source | `context/sitemap.md` §1.2 (`/templates/:id/edit` — Template forms; Owner doctor, Administrator for master), §2 (roles), §3 flow 3 (personal template) and flow 9 (image upload), §4 M1; `context/PRD.md` FR-020–FR-024, FR-040–FR-043, FR-080–FR-085, D-01, D-04, D-06, D-07, D-21; `context/Design.md` (Tokens — Colors, Typography, Spacing & Shapes; Form Input and Textarea; Primary Action Button; Outlined Secondary Button; Elevation; Imagery; Do's and Don'ts); `UI_COMPONENT_LIBRARY_REUSABLE_UI_PLAN.md` step 14, Page adoption row `TemplateEdit` (line 226), primitives `PageShell`, `PageHeader`, `Notice`, `SectionCard`, `FormGrid`, `ActionRow`, `Button`, `ButtonLink`, `TextField`, `TextAreaField`, `SelectField`, `ErrorText`, `HintText`, `ConfirmPanel`, `LoadingState`; `context/screens/INDEX.md` §2.3 |
| Component | `TemplateEdit` — `persona-sanus/src/main.rs:3788-4046` (`#[component]` at `:3787`); fills the document through `forms::TemplateDocumentForm` — `persona-sanus/src/forms.rs:636-964`; calls `api::fetch_template` (`api.rs:808`), `publish_template_dispatch` (`main.rs:1063`), `api::archive_template` (`api.rs:871`); labels from `template_owner_label` (`main.rs:4241`) and `template_status_label` (`main.rs:4223`); planned primitives live in `persona-sanus/src/ui/` (that directory is planned, not shipped) |
| Route | `/templates/:id/edit` — `Route::TemplateEdit { id: String }` (`persona-sanus/src/main.rs:80-81`); authenticated shell; `checked` false shows the shell loading state; a missing session is replaced with `/login` (`Route::AuthPage {}`); `Me::can_manage_templates()` is false for `nursing`, `secretary`, and no role, which get the denial; no query parameters; the route id is the only URL value |
| Layout | Inside `#[layout(Navbar)]` (opens at `main.rs:51`, never closed, so every authenticated route wears it). `PageShell id="templates-page"` → `.ui-page` → `.ui-container.ui-stack`: 48px top padding, 80px bottom, 24px inline, 24px stack gap. Paper canvas; archived Warning is a Cream band; flat elevation. No full-bleed exception |
| Locale | `es-EC` on every string; `receta` and `cédula` keep Ecuador spelling; dates `DD-MM-AAAA`; 24-hour time; `·` joins subtitle and variable labels |
| Status | Implemented editor with online image upload for an owning doctor or administrator editing a clinic master (spec 48-AV). Server authorization, shared clinic quota and publish-time asset pins remain authoritative. |

The editor for one reusable prescription template. It edits a doctor's own template, or a clinic master as Administrator, and changes only the template document. This file freezes region order, copy, geometry, and states for the shipped component; it introduces no route, endpoint, table, column, role, permission, or field.

> D-24 target (not implemented): branding, variables and margins cannot suppress, substitute for or obscure the mandatory blocks or their signature/stamp areas. Reject issuance and correction if the selected layout cannot render required content legibly; see PRD FR-020–024 and FR-034.

## 1. Purpose

The screen performs five jobs, in order:

1. **Identify.** Name the template from `model.name` and state its ownership and life cycle: `Plantilla del médico` or `Maestra de la clínica`, then `Borrador`, `Publicada`, or `Archivada`.
2. **Fill the header.** Edit the letterhead logo selection, doctor and clinic details, primary and accent colors, and A4 page margin.
3. **Shape the document.** Edit the body and footer as plain text, and insert a supported variable token at the end of the body.
4. **Attach structured content.** Upload a JPEG/PNG online when authorized, select a ready clinic library image into an image slot, and edit captions or medication rows.
5. **Gate the life cycle.** Save a draft, publish that saved draft as an immutable version that pins its asset ids, or archive after a two-step confirmation.

It never renders:

- Patient PHI. It edits a reusable template, not a patient record: no patient name, cédula, diagnosis, medication, image, or prescription content. The route carries only the opaque template id; no PHI appears in a URL, QR, marketing copy, or audit metadata.
- Billing, price, trial, plan, entitlement, invoice, or `sync_locked` copy (D-04).
- A signature or stamp image, upload, slot, or preview (D-06). The footer holds plain text, including a printed signature line; the doctor signs paper.
- A rich-text editor, WYSIWYG surface, formatting toolbar, `contenteditable`, or HTML rendering (D-21). Body and footer are plain textareas; the document is structured JSON.
- An image delete control, second asset endpoint, version history, preview canvas, patient picker, PDF action, or unarchive action.
- More than one filled teal action: the sole Primary is `Publicar versión`, disabled until a saved draft id exists. Archived and denied states render none.

## 2. Structure

One Paper column in a 24px stack. Header and archived notice mount before the editor; the editor is one form; feedback follows the form; the page action row closes the view. Archived replaces the form **and** that action row with the Warning notice. The confirmation panel is transient and belongs to the page action row.

| Order | Region | id / class | Band tone | Contents |
|---|---|---|---|---|
| — | Navbar (layout) | `#navbar` · `header.ui-navbar` | Paper | Owned by `context/screens/done/Header.md`; identity, sync indicator, sign-out only |
| 1 | Page shell | `#templates-page` · `div.ui-page` > `.ui-container.ui-stack` | Paper | Width, 24px stack gap, 48px top and 80px bottom padding, 24px inline |
| 2 | Page header | `.ui-page-head` · `h1.ui-page-title` · `p.ui-page-subtitle` · `.ui-page-head-actions` | Paper | Title `model.name`; subtitle owner/status; Secondary `Vista previa`, `Volver` |
| 3 | Archived notice | `.ui-notice.ui-notice--warning` | Cream | `La plantilla está archivada y no admite cambios.`; no action. Archived only; replaces orders 4–7 |
| 4 | Document form | `div.ui-template-editor` holding four `SectionCard`s | Paper | Membrete, Cuerpo, Imágenes, Medicamentos; form actions close this region |
| 5 | Form actions | `.ui-actions` | Paper | Secondary `Guardar borrador`; `Guardando...` while busy |
| 6 | Feedback | `.ui-notice.ui-notice--success` · `.ui-error-text` | Paper | One positive `Notice` or one `ErrorText` |
| 7 | Page actions | `.ui-actions` | Paper | Primary `Publicar versión`; Secondary `Recargar`; Danger `Archivar plantilla` |
| 8 | Archive confirm | `ConfirmPanel` | Cream | Message, confirm, cancel; renders only after the Danger trigger |

Orders 3 and 4–7 are mutually exclusive. Order 8 belongs to order 7. Nothing is horizontally scrollable.

### 2.1 Session, role, and authority

| State | What changes | What stays |
|---|---|---|
| Session check in flight (`!checked`) | `PageShell` plus `LoadingState` `Cargando...` | Root id `templates-page` |
| No session after the check | `navigator.replace(Route::AuthPage {})`; no editor | Route match is transient |
| `user` present, `actor` unresolved (`None`) | `LoadingState` `Redirigiendo...`; no fetch | Root id |
| No role, `nursing`, `secretary` | Denial `PageHeader`: `Acceso denegado` / `Solo doctor y administrador pueden editar plantillas.`; Secondary `Volver a plantillas` | No form, actions, fetch, or archived notice |
| `doctor`, own template | Full header, form, feedback, page actions | Publish enabled only with `saved_draft` |
| `doctor`, clinic master | No upload control; server refuses template-scoped uploads and writes | Reading a clinic master does not grant edit authority |
| `administrator`, clinic master | Same editor; writes succeed | Editing a doctor-owned template is refused server-side |
| `administrator`, doctor-owned template | Load refusal (`Plantilla no encontrada.`) plus `Volver a plantillas`; a desktop cached copy may paint, but writes fail | No optimistic edit or archive |

The client gate only selects the visible screen (`Me::can_manage_templates()`, `api.rs:68-70`). The server re-runs `service::template_access` (`service.rs:1247-1273`) on every read and write: administrator and nursing read clinic masters, a doctor reads own and clinic masters, and a write requires Administrator or the owning doctor. A refusal never navigates.

### 2.2 Template, draft, and content state

| State | What renders | What is fixed |
|---|---|---|
| Archived (`model.status == "archived"`) | Header subtitle ends `Archivada`; Cream Warning notice. Form, Save, Publish, Reload, and Archive are absent; `Vista previa` and `Volver` remain | Root id and header shape. No unarchive control or endpoint exists |
| Published, draft present | Base is the draft `doc_json`; `saved_draft` holds its id; Publish enabled; the form's saved pointer is that draft | The published version stays current until Publish |
| Published, no draft | Base is `current_version`, else the first version, else `forms::default_document_json`; `saved_draft` is `None`; Publish disabled | First Save creates a new draft; Publish never promotes the current one |
| Draft template, no versions | Default document (default letterhead, variable sample text, one empty medication row), margin 15; Publish disabled | Save creates version 1 with status `draft` |
| Unrecognized version status | Base is the first version; `saved_draft` stays `None`; Publish disabled | No guessed draft |
| Malformed `doc_json` | `ErrorText` replaces the editor; no editable default or Save action | The saved document is not overwritten |
| Unknown variables | No editor warning, no inline mark, no publish block; text is stored as typed | Warning belongs to preview and pre-signing (`Variables no válidas`) |
| Asset pending or missing | Only ready library images appear as new selections | Publish refuses a non-ready, deleted, cross-clinic or unavailable id |
| Quota full | Shared used/limit count remains visible; upload surfaces the server quota error | Save and Publish remain independent of the quota |

A saved desktop draft takes precedence over `draft.or(current_version).or(versions.first())`. `forms::template_theme_margin` clamps the saved theme's `margin_mm` to 5–40 and defaults to 15 only when no theme exists. Parse failure shows an error. Zero medications or zero image slots is valid.

### 2.3 Save, publish, and archive

| Action | Idle | Busy | Success | Failure |
|---|---|---|---|---|
| Save draft | Secondary `Guardar borrador` | Disabled, label `Guardando...` | In-form `Borrador guardado.`; `on_saved` stores the version id in `saved_draft`; Publish enables | Error text; typed document stays; `saved_draft` unchanged |
| Publish | Primary `Publicar versión`; disabled without `saved_draft` | Target disabled `Publicando...`; shipped has no publishing signal | Success `Notice`; `saved_draft` cleared; `generation += 1`; template refetched; Publish disabled again | Error `ErrorText`; `saved_draft` kept; Publish enabled for retry |
| Archive | Danger `Archivar plantilla` | Target `ConfirmPanel` `busy` disables confirm and cancel; shipped has none | Success `Notice`; `saved_draft` cleared; archived model replaces the form and the whole action row | Error `ErrorText`; target panel remains open; nothing changes locally |

Publish sends exactly `saved_draft`, never `current_version_id` and never a new version id. Saving validates, serializes, and sends `PUT /api/templates/{template_id}/versions/{version_id}` for that draft; with no draft it creates one through `POST /api/templates/{template_id}/versions`. Publish does not create a version: it marks the draft `published` and makes it current. Editing after publish needs a new Save and a new Publish. Editing before Save leaves the current draft id; there is no dirty state.

### 2.4 Web, desktop, and offline surfaces

| Surface | Behaviour |
|---|---|
| Web/wasm | Load, save, publish, and archive call the API. Transport failure paints in the feedback slot; no queue |
| Desktop online | `Guardar borrador` saves the actor-scoped local draft. `Guardar en servidor` explicitly reconciles the saved local copy through the authorized version API |
| Desktop load failure | An authorized local template and saved draft can reopen without the server. The restored session and local clinic/owner checks remain required |
| Desktop save failure or offline | An atomic local save retains document, margin and captured server baseline without a version mutation in the outbox. A write failure keeps the unsaved form and prior durable draft |
| Desktop publish offline | A local unsynced draft cannot publish or enqueue publication. An existing server-saved version still uses the existing publish dispatch; existing outbox rows are retained |
| Desktop archive offline | `api::archive_template` is called directly. There is no local archive branch or outbox operation; it fails with the transport message and nothing changes |
| Loading and denial | Loading renders `PageShell` plus `Cargando...`; `actor == None` renders `Redirigiendo...`; denial renders the `PageHeader` and `Volver a plantillas`. None paints a form or page action row. Load failure without cache paints `ErrorText` and that back link, with no `h1` |

Spec 47-AU supersedes the earlier desktop behavior described elsewhere in this document. A saved local draft takes precedence over server versions in the editor. `Borrador guardado localmente.` and `Borrador local sin guardar en el servidor.` distinguish local persistence from server acceptance. The local draft survives navigation, restart and cache eviction. Reload waits for the saved document before mounting the form. Malformed documents show an error instead of an editable default.

Explicit server save compares the captured version identity and revision before updating or creating a server draft. Changed, unavailable or archived server state preserves the local copy and reports an actionable error. Only successful server save clears the local unsynced marker. The local preview uses that same saved document and margin; it is not a published or final version. Full desktop acceptance evidence remains tracked in spec 47-AU.

Spec 48-AV adds `FileField` in the image section only for the owning doctor or an administrator editing their clinic master. The picker accepts JPEG/PNG and shows the 10 MB limit. The shared clinic used/limit count excludes logos. Upload uses the existing `/api/assets` path with `templateId`; the server checks template write authority and archived state before processing the file, then derives asset owner and clinic from the authenticated actor through the existing upload service. Generic administrator clinic-library upload and administrator-only logo authorization stay unchanged.

The picker is disabled during upload and while offline. A reachability check also rejects a disconnect after the picker opens; no upload is queued. Progress and success use a status region; read, validation, permission, storage and quota errors remain visible without changing the form. Cancelled selection performs no operation. Success refreshes only the library resource, not the form or template. The returned ready image becomes selectable through the existing slot controls. Upload does not save, select or publish automatically. Unsaved text, margins, captions and medication values remain intact.

When the editor reports offline, `Comprobar conexión` checks server reachability without remounting the form. A successful check refreshes the library and enables the picker; a failed check retains all fields and reports that no image was queued. The check is disabled while in progress.


## 3. Copy text

All strings are `es-EC`, quoted with punctuation. Dynamic values are prose. Chrome strings belong to `context/screens/done/Header.md` §3.

### 3.1 Page header

| Element | Copy | Target |
|---|---|---|
| Page title (`h1`) | `{model.name}` | — |
| Subtitle, doctor-owned / clinic master / unknown | `Plantilla del médico · {status}` / `Maestra de la clínica · {status}` / `Plantilla · {status}` | — |
| Status labels | `Borrador` / `Publicada` / `Archivada` / `Desconocido` | — |
| Secondary header action | `Vista previa` | `/templates/{id}/preview` |
| Secondary header action | `Volver` | `/templates` |

### 3.2 Editor sections and fields

| Element | Copy |
|---|---|
| `Membrete` section `h2` and labels | `Membrete` · `Logo de la clínica` · `Color principal` · `Color de acento` · `Márgenes (mm)` · `Datos del médico` · `Datos de la clínica` |
| Logo empty option | `Sin logo` |
| Asset option label | `{original_name}`, else `Imagen {first 8 characters of id}` |
| `Cuerpo` section and fields | `Cuerpo` · `Variable` · `Insertar variable` · `Pie de página` |
| Body textarea accessible name | `Cuerpo de la receta` |
| Variable option | `{variable_label} — {key}` |
| `Imágenes` section and fields | `Imágenes` · `Imagen` · `Sin imagen` · `Leyenda` · `Quitar imagen` · `Agregar imagen` |
| Image library hint | `Elige imágenes de la biblioteca de la clínica. La biblioteca admite una imagen en esta versión.` |
| `Medicamentos` section and fields | `Medicamentos` · `Medicamento` · `Dosis` · `Vía` · `Frecuencia` · `Duración` · `Cantidad` · `Notas` |
| Medication controls | `Quitar medicamento` · `Agregar medicamento` |
| Save controls | `Guardar borrador` · `Guardando...` |

Variable labels come from `forms::variable_label` for the 14 supported keys. No field renders a `placeholder`; the labels above are the only names. `Variable` and `Cuerpo de la receta` are target accessible names for controls that shipped unlabeled, not new fields.

### 3.3 Page actions, notices, and redirects

| Element | Copy | Kind |
|---|---|---|
| Publish | `Publicar versión` | Primary |
| Publish busy | `Publicando...` | Primary, disabled |
| Reload | `Recargar` | Secondary |
| Archive trigger | `Archivar plantilla` | Danger |
| Archive confirmation | `La plantilla archivada no admite cambios.` | panel copy |
| Archive confirm / cancel | `Confirmar archivounces` / `Cancelar` | confirm / cancel |
| Archived notice | `La plantilla está archivada y no admite cambios.` | Warning |
| Success messages | `Borrador guardado.` / `Versión publicada e inmutable.` / `Plantilla archivada.` | success |
| Desktop local-save success | `Borrador guardado localmente.` | local persistence, not server acceptance |
| Desktop unsynced status | `Borrador local sin guardar en el servidor.` | Warning |
| Explicit server save | `Guardar en servidor` / `Borrador guardado en el servidor.` | Secondary action / success |
| Desktop cache-read error | `No se pudo leer el borrador local: {error}` | Error; no form |
| Session check / actor resolution | `Cargando...` / `Redirigiendo...` | status |
| Denial title / body | `Acceso denegado` / `Solo doctor y administrador pueden editar plantillas.` | heading / sentence |
| Denied or load-error back link | `Volver a plantillas` | Secondary link |

Validation strings (`El documento admite como máximo 10 imágenes.`, `Los colores deben usar el formato #RRGGBB.`, `El campo … supera el tamaño permitido.`), server strings (`La plantilla está archivada.`, `Una versión publicada es inmutable.`, `La plantilla referencia una imagen que no está disponible.`), and transport text paint verbatim in the error slot. §7 freezes `es-EC` fallbacks for English transport strings.

### 3.4 Warning owned by preview

| Element | Copy | Where |
|---|---|---|
| Invalid-variable warning title | `Variables no válidas` | `/templates/:id/preview`, `Notice` Warning |
| Invalid-variable warning detail | `Variables no válidas: {keys}` | preview document warning line |

Neither string paints here. Publishing does not check variables; the warning exists before signing an issued prescription.

## 4. Displayed information

### 4.1 What the screen shows

| Element | Source | Value shown |
|---|---|---|
| Template identity | `template: Signal<Option<api::Template>>` set by `api::fetch_template(&load_id)` (`api.rs:808`) | The `api::Template` row; `model = template()` |
| Page title and subtitle | `model.name`; `template_owner_label(&model.owner_type)` plus `template_status_label(&model.status)` | The stored name, then the two labels from §3.1 joined by ` · ` |
| Draft id | `model.versions.iter().find(status == "draft")` | `saved_draft: Signal<Option<String>>`; also the form's `version_id` prop |
| Base version | `draft.or(model.current_version).or(model.versions.first())` | Source of `initial_doc` and margin |
| Initial document | saved local draft on desktop, otherwise `base.doc_json`, otherwise `forms::default_document_json()` for a template without versions | Parsed `TemplateDocument`; malformed JSON shows an error without an editable default |
| Initial margin | `base.theme` via `forms::template_theme_margin` (`forms.rs:966`) | 5–40 mm; default 15 |
| Archived flag | `model.status == "archived"` | Hides the form and the page action row |
| Form key | `{model.id}-{generation}` | Remount key; `generation` increments on Reload and publish success |
| Assets | `use_resource(api::fetch_assets)` (`api.rs:923`) → `AssetLibrary.assets` (`AssetRow`, `api.rs:878-890`) | Option ids, labels, kinds; no thumbnails |
| Library quota | `AssetLibrary.quota` | Shared used/limit count; one non-deleted image per clinic, logo excluded; server enforces upload quota |
| Letterhead | `document().letterhead` (`forms.rs:43-49`) | Logo id, doctor and clinic text, primary and accent colors |
| Body and footer | `document().body`, `.footer` | Plain text, including typed or inserted `{{key}}` tokens |
| Image slots | `document().images` (`Vec<ImageSlot>`, `forms.rs:58-64`) | Asset id and caption per row |
| Medications | `document().medications` (`Vec<MedicationBlock>`, `forms.rs:66-76`) | Seven plain-text fields per row |

The base is `doc_json` only. `variables_spec` is neither painted nor editable; the picker offers the canonical 14 keys in `forms::TEMPLATE_VARIABLES` (`forms.rs:11-26` Schlüssel).

### 4.2 Hard rules

- Server-side authorization is the boundary. The client `can_manage_templates()` gate is UX; reads authorize in `get_template`, writes in `template_access(..., write: true)`. Ownership is never inferred from the header or a cached copy.
- PHI stays out. A template is reusable clinical formatting, not a patient record: no patient name, cédula, diagnosis, medication, photo, or prescription paints, and no `forms::sample_values` entry appears. The URL carries only `template.id`.
- No billing, price, trial, plan, entitlement, invoice, or `sync_locked` copy or state (D-04). No signature or stamp image, field, upload, or preview (D-06); the footer is text. No rich text, `contenteditable`, toolbar, or HTML persistence (D-21).
- `doc_json` is structured JSON built from form fields by serde and validated by `forms::validate_document` (`forms.rs:136-178`) and `service::template_document`; it is never HTML. Limits: colors `#RRGGBB`, doctor and clinic details 4000 characters, body 40000, footer 4000, images 10, caption 500, medications 50, most medication fields 500, notes 1000.
- Publish requires an existing saved draft id and targets exactly that id. It never publishes `current_version_id`, never creates a version, and is disabled when no draft exists. Save updates only a server draft; a published version is immutable (`Una versión publicada es inmutable.`).
- Draft creation, draft updates and publication reject asset ids outside the actor's clinic, deleted assets and assets whose status is not `ready`. Publication pins every referenced image and letterhead logo, sorted and deduplicated, in the same transaction. Unavailable references return `La plantilla referencia una imagen que no está disponible.` without persisting the rejected draft change or pins.
- Image upload is online-only and uses the existing file input and asset service. Only the owning doctor or administrator editing a clinic master sees the control. New slot choices include ready images only. The clinic-wide quota is shared across all owners. No image upload is queued, and upload never saves or publishes the document. Delete remains on `/settings/clinic`.
- Archive is irreversible here: it sets `templates.status = "archived"`. There is no unarchive endpoint or control; versions and pins are not deleted. An archived template cannot save, publish, or archive again because the state hides every control.
- One filled action per viewport: `Publicar versión`, only while non-archived and `saved_draft` is `Some`. It is disabled, not hidden, when no saved draft exists. `Recargar` is Secondary; Save themes and every add/remove are Secondary except each remove, which is Danger.
- Save truth: web saves through the API; desktop saves atomically to an actor-scoped durable local draft without queuing a version mutation. Explicit server save reconciles the captured baseline and clears the unsynced marker only on success. An unsynced draft cannot publish. Existing server-saved publication and queued operations retain their existing dispatch and server authorization.
- Unknown-variable warnings are not this screen's job. The editor accepts any `{{key}}` text, and Publish never calls `forms::document_warnings`. `/templates/:id/preview` and the pre-signing check paint the warning.
- No version picker, history, diff, duplicate, rename, delete, unarchive, preview canvas, patient field, or PDF action. Reload is the only recovery control, and it still needs the API or desktop cache.

### 4.3 Dynamic states

| State | Screen behaviour |
|---|---|
| Session check in flight | `PageShell`, `LoadingState` `Cargando...`; no header, form, or actions |
| Signed out after the check | `navigator.replace(Route::AuthPage {})`; no content and no fetch |
| Actor unresolved, user present | `PageShell`, `LoadingState` `Redirigiendo...`; no fetch result |
| No role, nursing, or secretary | Denial `PageHeader` plus `Volver a plantillas`; no fetch, form, notice, primary, or archive |
| Doctor, own template | Header, form, page actions; Publish disabled until Save; all writes accepted |
| Doctor, clinic master | Header and form paint from the read; Save, Publish, Archive each surface `Plantilla no encontrada.`; no read-only badge is invented |
| Administrator, clinic master | Full edit; publish and archive accepted |
| Administrator, doctor-owned template | Load refusal plus back. A desktop cached copy may paint, but every write is refused; no local success is faked |
| Load failure, no cache | `ErrorText` with the API message; `Volver a plantillas`; no `h1`, form, or actions |
| Load failure, desktop cache hit | Authorized cached template and saved local draft reopen; local/unsynced state stays explicit; local Save does not need the server |
| Archived | Header subtitle ends `Archivada`; Cream Warning notice; no form, Save, Publish, Reload, Archive, confirm, or unarchive. `Vista previa` remains |
| Published with a draft | Draft is the base; `saved_draft` some; Publish enabled; Save updates that draft |
| Published, no draft | Current is the base, else the first version; `saved_draft` none; Publish disabled with unchanged label; first Save creates a draft |
| No versions | Default document and margin 15; `saved_draft` none; Save creates version 1 |
| Draft present at load | `saved_draft` some; Publish enabled immediately; editing does not clear it because there is no dirty gate |
| `saved_draft` none or some | None: Primary disabled, Save enabled. Some: Primary enabled and publishes that exact id |
| Saving, save success, save failure | `Guardando...` and Save disabled; then in-form `Borrador guardado.` and a set or updated draft id; or validation or API text, the old draft id, and unsaved fields still in the form |
| Publish cycle | Busy: target `Publicando...`, disabled, `aria-busy`; shipped has no signal. Success: `Versión publicada e inmutable.`, `saved_draft = None`, `generation += 1`, refetch, form remounts on the new current document, Publish disabled. Failure: error text, draft retained, Publish enabled, document unmodified |
| Reload | Unmounts the old form while the template and durable draft reload, then mounts the saved content and margin. Disabled unless status is `draft` or `published` |
| Archive idle and confirm | Danger `Archivar plantilla`; then `ConfirmPanel` with `La plantilla archivada no admite cambios.`, `Confirmar archivo`, `Cancelar`; no request until confirm |
| Archive busy, success, failure | Busy: target confirm and cancel disabled under `busy`; shipped has none. Success: archived template replaces the model, `saved_draft = None`, form and page actions disappear, Warning plus `Plantilla archivada.` Failure: error text, target panel remains open, model unchanged |
| Unknown variables | Accepted and saved; no inline mark; no publish block; warning only in preview or before signing |
| Parse error in initial doc | `ErrorText` and back navigation replace the editor. No default document can overwrite the malformed saved copy |
| Assets, library, and quota | Ready library images are selectable. Library errors are visible; upload refreshes only library options, preserving unsaved fields. Shared used/limit count excludes logos. A full quota surfaces the server error. Upload is hidden without ownership, disabled offline or busy, and never queued |
| Desktop offline save | Atomic durable draft save; `Borrador guardado localmente.`; no version mutation in the outbox. Failure retains unsaved fields and the previous durable copy |
| Desktop offline publish | Disabled for an unsynced local draft. Publication of an existing server-saved version retains the existing dispatch; no new publication targets a local-only version |
| Desktop offline archive | No local branch; transport error; editor and actions stay |
| Medication empty, add, remove, reorder | The section and `Agregar medicamento` remain for zero rows; add appends an empty seven-field row; remove drops that row and later rows shift up; no reorder control exists, so order is array order |

## 5. Style

Every value is a `context/Design.md` token already defined in `persona-sanus/assets/main.css` `:root`. No new color, font, icon package, CDN, webfont, or shadow.

### 5.1 Color

| Use | Value | Token |
|---|---|---|
| Canvas, cards, header, fields | `#ffffff` | `--color-paper` |
| Titles, labels, values | `#061d29` | `--color-ink` |
| Subtitle, hints, Secondary text and border | `#425d6d` | `--color-mist` |
| Card, field, and divider hairlines | `#e5e7eb` | `--color-hairline` |
| Primary fill, focus ring, brand mark | `#006e75` | `--color-deep-teal` |
| Primary hover fill | `#0b978e` | `--color-bright-teal` |
| Success notice surface | `#b9ffe8` | `--color-mint-glass` |
| Archived Warning surface | `#fffded` | `--color-cream` |
| Error text and Alert glyph | `#4d0037` | `--color-plum` |
| Warning Alert glyph (non-text) | `#ff492c` | `--color-ember-ring` |
| Focus halo | `rgba(185, 255, 232, 0.55)` | `--color-mint-halo` |

Never `#000000`. Cards and fields carry the hairline only; the archived notice is a Cream fill with a hairline, not a chromatic border. Danger is Plum text on a hairline outline, never a filled red. The Primary label is Paper on Deep Teal.

### 5.2 Typography

| Element | Family | Weight | Size / line-height |
|---|---|---|---|
| Page title (`h1`) | `--font-mint` | 500 | 22px / 1.22, Ink |
| Page subtitle | `--font-mint` | 400 | 14px / 1.5, Mist |
| Section heading (`h2`) | `--font-mint` | 500 | 20px / 1.25, Ink |
| Field labels | `--font-mint` | 500 | 14px / 1.5, Ink |
| Inputs, textareas, selects | `--font-mint` | 400 | 16px / 1.5, Ink |
| Image hint | `--font-mint` | 400 | 14px / 1.5, Mist |
| Notices and error text | `--font-mint` | 400 | 14px / 1.5, Ink or Plum |
| Buttons and links | `--font-mint` | 500 | 16px / 1.22 |

`--font-grenette` never appears: it is display-only at 46px and above and banned from app chrome and page titles.

### 5.3 Geometry

- Base 4px. PageShell: 48px top, 80px bottom, 24px inline; container max-width 1200px; stack gap 24px. Page header: flex, space-between, wrap, align start, 16px gap; title-to-subtitle 4px; actions 12px gap, inline end.
- Editor: four `SectionCard`s in a 24px vertical stack. Each is Paper, 1px hairline, 24px radius, 24px padding; heading to grid 16px. `FormGrid` is two equal columns with 16px gaps, one column below 640px.
- Controls: `min-height: 44px`, `8px 12px` padding, 8px radius, 1px hairline. Textareas start at 96px; body 240px; footer 96px. Labels sit 4px above their control.
- Variable row: select grows, Secondary button intrinsic, 12px gap; wraps below 640px. Image slot: select, caption, and Danger remove on one row above 900px, then wrap, then one column. Medication block: seven fields with `Notas` wide, Danger remove after the grid at inline start, hairline between rows.
- Archived notice and `ConfirmPanel`: Cream, 1px hairline, 24px radius, 24px padding (notice `16px 20px`), glyph-to-text 12px, panel 16px top gap and 12px action gap.
- Page action row: flex, wrap, 12px gap, inline end, order Primary, Secondary, Danger. The form action row repeats this flex at its section end. Below 640px all rows and grids become one column; controls keep 44px height; no horizontal scroll.
- Elevation: flat. Hairline separation and Paper-on-Paper contrast only; no shadow on the editor, notice, panel, or controls.

### 5.4 Iconography and imagery

Line icons only, 1.5px stroke, Ink or Deep Teal. `ErrorText` carries its Alert glyph at 20px in Plum; the archived Warning carries the same glyph at 20px in Ember Ring. No photos, logo previews, asset thumbnails, A4 mock, QR, signature, stamp, or illustration paints here; assets appear as option text. The navbar mark and sync dot are chrome, owned by `context/screens/done/Header.md` §5.4.

## 6. Accessibility

- Landmarks: navbar banner (`Header.md` §6) and one `main` containing the editor. This is a form, not a directory or data table; no caption or `th scope` surface exists.
- Exactly one `h1` per readable settled state: `model.name` in the editor and archived states, `Acceso denegado` in denial. The four `SectionCard`s own `h2`s in order `Membrete`, `Cuerpo`, `Imágenes`, `Medicamentos`. Feedback and notices are paragraphs. Loading and load error have no `h1`.
- Tab order is DOM order: `Vista previa`, `Volver` → logo select, both color inputs, margin, doctor details, clinic details → variable picker, `Insertar variable`, body, footer → each image select, caption, remove, then `Agregar imagen` → each medication row's seven fields and remove, then `Agregar medicamento` → `Guardar borrador` → `Publicar versión`, `Recargar`, `Archivar plantilla`. Archived leaves only the two header links. The confirm panel follows the Danger trigger.
- Focus per plan: `1px solid var(--color-deep-teal)`, `outline-offset: 2px`, halo `box-shadow: 0 0 0 3px rgba(185, 255, 232, 0.55)`. Visible on Paper and Cream. Never remove focus without a replacement.
- Labels: every control keeps its visible label text; the section `h2`s name their groups. The body textarea's accessible name is `Cuerpo de la receta`; the picker's is `Variable`. Errors are programmatically associated with the failed action, not by proximity.
- Errors use `role="alert"`. Success and the archived notice use `role="status"` with `aria-live="polite"`. Publish sets `aria-busy`; Save exposes its busy state and disabled attribute. Disabled Publish is programmatically unavailable, not merely pale.
- Status is never colour-only: draft, published, archived, saved, and failed are explicit labels or full sentences. Icons have adjacent text. Notices do not steal focus.
- Contrast AA: Ink on Paper 17.28; Mist on Paper 6.96; Paper on Deep Teal 6.02; Plum on Paper 15.32; Ink on Cream 16.89; Ink on Mint Glass 15.25; Mist on Mint Glass 6.14; Mist on Cream 6.80. Disabled Publish keeps a readable Ink label on Paper with a muted fill; no state depends on the tone.
- Keyboard and touch: native inputs, selects, textareas, buttons, and links; no drag-only ordering and no hover-only action. Controls are 44px tall with 12px action gaps. No animation exists here; `LoadingState` spinners stop under `prefers-reduced-motion`.
- Narrow viewport and zoom: one column, no horizontal scroll, labels stay associated, and the archived notice wraps without truncation.

## 7. Implementation notes

- `TemplateEdit` loads the authorized template and, on desktop, its actor-scoped durable draft. The saved local document and margin take precedence. Reload unmounts the form before fetching so signal initialization cannot retain the previous/default document.
- `forms::parse_document` validates the initial document before the form mounts. A malformed saved document renders `ErrorText` plus `Volver a plantillas`, never an editable replacement.
- `forms::TemplateDocumentForm` validates and serializes plain-text structured content. Web Save uses the version API; desktop Save uses `desktop_local::save_template_draft` and reports local persistence separately.
- `Guardar en servidor` uses `save_local_template_to_server`, preserving local content on a changed revision, unavailable version, archived template or refused request. Successful server save records the actual returned version before publication becomes available.
- `Publicar versión` requires a saved server version and no unsynced local draft. `Recargar`, archive confirmation and published-version immutability keep their existing roles.
- Server publish pins and freezes the draft: it sets `current_version_id` and `status = "published"`, collects image-slot plus logo asset ids, and requires each to belong to the actor's clinic and be `status == "ready"`, else `La plantilla referencia una imagen que no está disponible.` Publishing never checks variables; `forms::document_warnings` is preview-owned.
- §3.4's warning detail is now verbatim where owned: the TemplatePreview `Notice` paints `Variables no válidas: {keys}` (`main.rs:5281`); the `A4Preview` header/footer line (`forms.rs:586`) belongs to `PrescriptionPreview.md` §3's wording and stays. The frozen library fallback `No se pudo cargar la biblioteca de imágenes.` stays clinic-only; this editor's failed library read is silent per §2.2.
- Verify, in order: `cd persona-sanus && cargo check`; `dx build --release --fullstack`; `caveman-blocks run persona-smoke --dir persona-sanus --port 8091`; `python3 .blocks/markdown-table-check.py --path context/screens/done/TemplateEdit.md --strict`. These are commands to run; this file records no pass claim.
- Do not add: a rich-text editor, WYSIWYG, formatting toolbar, `contenteditable`, HTML body, or Markdown preview; a signature or stamp image, upload, field, or placeholder; an image upload or delete control, file picker, drag-and-drop asset zone, quota prompt, or second asset endpoint on this route; a new route, role, permission, table, column, API argument, or asset kind; patient data, PHI, sample values, a patient picker, or prescription content; billing, price, trial, plan, entitlement, invoice, payment, or `sync_locked` copy or state; a second Primary action, filled Danger button, or extra primary in archived or denied states; an unarchive or restore action; version history, diff, duplicate, rename, delete-template, PDF, or print action; a draft-save outbox branch or a fake offline save; optimistic publish or archive; a colour-only archived, saved, busy, or error indication; or English UI copy.

## 8. Spec references

| Spec | Connection |
|---|---|
| `specs/done/15-O-ui-tokens-actions-and-formatting.md` | `15-O` supplies the tokens, `Button`, `ButtonLink`, and format helpers the editor renders. |
| `specs/done/16-P-ui-forms-feedback-and-layout.md` | `16-P` supplies `PageShell`, `PageHeader`, `SectionCard`, `Card`, `FormGrid`, `TextField`, `TextAreaField`, `SelectField`, `HintText`, `ConfirmPanel`, `ErrorText`, and `ActionRow` substituted into `forms::TemplateDocumentForm`. |
| `specs/done/22-V-ui-templates.md` | `22-V` adopts `TemplateEdit`: raw inputs replaced by `TextField`/`TextAreaField`/`SelectField`, one Primary `Publicar versión`, archive `ConfirmPanel`. |
| `specs/done/25-Y-ui-legacy-css-cleanup-and-docs.md` | `25-Y` removes legacy page-ID selectors so the adopted editor runs only on `.ui-*` classes. |
