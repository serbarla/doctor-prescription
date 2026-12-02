# Spec 58-BF — Status gallery layout

- Source: Design feedback for `/dev/ui`, `section#gallery-status`: fix layout and button.
- Depends on: 19-S (complete).
- Project root: repository root. All paths are relative to it.
- Owned files: `persona-sanus/assets/main.css`, `specs/58-BF-status-gallery-layout.md`, `specs/done/58-BF-status-gallery-layout.md`.
- Gate: Browser geometry assertions on the live status gallery at 1365px and 375px viewport widths.
- Desktop-verify: no
- User-interface verification: required — inspect status gallery screenshots at desktop and mobile widths; ensure reservation buttons remain inside their panels.
- Result carried forward: Status samples have consistent, responsive card sizing and contained reservation buttons.

## 1. Objectives and scope

- [x] 1. Give status cards sufficient responsive width and consistent row alignment.
- [x] 2. Stack RX content and size reservation buttons within their panel without changing component behavior; preserve readable disabled action text.

### Out of scope / no-go

- No changes to production status behavior, allocation callbacks, routes, dependencies, or other gallery sections.

## 2. Problem and decision

- Problem: The five-column status grid compresses RX panels; reservation buttons extend beyond their content area and uneven cards obscure the grouping.
- Decision: Apply section-scoped responsive grid sizing, stretch cards within each row, and stack RX content with a contained full-width action.
- Open questions: None.

## 3. Acceptance and verification

- [x] Desktop: status cards form three equal columns with aligned row heights — live browser geometry at 1365px passed.
- [x] Mobile: cards form one column without section overflow — live browser geometry at 375px passed.
- [x] All three reservation buttons remain within RX panel padding; the allocating sample stays disabled with readable text — browser geometry, computed styles, and DOM state at both widths passed.
- [x] Gate: browser assertions passed at both viewport widths after the final CSS edit.
- [x] User-interface verification: desktop and mobile viewport screenshots inspected after the final CSS edit.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Scope-change approver: requesting user. No behavior or markup changes required.

Browser evidence: 1365px produced three columns; 375px produced one. Row alignment, section containment, button containment, disabled state, and disabled text styles passed. An initial page-wide overflow assertion exposed the unrelated Dioxus development toast; section-specific overflow checks pass. Selector screenshots clipped offscreen content, so viewport screenshots supplied visual evidence.

### Divergences

None.
