# Verification — Campaign CV ordering and recovery

Obtain independent specification approval and an implementation candidate first. Run the normal locked build and use a disposable profile with synthetic sources. Record source SHA, integration tree, package digest, installed platform, app process identities and test or evidence references. Keep current-draft Save and explicit file Save events identifiable.

## Focused entry points

From the repository root, run the current regression suites and the candidate's new module once it exists.

```sh
npm ci
npm run check
npm test -- src/campaign-reviewed-material.test.ts src/native-campaign-reviewed-material.test.ts src/native-campaign-document-packet.test.ts src/campaign-document-packet.test.ts src/campaign-packet-row.test.ts src/agent-session.test.ts
cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero --lib campaign_materials::tests
cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero --lib campaign_materials::draft_order_tests
cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero --lib campaign::tests::generated_material_is_found_after_the_writer_process_exits -- --exact
cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero --test renderer_command_permissions
```

The draft-order module is a planned candidate path. The existing campaign cold reader is a regression. Keep the rendering qualification's opt-in fixture outputs out of the editor tests. Verify the bundled native command allowlist and applicable workspace checks on the final candidate.

## Installed and native observations

1. **One draft through two routes.** Prepare an eligible synthetic adopted vacancy, a retained CV review, two confirmed facts with distinct labels and at least one multiline contribution, and a separately saved letter. Keep baseline CV, letter, packet and consent identities. Open via the shortlist using the keyboard. Inspect author, revision, saved time, source labels and action names. Move both ways, check the end controls and focus after movement, and undo back to the saved order. That undo clears the unsaved state and produces no write.
2. **Saved order and exact file.** Move one whole group and Save. Observe progress and acknowledgement. Use the existing explicit file Save for the current export. Read the resulting verified member through native custody, measure its version, length and SHA-256, decode `word/document.xml` in order and compare paragraph text to the immutable review's recorded source sequence. Check title and narrative position and multiline adjacency. Confirm the previous CV, separate letter, packet and consent bindings. Close normally and reopen in a distinct process from the other route. Restore the previous order and confirm a new revision. Repeat the two entry routes in reverse.
3. **Concurrency and recovery.** Use at least three distinguishable groups and start two writers with different changed orders at the same parent. Synchronize their writes. Record the single successor and the losing pending order. Compare and explicitly reapply against the new head. Check same-ID same-payload replay and same-ID changed-payload refusal. Withhold an acknowledged commit reply, exit and resume from a fresh process. **Check this save** identifies the same operation and receipt without writes or regeneration. Exercise a lost stage reply, restart before and after the admission commits, an unobserved or unavailable check, and a late response in another active draft. Confirm the local operation journal and write counts.
4. **Scope and file races.** Include two same-title vacancies in one goal, one vacancy in another goal, and a mismatched typed scope. Check passive reads, writes and recovery across these boundaries. Independently change a selected fact, narrative evidence when present, and the publication or selection binding. Check current-operation refusal and unchanged historical readback. Race order Save with explicit file Save in both commit orders. A stale claim must refuse and an earlier valid claim may resolve its historical file without displacing the newer export. Attempt a generic operation-only present or Save on a draft-linked review without its current binding. Verify refusal and retain exact historical check. Confirm zero model calls, packet or consent mutations and external sends in all scenarios.
5. **Compatibility and interruption.** Seed v1 reviewed, saved and pending records. Measure old serialized payloads and DOCX digests. Verify passive read without upgrade, injected pre-commit rollback and compatible read after upgrade. Exercise process interruption with the real storage guard, preserve any unresolved journal, and use the documented compatible recovery route on copies. Verify the previous executable refuses v2 without changes, and that explicit root selection works with current scope. Record the relevant version, row matches and recovery disposition.

Use full-page and rendering evidence only under the separate [retained CV rendering qualification](https://github.com/Ejupi-Labs/kareero-harness/issues/37). Record the real installed platform and run conditions for the keyboard and cold-process observations.
