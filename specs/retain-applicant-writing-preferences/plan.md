# Implementation plan — Retain applicant writing preferences

**Status** Written proposal for independent review
**Baseline** `8395d16f326e7d223cb11c0d36bd8a2b66127c72`
**Feature** [Specification](spec.md)

## Approach

Keep profile-local preference state and person decisions native. Expose bounded view/save/check and scoped source inspection through the ordinary frontend, with an explicit read-only preparation snapshot at the later letter entry. Add fixture-only and ordinary installed evidence in stages. Reuse typed document and fact custody, exact prepare and recovery bindings and application-owned command boundaries. Obtain a later explicit implementation decision before connecting this feature to an accepted authored-letter implementation or an actual language-generation path.

## Baseline and source seams

| Existing seam | Planned relationship |
| --- | --- |
| [Cover letter preparation](../../src/campaign-reviewed-material.ts) and [native command adapter](../../src/native-campaign-reviewed-material.ts) | Source of normal language, input selection and visible draft patterns. Add an applicant-controlled entry to the same personal preference settings. Use a typed letter preparation boundary with exact effective snapshot, separate from vacancy-local edits. |
| [Native materials](../../src-tauri/src/campaign_materials.rs) and [command entry](../../src-tauri/src/campaign_materials_commands.rs) | Preserve current deterministic no-model path and exact original review/DOCX digests. Plan backward-compatible settled snapshot readback. Add only bounded local commands and narrow compiled permissions following [app registration](../../src-tauri/src/lib.rs). |
| [Profile fact store](../../src-tauri/src/profile_fact_store.rs) and [Career profile](../../src/career-profile.ts) | Preserve exact fact revisions and explicit confirm. A discovered fact correction uses the existing owned route. |
| [Native documents](../../src-tauri/src/career_documents.rs) and [goal History](../../src/goal-material-history.ts) | Preserve exact immutable literal source and previous version reads. Show original applied revisions without regenerating or reading current preference state as historical authority. |
| [Approved vacancy-letter specification](https://github.com/Ejupi-Labs/kareero-harness/blob/ab05d8ac5a25e416d1e5d6993b661408432530ab/specs/009-revise-vacancy-letter/spec.md) | #48 provides the later explicit person-authored comparison and guarded Save-time identity. Its vacancy-local semantics and dependency on the accepted #38 editor and Save lineage remain. |

## Constitution and evidence gates

The profile owner keeps the right to inspect, withdraw and classify reusable source, with current-language scope visible before a deliberate action. Retained bytes, explicit authority and native typed commands take precedence over inferred authorship or side effects. Keep new scope purpose-named, and run exact native, mounted, full standard checks and independent installed tests before assigning product acceptance. Deterministic evidence proves custody and controlled applicability. Validate actual language output and factual equivalence on the claimed producer; if no approved producer exists, hold that result explicitly. A provider route requires prior separate review of disclosures, permitted fields, local profile and authorized provider. No contact or transport authority enters this package.

[Research](research.md) · [Data model](data-model.md) · [Contract](contracts/writing-preference-custody.md) · [Tasks](tasks.md) · [Verification guide](quickstart.md)
