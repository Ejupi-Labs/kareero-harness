# Manual evidence and local authority

## Identity and provenance

Use the canonical saved-search key `manual:<listingId>` with the exact existing listing UUID and a separate existing goal UUID. Reject aliases, extra key components, malformed IDs and posting indexes. Resolve the persisted goal and read the row through `ListingStore::get_for_goal`. No operation accepts pasted source text as proof of that link. Unknown, unassigned and other-goal records give the same unavailable-in-this-goal result. Keep storage failure distinct.

A manual `EvidenceSource` carries a full `manualObservation` using the existing `ManualListing` wire shape. Require agreement of goal ID, title of that goal, vacancy ID, listing ID, listing title and entry timestamp. Use provider `Manual`, reference state `entered`, observation time equal to the original `enteredAt`, and no posting index, provider source, checked timestamp, advertised type, browser observation or official source. The manual object requires its original admitted title, URL, nullable employer, nullable excerpt, original entry time and goal ID. Reject a mixed or corrupted record. Omit the new field in all other serialized sources so pre-existing digests and historical reconstruction remain byte-compatible.

The native evidence revision binds the complete native snapshot. Each review and new effect resolves the current immutable goal link and exact data at the same authority boundary as the existing linked controls. Check the original operation independently on recovery. Require an exact quote from the retained excerpt or leave it unknown. A stored passage is the person's input. Never label it as independently checked. Personal interpretation, constraints and applicant facts retain their original semantics.

## Storage

Use the existing goal-qualified, operation-keyed linked assessment store. Its physical version-three table `browser_assessments` has no provider foreign key. Its name must not determine provenance. Use distinct full vacancy keys and explicit source shape on lookup, decode, replay and history. Preserve the existing version-one and version-two transition rules on a first deliberate Save only. Do not create a provider vacancy, a browser receipt or a second manual copy in either intake store. Continue to accept existing version-three readers and history without changing the schema. Preserve cross-source operation conflict handling. A malformed or ambiguous collision never resolves by row order.

Packets retain the exact source, contribution choices, literal motivation, reviewed documents and operation. Validate the manual identity and the saved review before serving manual history or export. Use only a stable matching operation and revision for Save and Check. Keep old versions readable if a newer fact or assessment exists. Missing, foreign or damaged evidence supplies no new authority.

## Authority

Only the ordinary local person-facing assessment and packet commands admit this new type. Searching or opening evidence cannot issue those commands. Existing `manual_listing_read_only` holds on Agent selection and tool paths remain. In the Agent session the two explicit buttons open the same person-operated editors with the inspected identity, without transmitting evidence to a model or changing selected vacancy, assessment or packet in the Agent plan.

Display no send, application review, address inference or portal action for this local version. Native checks independently refuse use of a manual source or manual packet for delivery, including forged combinations, an earlier approved destination and direct calls without this interface. Refuse before a provider lookup, mail handoff, scheduled action, application claim or portal operation. Permit local preview, save, reopen and explicit file export. A person importing a file independently remains subject to that separate workflow's existing rules.
