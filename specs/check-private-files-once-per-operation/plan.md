# Plan

[Specification](spec.md) · [Tasks](tasks.md)

## One flat answer

`HeldWritingOwner::verify_around` answers one file operation of a private store in this order:

1. the complete applicant route,
2. every fact which the store, its visit and its decision own,
3. the complete applicant route again,
4. the file watches of the owner and the store, the facts of the visit and the facts of the decision once more.

A watch keeps a change which it has seen. Step 4 therefore refuses an object that was changed and put back while step 3 ran, as the nested checks did. It costs no route check.

When SQLite asks to begin or to close a content write, the store also moves its content watches to the next stage. Step 2 then reads all own facts, moves the watches and reads all own facts again.

The existing complete checks remain and are composed from the same parts: `HeldWritingOwner::current`, `RecordView::record_current` and `current`, `ReportCustody::current`, `Requests::current`, `CompanyPair::current`, `PairCustody::current` and `HeldSavedGoal::check_current`. Work between file operations keeps using them. Each part without the route has its own name: `own_facts_current`, `pair_facts_current`, `recorded_facts_current`, `current_between_routes` and `selection_between_route_checks`.

A visit gives a store both parts through `VisitCheck`. A visit which cannot leave the route out answers both with its complete check, so it can cost time but never a fact.

## Where each fact is checked

The route is the check of `PreparedRegistryRead` together with the log and the writing directory which this read found. "Nested" means that several guards repeated the fact during one file operation.

| Fact | Checked before | Checked after |
| --- | --- | --- |
| The enrollment review is still the original one. | Route, nested about 72 times | Route, before and after the own facts |
| The settlement of a company extension is current. | Route, nested | Route, before and after |
| During a registry write, the database and control contents are current. | Route, nested | Route, before and after |
| The preparation log is published under its name, is the same object and has the same bytes. | Route, nested | Route, before and after |
| The control directories, the workspace and the registry pair are the prepared objects. | Route, nested | Route, before and after |
| No registry WAL or SHM name exists. | Route, nested | Route, before and after |
| The log digest is the one found at this read. | Applicant check, nested | Route, before and after |
| The writing directory is the original, by descriptor and when reopened by name. | Applicant check, nested | Route, before and after |
| No pending control name exists. | Applicant check, nested | Route, before and after |
| The watches of the ancestry, settlement, profile, registry and pending names have seen no change. | Route and saved-goal check, nested | Route, before and after, then step 4 |
| The writing directory, workspace and control directory of the loan are the originals. | Writing owner, nested | Own facts of the owner |
| The process still runs as the person who holds the loan. | Writing owner, nested | Own facts of the owner |
| The opened goal belongs to the original profile. | Visit, nested | Own facts of the visit, and step 4 |
| The selection has no empty identity and equals the selection of this entry. | Visit, nested | Own facts of the visit, and step 4. The route which proves that selection is verified before and after. |
| The watches of the applicant and the goal have seen no change. | Visit, nested | Own facts of the visit, and step 4 |
| The held goal file and, in Application history, the held Campaign file are the originals. | Visit, nested | Own facts of the visit, and step 4 |
| The company root, the review shown and its entry are still in view. | Employer decision, nested | Own facts of the visit, and step 4 |
| The company files, their directory, sizes, names and watches are the originals. | Company check inside the decision, nested | Own facts of the visit, and step 4 |
| The company review has not been changed. | Employer decision, nested | Own facts of the visit, and step 4 |
| The owner record is the original object under its name with its exact bytes, and its watches have seen no change. | Store record, nested | Own facts of the store. Its watches again in step 4. |
| The first use is still unused, or its marker is the one that was spent. | Store record, nested | Own facts of the store. Its watches again in step 4. |
| The database, its journal and the writing journal are the originals, under their names, with their permissions and sizes. | Store, nested | Own facts of the store. Their watches again in step 4. |
| No WAL or SHM name exists for the store. | Store, nested | Own facts of the store. The name watch again in step 4. |
| The request file has its recorded name and original. | Store, nested | Own facts of the store. The name watch again in step 4. |
| The content watch of a read has seen no change. | Store, nested | Own facts of the store, and step 4 |
| The content watch of a write is at the expected stage. | Store, before and after the stage changes | Own facts before and after the stage changes, and step 4 |
| The loan permits writing. | Store, before content writes | Before content writes, unchanged |
| The store belongs to the applicant of the report. | Report settlement | Own facts of the settlement, and step 4 |
| The entry still holds its goal and posting at this file operation. | Report settlement | Own facts of the settlement, and step 4 |
| The request file is not disputed and has its original object, size and contents. | Employer decision, nested | Own facts of the decision, and step 4 |
| The exact Review has not expired and carries these exact bytes. | Employer decision, nested | Own facts of the decision, and step 4 |
| The exact original is retained for this account and selection. | Employer decision, nested | Own facts of the decision, and step 4 |
| The note editor has not expired and still belongs to this company. | Company note, nested | Own facts of the visit, and step 4 |
| The writing record, its history, routes and exact names are current, and the pair has its original objects and permitted sizes. | Writing preferences, nested | Own facts of the store. The watches again in step 4. |

