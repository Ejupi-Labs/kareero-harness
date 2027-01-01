# Data Model — Followed companies

The names below identify logical records. Keep active native proof opaque and separate from persisted identifiers. Public origins do not widen local access to retained evidence. [Native contract](contracts/followed-company.md)

## CompanyIdentity

| Field | Constraints |
| --- | --- |
| `id` | Stable, non-reused native company identifier within the applicable local ownership scope. |
| `identityProof` | Attributable organization name, named source authority, corroboration and distinctions. Include jurisdiction, organization identifier, official website/careers provenance when established. Preserve uncertain equivalence and each original proof. |

Persist identity only from an attributable reviewed source. Within a native applicant scope, only positive equivalence may select an existing identity. Homonyms, an approximate URL, a shared domain or a board tenant alone cannot join records.

## GoalFollow

| Field | Constraints |
| --- | --- |
| `id` | Stable native association identity. |
| `ownerScope` | Applicable applicant and verified local profile. Required and resolved natively. |
| `goalId` | Exact verified saved goal in that ownership scope. Required. |
| `companyId` | Required exact `CompanyIdentity.id` within the owner scope. |
| `reason` | Required nonblank private text supplied for this association. A replay preserves the winning text. |
| `reviewedObservationId` | Required immutable observation bound to the initial reason and reviewed company. |
| `currentObservationId` | Required successful current evidence pointer within this association's observation history. Initially the reviewed observation. |
| `checkStatus` | Last admitted Check disposition for this association. A failed or cross-company Check can report current uncertainty while retaining the prior pointer. A stale contender changes neither pointer nor disposition. |

Uniqueness is `(ownerScope, goalId, companyId)`. Another authorized goal may create its own association and reason. A source Check for one association leaves other associations and their current pointers unchanged. The expected native evidence-state version binds the current observation and Check disposition before advancing either.

## OfficialObservation

| Field | Constraints |
| --- | --- |
| `id` | Stable immutable native observation revision identifier. |
| `companyId` | Required exact company for which the source was attributed. |
| `sourceEvidence` | Bounded original source and eligible final URL, named publisher, observation time, optional publisher date, exact attributable excerpt, digest and provenance. Old evidence remains readable with its original dates. |
| `channel` | Optional exact unsolicited application channel, instructions, scope and supporting saved excerpt from this revision. Without qualifying evidence project the channel as unknown. |

Use an association-scoped history of exact observation references. An explicit Check with identical evidence does not append another observation. Failures or uncertain attribution may retain a non-evidentiary Check disposition and never rewrite old evidence.

## FollowOperation

| Field | Constraints |
| --- | --- |
| `requestId` | Unique opaque request identity within the owning scope for matching the originally confirmed action. |
| `intent` | Bound to exact applicant/profile, saved goal, reviewed company and source result, and frozen reason. Reuse with changed intent is held. |
| `outcome` | A Saved result points to the exact association and commits with the effect. An Already followed result requires evidence of the original request's decision against an association present at that time. A later same-key row establishes only its own outcome. Positive absence requires authoritative settled scope and original intent. Missing or uncertain evidence stays held. |

A durable committed receipt can be read under later authorized entry to the same scope. The native entry generation and unconfirmed form are transient. Complete restart can recover committed associations and receipts, and never treats loss of an uncommitted transient form or scope proof as a positive absence result. Keep reason and authority out of source requests, unrelated feature records and telemetry.

The [live retry choice](contracts/retry-the-original-follow-after-a-local-check.md) belongs to one native submission in that entry. Retain the original deadline, attempt identity and distinction between still running, definitely stopped before effects, possibly written and verified receipt. Only the definite stop plus an authoritative Check can yield a fresh one-use choice. Neither this choice nor the no-write finding is a new stored outcome.

## NativeCompanyStoreLifecycle

This is native owner metadata, separate from `CompanyIdentity`, `GoalFollow`, public observations and exact Follow outcome. It is not a renderer token or a feature row that can prove its own ownership. T003A recognizes positively qualified lifecycle evidence on the existing-only path; T003B establishes it under separate explicit approval and exclusive custody. The [canonical reader contract](contracts/company-shelf-reader.md) fixes the exact known framing, additive original-registry table and minimum durable production company schema, stable relational joins, bounds and typed shelf projection. The separately approved writer will populate that same core format; no qualification-only persistent fixture schema may stand in for it.

