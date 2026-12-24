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

## Shared keyboard decisions

Both entry paths use `src/campaign-packet-picker.ts`, `src/native-campaign-document-packet.ts` and `createNativeCampaignReviewedMaterial` in `src/native-campaign-reviewed-material.ts`. In `src/campaign-reviewed-material.ts`, `openDraft` mounts `mountCampaignCvDraft`. Own one small `src/campaign-cv-decision-key.ts` helper in that mount in `src/campaign-cv-draft-editor.ts`. Bind it to the active editor and the exact controls in `src/campaign-cv-wording-editor.ts` across their replacement. Exclude the nested Career profile, the outer Materials page and independent History. The editor’s existing receipt disclosure is a control for unintended activation only.

Observe the key before native button activation. Distinguish physical code with keypad location as a fallback. Recognize actual focus and live control ownership independently of a label. Recognize a matching inherited keydown after a modifier or lock transition even when `repeat` is false. Observe both key directions. Keep a direct proposal handoff independent of reading or changes to its selection. Use actual input or the start of composition to end that protection independently. Never cancel a pointer, wheel, touch, navigation or copy to protect the field. Prevent only the repeat’s unwanted default. Never synthesize activation or make the first click wait. Keep legitimate input observable. Check `watchSaveRead` in `src/campaign-cv-section-recovery.ts` and `createCvOrderFeedback` in `src/campaign-cv-order-feedback.ts` for interaction ownership. At integration check `watchCvFileReader` in `src/saved-cv-receipt-view.ts` where present. A matching suppressed repeat alone must not count as later reading. Do not mask any independent input or change delivery, layout, shared styles, file presentation, command shapes or storage.

Measure `stage_campaign_cv_order_save`, `save_campaign_cv_order`, `check_campaign_cv_order_save` and `read_campaign_cv_save_recovery` at the existing adapter. Distinguish `present_campaign_cv_draft_export`, `save_campaign_cv_draft_export` and `check_campaign_cv_draft_export`. Track `campaign_cv_wording` by action and each passive refresh by its actual read. Compare to the same deliberate action with immediate key release. Keep all existing source and scope checks.

