# Implementation Plan — Reorder and resume a campaign CV draft

**Branch** `reorder-campaign-cv-sections` | **Date** 2026-12-11 | **Spec** [Feature specification](spec.md)

## Summary

Extend the shared campaign materials editor to retain a single scoped CV draft sequence. Reuse its native ordered source input and exact DOCX custody. Add an atomic compare-and-append for order saves, passive recovery of a submitted save and a current-revision check at the explicit file Save claim.

## Technical Context

Reuse the TypeScript desktop renderer, local Tauri IPC, Rust campaign eligibility and SQLite materials store. Both existing UI routes come through the native campaign packet picker and share the materials mount. Goal, typed campaign or retained Panta context, eligible assessment, official publication observation and selected revision come from the existing native scope. Reuse current content limits, DOCX template and fact verification. No connector, model transport or separate storage service is needed. The [baseline investigation](research.md) identifies source paths and project precedents.

### Save and recovery

1. **Open an editing sequence.** The current-draft reader is passive. Takeover of a selected retained CV is an explicit native operation. It verifies source eligibility and facts, records the root and initializes its author and time from the editing event. Use one active sequence per exact scope. A competing attempt to create another root must preserve the existing one. The historical review keeps its original metadata.
2. **Stage and commit order.** Keep moves and local undo in the view. On Save, persist an exact scoped admission with the caller request UUID, expected parent, requested order and payload digest before attempting the append. Stage replay is idempotent for the same binding. After the stage commits, a fresh process can recover the admission by exact draft scope, including on a lost stage reply. A process exit before stage persistence can leave only the last saved revision, and that request could not have appended a successor. An explicit same-request continuation of an observed admission uses current preconditions. Check remains read-only. Absence or an unavailable read leaves the current view unresolved.
3. **Compare and append.** Decode the complete scope and the requested permutation. Return an exact recorded replay before evaluating the current parent or current source. For fresh work, reuse the lock order of campaign eligibility, stable facts and materials. Resolve evidence and construct the candidate DOCX under the campaign and facts guards before taking the materials write lock. While retaining those guards, use the immediate materials transaction to reread the admission and head, reject mismatched replay and stale parent distinctly, check the candidate against the exact parent groups, and append the successor review, order, bytes and receipt with the head update. Preserve a committed receipt and keep uncertain I/O separate from a recorded refusal. Reuse native paragraph generation so title and narrative stay in place and the approved fact groups are emitted in precisely the new order.
4. **Save a file explicitly.** Preserve the existing separate `DocumentStore` import. Check the current lineage revision in the same materials transaction as its durable Save marker, before importing exact immutable bytes. If reorder commits first, the obsolete current-draft Save is refused. If the file claim commits first, that exact frozen version may complete as historical after a later reorder. Bind readback to its specific operation, prevent a stale display from becoming the current export and preserve packet and approval identities. An exact completed file receipt remains readable. Keep scope and facts protected through the existing import, with the materials transaction closed before opening the document-store write.
5. **Upgrade and recover.** Readers positively validate the known materials schemas. Perform an additive v1-to-v2 upgrade inside one immediate transaction at an authorized write, preserving `material_reviews` and its historical data. Retain the file binding and journal guards. With an unexpected rollback journal or malformed/incomplete schema, hold mutations and preserve the store and sidecar for compatible recovery. Test rollback on an injected pre-commit failure. Treat forced process interruption as a readback/recovery case and verify the data on a compatible build or an approved recovery copy. The prior executable refuses v2. Recovery preserves newer revisions in the v2 store and avoids a destructive downgrade.

## Constitution Check

- **I** The scoped behavior is source-preserving order, recovery and custody through the existing campaign editor. Requirements precede implementation.
- **II** Native code owns permissions, exact writes and passive readback. The editor uses the local profile and verified scope. Use synthetic data for verification.
- **III** Name the installed platform, candidate, package and evidence scope actually used. This slice reads DOCX text order and byte identity. Windows visual-page qualification is tracked independently.
- **IV** Obtain independent approval of this exact specification and a fresh implementation assignment before code. Bind the later combined review, applicable hosted evidence, installed UX and independent QA verdict to the exact candidate. Architecture reviews migration, scope and recovery.
- **V** Name source modules, test cases and artifacts by behavior.

## Project Structure

### Documentation

[Specification](spec.md), [baseline decisions](research.md), [data model](data-model.md), [native contract](contracts/campaign-cv-draft.md), [verification guide](quickstart.md), [tasks](tasks.md) and [review checklist](checklists/draft-recovery.md).

### Source Code

| Existing area | Implementation intent |
| --- | --- |
| `src-tauri/src/campaign_materials.rs` | Retain eligibility, source, DOCX and file custody authority. Add scoped draft operation and compatibility seams here. |
| `src-tauri/src/campaign_materials/draft_order.rs` and `src-tauri/src/campaign_materials/draft_order_tests.rs` | Proposed focused modules for record validation, schema, transactions and native controls. Keep the base campaign test writer available for the separate retained-CV rendering qualification. |
| `src-tauri/src/campaign_materials_commands.rs`, `src-tauri/src/lib.rs` and `src-tauri/permissions/campaign-reviewed-materials.toml` | Add bounded desktop commands using the existing app profile and capability. Review and test exact permission registration. |
| `src/campaign-reviewed-material.ts` and `src/native-campaign-reviewed-material.ts` | Add ordering, revision, conflict and recovery to the shared editor. Validate native response identity, ignore late results outside their origin and keep the existing letter path. |
| `src/native-campaign-document-packet.ts` and existing shortlist/agent-session test entry points | Reuse both routes into the shared mount and verify exact scope. Preserve the existing packet and application controls. |

## Complexity Tracking

Revision and receipt metadata stay in the existing materials store. Existing document custody stays authoritative for file versions. An independent rendering driver and frozen visual expectations remain separate from this change.
