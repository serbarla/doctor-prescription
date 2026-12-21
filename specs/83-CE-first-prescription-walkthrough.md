# Spec 83-CE — First prescription without setup detours

- Source: Synthetic fresh-practice browser walkthrough; `context/PRD.md` §§2, 4, 8; `context/sitemap.md` §3; `context/Design.md` form and action conventions.
- Depends on: 68-BP (online issuance), 74-BV and 78-BZ (registration), 76-BX (patient access), 77-BY (approved template sharing); all complete.
- Project root: `.`. All paths and commands below are relative to it.
- Owned files: `specs/83-CE-first-prescription-walkthrough.md`, `persona-sanus/Cargo.toml`, `persona-sanus/Cargo.lock`, `persona-sanus/src/{browser.js,browser.rs,main.rs,http.rs,forms.rs,api.rs,api_server.rs,service.rs,desktop_local.rs}`, `persona-sanus/src/ui/{portal.rs,registration.rs}`, `persona-sanus/assets/main.css`, `context/screens/{AuthPage,Dashboard,PatientNew,PrescriptionNew,PrescriptionDetail,PrescriptionPreview,Prescriptions}.md`. Request approval before expanding ownership.
- Gate: `cd persona-sanus && cargo test --locked --no-default-features --features server --bin persona-sanus security_header_tests && cargo test --locked --no-default-features --features server --bin persona-sanus patient_arco_export_route && cargo test --locked --no-default-features --features server --bin persona-sanus patient_prescription_access_tests && dx build --release --fullstack`. These checks also gate objective 1 independently.
- Desktop-verify: yes
- User-interface verification: `required` — Chromium against an isolated release server for objective 1; browser and native desktop for shared workflow changes. Use synthetic records only; record route/state transitions and accessibility results, not personal data or credentials.
- Result carried forward: a doctor can add or select a patient, write, review, issue and print a prescription without having to configure a template first.

## 1. Objectives and scope

- [x] 1. Restore release-browser patient navigation before redesign work. Keep the production content security policy (CSP) intact. Replace dynamic script evaluation in patient export and patient portal browser operations without changing authorization, consent, export, or desktop behavior.
- [x] 2. Make `Nueva receta` actionable in an empty practice. Search by patient name or cédula, offer `Agregar paciente` beside search, reuse duplicate handling, and select the saved patient on return without discarding prescription input. Offer and preselect `Receta estándar` when no personal template is available and no eligible template was explicitly selected. Use an immutable standard layout with no prefilled clinical content; personal and authorized shared templates remain optional.
- [x] 3. Guide the doctor through `Paciente → Medicamentos → Revisar y emitir`. Use one visible draft-save action that persists prescription and medication edits; surface failures without losing input or issuing partial work. Keep online `Firmar y emitir` explicit after review. Show `Receta emitida` with one prominent print action and secondary download; say `Abrir PDF para imprimir` on web where the action opens a PDF. Reuse the issued document in history.
- [x] 4. Show `Médico independiente` as a visible registration choice with `Atiendo en mi propio consultorio`. Tell clinicians what required details to have ready, move genuinely optional details out of the main path, and leave an obvious `Ahora no` for optional two-step verification. Preserve all other account modes, validation, and challenges on enabled factors.

### Out of scope / no-go

- No prescribed medication defaults, automated clinical decisions, automatic issuance, permissions expansion, reuse of unapproved template versions, or changes to issued documents.
- No production `'unsafe-eval'`, disclosure of patient data in URLs, removal of export/consent controls, weakening of practice boundaries, or changes to desktop offline authorization.
- Objective 1 was authorized and completed separately. The product owner has since authorized objectives 2–4 and added `persona-sanus/src/desktop_local.rs` to the owned files for atomic offline draft saves and standard drafts. Offline authorization is unchanged.

## 2. Problem and decision

- Problem: A desktop-width browser walkthrough of a new solo practice found that the patient detail view stalled during navigation after a CSP exception. `Nueva receta` also opened empty patient and template selectors with no recovery action, forcing patient creation and template publishing outside the prescription flow. The editor exposed separate saves and signing before medication entry, and web `Imprimir` actually opened a PDF.
- Decision: Restore production navigation first. Then remove the setup prerequisites from the main workflow, preserve deliberate review and issuance, and prefer direct labels and visible actions over a separate guided tour.
- Open questions: Recruit older practicing doctors for the uncoached validation — product owner. The release blocker fix does not depend on recruitment.

## 3. Acceptance and verification

