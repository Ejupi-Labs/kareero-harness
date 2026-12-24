# Feature Specification: Revise one sourced paragraph in a saved campaign CV

**Feature branch** `revise-sourced-cv-paragraph`
**Created** 2026-12-12
**Input** [Revise one sourced paragraph in a saved campaign CV](https://github.com/Ejupi-Labs/kareero-harness/issues/61)

## User scenarios and testing

### Edit and save one paragraph (P1)

An applicant working on a vacancy can improve the wording of one factual paragraph in their saved CV. The editor identifies the paragraph and shows its original confirmed contribution alongside the proposed wording. The applicant can review the new wording for accuracy, undo the unsaved change or cancel, and deliberately save one new draft revision. Correcting a factual error opens the separate profile correction workflow.

1. With several identical paragraphs, the applicant can distinguish both the source group and paragraph occurrence by keyboard and open the intended paragraph even after the group moves or text wraps.
2. With a reviewed wording change, Save creates exactly one native CV draft revision under the current head. Earlier revisions, confirmed facts and their original source, unedited paragraphs and existing files remain available. No file is saved by this action.
3. Changing the proposal resets the accuracy confirmation. Cancel and unsaved Undo leave native revision and file counts unchanged. Restoring original wording after Save deliberately creates a later revision.

**Independent test** Edit one paragraph in a real typed synthetic vacancy containing two entire fact groups with the same two identical paragraphs. Compare complete before/after paragraphs, source facts and native receipts.

### Recover from direct shortlist or Agent (P1)

The applicant can take over the same saved CV from either route. They see the last deliberate revision, current paragraph order and original source after a normal cold restart. A stale or unresolved Save offers exact readback and retains unsaved wording where it remains in the current view.

1. Direct shortlist **Prepare application** and Agent **Review campaign documents** reach the same **Campaign CV draft**. The first deliberate **Take over editing** may create one initial draft. **Open saved CV draft**, cold return and passive Check of an already-bound draft leave storage unchanged.
2. With the same positively current typed draft, source and paragraph, a newer head offers **Current saved wording**, **Your unsaved wording** and the frozen source, followed by deliberate reapply. A changed fact revision even with equal text, a same-title foreign selection or unavailable proof gives a specific held reason and retains entered text in its owning view. Delayed results respect later focus, scroll and selection.
3. In both competing order/wording Save orders, only the first valid commit from the same head wins. An identical retry resolves its own outcome even after a later head. Changed intent under that ID refuses.

**Independent test** Exercise Direct Campaign → cold Agent and Agent retained Panta → cold direct through normal typed entry, and control both native winner orders and a lost reply.

### Save and recover the exact CV file separately (P1)

The applicant can review the exact saved revision and explicitly save its CV file. The file records that revision as its origin and can be found after the editable draft advances again.

1. **Review CV file** and **Save this document** bind the exact effective order and wording of an eligible revision. The first claim produces one Generated file with the exact native revision, operation and digest.
2. Cold History and passive file Check resolve the original older file and content without creating a claim or file or changing the draft. Earlier files, letters, packet and approval records still resolve under their existing contracts.

**Independent test** Compare actual extracted DOCX paragraph text and order, native lineage, physical bytes and retained History. Test both first-claim orders against a competing head change.

### Stop at the next decision (P1)

I can hold Return or keypad Enter on **Restore previous order** and read the confirmation before deciding. Holding the key on **Review CV file** lets me review the file. Even when the next button already has focus, I must be able to release the key without saving anything. If the review fails, I choose when to try again. Pressing or releasing Shift while I hold Return must still leave that decision to me. I can select and copy part of the wording I just opened without the held key replacing my selection.

## Functional requirements

- **FR-001** Expose one keyboard-accessible edit for a factual paragraph in the saved CV. Anchor it to the typed draft and immutable root material operation/digest, fact ID and revision, its emitted nonblank occurrence, and original line bytes or digest. Use a distinct visible and accessible source-group label plus a paragraph occurrence and show current order independently. Visible text, title, display index and wrapping carry no native authority.
- **FR-002** Show complete **Confirmed source**, original paragraph, last saved wording and one bounded plain text proposal in logical reading order. Bind an explicit accuracy review to that exact proposal before **Save CV wording**. Reset confirmation on text change. Keep source fact, revision and provenance intact. **Correct source in Career profile** uses its own approval and revalidates the old source on return. Opportunity and Provided narrative text are outside this editor.
- **FR-003** **Undo wording change**, **Cancel edit**, and dirty leave offer an operable way to keep or discard the unsaved wording without a native write. Discard preserves any separate order intent. Refuse a fresh current-parent no-op before recording a new request, revision or file. Invalid wording yields zero revisions and files. **Restore original wording** is a deliberate later revision.
- **FR-004** Resolve both entry paths to the same eligible typed draft and app-owned root. Save under the exact expected parent, request ID and reviewed intent. Revalidate assessment/publication, adopted Selection and confirmed source revision. Native commits one successor and one head transition. Word edits retain order. Reorder and order restoration retain wording.
- **FR-005** Stale or refused actions create zero revision, file or other protected effects. Recover an admitted pending or lost Save only through exact **Check this save**. Offer deliberate **Continue this save** only with positive current eligibility. A changed intent under the same ID refuses. A different stale ID never assumes earlier success. Exact repeated request recovers only its original outcome.
- **FR-006** Preserve historical order-only parsing and digest, ancestry, prior receipts and file claim guards. An exact older version remains readable in History even when its source or active head has changed. Passive opening and Check create no authority.
- **FR-007** Keep revision Save and file Save distinct. Bind first file claim to the exact eligible native revision and frozen bytes. A newer head that wins first holds the old first claim with zero imports. When the claim wins, its original owner may finish only that revision. Join exact Generated version, bytes and native claim, including after a later head.
- **FR-008** Preserve earlier letters, files, packets and approvals. An authored CV stays unavailable for new packet approval in this slice. No model, mail, submission, employer action, letter editing or CV layout redesign is part of this flow.
- **FR-009** Associate the target, original and proposed wording, accuracy prompt, save result and recovery status programmatically. **Edit paragraph** moves focus to the labelled **Your CV wording** field. Retain visible focus and readable wrapping at supported narrow widths. In both cold directions, Tab from the draft heading reaches the same distinct group-and-occurrence action. After Save, restore focus to that action only while the original interaction still owns focus. Each async result makes one attributable announcement and respects later focus, on-screen position and selection.
  - Leave [space around Edit paragraph](contracts/sourced-cv-wording.md#space-around-edit-paragraph) so its focus outline never obscures the wording, source or revision. Keep the complete action readable on arrival from either direction.
  - On ordinary keyboard arrival at the [accuracy confirmation](contracts/sourced-cv-wording.md#reach-the-accuracy-confirmation), show the native checkbox, every line of its label and the full focus indicator within the viewport when the group fits. Preserve sequential focus, source comparison and a separate deliberate confirmation and Save. Keep later focus, scroll and selection when an earlier Review replies.
- **FR-010** Require [a fresh activation for each CV decision](contracts/sourced-cv-wording.md#one-press-per-decision) across focus changes, redraws and delayed replies. A modifier or lock change alone cannot make the same held Enter a new press, even if the platform resets its repeat flag. Keep the [directly opened proposal](contracts/sourced-cv-wording.md#reading-the-directly-opened-field) intact during reading, caret movement, selection and copy. Preserve both Enter keys independently, ordinary section movement, typing, composition and later reading. Existing request and receipt rules apply to every eligible deliberate action.

- **FR-011** When the [first attempt to save the reviewed wording is refused](contracts/sourced-cv-wording.md#when-the-saved-cv-changes-after-review), keep the proposed paragraph editable and explain which information changed. Clear the old review and accuracy confirmation. Protect the unsaved wording on departure. Present a current comparison only for a verified matching paragraph. Require deliberate reapplication, a new review, fresh confirmation and a separate Save before writing a revision. Preserve exact receipt recovery whenever the outcome is uncertain or the request was admitted.

- **FR-012** Make the [accuracy instruction](contracts/sourced-cv-wording.md#show-when-the-reviewed-paragraph-can-be-saved) agree with the current review. A person who has confirmed the exact paragraph can tell it is ready to save. Withdrawing confirmation or changing the words removes that assurance. Only a verified successful Save can report a saved revision.

- **FR-013** When I review wording, confirm or withdraw accuracy, or encounter a changed saved CV, I need to [hear the decision I can make now](contracts/sourced-cv-wording.md#read-the-current-wording-decision). Keep the exact source and text comparison available without making me listen to internal identifiers to find the next step. Keep a refusal understandable even if checking the newer revision finishes immediately.

- **FR-014** When a reply arrives while I am selecting text, [keep the words I can copy unchanged](contracts/sourced-cv-wording.md#keep-the-selection-while-an-answer-changes). If the selection covers every safe place to show an update, distinguish the previous answer and show the latest applicable answer when there is room. A selected older message can never authorize Save.

### Return from a comparison to a fresh review

When the saved CV has changed, I can compare my words and choose **Reapply to current revision**. Once the editor has verified the new review, the workspace must stop offering the old comparison as my next step. Keep the new confirmation instruction available. Preserve my selection and any message that has since taken its place. Apply [the same rule](contracts/sourced-cv-wording.md#finish-the-previous-comparison) on both entry paths.

### Recognize the source, saved text and proposal

- **FR-015** From the shortlist or a delegated session, identify the paragraph and human source, then read the complete confirmed contribution, source line and revision. Give the complete revision a quieter treatment. Make the source line available as its own readable text in the accessibility tree. Keep the original and saved wording individually labelled and selectable even when identical. At a comfortable width compare the two values together. At narrow widths or with large text read them top to bottom in the same order. No hidden or truncated value, horizontal page reading or extra disclosure control.
- **FR-016** Visually separate the editable proposal from saved text. Keep **Your CV wording**, its focus ring and character guidance together. Explain the change needed for **Review wording** and what **Undo wording change** restores before a person has to guess why they are unavailable. Keep **Correct source in Career profile** separate. Group the frozen proposal, accuracy choice, current instruction and **Save CV wording** as a single decision. Keep unconfirmed, ready, pending, refused and saved meanings distinct in both themes and without relying on colour. No saved claim until a verified receipt.
- **FR-017** Retain existing visible and accessible names, descriptive references, target ordinals, native controls, tab order, sources, selection and copy semantics, announcements, return and exact recovery. Remain readable when a prior save is checked without an active edit, when the saved wording changes during review and when an applicant reapplies their proposal. Do not edit the draft list, order, drag handles, or document and file operations in this change.

## Success criteria

- **SC-001** In a fixture with byte-identical paragraphs from the same and a second fact, only the selected native occurrence changes. Unedited text, source snapshots and their exact confirmed revisions compare equal.
- **SC-002** Both ordinary entry directions recover the same native revision, wording, source and order after normal cold restart. The exact action name, outcome and visible focus are fully readable through the keyboard journey.
  - Verify [all four painted edges](quickstart.md#check-paragraph-focus-clearance) as soon as the person tabs to the action, including beside a wrapped source and within the existing saved wording group.
  - Repeat the [accuracy confirmation journey](quickstart.md#read-the-entire-accuracy-confirmation-on-tab) on the installed desktop with real Tab and Shift+Tab on both ordinary routes. Pair focused frames with accessibility bounds and a native revision/file comparison. Require the complete statement without additional scrolling after arrival and zero writes from Review, focus or confirmation alone.
- **SC-003** A successful revision Save creates one attributed successor and zero imports. Both competing commit orders, the exact lost or repeated reply, same-ID changed intent, and cold History establish their individual outcomes.
- **SC-004** Separate file Save yields exactly one claim and one Generated file bound to its reviewed revision. Actual extracted DOCX text matches the complete expected sequence. Later passive History and Check rejoin its original bytes and leave earlier files, facts, letters, packets and approvals unchanged.
- **SC-005** On both routes, [hold each key through the reply](quickstart.md#hold-and-release-enter). Observe zero extra decisions, retries, admissions, commits or imports from repeats or release. A separate eligible activation still works once, including after a lost reply. Verify exact text, selection, movement and the owned result.

## Find the right paragraph in a saved draft

A saved draft can contain two sections with the same words. Each section can repeat a sentence. After revising the second occurrence, the applicant returns to that action and reads the saved words above it. Quoting the first sentence again on the button suggests the old text survived. A number from the original section can also look like the current position in the CV.

- **FR-018** In the draft list give each factual paragraph one visible and keyboard-accessible **Edit paragraph** action. Include its nonblank occurrence within its section and a stable, readable source cue. The visible label and accessible name must agree and distinguish every available occurrence. Use the complete short human source when distinct across the root. When a source is ambiguous, absent or long, use the stable section cue shown in the group. Never quote a paragraph on its action. The actual words above it stay selectable, with the full confirmed source and revision available.
- **FR-019** Show CV position separately from original section identity. Moving, dragging, omitting, restoring and undoing recompute position only. Keep the semantic ordered list, heading navigation, existing grip behavior, full focus ring, selection and copy in either direction. A change of rank cannot rename an opener, change its target or invalidate a saved range.
- **FR-020** After Save, return to that same action and place the result alongside it only under existing ownership rules. Reopening it must expose the saved words of that exact occurrence and its original source line. Preserve interruptions, expiry, passive review, one answer, busy and disabled states, stale-result refusal, the proposal and accuracy path. No new read, write, schema or file operation. The paragraph editor from FR-015 through FR-017, history and packet remain outside this list change.

Verify the [draft entry contract](contracts/sourced-cv-wording.md#identify-an-edit-action) with [repeated sources](quickstart.md#find-a-revised-paragraph-after-saving).

## See the paragraph as soon as editing starts

- **FR-021** When an explicit action hands focus to **Your CV wording**, immediately show the field with its full focus outline where it fits. Keep the label and character limit in view with it when space permits. Prioritize a readable beginning and the native insertion point over longer instructions. Keep the rest of the guidance in reading order. Preserve existing focus ownership, value, selection, text scale, accessible description and key handling. No automatic return while the person reads, selects, types or waits for a reply.
- **SC-006** On first opening A2 and reopening the saved occurrence at 600 × 480 with doubled text, read its opening words and identify the focused field before any further key, wheel or pointer action. Repeat [the arrival check](quickstart.md#read-the-focused-wording-immediately) at both sizes in both entries and themes.

This separate field correction supplements FR-016 and FR-020. The [arrival contract](contracts/sourced-cv-wording.md#show-the-proposal-on-entry) leaves the draft list, receipt, confirmation, refusal and storage rules unchanged.

### Know which CV a wording check will read

When I return to a draft through a goal or the agent session, I can identify the CV and what **Check this save** will do before activating it. I can distinguish the latest recorded wording save from my current CV revision and the paragraph I happened to open last. Checking cannot change my CV. Once the original save is verified, I can tell which paragraph and wording it actually concerned.

- **SC-007** In a dedicated [installed Linux comparison](contracts/reopen-edited-cv-on-linux.md), save one changed A2 paragraph as revision 2, save B,A order as revision 3 and recover the same current CV in a distinct cold Agent visit. After visiting the unchanged B2, a deliberate latest-wording Check identifies A2 and its earlier revision 2 receipt. Require the exact closed native records, unchanged source and prior files, and zero writes on cold return. Record the x86-64 result independently of the ARM64, controlled failure and other installed acceptance cases.

### Return to an earlier Word CV from the goal

- **FR-022** Show the complete focused **Review CV file** or **Save this document** action separately from the next navigation control. Preserve the existing review, activation and recovery semantics. The reviewed revision remains identifiable before saving. Changing the draft later leaves the saved file independently readable.
- **SC-008** In the [installed retained Panta comparison](contracts/reopen-an-earlier-word-cv.md), save revision 3 as a Word CV from Agent, advance the draft to revision 4 and recover the original revision 3 file after restart through Direct History. Verify its exact identity, bytes, revised paragraph, order and unmodified cold return. Keep functional, visible and spoken observations distinct.

### Check an unconfirmed Word file after reopening the CV

- **FR-023** When the open current authored or plain CV draft reports an unconfirmed Word file save, offer **Check this file save** on the exact retained revision. Identify that revision in the CV file section. The action performs the existing passive file Check once per deliberate activation. It requires the retained binding and operation, without another file Review, live eligibility check or Save. Distinguish a confirmed original file, a Check that returned no confirmed file, and unavailable or contradictory evidence. Keep the unconfirmed result and recovery action readable. A person can continue editing or return after an unresolved Check. A later draft revision or departure retires the earlier Check and its result. Older files and reviews remain accessible through the existing Document review history.
- **SC-009** Lose the reply to a Word file Save, close and reopen the same draft from the other normal entry. Cover Direct Campaign to Agent, and Agent retained Panta to Direct. Test both a plain draft and a revised authored draft. A verified pending current revision offers its exact Check without a new Review or Save. Verify the original generated receipt, actual file bytes and sources when the save is confirmed. An absent, unavailable or crossed receipt causes no new file, claim or revision and leaves the person able to continue editing or go back. After advancing the draft, a delayed earlier Check cannot identify the new head's file. The earlier saved version remains separately reachable in History. Keep the existing section-membership pending recovery and the same-visit uncertain Save behavior intact. Use the [file recovery comparison](quickstart.md#check-an-unconfirmed-word-file-after-reopening-the-cv).
