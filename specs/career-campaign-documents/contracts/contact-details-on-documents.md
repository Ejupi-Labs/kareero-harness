# Contact details on documents

I type my name and how an employer can reach me once, in Career profile. New CVs and letters carry them, and every screen which shows a document shows them. Documents which I saved earlier keep their bytes and their meaning.

This contract holds for any job in any country. No field, format or order belongs to one country.

## What is built

| Part | State |
|---|---|
| Saving, changing and clearing the details in Career profile, kept on this device | Built |
| Writing the details into a Word file and reading them back | Built, not used yet |
| Checking saved CVs and ordinary letters which hold the details | Built, not used yet |
| The details in edited and personal letters | Built, not used yet |
| New details in a CV which was already edited | Not built yet |
| The details on the two-column CV | Not built yet |
| Showing the details on the pages which show a CV or a letter | Built, not used yet |
| Showing the details on the two-column CV pages | Not built yet |
| Preparing new documents with the details, and saying what was not added | Not built yet |
| Asking before an application goes out without name or contact details | Not built yet |

Until new documents are prepared with the details, no page says that documents carry them.

## The details

There is one name, one email, one phone, one place and up to three free lines, for a link, a messenger name or anything else. Every field is optional. Kareero writes no labels beside them, so nothing needs translating, and it checks no format. Kareero fills in nothing by itself.

| Field | Longest value, in characters |
|---|---|
| Name | 150 |
| Email | 254 |
| Phone | 60 |
| Place | 150 |
| Each free line | 200 |

Email, phone, place and the free lines together stay within 600 characters, counting one line break between each two of them. A character is one Unicode scalar value.

Each value is one line. White space at its two ends is removed, and nothing else in it is changed. A value which is empty after that is absent, and empty free lines are dropped while the others keep their order. A value may not hold a control character, a line or paragraph separator (U+2028, U+2029), a direction override or isolate (U+202A to U+202E, U+2066 to U+2069), U+FFFE or U+FFFF. Zero-width joiners and non-joiners stay.

A refusal names the field and says what to change. Nothing typed is removed or shortened.

## Where they are kept

`contact-details.json` in the local data folder, and in no other store:

```json
{"version":"1","revision":"…","savedAt":"2026-01-01T00:00:00.000Z","details":{"name":"…","email":"…","phone":"…","place":"…","lines":["…"]}}
```

An absent value has no member. `lines` is always there and may be empty. The record is closed: an unknown member, an unknown version or a value which the rules above would not have written makes the file unreadable.

- A save writes a temporary file beside it, syncs it and renames it over the file. A stop during a save leaves the old or the new details.
- A separate `contact-details.lock` file is locked while a save reads, compares and renames. A save which cannot take the lock in two seconds writes nothing.
- A save names what it replaces: nothing, a revision, or an unreadable file by the digest of its bytes. If the file is no longer that, nothing is written and the person is told. Of two processes saving from the same revision, one wins and the other is told.
- The new revision is the ID of the save request. Repeating a request which already took effect answers as saved and writes nothing again.
- Reading takes no lock and creates no file or folder.
- A damaged file is reported as unreadable, never as empty. The person can type the details again and choose to replace it. A file which cannot be opened at all is left as it is.
- Clearing every field saves a record with no details.

The details are not kept with the confirmed facts, because an earlier version of Kareero would then refuse to open them.

## The Career profile page

Career profile offers **Name and contact details**. The page says in one sentence that these are the name and the ways an employer can reach the person, and that they stay on this device. It says that contact details typed inside a fact are part of that fact and go with it, also to the model which assesses a job.

- Nothing is saved until the person presses the save button.
- Changes which are not saved stay while Kareero is open, also after leaving the page, and Career profile says that they are not saved. They are lost when Kareero closes, which the page says.
- A save which is refused, fails or cannot be confirmed keeps every typed word. After a lost reply the page reads the saved details to learn whether the save took effect.
- When the details were changed elsewhere, the page shows the saved ones and asks whether to replace them or to drop what was typed.
- When the saved file is damaged, the page says so and the save button says that it replaces them.

