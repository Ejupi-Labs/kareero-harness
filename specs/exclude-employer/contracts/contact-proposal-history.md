# Contact proposals after employer reinstatement

This component answers one question. When a worker picks up an earlier proposal, did the applicant exclude this employer for this goal after that proposal was authorized? A person can briefly exclude and then reinstate an employer while a worker is asleep. The current list alone cannot answer that question.

The [interaction contract](employer-exclusion.md#active-discovery-and-final-eligibility), [data invariants](../data-model.md#invariants) and [acceptance matrix](../acceptance-matrix.md) govern the complete feature. This step implements the decision shared by discovery and delivery within the native feature. It covers part of FR-002–FR-004, FR-006, FR-008 and FR-010. Ordinary access stays unavailable while the native owners are being integrated.

## Inputs and responsibility

Use one verified applicant in the original profile, a goal belonging to that applicant, and the stable employer proved for that particular posting or proposal. The owning services must verify the live entry and its generation, the official attribution and the current policy read. The comparison receives bounded native identities from them. Never select by display name, mailbox, shared domain or posting tenant. Distinguish an unresolved employer under a readable scope from unavailable authority. Carry no private note, message, destination, renderer payload or authorizing secret.

The policy owner provides an original store lineage, its current ordered revision, a history floor and complete applicable decision intervals. Opening takes effect at its revision. Closing takes effect at its own later revision. Preserve a matching decision that began before the floor whenever it is still effective. A floor describes the earliest proposal revision for which the owner can prove uninterrupted coverage. It is independent of wall time, note edits, source freshness and delivery debits.

A proposal stamped while the policy is clear binds the exact original authorization or proposal, applicant and profile, goal, employer, lineage and policy revision. Store that evidence with the original proposal when delivery integration is ready. A retry or a worker waking up must carry the original stamp unchanged. A missing stamp or earlier unproved authorization cannot acquire a fresh one by resuming. A fresh proposal requires a separately verified new authorization.

## Decision and ordering

1. Hold on absent authority, invalid owner or malformed evidence. Reject out-of-range or reversed revisions, impossible floors, duplicate decision identities and overlapping decisions for the same exact scope. A goal-specific decision and an applicant-wide decision may coexist. Changing the original proposal, target or lineage invalidates its comparison.
2. On current reads, take the union of active matching scopes. Applicant-wide includes future goals for the same applicant. A decision about another employer, applicant or unrelated goal must have no effect. Report a match as excluded and refuse a new proposal stamp. An unresolved employer requires confirmation. Unavailable authority never reads as an empty list.
3. At a delivery check, a current applicable exclusion blocks contact. To report that the policy is clear for an existing proposal, also require a stamp inside the complete history range and no applicable exclusion since its original revision. A matching closed interval that ended after that revision requires a fresh proposal. A valid new proposal at the closure revision or later can pass that comparison if no other exclusion applies. An older gap or future revision must hold.
4. A result that the policy is clear supplies no permission to contact anyone. Discovery still applies its own eligibility and bounds. Delivery still checks current authorization before claim and again under the guard that orders the first consequential handoff. Retain the original attempt and accounting after claim. Never create an attempt or debit in this comparison.

## Component verification

Use the native fixture with two applicants, two goals and verified namesakes sharing an origin. Exercise the same comparator for current and queued checks. Include controlled histories and iterate over both overlapping scopes and both orders of closure.

| Observation | Expected outcome |
| --- | --- |
| The applicant excludes a verified namesake in one goal | Only that employer and goal are covered. An applicant-wide decision covers both goals and a subsequent third goal. The other applicant remains independent. |
| A decision in each scope is active | Closing one leaves the other effective. An earlier or foreign decision cannot close a successor or a different scope. |
| A worker sleeps through exclusion and reinstatement | The old proposal requires a fresh proposal even if no worker ever observed the active exclusion. A newly authorized proposal can pass the policy comparison. Replaying the original remains blocked. |
| An unrelated goal or namesake is excluded and reinstated | A proposal outside the affected scope remains unchanged. A closed applicant-wide interval invalidates older proposals in both covered goals. |
| The owner, goal, employer, proposal or lineage changes, history is incomplete, a revision is invalid or a decision conflicts | The comparison cannot clear the affected proposal. Include exact floor and closure boundaries and incomplete identity evidence. |
| The command has no integrated authority | Existing native access tests continue to report unavailable. The comparison runs without file access, IPC, a live account, a provider or a delivery call. |

Record the native tests, build checks and whole-source review against the same candidate. These controls do not establish durable storage, proof of sender entry, receiver arrival, restart behavior or ordinary access on any platform. Keep those conditions open under AC-01 through AC-11.
