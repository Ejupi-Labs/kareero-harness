# Requirements review checklist for automatic Windows launcher timing

**Feature** [Measure automatic Windows launcher test timing](../spec.md)
**Review ownership** Independent reviewers mark an item only when its written requirement is sufficiently clear and testable. Completion of implementation is a separate decision.

## Timing and outcome clarity

- [ ] CHK001 Are the 8/30-second product budgets, post-input origin, terminal-first wait ordering and 25-millisecond pending cadence clear? Are nominal deadline and actual timeout decision distinguishable? [FR-002](../spec.md#requirements) · [Clock contract](../contracts/launcher-timing-evidence.md#clock-and-wait-contract)
- [ ] CHK002 Does every native control specify attributable evidence, original cutoff, its own expected classification and its cleanup expectation? Does the short generic control carry the correct readiness limit? [FR-005](../spec.md#requirements) · [Native control matrix](../quickstart.md#native-control-matrix)
- [ ] CHK003 Do the requirements distinguish a script phase or write from a parent observation, complete decoded reply, exact native exit and cleanup? Do earlier phase proof, the exact consumed classifier read and stdout reply absence have separate rules? [FR-003](../spec.md#requirements) · [Observation and publication](../contracts/launcher-timing-evidence.md#observation-and-publication)
- [ ] CHK004 Are missing, late, malformed, contradictory and unrelated observations distinguished from a positively demonstrated classification discrepancy? [FR-005 and FR-006](../spec.md#requirements) · [Interpretation](../contracts/launcher-timing-evidence.md#evidence-interpretation)

## Scope and evidence completeness

- [ ] CHK005 Does the exact ordinary automatic ARM64 run account for all four expected cases even when capture is entirely missing? Are no attributable start, start without terminal evidence and terminal outcome without a required phase distinct? Are the exact source, runner and attempt bindings required? [FR-001](../spec.md#requirements) · [Review the exact run](../quickstart.md#review-the-exact-run)
- [ ] CHK006 Are diagnostic capacity, allowlisted public output, ordinary permission boundaries and a separate observer that cannot delay spawn, input, wait, kill or reap specified for both success and failure? [FR-004](../spec.md#requirements) · [Record model](../data-model.md)
- [ ] CHK007 Are the historic red and same-image green jobs retained with their limits, and are manual, installed and production timing conclusions separated? [FR-006](../spec.md#requirements) · [Historical comparisons](../research.md#historical-comparisons)
- [ ] CHK008 Does every acceptance criterion map to a task, with exact written approval and independent verification ahead of implementation or merge? [Success criteria](../spec.md#success-criteria) · [Ordered handoff](../tasks.md#dependencies-and-execution-order)