Follow [the keyboard verification sequence](quickstart.md#hold-and-release-enter) before the complete renderer and installed gates. Compare the candidate and assembled editor at these call sites, even where an earlier source lacked a later receipt or membership consumer.

## Paragraph action layout

Check the direct paragraph action, its grouped form and the following source in `src/campaign-cv-draft-editor.ts`. Scope the [clearance](contracts/sourced-cv-wording.md#space-around-edit-paragraph) to these elements in `src/styles.css`. Check their association on both routes in `src/campaign-cv-wording-editor.test.ts` and measure the painted result with [real keyboard input](quickstart.md#check-paragraph-focus-clearance).

## Accuracy confirmation layout

Reproduce the clipped accuracy checkbox in the real renderer and exercise the shared wording view through both ordinary mounts in `src/campaign-cv-wording-editor.test.ts`. Work within the confirmation controls in `src/campaign-cv-wording-editor.ts` and their scoped styles in `src/styles.css`. Preserve the native checkbox and label, reviewed proposal, tab order and existing interaction ownership. Check visibility of the whole focused group on arrival while letting later user movement stand. Follow the [installed walkthrough](quickstart.md#read-the-entire-accuracy-confirmation-on-tab) independently before acceptance.

## A changed CV between review and Save

Use the shared wording editor and the [existing request boundary](contracts/sourced-cv-wording.md#when-the-saved-cv-changes-after-review). Keep the native service, command payload, stored receipts and exact Check path unchanged. First prove what happens when Stage rejects a fresh request before recording it. Keep the existing admitted request whose later Commit fails as a separate regression. Bind the independent UX and functional review to both entry paths. Verify that focus has somewhere visible to go when the old confirmation disappears. Keep later keyboard travel, held keys, text selection and scrolling under the person's control.

Use [the controlled comparison](quickstart.md#change-the-saved-cv-after-review) before the installed check. A competing writer may use only the ordinary local order operation on disposable data. Verify the winning revision, the absence of a receipt for the refused request and all older document identities. No new writer, provider or delivery authority is part of this correction.

## Feedback for an accuracy decision

Scope the status to the same checked review as the Save action in the shared wording editor. Use the existing feedback region and announcement path. Keep selected text readable through a newer answer. Preserve the native review, save, comparison and recovery protocols. Reproduce the stale confirmation instruction before the change, then follow [the accuracy decision](quickstart.md#check-and-withdraw-an-accuracy-decision) through both entry paths.

## Make the next wording decision readable

Use a small WebKitGTK and Orca comparison to distinguish the existing long control descriptions and shared hidden announcement from concise review guidance and a stable exposed local status. Check a change while the native checkbox keeps focus. Check immediate and delayed comparison with the reason attached before the existing Review wording handoff. Keep the current answer discoverable in the editor even when an announcement is missed. Measure actual speech and focus independently of the accessibility tree. A failed positive control is inconclusive.

Limit the change to this editor and its spacing. Preserve the programmatic connection from the native decision controls to the exact review and occurrence. Keep the full revision and individually labelled values readable, with the original order and source authority intact. Keep the existing selected-feedback behavior and one live publisher for each outcome. Do not solve a timing issue with repeated focus, a hidden copy, a timer, or a duplicate app announcement. Review a different focus destination separately before adopting it.

## Keep a selection through a newer answer

Treat the rendered message and its announcement as separate obligations of the same editor outcome. Check both the candidate parent and the actual insertion boundary. A selected publisher with text stays in place. A selection covering the entire editor can leave no safe in-panel position. In that case preserve the range, mark the previous answer without adding copied text and defer the unsafe writes. Keep status state bounded to the current editor. Discard replaced work, including a superseded deferred clear. The view and action permissions still reflect the latest actual state. Do not change the shared publisher, native commands or storage contracts for this case.

## Recovery on the shared paragraph editor

Use the current status area, its existing safe positions, the existing focus handoff and the existing publisher. Keep first refusal, later comparison and accuracy decisions distinguishable through immediate replies, delayed replies and selection release. Update control descriptions from the current visible result. Keep the saved, proposed and original words available independently. Do not change the native request sequence, permissions, stored records, host publisher or keyboard order.

Test the shared editor on both entry paths first. Include the currently missing pre-focus reason and the loss of retention wording after comparison. Distinguish the information delivered through one owned focus move from any later addition. Test the real host publisher as well as local feedback. Observe actual installed speech independently of those tests.

## Retire the previous comparison in the wording editor

Use the existing publication receipt from the workspace and the existing editor-owned fallback. Keep the current-only snapshot for guarding pending work. A snapshot cannot retire a publication. Track only a comparison that actually reached the status and retire it at the verified transition described in [Finish the previous comparison](contracts/sourced-cv-wording.md#finish-the-previous-comparison). Preserve selection checks, safe release and the next real publication after a successful clear. Keep the host publisher, stored data, review sequence, Save authority, presentation routes and permissions unchanged.

Run the shared editor against the ordinary publisher and a callback with no receipt. Verify the immediate and selected transitions independently from the separate stationary checkbox announcement and the installed first-refusal checks.

### Visual comparison in the paragraph editor

The installed editor can show the same sentence as source material, original, saved and editable text without enough distinction. A revision identifier competes with the human source. The focused field does not explain the disabled next actions. Limit this slice to the shared wording editor and styles within it. Keep the existing headings, references, event owners and selected nodes. Give the confirmed source and its line a clear reading unit, align the labelled original and saved texts when space permits, and use a single reading column when it does not. Reuse the application typography, surfaces, focus and spacing tokens. Let long words and exact identifiers wrap. Preserve whitespace in applicant text. Use semantic text for provenance, without duplicate accessibility-only content.

Give the field concise static guidance and the existing verification group clear space for each decision. Keep this guidance accurate during recovery and avoid adding live updates. Preserve the current focus and scroll owner, ordered descriptions, native accuracy checkbox and selection-aware publication. The passive receipt path moves the same text nodes into the earlier comparison. Preserve that path and hidden states. No service, draft, automatic handoff, order, translation of existing receipts or new control. Test the [paragraph comparison](quickstart.md#compare-a-paragraph-before-saving) against the shared application entry points.

## Action names in the saved draft

Build a separate set of opener cues from the existing complete root in `src/campaign-cv-draft-editor.ts`. Preserve the exact operation, fact and revision lookup and the current focus keys. Keep other control names, accessible descriptions and section grips independent. Change only the list presentation in `src/styles.css`. Render the position with ordered-list semantics independently of the selectable section content. Avoid adding changing characters to the text used to restore whole-row selections.

Start with failing draft-level tests for a revised second occurrence, distinct sources with identical words and a collision involving a hidden section. Test both direct and retained-session entry, focus and receipts alongside the order, drag, restore, file and history checks. Verify the [installed interaction](quickstart.md#find-a-revised-paragraph-after-saving) separately from mounted checks. No change to native commands, storage, permissions, export, packet actions or the editor form. Review the final integrated result alongside any section recovery or order layout changes.

## Reveal the proposed wording on deliberate entry

A 600 × 480 WebKit visit at doubled text showed the bottom 28 px of a 239 px focused field before typing. Scrolling the entire group to its nearest edge can favor the instructions when the group exceeds the window. Address FR-021 separately from the list changes. Use the existing owned focus path in `src/campaign-cv-wording-editor.ts` and the workspace viewport conventions. Scope any grouping or styling to the proposed wording. No delayed recentering, extra focus activation, synthetic caret movement, text reduction, changes to shared button behavior or new state.

Start with failing mounted checks for both directions of arrival and a group taller than the window. Include an already readable field, a displaced viewport, an oversized field, lost ownership and the explicit return paths. Check the first painted result separately on a running desktop. A mounted geometry check cannot establish keyboard, pointer, spoken or installed behavior.

### Recovery before a paragraph is known

Keep the existing two deliberate actions. **Check saved CV wording** opens a read-only explanation for this draft. Present the vacancy title, its exact publication reference and the open draft revision. Associate the focused **Check this save** with the scope and the effect of this passive lookup. Clearly identify it as the latest recorded wording save for this CV, which may concern an earlier revision. Offer a way back. Hide editing commands without an editable paragraph. Do not select a paragraph by matching words, recent focus or current order.

Opening or canceling performs no receipt lookup. The next explicit Check uses the existing draft binding once. Keep an unresolved exact request on its existing exact lookup. Distinguish a successful lookup that returned no save, an unavailable or inconsistent answer, a pending request and a confirmed change. The existing native lookup can return no record when the store is absent. Say only what the check returned. Never claim that a save did not happen or suggest saving again on that basis. Once verified, replace introductory guidance with the actual paragraph context and result where safe. Preserve the existing receipt and source validation, accessible result, selection, reading position and deliberate separate continuation. No new storage or permissions.

## Check an unconfirmed Word file after reopening the CV

Implement [FR-023](spec.md#check-an-unconfirmed-word-file-after-reopening-the-cv) within `src/campaign-cv-draft-editor.ts`, using its existing file recovery, exact receipt checks, reader ownership and local render controls. The current `pendingMembershipFile` initialization and same-visit `filePending` hold serve different recovery cases. Recognize an ordinary current draft's verified `save_pending` projection as a separate passive Check reference. Use the same exact-reference validation of a pending result from **Review CV file**. Keep the original retained reference distinct from unsaved wording or order, and avoid imposing the local pending-operation hold on independent editing after a passive read.

Reuse `createNativeCvDraftService.checkFile` in `src/native-campaign-reviewed-material.ts` with its established wire shape. The native `check_file` in `src-tauri/src/campaign_materials/draft_order.rs` already verifies the exact binding and claim and returns the original document and Generated origin or an unconfirmed empty receipt independently of the live head. The existing draft and receipt validators establish displayed identity. No native command, permission, storage, eligibility, packet, export or History change is needed. Retire only the affected request and result on a new head or visit.

Start with failing renderer tests on the actual mounted Direct and Agent routes, reusing the authored and plain draft fixtures and the existing file-recovery and decision-key controls. Extend the earlier ordinary pending-result tests to require the deliberate action while retaining their protected reading, navigation and editing assertions. Keep membership and same-visit lost-Save tests and both History journeys. Verify the [cold and interrupted acceptance cases](quickstart.md#check-an-unconfirmed-word-file-after-reopening-the-cv) before independent visual and ordinary installed review.
