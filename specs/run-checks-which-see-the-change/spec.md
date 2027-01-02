# Run a hosted check when it can see the change

Every pull request built and opened one fixed earlier version of the application twice. Those two jobs cannot see the change under review, and a failure of their own blocked unrelated work.

## Historical desktop verification

- `Historical Linux desktop verification` in `linux-desktop.yml` builds and opens the fixed earlier version, revision `598da66e77dbbe92140251b88df38160d74e9e1d`. `Historical Windows ARM64 verification` in `hosted-desktop.yml` does the same on Windows. **Neither says anything about the change under review.** A success is no evidence for a pull request, and a skipped job leaves nothing unchecked in it.
- Each runs when started by hand, as before, and for a pull request which changes a file it is made of. Otherwise GitHub shows it as skipped.

| Job | Files it is made of |
| --- | --- |
| `Historical Linux desktop verification` | `.github/workflows/linux-desktop.yml`, `tests/linux-desktop/` |
| `Historical Windows ARM64 verification` | `.github/workflows/hosted-desktop.yml`, `tests/hosted-desktop/` |

- A small job before each one compares the merged tree of the pull request with its base, and lists the files with git. When it cannot answer, or fails, the verification runs.
- The conditions about the repository of a pull request and about the chosen manual operation stay as they were.
- Every other job of these two workflows runs for every pull request, as before.

## Acceptance and verification

| Criterion | Verification |
| --- | --- |
| A change of `src` alone needs neither job. A change of `tests/linux-desktop` needs the Linux one. | `python3 -B -m unittest discover -s tools -p 'test_job_needed.py'`, and the same question asked about real commits. |
| A question which cannot be answered runs the job. | The same tests. |
| The other jobs of the two workflows are unchanged. | `test_job_needed.py`, and the workflow comparison in `tests/hosted-desktop/check-windows-ordinary-launch.test.ps1`. |
| A job which was not needed is shown as skipped. | A hosted run; not covered by local tests. |

## Limits

The Windows verification takes every file it uses from the fixed revision. A change in `tests/hosted-desktop/` runs it but does not change what it does. Only a change of the workflow does.

A required status check which names one of the two jobs accepts it as skipped, which is how GitHub treats a job switched off by its condition.
