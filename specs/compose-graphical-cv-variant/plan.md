# Implementation Plan: Compose a graphical CV variant

**Branch** `compose-graphical-cv-variant` · **Baseline** `8395d16f326e7d223cb11c0d36bd8a2b66127c72` · **Spec** [Graphical CV](spec.md)

## Summary

Add a CV-only Appearance branch to the shared retained editor. Use one versioned A4 profile with a full-width identity region and two adjustable adjacent body columns and a native document-scoped photo admission. Extend immutable generated export and exact saved-page inspection through typed adapters. Keep Plain on the existing writer and existing application authority paths. The verified deliverable is an editable DOCX. PDF and page rasters are local inspection evidence for those exact bytes.

## Technical Context

- **Runtime** — TypeScript desktop renderer, Rust/Tauri local IPC, the existing reviewed material and document stores, and native JSON/SQLite custody. Reuse locked repository dependencies and qualify the specific local conversion and decoding stack.
- **Initial geometry** — A4, 72 pt margins, a full-width identity region, two adjacent editable columns with a bounded gutter and widths, named section starts and page-major column traversal. Use one system-resolved font family request and a single optional inline photo with whole fit or reversible crop. The [contract](contracts/graphical-cv-export.md#layout-profile-and-type) specifies the proposed versioned values.
- **Evidence** — Rust custody and inspection-admission checks, mounted TypeScript interactions, independently frozen document/geometry witnesses, and exact installed runs. The guide defines the [evidence layers and coverage](quickstart.md).
- **Platforms** — Target the supported desktop where the required native chooser and authorized local render/decoder are qualified together. Pin the first ordinary Linux ARM64 witness and qualify every additional claimed build/platform independently. Windows T012 belongs to its existing rendering qualification and supplies no automatic equivalence. Do not extrapolate to other platform or architecture combinations.
- **Scope** — One retained CV per composition, one graphical profile revision, one photo per document and no service or document exchange. No graphical letters or alternative deliverable format.

## Constitution Check

| Principle | Design and gate |
| --- | --- |
| One verified behavior | A single graphical branch leaves the plain milestone independently verifiable. The acceptance criteria are mapped to ordered tasks and an installed replay. |
| Local ownership and explicit authority | Native chooser, asset, Save and inspection boundaries control the reviewed bytes. Separate staging, observed success, refusal and pending/recovery behavior. No local action grants exchange or sends. |
| Platform claims tied to evidence | Record the artifact and installed process, provider, decoder, font mappings, effective geometry and actor. Gate unsupported or unmeasured cases as such. |
| Independent acceptance | Freeze this written revision before code. Require distinct combined implementation-lead, Design, Architecture and QA returns, including Brand review of the proposed asset and font scope as applicable. Tie results to current assembled source and bytes, and reacquire changed evidence. Keep release approval separate. |
| Names by purpose | Describe the appearance, photo, custody and inspection responsibilities in product and test names. |

## Project Structure

### Documentation

[Specification](spec.md), [baseline research](research.md), [data model](data-model.md), [native contract](contracts/graphical-cv-export.md), [acceptance checklist](checklists/requirements.md), [implementation tasks](tasks.md) and [independent verification](quickstart.md).

### Source seams

| Existing seam | Proposed responsibility |
| --- | --- |
| [Shared material view](../../src/campaign-reviewed-material.ts), [native adapter](../../src/native-campaign-reviewed-material.ts), [History](../../src/goal-material-history.ts), and accepted CV editor | Mount the Appearance branch in the same CV scope. Reuse exact edit, pending/resume and logical focus behavior. Add delayed preview ticketing, source-checked essential occurrence coverage, mixed typed History and measured narrow keyboard visibility. Keep the existing goal history as saved-document entry. |
| [Native file chooser](../../src-tauri/src/career_document_picker.rs) and [command registration](../../src-tauri/src/lib.rs) | Reuse the main-window chooser custody pattern through a photo-specific command and decoder with header, orientation, metadata, input, work and memory limits. Extend only the applicable permission. |
| [Native materials](../../src-tauri/src/campaign_materials.rs), [materials IPC](../../src-tauri/src/campaign_materials_commands.rs), [document store](../../src-tauri/src/career_documents.rs), and accepted CV Save lineage | Add separate typed review, pre-marker source and asset verification, separate deliberate Save, globally unique cross-family operation, exact file claim, positive original completion or held Check, and frozen variant origin dispatch. Keep current authorization checks and stable source reads through claim. |
| [DOCX writer](../../src-tauri/src/packet_export.rs) and accepted inspection provider/entry adapters | Add the bounded graphical format branch without routing old callers through it. Validate the flattened image and approved column grammar on exact graphical admission. Passive History and Check never start conversion. Deliberate Start and Retry use the exact retained input and attempt/predecessor. Keep original plain inspection grammar and serialization. |
| [Mounted material tests](../../src/campaign-reviewed-material.test.ts), [mounted native adapter tests](../../src/native-campaign-reviewed-material.test.ts), and native tests in the owners above | Cover same-goal foreign scope, blocked photo, serialized Save, legacy bytes, typed recovery and keyboard return. Keep candidate evidence independent of fixture and product writers. |

## Implementation Sequence

1. Bind the approved editor and inspection prerequisites on current main. Freeze legacy packets and material bytes, raw ledgers, fixture source, rules and planned negative controls. Confirm the versioned format bounds before choosing a decoder or admitting graphical bytes.
2. Join the shared CV editor and end-to-end graphical review/Save with Photo off. Preserve plain compatibility, allow adjacent columns, width and start changes without semantic reordering, and qualify native mixed History and positive legacy origin before adding image admission.
3. Add native chooser and durable scoped asset capture, oriented whole-fit and crop states, fractional pixel and EMU rounding, bounded cancellable preview, confirmation, healthy removal, Fit-active cold restore and deliberate recovery. Freeze the reviewed composition, regenerate only on fresh review, and import exact reviewed bytes. Exercise concurrent or repeated Save, source change and asset loss on both sides of the file marker.
4. Extend saved-page admission for the new format, connect receipt and History and preserve passive Check/Retry ownership. Validate attempt, exact page identity including equal-byte siblings, occupied geometry, font runs, ordered extraction and required role coverage before enabling the inspection decision. Report image and layout defects on the actual page.
5. Run native, mounted and exact installed gates in [task order](tasks.md). Bind test merge and artifacts. Carry forward only independently measured evidence that still applies.

## Dependency and Risk Disposition

- [Retained CV rendering](https://github.com/Ejupi-Labs/kareero-harness/issues/37) supplies the frozen plain and clipping methodology, qualified renderer/decoder, fonts and process observations. The graphical dimensions, placement, image, layout negatives and exact installed behavior receive separate evidence. A plain pass does not settle graphical or Windows results.
- [CV order and Save](https://github.com/Ejupi-Labs/kareero-harness/issues/38) supplies typed editor lineage, settled historical Save and both ordinary entry paths. Require accepted integration, including the actual retained Panta direct entry, before counting entry parity or shipping this feature. A synthetic Campaign alias supplies no positive retained Panta evidence.
- [Saved-CV inspection](https://github.com/Ejupi-Labs/kareero-harness/issues/44) supplies exact page, concern, decision and cold recovery behavior. Provider and runtime enrollment, receipt and History integration, compiled capability, conversion and its installed T007 remain owned by that lane. This feature adds a separately reviewed bounded graphical admission. Existing plain admission and prior evidence retain their own scope.
- Confirm the bounded adjacent-column grammar, distinct photo modes, decode budget and graphical format/effective provider limits in written review. Prove ordinary editability, true column flow, actual print geometry and per-range font identity on each accepted stack. Any future font distribution or applicant use of application art requires a separate rights decision. The proposed system-resolved fonts and synthetic shapes need no new asset distribution.

## Deliver the comparison before graphical file custody

Build on the shared editor with both sourced wording and order recovery present. First exercise the current Plain controls and freeze the comparison cases independently of the compositor. Keep the new [in-memory read](contracts/compare-retained-cv-layouts.md) separate from the path that records a presented review. Use the current live source and retained material gates. Connect a bounded native writer, typed local service and one temporary editor panel. The estimated screen layout and actual immutable DOCX are different observations. Verify both. Preserve the existing saved-file and inspection adapters. No migration or dependency is required for this step.

## Review, save and find a separate two-column file

Use the [Photo-off contract](contracts/save-two-column-cv.md). Share the current, validated composition within the native source and commit guards. Separate deliberate review and one original file claim from the passive layout command. Reuse the exact Generated destination and file reader. Add a transactional Materials catalogue with cross-family exclusion. Keep typed graphical history distinct from the ordinary material list and saved Plain receipt. Integrate the same controls in the retained editor for both entry paths, then check the saved file in local documents and mixed History. Treat the legacy file, current editor and earlier History view as independent subjects.

## Integrate the optional photo with a retained graphical file

Keep document selection and capture native. Use a reusable Rust image library, a single main-window selection owner and scoped immutable pixels. Version the Materials extension and graphical review explicitly. Keep the existing guarded file claim, verification of original bytes and view retirement. The [photo contract](contracts/retained-cv-photo.md) defines admission, recovery and legacy behavior. Render a local stage and confirmation beside the current comparison. Preserve a clear route back to the same placement and document without external calls.

## Read the saved file from History

Reuse the existing graphical command with a separate read-only request for the exact saved version. Recheck the generated file through both stores, compare the decoded occurrences and derive a bounded preview only from verified embedded pixels. Keep the existing request and response shapes for other operations. Connect the passive reader to one current History detail. The [file contract](contracts/read-saved-file.md) separates this comparison from physical pages and a human decision.
