# Implementation Plan — Inspect a saved campaign CV

**Branch** `inspect-saved-campaign-cv` | **Date** 2026-12-11 | **Spec** [Feature specification](spec.md)

## Summary

Reuse native saved material and file custody to resolve one immutable CV, compare it with its retained review, and render it locally only on explicit request. Store inspection evidence and decisions separately in the app-owned profile. Use one inspection view from the receipt and from **Document review history**. The [inspection contract](contracts/saved-cv-inspection.md) defines the records and boundaries, and the [acceptance procedures](acceptance.md) define how to verify them.

## Technical Context

| Area | Plan |
| --- | --- |
| Desktop stack | Existing TypeScript desktop view and Rust/Tauri native services, using the repository's locked dependencies and main-window command permissions. |
| Custody | Use guarded read-only material and document access. Verify exact scope and native file origin before reading the saved bytes for inspection. Use retained draft lineage when applicable. |
| Storage and recovery | Keep versioned attempt, page, progress and decision records within the app-owned profile and outside protected custody records. Persist evidence bindings before reporting a confirmed stage. Keep partial artifacts from advancing the confirmed state. Use atomic or recoverable commits for correlated records and guard profile boundaries and schema compatibility. |
| Conversion | Use an owned, bounded local render and independent decode, with isolated staging and an attributable fresh output. Only supported, attributable configurations can produce completion evidence. An absent, unverifiable or unsupported tool or font leaves the affected stage open. |
| Verification targets | Portable native and desktop tests reuse the existing Rust and TypeScript test paths and an isolated synthetic store. Separately verify the later installed Windows ARM64 candidate through ordinary launch and the rendering qualification prerequisites. |
| Scope and interaction | One plain generated DOCX, its exact historical review and actual page set per attempt. Local-only evidence, keyboard review, restart recovery and no external effect. No fixed latency or page-count target. Bounded timeout and resource handling preserve the last confirmed state. |

### Dependencies and source basis

