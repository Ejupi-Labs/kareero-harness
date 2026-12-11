# Tasks — Reorder and resume a campaign CV draft

**Input** [Specification](spec.md), [plan](plan.md), [data model](data-model.md), [native contract](contracts/campaign-cv-draft.md) and [verification scenarios](quickstart.md).

All implementation and candidate-verification tasks are pending. Paths are relative to the repository root. Items marked US1–US3 map to the scenarios in the specification.

## Phase 1 — Setup

- [ ] T001 Obtain independent approval of the exact Spec Kit revision and a fresh implementation assignment. Resolve any findings in `specs/005-reorder-campaign-cv-sections/checklists/draft-recovery.md` before code.

## Phase 2 — Shared prerequisites

- [ ] T002 Add the scoped draft, revision and admitted-request records to `src-tauri/src/campaign_materials/draft_order.rs` and their validated v1/v2 open and write-time migration seam in `src-tauri/src/campaign_materials.rs`. Preserve historical serialized rows and the existing file and journal guards. Include distinct terminal unchanged receipts. Implement `Draft.scope`, `Draft.rootReview`, `Draft.head`, `Revision.parent`, `Revision.ordinal`, `Revision.authorAndTime`, `SaveRequest.idempotency` and `SaveRequest.outcome`. [FR-001, FR-003, FR-004, FR-006, FR-007]
- [ ] T003 Add a held, initialized-only adopted-vacancy read to `src-tauri/src/vacancy_store.rs`. Project the exact selection and publication from that row through `src-tauri/src/assessment_store.rs` and `src-tauri/src/campaign_document_packet.rs` following the lock order in the [plan](plan.md#save-and-recovery). Use it for takeover in `src-tauri/src/campaign_materials/draft_order.rs` and keep the shared current-draft read passive. Enforce one root per scope and record native actor and time. Implement `Draft.scope`, `Draft.rootReview`, `Draft.head` and `Revision.authorAndTime`. [FR-001, FR-003, FR-005, FR-006, FR-007]
- [ ] T004 Register local draft and history recovery DTOs in `src-tauri/src/campaign_materials_commands.rs`, `src-tauri/src/lib.rs` and `src-tauri/permissions/campaign-reviewed-materials.toml`, including separately scoped file presentation and Save. Test the exact capabilities in `src-tauri/tests/renderer_command_permissions.rs`. Preserve historical review and exact file projections without disclosing draft admission identities. [FR-001, FR-004, FR-005, FR-007]

## Phase 3 — US1: Reorder and reopen the same draft

- [ ] T005 [US1] Stage order or restore requests and validate a permutation of the parent's source groups in `src-tauri/src/campaign_materials/draft_order.rs`. Use the adopted-source fence at append. Compare the parent before recording a terminal unchanged receipt or atomically appending the exact review, DOCX, head and receipt. A restore appends a fresh review operation even when its bytes match an ancestor. Implement `Draft.head`, `Revision.parent`, `Revision.ordinal`, `Revision.order`, `Revision.authorAndTime`, `SaveRequest.idempotency`, `SaveRequest.pendingOrder`, `SaveRequest.outcome` and `Export.reviewBinding`. [FR-002, FR-003, FR-004, FR-007]
- [ ] T006 [US1] Add take over, reopen, grouped keyboard moves, boundary controls, polite position changes, local undo and confirmed order restore in `src/campaign-reviewed-material.ts` and `src/native-campaign-reviewed-material.ts`. Keep title, narrative and letter in place. Show exact scope, author, revision, saved time and provenance. Extend `src/campaign-reviewed-material.test.ts` with movement, focus and undo. [FR-001, FR-002, FR-003, SC-001]
- [ ] T007 [US1] Bind current-draft presentation, file Save and scoped receipt in `src-tauri/src/campaign_materials_commands.rs`, `src-tauri/src/campaign_materials.rs` and `src/native-campaign-reviewed-material.ts`. Under the adopted-source fence, reread membership and revision in the marker transaction. Test both commit orders for reorder and takeover with an already presented legacy CV, unbound claim refusal, preserved historical receipt and packet identities, and fresh restore-origin custody in `src-tauri/src/campaign_materials/draft_order_tests.rs`. Implement `Export.reviewBinding` and `Export.documentBinding`. [FR-005, FR-007, SC-003]
- [ ] T008 [US1] Exercise the normal shortlist and agent-session routes through the shared mount in `src/native-campaign-document-packet.test.ts`, `src/campaign-packet-row.test.ts` and `src/agent-session.test.ts`. Verify the retained DOCX XML paragraph order, exact native bytes and earlier CV and letter in `src-tauri/src/campaign_materials/draft_order_tests.rs`. [FR-001, FR-002, FR-005, SC-001, SC-003]

## Phase 4 — US2: Resolve competing or uncertain saves

- [ ] T009 [US2] Implement same-request replay, stale-before-unchanged precedence, unchanged exact receipt recovery, passive Check and admission continuation under current checks in `src-tauri/src/campaign_materials/draft_order.rs`. In `src-tauri/src/campaign_materials/draft_order_tests.rs` exercise two processes with a live journal, unavailable passive Check, original-ID retry after rollback, stale after the winning commit, lost replies and unchanged replay after later saves. Implement `SaveRequest.idempotency`, `SaveRequest.pendingOrder` and `SaveRequest.outcome`. [FR-003, FR-004, SC-002]
- [ ] T010 [US2] In `src/campaign-reviewed-material.ts` and `src/native-campaign-reviewed-material.ts`, retain current and pending orders, implement passive keyboard Check, separate eligible **Continue this save**, polite status and focus ownership, and explicit reapply. In `src/goal-material-history.ts` add passive **Recover CV save** on the exact retained anchor. Exercise cold return from the opposite editor route in each direction and cold history recovery after publication or selection changes, covering both lost replies, unavailable and unobserved states, request correlation and late responses in `src/campaign-reviewed-material.test.ts` and `src/native-campaign-reviewed-material.test.ts`. [FR-004, FR-007, SC-002]

## Phase 5 — US3: Preserve earlier documents through upgrade and isolation

- [ ] T011 [US3] In `src-tauri/src/campaign_materials/draft_order_tests.rs` verify both guarded commits with newer adoption winning before the protected read, the held row winning before adoption, and overlap with a Panta reservation. Cover stale fact, narrative, other goal, same-title opportunity and typed context controls. Exercise legacy list, exact material replay and file Check against the same-goal foreign opportunity, then scoped history anchor and request rejection. Assert authorized historical reads, no draft-data disclosure or mutation, unchanged packet and consent and zero external effects. [FR-001, FR-003, FR-004, FR-005, FR-007, SC-002, SC-003]
- [ ] T012 [US3] Verify legacy reviewed, pending and saved rows, passive open, caught rollback, clean v2 and prior-binary refusal in `src-tauri/src/campaign_materials/draft_order_tests.rs`. Add the candidate-only interrupted-upgrade subprocess and bundled SQLite recovery rehearsal on an owner-verified offline database and journal copy. Compare schema, last committed rows, stored payloads, DOCX digests and saved-file custody. Preserve and rehash the original pair and record the precise hold if any stage is unproven. Follow `specs/005-reorder-campaign-cv-sections/quickstart.md`. [FR-006, SC-004]

## Phase 6 — Candidate verification and review

- [ ] T013 Run the focused and applicable workspace checks and the installed scenarios in `specs/005-reorder-campaign-cv-sections/quickstart.md`. Record exact source, tree, installed package, platform and evidence. Obtain the required independent candidate reviews, including Product Design's installed keyboard verdict and Architecture's compatibility and recovery verdict. [SC-001–SC-004]

## Dependencies & Execution Order

T001 gates code. T002–T004 establish native records, scope and registration. T005 establishes ordered persistence for the editor and file-save binding. T008 exercises the result through both normal routes. Finish T009 before T010 can settle exact outcomes. T011 and T012 complete negative and compatibility coverage before T013. Tests in different modules may proceed independently after the relevant contracts are fixed. Keep the separately assigned `src-tauri/src/campaign/tests.rs` retained-CV fixture edits with their owner.

## Implementation Strategy

First prove the exact existing review can become a scoped draft, preserve source groups in a save and reopen the saved order from the other route. Next exercise lost replies, concurrent writers, stale evidence and the explicit file claim. Complete compatible upgrade, regression and exact installed verification before submitting the candidate.
