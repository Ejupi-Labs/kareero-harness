# Library records and limits

Keep one separate versioned SQLite file named `vacancy-sources.sqlite3` below the application local data directory. No path is supplied by the renderer. Use the existing file binding conventions. On Unix create the application directory with private permissions when needed and the file with mode 0600. Validate original identities, schema, version and bounded contents. Refuse substituted, linked, unexpected or corrupt files without adopting or resetting them. Limit a single profile to 100 immutable definitions.

Each row contains one native random lowercase canonical UUID, the origin `supplied` or `create`, the canonical [definition](../try-a-vacancy-source/contracts/source-trial.md) including the five fields and the optional role. Store the absent role as an empty string. A chosen role has at most 80 Unicode scalar values, no controls or surrounding whitespace. Present all supplied text literally. No raw trial text, example items, request history, file locations, goals, grants, executable content or source credentials belong to a row.

Use a unique constraint across mode, canonical definition and role. A matching existing row wins even at capacity. Rows have no in-place edits. A changed mapping or label creates a different immutable row. Deletion frees one place. A later equivalent save receives a fresh UUID. Look up by identity and compare the entire original entry before returning it for reuse or deleting it. A mismatch requires a refresh.

Use immediate transactions for writes, bounded waiting for another writer and confirmed close before reporting success. Concurrent identical saves converge on one row or a clearly reported inability to complete. Opening or removing an absent record cannot create the file. A missing file on first listing means an empty collection. A present but invalid file means unavailable. A failed initialization must never turn an existing unknown file into a fresh store.

## Interrupted writes

A process exit or power loss during a write can leave a rollback journal beside the database. The journal alone does not make an existing library unavailable. Before SQLite may replay it, bind it as a private file with the same owner, type and link checks as the database, and check the application identifier and version in the main file header. Then open the database read-write. A list or lookup restricts its own statements to queries while SQLite settles the interrupted transaction. A journal that SQLite does not consider pending may remain until the next write. The rows committed before the interruption stay listed and can be opened, saved and removed.

Keep refusing a linked or non-file journal, a journal beside a database of another kind, and any write-ahead log or shared-memory file. A journal without a database, and any of these files found during a first publication, still refuse the operation.

Verify with a separate process that exits inside a write transaction, once before and once after SQLite has synchronized the journal.
