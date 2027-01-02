# Contact details on documents

I type my name and how an employer can reach me once, in Career profile. New CVs and letters carry them, and every screen which shows a document shows them. Documents which I saved earlier keep their bytes and their meaning.

This contract holds for any job in any country. No field, format or order belongs to one country.

## What is built

| Part | State |
|---|---|
| Saving, changing and clearing the details in Career profile, kept on this device | Built |
| Writing the details into a Word file and reading them back | Built |
| Checking saved CVs and ordinary letters which hold the details | Built |
| The details in edited and personal letters | Built |
| New details in a CV which was already edited | Built |
| The details on the two-column CV | Built |
| Showing the details on the pages which show a CV or a letter | Built |
| Showing the details on the two-column CV pages | Built |
| Preparing new documents with the details, and saying what was not added | Built |
| Saying on the packet page what each file of a packet holds | Built |
| Asking before an application goes out without name or contact details | Not built yet |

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

Each value is one line. White space at its two ends is removed, and nothing else in it is changed. A value is absent when it is empty after that or holds no visible character: it is made only of white space, of characters which Unicode calls default ignorable, such as zero-width joiners and direction marks, and of the blank braille pattern (U+2800). The page and the native side follow the same rule. Absent free lines are dropped while the others keep their order. A value may not hold a control character, a line or paragraph separator (U+2028, U+2029), a direction override or isolate (U+202A to U+202E, U+2066 to U+2069), U+FFFE or U+FFFF. Zero-width joiners and non-joiners stay in a value which has a visible character.

A refusal names the field and says what to change. Nothing typed is removed or shortened.

## Where they are kept

`contact-details.json` in the local data folder, and in no other store:

```json
{"version":"1","revision":"…","savedAt":"2026-01-01T00:00:00.000Z","details":{"name":"…","email":"…","phone":"…","place":"…","lines":["…"]}}
```

An absent value has no member. `lines` is always there and may be empty. The record is closed: an unknown member, an unknown version or a value which the rules above would not have written makes the file unreadable.

- A save writes a temporary file beside it, syncs it and renames it over the file. A stop during a save leaves the old or the new details.
- A stop between writing the temporary file and the rename can leave `contact-details.json.new`, with the details which were being saved, until the next save removes it. Reading ignores it and Kareero does not remove it at another moment. On Linux and macOS only its owner can read it.
- A separate `contact-details.lock` file is locked while a save reads, compares and renames. A save which cannot take the lock in two seconds writes nothing.
- A save names what it replaces: nothing, a revision, or an unreadable file by the digest of its bytes. If the file is no longer that, nothing is written and the person is told. Of two processes saving from the same revision, one wins and the other is told.
- The new revision is the ID of the save request. Repeating a request which already took effect answers as saved and writes nothing again.
- Reading takes no lock and creates no file or folder.
- A damaged file is reported as unreadable, never as empty. The person can type the details again and choose to replace it. A file which cannot be opened at all is left as it is.
- A save which writes nothing, and a file which cannot be opened, name the reason where the system tells it apart: the disk is full or a quota is used up, the account lacks a permission or the disk is read-only, or something which is not a file, such as a folder or a link, stands in the place of the file, its temporary file or its lock file. Any other reason is reported without a name.
- Clearing every field saves a record with no details.

The details are not kept with the confirmed facts, because an earlier version of Kareero would then refuse to open them.

## The Career profile page

Career profile offers **Name and contact details**. The page says in one sentence that these are the name and the ways an employer can reach the person, and that they stay on this device. A further sentence says that Kareero puts them on the CVs and letters it prepares from now on, so they go with each one the person sends, and that an empty field is left off. The page which prepares a document says in its introduction that the saved name and contact details go on it too. It says that contact details typed inside a fact are part of that fact and go with it, also to the model which assesses a job.