A visit whose route is lost is still retired. The guard refuses the file operation, and the complete check which follows every action, also a refused one, retires the applicant of that visit.

## Other guards

Every other guard of a private pair was read for the same nesting. The counts were observed in the account cases. Those for a save of a company page before this change were read from the code.

| Guard | Complete routes for one file operation | Decision |
| --- | --- | --- |
| Employer exclusions: reads and first or later writes | The same nesting as reports | Repaired |
| Company notes | The same nesting as reports | Repaired |
| Writing preferences | Nested twice | Repaired |
| Saved letters | No guard of their own; they use the writing store | Repaired with it |
| Company shelf writes and company follow | 2 | Unchanged |
| Registry writes for a company extension | 2 | Unchanged |
| Registry writes of a first enrollment | 0. This write creates the route; it verifies its own original objects. | Unchanged |
| Company application history and priorities, when they save | 6, and 12 before content writes | Repaired with `ReviewedPageCustody` |
| Open application drafts, when they save | 10, and 20 before content writes | Repaired with `ReviewedPageCustody` |
| Company source checks | 2, and 4 before content writes | Unchanged |
| Reads of company application history, priorities and drafts | 4 to 12 | Repaired with `ReviewedPageReader` |
| Reading the earlier application of an excluded employer | Up to 14 | Repaired with `ReviewedPageReader` and the own facts of the visit |
| Company reads of employer discovery | 0. Complete route checks surround the whole visit, and each answer compares the watches of the owner. | Unchanged |
| Other company reads | 4 | Unchanged. The company files now have named own facts, which the decision store uses. |
| Registry reads | 1 | Unchanged |

`ReviewedPageReader` keeps the facts of these reads: the company files, the owner of the loan and the visit. `ReviewedPageCustody` keeps the facts of a write of the three company pages. The company pair, the company root, the visit and, until the write is admitted, the displayed review are its own facts and are compared again in step 4.

## Commands

Application history used to run its storage work on the main thread, which also gave it an order. `visit_in_order` replaces it with a queue which serves one command at a time. A command takes its place when its task first runs and not when it is dispatched, so two commands sent within about two milliseconds can change places on a busy computer. A person cannot press Save and then leave that quickly. A command takes its turn, runs its storage work on a worker and gives the turn back after it has verified that its entry is still in view. A command whose reply nobody awaits keeps the turn until its worker ends. Leaving an entry and opening a goal retire the entry in view, so they wait for the same turn.

`enter_prior_application_history` takes no turn. It is unchanged: it holds the entries for the whole visit and only opens the entry.

