# Feature Specification for Ordinary-User Windows Desktop Launch

**Feature branch** `check-windows-ordinary-launch` · **Created** 2026-12-11 · **Status** Draft for independent review

**Scope** [Check ordinary-user desktop launch on the Windows ARM64 runner](https://github.com/Ejupi-Labs/kareero-harness/issues/40)

Determine whether the existing GitHub-hosted Windows ARM64 runner can start the stock installed Harness desktop in the foreground with the current ordinary user's rights and close it normally. A verified runner restriction can answer the feasibility question for that runner and leaves ordinary-user qualification open. This informs [retained CV rendering](https://github.com/Ejupi-Labs/kareero-harness/issues/37). The check ends at the installed window, its normal close and the associated cleanup record.

## User Scenarios & Testing

### User Story 1 — Measure the existing launch route (P1)

As a maintainer, I want one attributable measurement of the runner's existing ordinary-user launch route so that I can tell which prerequisite was met, which restriction was measured or what evidence is still missing.

**Independent test** Exercise accepted, refused and interrupted fixture cases, then independently verify the one separately authorized live run against the exact approved revisions, inputs and sanitized evidence.

| Scenario | Observable acceptance |
| --- | --- |
| Eligible runner, verified archive, foreground desktop | One default install and one stock launcher invocation yield a single bound live ordinary-user desktop child. The child's visible window is the actual foreground window. One normal close succeeds and cleanup is accounted for. A complete attributable receipt records `PASS`. |
| Measured runner restriction | A definite restriction such as elevation, enabled Administrators membership or an unavailable interactive console is recorded as `HOLD` before Setup. Setup and launch are skipped and the installed process is unobserved. |
| Archive refusal | An expired, missing or mismatched approved input yields `HOLD` before Setup with the specific provenance reason. The installed process is unobserved and runner feasibility remains open. |
| Measured launch restriction | A positively identified child with disqualifying rights or an owned visible window that stays in the background during a complete observation yields a recorded refusal. Where the required evidence and teardown are settled it is a `HOLD`. A visible background window cannot satisfy foreground acceptance. |
| Uncertain or interrupted attempt | An unreadable or conflicting observation, an unproved close or cleanup, or cancellation that interrupts the attempt yields `INCOMPLETE`. The record identifies the last completed stage and next prerequisite. Setup is skipped whenever eligibility or package integrity remains uncertain. |

### Edge Cases

- An unreadable token or desktop, an unknown console or image, and a conflicting identity observation block progress. Record the observed restriction when it is definite and the uncertainty when it is unresolved.
- A missing, extra or replaced desktop candidate, reused process identifier, mismatched digest, changed window owner or unknown launch side effect cannot complete the observation. The attempt has no second launch.
- Cancellation can precede the first checkpoint or follow an action before its completion checkpoint. Preserve emitted facts and leave unconfirmed launch, close or cleanup unknown. A prior attempt keeps its own result and evidence.

## Requirements

### Functional Requirements

- **FR-001** The [registered hosted desktop workflow](../../.github/workflows/hosted-desktop.yml) must offer one exact manual selector in the official public repository. Bind the workflow and verifier source to the same independently reviewed full revision and a fixed, bounded entry point. Use the existing GitHub-hosted `windows-11-arm` archive job and its `contents: read` and `actions: read` permissions. Preserve existing triggers, selectors, job permissions and operations.
- **FR-002** The preflight must first observe the current launch context on the live runner. Require native ARM64 Windows and a native verifier, an interactive session on the active console with the thread and input desktop both `Default`, and an active token at medium integrity without elevation or enabled Administrators membership. Reconfirm the same user, session and eligibility before Setup and before launch. A false or uncertain requirement must stop the corresponding action, with the precise known reason. Keep the existing identity and its normal access throughout. Account creation, alternate credentials, token changes, task registration, access or permission changes, and focus manipulation are outside scope.
- **FR-003** Only an eligible attempt may receive the fixed approved package. Verify the official repository and workflow path, exact successful package run, workflow revision, attempt, successful job, artifact and product revision, and both SHA-256 values through the [official receiver](../../tests/hosted-desktop/receive-windows-package.ps1) and the [approved input contract](plan.md#approved-package). Check the package receipt, manifest, members and ARM64 program identities. Use that package alone. Require absent default program and application-data roots in the runner's existing disposable profile. Use the [Setup-only path](../../tests/application-delivery/qualify-stock-windows-archive.ps1) with default settings and confirm the installed revision, entry points and payload before launch.
- **FR-004** Invoke the stock installed desktop launcher at most once. Bind exactly one live desktop child to that launcher, the child's unique start identity, its verified native ARM64 image and digest, and the original user and console session. Read the live child's own elevation, integrity and active administrator membership independently of the observer and launcher. Independently confirm that the same live child owns a visible, non-minimized, uncloaked top-level window and that Windows reports that exact window as foreground. Retain the binding through the observation. A UI Automation binding alone cannot satisfy foreground acceptance.
- **FR-005** Request normal close once for the positively bound window, within the [fixed limits](plan.md#execution-and-bounds). Confirm normal exit, window release and the disposition of owned launch resources. Record cleanup, including private staging and disposable runner state. Do not retry launch or use termination as evidence of normal close. Leave uncertain ownership or disposition unresolved and withhold `PASS`.
- **FR-006** Use a reviewed allowlist for public output at every stage, including failures, checkpoints and cancellation. The [evidence contract](plan.md#evidence-contract) must expose the exact workflow revision, run and attempt, actual Windows image and architecture, stage outcomes, anonymous identity comparisons, confirmed digests, last completed stage and next prerequisite. Keep raw account, process, machine, path and token details, screenshots, package bytes and profile data out of public logs and artifacts. Preserve available earlier attempts and recover only previously emitted safe facts when a final write is unavailable.
- **FR-007** Require recorded independent approval of the exact specification revision before Harness starts implementation. Both implementation leads review the combined candidate, Architecture reviews the route and recovery, and applicable UX, test and security evidence is bound to the exact candidate. Resolve material findings and recheck changed inputs under the [constitution](../../.specify/memory/constitution.md). Require separate authorization for one dispatch. Independent QA must verify the exact run, attempt and sanitized evidence against the approved specification, change and artifact identities. Link all of them and the measured outcome from the issue handback.

### Key Entities

- **Approved package** identifies the existing source, official package run, job and artifact, with the outer artifact and inner Windows ZIP hashes.
- **Launch observation** binds the current runner context, stock launcher, live child, foreground window and normal close within one attempt.
- **Attempt record** is the allowlisted set of completed checkpoints and, when available, the final result for one workflow revision, run and attempt.

## Success Criteria

### Measurable Outcomes

| Criterion | Verification |
| --- | --- |
| **SC-001** Only the exact official manual selection can enter the new path. Existing job selection, permissions and operations are preserved. | Compare the candidate workflow with the baseline and exercise the [selector matrix](plan.md#verification) for existing and new routes. |
| **SC-002** A false or unknown launch-context or package prerequisite causes zero Setup calls and zero desktop launches. | Use accepted and refused fixtures, including elevation, no console and a mismatched archive. Confirm gate ordering and truthful refusal or uncertainty in the receipt. |
| **SC-003** `PASS` requires one exact default installation, one stock launch, separately verified ordinary-user child rights and foreground ownership, and one confirmed normal close within the bounds. | Exercise the accepted fixture, elevated child, visible background window, changed owner and failed close. Compare the same predicates with the live receipt if launch is reached. |
| **SC-004** The public record identifies each confirmed stage without leaking disallowed data and remains truthful after interruption. | Inspect all output surfaces for the [allowlist](plan.md#evidence-contract), use synthetic leak canaries and exercise cancellation before a first checkpoint, between stage checkpoints and before final publication. |
| **SC-005** The issue receives one exact independently verified live result from the authorized run. | Independent QA reconciles the approved specification, combined change, run and attempt, metadata, applicable hashes and stage evidence. A live attributable `PASS` or a verified runner or stock-launch restriction can resolve feasibility for that runner. Package refusals, uncertainty and simulations leave feasibility open. |

## Assumptions

- The existing disposable Windows runner may lack a usable ordinary-user launch context. The check measures that context before installing anything and uses the runner's existing profile only if it is fresh for Harness.
- The approved artifact may be unavailable when the run is authorized. Its expiry or absence is reported against the named input. Rebuilding or choosing a substitute would change the approved evidence basis.
- This specification covers one launch feasibility check. Rendering, reference handoff, visual review, document import, worker or browser qualification and release qualification are separate work.
