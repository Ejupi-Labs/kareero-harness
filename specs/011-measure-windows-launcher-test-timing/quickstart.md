# Verify automatic Windows launcher timing measurements

This procedure applies after implementation approval. Review the [call and clock contract](contracts/launcher-timing-evidence.md) and [receipt limits](data-model.md) before comparing outcomes.

## Automatic verification

The existing [Checks workflow](../../.github/workflows/check.yml#L49) schedules an ordinary hosted `windows-11-arm` job. Keep its default workload and exact locked workspace command.

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --workspace --locked
```

A focused launcher test or a model can aid diagnosis. The completed native witness comes from the existing automatic job with the normal output capture and scheduling conditions. Bind the checked-out combined source and job attempt to the actual runner image/version and native ARM64 PowerShell child. Preserve each control's own bounded readback even if another assertion fails. Reconcile a fixed four-case inventory from the reviewed source against this exact job and attempt even if its capture is empty. Retain the baseline reply parsing and identity cases.

## Native control matrix

| Fixture | Independent observations | Required result |
| --- | --- | --- |
| Nonzero exit | Successful parent request write and close, same child's verified after-read readiness and observed actual code 7 before the original eight-second cutoff. | `SchedulerExit` with natural terminal exit recorded. |
| Deliberate delayed owned reply | Exact parsed `observe_worker` request, ready, wait start and finish at least 8.2 seconds apart on a verified clock, intended owned reply emission, successful child exit and parent decoding of that reply before the original 30-second cutoff. | `RegistrationState::Owned` with no bootstrap failure. Missing readiness, undemonstrated delay, or a late positive reply leaves the case unqualified. |
| Intentional short timeout | An attributable held child supplied the pending observation used when the original 50-millisecond cutoff was acted on. Verify no complete reply through the decision boundary. Record the timeout and bounded cleanup. No readiness is required for this fixture. | `SchedulerTimeout`; any ready or actual script stage evidence is credited only if observed. |
| Reached lookup stall | After-read ready, complete and attributable production `lookup` marker observed before the original eight-second fixture cutoff, a pending observation of the same child leading to the timeout decision, and `lookup` as the last complete recognized tag in the exact bounded native snapshot that the classifier consumed. Verify no complete reply through the decision and observe cleanup. | `SchedulerLookupTimeout` with the existing encoded stage and 8,000-millisecond fixture budget. If the earlier marker, its timing or the exact consumed snapshot cannot be proved, retain the actual returned classification and leave lookup evidence unqualified. |

## Classification and evidence controls

- Drive an independently controlled clock through before, at and after the cutoff. Show terminal-first polling, both final exit classes, a successful complete reply, unknown or invalid reply, and pending across a cutoff. Test separate clock and phase observations when a polling wake is late, and when exit or emission precedes the first parent observation.
- Challenge the evidence reader with readiness missing or first recorded late; marker absent, incomplete, unrecognized, first observed while cleaning, or from another call; and diagnostic streams truncated, oversized, malformed or reordered. Treat an unreadable or oversized stdout snapshot separately from a positively empty or incomplete reply at the timeout boundary. Preserve valid earlier observations. A repeated call or mismatched process identity cannot fill the missing phase of another case.
- Use an earlier positively observed complete lookup marker in each of three controls. Compare the exact final 256-byte classifier read with last recognized `lookup`, an affirmatively unavailable or oversized read, and a complete later recognized `ownership` tag. Require `SchedulerLookupTimeout`, `SchedulerTimeout` and `SchedulerOwnershipTimeout`, respectively. Unknown or partial trailing text cannot replace a recognized complete tag. Missing evidence of what the native read consumed remains unqualified even if the returned stage is plausible. Record the earlier marker separately and collect no replacement diagnostic stderr peek to supply the classifier input.
- With an attributable pending decision and observed cleanup, unqualify the generic timeout if complete-reply absence at the decision is unavailable. Also unqualify a complete reply first observed afterward with its relation to the timeout unresolved. A complete reply proved present while still pending fails the fixture predicate. Keep the actual timeout and cleanup visible in each case.
- Inject a returned timeout in the controlled case where observed in-budget exit 7 already proves `SchedulerExit`. Separately inject a contrary result after an in-budget, successfully decoded owned reply. Classify both discrepancies. Compare those with a genuine still-pending case and cases where the order is unobservable. Preserve any runtime result without granting positive fixture credit for missing evidence.
- Hold diagnostic observation and publication blocked before the fixture starts, and leave the observer unreleased until the native spawn, input write and close, wait/poll, timeout decision, kill and reap are independently witnessed. Verify that native actions reach the same order and outcome while diagnostics are missing. Bound the evidence observer separately. Independently exercise unavailable kill or reap evidence and retain the runtime outcome without inferring cleanup from a stop request.
- Exercise normal capture on success and failure, all four records absent, one entire receipt absent, a start without a terminal receipt, and a terminal receipt missing a required phase. Record each absence against that exact attempt's inventory, distinguishing no attributable start, start with no terminal result and terminal result with a missing required phase. A later successful result or a receipt from a different case does not fill the gap. Check privacy and the allowlist on each retained partial result and when either diagnostic limit is reached.

## Review the exact run

Review the [historical failures and same-image comparisons](research.md#historical-comparisons) separately from the new candidate. For each of the four expected calls, report that exact job and attempt's inventory state, last verified stage, actual classifier input when attributable, expected and actual outcome, evidence disposition and cleanup. Link the attributable run and bounded log in the implementation handoff. Preserve original red runs if a later run passes. Report missing evidence as missing and leave its stage unqualified. Send an established classification discrepancy to separate runtime review with the supporting causal ordering. Manual stock launch, package and Setup qualifications keep their own scopes.
