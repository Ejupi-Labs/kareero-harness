# Inventory: career campaign and documents

Baseline: Kareero desktop main `b90dac44796d1f7a67fc56b5aca34a0032d36c43`. This is a source inventory, not a claim that unlisted workflows have been verified at runtime. Personal source materials were not opened for this inventory.

| Area | Present in Kareero | Gap for this behavior |
| --- | --- | --- |
| Goals | `src/local-goals.ts`, `src/main.ts` save and page through goals; `src/agent-session.ts` gives each goal its own session. | Explicit active-goal campaign organization and safe goal/source matching are not a campaign import. |
| Profile | `src/career-profile.ts`, `src/local-profile-facts.ts` review and confirm sourced project/employment facts with revision and recovery. | Selected document ingestion, candidate reconciliation, richer profile, and narrative/storytelling source roles are not present in this flow. |
| Materials | `src/application-packet.ts`, `src/local-packets.ts`, `src-tauri/src/application_packet.rs` review facts and motivation and save versioned goal/vacancy packets. `src-tauri/src/packet_export.rs` produces CV and letter DOCX from reviewed paragraphs. | Existing packet creation is vacancy-bound and uses its own simple DOCX renderer; importing historical documents, full template support, PDF, optional photo and agent-authored CV are not established by that code. |
| Agent | `src/agent-session.ts` and `src-tauri/src/goal_agent/tools.rs` show goal-scoped work, questions and bounded tools; `prepare materials` currently seeds a draft from confirmed facts, not a fully authored CV. | Durable cross-view background progress, explicit pending-person questions and grounded generated material need a joined contract and tests. |
| Actual delivery | `src-tauri/src/goal_agent/tools.rs` derives attachment names, byte lengths and digests for a reviewed packet; the session has separately reviewed delivery/receipt states. | Historical campaign evidence and authoritative recovery/display of the exact submitted file bytes require explicit ownership and provenance. A digest or source-reported status alone is not those bytes. |
| Import/export | Existing `src-tauri/src/packet_export.rs` exports native packet versions. | No desktop campaign archive import, source-role importer or general campaign portability contract was found in the baseline paths inspected. |

## Reference behavior examined

The primary reference is the separate original Kareero WPF solution, not this Tauri desktop. Its `PRODUCT.md` describes one shared career profile with independent goal criteria, decisions, materials and authority. Its `README.md` describes reuse or creation of CV variants, a goal-specific approved narrative, background activity and retaining the actual documents used for an application. These are product direction; availability in the current Tauri main must be established separately.

The reference source has a richer categorized profile (`src/Kareero.Desktop/Core/CareerProfileCategory.cs`), a selected-DOCX extraction and review path (`Services/DocxProfileExtractor.cs`, `UI/DocxImportReviewView.cs`), goal-scoped narrative draft and approved revisions (`Core/GoalNarrative.cs`, `UI/GoalNarrativeView.cs`), CV versions and source-bound sections (`Core/CvVersion.cs`, `UI/CvWorkspaceView.cs`), local tailoring with explicit proposal adoption (`UI/CvTailoringPanel.cs`), PDF preview/export (`Services/CvDocument.cs`, `UI/CvPdfPreview.cs`) and an activity view for saved work/questions (`UI/ActivityView.cs`). This source inspection does not establish that every promised workflow is complete or available in the current product. Do not copy reference-local material, profiles or secrets.

The separate CareerOS reference is supplementary design evidence for fingerprint-bound campaign import, inert historical artifacts and source-role review (`specs/003-campaign-workspace` and `specs/002-mcp-career-workspace/contracts/reference-import.md`). Neither reference is the runtime interface of the current desktop.

## Confirm with runtime and QA

Agree the native capability and envelope for explicit source selection, supported archive/document formats and bounds, stable identities and versioned provenance, deduplication and conflict decisions, safe preview/export, exact sent-artifact custody, operation recovery and background worker lifecycle. QA supplies generalized acceptance requirements and keeps custody of personal material. See `contracts/runtime-import-export.md` for the proposed semantic boundary.