The commands of the company page have a turn of their own, described in the [followed company contract](../follow-companies/contracts/followed-company.md#one-command-of-the-company-page-at-a-time). It has an end: a command which waited ten seconds is not run. The open application and the priorities, which ran on the main thread, run on a worker once they have the turn, so that the window does not wait with them.

Admission is unchanged. The saved goal still holds navigation during a visit, a request identity can become only one save, and a second press of the same Save checks the original result.

## Tests

The private SQLite crate has a development feature, `asked-questions`, which reports the start and the end of each question. An ordinary build does not contain it. The application tests join it with a count of route checks. Reports, corrections, withdrawals, responses, recoveries, first uses of the stores, note saves and the company commands in the account cases all require between one and four route checks for every question, and in a flat answer exactly one before and one after the own facts. A first save must also ask every kind of question. A counted run in which SQLite asks no question fails, unless the command was refused before it opened a store. The count follows the thread of the test, so it does not see a command which answers on its worker: the company note, the visit of the Application history and the shelf of the followed companies. A run of one of these fails if it does ask on this thread. The note's store is counted by the direct save of a note, and the reading and saving of the company's application history are counted directly.

The observer also reports whether each question was allowed, so a test can require the refusal from the very answer during which a fact changed.

The second test hook changes an original at one of the two points between the checks of one answer. It exists only in tests. The refusal case uses it for the owner record, the marker of the first use, the database, its journal and the enrollment log, and for a visit or a decision which ends meanwhile.

The checks of the shared answer, the report store and the command order were switched off one at a time in a copy. The cases notice when the first or the last route check, the own facts as a whole, the stage change of a write, or the watches, the visit or the decision in step 4 are missing, and when a guard verifies the route once more. They do not notice when only the owner's directories, the record, the marker, the pair, the visit or the decision is missing from step 2, or only the owner's watches from step 4. Another part of the same answer covers the same object: the route, or the watches and facts of step 4. With both missing, the cases fail for the record, the marker, the pair, the visit and the decision.

Each own fact of the other stores was switched off in the same way. The case named here fails without it.

The open application and the priorities are saved through their commands. Because both now answer on a worker, these cases run the work of each command on the thread of the test, where its questions are counted and changed. The turn and the worker have cases of their own. Each change is made at three questions: halfway to SQLite's first change, at the last question before it, and at the question which admits it, which the store answers with code of its own. The writes of the three company pages are made through their writers and changed at the last two of these, where the write holds a guard of its own. The writing preference pair is changed at these two while a preference is saved. The places are counted in a save which starts from the same stored state, because a save asks more once something is stored.

The question which admits a change does not see bytes written to a database after its own facts, because the watch over the contents has by then moved to its stage for writing. The following questions of the same write do not see such bytes either, until the write ends. No case requires them to.

| Own fact | Case which notices |
| --- | --- |
| The decision request is undisputed, its review is live, the exact original is kept and it belongs to the same applicant. | `each_fact_of_a_decision_write_refuses_in_its_own_answer` |
| A first report save belongs to the same applicant, its goal and Campaign files are held and its settlement holds in the last step. | `each_fact_of_a_first_report_save_refuses_in_its_own_answer` |
| The watches of the writing preference pair, while the store is opened and while a preference is saved. | `each_fact_of_the_writing_pair_refuses_in_its_own_answer` |
| The visit, the watches of the pair and the review of a company page, and the owner and original files of the employer behind it. | `each_fact_of_a_company_page_guard_refuses_in_its_own_answer` |
| A note editor lapses, or the employer behind a note changes. | `each_fact_of_a_note_editor_refuses_in_its_own_answer` |
| The employer decision store stays unchanged and the chosen CV document stays the original while an open application is saved. The saved goal stays unchanged in that save and in a priorities save. | `each_fact_of_a_company_page_save_refuses_in_its_own_answer` |
| The visit of an employer decision which a command records. | `only_the_selected_company_can_be_excluded_and_restored_under_the_original_goal` |
| The visit of a note opened from History. | `only_the_selected_company_can_be_excluded_and_restored_under_the_original_goal` |
| The goal and the decision visit around the company read while earlier mail is read, in the protected discovery build. | `return_to_the_original_interview_after_restoring_the_employer` |

No case notices the following. Left out together, the ordinary account cases still pass. A complete check is the same guard with the route included. It runs between file operations and after an action, so a lost fact still keeps the action from being reported as saved.

| Own fact left out | Why no case notices it | What still refuses |
| --- | --- | --- |
| The files of the writing preference pair, and of a company page pair when it is read or written. | The watches of the same answer cover the same files. With both left out, the cases fail. | Those watches, in the same answer. |
| The continuity of the company root's review, for a company read and for the writes and visits of the three company pages, with the owner behind those writes and visits. | It holds the identity of the originals which the route checks verify, so no case can change it alone. | The route checks of the same answer, and the complete check. |
| The owners of the detail shown, in the visit of a company page. They watch the applicant and the goal from the time the detail was read. | What they watch is verified again in the same answer. | The route checks for the applicant, the goal's own read check for the goal, and the complete check after the command. |
| The visit's own watches over the applicant and the goal, compared inside an answer. | What they watch is verified again in the same answer. | The route checks for the applicant, the goal's own read check for the goal, and the complete check. |
| The company root's directory, checked by an employer decision, a company note or a priorities save. | The same directory is compared again in the same answer: by the original files of the employer, and for a priorities save by the owner's own directory check and the route checks. | Those checks, and the complete check of the visit. |
| The visit and the shown detail of the Application history. | Its commands answer on a worker, and a test can change something only during an answer on its own thread. | The complete check of the visit before and after each read or write. |
| The review shown beside an open application draft. | The command holds the company records while it saves, so no case can end the review during an answer. A changed company file is also refused by the pair's own facts. | The review is required again before the write opens its journal. Once SQLite's own change is admitted it is no longer required. |
| The review shown beside an employer decision or a company note. | The only change which a case makes to it is a changed company file, which the other facts of the same answer refuse. | Those facts, and the complete check of the visit. |
| The selection of the applicant compared inside an answer. | No case can change the selection without changing the route. | The route checks prove the selection, and the complete check compares it again. |
| The directories and the running person of the owner in the writing, company page and decision guards. | The route checks verify the same directories, and a test cannot change the running person. | The route checks, and the complete check of the owner. |
| The account which a decision request names, and the request file while a draft save reads the exclusions. | No case asks with the account of another enrollment, and the open application is saved where no request is stored. | The request file compares the account again when a request is staged or settled. The complete check of the exclusions reads the request file again. |
| The review in the visit of a first decision. | The store's own fact about the same review is read in the same answer. | That fact. |
| The entry and the settlement of a report before the last route check. | The last step of the same answer reads both again. | That step. |

While earlier mail is read in the protected discovery build, no case notices the directories of the decision owner, which the route checks also verify, nor the view and company root of that read, which the same visit verifies again outside the answers of SQLite.
