# Words after a stopped first save

Followed companies, private notes and application reports are protected Linux stores. They never retry by themselves. Their pages use the same states and the same words, held in one page module, `src/stopped-first-save.ts`, with the same button handling, focus and announcement as the [set up of writing preferences](../../retain-applicant-writing-preferences/spec.md#set-up-writing-storage-for-a-confirmed-applicant). The pages must not word a state differently. All three pages use it.

Opening a page, reading and **Check** write nothing in any state. An action is one deliberate press. It never carries words which were typed before the stop.

A visit learns the state when it reads: on opening, and on **Check** or reading again after a save whose answer was lost. Words which are still on the page stay readable and selectable beside the state and while the action runs. After the action they are back in the editor, unsaved, and only the person's own save sends them. An application report has no written words: its report form's two choices follow [its own rule](../../record-prior-application/contracts/prior-application-history.md#set-up-application-reports-again). The store's current content is shown beside them whenever it holds any, because another window may have saved meanwhile. Kareero's explanation of the state comes first, then the buttons, then the typed words, so the explanation stays beside the button however long the words are. In every state, closing asks before it discards typed words.

### A follow which stops while the page stays open

Followed companies learns the state also when **Check this follow** cannot confirm the follow, and when a lookup of an official page fails. The page then reads the list again. When the list is in one of the states below, the state takes the place of the follow form: its explanation and button, then the typed address and reason, read-only, under their field names **Official company page** and **Why you follow**. A list which can be read keeps the form and its ordinary messages.

Leaving asks first, with **Stay here** and **Discard reason**, or **Discard address** when only an address was typed. After the action the follow form returns with both fields filled and editable, and the companies already followed for this goal named above them, under **Followed for this goal**. Nothing is looked up or followed until the person presses again.

## The states

`{record}` is "report", "private note" or "followed company". `{records}` is "application reports", "private notes" or "followed companies".

| State | Text | Button | Status line |
| --- | --- | --- | --- |
| Set up again | "The first save did not finish, and Kareero found no saved {record} for this profile. Setting up again prepares empty storage on this computer. You can then enter it again. Nothing already saved is changed." | **Set up application reports again**, **Set up private notes again** or **Set up followed companies again** | "The first save did not finish." |
| Finish the first company | "Your first company was saved, but the list was not finished. Finishing makes your followed companies available again and does not follow the company a second time. It is listed under the goal where you followed it." | **Finish the interrupted save** | "A save did not finish." |
| Later save not ended | "Kareero stopped while saving. The last change is not confirmed as saved. Your earlier records are unavailable until that save is finished." | **Finish the interrupted save** | "A save did not finish." |
| No storage | "This Career profile has no storage for {records}. It was confirmed with an earlier Kareero version, or Kareero stopped while confirming it. Nothing saved is removed." | None | "{Records} are not set up." |
| Cannot be used | "Kareero found storage for this record that it cannot use. It was left unchanged." | None | "{Records} cannot be used." |
| No answer to a set up | "Kareero could not confirm the setup. You can try again." | The same button | "Setup is not confirmed." |
| No answer to a finish | "Kareero could not confirm that the save was finished. You can try again." | The same button | "The finished save is not confirmed." |

Followed companies has no "No storage" state: its storage is made by the first follow.

Followed companies adds one sentence beside its set up button when the action writes a [new log entry](../../follow-companies/contracts/company-shelf-reader.md#set-up-again-entry-version-2): "An earlier version of Kareero cannot open this Career profile afterwards."

While an action runs, its button keeps its place, ignores further presses and reads "Setting up application reports again…", "Setting up private notes again…", "Setting up followed companies again…" or "Finishing the interrupted save…". After success the page reads the store again and shows its ordinary content, and the status line reads "{Records} are set up again.", after finishing the first company "The interrupted save is finished.", and after finishing a later save the sentence below. A later save is finished only by undoing it, so no page may say that it was saved. When a set up returns typed words which differ from the stored content, the status line adds "What you wrote is not saved yet." When a set up of private notes returns such words and shows a saved note above them, the status line then adds "A note is already saved and is shown above the field. Saving what you wrote replaces it." The running words are announced by a status line outside any region which is marked busy. Focus moves to the button or to the page heading when the person has not moved it elsewhere. A move to another control beside the button, while the action runs, is not a move elsewhere: focus stays on that control or lands on something useful. A key which moves neither focus, the selection nor the reading position, such as a second Return on the button or Control pressed to silence speech, is not a move either.

A set up or a finish whose turn did not come, as for [one company command at a time](../../follow-companies/contracts/followed-company.md#one-company-command-at-a-time), was not run. The state and its button stay, and the status line reads "Kareero was still busy with your previous step, so this one was not started. Try again in a moment." It is not called unconfirmed.

An action can succeed and its reply be lost, so the same button may be pressed again. A repeated set up or finish on a store which is already complete changes nothing, answers as a success and shows the store's content. It appends no second log entry and cuts no journal.

## After a later save is finished

| Page | Status line |
| --- | --- |
| Followed companies, private notes | "Your earlier records are available again. The change you were saving was not saved. Enter it again." |
| Application reports | "Your earlier records are available again. The change you were saving was not saved. If its posting still lists it as an original save, resolve and retry it there. Otherwise enter it again." |

Application reports need their own words. One new report is saved in two steps: first the original request with its channel and date, then the report. A stop in the second step, or in a deliberate retry, undoes only that step. The posting then still lists the original save, which is finished as in [finish an interrupted report](../../record-prior-application/contracts/finish-one-interrupted-report.md) and never entered again. A stop in the first step, or while correcting, withdrawing or recording a response, keeps nothing. The store serves every posting, so the sentence holds for each of these, whichever posting is open. The other two stores save a change in one step.

## When the states appear

"No storage" is shown only when the store's owner record, marker, database and journal are all absent. A missing record beside any of the other three is "Cannot be used".

"Set up again" says that Kareero *found no saved record*. It never says that nothing was ever saved.

## What these states replace

Today a page which cannot be read says that it can stay unavailable in this version after a stop during a first save. Once a page has these states it removes that sentence, and the sentence about a profile confirmed with an earlier version. When Kareero cannot establish a state, for example because another process holds the account or the applicant cannot be verified, the page keeps its ordinary "unavailable" message and offers nothing. A passing failure to open one of the store's files, because the system has no free file handle or memory for a moment or interrupts the call, is the same: it is never "Cannot be used", and the next reading decides again.

## Acceptance

| Criterion | Verification |
| --- | --- |
| Each state shows exactly its text, button and status line, on all three pages. | Renderer tests of the shared module (`src/stopped-first-save.test.ts`) and of each page. |
| The action is offered only in its state, one press sends one request, and focus and later reading stay with the person. | The same renderer tests with native buttons, a delayed reply and a repeated press. |
| After a later save is finished, followed companies and private notes say that the change was not saved and must be entered again. | Renderer tests of the shared module and of the two pages compare the sentence before and after the press. |
| After a later save is finished, application reports say the same, and send the person to an original save which the posting still lists. | Renderer tests of the reports page with a kept original save and with none, and the native cases of a stop in each step. |
| A press after a lost reply of a successful action changes nothing and shows the content. | The renderer tests with a lost reply, and the native cases comparing every byte after the second press. |
| A key which moves nothing leaves focus to move on once an action answers, also after an ordinary save of a note. | Renderer tests of the real company page with a second Return and with Control. |
| A saved note found by a set up is named by the status line, and words equal to the stored note are not called unsaved. | Renderer tests of the note page. |
| The explanation, the buttons and then the typed words follow each other. | Renderer tests of the note page. |
| A set up which was not started keeps its state and says that Kareero was busy. | Renderer tests of the note page. |
| A Check which cannot confirm, and a failed lookup, show a stopped list's state with the typed address and reason, which return to the form after the action. | Renderer tests of the followed companies page with each answer. |
| A passing failure to open a file gives no state, and the next reading does. | Native test of the classification, and an account case which refuses one opening and compares every byte. |
| Opening a page in any state sends no write. | The native cases compare every byte before and after opening. |
