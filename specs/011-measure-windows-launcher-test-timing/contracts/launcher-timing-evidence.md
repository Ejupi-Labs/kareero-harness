# Launcher timing evidence contract

## Clock and wait contract

At the baseline, the launcher selects 8 seconds for ordinary commands and 30 seconds for `ObserveWorker`. It spawns system Windows PowerShell, writes the synthetic request and newline synchronously, closes the taken stdin handle, then sets the deadline from the parent monotonic clock. The parent polls the held child with `try_wait`. It handles a terminal status first, checks the clock only when the child is still pending, and sleeps 25 milliseconds between pending observations while time remains. On successful exit it takes a bounded snapshot of reply stdout and decodes that snapshot. A nonzero child exit maps to `SchedulerExit`. An observed pending child at or after the cutoff invokes the existing stage classifier. Measure those observations in their actual order. [Wait path](../../../src-tauri/crates/campaign-launcher/src/windows.rs)

Capture launch request and spawn return, completed input write and close, the actual deadline origin and budget, first exit or reply observation, the pending observation that leads to the timeout decision, the decision itself and cleanup completion when observed. A child created before the origin may already be ready by then. Keep that valid ordering. The observer never waits for a ready signal to establish the origin, gates the first wait poll on diagnostic collection, subtracts startup delay from an existing interval, or resets the budget after any fixture marker. Poll latency means the decision may occur later than the nominal deadline. A terminal status read on a late poll follows the existing terminal-first precedence, and that observation alone cannot place the OS exit on either side of the cutoff.

## Script and parent observations

- The exit, cold reply and named stall fixtures each positively read and validate one synthetic request before reporting ready. Preserve the two separate origins of ready evidence and parent write completion. The parent's write can complete independently of the child's parse. The 50-millisecond intentional generic control has no ready prerequisite and claims no reached phase if the script never starts.
- The delayed fixture records wait start and finish around its intentional 8.2-second wait. It marks successful emission of the single valid owned response. The parent must still observe successful exit and its own complete decoded response. A child marker saying that a reply was written cannot establish receipt or decoding.
- The named stall writes the exact existing complete `lookup` line to production progress stderr after input and ready. A positively attributed marker before the original eight-second cutoff establishes that the fixture reached lookup. Keep that evidence separate from the pending sample, the actual timeout decision and the classifier input. A test-only copy, partial line or marker first read during cleanup cannot establish in-budget progress. Preserve the encoded stage and 8,000-millisecond classification check. The encoded duration is the selected budget.

### Exact timeout classifier input

The pending-at-deadline branch classifies the existing non-consuming snapshot of production stderr with its 256-byte cap. Bind evidence to that very native read, the same held child and the timeout decision that consumed it. Carry only the capture result and, on a complete available snapshot, the last complete recognized tag or a positive no-tag result. Observe the already consumed input or its native parser result through the nonblocking test-only path. An earlier progress marker, a later pipe read, and a fixture copy are separate observations.

- A verified complete consumed snapshot with last recognized `lookup` supports `SchedulerLookupTimeout`. A different complete recognized last tag selects its existing classification, even when lookup was positively seen earlier.
- An affirmatively unavailable native snapshot, including one positively shown to exceed the cap, or an available snapshot with no complete recognized tag, supports the existing `SchedulerTimeout` fallback. Ordinary fixture mode with progress disabled also has the generic result. Report disabled capture distinctly.
- If evidence of what the classifier actually consumed is missing or unbound, keep the classification basis unqualified. An unobserved snapshot is different from a positively observed native read that returned unavailable.

### Reply evidence at timeout

For either timeout, require affirmative absence of a complete reply through the actual native timeout decision. Use independently established fixture non-emission or a pre-armed, bounded, non-consuming observer that is separate from the native path. Bind the observation to the held child and the original decision on the parent clock. A missing emission marker or an unavailable or over-limit stdout observation cannot prove absence. A complete reply first observed after the timeout with uncertain ordering leaves reply absence unqualified. A complete reply known present while pending fails the fixture predicate. In both cases retain the actual timeout and cleanup. An independently proved later emission does not change a positively established earlier absence. The successful reply case still requires terminal success followed by the actual production snapshot and decode.
- At forced cleanup, distinguish requesting a stop, observing the held child exit, and observing any later release. The verifier can record an unresolved cleanup result. It cannot infer release from a stop request or substitute another process with the same executable name. Terminal cases retain their observed natural exit separately.

## Observation and publication

Assign a scoped fixture case ID before spawn. Relate the secondary channel to the held native child by construction and reject another call's records. Identify the actual loaded system Windows PowerShell image and native ARM64 execution using an available ordinary-access check. Keep raw process handles, identifiers and image paths inside the test. Publish the scoped identity comparison and result with the exact source and runner identity.

For a child event to prove an order against the parent deadline, the parent may observe it before that deadline on the same monotonic clock. An equivalent independently validated monotonic mapping is acceptable if its uncertainty cannot cross the boundary. Child-only offsets can measure a local delay. An unvalidated timestamp in one clock domain cannot establish an event in another. Report an ambiguous order as unavailable and retain the known observations.

### Nonblocking observation

Keep observer setup, collection and reporting off the native critical path. Where a native or fixture boundary contributes an already available fact, hand it off only by a bounded non-waiting operation that may drop evidence under contention or when capacity is exhausted. No retry, readiness handshake, diagnostic lock wait, blocking diagnostic write or read, flush, worker join or EOF wait can delay native spawn, input write or close, wait/poll, timeout selection, kill or reap. Native decisions and cleanup proceed in the existing order even if every diagnostic operation stalls or fails. The observer may read protocol data only non-consumingly and independently, without altering the observed classifier snapshot or adding a step between its decision and kill. Its own collection and readback end at a finite bound independent of the product deadline and cleanup. Treat any fact lost at that bound as unavailable.

Apply the fixed limits and schema in the [record model](../data-model.md). Preserve a readable earlier fact when another is unreadable, malformed, missing, duplicated, foreign or over limit. Intentionally unsupported phase claims remain distinct from failed attempts to observe required phases.

### Complete case inventory

Use a fixed expected set of four named cases bound to the reviewed test source and exact automatic job attempt. Reconcile this set with the retained evidence even when the entire capture is missing or empty. For each expected case, record no attributable start, attributable start with no terminal result, or a terminal result with its observed and unobserved phases. A complete terminal receipt can then be checked against its case predicates. Record unmatched, duplicate or wrong-attempt receipts without using them as substitutes. A later attempt has its own inventory and cannot fill any missing row in an earlier run.

## Evidence interpretation

| Evidence | Disposition |
| --- | --- |
| Exact, required in-budget observations and the matching result | Verified fixture result. |
| Attributable child or protocol result with a proved order and an incompatible returned classification | Observed classification discrepancy. Preserve the exact comparison and route separately for runtime review. |
| Required positive fixture evidence absent, late, contradictory, or from the wrong child, or an unfinished cleanup | Unqualified observation at its actual boundary. Retain the runtime result and the last confirmed phase. A positive control without its required evidence does not pass. |
| Generic timeout with the original attributable pending decision, affirmative absence of a complete reply through that decision and observed cleanup, but no after-read readiness | Verified intentional generic timeout with readiness unobserved. It earns no named lookup or delayed-reply credit. |
| Generic timeout and cleanup are observed, but complete-reply absence through the decision is unavailable | Unqualified observation. Retain the actual timeout and cleanup without crediting the generic fixture. |
