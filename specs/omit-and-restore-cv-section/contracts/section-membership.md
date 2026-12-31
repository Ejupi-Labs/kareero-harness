# Shared editor and native Materials contract

## Omit, restore and reorder

The editor supplies its verified binding, exact head operation and review digest, request ID, intent and rooted target fact/revision. Native Materials resolves its own profile, retained selection, original eligible source set, current authority, exact paragraph occurrences, authored overlays and membership. Resolve references against native records. Caller-supplied wording or output bytes cannot establish provenance. Refuse an unknown root member, a second omission of an absent member, or restoration of a member already included. Keep data available for passive read when its original proof resolves.

Omission captures the included order immediately before the change and removes every occurrence contributed by the target. For a placement suggestion, scan left from the target in that captured order to find a surviving predecessor in the destination list and insert after it. Otherwise scan right for a surviving successor and insert before it. If neither survives, append.

**Undo of an unsaved omission.** Use the current local included list as the destination when intervening unsaved work makes the former position ambiguous. Keep the target locally omitted during preview. Restore its exact effective text on acceptance and preserve the other unsaved changes. This Undo has no native request, even though the saved head still includes the target.

**Restore of a saved omission.** The expected saved head supplies the destination for the initial suggestion. Moving the restored block updates the final visible order and neighbor cues. The typed Restore request contains the complete reviewed included order as an ordered list of exact fact ID/revision pairs. Include that sequence, intent, rooted target, binding and expected parent in the native request digest. At first Save, rejoin the target under that parent as still omitted. Require it to appear exactly once in the proposed order. Removing that occurrence must reproduce the parent’s included references in precisely their saved sequence. Reject changed revisions, missing or additional members, duplicates and reordered siblings. Reuse the parent’s verified effective text for all other blocks and the retained effective block for the target. Commit the verified proposed order in one successor under the current authority.

An exact replay returns the original settled revision and chosen order. A different position under the same request ID conflicts. If the head or relevant evidence changes before first commit, preserve the intent, compare again and require deliberate acceptance under current authority. An unreadable or unverifiable source keeps the omission recoverable.

Move and undo-move preserve the current included set and rooted wording. Restore previous order retains its immediate-predecessor semantics when the prior order is a valid permutation of the included set. If membership differs, withhold an incompatible order restore. Use the distinct Restore section action to reintroduce a source. Membership restores amend the current head even if the resulting visible text matches an ancestor.

## Request lifecycle

| Observation | Expected behavior |
| --- | --- |
| Local change, preview or Undo | The renderer retains the change and announces its unsaved state. No durable membership request, revision, review or file is created. |
| Deliberate draft Save | Stage an exact intent and payload digest with the existing draft custody boundaries. At commit, revalidate parent, selection/publication, original evidence, minimum and change. Atomically advance one head and record its exact result. |
| Exact replay or duplicate delivery | An already settled identical request returns only its original outcome, even after another head wins. Reusing the ID for a different payload yields a conflict. An unresolved identical request can be Checked without executing it again. |
| Reply interrupted before durable admission | Passive Check may positively find no admitted request, or be unable to observe it. Neither observation confirms a save. Keep the two states distinct and preserve the intended edit for an explicit next action. |
| Admitted, outcome unknown | Check by original request and scoped history anchor. Show original intent and the observed current revision separately. Only an explicit Continue of that same pending request may commit if its parent and authority remain current. A failed read offers Check again. |
| Another edit wins | Compare the current saved order, membership and wording with the person's intended change. Keep the winner. After refresh and positive source verification the person may reapply with a new request and expected parent. A lost terminal reply is recovered through the original exact request. |
| Leave or open another scope | A late response can resolve only the original request and view. Respect a later focus/selection. Different goal, assessment, typed context, draft, root or publication cannot authorize continuation. |

## Recover a section change

These rules refine the [existing order contract](../../005-reorder-campaign-cv-sections/contracts/campaign-cv-draft.md) for `omit_section` and `restore_section`. A `restore` of a previous order remains an order-only operation.

