# Keep my experience with an employer private

From a verified saved company I can write down what happened, revise my note or remove it. I can do this before excluding anyone. When I return from Excluded employers I see my current note for that same employer, including after reinstatement. My other goals show the same note. Another applicant and a namesake see their own information. The note never supplies public company evidence, permission or a reason to block a future action.

## Person and company

- Use the existing controlled Linux applicant, workspace and exact verified saved company. Re-establish current applicant, goal, original association, native company identifier and identity under the held owner before disclosure and again for a change. Match the company independently of the visible goal, decision and exclusion scope. A name, domain, web address, ordinal, foreign request or note text cannot choose an employer.
- Reuse the current native selection and verified employer admission. Issue distinct expiring note actions for the selected company and a specific original shelf entry. A current or closed decision may locate the employer but never authorizes editing by itself. A change of applicant or lost custody withholds text and retires the prior editor. No raw owner keys or durable identifiers enter a webview. A withdrawn source is never upgraded to fresh evidence by a note.

## Separate local store

- Use an independent prepared SQLite pair in the original applicant's held workspace with its own owner, spent witness, database, journal and distinct owner purpose. Issue only the protected unused marker on both fresh enrollment paths. Do not initialize storage on read, on opening or cancelling an editor, or on an exclusion. Missing legacy evidence, partial initialization, loss or replacement cannot mean empty or authorize provisioning. A first save which stopped may be completed only by the person's own [set up again](#set-up-private-notes-again).
- A deliberate first Save may consume only that unused marker. The current record is keyed by original employer and held account, with a fresh native revision after every change, including removal. Store one current value or a deletion marker with no previous text. Keep a single bounded plain-text note of at most 4096 UTF-8 bytes per employer, without NUL or control characters except newlines and tabs. Reject blank input. Do not silently truncate or convert an empty Save into Remove. Use an exact bounded format, original owner checks, and compare the expected revision under the exclusive writer. Two editors cannot overwrite one another silently or revive a deleted note. Keep the existing private store protections and limits. Deletion covers the current logical record and any retained native projections. It makes no claim of forensic erasure.
- A passive read distinguishes no note, saved text, removed and unavailable. On ambiguous settlement show Check, re-read only the current value for that same owner and employer and reconcile against the original intended change. Require the original operation or intended revision. A different change, even to identical text, cannot confirm an earlier operation. Never retry a write automatically. No independent note failure may change or prevent exclusion, reinstatement, history or eligibility. Never use the decision ledger or its capacity for notes.

A later save which stopped inside its transaction is ended at the next start as described in the [followed company contract](../../follow-companies/contracts/followed-company.md#durable-recovery-and-compatibility).

## Set up private notes again

The states and words are in [words after a stopped first save](../../finish-a-stopped-first-save/contracts/words-after-a-stopped-first-save.md).

The first Save writes the spent marker, the `Reserved` line of the owner record, an empty database, an empty journal, the `Complete` line and only then SQLite's first transaction. Today only an unused record may create, so every later stop leaves notes unavailable for good. No crash is needed: a visit which ends during that save, or a first transaction which rolls back, leaves the same state. Application reports use the same record and [the same action](../../record-prior-application/contracts/prior-application-history.md#set-up-application-reports-again).

These stores have fixed file names, and the one-time permission to create cannot be issued again. The action therefore **completes the same creation**. It only appends to the record and only fills files which are proven empty.

| Owner record | Files | What the action does |
| --- | --- | --- |
| Unused, and the marker written in full or in part | Database and journal absent | Completes the marker, adds `Reserved`, continues |
| `Reserved` | Each file absent or empty | Creates what is missing, adds `Complete` |
| The `Reserved` or `Complete` line written in part | It is the beginning of the only possible next line | Completes that line, continues |
| `Complete` | Both recorded files present and the database empty. The journal is empty; or cleared and no longer than one header sector (512 bytes), so that it holds no page record; or active with a header which records an original size of zero pages | Cuts the journal to zero length through its held handle and syncs it |
| `Complete` | Some pages, and an active journal whose header records an original size of zero pages | SQLite rolls back, then as above |
| `Complete` | Committed pages, no active journal | The store is complete. Set up is not offered and changes nothing |
| `Complete` | Committed pages and an active journal of a later save | Set up is not offered. **Finish the interrupted save**, below |
| Anything else | For example a missing or different file, a `Reserved` record beside a file which is not empty, an unused record beside an existing database, an empty database beside a longer cleared journal or another active journal, or a first record line written in part | Cannot be used. Nothing is changed |

A first transaction which rolled back leaves at most that one header sector. A cleared journal which is longer comes from a later save and still holds earlier words, so a database emptied beside it is never set up: the journal may be the last copy. A database emptied after only its first save looks like a rolled-back one, and then no copy of a record is left to lose.

A line written in part may stop inside a device number. Comparisons with a record ignore that number, so the line is completed with the digits already written. A number which an earlier line recorded is never replaced.

The state is reported by the existing note command, in answer to opening the note and to **Check**, and the two actions are two further requests of that command, each naming the same company and current source as opening does. A successful action answers with the note read again.

The action then commits the empty tables, so the store opens normally. The person enters the note again. If the action stops, the same action continues later. It does not send the words typed before the stop. Opening, reading and **Check** write nothing. It needs neither a goal nor a posting and uses the existing note command and permissions. An unused record without a marker and without files is the ordinary untouched state: the first Save works as before and nothing is offered.

One exception is deliberate and named. An unused record with a written marker and no database or journal cannot be told apart from a record which someone cut back by hand after deleting both files, a state Kareero otherwise treats as spent. A real stop leaves exactly this state, so the action is offered. Both files must be absent, so nothing existing is overwritten, and the page says that Kareero *found no saved private note*. Saving a note alone still refuses in this state.

A later save which left an active journal is ended at start. If it could not be, the page finds the journal itself and offers **Finish the interrupted save**, which runs SQLite's own rollback under the same custody. The change which was being saved is undone and the page says that it must be entered again. A profile with no owner record, marker, database and journal has **No storage**, and nothing is offered; a missing record beside any of the other three is "cannot be used". A complete store is never offered set up, and is offered Finish only while its own recorded journal is active. A missing or replaced file, another profile's record and a linked file never offer an action and stay unchanged. The previous release opens a completed store.

### Acceptance

| Criterion | Verification |
| --- | --- |
| After a stop at every row, a restart, the action, one save and one read work, and a second stop inside the action can be continued. | Native cases in the isolated Linux account. |
| Opening the page changes no byte, and saving a note alone still refuses. | The same cases; the existing refusal tests pass unchanged. |
| A store with one committed note and no active journal, a missing or replaced file, another profile's record and a linked file never offer an action. | Refusal cases which compare every byte. |
| A database emptied in place after a second save is "cannot be used", and the journal keeps every byte. A missing record beside a marker or database is "cannot be used", not "No storage". | Refusal cases which compare every byte. |
| A later save stops and start-up recovery is refused. Finish gives back the earlier notes exactly, without the last change. | Native case in the isolated Linux account. |
| The previous release opens the completed store. | The previous release on the same account. |

## Direct editing

Keep **Private note** separate from the goal-specific follow reason and the exclusion controls. State that only the applicant sees the note and saving it has no effect on searches. Offer **Add note** or **Edit note**, **Save note**, **Cancel** and a separate confirmed **Remove note** when a note exists. Keep the employer and context visible, place focus in the editor and return to the initiating control or new note state. Preserve entered text through recoverable failures. Before replacing unsaved work require explicit discard or let the person remain. Suppress stale replies on account or context change. Restore focus, announce the result once, and do not echo private text in live regions. Use plain text with wrapping in compact layouts and large text. An unavailable note must never appear as an empty editor.

While a save is unconfirmed or the note cannot be read, keep showing the written note as selectable text outside live regions. If a change is still unchecked, the question before leaving says that the written note will be cleared from the page. Verified by the private note renderer tests for an unavailable and an unconfirmed save.

A note editor lasts five minutes. Save and Remove on an editor whose time has run out write nothing and answer that it expired, also when the company was read again for another editor or an application in the meantime. Such a reading releases the review and the file watches of the ended editor and keeps only its key, until its save or removal is answered. The page says the note was not saved or removed, keeps the draft, and offers to read the current note into a new editor. Verified by the renumbered company check through the company note command, also with a preparation between the end of the editor and its save, the note adapter test and the private note renderer test.

A company note editor and an open application which is being prepared hold a review of that company with file watchers, of which the system allows each person only a few. All note editors and the open application of one shown company share one review, so opening the note and preparing an application, in either order, hold no more watchers than the note alone.

A review ends when a file which it watches changes. Before the company is read for an editor or an application, editors whose time has run out release their review and keep their key, and an ended review is released from its other editors and from an offered application. Saving that offer still answers that it is stale. An ended editor is dropped once its expired answer is given. Editors with a review and the offer are dropped together when the company detail they belong to is retired or replaced. A new review is taken only from a detail which is still unchanged, so after a changed company file the company must be read again.

A saved note changes none of the watched files. Preparing an application afterwards uses the same review, reads the employer exclusions and the documents again, and refuses an employer excluded meanwhile. Closing the note alone keeps the one review of the company still on screen. Verified by the renumbered company check, which counts the file watchers held after a note and an application in both orders, a saved note, a changed company file, a new reading of the company, leaving the detail and an expired editor. The note editor check prepares after a saved note and after an exclusion made meanwhile.

## Share one review with the open application

Not built yet: see [tasks](../../finish-a-stopped-first-save/tasks.md).

Linux allows each person only a limited number of file watches, shared by all programs. A company detail holds one review with file watches. Today the private note and the open application each take their own, so a company with both holds that many more.

- The company detail keeps a weak reference to its current review. The note and **Prepare an open application** ask one function for it. That function first releases the reviews of expired editors and an offer whose review has ended. It then returns the live review, or takes a new one.
- The two readings inside one review stay, because they are independent on purpose.
- A saved note changes nothing the review watches, so no new review follows it. **Prepare** reads the exclusions and the documents again each time.
- After any change of the company files, **Prepare** releases the old review and then takes a new one.

Verify with the watches counted: note then Prepare, and Prepare then note, hold exactly as many as the note alone. Reading the code gives 20; the test confirms or corrects that number. After a saved note, Prepare still works and refuses an employer which was excluded meanwhile. Leaving the company releases all of them.

## Required proof

First add failing controls for an untouched note store, deliberate first use, fresh-process readback, concurrent changes, edit and confirmed removal while an exclusion stays active, two goals, two namesakes, a second applicant, closed decisions, missing owners and substituted files. Compare company, exclusion, original application and policy outcomes before and after each operation. Allow note text only in the transient private editor and authorized note view, the dedicated local note Save input, the authorized local note read response, and the protected note store. Inspect every other command, worker payload, network capture, log, diagnostic and model input for zero note content. Test these narrow private paths independently. Verify keyboard operation, narrow and enlarged layouts, active selection, late replies and return after restart. Keep ordinary exclusion decisions and history behind the existing [employer policy](employer-exclusion.md) acceptance boundary. The company-only private path below has its own narrower acceptance criteria.

## Open my private note from a saved company in Direct

On an enrolled Linux desktop, from a saved goal in Direct, choose a followed company and verify its current source. Use **Private note** without making an exclusion decision. The invitation shows who the note is for and that only I can read it here. It appears independently of the exclusion controls. Require a deliberate open before retrieving any private text. Keep the existing separate local store, usage limits, evidence and ownership rules, explicit removal, revision checks and lost-reply recovery. A newly enrolled owner can use the prepared unused witness. An existing owner must already have the exact protected unused witness, the established original note pair, or a stopped first save which the person completes with [set up again](#set-up-private-notes-again). Never reconstruct a missing private store or silently provision an earlier applicant.

Only the original local Linux main window gets the narrow private note command in ordinary use. Reuse the current saved company evidence, live goal session, issuer and enrolled ownership check for each request. Require a strict envelope and company location for Open, Save, Remove and read-only Check. Reject a history selector, history mutation or another action before admission. Preserve the existing controlled history path separately for its established test host. Keep every decision, exclusion view, policy worker, other platform and nonlocal surface at its prior boundary. A note cannot change a suggestion, approve a draft, supply text to a contact, or authorize a worker.

Choosing another company, changing goal or leaving for a draft must respect a dirty private editor or pending result. Discard requires a visible choice. On loss of the original session, dispose private content and refuse stale replies. When this removes a note which was typed and not saved, or whose change was not confirmed, the page [says so](../../follow-companies/contracts/followed-company.md#renderer-contract). Responses received after hiding the original view cannot reveal text when another company is current. Do not mix private text into a company summary, history row, ordinary status, outward draft, model, diagnostic or clipboard action. Keep the editor usable with a keyboard and wrapped text. Return focus to the initiating note control after closing.

Test ordinary permission and command dispatch with company and forbidden history requests, read-only opening without initialization, an original and a same-name employer, stale and late editors, Save, fresh-process readback, edit, unresolved acknowledgement, confirmed removal and unchanged company or exclusion state. Verify the built Direct route without the exclusion option. The controlled history cases and the employer policy acceptance conditions still apply before activating the exclusion shelf. Require actual installed use, independent review and delivery checks before claiming ordinary acceptance.
