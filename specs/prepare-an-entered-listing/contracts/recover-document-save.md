# Recover an entered job's original document save

This refines FR-04 and FR-05 and tasks T004 and T005 for manual listings. Both deliberate entry points use the same local packet workflow. Keep the existing storage key, native operations, evidence checks, export format, old valid pending records and behavior for other sources. Changing a title, a URL or the order of goals cannot change which operation is checked.

## Before dispatch

- Keep only the existing goal ID, entered vacancy ID, operation ID and digest for recovery. Never store document text, evidence or contact details in the recovery slot.
- Read the exact goal and job slot. Reserve and read back the reviewed operation before sending Save. If the device cannot do that, send nothing. Explain what happened, retain the review and let the person try again or go back. A different valid outstanding save takes precedence. Give the person its own Check, never overwrite it.
- Treat malformed, foreign, inaccessible or changed storage as unresolved. Do not clear or replace it. Offer another read and a way back. A well-formed operation in storage proves neither provenance nor completion. The native store and the existing selected-source validation decide those.

## After an interruption

- A pending operation takes precedence over loading current drafting data. Show **Check this save** on reopen, even when the current fact list is unreadable. No automatic replay, preview, export or navigation. Failures of Check, including conflict or mismatched evidence, leave the original attempt available. Only a successful explicit Check that finds no saved version offers **Retry the same save**. Revalidate the retained identity before retry. A fresh failed check withdraws any earlier permission to retry.
- A matching saved response opens the exact previous text, version and deliberate paired Word export without requiring a current profile read. Fetch current evidence before revising. A failed revision attempt must preserve the recovered version. To start over after an explicitly expired review or stale input on Save, fetch fresh evidence and require a new review. Uncertain saves remain pending. Clear only the same retained attempt after a matching success or a definitive refusal before commit. Respect disposal and a replacement in storage during a delayed response.
- Keep the job and goal visible, announce the result, preserve keyboard access and return to the same entry control. No adoption by an agent, provider, model, delivery or submission.

## Acceptance

1. Reproduce a dropped reply after a committed Direct save. Retire the view. With two goals and same-title manual jobs, reopen via the Agent session. The other job and other goal cannot recover that attempt. On the exact job make current profile context unavailable. Check must recover the original version and both export paths, with one Save overall. Back must restore the original entry. Repeat with the two entry points reversed where the UI differs.
2. Exercise an unreadable or full store, malformed and changed records, a mismatched reply, a conflict during Check, an absent result followed by a failed check, a late result after departure, a successful exact retry and an expired review. Verify operation identities and call counts. Verify the saved version survives an unsuccessful revision.
3. Recheck ordinary preparation, earlier source compatibility and the installed success route. Distinguish controlled interruptions in the renderer from a naturally successful installed save. No test-only fault injection in the product.
