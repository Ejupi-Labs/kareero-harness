# Native interface for local career goals

Use the app’s main bundled Tauri webview and one TypeScript adapter. Tauri handler payloads have a single named argument `input` where shown. Field names on the bridge are camelCase. Commands return their data or a serialized safe error as specified below. Interfaces are stable for this slice.

| Rust command | Invocation arguments | Successful data |
| --- | --- | --- |
| `get_today` | None | `{ recentGoal: GoalSummaryV1 | null }` |
| `get_goal` | `{ input: { id: string } }` | `GoalV1` |
| `create_goal` | `{ input: { id: string, title: string, aim: string | null } }` | `GoalV1` |

- `GoalSummaryV1` is `{ id: string, title: string, createdAt: string }`.
- `GoalV1` adds `aim: string | null`. `createdAt` is native UTC ISO-8601 with fixed fractional precision. Recency is ordered by saved timestamp descending, then ID descending to break ties deterministically. Read operations do not change ordering.
- ID is one canonical lowercase UUID v4 per deliberate create. The adapter allocates a candidate using the desktop webview’s cryptographic randomness. The native command validates and authoritatively binds it to the first successfully committed row. The UI relies on the ID returned by native for details and does not generate a new ID during retry. No title uniqueness.

## Text and Failure Conditions

- Normalize CRLF and CR in aim to LF before validation. Trim leading/trailing Unicode White_Space at both ends in both fields. Use `White_Space` semantics consistently in JS and Rust and test identical vectors including NBSP, U+0085, zero-width space and BOM. Keep internal characters, and reject non-scalar/unrepresentable text safely. Empty aim becomes `null`.
- Title is 1–200 Unicode scalar values after normalization. Title cannot contain NUL or internal line separators CR, LF, U+0085, U+2028 or U+2029. Aim is at most 2,000 scalar values after normalization and cannot contain NUL. Reject before writing. Preserve exact user input in the form; never silently truncate, overwrite or normalize in-place. The native contract implements every boundary even if the frontend blocks an invalid submission first.
- Error shape is `{ code: ErrorCode, field?: "title" | "aim" | "id" }`. Only `validation` has a field. Codes are `validation`, `goal_not_found`, `store_unavailable`, `save_not_written`, `save_outcome_unknown` and `request_conflict`. No raw OS/database error, local path, query, request text or key material crosses the renderer boundary or enters routine logs.
- Reads use `store_unavailable` for unavailable/corrupt/schema-incompatible storage and `goal_not_found` for a validated unknown ID when a reliable read succeeds. Today returns `recentGoal: null` only after a successful read of an empty database.
- Native uses an atomic transaction. For a new ID, insert once. For an existing ID with equal normalized title and aim, return the original row and creation time. For the same ID with changed normalized payload, return `request_conflict` without modifying the existing row. A conflicting ID is shown as a distinct conflict. Keep the text visible and let the person deliberately return or start a new create. Never silently roll over to another ID.
- `save_not_written` means this invocation is known to have made no mutation and rollback, where relevant, succeeded. Failure to establish whether this invocation wrote means `save_outcome_unknown`. A transport failure, unrecognized response or missing acknowledgment is also unknown at the adapter. The editor must keep uncertainty sticky after an earlier ambiguous result, even if a replay itself makes no write. A matching stored result is positive reconciliation.
- With definitive no-write, the exact draft stays editable and “Try saving again” can resubmit using the retained ID. On an uncertain outcome the UI pins the original normalized payload and id, retains raw input on screen, and offers “Check and try again”. Replay calls `create_goal` with that exact identity and payload and is safe even if an earlier request settles concurrently. A matching confirmed record resumes normal navigation. Keep the unresolved draft available on a deliberate return until the person discards it or exits. Explain closing behavior: committed goals are available on Today after relaunch, and form text is held only while the current editor lives.
- UI accepts a successful response only with the same requested ID and valid expected payload, then displays “Goal saved on this device”. An invalid success-shaped payload is unknown. UI-only stored values are never shown as saved.

## Local Authority

Storage resolution, SQLite initialization, validation, transaction outcome and ordering belong to Rust. Do not let the call specify a file path, storage mode or runtime fault injection. Initialization must not substitute a new store after a failed read/migration. Keep CSP and capabilities restricted to bundled resources and IPC on the main window, with no remote capability, generic storage command, shell plugin or external network behavior. Tests may inject deterministic errors into an internal Rust boundary using an isolated fixture. See the [goal data model](../data-model.md).

## The Data Folder

Kareero keeps goals and its other records in the application's local data folder. Stores refuse a folder which its group or other users can write to. A session may create folders that way by default, so on Linux and macOS the desktop prepares the folder before the scheduler or the window uses it. Windows keeps the folder its account inherits. A command which saves its first record there, such as adding a portal password, creates a missing folder the same way.

- A missing folder, with any missing parent, is created for its owner only.
- A folder which the person's own account owns and which its group or others can write to, as an earlier first visit could leave it, becomes owner-only. Its contents are not changed. Other folders keep their permissions.
- A link, a path which is not a folder and a folder owned by another account stay as they are, and the stores go on refusing them.

Acceptance, in a session whose umask is 0002: a first visit creates a goal, and a later start shows it on Today and lists it among saved goals; a start from an existing folder with mode 0775 does the same and leaves mode 0700; a linked folder keeps its mode and stays refused; a first portal password creates the folder with mode 0700. The folder is ready, and a stopped history save is ended, before the window can ask for anything. The start-up test runs the desktop's own start-up in a separate process. The [installed applicant walkthrough](../../retain-applicant-writing-preferences/installed-applicant-walkthrough.md) repeats the first two cases with the packaged application.
