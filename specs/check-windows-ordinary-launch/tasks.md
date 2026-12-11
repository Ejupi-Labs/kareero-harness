# Tasks for Ordinary-User Windows Desktop Launch

**Inputs** [Specification](spec.md), [plan and evidence contract](plan.md), [issue](https://github.com/Ejupi-Labs/kareero-harness/issues/40)

All tasks are prospective. The issue's authorized specification handoff precedes implementation and any live action.

## Phase 1 — Setup and review gate

- [ ] T001 Record independent approval of the exact committed `specs/check-windows-ordinary-launch/spec.md` revision and the linked plan and tasks before Harness starts code. Record the approved behavior and resolve material specification findings. FR-007, SC-005.

## Phase 2 — Foundations

- [ ] T002 Add the synthetic selection, prerequisite, process/window, close, output and interruption fixtures in `tests/hosted-desktop/check-windows-ordinary-launch.test.ps1`. Use the [verification matrix](plan.md#verification), demonstrate the tests catch missing behavior and keep fixtures isolated from the official package and live Windows execution. FR-001–FR-006, SC-001–SC-004.
- [ ] T003 Define the allowlisted stage records and final result in `tests/hosted-desktop/check-windows-ordinary-launch.ps1`. Capture helper streams throughout, project known facts, and preserve the last completed stage through abrupt or orderly interruption without depending on an upload or finalizer. FR-006, SC-004.

## Phase 3 — User Story 1 (P1) — Measure the existing launch route

**Independent test** Use the fixtures to exercise one positive route, definite refusals and interrupted or uncertain paths. Live feasibility requires the exact separately authorized Windows attempt and independent verification.

- [ ] T004 [US1] Add the exact manual selector, official repository and reviewed revision guards, bounded safe source acquisition and fixed invocation in `.github/workflows/hosted-desktop.yml`. Preserve the existing archive job's runner, permissions, timeout and existing operations. Scope archive inputs, helper outputs and the existing upload to their prior paths. Cover selection and early refusal in the fixture. FR-001, FR-006, SC-001, SC-004.
- [ ] T005 [US1] Implement pre-Setup runner measurement and pre-Setup/pre-launch rechecks in `tests/hosted-desktop/check-windows-ordinary-launch.ps1`, using `tests/hosted-desktop/runner-preflight.ps1` as the probe reference. Observe the actual image/build, native architecture, interactive console, Default desktop and current active token. Verify that refusals and unknowns prevent the corresponding action. FR-002, FR-006, SC-002, SC-004.
- [ ] T006 [US1] Bind exact package-run, attempt, job, artifact, product and both hashes through `tests/hosted-desktop/receive-windows-package.ps1`. Use `tests/application-delivery/qualify-stock-windows-archive.ps1` in Setup-only mode in `tests/hosted-desktop/check-windows-ordinary-launch.ps1` after the eligibility and fresh-profile checks. Confirm the default entry points and installed payload. Exercise the exact provenance and input-refusal fixtures. FR-003, FR-006, SC-002–SC-004.
- [ ] T007 [US1] In `tests/hosted-desktop/check-windows-ordinary-launch.ps1`, start the stock installed launcher once, bind the single live child to its parent, creation identity, native image and verified digest, user and session, then independently read its rights and native foreground/window ownership. Reuse relevant observations from `tests/windows-distribution/InstalledWindow.cs` under the stock launch contract. FR-004, FR-006, SC-003, SC-004.
- [ ] T008 [US1] Revalidate the bound window and close once via `tests/application-delivery/installed-process-close.ps1`, within the bounds in `plan.md`. Confirm exit, window release and launch resource and staging disposition in `tests/hosted-desktop/check-windows-ordinary-launch.ps1`. Exercise the close and cleanup fixtures and verify the projected `PASS`, `HOLD` and `INCOMPLETE` transitions. FR-005, FR-006, SC-003, SC-004.

## Phase 4 — Combined verification and live handback

- [ ] T009 Verify fixtures, exact workflow selection, cancellation and all public output surfaces against `specs/check-windows-ordinary-launch/plan.md`. Obtain combined review from both implementation leads, Architecture review and applicable UX, test and security evidence on the exact candidate. Resolve material findings and recheck all reviewed identities before merge or dispatch. FR-001–FR-007, SC-001–SC-005.
- [ ] T010 After separate authorization, dispatch the reviewed `.github/workflows/hosted-desktop.yml` selection once on the exact official revision. Independent QA verifies that exact run/attempt, sanitized evidence, applicable package hashes and verdict against `specs/check-windows-ordinary-launch/spec.md`. Link the approved specification, change, exact run, evidence and outcome in the issue. A live attributable runner or stock-launch hold resolves feasibility for that runner and keeps ordinary-user qualification open. FR-007, SC-005.

## Dependencies and Execution Order

T001 gates code. T002 defines the scenarios before implementation. T003 supplies the shared evidence boundary. T004 establishes the official route, followed by eligibility, package/Setup, launch/window and close in T005–T008. T009 gates any authorized dispatch in T010. The tasks share the route and receipt and are ordered for one end-to-end increment.
