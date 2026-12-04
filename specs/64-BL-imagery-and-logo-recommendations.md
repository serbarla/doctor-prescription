# Spec 64-BL — Imagery and logo recommendations

- Source: User-requested senior design review of the app, 2026-12-02; `context/Design.md`; `context/screens/done/Home.md`; `context/screens/done/Header.md`; `specs/done/60-BH-intermed-branding.md`; [68-BP](done/68-BP-online-first-prescriptions.md).
- Depends on: 60-BH (complete); any visual implementation requires a separately approved scope and applicable screen-spec changes.
- Project root: repository root. All paths and commands below are relative to it.
- Owned files: `specs/64-BL-imagery-and-logo-recommendations.md` and its completed archive path only.
- Gate: `caveman-blocks run markdown-table-check --path specs/64-BL-imagery-and-logo-recommendations.md`.
- Desktop-verify: no
- User-interface verification: not applicable to this recommendation-only spec; the public home and sign-in surfaces were inspected in a browser, but no UI is being changed. Any implementation spec must require desktop and mobile visual verification on the affected surfaces.
- Result carried forward: A prioritized, privacy-conscious image and logo brief is available for a product owner to approve or reject before implementation.

## 1. Objectives and scope

- [ ] 1. Review the current app and identify placements where visual assets could improve orientation, comprehension, or first-use guidance; distinguish observed surfaces from source-only opportunities.
- [ ] 2. Provide prioritized, actionable asset descriptions, placement, rationale, and constraints, retaining the supplied brand and clinical workflows.
- [ ] 3. Obtain the product owner's decisions on the optional concepts before commissioning or implementing them.

### Out of scope / no-go

- This spec authorizes no app, asset, route, schema, or screen-spec changes and does not authorize commissioning artwork. A follow-on spec must establish ownership, update applicable design/screen authorities, and define implementation verification.
- No patient photography, real patient data, signature or stamp images, fictional partner endorsements, invented security certifications, or new claims of compliance. Do not treat the clinical verification QR as decoration or replace its actual function.
- Preserve existing product logo artwork and its native proportions; clinic and doctor logos are separate user-supplied assets. Respect the v1 image quota and the published-template/PDF pinning rules in `context/PRD.md` FR-080–085.
- Use the existing flat, calm clinical-editorial visual language, existing palette and line-icon system in `context/Design.md`; avoid stock photography, generic medical clip art, extra decoration in dense clinical forms, and additional branding in prescription output without explicit approval.

## 2. Problem and decision

- Problem: The landing page already explains the product with A4 mockups, but its clinical identity and first-use visual guidance could be more distinctive. Repeating logos or filling clinical workspaces with decorative images would compete with task completion and trust.
- Decision: Reuse the supplied intermed.ec identity first. Prioritize small, task-specific document illustrations over photography; retain text, actions, and real document previews as the primary content. Treat every new placement below as a proposal, not a shipped feature or an authorization to override existing screen rules.
- Open questions: Product owner — which optional concepts should be developed; whether authenticated empty states and logo-upload guidance merit artwork; who will supply and approve any external clinic marks.

### Evidence and review limits

- A browser inspection of the running local deployment covered `/` and `/login`. The home page shows a centered A4 receta mock, three A4 workflow mocks, feature icons, and a header/footer wordmark. Sign-in is a sparse centered form with header/footer branding.
- The inspected deployment displays the older `PersonaSanus` identity and lacks the cream splash documented in completed spec 60-BH; it is not evidence of the current checkout's rendered branding. Current source and `context/Design.md` specify the supplied intermed.ec wordmark, favicon, and home splash. Do not use the older deployment as justification for restoring or replacing branding.
- Authenticated pages, empty states, uploaded clinic logos, printed PDFs, responsive layouts, and desktop were not visually inspected. Their recommendations below are source-based hypotheses: `persona-sanus/src/main.rs` contains dashboard, patients, prescriptions, templates, and clinic-logo empty states. Validate their actual presentation and role permissions before implementation.

### Prioritized visual brief

