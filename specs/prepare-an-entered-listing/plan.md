# Implementation plan

Build from the current desktop on [main](https://github.com/Ejupi-Labs/kareero-harness/commit/a94770b7ea8e0e1994f4d01eca7ed70844a256c6). This extends [manual inspection](../goal-agent-session/spec.md#find-and-inspect-manually-entered-listings) with deliberate human actions. The shared Agent search contract and its model and automatic tool limits stay in force.

1. Establish the negative boundaries first. Audit every packet lookup used to initiate an application, email, attachment, scheduled or Agent action including explicit approval and replay. Reject manual identities and manual evidence at authoritative native entry points before any claim, disclosure, preparation for delivery or external operation. Do not weaken existing model and typed Agent refusals. Preserve export through the standalone local file path.
2. Resolve a linked entry in [assessment storage](../../src-tauri/src/assessment_store.rs) using the existing native goal and manual listing stores. Use a distinct optional observation in [assessment evidence](../../src-tauri/src/vacancy_assessment.rs). Follow the [shared contract](contracts/entered-listing.md) for identity and compatibility. Use existing transactions, history and replay. Add no new network adapter, dependency or migration. Keep the legacy SQLite table name internal.
3. Reuse [packet review](../../src-tauri/src/application_packet.rs) and immutable versions. Compare exact source and profile revisions at effect. Keep old hashes valid when the new field is absent. Test source identity, refusal, history and export in the native suites.
4. Share a small human-operated review route across [manual listings](../../src/manual-listings.ts) and [the Agent session](../../src/agent-session.ts). Use the existing local assessment and packet service controls. Keep the parent inspection mounted while an editor owns the view. Restore the original button on Back if it is still current. Do not route a manual ID through the Agent vacancy-selection, plan or tool commands. Render the new provenance and guard controls in the shared editors. Preserve other sources' labels and actions.
5. Exercise cold offline use through both entry points. Observe compact and regular layouts, text scaling, light and dark themes, keyboard, pointer, spoken output, empty, busy, cancellation and recovery. Confirm behavior independently, including direct native calls. Keep provider acceptance and sending out of these checks.

## Delivery order

Review specification first. Keep native evidence, native delivery guards and renderer work isolated. Agree one owner for each changed source. Integrate the delivery guard before making a manual packet available. Retain failing controls, exact clean build and check results, independent review and platform evidence. [Tasks](tasks.md) name the expected checks.

## Close a save whose review was interrupted

Add a separate main-window action for a linked, manually entered job. Check remains read-only. Serialize closure and the last authorization to insert a manual version under the same immediate packet transaction. Keep a small private record of definitively closed operations separate from the existing packet database. No migration of old databases, saved versions, operation hashes or recovery slots. Reuse native scope checks and validated readback, both desktop editors and their status and focus handling. See [the conflict cases and commit order](contracts/recover-document-save.md#close-an-unfinished-save).

### Preserve the next review across interruption of Close

Follow [the interrupted Close contract](contracts/recover-document-save.md#interrupting-close-itself). Use same-directory preparation for the first packet schema and each complete closure authority. Reuse the private database and original-file checks and the existing immediate writer transaction. The first publication cannot replace an occupant. Only an existing verified closure authority may be replaced. The shared packet database stays at its original identity. Keep passive reads, existing providers and the saved document record unchanged.

### Open the cover-letter question

Apply the previously verified single native label and focus-context behavior to the manually entered packet fields and checkboxes. Reuse the current installed manual form observer and its independent controls, including read-only reader identity, exact label and focused ancestry checks, bounded keyboard traversal and teardown. Keep the ordinary standalone package verification and the existing [recovery contract](contracts/recover-document-save.md). Verify the [cover-letter question](installed-linux.md#open-and-answer-the-cover-letter-question) and the original reviewed documents on the exact candidate.

## Return from a first career fact

Pass the current Career profile into the local editor through the goal and Agent routes. Mount its fact controls temporarily with a scoped return to this packet. Preserve its own draft and confirmation receipt across unmount. Keep the application editor and its answers in memory. Guard the return with the existing context, recovery and visit checks plus exact source and history comparison. Update only the available facts. Keep the ordinary profile and CV wording returns separate. No new storage or native command is needed. Follow the [shared return contract](contracts/confirm-a-fact-in-the-application.md).

## Qualify the first career fact in the installed application

Follow the [new installed path](installed-linux.md#confirm-the-first-career-fact-from-the-installed-application). Adapt the existing entered and captured packet actors and share the first-fact keyboard/readback steps where their scope agrees. Use existing independent form observation, role and relation validation, cold record readers, Word comparator and receipt supervision. Extend the recorded stage and failure sets only for actual new observations. Keep existing runner modes and receipt schemas independent. Add a first-fact mode for each document journey and use the same installed package, two entered windows and three captured attachment windows. The separate Browser assessment journey keeps its established contract.

For the captured mode, move the existing Agent selection to the first visit and verify that exact two-request state before the cold Direct packet read and subsequent passive Agent reopen. Extend the internal independent record comparison to bind the original Agent ledger across those closes and the deliberate third-window attachment selection. Verify the entered and captured name, contact, motivation and confirmed Project receipt in the exact mode-specific packet and physical Word pair. Add failing synthetic observer, schema, effect and artifact controls before changing the actors and runner. Product, permissions, native storage and component behavior need no change.
