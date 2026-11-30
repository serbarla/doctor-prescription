# Spec 54 — Field error accessibility

- Source: `/dev/ui` accessibility tree and `context/Design.md` form input guidance.
- Depends on: nothing.
- Project root: repository root. All paths and commands are relative to it.
- Owned files: `persona-sanus/src/ui/form.rs`, `persona-sanus/src/ui/gallery.rs`, `specs/done/54-BB-field-error-accessibility.md`.
- Gate: `cd persona-sanus && cargo check`.
- Desktop-verify: no
- User-interface verification: required — inspect the text, textarea and select error examples in `/dev/ui` with the browser accessibility tree; each control must expose its error as a description.
- Result carried forward: screen-reader users can discover the relevant validation error when returning to an invalid field.

## 1. Objectives and scope

- [x] 1. Associate validation errors with the affected text, textarea and select controls without changing their visible rendering, and add a textarea-error example to the gallery.

### Out of scope / no-go

- Do not change validation rules or existing form layout.
- Do not add dependencies or code comments.

## 2. Problem and decision

- Problem: an invalid control exposes its label and invalid state but not the displayed error as its accessible description.
- Decision: expose the existing error through the control's ARIA description, without generating IDs or changing the rendered message.
- Open questions: None.

## 3. Acceptance and verification

- [x] Text, textarea and select errors expose their corresponding accessible descriptions, while controls without errors have none — verified in Chromium's accessibility tree.
- [x] Gate: `cd persona-sanus && cargo check` passes with 15 pre-existing warnings.
- [x] User-interface verification: the gallery shows the textarea error and focus ring; Chromium's accessibility tree exposes all three error descriptions.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

### Divergences

1. **Resolved — textarea example missing.** The scope approver authorized adding `persona-sanus/src/ui/gallery.rs` to exercise the textarea error in the UI. Chrome's accessibility tree now exposes `Revisa las notas.` as its description.
