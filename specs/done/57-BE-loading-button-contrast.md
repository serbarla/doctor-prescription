# Spec 57 — Loading button contrast

- Source: User design feedback for `/dev/ui`, “Guardando…”; `context/Design.md` Outlined Secondary Button.
- Depends on: 15-O and 19-S (complete).
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `persona-sanus/assets/main.css`, this spec including its completed location.
- Gate: Browser computed-style assertions on `/dev/ui`: loading Secondary has opacity 1, Mist text and border, transparent background, contrast at least 4.5:1 against Paper, disabled and aria-busy true.
- Desktop-verify: no
- User-interface verification: required — inspect the rendered loading button screenshot and computed styles in the supplied browser page.
- Result carried forward: Loading buttons remain legible without becoming actionable.

## 1. Objectives and scope

- [x] 1. Preserve full contrast while a shared button is busy; retain disabled semantics and ordinary disabled styling.

### Out of scope / no-go

- No component API, route, dependency, or non-loading disabled style changes.
- Use existing design tokens; no code comments.

## 2. Problem and decision

- Problem: Native `button:disabled` fills the loading Secondary with Mist, matching its text and hiding the label. Shared disabled opacity also fades the outline.
- Decision: Preserve a transparent background for busy Secondary buttons, override opacity for disabled buttons with aria-busy true, and use a progress cursor. Keep the documented Mist outline/text and native disabled behavior.
- Open questions: None.

## 3. Acceptance and verification

- [x] Loading Secondary: browser assertions passed: opacity 1, Mist text and outline, transparent background, contrast 6.96:1, disabled true and aria-busy true.
- [x] Ordinary disabled Primary retains opacity .55 and disabled true; browser assertion passed.
- [x] Gate: browser computed-style assertions passed on the supplied `/dev/ui` page.
- [x] User-interface verification: inspected screenshot of rendered loading Secondary; label and outline are visible.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Scope-change approver: user. Stop affected work if ownership or scope must change.

### Divergences

None.