| Field | Constraints |
| --- | --- |
| `featureKind`, `formatVersion` | Dedicated company lifecycle and explicitly supported version, retained in both independent account-control extension and corresponding original enrollment registry extension. Unknown or partial definitions hold. |
| `originalEnrollment` | Exact verified account-control and immutable settlement identities/digest-bound preparation prefix, applicant and enrollment generation, original reserved writing-root witness and exact original registry/pair. Original selection generation is checked at each active admission independently of persistent enrollment ownership. Migration does not change it. |
| `migrationOperation` | Native original operation and independently durable start/completion lineage. Bound to a deliberate qualified first-company review and exact original enrollment rather than current renderer tokens. A new review never inherits another operation's write rights. |
| `state` | Current native lifecycle transition, proved by matching independently durable owner and registry records. No ordinary company data is presented from a transition that is not jointly settled. |
| `namespaceReservation` | The migration records a native-nominated fresh company namespace name under the original verified writing directory, with no physical effect or pair witnesses. Later explicit provisioning binds that name and exact first provisioning operation to separately attributed durable original directory, SQLite main and inactive journal witnesses. Retain intermediate start/created/settled evidence and uncertainty. |
| `schemaVersion`, `settlement` | Exact supported company store schema and pair identity confirmed after actual exclusive prepared-pair connection close. Independent owner and registry lifecycle records must agree. Neither a feature DB header nor an apparent saved row can certify this record. |

| Lifecycle classification | Positive evidence or hold | Semantics |
| --- | --- | --- |
| Unattested | Original first binding may be settled but has no matching migration/lifecycle evidence | Unavailable. The separately approved migration may begin only with the exact positive original v2 proof, deliberate applicable review and no contradictions; absence never declares NeverUsed. |
| Migration started, incomplete or disputed | Independent original migration start or one-sided extension state without jointly settled closure | Held. No company store initialization or NeverUsed credit. Only an independently eligible exact deliberate continuation can resolve the recorded operation. |
| NeverUsed | Matching independently settled migration, native-nominated name and exact verified owned root, no provisioning start or namespace effect, and existing-only verification finds the nominated directory absent | Positive unused status. Passive shelf may be empty; first effect separately demands a current deliberate Follow authorization. |
| Provisioning | Original durable reservation/start and zero or more matching created-object witnesses; no accepted Ready settlement | Held or unconfirmed. No reclassification as NeverUsed if any effect may have begun, except by the person's own [set up again](contracts/followed-company.md#finish-or-set-up-again-after-a-stopped-first-follow) (not built yet) while no company was committed. Retain individual durable receipts even when only some objects were created. |
| Ready | Matching jointly settled original namespace, prepared pair and supported schema proof, independently qualified after actual connection close | Read exact owning goal data or a genuine empty list. A Ready empty store is not a receipt for an originally attempted Follow. Subsequent content mutations require separate write authorization and original request outcome. |
| Damaged or obsolete | Missing or mismatched independent control/registry lineage, unexpected file/peer, changed physical namespace, unsupported schema, known rollback, or failed original rejoin | Unavailable/held. Never retry provisioning, merge, repair, adopt or assert empty from the damaged state. |

T003B extends the original enrollment authority by keeping its original settlement and digest-bound preparation prefix unchanged and introducing a separate bounded lifecycle section whose transitions agree with a versioned additive table in the actual original enrollment registry. This preserves current v2 identity and first selection; both existing and newly enrolled first applicants use the same deliberate migration path. Exactly one lifecycle identity per original applicant enrollment and feature is allowed. All supported transitions are forward-only, with one exception which is not built yet (see [tasks](../finish-a-stopped-first-save/tasks.md)): that set up again adds a log entry which abandons the unfinished attempt and returns the registry row from `provisioning` to `never_used`. Duplicate probes and passive Check never advance or recreate lifecycle state. A one-sided lost extension, missing original, competing reservation or unknown version cannot fall back to unattested creation. A complete indistinguishable cold restoration of all authoritative originals has no claimed detection absent separate monotonic proof. The migration and durable provisioning contract explicitly governs how incomplete attempts are held and separately recovered.

## Recheck the official page on the selected Direct detail

[Check the saved official source](contracts/check-the-saved-official-source.md) adds one short-lived opaque handle for the current detail, bound to the exact original saved company and observation, status, applicant, goal and physical evidence. Keep it separate from stored IDs and earlier approved history positions. A corroborated change preserves the first observation and advances only this association. A disposition-only result keeps the old observation date. No implicit check or extra Follow decision is stored.
