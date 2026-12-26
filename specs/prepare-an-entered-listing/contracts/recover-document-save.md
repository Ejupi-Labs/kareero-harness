# Recover an entered job's original document save

This refines FR-04 and FR-05 and tasks T004 and T005 for manual listings. Both deliberate entry points use the same local packet workflow. Keep the existing storage key, existing native operations, evidence checks, export format, old valid pending records and behavior for other sources. Changing a title, a URL or the order of goals cannot change which operation is checked.

## Before dispatch

- Keep only the existing goal ID, entered vacancy ID, operation ID and digest for recovery. Never store document text, evidence or contact details in the recovery slot.
- Read the exact goal and job slot. Reserve and read back the reviewed operation before sending Save. If the device cannot do that, send nothing. Explain what happened, retain the review and let the person try again or go back. A different valid outstanding save takes precedence. Give the person its own Check, never overwrite it.
- Treat malformed, foreign, inaccessible or changed storage as unresolved. Do not clear or replace it. Offer another read and a way back. A well-formed operation in storage proves neither provenance nor completion. The native store and the existing selected-source validation decide those.

## After an interruption

- A pending operation takes precedence over loading current drafting data. Show **Check this save** on reopen, even when the current fact list is unreadable. No automatic replay, preview, export or navigation. Failures of Check, including conflict or mismatched evidence, leave the original attempt available. Only a successful explicit Check that finds no saved version offers **Retry the same save**. Revalidate the retained identity before retry. A fresh failed check withdraws any earlier permission to retry.
- A matching saved response opens the exact previous text, version and deliberate paired Word export without requiring a current profile read. Fetch current evidence before revising. A failed revision attempt must preserve the recovered version. To start over after an explicitly expired review or stale input on Save, fetch fresh evidence and require a new review. Uncertain saves remain pending. Clear only the same retained attempt after a matching success, a definitive refusal of a fresh first Save before commit or a confirmed native closure. Respect disposal and a replacement in storage during a delayed response.
- Keep the job and goal visible, announce the result, preserve keyboard access and return to the same entry control. No adoption by an agent, provider, model, delivery or submission.

## Acceptance

1. Reproduce a dropped reply after a committed Direct save. Retire the view. With two goals and same-title manual jobs, reopen via the Agent session. The other job and other goal cannot recover that attempt. On the exact job make current profile context unavailable. Check must recover the original version and both export paths, with one Save overall. Back must restore the original entry. Repeat with the two entry points reversed where the UI differs.
2. Exercise an unreadable or full store, malformed and changed records, a mismatched reply, a conflict during Check, an absent result followed by a failed check, a late result after departure, a successful exact retry and an expired review. Verify operation identities and call counts. Verify the saved version survives an unsuccessful revision.
3. Recheck ordinary preparation, earlier source compatibility and the installed success route. Distinguish controlled interruptions in the renderer from a naturally successful installed save. No test-only fault injection in the product.

## Close an unfinished save

If the app stopped after reserving the recovery slot but before commit, a later process can no longer repeat the original in-memory review. A failed retry, an empty Check and the passage of time cannot tell us whether another writer can still commit.

