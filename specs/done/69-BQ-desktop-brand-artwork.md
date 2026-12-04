# Spec 69-BQ — Desktop brand artwork

- Source: User report of missing desktop images and logos.
- Depends on: 52-AZ desktop style parity and 60-BH branding (complete).
- Project root: repository root.
- Owned files: `persona-sanus/src/main.rs`, `persona-sanus/src/brand_assets.rs`, `persona-sanus/src/ui/brand.rs`, `persona-sanus/src/ui/gallery.rs`, and this spec and its completed archive path.
- Gate: `cargo check --manifest-path persona-sanus/Cargo.toml` and `cargo build --manifest-path persona-sanus/Cargo.toml --no-default-features --features desktop`.
- Desktop-verify: yes
- User-interface verification: required — launch the native Cargo build and inspect the home wordmark and splash without staged image files.
- Result carried forward: Desktop renders the same bundled artwork as web without relying on Dioxus asset staging.

## 1. Objectives and scope

- [x] 1. Make the existing wordmark, splash, gallery branding, and favicon available to native desktop builds while retaining web asset handling.

### Out of scope / no-go

- No changes to artwork, styling, dependencies, uploaded images, or offline clinical-document rules.

## 2. Problem and decision

- Problem: Desktop points at Dioxus-managed artwork URLs, but an ordinary Cargo build does not stage the corresponding files, as previously observed for the stylesheet in 52-AZ.
- Decision: Embed the existing artwork in desktop builds; keep the existing web asset pipeline and wordmark crop.
- Open questions: None. Scope-change approver: requesting user.

## 3. Acceptance and verification

- [x] Desktop home renders the cropped wordmark and splash without staged assets — verification: launch the Cargo-built native window and inspect the rendered Home page.
- [x] Gate: both commands above exit 0.
- [x] User-interface verification: macOS native Home visibly rendered the cropped color wordmark in the navigation and the original cream splash in the hero. Windows and signed installers were not exercised.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Record observed evidence below. Scope changes require the requesting user's decision.

### Divergences

None.
