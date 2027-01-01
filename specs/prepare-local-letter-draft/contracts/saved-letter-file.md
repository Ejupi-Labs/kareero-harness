# Keep a saved letter file usable after a restart

A letter file claim records the physical identity of the Materials and Documents stores. A restart can change their device numbers, or on Windows the volume serial number, without changing the files.

The claim is compared with today's stores by [recognizing a recorded file or folder](../../enroll-applicant-profile/contracts/recorded-object-identity.md): the inode, or file index on Windows, must match and the device number is ignored. The stored claim and its binding digest are not rewritten. A reservation made before a restart and an execution recorded after it may carry different device numbers.

## Acceptance and verification

Tests change only the device numbers in a recorded claim and recompute its digest.

1. A saved file keeps its status, and an unfinished save, before or after the import, can finish with the original request and exactly one file version.
2. A copied or replaced Materials or Documents store, another profile's copy, another inode, a changed token and a changed content digest stay refused.

A restored or moved profile has new inodes and stays refused.

## Contact details in a saved letter

A letter can hold the person's [contact details](../../career-campaign-documents/contracts/contact-details-on-documents.md). Nothing prepares one yet.

- An edited letter takes the block of its original, and a personal letter the block of its frozen source draft. Changing the saved details afterwards changes neither: the person prepares a new letter.
- The Word file of such a letter is the letter as it is and then, after the closing, the name, email, phone, place and each free line, once each. A letter without the block is written as before, byte for byte.
- The reviewed contents of an edited letter hold the block in `contactDetails`, which is absent without one. The review digest covers it, so saving, checking, finishing and reopening a file all rebuild the file with the same block and refuse another.
- A personal letter's record, review digest and file cover the block. The block is not among the inputs of its preparation: it does not reach the writing step, and the same intent prepares the same words with or without it.
- A personal letter is kept in a record of limited size which repeats the chosen text. One which fits only without its contact details is refused before anything is prepared, both when the person checks the direction and when they prepare. The reason is its own, `too_long_with_contact_details`, and the page says that the letter is too long with the contact details, that nothing was prepared, and that the person can choose fewer or shorter facts, a shorter passage or shorter contact details. A letter which is too long even without them keeps the earlier reason.
- Claims and personal letters saved earlier keep their records, digests and bytes.

Acceptance: native tests with invented details save, check, finish and reopen both kinds of letter, and read a personal letter and its edited file saved before letters could hold the block.

## Kareero does not send a personal letter

A letter prepared from a saved writing direction is verified with the applicant who wrote it. Email delivery, delegated sending and the application companion do not have that verification, so they refuse a packet which contains such a letter. This includes a Word file saved from a personal edit of it. A file saved from an edit of any other letter is not personal and gets no notice saying so, but Kareero cannot send it either: packet preparation and the sending claim accept a generated letter only as its reviewed original. Nothing is sent, placed or recorded as an application.

Say so before the person relies on it: where the letter is reviewed for saving, and on the packet screen beside the file when choosing documents and beside the member of a listed packet. The notice says that Kareero cannot send the letter and that, if they have not applied for the job yet, the person can copy its wording into their own email or the employer's website, or that they can prepare a packet without it.

A later refusal carries the code `personal_letter_not_delivered` and the letter's file version. The screen names the file and version and repeats what to do instead. Every other letter, and a packet without a personal letter, behaves as before.

## Where saved letters are read back

The letters saved separately for a packet, and Document review history, name a personal letter as personal and keep the same notice beside it, both in the list and once it is opened. A personal letter is read only after its applicant has been checked. Without that check the packet reader leaves it out and says that the list may be incomplete, and History names it without showing its wording. It is never shown as an ordinary letter.

A Materials store keeps every letter readable in each layout which later work can leave: the first review, a CV draft, a saved CV paragraph, a saved letter edit, both kinds of edit, a saved letter file, a two-column CV review and a CV photo choice.
