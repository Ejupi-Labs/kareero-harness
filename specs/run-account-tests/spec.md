# Account tests run on an isolated account, or fail

Many tests of the applicant's saved records need a freshly registered Linux account. Without one they returned early and reported a pass, and many were never run on an account.

## Behavior

- A test which needs an isolated account is ignored in a plain run, with the reason `needs an isolated account`.
- Started without the account, it fails and says that it needs one.
- The hosted applicant checks run each of these tests on an isolated account, in one of their parts, each test in exactly one part.
- The list of hosted cases names every test with that reason. One which it does not name fails the check of the list, before anything is built.
- A test which an account run shows to find a fault of the product is not removed or weakened. It stays ignored under a reason of its own, which says what is wrong, until the product is corrected.
- The hosted parts run side by side. A part is added when one of them would otherwise take much longer than the others.
- Product code does not change.

## Acceptance and verification

| Criterion | Verification |
| --- | --- |
| A plain run reports these tests as ignored. | Run one of them by name without any setting. |
| One started without an account fails. | Start it with `--ignored` without any setting. |
| A test which the list of cases does not name is refused. | Add one to a copy and run `python3 -m unittest discover -s tests/desktop-distribution -p test_applicant_assessment_check.py`. |
| A broken step of finishing an interrupted save fails the hosted check. | Break one step in a scratch copy and run its case on an isolated account. |
| The longest hosted part does not grow much. | Compare the hosted durations before and after. |

## Add an account test

1. Write the test in the application's library, under `src-tauri/src`, and mark it `#[test]` and `#[ignore = "needs an isolated account"]`. The reason has to be written exactly so.
2. Make it fail, and say that it needs an isolated account, when `KAREERO_ACCOUNT_REVIEW_CASE` is not set. The fixtures of the neighbouring tests do this. Never let it return early.
3. Add its name, under the path of its module, to one list in `tests/desktop-distribution/applicant_assessment_check.py`. A test which only passes or fails goes into `SETUP_ACCOUNT`, `SAVE_ACCOUNT` or `ENROLLMENT_ACCOUNT`, which are the hosted parts `setup`, `saves` and `enrollment`.
4. Raise the two counts of cases in `tests/desktop-distribution/test_applicant_assessment_check.py`.
5. Run `python3 -m unittest discover -s tests/desktop-distribution -p test_applicant_assessment_check.py`. The hosted applicant checks then run the test on an isolated account.

## Limits

These tests are built on Linux only. Windows and macOS compile none of them, so nothing here checks the same records on those systems.
