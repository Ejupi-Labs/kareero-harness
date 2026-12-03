# Goal agent session contract

## Renderer boundary

Commands take an `input` object. Properties use camel case. Native enum values use snake case. Mutations use `{ goalId, requestId, expectedRevision, ... }`. IDs are native validated UUIDs. The initial revision is `0`. Mutation responses contain the current session snapshot. A repeated request ID with equal input returns the current snapshot before checking a stale expected revision. A request ID changed to carry another action or different input is rejected. Rendering code ignores responses for a goal that is no longer active.

| Command | Input beyond the common fields | Meaning |
| --- | --- | --- |
| `get_goal_agent_session` | `{ goalId }` only | Load the session or its unsaved initial state. |
| `update_goal_agent_session` | `action` from the table below | Change local session state, run a local tool or record a decision. |
| `send_goal_agent_application` | `applicationId`, `mandateId` | Claim and send the reviewed application through the selected connected account. |
| `reconcile_goal_agent_application` | `applicationId` | Check the original uncertain attempt through the same connected account. |

| Update action `kind` | Fields | Meaning |
| --- | --- | --- |
| `save_context` | `note` | Save the per-goal session note. |
| `search_saved_vacancies` | `terms` | Search saved vacancies for this goal. Terms can be empty to show recent saved vacancies. |
| `record_vacancy_search` | `vacancyId` | Join a saved vacancy from the existing provider review flow to the goal session. A bare external result or unapproved connector request cannot be adopted. |
| `assess_vacancy` | `vacancyId` | Read the saved vacancy and existing goal assessment choices, and return source-bound findings or indicate that review is needed. |
| `prepare_materials` | `vacancyId` | Start the existing native packet flow and show its confirmed evidence references. |
| `use_reviewed_packet` | `vacancyId`, `packetOperationId` | Bind an exactly saved native packet version to the session. |
| `review_application` | `accountId`, `recipient`, `subject`, `body` | Prepare a review using the selected saved packet. Account display information comes from the connection, and the recipient is entered or confirmed by the person. |
| `approve_application` | `applicationId`, `reviewDigest` | Record an exact one-use mandate. |
| `revoke_application` | `applicationId`, `mandateId` | Revoke authority before dispatch is claimed. |
| `save_followup` | `applicationId`, `note`, `reminderOn` | Update a confirmed application's local follow-up. Use `null` to clear the reminder. |

The snapshot contains `goalId`, `revision`, `context`, `plan`, `events`, `vacancies`, `assessment`, `packet`, and `applications`. Context contains the `note` and `selectedVacancyId`. Each plan step contains `id`, `label`, `status` and `detail`. Step IDs are `search`, `assessment`, `materials`, `mandate`, `delivery`, and `followup`. Step statuses are `ready`, `pending`, `complete` and `blocked`. Empty assessment and packet values are `null`. Events contain `id`, `kind`, `detail`, and `createdAt` in UTC, and carry no raw provider errors. Applications include `id`, `status`, `reviewDigest`, `review`, `mandateId`, `receipt`, and `followup`. Delivery states are `review`, `approved`, `revoked`, `sending`, `sent`, `not_sent`, and `uncertain`. On reload an unfinished delivery claim must be treated as potentially dispatched. Errors use a bounded `code` value and may include the current `revision` for a stale request.

## Connector boundary

Local research reuses the saved vacancy and assessment services. External research uses the existing reviewed provider flow. That flow owns per-request consent and writes the native vacancy with its source evidence. Session commands adopt the saved evidence by goal and vacancy ID. Configuration or access to a model/provider does not grant transport authority for unrelated tools.

The Gmail adapter accepts a native account identifier and an immutable message assembled from the approved review. Its input includes the stable attempt identifier, a native-generated RFC Message-ID, one recipient, subject, body, and named attachments from the exact reviewed packet. It resolves the configured account and authorization before touching the transport. It never prompts for authorization within an already approved attempt or redirects to another account. The same account is required for reconciliation. The adapter returns a closed result with `Sent` plus an opaque provider reference, `NotSent` only with affirmative evidence of rejection before possible submission, or `Uncertain`. A lookup that finds no exact matching sent message returns `Uncertain`. The connector does not submit during lookup. The native session never exposes credentials or a generic network command to the renderer or model.

An attempt is durably claimed before the adapter is invoked. An ephemeral in-flight lease only guards overlapping checks in that process. The persisted claim remains authoritative on restart. The worker never resubmits after a lost response. Equivalent logical applications are deduplicated across goals by connected account, canonical posting identity and canonical recipient. A before-submission refusal may be retried only through a newly reviewed application and mandate. Local follow-up writes require a confirmed sent application and never dispatch a message.