- Only after a successful explicit Check with no receipt offer **Close unfinished save** alongside **Retry the same save**. Explain that Kareero will open a version already saved, otherwise the unfinished save will stop and the person must review the documents again. Earlier versions are kept. Keep the existing way back. Never close automatically. A new Check, a Retry or departure invalidates this choice until the next successful absent Check.
- On deliberate activation recheck the same readable four-field slot and issue one `close_unfinished_packet_save` for exactly that operation. No new renderer path, review content or general cancellation capability. Only the main window can invoke it. Validate the existing goal, linked manual observation, canonical operation ID and digest, with closed input. Never touch another listing, a provider packet, the current profile, assessment, earlier version, export, model or application.
- Use the ordinary packet database's immediate writer transaction for both decisions. Once held, look up the exact committed operation again. A verified matching version wins. Return `{status: "saved", version}` with the full verified packet. Reject an operation ID already saved under another scope or digest. Do not equate damage, busy or read failure with absence.
- If no version won, durably record closure of only the exact goal, manual vacancy, operation and digest before releasing that transaction. Use a separate owner-private SQLite file with an exact schema and application identity, the existing private database checks and synchronous commit. Store no applicant text. Repeating the same closure returns the same result. Never overwrite another identity. On the manual Save path consult the closure record inside the same immediate packet transaction before inserting, including when a live review was cloned before closure. A matching closure permanently refuses that late insert. Unrelated new reviews remain possible. Ordinary reads, previews, Check and successful packet saves create no closure store. No change to existing provider or Browser behavior. Only this feature introduces manual packet saving in a supported build. No mixed development builds or independent deletion or rollback of private databases are supported.
- A confirmed closure returns `{status: "closed", operation}` with the exact identity. Validate the complete result before acting on it. Recheck the still-mounted owner and exact current slot before clearing. A matching saved version uses the existing recovery and export route. After closure explain that this attempt did not save a new version, load current evidence and history and require a new review. A failed reload must allow another read and Back. If cleanup fails, the same Check and idempotent close must remain possible. Preserve changed, lost or unreadable slots, and conflicting, ambiguous, malformed or late outcomes. Restore a visible keyboard target and announce the result in both entry points.
- Test both native commit orders across independent connections, including a delayed original with a previously valid review, exact replay after restart, absent and committed cases, damaged records, wrong scope, mismatched digest, late original or reply, an unrelated earlier version and a new deliberate review. Check the real command allowlist and both mounted entry points. Count calls and inspect stored bytes. Keep Check passive. Closure alone must never create a packet version, write an export or contact a service.

## Loading an entered job

Move focus to the application heading when the person opens this editor, before the first read. Keep a visible loading state. Hiding the launch control must not cancel that initial load. If the person moves to another control while Kareero is reading, populate the panel without reclaiming focus or scrolling back. Apply the same rule to the Check and closure results. Navigating away retires the view and all its pending UI updates. Reproduce with delayed successful and failed reads, focus moved elsewhere, a hidden launch control and disposal from both entry points. Keep provider behavior unchanged.

### Show the original saved versions after reopening a manual job

The [installed manual packet visit](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/51826314258/job/160224602289) independently verified the first saved packet after the window closed. On the second launch it reached the same listing, reopened its assessment, returned to the listing and activated **Prepare application packet**. It stopped before finding the original saved version. The receipt does not establish whether the passive load failed, its result was held, or the native reading could not identify the history.

- Use the existing initial context read for the exact goal and entered listing. Before presenting its verified history, recheck that the same editor and original listing still own the visit, the editor is connected and visible, and the recovery slot is still empty. A new matching pending operation takes precedence and an unreadable or foreign slot remains unresolved. A replaced, hidden, retired or detached visit cannot publish late results. Do not fetch a different job, select a version, replay a save, prepare a review or export on this path.
- Publish valid saved versions as part of the initial passive display. Settling layout or scrolling while the original heading stays focused must not suppress the exact history. If the person has moved focus, scrolled or started reading or selecting text, keep that position and selection. Populate only the still-owned view without taking focus back, resetting scroll or replacing content they are reading. A later deliberate transition such as opening a version or leaving the editor keeps its own current-intent checks. An obsolete reply cannot complete that transition.
- Keep the exact manual job and goal visible if the history cannot be verified or an explicitly opened prior version is unavailable. Explain the problem at the point of use and offer **Load packet** for a fresh passive history read or **Back to listing**. Preserve known saved rows and any edits that belong to the still-mounted visit. Only a verified empty history can be described as empty. A read failure, missing expected version or changed result cannot imply a new draft is required, silently substitute a version or enable replay. If an exact pending save takes precedence, use its existing Check or reread control.
- In the existing bounded installed history read after the one Prepare activation, distinguish loading, explicit history refusal, a pending or unreadable save gate, and a complete ready history. Accept the expected exact version and original saved timestamp only in the same manual editor for the original goal and listing, with a unique available control and its existing ownership and focus checks before activation. Distinguish a missing or contradictory expected row and expiry with fixed reasons. No extra input, deadline extension, automatic refresh or raw readout. A receipt that proves only the first saved packet or a subsequent ready history does not prove that the saved version reopened or that both files exported.
- Exercise both manual entry points with an immediate first read, delayed completion during same-heading scroll, deliberate later focus and selection, a replacement or hidden/disposed editor, a new pending slot, and failed and verified-empty history. Use two same-titled jobs and a second goal with independent saved versions. Confirm one passive initial lookup, exact rows and explicit recovery, preserved reading position, and no new preview, Save, Check or export until their own deliberate controls. Then verify the original version and both Word files in the standard installed cold return.

