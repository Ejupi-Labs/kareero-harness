# Applicant writing preferences data model

| Record | Bound identity and contents | Authority |
| --- | --- | --- |
| Profile preference set | Native enrolled app-local profile bound to the current OS principal, current revision and immutable predecessor receipts | App-owned store resolves the profile from the protected native command. Renderer subject and display labels supply no authority. |
| Direction revision | Preference ID, predecessor, canonical selected language set, original entered wording, confirmed state, person actor and time | Explicit General Save, revise or withdraw. Preserve prior source and date. |
| Selected example | Exact source letter review and revision, bounded changed range, source digest, author attribution, selected language, approved minimized text and resulting digest | The ordinary adapter uses positive native range or before/after authorship proof plus separate person selection and confirmation. Slot-only proof for a mixed edit and any selection crossing unchanged machine-origin text hold. A redaction or minimization records its result and preserves the exact source reference. |
| Recipient-only exception | Local letter identity, typed opportunity and recipient binding, language, exact authored revision and precedence | Person chooses local scope. Same name never confers cross-letter eligibility. |
| Pending suggestion | Original edit/reference, typed proposed scope and content, pending or dismissed state and separate decision receipt | Pending has no reusable effect. Resolving scope is an explicit action and cannot silently turn a model edit into human provenance. |
| Preference intent and receipt | Exact operation, native profile, expected base revision, action and canonical digest, resulting original revision/status when confirmed | Compare and record in one ordered transaction. Exact replay returns original. Conflict keeps intended work and current revision for deliberate follow-up. |
| Letter preparation snapshot | Original operation and goal, exact opportunity, language, included and scoped-out preference and example versions, exact applicable exception and confirmed factual and literal source revisions, authorized preparation route and admitted inputs | Exact effective-revision comparison and durable preparation claim share an ordered native boundary with withdrawal. An earlier admitted preparation keeps its immutable snapshot across withdrawal. A stale unadmitted preparation is held. |

## State and recovery

Preference changes can be draft, unconfirmed, confirmed, superseded or withdrawn. Ambiguous suggestions can be pending, dismissed or resolved by a separate deliberate action. A missing original receipt remains unconfirmed. Approved withdrawal removes effective future eligibility without erasing any previous revision. A loss after admission recovers that original revision and its operation. New selected-language or preference inputs require a new preparation. Maintain backward-compatible reads and canonical digest verification for retained letter records created before preferences. An authentic older receipt can show that it has no recorded preference snapshot. Missing new proof for a claimed preparation remains held.

[Specification](spec.md) · [Custody contract](contracts/writing-preference-custody.md)

## Native records for the first general direction

The private initial record belongs to the confirmed original enrollment and its observed writing directory. It identifies the initialized pair and its schema version. An authentic genesis and a coherent empty history identify the first base. A withdrawn revision is still a real base. Never reset the sequence after withdrawal.

A request identifies one native subject, operation, action, exact expected predecessor and confirmed contents. Name the selected languages using a nonempty canonical subset of `it` and `fr-CH`. Keep exact meaningful wording including line breaks, with a stated maximum of 2,000 Unicode scalar values. Reject invalid encodings, control characters other than line feed, duplicate languages and truncation. Withdrawal identifies the current direction and exact revision. Preserve authorship, confirmation time and predecessor. Keep personal text out of diagnostics.
