# Tasks for automatic Windows launcher timing measurements

Use the [specification](spec.md), [plan](plan.md), [timing contract](contracts/launcher-timing-evidence.md), [record model](data-model.md) and [verification guide](quickstart.md).

## Phase 1 · Prerequisites

- [ ] T001 Obtain exact written review from Architecture and independent QA with the required implementation-lead review and a separate authorized implementation assignment. Verify the unchanged normal hosted route and preserve the historical red and same-image green records from [research](research.md#historical-comparisons). FR-001, FR-006.

## Phase 2 · Foundation

- [ ] T002 Specify the implementation's test-only observation seam in `src-tauri/crates/campaign-launcher/src/windows.rs`. Prove equal deadline origin and budget selection, and compare the native polling, input, reply and progress paths against the [baseline timing contract](contracts/launcher-timing-evidence.md#clock-and-wait-contract). FR-002.
- [ ] T003 Add the bounded per-call secondary receipt and capture path in the launcher crate. Enforce the [timing record limits](data-model.md), fail-fast diagnostic handoff and independent observation without blocking native actions. Produce the fixed four-case inventory and check bounded output under the unchanged job command. FR-003, FR-004.

## Phase 3 · US1 · Attribute each Windows control to its own call

- [ ] T004 [US1] Split the exit 7, intentional short timeout, delayed owned reply and reached lookup stall into distinct native cases at the existing `windows.rs` fixture entry. Preserve unaffected reply, identity and encoded stage checks. FR-001, FR-005.
- [ ] T005 [US1] Verify each fixture against the [native control matrix](quickstart.md#native-control-matrix), including after-read readiness for the positive exit, reply and lookup cases, exact consumed timeout-classifier input, affirmative no-complete-reply evidence and independently observed cleanup. FR-002, FR-003, FR-005. SC-001.
- [ ] T006 [US1] Confirm that the usual automatic ARM64 locked workspace command executes the four cases, retains ordinary workload and reconciles all four expected cases even after an individual failure or empty capture. Bind start and terminal evidence, and all missing states, to the exact source, image and workflow attempt. FR-001, FR-004. SC-001, SC-003.

## Phase 4 · US2 · Distinguish unavailable evidence from a wrong result

- [ ] T007 [US2] Add independently controlled clock and result tests for terminal-first precedence, pending across the original cutoff, late observations, prior lookup versus exact final classifier input and a proved wrong classification. Follow the [classification controls](quickstart.md#classification-and-evidence-controls). FR-002, FR-005. SC-002.
- [ ] T008 [US2] Exercise held diagnostics through native reap, both timeout reply-absence failures, missing whole records and individual phases, invalid input and unproved cleanup. Verify native ordering, attribution and finite evidence limits independently. See the [timing record limits](data-model.md). FR-003, FR-004, FR-005. SC-002, SC-003.
- [ ] T009 [US2] Compare the exact automatic candidate and historical runs, preserving original failures and known limits. If the classified result is contradicted by timely native evidence, record the evidence for separate diagnosis. FR-006. SC-003, SC-004.

## Phase 5 · Combined verification

- [ ] T010 Recheck head, base, combined candidate, workflow run and attempt, affected native and controlled-clock checks, unaffected workspace behavior, public evidence allowlist and test-only scope before requesting independent QA and both implementation-lead verdicts. Keep separate installed, manual and product timing decisions open. FR-001, FR-002, FR-004, FR-006. SC-001–SC-004.

## Dependencies and execution order

T001 precedes all implementation. T002 and T003 establish the shared evidence seam. T004 and T005 establish the native cases before T006 verifies the ordinary route. T007 and T008 can proceed once the seam is stable, and the same writer should coordinate any shared fixture changes. T009 uses the exact candidate results. T010 requires both the deterministic comparison and the independent ordinary native evidence.
