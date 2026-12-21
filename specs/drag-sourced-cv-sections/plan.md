# Implementation plan for dragging a sourced CV section

**Feature** `drag-sourced-cv-sections` · [Specification](spec.md) · [Verification](quickstart.md)

## Product baseline and integration order

Campaign shortlist opens document preparation from the selected eligible vacancy. Agent's **Review campaign documents** picker opens the exact retained result. Both reach `openDraft` in [campaign-reviewed-material.ts](../../src/campaign-reviewed-material.ts) and `mountCampaignCvDraft` in the [shared editor](../../src/campaign-cv-draft-editor.ts). Each section contains the fact's paragraphs selected by ID and revision. The editor uses a later passage, source and revision, or stable section number to distinguish colliding labels. A keyboard Move swaps neighbors, records one local snapshot, announces its result and restores focus. Save order stages the complete permutation separately.

1. Extract the existing local order change into one editor mutation that takes a valid final permutation and moved reference, pushes one previous order, preserves the existing dirty comparison and offers one Undo. Keep the keyboard focus rules and verify one complete outcome for activation. Compare the candidate with the landed keyboard tests.
2. Add the grip, instruction, outlined source, single labeled marker and usable endpoint targets in the shared editor and [styles](../../src/styles.css). Retain text and ordinary controls as selection surfaces. Observe pointer capture, visible rows and the scrollable viewport. Refresh the visible gap after scrolling. At release, bind the coordinates and current geometry to the exact neighboring pair shown by the visible marker. Cancel if a last scroll or layout change puts another pair under the pointer or the marker can no longer be matched. Clean up the preview, capture, scrolling and listeners together on all terminal paths.
3. Retire the gesture on every intervening independent local order edit, even when Undo subsequently restores equal values. Validate the [gesture binding](data-model.md) at release using the established `sameValue`, `exactOperation` and `sameOrder` comparisons from [campaign-cv-draft.ts](../../src/campaign-cv-draft.ts). Reuse the edit guard and require both gap neighbors to match the visible included sequence. Preserve or recover actual focus and logical text selection across the mutation. A drop cannot invoke an order or file operation. Its final accessibility notification is independent of the edit.
4. Integrate with the **sourced wording** editor on the candidate containing that work. Its entry and return can replace the rendered editor or its head. Dispose of any old gesture and verify the included groups, rooted paragraph occurrences and saved effective text through both entry routes. The existing native [order writer](../../src-tauri/src/campaign_materials/draft_order.rs) binds the permutation to a checked parent. Its wording-capable version reapplies the verified overlay after materializing the sources. Exercise this path on the joined revision. [Sourced wording work](https://github.com/Ejupi-Labs/kareero-harness/issues/61)
5. Compare the **section membership** design at integration. In the combined editor use only the current included set, preserve a deliberately omitted source and use compatible Undo snapshots. During a separate local Restore preview only its one restored block may move. Update its visible placement and reviewed sequence, keep siblings fixed and bind that sequence to the first membership Save. An unresolved admitted Restore holds editing. After confirmation ordinary reorder resumes on the new included set. A build missing the membership implementation cannot qualify that integration. [Section membership work](https://github.com/Ejupi-Labs/kareero-harness/issues/69)
6. Exercise explicit Save and a close with its original admission still pending. Rejoin it from the opposite route in a new process. Verify passive original Check and History, original-ID Continue under a current parent, and distinct explicit reapply under a new ID after a competing head. Exercise normal confirmed reopen and separate DOCX custody through the existing [native adapter](../../src/native-campaign-reviewed-material.ts) and [goal History](../../src/goal-material-history.ts). Bind mounted, native and installed results separately to the candidate they actually exercised.

## Verify the visible gap

For T004 and T005, reserve stable clearance in the movable list. Distinguish travel through a tall section from a visible insertion boundary. Check the [visible insertion boundary](contracts/section-drag.md#visible-insertion-boundary) during preview and again at release. Verify both refused and successful placements with the [matched controls](quickstart.md#visible-gap-and-clearance-checks) before the installed comparison. Keep the gesture, focus and Undo in the existing editor.

Measure the natural label at the available width with the destination and caps. Separate the choice of a readable source cue from the viewport check. Bind the painted cue to the proposal and verify it again with the same neighbors at release. Keep all measurements local to the editor.

## Deliver a current result once

Coordinate the installed Linux build with the [shared desktop D-Bus prerequisite](https://github.com/Ejupi-Labs/kareero-harness/issues/39). Verify its single distribution library, enabled accessibility bridge and normal launch before qualifying speech. A standalone GTK signal experiment can select a viable mechanism. Only the assembled desktop with the actual CV editor can qualify the outcome. Keep dependency and package checks separate from the interaction change.

1. Reproduce the missing or repeated result on both routes. Exercise the [delivery contract](contracts/section-drag.md#one-delivery-path) before implementation. Distinguish a readable visible result, an accessibility event and words actually spoken.
2. Keep the final outcome in the [editor](../../src/campaign-cv-draft-editor.ts), where the accepted move, dirty state, prior order, request and exact receipt are known. Check both the [material workspace](../../src/campaign-reviewed-material.ts) and [shared status](../../src/main.ts). Choose the existing supported focus description, a single local notification or the ordinary web status for that action. Preserve native keyboard operation and the labelled destination. Hover and animation frames never dispatch.
3. For Linux notification use the existing GTK and Tauri runtime. Register only the [typed operation](contracts/section-drag.md#local-linux-outcome) in the [desktop host](../../src-tauri/src/lib.rs) with a dedicated allow entry for the bundled [main window](../../src-tauri/capabilities/main.json). Keep the effective grant and origin restricted to the active local main webview. Recheck the live parent on the GTK thread immediately before delivery. No new platform service, desktop permission prompt, reader settings access, generic event channel or dependency on a running reader. Unsupported platforms use web feedback without a native emitter.
4. Verify the [compiled permission controls](../../src-tauri/tests/renderer_command_permissions.rs) and actual guarded dispatch, then rerun the installed comparison. Reconcile this registration with any other reviewed main-window additions on the exact combined revision. A delivery failure leaves the visible result and editing state intact. Removing the adapter and its dedicated grant must leave ordinary web feedback and original order recovery available without data conversion.

## Technical and review boundaries

The TypeScript editor and CSS own the interaction. The only new desktop boundary is a local accessibility notification. Native Materials retains its existing order and recovery commands, permissions, stored records and serialized history. Native Documents continues to own exact generated file versions. The existing [ordering and recovery contract](../005-reorder-campaign-cv-sections/contracts/campaign-cv-draft.md) defines these boundaries.

The [product constitution](../../.specify/memory/constitution.md) requires a reviewed written behavior, bounded local authority, evidence for the actual platform and independent candidate review. Obtain written review before implementation. At integration record the combined source, tested package, operating system and exact entry points. Real desktop input, cold saved bytes, accessibility behavior and regression evidence must refer to the proposed final product revision. The [checklist](checklists/requirements.md) is for written review. The [tasks](tasks.md) remain pending.

## Recovery alongside section membership

Share the [verified decision](../omit-and-restore-cv-section/contracts/section-membership.md#after-an-ordinary-order-loses-its-parent) through the existing editor workspace. Keep its only effect within eligibility for a later section change. Preserve the original pointer and keyboard behavior, command shapes, native order authority, active receipt checks and delivery rules. Verify the joint change on the same editor source.

First reproduce repetition and silence on [the recovery sequence](quickstart.md#hear-each-order-result-once). Compare actual focused reading with each selected delivery path before changing the shared editor. Preserve the closed operation, unsupported fallback, owner checks and receipt validation. Recheck the mounted behavior and independently listen on the exact combined Linux package.

Isolate the [failed Keep](contracts/section-drag.md#failed-keep) reading in the renderer. Verify the ordinary name on subsequent visits and coordinate recovery to the same original with the membership editor. No new native input or authority is required.

## Delayed order feedback

In `src/campaign-cv-order-feedback.ts` apply [the pending result rule](contracts/section-drag.md#while-a-desktop-result-is-pending) to all accepted order outcomes. Reuse the existing observation of document displacement and touch after the action has placed focus. Keep the active gesture, keyboard handoff, receipt readers, unsupported disposition, native permission and payload unchanged. Verify with `src/campaign-cv-order-feedback.test.ts` and the [later reading checks](quickstart.md#read-before-the-desktop-replies).

## Keep an ordinary order Save in view

Use the current render, order result placement and reader lifetime in `src/campaign-cv-draft-editor.ts`. On the exact pending action, control any required scroll synchronously before establishing the existing reading checkpoint. Use the existing reveal and delivery mechanisms. Keep the confirmed status adjacent to the current result heading so that both can fit at doubled text. Preserve the original causal relationship between request, outcome and visible text. Do not broaden acceptable receipts or change the native operation or its timing. Do not weaken the later-reader guards, retry an announcement or create a second observer.

## Keep the pending Save while checking a competing revision

Use the existing ordinary Save and its reader through the internal stale parent lookup in `src/campaign-cv-draft-editor.ts`. Preserve the pending presentation through the lookup when it already owns a reading checkpoint. Keep the ordinary separate Check, Continue, recovery proof, request identifiers and current input guards intact. Use local spacing on the direct opportunity heading in `src/styles.css`. Do not change global heading, button or scrolling rules.

## Keep keyboard continuity after a changed drop

In the existing drag settlement in `src/campaign-cv-draft-editor.ts`, use the current action at release and the moved reference. Reuse the heading destination and the existing drop focus and selection restoration. Keep the one movement reporter. Do not change drag geometry, activation thresholds, the file service, native transaction or history.

## Settle an ordinary order Save around the later reader

Cover the case where the frame stays in place but the text moves. Measure the actual unrounded position around settlement and the existing scroll adjustment. Only correct a remaining fractional displacement for the same eligible control during that synchronous render. Keep the complete focus frame and neighbouring controls usable. Retain the existing fallback for changed layout, unavailable space and scroll limits. Do not defer a correction, align screenshots for acceptance or move the entire viewport by an extra pixel to compensate for lettering alone.

First add failing assertions for [focus continuity and viewport placement](quickstart.md#keep-reading-while-save-order-finishes) on both reviewed-material routes in `src/campaign-cv-order-feedback.test.ts`. Model the clipping geometry in the mounted checks and measure the actual outline in WebKit. Keep the waiting reader and the existing call counts as passing controls. Exercise the missing optional verifier separately through a direct editor mount. The ordinary reviewed-material adapter supplies it. Apply the same reading ownership rule in both configurations and retain the evidence requirements for verifying a competing head without adding a source read to an ordinary Save.

In `src/campaign-cv-draft-editor.ts`, distinguish the original result's publication from the later active target at settlement. Reuse the existing reading, release and focus geometry checks. For this settlement only, update the existing editor around the active target and its connected ancestors. Rebind a retained control to the current owner, executable action and availability, including the guard that checks the mounted editor. Keep the original Check in place as an unavailable action only while occupied if it has no current counterpart. Scope cleanup to that action and view and preserve the incoming focus during departure. Keep the intentional focus handoff for a waiting reader. Limit changes to ordinary order settlement and its focused tests. Reuse the current file, wording, movement, Undo, recovery and delivery paths without adding a general renderer.

### Retain a visible later action through an ordinary Save

First reproduce the in-view displacement of **Check saved CV wording** during ordinary Save settlement in the existing mounted order feedback tests. Keep the already retained node, correct availability and settled outcome as controls. Compare the full outline on both viewport axes, feasible placement around the arriving Restore action and the compact placement that cannot fit. Cover a later independent action, a real scroll, held selection, subsequent keyboard travel and temporary or permanent loss of the original editor. Verify the placement rule without encoding one layout strategy in the acceptance checks.

Limit the refinement to ordinary order settlement in the shared editor. Preserve the current reading and interaction priorities and use the correct current action, geometry and user position. Keep the verified result and new Restore action available as soon as the existing operation can settle. Do not change any request, receipt, Save, wording or file authority. Independently compare actual painted outlines, separately timed accessibility observations and reader output on the installed candidate through both routes as described in the [later keyboard action controls](quickstart.md#keep-a-later-keyboard-action-in-place).

## Retire the progress from a stale order reapplication

Reproduce via the ordinary reviewed-material adapter in `src/campaign-cv-order-feedback.test.ts` and compare the actual shared status publication on both routes. In `src/campaign-cv-draft-editor.ts` use the existing ordinary order progress publication and retirement for the Reapply path. Verify all branches that finish waiting and the existing disposal path. Preserve publication identity checks in the shared status owner, current outcome delivery, and the native operation and lookup sequence. Follow the [installed and controlled checks](quickstart.md#retire-progress-after-reapply).

## Show the keyboard destination after a drop

First demonstrate the clipped fallback and passing controls in the shared editor. Preserve the existing release validation, stopped scroll and logical selection. In `src/campaign-cv-draft-editor.ts`, qualify only the existing handoff to a heading and use its actual bounds after restoration. Keep selection ownership from before the reorder. Make any required adjustment synchronously, inside the existing result lifetime. Avoid a queued second move. Recheck the window, editor and focus. Reuse an existing viewport helper where it meets the [contract](contracts/section-drag.md#see-the-heading-after-a-drop). Keep file and order commands, history, speech, keyboard movement, schemas and platform bridges unchanged.

## Track the progress of the actual read

In [the shared editor](../../src/campaign-cv-draft-editor.ts), retain each real publication handle from the start of Check through the same settlement and disposal rules as the [section decision](../omit-and-restore-cv-section/plan.md#present-the-local-decision-and-retire-its-own-progress). Include paths without an active reading observer. Avoid clearing the app-wide status by string comparison. Keep native storage, reading and authority unchanged.

## Carry the exact Check through a changed layout

Trace the existing decision, progress and reading owners through both entries. Distinguish application-driven movement or replacement during disclosure from independent keyboard, pointer, selection and scroll intent. Retain the action's binding and current presentation generation. Use the existing local status and feedback mechanism, with the current answer discoverable beside its request. Account for the whole outline in the actual scroll container. Preserve user movement and the earlier progress retirement contract, even for outcomes that must be quiet.

## Retain the ordinary Save at entry

In the shared editor, prove the exact active Save against the mounted draft and the new ordinary reorder request before the pending render. Reuse the existing connected-path update only within that verified transition. Refresh the action guard and accessible state from the pending view. Reveal the retained button as needed before observing later reading. Keep the existing completion handling. Exercise the mounted editor through both routes, then compare the real desktop at the [original rapid keyboard transition](quickstart.md#tab-as-the-order-save-starts).

## Record the reading position before progress ends

A 960 by 480 light Campaign visit with doubled text moved the entire Check action down two physical pixels. A separate controlled desktop reproduced the same pixels. Its first visible focus was half a CSS pixel higher than the position sampled immediately before replacing the content. The existing adjustment preserved the second position. The document coordinates did not change between the two samples. This observation does not identify which step changed the viewport.

Capture the first fully visible ordinary wording action on its original request and Tab arrival, including measured visual page coordinates, scale, frame and text lines. If the browser first needs to bring a clipped button into view, use the existing bounded arrival check. Before retiring progress, check that this reader still owns its position after the last selection or press has ended. Protect this earlier target through the same settlement and consume it once. Distinguish viewer movement without a scroll event, including a fractional visual page change, from layout work inside the owned update. Never ignore a small user scroll because it is smaller than the earlier movement.

Use the earlier measured target to choose the nearest feasible scroll and check the actual readback. Keep the existing residual limit, neighbour and fit checks, bounds and changed-layout fallbacks. No timed correction, delayed focus transfer, extra release event, screenshot alignment or fixed pixel adjustment. Limit the change to the ordinary order-save reading path. Keep file, native payload, wording review, recovery and reapplication behavior unchanged.

## Check the fractional page position before fitting the label

A doubled-light Campaign comparison reproduced one physical row of downward movement even after the browser reported the same viewport rectangles for the frame and lettering. The initial visible page offset ended in half a CSS pixel. The final offset was a whole number. A controlled comparison retained the same action, text, focus and font and reproduced the same pixels. These observations motivate a bounded comparison. They do not establish how the renderer rounds internally.

On a still-owned ordinary order save, use the measured vertical page coordinates and actual visual scroll readback to test whether [preserving the fractional position](contracts/section-drag.md#preserve-a-visible-fractional-page-position) is feasible before the existing synchronous frame and text correction. Keep the existing fit when there is no compatible measurement or the extra precision is unavailable. Test both movement directions, browser rounding, later input and clipping. Compare the next uninstrumented build directly with the earlier captures.

## Stabilize the layout around the current wording check

A doubled 960 × 480 Campaign comparison keeps the same focused control and apparent CSS position, yet its outline and lettering move by a physical pixel on the first successful return. An independent page measurement contradicted a simple rounding prediction. Several pending explanations leave while the drag instruction, handles and Restore previous order arrive. Use the actual net contraction instead of predicting engine rounding.

Keep a local flow area around the real fact list and order actions. Preserve its measured extent through the current action row only for an eligible matching ordinary reorder. Share bounded free space across existing facts. Keep enabled-state changes, action handlers, source and revision checks, actual saved facts, announcements and drag measurements current. Preserve the existing fallback and [reader conditions](contracts/section-drag.md#let-existing-facts-absorb-a-smaller-saved-layout). No persistence change.

## Show the state beside the order actions

Keep this change inside the draft editor and its scoped styles. Use the existing button availability and one current order decision for all presentations. Keep the existing result destination, original status publication, desktop versus web ownership, receipt validation and current-reader rules. Give the action area a visible, noninteractive state in normal document flow. Avoid an additional live region, overlay, scroll correction or timer. Reserve enough space for the common short labels and let longer text wrap. If the area cannot fit, keep focus, selection and later navigation safe.

Retain the complete explanation and accessible relationship for genuine unresolved work. Distinguish the one freshly submitted order from older held operations by the editor's existing validated operation identity. Keep scope separate from omission, restoration, file review, wording, decisions about prior saves and their retry or recovery paths. No change to native commands, storage, revision numbering or user data.
