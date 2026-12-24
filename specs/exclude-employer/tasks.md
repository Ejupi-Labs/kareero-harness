# Tasks — Exclude an employer

**Input** [Specification](spec.md), [plan](plan.md), [native contract](contracts/employer-exclusion.md) and [acceptance matrix](acceptance-matrix.md)

## Format and Path Conventions

`[ID] [P?] [Story] Description` identifies an ordered task. `[P]` identifies work that can proceed in parallel once its prerequisites are ready. Paths refer to repository directories and existing integration seams or identify a proposed addition by responsibility.

## Phase 1 — Setup and written gate

- [x] T001 Obtain the written independent gate for the exact specification, contract and acceptance cases. Reconcile #59, #62, #66, #67 and #51 integration contracts before application code. [Written gate](quickstart.md#independent-gates)
- [x] T002 Inventory current native discovery, history and delivery routes, including worker, retained result, portal, Companion and old-client entry. For each record authoritative proof, the required integration or hold, and how to observe the boundary. [Route inventory](research.md#equivalent-routes-to-disposition-before-exposure)

## Phase 2 — Foundational authority and bounded fixtures

- [ ] T003 In `src-tauri/src/` adopt the shared saved-goal entry, enrollment and company identity bindings for the feature's main-window and native consumers. Scope registered permissions to the intended owner and expose bounded, typed results. Provide an ordinary unavailable outcome pending integration of any missing authority. [FR-002, FR-003, FR-013]
- [ ] T004 Define the feature-owned additive store, committed decision date, exact operation outcomes and applicability lookup using existing native custody and transaction conventions. Agree with delivery and History owners on ordered claim and handoff, original accounting and outcome ownership, and proposal staleness. [FR-004, FR-008–FR-011, FR-013]
- [ ] T004a Compare a queued proposal against current and intervening exclusions in the native feature. Keep ordinary access unavailable pending verified authority, storage and delivery integration. [Proposal history and controls](contracts/contact-proposal-history.md)
- [ ] T004b Persist an employer exclusion and recover its original outcome after a missing reply. Verify exact reinstatement and policy history after a fresh process. Keep ordinary authority with the native owner. [Decision and recovery cases](contracts/original-decision-recovery.md)
- [ ] T004c Keep exact reinstatement available when the operation allowance is exhausted. Derive complete bounded proposal evidence for longer valid histories and verify the original decision after restart. [Capacity and eligibility cases](contracts/reinstatement-at-capacity.md)
- [ ] T005 [P] In native tests use the saved-goal and worker fixture patterns for two applicants, two goals for A, verified employers, retained evidence and a prior application. Include the verified shared-domain namesakes and insufficient-cue controls. For each exercised route provide durable owner accounting readback, an actual sender-entry barrier before arrival, an independently counted synthetic receiver and separate held- and lost-reply controls. Record substituted dependencies. [AC-01–AC-08]

- [ ] T005a Integrate the [verified saved company and exact exclusion](contracts/exclude-a-verified-saved-employer.md) with the actual current Linux applicant, goal, original company, applicant-owned decision custody and frozen request. Exercise separate process recovery, live detail withdrawal, independent scopes and closure capacity. Verify the controlled Direct entry and shelf under T006–T008 and T013–T014. Preserve the existing hold on ordinary access until filtering, delivery and route verification.

- [ ] T005b Apply the [destination employer checks](contracts/search-with-the-current-employer-decisions.md) to protected Search, Preview and fresh assessment under T007–T010. Prove the current policy and both website observations before limits, on release and on reuse. Exercise a later goal and old references after reinstatement. Keep ordinary discovery held from this feature until the wider routes pass.

## Phase 3 — User Story 1 · Exclude the intended employer (P1)

**Independent test** Apply one scope, then both. Cold-read the original decision and compare the namesake, unresolved lead, proven alias, second applicant and a new goal.

- [ ] T006 [US1] Add native and mounted UI cases for verified shared-domain namesakes, identity refusal, both scopes, note-only behavior, cross-applicant isolation and active projection before the result bound. Check entry, confirmation and cold shelf names, and the other namesake's eligibility and original reference. [AC-01–AC-03]
- [ ] T007 [US1] Implement exact decision admission and independent note edit/delete in the native feature owner. Preserve attribution and committed date, verify overlapping scopes and resolve the current local note for the verified shelf owner. [FR-002–FR-005]
- [ ] T008 [P] [US1] In `src/main.ts`, `src/agent-session.ts` and the qualifying company/posting UI, expose **Opportunities → Excluded employers**, identity confirmation and the explicit scoped review. Use qualified visible and programmatic names. Show the committed date and private note for the verified owner on the cold shelf and give it a keyboard route to the exact earlier application through History. Handle unavailable native dependencies. [FR-001–FR-005, FR-007, FR-012]
- [ ] T009 [US1] In Goal Agent, Direct discovery and campaign paths, apply current native filtering before active publication and bounds, including retained, delegated and late results. Preserve dated original reads and prevent unguarded promotion. [FR-006, FR-007, FR-014]

## Phase 4 — User Story 2 · Prevent new handoff (P1)

**Independent test** Compare accounting and independent sender and receiver counts for exclusion before claim, exclusion after claim where applicable, and actual entry before exclusion and receiver arrival. Keep reply-held and lost-reply cases distinct on each exercised route.

- [ ] T010 [US2] Verify native denial, zero new accounting before claim, original accounting and attributable cold reconciliation after claim, and zero actual sender entries and receiver requests in both cases. Observe entry first while receiver arrival is held through exclusion, then one original arrival and disposition. Exercise receiver-arrived/reply-held, lost reply, unproved read, later covered proposals, replay and positive controls per exercised route. [AC-04, AC-05]
- [ ] T011 [US2] Integrate the current native exclusion at claim and actual handoff with the delivery owner. Verify exact owner, goal, employer and current authority. Preserve the exact claimed attempt, original approval consumption or mandate debit, and attributable disposition. Keep original attempts, accounting and settlement with the delivery and History owners, and display their attributable outcomes in the existing renderer. [FR-003, FR-007–FR-009]
- [ ] T012 [US2] Cover equivalent posting-bound Gmail, portal, Companion, resume and retry routes through the same authoritative lookup or enforce a native hold. Include the Gmail future-employer mode with its verified posting instruction. Record controlled employer-level spontaneous evidence and any separately qualified ordinary integration. [FR-008, FR-009, FR-013, FR-014]

## Phase 5 — User Story 3 · Recover and reinstate the exact decision (P1)

**Independent test** Lose a response and recover the original from a fresh process. Close each scope first in separate runs. Use fresh authorization for the first newly eligible proposal.

- [ ] T013 [US3] Add exact cold Check and concurrent closure cases, later same-scope winner, the worker asleep through the exclusion interval, and cold shelf checks for date, owner note, exact keyboard History and applicant isolation. Exercise focused-row withdrawal separately from later focus and page/input selection. Verify zero matches for the private-note sentinel in actual scoped user-data logs and diagnostic projections from normal operation and the covered refusal and error cases. [AC-06–AC-10]
- [ ] T014 [US3] Implement closure and scoped passive recovery in the native owner. Expose deliberate reinstatement and exact Check through the original review/shelf context. When the still-focused active row disappears on successful exclusion, focus the named shelf destination or enclosing goal heading when necessary. Preserve later focus and text selection and refuse a stale live result. [FR-004, FR-010–FR-012]
- [ ] T015 [US3] Bind fresh proposal eligibility to current delivery authorization and applicability since the original proposal decision. Preserve prior history and denial outcomes. Verify zero actual sender entries and zero independently counted receiver requests for each unauthorized fresh proposal, retry of a blocked proposal, replay of a prior proposal and stale unsent proposal. Match exactly one sender entry and one independently counted receiver arrival to the first independently authorized fresh proposal and its new attempt. [FR-007–FR-011, SC-003, AC-06]

## Phase 6 — Compatibility and independent acceptance

- [ ] T016 Evaluate supported older data, unsupported or unresolved state, custody and guarded ordinary operation after restart. Prove write-free passive reads, preservation of existing data and old-worker bypass protection. [AC-07, AC-10]
- [ ] T017 Obtain combined implementation review and independent Architecture, QA and applicable security decisions for the exact controlled candidate. Record scope of native decision, original accounting and cold recovery, sender, independent receiver and mounted evidence. Resolve material findings before ordinary exposure. [Controlled gate](quickstart.md#independent-gates)
- [ ] T018 Obtain independent ordinary QA and installed Product Design decisions on the exact candidate. Disposition the route inventory with evidence for measured coverage or enforced holds. Link the specification in the pull request and report which acceptance checks passed, the actual artifact and platform scope and remaining holds. [AC-09–AC-11]
- [ ] T019 Apply exact-input rechecks at merge and publication, authorized release approval and independent destination readback. [Publication gates](quickstart.md#independent-gates)

## Dependencies & Execution Order

Complete the written gate before source changes. The native authority and storage design precede protected writes and ordinary claims. T005 can run alongside T003–T004 after T002. T008 can run alongside T007 after T006 against the agreed native and History contracts. The admission and handoff cases depend on the fixture and current decision. Fresh-proposal acceptance depends on exclusion and final eligibility. Cold recovery and boundary work can advance independently after the shared record and ordering design, with integration complete before T017. An unresolved dependency holds its ordinary route through T018.

## Implementation Strategy

Build the smallest integrated behavior through exact scope, active suggestion filtering and final admission denial. Add original recovery and exact reinstatement before enabling public use. Keep controlled qualification bounded to the actual fixture and adapter. Enable an ordinary route after its dependencies, exercised outcome and equivalent paths meet the acceptance gate.
