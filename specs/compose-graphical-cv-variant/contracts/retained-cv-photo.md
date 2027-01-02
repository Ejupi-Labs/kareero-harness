# Choose, edit and recover a local photo in the two-column CV

This extends [the separate file](save-two-column-cv.md) and follows the [image, document and inspection contract](graphical-cv-export.md). It applies to a saved Campaign or Panta CV in either entry. All decisions concern the one open document. No account photo, current application, selected attachments, source facts or Plain bytes change.

## Choice and native capture

Open the two-column editor with **Photo off** when this draft has never had a photo. Selecting **Choose local photo** or **Replace photo** opens one native dialog owned by the main window. Serialize it with existing document selection. The caller supplies the existing canonical composition and last observed photo generation. There is no path, URL, source-byte, filename, image type or authority argument. Recheck the live saved parent before presenting the chooser and before offering the result. A new editor, changed parent or account, closed window or retired request discards a late choice. A cancellation or failed capture leaves the effective edit and prior review intact.

Capture a single explicitly chosen regular file. Reject links, special files, replacement or concurrent modification detected through the original descriptor and named object, including same-name, equal-size replacements. A path is never a durable locator. Apply the static JPEG and PNG, orientation, metadata, input, scan and expansion limits of the image contract before pixel allocation. Use pinned native readers, png 0.18.1 with explicit limits and jpeg-decoder 0.3.2 without Rayon. Use a single bounded decode at a time. A decoded-output limit alone is insufficient. Account for live source, decoder workspaces including progressive coefficients and planes, output and normalization buffers against 128 MiB. Refuse work that cannot fit. Never retry with an unbounded reader. Skip irrelevant metadata without inflating it. Test invalid lengths, mismatched dimensions, animation, extra image streams and truncation. Flatten transparency over white and apply orientation exactly once.

Use an opaque single-document token for a provisional image. Only the native owner keeps its source fingerprint and oriented RGB8. The view gets dimensions, type, applied orientation, mode, crop memory, actual print metrics and a newly encoded, metadata-free preview within 512 by 512. Clear staged ownership on dismissal, replacement, departure or confirmation. No original file name, path, source metadata or encoded source bytes may reach renderer responses, error logs, History or the generated archive.

## Change and recover a choice

The confirmed edit belongs to one exact retained binding and draft root. Require the current settled parent and an exact opaque edit generation on each change. Moving to a newer valid head of the same draft may reopen its confirmed photo. Revalidate it there and require a new composition review. A namesake, replacement root or another goal cannot inherit it. A passive read never creates a schema, asset or revision.

Start a new image at **Fit whole photo**. Keep the latest half-open square in oriented pixel coordinates while Fit is active. Initialize or reset to the floor-centered largest square. Provide named buttons for horizontal and vertical movement and for zoom. Describe the affected edges or unavailable movement. Keep the crop within the image, at least 64 pixels per side. Show a meaningful preview, the occupied size, resolution and the advisory below 300 PPI on either axis. Provide visible keyboard focus and one nearby status. Selection or movement alone does not apply the edit. **Use photo in this CV** commits the proposed choice. Cancel or Escape discards it and restores focus. A failed operation preserves the previous result. Keep the confirmation action reachable in a compact view and with enlarged text.

Use a separately recognized, versioned Materials schema extension for immutable oriented assets and per-document choices. Verify exact schema and existing document authority before any migration. Change schema only during a deliberate accepted write. Commit the new asset, mode, retained crop, previous choice and a fresh generation together. Bind a confirmed edit to its own request and expected predecessor. Never restore an older generation identifier by Undo. An identical recapture is a distinct asset. Recheck the original on a lost reply. An older response cannot install a preview in another editor. Preserve the effective choice on a rejected transition.

**Remove photo** turns off a healthy image. Undo recovers its previous mode and crop. Deleting the original source file after capture has no effect. If retained pixels are unavailable or fail verification, show **Replace photo** and **Continue without photo** and hold new review and Save. Only an explicit recovery replaces or clears that choice. Unverifiable document ownership or state is never treated as a missing image. The document source, frozen files and prior receipts must remain unchanged.

