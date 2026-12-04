# Spec 70-BR — Normal desktop window stacking

- Source: User report that the desktop app stays above other apps.
- Depends on: nothing.
- Project root: repository root.
- Owned files: `persona-sanus/src/main.rs`, this spec, and its completed archive path.
- Gate: `cargo build --manifest-path persona-sanus/Cargo.toml --no-default-features --features desktop` and `cargo check --manifest-path persona-sanus/Cargo.toml`.
- Desktop-verify: yes
- User-interface verification: launch the native debug build on macOS and inspect the visible app window’s Core Graphics stacking level; expect the normal level, not the floating level.
- Result carried forward: Desktop starts as a normal window that other apps can cover.

## 1. Objectives and scope

- [x] 1. Start the desktop main window at normal stacking level in debug and release builds.

### Out of scope / no-go

- No changes to web launch, app menus, updater, or focus policy.

## 2. Problem and decision

- Problem: Dioxus Desktop 0.7.10 enables always-on-top by default in debug builds.
- Decision: Supply a native window builder that starts with always-on-top disabled.
- Open questions: None. Scope-change approver: requesting user.

## 3. Acceptance and verification

- [x] A fresh native debug build opens at the macOS normal window layer — verification: launch it and compare the actual window layer to `CGWindowLevelForKey(.normalWindow)`.
- [x] Gate: both build and check commands above exit 0.
- [x] User-interface verification: the visible macOS `intermed.ec` window reported Core Graphics layer `0`, matching the normal window level. Windows and release installers were not run.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

### Divergences

None.
