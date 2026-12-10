# Spec 71-BS — Registration context amendments

- Source: `context/PRD.md` D-03 and §9; `context/architecture.md` authentication; `context/database-design.md` clinic membership; `context/sitemap.md`; `context/screens/INDEX.md`; user-approved registration rewrite.
- Depends on: 31-AE.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `specs/71-BS-registration-context.md`, `context/PRD.md`, `context/architecture.md`, `context/database-design.md`, `context/sitemap.md`, `context/screens/INDEX.md`, `context/screens/AuthPage.md`, `context/screens/done/*.md`, `context/screens/PatientPortal.md`
- Gate: `caveman-blocks run markdown-table-check --path context`
- Desktop-verify: no
- User-interface verification: `not applicable` — documentation-only; document required future browser and desktop workflows, but do not claim to observe an unimplemented UI.
- Result carried forward: authoritative context distinguishes shipped behavior from the approved registration, access, membership and sharing targets.

## 1. Objectives and scope

- [x] 1. Amend the PRD and architecture to explicitly supersede D-03's single-clinic membership, first-account bootstrap, mandatory doctor/administrator MFA and the patient-app non-goal only for the requested patient portal. Keep other non-goals intact. Specify patient, solo-doctor and clinic registration, password-only sessions unless a factor is enabled, optional post-login MFA and fresh challenges for enabled factors; unverified identifiers never block clinical access and no external verification is claimed.
- [x] 2. Amend database and architecture targets for multiple memberships and session-selected active practice, online switching with practice-bound offline work, solo owner permissions, account-bound doctor invitations, explicit clinician-initiated and patient-accepted record links, and clinic-approved immutable template versions. Preserve existing IDs, ownership, enrolled factors and history. No demographic match grants patient access; patient portal excludes drafts, staff APIs, sync and desktop caches. Record remote MFA changes cannot be learned offline.
- [x] 3. Amend sitemap, index and affected screen documents to specify target routes/guards and `es-EC` labels, empty, loading, offline, validation and accessible keyboard/focus states for registration, invitations, patient consent and prescription access, practice selection, optional MFA and template review. Follow `context/screens/INDEX.md` screen shape, including new `PatientPortal.md` if needed. Correct both erroneous `done/AuthPage.md` index references to `AuthPage.md`; amend the actual file without moving it. Identify target features as planned, never as shipped. Document synthetic browser and desktop verification, with no secrets or real PHI.

### Out of scope / no-go

- No application, migration or unrelated context changes; do not imply external identity, license or clinic verification, email delivery, or real-world proofing exists.
- No invented implementation status; keep existing shipped behavior and historical decisions distinguishable from approved targets.

## 2. Problem and decision

- Problem: existing context mandates a single clinic, bootstrap and privileged MFA and excludes a patient app, contradicting the approved flows.
- Decision: amend authority documents first; dependent implementation specs provide detailed executable contracts.
- Open questions: None. The user approves any scope or ownership change.

## 3. Acceptance and verification

- [x] Inspect each amended authority document: all four supersessions are explicit, targets are not marked shipped, patient access requires patient acceptance and MFA/offline limitations are accurate.
- [x] Inspect index and affected screen documents against index §1.2: actual authentication path is corrected; `es-EC` copy, all named states and accessible browser/desktop workflows are specified.
- [x] Gate: `caveman-blocks run markdown-table-check --path context` exits 0 (`33` files, `376` tables, no mismatches).
- [x] User-interface verification: not applicable; no UI is changed.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

Read only relevant context ranges and source anchors. Worker input including system instructions, tools and output reserve has a 300k-token maximum; target an estimated 200k or less. Use the runtime token counter if available, never assert an unmeasured exact count. If the estimate exceeds 200k, request the user's approval to split into another sequential spec before execution without weakening scope. Do not copy whole PRDs, code files or prior specs into worker prompts. Record evidence, attempts, impact, blocker, owner and needed user decision for any divergence; leave affected criteria unchecked. Incomplete dependencies block work. Archive only after all criteria and gate pass.

### Divergences

1. **Resolved by dependency amendment.** The earlier inspection found 31-AE's launch evidence incomplete and 35-AI unchecked; no implementation or verification was attempted at that point. 31-AE now has recorded closure in `specs/done/31-AE-style-a11y-and-docs-close.md`. The registration context does not consume update-channel or signing evidence, so 35-AI is no longer a dependency.
