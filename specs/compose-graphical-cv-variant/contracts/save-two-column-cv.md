# Save and reopen a two-column CV

This is the Photo-off path in the [export contract](graphical-cv-export.md). It starts with the existing [comparison](compare-retained-cv-layouts.md). Preview is passive. The app can store a reviewed file locally without a provider. The file is not approved for submission or verified against rendered pages.

## What the person sees

1. Show **Review graphical CV** after a current Graphical preview in either retained editor. Explain that Review keeps a local copy for History and that **Save this document** creates a separate file. Show the vacancy, saved revision, width, optional section start, **Photo off**, full ordered text, editable DOCX size and an accessible fingerprint. Never infer identity, contact or essential-section roles. Keep body order and the full-width header. Refuse a two-column file with no body section and explain how to resume editing.
2. Keep the saved Plain file, selected application material and underlying CV draft intact. Choosing a different layout, appearance or section, including changing away and back, ends the displayed review. A new review requires a deliberate action. A lost review reply can be located with the original operation. A passive read grants no Save right.
3. Only a separate **Save this document** for the shown review can create its file. While writing, block reuse of that action. On uncertainty retain the original review identity and offer **Check saved file** and a route to History. Distinguish an unclaimed review, an unclaimed review whose [file was not kept](retained-cv-photo.md#reviews-which-were-never-saved), an unresolved save, a confirmed version and unavailable evidence. A Check never writes a marker or retries an import. A confirmed answer shows the precise local file, version, byte count and format, with the frozen layout. Keep the current selection and focus on late answers and offer a deliberate way back. If the route to History cannot verify the requested file, say so and let every listed review, including the one the editor was opened from, be opened again.
4. Goal **Document review history** can find the same file after restart, a new head or loss of editing eligibility. Read the selected frozen text, placement and receipt independently from current editing. **Return to editor** requests today's matching retained draft in the same typed scope. Refusal leaves History and its selection readable. Opening a local document shows the positively resolved format and version, or explains why its origin cannot be read. No graphical item may acquire a Plain, provided-file, packet, inspection or send action by fallback.

## Name and contact details

A CV whose draft holds the [contact details block](../../career-campaign-documents/contracts/contact-details-on-documents.md#the-details-in-a-document) is written with them, and they are never left out. The block is part of the frozen draft, so the record has the same two versions as before. A CV without the block is written byte for byte as before.

- The full-width header starts with the name as the title, then email, phone, place and each free line, one paragraph each. The job title and the narrative lines follow. The job title is bold and has the space before it which it has in the one-column CV with the block (`180` twips), so that it does not read as one more contact detail. Its size and paragraph style stay those of the text. The narrative lines are written as this layout wrote them before. An absent value gives no line.
- The contact lines are not paragraphs of the draft. The photo stays on the last full-width line of the draft, and an explicit column break stays on the same section.
- [Direction and complex scripts](../../career-campaign-documents/contracts/contact-details-on-documents.md#direction-and-complex-scripts) follow the rules of the other documents for every paragraph, in the header and in the columns: the job title and the text of the draft decide the side of the document, and the contact details do not count.
- In a document which stands on the right, the two columns run from right to left: the first section stands in the right column, where a Hebrew or Arabic reader starts. The two-column section of the file says so with `<w:bidi/>` after its `<w:cols>`, and the paragraphs keep their order. A document which stands on the left, and one without the block, is written with its columns from left to right as before. The preview sheet of the pages draws the columns of such a document as the file shows them: the first one on the right, named **Right column**, and the next on the left, named **Left column**. The header above them, the name, the details, the job title and the narrative, stands on the right too, each line read in its own direction. A line of the sheet reads from right to left also when [the file reads it so](../../career-campaign-documents/contracts/contact-details-on-documents.md#direction-and-complex-scripts) because most of its letters do, although it begins with a Latin name. Its reading order does not change.
- A document with the block which stands on the right has two equal columns and no other width, so that nothing depends on how a program places unequal widths from right to left. Its page offers only **Equal** and says: **This CV reads from right to left, so with your contact details Kareero offers equal columns only.** A preview or a review which asks for another width is refused as `equal_columns_only`, and the page says the same sentence. A document which stands on the left, and one without the block, keeps the three widths.
- The preview, review and saved-file replies hold the block as their own field, `contactDetails`, which is absent for a document without it. Their `paragraphs` are the paragraphs of the draft, as before.
- Every read of a saved file requires exactly this header and these marks before the lines of the draft. A file which leaves a detail out, changes its order, its style or its marks, or adds one is refused.

### Exact markup

A two-column CV with the details is version 1 of the block and is written this way forever. The package parts, the style sheet and everything not shown here are those of a two-column CV without details. `word/document.xml` is the first line below, then one paragraph for each line of the CV, then the section of the columns, then `</w:body></w:document>`, with nothing between them.

Each paragraph is one of the following. `…` is the text. `<w:bidi/>` and `<w:rtl/>` are present together exactly when the paragraph [reads from right to left](../../career-campaign-documents/contracts/contact-details-on-documents.md#direction-and-complex-scripts), and `<w:jc w:val="right"/>` exactly when it reads against the side of the document. The section of the columns has `<w:bidi/>` exactly when the document stands on the right. The widths `{left}` and `{right}` are `4333` and `4333`, `5070` and `3596`, or `3596` and `5070`.

The start of the part:

```xml
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
```

The name, which is the title:

```xml
<w:p><w:pPr><w:pStyle w:val="Title"/><w:bidi/><w:jc w:val="right"/></w:pPr><w:r><w:rPr><w:bCs/><w:szCs w:val="44"/><w:rtl/></w:rPr><w:t xml:space="preserve">…</w:t></w:r></w:p>
```

A contact line, a narrative line or a line of a section:

```xml
<w:p><w:pPr><w:pStyle w:val="Normal"/><w:bidi/><w:jc w:val="right"/></w:pPr><w:r><w:rPr><w:szCs w:val="24"/><w:rtl/></w:rPr><w:t xml:space="preserve">…</w:t></w:r></w:p>
```

The job title:

```xml
<w:p><w:pPr><w:pStyle w:val="Normal"/><w:bidi/><w:spacing w:before="180"/><w:jc w:val="right"/></w:pPr><w:r><w:rPr><w:b/><w:bCs/><w:szCs w:val="24"/><w:rtl/></w:rPr><w:t xml:space="preserve">…</w:t></w:r></w:p>
```

The last line across the full width, which closes the one-column part. It is the job title, or the last narrative line:

```xml
<w:p><w:pPr><w:pStyle w:val="Normal"/><w:bidi/><w:spacing w:before="180"/><w:jc w:val="right"/><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/><w:cols w:num="1"/></w:sectPr></w:pPr><w:r><w:rPr><w:b/><w:bCs/><w:szCs w:val="24"/><w:rtl/></w:rPr><w:t xml:space="preserve">…</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="Normal"/><w:bidi/><w:jc w:val="right"/><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/><w:cols w:num="1"/></w:sectPr></w:pPr><w:r><w:rPr><w:szCs w:val="24"/><w:rtl/></w:rPr><w:t xml:space="preserve">…</w:t></w:r></w:p>
```

The line which starts the next column, when the person chose where it starts:

```xml
<w:p><w:pPr><w:pStyle w:val="Normal"/><w:bidi/><w:jc w:val="right"/></w:pPr><w:r><w:br w:type="column"/></w:r><w:r><w:rPr><w:szCs w:val="24"/><w:rtl/></w:rPr><w:t xml:space="preserve">…</w:t></w:r></w:p>
```

A photo is one more run on the last line across the full width, after its text run. `{width}` and `{height}` are its size in EMU:

```xml
<w:r><w:br/><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{width}" cy="{height}"/><wp:docPr id="1" name="CV photo" descr="Photo"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="1" name="CV photo"/><pic:cNvPicPr><a:picLocks noChangeAspect="1"/></pic:cNvPicPr></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{width}" cy="{height}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>
```

The section of the columns:

```xml
<w:sectPr><w:type w:val="continuous"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/><w:cols w:space="360" w:num="2" w:equalWidth="0"><w:col w:w="{left}" w:space="360"/><w:col w:w="{right}" w:space="0"/></w:cols><w:bidi/></w:sectPr>
```

A test reads these lines from this contract and compares them with the kept files and with what the writer gives with a photo.

The pages of this layout list the lines with the [one page function](../../career-campaign-documents/contracts/contact-details-on-documents.md#showing-the-details-on-the-pages) of the other documents, so the name and details come first, then the draft's paragraphs, the job title among them.

- The preview sheet and its reading order, the history detail, the text read back from the saved file and the comparison with the Plain file show these lines in this order, and say **Your contact details come first.** The column estimate still begins at the first fact section.
- Every reply is checked for the block. A block which a save of the details could not have written is refused, and so is a preview whose block differs from the saved revision's, a saved-file reply whose block differs from its review's, and a Plain revision whose block differs from the two-column review of it. A document without the block looks and behaves as before.
- When a preview, review, check, save or saved file holds something which only a later version reads, the page which asked says so in the words of the other documents and changes nothing. In Document review history such a record is one held row, **Needs a later version of Kareero**, beside the readable rows.

## Exact inputs and replies

Use the existing application capability for a closed native command `campaign_graphical_cv_file` with the sole argument `input`. Accept only canonical named JSON data. Reuse the comparison types for the complete `composition` containing binding, root, revision and layout. UUIDs are canonical, digests are 64 lowercase hex characters and lengths are positive whole bytes. An operation is the existing pair `operationId` and `reviewDigest`. Bind every async reply to the current goal, typed source, draft, layout, action and generation.

- `review` takes `requestId`, `composition`, `photo: "off"`, `contentDigest` and `byteLength` for the preview the person actually saw. Reconstruct the document natively under current authority. Require the exact fingerprint and length. Keep one original operation for each deliberate review. Exact re-presentation requires the same input and current proof. A review whose [file was not kept](retained-cv-photo.md#reviews-which-were-never-saved) is answered as such and presented to nobody.
- `save` takes `goalId` and the complete reviewed `operation`. Require native presentation of this exact review in this profile, with current live evidence at admission. This call alone can cross the file boundary. A subsequent call can read a confirmed result or report an unresolved marker. It cannot become a replacement claimant.
- `check` takes `goalId`, `requestId` and required nullable `reviewDigest`. A null digest is for recovering a lost Review reply by original ID in the exact goal. Every known digest must match. A missing review yields null only for this passive read. The caller compares recovered contents with its original input. Never trust a null digest to present or save.
- A complete answer has `operation`, `composition`, `photo: "off"`, `paragraphs`, `byteLength`, `contentDigest`, `state`, `document` and `origin`. Use the ordinary stored document and `{ kind: "generated", review: operation }` only for `saved`. Use null for both fields for `reviewed`, `save_pending` or `file_not_kept`, which is the state of a review that was never saved and no longer has its file. `save` answers such a review with that state and claims nothing. Decline incomplete or conflicting proof. A typed unavailable History row carries no file authority.

## Custody and recovery

Keep a separate closed graphical record in Materials. Recognize each known legacy catalogue and an additive v6 with letter file support and graphical records. Install missing objects only in the same immediate transaction as the first authorized graphical Review. Refusal or interruption before commit rolls back schema and content together. Earlier Plain inputs, bytes, evidence digests, claims, operation IDs and inspection serialization stay identical. Never migrate on Preview, Check, History or origin read. Refuse future schemas. Before replacing a build that has written the new catalogue, preserve the complete profile and use a reader that understands that version. Do not remove tables or silently downgrade.

- Reserve the original operation globally across goals and families in both directions. Recheck ordinary reviews, CV edits and pending requests, letter requests and file claims. A fresh conflict fails before insert or import. An existing collision stays held. Two new, deliberate reviews can have identical file bytes while retaining independent operations and versions.
- Freeze a versioned domain-separated record with exact typed source, root, parent, ordered ledger and provenance, widths and placement, explicit Photo off, original review identity, generated file token, filename, length, digest and actual DOCX. The DOCX of a review which was never saved [can later be emptied](retained-cv-photo.md#reviews-which-were-never-saved); the record stays as frozen. Preserve exact selected narrative, facts, authored occurrences and omissions. Verify the current binding, evidence, selection, observation, lineage and absence of unsettled work under the established live guards. Check expiry at commit. Apply the lesser applicable format and input limits in the export contract. Never accept renderer bytes or paths.
- At Save, recheck current authority, head, exact frozen composition and bytes before committing one durable claim in Materials. Bind profile, Materials and Documents identity, including an initially absent Documents store. A claim is not a receipt. Import only the frozen bytes under positive ownership by the original caller into that exact destination. A changed store, wrong origin, wrong token, conflicting version, broken duplicate reference or absent ownership cannot substitute another document or authorize completion. Check committed bytes, origin, operation, version and duplicate reference through the exact native Generated reader. Recover a committed import even after a lost reply. An interrupted, unproven claim stays held. This path adds no automatic retry or finish endpoint.
- The device and file numbers of the profile folder and stores identify them only while the app is running. A filesystem may assign new numbers at a remount, and restoring or moving the profile changes them too. Records keep the numbers they were written with. The running Save compares them against the open stores; a later review, Check, History read, origin read or photo edit never refuses a record because they differ. It relies on the frozen digests, the committed claim and the exact generated origin, token and bytes. Verify by copying a whole profile and reading its saved files and photo editor from the copy.
- Validate a historical read against immutable retained proof, with no regeneration, live head requirement or provider launch. A newer draft, unavailable source for new work or absent page provider must not erase a verified earlier file. Distinguish a missing item from damaged proof. Reject unknown schema, photo, placement, profile and foreign binding. Reuse the confirmed source ledger and origin without granting inspection or applicant-role authority.

## Mixed History

Offer a distinct goal-scoped mixed read for Document review history. Leave strict material readers for the editor and other consumers intact. Read one stable descending page of at most 20 original UUID positions plus a bounded lookahead, validate the goal cursor and return the last visible UUID as `nextBefore` only when more exist. Include proven legacy entries, earlier section holds, graphical entries and an unavailable position for an unsupported, incomplete or colliding graphical identity. Each collision occupies a single position even across a page boundary. Keep good neighbors readable. Do not turn a compromised store or invalid cursor into an empty page.

Check the frozen review, original file, exact operation and returned identity on detail and origin reads. Both written record versions are readable: version 1 for a draft that never had a photo edit, and version 2 for every review after one, whether or not it includes a photo. Only a later version is unsupported. Make the graphical family explicit on the wire. A filename, package shape, digest or absence of graphical metadata cannot establish Plain custody. Name the reason when authority is missing. Do not surface folder paths or private store identities in the UI.

## End a graphical review with the desktop page

A person who reviewed a proposed graphical file can save it only in the same live desktop page. Replacing or closing the main page retires all of its unclaimed graphical presentations. A later page may deliberately review the same original operation again, but reopening the application, the saved file or a History detail never counts as that review.

Bind the command to the current native presentation generation before dispatching its blocking work. Check that generation when remembering a presentation and when admitting a new durable file claim. Order the claim and page retirement so that one happens first. A stale operation cannot acquire permission from a new page or repopulate its cache, including when the same original is reviewed again. A poisoned or exhausted generation fails closed. Keep the existing source, review, root, witness, file and photo checks and the bounded presentation cache. Keep slow work outside the lifetime lock wherever possible. Use the existing page lifecycle. Do not add a renderer grant or store a browser identity in the saved document.

Exercise the current page, a reload after Preview, a delayed earlier Preview, a delayed earlier Save, repeated replacement, a new review on the successor page and a successful current Save. Check an existing durable claim after retirement and a lost reply. Once claimed, retain the original one-operation recovery behavior. No replacement can trigger another export. Verify that a passive read neither issues authority nor changes saved bytes. Check ordinary and controlled page hooks and absence of new commands.
