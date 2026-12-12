# Specification Quality Checklist for Ordinary-User Windows Desktop Launch

**Purpose** Verify specification completeness before independent review · **Created** 2026-12-11

**Feature** [Specification](../spec.md) and [plan](../plan.md)

## Author checks

- [x] CHK001 The draft describes one measurable ordinary-user foreground launch and normal close. The scenarios cover a pass, runner refusal, archive refusal, launch refusal and incomplete evidence.
- [x] CHK002 Each requirement has an observable success criterion, a verification procedure and at least one ordered task. The package pins and checkpoint rules have a single source in the plan.
- [x] CHK003 The plan ties current and historical checks to their evidence limits. It specifies the official manual selection, existing authority, prerequisite order, fixed bounds and unchanged existing operations.
- [x] CHK004 The [evidence contract](../plan.md#evidence-contract) ties stop reasons to the measured predicate or unavailable evidence. The [fixtures](../plan.md#stop-reason-fixtures) specify the exact reason, last completed checkpoint and stopping outcome independently. A fully observed background window needs confirmed teardown to support refusal. Unknown foreground, close or release stays incomplete.
- [x] CHK005 The specification identifies the external dependency on the existing approved package and the exact boundary of the feasibility claim. The task order gates implementation, dispatch and live evidence independently.
- [x] CHK007 SC-002 and the [gate fixtures](../plan.md#gate-fixtures) cover positive, measured-refusal and uncertain cases at each ordered gate. Before Setup, a blocked gate yields zero Setup and launcher calls. Both late losses preserve one confirmed install and status, the verified installed-root and observed cleanup dispositions, and zero launcher calls. A measured refusal can yield `HOLD` with cleanup accounted for. An unreadable observation yields `INCOMPLETE`. Interruption preserves previously emitted facts.
- [x] CHK008 The [launch-context requirements](../plan.md#launch-context) require read-only proof of the primary-token user's ownership of the loaded profile and actual default LocalApplicationData binding at all three eligibility gates. They also require the connected active console's interactive station, actual Default input desktop and thread binding. Anonymous comparisons distinguish observed mismatch from unavailable evidence. A probe that needs new access leaves its stage unqualified. Live child rights and foreground verification remain separate.

## Independent review

- [ ] CHK006 Record independent approval tied to the exact specification commit before implementation. Review the plan and tasks with that specification. Record and resolve any material finding before the handoff to Harness.

The checked items are the author's document checks. Independent approval, fixture execution and Windows run verification remain pending.
