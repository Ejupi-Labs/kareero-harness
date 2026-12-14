# Research and baseline — Record a prior application

## Entry before an attempt exists

**Decision** — Start in the exact saved official posting's **Application history** within its goal's Campaign shortlist. Use the current owner and source proof before disclosing the form or creating a report.

**Rationale** — The existing [Today Applications follow-up lookup](../../src-tauri/src/application_followup_commands.rs#L55-L68) looks for an actual attempt and its exact preview. The [follow-up store](../../src-tauri/src/application_followup.rs) is scoped to these original objects. An applicant who applied before using Kareero may have neither. The current [shortlist](../../src/campaign-shortlist.ts) already provides the posting-specific preparation seam.

**Alternatives considered** — Attaching a fabricated attempt to the existing lookup would misstate history. Reusing the existing application-history import or suppression machinery would change source meaning and expand policy. Both remain with their current owners.

## Official identity and local ownership

**Decision** — Retain stable applicant, profile scope and goal with the official issuing source, employer/tenant and posting ID. Join the live selected saved occurrence/version to that native official identity. Hold on contradictory source evidence, a replaced physical profile, an unavailable issuer or an expired selection.

**Rationale** — Display names and URL can collide. Official posting identity and a selected occurrence address different problems. Owner and goal provide local scope. The native source record preserves the exact selected occurrence when another occurrence has an equal public title or the person later changes view.

**Alternatives considered** — Title/employer, URL, renderer-selected ID or most recent posting are insufficient. Another applicant may have an independent, legitimate saved occurrence of the same official posting. Future eligible source families need independently reviewed native naming and alias rules.

## Local report and original result

**Decision** — Store the separate applicant report, its original receipt and attributable revisions in one additive owned transaction boundary. Treat open, Check and cold read as existing-only and passive. Rejoin request, immutable typed intent and owning scope.

**Rationale** — An acknowledgement can be lost after a positive commit. The report and original receipt must remain available together after restart, including the case where a different operation produces matching visible content. A reliable absent result requires authority over the exact original operation plus proof it cannot still commit. An empty view or a missing current row while an original callback can finish is unconfirmed.

**Alternatives considered** — Automatic Save retry risks another report. Scanning matching posting/report fields can conflate two deliberate operations. Overwriting the report's posting would move a historical claim and disrupt its original selected occurrence. Preserve correction as a revision and a mistaken posting as an attributable withdrawal plus a separate Save.

## Verification boundaries

**Decision** — Use controlled mounted tests for interaction, a native original-receipt fixture for rollback/replay and cross-scope controls, and a registered ordinary desktop/cold exercise for the first outcome. Pair each with a scoped before/after store comparison and live-calibrated independent no-outbound observation where applicable.

**Rationale** — A renderer, a fixture issuer, row count and empty receiver log prove different things. A positive control outside the measured sequence establishes that the receiver can detect a request. Preserving the original Kareero attempt keeps an applicant statement from becoming submission or provider evidence.

**Open dependencies** — [Current applicant authority](https://github.com/Ejupi-Labs/kareero-harness/issues/59) and [shared typed goal entry](https://github.com/Ejupi-Labs/kareero-harness/issues/64) must expose compatible real desktop custody. The report feature still needs exact saved occurrence proof from the relevant official source. This work assumes no ordinary authority until the actual adapters can supply it. The [Companion placement contract](../persistent-campaigns/contracts/companion-application-delivery.md) remains unchanged.

## Holding the original packet through serialization

The Goal Agent's [held mail callback](../../src-tauri/src/goal_agent/campaign_history.rs) already acquires History first. The [History page](../../src-tauri/src/prior_application_history/page.rs) prepares the actual body inside the supplied original-attempt callback. Preserve both boundaries.

- **Existing packet Check.** [The packet store](../../src-tauri/src/campaign_document_packet.rs) finishes its schema transaction before lookup. Check returns a detached receipt. Extending the lifetime of that value cannot keep a read transaction open. The ordinary process lock can also wait behind a packet user.
- **Existing passive readers.** [The bound document reader](../../src-tauri/src/career_document_db.rs) can read an initialized store. Comparing names at intervals alone cannot observe a replacement reversed between checks. [The generic private snapshot](../../src-tauri/crates/private-sqlite/src/lib.rs) binds a live main, but its callback check by itself excludes the outer owner, and it finishes without qualifying an explicit close. The current qualified History registration names only the mail database. Reusing the delivery claim would introduce different authority.
- **Proposed choice.** Add a fixed packet reader to the existing Linux SQLite engine. Reuse its original-handle checks, namespace observations and read lock with no change to mail readers. The packet reader can reject a disputed response even after the callback has produced bytes. It adds one temporary private registration, a metadata handle, a bounded read and close checks only on a matched attempt. Reading holds both stores longer, so a busy packet returns unavailable immediately. Existing generic readers and unrelated mail reads incur no new packet work. Rebuild and compare the affected shared engine consumers.

The monitor can reject recorded changes to the watched main, parent or sidecar names during the admitted read, including a recorded swap followed by restoration. Treat lost monitoring or uncertain completion as unavailable. Do not claim observation of every transient event, events before admission or later changes after release.

## Selecting the original saved vacancy

- The [Campaign child](../../src-tauri/src/prior_application_history/commands.rs) verifies an original assessment and official observation. The [packet comparison](../../src-tauri/src/campaign_document_packet/original_history/tests.rs) currently supplies an expected selection to a separate read before entering that child. It proves receipt equality for that input. It cannot prove who chose the vacancy or that the vacancy remained available during the response.
- [Adopting again](../../src-tauri/src/campaign/matching.rs) can write and depends on present preparation eligibility. The immutable official projection can identify the expected row, but alone cannot distinguish an observed reference from a changed one. [The existing saved-choice calculation](../../src-tauri/src/assessment_store.rs) includes both the reference state and the goal title in the evidence revision. Use the already held goal and actual saved row. Preserve this distinction even when a packet supplies plausible values.
- [The existing adoption read](../../src-tauri/src/vacancy_store.rs) checks its file before the consumer runs. It can wait for the connection and finishes without verifying the original after close. The [generic snapshot](../../src-tauri/crates/private-sqlite/src/lib.rs) commits before closing. Reuse the [fixed packet model](../../src-tauri/crates/private-sqlite/src/linux/packet_history.rs) with a separate vacancy registration. Bind one existing file and one exact row. The 256 KiB comparison limit follows the existing packet read budget and leaves larger stored rows untouched.
- The additional snapshot holds a read lock longer and can delay another process's commit. Limit it to this comparison, never wait on another owner and qualify the shared engine again. A recorded move or lost observation invalidates the response. No claim extends to every transient event, changes before admission or later activity after release.
