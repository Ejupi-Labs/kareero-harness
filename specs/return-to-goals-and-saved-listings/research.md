# Design decisions · Saved work on the desktop

[Scope](spec.md) · [Plan](plan.md)

## Put the next decision first

At 600 × 480 a confirmed goal’s Open action can fall below creation and setup. A title-only goal spends much of the first screen on an empty aim. Use the established paper palette and artwork with one prominent relevant action. Keep Today and Settings in the existing header. A new sidebar would consume the compact reading width and introduce destinations beyond this change. Preserve separate confirmed and recent records because [opening a goal](../001-local-career-goal/data-model.md) does not update recency.

## Make source status local

[The Panta shelf](../../src/vacancy-search.ts) describes its own result as all saved vacancies. Browser and manual groups first read when expanded. A linked browser item can therefore be hidden under an empty claim. Read each local collection once when the confirmed goal opens, showing independent summaries and accessible expansion. Reuse the same bounded readers and their source-specific actions. A combined total would be unreliable before pagination completes. [Agent search](../../src-tauri/src/goal_agent/tools.rs) remains a separate bounded combined operation. Its normal failure on an unreadable source must remain visible.

## Keep the outcome close to the control

The inbox currently places its status before lengthy evidence and moves focus to Back below it. The manual flow similarly separates its result from Return. A narrow manual form can focus a title input while leaving its label above the visible area. Group the outcome, affected item, verified destination and continuation before the long detail. Reveal a field together with its label. A transient toast or fixed footer would obscure text or leave the next action disconnected from the result.

## Inspect without selecting

The [Agent](../../src/agent-session.ts) already opens an exact manual record. A browser result can instead lead straight to Use, which changes session selection. Add a separate inspection action using the current goal’s [browser reader](../../src/browser-listings.ts). Read the linked collection on deliberate inspection and resolve one exact identity. A title, URL or pending inbox match cannot establish the link. A new native endpoint, expanded model summary and duplicate evidence store are unnecessary.

## Keep recovery specific to the action

A goal’s unresolved creation may repeat its original idempotent request. A manual Save or Link uses its own existing recovery record. The browser assignment check reads the chosen goal and pending slot. A saved search updates the goal session. A single generic Retry handler would blur these effects. Preserve the different controls, including withdrawal before leaving a pending search, and retain the live editor across unrelated layout changes.

## Distinguish the saved step

On a reopened goal, the former “Saved with Panta” group could say there were no saved references directly above “Saved Panta vacancies”. The person may have started from a source to verify and reached a decision on an official posting without ever saving a search reference. Name the two stages in their respective headings. Combining their counts or copying the decision into search would change the meaning of the underlying records and could expose an inappropriate action.
