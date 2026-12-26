# Desktop interaction contract

[User scenarios](../spec.md) · [Record identity](../data-model.md) · [Acceptance guide](../quickstart.md)

## Reading order and visual language

Keep Kareero, Workspace navigation, Today, Settings and the artwork notice in their current roles. Use the existing runtime mark, size and assets. Keep the entrance decorative, outside keyboard navigation and pointer interaction. Preserve its compact, reduced-motion and stop-on-input behavior. A route refresh must never replay it.

Use a warm paper canvas, a quieter raised reading surface, strong ink headings and restrained dark orange for the current decision. Use the existing dark palette and pale primary action in dark mode. Use one clear heading per view, short secondary text, tabular dates with timezone and fine rules between records. Put the prominent action on the task in progress. Keep Back, optional setup and alternatives visually secondary. State success, uncertainty and missing information in words. Avoid a separate bordered panel for every action or empty value.

At ordinary widths align the item on the left with its decision on the right when both fit. Keep paragraphs near 65–75 characters per line. Use one reading order at 600 × 480 and as text grows. Place the short item identity first, then the decision, then full evidence. Do not repeat controls to create a second layout. Keep source and time near the title. Long URLs, excerpts, selected goals and names wrap, with the entire value available for inspection. A long selected option needs an adjacent wrapping value if the native chooser clips it.

Use the current system type family, body text near 1 rem and headings clearly above body size. Target 2 rem page headings, 1.25 rem section headings and 0.875 rem supporting text. Retain the 3 rem minimum action height. Leave at least 12 CSS px between adjacent boxed actions and enough space around fields, labels and headings for the full 3 px outline and 3 px offset. Require text contrast of at least 4.5 to 1 and focus contrast of at least 3 to 1. Preserve system colors under forced colors. Let rows wrap or stack before controls collide. No overlay covers focused content.

## Today and goal creation

| Evidence | First action and nearby context |
| --- | --- |
| No saved work after a successful read | **Create a goal** with “A title is enough to start.” Keep optional profile and draft review separate. |
| Draft held in the open app | **Resume draft** shows the entered values. While saving, show progress and suppress a second request. A conflict retains the entries and an explicit exit or confirmed discard. |
| Unresolved goal save | **Resume and check draft** opens the original locked fields. Only **Check and try again** intentionally reuses the original request. Never describe that control as a passive read. |
| Known saved work | Show the title, date and **Open goal** together. Keep a different confirmed save visible under its own label. Put earlier goals, comparison and Create nearby. Group Listings, Browser inbox and Applications under Saved work. |
| Loading or unavailable | Keep Create available where permitted, and any known goal explicitly identified as last confirmed. Provide the appropriate retry. A known goal can be reopened by its ID. Never relabel it as the latest without a successful read. |

Draft state takes precedence over a saved row. Hold the first field and its label together when the form opens. Link validation feedback to the field, retain other values and restore focus only when the initiating action still owns it. On confirmed Save, show the saved title and Open with the outcome. Preserve the exact earlier row on Back, using its disclosure if that row is no longer available.

## Goal workspace

