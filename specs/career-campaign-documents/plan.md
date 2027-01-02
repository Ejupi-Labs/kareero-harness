# Plan: career campaign and documents

1. Review the inventory and proposed semantic contract with the runtime owner and independent QA. Incorporate generalized requirements, supported formats, data and privacy constraints, and decide exact scope and milestone boundaries. Version the agreed contract before application code.
2. Define source/goal/document/version and sent-artifact ownership, migrations and rollback, bounded native interfaces, operation identity and background recovery. Establish a synthetic fixture corpus and an executable contract at the native boundary.
3. Build the first vertical: explicit PDF/DOCX selection and byte-preserving version import, plain-text/Markdown narrative and fact candidates, duplicate/conflict review, goal/listing selection and correlated portal/mail digest receipt projection. Preserve originals, isolate narrative from facts and goals, and handle refusal and cold recovery. The UI owner also owns dedicated native import/version modules; the runtime lead registers commands and owns scheduler/transport.
4. Extend profile, goal-scoped narrative and multiple-goal work views; demonstrate pending questions, stale-result fencing and accessible background status.
5. Add existing-document choice, fact-grounded agent CV draft, editable letter, optional photo, and version-bound preview/export. Verify actual rendered artifacts and exact custody of sent or historical bytes with controlled connectors.
6. Run focused unit and integration tests, then independent QA through the normal desktop at ordinary and minimum size, including keyboard/screen-reader, offline, failure/recovery and cold reopen. Report exact build and platform evidence. Do not equate synthetic UI or source inspection with a shipped capability.

The specification and each interface delta are versioned and available for review before the corresponding implementation. The reviewed slice can proceed before the specification reaches main. Product, browser and delivery work owned by other contributors remain outside this UI lane.

## Distinguish saved versions in the packet

The [packet choice contract](contracts/packet-document-identity.md) refines the existing local document selection. Use the same `createCampaignPacket` controller in `src/campaign-document-packet.ts` on both paths through `src/campaign-packet-picker.ts` and `src/native-campaign-document-packet.ts`. Preserve the existing adapter and wire types. Keep the chosen document metadata and role together in memory for that controller. Reconcile validated pages against the retained choice before deriving the current ordered members. Keep a packet receipt independent from the current checkboxes.

Use ordinary labelled controls and readable text inside `.campaign-document-packet` in `src/styles.css`. Check the complete names, keyboard focus, copied text and delayed arrivals in the actual webview. A version always travels with the choice, even before a duplicate appears on a later page. Short digest prefixes cannot distinguish equal bytes. Avoid a picker-wide redesign or any change to the shared input defaults.

Limit this increment to the desktop packet and its renderer tests. The native profile, import, provenance, inspection, delegated original-only choice, attachment review and delivery rules are unchanged. Existing packet records require no migration. Removing the presentation change must leave those records readable.

## Keep reading during document entry

