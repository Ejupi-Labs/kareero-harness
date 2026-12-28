# Try a vacancy source before using it

**Branch** `try-a-vacancy-source` · **Tracking** [Preview a new source](https://github.com/Ejupi-Labs/kareero-harness/issues/89) · [Configurable sources](https://github.com/Ejupi-Labs/kareero-harness/issues/62)

## User scenarios and testing

### I received a source definition (P1)

An independent contributor supplied a definition and two pages of sample vacancies. Before considering them for my search, I want to know what the definition reads and where it loses information.

**Independent test.** From Settings, open **Vacancy sources**. Check a supplied definition with the two maintenance pages in the [walkthrough](quickstart.md). Compare the claimed name, publisher, platform, version, fields and allowed use. See one repeated observation, a location conflict and a separately closed vacancy. Inspect both conflicting values. Change the mapping outside the application and check the new version without rebuilding.

### I have examples for an unfamiliar feed (P1)

I can ask Kareero to create a matching definition from a public example without sharing it with a service. I can try the definition again in a fresh view and send the text to a contributor myself.

**Independent test.** Name the example source, try the hospitality sample and read the generated field mapping. Select and copy the proposed definition. Reopen the trial, use the copied text as a supplied definition on a new page and observe the correct new vacancy. Ambiguous columns require correction. No automatic setup, data retention or account requirement.

### I need to know why coverage stopped (P1)

If my second page is missing, unreadable or incomplete, I can still inspect the first page. I can correct the sample and check again. A page failure cannot mark an opening closed.

**Independent test.** In both modes compare a final unavailable page, a wrong field on page two, a final request for more data and a complete empty feed. Keep a distinct result for each. If the whole input cannot be parsed, show a correctable error and keep the input.

## Functional requirements

- **FR-001.** Offer the local trial from Settings and restore the same Settings action on Back. Preserve the existing return to saved work. Explain the scope before input. Opening, editing, correcting, copying and leaving have no account, profile, collection, model, activation or network effect.
- **FR-002.** Use the [versioned data-only format](contracts/source-trial.md) in both directions. A supplied package is a claim. Only a definition produced during the current creation action is presented as locally generated. Never infer permission or verified authorship from the text.
- **FR-003.** Use a bounded native interpretation of the supplied pages, retain all distinct observations and page positions, report conflicts, distinguish explicit closure and preserve a checked prefix on a later page error. Never merge by title or infer closure.
- **FR-004.** Return an inspectable proposal, one readable outcome and a clear next step. Errors preserve the input and explain where to correct it. Input changes invalidate stale outcomes. Do not speak or focus a late result over another reader.
- **FR-005.** Preserve the [Settings interaction](contracts/reading-the-preview.md) in compact and regular layouts with the keyboard, text selection, assistive technology, both themes and doubled text. Show long strings as wrapping text. Leave native editing shortcuts intact.
- **FR-006.** Keep all examples and results in this trial only. Closing it clears the form and preview. Preserve the original goal, source entries, browser delivery, local search and return destinations. A preview is never a real posting, active plugin or verified source.

## Success criteria

| Result | Independent observation |
| --- | --- |
| SC-001 · A contributor can use the format independently | The two distinct synthetic formats work unchanged in the installed app. A revised definition and a freshly copied proposal each work with new compatible fields or page data. |
| SC-002 · A reader can reconcile the observations | Each complete five-observation example yields three source-scoped openings, with one repeated observation, one conflicting opening and one unambiguously closed opening. No lost field, site or page attribution. |
| SC-003 · A failure is understandable | A failed second page preserves the three earlier openings. An empty complete page and an unavailable first page never share a success message. Ambiguity, unsupported access and malformed input have recoverable explanations. |
| SC-004 · A later interaction wins | Keyboard, reading, copying and leaving remain usable during a held reply. The original owner hears one outcome including a deliberate repeat. A changed input or retired view receives no late answer. |
| SC-005 · Nothing was connected | An ordinary installed comparison and cold return show the original saved work unchanged. The only new command compares strings. No new dependency, permissions for services, file access or store mutation. |

## Assumptions and next work

The input consists of authorized public examples. This trial covers the first externally authored definition and local generator. A collection grant, scheduled source retrieval, durable inventory, approval or delegation, upgrades and use of the resulting catalog are separate product decisions under the [source parent](https://github.com/Ejupi-Labs/kareero-harness/issues/62).

## Hear the entire answer on a repeated trial

The visible form, focus order and reader must agree about [which mode is active](contracts/reading-the-preview.md#check-the-active-mode-and-a-wrapped-result). I can repeat the same trial after reviewing the answer, hear the full explanation again, then correct the input or copy the generated definition. Inspect the [installed evidence](quickstart.md#compare-real-field-visibility-and-a-spoken-repeat) separately from the form state.

## Hear the first answer and a change of evidence

After I check a new source, I hear the complete [current answer](contracts/reading-the-preview.md#give-the-answer-a-single-arrival) once. This also applies after I change the definition or sample without changing its size. I can distinguish two revisions by their visible field names, publisher, version and actual openings. When I move on during the check, I can return and read that same answer on my own terms.

## See the pending action on a short screen

When I check a sample at enlarged text size, I can see the progress message while I am still waiting at the button. I do not have to scroll past the other actions to discover that the check started. If I have started reading elsewhere, keep my place. The pending state does not become an extra announcement of the settled answer.

## Copy a line while a check finishes

I can drag across one opening ID in **Previous sample openings** while a repeated check finishes. If that opening list is unchanged, copying the selected line yields only that line. A new summary, field mapping or title must not be added to what I selected. Keep my reading position and let me see that the new result is ready without taking focus.

## Hear the changed rows after a long key press

After a held check of two full pages, a person can still change one location and deliberately check again. The same number of vacancies does not mean the result is unchanged. The ordinary reader must get one complete result for that new action and find the changed location, including at enlarged text. Checking that same changed sample again must remain a new action with a single answer. Earlier scrolling continues to suppress only the answer it interrupted.

Keep the desktop responsive while a new long list is prepared. Never display a partially updated list, let a delayed row replace later input, or tell a reader the check is finished before they can inspect its current evidence. Preserve the existing single busy control and one outcome heading. Give keyboard, scrolling, selection and cancellation a chance to take effect while work is outstanding. FR-004 and SC-004 still apply.

## Start a selection using the mouse

While another sample check is pending, I can put the primary mouse button down on a previous opening, pause before moving, then drag and copy an ID. The first click can leave just a caret. If the desktop delivers the mouse press without a preceding pointer event, the previous list still stays in place. Pressing or releasing the original Check key during the selection must not replace the list. When I release the mouse, the answer can appear without moving my selected line or changing what Copy will put on the clipboard, provided the list is unchanged.

This protection begins while the check is still pending and the previous list is visible. A normal click outside the list, a different mouse button or a different pointer must not acquire or extend it. Do not recover a displaced selection by moving focus back or by recreating a selection after the fact. Retain the existing rules for changed lists, a lost session and a later check.

## Hear the first answer on a long sample

When I check a new example with many openings, I can hear the result once, including how to continue, and then read or copy each opening. I get the same service when I check again, whether the details have changed or stayed the same. A visible result with no spoken answer to an uninterrupted keyboard check is a failure.

Keep each opening identifiable by title and ID. Include every observation in the supplied order, including differences, with an explicit employer, location, status and all page and item references. Keep the existing rules for copying exact ranges and leaving the person in control while reading.
