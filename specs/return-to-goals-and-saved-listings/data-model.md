# Record identity and view state

These are existing domain constraints and temporary presentation state for the [desktop interaction](contracts/desktop-interaction.md). The names below describe the concepts used in [tasks](tasks.md). They introduce no new stored fields.

## Goal

| Field | Rule |
| --- | --- |
| `Goal.identity` | Use the saved goal ID. The timestamp and title distinguish displayed rows. A same-title goal is a different destination. Opening a record never changes stored recency. |
| `Goal.input` | Preserve the [goal rules](../../src/local-goals.ts). A title is required, one line up to 200 characters. Aim is optional up to 2,000. Retain raw draft text for editing and the exact normalized request for uncertain replay. |
| `Goal.validation` | Show at most the reported field problem. Recheck that field against its own local rules after a changed value. Retire a server response for the superseded value. A different field or identical input cannot dismiss it. Preserve all unrelated status, conflict and uncertain save states. |
| `Goal.return` | Draft, recent read, last known, separately confirmed save and earlier pages have distinct roles. Coalesce matching saved IDs only. Preserve the existing page cursor and invoking control. A draft survives in the current open app only. |

## Collection

| Field | Rule |
| --- | --- |
| `Collection.scope` | Bind one current goal ID, source and current read. Each local reader owns its loading, ready, empty, failed and, where paginated, partial state. Never mix unassigned and goal-linked rows. |
| `Collection.page` | Preserve successful pages and the exact continuation on failure. Count only returned records. With a continuation identify the count as loaded. Reject stale, repeated or wrong-scope pages. |
| `Collection.provider` | The [native list](../../src-tauri/src/vacancy_store.rs) contains both Panta and official campaign observations. Validate the entire result against the requested goal, saved ID, lead, timestamps, state, errors and any previous observation. Accept `Panta` without official evidence and `official_campaign` with a well-formed [official source](../../src-tauri/src/vacancies.rs) including authority, tenant, posting, verification ID and three digests. Keep exact identity validation native. Unknown providers, inconsistent source shapes, malformed or wrong-goal rows make this read unavailable. After validation return only Panta rows to the Panta group, in supplied order. Official rows keep their own Agent and shortlist provenance. |

## Listing

| Field | Rule |
| --- | --- |
| `Listing.browser` | Match the commit receipt ID, operation ID and payload SHA-256 together using [sameListing and browserAssessmentId](../../src/browser-listings.ts). Preserve the original observation, including source, listing ID, URL and read time. Pending is unassigned. Link targets that triple and the selected goal. From Agent the only eligible option is a successful fresh read of the exact session goal. Today and ordinary goal entry use the existing paged chooser. |
| `Listing.manual` | Preserve [manual review and equality](../../src/local-manual-listings.ts). Keep the reviewed title, full HTTP or HTTPS URL, optional employer and excerpt within the existing 200, 2,048, 200 and 4,000 character bounds respectively. Save uses the original listing ID plus reviewed input. Link also requires the exact original entry time, unassigned observation and chosen goal ID. |
| `Listing.recovery` | Manual Save and Link retain their existing tagged recovery data and refusal handling. Browser assignment checks retain the exact item and choice in memory for this run of the application, until the person has [seen it confirmed](contracts/desktop-interaction.md#return-to-an-unconfirmed-browser-assignment). An unreadable or different record cannot confirm the requested link. A recovery check before first dispatch may release that original action only when local recovery is ready and no other pending action takes precedence. No new cross-restart draft or assignment token. |

## Search

| Field | Rule |
| --- | --- |
| `Search.query` | The goal session’s submitted terms and current input can differ. Local search may record its ordinary session result. Inspection and Back cannot record a new selection. Retain the [saved search predicate](../../src-tauri/src/goal_agent/tools.rs), including blank for recent, up to 150 characters and all terms matching title or employer. Reuse the original request and expected revision when required by existing recovery. |
| `Search.results` | Search all eligible linked sources, newest observation or entry first, then ascending source-qualified ID on ties. Show up to 20 combined results. Distinguish a preserved selection outside the result set. An unreadable required source fails the combined search. Prior results retain their prior attribution. |
| `Search.detail` | Manual summaries use `manual:<listingId>`. Resolve with the active goal’s manual detail reader. Browser summaries use `browser:<receipt>:<operation>:<digest>`. Resolve against the active goal’s linked browser records. Require one matching source identity and agreement with the retained summary’s title, employer and observation time. Withhold missing, ambiguous, mismatched or other-goal detail. Keep full fields local. |
| `Search.return` | Preserve the originating goal, session, result identity, action, search terms and visible row position for the current view. Prior selection, packet and assessment are independent. A missing originating action falls back to the results heading. No search detail, focus or scroll preference is persisted by this change. |

## Interaction

| Field | Rule |
| --- | --- |
| `Interaction.owner` | A live route, active goal where applicable, current interaction and exact target determine whether a result can update the view. Later keyboard focus, selection, editing or deliberate scroll independently supersede the corresponding automatic restoration. A stale response cannot replace a newer state. |
