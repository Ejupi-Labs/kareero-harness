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

## Resume the captured listing documents

Use the [captured application contract](contracts/resume-captured-application.md) before changing code. Keep one local packet editor in `src/application-packet.ts`. Refine `src/local-packets.ts` for the Browser entry's exact source, selection and saved-row checks. Bind the existing calls from `src/browser-inbox.ts`, `src/agent-session.ts` and `src/main.ts` to their actual Direct capture or selected Agent summary. Use the existing Browser identity and goal session actions. Assessment remains a separate optional decision.

1. Establish failing adapter and packet tests for the Browser source tuple, unique newest-first history, exact version read, title-only historical recovery, missing or contradictory replies, unresolved save priority, stale facts and explicit fresh start. Freeze the existing native request and stored-version shapes. Exercise the genuine native attachment, save replay, stale evidence, fact and latest-version checks in the existing packet and goal session tests.
2. Reproduce the actual mounted Direct and Agent entry problems before changing the controls. Verify the new label and action order, Inspect and explicit Use, the same saved packet across both parents and the older Agent choice. Keep the existing same-title negative controls and existing manual, Campaign and Panta entries.
3. Implement resume-first presentation and the exact current and historical view checks. After valid context, use one pending or saved-version entry state before the editor. Reuse the current draft, preview, approval, Save, Check and Revise functions. Keep the scoped pending operation marker and existing local packet commands. Use the existing current-context read for deliberate Revise and recovery, retain frozen old wording in its saved version and put the latest version in the new draft's existing `baseVersion`.
4. Bind delayed results to their initiating action, exact goal and capture, visit and unchanged editor intent. Reuse the existing local status, focus and reading-position helpers as applicable. Keep the initiating controls and live text where a result can arrive during reading. Make Back usable and restore its exact parent action or existing fallback. Verify command counts and later focus before visual refinements. Scope styles to this packet if changes are needed.
5. Run the focused adapter, packet, Browser inbox, goal session and existing Campaign and Panta tests, followed by the full renderer, TypeScript, build and applicable native packet and session checks. The [acceptance sequence](acceptance.md#resume-the-captured-listing-documents) is the independent review basis. Follow controlled mounted comparisons with separate installed processes and read-only version and session checks. Preserve the existing packet store, native registrations, permission, Browser protocol, fact source and delivery interfaces.

This delivery uses the native `application_packet`, `packet_store`, `assessment_store` and `goal_agent` boundaries already registered by the runtime. No new persistence or command is necessary. A rollback of the resume presentation leaves the saved packet history and exact Check operation readable through the existing native interfaces.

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