- [x] Objective 1: On the production-policy release build, register as a solo doctor, save a new patient, wait for history and portal controls, click `Nueva receta`, and observe an interactive form with the patient selected without reload or evaluation errors. Return to the patient and download its JSON as the authorized practice owner. Verify the production header excludes `'unsafe-eval'`. Exercise portal offline/reconnect and a consented patient PDF, and confirm unrelated/unauthorized access is denied by the gate.
- [x] Objective 2: In a new practice with no patients or templates, start `Nueva receta`, add a patient, and return with patient and `Receta estándar` selected without going to `Plantillas`. Try cancellation, a duplicate cédula, two similar patient names, and an explicit eligible personal or shared template. Existing input is preserved, dupes are not silently created, identity is distinguishable, and explicit template selection wins.
- [x] Objective 3: Add and edit medication fields, save and reopen the draft, then preview. Verify review preserves the patient, edits and template. A failed save shows a recoverable error without changing issuance state. On desktop, disconnect, save a draft, and reconnect: no issue number exists until explicit online issuance. Issue once, verify the code publicly, download the PDF, and print/reprint the same issued prescription via history without creating a new one.
- [x] Objective 4: Register a solo doctor by keyboard, correct a validation error without losing valid fields, skip MFA, and arrive at `Panel`. The patient and clinic choices still route correctly; an enabled factor still requires its challenge.
- [ ] Accessibility and usability: At desktop width and 200% browser zoom, complete the first-prescription and reprint path without clipped actions, blocked keyboard focus or unlabeled fields; verify visible focus, AA contrast, and at least 44 CSS px targets for primary actions. Have older practicing doctors complete both tasks with no coaching. Record completion, wrong turns and time separately; measure the PRD p90 under 60 seconds separately for repeat prescriptions, excluding registration. Technical walkthrough complete; participant sessions and p90 remain open.
- [x] Gate: all commands in the header pass after the last code change.
- [x] User-interface verification: required synthetic workflows in Chromium and native macOS completed; see evidence below.
- [x] Every objective in section 1 is checked.

## 4. Execution and divergences

The product owner approves scope changes. Archive only after all objectives, criteria and gates pass.

### Objective 1 evidence

- Release gate passed: 3 security-header tests, 1 patient export route test, 4 patient prescription access tests, and the fullstack web release build. The isolated release response did not allow `'unsafe-eval'`.
- Browser, synthetic data: the patient form saved, history and portal controls finished loading, the owner downloaded a JSON export, and `Nueva receta` opened with the patient selected without reloading. The browser console was empty at the handoff.
- Browser, synthetic consent: the staff request reached the intended patient, the patient accepted and downloaded `receta.pdf`. Emulated offline mode hid the patient's PDF action and showed the offline message; reconnect restored it and restored the staff portal controls independently.

### Objectives 2–4 evidence

- Chromium against an isolated release server: the independent-doctor choice worked by keyboard, an invalid cédula could be corrected without reentering valid fields, and `Ahora no` reached `Panel`. Patient and clinic sign-ups reached `/portal` and `/dashboard` respectively. Enabled-factor and session-assurance tests passed.
- Chromium: a practice without templates or patients reached the prescription editor without visiting `Plantillas`. Canceling patient creation retained the entered diagnosis; a successful save retained it and selected the patient and standard layout. Search distinguished similar patients by cédula without adding it to the URL, an exact duplicate was refused, and an explicitly linked published personal version won over the fallback.
- Chromium: an invalid medication save retained input and left the server draft unchanged and unnumbered. A valid save survived reopening and subsequent edits appeared in A4 review. Explicit issuance produced a publicly authentic record, the PDF downloaded, and the id used for inline PDF opening stayed the same in history.
- Native macOS: the prescription reselected the newly created patient and standard layout. While the isolated server was stopped, a single save queued the edited draft, A4 still showed the patient and edits, and no number or enabled issue action appeared. Reconnect acknowledged the same unnumbered draft; explicit issuance assigned its number. The issued screen and history row for that number both opened the macOS Print panel; both were canceled without spooling.
- Chromium at desktop width and actual 200% page zoom: the workflow and history retained labeled controls and visible keyboard focus. The primary continue, save, sign and print controls measured 45.5 CSS px high without horizontal clipping; the white-on-teal action colors have 6.02:1 contrast.
- Final verification after the last code change: header gate passed. Focused server coverage added standard layout, registration, template sharing, prescription authorization, and two MFA challenge tests (53 server tests total across the gate and focused runs). Desktop build passed with 12 draft/cache and 9 PDF/native-handoff tests.

### Divergences

- **Participant validation and repeat-prescription p90 remain open.** Synthetic browser and macOS walkthroughs verified behavior and technical accessibility, not uncoached usability. No participant completion times, wrong turns, or repeat-prescription p90 were measured. The product owner must recruit older practicing doctors for the two uncoached tasks and collect repeat-prescription timing separately, excluding registration. Keep the accessibility and usability criterion unchecked and this spec unarchived until that evidence is recorded.