The [Panta entry check](contracts/packet-document-identity.md#reading-during-the-panta-entry-check) is a separate renderer change. In `src/native-campaign-document-packet.ts`, tie the existing eligibility promise to the exact activation, host and mounted visit. Use the existing packet reading checkpoint in `src/campaign-packet-reading.ts` through the controller in `src/campaign-document-packet.ts`. Preserve the source of eligibility in `src/campaign-packet-picker.ts`, the wire contract and the checks after entry. No second lookup on arrival, second reveal handler, global input change, dependency or storage is needed.

Test the delayed boundary in `src/native-campaign-document-packet.test.ts` and the controller or picker tests where the interaction crosses them. Rollback of this follow-up leaves packet identity, saved records, the direct Campaign entry and all post-entry verification intact.

### Recognize one deliberate key press

For the [held Panta entry key](contracts/packet-document-identity.md#one-press-for-panta-document-entry), coordinate the existing mounted adapter, packet control and reading observer. Limit any helper to the same Panta visit. Recognize an inherited event before the reading observer would mistake it for a new action. Retain the press through a local redraw or entry into preparation while tracking the pending reply separately. Do not change global shortcuts, field handling, the material editor, eligibility or the direct Campaign path.

## Present the document entry result

Limit the [entry result](contracts/packet-document-identity.md#read-the-entry-result) to the current packet in `src/campaign-document-packet.ts`, first arrival in `src/campaign-reviewed-material.ts`, their local selectors in `src/styles.css` and focused renderer tests. Reuse the current activation and focus targets. Keep the reason readable after it is spoken. Scope the adjustment to the owned transition, including when a new read retires an earlier reason. Leave the eligibility adapter, shared announcements, global styles and subsequent editor behavior unchanged. Reverting this presentation change leaves the ownership and single-press checks in place.

For the [first audible explanation](contracts/packet-document-identity.md#make-the-first-explanation-audible), limit any temporary name extension to the same packet action in `src/campaign-document-packet.ts`. Use the single visible reason as the source. Keep release handling, entry checks, successful heading, other actions and shared speech unchanged.

## Keep Back visible during preparation

Limit the [Back arrival](contracts/generated-campaign-materials.md#read-back-to-packet) to `src/campaign-reviewed-material.ts`, its focused test and local material selectors in `src/styles.css`. Preserve the connected entry header during startup. Scope keyboard intent to the current preparation view and consume it at the matching focus change. A redraw cannot substitute for an arrival. Do not change the packet, shared focus rules, other editor controls, entry or delivery commands. Rollback leaves the earlier heading and refusal handling intact.

## Join packet return with the saved-document editor

Use the reviewed packet and listing navigation revision and the reviewed saved-document editor revision as the two inputs. Compare exact input and candidate identities, source and test coverage in the review record. Assemble one candidate for [FR-001 through FR-004](spec.md#return-to-the-same-packet-after-reviewing-a-saved-cv-or-letter).

| Source location | Integration decision |
| --- | --- |
| `src/native-campaign-document-packet.ts` | Keep `currentEntry` request ownership, controller checkpoints and `watchPantaEntryPress` through release, local redraw, preparation and Back. The older boolean request and separate adapter-level packet text observer would duplicate ownership. Carry `cvDraftWorkspace`, `correctSource`, `goalTitle`, `onLetterHistory` and `appStatus` through the mounted material adapter alongside scoped publication, eligibility, invoke and announcements. Return through the same packet controller with the currently mounted press lifetime. Scope Back, cleanup and delayed completion to the instance that owns the host. |
| `src/campaign-reviewed-material.ts` | Use the editor’s saved-draft, catalogue, saved-file and letter handling with the connected startup header and immediate Back arrival. Reconcile Back with the existing editor keyboard transfer handler so one matching key can reveal it once. Keep the actual title, guide and Back through initial settlements in the live preparation view. Preserve mounted-control and redraw checks for body actions, labels, fields, caret and selection. Back reads current availability and visit ownership even when the body changes. Retire the view on departure, replacement and disposal. |
| `src/campaign-reviewed-material.test.ts` | Retain the packet revision’s first-heading, Back arrival and startup order cases and the editor revision’s preparation ownership, stale control, source, file, focus and History cases. Compare shared test names with their assertions before consolidating. Keep the adapter’s Panta press, exact choice and renderer regressions and add focused join controls where neither input exercises the connected callbacks. |
| Auto-resolved routes and styles | Read the joins in `src/main.ts`, `src/campaign-packet-picker.ts`, `src/native-campaign-reviewed-material.ts`, the packet controller and `src/styles.css`. Check the scoped Campaign and retained Panta inputs, workspace and correction return, letter History anchor, existing saved-listing correction, packet controller and local outline clearance. Verify that route replacement, editor exit and remount retire the correct callbacks. Preserve editor-specific key and read ownership alongside packet entry. |

Keep renderer reconciliation at these joins and use the accepted editor behavior for drafted and authored CVs, membership, ordering, personal letters, file decisions and History. Preserve the existing native implementations and registration, persisted records, browser bridge and approval boundaries from the approved inputs. Treat a subsequent order action revision as a separate review input and incorporate its accepted delta once in a later candidate. Recovery of this comparison is by returning to the two exact inputs and replaying only the reviewed join.

Use the [verification matrix](acceptance.md) for reproduction and independent review. Capture separate results per route, source revision, file version and operation. Compare observed command envelopes and passive store evidence before claiming any native behavior.

## Read the original CV from a saved Campaign packet

Implement [FR-010 through FR-013](spec.md#read-the-original-cv-from-a-saved-campaign-packet) through the existing Campaign shortlist and Agent session packet entry. They already share the packet picker and controller. Add the read action to the saved member in that controller, with a dedicated renderer reader and view. Compose the new passive service at the shared native adapter using its existing injected invocation. Any adapter change is limited to that composition. Keep the existing packet and material services, decision logic, routes and in-memory pending-operation ownership. Use local styles and the existing packet reading checkpoint for visit, focus, selection and scroll ownership. The connected packet and exact member control supply the return target.

The existing picker creates this controller only after a currently eligible selection is established through the candidate commands. Inside that controller, earlier saved packets are already scoped to the same goal, Campaign and vacancy, independently of their earlier assessment and selection revision. The new reader can use that earlier binding after the packet is opened. Do not change the picker gate. Access to an older packet when no eligible entry remains is outside this slice and must be recorded separately from successful packet reading.

| Source location | Implementation boundary |
| --- | --- |
| `src/campaign-document-packet.ts` and dedicated packet CV reader and view | Render the member action only for a saved Campaign packet CV role. Retain the complete native packet receipt and zero-based member index. Validate both passive responses against the frozen snapshot and the original review. Own the exact request, connected controls and Back focus within the mounted packet. Keep choice, prior review and pending-operation state in their present owner. |
| `src/native-campaign-document-packet.ts`, shared picker composition and local styles | Supply the two dedicated read methods through the normal injected native call. Both Campaign entry routes receive the same capability. Use a distinct result for identification, unavailable evidence and comparison. Leave the existing packet command handling, Panta entry, material editor and channel callback envelopes intact. |
| `src-tauri/src/campaign_document_packet.rs` and dedicated packet CV reader | Use the existing passive Check with the exact native receipt and review digest. Validate the ordered membership, requested index, CV role, route scope and original frozen binding. The native reader owns the join and the recheck of all original evidence for each call. There is no need to present or save a packet or material. |
| `src-tauri/src/campaign_materials.rs` and `src-tauri/src/career_documents.rs` | Reuse the read-only generated document origin, exact material operation lookup, saved document receipt and actual generated-file byte guard (`read_saved_campaign_cv`). Compare the native material's full source and eligibility to the original packet. Project the retained ordinary CV paragraph and source data. Keep any narrow internal accessor within these existing ownership boundaries. |
| `src-tauri/src/saved_cv_inspection/plain_content.rs` | Reuse the supported plain DOCX decoding and ordered comparison. Extract a narrowly scoped pure comparison helper if necessary, with the packet reader first establishing byte custody and original review identity. Preserve the existing verified-binding entry and its checks for inspection and History. The packet reader never constructs an inspection binding or invokes an inspection operation. |
| Native command, permission and registration | Add the two narrowly named, main-window passive commands from the contract. Parse the complete bounded envelope and return the closed result per request. No new write access, persisted schema or browser capability. |

The existing `read_saved_campaign_cv_binding` and `compare_saved_campaign_cv_text` commands resolve a saved draft claim even when their reference is a material receipt or History anchor. The native test `legacy_and_generic_receipts_do_not_gain_a_draft_claim_at_takeover` covers their refusal for plain generic saves. Saved packet admission already allows plain generated materials from such saves. A direct call to those commands would leave the primary packet CV journey unavailable. Keep their contract, tests and renderer receipt behavior, and use the dedicated native join above with original generic save evidence. Do not extend inspection authority to packet-read evidence.

Use the frozen packet and generated material review and receipt as the accepted historical inputs. Their retained eligibility and source must agree fully, including fields omitted from the packet controller's display projection. Verify the original eligibility and assessment reference in that binding without renewing a grant or replaying current eligibility. A changed fact or assessment after the packet was saved does not itself invalidate the historical reading. A missing or contradictory retained record, source reference or physical file fails that read. Do not require an editable draft or a fresh assessment.

Add failing native and renderer tests before the corresponding implementation. Use the existing native fixture creators for real generic generated CV and saved-packet records. A successful test must compare the exact document bytes, generated operations, retained source references and packet receipts. Include both same-name and identical-byte versions and old generic saves in the legacy and current materials catalogue shapes. Keep the existing inspection, material, packet, route and permission regressions. Use the [verification matrix](acceptance.md#verify-the-original-cv-from-a-saved-campaign-packet) for separate ordinary installed cold reads and independent visual and accessibility review. Only the exact built candidate can qualify the installed behavior. Removing the increment requires no data migration or recovery.

## Connect the original packet with the current draft

Join the original-file and packet readers. Keep the packet owner's exact ordered membership, shared Word projection, installation checks, custody and earlier History checks. Preserve the union of already scoped main-window commands. Resolve both readers' native tests and packet interaction ownership before implementing [the comparison](contracts/compare-a-packet-cv-with-the-current-draft.md). Use the exact review operation, current publication and validated draft snapshot on both sides of the actual packet file read. Reuse the saved-section comparison and presentation. A generic original is eligible only after actual takeover. Never substitute a History claim for that relationship.

## Resume the captured listing documents

Use the [captured application contract](contracts/resume-captured-application.md) before changing code. Keep one local packet editor in `src/application-packet.ts`. Refine `src/local-packets.ts` for the Browser entry's exact source, selection and saved-row checks. Bind the existing calls from `src/browser-inbox.ts`, `src/agent-session.ts` and `src/main.ts` to their actual Direct capture or selected Agent summary. Use the existing Browser identity and goal session actions. Assessment remains a separate optional decision.

1. Establish failing adapter and packet tests for the Browser source tuple, unique newest-first history, exact version read, title-only historical recovery, missing or contradictory replies, unresolved save priority, stale facts and explicit fresh start. Freeze the existing native request and stored-version shapes. Exercise the genuine native attachment, save replay, stale evidence, fact and latest-version checks in the existing packet and goal session tests.
2. Reproduce the actual mounted Direct and Agent entry problems before changing the controls. Verify the new label and action order, Inspect and explicit Use, the same saved packet across both parents and the older Agent choice. Keep the existing same-title negative controls and existing manual, Campaign and Panta entries.
3. Implement resume-first presentation and the exact current and historical view checks. After valid context, use one pending or saved-version entry state before the editor. Reuse the current draft, preview, approval, Save, Check and Revise functions. Keep the scoped pending operation marker and existing local packet commands. Use the existing current-context read for deliberate Revise and recovery, retain frozen old wording in its saved version and put the latest version in the new draft's existing `baseVersion`.
4. Bind delayed results to their initiating action, exact goal and capture, visit and unchanged editor intent. Reuse the existing local status, focus and reading-position helpers as applicable. Keep the initiating controls and live text where a result can arrive during reading. Make Back usable and restore its exact parent action or existing fallback. Verify command counts and later focus before visual refinements. Scope styles to this packet if changes are needed.
5. Run the focused adapter, packet, Browser inbox, goal session and existing Campaign and Panta tests, followed by the full renderer, TypeScript, build and applicable native packet and session checks. The [acceptance sequence](acceptance.md#resume-the-captured-listing-documents) is the independent review basis. Follow controlled mounted comparisons with separate installed processes and read-only version and session checks. Preserve the existing packet store, native registrations, permission, Browser protocol, fact source and delivery interfaces.

This delivery uses the native `application_packet`, `packet_store`, `assessment_store` and `goal_agent` boundaries already registered by the runtime. No new persistence or command is necessary. A rollback of the resume presentation leaves the saved packet history and exact Check operation readable through the existing native interfaces.

## Saved packets from document history

Use a separate read-only view under the existing goal history in both modes. Keep the existing review owner mounted during the visit. A narrow local adapter owns validation, pagination boundaries and the exact operation check in the [saved packet contract](contracts/reopen-a-saved-application-packet-from-a-goal.md). Supply just the existing original CV read and compare methods. The native store, command registration, current picker, eligibility and profile are unchanged. Test the adapter independently, then mounted ownership, focus and failure recovery. Compare the earlier and current running windows before installed cold-reopen checks. Removing the entry leaves all original records and native reads intact.

## Return from a material receipt to its packet

Extend the existing material entry with an optional, in-memory return of a confirmed file. The material controller validates the active receipt. The native coordinator binds the same packet and context. The packet controller independently checks the returned identity against its fresh library and existing choices. Use the existing cursor and reading guards. Keep ordinary Back, file inspection and history independent. No new native command, storage, permissions, background search or transport. Integrate with the original packet reader before combining later history and editing routes.

## One editor across the inbox and an entered job

Integrate the independently reviewed Browser history, public observation and entered-job save handling in one working tree. Preserve their existing protocols. Share operation reservation, passive recovery and presentation in the application editor. Validate each source at its own boundary. Add a separate installed Browser document journey alongside the two earlier installed checks. See [return and export](contracts/finish-a-captured-application.md).

## Connect saved Browser documents to email preparation

Use the [local attachment contract](contracts/captured-word-attachments.md). The existing exporter writes files and the existing email review creates an application. Neither is a passive preview. Share the in-memory file builder with the current Gmail path. Add the read at the goal session boundary and register it in the existing command list. Preserve the current session action format, journal, attachment order, command checks and ordinary version selection. No migration or external dependency.

In the renderer validate the typed response with the existing saved-packet checks. Use the shared packet view, Browser shelf, goal navigation and person-operated Agent session. Keep the temporary comparison and confirmation distinct from the existing deferred selection action. Bind confirmation to the exact revision the person saw. The account form continues to use its existing local connection choices. No email text, recipient or file identity is derived from arbitrary page content.

Verify native parity and no writes with disposable data and a local mail double. Use focused mounted tests for both parent routes, deterministic asynchronous failures and conflicting drafts before the production build and broader client, native and platform checks. Check physical keyboard and visual evidence separately from simulated interactions. Keep installed recovery and any unavailable platform open.

## Keep the email form in place

Use the existing session view and its frozen comparison. Present a local read-only disclosure for each file with the same paragraph order and text as the saved view. Keep the form and disclosure nodes mounted during ordinary updates. Retain the current protection when leaving would discard unsaved fields. Do not cache a second packet or recipient, introduce a route, or call the session or mail adapter when opening a file.

## Check the same pair across both entries

Reuse the [installed public application visit](contracts/finish-a-captured-application.md) and its ordinary package, account, capture and document readers. Compare visible file receipts to the two independently inspected exports before changing the session. Use only visible desktop controls for interaction. Keep inspection, selection, account guidance, application review and submission as separate observations.

### A separate current-context read

Reuse the [recovery boundary](contracts/finish-a-captured-application.md) without changing receipt lookup. Load the real packet context through the existing guarded read. Require exact entry and saved operation, version and time in the real history. Reuse the current capture, selection and fact checks for use in Agent or email. Never preview, edit or infer history as part of this read. Ignore departed views and later reservations. Keep the saved copy visible on a refusal. Account choices load separately. Preserve an unsent message across temporary account failure.

## Open saved documents again after an interrupted save

A process that is killed, crashes or loses power while saving leaves a rollback journal beside the store. The stores for saved documents, history drafts, document packets and reviewed materials must open again afterwards, with every finished save intact and only the unfinished save missing.

`src-tauri/crates/ordinary-store/src/stopped_save.rs` ends such a save for one store, named by its folder, file name and application id. Every ordinary opening of the four stores calls it before it looks for sidecar files, for reading as well as for writing. Another ordinary rollback-mode store can call the same function with its own name and application id.

The function acts only when all of the following hold. Otherwise it changes no byte and the store stays refused.

- There is no `-wal` or `-shm` file.
- The store and the journal are regular files owned by this user, private to this user and with a single link.
- The journal starts with the SQLite journal signature, or with zeros because it was never synced. An empty journal counts as never synced. Any other content is unknown.
- The store is empty beside a journal which records no pages, which only a stop during its first save leaves behind, or its header is a rollback-mode SQLite header with the expected application id. The four stores also require a format version which they open: 1 or 2 for saved documents, 1 for history drafts and for document packets, and 1 to 7 for reviewed materials. A file of another version, which a newer Kareero may have left, and its journal stay unchanged. The header is read through SQLite's own file handle. An empty store beside a journal which records pages is refused, whether that journal was synced or not.
- A synced journal has the store's page size, and where it kept the first page, the store holds that page's change counter or the next one. A synced journal which records no pages was left by a first save, so the store beside it must have a change counter of one. A journal left by a later copy of the store differs. Two copies whose counters happen to match cannot be told apart.

SQLite then takes its writer lock and rolls a synced journal back itself. A journal that was never synced changed nothing in the store and SQLite ignores it, so the function removes it by committing one write that keeps every stored value. If another process holds the writer, the function changes nothing and answers busy. The command reports the store's existing unavailable result and the same request succeeds once that save has finished.

A catalogue upgrade that runs inside a save is rolled back the same way, to the earlier catalogue and its rows.

### After a stopped first save

These four stores follow the rule of [Finish a stopped first save](../finish-a-stopped-first-save/spec.md#one-shared-rule), which the crate `ordinary-store` applies. An unfinished first save is an empty file, with or without its journal, or a file which a first save had begun to fill.

- **Reading.** An opening which does not create the store answers an unfinished first save as it answers a store which does not exist. It writes nothing and waits for nothing, also while another process is still filling the file. The lists of saved documents, history drafts, document packets and reviewed materials are empty, without an error, and the document store says that it is absent. A leftover of a later save is ended on every opening, as above.
- **Saving.** A store which does not exist is built under a temporary name in the same folder and renamed to its own name without replacing. An unfinished one is ended first and filled in place. The next import, letter file, review or two-column save then works with one attempt.
- **A letter review** on Linux holds the files which it shows. It counts an unfinished first save as absent, like the document store, and still refuses when that file is replaced or removed. It stays usable when another window fills that same file, and **Save** then adds the letter beside what that window saved. A review shown while there was no file at all is refused once one is created, and the person reviews again.
- **A two-column save** creates or fills only the store which its own call saves. If another process finished a store after the claim, the save refuses, leaves that store unchanged and imports nothing.
- **Passive readers** refuse an unfinished first save as they refuse a store which does not exist.
- **Records of earlier versions.** An earlier Kareero could record the empty file as an existing document store. A two-column claim which did so was never carried out: once the empty file reads as absent, it says that the save is pending, and Kareero does not import it by itself. A letter file claim which did so stays unavailable, as before, until another import has filled that same file.

Every writing connection of the four stores sets `synchronous=EXTRA` and `fullfsync=ON`.

An empty file which is a link, has two names, belongs to another user or can be read or written by others (modes are not checked on Windows) stays refused and unchanged.

### Verification

For each of the four stores, a test saves a record, then kills a second process inside a later save: once at the first sync of the journal and once at the sync of the store, after its pages were written. The first process then lists, reads and saves through the public functions. While the second process is still alive, a read is refused and both files are unchanged. Further tests cover the journal of a later copy of a store, unknown journal content, another application id, linked and non-private files and sidecar files.

For a first save, a second process is killed in each of the four stores at every stop: the file created, the journal not synced, the journal synced with no page written, the pages written, before and after publication. The first four are made on an empty file which was already there, as an earlier version leaves it. The first process then reads an empty list without changing a byte, saves and reads back. Further tests make a two-column save and claim a document store on an unfinished first save, create another store between the claim and the creation, and place an empty file with two names. On Linux the files held for a letter review are checked on an unfinished first save, and a letter file is reviewed and saved through the real commands over an empty file, an empty file with its journal, a partly written file with its journal, and an empty file which another writer fills after the review. For each of the four stores, a leftover of a first save whose version the store does not open is left unchanged by a reading and by a saving. No test of this part was run on macOS.
