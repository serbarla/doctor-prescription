# intermed.ec — Header (`Navbar`, app shell)

| Field | Value |
|---|---|
| Source | `context/sitemap.md` §1.2 (authenticated shell: persistent nav, session/role context, sync indicators), §1.3 (Sync / outbox status non-route), §2 (navigation by role), §5 (conventions); `context/Design.md` (Logo Lockup, Green Pill Badge, Ghost Nav Button, Primary Action Button, Layout "Navigation is a minimal top bar" + build step 3, Elevation, Do/Don't "one `#006e75` filled button per viewport"); `context/PRD.md` §3 (roles), FR-043, D-04, D-06, D-21; `UI_COMPONENT_LIBRARY_REUSABLE_UI_PLAN.md` steps 6, 7, 10, 17 and its CSS rows `.ui-pill`, `.ui-navbar*`, `.ui-nav-link*`, `.ui-logo*`, `.ui-sync*`; `context/screens/INDEX.md` §1.1 (frozen name), §5 (sync indicator folds here) |
| Component | `Navbar` — `persona-sanus/src/navbar.rs`, opened by `#[layout(Navbar)]` in `persona-sanus/src/main.rs`. Primitives: `LogoLockup` (`ui/brand.rs`), `PillBadge` (`ui/feedback.rs`), `NavLink`, `Button` `Ghost`, `ButtonLink` `Ghost` (`ui/button.rs`), and `SyncStatusIndicator` (`ui/domain.rs`) |
| Rendered on | `/`, `/login`, and every authenticated shell route. `#[layout(Navbar)]` (`main.rs:51`) opens on `Home {}` and is never closed with `#[end_layout]`, so it wraps every variant declared after it through `PrescriptionDetail` (`main.rs:52-92`) |
| Not rendered on | `/verify/:code` — `Verify` is declared at `main.rs:49-50`, **before** the layout marker, so it is a standalone route and renders no band (dioxus-router 0.7 binds `#[layout]` to the variants declared after it). Also not the debug-only `/dev/ui` gallery, which plan step 9 places outside the layout block and which is not a `Route` variant yet |
| Layout | Full-bleed Paper band, `header#navbar.ui-navbar`, bottom hairline 1px `#e5e7eb`, `min-height: 64px`; inner `.ui-navbar-inner` max-width 1200px. Owned by the layout, never inside `PageShell`, never repeated by a page |
| Locale | `es-EC` on every string. The fifth label is `Configuración`, frozen here (§3); `context/Design.md` Layout and build step 3 spell it `Ajustes` — the label authority for chrome strings is this file (INDEX §1.3), `Design.md` is not edited for it |
| Status | ✅ Spec complete (sections 1–7). Shipped: brand group (`LogoLockup` + `PillBadge` `Receta verificable`), five role-guarded links (`Panel`, `Pacientes`, `Recetas`, `Plantillas`, `Configuración`), sync indicator with pending/failed count links, and both auth branches; `#navbar` is a semantic id only, never a style hook |

> **Planned, not shipped:** The approved target adds an online active-practice selector for staff with multiple memberships. Existing navigation and sync behavior below describe shipped code; patient portal navigation is separate and never exposes staff links or sync.

The application header band, web and desktop chrome. Not the `PageHeader` component of the plan (`h1` + page actions inside each page, `layout.rs`) and not the `.ui-public-head` brand row that plan step 12 gives the `Verify` page. One band, one definition, above every screen it is rendered on.

## 1. Purpose

The persistent orientation strip. Four jobs, in this order:

1. Brand and return path — `LogoLockup` links to `/`. No separate `Home` text link (plan step 10).
2. Move between the five work areas — exactly five destinations, role-scoped, the sitemap §2 set: `/dashboard`, `/patients`, `/prescriptions`, `/templates`, `/settings`. All four staff roles live in this shell.
3. Carry session identity and the auth action — `Iniciar sesión` when signed out; the account email and `Cerrar sesión` when signed in.
4. Surface sync state — `SyncStatusIndicator` plus the pending and failed count links of FR-043, signed-in only (sitemap §1.3 folds the whole outbox indicator here).

The band is session-aware but never blocking: signed-out visitors see the brand and one action; the first SSR paint is the signed-out group, which flips after hydration (`context/architecture.md` §5 rules). The band never renders PHI, never billing, price, trial, plan, or `sync_locked` copy (D-04), never legal text (the law line lives in the hero, `Home.md` §3.2, and the public `Footer`, `Footer.md` §3), never a signature or stamp image (D-06), never a filled teal action.

## 2. Structure

One band, three zones, symmetric posture (`Design.md` Layout: "logo + 5 menu items … centered, with … actions flush right").

| Order | Region | `id` / class | Band tone | Contents |
|---|---|---|---|---|
| — | Root | `<header id="navbar" class="ui-navbar">` | Paper `#ffffff`, bottom hairline 1px `#e5e7eb` | `div.ui-navbar-inner` wrapper, grid `1fr auto 1fr` |
| 1 | Brand group | `.ui-navbar-brand` | Paper | `LogoLockup` (supplied `logo-intermed-transparent-color.svg` wordmark → `/`) + `PillBadge` `Receta verificable` |
| 2 | Links | `nav.ui-navbar-links` | Paper | Zero to five `NavLink`s, session- and role-guarded (§2.1); the `nav` element itself renders only when a session exists, so zero links means no `nav` element and no empty band row |
| 3 | Account group | `.ui-navbar-account` | Paper | Signed-in: `SyncStatusIndicator`, `{n} pendientes` link, `{n} con error` link, `.ui-navbar-user` email, `Cerrar sesión` (Ghost `Button`). Signed-out: `Iniciar sesión` (Ghost `ButtonLink`) |

Nothing else sits in the band: no search field, no avatar, no bell, no hamburger, no language switcher, no legal line.

### 2.1 What renders per session and role

| Session / role | `Panel` | `Pacientes` | `Recetas` | `Plantillas` | `Configuración` | Right group |
|---|:---:|:---:|:---:|:---:|:---:|---|
| No session | — | — | — | — | — | `Iniciar sesión` |
| Session, no profile or `role: null` | ✓ | — | — | — | ✓ | indicator + counts + email + `Cerrar sesión` |
| Administrator | ✓ | ✓ | ✓ | ✓ | ✓ | same |
| Doctor | ✓ | ✓ | ✓ | ✓ | ✓ | same |
| Nursing | ✓ | ✓ | ✓ | — | ✓ | same |
| Secretary | ✓ | ✓ | ✓ | — | ✓ | same |

The guards are the shipped `Me` methods, unchanged (`persona-sanus/src/api.rs`): `Panel` (`Route::Dashboard {}`) and `Configuración` (`Route::Settings {}`) render for any session; `Pacientes` requires `can_read_patients()` (`api.rs:57`) and `Recetas` requires `can_read_prescriptions()` (`api.rs:80`) — both true for any non-null role; `Plantillas` requires `can_manage_templates()` (`api.rs:68` — `administrator | doctor`), matching sitemap §2 where Nursing and Secretary have no `/templates`. The brand group renders in every state, signed-out included.

Four entries leave the bar and one label changes (plan step 10): the text `Home` link (the logo goes Home), `Mi perfil`, `Usuarios`, `Auditoría`; `Dashboard` becomes `Panel`. They are the only current paths to `/settings/profile`, `/settings/users`, and `/audit`, so their removal lands in the same change set as plan step 13 / the plan's `Settings` page row, which gives the Settings hub the `Mi perfil`, `Usuarios y roles`, and admin `Auditoría` cards. Today the hub carries those three links (`main.rs:1792-1794`) but no `Auditoría` one: dropping `Auditoría` from the bar before step 13 makes `/audit` unreachable.

### 2.2 Layout graph (recorded, not changed here)

`#[layout(Navbar)]` opens at `main.rs:51` and stays open to the end of the enum, which is why the shell band also wraps the public `/` and `/login` (`context/architecture.md` §5 rule, which states the same split). Consequences this file accepts:

- `/verify/:code` renders no band, so plan step 12's `.ui-public-head` (`LogoLockup` + `PillBadge`) is its only brand row — no duplicate brand to resolve.
- `/` and `/login` are wrapped, so `Home.md` §2 keeps its navbar row and `Footer.md` stays inside this layout. When `#[end_layout]` and a public layout group land, those two routes move to the public group and this file covers the authenticated shell band only.

No layout-graph edit is part of this spec.

## 3. Copy text

All strings verbatim, `es-EC`. Punctuation is part of the copy.

### 3.1 Brand group

| Element | Copy | Target |
|---|---|---|
| Wordmark (`LogoLockup`) | Supplied `logo-intermed-transparent-color.svg` — `aria-label="intermed.ec — inicio"` | `/` (`Route::Home {}`) |
| Pill badge (`PillBadge`) | `Receta verificable` | none — static span |

### 3.2 Links

| Element | Copy | Target |
|---|---|---|
| Nav link 1 | `Panel` | `/dashboard` (`Route::Dashboard {}`) |
| Nav link 2 | `Pacientes` | `/patients` (`Route::Patients {}`) |
| Nav link 3 | `Recetas` | `/prescriptions` (`Route::Prescriptions { status: None }`) |
| Nav link 4 | `Plantillas` | `/templates` (`Route::Templates {}`) |
| Nav link 5 | `Configuración` | `/settings` (`Route::Settings {}`) |
| Active link | same label, Deep Teal weight 500 (`ui-nav-link--active`) | — |

### 3.3 Account group and sync

| Element | Copy | Target |
|---|---|---|
| Signed-out action | `Iniciar sesión` (Ghost) | `/login` (`Route::AuthPage {}`) |
| Signed-in identity | the session email, verbatim, no label | none — static text |
| Signed-in action | `Cerrar sesión` (Ghost) | action, not a link |
| Sync label (exactly one, precedence §4.3) | `Sin conexión` · `Error de sincronización` · `Sincronizando` · `En línea` | none |
| Pending link | `· {n} pendientes`, singular `· 1 pendiente` | `/prescriptions?status=pending_sync` (`Route::Prescriptions { status: Some("pending_sync".to_owned()) }`) |
| Failed link | `{n} con error` | `/prescriptions?status=failed` (`Route::Prescriptions { status: Some("failed") }`) |

`pending_sync` and `failed` are the shipped status values of the `/prescriptions` filter `select` (`main.rs:4532-4533`, options `Pendientes de sincronización` and `Con error de sincronización`); the band adds no filter state. The label set is the plan's `SyncStatus::label` contract (`domain.rs`, step 7): precedence offline → failed → pending → online. The shipped free function `sync_status_label` (`main.rs:128-136`) merges pending and failed into `Pendientes`; plan step 7 deletes it in favour of `SyncStatus::label` / `SyncStatus::tone` — the four labels above are the contract.

The band links both counts, per sitemap §1.3 and INDEX §5 ("the pending count links to `/prescriptions?status=pending_sync`"). `SyncStatusIndicator` itself stays link-free per its plan contract; the band renders the two count links after it (see §7 for the one contract delta).

## 4. Displayed information

### 4.1 What the header shows

| Element | Source | Value shown |
|---|---|---|
| Signed-out vs signed-in group | `Signal<Option<SessionUser>>` context, filled by `App` from `GET /api/auth/get-session` | email + `Cerrar sesión`, or `Iniciar sesión` |
| Link set | `Signal<Option<Me>>` context and the §2.1 guards | zero to five links |
| Active link | router current route, via `NavLink` `active_class` | Deep Teal 500 on the matching link |
| Sync indicator | `Signal<SyncStatus>` context; the band's own route-change `use_effect` in `navbar.rs` re-runs `probe_sync_status()` in `main.rs` on every navigation | label + dot + tone class |
| Pending link | `SyncStatus.pending > 0`, counted by `local_pending_count()` (`main.rs:139`, desktop; `:201` no-op stub returning 0 off desktop) | `· {n} pendientes` |
| Failed link | `SyncStatus.failed > 0`, counted by `local_failed_count()` (`main.rs:145` / `:205`) | `{n} con error` |
| Sign-out | click → `auth::sign_out()`, `clear_persisted_session()` (`main.rs:189` / `:194`), `user` and `actor` cleared, `navigator.push(Route::Home {})` | band flips to the signed-out group |

The band adds no fetch beyond these contexts and the route effect it already owns.

### 4.2 Hard rules

- No PHI in the band. The only identity shown is the account holder's own session email — identity, not patient data. No patient name, cédula, diagnosis, or medication ever appears here, and no link leaves the band carrying more than opaque ids or a status value (`sitemap.md` §5).
- Exactly five destinations when signed in. No sixth entry, no dropdown, no hamburger, no grouped "more" menu; overflow wraps (§5.3).
- No filled teal action anywhere in the band. `Design.md` allows one `#006e75` filled button per viewport and `Home.md` §3.3 reserves it for the hero CTA; `Design.md` build step 3 asks the nav strip for a teal `Emitir receta` button, and plan step 10 resolves it: the right group is ghost-only. Page-level primary actions (`Nueva receta` on `/prescriptions`, `Firmar y emitir` on the preview) live in each page's `PageHeader`, never in the bar.
- No link to a route the sitemap does not list, and no link that strands a shipped page: the §2.1 removals land only with the Settings hub cards that replace them.
- No billing, price, plan, trial, or `sync_locked` copy (D-04). `sync_locked` is v1.1; the indicator never renders it in v1.
- No legal line: the LOPDP text belongs to the hero (`Home.md` §3.2) and the public `Footer` (`Footer.md` §2.1) — never a third instance in the band.
- No signature or stamp imagery (D-06); the supplied product wordmark and the pill are the band's only decoration. Clinic and doctor logos are not changed by product branding.
- No language switcher: v1 is 100% `es-EC` (PRD §8).
- Not sticky, not fixed: the band sits at the top of document flow; `#navbar` carries no positioning rule and none is added (`Design.md` Layout: "no sticky header beyond the nav").
- Never hide sync loss (FR-043): whenever `pending > 0` the pending link renders, and whenever `failed > 0` the failed link renders — both counts always reachable, never colour-only.

### 4.3 Dynamic states

| State | Header behaviour |
|---|---|
| Session check in flight | Signed-out group renders (SSR first paint), then flips after hydration; `min-height: 64px` holds the band height, so nothing below shifts |
| Desktop offline | 68-BP target: `Sin conexión` and pending link when count is nonzero. Navigation stays available. Issue, correction and void require the server; pending prescription changes are drafts, not issued documents |
| `pending > 0`, online | `Sincronizando` + pending link |
| `failed > 0` | `Error de sincronización` + the failed link, alongside the pending link when both counts are non-zero |
| Web build | `probe_sync_status()` reports reachability only; both counts are 0, so neither count link renders (FR-043 counting is desktop behaviour) |
| Click `Cerrar sesión` | sign-out runs, contexts clear, router pushes `/`; band becomes the signed-out group |
| Route change | active link follows the router; the same effect re-probes sync — no request per navigation beyond the one the shipped bar already makes |

## 5. Style

Every value is a `Design.md` token already declared in `persona-sanus/assets/main.css` `:root`. No new colour, font, icon package, CDN, or webfont.

### 5.1 Colour

| Use | Value | Token |
|---|---|---|
| Band background | `#ffffff` | `--color-paper` |
| Bottom rule | `#e5e7eb` | `--color-hairline` |
| Product wordmark | Supplied color SVG, unchanged on hover; black/white variants only for appropriate contrasting surfaces | Artwork colors, not UI token overrides |
| Pill badge | background `#b9ffe8`, text `#061d29` | `--color-mint-glass`, `--color-ink` |
| Nav link default | `#061d29` | `--color-ink` |
| Nav link hover | text `#006e75`, background `#fffded` | `--color-deep-teal`, `--color-cream` |
| Nav link active | `#006e75` weight 500 | `--color-deep-teal` |
| Ghost actions (`Iniciar sesión`, `Cerrar sesión`) | transparent, text `#061d29`, hover `#006e75` | `--color-ink`, `--color-deep-teal` |
| Email, sync label, pending link | `#425d6d`, link hover `#006e75` | `--color-mist`, `--color-deep-teal` |
| Sync dot | online `#b9ffe8`, pending `#fffded`, failed `#ffc3e6`, offline `#425d6d` | `--color-mint-glass`, `--color-cream`, `--color-blossom`, `--color-mist` |
| Failed link | `#4d0037` | `--color-plum` |
| Focus ring | `#0b978e` 2px outline, `outline-offset: 2px` (`assets/main.css:149-154`) | `--color-bright-teal` |

Never introduce `#000000` into UI tokens; supplied black logo artwork remains unchanged when used on a suitable contrasting surface. Never a chromatic border — the band's only border is the `#e5e7eb` hairline. Bright Teal is a fill/stroke only (3.60 on white, under the 4.5 body threshold): it never carries band text. The sync dot colour never encodes state alone; the text label always sits beside it (§6).

Measured contrast (WCAG AA needs ≥ 4.5 for body, same method as `Home.md` §5.1): Ink on white 17.28 · Ink on mint 15.25 · Ink on cream 16.89 · Mist on white 6.96 · Mist on cream 6.80 · Deep Teal on white 6.02 · Deep Teal on cream 5.89 · Plum on white 15.32. Focus ring Deep Teal/Bright Teal against Paper ≥ 3:1 as a non-text indicator.

### 5.2 Typography

| Element | Family | Weight | Size / line-height |
|---|---|---|---|
| Wordmark | Supplied SVG artwork | — | Native proportions; no font substitution or typed reconstruction |
| Pill badge | `--font-mint` | 500 | 13px / 1.22 |
| Nav links | `--font-mint` | 400; active 500 | 16px / 1.22, Ink |
| Ghost action text | `--font-mint` | 400 | 16px (Ghost Nav Button) |
| Email | `--font-mint` | 400 | 14px, Mist, ellipsis |
| Sync label and both count links | `--font-mint` | 400 | 14px, Mist / Plum |

`--font-grenette` never appears in the band — display face, 46px+ only (`Design.md` Don't).

### 5.3 Geometry

- Base unit 4px. Band full-bleed, `min-height: 64px`; `.ui-navbar-inner` max-width 1200px, margin auto, padding `8px var(--spacing-24)`, grid `1fr auto 1fr`, gap `--spacing-16`, `align-items: center`, account group `justify-self: end`.
- Brand group: flex, centered, gap `--spacing-12`, `min-width: 0`; display the supplied SVG wordmark at native proportions with a responsive width. Crop only canvas whitespace using an SVG view fragment (`#svgView(viewBox(...))`, or `#wordmark` when defined), never by editing the original. No circle or cross is constructed beside it.
- Links: `nav.ui-navbar-links` flex, centered, wrap, gap `--spacing-4`; each link padding `8px 12px`, radius 8px, no underline.
- Account group: flex, centered, `justify-content: flex-end`, gap `--spacing-12`, `min-width: 0`; `.ui-sync` gap 6px; email `.ui-navbar-user` max-width 180px, nowrap, ellipsis.
- Pill: padding `4px 12px`, radius 9999px, nowrap.
- Responsive (plan §responsive): at 980px the inner grid becomes flex-wrap and the links take a full-width second row, still centered; below 760px the email hides and `Cerrar sesión` still names the action. No hamburger at any width.
- Elevation: flat. Hairline only; no drop shadow on any band element (`Design.md` Elevation).

### 5.4 Iconography and imagery

The brand mark is the supplied `logo-intermed-transparent-color.svg`, not an `Icon` `Cross`. Use the supplied black/white variants for appropriate contrasting surfaces without recoloring or color-changing hover effects (`Design.md` Logo Lockup). The sync dot is an 8px CSS circle, not an icon. No avatar, no chevron, no hamburger, no bell, no platform glyphs (those ride the hero trust row, `Home.md` §3.2), no photography. Any future icon follows the house rule: line-based, 1.5px stroke, monochrome Ink or Deep Teal.

## 6. Accessibility

- The band is a real `<header>` (banner landmark) containing one real `<nav>` for the five links. It holds no heading, so page heading order (`h1` → `h2`, `Home.md` §6) is untouched.
- Tab order: wordmark → each visible nav link → pending link (when present) → failed link (when present) → `Cerrar sesión` or `Iniciar sesión`. The pill, email, and sync dot are non-focusable. Every link and button shows the `:focus-visible` outline at `assets/main.css:149-154`.
- The active page is marked by Deep Teal colour **and** weight 500 — never colour alone. Both count links state their count in text; the failed link is additionally underlined, so `#4d0037` is never the only signal.
- `SyncStatusIndicator` carries `role="status"` and `aria-live="polite"` (plan contract); the dot is `aria-hidden` because the label text always names the state.
- The wordmark link's `aria-label="intermed.ec — inicio"` names its destination; the image is decorative within that named link. The email is real selectable text; hiding it below 760px removes no operable affordance.
- §5.1 contrast meets AA for 13px–22px text. Ghost actions are identified by label, not colour.

## 7. Implementation notes

- Shipped: `Navbar` in `persona-sanus/src/navbar.rs`, opened by `#[layout(Navbar)]` in `main.rs` (never closed with `#[end_layout]`, so it wraps `/`, `/login`, and every authenticated route after it). It renders `header#navbar.ui-navbar` > `.ui-navbar-inner` (`assets/main.css:2052`, `:2060`) with `LogoLockup` (`persona-sanus/src/ui/brand.rs:13`) + `PillBadge` (`persona-sanus/src/ui/feedback.rs:64`), role-guarded `NavLink`s (`Panel`, `Pacientes`/`Recetas`/`Plantillas` guarded by `can_read_patients` / `can_read_prescriptions` / `can_manage_templates`, `Configuración` unconditional when signed in), and `SyncStatusIndicator` (`persona-sanus/src/ui/domain.rs:45`).
- Poolmoney-inspired refinement: the `nav.ui-navbar-links` element is gated on `current.is_some()` — the empty `<nav>` is no longer rendered for signed-out visitors, so the band keeps one row at every width and the 980px wrap rule only applies when links exist. No link, label, guard, or order changed.
- `/verify/:code` is declared before `#[layout(Navbar)]` (`main.rs:59-60`), so it renders no band; `/` and `/login` are wrapped by it. No layout-graph change is part of this spec. The `Mi perfil` / `Usuarios` / `Auditoría` removals already landed with the five-link set above — no band entry targets `/settings/profile`, `/settings/users`, or `/audit` from the navbar.
- `context/screens/done/Home.md` keeps its §2 navbar row, points at this file for §3.1 copy, and defers the sync row to §4 here; no Home band, CTA, or hero copy changes.
- Verify, in order: `cd persona-sanus && cargo check`; `dx build --release --fullstack`; then
  - `curl -s http://127.0.0.1:8080/` contains `class="ui-navbar"`, `intermed.ec`, `Receta verificable`, and `Iniciar sesión`; contains no `Sign in`, no `Mi perfil`, and no `ui-button--primary` inside the band (the hero keeps exactly one);
  - `curl -s http://127.0.0.1:8080/verify/PS-TEST` contains no `ui-navbar` — the layout claim of §2.2, held by the route declaration order;
  - a signed-in browser pass on `/dashboard` shows exactly five links with `Panel` active, the email, and `Cerrar sesión`, and no `Home`, `Usuarios`, or `Auditoría` entries;
  - desktop with a queued draft change: the band shows `Sincronizando` when online and `· {n} pendientes`; the link opens `Pendientes de sincronización`. This 68-BP target does not imply issue or auto-issuance;
  - `caveman-blocks run persona-smoke --dir persona-sanus --port 8091` still returns `"ok": true`;
  - `caveman-blocks run markdown-table-check --path context/screens/done/Header.md` passes.
- Do not add: a sixth nav entry, a dropdown or hamburger, a filled teal action in the band, a search field, an avatar, a notification bell, a sticky or fixed position, a language switcher, legal text, or a sync label that hides a non-zero count.

## 8. Spec references

| Spec | Connection |
|---|---|
| `specs/done/15-O-ui-tokens-actions-and-formatting.md` | `15-O` supplies the tokens, `Icon`, `Button`, `ButtonLink`, `NavLink`, and format helpers (`role_label`) the navbar band renders. |
| `specs/done/16-P-ui-forms-feedback-and-layout.md` | `16-P` supplies `Badge`, `PillBadge`, and `Notice` reused by the navbar session and sync groups. |
| `specs/done/17-Q-ui-brand-and-marketing-components.md` | `17-Q` builds `LogoLockup`, the brand mark the navbar renders at the left. |
| `specs/done/18-R-ui-domain-and-billing.md` | `18-R` builds `SyncStatusIndicator` (FR-043), the sync state the navbar right group shows; no link is inside it. |
| `specs/done/20-T-shell-auth-home-and-verify.md` | `20-T` adopts the navbar: five role-guarded `NavLink` destinations, no Home text link, session-aware right group, signed-out Ghost `Iniciar sesión`. |
| `specs/done/25-Y-ui-legacy-css-cleanup-and-docs.md` | `25-Y` removes the legacy `#navbar` style hook; the id stays semantic on `header.ui-navbar`. |

## 9. Planned practice and related workflows

The target selector displays only active memberships, labels the current practice `Consultorio activo` and offers `Cambiar consultorio`. Loading is `Cargando consultorios...`; no active membership is `No tienes consultorios activos.`; a failed or unauthorized switch is `No se pudo cambiar de consultorio.`; offline is `Conéctate a internet para cambiar de consultorio.`. A switch is online and server-authorized before content changes. Pending offline work and caches remain bound to their original practice; do not move, relabel, or submit them under another practice. On success focus the new page heading and announce `Consultorio cambiado.`; on error retain selection and focus the selector. Use a labeled keyboard-operable control, visible focus and a live status; never rely on color alone.

The following cross-screen contracts are planned, not present in the shipped header: a clinician initiates a patient-record link from patient detail using `Solicitar vinculación`; the patient explicitly accepts or declines in the separate portal. Show `Solicitud enviada.`, `Ya existe una solicitud pendiente.`, `Completa los campos obligatorios.`, `Cargando...`, and `Necesitas conexión a internet para continuar.` as applicable; no matching demographic grants access. A doctor submits an immutable template version for clinic review with `Enviar a revisión`; the authorized owner or administrator sees `Pendiente de revisión`, `Aprobar` and `Rechazar`, with `No hay plantillas pendientes.`, `Cargando...`, `No se pudo completar la revisión.` and the same offline message for respective states. Only approved versions become available for clinic use; rejection or later edits never mutate an earlier version or an issued prescription. Use labeled controls, associated validation, keyboard-accessible actions, status announcements and focus on the updated heading or first error for both workflows.

Future browser verification uses only synthetic staff, practices, patients and templates: switch memberships, try an inactive membership, request a link and verify no access before patient acceptance, then submit, reject and approve distinct template versions and check historical versions remain unchanged. Repeat keyboard and screen-reader flows, including empty, busy, error and offline states. In desktop, disconnect with a synthetic draft in one practice; switching and online-only actions must fail without transferring or queuing them, and the draft must remain bound to that practice after reconnection. No real PHI or secrets; these workflows have not been observed.
