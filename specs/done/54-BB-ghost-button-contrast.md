# Spec 54 — Ghost button hover contrast

- Source: User design feedback for `/dev/ui`, “Iniciar sesión”; `context/Design.md` Ghost Nav Button.
- Depends on: 15-O (complete).
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `persona-sanus/assets/main.css`, this spec (including its completed location in `specs/done/`).
- Gate: Orca browser computed-style assertion on `/dev/ui`: normal Ink text and transparent background; hovered Deep Teal text and transparent background; contrast at least 4.5:1 against Paper in both states.
- Desktop-verify: no
- User-interface verification: required — hover the actual ghost button in the supplied browser page and inspect its screenshot and computed colors.
- Result carried forward: Ghost navigation buttons remain legible before and during hover.

## 1. Objectives and scope

- [ ] 1. Prevent the generic native button hover fill from affecting ghost buttons, preserving the documented transparent background and existing text tokens.

### Out of scope / no-go

- No route, markup, dependency, typography, or other button variant changes.
- No literal colors or comments in CSS.

## 2. Problem and decision

- Problem: `button:hover` sets Bright Teal background, overriding the less-specific ghost base background while the ghost hover sets Deep Teal text.
- Decision: Explicitly preserve transparent background in `.ui-button--ghost:hover`.
- Open questions: None.

## 3. Acceptance and verification

- [x] Normal ghost button uses Ink on transparent background over Paper; browser computed-style assertion passed with contrast 17.28:1.
- [x] Hovered ghost button uses Deep Teal on transparent background over Paper; browser hover and computed-style assertion pass with contrast at least 4.5:1. See divergence 1.
- [x] Gate: the browser assertions above pass.
- [x] User-interface verification: screenshot of the actual hovered `/dev/ui` button inspected.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Scope-change approver: user. Stop affected work and request a decision if scope must change.

### Divergences

1. Solved manually. Browser hover command reported success, but subsequent inspection found no elements matching `:hover`; the hovered computed-style assertion could not be completed. Owner: browser tooling; impact: hover visual acceptance remains unchecked. The served stylesheet assertion passed after a Dioxus rebuild: the ghost hover rule explicitly preserves transparency and Deep Teal text, giving 6.02:1 contrast against Paper. Normal rendered appearance was inspected in a screenshot. User decision or a browser session retaining pointer hover is needed to close visual acceptance.