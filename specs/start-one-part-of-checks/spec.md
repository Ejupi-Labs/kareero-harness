# Start one part of the checks

A work branch usually changes one area, while a manual start of the Checks workflow ran every job. The native Linux job also ran its lints, tests and saved criteria count one after another.

## Behavior

- A manual start takes one choice, `part`: `everything` (the default), `linux`, `windows`, `accounts`, `interface` or `others`.
- A job runs when the event is not a manual start, the value is empty, the choice is `everything`, or the choice is the job's part. Conditions a job already had still apply.

| Part | Jobs |
| --- | --- |
| `linux` | `linux-native`, `linux-tests-needing-their-own-build`, `linux-lint`, `linux-saved-criteria-count` |
| `windows` | `windows-arm64`, `windows-arm64-campaign-materials-tests`, `windows-arm64-interface-tests`, `windows-arm64-lints-and-separate-crates`, `windows-script-tests` |
| `accounts` | `applicant-account-programs`, `applicant-account-part`, `applicant-account` |
| `interface` | `interface-tests-linux`, `every-test-is-run` |
| `others` | `linux-installed-applicant`, `script-tests`, `retained-cv-files`, `retained-cv-tests`, `ordinary-saved-pages-arm64` |

- A job which is not needed for a change is left out of a pull request or a push, and a push to main whose tree already passed leaves out every job, as [these rules](../run-checks-which-see-the-change/spec.md) say. A manual start is not narrowed by it.
- When the account parts are not asked for, their closing job is skipped. When they are, it still always runs and fails unless every part succeeded.
- A newer manual start of the same branch and part cancels the older one. Pull request and push runs are neither cancelled nor queued by this rule.
- The native Linux work is divided among the jobs which the table names for the `linux` part, each on a separate hosted machine. `linux-lint` runs the lints, and the format check of the PDF crate. `linux-native` keeps the native tests together with the steps that use their build: the packet sender tests, the distribution tests and the browser registrations. `linux-saved-criteria-count` fetches the locked dependencies and runs the count with its earlier condition, step limit and isolated service. Each of these has a 60 minute limit.
- The lint and count jobs install no Node packages: a debug native build does not embed the interface.
- Permissions, credential handling, action revisions and runner names are unchanged. The choice is only compared, never placed in a script.

## Acceptance and verification

| Criterion | Verification |
| --- | --- |
| Each choice runs its own jobs, and `everything`, an empty value, a pull request and a push select every job. | `python3 -B -m unittest discover -s tools -p 'test_checks_workflow.py'` |
| The table of parts names every job of each part and no other. | The same tests. |
| The account and ARM64 guards still refuse any other condition. | Their existing workflow tests. |
| No native Linux step is lost. | Compare the steps with the earlier workflow. |
| The split jobs build and pass on hosted runners, and a newer manual start cancels the older one. | A hosted run; not covered by local tests. |

## Limits

A required status check that names only `linux-native` does not include the other jobs which the table names for the `linux` part.

A manual start of one part adds skipped entries under the usual job names to the same commit. Before a merge, read the run of the pull request, never a manual one.
