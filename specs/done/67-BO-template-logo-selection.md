# Spec 67-BO — Template logo selection after asynchronous loading

- Source: User report of a stale selected logo label when library options load asynchronously; `context/screens/TemplateEdit.md`.
- Depends on: 48-AV (complete), 68-BP (complete).
- Cutover baseline: verify the editor against the shared `forms.rs` after [68-BP](68-BP-online-first-prescriptions.md).
- Project root: repository root.
- Owned files: `persona-sanus/src/forms.rs`, this spec and its completed archive path.
- Gate: `cargo check --manifest-path persona-sanus/Cargo.toml`.
- Desktop-verify: no
- User-interface verification: required — in a connected browser against the current build with configured asset storage, open a synthetic saved template while its asset library loads. Confirm both saved labels after loading; change each to its empty option and back, save, then reopen and confirm the saved choices and unrelated edits. Record the browser and outcome.
- Result carried forward: The logo and image selectors display saved choices when asynchronously loaded options appear, without changing stored document data.

## 1. Objectives and scope

- [x] 1. Keep the logo and image selectors' displayed options synchronized with the document across asynchronous asset loading and user selection, without resetting the document or changing image permissions.

### Out of scope / no-go

- No changes to storage, API, asset authorization, template persistence, publish-time asset pins, or other selectors. This is template-editor state only; do not alter pinned assets in issued records or the text-only offline draft rendering required by 68-BP.
- No code comments.

## 2. Problem and decision

- Problem: Selects receive their values before asset options load; a later matching option may not become selected in the browser.
- Decision: Set each logo and image option's selected state from the document, so insertion of the matching option updates the native selector.
- Open questions: None. Scope-change approver: requesting user, who reported the image dropdown also always shows no image.

## 3. Acceptance and verification

- [x] Saved logo and image choices display matching labels after delayed asset loading; choosing an empty option or another option updates the visible choice and retains other edits — verified in Chrome.
- [x] Current gate: `cargo check --manifest-path persona-sanus/Cargo.toml` exited 0 against the post-68-BP checkout.
- [x] User-interface verification: completed in Google Chrome via Orca Computer Use with synthetic data only.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

If required work is outside owned files or differs from this spec, record evidence and request a scope decision before proceeding. Unresolved divergences block completion.

### Verification evidence

The post-68-BP `forms.rs` already derives each option's `selected` state from the document. No product code change was needed.

Google Chrome on macOS opened a synthetic saved template against the current web build and disposable MinIO storage. A local proxy held successful `GET /api/assets` responses for 8 seconds. Chrome exposed `Sin logo` and `Sin imagen` while the responses were pending, then `spec67-logo.png` and `spec67-image.png` after release.

In the same build, each native dropdown switched to its empty option and back. The caption remained intact. An edited caption stayed visible through the logo changes. Chrome showed `Borrador guardado.` after saving, then showed both saved filenames, the edited caption, and the unchanged synthetic body after reload. No patient data was used.

### Divergences

None open.
