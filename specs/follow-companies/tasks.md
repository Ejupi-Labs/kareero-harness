---
description: "Implementation tasks for deliberate company following and local evidence recovery"
---

# Tasks — Followed companies

**Input** [Specification](spec.md), [plan](plan.md), [data model](data-model.md), [contract](contracts/followed-company.md) and [acceptance matrix](acceptance-matrix.md)

Each task names the implemented or verified behavior. The exact written package requires Architecture, Product Design and independent QA review before code. The actual native custody and qualification of a platform are implementation gates.

## Phase 1 — Setup

- [ ] T001 Confirm the ordinary installed execution and regression entry points. Prepare the reproducible two-goal/namesake fixture, foreign workspace and source/effect ledger in `src-tauri/src/followed_companies/tests.rs` and `src/followed-companies.test.ts` using [the verification guide](quickstart.md) (FR-008, FR-011, SC-001–SC-005).

## Phase 2 — Native foundation

- [ ] T002 Establish positive native sole-applicant provenance, actual local main window and app-owned profile, passive exact saved-goal validation and an opaque accepted current entry. Implement withdrawal and late-release checks in `src-tauri/src/followed_companies.rs`, `src-tauri/src/lib.rs` and `src-tauri/src/goals.rs`. Add narrow grants in `src-tauri/permissions/followed-companies.toml` and `src-tauri/capabilities/main.json`. Enforce [GoalFollow](data-model.md#goalfollow) `GoalFollow.ownerScope` and `GoalFollow.goalId`. Verify controlled wrong-scope parity and keep the ordinary shelf held unless current native provenance is established. Separately scoped isolated verification can proceed (FR-001, FR-008, FR-011; AC-03, AC-10, AC-11).
- [ ] T003 Implement additive, custody-verified storage and explicit existing/fresh/unavailable results under `src-tauri/src/followed_companies/`, reusing suitable primitives from `src-tauri/src/store_file.rs`. Implement [CompanyIdentity](data-model.md#companyidentity) `CompanyIdentity.id` and `CompanyIdentity.identityProof`, and [GoalFollow](data-model.md#goalfollow) `GoalFollow.id`, `GoalFollow.companyId`, `GoalFollow.reason` and `GoalFollow.reviewedObservationId` with atomic scoped uniqueness and passive non-initialization. Prove the actual native store connection and custody through journal admission and durable finalization before enabling writes. Exercise cold positive ownership and changed or unproved custody before the first durable effect (FR-002–FR-004, FR-008, FR-011; AC-01, AC-02, AC-10).

## Phase 3 — Follow the right employer (US1)

- [ ] T004 [US1] Implement exact page policy, controlled transport/parsing and opaque review in `src-tauri/src/followed_companies/`. Apply [OfficialObservation](data-model.md#officialobservation) `OfficialObservation.id`, `OfficialObservation.companyId`, `OfficialObservation.sourceEvidence` and `OfficialObservation.channel`. Prove affirmative organization attribution, ambiguous and shared-domain controls and bounded plain evidence. Run the exact native connector's allowed same-origin response, refused resolution, mismatched peer, zero blocked recipient, bound and cancellation controls (FR-002, FR-004–FR-006, FR-011; AC-01, AC-04, AC-07, AC-11).
- [ ] T005 [US1] Implement first-save atomicity, company and goal deduplication, exact receipt and concurrent replay in `src-tauri/src/followed_companies/`. Apply [FollowOperation](data-model.md#followoperation) `FollowOperation.requestId`, `FollowOperation.intent` and `FollowOperation.outcome`. Assert one resulting association and preserve winning reason and observation. Compare withdrawal before native admission and delayed reply after durable commit, counting each lookup and Follow separately (FR-002–FR-004, FR-009, SC-001, SC-004; AC-01, AC-02, AC-08).
- [ ] T006 [US1] Mount the saved-goal shelf and review in `src/main.ts`, `src/followed-companies.ts` and `src/native-followed-companies.ts`. Preserve **Back to goal** and its owned focus return to **Open agent session**, then exercise the same namesake under the fresh goal entry. Implement the empty-shelf keyboard **Follow a company** action, held and duplicate states, form retention and qualified confirmation and detail heading. Exercise in `src/followed-companies.test.ts` (FR-001–FR-003, FR-010, SC-001, SC-005; AC-01, AC-02, AC-09).

**Checkpoint** The ordinary one-goal fixture can follow two distinct companies, show a correct duplicate result and preserve its earlier associations.

## Phase 4 — Recover exact local evidence (US2)

- [ ] T007 [US2] Implement read-only scoped list, detail, history, instruction and exact Follow Check commands under `src-tauri/src/followed_companies/`. Report exact committed, originally duplicate, positively absent and held results. Compare a different later request winning the key and require fresh current entry and review proof for any same-intent retry. Test interrupted and competing saves, native scope switch and authorized-versus-foreign exact association/observation/request readback after two goals follow the same stable company using `src-tauri/src/followed_companies/tests.rs` (FR-004–FR-006, FR-008, FR-009, FR-011, SC-002, SC-004; AC-03–AC-05, AC-08, AC-11).
- [ ] T008 [US2] Render separate reason/evidence, precise channel or unknown, earlier observations, explicit website link, Back focus and unconfirmed Check/retry in `src/followed-companies.ts` and `src/native-followed-companies.ts`. Include namesake, second-goal and held-reply cases. Verify focused Check when held, an exact named result or eligible **Retry follow** focus target when Check disappears, preserved URL/reason and untouched later focus or selection in `src/followed-companies.test.ts` (FR-001, FR-004–FR-006, FR-009, FR-010, SC-002, SC-004, SC-005; AC-03–AC-05, AC-08, AC-09).

**Checkpoint** A fresh ordinary process can reopen exact goal associations and evidence offline, and a pending UI can check the original intent without more writes.

## Phase 5 — Check official source and retain changes (US3)

- [ ] T009 [US3] Bind the deliberate source Check to exact scope, company and expected evidence under `src-tauri/src/followed_companies/`. Implement [GoalFollow](data-model.md#goalfollow) `GoalFollow.currentObservationId` and `GoalFollow.checkStatus`, including same-company revision, unchanged, failed and incorrect publisher. Exercise both durable admission orders with the same expected evidence, preserving winning pointer/status and earlier observations. Trace withdrawal before dispatch, after transport before admission and after committed Check with the original-action effect ledger (FR-002, FR-005–FR-008, FR-011, SC-003; AC-06, AC-07, AC-09, AC-11).
- [ ] T010 [US3] Implement the explicit Check and clear current/earlier feedback in `src/followed-companies.ts` and `src/native-followed-companies.ts`. Preserve newer focus, selection and position and withhold stale outcomes. Cover changed, absent, newly established channel and constrained layout in `src/followed-companies.test.ts` (FR-005–FR-007, FR-010, SC-003, SC-005; AC-06, AC-07, AC-09).

**Checkpoint** A deliberate source Check can update the exact association's evidence with the prior evidence intact.

## Phase 6 — Integrated verification

- [ ] T011 Exercise the candidate native connector policy separately from ordinary transport substitution, compiled capability refusal, original/copy custody, old/fresh compatibility and zero downstream effects from `src-tauri/src/followed_companies/tests.rs` and the relevant existing suites. Confirm original goal, vacancy and application routes still work (FR-005, FR-008, FR-011, SC-002, SC-003, SC-005; AC-03, AC-07, AC-10, AC-11).
- [ ] T012 Run and independently review exact candidate and ordinary packaged verification from [the guide](quickstart.md) with exact attribution of any transport-only substitution for all rows of [the acceptance matrix](acceptance-matrix.md), including two goals, profile refusal, cold restart, actual keyboard and programmatic focus, source/authority effect ledger and distinct platform qualification. Retain all required revision-bound approvals (FR-001–FR-011, SC-001–SC-005; AC-01–AC-11).

## Dependencies and execution order

T001 precedes native work. T002 precedes T003 and any feature access. T003 and T004 precede T005; T005 precedes T006. T007 depends on the native foundation and exact Follow write. T008 depends on T006 and T007. T009 extends the reviewed source and readback boundaries. T010 depends on T008 and T009. T011 follows the complete source and renderer integration, and T012 follows the controlled verification and package preparation. The first legacy workspace qualification requires its own current scope proof. Multi-applicant enrollment requires [the separate dependency](https://github.com/Ejupi-Labs/kareero-harness/issues/59).

## Implementation strategy

Qualify the ownership and storage gates first. Complete deliberate review and Follow before exposing local recovery, then add deliberate Check. Maintain the same typed authority path and independent case ledger throughout. Offer platform behavior only where its required proof has passed.
