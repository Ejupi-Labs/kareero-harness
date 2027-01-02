# Open the documents which earlier versions saved

Tests which upgrade saved documents needed files that no program here writes, so nothing started them. Other ignored and skipping tests had no record of why they do not run.

## Behavior

- A CV, a cover letter, a packet and a career history saved by an earlier version open with today's code. The words are the same, the stored document files are the same bytes, and reading changes no store.
- The first new edit that changes how a store is laid out keeps every row of every earlier table.
- The saved files used to check this are made by the code of the earlier version, hold invented people only and are small. A README beside them says from which public commit and with which command each was made.
- The store of reviewed materials has had layouts 1 to 7, and today's is 7. The saved files hold layout 1 (a reviewed CV, letter and packet), layout 2 (a CV whose order of confirmed facts was saved) and layout 5 (an edited CV and letter). No saved file holds layout 3, 4 or 6. For every earlier layout, a test makes an empty store from today's table definitions, puts one invented row in every table, upgrades it and compares every row. That shows that an upgrade keeps rows, not that today's code reads what an earlier version wrote in those layouts.
- Every ignored test and every test which returns early for lack of something is either run by the hosted checks or listed with the reason and how to run it. A test started only by another test counts as run when that test is. A test which only names itself, or which only tests that do not run start, is started by nothing. A test name kept in a constant starts the test only where a running function other than that test uses the constant. The constant is followed by its module as well as its name, so a constant of the same name elsewhere is another one. It is followed to a use written as `super::NAME` or `Self::NAME` and through a `use` which lists it, also from a module below a private constant. Where the parent declares no constant of that name, `super::NAME` also means the one which the parent's file takes in with `use`, whether that is the file of the use or another one. A quoted name which stands outside every function and outside a constant starts nothing. A name written with its module path starts only the test of that module. A module path which the code supplies right before the name when it runs, as in `format!("{module}::name")`, is unknown, so the name counts for every test of that name. A test written by a macro is listed under the macro's name, unless it is ignored for lack of an isolated account: the list of account cases holds those.
- Following an instruction on the list selects the test which it names: a name is given without `--exact`, and a test of a crate with its package. The five installed draft tests are the exception: they refuse other arguments, so each is given with its full module path and `--exact`.
- The tests of the packet which an application history reads run in the Linux checks. Each makes its own store of invented data with today's code and runs alone in its own process, because the lock on the packet store belongs to the whole test program and a history never waits for it. They need no file from elsewhere. They show how today's code reads what today's code writes, not what an earlier version wrote.
- Skipped script and interface tests are listed in the same way, whether they stand in `tests`, in `tools`, in the test folder of a crate or beside the interface sources.
- A test is deleted only when the data it needs can no longer be made. The change which deletes it says what it proved and what proves it now.
- A test which compares against recorded request bodies or recorded answers runs in a plain test run, from committed files.
- Product behavior does not change.

## Acceptance and verification

| Criterion | Verification |
| --- | --- |
| Earlier documents open with the same words and bytes. | The library tests for earlier documents, on Linux and Windows in the hosted checks. |
| The CV order saved in layout 2 opens with the same words, its Word file is the same bytes and an upgrade keeps every row. | The library test for earlier documents of that layout. |
| The packet tests of an application history need nothing which the repository cannot make. | They are not ignored and pass in the hosted Linux checks. |
| A broken upgrade step is noticed. | In a scratch copy, make one step delete the rows of one table and run those tests and the tests of the store's layouts. |
| A changed byte of a recorded request body is noticed. | Change a byte and run its test without any setting. |
| An ignored or skipping test which nothing names fails the guard. | Add one to a copy and run `python3 tests/check_every_test_is_run.py`. Try also a test which names itself, an ignored test written by a macro, `it.concurrent.skip`, `{ skip: true }`, a second `it.skipIf` in one file and a step of a workflow which is commented out. |
| A test named only through a constant which it alone reads, or through the same function name in another module, fails the guard. So do a return after `geteuid()` written with an inner brace, a message printed before a return, `context.skip()`, `{ todo: true }`, `it.only` and a job switched off with `if: false`. | Add each alone to a copy and run the guard. |
| A test named through a constant whose only use is of a same-named constant of another file or module, or named only outside every function, fails the guard. So do a setting read into a name with a written type, a message with a lone bracket before a return, `suite.skip`, `({ skip }) =>`, a bare `@unittest.skip` and a job switched off as `'false'` or with a remark. `{ skip: false }` does not. | Add each alone to a copy and run the guard. |
| An instruction on the list selects its test. | For one test of each group, list the tests which the instruction selects. |
| A test whose name a running test or helper puts after a module path supplied by the code counts as started, also from another file. So does a test named through a constant used as `super::NAME` or `Self::NAME`, brought in by `use super::{..}`, or taken in with `use` by the parent's file, the same or another one, and written as `super::NAME`. | Add each alone to a copy and run the guard. Run it also over sources in which tests of two files start their children through one helper of a third file. |
| A return after a printed message which is continued on the next line fails the guard. | Add it to a copy and run the guard. |
| A listed test which no longer exists or no longer needs listing fails the guard. | Change the list in a copy and run the guard. |
| The longest hosted job does not grow. | Tests which need their own build run in a job of their own. Compare the hosted durations. |

