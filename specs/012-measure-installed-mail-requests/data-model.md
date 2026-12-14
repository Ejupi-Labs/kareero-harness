# Data Model: Scoped Mail Request Evidence

These are verification records. The feature adds no product database fields, migration, new authority, or replacement for a native attempt receipt. Mechanism-specific field names may vary while retaining these meanings.

| Record | Minimum retained information | Custody and validation |
| --- | --- | --- |
| Observation run | Schema version, opaque run ID, approved source and build identity, archive and manifest digests, measured OS and architecture, observation route identifier and collector identity | The independent verifier validates before launch. File paths and ordinary account identifiers stay outside the receipt. |
| Process instance | Opaque producer instance, scoped profile identity, effective-user match, executable digest, authenticated process/lifetime identity, role, parent or independently bound worker lineage, monotonic start and close, exit and teardown disposition | Independent process observation corroborates registration. The expected family exists even if no request records arrive. A PID alone is insufficient. |
| Case and operation | Opaque case and operation IDs, producer/run association, phase, monotonic boundaries, and optional run-local attempt correlation | Link warm to cold through independent readback. The observer ID does not replace the real native attempt or grant identity. |
| Occurrence | Producer instance, sequence, monotonic time with declared reference, case/operation association, categorical phase and event kind, optional request correlation, coarse disposition | The event is emitted only at its defined native boundary, validated on ingestion and cross-checked against completeness. Keep preflight and send-side auth separately countable. |
| End and coverage | Producer first and final sequence, declared dropped/invalid/overflow state, observed coverage bound and relative order, independently observed close and collector disposition | Validate continuity through the final attempted event. Missing manifest entries, events, terminal or process readback produce an incomplete result. End-of-stream alone establishes neither the final watermark nor an ordinary close. |
| Receiver and readback summary | Independently counted kind and arrival, run-local operation/request correlation, coverage and receiver disposition, prior/current tuple match, protected-effect deltas and compare outcome | The loopback receiver controls its own count. Independent read-only store and UI checks establish the exact synthetic file and prior attempt without including content in the occurrence record. |

## Allowed classifications

- **Phase** Account preflight, claimed send-side authentication, send, warm passive interaction, cold readback or lifecycle.
- **Event kind** Start, preflight entered, connector dispatch entered, token handoff, identity handoff, send handoff, coarse local outcome and end. Durable claim, live reservation and terminal or cold settlement readbacks are independent store observations. Receiver arrivals come from independent receiver evidence. Join these facts without inferring an intervening event.
- **Coverage** Complete for the stated interval, or incomplete with a bounded reason. Each metric retains its own coverage. Incomplete evidence may report known occurrences and an unknown total.
- **Comparison** Identical, changed, or unavailable for the exact selected file, attempt/reference and protected-state comparison. A zero is a measured integer with complete coverage. Unavailable is distinct from zero.

Each producer instance and sequence pair is unique within a run. Local times are monotonic within each confirmed clock domain. Retain cross-process order only where an independently bound reference or causal correlation establishes it. All data remains synthetic, local and scoped to the verification. [Contract](contracts/mail-request-observation.md)
