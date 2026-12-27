# Records and validation

## Boundaries

Keep the existing protected shelf, namespace, enrollment, applicant and goal witnesses. A follow association resolves through its original identity proof and Follow receipt. Never join companies by website alone. A handle is limited to the current native visit. Persist stable identities only after revalidation inside the existing guarded transaction.

## Record types

1. **Criteria revision.** One immutable ordered snapshot per save with goal, previous revision, new consecutive revision, time and distinct criterion identities. Preserve an identity across importance and order changes only. A criterion contains its literal text, General or a literal team and an importance of one, two or three. Up to twelve priorities are active. Require nonblank bounded text, visible single-line labels and no duplicate normalized label in one scope.
2. **Evidence revision.** One immutable change under an exact goal and association. Capture the effective criteria revision and the preceding company head. An addition identifies the criterion and direction, exact source and passage. A correction or withdrawal identifies one active predecessor under the same company and criterion. Retain the replaced statement with the date of the decision. A separate account stays independent. Never copy a different company’s source.
3. **Operation.** Each save has a fresh native operation identity, the expected heads and a canonical bounded intent. Replaying a completed operation can only recover its matching result. A conflicting operation or orphan cannot count as absence. Check reads never append.
4. **Assessment.** Project the contributors grouped by criterion at the selected revisions. Preserve the effective source identities, reviewed attribution and dates needed to explain an earlier assessment. A new source cannot rewrite an old score. A withdrawn or no-longer-current contribution is excluded from active totals with its reason visible in history.

## Integrity and bounds

Serialize one strictly decoded versioned event per immutable row with a monotonic position, unique request, owning goal, optional association, expected head and original time. Keep a single ordered index and a unique request index. Enforce exact object and column inventory, bounded payloads and linear chain validation. A table with zero events, gaps, duplicated identities, unknown variants or impossible references is unavailable. Use bounded payload reads and row counts before decoding. Reject a save that would exceed a limit, with no pruning or fallback file.

Use at most 512 events per goal and 4096 per applicant, 64 KiB per event, 2 MiB per goal and 16 MiB per shelf. Criteria text is at most 160 characters, a team 80, source description 160, URL 2048 and quotation 2000. Count Unicode scalar values and cap serialized bytes too. Use complete real calendar dates. Access cannot be in the future and publication cannot follow access. A personal citation must be a public HTTPS reference without credentials, local destinations, query or fragment. Keep literal Unicode and line breaks in quotations. Do not fetch a citation.

## States

- Read the original shelf and current scope before entering review. An absent optional table on a proven existing shelf is the supported prior state.
- Preview a candidate change without writing. Reject invalid or changed criteria, employer or evidence. Back to editing preserves the current draft. Cancel can leave without creating the table.
- Commit that exact preview against the original heads and source under the shelf lock. Append the new row and verify the resulting snapshot before release. On first save create the exact table atomically. Recheck continuity and closure.
- On missing or disputed acknowledgement keep the original pending operation. An exact passive check can show the saved result, verified absence on the original intact history or unresolved status. Never issue a second write on check.
- Reopening reads the current projection and requested earlier revision locally. Report a stale official citation separately from a corrupt association. Failure to qualify the shelf or applicant cannot yield an empty result or disclose stale content.