## Interrupting Close itself

A process can stop during **Close unfinished save** as well as during Save. After restarting, a person must still be able to work on another job. Preserve the existing packet and closure formats, version identifiers, UI, IPC and the exact operation check above.

1. For the first legitimate packet writer, create the initial empty packet schema in an exclusive owner-private sibling. Commit, close, verify the expected schema, identity and absence of SQLite sidecars, then publish only if the ordinary name is missing. Where another legitimate writer won, validate its original before use. Never replace an existing packet database. No passive action initializes one. A pre-existing empty or damaged file is a refusal.
2. Hold the packet immediate transaction through the closure decision as above. Read the entire verified closure set from the existing authority. Require valid distinct operation identities and no conflicting operation. An existing exact match is an idempotent success. If the record is new, prepare the complete previous set plus exactly the new tuple in an exclusively created private sibling on the same filesystem. Use the existing identity, schema, privacy, synchronous durability and integrity checks. Close the writer and independently read back the exact set. No staged SQLite sidecar may remain at publication.
3. Recheck both the prepared original and the absence or original identity and contents of the prior authority. Install the first complete file without replacing an occupant. For subsequent closures use one atomic replacement of only the verified prior closure file under the same packet writer lock. Use the supported platform durability operation, sync the directory where supported, and verify the installed original and complete set before acknowledging. Never unlink the authority to make room. Preserve the earlier refusal of invalid files, unexpected journal, WAL or shared memory, incorrect mode, links, aliases and observed replacement. A failed verification or uncertain response keeps the exact pending attempt available for Check.
4. Killing the application at any creation or replacement boundary must leave either the complete previous authority (including genuine absence) or the complete successor. A new process never adopts an abandoned sibling or promotes its contents. Do not remove unrelated entries. Lost acknowledgement after publication is recovered by the existing Check and explicit idempotent Close. A closed attempt cannot be inserted by a delayed writer. An uncommitted attempt remains subject to ordinary Save versus Close ordering.

Exercise actual temporary owner-private stores using process retirement at first schema initialization, inside a staged journal, before publication and after publication before acknowledgement. Include replacing an existing closure, a cloned Save on either side, competing distinct closures, fresh processes reading the original version and an unrelated successful manual save. Confirm exact old or new record sets on disk, no empty authority, no orphan adoption and unchanged older exports. Keep every pause test-only.

## Use the same editor for a manual job and a Browser job

A person may open either listing through the goal or the Agent session.
A recovery slot alone cannot authorize closure. Offer **Close unfinished
save** only on an entered job and only when the latest successful,
deliberate Check of that exact pending operation found no receipt.
Require manual scope at the control, adapter and native boundaries.
Browser jobs retain their Check, Retry, conflict review, verified version
and deliberate attachment choice. Keep every other source unchanged.
A manual job cannot supply attachments for email or authority to apply.

Withdraw both Retry and Close on a new Check, either decision, replacement
of the attempt or departure. Include detached controls from an earlier
visit. Never reopen the choice on an expired review or an uncertain
response. A deliberate new Check may establish absence again. If a Save
already won, open exactly its version and offer the ordinary paired export.
If Close won, clear only the same marker, explain the outcome and read
current evidence and history. Let the person use a previous version or
start a new review. A failed refresh must have a way back and a way to
try the read again. Do not retry Save or Close for them.

Keep one visible label per answer and the original keyboard sequence. A
manual job can finish its first load after focus moves outside the editor.
Show the result without moving that focus, changing a selection or
scrolling back. Keep the same protection for Check and Close. Preserve a
newer interaction inside the editor if a redraw would destroy it. Keep
Back available while waiting. After departure, a delayed response cannot
update the next job, remove a marker or trigger a follow-up read.

Exercise both entry points, simultaneous and late results, active keyboard
and selection changes, withdrawal, malformed replies, manual and Browser
jobs with the same title, and the negative Browser control after an empty
Check. Run the existing native interruption cases and both installed
document journeys on the combined build. Confirm a fresh start can find
the original Word files. A separate attachment choice still needs actual
verified Browser exports. No delivery, account connection or submission.

## Open the document editor without a redundant section

