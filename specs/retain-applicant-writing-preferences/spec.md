# Feature Specification — Retain applicant writing preferences

**Feature branch** `retain-applicant-writing-preferences`
**Created** 2026-12-11
**Status** Draft for independent review
**Product issue** [Choose which writing preferences carry to later letters](https://github.com/Ejupi-Labs/kareero-harness/issues/58)

## User scenarios and testing

### Save one general direction and see it in later letters · P1

An applicant writes “Use short, direct sentences”, selects the languages in which it applies and saves it for future letters. New Cover letter preparation shows which confirmed direction it used, in the chosen language and with suitable local conventions. The same profile can reuse it across goals and distinct recipients. The applicant can inspect the exact wording and source before applying, revising or removing it.

1. Given no preferences, when the applicant opens **Writing preferences** from Cover letter preparation or personal Settings, they see **No saved preferences** and can reach **Add a writing preference** by keyboard.
2. With keyboard focus on **Save for future letters**, the applicant can see and read programmatically the exact entered wording, selected language names and that the direction applies to future letters across their current profile’s goals. Confirming creates one **Current** revision with language scope, confirmation date and the exact direction under **View source** as **Entered by you**.
3. Given later letters in each selected language and letters from another profile or excluded language, only eligible preparations use the rule. Compare an actual eligible result with its paired baseline for visible style and separately verify identical facts and meaning. Show why a scoped item was excluded or unproved when it is relevant to the preparation.

### Classify an edit without changing another scope · P2

The applicant selects a brief passage from their own edit as a writing example, keeps an exception with its intended recipient, or explicitly resolves an ambiguous generalization. A factual correction follows the existing Career profile confirmation.

1. The applicant finishes and reopens the exact vacancy-local letter Save. Its retained authority distinguishes the human-authored and machine-authored stretches, and the local Save and reopening leave reusable preference state unchanged. Choosing a bounded human-authored passage and deliberately confirming **Save example** for one language creates one revision bound to that original letter/revision, the exact approved passage after minimization and its digest, and shows **Selected by you**. A machine-only or inspected edit has no reusable effect.
2. A pending suggestion shows **Needs your decision**, the proposed wording and its originating edit. **Save for future letters**, **Choose as writing example**, **Keep for this letter only** and **Dismiss suggestion** perform distinct actions where applicable. Ordinary preparation can still use the last effective confirmed preferences. An explicit request to use the unresolved suggestion stays held.
3. Before **Keep for this letter only** is activated, the focused action has a visually and programmatically associated description of the intended named recipient, exact opportunity, current language and effect on this letter. Same-display-title recipients stay distinct. The matched letter shows the local exception and base preference used. A changed date, measure or role influences future factual text only through the separate **Review fact correction** and confirmed fact revision.

### Withdraw a preference and reopen what was saved · P3

The applicant can revise or withdraw a confirmed direction or example, see prior versions, and recover the same change after an interrupted Save. An earlier letter continues to show the wording, sources and preference versions it actually used.

1. A revision or withdrawal shows the confirmed and intended values and the affected scope before commitment. A lost reply offers **Check this change** for the same operation. Associate the exact action and language scope with the control. A competing edit retains the losing intent for an explicit comparison and reapply.
2. After withdrawal and ordinary restart, fresh preparations do not apply the withdrawn revision. An exact older preparation and saved letter reopen with their original operation, review, file version, byte digest, text and scope, and zero historical writes.

## Functional requirements

- **FR-001** Provide a versioned set of letter writing preferences for the current enrolled app-local profile and OS principal. Confirm reusable wording, language scope and authorship through explicit person-controlled actions. Keep profile and recipient identities distinct from display labels.
- **FR-002** Keep general directions, chosen human examples, recipient-only exceptions, ambiguous proposals and fact corrections separately attributable. A reusable example requires positive authorship for the selected changed range, its exact origin revision and deliberate confirmation. Preserve the author boundary through minimization, transcription and allowed redaction. Restrict reuse to stylistic traits and leave source facts, recipient identifiers and literal narrative excerpts with their original authority.
- **FR-003** Apply current eligible directions in fresh deliberate later letter preparation, with selected language and any supported local convention or typed exception identified. Keep unchanged facts, source revisions, meaning and qualifications. If the language, source, preference or authorized preparation route is unresolved, show the limitation and withhold the corresponding ready or applied claim.
- **FR-004** Bind new preference edits to exact operation, profile, expected base revision and typed intent. Recover the exact original on passive Check and cold reopen. Refuse changed intent on a reused operation, scope mismatch and stale revisions, with no extra successor. Preserve intended work and expose current and intended values for a deliberate new action.
- **FR-005** Identify exact preference and example revisions, effective language, source facts and local exceptions at preparation admission. Serialize the exact effective-revision comparison and durable claim with withdrawal at a native boundary or equivalent fence. Recover the original snapshot on exact replay after withdrawal. Hold an unadmitted stale request and keep earlier preparation, review, file and document history with their original bytes and origins. Distinguish a proven pre-preference letter from a new claim whose required proof is missing.
- **FR-006** Expose usable keyboard order, focus, named controls and visible/programmatic states for empty, current, pending, unavailable, previous and withdrawn. Both future-use and letter-only confirmation expose the exact intended scope and language with the deliberate action focused before commitment. Source view and return preserve origin. Recovery keeps applicable action and meaningful status visible together at the measured size, with passive reads preserving later focus and scrolling.
- **FR-007** Keep the preference and letter-local actions local. A model-enabled letter composition route requires a separate reviewed input disclosure, exact provider, model and settings, explicit authority, a distinct draft review and later implementation authorization. Local preference and provenance operations confer zero transport, employer, packet, application or send effects.

## Success criteria

- **SC-001** A single exact confirmed direction has an independently measured style effect in matched Italian and Swiss French body slots, with fixed same-language inputs and separately scored fact and meaning equivalence. The distinct greeting-only control uses otherwise identical Swiss French preparations. Distinct recipients, an excluded language and a second profile do not inherit an out-of-scope item.
- **SC-002** The selected exact human-authored span is independently attributable by language and revision. Machine-only text, pending ambiguity, a recipient-only instruction and an unconfirmed fact correction each produce zero reusable preference changes.
- **SC-003** A one-operation write, lost response, conflicting edit and cold Check produce at most one attributable permitted successor per operation. Withdrawal changes fresh preparation only. The earlier saved letter and review retain exact bytes and provenance.
- **SC-004** Ordinary installed keyboard and programmatic evidence establishes the numbered scenarios in the supported viewport, including complete status and focus during recovery. Controlled fixtures establish their own custody scope. Any actual provider behavior, effective language output or speech claim requires evidence on that exact path.

## Scope and dependencies

This is a later tailored-materials feature for applicant letters. The first controlled application uses its existing plain CV. [Vacancy letter revision](https://github.com/Ejupi-Labs/kareero-harness/issues/48) keeps person-authored opening, motivation and closing local unless the applicant subsequently makes a separate explicit choice here. Real example capture and ordinary letter integration depend on that accepted authored-slot and Save-time lineage and the applicable [shared editor](https://github.com/Ejupi-Labs/kareero-harness/issues/38). [Native contract](contracts/writing-preference-custody.md) · [Verification guide](quickstart.md)

## Check the active profile before opening personal writing

When I return to Settings, a previous selection or a familiar display name must never identify the person whose writing I am about to use. Check the current application profile again. If the check cannot establish that the original enrolled applicant is still selected, keep personal writing unavailable. A missing or unreadable enrollment must never look like an empty preference list.

The first Linux check covers a single original enrollment whose selection has never changed. It tells Settings only whether that check succeeded. It reveals no name, content, identifiers, history, file locations, counts or reason that would distinguish one person from another. It can neither save nor retrieve a preference. A later selection, including a return to the same person, requires separate qualification. The full preference lifecycle and both entry points above remain required.

## Save one general direction and return to it

In **Writing preferences**, show the current applicant context, what the direction affects and the next available action. The first general direction can cover Italian, Swiss French or both. Preserve the person's text exactly, including internal line breaks. Require a deliberate language choice and meaningful text. A general direction applies to future cover letters across this applicant's goals. It leaves reviewed letters and career facts unchanged. Never describe a saved direction as already used in a letter.

- In a confirmed empty view, choose languages, enter a direction and review the exact text and language names together. A single focused **Save for future letters** confirms the reviewed values. Returning to edit retains the wording and choices. Opening or editing alone never writes.
- On a confirmed result show the effective revision, **Entered by you**, confirmation date, languages and wording. **View source** opens that exact revision. Return to the invoking control. Edit starts from that revision. Review withdrawal against the current wording and languages. A distinct confirmation removes future eligibility and preserves the earlier source.
- Show a pending operation once and prevent a second commitment. After an uncertain reply keep **Check this change** available on the original operation. A successful Check may identify a historical save after withdrawal. Report what happened to that request separately from the current direction. Never imply success from matching text.
- On conflict compare the saved version with the user's proposal and keep the proposal intact. Require a deliberate choice to review against the new base. Hold the action when the saved state or current applicant cannot be established. Retire the view and all personal content on departure or applicant loss. A stale completion cannot repaint a later visit. The one exception is the text of a submitted direction whose result is unknown, which is [kept in memory for the same applicant](../career-campaign-documents/contracts/leave-with-unsaved-wording.md#writing-preferences) and stays readable on the page where it was submitted.
- Absent verified enrollment, explain that the person must open Career profile. Keep interrupted, unavailable and unconfirmed states distinct from a confirmed first visit. Only the ordinary enrolled applicant path can enable the feature. During development verify the real view with an injected, synthetic adapter before publishing either navigation entry.

## Recover one general direction for the current applicant

Verify a direction independently of goals. A person reopening the same verified enrollment can read the original source and the current state or check a specific change. A second applicant with the same name must not receive the first person's data. A later selection of the original applicant cannot revive an earlier visit. The first implementation supports the active original enrollment on Linux. An unsupported or unconfirmed owner cannot list, save, change, withdraw or check personal writing.

A confirmed empty state requires positive proof of completed initialization. Loss of part of a store or a replaced owner leaves writing unavailable. A creation that never completed can only be finished through the [explicit setup](#set-up-writing-storage-for-a-confirmed-applicant). Opening, reading a source and checking an operation create nothing. A conflicting proposal cannot overwrite a more recent change. Revisiting a confirmed operation recovers its own source even if the current version has since been withdrawn.

## Visit writing preferences without losing the letter

A person can open **Writing preferences** from personal Settings or from **Cover letter** preparation. The same personal direction is available in both places. The choice of language for an individual letter does not change the direction's scope. A person preparing another language may still review their direction. State the two supported languages accurately and never infer that a direction has been applied to the open document.

Back returns to the invoking control, with the original preparation intact. Preserve the chosen opening, letter kind, language including unfinished input, selected sources, narrative and current proposal or review. Opening or leaving preferences by itself never requests a document, starts an applicant, accepts facts, saves a draft or sends a message. The preference visit is separate from changing documents. A CV does not gain a cover letter preference action.

## Read the result and return to the selected document

When a person confirms a direction or checks the original change and stays on the initiating control, the whole confirmation and its result heading must be visible together when they fit. This applies to a new direction, revision and withdrawal from either Settings or an open letter. Keep a single live status. If the person has moved elsewhere, scrolled or selected text before the answer, preserve that reading position and focus. Late replies to a closed view stay retired.

A person preparing a document must be able to read the selected CV or cover letter in the closed native document type control in either theme. Returning to the letter keeps the same document, selected facts, language, reading position and visible focus on the opener.

When keyboard focus scrolls to a language choice, the whole choice row, its box and its name, stays inside the window. Verify by tabbing to each language from the direction field where the row starts below the window, in the installed desktop, which the installed applicant check observes.

## Save my direction in the current application

In Settings or **Cover letter preparation** for a Campaign vacancy I can open my writing preferences and see the same confirmed applicant and current direction. I can add, revise or withdraw my own words after review. I can inspect their exact source and check the original change after losing its reply. The action is local to this applicant across goals. The existing letter stays as I left it. Returning from the pane preserves the selected vacancy, unfinished wording, language, source choices and proposal. A later interaction takes priority over automatic focus restoration.

A confirmed profile and a usable preference history are separate. Distinguish a verified empty store, an unconfirmed change, a withdrawn direction, an unavailable profile and missing or disputed storage. Never infer first use from absence. Opening the pane reads the current state without creating or changing a direction. A change still awaiting confirmation cannot be replaced with a second change.

At this stage say **Saved for this applicant across goals. Kareero does not apply this direction to letters yet.** Do not promise automatic edits. Applying a preference during generation, comparing an exception and learning from examples require separate evidence.

## Prove the direction under the original applicant

The person who saves a direction must be able to read and check the same change after the application has closed. Verify the first applicant's real named proposal and confirmation, with a specific disclosure before confirmation. A review of an applicant alone cannot authorize empty writing storage. Neither mismatched confirmation can consume the original proposal. Replaying a successful confirmation or opening an older profile cannot initialize writing. Only the separate [setup action](#set-up-writing-storage-for-a-confirmed-applicant) can create storage afterwards.

Prove the local applicant, storage and versioned command together before enabling any new window permission. A passing default suite without actual account entry is insufficient. A successful internal command check alone gives no installed application or letter-generation credit.

## Open a direction from the Linux desktop

A person opening Settings or preparing a Campaign cover letter in the local Linux main window can use the same writing preferences without a test adapter. Opening Kareero must not check or change writing storage. Opening preferences is an explicit read. A new named applicant can review the existing disclosure, cancel or confirm and come back to the same entry. Preserve the unfinished letter, chosen source, language, selection, reading position and original opener.

A confirmed profile can exist without writing storage. If setup failed or the person had already enrolled without storage, keep the profile usable. Explain the state without offering another enrollment as a repair, promising saved words or creating anything on opening or Check. Offer the [explicit setup](#set-up-writing-storage-for-a-confirmed-applicant). The local direction still has no effect on a generated letter.

Only the Linux main document can receive the new command. A browser page, a different window, an unsupported platform and a replaced document cannot acquire authority through a presentation signal. Preserve the existing applicant and assessment permissions.

## Set up writing storage for a confirmed applicant

An applicant who was confirmed before writing storage existed, or whose first preparation did not finish, opens **Writing preferences** from Settings or from Cover letter preparation and chooses to set it up. No second enrollment is involved. The action runs under the same confirmed applicant, account and file checks that protect a saved direction, with exclusive custody of the writing directory.

Opening preferences or reading them from a letter creates and changes nothing. It reports one of these states:

| What the fixed storage names hold | State on screen | Setup |
| --- | --- | --- |
| A verified completed store | The saved direction or the verified empty view | Not offered. A repeated request opens the same store unchanged. |
| Nothing | Not set up. Kareero found no saved directions here. | Creates an empty store. |
| Only what an interrupted creation leaves for this applicant, before any direction could be saved | Not set up | Removes those leftovers and creates an empty store. |
| A completed store whose last save stopped | A save did not finish. | Not offered. [Finishing](#finish-a-save-that-stopped) is. |
| Anything else | Kareero found storage that it cannot use and left it unchanged. | Refused, with no change. |
| The applicant or the custody cannot be confirmed now | Unavailable | A failed setup offers the same action again. |

Leftovers qualify only when all of these hold. The owner record is a private file that contains a leading part of, or exactly, the reservation this applicant and these files would produce. A completion line, if present, is cut short. The storage directory holds nothing but the two database names. Every file is private, owned by the current account and has one link. The independent history is empty, cut short or holds only its first entry for this store. The database is empty, holds only the unfinished first transaction, or reads as the exact empty genesis of this applicant. A store of another applicant, a symbolic or hard link, a newer or older version, unreadable content, a missing part of a completed store, or a history or directory without its owner record is refused.

Kareero cannot tell a profile that never had storage from one whose record, history and directory were all removed. The screen therefore says what it found and never states that nothing was ever saved.

The first enrollment keeps its own one-use preparation. Its authority and checks stay as they are.

- **SU-1** An applicant confirmed without storage sees **not set up**, and opening or checking leaves every file unchanged. Setup produces a verified empty store that survives a new process. Verified with a real enrolled synthetic applicant.
- **SU-2** After an interruption at each creation point, opening changes nothing and the same setup action produces a verified empty store.
- **SU-3** Of two setups at once, one creates the store. The other changes nothing and a later attempt opens that store.
- **SU-4** Another applicant's record, a linked file, a newer version, unreadable content and a damaged completed store are refused and stay byte for byte unchanged.
- **SU-5** The existing first-enrollment tests pass unchanged.
- **SU-6** The view states each outcome, offers setup only for **not set up** and after a failed attempt, and never on a letter reference view, which points to Writing preferences instead. Verified with renderer tests of the real view and command adapter.

## Finish a save that stopped

Closing the window, a crash, a power loss or a failed write can stop a save, revision or withdrawal between its recorded steps. Until it is finished, the store cannot be read, or holds a change that stays unconfirmed, and no further change or new personal letter can rely on it. The applicant finishes it with one deliberate action in **Writing preferences**, from Settings or from Cover letter preparation: **Finish the interrupted save** when the store does not open, **Finish this change** beside a pending change. Opening, reading a source and **Check this change** still write nothing.

The action runs under the confirmed applicant and file checks of a save, with exclusive custody of the writing directory. It takes no wording from the screen. It compares the database with the last recorded step and does only what that step leaves:

| Where the save stopped | What finishing does |
| --- | --- |
| Inside a database transaction | SQLite restores the database from the journal it left, keeping both files. A journal that was never synced precedes every database write, so only its header is cleared. Then the case below applies. |
| Part of a history entry was written | Removes that partial entry. Then the case below applies. |
| Started, and the database is unchanged | Removes the start entry. The change was not saved and can be entered again. |
| The request is in the database, without its history entry | Records it, then applies it. |
| The request is recorded and pending | Applies it under the same operation, with its comparison against the saved base. |
| The result is in the database, without its history entry | Records the result. Nothing is applied twice. |

Anything else is refused and left unchanged, including a database older or newer than the recorded step, a journal left outside a started save, an active journal beside an empty database, which SQLite would delete, or one which records an original size of zero pages, whose rollback would cut the database to nothing, as for the [stores recovered at start](../record-prior-application/contracts/prior-application-history.md#recovery-at-the-next-start), and history bytes that no next entry could begin with. Finishing that itself stops can be repeated. Earlier directions and earlier letters are readable again afterwards.

- **FS-1** A stop at every recorded point, inside either transaction or partway through a history entry, can be finished to one consistent store, with at most one successor for the operation and the earlier sources unchanged.
- **FS-2** Opening, describing the storage and Check leave every byte unchanged. Read custody cannot finish.
- **FS-3** A database that the history does not describe stays refused and unchanged.
- **FS-5** A database emptied beside the journal of a started save, and a journal which records no pages, are not offered and keep every byte when Finish is asked.
- **FS-4** The view offers finishing only for a stopped save or a pending change the store holds, states the outcome and never submits new wording. Verified with renderer tests of the real view and command adapter.

## Enroll from the installed application

An ordinary Linux user can start personal writing through the first named applicant review, with or without a previously saved fact, and recover the same direction through Settings after normal restart. Verify the first launch before any application data exists and independently repeat through a fact created in the ordinary interface. One confirmed enrollment and one deliberate direction Save produce their original receipts, and passive reopening, source and Check preserve them. A held first launch remains an explicit product gap. Use the [installed applicant walkthrough](installed-applicant-walkthrough.md) to qualify this scope under FR-001, FR-004, FR-006 and SC-003–SC-004.

## Keep my direction in view while I write

When I choose **Edit letter** in a Campaign, I can ask to see the direction I saved for this language. I can check the words and their source while I write, refresh the reading or put it away. My letter changes only where I type. Opening a letter, reviewing its facts, saving a draft and making a file do not consult writing preferences.

In a supported editable letter, place **Show my writing direction** near the editable sections. Identify the applicant and exact document language. Only show words confirmed for that language at the last successful check. Identify them as entered by the person with their original confirmation time and make clear they are a reference. Distinguish a missing direction, a different language, a pending change, withdrawal and failed verification without showing other or old wording. Never prompt for another enrollment here. Keep writing, Save, Undo and Back available on all outcomes.

[Use the Italian and Swiss French examples](quickstart.md#consult-a-direction-during-a-personal-edit) to check both entrances. This is a read-only reference. It grants no right to use a preference for a proposal, a factual statement, learning or model input.

## Write the next letter in the selected style

[Local preparation](https://github.com/Ejupi-Labs/kareero-harness/issues/58) starts from a real Campaign cover letter. The applicant sees which wording and language the local writer can use beside the selected facts. They can inspect the reason, revise the preference or return to the same selection. An explicit local draft uses the confirmed state at admission. Keep the existing source-only document available and distinguish it visibly from composed writing.

- **FR-L1** For Italian and Swiss French, offer a local draft with two attributable body passages, the exact vacancy and the chosen evidence. The shorter style changes the writing itself. Preserve literal quotations, confirmed wording, order, dates, roles, qualifications, quantities and employer attribution. Show the effective language and any unsupported or excluded direction. A reader must know when the local writer cannot apply their words.
- **FR-L2** Bind a new preparation to the same enrolled applicant, original review operation, current preference, source selection, content and writer version. A late preference change cannot silently alter a request. Recover the exact admitted letter after closing the application. When a change commits first, a stale attempt requires a new deliberate review.
- **FR-L3** Preserve preference evidence and generated passages during review, the original Word save, editing a later version, its Word save, Check and History. Preserve an earlier version after revision or withdrawal. Keep personal source lookup with the original applicant. Old source-only letters retain their original bytes, meaning and controls.
- **FR-L4** Save and personal edits have no reusable writing effect unless separately and deliberately confirmed. The local writer cannot contact an employer or a model. Authored examples and model composition have their own acceptance paths.

Follow the [admission and output contract](contracts/local-letter-preparation.md) and [matched comparison](quickstart.md#prepare-a-local-draft-with-a-confirmed-direction).
