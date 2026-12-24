# Retry the first confirmed employer decision after rollback

A rejected first confirmation must leave the original decision store available for a deliberate new review. The previous request must still check as having no effect. A subsequent request must use the original enrolled account, database, journal and independent request owner.

## Native boundary

The first exclusive transaction on a positively empty prepared pair can write a journal before the domain accepts any row. With the default PERSIST behavior a rollback leaves a zero header and a retained body. An empty main beside that body does not meet the prepared writer's original entry condition. Never infer an unused pair by looking only at the main, the absence of a receipt or a zero journal header.

- Use a dedicated entry for the enrolled employer writer only. Identify the two originally empty files from the same held descriptors at writer admission before beginning the transaction. Preserve the existing prepared-pair entry for all other writers. Retain the current file, directory, permission and enrollment checks. An existing or partial pair does not qualify.
- Only if the domain rejects this fresh transaction, after removing the domain authorizer and while the same exclusive transaction is active, ask SQLite to return its own journal to empty during explicit rollback. Verify the journal limit was accepted. Do not truncate files from the caller, delete a file, replace the pair, rewrite the ledger, or use a second connection for repair.
- Keep ordinary PERSIST behavior for a commit and for every established pair. Keep the existing finalization checks, including the actual header write and sync on commit. Preserve all live custody, close, lock, name, journal and original request checks. Report a rollback of the initial pair only after both original files are confirmed empty and rollback and close are proven. An interrupted or uncertain outcome requires checking the original. Never dispose of a pending request on uncertainty.
- Leave passive readers, ordinary profiles, existing schemas and permissions unchanged. Do not widen admission for previously nonempty journals. No contact or delivery.

## Acceptance

1. On the packaged SQLite implementation start with a held empty pair. Reject the first change both immediately and after provisional schema or row writes. Confirm the same two identities and zero lengths on reopen. A passive reader still refuses. A deliberate new write to the same pair succeeds and survives a cold read.
2. Roll back changes to an established pair. Confirm the original row, inactive retained nonempty journal and subsequent write. Reject mismatched or partial pairs, lost custody and ambiguous outcomes without a fabricated rollback.
3. Reuse the enrolled employer transaction scenario. A changed review at first use reaches the actual writer, leaves the original request recorded as having no effect and permits one subsequent deliberate confirmation on the same pair. Confirm exact Check, reopening, the active decision, reinstatement and unaffected namesakes. The protected search and assessment must still use that same owner.
4. Run the existing private SQLite controls and the enrolled native proof. The first-decision failure in the earlier run remains recorded. Evidence from a stock SQLite comparison alone cannot close this requirement.
