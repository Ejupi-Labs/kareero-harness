# Data model for local applicant enrollment

The [first committed registry format proposal](contracts/registry-record-format.md) specifies how recognized earlier preparation records, exact physical custody and the writing-namespace intent join the first binding, current selection and original receipt. The proposed format requires independent review before implementation.

## Retained native records

| Record | Fields and meaning | Custody and uniqueness |
| --- | --- | --- |
| Applicant profile | Opaque native applicant ID, display name, local discriminator, writing namespace identity | The native owner allocates the ID. Labels support recognition and may match between applicants. The supported workspace gives each live profile a distinguishable label and distinct writing namespace. |
| Enrollment binding | Applicant ID, ordinary principal witness, app-local workspace identity, held enrollment registry identity, writing-root identity, enrollment generation | The complete tuple is required for authority. A confirmed binding's enrollment generation persists through a matching restart. Substitution or missing proof does not rewrite it. |
| Active selection | Workspace's active binding reference and current selection generation | Selection changes only by deliberate native authorization. A distinct transition advances the generation even when returning to an earlier binding. A fresh same-current decision and matching cold readback preserve it. |
| Provisional namespace intent | Original request, approved intent, target applicant, principal, workspace and registry identity, expected current context, held parent and exclusive proposed namespace; confirmed creation identity and empty state when proved | Persist this non-authorizing record before a separate create. Only the original request can complete it after native custody proof. Interrupted identity capture holds. Check cannot install, repurpose or delete it. |
| Confirmed operation | Opaque request reference, operation kind, exact original enrollment/selection intent and context, native owning binding relation retained at admission, terminal outcome and immutable receipt when committed | Concurrent identical requests converge on the same original result. The ordinary recovery entry resolves this native owner relation independently of any supplied receipt reference. Current selection remains unchanged, and a sibling, substitute or different intent with a reused reference is refused. |
| Native scope witness | Actual principal kind and protected identifier, held workspace, registry and writing-root identities, actual opened-object identity and transaction custody or proven replacement exclusion, current binding and selection generations | Re-resolve at each dependent boundary and serialize selection with consequential writes. Raw witnesses remain native. Renderer readback receives the local label, limited status and opaque references. It compares an already delivered result with the still-current native scope before disclosure. |
| Legacy material | Existing goal and original document, fact or material identity, version and bytes | Enrollment does not alter this record or use its identifiers to authorize writing. Original read paths keep their existing storage guards. |

## Outcomes

| Native outcome | Meaning | Permitted action |
| --- | --- | --- |
| New separate applicant available | A verified workspace can reserve and exclusively create a distinct new writing namespace. The operation has no authority over earlier data. | Review the new scope and deliberately confirm one eligible request. |
| First-use history unproved | An absent registry and leaves could be legacy absence or complete loss of an earlier binding for the existing scope. | Keep that scope held and ordinary historic reads intact. A newly authorized separate scope is eligible only with verified independent custody and zero inheritance. |
| Provisional or unconfirmed | The exact outcome, held identity or required proof cannot yet be established. | Offer passive Check or return. Retain the original request. Proceed only on proved matching original provisional custody or proved eligible absence. |
| Confirmed and current | All identity predicates match and the original committed receipt is verified for the current selection. | Use the exact scoped binding where separately authorized. |
| Confirmed historical | The exact receipt is positively attributable to its owning scope and original enrollment. The historical selection may be superseded. | Passively show the bounded original outcome. Keep active context and all generations unchanged. |
| Proved absent | The exact attempted transition is positively absent within the matched scope. | A deliberate same-request retry is available only after showing fresh revalidated proof. |
| Refused | A known mismatch or conflict defeats the requested operation. | Explain the safe local route and preserve existing authority and records. |

A shared receipt carries local aliases and categorical outcomes or counts. It excludes raw effective UID/SID, real labels and paths, credentials, material contents and personal writing. A missing count remains unavailable.
