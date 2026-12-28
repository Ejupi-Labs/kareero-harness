# Tasks · Return to a goal and inspect saved listings

[Specification](spec.md) · [Plan](plan.md) · [Acceptance guide](quickstart.md)

## Phase 1 · Review and baseline

- [ ] T001 Resolve [written requirements](checklists/requirements.md) against the [constitution](../../.specify/memory/constitution.md). Obtain independent written approval and close architecture and design findings before implementation.
- [ ] T002 Pin both package identities and collect the [baseline views](quickstart.md#visual-and-assistive-evidence). Establish the exact fixture, measurement, reader and cleanup methods for SC-001 through SC-007.

## Phase 2 · Shared foundations

- [ ] T003 Extend `src/main.test.ts` and `src/entrance.test.ts` for header continuity, focus ownership, unchanged active surfaces, late input and reduced motion under FR-009, FR-010 and FR-011.
- [ ] T004 Define the affected content layout, focus clearance, action groups, disclosures and feedback styles in `src/styles.css` following [reading order](contracts/desktop-interaction.md#reading-order-and-visual-language). Scope changes away from unrelated editors. FR-010, SC-005.
- [ ] T005 Preserve current route checks, reveal ownership and single announcements in `src/main.ts` using [`Interaction.owner`](data-model.md#interaction). Retain leave, withdrawal and in-flight guards. FR-009, FR-011, SC-006, SC-007.

## Phase 3 · US1 · Start or resume the intended goal

**Independent check.** Use an empty profile and earlier goals, plus a draft and failed-page fixture. Verify SC-001 before moving on.

- [ ] T006 [P] [US1] Add state-priority, same-title, paging and Back tests to `src/main.test.ts`. FR-001, FR-002.
  - First reproduce a corrected title or aim retaining its old error. Cover a still-invalid value, a server refusal, the other field, composition, paste, selection, Back and resume. Update only the affected description, invalid state and feedback. Run the [correction checks](quickstart.md#correct-a-goal-field).
  - Add [held key controls](quickstart.md#held-key-at-the-editor-boundary) for a held opener crossing focus into a fresh, resumed or uncertain draft. Preserve a separate deliberate submission and the original retry identity. FR-002.
  - Check [validation visibility](quickstart.md#visibility-of-a-new-field-explanation) with an already focused field, an owned refusal, a changed reading position, a selection change and a constrained viewport. FR-002, SC-005.
  - Check [each pending field’s own scroll](quickstart.md#scrolling-a-pending-field) independently of the page and caret. FR-002, SC-005.
  - Compare [settled positions](quickstart.md#check-the-settled-lines) at browser paint boundaries, including competing later input and two displaced fields. FR-002, SC-005.
- [ ] T007 [P] [US1] Protect exact save, replay and conflict cases in `src/local-goals.test.ts` using the [goal contract](../001-local-career-goal/contracts/local-goals.md). FR-002.
- [ ] T008 [US1] Rework Today and goal entry in `src/main.ts` and `src/styles.css` using [`Goal.identity`, `Goal.input` and `Goal.return`](data-model.md#goal). Place the right action first, retain shortcuts and show the outcome alongside Open. FR-001, FR-002, FR-009, SC-001.
- [ ] T009 [US1] Compare first visit, draft resume, confirmed save and earlier-goal return with [installed step 1](quickstart.md#installed-journey). SC-001, SC-005.

## Phase 4 · US2 · Read saved work by source

**Independent check.** Use a known goal with linked rows and a separate empty or unavailable provider. Verify SC-002 without waiting for the new capture layout.

- [ ] T010 [P] [US2] Add independent source, loaded-page, stale completion, Panta-only, official-only, interleaved, wrong-goal and malformed source cases in `src/browser-inbox.test.ts`, `src/manual-listings.test.ts` and `src/vacancy-search.test.ts`. FR-003, FR-004.
- [ ] T011 [P] [US2] Keep official records in their existing Agent and shortlist paths without Panta actions. Test this in `src/agent-session.test.ts` and retain pending search, review withdrawal and shortlist controls in `src/goal-search.test.ts`, `src/search-return.test.ts` and `src/campaign-shortlist.test.ts`. FR-003, FR-011.
- [ ] T012 [US2] Validate the mixed list before projecting Panta rows in `src/vacancy-reads.ts`. Organize named local groups and source-specific summaries in `src/browser-inbox.ts`, `src/manual-listings.ts`, `src/vacancy-search.ts` and `src/vacancy-search.css` using [`Collection.scope`, `Collection.page` and `Collection.provider`](data-model.md#collection). FR-004, SC-002.
- [ ] T013 [US2] Compose [the workspace](contracts/desktop-interaction.md#goal-workspace) in `src/main.ts` and `src/goal-search.ts`. Preserve action ownership and expose in-progress controls. FR-003, FR-009, FR-011, SC-002, SC-007.
- [ ] T014 [US2] Compare the named goal, source failures and held controls under the [controlled fixtures](quickstart.md#source-checks-and-controlled-fixtures). SC-002, SC-005, SC-007.
- [ ] T014a [US2] Reproduce the [two collections on one goal](quickstart.md#find-an-assessed-vacancy) in `src/main.test.ts`, `src/campaign-shortlist.test.ts` and `src/vacancy-search.test.ts`. Update `src/vacancy-search.ts` and `src/campaign-shortlist.ts`, then compare the direct and standalone views and both reader failures. FR-003, FR-004, SC-002, SC-006.
- [ ] T014b [US2] Reproduce the [long status and clipped action](quickstart.md#inspect-a-source-status-at-enlarged-text) on a direct goal. In `src/main.test.ts` check both directions, short and long context and preserved reading on a late reply. Update `src/styles.css` and existing workspace focus ownership in `src/main.ts` and the affected group renderers. Repeat in the measured browser. FR-003, FR-004, FR-009, FR-010, SC-006.
- [ ] T014c [US2] Exercise the [delayed return and active reading](quickstart.md#return-to-a-saved-application-decision) cases in `src/main.test.ts` and `src/campaign-shortlist.test.ts` before adjusting `src/campaign-shortlist.ts`, `src/browser-inbox.ts` and the existing saved opportunity and focus helpers. Include full failure, partial retry and same-title actions. FR-004, FR-009, FR-010, SC-006.
- [ ] T014d [US2] Exercise [delayed reflow and a return from Agent](quickstart.md#keep-the-current-position-as-sources-change) in `src/main.test.ts` and the affected source and shortlist tests. Check movement in the real browser at both supported text sizes. Keep visual position separate from the right to restore focus in `src/workspace-focus.ts`, `src/saved-opportunities.ts`, the affected group renderers and `src/main.ts`. FR-003, FR-004, FR-009, FR-010, SC-006.

## Phase 5 · US3 · Defer, save and link

**Independent check.** Start with two saved goals and one unassigned browser item. Exercise both source flows, their separate confirmations and cold return for SC-003.

- [ ] T015 [P] [US3] Extend `src/browser-inbox.test.ts` for the ordinary paged chooser versus an Agent-limited or unavailable goal, deferred return, duplicate titles, paging, explicit Link, exact Check and later focus. FR-005, FR-009.
- [ ] T015a [US3] Reproduce [the spoken assignment cases](quickstart.md#hear-the-browser-inbox-result) in `src/browser-inbox.test.ts` with Agent and manual controls. Compare owned settlement with later interaction and stale references before changing the view. FR-005, FR-009, SC-006.
- [ ] T015b [US3] Reproduce the [first read and recheck](quickstart.md#hear-whether-a-listing-is-waiting) in the installed desktop and the mounted tests in `src/browser-inbox.test.ts`. Preserve the existing assignment and manual controls. FR-005, SC-006.
- [ ] T016 [P] [US3] Extend `src/manual-listings.test.ts` for labelled entry, retained review, unassigned Save, confirmed Link and the [recovery cases](contracts/desktop-interaction.md#inbox-and-manual-decisions). FR-006, FR-009.
- [ ] T017 [US3] Group browser evidence, decision, status and return in `src/browser-inbox.ts` using [`Listing.browser` and `Listing.recovery`](data-model.md#listing). FR-005, FR-009, SC-003.
- [ ] T017a [US3] Apply [the assignment feedback contract](contracts/desktop-interaction.md#hear-the-assignment) in `src/browser-inbox.ts` and `src/listing-decision.ts` after T015a. Measure actual speech, control identity, passive reads and return. Repeat T025–T027. FR-005, FR-009, FR-010, SC-006.
- [ ] T017b [US3] Reproduce the [native goal picker overflow](quickstart.md#inspect-the-saved-goal-picker) in the running engine before adjusting the shared listing field in `src/styles.css`. Confirm both listing routes, selection and identity in the existing chooser tests. Compare the actual page width and painted edges after the change. FR-005, FR-006, FR-010, SC-003, SC-006.
- [ ] T015c [US3] Compare [owned arrival](quickstart.md#hear-whether-a-listing-is-waiting) against both earlier speech controls. Exercise immediate and delayed reads, early keyboard use, one selectable heading result and the exact short accessible heading name separately in the installed desktop and mounted tests. FR-005, SC-006.
- [ ] T017c [US3] Present the [owned read result](contracts/desktop-interaction.md#hear-the-first-inbox-read) in `src/browser-inbox.ts` and the existing decision view in `src/listing-decision.ts`. Use local heading and body-text styles in `src/styles.css` as needed. Compare visible selection, the full focus outline, normal entry and recheck with departure, later input and disposal. Pair the same installed Firefox listing, deferred return and the empty-store controls. Repeat goal choice, assignment and manual listing controls. Requires T015b and T015c. FR-005, SC-006.
- [ ] T017d [US3] Correct [the waiting exit name](contracts/desktop-interaction.md#give-the-waiting-action-its-final-name) in `src/browser-inbox.ts` and the shared decision only as necessary. Reproduce the provisional exit reuse first. Verify both actions, occupied exit identity, stale-node retirement, original route, read counts, [structural speech and Tab after restart](quickstart.md#hear-the-waiting-exit-after-restart).
- [ ] T018 [US3] Group manual entry, review, confirmed action, retry and return in `src/manual-listings.ts` using [`Listing.manual` and `Listing.recovery`](data-model.md#listing). FR-006, FR-009, SC-003.
- [ ] T018a [US3] Reproduce the [off-screen manual choice](quickstart.md#arrive-from-an-unassigned-listing) in the running desktop and `src/manual-listings.test.ts`. Restore visible arrival from a current unassigned row in `src/manual-listings.ts` and `src/listing-decision.ts`. Test later input independently and repeat T026. FR-006, FR-009, FR-010, SC-003.
- [ ] T018b [US3] Reproduce and correct [a later focused action moving out of view](quickstart.md#move-to-back-while-goals-load) in `src/listing-decision.ts`. Test both listing routes, the restricted Agent and interruption before repeating T026. FR-006, FR-009, FR-010, SC-003.
- [ ] T018c [US3] Reproduce the [bare manual continuation](quickstart.md#hear-the-manual-continuation). Exercise the [spoken result](contracts/desktop-interaction.md#hear-the-manual-listing-result) in `src/manual-listings.test.ts` before updating `src/manual-listings.ts` and `src/listing-decision.ts`. Preserve the same record and check Browser inbox, restricted Agent, ordinary Save and all later-reader controls. FR-006, FR-009, SC-003 and SC-007.
- [ ] T018d [US3] Test [recovery ownership](quickstart.md#recheck-the-active-decision) in `src/manual-listings.test.ts` before updating `src/listing-decision.ts` and `src/manual-listings.ts`. Preserve the [current choice](contracts/desktop-interaction.md#act-on-the-current-recovery-choice) and exact storage rules. Keep the occupied Back name in the existing later-return control. FR-006, FR-009, SC-003 and SC-007.
- [ ] T018e [US3] Reproduce the [held Return](quickstart.md#hold-return-through-a-listing-result) in `src/manual-listings.test.ts` and `src/browser-inbox.test.ts` before updating `src/listing-decision.ts`. Check [one choice per press](contracts/desktop-interaction.md#require-a-fresh-choice-after-each-listing-action) independently in the desktop renderer. FR-006, FR-009, FR-011 and SC-003.
- [ ] T018f [US3] Test [spoken goal times](quickstart.md#compare-goal-times-by-ear) in `src/browser-inbox.test.ts` and `src/manual-listings.test.ts`. Present [distinguishable names](contracts/desktop-interaction.md#hear-which-saved-goal-is-selected) in `src/listing-decision.ts` using the existing saved-time convention. Verify exact identity across paging, Link and recovery. FR-006, FR-009, FR-011 and SC-003.
- [ ] T018g [US3] Reproduce [indistinguishable choices and a clipped destination](quickstart.md#keep-the-chosen-destination-legible) in both listing tests before updating `src/listing-decision.ts`. Check [visible labels](contracts/desktop-interaction.md#keep-the-chosen-destination-legible), actual speech, geometry, paging and exact selection on both routes and Agent. FR-006, FR-009, FR-011, SC-003 and SC-005.
- [ ] T018h [US3] Test [a delayed page and a native menu choice](quickstart.md#read-the-destination-while-another-page-arrives) in the two listing suites and on the desktop. Protect [the active destination](contracts/desktop-interaction.md#read-the-destination-while-another-page-arrives) in `src/listing-decision.ts` without extra reads, release by a different pointer or changes to later reading. FR-006, FR-009, FR-011, SC-003 and SC-005.
- [ ] T018i [US3] Reproduce the [first Save without spoken confirmation](quickstart.md#hear-save-before-choosing-a-goal) in `src/manual-listings.test.ts` before updating `src/manual-listings.ts`. Check shared delivery of [the next choice and result](contracts/desktop-interaction.md#hear-the-first-save) in `src/listing-decision.ts`, ordinary recovery, later reading, the two-source return and actual speech. FR-006, SC-003.
- [ ] T018j [US3] Reproduce [the modifier transition](quickstart.md#change-shift-with-return-still-held) in `src/manual-listings.test.ts` and `src/browser-inbox.test.ts`. Check [one gesture per choice](contracts/desktop-interaction.md#one-listing-choice-through-a-modifier-change) before updating the shared handler in `src/listing-decision.ts`. Repeat the installed hold and genuine later actions. FR-006, FR-009, SC-003, SC-005.
- [ ] T018k [US3] Reproduce the [empty or failed choice](quickstart.md#hear-why-there-is-no-choice) in `src/manual-listings.test.ts` and `src/browser-inbox.test.ts`. Then [explain the next goal action](contracts/desktop-interaction.md#explain-why-i-cannot-choose-a-goal) in `src/listing-decision.ts`. Cover recovery and genuine later input before installed checks.
- [ ] T018l [US3] Reproduce the [silent retry and distant reason](quickstart.md#check-an-identical-reply-and-an-earlier-choice) in `src/manual-listings.test.ts` and `src/browser-inbox.test.ts` first. Keep [the result and action together](contracts/desktop-interaction.md#keep-the-page-result-and-retry-together) in `src/listing-decision.ts` and scoped `src/styles.css` rules. Repeat actual first, repeated and interrupted reads with a desktop reader.
- [ ] T018m [US3] Reproduce the [return to a partial result](quickstart.md#return-after-a-partial-goal-failure) in `src/manual-listings.test.ts` and `src/browser-inbox.test.ts` before updating the [current page handoff](contracts/desktop-interaction.md#hear-an-identical-failure-and-read-it-again) in `src/listing-decision.ts` and the matching explanation in `src/workspace-focus.ts`. Repeat actual speech and deliberate return checks with a valid earlier selection and independent exit.
- [ ] T018n [US3] Reproduce the [later reader resize](quickstart.md#resize-after-reading-a-failure) in `src/manual-listings.test.ts` and `src/browser-inbox.test.ts` and the adjacent Link at wide size before implementing [local reading priority](contracts/desktop-interaction.md#read-after-a-return-to-retry) in `src/workspace-focus.ts` and the result row in `src/styles.css`. Check first, partial and repeated failure, restricted goal, renewed visit, unrelated controls, exit and disposal in actual desktop comparisons.
- [ ] T019 [US3] Preserve the original return route and refreshed group in `src/main.ts`. Compare the [installed defer and link sequence](quickstart.md#installed-journey) and separate controlled failures. FR-009, FR-011, SC-003, SC-005, SC-007.

## Phase 6 · US4 · Inspect and return without selecting

**Independent check.** Use linked lookalikes and a retained selection. Verify SC-004 through the ordinary goal session without a model.

- [ ] T020 [P] [US4] Extend `src/agent-session.test.ts` for bounded results, same-title actions, passive details, earlier responses, held edits and exact return. FR-007, FR-008, FR-009.
- [ ] T021 [P] [US4] Test Browser inbox entry from Agent against Today and ordinary goal detail in `src/main.test.ts`. Verify both saved goals, the current-only restriction, unavailable and mismatched responses and exact Agent return. Exercise existing native isolation in `src-tauri/src/goal_agent/tests/saved_manual_listings.rs`. FR-008, FR-011.
- [ ] T022 [US4] Present local search, results and recovery in `src/agent-session.ts` and `src/agent-session.css` using [`Search.query` and `Search.results`](data-model.md#search). FR-007, SC-004.
- [ ] T023 [US4] Pass the existing scoped reader from `src/main.ts` into `src/agent-session.ts`. Implement passive Browser and manual inspection and Back using [`Search.detail` and `Search.return`](data-model.md#search). Keep Use separate. FR-008, FR-009, FR-011, SC-004, SC-007.
- [ ] T024 [US4] Verify [named-result return](contracts/desktop-interaction.md#saved-search-focus-and-authority) with keyboard, later selection and delayed replies. SC-004, SC-005, SC-006.
  - [ ] Preserve the current range and verify the [selection across a delayed search](quickstart.md#selection-across-a-delayed-search), including disappearing text and cleanup. FR-009.

## Phase 7 · Combined acceptance

- [ ] T025 Run [source and native checks](quickstart.md#source-checks-and-controlled-fixtures) on the combined tree. Include active editor, application and controlled authority regressions. Reconcile CI and security findings. FR-011, SC-007.
- [ ] T026 Repeat the complete [installed journey](quickstart.md#installed-journey) and [visual and assistive comparisons](quickstart.md#visual-and-assistive-evidence). Account for exact receipts and unchanged records. Record passes, failures and incomplete evidence separately for SC-001 through SC-007.
- [ ] T027 Obtain both implementation leads’ and independent quality, architecture and design verdicts under [the acceptance rules](../../.specify/memory/constitution.md). Recheck the assembly and companion pin. Repeat affected verification after changes and publish only sanitized results through the reviewed contribution process.

## Dependencies and delivery strategy

T001 precedes source work. Establish T002 and shared behavior through T005 first. Deliver US1 as the smallest usable increment. US2 builds the goal layout, US3 updates its source groups and US4 reuses the same readers. Use prepared synthetic inputs for independent story checks. Integrate changes to shared files in that order. Parallel test pairs within each story are T006/T007, T010/T011, T015/T016 and T020/T021. Complete each pair before its implementation. T025–T027 cover the combined candidate. A story comparison does not replace final integrated evidence.

## Retry after a definite saved-search failure

- [ ] Reproduce the [missed spoken count](quickstart.md#hear-the-retry-after-a-saved-search-fails). Add mounted regressions before changing the waiting destination. Keep the existing input and request assertions.
- [ ] Route only the exact attempted query through the owned search result. Cover held input, different and identical answers, fast and slow completion, interruption, supersession, lost response and fresh activation.
- [ ] Obtain independent code, visual and installed keyboard and listening comparisons with both records, clean exit and cold return. Keep other operating systems and other recovery actions independently scoped.

## A complete spoken answer across lines

- [ ] Cover the [wrapped failure and empty state](quickstart.md#hear-a-wrapped-failure-and-an-empty-answer) before updating the visible heading and previous-message treatment. Include marked earlier selected text, transition and first Tab checks. Compare real sound, outlines and no duplicate on both installed sizes.

## A stable destination after browser review

- [ ] Write mounted cases in `src/main.test.ts` or a focused adjacent route test. Prove the old reading order first. Cover first use, saved and uncertain work, late results, earlier-goal navigation, deliberate inbox entry and return, repeated keys and absence of a passive pending read.
- [ ] Recompose Today in `src/goal-entry.ts` and Today-scoped `src/styles.css`. Keep the initial action, local reading and checked return intact. Verify keyboard and structural order, one stable button, description, no duplicates, and no added call.
- [ ] Run the [paired comparison](quickstart.md#find-browser-inbox-from-today) with independent design and functional review of the exact candidate. Keep no-send and deliberate transfer evidence separate. Report remaining platform limitations.

## Check the key that leaves Browser inbox

- [ ] Reproduce the unwanted fresh read on the mounted route after Review later and Back. Cover both Return keys, repeat and both Shift edges before release. Check the original caller, call counts and the deliberate next visit.
- [ ] Preserve the exact activation across that return only. Add controls for a different Return, pointer, cancelled and composing input, focus departure, hidden or blurred documents, actual release and disposal. Recheck the existing goal, manual and restricted routes. Keep all eligibility and Link rules intact.
- [ ] Compare the [installed exit](quickstart.md#hold-the-key-that-leaves-browser-inbox) and repeat the handoff on the integrated candidate.

## Keep the arrow operable at different text sizes

- [ ] Reproduce a click intercepted by the explanation and a split short title or button at enlarged text. Keep the exact original screenshots, physical actions and read counts.
- [ ] Separate the help and arrow hit areas, reflow according to text space and repeat the [pointer and text comparison](quickstart.md#compare-the-arrow-selection-and-text-scale). Preserve earlier status, focus, interruption, held-exit and recovery cases. Obtain an independent review of the revised appearance and behavior.

## Keep the first goal prompt and inbox explanation readable

- [ ] Compare the passive empty view and short saved goal before any focus movement. Implement the [compact decision layout](contracts/desktop-interaction.md#empty-compact-view-before-interaction) and repeat [the first-window checks](quickstart.md#inspect-the-blank-start-before-moving-focus). Verify both themes, enlarged layouts, title-only creation, the original help and the independent installed handoff.

## Reach the session or document history directly

- [ ] Independently review the [goal heading contract](contracts/desktop-interaction.md#continue-from-the-goal-heading) and agree on the first-action order before changing the view.
- [ ] Reproduce the distant actions, missing direct search and lost expanded groups in mounted goal journeys. Cover both Enter keys, composition, read delays, held input and returning from each route.
- [ ] Adapt the ready goal layout, route and one-time session focus. Preserve the ordinary agent entry, local search authority and state on exit. Verify native invocation counts and current guard behavior.
- [ ] Compare the [running workspace](quickstart.md#continue-without-scrolling-past-every-listing) independently, including visual and installed checks. Keep incomplete sensory and integration checks open.

## Carry the saved listing through preparation and return

- [ ] T028 Independently approve the combined [contract](contracts/carry-a-saved-listing-to-preparation.md). Reconcile both existing route deltas and the current application candidate before code integration. FR-012, SC-008.
- [ ] T029 Establish failing mounted controls using the existing Today, Agent search/inspection, Browser capture, manual preparation and History fixtures. Reproduce the missing Browser local preparation action, exact same-title scope, held early input, passive inspection and same-goal History return. Verify that only explicit operations change the controlled native ledger. FR-007–FR-012.
- [ ] T030 Integrate the existing Today and saved-search entry behavior. Complete the scoped Browser inspection preparation and return, preserving existing Direct and Agent paths and packet recovery. Use the same History reader and fresh goal entry. FR-012.
- [ ] T031 Run the [joined synthetic and installed journey](quickstart.md#carry-the-browser-listing-through-preparation) on the exact assembled tree. Obtain independent functional, layout and speech evidence. Compare all intended writes and absence of unauthorized operations with the existing isolated Browser and application qualification. SC-008.

## Continue from the searched listing to the reviewed application

- [ ] T032 Obtain independent approval of the [joined continuation](contracts/carry-a-saved-listing-to-preparation.md#continue-from-the-searched-browser-listing-to-its-reviewed-application) and the existing attachment authority extension.
- [ ] T033 Add failing mounted controls using the actual search, captured packet and local session adapters. Prove the missing continuation and the exact search/packet restoration, current-entry and held-action refusals, preserved session choice and other work, and running-turn Stop.
- [ ] T034 Connect the personal Browser packet to the existing reviewed attachment decision within the current visit. Retain the source and return context, guards and exact current reads. Keep direct, selected-Agent and manual entries independently covered.
- [ ] T035 Run the [physical and mounted round trip](quickstart.md#continue-from-the-searched-listing-to-the-reviewed-application) and the attachment acceptance on the exact candidate. Obtain independent functional, source-effect, layout and speech evidence before qualification.
