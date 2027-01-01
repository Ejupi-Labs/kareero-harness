# Recognize a recorded file or folder after a restart

Some filesystems, btrfs among them, can give an unchanged file or folder another device number after a restart. A record that stored that number must stay usable. This contract applies to applicant enrollment on Linux, [saved Panta criteria](../../configurable-sources-and-mail/contracts/panta-criteria.md) on Linux, interrupted goal searches on every system, [assessments of previously verified openings](../../reuse-verified-vacancy-across-goals/spec.md) on Linux, [saved letter files](../../prepare-local-letter-draft/contracts/saved-letter-file.md) on every system, followed companies and the applications recorded about them on Linux and, with its own rule, [browser pairing](../../firefox-listing-recovery/contracts/paired-witness.md#installed-file-identity).

## One comparison with a record

A recorded object and the object found today are the same when everything recorded about them matches except the device number.

- Where the record holds a file handle, the inode, handle type and handle must all match.
- Where it holds no handle, the inode must match.
- On Windows the volume serial number takes the place of the device number and the file index that of the inode.

Ordinary equality stays strict. Checks within one process use it. A check that two objects are different, where one side was recorded, uses the comparison above, so a renumbering cannot make one object pass as two.

## Records are never rewritten

After a match, every digest, database comparison and rebuilt record uses the recorded witness, with its recorded device number. Records keep their stored format, need no action from the person and stay readable by the same rule. Records written before and after a restart may carry different device numbers, so no check requires one number across records.

## Protections that stay

Random identifiers, tokens, content digests, control and settlement digests, owner, mode, link count and path checks are unchanged. A copied, swapped, linked or replaced file or folder, and another profile's record, are still refused wherever another property than the device number told them apart. Enrollment witnesses hold a handle that identifies the btrfs subvolume, so a snapshot copy stays refused.

## Limits

A restored or moved profile has new inodes and handles and stays refused. Saved search criteria are the one setting the person can replace or remove there; the copy is still not accepted as the original. Records without a handle, such as a saved letter file claim, rely on the inode together with their random token and content digest. A filesystem that keeps inode numbers in a snapshot can therefore let a whole-profile snapshot, put in the original's place, read its own claims. For the same reason, a snapshot put in place while a search worker is still running holds an unlocked copy of its lock file, so Check can mark that attempt interrupted in the copy.

## Applicant enrollment

The account home, application configuration, control directory, original publication, preparation log, registry workspace, main, journal, writing folders and settlement evidence are compared by this rule. The registry's original scope and the frozen applicant intent are recomputed from the recorded witnesses.

## Writing storage

The applicant's [writing storage](../../retain-applicant-writing-preferences/contracts/writing-preference-custody.md) is opened under the recorded enrollment folders, and its own record names the record, history, folder, database and journal. All of them are compared by this rule. The storage scope is digested from the recorded witnesses, so saved directions, their history and an interrupted creation stay readable and no record is rewritten. A creation cut short inside its first record line stays refused after a renumbering. So does an interrupted creation where the configuration and data folders are on filesystems with different device numbers.

A writing direction can be saved, changed, withdrawn and checked after a renumbering, and a save which stopped before it can still be finished. A personal letter prepared from a direction is checked against the same recorded store, so it is not tied to the device numbers of the moment. A copy of the database folder or file, of the storage record or of the history, and another applicant's store, stay refused.

## Assessments of previously verified openings

Each saved assessment records the profile folder and the receipt file, and carries a digest of the profile folder. The folder and file are compared by this rule, with birth time and inode still required. The digest is recomputed from the folder recorded in the same receipt, so earlier assessments can be listed and read, and a new one saved beside them, without rewriting any. A copied profile folder, a copied receipt and another applicant's or goal's receipt stay refused.

## Followed companies

The preparation log records the writing folder and the company folder, database and journal. The registry row repeats them, and the scope of the company store is digested from them. They are compared by this rule. The row is matched and the scope recomputed with the recorded numbers, so the person can read their companies, follow another one, set priorities, keep drafts and record what happened to an application without rewriting an earlier frame or row. A copy of the database or journal, a second name for either and another folder stay refused.

## Recorded applications, company notes and exclusions

Applications recorded as sent elsewhere, private company notes and employer exclusions each have an owner record, a spent marker, a database and a journal. The owner record names the record itself, the profile, the writing folders, the database and the journal. All of them are compared by this rule. The recorded application store derives its scope from the recorded numbers, so earlier reports and their changes stay readable and can be corrected, withdrawn and answered. A copy of the record, database or journal, a second name for any of them and a missing marker stay refused.

The protected campaign history, which only test builds create, names its original database without a device number.

## Saved search criteria

Each goal's saved criteria record names the original profile folder. The folder is compared by this rule, so the person can still read, replace and remove the criteria. Reading changes no record. A deliberate change writes a new record with the numbers of that moment. A record naming another folder [came with a copy](../../configurable-sources-and-mail/contracts/panta-criteria.md#a-setting-which-came-with-a-copy): it is not used, and the person can replace or remove it.

## Interrupted goal searches

Each attempt records its store folder and its worker's lock file. If the computer stops during a search, Check compares both by this rule, marks the attempt interrupted and allows Retry and a new search for the goal. The attempt record is not rewritten.

The comparison only finds the lock file. Whether the worker is alive is still decided by taking that lock, and the file must still hold the attempt's generation. A held lock leaves the attempt unresolved.

## Acceptance and verification

Tests run the writer, then read with other device numbers. A seam that exists only in test builds shifts every number, or the test changes only the recorded numbers.

1. The original applicant is verified on a deliberate Check in a new owner, and an interrupted preparation can be checked and continued. No record changes on Check.
2. The same reads refuse another inode, handle type or handle, a copied or swapped file or folder, another profile's publication, and a changed owner, operation or intent digest.
3. A recorded workspace witness that is its control folder apart from the device number is refused.
4. Saved criteria recorded under another device number are read without a change to the record, then replaced and removed. With another inode in the record, or in a copy of the profile folder, the values are not used, and the person can replace or remove them.
5. An attempt recorded under another device number stays unresolved while its worker holds the lock. After the worker is gone it is marked interrupted and Retry is allowed. A copied lock file, another attempt's lock file and a copied store folder are refused.
6. Writing storage set up under other device numbers opens, and a repeated setup opens the same store, without a change to any byte. An interrupted creation from before the renumbering is finished.
7. Saved writing directions are read, changed and withdrawn after a renumbering, and a save stopped at each step is finished. Copied storage and another applicant's storage are refused without a change to any byte.
8. An assessment saved before a renumbering is listed and read, and a new one is saved beside it. A copied profile folder with its receipts and another applicant's receipt are refused.
9. After a renumbering the person's followed companies, drafts and application history are read. Another company is followed, and a note, priorities, a draft and an outcome are saved for it and read again. A copy of the company database or journal and a second name for either are refused.
10. Applications recorded before a renumbering are read, corrected, withdrawn and answered, and read again. A copy of the owner record, database or journal and a second name for any of them are refused.
11. A private company note saved before a renumbering is read and saved again. A copy of its owner record, database or journal and a second name for any of them are refused.
