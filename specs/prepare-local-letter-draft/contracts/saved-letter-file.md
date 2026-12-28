# Keep a saved letter file usable after a restart

A letter file claim records the physical identity of the Materials and Documents stores. A restart can change their device numbers, or on Windows the volume serial number, without changing the files.

The claim is compared with today's stores by [recognizing a recorded file or folder](../../enroll-applicant-profile/contracts/recorded-object-identity.md): the inode, or file index on Windows, must match and the device number is ignored. The stored claim and its binding digest are not rewritten. A reservation made before a restart and an execution recorded after it may carry different device numbers.

## Acceptance and verification

Tests change only the device numbers in a recorded claim and recompute its digest.

1. A saved file keeps its status, and an unfinished save, before or after the import, can finish with the original request and exactly one file version.
2. A copied or replaced Materials or Documents store, another profile's copy, another inode, a changed token and a changed content digest stay refused.

A restored or moved profile has new inodes and stays refused.
