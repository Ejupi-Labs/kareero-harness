# Open the documents which earlier versions saved

Tests which upgrade saved documents needed files that no program here writes, so nothing started them. Other ignored and skipping tests had no record of why they do not run.

## Behavior

- A CV, a cover letter, a packet and a career history saved by an earlier version open with today's code. The words are the same, the stored document files are the same bytes, and reading changes no store.
- The first new edit that changes how a store is laid out keeps every row of every earlier table.
- The saved files used to check this are made by the code of the earlier version, hold invented people only and are small. A README beside them says from which public commit and with which command each was made.
- The store of reviewed materials has had layouts 1 to 7, and today's is 7. The saved files hold layout 1 (a reviewed CV, letter and packet) and layout 5 (an edited CV and letter). No saved file holds layout 2, 3, 4 or 6. For every earlier layout, a test makes an empty store from today's table definitions, puts one invented row in every table, upgrades it and compares every row. That shows that an upgrade keeps rows, not that today's code reads what an earlier version wrote in those layouts.
- Every ignored test and every test which returns early for lack of something is either run by the hosted checks or listed with the reason and how to run it. A test started only by another test counts as run when that test is. A test which only names itself, or which only tests that do not run start, is started by nothing. A test written by a macro is listed under the macro's name, unless it is ignored for lack of an isolated account: the list of account cases holds those.
- Skipped script and interface tests are listed in the same way, whether they stand in `tests`, in `tools`, in the test folder of a crate or beside the interface sources.
- A test is deleted only when the data it needs can no longer be made. The change which deletes it says what it proved and what proves it now.
- A test which compares against recorded request bodies or recorded answers runs in a plain test run, from committed files.
- Product behavior does not change.

## Acceptance and verification

| Criterion | Verification |
| --- | --- |
| Earlier documents open with the same words and bytes. | The library tests for earlier documents, on Linux and Windows in the hosted checks. The edited CV is left out on Windows, see below. |
| A broken upgrade step is noticed. | In a scratch copy, make one step delete the rows of one table and run those tests and the tests of the store's layouts. |
| A changed byte of a recorded request body is noticed. | Change a byte and run its test without any setting. |
| An ignored or skipping test which nothing names fails the guard. | Add one to a copy and run `python3 tests/check_every_test_is_run.py`. Try also a test which names itself, an ignored test written by a macro, `it.concurrent.skip`, `{ skip: true }`, a second `it.skipIf` in one file and a step of a workflow which is commented out. |
| A listed test which no longer exists or no longer needs listing fails the guard. | Change the list in a copy and run the guard. |
| The longest hosted job does not grow. | Tests which need their own build run in a job of their own. Compare the hosted durations. |

## Limits

The guard reads the text of the sources and does not parse them. It sees the ignore attribute, an early return written as `else { return` or after `env::var`, `is_none()`, `_supported()` or `geteuid()` in an `if`, and the skip calls and skip options of the interface and script tests. It does not see:

- a test which returns at once, after `if cfg!(..)`, when a file is missing or on `Err(_)`;
- a test whose checks all stand inside `if let Some(..)`, so that it passes when there is nothing;
- a helper which returns before it calls the check;
- a Python or TypeScript test which returns early;
- a test which is left out by a build condition for another system.

It takes a quoted test name in a running test, or in a function which a running test uses, as that test being started, whatever the text is used for.

A CV whose wording was edited is read only after the app has made its Word file again and found every byte the same. The Word file names the kind of system which wrote it, Windows or another, so the saved edited CV used here, made on Linux, cannot be opened on Windows. Nothing here checks an edited CV which an earlier version saved on Windows.
