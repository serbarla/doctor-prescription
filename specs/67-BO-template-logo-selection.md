# Spec 67-BO — Template logo selection after asynchronous loading

- Source: User report of a stale selected logo label when library options load asynchronously; `context/screens/TemplateEdit.md`.
- Depends on: 48-AV (complete).
- Project root: repository root.
- Owned files: `persona-sanus/src/forms.rs`, this spec and its completed archive path.
- Gate: `cargo check --manifest-path persona-sanus/Cargo.toml`.
- Desktop-verify: no
- User-interface verification: required — in the template editor, open a saved template with a logo and an image while its asset library loads; confirm both saved labels appear after loading, change each to its empty option and back, and save without changing other fields. Record the browser and outcome.
- Result carried forward: The logo and image selectors display saved choices when asynchronously loaded options appear, without changing stored document data.

## 1. Objectives and scope

- [ ] 1. Keep the logo and image selectors' displayed options synchronized with the document across asynchronous asset loading and user selection, without resetting the document or changing image permissions.

### Out of scope / no-go

- No changes to storage, API, asset authorization, template persistence, or other selectors.
- No code comments.

## 2. Problem and decision

- Problem: Selects receive their values before asset options load; a later matching option may not become selected in the browser.
- Decision: Set each logo and image option's selected state from the document, so insertion of the matching option updates the native selector.
- Open questions: None. Scope-change approver: requesting user, who reported the image dropdown also always shows no image.

## 3. Acceptance and verification

- [ ] Saved logo and image choices display matching labels after delayed asset loading; choosing an empty option or another option updates the visible choice and retains other edits — verification: browser workflow above.
- [x] Gate: `cargo check --manifest-path persona-sanus/Cargo.toml` exits 0.
- [ ] User-interface verification: browser workflow above; record evidence without PHI.
- [ ] Every objective in section 1 is checked.

## 4. Execution and divergences

If required work is outside owned files or differs from this spec, record evidence and request a scope decision before proceeding. Unresolved divergences block completion.

### Divergences

1. Browser verification remains unperformed: `orca ports --json` found no running application, and no delayed-library editor workflow was run. The code compiles, but visible selection and save behavior remain unverified. Impact: the objective and UI acceptance remain unchecked. Owner: implementer; follow-up: run the synthetic browser workflow against a running app with asset storage.
