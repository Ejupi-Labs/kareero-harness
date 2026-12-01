# Tasks: Save a Career Profile Fact with Its Source

**Input**: [Specification](spec.md), [plan](plan.md), [data model](data-model.md), [native contract](contracts/profile-facts-ipc.md), and [acceptance quickstart](quickstart.md).

**Format**: `[P]` marks work with an independent file owner or verification path. Story labels map to the approved behavior; finish each story with its stated evidence.

## Phase 1 — Setup

- [ ] T001 Confirm the isolated branch, pinned harness base, unchanged goal and artwork source, locked tooling, canonical Spec Kit hashes, and approved owners in `specs/003-career-profile-fact/plan.md`.
- [ ] T002 [P] Identify an isolated offline normal-artifact path and synthetic profile/goal data for `specs/003-career-profile-fact/quickstart.md`. Capture candidate and output identities before recording normal runtime.

## Phase 2 — Shared foundation

- [ ] T003 [P] Implement native typed validation and canonical payload identity in `src-tauri/src/profile_facts.rs` without touching `src-tauri/src/goals.rs`. Cover [Draft.kind, Draft.contribution, Draft.source and ConfirmationIntent fields](data-model.md).
- [ ] T004 [P] Implement renderer parsing and authoritatively scoped IPC in `src/local-profile-facts.ts` and `src/local-profile-facts.test.ts`. Cover [Fact, Receipt and ConfirmationIntent fields](data-model.md), empty versus unavailable, exact receipt/target checking and strict native settlement versus locally inferred errors.
- [ ] T005 Implement independent app-local database validation, ordered reads, selected-fact readback and transaction-first receipt handling in `src-tauri/src/profile_fact_store.rs`. Map [Fact.id/revision/kind/contribution/source/confirmedAt and Receipt identity/digest/time](data-model.md) to current rows and immutable minimal receipts. Use only a valid deliberate write for first initialization.
- [ ] T006 Wire `list_profile_facts`, `get_profile_fact`, `confirm_profile_fact` and `check_profile_confirmation` through `src-tauri/src/lib.rs`, `src-tauri/capabilities/main.json` and `src-tauri/permissions/profile-facts.toml`. Preserve native goal permissions and the bundled window boundary. Update `src-tauri/Cargo.toml` and `src-tauri/Cargo.lock` minimally if needed for the locked digest crate.

## Phase 3 — User Story 1 (P1) · Project before a role

**Goal**: Start from offline Today and find the same confirmed project after cold restart.

**Independent test**: Quickstart A1 in a fresh isolated profile using the normal packaged frontend and local store.

- [ ] T007 [P] [US1] Create the feature-local editor, review and confirmed list rendering in `src/career-profile.ts`, integrating native read and deliberate Confirm. Show [Draft.origin/kind/contribution/source and Fact identity/confirmation](data-model.md) with no role or account prerequisite.
- [ ] T008 [P] [US1] Add Today entry, focus and exit composition in `src/main.ts` and small feature-scoped style changes in `src/styles.css`. Keep the incumbent first goal action, motion, attributes and source assets in place.
- [ ] T009 [US1] Exercise field validation, source text rendering, focus and same-session authoritative success in `src/career-profile.test.ts` and `src/main.test.ts`. Verify one actual offline save and restart as A1 in `specs/003-career-profile-fact/quickstart.md`.

## Phase 4 — User Story 2 (P2) · Employment, coexistence and edit

**Goal**: Keep Add available and edit or decline one fact without disturbing the other.

**Independent test**: Quickstart A2 verifies two saved IDs, selected-fact edit or decline, and both sources and confirmations after restart.

- [ ] T010 [P] [US2] Implement read-on-edit, expected revision, explicit reconfirmation, and decline in `src/career-profile.ts`. Add remains available after either kind is saved and each visible Edit binds its specific [Fact.id and Fact.revision](data-model.md).
- [ ] T011 [P] [US2] Verify independent Project and Employment creates, concurrent other-fact edits and exact targeted revisions with native tests in `src-tauri/src/profile_fact_store.rs`, and UI list/Add/decline cases in `src/career-profile.test.ts` according to file ownership.
- [ ] T012 [US2] Run the two-fact normal cold-return case and the matching existing two-goal checks in `specs/003-career-profile-fact/quickstart.md`, proving one declined or reconfirmed change leaves the other fact intact.

## Phase 5 — User Story 3 (P3) · Synthetic proposed fact

**Goal**: Exercise proposal provenance, editing and decline through the same review.

**Independent test**: Quickstart A3 covers an empty and pre-confirmed starting state without a production suggestion source.

- [ ] T013 [US3] Inject a test-only [Draft.origin](data-model.md) and data into the same review controller used in `src/career-profile.ts`, with controlled examples in `src/career-profile.test.ts`. Verify distinct origin and source, unconfirmed edits, decline, zero writes and retained earlier facts. The normal entry continues to use manual input.

## Phase 6 — User Story 4 (P4) · Failed and unresolved saves

**Goal**: Match one durable confirmation to the exact operation, preserve unrelated facts and settle safely.

**Independent test**: Quickstart A4–A6 verifies no-write, uncorrelated identical edits, same-intent duplicates, superseded lost acknowledgment, unavailable storage and existing goal preservation.

- [ ] T014 [P] [US4] Exercise real transactions with two competing identical edits to one base, one durable duplicate effect, post-commit lost acknowledgment and a later same-fact edit, current changes to other facts, and corrupt/unavailable storage in `src-tauri/src/profile_fact_store.rs`. Verify all [Receipt and ConfirmationIntent fields](data-model.md), exact acknowledgment and no historical plaintext.
- [ ] T015 [P] [US4] Keep a pinned invoke live through the UI deadline in `src/local-profile-facts.ts` and `src/career-profile.ts`. Add tests in both matching test files for authoritative no-write, uncorrelated matching content, late matching receipt, newer current target, unavailable read, stale base and tracked duplicate dispatch. Only qualified settled absence with a valid target base offers deliberate same-intent retry.
- [ ] T016 [US4] Exercise one exact v1 two-goal profile, the same IDs/fields and most recent Today navigation through confirm, edit, decline, profile failure and offline cold return according to `specs/003-career-profile-fact/quickstart.md`. Record actual native versus seam evidence.

## Final Phase — Shared validation

- [ ] T017 [P] Check compact and ordinary keyboard focus/return, field feedback and light/dark styling in `src/styles.css` and `src/career-profile.test.ts`. Run the Impeccable detector on the finished changed UI and record observed dimensions and scope in the private acceptance record for `specs/003-career-profile-fact/quickstart.md`.
- [ ] T018 Join the two source lanes, run the locked checks, build a normal runnable artifact, record its digest and independent QA disposition, and capture exact CodeQL and sanctioned Sonar evidence or the precise access dependency per `specs/003-career-profile-fact/quickstart.md`.

## Dependencies and execution

- T001 precedes implementation. T002 can prepare independent qualification while the source lanes work.
- Native T003 → T005 → T006 and UI T004 → T007/T008 can proceed independently from the approved IPC contract. Join them for T009 and the first runnable Project slice.
- T010 and T011 proceed in their respective file lanes after the Project base. T012 also needs normal runtime access. T013 reuses the same UI review and can run in the test lane. T014 and T015 are disjoint source lanes; T016 verifies joined behavior. T018 binds what actually ran to one candidate and artifact.

Deliver the first runnable slice once the normal Project route works. Continue with coexistence, recovery and independent acceptance before any release decision.