Keyboard focus moves to the heading on arrival and to the first refused field after a refusal. After a save made with the button it moves to the outcome, unless the person has moved on in the meantime; a save made with Enter from a field leaves the focus in that field and announces the outcome.

## The details in a document

Read and checked, not used yet: nothing prepares a document with the block.

A draft gets one optional last field, `contactDetails`:

```json
{"version":"1","name":"…","email":"…","phone":"…","place":"…","lines":["…"]}
```

It is a closed, versioned type with the rules of the details above. It is absent when skipped. No saved details gives no block, and then the record and the file are the same bytes as without this feature. An empty block is refused. The block is not part of the preparation request, which comes from the page, and not part of the document's paragraphs, because positions there anchor the photo, the column break and history titles. A record which holds the block must equal its decoded form. A block with another version than the ones which this Kareero writes is refused with an error of its own, `later_version`, and not as damage, and the record stays as it is.

## The Word file

Built, not used yet: nothing prepares a document with the block.

The way of writing files without details stays byte for byte and is used for every draft without the block. Word files made before this work are kept in the repository and checked against it. A second way is used only when the block is present.

### Order of the lines

| Document | Lines, in order |
|---|---|
| CV | The name as the title. Then email, phone, place and each free line, one body line each. Then the job title as the smaller heading. Then the rest, unchanged |
| Letter | The letter as it is. Then, after the closing, the name, email, phone, place and each free line, one body line each |
| Two-column CV | The lines of a CV across the full width, then the lines which were there before. Not built yet |

A CV without a name starts with the other details, and its job title is still the smaller heading. An absent value gives no line. Each value stays one whole paragraph, however long it is, and no label and no hyperlink is added.

### Direction and complex scripts

- A strong letter is a character whose Unicode bidirectional class is L, R or AL. The class comes from Unicode data, not from a list of scripts. R and AL read from right to left.
- A paragraph whose first strong letter is right to left is marked as a right-to-left paragraph with a right-to-left run. Every paragraph is judged by itself: the details, the job title and the text. A line with no strong letter, such as a phone number, is not marked.
- The whole document stands on one side, which the job title and text decide. All strong letters of a paragraph count for the reading direction of that paragraph, so a product name, a company name or a link in Latin letters inside a Hebrew or Arabic sentence counts for the sentence. It is the right side when the right-to-left paragraphs hold more strong letters than the left-to-right paragraphs. The contact details, the name among them, do not count. A tie, and a text without a strong letter, stay on the left.
- A paragraph which reads against that side is aligned to its far end with `w:jc`, so that it stands with the others and keeps its own reading order. So in a right-to-left document an email address or a line of Latin text stands on the right, and in a left-to-right document a Hebrew name stands on the left.
- The order of characters within a line is the one the Unicode rules give. Groups of Arabic-Indic digits separated by spaces or hyphens, and digits which follow a right-to-left word in the same line, can show the last group first from the left, as these rules order them. The stored text is exactly as typed.
- Every run states the size of complex scripts, equal to the size of its paragraph style, and titles and headings state their weight. The style sheet is the same as before.

The markup of one paragraph is exactly:

```xml
<w:p><w:pPr><w:pStyle w:val="Title"/><w:bidi/></w:pPr><w:r><w:rPr><w:bCs/><w:szCs w:val="44"/><w:rtl/></w:rPr><w:t xml:space="preserve">…</w:t></w:r></w:p>
```

`w:bidi` and `w:rtl` are both present or both absent. A paragraph which reads against the side of its document has `<w:jc w:val="right"/>` after the place of `w:bidi`, which is the end of its own reading direction; every other paragraph has no `w:jc`. The styles are `Title` (size 44, with `w:bCs`), `Heading1` (size 28, with `w:bCs`) and `Normal` (size 24, without it). The package parts and the page settings are those of the other way of writing.

