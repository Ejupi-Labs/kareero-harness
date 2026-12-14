# Saved CV section drag baseline

The native fixture creates two disposable saved plain CVs. Each uses an actual adopted vacancy, four confirmed sources, a selected narrative and a separately generated letter. The letter uses just the training section. The fixture leaves the saved CV at its root revision. A and B share their first line. Their receiving and dispatch passages give the editor distinct source cues. The repeated count sentence occupies different positions in each block. Source positions in the ledger are zero-based.

From the repository root, use an empty private capture directory. The test creates a fresh profile for each route. The comparison reads the original CV and letter bytes and prints every decoded DOCX paragraph, each source occurrence and the expected later cold order.

```sh
capture=$(mktemp -d)
KAREERO_SECTION_DRAG_FIXTURE_OUTPUT="$capture" cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero --lib campaign_materials::draft_order::tests::section_drag_baseline::saved_campaign_and_retained_panta_fixtures_bind_each_section_narrative_and_generated_file -- --exact
python3 src-tauri/tests/fixtures/cv-section-drag/compare_saved_files.py "$capture"
```

| Scope | First installed entry | Cold return after deliberate Save | Expected order |
| --- | --- | --- | --- |
| Adopted Campaign vacancy | Goal Campaign shortlist → Prepare application | Same goal’s Agent → Review campaign documents → Open saved CV draft | B C D A |
| Retained Panta vacancy | Goal Agent → Review campaign documents | Same goal’s Campaign shortlist → Prepare application → Open saved CV draft | D A B C |

Match the goal, typed context, assessment, selected vacancy and observation revision, draft ID, root and exact successor at each return. Use independent copies of the fixture for each comparison. Fresh editing requires current native evidence. Before comparing an earlier inspection, obtain a receipt for **that route’s original CV file version and generated origin** on an inspection-capable candidate.

Use the 960 × 480 and 960 × 700 logical window targets in the fixture. Record actual content viewport, device scale, zoom, source grip and bottom-gap bounds, and scroll extent. Confirm that at the short viewport the initial source and bottom gap cannot both be seen. Measure the installed geometry and input chronology separately for both heights.

The plain fixture uses original wording and four included sources. The JSON also specifies the particular edit to A’s second repeated occurrence and the fifth original for an omission-capable candidate. Those variants require their own prior saved changes and native receipts. Installed pointer, keyboard, scrolling, focus, deliberate order Save and cold UI entry each require a later observed run.
