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
