# Written consistency analysis for automatic Windows launcher timing

| Requirements | Task and evidence mapping |
| --- | --- |
| FR-001 | T001 and T004–T006 retain the existing command and separate the native cases. SC-001 and SC-003 verify the automatic entry, per-call reporting and exact scope. T010 checks the combined candidate. |
| FR-002 | T002 fixes the baseline clock and wait boundaries. T005 and T007 verify native spans and independent clock behavior. T010 reconciles them with SC-001 and SC-002. |
| FR-003 | T003, T005 and T008 cover native child identity, earlier phase versus exact consumed native snapshot, affirmative reply absence and attribution faults. SC-001 and SC-003 require evidence from the exact ordinary runner. |
| FR-004 | T003, T006 and T008 cover limits, missing-receipt inventory, held diagnostic observation, public output and unaffected native work under normal capture. T010 checks compatibility and final scope against SC-003 and SC-004. |
| FR-005 | T004 and T005 exercise the four real fixtures. T007 and T008 exercise modeled boundary and evidence failures independently. SC-001 and SC-002 retain both tiers. |
| FR-006 | T001 preserves historical comparisons. T009 and T010 bind the disposition to exact candidate evidence and keep runtime diagnosis and manual or installed gates separate. SC-003 and SC-004 cover reconciliation and limited claims. |

The specification, plan, task order, clock contract and native control matrix use one timing origin and the same 8/30-second production budgets. The 50-millisecond generic timeout and eight-second entry-tracking stall are test inputs, each exercising a different classification. The pending sample, actual timeout decision, classifier read, terminal status, reply evidence and cleanup have separate fields. An earlier lookup does not select the timeout result. A lost, delayed or over-cap observation cannot hold up the native path or establish that a reply was absent. The expected positive case cannot borrow an observation from a different child, scope, job or later replay.

The controlled clock is evidence for deterministic boundaries. The native job is evidence for command routing, the exact held process and the actual timed fixtures. The fixed four-case inventory accounts for wholly missing evidence independently of the returned classification. No attributable start, a started case missing its terminal receipt, and a terminal receipt missing a phase remain distinct. The history remains evidence of classification variation with the failing phase and root cause unresolved.

All implementation tasks remain open. The written package is ready for independent review. Exact ordinary runner evidence, the reviewed test-only channel and the separate implementation assignment are pending.
