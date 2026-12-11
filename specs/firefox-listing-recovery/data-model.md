# Firefox listing verification evidence

These are witness records. Existing product storage and the v1 envelope retain their current
schema. The [witness boundary](contracts/paired-witness.md) describes how to observe the records.

## Run Identity

| Field | Required contents |
| --- | --- |
| `RunIdentity.sources` | Full Harness commit and tree, full Extension commit, and any material verification helper revision. |
| `RunIdentity.artifacts` | SHA-256 for the installed Harness archive, desktop executable, receiver, paired XPI and served fixture response. Record the pinned route and browser build identity. |
| `RunIdentity.isolation` | OS and architecture, ordinary UID, continuous runner and stable disposable home/app-data identity, effective user and fallback registration state, private display and network scope, Firefox session identity and sequential desktop process identities. The stock case records four desktop lifetimes, a normal pre-transfer quit and two normal post-send restarts with the same app data. |
| `RunIdentity.nativeObservation` | Observer, ordinary-user method, scoped start and end around pairing and relevant toolbar actions through native settlement, Firefox lineage, launch disposition, actual receiver identity and mapped UID, manifest path and add-on principal, attributable native frame attempts and limits. Leave any unobserved launch, dispatch or exact count incomplete. |

## Listing Custody

| Field | Required contents |
| --- | --- |
| `ListingCustody.delivery` | Original v1 operation ID, committed exchange ID, native commit receipt and canonical payload SHA-256. Carry this tuple through subsequent readback. |
| `ListingCustody.observation` | Source and posting ID, literal URL and original UTC observation time. The full digest includes the preview fields and time in the existing canonical form. Preserve the observed value across both cold stages. |
| `ListingCustody.goalState` | Two distinct saved goals, title-only first goal with blank aim and normal pre-transfer quit, original pending state, matching chosen and linked goal ID, one durable link, exact Browser result identity and a separate matching `manual:<listing-id>` with its own local entry time. Both results belong only to the chosen goal. Record any representative prior supported selection or assessment and existing packet and delivery state before normal reopen, before manual inspection and after Back. |
| `ListingCustody.counts` | Separate counts for trusted Send, Check and Link activations, attempted frames by kind, actual receiver launches, distinct admitted exchanges, committed operations, durable listings and excluded external effects. Bind any attempt and launch to the covered interval and retain repeated IDs as separate observed occurrences. An unclassified or uncovered attempt count is incomplete. |

## Recovery Observation

| Field | Required contents |
| --- | --- |
| `RecoveryObservation.beforeCheck` | Separate disposable case, one trusted Send, independently witnessed commit tuple, and an unconfirmed popup operation correlated to that tuple before Check. Record evidence if acknowledgement was already available, dispatch was withheld, or the state is unknown. |
| `RecoveryObservation.statusReadback` | Same Firefox session after popup closure, original operation and digest, related STATUS attempt, launch and new exchange ID, original receipt and committed exchange, and point-in-time occupancy as a separate observation. Record zero further SUBMIT attempts within the covered native interval and zero duplicate listings. |

## Witness Stage

| Field | Required contents |
| --- | --- |
| `WitnessStage.result` | One of `pass`, `failed`, or `incomplete`, with the last observed stage and remaining prerequisite when incomplete. |
| `WitnessStage.evidence` | Measured method, applicable run identity, evidence reference, sanitized outcome, evidence limits and cleanup disposition. For refusal record the grant state, capture readiness and last reachable boundary, including any popup closure. For settled Send and Check record actual focus and remaining status or recovery reachability. Attribute any diagnostic separately and retain private values within the authorized test scope. |
| `WitnessStage.observations` | Named observations within the stage, each with a disposition from the table below. Preserve the stage and journey results separately. |

| Disposition | What the record carries |
| --- | --- |
| `observed` | The measured value or outcome and the evidence reference for its scope. Use a numeric zero only with evidence covering the relevant interval. |
| `inapplicable` | The reason the observation does not apply and the evidence reference that establishes it. Omit the value. |
| `unobserved` | The reason evidence is missing, the last measured stage and the remaining prerequisite. Omit the value and leave the affected claim incomplete. |

For example, covered permission denial with zero receiver launches has an `observed` launch
count of zero and an `inapplicable` actual receiver identity. Cite the same no-launch evidence
for both. If launch coverage is missing, both the count and actual identity are `unobserved`.
SUBMIT attempt counts require their own coverage.

If Firefox closes the popup before the old Send can be reached, record the closure as
`observed` and the activation of that Send as `inapplicable` with the closure evidence.
Dispatch-time refusal is `unobserved`. The stage can report the actual UI invalidation and
its covered attempt count without awarding credit for a dispatch-time refusal.
