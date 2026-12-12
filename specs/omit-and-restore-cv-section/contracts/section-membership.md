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

## Separate file custody

Current Review freezes the exact membership revision, effective paragraph order and wording and DOCX bytes. **Save this document** separately claims that reviewed native operation and digest. A newer head before the first claim requires fresh review. A previously valid claim keeps its exact frozen origin. Passive file Check returns only an attributable outcome and cannot import a second copy. Earlier exact file and approval reads continue through their own records.

A historical comparison must bind the native claim, draft/root/revision, included source identities, omitted evidence, authorized overlays, file-version ID, length, digest and actual bytes. Compare against what that review included. Missing required content and a deliberately omitted section are different outcomes. If inspection lacks positive membership lineage, keep its result **Unconfirmed**. A changed fact with the same text and another file with the same bytes cannot stand in for the original. The existing authority entry must refuse reuse of the earlier approval for an equal-byte successor. Read back the original inspection, packet, approval and selected file by their own bindings. Editing, exporting and testing the old approval must leave selection, consent, mandate and delivery unchanged.
