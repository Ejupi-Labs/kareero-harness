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
| Measured runner restriction before Setup | Observed elevation, enabled Administrators membership, a disconnected console or another definite eligibility refusal yields `HOLD` with zero Setup and launcher calls. The installed process is unobserved. |
| Archive refusal | An expired, missing or mismatched approved input yields `HOLD` before Setup with the specific provenance reason. The installed process is unobserved and runner feasibility remains open. |
| Eligibility lost after verified Setup | A definite refusal at the immediate pre-launch recheck yields `HOLD` when cleanup is accounted for. An unreadable or conflicting recheck yields `INCOMPLETE`. Both preserve one confirmed default Setup, the verified installed-root disposition and the observed cleanup disposition, with zero launcher calls and an unobserved installed process. |
| Measured launch restriction | A positively identified child with disqualifying rights, or its owned visible window known to stay in the background throughout the bounded observation, yields `HOLD` when the required observations and teardown are confirmed. |
| Uncertain or interrupted attempt | An unreadable or conflicting observation, an unproved close or cleanup, or cancellation that interrupts the attempt yields `INCOMPLETE`. An uncertain initial, package or pre-Setup gate leaves zero Setup and launcher calls. Keep earlier confirmed facts, the last completed checkpoint and the next prerequisite. |

### Edge Cases

- A definite mismatch in the token, loaded profile, LocalApplicationData, console, station or desktop blocks the corresponding action as a refusal. An unreadable or conflicting observation blocks it as uncertainty. If a probe requires new access, the stage remains unqualified.
- A missing, extra or replaced desktop candidate, reused process identifier, mismatched digest, changed window owner or unknown launch side effect cannot complete the observation. The attempt has no second launch.
- Cancellation can precede the first checkpoint or follow an action before its completion checkpoint. Preserve emitted facts, including verified Setup and installed-root disposition when reached, and leave unconfirmed actions or cleanup unknown. A prior attempt keeps its own result and evidence.

## Requirements

### Functional Requirements

- **FR-001** The [registered hosted desktop workflow](../../.github/workflows/hosted-desktop.yml) must offer one exact manual selector in the official public repository. Bind the workflow and verifier source to the same independently reviewed full revision and a fixed, bounded entry point. Use the existing GitHub-hosted `windows-11-arm` archive job and its `contents: read` and `actions: read` permissions. Preserve existing triggers, selectors, job permissions and operations.
- **FR-002** At initial eligibility, before Setup and immediately before launch, use read-only observations to verify native ARM64 Windows and a native verifier. Bind the existing launch identity to the process primary-token user at medium integrity without elevation or enabled Administrators membership. Verify that this user owns the already loaded ordinary profile and its actual default LocalApplicationData binding used by the stock route. Verify the connected active console session, the launch process's binding to its interactive window station, the actual `Default` input desktop on that station and the current thread's binding to that desktop. Reconfirm the same user, session, profile and resolved LocalApplicationData binding at both rechecks. Require positive evidence for each comparison. A measured mismatch or unavailable fact blocks the corresponding action with distinct evidence and disposition. Use the existing identity and its normal access throughout. Account creation, profile loading, alternate credentials, token changes, elevation, task creation, access or permission changes and focus manipulation are outside scope.
- **FR-003** Only an eligible attempt may receive the fixed approved package. Verify the official repository and workflow path, exact successful package run, workflow revision, attempt, successful job, artifact and product revision, and both SHA-256 values through the [official receiver](../../tests/hosted-desktop/receive-windows-package.ps1) and the [approved input contract](plan.md#approved-package). Check the package receipt, manifest, members and ARM64 program identities. Use that package alone. Verify that the default program and application-data roots under the confirmed LocalApplicationData binding are absent before Setup. Use the [Setup-only path](../../tests/application-delivery/qualify-stock-windows-archive.ps1) with default settings and confirm the installed root, revision, entry points and payload before launch. Recheck that the application-data root is still absent immediately before launch.
- **FR-004** Invoke the stock installed desktop launcher at most once. Bind exactly one live desktop child to that launcher, the child's unique start identity, its verified native ARM64 image and digest, and the original user and console session. Read the live child's own elevation, integrity and active administrator membership independently of the observer and launcher. Independently confirm that the same live child owns a visible, non-minimized, uncloaked top-level window and that Windows reports that exact window as foreground. Retain the binding through the observation. A UI Automation binding alone cannot satisfy foreground acceptance.
- **FR-005** Request normal close once for the positively bound window, within the [fixed limits](plan.md#execution-and-bounds). Confirm normal exit, window release and the disposition of owned launch resources. Record cleanup, including private staging and disposable runner state. If window ownership cannot be read, release requires independent conclusive evidence. Do not retry launch or use termination as evidence of normal close. Unsettled close, release or cleanup evidence yields `INCOMPLETE`.
- **FR-006** Use a reviewed allowlist for public output at every stage, including failures, checkpoints and cancellation. The [evidence contract](plan.md#evidence-contract) must expose the exact workflow revision, run and attempt, actual Windows image and architecture, stage outcomes, anonymous identity comparisons, confirmed digests, known Setup and launcher counts, installed-root and cleanup dispositions, the exact stop reason, last completed checkpoint and next prerequisite. Keep raw account, process, machine, path and token details, screenshots, package bytes and profile data out of public logs and artifacts. Preserve available earlier attempts and recover only previously emitted safe facts when a final write is unavailable.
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
| **SC-002** A definite refusal or unavailable measurement at initial eligibility, package verification or the pre-Setup recheck causes zero Setup and launcher calls. Loss of eligibility at the recheck after verified Setup preserves one confirmed default Setup, the verified installed-root and observed cleanup dispositions, and zero launcher calls. A definite refusal permits `HOLD` with accounted-for cleanup. An unreadable or conflicting observation yields `INCOMPLETE`. | Exercise distinct positive, measured-refusal and uncertain fixtures at each ordered gate, including both post-Setup losses. Check the call counts, gate order, exact reason, last completed checkpoint and stopping outcome against the [gate fixtures](plan.md#gate-fixtures). |
| **SC-003** `PASS` requires one exact default installation, one stock launch, separately verified ordinary-user child rights and foreground ownership, and one confirmed normal close within the bounds. | Exercise the accepted fixture, elevated child, fully observed background window with confirmed teardown, unreadable foreground, changed owner and failed or unreadable close and release. Compare the same predicates with the live receipt if launch is reached. |
| **SC-004** The public record identifies each confirmed stage without leaking disallowed data and remains truthful after interruption. | Inspect all output surfaces for the [allowlist](plan.md#evidence-contract), use synthetic leak canaries and exercise cancellation before a first checkpoint, between stage checkpoints and before final publication. |
| **SC-005** The issue receives one exact independently verified live result from the authorized run. | Independent QA reconciles the approved specification, combined change, run and attempt, metadata, applicable hashes and stage evidence. A live attributable `PASS` or a verified runner or stock-launch restriction can resolve feasibility for that runner. Package refusals, uncertainty and simulations leave feasibility open. |

## Assumptions

- The existing disposable Windows runner may lack a usable ordinary-user launch context. The check measures that context before installing anything and uses the runner's already loaded ordinary profile only when ownership, the actual default LocalApplicationData binding and fresh Harness roots are all established under existing access.
- The approved artifact may be unavailable when the run is authorized. Its expiry or absence is reported against the named input. Rebuilding or choosing a substitute would change the approved evidence basis.
- This specification covers one launch feasibility check. Rendering, reference handoff, visual review, document import, worker or browser qualification and release qualification are separate work.