Block version 1 is written this way forever. A later change of look, or of the rule for the side, needs version 2. Files of version 1 are kept in the repository and checked against the writer byte for byte: a CV and a letter which hold Hebrew, and a CV which holds Arabic with Latin names inside its lines.

### Reading the file back

- Inside a paragraph, the text reader learns exactly the markup above and nothing else. It refuses a file which mixes the two forms, a direction mark or an alignment which does not agree with the text, and any other property, order or size.
- What stands around the paragraphs, the other package parts and the ways of writing a character in XML are read as in files without contact details. There the reader checks the shape and not every value, for example of the page size.
- A review with contact lines accepts only the second form, and a review without them only the first.
- The contact lines have room for 7 lines beside the 64 lines of the rest.
- A contact line says that it comes from the contact details, not from a fact, the narrative or the job title. In the inspection of a saved CV the person can mark it as a required passage, the name in the title style too, and a position or a list of passages may reach the 71st line.

One native function returns a draft's lines in order with style and source, and both the writer and the retained text use it. One page function does the same for every page which counts or compares lines.

## Checking saved documents

Built for CVs and ordinary letters, not used yet.

- The block is a required argument of every function which rebuilds a draft. New preparations will pass the saved details of that moment, and pass none today. A check of a saved draft passes that draft's own block, through review, reopening, reorder, wording, sections, the saved Word file, packets and claims.
- Comparing two drafts for damage ignores the block, because new details saved between staging and saving are not damage.
- A personal letter takes the block of its frozen source draft, and an edited letter the block of its original. [Saved letter files](../../prepare-local-letter-draft/contracts/saved-letter-file.md#contact-details-in-a-saved-letter) says how.
- Documents, packets, histories and approvals saved earlier open with the same bytes, digests and meaning.
- A draft with a block which some part cannot yet carry is refused, never written without its details. Today this is the two-column CV.
- A revision of a CV keeps the block of the revision before it.

## Showing the details on the pages

Built, not used yet: nothing prepares a document with the block.

One page function lists a document's lines in order, with the style and source of each, as the native function does. Every page which counts or compares lines uses it. A page which builds a letter from its parts puts the name and the details after them, one line each.

| Page | What it shows of a document with the block |
|---|---|
| Review and history of a CV or an ordinary letter | Every line in its place, the details marked as the person's contact details |
| Personal letter, at review, in history and in the letter editor | The details after the sign-off |
| Letter editor and reviewed letter file | The details after the closing |
| Saved CV draft and its file review | The details before the narrative and the fact sections |
| Saved CV text, its comparisons and its required passages | The contact lines in their places, named as contact details. They can be marked as required passages, the name too |
| Saved packet: the CV and the letters saved separately | The same lines |

- A block with an unknown member, an unknown version, no value, or a value which the rules above would not have written is refused: the page treats the record as one which it cannot confirm and shows nothing from it.
- A document without the block looks and behaves as before.
- A change of the block between an earlier saved Word file and the current draft shows as a change of the contact lines.
- When a saved record holds something which only a later version reads, the page which asked says: **A newer version of Kareero saved this, so update Kareero to open it.** Nothing is changed and typed words stay.
- A two-column CV cannot carry the block yet. So a plain file with contact lines does not match a two-column file, which holds none.

## New details in a CV which was already edited

Not built yet.

The person can give an edited CV the new details, or none, and keep its order, wording and left-out sections. The request holds the exact new block, or an explicit null. It is compared with the saved details only when it is staged, so a later change cannot leave it stuck. The new revision records which request last set the block, and later revisions inherit that. A block which differs from the original review's without such a recorded request is refused. A letter is prepared again from a new original.

## What the person reads

Not built yet.

| Situation | Words | Way forward |
|---|---|---|
| No block | Kareero did not add your name or contact details to this document. | Add contact details |
| No name | Kareero did not add your name to this document. | Add contact details |
| No email and no phone | Kareero did not add an email or phone to this document. | Add contact details |
| Details changed since | Your contact details changed after this document was prepared. | Prepare again, or for an edited CV: Use my new contact details |
| A text line is exactly the saved name | Your name is also in the text, so it appears twice. | Change the text |
| Imported file | Kareero does not check what this file contains. | none |
| Details unreadable | Kareero could not read your contact details. | Open Career profile |

The words say what Kareero did, because a name may already stand in the person's own text. Add contact details returns to the same review. An unsaved review with older details can still be saved. When the details cannot be read, preparing stops with that reason. When the details do not fit in a long CV, the page says so.

## Sending without details

Not built yet.

Among the prepared files which go out, each must have a name, and an email or a phone. Imported files are not checked.

- Gmail approval without them changes nothing and offers Add contact details, Approve as it is, and Keep reviewing. Approve as it is applies to that one approval.
- A browser form is checked before any file is placed.
- A batch never goes on without them.
- The session stores nothing new. Approvals given earlier can still be sent, with the notice beside sending and revoking.
- Automatic Gmail approvals accept imported files only. A change which lets prepared files into them must add this check.
- The older application packet counts a blank name or contact as missing, and offers to fill its two fields from the saved details.

## Never in a request

The details never enter a request to a model, a search or a provider. Nothing built so far reads the file except Career profile. When documents carry the block, a test with unusual marker text captures every request and finds no marker.

## Older versions

The details file is ignored by earlier versions. A document which holds the block cannot be read by an earlier version, which leaves the record unchanged; returning to the newer version makes it readable again. Before new documents carry the block, one unreadable record must not close the whole document history.

## Verification of what is built

| Behavior | Check |
|---|---|
| Save, change and clear every field, and find them again in a new process | Native store tests |
| Reading creates no file or folder | Native store test on an empty and on a missing folder |
| A stop during a save leaves the old or the new details | Native test which kills a second process during a save |
| Two processes from the same revision: one wins, the other is told | Native test with a second process |
| A damaged or newer file is unreadable and can be replaced | Native store tests and page tests |
| Limits and refused characters | Native and page tests with invented values in several scripts |
| Typed text stays after leaving, a refusal, a lost reply and a change elsewhere | Page tests |
| Both commands are granted to the main window and nothing else is changed | Renderer command permission test |
| Word files without details keep their bytes | Native test against files kept in the repository |
| Word files with details keep their bytes | Native test against files kept in the repository |
| One side for the whole document, decided by the job title and text, also when Latin names inside right-to-left lines outnumber the other letters | Native writer and reader tests with mixed scripts |
| Name, details, job title and text are written once each and read back as typed, in several scripts and at the longest lengths | Native writer and reader tests with invented values |
| Markup outside the two forms is refused | Native reader tests which change one thing at a time |
| Stores written before the block keep their records, bytes, digests and text | Native test which reads stores of invented CVs and letters kept in the repository |
| A CV with a block is reviewed, reopened, saved, reordered, reworded, shortened and restored, saved as a file, added to a packet and claimed, and each revision keeps the block | Native journey tests with invented details |
| An ordinary letter with a block is reviewed, reopened and saved | Native test |
| A later block version is its own error, and a changed or empty block is refused | Native store and decoding tests |
| A two-column CV with a block is refused | Native test |
| An edited letter and a personal letter with a block end with the name and details once, and are saved, checked, finished and reopened | Native tests with invented details, the personal letter with an invented applicant |
| Letter claims and personal letters saved before the block keep their records, bytes and digests | Native tests which read stores of invented letters kept in the repository |
| Each page reader accepts a draft with a block, lists the lines in order and shows them in place | Page tests with invented details |
| A malformed or later block is refused, and a document without one looks as before | Page tests which change one thing at a time |
| Each page which receives `later_version` says the sentence above | Page tests |
| Nothing is cut and no line is on the wrong side | A person looks at rendered pages, and at the same files in Word |
