# Feature Specification: Prepare a vacancy letter with a local model

**Feature Branch**: `prepare-local-letter-draft`

**Created**: 2026-12-12

**Input**: [Prepare a vacancy letter with an explicitly chosen local model](https://github.com/Ejupi-Labs/kareero-harness/issues/60)

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Review exactly what the local model will receive (Priority: P1)

An applicant working on one vacancy can choose a supported local model and target language, select confirmed facts and a literal excerpt, and inspect the complete proposed input. They enter through **Prepare a document → Cover letter → Draft with a local model**. They can change any selection, leave, decline, or deliberately approve this one preparation.

**Why this priority** The applicant needs to know which data will cross from Kareero into a separate process and be able to prevent that transfer.

**Independent Test** Open a synthetic vacancy with selected and unselected facts, a retained excerpt and two differently identified fixture listeners. Navigate the ordinary flow by keyboard. Compare the disclosure to the intended input, exercise decline and change, and independently count preparation requests at both listeners.

**Acceptance Scenarios**

1. **Given** a positively identified native applicant and vacancy, **when** the applicant opens local preparation, **then** the surface shows that applicant and the exact vacancy and employer, the chosen model and local destination, the target language, each selected fact and exact excerpt, the vacancy text and any other data proposed for this operation. Opening the surface sends no letter input.
2. **Given** complete disclosure, **when** the applicant declines, leaves, or changes the model, language, or source selection, **then** previous disclosure cannot authorize a request. Changed input requires fresh disclosure and deliberate approval. **Change inputs** returns to the originating fields. **Continue without a model** returns to the existing deterministic **Review draft text** and manual wording where available.
3. **Given** Cover letter preparation lacks enrollment, a chosen or available model, current vacancy or source proof, **when** the applicant reaches **Draft with a local model** by keyboard, **then** a linked status identifies the missing proof and offers the appropriate enrollment, model choice, **Check local model**, or **Change inputs** action. **Continue without a model** returns to the deterministic route. After a later change, only a deliberate current selection can reopen disclosure. Unresolved proof transfers zero letter input and creates no draft or saved file.

#### Show the same letter input after measuring it

The [controlled input review](contracts/local-letter-preparation.md#return-the-measured-input-for-review) exercises FR-001–FR-004 and FR-010 before ordinary activation. A person should be able to tell exactly whose letter, which posting and which selected words were measured, and what to do if they can no longer be verified.

- **Given** an unchanged selection and a current measurement with room for the whole reply, **when** the person deliberately opens **Review local model input**, **then** the complete ordered input, source attribution and destination agree with that measurement. The screen identifies this as input review only. **Ask this local model to draft** remains disabled.
- **Given** a lost, changed, expired or insufficient proof during the read, **when** the response settles, **then** withhold the proposal. Explain the specific problem once and offer an appropriate next action, including **Continue without a model**. Returning to the same person, words or destination cannot restore the old review. Recovery requires a fresh deliberate opening.

- **Given** a title or employer containing the same punctuation used to join display text, **when** the measured result identifies the vacancy, **then** the native title and employer stay distinct from the remaining attribution and agree individually with the measured units. Crossed fields hold the entire proposal even if their joined display would have been identical.

The [offline checks](quickstart.md#check-the-measured-input-review) use controlled native owners and an isolated component. This increment issues no model request, preparation approval or Save and adds no ordinary entry or enrollment.

### User Story 2 - Recover one approved preparation (Priority: P1)

The applicant explicitly requests a draft. If the result is delayed, unavailable, or uncertain, the applicant can check that exact operation without starting the model again.

**Why this priority** The native record protects the authorized inputs and prevents duplicate disclosure when execution or acknowledgement is uncertain.

**Independent Test** Use an independently counted loopback fixture to cover one valid approval, repeated activation, competing approvals, replacement of the listener, loss before dispatch, and loss after dispatch with and without a durable result. Reopen through the ordinary entry and compare the exact operation, status, and request count.

**Acceptance Scenarios**

1. **Given** an unchanged reviewed input and a supported verified listener, **when** the applicant activates **Ask this local model to draft**, **then** native admits one operation and issues at most one completion request with the exact input and settings. Independent observation verifies the durable dispatch claim before the native client’s first handoff of any applicant-bearing request to its transport. Receiver arrival is measured separately.
2. **Given** an operation held after durable claim and the proposed last revalidation, **when** binding or consent changes before the first possible enqueue of applicant bytes, **then** no applicant payload leaves and the operation records a held disposition. In an opposing run handoff wins, the original exact snapshot stays recoverable, and a later change permits no second request. Exercise applicant A → B → A, bound root or source changes and a same-listener loaded-model or effective-settings change.
3. **Given** a lost acknowledgement or an unresolved execution, **when** the applicant invokes **Check this draft** in the current or a cold session, **then** Kareero recovers only the original operation and exact stored result if present. **Draft result unconfirmed** stays visible when its fate is unresolved. Repeated activation, periodic updates, and Check send no additional completion.
4. **Given** a later navigation, input choice, focus change, or text selection, **when** the earlier result settles, **then** it remains retrievable under its own operation and cannot take over the later view or focus.
5. **Given** one reviewed confirmation, **when** two operation IDs attempt to consume it concurrently, **then** only one operation is admitted. After an interrupted operation whose dispatch is positively unused and whose caller is gone, close that approval and require fresh disclosure and confirmation for a later request. Repeat and Check remain passive across both outcomes.

### User Story 3 - Review and separately save the returned letter (Priority: P1)

The applicant sees an identifiable model-generated draft with its target language and source context, examines claims and exact quoted text, and deliberately saves a reviewed document if acceptable.

**Why this priority** A model response alone grants no permission to save a document or to treat its claims as confirmed facts or human-authored examples.

**Independent Test** Use a controlled fixture to return grounded text, an altered literal, and an unsupported claim, then use a separately provisioned supported local model on synthetic material. Compare actual returned wording with the displayed draft and frozen sources before exercising a separate Save.

**Acceptance Scenarios**

1. **Given** a valid correlated response, **when** the applicant opens **Review local-model draft**, **then** the review shows the actual returned wording, target language, source text and model attribution. Supplied facts and literal excerpts remain independently readable in their original wording. Unverified statements are visibly marked for review and model source references do not establish factual support.
2. **Given** a malformed, partial, oversized, wrong-language or token-limit response, **when** it is classified, **then** the person cannot review or save it as a draft even if it parses. A metadata timeout before handoff records no dispatch. A completion timeout after possible handoff leaves the original result unconfirmed and exact warm or cold Check adds no request.
3. **Given** one valid returned draft with an unsupported claim and altered literal, **when** the applicant uses the named keyboard omission actions on both identified units in that same draft, **then** the remaining order and wording can be reviewed and saved once under the original model provenance. The original response stays inspectable. Save is held while a disputed unit remains or if the applicant omits every unit.
4. **Given** a verified nonempty accepted snapshot, **when** Save reaches the native import boundary, **then** only an unchanged actor, root, active-selection generation and current review may create the exact Generated version. A → B, A → B → A, or later competing review winning while Save is held creates zero imports or new receipts. A paired still-current first Save creates one local file. If it imports before losing its acknowledgement, cold Check links the exact existing version to that claim or retains an unconfirmed hold with zero additional imports. No preparation or Save creates an application, email or employer action.

### Edge Cases

- A same-display applicant, changed native root, replaced source revision, different identical-text fact, changed selection or stale review shares only a display label. Verification uses the native identity and held revision.
- A saved or enabled goal, Agent model connection, assessment, deterministic material review, or earlier model approval carries no letter preparation authority.
- A different model on the same numeric port, a redirect or non-loopback target, missing settings, insufficient context, or an asleep or routed worker refuses without letter disclosure.
- If the listener receives the request and its response is lost, the operation stays unconfirmed until exact durable output is found. Check never infers failure from an absent receipt.
- An unsupported statement may pass structural validation. The review communicates that distinction and retains access to the supplied evidence.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001** The ordinary Cover letter Materials route MUST expose a keyboard-discoverable named local preparation entry and a programmatically linked reason when enrollment, model selection, availability or exact proof is missing or changed. Require positive proof before enabled approval. Offer appropriate enrollment, Check or reselection and preserve the working deterministic and manual routes through holds and cancellation.
- **FR-002** The person MUST explicitly choose an available supported local model and target language for this preparation. Enable approval only for an ordinary runner whose supported configuration fixes the loaded model, effective template and settings through the first possible enqueue, or whose native mutation fence proves the same guarantee. Bind the proof to the exact inspected connection and instance. Loss, redial, changed proof or expiry holds the old approval, even under the same model label and address. Clarify the receiving program and numeric loopback destination. Selecting a connection or opening the flow grants no approval.
- **FR-003** Before consent Kareero MUST show every applicant- or vacancy-derived value to be transmitted, with precise source identity, exact Provided version and span, readable excerpt boundaries and literal content. Make the complete disclosed text and instructions reachable by keyboard. Associate the exact applicant, purpose, scope and destination visibly and programmatically with the focused approval. Omit unselected facts, full source documents, background notes, unrelated applications, credentials, reusable writing preferences and raw applicant or machine identifiers.
- **FR-004** Native MUST apply the individual, aggregate UTF-8 and serialized request limits together, and verify response envelopes, effective context and deadlines. Prove a fit including the applicable template, instructions, schema and output reservation without preapproval transfer. Refuse unsupported or oversize requests before sending any letter text, without trimming, summarizing, substituting, retranslating or adding source material.
- **FR-005** Atomically consume one reviewed confirmation across all attempted IDs, binding one native operation, enrolled applicant, root and enrollment generation, independently changing active-selection generation, typed vacancy scope, source revisions and exact transmitted text, target language, purpose, exact approved listener and actual model identity, effective settings and template/schema version. Any pre-admission change requires new review.
- **FR-006** Native MUST persist the bound admission and exclusive dispatch claim before the actual first possible enqueue of applicant-bearing bytes to its transport. Order that handoff against changes to live consent, scope, sources, destination and worker configuration, including proof expiry, through a shared native boundary or an equivalent provable fence. When a change wins, send zero applicant payload. When handoff wins, preserve the original inputs and outcome for passive read. Independently observe first client handoff and receiver arrival. Keep the response wait outside the store lock. One operation MUST NOT start a second completion.
- **FR-007** Exact repeats MUST return a passive disposition. Changed intent under an existing operation MUST refuse. Distinguish confirmed pre-dispatch refusal, positively unused dispatch, uncertain possible dispatch, terminal unusable output and a settled draft. When execution has ended, positively unused dispatch permits closing the old approval and making a fresh deliberate disclosure approval. A possible handoff, timeout or lost acknowledgement with no proved outcome retains the original unconfirmed operation. This includes caller loss after durable claim when the receiver saw zero bytes and native handoff evidence is unavailable. Warm and cold Check MUST read only the exact authorized operation and MUST NOT connect to submit again.
- **FR-008** A native result MUST bind exact returned wording and its digest to the admitted operation and actual response identity. Partial, malformed, incompatible, wrong-model, wrongly scoped, wrong-language or token-cutoff output MUST NOT become a reviewable draft. A successful response requires a complete usable letter, verified finish, the exact expected assistant response and evidence of the 512-output-token ceiling from trustworthy measurement or positively proved enforcement on the exact request. An over-limit or unverified complete result receives no review or Save. The review MUST show generated provenance, intended language, supplied evidence and discrepancies without treating model references as proof. A falsely attributed claim or altered literal stays visible and tied to the exact disputed unit, with Save held until the person omits it by keyboard within that result. Retain the original output. An empty remainder is not savable. Free-form human revision belongs to the vacancy-local editor.
- **FR-009** Saving MUST be a separate deliberate operation with one exclusive first claim freezing reviewed output, actor and current scope, omitted IDs, final wording and exact import bytes/digest. Order the first file effect against later review and current applicant, root, enrollment and independent active-selection generation. An intervening switch invalidates held Save even after returning to the same applicant. A stale or empty Save creates zero imports or new receipts. Join the original preparation, Generated review operation/digest, deliberate Save operation and immutable version. Recover the exact version or hold unconfirmed after interruption without duplicate import or equal-byte substitution. Preparation, review, passive Check and Save MUST NOT submit or authorize applications, email or employer actions.
- **FR-010** User-visible status, disclosure, review and recovery MUST be keyboard reachable, meaningfully named and programmatically exposed, with visible focus and readable wrapping. Async transitions MUST preserve later focus, scroll and selection, including across leaving and reopening the view.
- **FR-011** Model output MUST NOT mutate confirmed facts or literal sources, become human-authored examples, or be admitted into writing preferences. Verified phrases stay attributable to their original source. Any future preference binding and withdrawal race belongs to the reviewed writing-preferences integration and MUST preserve earlier admitted inputs.
- **FR-012** Verification MUST separately record the controlled receiver and the actual supported local-model output. Use synthetic material and pin the effective runtime, model and settings, input/output custody, platform and independent wording assessment. Public evidence MUST omit personal data, private paths, secrets and machine identifiers.

### Key Entities

- **Preparation disclosure**: The native-resolved view of the applicant, vacancy, target language, selected inputs, destination and settings for one proposed operation.
- **Preparation admission**: The exact purpose-scoped authority and immutable input/destination binding, together with a single dispatch decision and attributable outcome.
- **Generated letter review**: Exact returned wording and source context, correlated with the admitted operation, its actual model and result.
- **Generated letter document**: The local immutable saved version and origin produced by a separate Save of a reviewed result.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001** In the independent disclosure controls, every transmitted applicant or vacancy value matches the reviewed input and every excluded fixture value is absent. Decline, stale input, unavailable identity, and swapped or wrong destination each show zero completion requests.
- **SC-002** Independently verify durable claim before first possible enqueue and measure controlled receiver arrival separately. Test both outcomes of held consent and bound-state changes there. A mutation that wins sends zero applicant payload. A winning handoff retains the original snapshot and one operation. Same-ID and same-confirmation cross-ID races admit once, and warm or cold Check adds zero completion POSTs. Independently test failure before claim, after durable claim before enqueue, after possible partial receipt, after whole response before durable output, and after output commit before acknowledgement. Recover exactly one settled output when proved and retain the original uncertainty where dispatch is possible and proof is absent.
- **SC-003** The ordinary keyboard journey exposes the distinct named entry, missing-proof reason, safe fallback and later eligible disclosure. In review, keyboard omission of the exact unsupported and altered literal units permits one deliberate Save of the same draft’s nonempty remainder. Omit-all and stale Save across both applicant-switch orders have zero import and zero new receipts. Exercise both orders with a competing review, duplicate Save, and interruption between import and receipt. Recover the exact Generated version by native provenance or hold without reimport, including equal-byte controls. The protected inventories verify zero other application, email, employer, fact or reusable-preference effects.
- **SC-004** Freeze a usable synthetic letter and a near-boundary accented UTF-8 input. On a separately observed ordinary runner with proved stable model, template and settings, independently judge a complete letter in the exact target language, each fact, number, date, role and verbatim excerpt. Observe effective settings/context, token use, elapsed time and finish. Compare a parseable token cutoff, a complete stop-finished letter over 512 output tokens within both byte caps, a complete reply with neither trustworthy measurement nor proved enforcement, a wrong-language response and both timeout cuts. Failure of the real-output control preserves evidence and withholds that configuration.

A saved or unfinished letter file stays usable when a restart changes only disk device numbers, as [the saved letter file contract](contracts/saved-letter-file.md) defines.

## Assumptions

The first scope uses one supported direct IPv4 loopback llama.cpp worker on this device. Existing inspect metadata and transport are candidate reuse points. A provider install, subscription, external model, later reusable preference application, enrollment UI and vacancy-local editing are separate changes. The installed baseline requires the separately accepted native applicant enrollment and root binding even when using only confirmed facts and a literal excerpt. Written and controlled contract work can advance in parallel with enrollment. The first release creates drafts for the existing Campaign or Panta vacancy context. [Applicant enrollment](https://github.com/Ejupi-Labs/kareero-harness/issues/59) · [Vacancy letter editing](https://github.com/Ejupi-Labs/kareero-harness/issues/48) · [Writing preferences](https://github.com/Ejupi-Labs/kareero-harness/issues/58)
