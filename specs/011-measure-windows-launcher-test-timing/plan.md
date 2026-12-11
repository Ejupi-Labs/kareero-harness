# Implementation plan for automatic Windows launcher timing measurements

**Branch** `measure-windows-launcher-test-timing`
**Specification** [Measure automatic Windows launcher test timing](spec.md)

## Summary

Keep the native launcher path exercised by automatic Checks. Split the four timing controls and give each an independently attributable bounded receipt. Compare the observed native events against the returned classification, preserving the original timeout origin and product budgets. The change is test-only. Implement only after exact written review and a separate assignment.

## Technical context

| Area | Baseline and integration boundary |
| --- | --- |
| Native implementation | Rust and the existing [launcher crate](../../src-tauri/crates/campaign-launcher/Cargo.toml). Use existing native system PowerShell selection, no-profile and non-interactive invocation, held child, and existing reply and progress parsers in [windows.rs](../../src-tauri/crates/campaign-launcher/src/windows.rs). |
| Stopwatch and timeouts | One parent monotonic timeline with separate spawn, input, deadline and observations. Compare script-local interval measurements only with themselves or a positively calibrated mapping. Keep wait ordering and budgets as specified by the [clock contract](contracts/launcher-timing-evidence.md#clock-and-wait-contract). |
| Data | One disposable synthetic request and one scoped independent diagnostic channel per fixture call. Audit all four expected cases against the original job even if no diagnostics arrive. Keep recording, blocking reads and reporting away from the native path. No persistent product state or new service. [Record model](data-model.md) |
| Testing | Controlled-clock and parser/evidence checks supplement the existing ordinary [Windows ARM64 Checks job](../../.github/workflows/check.yml#L49) and locked workspace command. JSON replies, named progress, existing identity checks and product scheduler statuses remain compatible. |
| Scope | The current test entry in [windows.rs](../../src-tauri/crates/campaign-launcher/src/windows.rs#L295), any small behavior-named fixture helper owned by that crate, and the written package. Workflow definitions, runtime behavior, dependency lock, other product surfaces, runner setup and manual routes stay outside this change. |

## Constitution check

- **One verified behavior and local authority.** Use synthetic input on the ordinary runner. Take observations only from the launched fixture and the test-owned channel. A stopped or incomplete test confers no authority to alter production budgets, roots, scheduling, credentials, permissions, or installed state.
- **Evidence-bound platform statements.** A portable controlled-clock result proves its modeled logic. Only the exact existing automatic Windows ARM64 job can establish the native fixture claims. Preserve failed, incomplete and positive results under the same evidence rules.
- **Independent acceptance.** Architecture reviews timing compatibility and observation effects. Independent QA verifies exact written scope, then exact combined source and positive/adverse evidence. Obtain both implementation-lead reviews as applicable under the [constitution](../../.specify/memory/constitution.md). A spec pass precedes separate implementation dispatch.
- **Descriptive names and sanitized publication.** Give the four controls and bounded receipt clear behavior names. The artifact and test names need no issue identifier. Review success, failure and cancellation output for the public allowlist. Include no machine-specific or raw child identity details.

## Design and sequence

1. Preserve exact historical cases and define the sandboxed fixture sender, parent recorder and evidence classifier against the [contract](contracts/launcher-timing-evidence.md). Decide a bounded, single-call channel compatible with the supported runner. Pre-arm an independent observer or use an equivalent bounded, non-waiting handoff of already available facts. The native path cannot defer spawn, input, poll, kill or reap to wait for diagnostic state. If evidence cannot be handed off immediately or recovered by the observer within its independent limit, retain that gap. The observer holds the original child identity, neither consumes protocol data nor repeats the native classifier's read.
2. Extract test entry points by outcome. The exit and named-stall scripts consume the synthetic request before their first positive readiness. The delay case measures its actual wait within the unchanged worker-entry budget. Retain the distinct intentional generic control and unaffected reply and scheduler identity assertions. Keep fixture setup and result comparison independent of any previous control's success. If cases run in a different order or overlap, retain that circumstance in the results. Qualification uses the full normal workload instead of imposing a warmed or specially isolated runner.
3. Exercise the boundary logic with a controlled clock, staged observation ordering and known expected status. A test seam in the current helper may expose observations only while compiling tests. Use the same native product control path for the real calls. Prove the exact bounded stderr snapshot the native classifier consumed and the returned stage separately. Capture the classification availability and last complete recognized tag from the existing read, then compare them with earlier phase events. Verify terminal success before crediting production reply decode, and require separate affirmative no-complete-reply evidence at a timeout.
4. Retain bounded success and failure evidence through default Cargo capture. Use the unchanged job’s existing log. For example, a test-only reporting helper can write one allowlisted record directly to the standard error stream of the Rust test process, outside libtest’s captured print macros and separate from the child’s production progress pipe. Verify visibility in the normal job log before relying on that output. Validate that the existing test command runs the four cases. Reconcile an independently fixed inventory against that exact attempt even if capture is empty. Preserve each missing start, missing terminal or missing required phase distinctly. A separately filtered or manually triggered run cannot substitute for normal automatic acceptance.
5. On the exact combined candidate, reconcile the source, runner and PowerShell child identities, timing facts, missing evidence and classifications. Review cancellation and terminal cleanup. Obtain independent acceptance before advancing any broader work. See the [tasks](tasks.md) and [verification guide](quickstart.md).

## Project structure

The written package contains [requirements](spec.md), this plan, [research](research.md), a [record model](data-model.md), the [evidence contract](contracts/launcher-timing-evidence.md), an [ordered task list](tasks.md), a [verification guide](quickstart.md), a [requirements checklist](checklists/requirements.md) and [consistency analysis](analysis.md).

## Complexity tracking

This plan adds a bounded diagnostic surface only for test calls and a small set of deterministic checks. It adds no product persistence, dependency, runner, package or feature flag. The implementation review must show that diagnostics leave the normal timing and pipe paths intact.
