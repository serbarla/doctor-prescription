# Spec 55 — Accessible image quota

- Source: `/dev/ui` Chromium accessibility tree and `context/Design.md` accessibility guidance.
- Depends on: nothing.
- Project root: repository root. All paths and commands are relative to it.
- Owned files: `persona-sanus/src/ui/domain.rs`, `specs/done/55-BC-quota-accessible-name.md`.
- Gate: `cd persona-sanus && cargo check`.
- Desktop-verify: no
- User-interface verification: required — inspect the gallery quota examples in a browser accessibility tree and check the displayed quota visually.
- Result carried forward: a screen reader identifies the image-library quota and announces its actual usage.

## 1. Objectives and scope

- [x] 1. Give the shared quota progress indicator an accessible name containing actual usage, preserving visible layout.

### Out of scope / no-go

- Do not change quota limits, arithmetic, styling, or upload behavior.
- Do not add dependencies or code comments.

## 2. Problem and decision

- Problem: Chromium exposes the library quota progress bar without a name, leaving screen-reader users unable to identify what its numeric value means.
- Decision: include the actual usage in the accessible name while retaining the existing numeric progress semantics.
- Open questions: None.

## 3. Acceptance and verification

- [x] At 1 of 5, 5 of 5, and 0 of 0, Chrome's accessibility tree exposes the library quota name and exact usage.
- [x] The gallery visibly retains the quota label and progress track.
- [x] Gate: `cd persona-sanus && cargo check` passes with 15 pre-existing warnings.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

### Divergences

None.
