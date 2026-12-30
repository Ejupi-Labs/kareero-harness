# Feature specification · Return to a goal and inspect saved listings

**Status** Draft for independent review · 12 December 2026 · [Harness issue 71](https://github.com/Ejupi-Labs/kareero-harness/issues/71) · `return-to-goals-and-saved-listings`

A person returning to Kareero can open the intended goal, recognize what they saved there and inspect the right listing without changing their choice. A new user needs only a title to start. The desktop distinguishes work on this device from a request to an outside source and from work delegated to the Agent.

## User scenarios and testing

### US1 · Start or resume the right goal (P1)

A first visit makes **Create a goal** easy to find. On return, the next action belongs to the person’s actual work. An unfinished draft, an unresolved save and a confirmed goal need different actions.

**Independent test.** Start empty, save a title without an aim, create another goal, then reopen the first through earlier goals. Repeat with a held draft and an uncertain save.

1. Given no draft or saved goal, opening Today offers Create and explains that an aim is optional. Opening the form reveals the title label and focused field together.
2. Given a saved goal, returning to Today puts its title and Open action before secondary setup. Back from an earlier goal returns to that exact entry.
3. Given a pending, uncertain or conflicting draft, returning shows its actual state and valid recovery. Reopening the draft alone never tries a save.

### US2 · Recognize saved opportunities at a named goal (P1)

I can tell whether I am looking at my own entry, an observation from my browser or a saved provider reference. An empty collection cannot hide the records in another collection.

**Independent test.** Open a goal with a browser listing and a same-title manual listing. Leave the Panta collection empty, then make each source unavailable in turn.

1. Given a title-only goal, opening it shows its title, local status and saved sources without an empty aim panel.
2. Given mixed sources, each group identifies what was read. Both records remain accessible when Panta is empty or unavailable. Opening another goal never borrows these rows.
   When a vacancy from Panta has been assessed without saving a search reference, I can still locate its assessment. The empty reference summary describes only what I saved from search. It makes no claim about the shortlist.
3. Given a search or material review already in progress, reading another collection preserves that work, its recovery and the authority to continue or stop it.

### US3 · Review, defer and link separate records (P1)

I can leave a delivered listing in the Browser inbox, choose the correct goal later and see the outcome. I can also save a manual copy and decide separately where it belongs.

**Independent test.** Defer one received item, close normally and reopen the inbox. Link it to the earlier of two goals. Separately enter, review, save and link a manual copy. Exercise an uncertain outcome for each source.

1. Given an unassigned browser item, **Review later** leaves it waiting. Choosing a goal alone assigns nothing. One **Link to selected goal** links only the reviewed item.
2. Given a manual draft, review and return to editing preserve the text. **Save listing** creates a separate local record. Only explicit Link associates it with a goal.
3. Given an acknowledged save or link, the result identifies the item and verified destination beside the next action. An uncertain result offers the appropriate check and avoids a second write.

### US4 · Inspect a saved search result and return to it (P1)

In the Agent session I can search the saved records for this goal without asking a model. I can inspect either of two lookalikes without using one as my selected vacancy or losing other edits.

**Independent test.** Search by title and employer with another vacancy already selected. Inspect the manual result, return, inspect the browser result and return again. Repeat with delayed evidence, no match, a failed read and a removed row.

1. Given matching manual and browser records, each result has a distinct visible source and named inspection action. The full evidence belongs to the active goal and exact result.
2. Given an open detail, Back restores the original action, search terms and reading position. If that result has disappeared, focus returns to **Saved results**. A late detail response cannot replace the new view.
3. Given a failed search, retry the same local query without overwriting more recent typing. A successful empty search and unavailable data have visibly different outcomes.

## Edge cases

- Titles, employers, URLs and displayed dates can all coincide. Records remain separately identifiable. An absent value is explicitly unknown or omitted where optional.
- A goal page can fail after earlier pages succeeded. A response can arrive after a change of goal, a new search, Back, manual editing or an intentional focus or scroll change.
- Earlier confirmed work can coexist with an unresolved operation. A missing or changed record is distinct from a source that cannot be read. A listing may already belong to another goal.
- A long excerpt, a single unbroken address, a narrow window or enlarged text can push a decision away from the evidence. The label, outcome and control still need to make sense where the person continues.

## Functional requirements

- **FR-001 · Today.** Give an unfinished draft precedence, with its actual resume, conflict, in-progress or check route. Otherwise foreground reopening the latest known saved goal. Distinguish the latest successful read, a separate confirmed save and a last-known goal during an unavailable read. Never claim an empty device while checking or after failure. Keep Create available when permitted. Preserve comparison, Career profile, goal draft review, Listings, Browser inbox, Applications, Settings and artwork notice.
- **FR-002 · Create and return.** Keep title-only creation, validation, pending feedback, confirmed save, definite failure, unresolved save and deliberate discard distinct. Preserve edits, original request identity, earlier-goal paging, same-title disambiguation and retry for the failed page. Reopen by saved identity. Never silently substitute another goal. Keep current draft lifetime explicit.
  - Show a field problem after an explicit Save. Opening or resuming a valid draft alone must never validate, allocate or submit. When the person corrects the flagged field, retire the outdated feedback there, including its accessible description and matching announcement. If the edited field still violates a local rule, keep the applicable explanation visible. Editing the other field must not clear the problem. Keep the same input, focus, selection, raw draft and draft identity. A correction alone gives no save confirmation.
  - Treat one held Return or numeric keypad Enter on Create or Resume as a single opening gesture, even if focus moves into the form before key release. Keyboard repeats from that gesture cannot submit a goal or replay a request. Preserve a new deliberate Enter in the title, multiline editing and ordinary button activation.
  - After an intentional Save, show the full focus indicator and the field’s current explanation together when they fit. This includes Enter on an already focused title, an aim problem and a delayed field refusal. Prefer the whole group with its label and hint when space allows. Preserve a later reading position, selection or focus change. A correction while typing must not move the page.
  - A person can read a different part of a long title or aim using the field’s own scrollbar while Save is in progress. A late reply must leave that reading position and focus intact even if the page and caret never moved. Keep the current explanation associated with its field and preserve the ordinary outcome and retry rules.
  - If both fields have moved, preserve the visible field the person is reading, giving priority to the focused field. Account for the browser revealing an old caret when editing resumes. Any correction must stop on new input, focus, selection, reading intent, layout or ownership changes.
- **FR-003 · Goal workspace.** Lead with the saved title and any supplied aim, then saved opportunities grouped by source. Keep Agent session, document review history, campaign shortlist, other source choices and schedules discoverable. Label the fictional local search as an example. Preserve outstanding Stop, Check and review controls even when secondary choices are collapsed.
- **FR-004 · Local collections.** Keep Browser, manual and Panta records independent. Valid official campaign observations may share the same goal. Preserve their existing provenance and actions without counting them as Panta or making Panta unavailable. Present a source-specific loading, partial, empty, unavailable or ready state based on its own read. Keep accessible records and continuation controls if another read fails. Never infer an overall total from one collection or page. Separate unassigned records from goal membership.
- **FR-005 · Browser inbox.** Show receipt on this device, source, evidence and assignment state separately. Defer without writing. Require a deliberate goal choice and explicit Link. Agent entry offers only its current saved goal. Today and ordinary goal entry retain their broader saved-goal choice. Distinguish checking, linked, still waiting and unresolved. Retry only the proved current item and original choice. An unconfirmed choice [stays available on return](contracts/desktop-interaction.md#return-to-an-unconfirmed-browser-assignment) during the same run, with a deliberate way to choose another goal once a check proves the listing is still waiting. Browser receipt alone grants no goal, assessment or application authority.
  - On entry, keep keyboard navigation in the inbox. Bring uninterrupted arrival to the **Browser inbox** heading with one selectable result line in its readable text and **Browser inbox** as its accessible name. A prolonged read may first focus its visible progress. Someone waiting there must hear one complete [local read outcome](contracts/desktop-interaction.md#hear-the-first-inbox-read) for a listing waiting for a goal, an empty inbox or an unavailable inbox. A deliberate **Check again** identifies its own result, even if unchanged. Do not speak a stale read after departure or interrupt a later choice. A read neither assigns nor sends a listing.
  - When an uninterrupted read finds a waiting browser listing, structural reading and Tab must agree with the visible **Choose a goal** and **Review later** actions. Preserve any return action already in use and its route. Verify [the waiting exit after restart](quickstart.md#hear-the-waiting-exit-after-restart).
  - When Link, Check assignment or a deliberate retry finishes with the original user still waiting, speak the attributable outcome once with the next control. Include the goal when known. A bare Back or Check assignment is insufficient. Preserve Back to agent session, the current result on screen and the ordinary return route. Follow the [assignment feedback rules](contracts/desktop-interaction.md#hear-the-assignment).
  - Use [readable UTC saved times](contracts/desktop-interaction.md#hear-which-saved-goal-is-selected) to distinguish identical titles, keeping the complete saved reference when formatted times coincide.
  - Compare [the names people see](contracts/desktop-interaction.md#keep-the-chosen-destination-legible) in each native chooser, including its empty prompt. On an explicit choice show the full destination alongside the focused selector when they fit.
  - Preserve [a held or selected destination](contracts/desktop-interaction.md#read-the-destination-while-another-page-arrives) while loading another page. Verify the immediate choice with a real native popup as well as an arrow key.
  - In both listing choosers, a long option or duplicate goal title must not introduce horizontal page scrolling or cover the focus indicator. Keep full option names and the complete wrapping destination available before Link.
- **FR-006 · Manual entry.** Preserve the complete reviewed fields, correction, cancellation and explicit Save. Keep unassigned listing recovery and explicit Link separate. Preserve existing refusal, conflict and recovery safeguards. Use verified destination information only. Manual evidence remains user-entered and ineligible for selection, assessment and materials.
  - Open a previously unassigned listing with its destination selector or recovery action visible. Moving from a long list to the shorter decision must not be mistaken for later reading. Respect a real interruption and leave linking deliberate.
  - [Require a fresh choice](contracts/desktop-interaction.md#require-a-fresh-choice-after-each-listing-action) before a listing action can continue. Holding a key cannot start a second request or interrupt the requested arrival.
  - [Act on the current recovery choice](contracts/desktop-interaction.md#act-on-the-current-recovery-choice) only. Explain the consequence of checking local recovery, keep the current destination distinct from an older recorded action and preserve an occupied return name.
  - After a manual Link, Check or deliberate retry, let a waiting reader [hear the outcome and the next action together](contracts/desktop-interaction.md#hear-the-manual-listing-result). Include the intended or confirmed destination only with its correct qualification. Preserve later reading, the real recovery choices and separate Save semantics.
  - When I wait for my first manual Save, let me [hear that it is saved without a goal](contracts/desktop-interaction.md#hear-the-first-save) along with the next choice. I can leave it unassigned, return or link it deliberately. Preserve my later reading.
  - If [there is no goal I can choose](contracts/desktop-interaction.md#explain-why-i-cannot-choose-a-goal), tell me why, what I can do next and what stays saved. Preserve the current listing and the exact way back.
  - When the [next page fails](contracts/desktop-interaction.md#keep-the-page-result-and-retry-together), keep my valid choices and current destination. I can see and hear the reason with Retry even when my next attempt gets the same answer.
  - When I [change a modifier during a listing action](contracts/desktop-interaction.md#one-listing-choice-through-a-modifier-change), leave the next decision to me. A held key cannot open the next page, send another request or acknowledge the result.
- **FR-007 · Search.** Keep local saved search distinct from searching before a model turn, online discovery and Panta requests. Retain existing matching, ordering and combined bound. Announce loading, count shown, successful empty and failure. Separate a prior selection from the returned count. Label previous results when the new search fails. Preserve a newer query while recovering the original request.
- **FR-008 · Inspect.** Give manual and browser results distinct view actions. Show exact retained title, source, applicable time, full literal URL and available employer and excerpt. Preserve evidence as inert, selectable text. Withhold detail when identity or scope cannot be proved. Distinguish absence from unavailable evidence. Keep any eligible Use, assessment and packet actions separate from inspection.
- **FR-009 · Return and feedback.** Bind each result to its originating action, goal, record and current request. Separate feedback from long evidence. Keep the affected item and verified destination beside the continuing control. Preserve the current query, selected vacancy, assessment, packet, held text, selection and reading position. Respect later navigation, focus and scroll. Announce each meaningful change once.
- **FR-010 · Accessible layout.** Apply the [interaction contract](contracts/desktop-interaction.md) in light and dark themes, with keyboard and pointer, reduced motion, narrow windows and enlarged text. Keep names, headings and focus indicators visible and distinct. Keep the existing artwork decorative. Header mark sizing remains separate.
  - If a person reaches another action while saved goals are loading, keep that action visible through the [resulting layout change](contracts/desktop-interaction.md#keep-the-chosen-action-in-view). Do not undo later reading, change focus or announce the choice twice.
- **FR-011 · Authority.** Retain the ordinary local search update and all existing authority boundaries. Opening, inspecting, returning and retrying a local read never initiate an external search, model call, permission grant, approval or submission. Keep direct actions, approval for a particular action and existing delegation distinct. Preserve the active editor, application flows, recovery, guards and explicit stop controls.

## Key entities and scope

The [record and view state guide](data-model.md) distinguishes a draft, a saved goal, each source’s evidence, a search result, the selected vacancy and the view to return to. This redesign uses the existing local records. There is no new source verification, model, network service, storage migration, permission or employer action.

## Success criteria

| Criterion | Observable outcome |
| --- | --- |
| **SC-001** | At ordinary width and 600 × 480 at default text size, the reference first-use Create, held-draft Resume or saved-goal Open and its context fit before scrolling. A title-only save and an earlier-goal round trip reach the intended goal. Paging and failure controls retain their scope. |
| **SC-002** | The first goal exposes both linked records separately, including while another source is empty or unavailable. The second goal excludes both. Valid official-only and mixed collections produce the correct Panta subset, with no Panta action for an official row. No partial collection produces a global empty claim. |
| **SC-003** | One deferred item survives a normal restart. One explicit browser link and one separate manual save and link produce two distinct records in the intended goal after cold reopen. No additional write follows uncertainty without the existing deliberate recovery. |
| **SC-004** | Searching and inspecting both lookalikes returns to the exact originating actions with previous selection and edits intact. The missing-row fallback, failed read and later input cases preserve the correct view and disclose no other goal’s evidence. |
| **SC-005** | At both reference widths, forms reveal the first label, field and full indicator. Owned confirmations and their next controls are visible together for reference content. Long evidence and 200% text remain readable and reachable with zero clipped controls, overlapping focus outlines or page-level horizontal scrolling. |
| **SC-006** | The installed reader speaks distinct source and action names, one update per meaningful state, the detail heading and the restored position. Keyboard navigation, pointer operation, ordinary close and cold reopening succeed. Record actual speech separately from visible text and accessible names. |
| **SC-007** | Before and after local navigation and inspection, unrelated file, receipt, approval, selection and application identities match. Deterministic permission, stop, recovery and delegation controls record zero unintended operations. No extra search dispatch or material write occurs. |

[Design and verification plan](plan.md) · [Acceptance guide](quickstart.md) · [Tasks](tasks.md) · [Review checklist](checklists/requirements.md)

## Read each deliberate answer

After another explicit goal read fails in exactly the same way, the person waiting hears the current action and explanation once. After a later Tab to the original exit and a scroll, returning to the retry action reveals the complete outline and its reason together when they fit. This extends FR-006 and FR-009 without changing the saved listing, available choices, Link, session or ownership of later input.

## Keep my reading position through a resize

When a goal read fails, I can see which action its explanation belongs to. After I revisit that action, I can select, copy or press there, or move to the part I want to read. Resizing then respects my place. A fresh keyboard visit still shows the action with its explanation. This continues FR-006 and FR-009 on manual listings and Browser inbox, including the session goal where supported.

## Hear the result when I try the saved search again

**US4, FR-007 and SC-004.** A local read failed. I want to try that query again and hear whether my saved opportunities are available. If I wait on **Try again**, the [current result](contracts/desktop-interaction.md#try-the-failed-search-again) is my next reading position. From there I can inspect the first match, edit the terms or use the offered recovery. Keep any later typing, my selected vacancy and the correct originating goal.

**Independent test.** Compare an installed failed read, a further failure and a successful retry. Verify actual speech, focus and [the next deliberate action](quickstart.md#hear-the-retry-after-a-saved-search-fails). Holding one key never performs the next action.

## Hear a complete wrapped search answer

For a deliberate search or **Try again**, the [whole result](contracts/desktop-interaction.md#read-the-complete-search-answer) should be available on arrival even when my text settings make it wrap. Keep the existing action sequence and the original words. Check actual sound at the compact doubled size separately from visible and programmatic text.

## Find the browser handoff on Today

**US1 and US3 · FR-001, FR-005, FR-009 to FR-011 · SC-001, SC-003, SC-005 to SC-007.** The paired extension tells me to open **Browser inbox** in Kareero. After returning to the desktop I want to find exactly that action without working through a long history of goals. I may have a draft to recover first. I may also arrive before a transfer or with no goals at all.

- Keep one primary decision. Present the applicable draft action or saved goal and its own read status first. Offer a title-only start when permitted. Preserve the difference between confirmed, current and last-known work, including recovery when a read fails.
- Place one **Browser inbox** action first in **Saved work**, following the current decision and its read status and preceding expandable goal history. The visible explanation identifies a check on this device and leaves linking up to me. A local handoff implies neither an assigned goal nor an application. Keep the remaining local work, other goals and profile tasks easy to find, with no second copy for small screens.
- My place survives late goal reads. The browser action and its explanation stay together at keyboard arrival. If I have started reading elsewhere, respect the new position. A visit to Today makes no inquiry about the waiting listing. Opening the inbox deliberately is the first opportunity to read it. Returning from the inbox restores that exact action.

Use [the handoff contract](contracts/desktop-interaction.md#return-from-the-extension-to-today) and [the paired comparison](quickstart.md#find-browser-inbox-from-today).

## Keep one exit from opening the inbox again

**US3 · FR-005, FR-009 and FR-011 · SC-003 and SC-007.** When I hold Return on **Review later** or the inbox **Back** action, Today restores **Browser inbox**. That same physical press must not open it again or read a second waiting item. Require the same behavior on the keypad, including when a modifier edge interrupts the repeat flag. The next fresh activation must work promptly. Preserve the existing exit, goal navigation, choice and local receipt rules.

## Reach the inbox with the pointer and with enlarged text

**US1 and US3 · FR-001, FR-005 and FR-010 · SC-001, SC-003 and SC-005.** I can use the arrow drawn for **Browser inbox** to check a listing. I can also select and copy its explanation without opening anything. Enlarging text must not squeeze the goal title or ordinary action words into unreadable fragments alongside decoration or other destinations.

## See the whole inbox explanation on an empty Today screen

When I first open Kareero, I can start with one goal title or check for a listing sent to this device. At 600 × 480 with the standard text size, I can read both the question and its example, the single create action, the saved-goal status and the complete Browser inbox explanation without having to scroll. The help must make clear that I choose whether to link the listing to a goal. A check must not imply a listing exists.

On an enlarged screen I can scroll and move through the same decisions in the same order. Keep the existing requirements for selected text, truthful states, passive reading and complete focused explanations.

## Reach the next task from a saved goal

I can go directly from a confirmed goal to the agent session, its local saved-vacancy search or my document history. I can return to the same button and still find the source groups I left open. The [goal entry contract](contracts/desktop-interaction.md#continue-from-the-goal-heading) covers a long goal and independently loading sources.

## US5 · Carry the saved listing through preparation and return (P1)

I can resume the goal I chose after a Browser inbox visit, find the exact job without scrolling through the whole goal, inspect it and deliberately prepare its application. I can return to the same result or reopen the same saved goal after reading its document review history.

**FR-012 · Joined journey.** Integrate Today handoff, direct entry to local saved search from the confirmed goal heading, and the current application editors under the [saved-listing preparation contract](contracts/carry-a-saved-listing-to-preparation.md). Browser and manual inspection must identify equivalent local preparation choices. Preserve the separate explicit Agent selection and its application route. A manual listing remains eligible for the already approved Direct assessment and local document editor under the [entered-job contract](../prepare-an-entered-listing/spec.md). Agent Use and delivery eligibility remain governed by their existing source and authority checks.

**SC-008.** In a controlled linked Browser journey with same-title records and two goals, move from Today through the intended goal to local search, type while the session loads, inspect the correct Browser listing, prepare or reopen its local application, return through the original detail and results, and read History before opening the same goal’s search again. Require the exact goal, row, draft or saved version, source, return control and deliberate operation ledger at every boundary. Repeat the existing manual Direct and Browser Agent entry directions and the applicable compact, enlarged-text and listening comparisons. A successful local packet and a successful campaign History read establish their respective records separately.

### Continue from the searched listing to the reviewed application

**FR-012 and SC-008 extension.** From the personal Browser preparation opened through local search, a person can explicitly continue from the current reviewed Word pair to the existing same-goal Gmail preparation decision. Keep the original result, packet and prior Agent state until a separate confirmed switch. Cancel or Back returns to the exact current saved packet and through its original search route. Apply the [joined contract](contracts/carry-a-saved-listing-to-preparation.md#continue-from-the-searched-browser-listing-to-its-reviewed-application) and existing [attachment authority](../career-campaign-documents/contracts/captured-word-attachments.md#continue-from-the-personal-search-packet).
