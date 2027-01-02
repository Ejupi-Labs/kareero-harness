# Settle a send which left no trace

A send can end without an answer: the browser closes, the helper is stopped inside its save, or the helper is missing. The desktop may then have no record of the send at all. **Check review status** must still end the doubt. It must never call a listing "not saved" which can arrive later, and it must never let the same send be saved twice.

This rule holds for both observation versions. It changes no message, table, inbox version or protocol version. It is the helper's half of the recovery; the extension's own specification states what its page shows and offers after each answer.

Below, a **Check** is a STATUS message, an **attempt** is one operation of one browser with its digest, and **settled** means that the helper has answered "saved", or has recorded that a late copy is refused.

## A Check records before it answers

A Check of an attempt which the inbox does not know, or which it knows as not saved and outside its 24 hours, first records the attempt as not saved, with its 24 hours starting now. It does this when there is no inbox yet, and beside the empty file of a stopped first save, by creating or filling the inbox. The answer is given only after that record has committed. A Check whose record cannot be committed answers `UNAVAILABLE` and claims nothing.

A record inside its 24 hours keeps its time. The time of a saved attempt never changes.

The desktop's own reads (the Browser inbox, the listings of a goal and the linking of one) create nothing.

## Answer for each state

| State of the attempt when it is checked | Answer to the Check | What the browser may then do |
| --- | --- | --- |
| Saved and still waiting, at any age | `RECORDED_FOR_THIS_SEND`, slot `MATCHING_CURRENT` | Review the Browser inbox, then check again |
| Saved and linked to a goal, at any age, also when the clock now stands before the save | `RECORDED_FOR_THIS_SEND` with the original receipt, slot `EMPTY` or `OTHER` | Send another listing when the slot is empty |
| Not saved or not known, no listing waiting | `VERIFIED_EMPTY_NOT_COMMITTED` with a new retry number, slot `EMPTY` | Retry this send within the extension's 24 hours, or send another listing |
| Not saved or not known, a listing with other content waiting, or one of another browser | `OCCUPIED_DIFFERENT`, slot `OTHER` | Link that listing, check again, then send |
| Not saved or not known, a listing with the same content from the same browser waiting | `IDENTICAL_ALREADY_WAITING`, slot `OTHER` | Link that listing, check again, then send |
| A save or another Check is holding the inbox | `UNAVAILABLE`, slot `UNKNOWN` (a save less than 24 hours old which the helper can still read may be answered `RECORDED_FOR_THIS_SEND`, slot `UNKNOWN`) | Check again |
| The inbox cannot be read or written, or is not Kareero's | `UNAVAILABLE` | Check again |
| A known attempt asked about with another digest, or a STATUS exchange number used twice | `UNAVAILABLE` | Check again. The extension does neither |

The "not known" rows cover a send which never reached the helper, one stopped inside a save (SQLite rolls its leftover back first), one the helper refused as malformed, and one whose record was removed with Kareero's data. In the last case the extension may still hold a receipt. The answer carries none, and it does not contradict that the send reached Kareero earlier.

A question from another browser about the same operation number is a different attempt. It is recorded for that browser and answered without a receipt.

## What the 24 hours mean

A late SUBMIT is refused because it has no current grant, at any age. The 24 hours only end the use of a grant. The helper counts them from the first record, or from the Check which found an unsaved record outside them: too old, or dated after the present time. The extension counts them from the person's approval and offers Retry only inside them. So an attempt older than 24 hours gets no Retry on the page, although its answer carries a retry number.

A SUBMIT of a recorded attempt which is refused for its age [writes nothing](lever-posting.md#receipt-and-compatibility). The next Check starts the 24 hours again, so a clock which was corrected does not refuse the following Retry.

## Why the late SUBMIT cannot arrive after "not saved"

Every path to a saved listing ends in one immediate transaction on the inbox, which reads the record of the operation first. SQLite lets one such transaction run at a time. So a SUBMIT and a Check of one attempt always have an order, whatever the processes do around them.

| Order | Result |
| --- | --- |
| The SUBMIT commits, then the Check | The Check finds the receipt and answers "saved" |
| The Check commits, then the SUBMIT | The SUBMIT finds the record without a receipt. It needs the current grant, and its number was made before the grant existed. It is refused and writes nothing |
| The SUBMIT holds the file | The Check waits briefly, then answers that it cannot tell |
| The Check holds the file | The SUBMIT waits, then runs after the Check and is refused, or answers "busy" and saves nothing |
| The Check fails at its own commit | It answers `UNAVAILABLE`. Nothing is claimed without a durable record |

- **A copy of the SUBMIT** changes nothing: after a commit it gets the same receipt while the listing still waits or within the send's 24 hours, and `UNAVAILABLE` otherwise, and after a Check it is refused. It is never saved twice.
- **A late Retry** is the same case. A Check replaces the grant or, with a listing waiting, removes it. The earlier Retry carries a number which is no longer current.
- **A late Check** can only replace a grant. The next Retry is then refused, and one more Check settles it.
- **No inbox yet.** A SUBMIT and a Check may both create it. The file is published by a rename which does not replace, or filled under SQLite's lock. The one which loses finds it and opens it. The SUBMIT still has to pass the deciding transaction, also when it was suspended before its new file had its name.
- **A journal on the disk** belongs either to a living writer, which holds the lock, so the Check claims nothing, or to a dead one. A Check opens for writing, so SQLite rolls the journal back before the Check reads. The dead SUBMIT cannot come back.
- **An earlier helper** running beside this one already refuses a recorded attempt without its current grant, so the record of a Check stops it too.
- **In the browser** a new send stores its own record in place of the old one before anything is sent, and forgets the old grant. The listing read again has a new reading time, so a new digest and operation, and it is sent only on the person's click.

**The limit of this argument.** Whoever deletes or restores the inbox file removes the records with it. If a helper was stalled during that moment, its SUBMIT could still be saved into the new file. This needs both a removed file and a stalled helper at once. Neither Kareero nor removing the browser pairing deletes the file.

## Earlier and later versions

The protocol version stays 1, and the helper sends only answers which every extension of protocol version 1 reads. An extension with this helper is never answered untruly and never saves a second copy. A helper from before this rule answers `UNAVAILABLE` for an attempt which it does not know, or which it knows as not saved and older than 24 hours.

The paired helper is a copy in Kareero's data folder, on Linux only. After an install or a rollback, the installer [gives a paired browser the helper of the active release](../../firefox-listing-recovery/contracts/paired-witness.md#on-linux-the-receiver-follows-the-active-release), so an update to a release with this rule brings it to the browser. If the installer cannot do that, it says why and how to pair the browser again; until then the browser does not use the helper of that release.

## Records kept

Only a person's click on Check sends a STATUS. Each one adds at most one operation and two exchange records. No record is removed: an operation record must stay while its SUBMIT could still be running, and removing one would also lose its receipt.
