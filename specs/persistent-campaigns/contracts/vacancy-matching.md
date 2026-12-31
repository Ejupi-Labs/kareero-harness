# Verified campaign vacancy matching

## Outcome

The campaign evaluates an officially verified posting against the reviewed goal and the person's selected confirmed profile facts. The same native operation works across occupations and markets. It records why it kept, held or skipped each posting and which evidence it used. A subsequent document or application operation can consume a current eligible assessment by ID.

The starting contract is [Native campaign](native-campaign.md) at `ece2956c`. The integration base `a4cbe69` includes its stricter source admission. It already issues one authorized read and saves a verification receipt. Matching uses the `PostingObservation` from that read. The campaign Lead owns addition to the verification transaction, command registration and the application claim. The source owner maintains the read adapter. The document owner consumes the native eligibility handoff in the document workspace. This slice covers local matching and its synthetic verification.

## Official observation

The local projection accepts the verified `PostingObservation`, its native `verificationId` and `observedAt`. It produces `OfficialObservation` version 1 with `verificationId`, `identity`, `sourceUrl`, `apiUrl`, `observedAt`, `responseSha256`, `contentSha256`, `textSha256`, `textComplete`, `title`, optional `organization` and `location`, `text` and `headingSpans`. `identity` uses `authority`, `tenant` and `postingId`. Greenhouse board URL aliases share the same identity. The hash of the original content and the response hash remain distinct from the hash of the normalized UTF-8 bytes. `headingSpans` preserves the parsed HTML heading boundaries as offsets in the normalized text.

Parse the HTML fragment, preserve line boundaries for block content, decode entities once, and discard attributes, comments, scripts, styles, explicitly hidden content and contact links. Normalize whitespace, omit empty lines and bound the result to 24 KiB and 64 heading spans. Stop before a line that would exceed the bound and mark the projection incomplete. Store the projection as private immutable text in the same commit that settles the verification. Preserve the metadata-only verification and status views. Read by exact campaign, attempt and verification under the current local profile. The projection exposes no account data, raw payload, transport hint or clickable application action. Page strings remain data at every boundary.

Text citations reference the observation ID and text digest, UTF-8 byte start and end, and the exact normalized text in that range. Metadata citations use a native field name and the exact saved value from the same observation. Each citation keeps the source URL and observation time through the immutable observation reference. An older receipt without a projection remains a historical verification. Matching handles the unavailable text through the reviewed missing-evidence policy.

## Criteria, proposals and decisions

`MatchingPlan` is an optional part of the campaign plan review and digest. It contains bounded, unique criterion definitions, selected native fact ID and revision pairs, a reviewed text adapter and one unknown-evidence policy (`ask` or `skip`). Default-absent serialization preserves older plan digests. Each criterion has a key, label, mode (`required` or `preferred`), evidence binding and supported comparison. Omitting a definition leaves it absent. Authoritative evidence bindings include native posting metadata, a supported offer clause, and a supported employer clause compared with a selected confirmed profile contribution.

The declarative adapter uses whole sentences or complete labeled lines from the saved normalized posting. A reviewed pattern fixes the surrounding words and binds one value or a declared literal. Patterns specify the meaning of the whole clause, including whether the employer requires, prefers or explicitly waives the value. Comparison operates on a reviewed vocabulary, whole numbers with an exact unit, alternatives joined by a configured separator, or inclusive ranges with declared units. For alternatives one confirmed accepted choice suffices. A selected positive fact about one value cannot prove the absence of another, unless its approved pattern establishes the complete answer for that criterion. For a required workload range, a determinate overlap shows that the advertised and selected ranges have a common value. An explicit waiver provides evidence of the waiver. Contradictory claims about the same criterion, qualifiers outside the reviewed pattern and unsupported values remain unknown. The exact `Label: value` format uses the same pattern engine as the fast path. Locale-specific words and markers come from the reviewed data. The matcher does not parse a profession or market from a goal title.

