# Run a hosted check when it can see the change

Every pull request built one fixed earlier version of the application twice, and opened it on Linux. Those two jobs cannot see the change under review, and a failure of their own blocked unrelated work.

## Historical desktop verification

- `Historical Linux desktop verification` in `linux-desktop.yml` builds and opens the fixed earlier version, revision `598da66e77dbbe92140251b88df38160d74e9e1d`. `Historical Windows ARM64 verification` in `hosted-desktop.yml` builds that version on Windows and never opens it. **Neither says anything about the change under review.** A success is no evidence for a pull request, and a skipped job leaves nothing unchecked in it.
- Each runs when started by hand, as before, and for a pull request which changes a file it is made of. Otherwise GitHub shows it as skipped.

| Job | Files it is made of |
| --- | --- |
| `Historical Linux desktop verification` | `.github/workflows/linux-desktop.yml`, `tests/linux-desktop/` |
| `Historical Windows ARM64 verification` | `.github/workflows/hosted-desktop.yml`, `tests/hosted-desktop/` |

- A small job before each one compares the merged tree of the pull request with its base, and lists the files with git. When it cannot answer, or fails, the verification runs.
- The conditions about the repository of a pull request and about the chosen manual operation stay as they were.
- Every other job of these two workflows runs for every pull request, as before.

## Retained CV tests

- The job `retained-cv-tests` of the Checks workflow runs the tests of `tests/retained-cv`. It checks out that folder and nothing else, so a test which reads another file of the repository fails there.
- It runs when started by hand, and for a pull request or a push which changes that folder, its own job in `check.yml`, or the text of `check.yml` which stands before the jobs. A question which cannot be answered runs it.
- It splits the tests over one process for each processor of the hosted computer. Each test runs in exactly one process, and the job fails unless the processes together started every discovered test once.

## A merged pull request on main

A merge often leaves main with exactly the tree which just passed on the pull request, and the whole Checks workflow ran on it again.

- On a push to main, a first job of the Checks workflow asks whether the tree already passed. The other jobs are skipped only when all of this holds:
  - the pushed commit is a merge of two commits;
  - its tree equals the tree of its second parent;
  - the newest ended run of the Checks workflow which a pull request from this repository started for the second parent succeeded. A run started by hand does not count, because it may have run one part only;
  - that run tested this same tree: joining main as it was when the run started with the second parent gives it. A pull request run tests that joined tree, not the branch alone.
- The first job names the proving commit and run in its summary, or says why it found none.
- In every other case, and when the question cannot be answered, every job runs as before.
- It only reads, with the token of the run, `contents` and `actions`. The permissions of the other jobs do not change.
- CodeQL is unchanged: main needs its own run.

## Acceptance and verification

| Criterion | Verification |
| --- | --- |
| A change of `src` alone needs neither job. A change of `tests/linux-desktop` needs the Linux one. | `python3 -B -m unittest discover -s tools -p 'test_job_needed.py'`, and the same question asked about real commits. |
| A question which cannot be answered runs the job. | The same tests. |
| The other jobs of the two workflows are unchanged. | `test_job_needed.py`, and the workflow comparison in `tests/hosted-desktop/check-windows-ordinary-launch.test.ps1`. |
| A job which was not needed is shown as skipped. | A hosted run; not covered by local tests. |
| The retained CV tests need no file outside their folder. | The hosted job, which checks out only that folder. |
| Each job condition reads the output of the step which asks, the first job answers with its script, and each question compares with the base of the merge and names its own files. | `test_checks_workflow.py` for the Checks workflow, `test_job_needed.py` for the two historical jobs. |
| Only a merge whose tree passed is left out. Every other push, and an unanswered question, runs everything. | `python3 -B -m unittest discover -s tools -p 'test_tree_already_checked.py'`, and `test_checks_workflow.py` for the jobs which wait for the answer. The question about real earlier merges. |
| The first job can read the runs with its permissions. | The first push to main after the change; not covered by local tests. |
| Splitting runs every test once and reports a failing or vanished process. | `python3 -B -m unittest discover -s tools -p 'test_run_in_processes.py'`. Compare the number of tests with the earlier hosted run. |

## Limits

A skipped run on main refreshes no cache which pull requests would restore from main. Jobs which never run for a push, such as the installed applicant check, are not affected.

A push is compared with the commit the branch held before it. A test broken by an earlier push whose run failed or was cancelled is not run again by a later push which leaves the folder alone. A pull request is compared as a whole.

The retained CV tests also depend on the Python and the PDF readers of the hosted image. A change of the image alone does not start them.

The Windows verification takes every file it uses from the fixed revision. A change in `tests/hosted-desktop/` runs it but does not change what it does. Only a change of the workflow does.

A required status check which names one of the two jobs accepts it as skipped, which is how GitHub treats a job switched off by its condition.
