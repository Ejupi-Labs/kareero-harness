# Goal agent session contract

## Renderer boundary

Commands take an `input` object. Properties use camel case. Native enum values use snake case. Mutations use `{ goalId, requestId, expectedRevision, ... }`. Goal, request, packet operation, application, mandate, batch and turn IDs are native validated UUIDs. Existing vacancy and connector identifiers retain their original format. The initial revision is `0`. Mutation responses contain the current session snapshot. A repeated request ID with equal input returns the current snapshot before checking a stale expected revision. A request ID changed to carry another action or different input is rejected. Rendering code ignores responses for a goal that is no longer active.

| Command | Input beyond the common fields | Meaning |
| --- | --- | --- |
| `get_goal_agent_session` | `{ goalId }` only | Load the session or its unsaved initial state. |
| `get_goal_agent_choices` | `{ goalId }` only | List locally configured options without contacting a model, Gmail or the vault. |
| `update_goal_agent_session` | `action` from the table below | Change local session state, run a local tool or record a decision. |
| `send_goal_agent_application` | `applicationId`, `mandateId` | Claim and send the reviewed application through the selected connected account. |
| `reconcile_goal_agent_application` | `applicationId` | Check the original uncertain attempt through the same connected account. |
| `authorize_and_send_goal_agent_applications` | `applications: [{ applicationId, reviewDigest }]`, `expiresAt` | Approve the exact bounded list and begin dispatch in the same gesture. |
| `stop_goal_agent_application_batch` | `batchId` | Prevent new item claims. A claimed item can still settle or remain uncertain. |
| `run_goal_agent_turn` | `modelId`, `connectionGeneration`, `instruction`, `contextScope: { includeSessionNote, includeSelectedVacancy }` | Start a conversational turn with the selected model and reviewed connection generation and scope. The scope always includes the saved goal and the instruction. |
| `control_goal_agent_turn` | `turnId`, `action` equal to `stop` or `resume` | Stop at the next checkpoint or explicitly resume a stopped, disconnected or interrupted turn. |

| Update action `kind` | Fields | Meaning |
| --- | --- | --- |
| `save_context` | `note` | Save the per-goal session note. |
| `search_saved_vacancies` | `terms` | Search saved vacancies for this goal. Terms can be empty to show recent saved vacancies. |
| `record_vacancy_search` | `vacancyId` | Join a saved vacancy from the existing provider review flow to the goal session. A bare external result or unapproved connector request cannot be adopted. |
| `assess_vacancy` | `vacancyId`, optional `criteria` in the existing assessment format | Return source-bound findings for the criteria, reuse a current saved assessment, or indicate that review is needed. |
| `prepare_materials` | `vacancyId` | Start the existing native packet flow and show its confirmed evidence references. |
| `use_reviewed_packet` | `vacancyId`, `packetOperationId` | Bind an exactly saved native packet version to the session. |
| `review_application` | `accountId`, `accountGeneration`, `recipient`, `subject`, `body` | Prepare a review using the selected saved packet. Account display information comes from the explicitly selected connection generation, and the recipient is entered or confirmed by the person. |
| `approve_application` | `applicationId`, `reviewDigest` | Record an exact one-use mandate. |
| `revoke_application` | `applicationId`, `mandateId` | Revoke authority before dispatch is claimed. |
| `save_followup` | `applicationId`, `note`, `reminderOn` | Update a confirmed application's local follow-up. Use `null` to clear the reminder. |

The snapshot contains `goalId`, `revision`, `context`, `plan`, `events`, `vacancies`, `assessment`, `packet`, `applications`, `batches`, and `turns`. Context contains `note`, `selectedVacancyId` and `selectedVacancy`. The selected vacancy stays independent of the current search matches. Preparing materials for the selected vacancy preserves an already bound reviewed packet version. Each plan step contains `id`, `label`, `status` and `detail`. Step IDs are `search`, `assessment`, `materials`, `mandate`, `delivery`, and `followup`. Step statuses are `ready`, `pending`, `complete` and `blocked`. Empty assessment and packet values are `null`. Events contain `id`, `kind`, `detail`, and `createdAt` in UTC, and carry no raw provider errors. Applications include `id`, `status`, `reviewDigest`, `review`, `mandateId`, `receipt`, and `followup`. Delivery states are `review`, `approved`, `revoked`, `sending`, `sent`, `not_sent`, and `uncertain`. On reload an unfinished delivery claim must be treated as potentially dispatched. A batch includes `id`, `applicationIds`, `expiresAt` and `status` from `running`, `completed`, `stopped`, `expired`, `interrupted` and `uncertain`. Errors use a bounded `code` value and may include the current `revision` for a stale request.

