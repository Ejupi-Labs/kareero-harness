# Save a report without waiting for repeated checks

On Linux, a person who records an application, corrects it, adds an employer response or keeps a company note sees the result promptly, and the window keeps responding while the save runs.

Today the first application report takes about six seconds in a release build and the window does not respond during that time. The page stops waiting after ten seconds and reports that the save could not be confirmed, although it may have completed.

## Cause

The private stores ask a guard before every file operation of SQLite. Each guard is written as an outer check, its own check and the outer check again, and the guards are nested. The complete route from the enrolled applicant to the writing directory is therefore verified about 72 times for one file operation, and 31,202 times for one first report.

## Requirements

- **FR-01.** For each file operation of a private store, verify the complete applicant route once before and once after the facts that the store, its visit and its decision own. Verify every fact which is verified today. The [plan](plan.md#where-each-fact-is-checked) lists each fact with its place before and after this change.
- **FR-02.** Ask the guard at every file operation at which it is asked today. Never reuse an earlier positive answer, add a period during which a check is omitted, or replace the complete route check with a smaller one.
- **FR-03.** A check used outside a file operation keeps at least its present assurance. A part that omits the route has its own name, states that a caller must verify the route around it, and is used only there.
- **FR-04.** The Application history commands do their storage work away from the main thread. They run one at a time, so two quick presses never interleave. The second press of the same save reads the original result, as it does today. Leaving the entry or opening another goal waits for a save which already has its turn. Commands which reach the application within about two milliseconds of each other can change places; a save which is overtaken by a leave is refused and stores nothing. The exception is `enter_prior_application_history`, which opens the history itself: it is unchanged and takes no turn. A reply for an entry which is no longer in view is refused.
- **FR-05.** Stored formats, results, messages, permissions and the ten-second limit of the page do not change.

## Acceptance

| Criterion | Verification |
| --- | --- |
| A first report, a second report, a correction, a withdrawal and a response each verify the complete route at least once and at most four times for every file operation. | The account cases which make these saves through the ordinary entry count the route checks between the start and the end of each question from SQLite. The count does not depend on time. |
| The guard is still asked at each file operation. | The same case requires the questions of a first save, both for reading and for writing. The native code which asks them is unchanged. |
| Every replaced, renamed, linked, rewritten or withdrawn original is still refused at each point of a save. | The existing refusal cases pass unchanged. |
| An original which changes between the first route check and the own facts, or between the own facts and the last route check, is refused in that same question. One limit remains, as before this change. It starts in the question which admits SQLite's first change and lasts until the write ends: the watch over the contents of the database has moved to its stage for writing before the last route check of that question, and in that stage it answers that nothing changed. Bytes which another program adds to the database after the own facts of the admitting question are not seen there, nor in the following questions of the same write, also when they arrive before the facts of such a question are read. | An account case changes one store original and one route original at each of the two points through a hook which exists only in tests. The limit is not exercised by a case. |
| Each fact which a guard owns is refused in the answer of SQLite during which it changes. | The test observer reports whether each question was allowed. A test changes one fact at one of the two points and requires that answer to refuse. The [plan](plan.md#tests) records which case notices each fact when it is left out, or why none does and which check still refuses. |
| A count of route checks cannot pass without counting. | A counted run which asks no question fails, and so does a command which is said to answer on a worker but asks on the counting thread. |
| Two quick presses of a save do not interleave and give one report. | A case holds the first visit open, sends the second and observes that it starts only after the first has ended. |
| A first report takes less than one second in a release build on the computer on which the cause was measured. | Measured before and after with the same accounts and operations. No test depends on it. |

## Outside this change

The guards of a company follow, a company source check, the other company reads and the registry pair already verify the route at most four times for a file operation. The [plan](plan.md#other-guards) lists them. Reducing how many file operations SQLite makes, and the checks between file operations, are separate changes.
