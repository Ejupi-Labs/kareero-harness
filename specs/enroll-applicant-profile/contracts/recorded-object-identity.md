# Recognize a recorded file or folder after a restart

Some filesystems, btrfs among them, can give an unchanged file or folder another device number after a restart. A record that stored that number must stay usable. This contract applies to applicant enrollment on Linux, [saved Panta criteria](../../configurable-sources-and-mail/contracts/panta-criteria.md) on Linux, [saved letter files](../../prepare-local-letter-draft/contracts/saved-letter-file.md) on every system and, with its own rule, [browser pairing](../../firefox-listing-recovery/contracts/paired-witness.md#installed-file-identity).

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

A restored or moved profile has new inodes and handles and stays refused. Records without a handle, such as a saved letter file claim, rely on the inode together with their random token and content digest. A filesystem that keeps inode numbers in a snapshot can therefore let a whole-profile snapshot, put in the original's place, read its own claims.

## Applicant enrollment

The account home, application configuration, control directory, original publication, preparation log, registry workspace, main, journal, writing folders and settlement evidence are compared by this rule. The registry's original scope and the frozen applicant intent are recomputed from the recorded witnesses.

## Saved search criteria

Each goal's saved criteria record names the original profile folder. The folder is compared by this rule, so the person can still read, replace and remove the criteria. Reading changes no record. A deliberate change writes a new record with the numbers of that moment.

## Acceptance and verification

Tests run the writer, then read with every device number shifted, through a seam that exists only in test builds.

1. The original applicant is verified on a deliberate Check in a new owner, and an interrupted preparation can be checked and continued. No record changes on Check.
2. The same reads refuse another inode, handle type or handle, a copied or swapped file or folder, another profile's publication, and a changed owner, operation or intent digest.
3. A recorded child witness that is its parent apart from the device number is refused.
4. Saved criteria recorded under another device number are read without a change to the record, then replaced and removed. Another inode in the record and a copy of the profile folder are refused. A saved criteria test changes only the recorded number.
