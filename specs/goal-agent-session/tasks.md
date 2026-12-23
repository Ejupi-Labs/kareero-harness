# Tasks for finding and inspecting manually entered listings

These tasks cover the follow-up in the [specification](spec.md#find-and-inspect-manually-entered-listings). Use the [plan](plan.md#plan-for-finding-and-inspecting-manually-entered-listings), [data model](data-model.md), [native contract](contracts/native-session.md#manually-entered-listings), and [candidate verification](quickstart.md).

## Phase 1 · Setup

- [ ] T001 Confirm the locked renderer and native suites and reserve a supported installed verification environment using `.github/workflows/check.yml` and `specs/goal-agent-session/quickstart.md` (SC-001–SC-004).

## Phase 2 · Native storage reads

- [ ] T002 [P] Add manual-store tests for an old linked entry, exact current goal, unknown/unassigned/foreign IDs, absent storage and unreadable storage in `src-tauri/src/manual_listing_tests.rs` (FR-001, FR-004, SC-001–SC-003).
- [ ] T003 Add the read-only goal collection and scoped exact detail lookup in `src-tauri/src/manual_listings.rs`. Apply the existing store checks and use [ManualListing.goalId](data-model.md#existing-manual-listing-record) and [ManualListing.listingId](data-model.md#existing-manual-listing-record) for scope and identity (FR-001, FR-004).

## Phase 3 · US1 · Find a saved manual listing

Independent test: Query a mixed-source goal through direct and authorized agent paths and compare exact bounded summaries, including an older matching manual entry.

- [ ] T004 [US1] Cover mixed native sources, explicit goal membership, look-alikes, matching past the first page, blank terms, sorting and caps, and both bounded model payloads in `src-tauri/src/goal_agent/tests.rs`. Seed the Browser result with a valid receipt using the fixture pattern in `src-tauri/src/listing_review.rs` (FR-001, FR-002, FR-004, FR-006, SC-001, SC-002).
- [ ] T005 [US1] Extend the existing shared search in `src-tauri/src/goal_agent/tools.rs`. Project [Vacancy.id](data-model.md#existing-saved-vacancy-summary), [Vacancy.provider](data-model.md#existing-saved-vacancy-summary) and [Vacancy.observedAt](data-model.md#existing-saved-vacancy-summary) from the manual record and match title and employer before the combined cap. Keep the existing desktop and agent consumers and bounds in `src-tauri/src/goal_agent/mod.rs` and `src-tauri/src/goal_agent/turns.rs` (FR-001, FR-002, FR-004, FR-006).

## Phase 4 · US2 · Inspect the saved evidence

Independent test: Open the exact same-title manual result and return with the prior eligible selection intact. Exercise refused native follow-up by direct call.

- [ ] T006 [P] [US2] Test the normal renderer action, exact goal and ID, inert evidence, distinguishing name, Back focus, and zero-effect command log in `src/agent-session.test.ts` and `src/manual-listings.test.ts` (FR-003–FR-005, FR-008, SC-002, SC-004).
- [ ] T007 [US2] Expose the scoped detail read in `src-tauri/src/manual_listing_commands.rs`, register it in `src-tauri/src/lib.rs`, and declare it in `src-tauri/permissions/manual-listings.toml`. In `src/local-manual-listings.ts` or the existing agent adapter, validate the exact echoed goal and listing before display (FR-003, FR-004, FR-006).
- [ ] T008 [US2] Refuse native manual selection, assessment and preparation with the contract outcome and keep manual-only matches from making later work ready in `src-tauri/src/goal_agent/tools.rs`, `src-tauri/src/goal_agent/mod.rs` and the existing refusal rendering paths. Exercise direct and model proposals plus packet and delivery invariants in `src-tauri/src/goal_agent/tests.rs` (FR-005, FR-006, SC-002).
- [ ] T009 [US2] Render the inspect-only result, detail and Back in `src/agent-session.ts` using the existing evidence presentation in `src/manual-listings.ts`. Preserve the query, stable focus and current assessment and packet throughout the local read (FR-003, FR-005, FR-008).

## Phase 5 · US3 · Recover a search and inspection

Independent test: Reopen saved matches and their exact evidence after restart, then exercise a controlled failure, retry and late response.

- [ ] T010 [P] [US3] Add native cold read and search-failure coverage in `src-tauri/src/goal_agent/tests.rs`, including recovery of the original persisted result without a new search and the empty/model-unavailable outcomes (FR-001, FR-004, FR-006, FR-007, SC-003).
- [ ] T011 [US3] Add renderer tests and feedback in `src/agent-session.test.ts` and `src/agent-session.ts` for loading, returned count, the capped count, empty and failed queries, previous results, retry, missing details, wrong-goal or late replies, and focus fallback (FR-004, FR-007, FR-008, SC-003, SC-004).

## Phase 6 · Candidate verification

- [ ] T012 Run and record the renderer and native commands in `specs/goal-agent-session/quickstart.md`, together with applicable repository checks and the exact implementation revision (SC-001–SC-003).
- [ ] T013 Run the installed keyboard, accessible name, focus, wrapping, restart and zero-effect checks in `specs/goal-agent-session/quickstart.md`. Bind Product Design and independent QA results to the tested candidate and artifact (SC-002–SC-004).

## Dependencies and implementation strategy

T001 establishes the runner. T002 can prepare the store tests while runner availability is being confirmed. T003 supplies the reader used by T005 and T007. T004 and T006 can prepare their fixtures separately. T005 supplies the result used by T008 and T009. T009 and T011 share the renderer result view and should be integrated in order. T010 can proceed alongside the renderer once the native flow exists. T012 and T013 verify the combined slice. Treat US1 and US2 together as the first user-facing delivery. Complete US3 before candidate acceptance.

## Qualify overlapping application claims

- [ ] Reproduce the active transaction window through the actual history writer. Verify a concurrent held admission before commit and before a deliberate rollback.
- [ ] Preserve the simultaneous start. Check the exact winner, the only allowed refusal states during overlap, the definite post-commit duplicate and successful post-rollback admission. Verify all settled rows and the earlier recovery cases with no transport.
- [ ] Obtain independent review and record the precise revision and native workspace and hosted results. Keep installed delivery qualification separate.

## Record responses on the accepted application

- [ ] Verify and store one person's reports on the exact accepted attempt with the existing mutation and replay rules. Cover earlier databases, rollback, cold reads, claim conflicts and concurrent changes.
- [ ] Validate the typed session projection, capture a request once and keep passive Check distinct from Save. Exercise unavailable history and an unrelated later report.
- [ ] Integrate the form and dated list in Applications. Keep original evidence, mail drafts, reminder and follow-up separate. Verify delayed outcomes, keyboard behavior and compact use.
- [ ] Independently verify the [recovery walkthrough](quickstart.md#record-and-reopen-two-replies), exact integration candidate, no outbound effects, hosted checks, local analysis and installed reopen.

## Return to accepted applications from the saved Browser listing

- [ ] Obtain independent specification approval, then bind the reviewed personal saved-search integration and employer reply recorder.
- [ ] Reproduce the missing entry with mounted local search and accepted receipt fixtures. Cover exact and conflicting identities, several accepted sends, an uncertain sibling, aged activity, absent reply projection, current selection and drafts, stale visit, delayed refresh, and Back.
- [ ] Implement the compact history action and exact card/return navigation within the existing Agent session. Reuse the established acceptance proof, reply history and application controls. Preserve original source, focus and authority boundaries.
- [ ] Run the [joined acceptance](quickstart.md#return-to-accepted-applications-from-a-saved-browser-listing), existing search, application, delivery and employer reply suites. Obtain independent functional, interaction and installed evidence on the assembled candidate before qualification.