Connection choices contain `models` with `id`, `generation`, `label`, `destination`, `local` and `accounts` with `id`, `generation`, `label`. A configured choice does not assert current network, credential or account availability. For a selected local model, the native generation represents the persisted selection. Returning to a previously selected model requires a fresh review even if its model identity and port are the same. Resume verifies the original selection generation.

## Conversational turn

The turn ID is the validated request ID of its start, so reopening can recover an admission even when the start response was lost. A turn snapshot includes `id`, `goalId`, `modelId`, `instruction`, `contextScope`, `status`, `modelCalls`, `toolCalls`, and `entries`. Status is `running`, `complete`, `stopped`, `disconnected`, `interrupted`, `budget_exhausted` or `model_unavailable`. Entries contain `id`, `kind`, `text` and `createdAt`, and a scoped tool result when applicable. Manual tools remain available if a model is unselected or unavailable.

The native model adapter receives an immutable, size-bounded transcript projection and a fixed tool catalogue. It can return a bounded reply and typed proposals for `search_saved_vacancies`, `assess_vacancy`, or `prepare_materials`. Each proposal is validated against the current goal, saved source ownership and remaining budget. The native runtime reports tool outcomes into the transcript and sends the results to the same model for a subsequent bounded call. Empty or malformed proposals, excessive output and unavailable connection return fixed refusal or state. Unknown actions are refused and still count against the budget. The closed tool catalogue contains no mail, authority, arbitrary file, URL, shell or connector operation. Tool results, vacancies and mail are serialized as data, never appended as instructions.

At most four model calls and six tool proposals are admitted during a turn. Native limits are 2,000 instruction characters, 32 KiB of input per model round, 8 KiB model response, 4 KiB per tool result, and a requested ceiling of 1,024 model output tokens per call. Main-command timeouts and interruption count an already admitted model call even when no response is received. Persist the admitted call and each completed local tool before continuing. On stop, drop late model output and preserve completed work. Resume starts from the last saved result on the same selected connection, with the original scope and remaining budget. A resumed item cannot repeat a dispatch attempted by another process or a completed tool.

## Connector boundary

Local research reuses the saved vacancy and assessment services. External research uses the existing reviewed provider flow. That flow owns per-request consent and writes the native vacancy with its source evidence. Session commands adopt the saved evidence by goal and vacancy ID. Configuration or access to a model/provider does not grant transport authority for unrelated tools.

The Gmail adapter accepts a native account identifier and an immutable message assembled from the approved review. Its input includes the stable attempt identifier, a native-generated RFC Message-ID, one recipient, subject, body, and named attachments from the exact reviewed packet. It resolves the configured account and authorization before touching the transport. It never prompts for authorization within an already approved attempt or redirects to another account. The same account is required for reconciliation. The adapter returns a closed result with `Sent` plus an opaque provider reference, `NotSent` only with affirmative evidence of rejection before possible submission, or `Uncertain`. A lookup that finds no exact matching sent message returns `Uncertain`. The connector does not submit during lookup. The native session never exposes credentials or a generic network command to the renderer or model.

An attempt is durably claimed before the adapter is invoked. An ephemeral in-flight lease only guards overlapping checks in that process. The persisted claim remains authoritative on restart. The worker never resubmits after a lost response. Equivalent logical applications are deduplicated across goals by connected account, canonical posting identity and canonical recipient. A before-submission refusal may be retried only through a newly reviewed application and mandate. Local follow-up writes require a confirmed sent application and never dispatch a message.
