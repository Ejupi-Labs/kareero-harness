# Feature Specification: Compose a graphical CV variant

**Feature branch** `compose-graphical-cv-variant`

**Status** Draft for independent review

**Product scope** [Graphical CV](https://github.com/Ejupi-Labs/kareero-harness/issues/57), a follow-on to [tailored materials](https://github.com/Ejupi-Labs/kareero-harness/issues/33)

Produce one editable graphical DOCX from an exact retained CV revision. The person can adjust adjacent editable columns and section placement, optionally fit or crop a local photo, and inspect the actual retained pages. The existing editable plain DOCX with photo off remains the first controlled application milestone.

## User Scenarios & Testing

### User Story 1 — Compose and save a graphical CV (P1)

From **Prepare application**, **Review campaign documents**, or **Document review history** for an exact saved review, the person opens the same scoped CV and uses **Appearance** in the shared editor. Manual and delegated preparation use the same revision and controls, with the existing person takeover available. The first actionable appearance is **Plain**, with a single **Graphical** choice.

**Independent test.** On an eligible saved CV with independently frozen Unicode content, save Plain and Graphical with photo off. Adjust the occupied column widths and section start by keyboard, compare **Reading order**, and move and undo a whole section. Verify adjacent editable sections and a real page break within the same two-column group. Reopen from the other actual entry and compare the selected revisions and receipts.

1. **Given** a retained CV or an eligible older draft, **when** it first offers appearance, **then** the existing plain format remains available and Photo is off. Reopening an existing graphical version shows its recorded variant and confirmed photo state.
2. **Given** a graphical edit, **when** the person adjusts column widths or a section’s placement, **then** the two visible text regions reflow while the ordered text and source bindings stay the same. A deliberate whole-section move changes the reviewed order and announces the new position. Undo restores the previous order and placement.
3. **Given** a reviewed and saved graphical composition, **when** receipt or History is reopened, **then** the variant, source revision, effective photo state and exact file identity agree with the original saved bytes.

### User Story 2 — Include, adjust or recover a local photo (P2)

The person chooses a local photo for this one CV, inspects orientation and print resolution, chooses **Fit whole photo** or **Crop photo**, and explicitly confirms inclusion. A healthy photo can be removed and restored by keyboard. They can recover when the retained photo is unavailable.

**Independent test.** Choose a synthetic orientation target. Confirm whole-photo fit, a centered crop and a nondefault crop as separate photo-on exports. Switch modes and restore the exact nondefault crop, then exercise Undo, Reset and healthy removal including cold reopen. Change the original source pathname while keeping retained pixels available. Separately withhold the retained asset, exercise a canceled or invalid replacement, and recover with each deliberate choice in separate trials.

1. **Given** Photo off, **when** **Choose local photo** stages an image and the person cancels or presses Escape, **then** the prior setting and crop remain effective and focus returns. Only **Use photo in this CV** confirms inclusion.
2. **Given** an included local photo, **when** the person moves between Fit and Crop, changes crop or uses **Undo** or **Reset crop**, **then** the complete oriented source remains available. Fit retains all source edges, Crop restores its last rectangle, and both preserve proportions. Preview describes occupied physical size and effective embedded resolution.
3. **Given** a healthy included photo, **when** the person activates **Remove photo**, **then** focus returns to **Choose local photo** or its surviving equivalent. Undo restores the same mode and crop. Removal changes the edit. Deliberate Review and separate Save create its new photo-off version. The person then starts its own inspection.
4. **Given** the included retained asset is missing or unreadable, **when** the person attempts a fresh export, **then** a named hold explains why and offers **Replace photo** and **Continue without photo**. The previously saved file and review remain readable. A choice that resolves the hold allows a fresh Review, separate explicit Save and deliberate inspection.

### User Story 3 — Inspect and recover the exact saved file (P1)

The person explicitly saves the reviewed DOCX, then checks the exact retained file from receipt or History. They can turn pages, read independently extracted text in its actual order, verify required approved role and section coverage, investigate a named page concern and return to an authorized editor. A pending Save can be checked after restart without an extra save.

**Independent test.** Capture a lost acknowledgement for a graphical Save, cold-check the original operation, then inspect that saved file from receipt and History. Use a long fixture and separate clipping and order negatives. Confirm that page concern, return focus and prior file custody survive restart.

1. **Given** a confirmed saved export, **when** **Check exported file** opens, **then** it names that exact file and its status. A deliberate **Start inspection** is required for new local conversion. Its visual pages, page count and extracted reading order bind to that exact retained version and attempt. A materially defective or unavailable check stays under review and shows a meaningful next action.
2. **Given** a lost acknowledgement or unsettled operation, **when** the person checks from the active view or cold History, **then** the app observes the exact original operation. A proven existing receipt is recovered and an unproved claim stays held. The person retains the edit and earlier version. Check alone creates no export, review or approval.
3. **Given** an earlier inspection or application decision, **when** another layout, wording, photo or crop is saved, **then** the new file requires its own inspection. The earlier decision and exact historical bytes remain bound to each other.

### Edge Cases

- Equal filenames or content digests, including identical output obtained from a distinct confirmed composition. Distinguish exact operation and file version even when bytes agree.
- Equal visible opportunity titles or typed IDs with different scopes. Resolve the saved goal, Campaign or retained Panta context, assessment, verified publication and Selection without guessing.
- Older plain records, unconfirmed applicant/name roles, stale parent, changed facts or narrative, invalid photo metadata, mismatched graphical provenance and an unavailable renderer. Preserve prior history and show the actual limitation. Never invent name, contact or professional text.
- A chooser source disappears or changes after native capture. The retained asset remains authoritative. Missing, changed or unreadable retained data produces a distinct hold.
- Long paragraphs cross actual pages, position settings risk changing perceived order, readers substitute fonts, and text can extract despite paint clipping. Check these independently.

## Requirements

### Functional Requirements

- **FR-001** — Offer Plain and one Graphical option in the shared CV editor and show the saved source revision and unsaved state. Open the exact CV via the ordinary direct and Agent entries or its exact saved review in goal **Document review history**, including eligible typed Campaign and retained Panta scope. Preserve the plain writer, original imported bytes, existing plain readers and older material records.
- **FR-002** — Export editable, selectable Unicode identity, headings and professional text in a single logical sequence. Provide editable adjacent columns with a measured gutter, named keyboard width and section placement controls, and a declared canonical order across columns and pages. Geometry-only edits preserve order. Reuse whole-section movement, position feedback and Undo. Provide keyboard-reachable **Reading order** and a distinct **Layout preview** with explicit estimate, stale and unavailable states. Bind delayed results, status, focus and command enablement to the active editor context and composition.
- **FR-003** — Keep the photo off by default and require explicit, per-CV local inclusion. Keep the oriented uncropped asset recoverable and offer proportional whole fit and reversible crop with named keyboard position, zoom, Undo and Reset. Show captured and selected pixel spans, occupied physical size and effective resolution. The saved DOCX embeds only the flattened pixels for the confirmed mode, with an exact fallback anchor when Contact is unavailable. Cold reopening saved Fit preserves the previously remembered nondefault crop.
- **FR-004** — Keep local photo admission bounded and scope exclusive. Preserve prior choices on cancellation, invalid replacement and Escape. Offer healthy Remove and Undo. Hold fresh exports while an included retained asset is unavailable and expose deliberate replacement or photo-off recovery. Preserve the earlier saved version and the recoverable edit across Save failure and restart.
- **FR-005** — Bind Review, separate deliberate Save, pending Check and History to globally unique original operation, exact typed source, parent/root, content and provenance, role coverage, layout and placement, confirmed photo mode, crop memory and exact image geometry, reviewed bytes and immutable file version. Fresh source or composition changes need a new review. Preserve completed same-request recovery and distinguish loss before file claim from loss after an attributable claim. Mixed typed History and Check preserve proven Plain and Graphical custody, with unavailable graphical attribution held.
- **FR-006** — From receipt and History, inspect actual pages of the selected saved DOCX and require independently extracted order separately from geometry, and bind one approved Name, approved Contact and the complete set of essential occurrence ranges to the exact frozen review. Unproved coverage holds completed inspection. Show optional structured semantic order separately when available. Show page and affected content for material defects, reject evidence from sibling files or attempts, hold missing evidence and preserve the original file on inspection retry. Return keyboard focus to the initiating or equivalent surviving control and provide a deliberate route back to the editor on the original typed scope subject to current authority. At the supported narrow viewport or qualified equivalent zoom, record the visible control, status and entire focus indicator using ordinary keyboard navigation.
- **FR-007** — Keep authoring, preview, export, inspection and recovery local, with zero packet, application approval, delivery claim, model, remote provider or Send effects. Deliberate saved-file Start or Retry may launch the authorized local renderer and decoder only for the exact saved version. Passive Check and History have zero launch, conversion or authority effects. Preserve prior decisions within their original authority and bytes. Use local system font resolution, with applicant documents free of application art, bundled fonts and external image relationships.

### Key Entities

- **Composition** — The exact retained CV and its scoped, ordered source ledger, layout profile, photo decision and editable state.
- **Retained photo** — A document-scoped local asset with original input identity, normalized oriented pixels and versioned crop intent.
- **Export review and receipt** — Durable original operation, exact composition and reviewed bytes, plus a native-generated retained file version when confirmed.
- **Inspection** — Candidate-bound evidence and human decision for one saved DOCX, its actual ordered pages and separately extracted text.

## Success Criteria

- **SC-001** — The same positive synthetic CV opens from both actual editor entries and from saved history with the same typed source. Plain output matches the legacy exact-byte reference. Graphical photo-off output places editable text in horizontally disjoint adjacent regions sharing a vertical band and extracts the full ordered ledger over a natural continuation page with the same intact retained fact and exact lines across the break, with zero image parts or relationships. Keyboard width/placement and move/Undo preserve expected focus and geometry or deliberately update sequence.
- **SC-002** — One explicitly included photo has exactly one closed image relationship. Whole fit preserves all edges of the oriented non-square fixture. A centered and a nondefault crop, cold reopen with Fit active and exact crop recall, Undo/Reset, healthy removal and mixed-pixel and fractional reductions demonstrate exact pixel custody, uniform scale and effective print PPI. Rotation/reflection, wrong edge, stretch and image placement have independent controls. Invalid or unavailable media leave zero new review/export until deliberate recovery.
- **SC-003** — Fresh review and a single immutable file version are confirmed for every distinct accepted composition, including same-name equal-byte versions. Test loss before and after the file-claim marker, lost acknowledgement, passive cold Check, source or parent change and exact old readback after asset loss. Verify globally unique operations in mixed History, the older frozen composition after current draft advances or editing holds, no new file before explicit Save, unknown graphical data and absence of unsafe legacy fallback. Verify zero additional export on passive Check and zero authority or network effects for the local journey.
- **SC-004** — On each claimed platform, with the exact installed file, compare independent ordered editable and extracted text plus complete page witnesses for the long fixture and its real break. Separate visual column swap, semantic/extracted reversal, text-intact paint clip, valid image substitution and valid sibling page substitution and wrong-version evidence on equal-byte siblings fail their corresponding independently scored checks. From both receipt and History, real keyboard and accessible status evidence bind navigation and return to the correct version and page.

## Assumptions and Dependencies

The approved acceptance of [CV order and Save](https://github.com/Ejupi-Labs/kareero-harness/issues/38) supplies source and editor lineage, including both actual routes. [Retained rendering](https://github.com/Ejupi-Labs/kareero-harness/issues/37) supplies a qualification method. [Saved-file inspection](https://github.com/Ejupi-Labs/kareero-harness/issues/44) supplies page, decision and cold recovery interfaces. The graphical branch and each platform require their own measured acceptance. The [plan](plan.md), [native contract](contracts/graphical-cv-export.md), and [verification guide](quickstart.md) define the proposed bounds and review dependencies.

## Compare the saved CV before choosing a graphical file

A person with a retained Campaign or Panta CV can open **Compare CV layouts** beside the ordinary file controls. Show the vacancy and exact saved revision. Let the person read **Plain** and try **Graphical**, choose a width and optionally start one later section in the next column. Show all the words in reading order, including any revised paragraph, and identify the estimated column starts. Keep the original file, any earlier reviews, confirmed facts and the current application choice unchanged.

Use a real in-memory DOCX for the graphical comparison. Make clear which information is estimated, what the actual generated file contains, and that no file was saved or inspected. Comparison requires no photo and infers no identity roles. A separate affirmative review and Save remain required to create any new version. See [the comparison contract](contracts/compare-retained-cv-layouts.md). This is one step toward US1. Mixed History, graphical Save, photo handling and inspection still require the [full export contract](contracts/graphical-cv-export.md).

## Save a two-column CV and reopen that version

When I have compared layouts, I can deliberately **Review graphical CV** and then **Save this document** with Photo off. I can find that exact version beside earlier documents after a restart. My previous Plain file, current draft, selected application material and approved text remain intact. Later draft edits do not change what the earlier file shows. An uncertain save tells me what I can check without creating a second file.

Follow the [file and History contract](contracts/save-two-column-cv.md) and [repeatable verification](quickstart.md#recover-a-separate-two-column-file). This adds a deliberate step after passive comparison. Use in an application, inspection of physical pages, identity roles and photo inclusion still require their own verification.

## Add a photo only to the selected document

From the saved CV comparison choose a local image, inspect the framing, switch between the full photo and a remembered crop and explicitly apply the choice. Review the current result before saving it separately. The [local photo contract](contracts/retained-cv-photo.md) defines recovery after cancellation, replacement, a stale review, asset loss and a restart. Existing Plain and Photo-off versions stay available.

## Check the contents of an earlier version

After I save a graphical CV, I can [read that file](contracts/read-saved-file.md) from its History entry. I can check the words and the actual embedded photo even if I have since changed the draft. Page layout still needs inspection.
