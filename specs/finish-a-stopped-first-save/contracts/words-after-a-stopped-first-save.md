# Words after a stopped first save

Followed companies, private notes and application reports are protected Linux stores. They never retry by themselves. Their pages use the same states and the same words, held in one page module, `src/stopped-first-save.ts`, with the same button handling, focus and announcement as the [set up of writing preferences](../../retain-applicant-writing-preferences/spec.md#set-up-writing-storage-for-a-confirmed-applicant). The pages must not word a state differently. Not built yet: see [tasks](../tasks.md).

Opening a page, reading and **Check** write nothing in any state. An action is one deliberate press. It never carries words which were typed before the stop.

## The states

`{record}` is "report", "private note" or "followed company". `{records}` is "application reports", "private notes" or "followed companies".

| State | Text | Button | Status line |
| --- | --- | --- | --- |
| Set up again | "The first save did not finish, and Kareero found no saved {record} for this profile. Setting up again prepares empty storage on this computer. You can then enter it again. Nothing already saved is changed." | **Set up application reports again**, **Set up private notes again** or **Set up followed companies again** | "The first save did not finish." |
| Finish the first company | "Your first company was saved, but the list was not finished. Finishing opens the list with that company and does not follow it a second time." | **Finish the interrupted save** | "A save did not finish." |
| Later save not ended | "Kareero stopped while saving. The change you were saving was not saved and will have to be entered again. Your earlier records are unavailable until that save is finished." | **Finish the interrupted save** | "A save did not finish." |
| No storage | "This Career profile has no storage for {records}. It was confirmed with an earlier Kareero version, or Kareero stopped while confirming it. Nothing saved is removed." | None | "{Records} are not set up." |
| Cannot be used | "Kareero found storage for this record that it cannot use. It was left unchanged." | None | "{Records} cannot be used." |
| No answer to a set up | "Kareero could not confirm the setup. You can try again." | The same button | "Setup is not confirmed." |
| No answer to a finish | "Kareero could not confirm that the save was finished. You can try again." | The same button | "The finished save is not confirmed." |

Followed companies has no "No storage" state: its storage is made by the first follow.

Followed companies adds one sentence beside its set up button when the action writes a [new log entry](../../follow-companies/contracts/company-shelf-reader.md#set-up-again-entry-version-2): "An earlier version of Kareero cannot open this Career profile afterwards."

While an action runs, its button keeps its place, ignores further presses and reads "Setting up application reports again…", "Setting up private notes again…", "Setting up followed companies again…" or "Finishing the interrupted save…". After success the page reads the store again and shows its ordinary content, and the status line reads "{Records} are set up again.", after finishing the first company "The interrupted save is finished.", and after finishing a later save "Your earlier records are available again. The change you were saving was not saved. Enter it again." A later save is finished only by undoing it, so no page may say that it was saved. Focus moves to the button or to the page heading when the person has not moved it elsewhere.

An action can succeed and its reply be lost, so the same button may be pressed again. A repeated set up or finish on a store which is already complete changes nothing, answers as a success and shows the store's content. It appends no second log entry and cuts no journal.

"No storage" is shown only when the store's owner record, marker, database and journal are all absent. A missing record beside any of the other three is "Cannot be used".

"Set up again" says that Kareero *found no saved record*. It never says that nothing was ever saved.

## What these states replace

Today a page which cannot be read says that it can stay unavailable in this version after a stop during a first save. Once a page has these states it removes that sentence, and the sentence about a profile confirmed with an earlier version. When Kareero cannot establish a state, for example because another process holds the account or the applicant cannot be verified, the page keeps its ordinary "unavailable" message and offers nothing.

## Acceptance

| Criterion | Verification |
| --- | --- |
| Each state shows exactly its text, button and status line, on all three pages. | Renderer tests of the shared module (`src/stopped-first-save.test.ts`) and of each page. |
| The action is offered only in its state, one press sends one request, and focus and later reading stay with the person. | The same renderer tests with native buttons, a delayed reply and a repeated press. |
| After a later save is finished, all three pages say that the change was not saved and must be entered again. | Renderer tests of the shared module and of each page compare the sentence before and after the press. |
| A press after a lost reply of a successful action changes nothing and shows the content. | The renderer tests with a lost reply, and the native cases comparing every byte after the second press. |
| Opening a page in any state sends no write. | The native cases compare every byte before and after opening. |
