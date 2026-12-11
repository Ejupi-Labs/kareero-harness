# Research for automatic launcher timing measurements

## Historical comparisons

The historical files establish what the tests reported. They have no per-call startup, input, readiness, script delay or parent observation timeline. Compare these jobs before attributing a difference to a runner image or product change. The two failed jobs and both PR passing controls used `windows-11-vs2026-arm64` image version `20261207.238.1`. The main comparison passed on the earlier version `20261127.230.1`. The relevant launcher source, locked dependencies and Checks workflow are identical across the five compared source revisions.

| Ordinary automatic workspace job | Observed result |
| --- | --- |
| [PR 46, failed](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/48850628081/job/150214776182) | After the short timeout control, reported `SchedulerTimeout` rather than the expected exit classification. The delayed reply also timed out and its test did not reach the following named-stall assertion. |
| [PR 47, failed](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/48837304455/job/150167430780) | Reported the same exit mismatch. Its delayed reply and named-stall sequence passed. |
| [PR 47, same-image pass](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/48841138461/job/150181122479) | Both original test groups passed. |
| [PR 47, second same-image pass](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/48845776365/job/150197625941) | Both original test groups passed. |
| [Earlier main, passed](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/48735521689/job/149814893336) | Earlier-image comparison passed. |

Retain the failures and passes as distinct evidence. Their combination leaves the failing phase and root cause unresolved. Source baseline `f3d398eed54caf92e1146893743696077ea8c55e` anchors this comparison and the [current fixture code](../../src-tauri/crates/campaign-launcher/src/windows.rs#L295).

## Decisions

| Question | Decision |
| --- | --- |
| Would a longer timeout or moving it to ready explain the failures? | Either change would alter the timing under investigation and erase comparability. Keep product command and entry budgets and their original wait start. Add phase evidence to distinguish where the observed time goes. |
| Can the existing progress pipe carry additional test timings? | Production entry timeout parsing uses a bounded snapshot of recognized complete stderr lines. Ordinary calls discard stderr. Keep fixture data on an independent bounded test-only channel and leave JSON on stdout and stage data on its existing stderr path. [Production progress](../../src-tauri/crates/campaign-launcher/src/task_scheduler.ps1#L73) |
| Can earlier lookup or a later diagnostic pipe read establish the native classification? | An earlier lookup proves only progress. Classify the existing bounded native stderr snapshot already consumed at the pending decision. Retain the last complete recognized tag or observed unavailable snapshot independently of earlier evidence. Verify reply absence on a separate path. |
| Can diagnostic collection safely wait before cleanup? | Keep the observer independent of native spawn, input, wait and cleanup. A slow or unreachable observer leaves evidence unqualified. Reconcile the fixed expected case list outside subprocess capture so an entirely missing receipt remains visible. |
| Is the script's first `input` label sufficient readiness? | It precedes `ReadLine`. The positive fixtures need a distinct after-read marker tied to the exact synthetic request. A bare early exit can also race the parent input write. Confirm successful request consumption before deliberately exiting 7. |
| Does the original cold-start elapsed assertion measure the intentional delay? | It includes unrelated wall time around the call. Measure the actual child delay interval and the parent-observed decoded reply separately. |
| Can a controlled clock replace the ordinary ARM64 checks? | It establishes deterministic observation and classification boundaries. It does not exercise the native image, held-child wait, pipes or scheduler behavior on the existing hosted path. Keep both evidence tiers. |
| Does one late or missing milestone establish a runtime issue? | Retain the real result and last verified stage. Only an attributable result and bounded, relevant inputs in the required order can establish a contrary classification. Detailed runtime diagnosis remains separate. |

The supported evidence and unresolved cases are defined in the [contract](contracts/launcher-timing-evidence.md#evidence-interpretation).
