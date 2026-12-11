# Measure automatic Windows launcher test timing

**Feature branch** `measure-windows-launcher-test-timing`

**Status** Draft for independent review

**Tracking** [Issue 54](https://github.com/Ejupi-Labs/kareero-harness/issues/54)

The automatic Windows launcher tests have returned a generic timeout where the nonzero-exit fixture expected `SchedulerExit`. In one run, the delayed successful reply also timed out before the separate lookup-stall assertion ran. Other jobs on the same runner image passed. The available logs give the result and suite duration without showing which part of the call consumed the budget. Add measurement to the existing native test entry so a reviewer can distinguish a fixture whose phases were unobserved, an actual supported timeout, and an observed classification discrepancy. See the [historical comparisons](research.md#historical-comparisons).

## User scenarios and testing

### US1 · Attribute each Windows control to its own call (P1)

As a contributor reading automatic Checks, I can see what the exact native PowerShell child and the launcher each did in all four controls, even when another control in the same workspace run fails or a whole receipt is missing.

**Independent test.** On the existing ordinary hosted ARM64 job, bind the combined source, job attempt and actual fixture child to the retained stage evidence. Compare all four cases against the [native control matrix](quickstart.md#native-control-matrix).

1. The nonzero fixture reads and validates the synthetic request and exits 7. A verified in-budget ready event and observed exit code 7 map to `SchedulerExit`.
2. The cold fixture reads the `observe_worker` request, performs a measured delay of at least 8.2 seconds, writes a valid owned reply, and exits successfully. A parent-observed exit and decoded owned reply within the original 30 seconds establish the positive case.
3. The intentional 50-millisecond control exercises the generic pending timeout. It can reach the timeout before the script is ready. This case establishes generic timeout behavior without claiming a reached script phase.
4. The distinct entry-tracking stall reads the request, proves a complete `lookup` marker before the eight-second fixture cutoff and supplies the pending observation that leads to the timeout decision, with affirmative evidence of no complete reply. The exact stderr snapshot consumed by the classifier has `lookup` as its last complete recognized tag. The result is `SchedulerLookupTimeout`, and the same held child is observed through cleanup.

### US2 · Distinguish an unavailable observation from a wrong result (P1)

As an independent reviewer, I can compare the expected and returned result against attributable evidence without guessing why a real runner ran slowly.

**Independent test.** Use a controlled clock and result inputs to exercise observed exit and reply, pending states across the deadline, unavailable evidence and deliberately contradictory classifications. Then reconcile the automatic runs against the [classification controls](quickstart.md#classification-and-evidence-controls).

1. An attributable exit or reply and independently observed timing establish the expected result. A contrary returned status is a classification discrepancy only when the evidence establishes the relevant inputs and ordering.
2. Missing, mismatched, unreadable, late or unordered evidence leaves the relevant stage unqualified. The record retains the actual return value and the last confirmed stage. It distinguishes a missed positive fixture requirement from a product timing defect.
3. A target deadline, the parent first seeing a child state, the classifier's actual input and a later finish or cleanup are distinct observations. An earlier phase marker does not stand in for the native input.
4. Even with entirely empty capture, the exact attempt accounts for all four expected cases. It separates no attributable start, start with no terminal result and terminal result missing a required phase.

### Compatibility and scope

This change covers test fixtures, their bounded diagnostics and review evidence. Preserve the existing automatic job, native system PowerShell invocation, ordinary runner permissions, scheduler protocol, product success and failure meanings, and timing behavior. The ordinary command budget remains **8 seconds** and the worker-entry budget remains **30 seconds**. The production wait starts after spawn and synchronous request write and close, using the existing 25-millisecond pending poll cadence. The intentional short timeout and eight-second named stall are fixture controls. See the [timing contract](contracts/launcher-timing-evidence.md#clock-and-wait-contract).

Real scheduler registration, installed package or UI qualification, production timing investigation, operating system or runner changes, and manual Windows verification belong to separate work. The [ordinary stock launcher verifier](https://github.com/Ejupi-Labs/kareero-harness/issues/40) and [fresh Setup and first use](https://github.com/Ejupi-Labs/kareero-harness/issues/52) keep their own evidence and authorization. Fixtures run with no elevation, alternate credentials, task registration, application-data root changes, package installation, or access to live accounts or services.

## Requirements

- **FR-001 · Exact automatic route.** Run each native control independently through its own call in the existing locked workspace test command on the ordinary hosted Windows ARM64 job. Preserve all unaffected checks and assertions, including the existing reply and scheduler identity cases. An earlier control failure leaves the remaining controls runnable. [Automatic verification](quickstart.md#automatic-verification)
- **FR-002 · Unchanged timing contract.** Retain the product clock origin, 8/30-second budget selection, pending poll cadence, and held-process observation order. Record the original deadline, first actual timeout decision, first parent observation and cleanup separately. The observer cannot delay spawn, input, wait, timeout selection, kill or reap, even when its own observation is stalled, missing or rejected. [Clock and wait contract](contracts/launcher-timing-evidence.md#clock-and-wait-contract)
- **FR-003 · Native phase custody.** Bind each call to the exact source, workflow run and attempt, actual Windows image and architecture, and original held child. Observe parent spawn and input times, after-read readiness, required delay and lookup phases, exit or reply, exact native result and cleanup as applicable. Bind named timeout results to the exact native classifier input separately from earlier markers and observed stdout. Keep diagnostic records separate from both production streams. [Evidence contract](contracts/launcher-timing-evidence.md)
- **FR-004 · Bounded evidence.** Retain allowlisted per-call records for success and failure using the unchanged automatic command, with limits on records and bytes. Reconcile all four expected cases against the exact attempt even when one or all whole records are missing. Record unavailable identity, timing, protocol or release evidence explicitly. Diagnostic collection is independent, nonblocking for native work and bounded separately. [Record model](data-model.md)
- **FR-005 · Discriminating controls.** Retain four distinct outcomes for verified exit 7, verified delayed owned reply, intentional generic timeout and a reached lookup stall. Exercise valid and invalid observations, original cutoff behavior, and deliberately mismatched classifications. [Verification matrix](quickstart.md)
- **FR-006 · Accountable readback.** Preserve both historical failures and same-image comparisons with their original limitations. Attach exact-candidate results and any failure or unresolved evidence to the corresponding automatic run. A separate diagnosis needs positive evidence, independent review and its own scope. [Evidence interpretation](research.md#historical-comparisons)

## Success criteria

| Criterion | Acceptance |
| --- | --- |
| **SC-001** | The exact ordinary automatic ARM64 job reports four individually attributable calls. All expected positives and intentional timeouts meet their own evidence predicates, with distinct exit, reply, generic timeout and named stall results. [Native matrix](quickstart.md#native-control-matrix) |
| **SC-002** | Independently controlled cases distinguish current wait precedence, an evidenced classification discrepancy, and missing, late or contradictory observations. The 8/30-second product durations and post-input origin agree with the baseline. [Discriminating checks](quickstart.md#classification-and-evidence-controls) |
| **SC-003** | Evidence stays bounded and sanitized. Observe ordinary capture, held observation and total or partial loss without delaying the native path or treating a missing record as a result. An unverified phase or cleanup remains visible. The exact combined source, run attempt and ordinary runner are independently reviewable. [Evidence review](quickstart.md#review-the-exact-run) |
| **SC-004** | Unaffected launcher protocol, named progress parsing, reply checks and workspace Checks remain compatible. The retained evidence supports only the qualified fixture and exact run. Broader product timing and installed outcomes remain open. [Compatibility review](plan.md#constitution-check) |

## Assumptions

The existing automatic job remains eligible for ordinary native ARM64 testing. If it cannot supply attributable native process or timing evidence with existing access, the reviewer retains the observed result and leaves that requirement unqualified.