## Delete a replaced or removed photo

A confirmed photo is kept in the Materials store as raw pixels, up to 50 MB each. Saved, exported and sent files and system backups are separate copies, and deleting the kept pixels changes none of them. The Word file of a review which was never saved also holds the photo, and [leaves the store](#reviews-which-were-never-saved). Removing a save journal does not erase the disk.

Kept pixels leave the store at three moments: with each photo change, when the person leaves the page which compares the two CV layouts after a removal, and after the window opens for what earlier versions left.

### With each photo change

- In the same save and before the new edit is added, delete the picture which this change replaces: one which the earlier choice or its Undo could show and the new choice and its Undo cannot. Compare by photo identity, because a new crop uses the same picture. The photos of another CV are not touched. The save and the deletion happen together: a stop leaves either the earlier choice with its Undo or the new choice with its Undo.
- Older pictures which earlier versions left are not deleted by a change. They stay for the clean-up after the window opens, one for each save, so a change never holds the store for all of them.
- A change which deletes a picture keeps a copy of it in the save journal while it saves, so it needs free disk space for that copy, up to 50 MB for each deleted picture, beside the room for a new one. Without that room the change is refused and the earlier choice stays; it works again once there is room. The page does not name the disk as the reason.
- Every writer of the Materials store overwrites deleted data (`secure_delete`). The records of edits stay, so their chain still verifies.
- A replaced picture stays for Undo until the next photo change, also after leaving. That next change is a new choice, new framing, **Remove photo** or **Undo photo change**. Undo goes back to the earlier picture and deletes the one it leaves, because there is no step forward.
- A removed picture stays for Undo until the next photo change. Choosing another photo deletes it. This also holds for a removal made with an earlier version.
- A row which was no longer readable leaves with **Replace photo** or **Continue without photo**.

An earlier Kareero shows the current photo of a store cleaned this way, and offers the same Undo.

| When | Words |
| --- | --- |
| After Remove | "Photo removed from this CV. Undo can bring it back while you compare layouts. When you leave this page, Kareero deletes the copy kept for this CV." |
| On a later visit, if the removed photo is still kept | "A photo you removed is still kept for this CV. Undo can bring it back. When you leave this page, Kareero deletes this copy." |
| After one picture replaces another | "Photo confirmed for this CV. Kareero keeps the earlier photo so you can undo. Any other photo change deletes it." |
| After Undo which left a picture for another one, or for none | "Previous photo choice restored. Kareero deleted the copy it kept of the photo chosen before Undo." |
| Added after Remove and after a replacement | "Any saved file you already made with the earlier photo still contains it." |

The words about Undo are said only while the page offers Undo. A removal or a replacement without it says "Photo removed from this CV." or "Photo confirmed for this CV." and the added sentence. A first picture and a new crop keep "Photo confirmed for this CV.", and Undo which left no picture behind keeps "Previous photo choice restored." No text says that a photo is gone or erased.

Verify that after photos A, B and C only B and C remain, Undo shows B, a new crop of the same picture keeps it and another CV's photo is untouched. A search of the closed store finds no distinctive part of A's pixels, a change leaves the older pictures of an earlier version for the clean-up, and a Word file saved with A opens byte for byte. A process killed at either cut of the save leaves the old photo with its Undo or the new one with its Undo. Record the time with the largest photo: another process waits at most 500 ms for this store.

Measured for the storage work alone, with SQLite 3.54 and this store's table on a Linux computer with a solid state disk: a replacement with the largest photo, which deletes one picture and adds one, took about 0.45 s, against 0.1 s for adding one without deleting; a removal which deletes one picture took about 0.3 s. The time of the whole save in an installed build, on Windows and on macOS is not measured.

### What a refused or stopped save leaves

SQLite writes into a page which no table uses without first keeping a copy of it. A photo change which is refused, or whose process is stopped, can therefore leave pixels of a picture which was never saved in such pages, although no record names it. Deleting rows does not remove them.

- Kareero fills these pages with zeros and removes what it added to do so. It does this after a refused change in the same run, again after each later change until it has succeeded, and after the window opens at each start, which is also the first start after a stopped one.
- It reads the unused pages first and writes only when one of them holds something other than zeros, or a row of an earlier filling is left. A store of an earlier version can hold other deleted data in those pages, which is then filled in the same way.
- The filling is saved apart from any photo change, in portions, each a row of zeros which no CV names, with 150 ms between two saves; the rows are then removed, one for each save. A stop leaves rows of zeros, which the next filling removes. A store which has no photo tables, for example because its first change was refused, is filled in one save through a table which the same save removes; that save holds the store as long as its unused pages need.
- Removing a row first keeps a copy of it in the save journal. Before each portion Kareero therefore asks the system how much room the disk of the store has free, and adds the portion only when that is at least twice its size. A portion is at most 8 MB, or at most 1 MB when there is no room for that. Without room for 1 MB, or when the system does not tell, nothing more is added, the rows already added are removed and the pages are left for a later filling. This does not concern the filling in one save, which leaves no row.
- A full disk or a busy store only postpones this. No start and no page is refused for it: a postponed filling leaves the unused pages free for the next photo. Rows which a stopped filling left, or which could not be removed because the disk filled up in between, stay in those pages until there is room to remove them; until then a photo which only those pages could hold is refused.
- The reply to a refused change waits for the whole filling, and the page says "Saving the photo choice…" until it arrives.

Reading the unused pages holds the store once for as long as they take to read: 0.03 s for 50 MB, 0.11 s for 150 MB and 0.41 s for 400 MB, read outside the application with an empty file cache on a Linux computer with a solid state disk.

Measured on such a computer in a debug build, with portions of 8 MB: filling 48 MB took 2.4 s and 200 MB took 9.6 s; during both another connection waited at most 79 ms to save and none of its saves was refused. The reply to a refused change with the largest photo took 7.7 s. Without photo tables, where one save does the whole filling, 48 MB took 0.5 s and 200 MB took 1.2 s, and then one of 14 saves of another connection was refused after its 500 ms. Portions of 1 MB, an installed build, Windows and macOS are not measured.

Verify: a process killed, and a save refused, right after an Undo leave no part of the chosen picture in the closed store, after the next start for the first and before the reply for the second, and a later start writes nothing. A start which finds only rows of a stopped filling removes them. With little free room the filling goes in portions of 1 MB, without room it adds nothing, when the room ends in between the rows already added leave, and what was postponed is filled after the next change.

### When the person leaves the page

- A removed picture stays while the person compares layouts. Changing appearance, widths or placement and **Preview layout** are not leaving. The page is left with **Back to CV**, or when Kareero closes the comparison to show something else.
- The page then sends one `finish` request with the generation of the removal, only for a removal whose sentence it has shown. The native side deletes only while the latest edit of that CV is still that removal. It needs no open editor and no current source, and it does nothing when a newer editor of the same CV is already open. An editor which opens between two deletions stops the rest.
- Asking for any photo change takes the removal back at once, before the answer arrives. Leaving during an Undo, or after an Undo which was refused or unanswered, sends no `finish` request. The page sends it again only when a later answer shows that the removal is still current and the page has said the later sentence again.
- Only the editors of the same running Kareero are seen. With the same CV open in two of them, leaving the comparison in one deletes the copy while the other still offers Undo. That Undo is then refused, and **Check photo change** shows the current choice.
- If the request never arrives, because the window was closed or the page reloaded, or the deletion cannot be saved, the picture stays, Undo works and the next visit shows the later sentence.
- A removal made with an earlier version keeps its Undo until the page has shown that sentence and the person leaves. After a finished removal no Undo is offered, also by an earlier Kareero.

### Earlier leftovers

- After the window opens, and beside it, delete the pictures which are neither the current nor the Undo photo of the latest edit of their CV. An Undo photo is never deleted here, because an earlier version offered it without an end.
- A CV is skipped when its editor is open, when its edit changes during the work or when its record cannot be read. A later start tries again. When nothing is left, a start writes nothing.

### How long one deletion holds the store

Each picture leaves in a save of its own after a removal and at the clean-up, and Kareero waits 150 ms between two of them, because another process waits at most 500 ms for this store. One such save should hold it for at most 300 ms with the largest photo. While it runs, the next load of the page and the closing of the window wait for it, and a photo which is being chosen at that moment can be dropped as if the choosing was cancelled, so that it has to be chosen again. A slower measurement calls for overwriting the pixels in parts of 4 MB, one save each, before the row is deleted.

Measured for the storage work alone, with SQLite 3.54 and this store's table on a Linux computer with a solid state disk: one save which deletes the largest photo took 0.26 to 0.3 s, just within that limit. A slower disk takes longer, and a save from another process which waits more than 500 ms is then refused. Each leftover can cause this at most once. The time of the whole save in an installed build, on Windows and on macOS is not measured.

Verify: Remove, change the widths, preview, Undo: the photo is back. Remove, then Undo which is refused or still unanswered, then leave: the copy is kept. Remove and leave: no copy for this CV remains and Undo is no longer offered. Closing the window right after Remove keeps the photo, and the next visit says so. A removal made with an earlier version keeps its Undo until the sentence was shown and the person leaves. Old unused photos are cleared after the window opens, one for each save, no Undo photo among them, and a save from another connection during the clean-up succeeds. The start of the application runs that clean-up, and it pauses after each picture.

### Reviews which were never saved

**Review graphical CV** keeps the reviewed Word file, with the photo in it, beside the record of the review in the Materials store. **Save this document** first writes a claim beside them. A review without a claim and without a receipt was never saved: no version, export, packet or sent application can hold its file, and no page reads that file back.

**The row keeps everything but the file.** The digest which names a review covers its record, and the record holds the length and digest of the file, not its bytes. So the file can be emptied while the record, the review digest, the goal and the place in History stay byte for byte. No table, column or layout number changes.

- A store opened afterwards is an ordinary store. A Kareero which came before this rule opens it, reads every other review, and lists the emptied one as a review which it cannot verify ("The original document could not be verified."). It cannot save from it.
- A copy of the store made before keeps the file. A copy made afterwards opens as the store does.
- History lists the review with its vacancy as **Reviewed · File not kept**. Opening it shows the layout, the photo choice, the text in its reading order, and the size and digest which the file had, and says: "This review was never saved, and Kareero no longer keeps its Word file. Return to the editor to review the current CV before saving a separate file."
- Such a review cannot be saved. A check of it says so, and a Save which was already on the way claims nothing. The editor then says "Kareero no longer keeps the Word file of that review, so nothing was saved from it. Review this CV again." and offers **Review graphical CV**, which makes a new review under a new identity.
- A review with a claim or a receipt, saved or not yet confirmed, is never changed. Neither is a row whose record cannot be read or does not give its digest, for example one of a later version. Another CV's reviews are not touched.

The files leave at the moments of the photo pictures, by the same saves:

- **With a newer review of the same CV**, in the save which stores it.
- **With each photo change**, in the save of the change. This holds also for a removal: Undo brings back the picture, and the CV can be reviewed again.
- **When the person leaves the page after a removal**, the files which hold a picture leave with the removed picture, one for each save. This concerns a removal made with an earlier version.
- **After the window opens**, the files which earlier versions and stopped saves left, one for each save, with the same pause, and before unused pages are filled. Only the reviews found when the clean-up began leave. A CV whose editor is open is skipped, and so is a review which the running Kareero has shown for saving. When nothing is left, a start writes nothing.

A save stops together with what it was made for: either the new review, or the new photo choice, is stored and the earlier files are gone, or neither happens. One save empties at most 32 MB of such files, the newest first, and leaves the others for the clean-up; a file is at most 6 MB. Emptying keeps a copy of the file in the save journal while it saves, so a review or a photo change needs that room too, and is refused without it.

The unused pages which a refused review leaves are filled as after a refused photo change.

Verify: review with a photo, do not save, change the photo and review again: no part of the first file is in the closed store, History opens and describes the first review, and a saved file and its review read byte for byte. A newer review empties the earlier one. A process killed at either cut of the save leaves both the earlier file and the earlier state, or neither. A start empties what an earlier version left, one for each save, and a second start writes nothing. A claimed review keeps its file. The time of these saves in an installed build, on Windows and on macOS is not measured.

## Review, file and history

Compute the selected rectangle, uniformly scaled RGB, effective resolution and drawing extent natively with the exact overlap and half-up rules in the image contract. Bind the latest confirmed generation, opaque asset identity, oriented dimensions and pixel digest, remembered crop, effective placement, flattened pixel digest, exact image bytes, text anchors and archive evidence to a distinct version of the review. The previous Photo-off representation stays readable. A draft with a later edit, including removal, cannot present an older review as current. A new confirmed Off choice produces the same absence of image parts as before. Do not change the original Plain or untouched Photo-off output.

Retain the existing five archive paths and allow only the one additional internal `word/media/cv-photo.png` for an included image. Verify its exact internal relationship, content types, inline drawing, ratio, extent, header anchor and normalized pixels against the reviewed recipe. Use the actual last full-width header when no Contact is confirmed. Never infer identity from the vacancy. Verify editable text, semantic order and archive limits independently. Do not use a valid image with a different review, stretch it, pad a fitted raster or introduce an external reference.

Only **Save this document** for the current review may take a fresh claim. Recheck the exact edit and original pixels inside the protected transition. A committed marker binds the original frozen bytes. Subsequent loss of the editable asset cannot create a replacement request or invalidate a completed receipt. Only the positively owned original claimant may finish a reserved import. Check, History and Local documents must recover the exact saved version and its photo decision without opening the picker, decoding the user's source file, starting a converter or changing another selection.

## Acceptance

- Exercise real bounded decoder inputs and independent oriented-pixel expectations. Include fractional overlap, mixed cells and cropped and fitted non-square images. Check a synthetic source with marked camera and location text and verify no marker in the preview, document or responses.
- Exercise a confirmed nondefault crop, return to Fit, restart, return to the same crop, Reset and Undo. Repeat with a replaced image, an unrelated namesake, a retired pane, simultaneous edits, a lost reply and a missing retained image before and after the claim.
- Run the same review, explicit Save and exact history return with a synthetic Draft, including legacy Photo-off, same bytes under different identities, a wrong drawing or image and an independently retained Plain file. Read back the selected image, all text and the actual generated version. A parser accepting a package cannot establish printed geometry.
- Check keyboard and pointer in the installed app on both platforms. Record compact, enlarged, contrasting and ordinary views, focus and speech. Check the actual printed page and saved-version inspection under their own acceptance rules. Keep unmeasured combinations open.

## Keep the first Word file when adding a photo

Bring the photo decision together with the separate two-column Save in #108. In Campaign and the retained Panta revision, the person can edit the CV, keep the confirmed Plain Word file, adjust the layout and local photo, review the exact Graphical copy and deliberately save it once. Keep the existing route without photo support and the visible reason when no section can start a column. Preserve ordering, omissions, unsaved wording and the return to the same selection.

- Carry the original file and its current status into every review, including after a changed crop or a switch to Photo off. Require the exact effective preview, photo choice, operation, source, digest and a distinct generated version. A different saved identity cannot replace the first confirmed copy, even when the bytes match.
- Changing the photo, layout or revision retires stale review authority. While either photo or file work is pending, prevent conflicting edits and repeated Save. Never ask for a new Save to recover an uncertain one. Retain the passive Check and original-file guidance when the first receipt changes during review or Save. Late replies cannot replace a different editor or its focus.
- Keep the focused action and visible explanation when returning from the photo picker. Include ordinary, unavailable, cancelled and replaced-photo paths. Test real mounted editors with synthetic documents, delayed reads, interrupted receipts, changing appearance and duplicate clicks. Preserve the existing native orientation and identity checks.
- Verify a separate history comparison with the reader in #114. Use the exact two saved versions after restarting through the other entry point and changing the draft. Inspect actual Word text and embedded pixels, and keep estimated columns distinct from printed pages. Retain the two sizes, supported themes, scaling, keyboard, pointer, copy, announcements and installed acceptance requirements.
