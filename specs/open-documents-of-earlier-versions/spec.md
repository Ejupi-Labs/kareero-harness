# Open the documents which earlier versions saved

Tests which upgrade saved documents needed files that no program here writes, so nothing started them. Other ignored and skipping tests had no record of why they do not run.

## Behavior

- A CV, a cover letter, a packet and a career history saved by an earlier version open with today's code. The words are the same, the stored document files are the same bytes, and reading changes no store.
- The first new edit that changes how a store is laid out keeps every earlier record.
- The saved files used to check this are made by the code of the earlier version, hold invented people only and are small. A README beside them says from which public commit and with which command each was made.
- Every ignored test and every test which returns early for lack of something is either run by the hosted checks or listed with the reason and how to run it. A test started only by another test counts as run when that test is.
- A test is deleted only when the data it needs can no longer be made. The change which deletes it says what it proved and what proves it now.
- A test which compares against recorded request bodies or recorded answers runs in a plain test run, from committed files.
- Product behavior does not change.

## Acceptance and verification

| Criterion | Verification |
| --- | --- |
| Earlier documents open with the same words and bytes. | The library tests for earlier documents, on Linux and Windows in the hosted checks. The edited CV is left out on Windows, see below. |
| A broken upgrade step is noticed. | Break one step in a scratch copy and run those tests. |
| A changed byte of a recorded request body is noticed. | Change a byte and run its test without any setting. |
| An ignored or skipping test which nothing names fails the guard. | Add one to a copy and run `python3 tests/check_every_test_is_run.py`. |
| A listed test which no longer exists or no longer needs listing fails the guard. | Change the list in a copy and run the guard. |
| The longest hosted job does not grow. | Tests which need their own build run in a job of their own. Compare the hosted durations. |

## Limits

The guard reads the text of the sources. It sees the ignore attribute, an early return from a test when a setting or fixture is missing, and the skip calls of the interface and script tests. It does not see a test which is left out by a build condition for another system.

A CV whose wording was edited is read only after the app has made its Word file again and found every byte the same. The Word file names the kind of system which wrote it, Windows or another, so the saved edited CV used here, made on Linux, cannot be opened on Windows. Nothing here checks an edited CV which an earlier version saved on Windows.