- **Current native custody.** Reuse the [material review and custody contract](../career-campaign-documents/contracts/generated-campaign-materials.md#native-review-and-custody) and [runtime authority](../career-campaign-documents/contracts/runtime-import-export.md#authority-and-identity). The [material service](../../src-tauri/src/campaign_materials.rs) separates reviewed, saved and uncertain outcomes and has different paths for goal history and Save presentation. The [document store](../../src-tauri/src/career_documents.rs) resolves bytes by native version and origin under the [store guard](../../src-tauri/src/career_document_db.rs). The historical join serves exact saved readback, independently of the current-evidence checks for packet use.
- **Content and editor entry.** The current [material exporter](../../src-tauri/src/campaign_materials.rs) takes the vacancy title and ordered fact and narrative paragraphs through the [DOCX writer](../../src-tauri/src/packet_export.rs). Its template and attribution do not establish name, contact or essential section roles. Consume confirmed role evidence under the [inspection contract](contracts/saved-cv-inspection.md#content-and-coverage). Both the [shortlist](../../src/campaign-shortlist.ts) and [agent session](../../src/agent-session.ts) lead to the shared [campaign materials mount](../../src/native-campaign-document-packet.ts). Attach the receipt entry there through the [reviewed material view](../../src/campaign-reviewed-material.ts). Attach the other entry to the [exact goal history detail](../../src/goal-material-history.ts), whose existing read and focus behavior are separate from Save presentation.
- **Draft lineage.** Follow the written [campaign CV draft contract](https://github.com/Ejupi-Labs/kareero-harness/blob/1c8f234fa242d7add779f0a3762425ba2ad9a259/specs/005-reorder-campaign-cv-sections/contracts/campaign-cv-draft.md#explicit-file-custody) for typed scope, retained root and revision identity, and historical receipt. [Campaign CV editing](https://github.com/Ejupi-Labs/kareero-harness/issues/38) owns those records and mutations. Keep the existing history and receipt contracts intact. Integrate exact lineage only where the candidate exposes a verified retained binding.
- **Rendering and launch.** Use the written [retained CV rendering plan](https://github.com/Ejupi-Labs/kareero-harness/blob/38e62fb0cd179f3e83aabd4d2c87f437fa3b0f98/specs/qualify-retained-cv-rendering/plan.md#technical-context) and its [candidate acceptance](https://github.com/Ejupi-Labs/kareero-harness/blob/38e62fb0cd179f3e83aabd4d2c87f437fa3b0f98/specs/qualify-retained-cv-rendering/acceptance.md) as the identity and calibration dependencies. Confirm a candidate's own installed configuration and ordinary Windows session using [rendering qualification](https://github.com/Ejupi-Labs/kareero-harness/issues/37), [ordinary Windows launch](https://github.com/Ejupi-Labs/kareero-harness/issues/40) and the [Windows ARM64 package carrier](../release-qualification-guide/windows-arm64-package-carrier.md). The pinned draft and rendering documents are written inputs. Implementation, tool availability and installed qualification require their own evidence. Fixed calibration references stay in qualification.

### Design sequence

1. Establish read-only resolution and supported inspection-record readback, including the distinction between absent, unreadable and partial records. Keep writes behind explicit attempt, progress and decision actions.
2. Verify the saved byte source, ordered DOCX content and provenance. Start a bounded conversion only after the pre-conversion checks. Attribute output, independent decoding, actual fonts, page set and full comparison to that attempt. Keep the semantic role coverage condition separate from text equality.
3. Project verified pages and status through the shared view, with accessible per-page controls and explicit decision actions. The native boundary revalidates the evidence when accepting the decision.
4. Verify restart, operation correlation, artifact mismatch and stale-result handling. Run the independent synthetic controls and candidate review against the same combined change. Keep qualification evidence, ordinary installed evidence and file-specific decisions distinct.

## Constitution Check

- **I — One verified behavior.** Scope is inspect, decide and reopen one exact saved CV. The [specification](spec.md) and [acceptance procedures](acceptance.md) define observable outcomes before code.
- **II — Local ownership.** Native code owns local storage, rendering and correlated recovery. Passive reads preserve protected state and explicit actions write only scoped inspection data. Publish synthetic and sanitized evidence only. Architecture assesses the native boundary, compatibility, interruption and recovery.
- **III — Evidence-bound platform.** Use locked dependencies and sanctioned tooling. Record source, package, effective configuration and evidence identities. Report portable observation separately from measured Windows ARM64 installation and runtime. For applicable security evidence identify the scanner's actual scope and any supplementary command-permission, parser or file-boundary checks.
- **IV — Independent acceptance.** Independent QA must approve the exact written package before code. Include Architecture review of the native boundary and compatibility and Product Design review of the keyboard flow and wording. Record the approved package revision or immutable digest, reviewer roles, material findings and their resolution. A separate implementation dispatch for that approved package must follow approval and precede any code. Update the package and obtain exact-package review again if intended behavior changes.
- **V — Purpose names.** Name modules, test cases and evidence artifacts for saved CV inspection and the specific behavior they verify. Use identifiers and numbering for planning and traceability records only.

### Candidate and release evidence

Both implementation leads review the combined change. Architecture records compatibility and recovery. Product Design reviews the exact candidate's keyboard flow, wording and full-page experience including the clip control. Independent QA verifies approved criteria against the exact merge or release candidate and retains an attributable verdict with the evidence. Bind applicable UX, test and security evidence to the same candidate. Resolve material findings before advancement.

At merge and again before publication, recheck head, base, assembled revision, companion pin, artifact names and digests or equivalent immutable identities, and all other material inputs against the reviewed record. Hold when an input changes or its identity is uncertain. Invalidate affected verdicts and approvals, repeat affected checks and record why any evidence still applies.

Where a later product release is in scope, the project owner and product manager jointly approve the final candidate, or an authorized delegate acts within recorded authorization from both. Before publication retain the dated decision and authority, exact candidate and artifact identities, qualified platforms, verification evidence and recovery disposition. A replacement needs fresh approval. The release authority independently reads back the actual destination artifacts after publication and records identities and disposition. Keep confirmation open on discrepancy or unavailable evidence, apply the recorded recovery or hold, and retain the original approval and evidence. [Constitution](../../.specify/memory/constitution.md#iv-independent-acceptance) · [Release handoff](../../tests/release-qualification/runbook.md#decide-and-confirm-the-release)

## Project Structure

### Documentation

The [specification](spec.md), [inspection contract](contracts/saved-cv-inspection.md), [acceptance procedures](acceptance.md), [ordered tasks](tasks.md), [requirements checklist](checklists/requirements.md) and [author consistency analysis](analysis.md) accompany this plan. Keep source decisions here, record bindings in the contract and verification procedures in acceptance.

### Source Code

| Existing area | Implementation intent |
| --- | --- |
| `src-tauri/src/campaign_materials.rs`, `src-tauri/src/career_documents.rs` and `src-tauri/src/career_document_db.rs` | Reuse exact retained material, file and guarded reads in a focused native inspection module. Put attempt, evidence and decision persistence in separate versioned state. |
| `src-tauri/src/campaign_materials_commands.rs`, `src-tauri/src/lib.rs`, `src-tauri/permissions/` and `src-tauri/capabilities/main.json` | Use a bounded main-window inspection seam. Validate and correlate every action and response. Use `src-tauri/tests/renderer_command_permissions.rs` for permission coverage. |
| `src/campaign-reviewed-material.ts`, `src/native-campaign-reviewed-material.ts`, `src/goal-material-history.ts` and `src/main.ts` | Connect both entry points to the shared inspection view, keep navigation and Save separate, and verify focus and status behavior in the existing desktop tests. |
| `src-tauri/src/campaign/tests.rs`, `tests/application-delivery/` and existing desktop test suites | Reuse the existing synthetic fixture and verification patterns. Add targeted identity, evidence, decision, accessibility, restart and zero-effect controls. |

No separate service, packet changes or custody migration is required by this plan.
