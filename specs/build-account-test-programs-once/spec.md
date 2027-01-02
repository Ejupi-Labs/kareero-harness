# Build the account test programs once in a run

Most of the hosted time of the Checks workflow goes into building the same Rust program again. Each of the nine applicant account parts built its test program from nothing, which took five to eight of its seven to twenty minutes. The installation of the system packages normally takes under a minute, but it once took eighteen.

Most of that build is the application's own code: its library test program alone takes about four and a half minutes on the hosted Linux computer, and the dependencies about one and a half. A cache of built dependencies would save only the smaller share, so the finished programs are shared instead.

## What is shared

- One job of a run, `applicant-account-programs`, builds the two test programs of the account parts: the ordinary one and the one with protected employer discovery. It checks the list of account cases before it builds, and the exact features of each program afterwards.
- It hands each program to the later jobs of the same run as an artifact, kept for one day, and states its SHA-256 as an output of the job. The digest does not travel inside the artifact.
- Each part takes only the program it runs and compares its SHA-256 with that output before it installs it. A missing or different digest fails the part.
- It builds without debug information, which no account case reads. The programs are smaller, are built faster and also start faster, which the account tests feel, because they start many processes and take the SHA-256 of the running program. Putting the debug information back costs time in every part, not only in the build.
- The build job and the parts run on the same system image name, and the parts install the same system packages as before.

## What is not shared

- Nothing passes from one run to another. There is no cache of dependencies or of build output.
- Every other job builds for itself: the native tests, the lints, the tests which need their own build, the saved criteria count, the installed applicant package, the ARM64 application and the jobs of the `windows` part which build Rust code, as [the table of parts](../start-one-part-of-checks/spec.md) names that part. A job which builds what people install never takes a program or a cache from elsewhere.
- Each part keeps [all of its isolation](../follow-companies/contracts/reopen-the-original-applicant.md#run-the-check-in-separate-parts): its own hosted computer, a new account with an empty home, the isolated service and the exact report rules.

## Behavior

- A manual start of the `accounts` part runs the build job and the parts, and needs no other part.
- The parts run only after the build job succeeded. When it did not, they are skipped and their closing job fails.
- Each download of system packages in the Checks workflow has a time limit of five minutes and is tried a second time. A package list which could not be read counts as a failed download of the lists. The installation from the downloaded files is never cut short.
- The downloads and the installation read only the package lists of Ubuntu, which `/etc/apt/sources.list.d/ubuntu.sources` of the hosted computer names, because every package comes from them. Any of these which cannot be read fails the job. Other lists configured on the hosted computer, such as the Microsoft one, are not read, so their outage stops nothing.

## Acceptance and verification

| Criterion | Verification |
| --- | --- |
| Every account part runs the same cases as before. | Compare the case lines of each part in hosted runs before and after. |
| No test or lint of another job is lost. | Compare the reported tests of each job before and after. |
| The account list is checked before the build, and each program's features after it. | `python3 -B -m unittest discover -s tests/desktop-distribution -p test_applicant_assessment_check.py` |
| A part installs only a program with the stated digest. | The same tests, which also run the comparison of the workflow with a right, a wrong and a missing digest. |
| A failed build fails the applicant check. A manual start of `accounts` works alone. | `python3 -B -m unittest discover -s tools -p 'test_checks_workflow.py'`, and a hosted run of that part alone. |
| A download which hangs or fails is tried once more, and a second failure fails the job. | `python3 -B -m unittest discover -s tools -p 'test_install_packages.py'` |
| Only the lists of Ubuntu are read, by both downloads and by the installation. | The same tests, and the addresses in the log of a hosted run. |
| A run takes less hosted time. | The durations of the jobs in hosted runs before and after. |

## Limits

The parts start later than before, because they wait for the build of both programs. A run therefore saves computer minutes more than waiting time. In one hosted run of each, the account jobs together took 111 minutes before and 42 after, and every part reported the same cases.

A job which is run again by itself takes the program which its run built. Running the whole workflow again builds the programs again.

The programs are kept for one day. A part which is started again after that day fails at the download, however often it is tried: the whole run is then started again.

A package from another list than Ubuntu's cannot be installed this way. An installation which needs one has to name that list.

The time limit and the second try cover the Checks workflow only. The jobs of the Ubuntu desktop workflow which run for every pull request still install packages without them, so a hanging package mirror can hold a pull request up there.
