# Run every test file, or say why not

Workflows named test files one by one, so a new file could stay unrun without anyone noticing.

## Behavior

- A workflow runs whole test folders by discovery, in one process or split over several. The hosted log shows the number of tests run in each folder.
- The interface tests run on Linux as well as on Windows.
- A guard fails when a test file is neither run by a workflow nor listed with a reason. A file run only by a manually started workflow counts as run.
- The list of checks run by hand lives beside the guard. Each entry says what the check needs and how to run it.
- A test is deleted only when the program or code it tests no longer exists.
- Ignored and skipping tests are covered by specs/open-documents-of-earlier-versions.

## Acceptance and verification

| Criterion | Verification |
| --- | --- |
| A new test file that nothing runs fails the guard. | Add an unlisted `test_*.py` file and run `python3 tests/check_every_test_is_run.py`. |
| Removing the step that alone runs some tests fails the guard. | Remove that step from a copy of the workflows and run the guard. |
| A listed file that no longer exists, or that a workflow now runs, fails the guard. | Change the list in a copy and run the guard. |
| Every discovered folder passes. | Run each workflow command locally and read the hosted log. |
| The checks as a whole take no longer than before. | New jobs run beside the existing ones; compare the hosted run's duration. |

## Limits

The guard reads the workflow text for the commands this repository uses: `unittest discover`, `npm test`, and a file named to `python3`, `node --test` or PowerShell. It ignores a job that checks out only a fixed earlier revision. It ignores a job switched off with a plain `if: false` and evaluates no other `if:` condition.
