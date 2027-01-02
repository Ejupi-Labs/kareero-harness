# Divide the Windows checks over jobs

The Windows job of the Checks workflow ran everything one after another and took 54 minutes, longer than any other job, so every pull request waited for it. In that run the interface tests took 10 minutes, the clippy lint of the workspace 4 and `cargo test` of the workspace 33: 7 to build and 26 to run, of which 23 were the application's library test program on 4 processors.

## What stands where

All four jobs run on `windows-11-arm`, belong to the `windows` part, start together and do not wait for each other. `windows-script-tests` is unchanged.

| Job | What it runs |
| --- | --- |
| `windows-arm64` | Every native test of the workspace except those whose name contains `campaign_materials::`. |
| `windows-arm64-campaign-materials-tests` | Exactly those tests, then the controlled campaign applications and their restart. |
| `windows-arm64-interface-tests` | The type check, the interface tests and the interface build. |
| `windows-arm64-lints-and-separate-crates` | The format and clippy checks of the workspace and of the Panta crate, and the tests of the Panta and PDF crates, which are built alone. |

- The two native jobs run the same `cargo test` command for the whole workspace. One passes `--skip campaign_materials::` to the test programs and the other passes `campaign_materials::`, so every test runs in exactly one of them, a new test too. Each builds the test programs for itself: handing them from one job to the other would also need the programs which the integration tests start, at the same paths, and with these two jobs the added build costs fewer minutes than a tenth of a run.
- The native jobs build without debug information. The test programs are smaller, are built faster and start faster. Debug assertions and overflow checks stay, and a failed test still names its file and line.
- The Windows launcher timing is still recorded by the job named `windows-arm64`, which [its reconciler](../../tests/windows-launcher-timing/README.md) reads.

The time of the library test program is work for the processors and the disk: the times of its tests added to four times the time of the whole program, and eight tests at a time took longer than four. No test was changed.

In one hosted run of each, the one job took 54 minutes. The four jobs took 22, 17, 10 and 9 minutes, together 57, and every test program reported the same passed, failed and ignored counts as before. The job of the campaign materials tests is the longest.

## Acceptance and verification

| Criterion | Verification |
| --- | --- |
| The two native jobs run the same command and their choices of tests are each other's complement. No step of the one Windows job is lost or runs twice. | `python3 -B -m unittest discover -s tools -p 'test_checks_workflow.py'` |
| A Windows check which fails turns the run red, and none is switched off inside its job: no step of a job on a Windows computer has a condition, nothing in the Checks workflow may continue after an error, and every PowerShell step of that workflow with more than one command ends with the code of a command which failed. | The same tests. |
| No test is lost. | The passed, failed and ignored counts of every test program in a hosted run of the `windows` part, added over the jobs, equal those of the one job before. |
| The Windows checks are waited for about 25 minutes or less, and a run does not cost more than about a tenth more minutes. | The durations of the jobs in hosted runs before and after. |

## Limits

The four jobs take four hosted computers at once. While other runs hold the computers, a job waits for one, and the waiting is not part of its duration.

A test whose module is renamed away from `campaign_materials` moves to the first native job. It is not lost, but the two jobs may no longer take about the same time.
