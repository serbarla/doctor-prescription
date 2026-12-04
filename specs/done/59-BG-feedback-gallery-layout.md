# Spec 59-BG — Feedback gallery readability

- Source: Design feedback for `/dev/ui`, `section#gallery-feedback`: fix layout and ease of reading.
- Depends on: 19-S (complete), 68-BP (complete).
- Cutover baseline: validate against the current [post-68-BP gallery](done/68-BP-online-first-prescriptions.md), not historical markup.
- Project root: repository root. All paths below are relative to it.
- Owned files: `persona-sanus/assets/main.css`, `specs/59-BG-feedback-gallery-layout.md`, `specs/done/59-BG-feedback-gallery-layout.md`.
- Gate: run `cd persona-sanus && dx serve --fullstack --port 8095` without `--release`; assert live geometry and computed styles at `/dev/ui#gallery-feedback` at 1365px and 375px.
- Desktop-verify: no
- User-interface verification: required — inspect live feedback section screenshots at desktop and mobile widths.
- Result carried forward: Readable notice examples and consistently spaced feedback cards without horizontal overflow.

## 1. Objectives and scope

- [x] 1. Widen feedback examples into a responsive two-column grid, with aligned cards and a full-width confirmation example.
- [x] 2. Separate notice titles from descriptions and remove excessive paragraph margins within this gallery section.

### Out of scope / no-go

- No production component changes, callbacks, routes, dependencies, feedback copy or other gallery sections. Do not restore provisional issuance or number-reservation examples removed by 68-BP.

## 2. Problem and decision

- Problem: Narrow auto-fit columns compress notices and confirmation actions, while inline titles and paragraph margins weaken readability.
- Decision: Use section-scoped CSS, two columns on wide screens and one on narrow screens, with existing spacing and typography tokens.
- Open questions: None.

## 3. Acceptance and verification

- [x] Desktop: two equal columns, consistent row heights, and full-width confirmation card — browser geometry at 1365px.
- [x] Mobile: one column; all feedback cards and actions contained within the section — browser geometry at 375px.
- [x] Notice titles occupy their own line with compact paragraph spacing — computed styles at both widths.
- [x] Gate: live browser assertions pass after final CSS edit.
- [x] User-interface verification: inspect desktop and mobile screenshots after final CSS edit.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Scope-change approver: requesting user.

### Divergences

Resolved: `cd persona-sanus && dx serve --fullstack --port 8095` served the current debug gallery. Live browser assertions passed at 1365px and 375px without further CSS changes.

At 1365px, two 588px columns aligned each row and the confirmation card spanned both columns. At 375px, one 327px column contained all 11 cards and both confirmation actions. At both widths, all four notice titles used block display and their paragraphs had zero vertical margins. Full feedback-section screenshots were inspected at both widths.

No open divergences.
