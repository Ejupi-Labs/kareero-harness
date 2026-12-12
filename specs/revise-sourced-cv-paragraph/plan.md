# Implementation Plan: Revise one sourced paragraph in a saved campaign CV

**Branch** `revise-sourced-cv-paragraph`
**Specification** [Feature specification](spec.md)

## Summary

Extend the saved native CV draft used by the direct shortlist and Agent. Add a person-authored plain-text delta for one exact factual paragraph using the existing immutable revision and separate file custody boundary. Keep historical order-only revisions and Generated receipts readable.

## Technical context and constitution check

Use the landed shared CV editor as the implementation baseline. The existing Rust/Tauri native draft and file boundary and TypeScript Materials editor are the implementation surfaces. Use app-local Materials review/revision state and immutable Documents imports. This adds no dependency, service or network path. Test native transaction and paragraph behavior through isolated controlled fixtures, then separately bind ordinary supported desktop evidence to the exact package and platform. Independently review this written contract before editing product code. Both implementation leads and independent QA review the exact combined candidate.

## Structure

- `src-tauri/src/campaign_materials.rs` validates original Materials and Generated origin. The shared editor's `src-tauri/src/campaign_materials/draft_order.rs` owns the native immutable review, expected parent, exact operation and file claim.
- `src-tauri/src/campaign_materials_commands.rs` and `src/native-campaign-reviewed-material.ts` bind the native interaction.
- `src/campaign-reviewed-material.ts` verifies retained content and exact receipt. `src/campaign-cv-draft-editor.ts` mounts the shared editor, and `src/goal-material-history.ts` owns exact History return. Keep both typed routes through `src/campaign-packet-picker.ts`.
- Where a new native command is needed, update `src-tauri/src/lib.rs`, `src-tauri/permissions/campaign-reviewed-materials.toml`, `src-tauri/capabilities/main.json` and `src-tauri/tests/renderer_command_permissions.rs` together under the same serial owner as concurrent Materials and enrollment work.

## Design and verification

1. Rejoin the saved typed draft and immutable source at the native boundary. Model one versioned delta against an exact native paragraph and preserve old lookups. See [research](research.md), [data model](data-model.md) and [native contract](contracts/sourced-cv-wording.md).
2. Bind the versioned authored state, rooted occurrence, source proof, effective order and wording and frozen DOCX content digest to the new native review and expected-parent revision. Verify forged overlays, wrong source grafts and substituted effective output. Test current, stale and genuinely competing wording and order intents, and separate latest-head entry from earlier exact passive recovery before any import.
3. Mount keyboard edit, source comparison and accuracy confirmation. Preserve the existing file authority and History. Verify the compiled command and permission boundary.
4. Bind one original file executor across the durable-claim/import split. Test the generic Save guard for every applicable schema and the native hold for new packet and approval use by provenance. Bind exact Generated file contents, source preservation and ordinary bidirectional cold entry to the reviewed candidate with the [acceptance walkthrough](quickstart.md).
