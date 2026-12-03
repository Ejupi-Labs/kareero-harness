# Career Profile Fact Data Model

This feature keeps the current revision of each confirmed fact and a receipt for each successfully committed confirmation. The native validation, request commands and wire shapes are specified in the [native contract](contracts/profile-facts-ipc.md).

| Entity and field | Constraint and effect |
| --- | --- |
| `Draft.origin` | Manual entry or test-only synthetic suggestion. Visible separately from the evidence source. Ephemeral. |
| `Draft.kind` | `project` or `employment`. Both use the same review and save route. |
| `Draft.contribution` | 1–2,000 Unicode scalar values after trim and line ending normalization. Reject NUL or invalid scalar text. |
| `Draft.source` | 1–200 Unicode scalar values after trim. One line, no NUL or embedded line separators. Show literally. |
| `Fact.id` | Canonical UUIDv4. Stable across edits. Initial successful request supplies it. |
| `Fact.revision` | Canonical UUIDv4 of the most recent committed operation. A new accepted edit advances it. |
| `Fact.kind`, `Fact.contribution`, `Fact.source` | Exact canonical contents of the current committed revision. |
| `Fact.confirmedAt` | Native UTC confirmation time. Supplied only by storage after a deliberate successful confirmation. |
| `ConfirmationIntent.requestId` | Canonical fresh UUIDv4 for a deliberate operation. Keep the ID and exact payload pinned during an in-session resolution or eligible retry. |
| `ConfirmationIntent.factId`, `ConfirmationIntent.expectedRevision` | Both null on a create. The request ID supplies the new fact identity. Both equal the selected current record and reviewed base on an edit. A different base conflicts for that target only. |
| `ConfirmationIntent.kind`, `ConfirmationIntent.contribution`, `ConfirmationIntent.source` | Canonical content shown in review, validated by the native layer and bound to the operation. |
| `Receipt.requestId`, `Receipt.factId`, `Receipt.baseRevision`, `Receipt.resultRevision` | Independently identify the successful operation and bind its create or edit lineage. Result revision is the operation's request ID. |
| `Receipt.payloadDigest`, `Receipt.confirmedAt` | Digest of versioned, length-framed canonical payload and the native result time. No historical plaintext. Commit with the selected fact revision. |

## State transitions

- An authoritative read returns an empty list, a list of confirmed facts, or **unavailable**. The profile does not infer absence from an error.
- Add or Edit starts an in-session **draft**, and **Review fact** shows its proposed contents. Changing it stays unconfirmed. Decline clears the candidate and returns to its prior fact or to the profile list. Add remains available after save.
- **Confirm and save** pins the exact intent. A verified committed response or matching receipt resolves it. If a distinct later revision of that fact exists, the saved status applies to the submitted operation and the later row remains current.
- A known settled failure retains the draft and allows an explicit same-intent retry with a still-available new identity or valid edit base. Changes to other facts are independent. A conflicting or unknown result stays separate. Looking up an unchanged or absent row by itself establishes no settlement. Safe cancel or return must not claim reversal of a potentially committed write.
- Cold reopen loads the current committed rows. Unconfirmed drafts and attempt UI state live in the open session.
