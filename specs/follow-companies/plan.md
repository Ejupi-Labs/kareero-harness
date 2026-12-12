# Implementation Plan — Follow a company before it has an open vacancy

**Branch** `approved-followed-companies` · **Date** 2026-12-12 · **Spec** [Feature specification](spec.md)

## Summary

Add a person-operated **Followed companies** shelf to the saved goal workspace. Use bounded native commands for public source review, atomic Follow, local Check and history. Separate the goal's private association and reason from the company's identity and immutable dated observations. Make access, evidence recovery and zero downstream effects observable.

## Technical Context

Reuse the TypeScript desktop renderer, Tauri IPC and Rust native storage conventions. The repository has an app-local goal store, SQLite, HTTPS source parsing and narrow capabilities. The [baseline investigation](research.md) identifies which precedents supply behavior and which boundaries require a dedicated implementation.

Propose a separate additive SQLite store under the verified app-owned profile. Use the existing guarded storage and ordinary platform primitives wherever they establish the required custody. The source operation is a finite read of a public exact page. No browser extension, server, background index, model tool, provider credential, new user permission prompt or schema change to existing goal/vacancy/application stores is needed. Use existing Rust, type-checking, renderer test and packaged desktop entry points. Treat a platform or app installation as supported for this slice only after its ordinary native custody and interactive checks pass.

## Constitution Check

| Principle | Design and gate |
| --- | --- |
| I · One verified behavior | The feature, source permissions, tasks and acceptance are written here. Architecture, Product Design and independent QA review this exact candidate before implementation. |
| II · Local ownership | Native ownership and current saved goal proof precede access. Store private reasons locally and keep passive recovery offline. Distinguish committed, positively absent and unresolved outcomes. |
| III · Platform evidence | Check the exact candidate and build. Attribute controlled, compiled capability and ordinary packaged runtime results separately by platform and version. |
| IV · Independent acceptance | Retain both implementation lead reviews and applicable Architecture, Product Design and independent QA verdicts on the assembled change. Recheck material inputs before merge or release. Preserve the existing release authority and destination readback. |
| V · Descriptive names | Name source, commands, fixtures and tests for the company-following responsibility and observable behavior. Keep task numbers in Spec Kit records. |

## Phase 0 — Research

Use the [baseline findings](research.md) to review native goal scope, vacancy evidence, accessible list identity and recoverable local writes. Confirm that the proposed legacy-workspace proof is genuinely available on each intended platform before enabling its first access. Keep the ordinary shelf held when the applicable applicant and current native goal-entry provenance cannot be shown. Separately authorized isolated tests may exercise their own fixture scopes.

## Phase 1 — Design

1. **Establish native scope.** Resolve the actual approved local main window, app-owned physical profile, applicable sole applicant and exact saved-goal entry in native code. Bind changes and late release to that active scope. Do not initialize a store on a passive or held read. Keep multi-applicant enrollment and generation out of this slice until [the dependency](https://github.com/Ejupi-Labs/kareero-harness/issues/59) supplies the accepted native contract.
2. **Review one public observation.** After a deliberate lookup, return an exact, bounded review for the current goal. Validate the public HTTPS destination, each allowed redirect and the actual connection. Attribute exact organization provenance and safely project evidence as text. Bind any channel to the explicit saved invitation. Keep the candidate local and non-durable until Follow. Refuse uncertain attribution and offer a deliberate source correction.
3. **Record and recover Follow.** In an authorized native transaction, resolve identity, uniqueness and the original operation, then atomically save the company, association, initial observation and successful outcome where needed. A competing or repeated Follow returns the existing outcome without rewriting reason or evidence. Offer exact passive Check of uncertain saves with separate Saved, positive absence and held results. Revalidate before any eligible retry. Across process restart, reopen committed associations from the intact scope independently of transient review state.
4. **Read and update a saved record.** Read rows, instructions and historical revisions through the same bounded local native ownership. Check the source only on explicit action. Verify same-company proof and the association's expected observation and Check disposition before admitting a new value. Exercise both admission orders independently. Preserve prior evidence when changed, unchanged, inaccessible or differently attributed. Re-check actual selection at result release and at any commit. Preserve all unrelated records.
5. **Mount a single ordinary shelf.** Put **Followed companies** in the saved-goal workspace and preserve its identity across return from the same Agent session. Use one renderer adapter, real text labels and native association identities. Explicit navigation may move focus to the opened heading. Settlement respects subsequent focus, selection and position.
6. **Verify and recover.** Use counted fixtures and storage effects from the [verification guide](quickstart.md) and [acceptance matrix](acceptance-matrix.md). Separate proof of the actual native connector policy from ordinary packaged behavior if the latter uses transport substitution. Bind package, process, platform and source for ordinary evidence. Exercise legacy/fresh storage, actual journal admission and durable finalization, interrupted transactions and rollback behavior. Prove cold original ownership and hold changed or unproved custody before effect. Require the exact authorized ownership and custody on every enabled platform.

## Project Structure

### Documentation

`spec.md`, `plan.md`, `research.md`, `data-model.md`, `contracts/followed-company.md`, `quickstart.md`, `acceptance-matrix.md`, `tasks.md` and `checklists/`.

### Source code

| Repository path | Implementation intent |
| --- | --- |
| `src-tauri/src/followed_companies.rs` and `src-tauri/src/followed_companies/` | Proposed native command boundary, scope/identity checks, local persistence, evidence projection and focused controls. Use the existing storage and HTML/transport primitives only where their behavior matches the contract. |
| `src-tauri/src/lib.rs`, `src-tauri/src/goals.rs`, `src-tauri/src/store_file.rs` | Existing native wiring and scope/custody precedents. Preserve existing goal behavior and add a passive exact-goal validation seam if the existing path can initialize or alter a store. |
| `src-tauri/permissions/followed-companies.toml`, `src-tauri/capabilities/main.json` | Proposed narrow local-window grants, with compiled denials for remote, unapproved and wrong-scope callers. Preserve unrelated grants. |
| `src/followed-companies.ts`, `src/native-followed-companies.ts`, `src/main.ts` | Proposed shared shelf and typed adapter in the actual saved goal route. Keep the established Agent return and vacancy mounts. |
| `src/followed-companies.test.ts`, `src-tauri/src/followed_companies/tests.rs` | Proposed renderer, native and controlled-source cases. Assert stable association identity, exact scope and effects, including no passive transport. |

## Design Recheck

The proposal preserves the existing app shape and separates the write transaction from source transport. Existing goal, posting, application and permissions behavior retains its original routes. Native qualification of real workspace ownership remains an implementation proof gate, with no recognition based on renderer state, name, legacy bytes or OS account alone. The written package has independent review gates before code and candidate evidence gates before merge or release. See the [native contract](contracts/followed-company.md) and [implementation tasks](tasks.md).
