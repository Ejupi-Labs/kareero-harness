# Implementation Plan: Save a Career Profile Fact with Its Source

**Branch**: `003-career-profile-fact` | **Date**: 2026-12-01 | **Spec**: [Behavior specification](spec.md)

**Input**: KAR-22 at harness base `f4d3c51f708a3d3e06d8ad1e12f5b0c1f497a9ff`.

## Summary

Add a Career profile entry to the existing Today shell. A manual contribution and its source become a proposed fact, then a confirmed local record after the person reviews and saves. Show the same fact after a cold offline relaunch. Reuse the review for edits, declines, and a test-only suggestion. The native layer keeps current facts and per-operation receipts in a separate app-local SQLite store so goal storage stays independent. [Data model](data-model.md) · [Native contract](contracts/profile-facts-ipc.md)

## Technical Context

**Language and build**: Existing TypeScript 7/Vite 8 and Rust 2024 Tauri 2 stack. Use committed npm and Cargo locks.
**Primary dependencies**: Existing Tauri, rusqlite bundled SQLite, serde, time and UUID. Use the already locked SHA-256 crate for receipt correlation as described in the native contract.
**Storage**: `career-profile.sqlite3` in the same OS app-local-data directory. The selected fact revision and its immutable operation receipt commit atomically. Goal store continues on its exact v1 schema.
**Testing**: Vitest DOM and adapter fixtures, native Rust tests with disposable databases, then the normal compiled artifact in an isolated offline environment.
**Target platform**: Windows, macOS and Linux desktop. Start the runnable slice on an available qualified desktop. Results remain platform and artifact specific.
**Performance**: Use bounded native locking off the renderer thread and responsive loading, pending and error states.
**Constraints**: Local-only, no new system capability beyond named main-window profile commands, no private study or replacement artwork in the repository.
**Scope**: A simple list of confirmed Project and Employment facts, each with its own source, stable identity, revision and operation-scoped recovery.

## Constitution Check

- **Verified behavior**. The project-first save and cold return are the first vertical slice. Edit, decline, proposal and recovery have independent synthetic cases with real persistence checked separately.
- **Local ownership**. The native layer validates and owns the write. Review is ephemeral. Capability changes allow only the named profile command group in the bundled main window. The fact and the source are kept local.
- **Evidence**. Record candidate, artifact digest and environment separately for source, analyzer and actual desktop checks. Existing KAR-13 results remain historical.
- **Independent acceptance**. Joint plan and task review precedes implementation. The combined source and first normal artifact receive independent review. PM owns release and Plane decisions.

## Project Structure

### Documentation

```text
specs/003-career-profile-fact/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/profile-facts-ipc.md
├── checklists/requirements.md
└── tasks.md
```

### Source Ownership

| Owner | Paths and responsibility |
| --- | --- |
| UI engineer | `src/career-profile.ts`, `src/local-profile-facts.ts` and their focused tests. `src/main.ts`/`src/main.test.ts` for Today navigation and composition, and `src/styles.css` for small feature-scoped additions. |
| Integration engineer | `src-tauri/src/profile_facts.rs`, `src-tauri/src/profile_fact_store.rs`, `src-tauri/src/lib.rs`, native focused tests, existing main capability and a scoped profile permission file, and the minimal locked dependency declaration when needed. |
| UI lead and Integration | Join against one immutable contract and product candidate. Neither path takes ownership of the other engineer's files. |
| Independent QA | Review the same candidate and test evidence, including normal offline cold return and older-goal preservation. |

**Structure decision**. Keep the existing desktop project. Mount a small profile feature within the incumbent shell and leave the goal adapter, artwork and entrance controller in place. Extend the native invoke dispatcher with a narrowly permissioned command group. [Native contract](contracts/profile-facts-ipc.md)

## User Interface

Today offers **Career profile** adjacent to the existing work without taking over the existing goal action. Career profile has **Add a fact** in the empty and confirmed-list states. Each saved item shows its type, contribution, source, confirmation and an Edit action for that item. A read failure has a retryable state. An editor requires type, **What you did**, and **Source**. **Review fact** leads to the exact normalized draft with its origin and source separately visible. **Edit**, **Decline to save** or **Decline changes**, and **Confirm and save** are visible decisions. A confirmed edit returns to its item, while Add remains available. Confirmed content includes **Confirmed by you** and **Saved on this device**.

Reuse incumbent layout, colors, typography, spacing, focus and elevation. The approved CareerOS Local Vault and KAR-9/R2 reference inform accessible evidence and state labels. Keep the existing shell, mark and artwork. On narrow windows, stack controls in the normal scroll flow. Keep keyboard focus visible, restore to the originating Today or profile action, focus errors or the resulting heading when appropriate, and announce authoritative changes without moving focus for a background load. Render content and source as literal text. A synthetic proposal may be supplied by a test dependency to the same review model, marked **Suggested for review** with a controlled fixture label. The normal application has no generator or proposal ingestion route.

## Native and Recovery Gates

- Make read/open and edit/decline side-effect free for facts. Use one create or revision-guarded edit command, scoped to the target, with the exact canonical payload and stable operation identity pinned in the session.
- A fact revision and its operation receipt commit together. Other facts remain independent. A lost acknowledgment can resolve through an exact receipt even after a later edit. Show the confirmed operation outcome and the newer current row distinctly.
- A negative read without positive settlement stays uncertain. Enable a deliberate same-intent retry only on known no-write or positively settled non-commit with an unused new identity or valid current edit base. Never dispatch automatically, resubmit a different payload as the same attempt, or overwrite a competing revision.
- Keep stored goal data usable even when the profile store is unavailable. Reverting to the baseline executable leaves it able to open its unchanged goal store. Retain the profile file during rollback.

## Review and Delivery

Verify the same exact candidate through the [quickstart](quickstart.md). Collect tests and build digest before calling the slice runnable. Keep actual platform behavior and analyzer results scoped to the tested revision. Use the existing lint, test, build and CodeQL paths where applicable. Record the sanctioned candidate-bound Sonar result or the precise execution/read access dependency. Report protected dependencies separately from actual functional results.

## Complexity Tracking

No constitution exception required. A separate local file avoids duplicating the goal workflow, and immutable compact receipts address an explicit recovery requirement.
