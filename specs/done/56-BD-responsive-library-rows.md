# Spec 56 — Responsive image-library rows

- Source: `/dev/ui` gallery image-library examples and `context/Design.md` layout guidance.
- Depends on: nothing.
- Project root: repository root. All paths and commands are relative to it.
- Owned files: `persona-sanus/assets/main.css`, `specs/done/56-BD-responsive-library-rows.md`.
- Gate: not applicable — CSS-only change; browser layout verification directly exercises the affected surface.
- Desktop-verify: no
- User-interface verification: required — inspect ready, pending and deleting image examples at desktop and narrow widths; text and controls must not overlap or overflow their cards.
- Result carried forward: image details and actions remain legible in narrow library rows.

## 1. Objectives and scope

- [x] 1. Make library rows wrap when their image, details and action cannot fit on one line; preserve wide layouts.

### Out of scope / no-go

- Do not change image data, actions, quota behavior, or other component layouts.
- Do not add dependencies or code comments.

## 2. Problem and decision

- Problem: narrow image-library cards squeeze metadata beneath the delete action, making names and dimensions illegible.
- Decision: allow row wrapping and reserve a reasonable minimum width for metadata.
- Open questions: None.

## 3. Acceptance and verification

- [x] Ready, pending and deleting gallery examples have no overlapping or overflowing row children at 320px and 1365px; browser bounding boxes confirmed all seven rows.
- [x] A long unbroken filename wraps inside the metadata region in an isolated browser fixture using the branch stylesheet.
- [x] All seven gallery rows remain horizontal at 500px, where the single-column cards provide sufficient width.
- [x] Gate: not applicable; browser layout verification covers the CSS-only change.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

### Divergences

None.
