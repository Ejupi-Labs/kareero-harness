---
description: "Proposed implementation tasks for exact saved campaign CV inspection"
---

# Tasks — Inspect a saved campaign CV

**Input** [Specification](spec.md), [plan](plan.md), [inspection contract](contracts/saved-cv-inspection.md) and [acceptance procedures](acceptance.md).

**Format** `[ID] [P?] [Story?] Description`. The `[P]` tasks may proceed in parallel in disjoint files after T001. All implementation and runtime verification below are future work.

## Phase 1 — Prerequisites

- [ ] T001 Obtain fresh written project owner and independent QA approval of the exact revised package, then a separate implementation assignment for that package. Resolve material findings before code and record the Architecture and Product Design reviews under the [Constitution Check](plan.md#constitution-check). Confirm written dependency boundaries and keep unverified candidate prerequisites open. Applies to FR-001 through FR-008 and SC-001 through SC-004.

## Phase 2 — Disjoint work after approval and dispatch

- [ ] T002 [P] [US3] Build isolated versioned inspection state in `src-tauri/src/saved_cv_inspection/state.rs` with passive readback, durable admission, stage and terminal fencing, separate page position and credited checks, and correlated decision settlement. Use portable state controls for absence, readable partial state and unreadable outcomes. Covers FR-002, FR-005, FR-006 and FR-007.
- [ ] T003 [P] [US2] Build the isolated ordered DOCX parser and comparison in `src-tauri/src/saved_cv_inspection/ordered_content.rs` against bound review, provenance and decoded page inputs, including role and passage mapping. Verify ordered occurrence, repeats, accents, punctuation, terminal text, natural breaks and unknown or missing source roles. Covers FR-003 and SC-002.
- [ ] T004 [P] [US2] Define typed page, check, finding and decision contracts in `src-tauri/src/saved_cv_inspection/contract.rs` and `src/saved-cv-inspection-contract.ts`, including exact evidence keys, check states, resume position and settlement revision. Use the [native contract](contracts/saved-cv-inspection.md) as the common interface for isolated tasks. Covers FR-004, FR-005 and FR-006.
- [ ] T005 [P] [US2] Build the portable synthetic view and fault controls in `src/saved-cv-inspection-view.ts`, `src/saved-cv-inspection-view.test.ts` and `src-tauri/src/saved_cv_inspection/tests/fault_controls.rs`. Use typed substitutes for binding, pages and operations. Exercise focus, keyboard and screen-reader structure, position and finding navigation, evidence wording and failure states. Use known synthetic inputs for these controls and hold the unseen CV for independent [acceptance](acceptance.md#independent-synthetic-specimens). Covers FR-004, FR-005, FR-006, FR-007 and SC-003.

## Phase 3 — Coordinated native and desktop integration

- [ ] T006 [US1] Coordinate guarded shared reads, commands and permissions, receipt and history integration, and the typed editor route with the campaign editor owner. Reuse the guarded paths in `src-tauri/src/campaign_materials.rs`, `src-tauri/src/career_documents.rs` and `src-tauri/src/career_document_db.rs`. Confirm ownership and shared interfaces before making integration changes. Covers FR-001, FR-002, FR-006 and FR-008.
- [ ] T007 [US1] Integrate the shared passive Save-time lineage adapter under v1 and upgraded guards and wire the exact receipt and history entries in `src/campaign-reviewed-material.ts`, `src/goal-material-history.ts` and `src/native-campaign-reviewed-material.ts`. Connect the bounded seam through `src-tauri/src/lib.rs` and main-window command permissions. Verify foreign-scope and capability refusals via `src-tauri/tests/renderer_command_permissions.rs` and the desktop adapter tests. Covers FR-001, FR-002 and FR-008.
- [ ] T008 [US2] Connect native roles and pre-conversion comparison to attempt admission and verified local Writer, decoder and font resolution. Use an isolated profile, bounded owned work, deadlines and exit or containment. Freshly look up and rehash the actual original and recheck provenance after conversion, independently of staging, before accepting output. Bind pages and evidence and enforce the ended-attempt fence. Exercise the [fidelity and refusal controls](acceptance.md#content-and-page-fidelity) using existing synthetic fixture patterns. Covers FR-003, FR-004, FR-007 and SC-002.
- [ ] T009 [US2] Integrate the shared view with both entries. Implement last viewed page recovery separate from check credit, keyboard and screen-reader findings, applicable blank-page and frame checks, verified passage navigation and unverified location, coverage and concern actions, and the guarded original-opportunity editor return. Verify interaction with `src/campaign-reviewed-material.test.ts` and the desktop material adapter tests. Covers FR-003, FR-005, FR-006 and SC-003.
- [ ] T010 [US3] Integrate original-operation Start, Retry and independent decision Check across native and desktop boundaries. Revalidate exact evidence, checks and blockers at durable completion, serialize same-attempt changes, and show the exact reviewed version, actual count, reviewer and time at confirmation and cold readback. Preserve prior decisions and stage across late replies. Covers FR-002, FR-006, FR-007, SC-003 and SC-004.

## Phase 4 — Combined candidate controls

- [ ] T011 [US1] Reconcile guarded reads, commands and permissions, receipt and history, and editor return with the campaign editor owner on the exact combined candidate before qualification. Exercise [binding and compatibility](acceptance.md#exact-binding-and-passive-open), including v1 and upgraded profiles, unreadable lineage, superseded export and the same legacy receipt and inspection through both routes before and after takeover. Exercise an ineligible original with a different eligible opportunity in the same goal. Covers FR-001, FR-002, FR-006 and SC-001.
- [ ] T012 [US3] Run [recovery controls](acceptance.md#interruption-retry-and-cold-return) in native and desktop test entry points. Cover lost Start and Retry responses, Check or replay, both settlement orders for concerns and page-check changes, late committed decision reply, same-attempt late results before and after cold return, and same-name, equal-byte and corrected versions. Use [zero-effect measurements](acceptance.md#authority-and-custody-measurements) at both boundaries, counting local model, remote model and provider calls separately throughout. Covers FR-006, FR-007, FR-008 and SC-004.

## Phase 5 — Candidate verification

- [ ] T013 Run the whole portable acceptance procedure on the combined candidate with the independently authored unseen naturally flowing CV and all controls. Retain the candidate-bound expected and observed evidence and scope under [Candidate record](acceptance.md#candidate-record). Covers SC-001 through SC-004.
- [ ] T014 After T011–T013 and positive evidence for the separate renderer calibration and ordinary launch gates, run the ordinary installed Windows ARM64 procedure on the exact candidate. Measure the actual product components and fonts under the ordinary account. Preserve the separate human decision for each exact file. Record affected criteria and scope as unobserved when a prerequisite remains open. Covers SC-001 through SC-004.
- [ ] T015 Bind both implementation leads' review, Architecture, Product Design, applicable UX, test and security evidence and independent QA verdict to the exact candidate. Apply the identity rechecks, holds and release handoff where applicable under [Candidate and release evidence](plan.md#candidate-and-release-evidence). Covers SC-001 through SC-004.

## Dependencies & Execution Order

T002–T005 can proceed independently from the written contract after T001, using typed substitutes in disjoint files. T006 coordinates the shared paths after T001 and gates integration. T007 joins the read boundary and receipt and history entries to T002 and T004. T008 uses T002–T004 and T007. T009 joins T005 to T007–T008. T010 settles operations across those same records and views. T011 and T012 verify the combined integration after T007–T010 and precede the full portable run in T013. T014 also depends on both installed evidence gates. T015 uses evidence for the exact candidate and claimed scope.
