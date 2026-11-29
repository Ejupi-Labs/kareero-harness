# Data Model — Local career goal

## Native store

The stable Tauri identifier is `com.ejupilabs.kareero`. Native resolves the OS app-local-data directory and uses `goals.sqlite3`. Keep the database and transient SQLite files within that directory under the current OS account. No app data sits under the repository, resource directory, browser store, working directory or temporary directory.

Schema version 1 has one `goals` table with fields `id` (canonical UUID text, primary key and non-null), `title` (normalized non-null text), `aim` (normalized text or SQL NULL) and `created_at` (UTC text, fixed ISO-8601 precision with one format). Rust enforces the same [contract](contracts/local-goals.md) in every access. A single transaction initializes a known-new empty store and sets `user_version=1`. A previously populated unknown, corrupted or incompatible store fails closed. There is no destructive reset or automatic fallback. SQLite cleanup/rollback for its own files is normal.

Create binds the supplied candidate ID to the inserted row on commit. A replay of the same normalized payload returns that row. Other input under the same ID cannot modify it. Two users’ distinct deliberate invocations in the same OS account may store the same title if their IDs differ. Today reads the greatest `created_at` and then `id`. Reading does not acquire goal authority, change selection persistently or write recency.

Use a bounded busy timeout below the UI’s failure feedback horizon. The store must distinguish failures known to have written nothing from errors with an unknown outcome. A successful commit is the boundary for reported success. An internal fault injected after successful commit but before acknowledgment exercises safe replay. Store an ID per logical create in the renderer until confirmed or explicitly discarded.

## Renderer state

Maintain one editor draft with raw entered title and aim. A save creates a normalized request snapshot and stable request ID. A definitive first-call no-write returns to editable draft. While uncertain, the exact payload and ID remain pinned, while both entered values stay visible. Only a matching valid stored record ends the retry path with success. See [error conditions](contracts/local-goals.md#text-and-failure-conditions).

Today holds one read result and detail resolves by native ID. Recent or open goal is a view selection. This slice does not persist a separate active-goal preference. A full app restart restores saved records from the native store. Draft memory lifetime is the current editor flow. Goal content is not written to logs or sent to a network destination.
