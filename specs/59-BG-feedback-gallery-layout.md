# Spec 59-BG — Feedback gallery readability

- Source: Design feedback for `/dev/ui`, `section#gallery-feedback`: fix layout and ease of reading.
- Depends on: 19-S (complete).
- Project root: repository root. All paths below are relative to it.
- Owned files: `persona-sanus/assets/main.css`, `specs/59-BG-feedback-gallery-layout.md`, `specs/done/59-BG-feedback-gallery-layout.md`.
- Gate: Live browser geometry and computed-style assertions at 1365px and 375px viewport widths.
- Desktop-verify: no
- User-interface verification: required — inspect live feedback section screenshots at desktop and mobile widths.
- Result carried forward: Readable notice examples and consistently spaced feedback cards without horizontal overflow.

## 1. Objectives and scope

- [ ] 1. Widen feedback examples into a responsive two-column grid, with aligned cards and a full-width confirmation example.
- [ ] 2. Separate notice titles from descriptions and remove excessive paragraph margins within this gallery section.

### Out of scope / no-go

- No production component changes, callbacks, routes, dependencies, or other gallery sections.

## 2. Problem and decision

- Problem: Narrow auto-fit columns compress notices and confirmation actions, while inline titles and paragraph margins weaken readability.
- Decision: Use section-scoped CSS, two columns on wide screens and one on narrow screens, with existing spacing and typography tokens.
- Open questions: None.

## 3. Acceptance and verification

- [ ] Desktop: two equal columns, consistent row heights, and full-width confirmation card — browser geometry at 1365px.
- [ ] Mobile: one column; all feedback cards and actions contained within the section — browser geometry at 375px.
- [ ] Notice titles occupy their own line with compact paragraph spacing — computed styles at both widths.
- [ ] Gate: live browser assertions pass after final CSS edit.
- [ ] User-interface verification: inspect desktop and mobile screenshots after final CSS edit.
- [ ] Every objective in section 1 is checked.

## 4. Execution and divergences

Scope-change approver: requesting user.

### Divergences

1. Live verification blocked: the supplied `/dev/ui` URL now renders “Esta vista solo existe en compilaciones de desarrollo.” The original browser tab disappeared; a new tab confirmed this runtime limitation. Owner: requesting user/runtime owner. A development build serving the gallery is needed to complete the live gate; acceptance criteria remain unchecked.

   Verification after the CSS edit: an isolated throwaway HTML fixture using the real stylesheet passed browser assertions at 1365px (two columns, contained cards, block titles, full-width final card) and 375px (one column, contained cards, block titles). Both screenshots were inspected. This proves scoped styling on representative markup, not the complete live gallery or its actual confirmation controls. The fixture was removed after verification.
