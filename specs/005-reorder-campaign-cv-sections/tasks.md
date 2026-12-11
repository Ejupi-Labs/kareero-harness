# Tasks — Reorder and resume a campaign CV draft

**Input** [Specification](spec.md), [plan](plan.md), [data model](data-model.md), [native contract](contracts/campaign-cv-draft.md) and [verification scenarios](quickstart.md).

All implementation and candidate-verification tasks are pending. Paths are relative to the repository root. Items marked US1–US3 map to the scenarios in the specification.

## Phase 1 — Setup

- [ ] T001 Obtain independent approval of the exact Spec Kit revision and a fresh implementation assignment. Resolve any findings in `specs/005-reorder-campaign-cv-sections/checklists/draft-recovery.md` before code.

## Phase 2 — Shared prerequisites

- [ ] T002 Add the scoped draft, revision and admitted-request records to `src-tauri/src/campaign_materials/draft_order.rs` and their validated v1/v2 open and write-time migration seam in `src-tauri/src/campaign_materials.rs`. Preserve historical serialized rows and the existing file and journal guards. Implement `Draft.scope`, `Draft.rootReview`, `Draft.head`, `Revision.parent`, `Revision.ordinal`, `Revision.authorAndTime`, `SaveRequest.idempotency` and `SaveRequest.outcome`. [FR-001, FR-003, FR-004, FR-006, FR-007]
- [ ] T003 Add the shared passive current-draft read and exact eligible-root takeover in `src-tauri/src/campaign_materials/draft_order.rs`. Validate scope, kind and historical binding, native current evidence and concurrent root selection. Record the native actor and time for the new sequence. Implement `Draft.scope`, `Draft.rootReview`, `Draft.head` and `Revision.authorAndTime`. [FR-001, FR-006, FR-007]
- [ ] T004 Register the bounded local draft DTOs and routing in `src-tauri/src/campaign_materials_commands.rs`, `src-tauri/src/lib.rs` and `src-tauri/permissions/campaign-reviewed-materials.toml`, with exact capability tests in `src-tauri/tests/renderer_command_permissions.rs`. Preserve the existing generic material, letter and history operations. [FR-001, FR-004, FR-007]

## Phase 3 — US1: Reorder and reopen the same draft

- [ ] T005 [US1] Stage exact order or restore requests, validate a permutation of the eligible parent's fact groups and compare-and-append review, order, exact DOCX, head and receipt under the native transaction in `src-tauri/src/campaign_materials/draft_order.rs`. Implement `Draft.head`, `Revision.parent`, `Revision.ordinal`, `Revision.order`, `Revision.authorAndTime`, `SaveRequest.idempotency`, `SaveRequest.pendingOrder`, `SaveRequest.outcome` and `Export.reviewBinding`. [FR-002, FR-003, FR-004, FR-007]
- [ ] T006 [US1] Add take over, reopen, grouped keyboard moves, boundary controls, polite position changes, local undo and confirmed order restore in `src/campaign-reviewed-material.ts` and `src/native-campaign-reviewed-material.ts`. Keep title, narrative and letter in place. Show exact scope, author, revision, saved time and provenance. Extend `src/campaign-reviewed-material.test.ts` with movement, focus and undo. [FR-001, FR-002, FR-003, SC-001]
- [ ] T007 [US1] Bind current-draft presentation and file Save in `src-tauri/src/campaign_materials_commands.rs`, `src-tauri/src/campaign_materials.rs` and `src/native-campaign-reviewed-material.ts`. Check the revision at the native Save marker. Verify unbound command refusal, both commit orders and exact `DocumentStore` readback in `src-tauri/src/campaign_materials/draft_order_tests.rs`, preserving historical receipt and packet identities. Implement `Export.reviewBinding` and `Export.documentBinding`. [FR-005, FR-007, SC-003]
- [ ] T008 [US1] Exercise the normal shortlist and agent-session routes through the shared mount in `src/native-campaign-document-packet.test.ts`, `src/campaign-packet-row.test.ts` and `src/agent-session.test.ts`. Verify the retained DOCX XML paragraph order, exact native bytes and earlier CV and letter in `src-tauri/src/campaign_materials/draft_order_tests.rs`. [FR-001, FR-002, FR-005, SC-001, SC-003]

## Phase 4 — US2: Resolve competing or uncertain saves

- [ ] T009 [US2] Complete same-request replay, distinct request conflict and stale parent, passive operation Check and explicit admitted-request continuation under current checks in `src-tauri/src/campaign_materials/draft_order.rs`. Add concurrent writers, lost acknowledgement, interrupted admission, unobserved checks and preserved historical replay to `src-tauri/src/campaign_materials/draft_order_tests.rs`. Implement `SaveRequest.idempotency`, `SaveRequest.pendingOrder` and `SaveRequest.outcome`. [FR-003, FR-004, SC-002]
- [ ] T010 [US2] Show current and pending orders, explicitly reapply against the new head, and recover the original operation and pending order after a cold mount in `src/campaign-reviewed-material.ts` and `src/native-campaign-reviewed-material.ts`. Extend `src/campaign-reviewed-material.test.ts` and `src/native-campaign-reviewed-material.test.ts` for known refusal, unresolved Check, late response and unchanged work. [FR-004, FR-007, SC-002]

## Phase 5 — US3: Preserve earlier documents through upgrade and isolation

- [ ] T011 [US3] Cover moved or stale publication and selection, stale fact and narrative, different goals, same-title vacancies, typed context mismatch and read-only legacy history in `src-tauri/src/campaign_materials/draft_order_tests.rs`. Assert no other-scope receipt or mutation and unchanged packet or consent bindings and zero external effects. [FR-001, FR-004, FR-005, FR-006, FR-007, SC-002, SC-003]
- [ ] T012 [US3] Verify legacy reviewed, pending and saved rows, read-only open, transactional rollback, committed upgrade, journal-preserving interruption, prior-binary refusal and compatible recovery in `src-tauri/src/campaign_materials/draft_order_tests.rs`. Describe the exercised recovery route in `specs/005-reorder-campaign-cv-sections/quickstart.md`. [FR-006, SC-004]

## Phase 6 — Candidate verification and review

- [ ] T013 Run the focused and applicable workspace checks and the installed scenarios in `specs/005-reorder-campaign-cv-sections/quickstart.md`. Record exact source, tree, installed package, platform and evidence. Obtain the required independent candidate reviews, including Product Design's installed keyboard verdict and Architecture's compatibility and recovery verdict. [SC-001–SC-004]

## Dependencies & Execution Order

T001 gates code. T002–T004 establish native records, scope and registration. T005 establishes ordered persistence for the editor and file-save binding. T008 exercises the result through both normal routes. Finish T009 before T010 can settle exact outcomes. T011 and T012 complete negative and compatibility coverage before T013. Tests in different modules may proceed independently after the relevant contracts are fixed. Keep the separately assigned `src-tauri/src/campaign/tests.rs` retained-CV fixture edits with their owner.

## Implementation Strategy

First prove the exact existing review can become a scoped draft, preserve source groups in a save and reopen the saved order from the other route. Next exercise lost replies, concurrent writers, stale evidence and the explicit file claim. Complete compatible upgrade, regression and exact installed verification before submitting the candidate.
