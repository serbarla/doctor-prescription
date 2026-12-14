# Spec 80-CB — Varlock configuration validation

- Source: User request to evaluate Varlock for this repository; [Varlock Rust integration](https://varlock.dev/integrations/rust/) and [Docker integration](https://varlock.dev/integrations/docker/); `context/architecture.md` §4 and §14; `persona-sanus/README.md` operational configuration.
- Depends on: Nothing.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `.env.schema`, any additional committed Varlock schema files needed for environment-specific validation, `.env.example`, `.gitignore`, `docker-compose.yml`, `persona-sanus/README.md`, `context/architecture.md`, `context/runbook.md`, `.blocks/varlock-verify.*`, `.blocks/INDEX.md`.
- Gate: `caveman-blocks run varlock-verify --dir .` exits 0 with the pinned Varlock CLI and Docker Compose available; the block runs the isolated checks specified below.
- Desktop-verify: no
- User-interface verification: not applicable — this changes configuration validation and operator workflows, not a graphical surface.
- Result carried forward: Operators can validate and launch local configuration with Varlock, and validate production configuration before deployment without changing the Rust runtime or exposing secrets.

## 1. Objectives and scope

- [x] 1. Define a version-pinned Varlock workflow and committed schema — inventory the app, desktop and Compose configuration described in `context/architecture.md` §14, `.env.example`, `docker-compose.yml` and `persona-sanus/src/`; cover the existing operator-facing variables, their sensitivity, accepted formats, optionality and environment-specific defaults. Preserve the different direct-execution and Compose defaults; do not force optional desktop, backup, update or object-storage features on in unrelated workflows. Where a complete constraint cannot be expressed, document it and preserve existing runtime validation rather than silently changing behavior.
- [x] 2. Protect local secrets and document operation — keep real values out of committed files, ignore local Varlock environment overrides without ignoring committed schemas or examples, and update the example and existing operator documentation. Give exact, root-relative commands for local direct execution, Compose and validation of the actual target production configuration; explain configuration precedence, working-directory handling, installation/version pinning, and how to pass only required values into containers.
- [x] 3. Add an isolated reusable verification block — implement `.blocks/varlock-verify.*` following repository block rules and register it in `.blocks/INDEX.md`. Use synthetic values and temporary isolated configuration only, clean up on success and failure, avoid live services and existing `.env`, databases, volumes and secrets, and provide the gate below. Verify valid and invalid configurations and the Compose injection boundary without starting containers.

### Out of scope / no-go

- No changes to Rust source, application behavior, database, migrations, production Docker image, CI platform, secret-provider accounts or credentials. No Varlock Rust code generation, provider plugin, proxy, or runtime installation in the production image.
- Do not commit or print real secrets, clinical data, private backup decryption keys or resolved production configuration. `BACKUP_AGE_RECIPIENT` is a public recipient, not a decryption key.
- Do not claim that Varlock prevents an agent with filesystem or process access from reading plaintext secrets or inherited environment variables. Do not treat synthetic CI configuration as evidence that a production deployment is valid.
- Do not introduce a production default that accepts Compose's development MinIO credentials. Do not enable the synthetic administrator on a production deployment: `development` and `staging` are isolated, synthetic-data-only environments (`context/architecture.md` §5).
- Do not remove or overwrite an operator's existing `.env` or alter persistent data. If preserving current behavior conflicts with the desired production safeguards, record a divergence and request a scope decision.

## 2. Problem and decision

- Problem: Environment settings are spread across the example file, Compose, documentation and Rust reads. Operators can miss required deployment values or expose secrets in local overrides; validation against an example does not prove that the deployed configuration is safe.
- Decision: Use a pinned standalone Varlock CLI and committed schema as an opt-in preflight and local process wrapper. Keep existing `std::env::var` consumers and the production image unchanged. Resolve the actual target configuration at deploy time and explicitly pass Compose variables to the services that need them. Prefer documented limitations to claiming protection that the CLI cannot provide.
- Open questions: None. Choose a stable, explicitly pinned Varlock release during execution and record the version and installation method in the operator documentation.

## 3. Acceptance and verification

The verification block must create its fixtures in a temporary directory, use synthetic secret values, emit only its small JSON result, and never print resolved secrets. It must fail nonzero if a check or required tool is unavailable. For Compose checks, isolate the project directory and env files so a developer's root `.env` cannot affect results.

- [x] A configuration inventory reconciles documented operator-facing variables with Rust reads and Compose interpolation; the schema documents each variable's applicable runtime, sensitivity and constraints, and preserves optional feature configurations and the direct/Compose default distinction — verification: review `context/architecture.md` §14, schema, Rust env reads and Compose alongside the documented inventory; the reusable block validates representative minimal direct and Compose development configurations successfully without requiring optional features.
- [x] Local override files are ignored while the schema and `.env.example` remain trackable — verification: the block runs `git check-ignore` against representative `.env`, `.env.local`, `.env.development.local` and `.env.production.local` paths and verifies that `.env.schema` and `.env.example` are not ignored; all outcomes match their intended status.
- [x] Malformed values fail before launch — verification: the block runs the documented Varlock preflight on isolated fixtures with an invalid environment value, malformed URL and invalid numeric interval, one case at a time; each exits nonzero, while a valid fixture exits 0. No secret value is printed.
- [x] Production cannot pass the documented preflight with the known development MinIO credentials, missing required production values, insecure or loopback public URLs, or insecure cookies — verification: the block runs separate synthetic production fixtures for each case and expects nonzero; a complete synthetic production fixture passes. Ensure the preflight validates these properties explicitly; simply relying on the Rust release server at a later startup does not satisfy this criterion.
- [x] Compose receives validated synthetic values at the intended boundary — verification: the block runs the documented `varlock run` Compose workflow through `docker compose config --format json` in isolation and checks, without printing the values, that app and MinIO receive matching synthetic asset credentials and the app receives the selected environment and public endpoint. It also checks that an unlisted variable is not automatically forwarded to the app container. No container starts.
- [x] Documentation gives copyable root-relative direct and Compose commands, describes how to validate the actual production values immediately before deploy, explains the difference between validating examples and real target configuration, and states the synthetic-admin and secret-access risks — verification: review the updated README, architecture and runbook; execute their preflight and Compose configuration workflows against isolated synthetic fixtures through the block.
- [x] Gate: `caveman-blocks run varlock-verify --dir .` exits 0; record the pinned Varlock and Docker Compose versions with the execution evidence.
- [x] User-interface verification: not applicable — no graphical surface changes.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Read the applicable project instructions and context documents before executing. Modify only owned files and implement only the objectives above. If a required change is outside scope or ownership, or a dependency or constraint cannot be met, record the divergence and stop affected work; unaffected objectives may continue. The user is the scope-change approver.

For each divergence record current state, evidence and attempts actually made, impact, blocker, owner, and decision or follow-up needed. Leave affected criteria unchecked and note the divergence beside them. Open divergences block completion until resolved or an authorized scope change updates the objectives and criteria.

Reviewed Rust environment reads, Compose mappings and operator workflows. The existing service allowlists required no changes. Corrected the documented rollout fallback to match jobs.rs (100; explicitly set 0 to disable). Varlock 1.26.0 and Docker Compose 5.8.1 passed `caveman-blocks run varlock-verify --dir .` (exit 0). Synthetic fixtures only; no live deployment or container startup.
### Divergences

None.

Archive the spec according to repository conventions only after all applicable acceptance criteria and the gate pass.
