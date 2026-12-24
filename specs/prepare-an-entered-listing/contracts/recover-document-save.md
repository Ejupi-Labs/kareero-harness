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
