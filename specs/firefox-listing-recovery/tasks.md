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
  conflict-free effective user and fallback slots. Stop before pairing on a failed prerequisite.
  Maps to FR-002 and SC-001.
- [ ] T004 Prepare and pin the loopback listing and unsupported or changed-page control. Confirm
  the served bytes and extractor shape in the approved scope and complete
  [RunIdentity.artifacts](data-model.md#run-identity) for the fixture. Maps to FR-003.

## Phase 2 — User Story 1 · One real send and cold custody

- [ ] T005 [US1] Install and pair the approved artifacts in the verified scope. Load the paired XPI
  through ordinary Firefox. Save two goals and the independent manual look-alike. Count zero
  submits before the authorized Send. Maps to FR-001, FR-002, FR-004 and FR-006.
- [ ] T006 [US1] Use the toolbar to observe the unread state, read six fields, grant local
  delivery and Send once. Witness real Firefox native discovery and bind
  [ListingCustody.delivery](data-model.md#listing-custody),
  [ListingCustody.observation](data-model.md#listing-custody) and
  [ListingCustody.counts](data-model.md#listing-custody). Maps to FR-002, FR-004, FR-005, FR-007,
  SC-001 and SC-003.
- [ ] T007 [US1] Confirm the unassigned item and goal exclusions. Defer and cold reopen, link
  once to the first goal, then cold reopen again. Reconcile
  [ListingCustody.goalState](data-model.md#listing-custody) with the original receipt and
  [RunIdentity.isolation](data-model.md#run-identity). Maps to FR-005, FR-006, FR-007 and SC-002.
- [ ] T008 [US1] In both goals, exercise the saved search and use retained evidence for the URL.
  Check source names, distinct identities, times, manual inspection, return focus and prior work.
  Record interaction evidence and external-effect counts. Maps to FR-006, FR-007 and SC-002–SC-003.

## Phase 3 — User Story 2 · Consent, scope and keyboard controls

- [ ] T009 [US2] In a disposable control, deny Firefox delivery and observe readable preview with
  delivery disabled. Exercise the unsupported or changed page, observe zero submits and retain
  keyboard, focus and status evidence alongside the positive path. Maps to FR-003, FR-004,
  FR-007 and SC-001, SC-003.

## Phase 4 — User Story 3 · Uncertain reply and check

- [ ] T010 [US3] In a fresh approved scope, obtain the independently witnessed commit and pending
  popup state in [RecoveryObservation.beforeCheck](data-model.md#recovery-observation). Close and
  reopen the popup and exercise Check using [RecoveryObservation.statusReadback](data-model.md#recovery-observation).
  Retain ordinary and diagnostic observations at their own scope and mark installed reply loss
  incomplete when the precondition cannot be demonstrated. Maps to FR-008 and SC-004.

## Phase 5 — Cleanup and independent exact verdict

- [ ] T011 Clean up each scope’s owned pairing, temporary add-on, fixture and processes. Record
  [WitnessStage.result](data-model.md#witness-stage) and
  [WitnessStage.evidence](data-model.md#witness-stage), including results, incomplete stages and
  cleanup outcomes. Run the existing receipt checker on the scoped evidence and preserve each
  step’s actual method. Maps to FR-001, FR-009 and SC-005.
- [ ] T012 Give both implementation leads, Architecture, Product Design and independent QA the
  exact candidate, sanitized evidence and per-criterion outcomes. Resolve material findings and
  recheck affected identities and observations before advancing. Maps to FR-001, FR-007–FR-009
  and SC-001–SC-005.

## Dependencies & Execution Order

T001 gates all runtime work. Verify T002–T004 before T005. T006 supplies the receipt for T007,
which supplies the cold profile for T008. T009 and T010 use their own disposable scopes and can
run independently after preflight. Run the owned portion of T011 on a stopped or incomplete case
as well as on success. T012 requires evidence from all applicable preceding tasks and explicit
open outcomes for missing results.
