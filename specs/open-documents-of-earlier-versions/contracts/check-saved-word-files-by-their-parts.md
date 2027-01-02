# Check a saved Word file by what it holds

A saved Word file names the kind of system which wrote it, and a later release of the library which writes the file can arrange it in another way. A check which asks for the same bytes therefore hides a sound document: an edited CV copied from Linux to Windows, or every edited CV after such a release. The checks below compare what the two files hold instead.

## Every place which writes a Word file again to check a saved one

Before this change each of them compared the bytes of the two files, or digests of them. "The record" is what Kareero saved beside the file.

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
| The recorded request of a wording edit which was saved, also while a CV with sections left out is read | The request which I approved led to that revision | The wording, the review digest and the file digest which come of writing the edited revision again | The file digest of that revision, which its review digest includes |
| The recorded request of a wording edit which was not finished | The request says what the edit would say | The same; there is no saved file | None |
| Repeating the review of a two-column CV, or saving it | The reviewed file is what today's sources, layout and photo give | The two-column file composed again | The file digest and length of the review |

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

## Recorded requests and reviews

- A recorded wording request keeps the file digest which it was approved with. The revision's record has to give the request's review digest over that digest, and the saved file of a finished request is compared as above.
- A wording request which was not finished can always be read. Finishing it still writes the file first and is refused when that file is not the approved one byte for byte, as where another system or release writes it. **Check this save** then says that this save cannot be finished as I approved it, and what I can do: copy my wording, choose **Cancel edit**, open the paragraph again and save it there. **Review wording** stays unavailable for the unfinished request, and a two-column preview of this CV is refused until a wording edit is saved.
- A two-column review which was made is compared with the file composed today part by part. Save keeps the reviewed file, not the composed one.

## What stays as it was

- What is written for a new document, and every saved record and file.
- A saved CV with two columns is read by checking its parts, without writing it again.
- An unedited review and a CV which was only reordered are not written again when they are read for themselves.
- A packet made from a listing which I entered has no saved Word file. Its files are written from the saved words when they are needed, and an approved email is refused, to be reviewed again, when a file is not byte for byte the one I approved. The attachments of an email are exactly those approved.
- A review of a letter which I have not saved shows the file which Save would keep.

## Acceptance and verification

| Criterion | Verification |
| --- | --- |
| A saved edited CV of an earlier version opens on Linux and Windows with the same words and bytes. | The test for the saved edited CV and letter runs on both. |
| A file written by another system, with the same parts, is accepted; a changed, added, missing, repeated, reordered, longer or compressed part and anything outside the parts is refused. | Tests of the comparison on invented files. |
| A file with other header fields is still refused where its digest is not the recorded one. | A test replaces the saved file of an edited CV, of a personal letter and of an edited letter claim. |
| Every check in the table accepts a saved file where today's writer gives other bytes with the same parts, and what is read, kept and saved is the saved file. | Tests which save as usual and then read while the writer writes as the other kind of system: an edited, reordered and shortened CV with its list and packet, a shortened CV in that list while its original review is missing, recorded wording requests, a personal letter and its claim, a recorded Save of an edited letter and a two-column review, without and with a photo. |
| Every check in the table refuses where the saved file and what is written for it say different words while every recorded digest agrees. | One table test with a case for each check. The check of an edited CV has its own test. |
| An unfinished wording request which cannot be finished says what I can do, and what it names is on the screen. | An interface test of **Check this save**. |

## How each refusal is reached

A test keeps a file which says other words than its record, with the digests over it, wherever the reading still arrives at the check:

- the saved CV checks, the recorded Save of an edited letter: the test writer gives other words for that one file while it is saved, so that every digest is made over them;
- the review of a personal letter: the test changes the file of a kept store and the digests over it;
- a two-column review, on repeating it and on Save: reading the record already refuses a kept file which says other words, so the test writer gives other words after the review was made;
- the claim of a personal copy of a letter: the test checks the claim of a kept store while the writer gives other words for it, because its digests are not made outside the product;
- a recorded wording request: the check reads no file. It compares the request with what preparing it again gives, so the test changes the words in the recorded request and the digest over it.
