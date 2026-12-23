---
description: "Ordered verification tasks for the installed Firefox listing journey"
---

# Tasks for Firefox Listing Delivery and Cold Goal Recovery

**Input** [Specification](spec.md), [plan](plan.md), [witness boundary](contracts/paired-witness.md)
and [verification guide](quickstart.md)

**Format** `[ID] [Story] Description`. Task IDs track the plan. Use behavior-based names for test
files, fixtures and witness methods.

## Phase 1 — Exact approval and prerequisites

- [ ] T001 Obtain the independent verdict on this exact specification commit. Confirm the
  authorized execution scope, case ownership and separate dispatch before runtime setup.
  Maps to FR-001, FR-002, FR-008, FR-009 and SC-005.
- [ ] T002 Verify the Harness and Extension pins and actual archive, executable, Firefox build and
  paired XPI. Bind [RunIdentity.sources](data-model.md#run-identity) and
  [RunIdentity.artifacts](data-model.md#run-identity) to the observed inputs. Maps to FR-001.
- [ ] T003 Preflight and record [RunIdentity.isolation](data-model.md#run-identity). Require
  ordinary UID, stable private home and app data, display, session bus, private loopback and
  conflict-free effective user and fallback slots in one live runner per case. Stop before
  pairing on a failed isolation or registration prerequisite. Preflight
  [RunIdentity.nativeObservation](data-model.md#run-identity) and record incomplete launch or
  attempt coverage if the ordinary-user observer is unavailable. Maps to FR-002 and SC-001.
- [ ] T004 Prepare and pin the loopback listing and unsupported or changed-page control. Confirm
  the served bytes and extractor shape in the approved scope and complete
  [RunIdentity.artifacts](data-model.md#run-identity) for the fixture. Maps to FR-003.

## Phase 2 — User Story 1 · One real send and cold custody

- [ ] T005 [US1] Install and pair the approved artifacts in the verified scope. Load the paired XPI
  through ordinary Firefox. Save the first goal title only with blank aim, plus a second goal
  and the independent manual look-alike. Record the chosen goal ID, quit normally before
  transfer and reopen the same app data. Account for zero attempted SUBMITs before the
  authorized Send. Maps to FR-001, FR-002, FR-004, FR-005 and FR-006.
- [ ] T006 [US1] Use the toolbar to observe the unread state, read six fields, grant local
  delivery and Send once. Witness real Firefox native discovery and bind
  [ListingCustody.delivery](data-model.md#listing-custody),
  [ListingCustody.observation](data-model.md#listing-custody) and
  [ListingCustody.counts](data-model.md#listing-custody). Maps to FR-002, FR-004, FR-005, FR-007,
  SC-001 and SC-003. Account for exactly one attributable SUBMIT attempt separately from the
  trusted gesture and ledger. Record actual focus, status and recovery reachability at settlement.
- [ ] T007 [US1] Confirm the unassigned item and goal exclusions. Defer and cold reopen, link
  once to the first goal, record representative prior supported work when available, then cold
  reopen again for the fourth desktop lifetime. Reconcile
  [ListingCustody.goalState](data-model.md#listing-custody) with the original receipt and
  [RunIdentity.isolation](data-model.md#run-identity). Maps to FR-005, FR-006, FR-007 and SC-002.
- [ ] T008 [US1] In both goals, exercise the saved search and use retained evidence for the URL.
  Check source names, distinct identities, times, manual inspection and return focus. Recover
  the exact prior supported selection or assessment when available and compare it and any
  related state before inspection and after Back. Record interaction evidence, missing
  observations and external-effect counts. Maps to FR-006, FR-007 and SC-002–SC-003.

## Phase 3 — User Story 2 · Consent, scope and keyboard controls

- [ ] T009 [US2] In one disposable control, deny Firefox delivery and observe readable preview
  with delivery disabled. In a separate case, establish all three grants, a ready owned receiver
  and a current supported preview with Send available before changing the document or tab.
  If the original Send remains enabled and reachable with all grants intact, activate it once
  using trusted input. Observe an explicit stale-preview refusal and zero attempted SUBMITs
  through settlement. If the UI invalidates first, record the last reachable stage and leave
  dispatch-time refusal unobserved. Verify fresh Read is required and account for zero
  attempted SUBMITs in each covered control interval. Retain actual keyboard, permission
  focus and status evidence. Maps to FR-003, FR-004, FR-007 and SC-001, SC-003.

## Phase 4 — User Story 3 · Uncertain reply and check

- [ ] T010 [US3] In a fresh approved scope, obtain the independently witnessed commit and pending
  popup state in [RecoveryObservation.beforeCheck](data-model.md#recovery-observation). Close and
  reopen the popup and exercise Check using [RecoveryObservation.statusReadback](data-model.md#recovery-observation).
  Bind the STATUS attempt and launch to the original operation and digest, verify attempt
  coverage through settlement and record focus, status and any remaining recovery action.
  Retain ordinary and diagnostic observations at their own scope and mark installed reply loss
  incomplete when the precondition or required coverage is unavailable. Maps to FR-007, FR-008
  and SC-003–SC-004.

## Phase 5 — Cleanup and independent exact verdict

- [ ] T011 Clean up each scope’s owned pairing, temporary add-on, fixture, processes and
  private staging. Record
  [WitnessStage.result](data-model.md#witness-stage) and
  [WitnessStage.evidence](data-model.md#witness-stage), including results, incomplete stages and
  cleanup outcomes. Run the existing receipt checker against the exact clean runtime commit
  and tree. Bind the same saved and linked goal ID and retain each scoped receipt’s witnessed
  facts and outcome. Maps to FR-001, FR-005, FR-009 and SC-005.
- [ ] T012 Give both implementation leads, Architecture, Product Design and independent QA the
  exact candidate, sanitized evidence and per-criterion outcomes. Reconcile
  [WitnessStage.observations](data-model.md#witness-stage) with the scoped receipts and each
  acceptance criterion. Check the reason and evidence for each inapplicable field. Keep a
  missing applicable observation explicit and its affected claim incomplete. Require covered
  evidence for any zero and distinguish the reachable refusal from the UI cutoff. Resolve
  material findings and recheck affected identities and observations before advancing.
  Maps to FR-001, FR-007–FR-009 and SC-001–SC-005.

## Dependencies & Execution Order

T001 gates all runtime work. Verify T002–T004 before T005. T006 supplies the receipt for T007,
which supplies the cold profile for T008. T009 and T010 use their own disposable scopes and can
run independently after preflight. Run the owned portion of T011 on a stopped or incomplete case
as well as on success. T012 requires evidence from all applicable preceding tasks and explicit
open outcomes for missing results.

## Separate native status comparison

- [ ] T013 [FR-010] Build three isolated Firefox histories through normal requests. Preserve the distinct assigned listing in every history. Cover a new status with an unused retry exchange, a committed retry without an observed reply and a retry facing an unrelated occupant.
- [ ] T014 [SC-006] Check the reopened native result and exact operation, exchange, receipt and assignment changes. Verify that obsolete or unrelated retry requests cannot displace a listing. Run the listing inbox tests and compare the results with [the extension recovery work](https://github.com/Ejupi-Labs/kareero-browser-extension/issues/12). Keep SC-004 independent.

## Recover a real Firefox listing in a chosen goal

- [ ] T015 [FR-011] Bind the two immutable checkouts, package identities,
  regular Firefox installation and fresh isolated account for a manual run.
  Exercise refusal paths for a wrong build, occupied registration, mismatched
  listing, duplicate send, unconfirmed result and incomplete retirement.
- [ ] T016 [FR-011] Open the paired popup using Firefox, review the actual
  fixture, observe the native permission decision and send once. Match the
  original confirmation with one waiting item. Require observable focus.
- [ ] T017 [FR-012] Defer, close, reopen and choose the earlier goal. Check
  the same listing there after a second restart. Check the newer goal and
  compare read-only evidence after each close. Retire the entire scope.
- [ ] T018 [SC-007] Independently compare the installed proof with both sources
  and the contract. Report the exact scope and any incomplete stage.