After returning from the saved assessment of an entered job, a desktop visit reached **Review CV and cover letter**. The next native read stopped before reaching the packet heading or source. It encountered a second disagreement between a visible section and the parent reported for a child. That evidence does not locate the problem at the Motivation field.

- In both the goal’s retained job detail and the manual listings shelf, mount the packet in a neutral layout container. Keep its placement and styling. The editor’s own **Application packet** section and heading must remain the single entry to its content. Preserve the assessment view, the entered job’s source identity, the original question labels and answers, and one deliberate Review action. Do not introduce a new focus stop or remove the substantive source section.
- Back must return to the original action for that job when it is still available. Keep the existing departure, recheck, Save, conflict, Check, History and Word-file behavior. Do not change the data store or relax any native reader ownership check.
- Test both entry points, the assessment round trip, source and field visibility, Review and return to the same job. On the installed package verify the first read of the original motivation before typing, then the original packet, both reviewed documents, saved version and cold History. Include the separate job with a similar title and the original goal on return. A repeated parent conflict still fails the visit. Identify its actual location before changing any other section.

## Reach the original entered job before opening its saved versions in Agent

On a second installed visit the user returned from the original assessment and chose Prepare application packet. Before the packet or any saved version was reached, the native traversal descended into Agent’s Opportunities landmark. Its first child pointed back to the outer landmark instead. The visible Agent session and Opportunities cues were already present. No search control, saved result, packet heading or history heading had yet been traversed. This identifies the affected ancestor without establishing the cause of the native mismatch.

- In `src/agent-session.ts`, put the existing Opportunities region into its initial hidden state **before** the session is connected. Keep it out of the navigation order until the current goal’s saved session is available. Preserve the existing status, recovery control and behavior when a previously available session refreshes.
- Use one shared title for the region’s own accessible name and its first visible level-two heading. Do not retain a second naming reference through a hidden child. Preserve the existing heading ID and programmatic focus, landmarks outside this region, control identity, keyboard order, saved selection, search text, entered-listing detail and return targets. No automatic focus change, copy or new request.
- In the mounted session, test the actual first connection, a delayed first read and its failure, explicit recovery, the original visible controls, and a departed goal. Check the original manual listing, assessment return and packet return. Existing Direct Save, Browser saved-version focus and approval tests must keep passing.
- Require the same installed second-window search, original assessment, verified history row with the first saved timestamp, one opening, original reviewed CV and letter, exact new pair, close and durable readback. A passing first window or a matching title alone cannot qualify this route. Keep the existing native ancestry, identity and focus checks unchanged.

## Reach the saved version of an entered application before its empty fields

The second installed window returned to the original job after reading its assessment. The full native reader refused at cold History before activating a saved row. Its refusal does not establish a missing row or its location in the native tree. The empty editor currently makes someone returning through either entry pass new application fields before reaching the documents they already saved.

1. In the first verified context for an entered job, keep the mounted packet heading, status and visible job, goal and listing identity. If the context has saved versions, present the existing **Saved versions** group, latest first with its exact version and time, then the original source evidence, blank editor and Review. Publish these nodes in one ordered insertion. The latest version is the first new control in keyboard order. Do not select, fetch or open it automatically. Preserve the person’s current heading, text selection and scroll. If they have already reached Back or are reading the panel, put the entire group after Back as today. Keep the empty-history route.
2. Scope the change to that first successful manual load, including an explicit retry. Keep permission to open tied to the exact operation, version and saved time. Preserve later history changes in place, the original editor and callbacks, stale-result and dirty-draft protections, status and focus on failure, pending and uncertain recovery, and both Browser and existing review and revision paths.
3. Exercise immediate and delayed entry, explicit recovery, the other job with a similar title, Back and selected text, and deliberate open in both routes. Confirm the new keyboard order, one insertion, unchanged focus, preserved text and zero unrequested reads or writes. Keep the exact independently closed first timestamp and original listing, unique History owner and row, complete fresh tree at discovery, during keyboard traversal and immediately before Return, visible focus, exact reviewed documents, two verified new files and ordinary return. No flat-reader substitute, relaxation of native ownership, additional activation or retry.
4. Distinguish a failed cold reader at discovery, movement or last check using only the already-held unavailability and the current step. Accept these closed failures only at the existing cold History boundary. Keep form reader retirement, window failure and other causes distinct. Never emit native content, change timing or grant progress for an incomplete step. Check all three cutoffs with zero opening Return.
