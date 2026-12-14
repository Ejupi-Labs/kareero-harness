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
