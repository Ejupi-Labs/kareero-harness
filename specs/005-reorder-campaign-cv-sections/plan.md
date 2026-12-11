# Implementation Plan — Reorder and resume a campaign CV draft

**Branch** `reorder-campaign-cv-sections` | **Date** 2026-12-11 | **Spec** [Feature specification](spec.md)

## Summary

Extend the shared campaign materials editor to retain a single scoped CV draft sequence. Reuse its native ordered source input and exact DOCX custody. Add an atomic compare-and-append for order saves, passive recovery from the editor and retained goal history, and a current-revision check at the explicit file Save claim.

## Technical Context

Reuse the TypeScript desktop renderer, local Tauri IPC, Rust campaign eligibility and SQLite materials store. Both existing UI routes come through the native campaign packet picker and share the materials mount. Goal, typed campaign or retained Panta context, eligible assessment, official publication observation and selected revision come from the existing native scope. Reuse current content limits, DOCX template and fact verification. No connector, model transport or separate storage service is needed. The [baseline investigation](research.md) identifies source paths and project precedents.

### Save and recovery

1. **Open and recover a sequence.** Takeover verifies current evidence using the guarded read in step 3 and records one root per exact scope. Use the same materials write transaction to establish root membership that a generic file claim checks. Preserve the historical review metadata. Both editors passively read the current draft. Goal history offers **Recover CV save** on the exact retained root or revision. Native code resolves full retained scope from that anchor and permits passive Check even after current eligibility is lost. Legacy history, replay and file Check expose their existing immutable review and file fields. Keep live draft membership, head and order operations in the separate scoped commands. Use distinct caller admission and material operation IDs.
2. **Stage and continue order.** Persist the exact scoped request UUID, expected parent, intended order and payload digest before attempting append. Exact stage replay is idempotent. A lost stage reply can be recovered after durable admission. A process exit before admission can leave no operation to find for that request and cannot have appended it. **Check this save** is passive. The eligible editor exposes **Continue this save** only after a positive pending observation under current preconditions. Keyboard activation sends the original request once and native code rechecks it. Unavailable or unobserved keeps the intended order and Check reachable. A newer parent requires comparison and explicit reapply with a new request.
3. **Hold the adopted source through both writes.** Use this order for fresh draft append and file marker: campaign or Panta eligibility and official observation snapshot, adopted vacancy read snapshot, stable facts, then the materials immediate transaction. Open a validated, initialized vacancy store without create or schema initialization. Use one deferred SQLite transaction with an actual SELECT of the exact adopted row in the existing rollback-journal store. Recompute the same selection revision from that row and the verified goal data, and compare the official identity, verification ID and digests against the held eligibility observation. Keep its shared read lock alive through the materials commit. The adopted vacancy writer cannot commit a replacement across that read lock. Reuse the held row for choice projection and materialization. A newer row verified before the protected read starts gives stale evidence. A busy or unreadable source leaves the result unavailable. Avoid a vacancy immediate reservation under the campaign read because Panta writers can hold a vacancy reservation through a campaign commit. Read relevant facts through the existing stable snapshot. Resolve narrative evidence and construct any candidate DOCX before opening the materials write. Keep protected callbacks bounded and local.
4. **Compare and settle.** Check exact retained receipts before entering the fresh write path. If current evidence fails while another writer may have settled the same operation, recheck its exact retained outcome before reporting a fresh refusal. Reread the admission, head and immutable parent on the held materials connection. A fresh request compares its payload and current parent first. Record a current unchanged order as a terminal unchanged receipt pointing to the existing revision, with no new review, revision or file. Otherwise append the successor review, order, exact DOCX and receipt atomically with the head. Restore uses a fresh material operation, including when its content digest matches an ancestor. A live materials rollback journal may temporarily make another process unavailable before it reads the head. Keep that status distinct from a settled stale parent. Preserve the existing journal guard and reuse the held materials connection inside its transaction.
5. **Claim the explicit file.** Bind current-draft presentation and file Save to exact retained scope, draft, revision and review. Use the adopted-source fence in step 3. Inside the same immediate transaction as the file marker, reread native draft membership and current revision. If takeover binds a previously presented legacy review first, the generic operation-only claim refuses. If reorder wins first, an obsolete draft-bound claim refuses. If a valid file marker wins either race, its frozen import and readback retain the original review origin and remain historical. Close the materials transaction before the separate `DocumentStore` write and keep the existing scope and stable facts protection through import. A late file result never changes the active export. Retain unchanged legacy access to already committed, exact file receipts.
6. **Upgrade and recover.** Keep passive reads and validate known schemas. Apply the additive v1-to-v2 upgrade in one materials transaction on an authorized write, preserving `material_reviews`. Exercise a caught pre-commit rollback and separately interrupt a child during the actual migration. The existing opener reports unavailable with an unresolved journal. Preserve the quiescent original database and sidecar. The only proposed recovery route in this slice is the isolated, synthetic, verified-copy SQLite rollback rehearsal in the [verification guide](quickstart.md#offline-interrupted-upgrade-rehearsal). Hold real or unverified recovery at the last proven stage and retain both artifacts. The prior executable refuses clean v2. Use a compatible build to preserve newer revisions and avoid destructive downgrade.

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
| `src-tauri/src/vacancy_store.rs`, `src-tauri/src/assessment_store.rs` and `src-tauri/src/campaign_document_packet.rs` | Use a held rollback-mode adopted-vacancy read with the existing evidence projection. Keep the existing campaign, Panta and other caller contracts. |
| `src-tauri/src/campaign_materials/draft_order.rs` and `src-tauri/src/campaign_materials/draft_order_tests.rs` | Proposed focused modules for record validation, schema, transactions and native controls. Keep the base campaign test writer available for the separate retained-CV rendering qualification. |
| `src-tauri/src/campaign_materials_commands.rs`, `src-tauri/src/lib.rs` and `src-tauri/permissions/campaign-reviewed-materials.toml` | Add bounded desktop commands using the existing app profile and capability. Review and test exact permission registration. |
| `src/campaign-reviewed-material.ts`, `src/native-campaign-reviewed-material.ts` and `src/goal-material-history.ts` | Add ordering, scoped Check and separate continuation to the shared editor. Expose goal-history recovery through an exact retained review anchor. Validate native response identity and preserve focus ownership and the existing letter path. |
| `src/native-campaign-document-packet.ts` and existing shortlist/agent-session test entry points | Reuse both routes into the shared mount and verify exact scope. Preserve the existing packet and application controls. |

## Complexity Tracking

Revision and receipt metadata stay in the existing materials store. Existing document custody stays authoritative for file versions. An independent rendering driver and frozen visual expectations remain separate from this change.