| Priority | Placement and evidence | Image or logo brief | Purpose and conditions |
|---|---|---|---|
| 1 — reuse | Shared header, footer, public verification header; current source and 60-BH | Use `persona-sanus/assets/logo-intermed-transparent-color.svg` on light backgrounds and the supplied white or black variants only on suitable contrasting surfaces. Keep native proportions and the accessible home-link name; use the supplied favicon in browser chrome. | Consistent orientation without commissioning a new mark. Already specified/shipped in the checkout; verify current rendering rather than add duplicates. Do not substitute a clinic logo for the product logo. |
| 1 — refine | Home hero and three-step workflow; visually inspected older deployment | Keep the centered A4 examples and supplied `intermed-cream-splash-colored.svg`. If approved after reviewing the current build, illustrate prepare a draft, explicitly issue online, and verify an issued receta. Show any illustrative QR and verification badge only on the issued document, with a non-scannable mock. Use white paper on existing mint, cream, and blossom cards, flat lines, and generous whitespace. | Make the journey recognizable without implying offline issuance or verification. Reuse existing mock components and brand art first; do not introduce real patient data or a second competing hero image. |
| 2 — optional | Empty patients, prescriptions, and templates lists; source-only | A coordinated set of three small flat spot illustrations: an unlabeled patient file, an A4 document with a few abstract lines, and a stack of blank template sheets. Use Ink/Deep Teal linework and a restrained mint or cream shape; no faces, identifying text, or realistic records. | Help first-time users distinguish work areas while keeping the existing empty-state explanation and primary action dominant. Show only for genuinely empty collections, not failed searches or errors; verify actual state distinctions before design approval. |
| 2 — optional | Clinic settings logo area; source-only | A small neutral outlined landscape frame with a corner crop/contain guide and no invented clinic identity, placed next to existing upload guidance only when no logo exists. Once uploaded, show the actual clinic logo contained at native proportions. | Explain the role of the clinic's own logo without suggesting that a placeholder is the clinic's mark. Preserve existing JPEG/PNG validation and quota behavior; do not put a fictional logo into a template or PDF. |
| 3 — optional | Sign-in and account creation; visually inspected older deployment | If current branding still feels sparse, evaluate one small decorative abstract paper-and-mint motif derived from the supplied splash, above or beside the form without changing the centered layout. No people, padlocks implying certification, or extra logo. | Add warmth without reducing form clarity. Prefer the existing branded header and footer and make no addition if the motif crowds narrow screens or competes with the action. Requires approval because it would change the screen design. |
| Conditional — do not add now | Home trust strip; `Home.md` explicitly excludes it | Only if genuine partner clinics later provide permission, use their supplied wordmarks at native proportions with a truthful caption and documented permission. Never invent logos or recolor supplied marks without permission. | Real-world credibility only; no empty or fabricated strip. A separate approved change to the current home screen authority is required. |

All optional decorative artwork should have empty alternative text or be hidden from assistive technology when adjacent text supplies its meaning; informative logos need an appropriate accessible name. Do not rely on images alone to explain states or actions. Keep pinned issued assets available for authorized desktop cache rendering. Offline desktop draft preview and PDF retain text-only QR, logo and image slots even when asset bytes are cached. No PHI in filenames or URLs.

## 3. Acceptance and verification

- [ ] Current public surfaces and their review limitations are recorded, including the older deployed brand and the difference from the checkout — verification: inspect `/` and `/login` in a browser and compare with 60-BH and current assets → observed and source-only claims are clearly distinguished.
- [ ] Each proposed placement has an image or logo description, priority, purpose, and relevant privacy and brand constraints — verification: review against `context/Design.md`, `context/PRD.md` FR-033 and FR-080–085, and 68-BP → no invented endorsement, patient image, signature or new logo is proposed as fact; the visual journey distinguishes drafts from online issuance and public verification.
- [ ] Product owner records an approve/reject decision for each optional concept and identifies any artwork owner — verification: record the decision here → no optional concept is represented as approved without that decision.
- [ ] Gate: `caveman-blocks run markdown-table-check --path specs/64-BL-imagery-and-logo-recommendations.md` exits 0.
- [ ] User-interface verification: not applicable to the documentation-only deliverable; any later implementation must verify affected screens at desktop and mobile widths and desktop when applicable.
- [ ] Every objective in section 1 is checked.

## 4. Execution and divergences

Scope-change approver: requesting user. Record actual evidence and decisions before checking acceptance criteria. A follow-on implementation must be separately scoped; this recommendation document does not change screen authorities.

### Divergences

None.