## Limits

The guard reads the text of the sources and does not parse them. It sees the ignore attribute; an early return written as `else { return` or after `env::var`, `is_none()`, `_supported()` or `geteuid()` in an `if`, also with a printed message before the return; a setting read into a name and then tested with `is_err()` or `is_none()`; and the skip, todo and only calls and options of the interface and script tests. It does not see:

- a test which returns at once, after `if cfg!(..)`, when a file is missing or on `Err(_)`;
- a test whose checks all stand inside `if let Some(..)`, so that it passes when there is nothing;
- a helper which returns before it calls the check;
- a return after any other call or condition, or after a statement other than a printed message;
- a return after a printed message which holds `//`, as an address does, or which prints the character `'"'`;
- a Python or TypeScript test which returns early, or which is skipped through a name given to a skip call (`const maybe = it.skip`);
- a test which is left out by a build condition for another system;
- a step switched off with `if:`, or a job switched off by any condition other than a plain `false`;
- a test written by a macro which adds an ignore attribute given to the macro;
- a skip through the context of an interface test in any form but `context.skip(..)`, `ctx.skip(..)`, `t.skip(..)`, their `todo` and `({ skip }) =>`, so not a context with another name, `({ skip }: TestContext) =>` or `function ({ skip })`;
- a skip option written after a nested brace.

Two tests of one name in two modules of one file are listed as one, and starting either counts for both.

A constant is not followed through a new name given with `use .. as` or through a re-export, and a private constant is not followed into another file which takes it in with `use super::*`. A test started only that way is reported although it runs. A constant of a type which is used by the type's name, as `Type::NAME`, is not followed either. Three uses count which should not: a third module of the same file which imports the other constant of that name, the constant's name written only inside a quoted text, and `Self::NAME` in one of two `impl` blocks of one module which each hold a constant of that name, which counts for both. A function is known by its name, so a helper which nothing calls counts as used when its own file does not call it and another file calls a function of that name. A helper which an ignored test of its own file calls counts as unused, although a running test of another file calls it too, so a test which it starts is reported.

A module path supplied by code is recognised only where no written part stands before the braces. In a helper of another file, `format!("crate::{module}::name")` and `format!("top::{module}::name")` are reported, because the written part is compared as if it stood right before the name. So is a path joined without braces, as `module.to_owned() + "::name"` or `[module, "::name"].concat()`.

A test which only another test starts, and which runs that way, is never put on the list: when the guard reports one, its name is written where the guard follows it. A test which nothing starts is listed with the reason, also when it is skipped or ignored on only some systems and a hosted job runs it with its suite on others. The guard's report says both, in this order.

It takes a quoted test name in a running test, in a function which a running test uses, or in a workflow or a script which chooses tests, as that test being started, whatever the text is used for. A name written without any module path means a test of the same file in the sources, and any test of that name in a workflow or such a script: an ignored test with the same name as a hosted case counts as run. Module paths are read from `mod` lines and their `path` attributes; a module brought in by a macro or `include!` is taken as a file of its own.

A CV whose wording was edited, and a personal letter, are read only after the app has written their Word file again and found that the saved file [holds the same parts](contracts/check-saved-word-files-by-their-parts.md). The saved files here were made on Linux. Nothing here checks a file which an earlier version saved on Windows.
