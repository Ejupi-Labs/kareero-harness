# Plan for saved CV section membership

**Baseline** `ff4febfde1b317bfef4c4fb49151dbb6748500d6` · [Specification](spec.md) · [Ordered tasks](tasks.md)

## Product and source boundaries

| Interface | Existing behavior and integration work |
| --- | --- |
| Landed shared editor | Campaign and Agent route to the reviewed material and the same plain CV editor. Extend its Fact sections, local edit state and current draft read. Keep typed scope and the existing file review surface. [Editor](../../src/campaign-cv-draft-editor.ts) · [Reviewed material](../../src/campaign-reviewed-material.ts) · [Desktop service contract](../../src/campaign-cv-draft.ts) |
| Landed native Materials | Rust/SQLite owns the root material, draft revisions and request history. `FactReference` identifies a fact and revision. `permutation` requires equal membership. `OrderIntent::Restore` addresses an earlier order. Introduce explicit versioned membership intents and enforce the included-set invariant for order edits. Preserve exact historical reads, idempotency, scope and native commit-time guards. [Draft writer](../../src-tauri/src/campaign_materials/draft_order.rs) · [Material composition](../../src-tauri/src/campaign_materials.rs) · [Existing order contract](../005-reorder-campaign-cv-sections/contracts/campaign-cv-draft.md) |
| Authored wording dependency | The separately specified paragraph-editing candidate adds root/fact/revision/occurrence and original paragraph proof, exact effective bytes, authored parent checks and draft-bound file review. Integrate with its accepted representation and retained file claims. A fresh composition from today's profile would lose these edits. Those interfaces are absent from this baseline. [Sourced paragraph editing](https://github.com/Ejupi-Labs/kareero-harness/issues/61) |
| Historical inspection dependency | The separate saved-CV inspection candidate resolves the actual immutable file, native generated origin, exact historical review and draft claim. A new membership lineage needs positive support from the inspection owner before inspection can confirm its output. Retain each earlier inspection under its original binding. [Saved CV review](https://github.com/Ejupi-Labs/kareero-harness/issues/44) |

## Delivery sequence

1. Freeze compatible legacy, order-only and authored examples. On the combined implementation base, identify the exact source anchors, current catalogue and file-claim reader before extending the format. Use a versioned membership record with the [invariants](data-model.md). Leave earlier serialized records and digests untouched.
2. Extend the native stage, save, Check and current/historical read paths. Validate the original selection, current publication, source and expected head at the existing commit boundary. Keep Materials and Documents custody in their existing order. For Restore, include the final reviewed order in the typed request and digest, verify the restored occurrence against the omitted source and the remaining sequence against the exact parent, then commit that order once. In the shared editor, compute local Undo using the unsaved list. Expose source cues on the focused actions and update the Restore preview when Move changes the proposed position.
3. Derive reviewed DOCX paragraphs from included contributions and retained overlays. Bind the resulting immutable review to membership, effective content and output digest. Keep file import explicit. Coordinate new lineage support and positive/held cases with inspection. Preserve independent packet and approval gates.
4. Bind independent comparisons to the actual combined source and artifact. Run native compatibility, renderer keyboard and ordinary installed restart/file checks separately. Use the same independent paragraph decoder on the original and both later files. Verify cold Agent with Campaign and cold Direct with retained Panta, and read the earlier approval and selected file under their own bindings. Record the platform and any unavailable evidence. The [verification guide](quickstart.md) gives the measurement inputs and expected observations.

## History amendment

The [goal catalogue](../../src-tauri/src/campaign_materials.rs) performs a full lookup for each returned row. One unresolved membership ancestry can abort the page before History receives any reviews. A later exact root lookup in the renderer cannot repair an absent page. Extend only the catalogue result under [FR-09](spec.md#requirements). Keep the [command](../../src-tauri/src/campaign_materials_commands.rs) inputs and normal review bytes unchanged.

| Boundary | Integration decision |
| --- | --- |
| Native Materials | Keep `Review` complete. Represent the two catalogue alternatives explicitly without changing normal serialization. Separate proof of a revision’s own immutable identity from a specific unresolved history dependency. Retain strict `lookup_in`, `recorded_review`, exact root, draft and file paths. Test both the Rust reader and the registered command, including original letters. |
| Renderer | In the [native adapter](../../src/native-campaign-reviewed-material.ts), discriminate raw discovery items before full-review validation or root caching. Keep exact reads strict. Route the verified unavailable identity to [goal History](../../src/goal-material-history.ts). Preserve the original identity across refreshed pages. The full-review reader must continue to reject an unavailable item. Validate pagination before projecting eligible full reviews in both initial and older [saved draft lists](../../src/campaign-reviewed-material.ts). Preserve the existing held state for a separately failed root check. |
| Integration | Review the written amendment independently before implementing its new result shape. The previously defined order, wording, recovery and file work may proceed independently. Join native result and renderer handling together, then repeat the affected checks on the same candidate. |

## Constitution check

The scope is one offline edit to an existing plain CV. Native code owns authority, durable writes and exact receipts. No new service, network or platform dependency is required. Architecture reviews history and recovery, Product Design reviews both keyboard routes, and both implementation leads and independent QA review the assembled candidate under the [constitution](../../.specify/memory/constitution.md). Publish reviewable written requirements before implementation. Recheck exact source, companion inputs and artifacts after any material change.
