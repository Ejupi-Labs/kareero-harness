# Firefox listing verification evidence

These are witness records. Existing product storage and the v1 envelope retain their current
schema. The [witness boundary](contracts/paired-witness.md) describes how to observe the records.

## Run Identity

| Field | Required contents |
| --- | --- |
| `RunIdentity.sources` | Full Harness commit and tree, full Extension commit, and any material verification helper revision. |
| `RunIdentity.artifacts` | SHA-256 for the installed Harness archive, desktop executable, receiver, paired XPI and served fixture response. Record the pinned route and browser build identity. |
| `RunIdentity.isolation` | OS and architecture, ordinary UID and stable disposable home/app-data identity, effective user and fallback registration state, private display and network scope, Firefox session identity and sequential desktop process identities. A cold read requires the same app data in a new normally started process. |

## Listing Custody

| Field | Required contents |
| --- | --- |
| `ListingCustody.delivery` | Original v1 operation ID, committed exchange ID, native commit receipt and canonical payload SHA-256. Carry this tuple through subsequent readback. |
| `ListingCustody.observation` | Source and posting ID, literal URL and original UTC observation time. The full digest includes the preview fields and time in the existing canonical form. Preserve the observed value across both cold stages. |
| `ListingCustody.goalState` | Two distinct saved goals, original pending state, chosen goal, one durable link, exact Browser result identity and a separate matching `manual:<listing-id>` with its own local entry time. Both results belong only to the chosen goal. |
| `ListingCustody.counts` | Trusted Send and Link activations, admitted submissions observed, committed operations and listings, and excluded external effects. Label which counts are directly observed. A deduplicated database row alone cannot establish attempted submissions. |

## Recovery Observation

| Field | Required contents |
| --- | --- |
| `RecoveryObservation.beforeCheck` | Separate disposable case, one trusted Send, independently witnessed commit tuple, and an unconfirmed popup operation correlated to that tuple before Check. Record evidence if acknowledgement was already available, dispatch was withheld, or the state is unknown. |
| `RecoveryObservation.statusReadback` | Same Firefox session after popup closure, original operation and digest, new STATUS exchange ID, original receipt and committed exchange, and point-in-time occupancy as a separate observation. No new submit or listing. |

## Witness Stage

| Field | Required contents |
| --- | --- |
| `WitnessStage.result` | One of `pass`, `failed`, or `incomplete`, with the last observed stage and remaining prerequisite when incomplete. |
| `WitnessStage.evidence` | Measured method, applicable run identity, evidence reference, sanitized outcome, evidence limitations and cleanup disposition. Identify a controlled diagnostic by its own method and retain exact private values only within the authorized test scope. |