- Nothing is saved until the person presses the save button.
- **Discard changes** stands beside it, as in the fact editor. It drops what was typed since the details were last saved and returns to Career profile, which says so. Over a document it returns to the document, and what it says there is [described below](#what-the-person-reads). The next visit shows the saved details. It is not offered while the page waits for the answer to a save, nor while the page asks about details which were changed elsewhere, where the question has its own choice to drop what was typed.
- A save which could not be confirmed may already have taken effect, or may still do so. Until a later save succeeds or the saved details are read again, **Discard changes** asks first when the typed words differ from the last known saved details: the last save may already have taken effect, and discarding does not undo saved details. **Keep what I typed** keeps every word. **Discard what I typed** drops them, and Career profile then says that the last save may still have taken effect and where to see what is saved. It does not say that nothing was saved. When the typed words are the last known saved details again, it returns without a question and says the same about the last save.
- What Career profile says about discarding is also announced, and leaves the page when the page of details is opened again.
- Changes which are not saved stay while Kareero is open, also after leaving the page, and Career profile says that they are not saved. After a save which could not be confirmed it says instead that Kareero could not confirm that the contact details were saved. They are lost when Kareero closes, which the page says.
- A save which is refused, fails or cannot be confirmed keeps every typed word. After a lost reply the page reads the saved details to learn whether the save took effect.
- A refusal says what happened and what the person can do. For a full disk: free some space. For a missing permission: give the account permission to read or write in Kareero's data folder. For something standing in a file's place: move away the folder or link named after the contact details. Without a known reason the page offers to try again.
- When the details were changed elsewhere, the page shows the saved ones and asks whether to replace them or to drop what was typed.
- A save which could not be confirmed can arrive later. When a further save then finds saved exactly what this page itself sent, the page does not say that the details were changed elsewhere. It says that its earlier save did arrive, and offers the same two choices only if what is typed differs from it.
- When the saved file is damaged, the page says so and the save button says that it replaces them.

After **Discard changes** the focus is on the button of Career profile which opens this page. Keyboard focus moves to the heading on arrival and to the first refused field after a refusal. After a save made with the button it moves to the outcome, unless the person has moved on in the meantime; a save made with Enter from a field leaves the focus in that field and announces the outcome.

## The details in a document

A draft gets one optional last field, `contactDetails`:

```json
{"version":"1","name":"…","email":"…","phone":"…","place":"…","lines":["…"]}
```

It is a closed, versioned type with the rules of the details above. It is absent when skipped. No saved details gives no block, and then the record and the file are the same bytes as without this feature. An empty block is refused. The block is not part of the preparation request, which comes from the page, and not part of the document's paragraphs, because positions there anchor the photo, the column break and history titles. A record which holds the block must equal its decoded form. A block with another version than the ones which this Kareero writes is refused with an error of its own, `later_version`, and not as damage, and the record stays as it is.

## The Word file

The way of writing files without details stays byte for byte and is used for every draft without the block. Word files made before this work are kept in the repository and checked against it. A second way is used only when the block is present.

### Order of the lines

| Document | Lines, in order |
|---|---|
| CV | The name as the title. Then email, phone, place and each free line, one body line each. Then the job title as the smaller heading. Then the rest, unchanged |
| Letter | The letter as it is. Then, after the closing, the name, email, phone, place and each free line, one body line each |
| Two-column CV | The name as the title, then email, phone, place and each free line across the full width, then the lines which were there before, the job title among them in bold with space before it. [Its contract](../../compose-graphical-cv-variant/contracts/save-two-column-cv.md#name-and-contact-details) says more |

A CV without a name starts with the other details, and its job title is still the smaller heading. An absent value gives no line. Each value stays one whole paragraph, however long it is, and no label and no hyperlink is added.

### Direction and complex scripts

- A strong letter is a character whose Unicode bidirectional class is L, R or AL. The class comes from Unicode data, not from a list of scripts. R and AL read from right to left.
- A paragraph reads from right to left when its first strong letter does, or when more than half of its strong letters do. So a Hebrew sentence which begins with the Latin name of a tool reads from right to left, and a Latin list of tools with one Hebrew word does not. Such a paragraph is marked as a right-to-left paragraph with a right-to-left run. Every paragraph is judged by itself: the details, the job title and the text. A line with no strong letter, such as a phone number, is not marked.
- The whole document stands on one side, which the job title and text decide. All strong letters of a paragraph count for the reading direction of that paragraph, as the rule above gives it, so a product name, a company name or a link in Latin letters inside or before a Hebrew or Arabic sentence counts for the sentence. It is the right side when the right-to-left paragraphs hold more strong letters than the left-to-right paragraphs. The contact details, the name among them, do not count. A tie, and a text without a strong letter, stay on the left.
- A paragraph which reads against that side is aligned to its far end with `w:jc`, so that it stands with the others and keeps its own reading order. So in a right-to-left document an email address or a line of Latin text stands on the right, and in a left-to-right document a Hebrew name stands on the left.
- The order of characters within a line is the one the Unicode rules give. Groups of Arabic-Indic digits separated by spaces or hyphens, and digits which follow a right-to-left word in the same line, can show the last group first from the left, as these rules order them. The stored text is exactly as typed.
- Every run states the size of complex scripts, equal to the size of its paragraph style, and titles and headings state their weight. The style sheet is the same as before.

The markup of one paragraph is exactly the following. The two-column CV has markup of its own, which [its contract](../../compose-graphical-cv-variant/contracts/save-two-column-cv.md#exact-markup) gives line by line:

```xml
<w:p><w:pPr><w:pStyle w:val="Title"/><w:bidi/></w:pPr><w:r><w:rPr><w:bCs/><w:szCs w:val="44"/><w:rtl/></w:rPr><w:t xml:space="preserve">…</w:t></w:r></w:p>
```

`w:bidi` and `w:rtl` are both present or both absent. A paragraph which reads against the side of its document has `<w:jc w:val="right"/>` after the place of `w:bidi`, which is the end of its own reading direction; every other paragraph has no `w:jc`. The styles are `Title` (size 44, with `w:bCs`), `Heading1` (size 28, with `w:bCs`) and `Normal` (size 24, without it). The package parts and the page settings are those of the other way of writing.

Block version 1 is written this way forever. A later change of look, or of the rule for the side, needs version 2. Files of version 1 are kept in the repository and checked against the writer byte for byte: a CV and a letter which hold Hebrew, a CV which holds Arabic with Latin names inside its lines, a CV whose right-to-left lines begin with Latin names, a two-column CV which stands on the right, and one with a narrative which stands on the left.

A Word file records which system wrote it, in one byte of each entry of its central directory, and Windows writes another value there than Linux and macOS do. The writer stays as it is, because a saved file is checked by writing it again. The kept files were made on Linux, and on Windows their tests expect the byte of Windows and no other difference. The kept stores of invented records hold files and digests as Linux writes them, so the tests which read those files back run on Linux and macOS.

### Reading the file back

- Inside a paragraph, the text reader learns exactly the markup above and nothing else. It refuses a file which mixes the two forms, a direction mark or an alignment which does not agree with the text, and any other property, order or size.
- What stands around the paragraphs, the other package parts and the ways of writing a character in XML are read as in files without contact details. There the reader checks the shape and not every value, for example of the page size.
- A review with contact lines accepts only the second form, and a review without them only the first.
- The contact lines have room for 7 lines beside the 64 lines of the rest.
- A contact line says that it comes from the contact details, not from a fact, the narrative or the job title. In the inspection of a saved CV the person can mark it as a required passage, the name in the title style too, and a position or a list of passages may reach the 71st line.

One native function returns a draft's lines in order with style and source, and both the writer and the retained text use it. One page function does the same for every page which counts or compares lines.

## Preparing a new document

A CV, a cover letter and a personal cover letter are prepared with the saved details of that moment. Every other document takes the block of the document it comes from, as [below](#checking-saved-documents) says.

- No saved details, and details saved with every field cleared, give no block.
- Details which cannot be read stop the preparation as `contact_details_unreadable`. Nothing is recorded, and Kareero never leaves them out silently.
- A document which keeps within its limits only without its details is refused as `too_long_with_contact_details`, and nothing is recorded.
- A repeated request which is already recorded answers with its record. It does not read the saved details again, so it answers also after they changed or became unreadable.
- The details are read once for one preparation. A change of them afterwards does not change the prepared document.

## Checking saved documents

- The block is a required argument of every function which rebuilds a draft. A new preparation passes the [saved details of that moment](#preparing-a-new-document). A check of a saved draft passes that draft's own block, through review, reopening, reorder, wording, sections, the saved Word file, packets and claims.
- Comparing two drafts for damage ignores the block, because new details saved between staging and saving are not damage.
- A personal letter takes the block of its frozen source draft, and an edited letter the block of its original. [Saved letter files](../../prepare-local-letter-draft/contracts/saved-letter-file.md#contact-details-in-a-saved-letter) says how.
- Documents, packets, histories and approvals saved earlier open with the same bytes, digests and meaning.
- A draft with a block is never written without its details, also in the [two-column layout](../../compose-graphical-cv-variant/contracts/save-two-column-cv.md#name-and-contact-details).
- A revision of a CV keeps the block of the revision before it, unless a recorded request of its own [set another](#new-details-in-a-cv-which-was-already-edited).

## Showing the details on the pages

One page function lists a document's lines in order, with the style and source of each, as the native function does. Every page which counts or compares lines uses it. A page which builds a letter from its parts puts the name and the details after them, one line each.

| Page | What it shows of a document with the block |
|---|---|
| Review and history of a CV or an ordinary letter | Every line in its place, the details marked as the person's contact details |
| Personal letter, at review, in history and in the letter editor | The details after the sign-off |
| Letter editor and reviewed letter file | The details after the closing |
| Saved CV draft and its file review | The details before the narrative and the fact sections |
| Saved CV text, its comparisons, also with the current draft, its passages to check and its required passages | The contact lines in their places, named as contact details and not marked with the language of the document. They can be marked as required passages, the name too |
| Saved packet: the CV and the letters saved separately | The same lines |

- A block with an unknown member, an unknown version, no value, or a value which the rules above would not have written is refused: the page treats the record as one which it cannot confirm and shows nothing from it.
- A document without the block looks and behaves as before.
- A change of the block between an earlier saved Word file and the current draft shows as a change of the contact lines.
- When a saved record holds something which only a later version reads, the page which asked says: **A newer version of Kareero saved this, so update Kareero to open it.** Nothing is changed and typed words stay. This also holds when a saved CV draft is refreshed, when a save of it is checked and when earlier letters are read for their wording. A personal letter which is on screen is taken off it first. In a list of saved documents such a record is one held row with [history's own words](../../inspect-saved-campaign-cv/contracts/saved-cv-inspection.md), and the other rows stay readable.
- The preview sheet of a CV draws the job title of the Plain layout as the smaller heading when the CV holds the block, and puts the contact lines on the same side as its other lines, each read in its own direction.
- The [two-column pages](../../compose-graphical-cv-variant/contracts/save-two-column-cv.md#name-and-contact-details) list the same lines. A Plain file and a two-column file of one revision match only with the same contact lines.

### A saved CV draft whose details a request set

The pages of a saved CV draft read a revision with `contactDetailsFrom` and a recorded `use_details` request [below](#new-details-in-a-cv-which-was-already-edited) under the same rules as the native side: the draft opens, its saves are listed, it is reordered, reworded and laid out, and History returns to its editor. A record which breaks those rules is refused.

- A save of this kind is named as a change of contact details, never as an order: also while it is checked, when its evidence cannot be confirmed and, once saved, in the list of CV saves and in History.
- It is never offered again as a reorder. While the CV still is at its parent, it can be checked and continued.
- Once the CV was saved again after its parent, it can no longer be saved. It holds no other change back, whether or not it can be checked. Checking it says so and shows the current CV, and when the check itself cannot be completed, says that.

## New details in a CV which was already edited

The person can give an edited CV the new details, or none, and keep its order, wording and left-out sections. The request is an order request of the [saved draft](../../005-reorder-campaign-cv-sections/spec.md) with the intent `use_details`:

```json
{"kind":"use_details","contactDetails":{"version":"1","name":"…","lines":[]}}
```

`contactDetails` is the exact new block, or an explicit `null` for none, and may not be left out. The order must equal the parent's.

- It is compared with the saved details only when it is staged: with their block, or with `null` when nothing is saved. A different block is refused as `contact_details_changed`, and unreadable details as `contact_details_unreadable`; neither records anything. A later change cannot leave an admitted request stuck.
- A block which does not fit the record is refused at staging as `too_long_with_contact_details`.
- The new revision takes the request ID as its own and records it as `contactDetailsFrom`, which later revisions inherit. A request for the block which the parent already holds adds no revision.
- A revision without `contactDetailsFrom` holds the block of the original review. One with it holds exactly the block of that committed request in the same draft. A revision keeps the `contactDetailsFrom` of the revision before it unless its own request set the block. Anything else is refused as unreadable.

A letter is prepared again from a new original.

A saved CV draft offers **Use my new contact details** when the saved details give another block than its current revision holds, also when they give none. The button is held back while the draft has an unsaved or unconfirmed change, so the order it sends is the one of the current revision. When Kareero refuses the request as `contact_details_changed`, `contact_details_unreadable` or `too_long_with_contact_details`, nothing was recorded and the page says what happened and that the CV was not changed.

## What the person reads

Where a CV or letter is reviewed, in the saved CV draft and in the letter editor, and under each file [of a packet](packet-document-identity.md#say-what-kareero-knows-about-the-files-of-a-packet), which leaves out the sentence about the name and says its own way forward:

| Situation | Words | Way forward |
|---|---|---|
| No block | Kareero did not add your name or contact details to this document. | **Add contact details** |
| No name | Kareero did not add your name to this document. | **Add contact details** |
| No email and no phone | Kareero did not add an email or phone to this document. | **Add contact details** |
| The saved details give another block | Your contact details changed after this document was prepared. | Prepare the document again, or for a saved CV draft **Use my new contact details** |
| A line of the text is exactly the name of the block | Your name is also in the text, so it appears twice. | Change the text |
| Imported file | Kareero does not check what this file contains. | none, said on [the packet page](packet-document-identity.md#say-what-kareero-knows-about-the-files-of-a-packet) and where files go out |
| The saved details cannot be read | Kareero could not read your contact details. | **Open Career profile** |

- The words say what Kareero did, because a name may already stand in the person's own text. The first row stands alone. The next two can stand together.
- The first three rows and the name in the text come from the document itself. The two rows about the saved details appear once they are read. When the desktop gives no answer, neither is said.
- A line of the text is a line of one of its paragraphs, or of a personal letter's body, without the white space at its ends.
- In an editable letter the text is what the editor shows: the retained lines and the words in the Opening, Motivation and Closing fields, where an Opening or Closing of a personal letter replaces its original greeting or sign-off. The sentence about the name stands above the save button and follows the fields with every change and after every save, so that nothing above the field being typed in moves.
- A saved CV draft may already hold the saved details while the page of document preparation shows an earlier review of it. It then says **The saved CV draft already holds them.** and names no button. While it has not read the draft, or the last reading failed, it says to open the saved CV draft to see which details it holds. The words follow the draft as it is read again after a return from its editor, also after its file was saved there.
- The saved details are read again every time these words are drawn, also on every return to the page, and after every save of the details in this window.
- **Add contact details** and **Open Career profile** open the page of details over the document. Its way back is **Back to the document**. When **Discard changes** drops typed words there, or follows a save which could not be confirmed, the page of the document says so right after the return, as Career profile would, and announces it: **Your unsaved changes to the contact details were discarded.**, or that the last save may still have taken effect and where to see what is saved. The person returns to the same review, typed and chosen things stay, the saved details are read again and the focus returns to what these words say. The sentence about dropped words leaves again with the next return from the page of details and with the next save of the details, so it never stands beside details which were saved after it. A page which cannot open it says to add the details in Career profile, under **Name and contact details**.
- An unsaved review with older details can still be saved.

When a preparation is refused, the page says that nothing was prepared:

- Unreadable details: **Kareero could not read your contact details, so nothing was prepared.** It offers **Open Career profile**.
- Too long: **This document is too long with your contact details, so nothing was prepared.** It says to choose fewer or shorter facts or a shorter passage, or to shorten the contact details in Career profile, and to prepare it again.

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

The details never enter a request to a model, a search or a provider which Kareero writes. Besides Career profile, the preparation of a document and the request for new details in a saved CV draft read the file, and the pages read it to say what changed. A test saves unusual marker text, captures the requests of an Agent turn, a role proposal, an online search, a model assessment and a local letter, and finds no marker. The addresses of job listings and of reply searches are built from reviewed addresses and IDs alone and have no such test.

A document which the person sends, for example as an attachment by Gmail or in a browser form, does carry the details. That is the document and not a request which Kareero writes.

## Older versions

The details file is ignored by earlier versions. A document which holds the block cannot be read by an earlier version, which leaves the record unchanged; returning to the newer version makes it readable again. The same holds for a draft whose contact details a request changed, also to none. In the document history such a record is one held row, and the other rows stay readable.

## Verification of what is built

| Behavior | Check |
|---|---|
| Save, change and clear every field, and find them again in a new process | Native store tests |
| A value without a visible character is absent | Native store and page tests |
| A full disk, a missing permission and something in a file's place are told apart, and each refusal says what to do | Native store tests, the full disk by its system error codes, and page tests |
| Discard changes drops what was typed, returns to Career profile and places the focus | Page tests |
| After a save which answers after the deadline, discarding asks first and claims nothing about what is saved, and the sentence about discarding does not outlive the next visit | Page tests with Career profile and a late save |
| Leaving through Today, Settings or Back keeps what was typed, without a question | Test through the application |
| Reading creates no file or folder | Native store test on an empty and on a missing folder |
| A stop during a save leaves the old or the new details | Native test which kills a second process during a save |
| Two processes from the same revision: one wins, the other is told | Native test with a second process |
| A damaged or newer file is unreadable and can be replaced | Native store tests and page tests |
| Limits and refused characters | Native and page tests with invented values in several scripts |
| Typed text stays after leaving, a refusal, a lost reply and a change elsewhere | Page tests |
| Both commands are granted to the main window and nothing else is changed | Renderer command permission test |
| Word files without details keep their bytes | Native test against files kept in the repository |
| Word files with details keep their bytes | Native test against files kept in the repository |
| The two-column header holds these lines, in this order and on this side | Native test which names the paragraphs and marks by themselves, without the function which the writer and the reader share |
| A two-column document which stands on the right runs its columns from right to left, and no other does | Native test of the section setting, the reader's refusal of a file which differs in it, and a person who looks at rendered pages |
| One side for the whole document, decided by the job title and text, also when Latin names inside right-to-left lines outnumber the other letters | Native writer and reader tests with mixed scripts |
| A line reads from right to left by its first strong letter or by most of its strong letters, and only letters count | Native writer and reader tests with mixed scripts |
| Name, details, job title and text are written once each and read back as typed, in several scripts and at the longest lengths | Native writer and reader tests with invented values |
| Markup outside the two forms is refused | Native reader tests which change one thing at a time |
| Stores written before the block keep their records, bytes, digests and text | Native test which reads stores of invented CVs and letters kept in the repository |
| A CV with a block is reviewed, reopened, saved, reordered, reworded, shortened and restored, saved as a file, added to a packet and claimed, and each revision keeps the block | Native journey tests with invented details |
| An ordinary letter with a block is reviewed, reopened and saved | Native test |
| A later block version is its own error, and a changed or empty block is refused | Native store and decoding tests |
| A two-column CV with a block starts with the name and details in all three widths, with and without photo and narrative, is saved and reads back exactly, and keeps the photo and the column break on the same lines | Native test with invented details and a drawn test image |
| A saved two-column record whose file does not hold exactly its header and marks is refused although its digests, record and source agree | Native test which keeps such records beside a CV with details |
| A saved two-column record with a later block version has its own error | Native test which alters a kept store |
| A saved personal letter whose record holds a later block version has its own error | Native test which alters a kept store |
| A personal letter which fits its limits only without its details is refused with its own reason, at the check and at preparation, and nothing is kept | Native test with an invented applicant, page test for the words |
| An edited letter with a block survives a stop inside the claim, after the reservation, before and after the import | Native test which stops a second process |
| A personal edited letter with a block opens through the packet's reader of saved letters | Native test with an invented applicant |
| An edited letter and a personal letter with a block end with the name and details once, and are saved, checked, finished and reopened | Native tests with invented details, the personal letter with an invented applicant |
| Letter claims and personal letters saved before the block keep their records, bytes and digests | Native tests which read stores of invented letters kept in the repository |
| An edited CV takes new details, or none, and keeps order, wording, left-out sections and its earlier revision and file; the next edits keep them; a repeated request adds no revision; details which change after staging leave nothing pending | Native journey tests with invented details |
| A revision whose block has no recorded request is refused, and each rebuild uses the block of the revision rather than of the original review | Native tests with a revision whose block differs from the original's |
| The request which set the details is committed and records exactly that revision; a request takes no used ID; a later block version in a request has its own error; details too long for a CV with a left-out section are refused | Native tests which alter one record at a time |
| A reordered CV opens although its original cannot be read, and a block which disagrees with a readable original is refused | Native test which damages the original's record and its Word bytes |
| The rows read for each revision stay a fixed number also after requests for new details | Native test which counts the reads of long histories |
| A request which can no longer be saved does not hold back the two-column layout, and one which can still be saved does | Native tests with an overtaken order and wording request |
| A pending order request stays checkable after the details changed | Native test |
| A block which does not fit the record is refused before anything is recorded | Native test with a CV just below the record limit |
| Each page reader accepts a draft with a block, lists the lines in order and shows them in place | Page tests with invented details |
| A malformed or later block is refused, and a document without one looks as before | Page tests which change one thing at a time |
| The two-column preview, review, saved file, history detail and comparison require the block of their revision and list it first | Page tests with invented details which change one thing at a time |
| The pages accept what the native commands answer about a CV whose details a request set or cleared: draft, saves, preview, two-column review and return from History | Page tests with replies kept in the repository; a native test compares their members and values, apart from new identifiers, with what the commands answer today |
| A change of contact details which is pending, can be continued or can no longer be saved is named as such and holds no other change back | Page tests |
| A record with a later block version is one held row in history which says so, for a CV, a letter, a personal letter and a two-column CV | Native tests which alter a kept store |
| A new CV, letter and personal letter carry the saved details once and as typed; none or cleared details give the same bytes as before; unreadable or too long details record nothing; a repeated request answers without reading them | Native tests with invented details |
| The pages say what Kareero did not add, what changed and when the name appears twice, open the page of details and return, and say a refusal | Page tests with invented details |
| The sentence about the name in the letter editor follows typed and saved words in both directions | Page tests |
| A preparation page names no button for a draft which already holds the saved details, also on the return from its editor after a file save; the words read the saved details again on return and after a save; discarding over a document says what was dropped, and the sentence does not outlive a later save or return | Page tests |
| A save over a document reaches its words, dropped words are shown and announced there, and a preparation which the desktop refuses for unreadable details says so | Page tests through the whole application and through the desktop adapter |
| A saved CV draft takes new details with one press, and a refusal says that the CV was not changed | Page tests |
| The requests of an Agent turn, a role proposal, an online search, a model assessment and a local letter hold no marker text saved as details, and the check fails when the details are added to a captured request | Native tests which capture each request |
| An earlier version reads a record with the block or with a request for new details as one held row and changes nothing | Native test which forgets the names of the new fields |
| The pages of CVs, letters, packets, document history and saved files say the sentence above when a read, a save or a check answers `later_version` | Page tests |
| Nothing is cut and no line is on the wrong side | A person looks at rendered pages, and at the same files in Word |
