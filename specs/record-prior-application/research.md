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