The approved adapter identifies employer requirements sections by configurable exact headings. A required section can also be the whole document for prose-only postings. Every sentence in a designated section must be recognized as required, preferred, explicitly waived, or an exact reviewed contextual sentence. A missing section, uncovered sentence, truncated projection, or unsupported obligation marker leaves coverage unknown. The matcher also examines other sections for known requirement clauses or configured obligation markers, so an understood requirement outside the named section still gates. A reviewed exact statement can declare the section empty. A missing employer clause never supplies positive evidence of a waiver. The adapter only claims coverage for the supported format. Uncovered posting language is eligible for a review question. A native source adapter with first-class typed requirements may provide its own coverage through the same review contract.

An agent can propose exact citation locations in the named observation using the configured agent and the existing observation. Proposals are optional. The native declarative adapter can locate and decide supported clauses on its own and always scans for conflicts and coverage. The runtime validates proposed spans against the saved bytes and accepts a decision only from native rule evaluation and confirmed facts. A span in unsupported prose can explain an unknown or support a question. No inferred fact, model confidence value or model interpretation becomes proof. Results from `vacancy_assessment` report `match`, `gap` or `unknown`, stable reason codes and citations. A known required gap yields `skipped`. A required unknown or unresolved requirement coverage yields `needs_review` or `skipped` according to policy. Preferred matches add one rank point each. Preference gaps and unknowns score zero. Rank applies among otherwise eligible decisions. A criterion is required when the person's reviewed plan requires it or the employer's supported clause requires it. An employer preference affects rank when the person's plan also treats that criterion as optional.

## Native operations and handoff

- `assess` accepts `version`, `requestId`, `campaignId`, `expectedRevision`, `operationId`, `verificationId` and optional candidate spans. The campaign loads the exact completed, still-current attempt, authorized matching plan and immutable observation. Matching loads one coherent snapshot of the selected confirmed profile revisions. The request has no fields for an asserted criterion outcome or a client-supplied profile fact. Exact request replay returns the same saved decision. Changed reuse conflicts. A missing or expired active revision cannot yield a new eligible decision.
- `assessment` accepts the campaign and assessment IDs and returns the saved decision, reason codes, per-criterion evidence and rank. The assessment ID is the native request operation UUID. Preserve the assessment's goal ID, stable vacancy source identity, attempt and verification IDs, campaign revision, criterion snapshot and cited fact ID/revision/text. Keep private assessment details in this explicit local read. Historical decisions remain readable after a plan change, profile edit or replacement observation.
- `eligibility` invokes the native handoff check. Load the assessment by its IDs and recheck the active goal, the campaign's current matching criteria, current observation identity/version, the latest official check, and all selected fact revisions. [Use after the search permission ends](#use-after-the-search-permission-ends) says what expiry and renewal change. If a newer observation for the same stable identity exists, an old receipt stays historical. A hold or skip has no document handoff. The handoff contains the native `goalId`, vacancy source identity, `assessmentId`, exact observation revision and the permitted profile fact refs. Document staging calls the typed `eligible_for_packet` operation and associates the workspace's existing packet `VersionId` (`goalId`, `vacancyId`, `operationId`) and reviewed digest with that official-source handoff. The source identity stays in the official namespace. Claim rechecks eligibility alongside the exact packet, destination, history and mandate. A match carries zero authority for account actions or delivery.

## Use after the search permission ends

The permission to search and the use of what was found are two things. A plan's expiry, its used-up run budget and its revocation end new searches, page reads and model calls that Kareero would start by itself. They do not close what was already found. After expiry an eligible assessment stays in the goal shortlist and the document picker, and its documents can be prepared, saved, read and sent after the person's review.

One route is narrower. Filling the employer's form through the paired browser opens the employer's page under the plan, so it needs the plan revision that found the vacancy, neither paused nor revoked. Otherwise the person sends by email where the posting gives an address, or applies on the site. The page says so when it has no browser form to offer.

An approved automatic paired-browser page read is not one of the reads this ends: it has its own expiry, which the person approved, and it ends earlier when the plan is paused or revoked.

