# Check a saved Word file by what it holds

A saved Word file names the kind of system which wrote it, and a later release of the library which writes the file can arrange it in another way. A check which asks for the same bytes therefore hides a sound document: an edited CV copied from Linux to Windows, or every edited CV after such a release. The checks below compare what the two files hold instead.

## Every place which writes a Word file again to check a saved one

Before this change each of them compared bytes. "The record" is what Kareero saved beside the file.

| Read | What the comparison proves | Against what | Recorded digest which proves the file |
| --- | --- | --- | --- |
| A CV whose wording was edited, which includes contact details set later | The saved file says what the saved revision says, and nothing else: paragraphs, wording, contact details and direction | The file written from the revision's record, which is itself rebuilt from the original review and the recorded edits | The file digest of the review, which its review digest includes |
| The original review under a CV with sections left out or restored | The same for the original | The file written from the original's record | The same |
| A reordered CV which is the earlier revision of a section change | The same for that revision | The file written from its record | The same |
| A CV with sections left out or restored | The same for the revision, whose record is also rebuilt from the original | The file written from its record | The same |
| Each revision looked at while the sections of a CV are listed | The same for each, edited or not | The file written from its record | The same |
| A personal cover letter prepared from a writing direction | The saved file says what the frozen letter says | The file written from the frozen letter and contact details | The file digest of the review |
| An edited personal cover letter which is being saved or was saved | The claimed file says what the original letter and the chosen revision say, and the review I confirmed was of these contents | The file written from them | The file digest and length of the claim, which its review digest includes |
| Checking, finishing or repeating a recorded Save of an edited letter | The request is for the file which was claimed | The file written from the original and the revision | The claim's digest and length |

Reading these files is also what precedes saving them again, adding them to an application and sending them.

## What is compared

The recorded digest stays the proof that the file was not changed after it was saved: a file whose digest or length differs is refused, whatever it holds.

The saved file and the file written today then have to hold the same parts: the same number of parts, with the same names, in the same order, and in each the same bytes. The order is compared because Kareero chooses it, not the library. The parts of these files are stored without compression, so a part's bytes are those inside the file, and a part of another size is another part.

The saved file must be nothing but its parts. It is refused when it holds

- a part which the written file lacks, or lacks one it has, or holds one name twice;
- a part which is compressed or encrypted, or whose two headers and directory entry disagree on its name, size or checksum;
- bytes before the first part, between parts, before the directory or after its end;
- a comment, extra header data, or a size given after the part.

Header fields which say nothing of the contents are not compared: the system and release which wrote the file, times and file attributes. Only the recorded digest protects them.

The written file is read only to learn its parts and is never kept. What is shown, saved, added to an application or sent is always the saved file. A recorded Save answers with the recorded digest and length, not with those of the file written today.

## What stays as it was

- What is written for a new document, and every saved record and file.
- A CV with two columns is checked by reading its parts, without writing it again.
- An unedited review and a CV which was only reordered are not written again when they are read for themselves.
- A packet made from a listing which I entered has no saved Word file. Its files are written from the saved words when they are needed, and an approved email is refused, to be reviewed again, when a file is not byte for byte the one I approved. The attachments of an email are exactly those approved.
- A review of a letter which I have not saved shows the file which Save would keep.

## Acceptance and verification

| Criterion | Verification |
| --- | --- |
| A saved edited CV of an earlier version opens on Linux and Windows with the same words and bytes. | The test for the saved edited CV and letter runs on both. |
| A file written by another system, with the same parts, is accepted; a changed, added, missing, repeated, reordered, longer or compressed part and anything outside the parts is refused. | Tests of the comparison on invented files. |
| A file with other header fields is still refused where its digest is not the recorded one. | A test replaces the saved file of an edited CV, of a personal letter and of an edited letter claim. |
| An edited CV and a personal letter whose record and digests agree on a file of another system open, and show, save and send that file. | Tests which keep such a file with all its digests. |
