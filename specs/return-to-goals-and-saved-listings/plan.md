# Implementation plan · Return to a goal and inspect saved listings

**Status** Draft for independent review · 12 December 2026 · [Specification](spec.md)

## Summary

Keep one route owner and the existing goal-bound services. Change the hierarchy within the current desktop shell. Present the active task and local status together. Expose saved sources before optional setup. Add passive browser evidence inspection alongside existing manual inspection in the Agent session. Verify four independently usable increments on the same records.

## Technical context

The desktop uses TypeScript, the existing DOM renderer, CSS, Tauri 2 and Rust. Retain the current dependency locks, typed adapters and native stores. Use the [repository toolchain and checks](../../README.md#run-the-checks) and existing Vitest fixtures. Target supported desktop builds. Record Windows, Linux and macOS results independently. Establish the installed comparison on Linux ARM64 with disposable synthetic data.

Keep local reads independently recoverable. Avoid one collection gating another, repeated reads on focus or resize, searching per keystroke or replacing mounted editors on background completion. Preserve the bounded result set and paged readers. No new process, data format, transport, permission, model context, storage or migration.

## Constitution check

| [Principle](../../.specify/memory/constitution.md) | Before design and after interface review |
| --- | --- |
| I · Verified behavior | One journey from Today to the chosen record and back. Each story below has a separate comparison and stopping point. |
| II · Local authority | Existing native readers and exact writes remain authoritative. Uncertain, refused and saved states have separate recovery. No new decision is inferred from presentation. |
| III · Evidence | Pin source, build, actual package, OS, reader, scale and companion. Separate controlled, installed, accessibility and CI results. |
| IV · Independent acceptance | Written approval precedes product work. Both implementation leads, Architecture, Product Design and independent QA review the exact combined candidate and applicable evidence. Revalidate head, base, assembly, artifacts and companion pin before merge and publication. Repeat checks affected by a change. Release requires the separate approvals and recovery record in the constitution. |
| V · Naming | Name runtime files, tests and fixtures for their behavior. Use synthetic content in contributions. |

No design exception is needed. Reopen written review if an implementation needs new authority, storage or a changed interface. Rollback restores the previous presentation over the same records and recovery identities.

## Project structure and delivery

Use [research decisions](research.md), [record and view state](data-model.md) and the [desktop interaction contract](contracts/desktop-interaction.md) together. Put shared layout rules under the affected component classes. Leave header, global control geometry outside these surfaces and other editors untouched.

1. **Today and goal return.** In [main.ts](../../src/main.ts) and [styles.css](../../src/styles.css), derive the first action from draft, confirmed, recent and read states. Keep stable focus keys and native goal IDs. Respect pending saves and page cursors. Preserve the [goal contract](../001-local-career-goal/contracts/local-goals.md), header navigation and [entrance behavior](../../src/entrance.ts).
2. **Goal workspace.** Separate saved Panta rows from request controls in [vacancy-search.ts](../../src/vacancy-search.ts). In [vacancy-reads.ts](../../src/vacancy-reads.ts) validate the mixed [native response](../../src-tauri/src/vacancy_service.rs) before projecting the goal’s Panta rows. Keep the provider-specific get and keep checks strict. Preserve official campaign records in existing Agent and shortlist paths. No changes to the query or source verification. Keep one mounted owner for the Panta read, selection and outgoing review. Present source summaries from [browser-inbox.ts](../../src/browser-inbox.ts) and [manual-listings.ts](../../src/manual-listings.ts) under the same confirmed goal, with independent reads. Reuse a loaded first page on expansion. Keep the [shortlist](../../src/campaign-shortlist.ts), [schedule](../../src/local-search-schedule.ts) and [local example](../../src/goal-search.ts) independently reachable.
3. **Inbox and manual entry.** Group evidence, choice and local confirmation within each existing flow. Use [browser records](../../src/browser-listings.ts) and [manual records](../../src/local-manual-listings.ts) with their own writes, readbacks and guards. Keep [Agent inbox entry](../../src/main.ts) limited to its freshly resolved session goal. Retain paged choices from Today and ordinary goal entry. Carry the original route and control through return. Update the affected group after confirmed linkage without changing the goal on the person’s behalf.
4. **Agent inspection.** In [agent-session.ts](../../src/agent-session.ts) expose saved search directly within the session. Extend the existing local inspection view. Pass the goal-scoped browser reader from the existing route owner. Join a browser summary to one exact observation using [the existing browser identity](../../src/browser-listings.ts) and the current goal. Reuse the scoped manual detail call in [local-agent-session.ts](../../src/local-agent-session.ts). Leave [native search and action eligibility](../../src-tauri/src/goal_agent/tools.rs) untouched. No implicit Use, model input or assessment.
   Preserve a selection inside the results during keyed reconciliation. Validate both endpoint positions and compare the selected text before restoring it. Follow the [earlier passage rule](contracts/desktop-interaction.md#saved-search-focus-and-authority) only when the original words cannot remain together. Keep the passage outside the list and any live status. Reuse the existing selection cleanup lifecycle.

**Integration boundaries.** Preserve the mounted control and withdrawal rules of [stable search](../stable-search-controls/spec.md), the [landed saved search](../goal-agent-session/spec.md) and [manual search issue](https://github.com/Ejupi-Labs/kareero-harness/issues/31). Coordinate shared routes and styles with any active material editor changes. Verify the actual combined tree with its editor and application guards. Keep [header sizing](https://github.com/Ejupi-Labs/kareero-harness/issues/53) separate. [Linux accessibility](https://github.com/Ejupi-Labs/kareero-harness/issues/39) supplies a qualified speech environment. [Paired recovery](https://github.com/Ejupi-Labs/kareero-harness/issues/41) owns the full desktop and browser round trip. [Listing preview](https://github.com/Ejupi-Labs/kareero-browser-extension/issues/14) owns the toolbar design. Preserve Browser v1 and pin the actual paired builds. Independent evidence remains necessary for each.

[Acceptance guide](quickstart.md) · [Tasks](tasks.md) · [Review checklist](checklists/requirements.md)

## Field correction during goal entry

Keep validation in the [existing draft rules](../../src/local-goals.ts). Reuse those rules on a changed field with an existing error. In [goal entry](../../src/goal-entry.ts) update the problem and description on the existing control. Keep the page, form and action nodes stable. Remove a stale live message only when it belongs to that field. Reserve new live validation announcements for an explicit Save. Preserve ordinary Enter submission, and check opening from Today with the keyboard for accidental submission. No new native operation, focus jump or saved data.

## Keyboard activation across editor entry

A button can open the form on keydown. Auto-repeat can then reach a newly focused field or action before keyup. Track that specific opening key while it is down, scope suppression to its own repeats in the editor and clear the tracking on release, a new press, loss of the window, departure or disposal. Handle the main and numeric keypad Enter keys. Leave ordinary typing, composition, pointer activation, Space and explicit Save untouched. No elapsed-time threshold or change to the request.

## Validation after deliberate submission

Re-evaluate the field’s visible bounds after rendering the current reason on an owned submission. This includes a submit that returns to the same focused element. Use the existing viewport clearance and absolute scroll helper. If the entire group is too tall, consider the field with its reason before the field alone. Retain the same element, selection, reading-position and late-result checks. No extra focus event or duplicate announcement. Leave unrelated controls and per-keystroke correction alone.

## Reading inside the editor while Save is pending

Record both rendered goal fields and their horizontal and vertical offsets when entering the pending state. Treat a displaced field as later reading intent when deciding who owns the focus and reveal request. Limit this additional comparison to the active editor. Preserve the existing request, result, selection and page ownership checks. Keep an accessible destination if the pending action itself is replaced.

## Settled position when editing resumes

A browser can reveal an old caret after the first paint of the editable input. Compare actual lines on the next paint for the same retained form only. Prefer the visible active changed field when more than one field has moved. Permit one bounded correction for a browser-induced jump. Retire on new input, pointer, touch, wheel, key, focus or selection change, blur, resize, a superseding request, changed owner or disposal. Leave unrelated views and later reading alone. Do not retain a polling loop or move focus.

## Distinguish the two Panta collections

Use the existing separate reference mount in [vacancy search](../../src/vacancy-search.ts) and retained assessment projection in [the shortlist](../../src/campaign-shortlist.ts). Adjust the [headings and empty-state guidance](contracts/desktop-interaction.md#search-references-and-assessed-vacancies) at presentation only. The standalone search tool has no adjacent shortlist. Preserve all reads, response validation, local identity and permission boundaries. No new data, navigation action, request, write or permission is needed.

## Fit summaries and recovery controls to their text

Use the existing saved opportunity group, current workspace focus handler and measured reveal in [workspace-focus.ts](../../src/workspace-focus.ts). A fixed window breakpoint alone misses enlarged text when a long status consumes the available width. Let the source and status wrap as units, keeping the indicator independent. Track first-page Retry and shortlist controls on the same focus path as their siblings. Limit context to the immediately relevant decision. Leave nested application editors and unrelated history controls with their existing owners.

## Return focus only to a still-owned decision

Reuse the reading position checks and exact publication comparison. Mark a later primary press as a change of reading intent, with cleanup on settlement or disposal. Handle first-page and partial shortlist checks together. Keep the normal packet return separate from a passive result after later activity. Use the shortest fitting browser identity beside its own action without changing accessible names or eligibility.

## Preserve what the person is reading

Bracket saved source updates with a measurement of the actual active control, viewport and document scroll root. Reuse the current reading position checks for later input. A browser can compensate for layout before delivery of the scroll event. Do not mistake that compensation for a deliberate departure. Preserve an already visible later owner on reflow without taking its focus. Keep packet internals and unrelated history controls under their existing owners.

Reuse the listing routes’ in-memory expansion state for a trip from a ready goal through Agent. Capture it only after the current leave guard succeeds. Reuse the same goal read and retry on return. Do not cache rows, post a search or introduce persistent state.

## Browser assignment feedback

Apply the [assignment feedback rules](contracts/desktop-interaction.md#hear-the-assignment) to the terminal outcomes of `link` in [Browser inbox](../../src/browser-inbox.ts). Reuse the existing action guard, ownership and reading-position checks in [the listing workspace](../../src/listing-decision.ts). Prepare the single continuing name before moving focus. Scope the association to the rendered item using identifiers unique to this workspace. Keep Agent’s full original exit name when the button itself only displays Back. Restore the original association and status behavior on replacement, ordinary rendering and teardown.

Limit the extra presentation to an owned outcome from the browser listing. Avoid live and focused announcements of the same result. Preserve unowned feedback and the existing navigation and native boundaries. Do not change the assignment comparison, saved-goal selection, manual flows, durable state, retry eligibility or focus target to make speech work.

## Browser inbox arrival

Reuse the mounted decision and read ownership in [Browser inbox](../../src/browser-inbox.ts) and [the listing workspace](../../src/listing-decision.ts). Give the existing heading one visible terminal line in its readable content and name the heading by its visible title alone. Use the existing body text and focus styles for the result, including text enlargement and wrapped content. A mounted live region and a preassociated heading description both missed the initial result in installed Orca. An isolated WebKitGTK comparison with Orca read the single visible line within the heading on immediate and delayed entry. A description accompanying that same content repeated the result when the reader knew the prior focus.

Keep the existing longer-wait progress, early tab order, held-key guard and ownership checks. Preserve provisional text until a selection or press permits replacement, and retain later focus and scroll position. Enter goal choice, assignment or a fresh **Check again** through their existing owners and result presentation. Keep the change local to initial Browser inbox entry, including any result styling. This work uses the existing local commands, receipt, browser permission and storage format.

Check [ordinary reader output](quickstart.md#hear-whether-a-listing-is-waiting) separately from controlled renderer checks. Use the tested platform and a known speaking control. An inaccessible or silent comparison remains open.

### Preserve the waiting exit through a screen reader visit

Reuse the existing inbox owner, controls and route callback. Prepare the waiting invitation with its final name off the live view. Publish it only at an owned initial arrival without an occupied return control. Keep the genuine Back action on its original path when already used. On replacement or goal selection, retire the waiting invitation so a previous node cannot leave a later view. Preserve existing focus, held-key, text selection and result ownership. Limit changes to the browser decision and its mounted tests. No new native operation, permission, delivery, storage or browser protocol is needed. Apply [the installed speech comparison](quickstart.md#hear-the-waiting-exit-after-restart) separately from the mounted controls.

## Native goal selector at larger text sizes

Keep the [destination contract](contracts/desktop-interaction.md#keep-the-full-destination-readable) local to the shared listing picker in [the workspace styles](../../src/styles.css). Compare native rendering before choosing a rule. The border width alone can conceal overflow from selected option text. Keep the existing wrapped destination, labels and native menu intact. Avoid clipping the page, the field's focus indicator or any sibling. Do not change goal identities, timestamps or the review and Link sequence.

## From an unassigned manual listing

Keep the [unassigned row transition](contracts/desktop-interaction.md#open-a-goal-choice-from-the-list) in [the manual listing flow](../../src/manual-listings.ts) and its existing [decision workspace](../../src/listing-decision.ts). Reuse the temporary heading for a departing choice and the focus and position checks at settlement. Do not acquire a new owner just because the old row disappeared. Keep the row's exact listing and the ordinary post-Save entry, goal page and retry behavior.

## Keep a later goal action visible

Use the existing [workspace focus measurement](../../src/workspace-focus.ts) at the [saved goal chooser](../../src/listing-decision.ts). Scope the check to the current controls and the synchronous update that changes their layout. Retain the reader's actual focus and recent interaction. Cover both listing entry points and restricted Agent access. Reproduce the [delayed response](quickstart.md#move-to-back-while-goals-load) before implementation. Coordinate status replacement with the existing pointer and selection checks. Release listeners on retirement.

## Keyboard changes inside a listing decision

Use the existing lifetime of `src/listing-decision.ts` and the physical Return or keypad Enter reported by the keyboard. Associate the witnessed opener and any modifier edge with that key only while it is held. Check that the opener survived cancellation before treating another event as inherited. Keep the existing per-event distinction between an inherited repeat and genuine later input. Scope prevention to active, connected decision buttons and their waiting heading. Leave fields, native selectors, ordinary shortcuts and independent readers alone. Do not retain input across views or serialize it. The two listing adapters and their recovery behavior remain unchanged.

## Keep an empty goal explanation with its next action

Use the existing goal read, focus transfer and visible result in `src/listing-decision.ts`. Check the exact current page, action and waiting reader before associating the explanation. Keep the existing manual and Browser inbox return names, including the restricted Agent label. Retire the association before changing the status or reusing its button. Preserve the selection and disclosure rules, list cursor and explicit retry. No new read, subscription, storage, platform dependency or permission is needed.

## Present the next action with its final reason

Use the single chooser in `src/listing-decision.ts` with local listing styles in `src/styles.css`. Keep the current action and visible explanation consistent at the instant of focus. Separate an owned result from a later reader of the same view. Preserve each action's exact handler, invitation, current page, session scope, keyboard lifetime and original return. Avoid an intermediate focus when the page settles. Place the existing feedback by its retry action when earlier choices remain. Keep the selector, chosen destination, Link and label intact. Keep progress reflow inside the original decision and establish the existing reading checkpoint after it. Use the existing focus reveal and status policy, with no platform or native changes.

## Keep a repeated result available on return

Use the existing chooser handoff in `src/listing-decision.ts`. Preserve the exact page button and listener. A blur followed by focus on the same connected control gave only key echo on desktop WebKit. Only a genuinely new answer to the waiting page action can remount that action in place, in one turn, with its final name in place before focus. Honor the existing checks through imminent focus. Preserve the exit, ordinary reading, selection, held input and release. In `src/workspace-focus.ts` retain the existing context when it fits. When it cannot fit, allow the matching adjacent explanation inside it to serve the actual named action on a fresh reveal. Keep unrelated contexts and behavior unchanged. No new timers, global listeners, storage, operations or permissions.

## Release a listing resize without changing the read

Use the existing focus lifetime in `src/workspace-focus.ts`. Restrict this change to a listing action named by its current local result. Track both scroll coordinates at the settled reveal. Release its resize ownership independently of the capture used to decide a pending response. Use ordinary document and window events, removed on disposal. Keep existing wheel, navigation, touch, scroll, focus and exit rules. No other workspace, new request, asynchronous correction, storage change or new authority.

In `src/styles.css`, let the direct result inside the listing actions occupy its own full row. Preserve wrapping, legibility, control order and the normal measure of text outside those actions. Reuse the current action and result nodes, names and status rules.

## Follow a deliberate retry through its local outcome

Reuse the saved-search path in [the session view](../../src/agent-session.ts) for the [failed-query action](contracts/desktop-interaction.md#try-the-failed-search-again). Bind focus ownership to the actual initiating control and request. Keep failure terms separate from the current input. Coordinate the pending control, ordinary slow-read transition and final paragraph with row reconciliation so a removed retry never briefly speaks Search before the answer. Preserve the existing fallback for an interrupted read. Keep input handling local to its activation. No new operation, permission, persistent state, source, model call or transport.

Use [mounted tests](../../src/agent-session.test.ts) for timing, repeated failure, later readers, exact local requests, near-identical results and held input. Keep the previous pending action and query checks when revising focus expectations. Compare real keyboard and audio on the installed build separately.

## Give the visible outcome its own structure

Use the existing result builder and styles in [the session view](../../src/agent-session.ts) for the [complete outcome](contracts/desktop-interaction.md#read-the-complete-search-answer). Retain the list heading, item structure, original strings and direct and retry ownership rules. Keep previous selected message nodes identifiable and out of the active heading sequence. Verify one answer, the next control, position, busy transitions and the computed CSS in the actual desktop.

## Connect the extension instruction to the desktop decision

Work in [goal-entry.ts](../../src/goal-entry.ts) and the Today rules of [styles.css](../../src/styles.css). Keep one structural order across sizes. Update only the existing variable regions for goal choices, read feedback, earlier rows and creation. Keep the Browser inbox control stable across those updates. Preserve the focus contexts tracked by the [desktop](../../src/main.ts). Do not change the header, artwork, document editor, Agent route, source or browser transfer contract.

The pending read in [browser-listings.ts](../../src/browser-listings.ts) returns the whole observation and receipt. Its result has no currently selected browser profile. Keep the existing deliberate boundary. Reuse the current inbox route, its normal fresh read and its existing focus and held-key handling. No data migration. Reverting the presentation must leave local records and permissions untouched.

Verify the mounted route first, including its negative call counts. Compare both stock packages together after the renderer, native and independent reviews. Rerun the affected checks after joining any desktop navigation or focus changes.

## Carry only the exit activation to Today

The mounted comparison reproduces a second read because the inbox guard is disposed before the initiating key is released. Extend the handoff work narrowly to [main.ts](../../src/main.ts) and, if required, the exit wiring in [browser-inbox.ts](../../src/browser-inbox.ts) and [listing-decision.ts](../../src/listing-decision.ts). Reuse the current Return identity and modifier rules. Identify the exit by its actual role and lifetime, never by translated text. Keep the desktop owner bounded to the restored control and its current route. Do not repurpose the entry press or install a global debounce. Preserve held-entry, draft recovery and document leave guards. No native changes.

## Separate the arrow hit area from selectable help

Change only the Today layout in [styles.css](../../src/styles.css) and the related destination markup in [goal-entry.ts](../../src/goal-entry.ts) if necessary. Reserve a real gutter for the existing button indicator. Avoid placing selectable text over it. Size the reading columns from text-scaled available space. Bound the illustration's layout allocation on Today independently of text inflation. Keep the existing artwork files, header dimensions, animation and motion controls. Do not change entry, exit or data flow for this repair.

## Short first decision

The empty setup currently puts the title-only prompt, example and action in three separate rows. In the compact installed view a person can see the first part of the inbox help but misses the end of the sentence about choosing a goal. A short saved goal already leaves sufficient room using adjacent text and action.

Share that arrangement where the text and button have room. Keep natural text wrapping, a compact example and the original question together. Preserve the existing reading order, colors, button sizes, independent destination nodes and full inbox help. Stack naturally when they no longer fit. Keep existing drafts, recent goals and unavailable-state recovery distinct. Do not collapse status, truncate copy, shrink the type, force a scroll, hide controls or move focus to make this comparison pass.

## Keep continuation and local search near the goal

Use one action group in the existing ready goal view. Reuse the current session and the native search request. Carry a one-time field destination separately from the remembered Back control. Preserve the existing departure guard and take the current source expansion snapshot on departure. No new store, command, secondary search form or permission is needed. This refines the ordering of [goal workspace](contracts/desktop-interaction.md#goal-workspace) without changing source membership or evidence.

## Join Today, saved search, preparation and History

Integrate the reviewed Today and goal-heading routes into the existing application candidate. Reconcile overlapping `main.ts`, `goal-entry.ts`, `agent-session.ts` and component-scoped style changes against the [combined contract](contracts/carry-a-saved-listing-to-preparation.md), preserving all route guards and the captured and manual editor contracts. Native saved search already includes linked Browser rows, manual entries and stored provider vacancies. Reuse its scope and bound. Complete the missing Browser detail-to-Direct preparation and exact return by reusing the present captured reader and scoped local editor rather than introducing another application path or automatic Agent selection. Keep the existing current-goal History reader and listing-specific packet versions distinct. Establish failing mounted route, identity, interruption and effect controls before changing the integrated code. Repeat the existing installed, accessibility and paired Browser fixtures against the exact assembled revision, with separate evidence for the application journeys.
