# Verify return to goals and saved listings

[Specification](spec.md) · [Interaction contract](contracts/desktop-interaction.md) · [Plan](plan.md)

Use only disposable synthetic data. Keep ordinary desktop observations, controlled failures, live assistive output and CI results separately attributable. Pin the baseline [desktop revision](https://github.com/Ejupi-Labs/kareero-harness/tree/ff4febfde1b317bfef4c4fb49151dbb6748500d6), candidate and exact package, browser, companion and receiver identities. Repeat affected checks on the final integration.

## Source checks and controlled fixtures

Follow the [build prerequisites](../../README.md#run-from-source). In the repository root use the pinned toolchain.

```sh
npm ci
npm run check
npm test -- src/main.test.ts src/browser-inbox.test.ts src/manual-listings.test.ts src/agent-session.test.ts src/vacancy-search.test.ts src/goal-search.test.ts src/search-return.test.ts
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --workspace --locked
cargo test --manifest-path src-tauri/crates/panta-source/Cargo.toml --locked --all-features
```

Run applicable [platform checks](../../.github/workflows/check.yml) and [CodeQL](../../.github/workflows/codeql.yml). Record versions, conditional skips and scanner scope. A green renderer job cannot establish installed scroll or speech.

Use controlled adapters and native fixtures for all permission, delegation, failure and uncertain-reply tests. Count calls by purpose and original request. Use no live provider, credentials, employer or application. Keep the ledger of expected effects below.

| Story | Control and required result |
| --- | --- |
| US1 | Delay Today, creation and history pages. Test definite no-write, conflict and lost acknowledgment separately. Resume preserves input. Only explicit replay uses the original uncertain request and produces one stored goal. Fail page two, retry the same cursor and distinguish same-title same-date goals. Back reaches the invoked entry. |
| US2 | Complete source reads in different orders. Fail one reader, a continuation page and then the combined search. Keep other collections usable and earlier pages labelled. With one browser item and valid official-only records, only the Panta group reports no Panta references. Interleave official and Panta rows, verify stable Panta order and preserve official provenance in Agent and the shortlist. Test wrong-goal, missing official source, malformed Panta, malformed official and unknown-provider rows. The affected read is unavailable, with no filtered success or new verification. Switch goals before completion. Preserve pending Stop focus, withdrawal and a single original dispatch through unrelated refresh and resize. |
| US3 | With two goals, enter Browser inbox from Today and ordinary goal detail and verify both choices. From Agent verify only its current goal and a return to the same session. Withhold that goal or return another ID and confirm no alternative, no Link, and no assignment. Hold a link, double-activate and move focus. Verify one intended call and no focus theft. Test exact linked, still waiting, different waiting, unavailable and changed destination. Manual cases include blocked recovery before dispatch, lost save reply, proved refusal, changed recovery, conflict and missing original. Verify each allowed Check, same-action retry or alternate choice against the [decision table](contracts/desktop-interaction.md#inbox-and-manual-decisions). |
| US4 | Include a selected third result with a saved assessment and packet, same-source collisions, a match beyond page one and more than 20 mixed matches. Check the cap, tie order, blank query, prior rows, loading, zero and unavailable. Retry the original terms after new typing. Change goal or return before detail settles. Test a changed digest, wrong goal, duplicate identity, missing row and superseded query. No foreign detail appears. Return reaches the original action or results heading. |
| All | Leave an editor active with unsaved text and a selection. Refresh an unrelated source, change width and revisit the route through its allowed return. Check the same live controls during refresh and the existing leave and recovery guards. In separate fixtures keep manual, explicitly approved and delegated states distinct. Exercise Stop, Check, revocation and stale approval. Count zero new grants, model turns, external requests, approvals, file writes or submissions from these presentation actions. |

For search, expect the existing local session update and compare all unaffected fields. Inspection and Back cause no selection or session mutation. Compare goal ID, selected vacancy, assessment, packet, held edits, document versions and hashes, receipt identities and any application state before and after. Use an existing controlled fixture for populated history. Do not infer preservation from empty collections alone.

## Installed journey

Use the [ordinary Linux distribution](../../tools/distribution/linux-install.txt) and [desktop runbook](../../tests/release-qualification/runbook.md) with a fresh ordinary-user profile. Compare the same content before and after. Begin with an independently verified local Browser v1 pair in an isolated test environment where the required handoff permission is already effective. Use the [supported synthetic listing](https://github.com/Ejupi-Labs/kareero-browser-extension#kareero-listing-preview). Keep unrelated networking off. Record exact receipt, operation and digest through authorized independent evidence. This journey exercises ordinary outcomes. Full paired recovery remains under [Harness issue 41](https://github.com/Ejupi-Labs/kareero-harness/issues/41).

1. **SC-001.** Start with no goals. Confirm Create and its context. Open and leave an unfinished draft, resume it, then save **Materials research in Winterthur** with a blank aim. Verify confirmation and Open. Create **Quality assurance in Zurich**. Return to Today and reopen the earlier goal. Verify the first action for each state before scrolling.
2. **SC-003.** From the earlier goal use manual entry to review a synthetic copy of **Research Associate, Materials** at **Linden Field Lab**. Use the supported posting’s full URL and excerpt. Go back to editing once. Save, then explicitly link to the first goal. Check the separate local confirmations before any corrective scroll. Verify the source and exact chosen goal beside the active return control. Close normally before the browser handoff.
3. **SC-003.** In the paired browser read the matching listing and explicitly send once. Record any missing permission as a setup limitation and keep grant testing in controlled fixtures. Verify one unassigned receipt. Open Browser inbox, use **Review later**, quit normally and reopen the same profile. Confirm the same unassigned item. Choose the earlier goal, inspect the destination and Link once. Capture confirmation with Back before any corrective scroll. Quit and reopen again. Keep the two source identities and the original receipt unchanged.
4. **SC-002.** Reopen the first goal. Show the Browser and manual records side by side or in reading order, with distinct provenance and times, and the scoped Panta state. Open both groups, inspect the complete evidence and return. Verify the second goal contains neither record.
5. **SC-004.** In the first goal’s Agent session run **Search saved vacancies** locally with “Materials” and then “Linden”. With only the two matching rows expect two results. Open each named inspection independently. Read to the end, return and compare the exact action, query, selection and scroll. Search with a term absent from the corpus and confirm the successful zero-result state. Clear the terms and confirm the recent-record behavior. Search the second goal for the same records and confirm their exclusion.
6. **SC-007.** Reconcile the explicit writes against the controlled and installed records separately. Verify no automatic grant, new provider request, model turn, assessment, application or extra link, save or submission. Keep the expected goal saves, explicit capture and link actions and ordinary local session updates distinct.

## Visual and assistive evidence

- **SC-005.** Record matched installed views at an ordinary reference window near 1280 × 940 and at 600 × 480. Record actual content bounds, display scale and text scale separately. Exercise both themes at 100% and 200% text with keyboard and pointer, reduced motion and normal motion. Record which supported control produced the measured text scale. Check forced colors where supported. Use a long unbroken URL, missing employer and excerpt, long names, wrapped feedback and enlarged controls.
- Capture Today, creation, the named goal, source groups, inbox before and after Link, the first manual field, manual confirmation, Agent results, detail and Back. Measure the label, control, complete focus indicator, owned feedback and visible area in one coordinate system before corrective input. Compare every edge, contrast and overlap against the [layout contract](contracts/desktop-interaction.md#reading-order-and-visual-language). Check Tab, Shift+Tab, Enter, Space and scrolling. Deliberately move only focus, select text or scroll during a delayed read in separate cases. Verify that each later choice survives.
- **SC-006.** Use a known speaking control with the installed reader. Record runtime versions, actual names, roles, descriptions, focus, platform events and speech separately. Hear loading, count shown, successful empty, recoverable failure and retry, the two result names, detail heading, Back and the link result. Use a controlled accessible fixture for failed reads and record its scope. Compare assisted and unassisted normal close and cold reopening. Missing application tree, unavailable speech or abnormal exit keeps the applicable installed claim open under [Linux accessibility](https://github.com/Ejupi-Labs/kareero-harness/issues/39).

Report each criterion as passed, failed or incomplete for the exact tested build and platform. Include matched synthetic frames and sanitized counts. Distinguish a controlled substitute from an observed installed outcome. Keep private diagnostics out of contributions. Remove only owned test registrations and fixtures after normal closure and record cleanup.

## Selection across a delayed search

1. While awaiting a local result, select the prefix or suffix of the chosen vacancy through its row, list and outer group boundary. Exercise both directions with the first, last and only record crossing into or out of matches. Verify exact selected text, reading position, focus and direction. An unchanged passage stays on its article.
2. Select across the heading for a retained choice and part of the title. Make it rejoin the matches. Also reorder two selected rows, remove a duplicate reference, and return no matches while copying a disappearing row. Preserve just the original words, line breaks and direction if the underlying text changes. A temporary passage has an earlier label, no actions or live region and adds no result. Include literal markup and wrapped text.
3. Clear or change the selection, enter detail and leave the session. Check removal and ensure a later selection is untouched. Verify one genuine search, no extra native action, no persistence, unchanged captured evidence and the expected current count. Repeat in the mounted desktop at a narrow width with enlarged text.

## Correct a goal field

1. Open Create a goal from Today by mouse, Return and Space. Check the first focused field, no validation, no request and no saved record. Repeat at compact size and double text. Save a blank title once and verify one applicable explanation on the field. There must still be no create request.
2. Edit the aim and return to the title. Keep the title problem. Correct it by typing, paste and composition. Check for the normal hint and no stale error, invalid state or status. Keep caret, backward selection and scroll in a long field. Switch to Today and resume. Verify the raw text and current feedback before saving.
3. Exercise whitespace, line breaks where supported, overlong values and a server field refusal. After a changed invalid value, describe the current constraint. Preserve the refusal on unchanged input. Changing one field must not dismiss a problem on the other or erase unrelated live updates. Do not speak a new announcement for each keystroke. Recheck on Save and verify the exact request, conflict and unresolved retry behavior independently.

## Held key at the editor boundary

From Today use a single physical Return press long enough for repeat, once on Create and once on Resume. Repeat with keypad Enter, a populated draft and an uncertain Save. Before release and again after release require no new submit, validation, creation or retry. Check the actual focus, text, request counts and unchanged data. Release and deliberately press Enter again. Require the normal single validation or explicit save behavior with the same draft identity. Compare a short press, Space, a pointer click, another control, multiline editing, composition, departure, window blur and remount. Exercise a real compact desktop and measure repeated keydown as well as keyup.

## Visibility of a new field explanation

At 600 × 480 and 960 × 480 with default and double text, deliberately submit a blank title from the field with Enter. Repeat with a delayed title validation refusal, an aim problem and the Save button. Record focus, ring clearance and the painted explanation. Make the field and its reason fit without the hint in a separate case. When the pair cannot fit, keep the focus indicator visible and the explanation reachable. If focus, reading position or selection changes before a delayed response, require no unsolicited movement. Confirm correction, editing and retry still work.

## Scrolling a pending field

Use a long title and a multiline aim. Submit with Enter in the title and repeat with Save. While read-only, move only the aim’s vertical position or the title’s horizontal position, without a wheel event or page movement. Check refusals for each field. Require the current explanation without returning to an earlier focus or scrolling either the page or the field. Check the same cases without later movement, an explicit scroll using a wheel or the keyboard and leaving the editor. Distinguish tests with simulated field offsets from behavior with an actual scrollbar.

## Check the settled lines

Compare the same visible lines at reply and after the browser has finished revealing the caret. Cover both fields displaced, an active field with the caret at each end, a refusal above the visible aim, and a field already outside the viewport. Change focus, selection, pointer, wheel, keyboard input, page, active request, and window size individually during settlement. Each later choice wins. Verify no retained correction on leaving the form or after disposal.

## Find an assessed vacancy

Use a goal with an official vacancy assessed via Panta and no search reference. Reopen it directly. Read the collapsed reference summary and expand it. Locate the assessment by its own heading in Campaign shortlist. Confirm that the same decision and materials are reachable and the empty group offers no vacancy action. Check the focus outline, names and copy at compact dimensions and increased text scale. Compare a standalone search within Agent session, where the cue to an adjacent shortlist would be out of place.

Repeat with a search reference alone, both records with matching titles, neither, an ineligible decision, a different goal and independent read failures. Reverse the order of the two replies and retry each failure in isolation. Distinguish inaccessible from empty. Confirm source counts, decision identity and exact return controls, including when a decision has no available materials. Compare the stored references and decisions before and after the read. No synthetic reference, extra lookup or application action may occur.

## Inspect a source status at enlarged text

Open the same goal at 600 × 480 and 960 × 480 in normal and doubled text. At the larger width with enlarged text, reproduce an empty manual group beside unavailable Panta references. Check the browser, manual and Panta groups in loading, empty, ready and failed states. Inspect the complete source label and status, measured line wrapping and the disclosure mark. No overlap, single-letter column or horizontal scroll.

Use real Tab and Shift+Tab from above and below. Open each group and reach its recovery action at the lower and upper edges. Include manual continuation and first-page failure, a reference, a shortlist assessment and the shortlist retry. Before any corrective input capture the entire painted outline, ordinary focus identity and short explanation when it fits. Activate one retry, then try departure, selection and deliberate scroll before another reply. Confirm that neither a later owner nor a newer reading position is displaced. No extra invocation on focus, resize or restoration.

## Return to a saved application decision

1. At doubled text and 600 × 480, Shift+Tab between two actions beside a saved browser listing. Include same-title rows distinguished by date and by receipt. Inspect the complete focused action, its own caption and title when they fit. Try a genuinely long identity.
2. Fail the shortlist read and activate **Check saved shortlist again**. Repeat from a partial list. Check the heading at activation, then let a successful, empty or failed result arrive. Confirm a single request, no body focus and no second jump. After departure or replacement the old button must be inert.
3. Enter a Panta assessment packet and return. Withhold the shortlist read. Verify a normal return to the original action, then a different publication, a removed row, a new owner and departure followed by return to the heading. Repeat with forward and backward selection outside the changing rows, a primary press before any selection, wheel away and back, touch, scrolling keys and loss of window focus. Check both the updating source and another choice. Repeat the reading controls during each source group retry. Record focus, text selection and scroll on arrival, settlement and release. Verify no second action or late focus on teardown.

## Keep the current position as sources change

- Open a saved goal and reach **Load more linked listings** at the lower edge. At 600 × 480 with doubled text compare the loading summary, scroll offset and action top before and after the waiting update. Fail the page immediately, on the next frame and after a delay. Check that the entire taller retry and its outline fit when the reader has stayed. Repeat with a genuine wheel, touch, scroll key, scrollbar, selection, primary press and later focus.
- Retry a partial and a failed shortlist. Move to **Open Panta search** while waiting. Return content large enough to hide that control, then try shorter and failed replies. At both text sizes and widths compare the target, outline and top before the reply, on arrival and after paint. Include native scroll anchoring, an already visible result, scroll limits and a deliberately clipped or offscreen later control. Repeat on the three independent sources. Observe without corrective input.
- Compare all eight open or closed combinations across entry to Agent and Back. Include direct return, a visited listing, search and return from results, unsubmitted terms, and a failed goal read followed by a successful retry. Vary source read order, failure, another disclosure before settlement and later focus. Verify one read per source on each successful goal opening, no search replay and unchanged selection. A different goal or cold opening starts independently.

## Hear whether a listing is waiting

Use a paired local Linux desktop and Firefox with a disposable profile, one harmless test listing and a reader active before launch. Record the package and process identities, actual viewport, window focus, control names and roles, visible state, reader output and captured speech separately. Use a known spoken button as a positive control. The original [installed desktop](https://github.com/Ejupi-Labs/kareero-harness/commit/7063caf14e5f53ecb0f8c12d863a3afb84afa40e) spoke the heading alone on opening the inbox and after a normal reopening despite the visible status.

Compare a fast return with an artificially held initial read. On the fast case capture the first focus event, the accessible heading name and the exact visible result as its description. On the delayed case capture the progress owner and the single terminal transition. Listen for the full outcome once. During each interval test immediate Tab, reverse traversal, held Return with a modifier, a real fresh activation, a pointer press on progress, selection, blur and departure. A focus that has deliberately moved must stay put. Count reads and deliberate rechecks independently. Repeat a failed read and an unchanged recheck. Inspect the heading after continuing into goal choice. It must not describe a previous outcome.

1. From Today, open Browser inbox before delivery. Listen through the empty result and press **Check again**. Repeat to prove one update per deliberate recheck. Simulate an unavailable reader of local data in a controlled fixture and verify recovery to unchanged and changed results. Keep that evidence separate from a real empty store.
2. Review one listing in Firefox. Use one deliberate local send and a separate explicit status check. Open Browser inbox and allow uninterrupted speech. Expect one waiting outcome with the heading still focused and the visible title and origin intact. Tab to **Choose a goal** and **Review later**. Defer, close normally, reopen and inspect that exact listing. Confirm no second delivery, no assignment or application, and no extra status request from the desktop read.
3. Repeat through a goal and the goal-limited Agent route. Check the original exit targets. During a delayed read, move focus, return, hold a pointer press, select text, scroll and leave in separate comparisons. Check a superseding presentation, an unmounted view and a fast completion before progress. No old result may interrupt the later task or hide the current result. The ordinary controls must still work.
4. Exercise **Check again** with real keyboard input, including a held Return and a fresh press. Capture one owned response with its new action. Compare at 600 × 480 and a wider client. Verify readable text, visible focus, no duplicate update and no new reads from revisiting a control. Distinguish an utterance interrupted by the next deliberate key from missing speech during a quiet wait.

## Hear the Browser inbox result

Enter from Today and a saved goal with two similarly named destinations. Separately enter from Agent and use only its own saved goal. Compare direct Link, a lost reply followed by exact confirmation, uncertainty, a conflicting assignment, a still-waiting exact item and one deliberate retry. Cover missing or malformed evidence. Count assignments and passive reads. A later Check or focus change must never link the listing.

At a fully visible 600 × 480 client and a wider window capture keyboard and pointer, initial and enlarged text, light and dark. Separate desktop-decoration occlusion from clipping inside the client. Verify every focus edge, a readable listing, the destination, state and return control. With a working reader capture through quiet settlement before other input. Confirm one complete, correct spoken outcome with the continuing control. Verify Back, including Agent, the next Tab, re-entry and absence of stale naming. Compare visible text, computed names, live changes and actual speech separately.

Repeat during delayed responses with later keyboard focus, a return to the same control, a held press, a backward selection, scrolling, departure and disposal. Keep meaningful visible feedback without interrupting the newer task or changing the occupied control's name. Include manual-listing recovery, goal paging, Review later and cold reopening as controls. Record controlled rendering and installed local persistence separately.

## Hear the manual continuation

Start the screen reader before opening Harness. Save a manual entry, defer its assignment and restart. Choose the earlier of two identically titled goals, verify the spoken destination on Link, then listen without further input. Reproduce the bare **Back to Listings** after the visible link confirmation. Compare with a real Browser assignment. Repeat from the originating goal. Verify the complete name starts with the visible return action, includes the correct destination and state once, and is gone after return. Record focus events, audio, the exact stored identity and request counts separately. Keep a reader started after launch as a separate observation.

Exercise a lost reply followed by Check, refused Link, exact pending match and deliberate retry, changed recovery, conflict, unavailable reading and recovery after restart. Include backed and unbacked destination labels, a separately recovered Save, ordinary unassigned Save, and redirection to the original goal. At compact and wide widths with normal and doubled text in both themes, compare focus and scroll after the waiting and interrupted responses. Include a later Tab and return, wheel round trip, held or selected text, Back and disposal. No duplicate announcement, automatic retry, assessment or change of listing is allowed.

## Recheck the active decision

Use the manual flow from Today and a goal. Interrupt storage before the first Link, while retrying and with a different recorded action. Record the visible and spoken consequence each time. Check with recovery still unavailable, after it returns, after the record changes and when an expected retry is missing. Compare exact saved listings, recovery and request counts. Only a verified empty store before a first dispatch can let that check start the original action. Require a separate choice for each other check and retry.

Retain a reference to each prior action in the renderer tests. During a delayed reply, after replacement and after disposal, reattach and invoke it again. Repeat with renamed, hidden, disabled and moved controls. Expect no effect. Use the current control once to confirm the positive case. Compare a waiting return with a late confirmation after already moving to Back. Include text held during Check and a draft held behind an older record.

## Hear Save before choosing a goal

1. From Today and separately from a saved goal, use a synthetic manual listing with a title, an employer, a full original address and a short excerpt. Start the desktop reader first. Review and Save. On the [earlier revision](https://github.com/Ejupi-Labs/kareero-harness/tree/ac2424fa516048197901d18eb814d6b4f5a7a69e) compare actual speech with the visible save result. Require the complete [unassigned outcome](contracts/desktop-interaction.md#hear-the-first-save) before another key, then Tab away and return. Check the visible text, computed name, live events, actual focus, four focus edges and saved values independently.
2. Compare brief and held Return or keypad Enter, pointer, immediate and delayed Save, speech on and off, 600 × 480 and 960 × 480 with both themes and text scales. Delay completion across a primary press, second drag, selection, copy, wheel, Back, leaving and returning to the same position, another view and disposal. Check selected text, endpoints, scrolling, current evidence and the absence of an extra focus transfer or stale name.
3. Defer the assignment and reopen. In separate fixtures include a lost reply, matching readback, different record, failed local recovery, explicit retry, already linked item and unassigned result. Require the applicable action, no false success and exact calls. The successful first Save makes one local listing, zero goal reads or links and leaves no replay request. Check, reading, dismissal and focus cannot add another record or assign one.

## Hold Return through a listing result

In a real desktop view, hold Return on manual Link through an immediate failure with the listing still unassigned. Reproduce the unintended Check and second Link, then repeat with the reply delayed until after key repeat starts. Verify the destination visibly, by ear and in the record. Observe one Link, the correct Check and no retry before release. Deliberately press again, then verify the exact original action and counts. Include a success, a refusal, a held Check, the pre-dispatch storage warning, an explicit retry and Save. Compare normal Return and keypad Enter.

Repeat with Browser inbox from Today, a goal and Agent. Use synthetic reads, delayed replies and an uncertain assignment. Count reads separately from assignments. Try Tab, another key, mismatched keyup, scroll, selection, blur, hidden page and departure while held. No old press can authorize the next choice. Check normal typing and the native selector separately.

## Inspect the saved goal picker

Compare Browser inbox and manual listing review with a short title, a long unbroken title, matching titles with distinct saved times, and matching titles at the same time. Choose with the keyboard, page to more goals, verify the selected ID and full wrapped destination, Tab to Link and Shift+Tab back. Include a pointer choice, no selection and the one-goal Agent case. Compare the document width with the viewport, full option labels, complete focus edges and selection at rest in a 600 × 480 client and a wider window at both text sizes and themes. A visible horizontal scrollbar or a lost lower edge fails even when the field's own box fits. Preserve the original before frames and repeat the spoken assignment cases.

## Compare goal times by ear

Start with a short distinct goal and load a second page that contains the same title as the selection. Compare the old timestamp spelling with the localized date and UTC minute in the workspace. Test identical, different-minute, same-minute, same-second and finer-than-millisecond pairs. Verify full references for remaining ties. Repeat across a UTC day boundary and with an explicitly cleared choice. Inspect both native choosers, wrapped confirmation, a refused or lost Link and the successful receipt. Compare the exact goal ID at dispatch and after reopening. On Agent entry a namesake outside the current goal remains unavailable.

## Keep the chosen destination legible

Use both listing routes, a manual save and a restricted Agent. Include titles that differ by repeated spaces, a tab or composed and decomposed accents. Match a literal title to the empty prompt, a qualified time and a full reference including spacing variants. Compare native labels and actual voice before and after paging, a cleared selection, Link and recovery. Confirm only a real, explicitly selected ID is dispatched.

At compact and wider widths with normal and doubled text, select by keyboard and pointer. Before Tab, compare all four focus edges and the wrapped destination with the available height. Verify no unnecessary scroll, retained horizontal position and an oversized destination. Then Tab to Link and back. Hold More and compare a late page, clear, retry, prior reading, a later wheel or key, selected text, replacement, departure and disposal. Confirm zero extra requests, assignments or focus changes.

## Read the destination while another page arrives

In the manual, originating and browser routes start More and hold a primary pointer on the wrapping destination. Resolve with a namesake, a distinct title and a failure. Compare a different release, a matching release, cancellation, a press growing into a range, forward and reverse selection and a range that touches both status and destination. Before release verify the same text node, selected characters and disabled Link. After release check that the option, destination, description and availability agree. Repeat when leaving and when clearing the choice. Record read and write counts.

Use an actual native popup at compact doubled text. Accept a different goal by pointer and compare the complete outlined field and destination with keyboard Down. Check dismissal without a change, subsequent reading, window loss, a stale selector and the restricted Agent. Capture the selected value before Tab, on Link and after returning.

## Arrive from an unassigned listing

From Today use only physical keys to reach Listings, Tab to the first unassigned listing and open its goal choice. Capture the selector at rest before any further input, then the first Down, Link without activating it and reverse Tab. Repeat from a late row below a long listing, with a pointer, from a goal and just after saving. Compare failure, empty, retry, a later focus change, scroll or selection during the read, paged goals, Back, disposal and a stale row. Measure both viewport axes, every focus edge and actual choice. Retain the full browser and Agent controls. Use the complete mounted app at compact and wider sizes in both themes and text scales.

## Move to Back while goals load

Hold the saved goal read until the heading is focused. Tab to **Back to listing** and capture its outline and viewport top before and after the response. Repeat from a saved manual row, a new manual save, Browser inbox and a restricted Agent session using the available Back. Exercise successful, empty, failed, retried and paged reads. Compare compact and wider windows, light and dark, ordinary and doubled text. Include pointer input and actual physical Tab and Shift+Tab.

Verify the [retained control](contracts/desktop-interaction.md#keep-the-chosen-action-in-view) and its name, exact top when newly clipped, full outline, browser scroll, destination and operation counts. Repeat with a deliberately clipped action, later movement, a held press, a backward selection, an away-and-back scroll, loss of window focus, cancellation and disposal. The result cannot restore the first action, add a read or issue Link. Check a delayed result after the focused action has changed and the distinct case where the initiating More disappears.

Select part of **Checking saved goals…**, then extend the range into the heading. Compare both directions. Hold a primary press before a range exists and try an unrelated release, then a matching one. Check that the selected nodes, direction, contents and focus remain intact and that clearing the hold exposes the result once. Repeat with failed and empty replies, an earlier heading replaced in place and disabled or hidden ancestors. No spinner may remain indefinitely after the current hold clears.

## Change Shift with Return still held

1. On a clean synthetic desktop, Save a manual entry from Today. Keep Return down until **Choose a saved goal** is focused. Capture the visible action, status and any pending recovery. Press and release Shift, still holding Return. Capture both transitions before releasing Return. On the [earlier implementation](https://github.com/Ejupi-Labs/kareero-harness/tree/ac2424fa516048197901d18eb814d6b4f5a7a69e) the chooser can open and immediately close. Require no automatic choice, preserved focus and one Save. Use a fresh press to open it.
2. Repeat with keypad Enter, a modifier already down before the opener, an unmatched release, a canceled opener and independent keys. Compare plain holds, immediate and delayed replies. Cover Check, Retry, manual Link, local recovery and Browser inbox from Today, a goal and restricted Agent. A fresh action can recover the same original operation. A held opener cannot start a second request.
3. Exercise Tab, changed reading position, selected text, typing in the manual fields, native goal selection, Space, composition, blur, hidden document, exit and replacement. Compare small and wide desktops, both themes, ordinary and enlarged text, with and without a reader. Verify the four focus edges, record, recovery, actual speech and request counts separately. A keystroke consumed by the reader cannot prove application behavior.

## Hear why there is no choice

1. Start a desktop reader before opening a fresh profile with no saved goals. Save a synthetic listing manually and activate **Choose a saved goal**. Previously only **Back to listing** was spoken. Check the visible instruction to create a goal in Today, the unassigned state and the return action as one understandable result. Revisit and leave deliberately. Repeat with Browser inbox and verify the original source.
2. Compare an excluded current goal, an excluded first page with another available, an unavailable initial page, a failed continuation, recovery on a deliberate retry and a restricted Agent goal that cannot be confirmed. Compare each visible prompt, return name, next action, focus outline, exact reads, selection and actual speech. A fresh successful choice must preserve the existing native goal labels.
3. At 600 × 480 and 960 × 480 with both themes and ordinary and doubled text, exercise pointer, Tab, Return and keypad Enter, holds, a later reader on Back, selection, copying, actual scrolling, a new status and exit before a delayed response. No interruption of later reading, duplicate announcement, automatic retry, new goal, extra save or link.

## Check an identical reply and an earlier choice

1. From manual entry and Browser inbox, choose a goal, request a second page and return a failed read. At 600 × 480 with doubled text the progress update could move the page by 50 pixels. The button then had no reason in its name and the reason was above the window. Repeat at 960 × 480, both themes, ordinary and doubled. Confirm full outline, adjacent visible reason and one actual utterance with the current action. Check an empty list, excluded goal, first failed page and a restricted Agent read too.
2. Fail the exact same deliberate retry twice, then succeed. Compare the next action on arrival and deliberate return. Check no automatic second read, duplicate status, lost original exit or stale action. Keep the same selected option and visible destination, including when deliberately changed during the wait. Verify a separate Link only when explicitly chosen.
3. Compare brief and held Return, keypad Enter, a witnessed modifier change, pointer, queued scroll, genuine motion away and back, a later focus on Back, copy, held selection, updated invitation, exit and replacement. Inspect focus events, displacement, native calls and actual speech separately. Later reading must remain undisturbed.

## Return after a partial goal failure

1. Hold a valid earlier choice, fail More, fail the identical deliberate retry twice, then recover. Repeat first page and session-only reads. Compare direct speech, reentry, the same handler and exit, selected option, destination, read counts and an independent Link. Test no new handoff on a later focus, changed invitation or detached replacement, including an out-and-back reader, selected or held passage and release.
2. With the ordinary footer collapsed, Tab to Back, scroll until only the end of the error is visible and Shift+Tab to Retry. At 600 × 480 doubled the manual and Browser reasons previously began at −46 and −52 with the button visible. Check both at normal and doubled text, compact and wide, light and dark. Measure all outline sides, full fitting text, horizontal position, vertical limits, a legitimate resize and a later deliberate change. Include direct first page results, a missing or unrelated explanation, and other controls.
3. Listen to the current action and full reason once per requested result and deliberate return. Compare a real desktop reader with recorded keyboard input and visible positions. Preserve earlier selection and original Back, wait ownership, no extra requests and the ordinary successful handoff.

## Resize after reading a failure

1. On a manual listing and a Browser item, fail the first page, a page after selecting an earlier choice and a second explicit attempt at that page. Include the single permitted Agent goal. Go to Back and then Shift+Tab to Retry. First leave the result untouched. Compare resize with the same-offset event left by the focus reveal. Confirm the whole group when it fits.
2. Repeat after a primary press on the action or reason, release, copy, an active or ended selection, touch, navigation or a scroll on each axis including away and back. Check the same field value, action, original exit, focus, selection, last position, no repeat speech and unchanged read and Link counts. Include a new visit, an unrelated control, focus elsewhere and disposal. A separate deliberate Link must still use the chosen goal.
3. At 600 × 480 with doubled text a real Copy or held press allowed a later resize to 960 to move the page from 792 to 770. Compare actual desktop events, placement and speech. At 960 the message about more saved goals sat beside Link. Check its own row before Retry on both sources at ordinary and doubled sizes, compact and wide in light and dark. Compare before and after independently.
