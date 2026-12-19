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

## Recovery amendment for FR-06

1. In the [shared editor](../../src/campaign-cv-draft-editor.ts), separate a section change awaiting recovery from the row being read. Preserve the exact request across review selection, paging and return to the same draft. Use the existing [workspace](../../src/campaign-cv-draft.ts) for local intent. Validate each action again when invoked, including through a retained control.
2. Use the existing [order and recovery operations](../005-reorder-campaign-cv-sections/contracts/campaign-cv-draft.md) and [native authority](../../src-tauri/src/campaign_materials/draft_order.rs). Check correlates an operation. Read the actual saved draft and original evidence for comparison. An advisory contains no effective paragraphs. Validate a changed membership against the immutable root, including a sibling restored since the proposal. Preserve the exact order-only flow, [movement and speech](https://github.com/Ejupi-Labs/kareero-harness/issues/70), [wording ownership](https://github.com/Ejupi-Labs/kareero-harness/issues/61) and [passive exported file checks](https://github.com/Ejupi-Labs/kareero-harness/issues/44).
3. Keep the existing command set, wire shapes, storage, permissions, source checks and native transaction boundaries. A missing proof holds the affected action. Any need to broaden those boundaries requires separate written review. Verify the [recovery comparisons](quickstart.md#verify-section-save-recovery) separately in the mounted editor, native services and installed product.

### Limits of the existing reads

The [native draft reader](../../src-tauri/src/campaign_materials/draft_order.rs) supplies bounded pages in admission order and Check for an individual request. It exposes no draft-wide proof that no other request is pending. Stage checks the submitted ID and parent. Another process can admit a request between observations. A complete page chain is evidence for the observed draft only. A long history can therefore require repeated explicit page reads before a fresh membership change. Explain that cost at the affected action. Do not require this scan for ordinary order-only recovery, existing exact Checks or passive file reads. Keep cross-process exclusion unproved. A new native summary or stronger admission guard would require separate review.

## Constitution check

The scope is one offline edit to an existing plain CV. Native code owns authority, durable writes and exact receipts. No new service, network or platform dependency is required. Architecture reviews history and recovery, Product Design reviews both keyboard routes, and both implementation leads and independent QA review the assembled candidate under the [constitution](../../.specify/memory/constitution.md). Publish reviewable written requirements before implementation. Recheck exact source, companion inputs and artifacts after any material change.

## Ordinary orders and the next section change

Use the existing shared editor and workspace to distinguish the holder of a pending order from a later [verified choice](contracts/section-membership.md#after-an-ordinary-order-loses-its-parent). Recheck the separate winner and original order against verified history, including new admissions during review. A complete current membership proof may explain an added or omitted sibling for a read-only comparison. It cannot grant an order write. Preserve the [ordinary recovery path](../drag-sourced-cv-sections/contracts/section-drag.md#an-earlier-order-and-a-later-section-change), including its own exact Check, Continue, eligible Reapply and result delivery. Use no new native evidence or persistence. Hold unsupported cases and report any need for other authority separately.

Reproduce the missing Keep explanation and repeated comparison with the existing editor before changing presentation. Verify the [decision and its receipt](quickstart.md#check-what-was-kept) separately from the [spoken result](../drag-sourced-cv-sections/quickstart.md#hear-each-order-result-once). Keep these checks on the same candidate. Preserve every admission, comparison, source and membership gate.

Exercise [focus during Keep](contracts/section-membership.md#focus-during-keep) before changing the editor. Measure both the visible decision and what the person hears. Keep these changes local to presentation and preserve all current admission and custody checks.

## Present the local decision and retire its own progress

Reuse [order feedback](../../src/campaign-cv-order-feedback.ts) and its existing native counterpart for the [bounded local change](contracts/section-membership.md#hear-each-deliberate-local-change-once). Extend only the closed presentation vocabulary. Use the existing single publisher and the editor's owned focus restoration. Preserve all detailed section text and Undo semantics. An asynchronous source verification must preserve later input, selection, reading and disposal. Test the actual heading plus the short outcome by ear.

In [the shared editor](../../src/campaign-cv-draft-editor.ts), use the existing status publication handle for [the matching progress](contracts/section-membership.md#retire-the-matching-save-progress). Compare each settlement branch and teardown with a newer publication. An earlier ownership decision cannot take authority from an unrelated later action. Leave native membership persistence, the reviewed binding, request protocol and document generation unchanged.

## Keep useful context near the action

Refine the shared editor. Split the human heading and compact source discriminator from independently readable revision details. Derive deterministic labels from the same complete review, including omitted sections. Preserve full source and placement evidence for verification. Keep the existing section, Restore and Undo targets and one bounded feedback path. Apply the existing wrapping action layout to the placement decision. Use the existing visibility and selection rules for a later reader during source checks. Make no changes to evidence, persistence, platform commands or file generation.