### Reading another save

Keep the [original change](../data-model.md#recovery-in-the-editor) from deliberate Save until its own outcome or a verified resolution. Show the action, section, source revision and a named way back to **Check this save** beside the affected work. Identify each Check by its request and section when several exist. **Review CV saves**, **Select this save**, paging, Refresh and Back may change what is being read. None settles or discards another request. A selected receipt for the same head is still a different request. An in-flight result may update only its own evidence.

* Permit passive review and exact Check of other rows. A History check has no editor continuation authority. A known unresolved membership Save holds editing, drag, fresh file review and new writes for that draft. Keep its exact recovery available. Enforce the hold at activation as well as display, including previously enabled controls. If several membership requests are pending, identify and check each separately. Continuing one can leave others needing comparison with its result.
* When only order requests are involved, keep switching between pending reorders, verified chronology, exact checked Continue and deliberate checked reapply. Selecting a settled row cannot substitute for checking an outstanding order before a **new membership** change. Preserve legitimate operations on other drafts. Reading a confirmed earlier file and checking its binding remain independent and passive.
* The existing draft and save recovery pages contain at most twelve requests each. A cursor means coverage is incomplete. Before a fresh membership change, require complete, consistent coverage for this draft or equivalent positive native evidence. With a remaining cursor, explain the hold by the affected action and offer **Review CV saves** and **More CV saves**. One activation reads one bounded page. Do not silently crawl History. Reuse verified pages while the same chain remains valid. Never use a page boundary, a failed read or a selected terminal receipt as proof of absence.
* Match the exact binding, root, page owner and cursor. Reject duplicates, contradictory identities, pages that do not advance and stale replies. On failure retain the last verified rows, cursor, active save, selection, reading position, pending intent and a named retry. A retired page cannot replace a newer selection or clear the obligation. Keep exact Check of an already known request available while older pages are unavailable.

### Deciding what to do next

| What the exact check establishes | Safe next action |
| --- | --- |
| Matching settled receipt or refusal | State the original outcome and revision where applicable. Keep an earlier receipt distinct from the current draft. Preserve a refused proposal for review. Reconcile the current draft before enabling a new change. Do not stage a second copy. |
| Matching pending request, same verified parent and current evidence | Offer **Continue this save** for that request only. Submit the original binding, ID and payload digest once on explicit activation. A lost reply returns to Check. A selected receipt or a list of pending rows alone cannot enable Continue. |
| No admission found | Say that no record was found for this save. Offer Check again. Only an authoritative absence for the exact request on the verified draft, with no prior admission or remaining uncertainty, permits returning to the preserved proposal for deliberate review. It does not prove a future outcome. |
| Unavailable, delayed, malformed, contradictory or incomplete evidence | Describe the affected save as unconfirmed. Keep the original request, proposal, Check and Back. Hold the write. A disappearing known admission, a missing page, or a request that could still be in flight cannot be treated as never admitted. |
| Changed parent | Preserve the winning revision and the earlier intent. Show both observed orders when available, even if current source evidence is stale. Never Continue under the changed parent. Use the comparison below. |

An `unobserved` answer alone reports what this read found. Require successful exact draft lookup, no prior positive admission and a resolved initial attempt before treating the operation as never admitted. Continue to offer Check again. After proven non-admission on the **same** verified parent, check source eligibility, minimum content and the full proposal again. A deliberate Save may resubmit the exact retained request only where the existing controller and native Stage support identical replay. No ID may be reused with changed scope, parent, target, intent, order or payload. Respect any admission or settlement encountered during replay. If an exact replay cannot be established, retain the proposal and offer passive recheck or return. A different parent or revised choice always requires a newly reviewed intent and fresh ID. Neither Check nor selection stages a request.

### Comparing a winning edit

An advisory names a revision and eligibility. Retain **Current saved order** and **Your unsaved order**. Use a fresh, complete draft read for that same binding and revision to compare the current saved CV with the proposed change. Verify the original target block, membership, saved and proposed order and exact effective words including vacancy edits. Distinguish old and current text where they differ. Make an omitted source and the actual neighbors of a proposed return identifiable. Do not infer the winner’s words from a digest, the earlier view or a similar source.

Verify a newly included sibling against the immutable original and the complete revised membership. A different restored sibling can legitimately be absent from the earlier proposal. Hold foreign or inconsistent evidence. If the read is missing, changes again, or cannot establish the source, required wording, placement or authority, keep the comparison identified as incomplete and offer Check again or Back. No write can follow incomplete proof.

After checking a superseded request, the person may **Keep saved CV** without writing or review a fresh proposal against the verified winner. Keeping the winner dismisses only this local proposal. Preserve the native request and any eventual receipt in their own history. When the intended membership already holds, explain this without attributing another operation’s result to this save. Otherwise recheck the original sources. Omit only the selected source from the current sequence. For Restore recompute the suggestion from the saved omission, allow adjustment and show the final neighbors. Preserve every other current block and edit. Reviewing the proposal has zero durable effects. Only the subsequent explicit **Save omission** or **Save restoration** can stage one new request against that winner. Recheck all native guards at commit.

### After an ordinary order loses its parent

An earlier pending order can outlive a successful [Reapply](../../drag-sourced-cv-sections/contracts/section-drag.md#an-earlier-order-and-a-later-section-change). Its native request remains pending. In the current workspace, remember a deliberate choice about that exact request so it need not block every later omission or restoration.

1. **Check this save** must positively identify the original pending order, exact typed binding, root, parent, order, request ID and payload digest. Require current source evidence and a strictly newer, independently verified saved revision on the same lineage. Confirm the full current draft, previous revision, included and omitted sources, admission sequence and matching request. A same-parent request still uses its existing Check and Continue. An unresolved, contradictory or stale read offers recheck or Back.
2. Show **Current saved order** and **Your unsaved order**, the winning revision and section identities. Explain that **Keep saved CV** leaves the earlier request pending in **CV saves** and changes no saved content. Offer it even if the orders match or the included sources have changed. Recheck that exact winner and its evidence on activation. For a pending ordinary reorder, verify both directions of membership change. A different omission can remove an expected source. A restoration can add an original source absent from the proposal. Require a fresh, complete draft with the exact original and revised membership before identifying either change. Name the affected section beside the comparison and explain why the earlier order cannot be reapplied. Preserve readable evidence, Check and Back if verification fails. Never project the old order onto a subset, invent a position for a returned sibling or offer Reapply with a different set.
3. **Keep saved CV** records only that local choice. An eligible **Reapply to current revision** retains its existing behavior. Count it as a decision only after verifying the separate, deliberately linked request, its own exact receipt and a fresh current read. A changed order needs its one committed successor of the checked winner. A native unchanged receipt must name that same winner and its unchanged order. Distinguish the reapplication’s result from the earlier pending request. If the reply was lost, Check the exact reapplication before drawing a conclusion. A started, pending, refused, superseded or unconfirmed attempt provides no release.
4. Release only this earlier order’s hold on **new membership work**. Keep the original in History with its own status, exact Check and existing order recovery rules. A selected receipt, a matching order, a timestamp, a different successful Save, navigation or silence cannot count as a decision. A choice for one order leaves every other pending operation independently recoverable. Require complete, consistent coverage, no competing unresolved work and all existing eligibility checks before enabling an omission or restoration.
5. On Back and reopening in the same workspace, recognize the choice only on the exact verified result or an unbroken chain of verified descendants. A crossed request, parent, winner or scope, missing revision link, reordered or disappearing admission, unsupported page, stronger contradictory observation or retired owner cannot authorize a change. On cold return, show the original pending record and require its own fresh Check and an explicit choice. Do not reconstruct a prior decision from similar receipts. A person can keep a verified current CV without submitting the order again.

These rules add no native settlement, persisted association, command, file authority or automatic action. They do not change section Save recovery or the admission and validation of **Restore previous order**.

### Hearing the decision

Keep the visible result beside the exact Check or its existing destination. On a current Check of a superseded order, say once that the saved order changed and invite comparison. Keep both orders, the revision, the affected section and the reason a choice is unavailable readable. If the read fails, report the uncertainty. Preserve the distinction between no record, an unavailable read and a verified pending request. Never announce a verified comparison or a decision on incomplete evidence.

After **Keep saved CV** verifies the chosen winner, give one local result such as “Kept revision 3. Your earlier order remains pending.” Use the verified ordinal. A title alone leaves the decision unclear. Keep creates no revision and sends no native Save outcome. If verification fails, retain the proposal and offer its Check or Back without saying it was kept.

Apply [one delivery path](../../drag-sourced-cv-sections/contracts/section-drag.md#one-delivery-path) to each current action. Check the original and the fresh reapplication independently. If a current recheck of the original fails, suspend use of the choice for a new section change. Retain the earlier decision in this workspace. Restore its effect only after a coherent Check of that exact original with complete current evidence for the chosen result or its verified descendants. Ignore an older reply after a newer Check. Preserve every other hold. Speech, silence and a later visit to a control confer no authority.

### Focus during Keep

For a failed **Keep saved CV** on an ordinary order, preserve the proposal and its exact Check. Only on the owned arrival at that Check may its complete accessible name be followed once by the visible failure and next step. Keep the command, order and request identity intact. Apply the [single local reading](../../drag-sourced-cv-sections/contracts/section-drag.md#failed-keep) rules.

If the person moves focus during verification, honor the chosen control. When this update removes the newly focused Reapply, Keep or Check for that original, use the retained Check for that exact original in this editor. Require the actual focused control immediately before removal and the matching recovery action in the same update. Do not select by label, position or a sibling’s identity. Preserve a surviving control or a later outside owner. Never restore a departed view, activate the destination or announce the superseded decision.

Preserve the viewport on transfer. Only if the prior outline was fully visible and reflow would clip the new one, restore its previous top within the available vertical bounds and show the whole outline where it fits. Preserve horizontal position. Leave a prior clip or deliberate later scroll alone, including a trip back to the same position. Respect later selection, press, composition, focus and departure. Do not schedule another adjustment.

### Reading and later input

Keep the owned Check focused when it survives. If it disappears, expose the matching result or next named recovery action only while the same interaction owns focus. Keep feedback beside the relevant control, with one attributable polite outcome. Let long labels, versions and words wrap. Show the complete focused outline where it fits. Later focus, selection, copy, press, composition, edits, scrolling and navigation take precedence over a delayed reply. Never invoke a second action or repeat a native or web announcement to obtain focus. Preserve the existing wording and search leave checks.

## Separate file custody

Current Review freezes the exact membership revision, effective paragraph order and wording and DOCX bytes. **Save this document** separately claims that reviewed native operation and digest. A newer head before the first claim requires fresh review. A previously valid claim keeps its exact frozen origin. Passive file Check returns only an attributable outcome and cannot import a second copy. Earlier exact file and approval reads continue through their own records.

A historical comparison must bind the native claim, draft/root/revision, included source identities, omitted evidence, authorized overlays, file-version ID, length, digest and actual bytes. Compare against what that review included. Missing required content and a deliberately omitted section are different outcomes. If inspection lacks positive membership lineage, keep its result **Unconfirmed**. A changed fact with the same text and another file with the same bytes cannot stand in for the original. The existing authority entry must refuse reuse of the earlier approval for an equal-byte successor. Read back the original inspection, packet, approval and selected file by their own bindings. Editing, exporting and testing the old approval must leave selection, consent, mandate and delivery unchanged.

## Partial Document review history

### One additional discovery item

Keep the input and outer response of `list_campaign_materials`. Only goal-scoped catalogue requests with `before` null or a valid cursor and neither `operationId` nor `originalLetter` may return the following alternative at an existing position in `reviews`. A healthy page and every healthy review retain their existing wire representation. Keep this alternative out of storage, exact replies and write inputs.

```ts
type UnavailableSectionHistoryItem = {
  state: 'section_unavailable'
  goalId: string
  operation: { operationId: string, reviewDigest: string }
  contentDigest: string
  root: { operationId: string, reviewDigest: string }
}
```

Require exactly these keys and types at each level, canonical lowercase UUIDv4 values, distinct review and root operation IDs, the requested goal and lowercase 64-hex digests. The item carries no draft, title, section text, source, reason, file, receipt, status of a save or other authority. It is never a full review, a candidate root for another row or evidence that a file exists.

### Native decision for each returned position

1. Read the selected operation and review digest in its app-owned store. A complete verification returns the ordinary historical review, including existing file and letter behavior. Preserve every check for an ordinary CV, order-only or wording-only revision and cover letter.
2. Before returning an unavailable item, establish **all** the independent [identity and byte checks](../data-model.md#evidence-for-an-unavailable-history-item) for that exact membership revision. Use one consistent read for the decision and retain the store identity recheck. A concurrent replacement or inconclusive store recheck fails the page.
3. Permit the item only for a specifically identified gap in the supporting membership history, such as a missing original material record or an unavailable intervening section review. The exact retained root revision must still be proven. If a candidate’s retained root identity is absent, contradictory or foreign, never return this item. Never substitute a similar record. A missing result from a size-filtered query alone cannot distinguish absence from malformed or oversized data.
4. Unproven identity, invalid shape, damaged records, inconsistent local evidence, or a decoding or bounds failure never produces `section_unavailable`. Such a position is listed as the separate [record that cannot be read](../../inspect-saved-campaign-cv/contracts/saved-cv-inspection.md#one-record-that-cannot-be-read). A failure of the store itself still fails the page. Leave existing exact and file-specific failure behavior intact.

Preserve native goal filtering and descending operation order. Select up to 21, return at most the first 20 and use the twenty-first only to determine whether more exist. With a further row, `nextBefore` is the twentieth operation ID even when that review is unavailable. Otherwise it is null. Never skip, refill or shift a position. The cursor must belong to that goal. Validate page bounds, unique IDs, progress across pages and cursor consistency before accepting or filtering a page.

### Readers and recovery

- **Document review history.** Decode the alternative before indexing possible roots. Keep the existing separate case where a full membership review arrives but its subsequent root read cannot verify it. Retain the first immutable identity for the mounted goal across paging, refresh and delayed replies, even if the row temporarily leaves the displayed page. Show the unavailable count within the total and a keyboard-reachable check with the visible state and unique review ID in its accessible name. Never borrow a neighboring title or expose controls for the unavailable draft or file.
- **Exact read.** Check and Find use the existing single-operation read. Require one fully verified same-goal CV membership review, null cursor, identical operation ID, review digest, content digest, root ID and root digest, and successful exact root validation. Apply the same identity comparison on Refresh. Another unavailable item, changed proof, empty or multiple exact results, or equal bytes under another ID cannot establish recovery. Keep the last verified detail and retry action. On success update only the matching row and count, with its normal detail and existing permissions. Announce the result once. Move focus to the recovered detail only if the initiating interaction still owns it. Preserve later selection, focus, scroll and navigation.
- **Saved drafts and documents.** Validate the unfiltered catalogue first, including a held twentieth item. Apply existing opportunity, publication and source checks to full reviews only. Preserve healthy drafts, sources and the native cursor even when no review on that page is eligible. A goal alone cannot attribute the held identity to the open vacancy.
- **Strict consumers.** Exact operation and original-letter requests, root and current draft reads, lost-reply recovery, presentation, inspection and file custody require their original complete evidence. Reject the alternative on those paths. A malformed item or failed page keeps the existing unavailable and retry behavior without replacing previously verified rows or advancing their cursor. A failed exact lookup affects only that review. Keep focus on its Check control when it still owns the interaction. Discovery and checking create no presentation capability, write, migration, approval, send or automatic retry.

## Hear each deliberate local change once

Keep the existing source heading, detailed visible explanation, proposed order, placement and next keyboard action. A person waiting at the actual outcome must hear the decision and save state. The adjacent heading alone is insufficient. Use one result channel for each deliberate change.

| Local action | Meaning of the short answer |
| --- | --- |
| Omit | The section is omitted from this CV. The change is unsaved. |
| Undo omission after any placement review | Give the resulting one-based position and total. Distinguish an unsaved order from the original saved order. |
| Restore a previously omitted section for review | Give the proposed one-based position and total. The change is unsaved. |
| Undo restoration | The section remains omitted. The saved order is restored. |

These statements describe only local editing. Never turn a placement question, a retained omission, unavailable source or interrupted verification into a completed change. When verification is pending, preserve the current reading rules for a later focus, scroll, selection or exit. Retire only the corresponding checking message when settled. Do not speak a late success over later reading or shift a selection to reveal it.

Use the existing order feedback path. The current window can accept only fixed decision kinds and, where needed, a valid one-based position and count in the supported section range and one of the applicable order states. Keep personal wording, names, source identifiers, action IDs, file paths and free text out of desktop announcements. Preserve the existing active-window, retirement, fallback and uncertain-reply rules. Do not introduce a second command, new dependency or durable change. Make the full visible source and placement independently readable after the short announcement.

## Retire the matching save progress

Each deliberate **Save omission** or **Save restoration** owns only the progress it published. Apply the same rule to an adjusted placement and a deliberately reapplied proposal. Retire that publication when the corresponding action settles or the view retires. Do so even if a later reader has made the final outcome quiet, a response is lost, the source is refused, staging is incomplete or the current head cannot be refreshed. Never erase a later publication, including one with identical text. A stale completion cannot resurrect a message, shift focus or generate another command.

Keep genuine pending work distinct from a settled, refused or unconfirmed answer. The final result remains readable after any legitimate selection hold, with one attributable revision or uncertainty message for a waiting reader. Preserve the actual committed revision and the old request's disposition separately. No extra Save, Check, Retry, reapply, review or file export.

## Read the section and its result

Give common contributions from distinct sources a concise useful heading. A focused Omit or Restore must still name its actual action, heading and a distinguishing confirmed source or revision cue. Include or visibly associate the position. Preserve source evidence and the full revision as readable nearby text. Keep the complete neighboring placement description outside the automatic focused name when it would make that name a list of technical identifiers. Use a short, deterministic and unique cue if ordinary source labels collide. Do not rely on uniqueness of a prefix. Preserve the same identity through movement, omission, restoration and cold entry. The card and any spoken cue must agree. Short names never serve as keys, authorize an action or enter the native presenter.

After a local change, keep the specified section heading or action as the keyboard destination. A waiting person must hear one complete decision, including the saved or unsaved disposition, without hearing a sequence of identifiers first. On the synthetic paired cases in the quickstart at ordinary reader speed, establish the first sound of the actual decision within ten seconds of completed processing and hear it through before the next deliberate input. Measure the device output separately from notification dispatch. Avoid replacing a person's later focus to meet this goal.

Give Confirm and Keep a gap large enough for both focus outlines, in one row or wrapped. During a source read, note a later, fully visible focus using the exact surviving action, draft, source revision or pending request as applicable. If settlement would push that control out of view, make the smallest adjustment needed for its full outline. When possible keep the same node focused, without another ordinary focus reading. The same rule applies on refusal. Honor subsequent typing, selection in either direction, active pointer reading, scroll away, replaced views and departure. Do not bring back a deliberately offscreen target or override a held selection. No late edit announcement, change of save target or additional write.
