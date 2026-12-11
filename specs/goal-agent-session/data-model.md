# Data model for saved manual opportunities

## Existing manual listing record

The canonical `ManualListing` record remains in the manual listing store. A newly saved entry may be unassigned. Explicit linking sets its goal. Only the exact saved link admits the record to the current goal's shared search and detail. The record remains readable after reopening the same profile.

| Existing field | Meaning |
| --- | --- |
| `listingId` | Native canonical lowercase UUIDv4. |
| `goalId` | Nullable native goal ID in storage. Scoped detail requires an exact non-null match to the requested existing goal. |
| `title`, `employer` | Retained title and optional employer, used for the current search predicate. |
| `url`, `excerpt` | Literal saved posting URL and optional excerpt. These fields are displayed as text in local detail. |
| `enteredAt` | Native stored entry timestamp, distinct from link time and publisher observation. |

## Existing saved vacancy summary

A manual `Vacancy` summary uses `id = manual:<listingId>`, `provider = Manual`, the retained title and nullable employer, and `observedAt = enteredAt`. URL, excerpt and goal ID are absent from this projection. The source-qualified identity is distinct from provider and Browser Inbox identities even when assertions about the listing look alike. The same summary shape is used for persisted search results and bounded model output. Search still records the local goal session result through the existing revisioned update.

## Detail lifetime

The native read authorizes one goal and listing pair. The renderer verifies that pair on response and uses it only for the current inspection. Back returns to the saved-results view. The open detail is view state. This change adds no table, schema migration, saved detail selection or authority state.
