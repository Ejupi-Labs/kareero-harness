# Complete the existing applicant and company checks under one disposable account

The service, step and job limits and the grouping into services named in the first sections below are earlier values. [Run the check in separate parts](#run-the-check-in-separate-parts) states the current layout and limits. The per-case limits and every isolation, evidence and failure rule still apply.

The existing-applicant visit includes all four report roles in one native process, plus original writing, the independent company extension, a later revision and reopening. The hosted check on the earlier branch [reached the 120 second per-process limit](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/51502031738/job/159162685807) and the enclosing service expired during the subsequent report restart. These are failed observations. The same goal, original receipts, cleanup, process exits, signal sequence and strict failure policy must be checked on the current source.

The separate restart visit must preserve the same two reports and select only the original vacancy for correction and withdrawal. On [the first account candidate](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/51528959058/job/159250417340) and [the original-file candidate](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/51531502581/job/159258716490), the combined visit finished in 281 and 272 seconds respectively. The separate sequence stopped at its editor after 205 and 203 seconds in total. Neither failure proves a timeout. The editor runs both writes and checks the original receipts, three revisions, altered requests, same-title vacancy and unrelated data. Retain every observation and distinguish a process timeout from an invalid reply.

- Allow up to 360 seconds only for the exact existing-applicant company test running all four roles together. Allow 240 seconds only for the separate, exact, single-threaded ignored restart editor invocation with its complete argument list. Keep 120 seconds for the other launches, all inventories and any changed argument list. These are test process limits. No process may be restarted automatically or credited on timeout.
- Expose only the fixed role and timeout category on an expired restart call. Never publish partial output, request contents, paths or applicant data. Prove a timed-out editor retires the case without advancing to verification or publishing any of the four receipts.
- Bound the complete sequential suite to 1,320 seconds in the same private Linux service, with the workflow step limited to 24 minutes for preparation, the service and cleanup. Keep the outer job bound unchanged. Preserve the disposable home, synthetic data only, control-group retirement, network isolation, unprivileged user, fixed diagnostics, exact individual receipts and all normal failure exits.
- Check every selector and inventory invocation against these limits. Refuse an incomplete company visit even when the remaining cases pass. Verify the service and cleanup limits with the workflow under test. Require completed proof on a real hosted Linux run before claiming success. No product timeout, user permission or release setting changes.

### Reopen employer replies after following companies

The [combined Linux visit](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/51594199264/job/159466696277) spent 738 seconds on the first group and 394 seconds on personal application recovery. It stopped 68 seconds into the accepted Campaign email restart at the 1,200 second service limit, with neither final mail receipt. That is an incomplete result. A successful visit must still independently reopen both employer replies on the original accepted application and preserve the withdrawn personal report after the company checks.

Allow the disposable service 1,320 seconds under the same 24 minute step and 50 minute job on this branch. Keep a single service with a ten second stop, every case and inventory limit, exact arguments, empty account checks, control group disposal, no network and the existing failure conditions. Require automated checks of the exact bound and a real Linux run with all company, eight personal and two accepted Campaign roles before credit. No retry, product timeout, permission or user data changes.

## Run the check in separate parts

The single step took about 44 minutes on a hosted runner: roughly 1,300 seconds of default cases, 320 seconds of history restarts and 800 seconds of protected cases, one after another, after the builds. Run the same check as its own `applicant-account-part` job, repeated on separate hosted machines that run at the same time, first six and now nine. With six parts the slowest was expected to take about a third of the previous step or less. That expectation is calculated from earlier hosted timings and is not credited until a hosted run records it. This changes no product code, case, selector, assertion or per-case limit.

| Part | Test program | What its private service runs |
| --- | --- | --- |
| `records` | ordinary | the applicant's assessments, writing, letters, renumbered disk recovery and report storage |
| `company` | ordinary | followed companies, their official pages and private notes |
| `employer` | ordinary | excluding and restoring an employer and its separate store |
| `history` | ordinary | the personal application restart followed by the accepted Campaign email restart |
| `protected` | protected discovery | the eleven protected unit controls, then the enrolled discovery, opening and Campaign cases |
| `reinstatement` | protected discovery | the original interview after employer reinstatement |
| `setup` | ordinary | [account tests](../../run-account-tests/spec.md) of entering the writing preferences and setting up their storage |
| `saves` | ordinary | account tests of saved directions, of finishing an interrupted save and of the writing commands |
| `enrollment` | ordinary | account tests of confirming an applicant, of the registry and its journal, and of saved letters |

The driver lists the cases of every part. Its tests fail when a case belongs to no part or to two, when a part runs a case outside its list, or when the workflow matrix differs from the driver's parts and programs. Across the nine parts every case and protected unit runs exactly once. A part accepts only its own fixed name, never a test name.

[One earlier job of the same run](../../build-account-test-programs-once/spec.md) builds the two test programs, and the driver checks the exact feature set of each. A part installs only the program it runs, after its SHA-256 matches the one that job stated. Each part keeps all earlier protections on its own machine: a hosted runner and unprivileged user, the driver's tests before the proof, a new system account with a new empty home, an isolated service with the same properties and 1,800 second ceiling, an identity and emptiness check of that home before and after the service, cleanup on exit and the exact report rules. The runner's own home is not modified.

Parts do not depend on each other and a failed part does not cancel the others. Within a part the earlier rules hold: a refused company case still lets the remaining cases of that part run after the empty home is positively admitted again, and then fails the part. The company refusal no longer repeats the history restarts inside another part, because the `history` part runs them regardless. Likewise a failure in `protected` no longer prevents the `reinstatement` part from producing its own evidence.

One final job, `applicant-account`, named `Reopen saved assessments as a fresh Linux applicant`, needs every part, always runs with them and fails unless the combined result of the parts is success. A failed, cancelled or skipped part therefore fails it. Only a manual start which chose [another part of the checks](../../start-one-part-of-checks/spec.md) skips the parts and this job together.

Give each part a 50 minute job and a 40 minute step for preparation, builds, the service and cleanup. Each is at least double the expected time. The job which builds the programs has a 45 minute limit. The other native Linux steps stay outside these parts, in the `linux-native`, `linux-lint` and `linux-saved-criteria-count` jobs, each with a 60 minute limit, at least double their expected ordinary time together without this check.

Verify with the driver's unit tests, the repository tests that read the workflow, a YAML parse of the workflow and a shell syntax check of each changed block. A hosted Linux run with every part and the final job succeeding is required before claiming the check passes or the expected duration.