The retained candidates of a stopped plan keep an eligible vacancy eligible, with **Prepare application**, and do not call it expired or revoked.

A renewed plan keeps the earlier results when it has the same goal and the same matching criteria. When the criteria changed, the earlier result stays readable as historical and needs a new assessment before it can be used.

A new assessment still needs a current, unexpired plan revision. So do search, the processing of recorded results and every automatic action. An automatic Gmail approval keeps its own limits: it ends at its own expiry, at the latest when the reviewed plan expires or is replaced, and nothing here extends it.

An assessment whose latest official check found the posting changed or closed is not eligible. It stays readable as historical with that reason.

Verify by moving the time past the plan's expiry and reading the shortlist, the picker and the eligibility handoff; by renewing with the same and with different criteria; and by showing that no search, continuation or automatic send is admitted under the expired plan.

## Implementation order

1. Add observation projection and quotation validation under `src-tauri/src/vacancy_assessment/`. Add the already locked HTML parser dependency to `src-tauri/Cargo.toml` and `src-tauri/Cargo.lock`.
2. Extend `src-tauri/src/vacancy_assessment.rs` with the campaign assessment path and shared finding behavior. Add native plan validation, typed comparisons, policy, evidence and eligibility handoff under `src-tauri/src/vacancy_assessment/`. Keep legacy assessment rendering, user transcription and evidence revisions compatible.
3. Integrate the private observation deposit/read, reviewed plan, durable assess/read operations and version checks with the Lead's `src-tauri/src/campaign.rs` and `src-tauri/src/campaign/verify.rs`. Register the bounded CLI/agent entry with the Lead. Keep claim and documents consumers on the shared eligibility check.
4. Perform source review before running focused native or CI checks coordinated with the Lead. Keep local verification evidence bound to the exact checkout and use dedicated synthetic profile roots.

## Acceptance

- Through the same saved-observation and assessment operations, evaluate realistic paragraphs for a part-time bakery role in one market and for technical operations in a second market. Use two languages, nonstandard headings, a sufficient alternative language and a compatible workload range. Configure all criteria and selected facts as fixture data. In each market, exercise an eligible posting, a required unknown and a required gap. Demonstrate an industry field defined as data, a preferred qualification and an explicit waiver. Verify the exact labeled format with the same matcher.
- Reopen the local store and recover the same assessment, native identities, reasons and citations. Show that each quote resolves to the exact cited version. Replay the same request and reject reuse with changed input. Test a historical receipt without text and a truncated or unrecognized requirement section.
- Exercise adjusted or foreign spans, an injected page instruction, a caller-inferred value, an unselected fact, conflicting evidence, and a selected fact changed after assessment. None can create an eligible handoff on their own. Reopen through the safe verification view and check that raw HTML, the complete projected text and contact hints stay private.
- Exercise both unknown-evidence policies, expired or changed revision and newer observation. Show that a surviving eligible handoff contains the expected native IDs and only selected fact revisions. Confirm document or claim intake refuses a held, skipped or stale decision. Verify the covered boundaries with synthetic in-process adapters and local stores.

### Reopen an advisory JobPosting assessment

A campaign can assess the retained normalized text of its own admitted,
verified JSON-LD JobPosting without another source request. Rejoin the goal,
campaign, revision, completed discovery operation and single verification
receipt. The URL-only observation must agree with that receipt's exact citation,
fetched document when recorded, observation identity, title, time and digests.
It has no verified employer identity or application destination. A source
assertion does not supply either. Record unverified publication identity even
when the text meets the matching criteria, then apply the reviewed choice to
hold or skip. The result cannot enter the eligible shortlist or be adopted for
a packet.

Exercise normal verification followed by assessment from a reopened store.
Prove zero additional source or model requests, refusal of a foreign goal and
conflicting evidence, and no eligibility or adoption from the weak identity.
Retain existing behavior for confirmed ATS observations and paired-browser
evidence.