1. **Identity.** Lead with the goal name, local status and Back to Today. Keep [session, local search and document history](#continue-from-the-goal-heading) with this identity before the aim and saved groups. An optional aim uses the available reading width. Omit an empty aim panel. Keep outstanding checks and work requiring a decision discoverable without reopening setup.
2. **Saved opportunities.** Expose named groups for **From your browser**, **Entered manually** and **Panta search references**. Start independent local reads for the confirmed goal. Show status in each summary even when collapsed. For example, “From your browser · 1 linked” can sit beside “Panta search references · None saved”. Preserve open state and loaded rows while a different group updates. Label partial counts and keep Load more or a retry for the same page.
3. **Next tasks.** Keep the shortlist and listing tools available after the saved groups. Keep unassigned Browser inbox separate from linked items. Place manual entry, Panta, sources to verify and local schedule under their relevant labels. State which action would contact a source, preserve outgoing field review and distinguish geography applied locally. Keep any online discovery choice in its existing authorized route.
4. **Example.** Label the fictional listing as a local example before starting. An ongoing example exposes its original Stop waiting, Check, result and recovery. Preserve review withdrawal on leave. Do not replace a focused Stop on unchanged polling.

### Search references and assessed vacancies

**Panta search references** lists the references saved directly from search. Use “None saved” for a successful empty read. For a failed read keep the unavailable explanation and retry. A person looking for an assessed vacancy on the goal can expand the empty group for a cue to **Campaign shortlist**. Only give that cue when the shortlist is part of the same workspace. Saving and reopening a reference keeps the existing exact action.

Under **Campaign shortlist** use **Assessed vacancies from Panta** for the independently read decisions, including decisions that did not qualify. Name those assessments specifically if some are unavailable. Keep each decision, its provenance, eligibility reason and access to its materials. A search reference is optional on this path. Never add, infer or remove a reference, change a count, broaden a search or imply that an assessed vacancy qualifies solely because the title matches.

### Read a source summary and reach its recovery action

For **From your browser**, **Entered manually** and **Panta search references**, use the actual space the text needs. If the source and status cannot share a line, place the status below the source. Keep the indicator clear of both. The fixed labels must remain readable as words at both supported text sizes, including at a width above the compact breakpoint. Never squeeze a column to one or two letters per line.

On direct keyboard arrival reveal the entire focused control with its three-pixel outline and three-pixel gap. Include the short explanation and group identity when they fit. Give the control priority when the surrounding content is longer than the viewport. Cover summaries, first-page checks, later-page controls, the saved record actions and the shortlist’s own actions. Apply this on Tab and Shift+Tab. Keep the existing rules for deliberate scrolling, later focus or selection, an owned response, and passive restoration. No trapping, reactivation or repeated scroll correction.

Keep eligible Assess, Prepare and Use controls with their own source. Include the visible verb, title and source in repeated action names. Add employer, time or a stable distinguishing reference on collisions. Make the distinction visible and programmatic. Prefer readable source details before opaque identifiers. Same-title goals also need a date and a distinguishing reference when the date collides.

### Retry and return to a saved decision

If a full browser row would clip, try to show the same row’s title and distinguishing caption with the focused action. If that still cannot fit, keep the full action and outline visible. Keep the complete accessible name in every case.

When a focused shortlist check starts another read, move once to the shortlist heading before removing the button. Use the same rule for a failed first read and a partial result. Show the outcome without a second focus change. A stale button cannot start a read or redirect focus.

On returning from a Panta assessment packet, begin at the named shortlist heading when the departing panel owns focus. A delayed result can return to the exact original action only while the person has continued to wait there. Verify the goal, source, assessment, selection and publication again. If it is gone or changed, stay at the heading. Never transfer to the same position in a different row. Keep the earlier destination on an unrelated departure.

For these checks and the three source groups, respect a later primary press before it becomes a selection. Also respect either direction of selected text, deliberate scrolling including a wheel or touch gesture that ends at the earlier offset, and a focus change even if the person returns. Leave their destination, selection and reading position intact. Valid content may still appear. When an owned button disappears, preserve the existing passive keyboard fallback without scrolling or collapsing a selection. Never click, reissue a read, open a packet or restore an old interaction on release, resize or teardown. No change to the editor inside a packet.

### Keep the current reading position when a source changes height

Before updating a source group or the shortlist, note the active control in this goal and its position in the actual viewport. If it stays connected and a layout change alone would newly clip a previously visible outline, keep the same control at the same top within one CSS pixel, limited by available scroll range and the room needed for the full outline. Preserve horizontal position. If the browser already kept the control visible, do nothing. Never retrieve a deliberately clipped or offscreen control. Do not shift focus, disturb a selection or interrupt an active press. Apply the adjustment as part of the update, with no later corrective scroll.

A pending read can change the height of its own summary. When browser scrolling exactly compensates for that change, the focused control can stay in place while the scroll offset changes. Use the actual control and its position as well as input and scroll evidence. On an uninterrupted read, reveal the complete owned replacement even when it is taller. A later interaction or independent scroll still takes precedence, including movement back to the same offset.

### Return from Agent to this goal

After the existing departure checks allow entry to Agent, remember which of the three saved sources are open. Carry that choice only through this same-goal round trip. On Back, reread the same goal. Restore the groups as the page opens, including after a failed goal read and a successful retry. Let each source load independently. A later disclosure choice takes priority over a read. Return to the Agent opener when it still owns the return.

Maintain these choices on a return from local results or a listing inside Agent. Keep the existing in-session query and exact selected posting rules. Do not repeat a search or change a selection on Back. No new query persistence, expansion storage, permission or remote action. Fresh visits and other goals use their normal initial state.

## Inbox and manual decisions

| State | Outcome and owned continuation |
| --- | --- |
| Browser item waiting | Focus the inbox heading on open. Show received locally, role, employer, source and read time. **Choose a goal** starts without a selected goal. **Review later** returns to the invoking inbox control without linking. From Today or an ordinary goal, show the paged chooser. With no goals, explain how to create one while retaining the item. From Agent, offer only its freshly confirmed current goal. If missing, mismatched or unreadable, keep the item pending, explain the failure and offer Check or Back to the session. Never widen the choice or enable Link. |
| Manual entry | Focus **Listing title** with its label. Keep the complete posting URL and optional fields. Review shows the exact normalized values. Back to editing preserves the draft. Keep held edits through redraw and failed recovery. Cancel remains an explicit choice. A first successful Save leaves the item unassigned. When recovering a Save for an item already linked, show its verified state without offering another Link. |
| Choosing a goal | Preserve the chosen ID across paging. Show the item and destination beside **Link to selected goal**. Manual entry may suggest its originating goal only after that exact goal loads. Both flows require explicit Link. A hidden or invalid choice cannot submit. |
| Confirmed | Pair the item title, source and result with the next action. For example, “Linked to Materials research in Winterthur” beside **Back**. Use the verified goal label for that exact ID. If only the link ID is proved, confirm the link without guessing a title. When the origin is that same goal, offer a single return to it. Preserve other origins, including the Agent. |
| Browser link uncertain | **Check assignment** reads the intended goal and, if necessary, the pending inbox. Confirm an exact match. Only a matching still-waiting item permits an explicit retry to the original destination. Otherwise keep the outcome unresolved. |
| Manual Save or Link uncertain | **Check this save** or **Check this link** reads the original record. Allow retry of an absent save or the same still-unassigned link only under the existing recovery rules. A proved first link refusal can allow another destination after checking. Conflict, missing evidence and unreadable recovery never authorize replacement. |

Name a failed local read and its own retry. Distinguish unavailable recovery before first dispatch from a write that might already have happened. The manual **Check local recovery** path can make the first dispatch if recovery becomes available and nothing is pending. Explain that possibility before activation. A previously recorded action takes priority. Reading it never starts a different request.

## Saved search, focus and authority

Expose **Search saved vacancies** near the Agent session entry or through a direct named jump to its labelled field. Keep the local button distinct from **Search saved vacancies before asking the model**. Keep explicit source choices separate. Present a visible count and a named result list. Label a retained selection outside that count. Use “20 saved results shown” at the bound. Keep earlier rows identified when the next search is pending or unavailable. If the local update is unconfirmed, use the existing session readback before offering the same-request retry. A newer revision or conflicting request needs reconciliation. Never silently rerun a search.

Offer **View saved listing** for manual evidence and **View browser listing** for browser evidence. Include the visible words, role and distinguishing origin in each accessible name. Opening moves focus to the detail heading exactly once. The result supplies full evidence or an explanation and **Back to saved results**. Back restores the exact action and row position, with only the movement needed to reveal it. If the row is gone use the results heading. Never choose its same-title neighbor.

Keep later focus, selected text, typed terms and deliberate scroll through delayed updates. Preserve pending controls and busy feedback. An owned outcome and next action must fit together before corrective input for the reference case. With very long content, put a short outcome and continuation together and make the full values readable in normal flow. Keep the user’s current position when they have moved on. Give one attributable announcement per meaningful state change, including loading, count shown, empty and failure. Avoid duplicate speech from repeated status rendering.

When a delayed saved search changes groups, keep a forward or backward text selection on the same words. Use the surviving article even at a row, list or outer group boundary. If the selected passage within results vanishes or crosses rows that no longer stay together, show only the highlighted words as plain text labelled **Selected from earlier results**. Preserve direction and line breaks. Never let a nearby result, heading or action replace those words. Keep the current count and actions usable. The temporary passage has no controls, live announcement or storage. Remove it when the selection leaves it, collapses, opens a different view or the session ends.

Inspection makes no selection. Keep full URL and excerpt outside model summaries. Preserve any existing passive status reads without starting or resuming a turn. Keep reviewed per-action approval bound to the existing exact account, recipient, content and file choices. Preserve valid delegated actions and limits without introducing extra confirmation or extending authority. Preserve explicit permission, withdrawal, stop and check controls. Opening a view, returning to it or finishing a read must never initiate any of those actions.

## Hear the first inbox read

Keep **Browser inbox** as the visible title and accessible name of the level-one heading. On the initial read, show the current terminal sentence on its own body-sized line within that heading’s readable contents. Keep the existing wording for waiting, empty and unavailable results and let the sentence wrap at enlarged text. Keep one visible and selectable instance of the sentence, the title above it, and the listing title and source discoverable in their own reading order. At reference widths and text sizes, keep the full focus outline visible when the heading and result fit. **Review later** leaves the listing waiting without assigning it.

The initial result has one announcement route through the focused heading’s readable contents. The heading carries no second description or live publication of that result. Keep the title in the heading once. A deliberate structural visit to the heading may read all of its current visible text. The result remains available for ordinary reading and selection after an interruption.

On a fast first read, present the result immediately and focus the heading with its complete text in place. A prolonged read may first focus the existing visible progress. That temporary focus adds no tab stop. A waiting reader then reaches the same terminal heading. An immediate forward Tab reaches the next available control in this review. A reverse visit follows ordinary document order before and during the wait. Keep a fresh activation available after release of the opening key.

Only a still-owned arrival may finish that transition. Any later focus choice, visibility loss, deliberate scroll, selection or press wins, including a return to the same point. Keep the surviving control and reading position. Preserve selected or pressed provisional text until the passage can change safely, then make the current result readable without a later focus transfer. A held opening key cannot activate a newly available action. Clear the first-read sentence from the heading as a newer read, goal choice or assignment replaces that presentation.

Retain the existing action owner for a deliberate **Check again**. If the initiating action is replaced while still owned, use the next relevant action and exact result together. Repeating the same outcome belongs to a fresh read. Reusing an old completion or focusing a control again must never start another read. Do not rename a return button already in use.

Retire queued feedback on departure, disposal, a newer presentation or deliberate movement to another control. Preserve reading position, selection and pointer intent. Avoid a later focus transfer or unsolicited announcement after those actions, even if focus has returned to the starting point. Do not erase a newer publication which happens to use the same text. These rules apply to the shared inbox entry from Today, a goal and Agent. Preserve their existing return destinations, the Agent goal restriction, and all later assignment controls.

### Give the waiting action its final name

An ordinary waiting listing offers **Choose a goal** followed by **Review later**. A person reading the actions from the source line and a person tabbing onto them must encounter the same labels, including on cold return. When the initial read owns the arrival and the earlier exit remains untouched, expose the waiting exit with its final visible and accessible name from first insertion. Keep the two actions in reading and keyboard order. Do not solve an old spoken label by announcing the controls again.

While a read is pending, **Back** remains usable. A later visit, pointer press, selection or focus on this exit preserves the exact in-use control and its existing exit semantics. Keep the existing rules for leaving, blur, delayed reading, held activation and resumed text. A stale or detached invitation must have no effect. Review later goes back through the same entry route without linking the listing. Choosing a goal restores the ordinary Back action and, in a restricted session, **Back to agent session**. Do not change manual listing entry, assignment feedback or later Check and Retry outcomes.

## Hear the assignment

A successful local Link or exact readback confirms the visible goal and returns to the existing Back. Keep **Back to agent session** distinguishable on Agent entry. If the assignment remains uncertain, identify the intended destination without claiming success and offer **Check assignment**. Only an exact pending match may offer **Retry linking** for the original destination. Report the still-waiting state beside that control. Never retry on Check.

Use the visible action and the existing result as one accessible name for the owned continuation. Preserve the visible label at the start, including the ordinary return destination when applicable. Read the state and any goal qualification once. A description alone may be silent. A second live change may duplicate the result. Keep the original text available for ordinary reading. Restore the original name and status behavior as soon as the result no longer applies.

A response cannot take focus or change the name of an already occupied Back after a later choice. Preserve later focus, the current reading position, selection and pressed text. Keep ordinary attributable feedback when a still-current reply no longer owns the focus transfer. Disposed or superseded results cannot announce, rename another control or change the next page. Keep the saved goal picker, manual listings, all counts, existing evidence and authorization rules unchanged.

## Hear the manual listing result

A confirmation must say which goal received this manual listing. Use the same destination that was on screen for the approved Link, retaining its duplicate-title distinction. After a restart use only a verified label or the original saved goal reference. Preserve the difference between a newly confirmed link, a successful Check and a recovered Save of an already linked record. An unassigned Save still leads to its own choice. Never imply success for a refusal, a missing or conflicting record, an unavailable check or a possible retry.

When a person is waiting after Link, Check or a deliberate retry, put the visible continuation and visible result in one spoken name. Start with the visible action. Preserve **Back to Listings**, **Return to this goal**, **Check this link**, retry, refusal and conflict actions as applicable. Include the confirmed or intended goal where known and retain the visible recovery instruction. Do not speak an additional live copy. Remove the qualification when the action is reused. Keep one visible result in the reading order. Where space is tight, keep the full indicator and the beginning of the result together.

Respect a later reader, departure or cancellation. Keep a surviving control, a press or a selected passage intact. A still-current late result may provide ordinary feedback without taking focus, renaming a control being read or moving the reader. A replaced or disposed decision has no remaining authority. Retain the original request, exact readback, refusal and retry rules. No result or focus movement can initiate a request.

## Hear the first Save

From Today or a goal, an explicit Save records the listing without assigning it. After verification and recovery cleanup, a waiting reader hears **Choose a saved goal** and **This listing is saved without a goal** once in the same keyboard arrival. Keep the visible continuation first. Expose both pieces together on deliberate focus return while this is still the current outcome. Preserve the existing review evidence, recorded time, unassigned state and **Review later**. No second live copy, automatic goal choice or additional request.

The same fact applies to a matching unassigned Check or deliberate retry. Preserve the verified destination and accurate continuation if a recovered item has already been linked. Distinguish an unavailable check, lost reply, conflict, failed recovery cleanup and refusal from either success. Show only a valid next action. Clear the previous qualification before another decision. If the person has moved to Back, pressed, selected or copied text, scrolled or left, respect that choice. Keep the occupied control stable. A still-current late result can give ordinary status feedback without taking focus or displacing a selected passage. Disposal or replacement retires the old presentation.

## Act on the current recovery choice

A manual Save, Link or recovery decision replaces the previous invitation. Accept an action only from its displayed decision, under its original visible name and in its original controls. Hidden, inert, disabled, moved, replaced and disposed controls cannot read, write, remove recovery or navigate, even if they return to the same panel. A genuine retry still uses the original input. Retain the same conflict, refusal, record precedence and first-dispatch rules.

If the Link or deliberate retry cannot verify recovery, name **Check local recovery** with the visible consequence and intended destination. Say when there was no new request, when the next check could first send the original action, and when a missing retry cannot start a second request. Repeat the correct consequence if storage still fails. If an earlier record takes priority, identify that record and name its own Check with its state. Keep an uncommitted draft available. A local storage check alone cannot confirm a native receipt.

Keep one exit when a link to the originating goal succeeds. If the person is waiting, use **Return to this goal** with the result. If the person has already moved to **Back to goal**, retain its visible name and focus on that same button for this result. Either action returns to that goal. Do not append a live copy of an owned result or move the later reader.

## Require a fresh choice after each listing action

An uninterrupted press on a listing decision button activates that button once. The result can arrive while Return is still down. Do not let the same key repeat Check, Retry, the first local dispatch, a goal choice, another Link or an exit. Do not treat those repeats as later reading while waiting at the heading. Apply this through the successive controls within a manual decision and a Browser inbox assignment, including the restricted Agent route.

Use the actual activation and its matching release. Distinguish the keypad. Do not rely on an elapsed interval, the previous button remaining mounted or the duration of a request. Respect a fresh press, pointer input, a different key, movement to another control, presses over text and changed reading position. Preserve input composition, typing, multiline entry, the native goal selector and Space. End key ownership on window loss, hidden document, exit or disposal.

## Keep the full destination readable

Keep the native goal selector in Browser inbox and manual listings. Show its full option text to the platform, including the saved time and, if needed, reference. Let the closed field use the room available. Its internal text must not enlarge the page. Put the complete disambiguated choice in ordinary wrapping text above Link. At compact widths and enlarged text fit the full outline and gap on the field and the action, with the destination when it fits. Leave a taller destination readable in normal flow. Preserve native keyboard operation, the selected ID through paging, Agent scope, explicit Link and all guards against hidden or stale choices.

## Hear which saved goal is selected

A unique title is enough. For identical titles use the same local date format and explicit UTC time as saved work. Begin at minutes. Add seconds for choices whose displayed times still match and show milliseconds when the seconds still match. If two formatted labels remain identical, add the entire saved reference to each affected label. This includes equal instants spelled differently and times that differ only below the displayed precision. Never substitute a formatted timestamp for the actual saved identity or relax validation.

A new page can introduce a namesake. Recalculate the labels without changing the existing selection, restoring a cleared one or exposing a different Agent goal. Keep the native option, wrapping destination, Link description and receipt in agreement. Use that same label when the destination remains known after a failed Link. Preserve the established reference-only recovery when a verified label is absent.

## Keep the chosen destination legible

Compare the displayed labels on all loaded pages. For comparison only, apply Unicode NFC and the native option’s whitespace rules. Trim and collapse runs of HTML space, tab, carriage return, line feed and form feed. Count the route’s empty prompt as an occupied label. When it collides, qualify only the real goal. Repeat the comparison after adding times and after every reference fallback, including literal titles that resemble either suffix. Preserve every stored string, exact reference and timestamp. Keep the existing precision rules, explicit selection and Agent boundaries.

On the person's change to an available goal in the current, focused native chooser, show the complete indicator and wrapping destination together if they fit. Make only the necessary vertical adjustment, once, in the same interaction. If they cannot fit together, keep the full indicator visible and the destination readable by ordinary scrolling. Keep the current position when both fit in view. Do not steal focus or move a different view, held selection or later reader. A page response, retry, suggested choice, empty option, detached control or later resize cannot trigger this adjustment. Preserve keyboard and pointer access, current navigation, pressed keys and exact Link and recovery rules.

## Read the destination while another page arrives

Treat the destination and current progress as one pending goal decision. While another page is being read, a person can select a current option or read its destination. Keep the actual destination text node, endpoints and direction through a primary press or selection intersecting that passage. Wait for the matching release or cancellation and for any selection to clear before applying a held response. Cover a new namesake, an unchanged label and a failed page. Preserve an unchanged text node. Retain the current option or explicit clear across the reply, then apply at most once without extra reads or assignments. Leave Link unavailable during the wait. An exit, replacement or disposal cancels the pending presentation. Do not revive a departed control or take focus from a later reader.

Compare the native popup’s accepted choice with an arrow-key change. The popup may temporarily own keyboard focus. Reveal the current choice on that interaction only while the same visible chooser owns it. A canceled popup, different focus, hidden document, retired chooser, selection or later input may not cause a reveal. Do not poll, use a timer or repeat alignment after navigation.

## Open a goal choice from the list

Treat the activated unassigned row as the departing action even though it sits outside the decision controls. While it owns focus, move to the existing temporary heading before retiring the row and observing the reading position. On success reveal the selector and its complete indicator. Give an empty or failed result the same visible recovery as ordinary entry. Keep the established initial choice and identity rules. If the person has moved elsewhere, do not claim their position for the reply. A hidden, detached or replaced row cannot reopen a choice or issue an assignment.

## Keep the chosen action in view

A delayed goal list can push a focused **Back to listing** out of the window. Apply the same rule to the saved goal controls on manual, Browser inbox and restricted Agent entry. A new keyboard visit owns its own position. Measure the actual retained control and the complete outline before changing the status, choices or destination. If that change alone clips a previously visible outline, keep the same control at the previous top within one CSS pixel, limited by available scroll range and space for the outline. Keep the horizontal position. If the browser already kept it visible, leave it there.

Do not change focus, simulate input or restore an earlier owner. Leave a clipped or offscreen reader alone. Respect later scroll, wheel or touch, held text, selection, a window change, replacement, exit and disposal. Do not repair a layout repeatedly on later frames. Keep the existing rules for an action removed by its own result, the name of the current goal, ordinary retry, explicit Link and all Agent restrictions.

Protect a primary press over text that would be replaced. A release or cancellation belongs to its own pointer. Retain the actual selected nodes, endpoints and direction while the selection touches that text. Once the person lets go and the selection is clear, present the current result once, with no additional fetch. Leaving, replacing the choice or closing the view cancels any delayed presentation. A retired or replaced heading, a hidden or disabled group and a later reader cannot authorize an automatic focus transfer.

Only the current visible row with its own complete listing label may open that choice. Unavailable, hidden or retired More and Retry controls cannot read another page. Include an older valid row after paging and a replaced label in controlled checks.

## One listing choice through a modifier change

The [fresh choice rule](#require-a-fresh-choice-after-each-listing-action) still applies when a modifier is pressed or released while Return or numeric keypad Enter remains down. A later event for that held key can look like a new keydown even when the browser reports no repeat. Protect the current decision button or waiting heading only when the view witnessed the original uncanceled key and the modifier transition. Never infer a press from elapsed time or the modifier state alone. An ordinary repeat remains protected without a modifier.

Respect the other Enter independently, unrelated releases and an actual fresh activation. A changed modifier can end a pending announcement handoff. It cannot authorize another decision. A fresh key in the absence of an observed modifier edge follows the ordinary rules. Preserve native selection, editing, copy, composition and navigation. Release the matching key on keyup and discard held decisions on window blur, hidden document or disposal. An old view cannot suppress input in its replacement.

## Explain why I cannot choose a goal

A person opening the goal chooser can arrive at a button without hearing why there is no selectable goal. Keep the existing action label first. Give the waiting person the action and its visible guidance as a single focused result on arrival and deliberate return. Do not speak a competing live update. Use the existing action, without an extra stop or a new dialog.

- No saved goals leaves the listing unassigned. Explain how to create a goal in Today and return. If the current goal is excluded, distinguish no other eligible goal from more pages still available.
- When the first or a later page fails, distinguish the unavailable page, keep any valid earlier choices and offer the existing deliberate retry. A restricted session can check only its own goal. Never expose the unrestricted list in that session.
- A successful page with choices keeps the native selector, labels, selection, destination and deliberate Link behavior. A current selection cannot become invalid just because another page is unavailable. Clear a past association before further progress, a new result or a view change. Preserve ordinary accessible labels and status behavior elsewhere.

Apply the existing [fresh choice](#one-listing-choice-through-a-modifier-change) and later-reader rules. Preserve a new focus, scroll, selected text and pending press. Do not rename an already occupied return button to report a late outcome, revive a retired result or retry automatically. Leave the record, recovery, goal and session authority unchanged until a separate deliberate action.

## Keep the page result and Retry together

For an empty or unavailable goal choice, the waiting person must receive the current visible explanation once with the exact next action. A repeated failure after an explicit retry is a new answer. Its focused name still starts with the existing action phrase. A deliberate visit can read the action and current reason. A structurally correct name alone cannot establish that the result was heard. Check immediate and delayed desktop speech.

Keep one explanation and action in reading order. Even with earlier choices still available, the error belongs next to the retry action. Reveal both with clear focus when they fit. On shorter screens, keep focus and the beginning of useful guidance visible with natural scrolling to the rest. Preserve every valid earlier choice, the exact selected destination and separate Link. Do not lose the original exit, hide other work or move the reason after a later reader has taken control.

Settle any necessary progress reflow before observing the wait. Keep the existing interruption checks, including genuine motion on either axis and a return trip. A current, deliberate handoff may present its one action with the final name in place. Never replace or refocus an occupied later action to force speech. No timers, duplicate live message, extra tab stop, replay, added data access, permission, assignment or change to recovery.

## Hear an identical failure and read it again

The current explanation must still be heard on each explicit failure after a first or later page, including a session-scoped check. Do not equate name inspection, focus events, key echo or a message in a log with hearing the answer. Preserve the same button, handler, parent, position and exact following exit on a handoff. Never detach Back. Reinsert only the exact, still focused and available page action for a present waiting user. On replacement or interruption, preserve the current reader. No second stop, delayed reposition, synthetic press, extra lookup or assignment.

On keyboard return or an eligible resize use the same reveal as on arrival. If the full context is too tall, honor the visible, adjacent explanation that names this exact action. It must belong to this context. Ignore unrelated, hidden, replaced or stale text. Preserve direct identity and existing field explanations. The outline always fits when the control itself can fit with its clearance. In a short window with more space needed, the full explanation remains reachable by reading. Keep prior selection, destination, horizontal position, scroll clamping and later input intact.

## Read after a return to Retry

Only a deliberate focus visit to the current named action can start another resize reveal. Keep an untouched fitting result and its whole indicator together. An event reporting the same position after our reveal is harmless. Respect an intentional scroll horizontally or vertically, including a trip away and back. Keep the existing tolerance for rounding. A primary press, copy event or non-collapsed text selection after arrival releases that visit's resize permission even if the press ends, selection clears or no text is copied. Do not infer use of the clipboard from a key alone.

On a failed page with earlier options, keep the explanation below the retained Link and immediately before Retry. All visible text fits or wraps in its row. Preserve focus, visual order, option identity, the earlier selection, original exit, existing announcement ownership, cursor and command counts. Retain the current context and reveal behavior for unrelated controls, inactive or disposed views and later focus elsewhere. An unchanged session goal stays restricted to that one goal.

## Try the failed search again

**Try again** after a definite failed read requests the same failed terms, even if the person has typed new text. Use the existing goal, current session revision and ordinary new local request. Keep the chosen vacancy and newer input. Leave the existing separate unconfirmed procedure, passive check, same-request replay and newer-session handling intact.

Keep the waiting control connected and unavailable while busy. For an uninterrupted waiting reader, follow the same visible result as a directly submitted search. A slow read can first bring the existing loading paragraph into focus. On completion give the actual outcome focus once, without an intermediate move to Search or a simultaneous live copy. An identical new failure after another deliberate attempt must still be heard. Keep the result and continuation together at the reference size. Avoid replacing a paragraph that a person is actively reading with selected text.

| Visible outcome | Next Tab for the waiting person |
| --- | --- |
| Matches, including the capped count | The first result with its correct source action |
| No matches | Edit search terms |
| A repeatable failure | Try again |
| An uncertain update or conflict requiring reconciliation | Check saved search |

The former keyboard destination on a fast success was Search. An earlier test also expected a repeated failure to leave focus on Try again. Replace those expectations only for a person waiting for this explicit answer. Preserve their intent to keep the pending action stable, query exact and later input intact.

Later focus, navigation, a changed view, reading, a selection, deliberate scrolling or new typing wins, including after a return trip. Do not steal focus or scroll back for a late reply. When the original action disappears, leave a later reader on their own destination. If a replacement is needed for removed focus, preserve the existing quiet recovery. Never read a result as attributable to a superseded request. Holding the activation across a fast failure must neither repeat the local operation nor activate a newly available action. A fresh activation works normally. Leave ordinary editing and unrelated controls alone.

## Read the complete search answer

The visible outcome summarizes the new part of **Saved results**. Use an appropriately named level-four result heading under that existing level-three heading. Give an uninterrupted reader one complete result without a second live copy or a hidden substitute. A heading role cue is separate from the answer. Preserve the existing measure, weight, wrapping, zoom, focus outline and keyboard order. Do not abbreviate the explanation or count to force a single line.

Keep loading distinct from the final heading. A very short read should not wait for speech. Give a genuinely delayed read its visible waiting state, and replace it once when ready. Preserve the actual text and direction of a previous selection. A selected earlier message is identified as earlier and cannot masquerade as the active result. Retain all [retry rules](#try-the-failed-search-again), including uncertainty, held input and out-and-back reading.

## Hear whether a saved source is open

When reaching a saved source by keyboard, the person needs its name, count or load state and whether its records are open. In a Linux WebKit visit after linking an entered listing to its original goal, the focused native summary exposed the correct name and count. The accessibility binding reported an unknown role and no expansion state. Orca spoke the name and count only. This observation covers the closed control on that installation.

Use one native button per source with the existing accessible name and a clear open or closed indicator. Connect it to exactly its own rows using a unique document ID and `aria-controls`. Keep `aria-expanded`, body visibility and the indicator synchronized from the initial render through every activation and restoration. A normal click, Return or Space must toggle once. Do not introduce another Tab stop, a custom key handler or a nested control. Preserve the full focus outline, flex wrapping and compact reading order. Keep the count readable and its status announcement available outside the hidden content.

Closing a source removes its contents from the Tab sequence and accessibility navigation while retaining the loaded rows. A delayed or failed read in one source cannot change which sources are open or move focus away from a different control. Retain all current bounds on opening a listing, reading more, retrying and returning to the same originating goal. Restoring any combination of the three sources cannot synthesize clicks, start another read, steal focus or carry a selection to a different goal.

Check the three controls independently and together in mounted journeys. Check their unique targets, retained content, first and last Tab stops, failure recovery and deferred results while open and closed. Reopen Agent, saved search and document history with different combinations and check the same source states, original goal and entry focus on return. Compare ordinary and compact WebKit layouts with normal and doubled text, light and dark. On an installed build, hear the actual control and state, verify hidden and revealed rows, and exercise both keyboard and pointer input. Report missing reader or platform evidence separately.

## Get to the saved matches from the reopened search

At doubled text in a 600 × 480 window, returning through **Search saved vacancies** can show a blank field with the last result several screens below it. The restored session has the actual rows, but it does not supply the original local search terms. The person should be able to return to the job without guessing the query or running another search.

- Keep initial focus and the existing label on the local search field. For a direct search entry with existing matches in the confirmed current goal, put a compact action such as **View 1 saved result** immediately after the input. Make the cue visible near the field and the action the next keyboard stop, with a visible outline, correct singular or plural and the displayed match count capped at 20. Keep the validation hint and current field value. Do not invent a query, copy a model instruction, include the separately retained selection or imply that earlier results match new typing.
- Activation brings the first current saved match into view with its title and employer when they fit. Make the keyboard position clear and keep the first inspection action reachable. Do not select, inspect, apply, start another search, invoke a model or write anything by this move. Preserve typed terms, the explicit Search action and its Enter behavior. Loading cannot pull the reader back, submit on a held key or replace a selection. The action must belong to this session and its current confirmed matches. Do not expose it for a missing, stale, empty or failed result, another goal, or while a new search is outstanding. When a deliberate search completes keep the existing response focus and speech. Prefer to show the first title alongside the count when both fit.
- Exercise a restored single result, multiple results and a retained selection outside the matches. Cover delayed arrival after typing, changes of goal, no results, failure, stale activation, and normal entry without a search jump. Test by keyboard and pointer in light and dark at the two reference sizes. In the installed app follow the cue after document history and after a restart. Read the original posting, confirm one original search and no new operation on either jump. Keep the separate voice, held-key, source and recovery checks open until verified.

## Continue from the goal heading

A person with a long goal description or many expanded listings can reach the session, a local search or an earlier document without traversing those listings. Keep the three original source groups, their counts, individual retry, order and manual entry. A failed or slow source must not hide the routes.

1. On a confirmed goal, keep its title, local save information and **Back to Today**. Place one group of real controls immediately after the heading and before the optional aim and **Saved opportunities**. Use **Open agent session** as the primary action, followed by **Search saved vacancies** and **Document review history**. Show each once, in the same visual and keyboard order. Wrap the group naturally. Avoid sticky controls over the person's work. Preserve the full aim and keep **Add a listing** separate from saved results. Loading, missing and unavailable goals grant no entry.
2. **Open agent session** keeps its existing heading arrival. **Search saved vacancies** opens the same goal session directly at its labelled local search input. The first focus destination must be the field, without a second jump through the session heading. Use the existing goal visit, saved selection, loading, read failure and recovery behavior. Do not copy the query into a model instruction, change the separate model option, open a provider, send an application, start a turn or run a search on arrival. Reveal the focused control and label. Preserve typing and subsequent focus during a delayed read.
3. A deliberate search still requires the current session and a separate search action. An Enter or keypad Enter held through the jump cannot submit the field. Ignore repeats and composition. A fresh Enter after release runs the existing local command once. Retain the same terms, validation and result handling. An ordinary return from a tool must not replay the jump.
4. Keep unsaved-work checks on all three transitions. A refused, interrupted or superseded departure cannot open a stale destination. Back from the session or document history restores the exact entry control, goal and previously expanded source groups. Capture the groups when actually leaving. Reopen no extra group, even after an intervening return, and keep another goal independent. Keep the existing missing-goal recovery when reloading.

At 960 × 700 and 600 × 480 with ordinary and doubled text, compare the number of deliberate gestures to reach the session from the heading. Opening long groups cannot increase that number or move those controls. With an ordinary title and normal text show the actions before any scroll through results. Preserve the focus outline, wrapping, contrast and selection in both themes. Verify keyboard and pointer and check the actual spoken destination.

## Leave a goal with an unfinished CV and letter

I have typed answers for a saved listing. I should be able to check my work before leaving the goal, even when I folded the listing away. Apply this to Direct Browser and Panta application editors on the goal. The three heading actions and any other exit using the same goal departure must agree.

- Before leaving, let each live application editor with unsaved edits identify the affected job and ask for a deliberate choice. Make the decision visible and focus **Keep editing** first. Name the consequence and distinguish continuing to another view from going back to the listing or changing versions. Reveal the relevant group if needed. Neither a collapsed source nor an already open version choice grants permission to discard. Do not copy answers into another store.
- **Keep editing** cancels the whole departure. Retain the mounted editor, answers, selections, evidence, preview, versions and recovery state. Allow a person to continue working. Keep the choice reachable by keyboard, with the warning and full focus outline visible in compact and large windows. A held key cannot approve a discard or submit the destination. A detached or superseded choice cannot act.
- Apply a discard only at the actual departure. Each dirty editor needs its own current approval. A cancellation or failed check preserves all editors, including any earlier approval in this attempt. If the editor, answers, operation, goal or destination change, prevent stale departure. Keep existing CV wording and prepared search checks. Confirm the editor state again after any asynchronous decision. Enter once, only while the whole departure is current. Do not implicitly save, retry, export, make a request or acknowledge an uncertain operation. Protect a save in flight and retain the original pending check across reopen. Clean entry stays direct.
- Mount the real Direct application editor and type in it. Cover all three heading exits with the Browser source open and collapsed, plus a Panta editor and both editors together. Prove cancellation, continued editing, stale controls, later changes during another check, deliberate discard, normal arrival and Back. Check both save in flight and a retained pending operation. Preserve the existing Agent and local Back decisions. Verify the installed keyboard route with a real warning, continued work, discard and return. Confirm the destination, focus, values, lack of unintended commands and recovery.
