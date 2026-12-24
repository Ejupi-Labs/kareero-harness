# Reinstate an employer when decision history is full

An applicant who has filled the decision store can still lift an active exclusion after reviewing the exact employer and scope. The other scope continues to apply. A search can consider the employer again when the last applicable exclusion closes. A proposal from before that exclusion stays blocked, even if its worker wakes up much later.

This extends the [original decision contract](original-decision-recovery.md) for [reinstatement](../spec.md#user-story-3--recover-and-reinstate-a-specific-decision-p1). The work is confined to the private native component. Existing ownership, review, recovery, storage format, receipt limits and [proposal comparison](contact-proposal-history.md) continue to apply. Keep commands, permissions, workers, discovery, delivery and the interface unavailable through this component until their separate integration checks pass.

## Capacity and original outcomes

1. Preserve all valid histories with up to 8,192 operations. Count every committed request, including an outcome that changes nothing. Resolve an exact replay against its original record first. Reject changed intent under the same request.
2. Starting with operation 8,193, admit only an authorized reinstatement that closes the exact still-active decision in its original scope. Determine the effect from the verified ledger under the same write transaction. An open request, repeat exclusion under a fresh request, stale closure or changed scope cannot use this capacity. Return unavailable for a new operation that cannot be recorded. Never imply that it succeeded, failed durably or may be sent again automatically.
3. At most 8,192 active decisions can exist at the threshold. Every additional committed operation must consume one of them. The absolute bound is 16,384 records, including the first 8,192. Validate that rule again during reconstruction. A plausible count alone cannot qualify an invalid later row. Keep the existing per-record bound, exact sequence, policy ordering, original dates and receipt integrity. Bound reads before materializing excess rows. No reset, deletion, reuse of request identities or conversion of existing history.
4. An old reader that supports only the earlier limit must continue to hold an over-limit history. The current reader must still recognize earlier valid stores with no rewrite. General growth beyond the normal allowance and archival policy remain separate work. This step protects the ability to lift existing exclusions.

## Current eligibility from a long history

Read the complete, validated ledger once in the same passive snapshot. Select only this applicant, verified employer and the union of the exact goal and applicant-wide scopes. Retain all original decisions on disk.

For up to 256 applicable intervals keep the original floor of zero. For a larger set, let the excess be the number of applicable intervals minus 256. Order applicable **closures** by their revision. Set the common floor to the revision of the last of the earliest excess closures. Retain every open interval and every interval closing strictly after the floor, including one opened before it. This yields a complete history from the floor through the current revision. Order each scope by opening revision. If coverage cannot be proved, hold the comparison. The existing proposal comparison still refuses a supplied set larger than 256 intervals.

A proposal stamped before the floor cannot clear. At the floor, a closure already took effect. All remaining overlapping intervals and later decisions still matter. A proposal stamped before a newer applicable exclusion needs a fresh proposal or remains held. A fresh proposal after the last applicable closure is eligible for the usual checks. Activity for an unrelated employer or a different goal alone cannot advance this floor.

## Implementation and verification order

1. Add failing native tests for the capacity and comparison boundaries on isolated SQLite fixtures using the existing ownership harness. Keep the direct comparison overflow test. Update the earlier storage overflow expectation to cover complete bounded evidence from a longer valid history.
2. Enforce the closure-only extension on append and reconstruction. Derive the common floor after validating the full snapshot. Preserve the existing passive and transactional paths.
3. Reopen through a second connection and a fresh process. Compare the database and sidecars before and after original checks and policy reads. Exercise both the focused component and the full native workspace. Obtain independent review on the exact candidate.

| Case | Expected observation |
| --- | --- |
| 8,191, 8,192 and 8,193 operations, including no-effect outcomes | The final ordinary request can commit. A new opening or no-effect outcome cannot claim another slot. A deliberate exact closure can commit, lose its reply and recover its own outcome after restart. |
| Two scopes active at the limit | Closing one leaves the other active. Closing the second restores fresh search eligibility. A repeated request recovers the first result. A new stale closure and a changed request leave the history unchanged. |
| Failed transaction or invalid custody | A rolled-back closure consumes no record. Foreign, replaced or stale authority cannot close a decision. A later deliberate valid closure still works. |
| Absolute cap and malformed tail | Cover the maximum and one beyond it, a non-closing tail and broken sequence or count. Accept only the bounded valid chain. No partial result may appear clear. |
| 255, 256, 257 and more applicable intervals | Check the exact computed floor, ordered coverage of both scopes and a long-lived interval crossing the floor. Retain the original receipt for a closed decision before the floor. |
| Proposal and identity boundaries | Check immediately before, at and after the floor, a later intervening exclusion, an active overlap, fresh eligibility after closure, another goal and a verified namesake. Verify no file change during passive reads. |
