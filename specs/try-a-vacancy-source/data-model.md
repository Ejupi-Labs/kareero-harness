# Trial data and states

All records below exist only for the open comparison. The [format](contracts/source-trial.md) defines validation and ordering.

| Record | Content and lifetime |
| --- | --- |
| Draft | The current mode, supplied definition or source name, and sample pages. Discard on leaving. A visible change invalidates any running or completed result. |
| Definition | Schema, name, declared publisher, platform, submitted version, preview capability and a mapping from five canonical fields to distinct property names. Authorship is unverified for all supplied text. |
| Trial | One deliberate activation and its owner. Only the same live mode and unchanged draft can display its result. Reading ownership is separate from view ownership. |
| Opening | Exact source and id in this trial. Holds distinct observations in first-appearance order. |
| Observation | Exact title, employer, location and status with a list of page and item positions. Same values add a position. A different value adds an observation and makes the opening disputed. |
| Coverage | Complete, partial or unavailable. Counts refer to checked pages only. A complete empty page can have zero openings. A stopped prefix may also contain zero. |
| Diagnostic | A bounded reason, field or page and optional item. Enough information to correct the input without echoing the rejected contents. |

The initial state is empty. A submitted trial becomes pending. A settled result is one of a checked preview, a checked prefix with a reason, an unavailable source, a correctable invalid submission or an unavailable comparison service. Only a complete or partial preview has checked rows. An empty first page with no definition cannot supply a generated mapping. A supplied definition on that page can show a complete empty result.

A preview grants no durable identity to any opening. It has no chosen goal, application authority, live provider, registration, schedule, stored consent or implied employer identity. A reader who copies the generated definition can paste it into a later trial as supplied text.
