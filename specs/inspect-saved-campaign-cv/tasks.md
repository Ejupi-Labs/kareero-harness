---
description: "Proposed implementation tasks for exact saved campaign CV inspection"
---

# Tasks — Inspect a saved campaign CV

**Input** [Specification](spec.md), [plan](plan.md), [inspection contract](contracts/saved-cv-inspection.md) and [acceptance procedures](acceptance.md).

**Format** `[ID] [Story] Description`. Tasks are ordered by dependency. All implementation and runtime verification below are future work.

## Phase 1 — Prerequisites

- [ ] T001 Record independent approval of the exact written package and a separate subsequent implementation dispatch under the [Constitution Check](plan.md#constitution-check). Resolve findings in the [requirements checklist](checklists/requirements.md) before code. Confirm the candidate's actual dependency boundaries and the scope of any unqualified platform under [Dependencies and source basis](plan.md#dependencies-and-source-basis). Applies to FR-001 through FR-008 and SC-001 through SC-004.

## Phase 2 — Shared native boundary

- [ ] T002 Specify focused portable fixtures and failing controls for typed receipt and history identity, origin, absence, unreadable state and zero passive effects in `src-tauri/src/campaign/tests.rs` and the existing desktop material tests. Freeze independent expectations using [acceptance procedures](acceptance.md#independent-synthetic-specimens). Covers FR-001, FR-002, FR-008 and SC-001.
- [ ] T003 Build the exact saved resolution from `src-tauri/src/campaign_materials.rs`, `src-tauri/src/career_documents.rs` and `src-tauri/src/career_document_db.rs`. Add separate versioned inspection records with bounded, passive readback. Verify legacy absence, readable partial and unreadable outcomes without touching protected state. Covers FR-001 and FR-002.
- [ ] T004 Connect the scoped native inspection seam through the Tauri command registration in `src-tauri/src/lib.rs` and main-window command permissions. Exercise refusal of foreign identities and out-of-scope capabilities using `src-tauri/tests/renderer_command_permissions.rs` and `src/native-campaign-reviewed-material.test.ts`. Covers FR-001, FR-002 and FR-008.

## Phase 3 — User Story 1 (P1) · Resolve the exact saved version

- [ ] T005 [US1] Connect the shared inspection entry from `src/campaign-reviewed-material.ts` and the exact history detail in `src/goal-material-history.ts` using the native material adapter pattern in `src/native-campaign-reviewed-material.ts`. Show the verified filename, version and read status. Keep Save presentation separate. Covers FR-001, FR-002 and FR-008.
- [ ] T006 [US1] Run [exact binding and passive open](acceptance.md#exact-binding-and-passive-open) using both routes and the native receipt, including superseded and legacy versions. Instrument [authority and custody measurements](acceptance.md#authority-and-custody-measurements) using native and desktop tests. Covers SC-001 and FR-008.

## Phase 4 — User Story 2 (P1) · Compare content and review every actual page

- [ ] T007 [US2] Add pre-conversion DOCX and provenance verification, ordered text comparison and required-role confirmation in the native inspection module beside `src-tauri/src/campaign_materials.rs`. Build against the independent ordered, repeated, missing, reordered, accented, final-passage and unknown-role controls in `src-tauri/src/campaign/tests.rs`. Covers FR-003 and SC-002.
- [ ] T008 [US2] Add explicit attempt admission, bounded local conversion and independent decode in the native inspection module. Attribute fresh output, effective fonts, all pages, comparison and stages. Use the existing fixture patterns in `tests/application-delivery/` to exercise failure, timeout, stale output, partial and text-only evidence, and the distinct text-preserving clip. Covers FR-004 and SC-002.
- [ ] T009 [US2] Add the shared page-review view from `src/campaign-reviewed-material.ts` and `src/goal-material-history.ts`. Implement keyboard inspection, exact text alternatives, focus, evidence status, coverage and page checks, defect recording and editor return. Verify interaction with `src/campaign-reviewed-material.test.ts` and the desktop material adapter tests. Covers FR-003, FR-005 and FR-006.
- [ ] T010 [US2] Bind explicit completed and incomplete decisions to the validated attempt and evidence at the native inspection seam in `src-tauri/src/lib.rs`. Require all checks and blockers resolved for completion. Exercise the native decision tests and [keyboard and human decision](acceptance.md#keyboard-and-human-decision) in both entry routes. Covers FR-006 and SC-003.

## Phase 5 — User Story 3 (P1) · Return after interruption or retry

- [ ] T011 [US3] Complete durable decision operation readback, attempt retention and artifact identity checks in the native inspection module. Integrate exact-operation Check, late reply fencing, historical progress and explicit retry into the shared receipt and history inspection view using `src/native-campaign-reviewed-material.ts` for the desktop boundary. Covers FR-002 and FR-007.
- [ ] T012 [US3] Verify [interruption, retry and cold return](acceptance.md#interruption-retry-and-cold-return) using the existing native campaign and desktop test entry points. Cover no automatic render, decision replay or conflict, late results, same-name and equal-byte replacements, corrected version and [zero effects](acceptance.md#authority-and-custody-measurements). Covers FR-007, FR-008 and SC-004.

## Phase 6 — Candidate verification

- [ ] T013 Run the whole portable acceptance procedure on the combined candidate with the independently authored unseen naturally flowing CV and all controls. Retain the candidate-bound expected and observed evidence and scope under [Candidate record](acceptance.md#candidate-record). Covers SC-001 through SC-004.
- [ ] T014 After the rendering and ordinary launch prerequisites are confirmed, run the separate ordinary installed Windows ARM64 procedure on the exact candidate and keep its evidence separate from calibration and each file decision. Where a prerequisite remains unresolved, record the affected criterion and scope as unobserved. Covers SC-001 through SC-004.
- [ ] T015 Bind both implementation leads' review, Architecture, Product Design, applicable UX, test and security evidence and independent QA verdict to the exact candidate. Apply the identity rechecks, holds and release handoff where applicable under [Candidate and release evidence](plan.md#candidate-and-release-evidence). Covers SC-001 through SC-004.

## Dependencies & Execution Order

After T001, establish portable controls and the shared native boundary in T002–T004. T005–T006 verify the read path independently. T007 establishes the content comparison used by T008. T009 consumes their evidence and T010 gates the human decision. T011–T012 exercise recovery across those same version, page and decision bindings. Native and desktop candidate checks follow integration. The installed run also depends on the separately evidenced launch and renderer prerequisites, and candidate review uses the evidence required for the claimed scope.
