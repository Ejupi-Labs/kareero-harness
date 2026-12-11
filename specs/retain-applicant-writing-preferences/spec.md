# Feature Specification — Retain applicant writing preferences

**Feature branch** `retain-applicant-writing-preferences`
**Created** 2026-12-11
**Status** Draft for independent review
**Product issue** [Choose which writing preferences carry to later letters](https://github.com/Ejupi-Labs/kareero-harness/issues/58)

## User scenarios and testing

### Save one general direction and see it in later letters · P1

An applicant writes “Use short, direct sentences”, selects the languages in which it applies and saves it for future letters. New Cover letter preparation shows which confirmed direction it used, in the chosen language and with suitable local conventions. The same profile can reuse it across goals and distinct recipients. The applicant can inspect the exact wording and source before applying, revising or removing it.

1. Given no preferences, when the applicant opens **Writing preferences** from Cover letter preparation or personal Settings, they see **No saved preferences** and can reach **Add a writing preference** by keyboard.
2. With keyboard focus on **Save for future letters**, the applicant can see and read programmatically the exact entered wording, selected language names and that the direction applies to future letters across their current profile’s goals. Confirming creates one **Current** revision with language scope, confirmation date and the exact direction under **View source** as **Entered by you**.
3. Given later letters in each selected language and letters from another profile or excluded language, only eligible preparations use the rule. Compare an actual eligible result with its paired baseline for visible style and separately verify identical facts and meaning. Show why a scoped item was excluded or unproved when it is relevant to the preparation.

### Classify an edit without changing another scope · P2

The applicant selects a brief passage from their own edit as a writing example, keeps an exception with its intended recipient, or explicitly resolves an ambiguous generalization. A factual correction follows the existing Career profile confirmation.

1. The applicant finishes and reopens the exact vacancy-local letter Save. Its retained authority distinguishes the human-authored and machine-authored stretches, and the local Save and reopening leave reusable preference state unchanged. Choosing a bounded human-authored passage and deliberately confirming **Save example** for one language creates one revision bound to that original letter/revision, the exact approved passage after minimization and its digest, and shows **Selected by you**. A machine-only or inspected edit has no reusable effect.
2. A pending suggestion shows **Needs your decision**, the proposed wording and its originating edit. **Save for future letters**, **Choose as writing example**, **Keep for this letter only** and **Dismiss suggestion** perform distinct actions where applicable. Ordinary preparation can still use the last effective confirmed preferences. An explicit request to use the unresolved suggestion stays held.
3. Before **Keep for this letter only** is activated, the focused action has a visually and programmatically associated description of the intended named recipient, exact opportunity, current language and effect on this letter. Same-display-title recipients stay distinct. The matched letter shows the local exception and base preference used. A changed date, measure or role influences future factual text only through the separate **Review fact correction** and confirmed fact revision.

### Withdraw a preference and reopen what was saved · P3

The applicant can revise or withdraw a confirmed direction or example, see prior versions, and recover the same change after an interrupted Save. An earlier letter continues to show the wording, sources and preference versions it actually used.

1. A revision or withdrawal shows the confirmed and intended values and the affected scope before commitment. A lost reply offers **Check preference save** for the same operation. A competing edit retains the losing intent for an explicit comparison and reapply.
2. After withdrawal and ordinary restart, fresh preparations do not apply the withdrawn revision. An exact older preparation and saved letter reopen with their original operation, review, file version, byte digest, text and scope, and zero historical writes.

## Functional requirements

- **FR-001** Provide a versioned set of letter writing preferences for the current enrolled app-local profile and OS principal. Confirm reusable wording, language scope and authorship through explicit person-controlled actions. Keep profile and recipient identities distinct from display labels.
- **FR-002** Keep general directions, chosen human examples, recipient-only exceptions, ambiguous proposals and fact corrections separately attributable. A reusable example requires positive authorship for the selected changed range, its exact origin revision and deliberate confirmation. Preserve the author boundary through minimization, transcription and allowed redaction. Restrict reuse to stylistic traits and leave source facts, recipient identifiers and literal narrative excerpts with their original authority.
- **FR-003** Apply current eligible directions in fresh deliberate later letter preparation, with selected language and any supported local convention or typed exception identified. Keep unchanged facts, source revisions, meaning and qualifications. If the language, source, preference or authorized preparation route is unresolved, show the limitation and withhold the corresponding ready or applied claim.
- **FR-004** Bind new preference edits to exact operation, profile, expected base revision and typed intent. Recover the exact original on passive Check and cold reopen. Refuse changed intent on a reused operation, scope mismatch and stale revisions, with no extra successor. Preserve intended work and expose current and intended values for a deliberate new action.
- **FR-005** Identify exact preference and example revisions, effective language, source facts and local exceptions at preparation admission. Serialize the exact effective-revision comparison and durable claim with withdrawal at a native boundary or equivalent fence. Recover the original snapshot on exact replay after withdrawal. Hold an unadmitted stale request and keep earlier preparation, review, file and document history with their original bytes and origins. Distinguish a proven pre-preference letter from a new claim whose required proof is missing.
- **FR-006** Expose usable keyboard order, focus, named controls and visible/programmatic states for empty, current, pending, unavailable, previous and withdrawn. Both future-use and letter-only confirmation expose the exact intended scope and language with the deliberate action focused before commitment. Source view and return preserve origin. Recovery keeps applicable action and meaningful status visible together at the measured size, with passive reads preserving later focus and scrolling.
- **FR-007** Keep the preference and letter-local actions local. A model-enabled letter composition route requires a separate reviewed input disclosure, exact provider, model and settings, explicit authority, a distinct draft review and later implementation authorization. Local preference and provenance operations confer zero transport, employer, packet, application or send effects.

## Success criteria

- **SC-001** A single exact confirmed direction has an independently measured style effect in matched Italian and Swiss French body slots, with fixed same-language inputs and separately scored fact and meaning equivalence. The distinct greeting-only control uses otherwise identical Swiss French preparations. Distinct recipients, an excluded language and a second profile do not inherit an out-of-scope item.
- **SC-002** The selected exact human-authored span is independently attributable by language and revision. Machine-only text, pending ambiguity, a recipient-only instruction and an unconfirmed fact correction each produce zero reusable preference changes.
- **SC-003** A one-operation write, lost response, conflicting edit and cold Check produce at most one attributable permitted successor per operation. Withdrawal changes fresh preparation only. The earlier saved letter and review retain exact bytes and provenance.
- **SC-004** Ordinary installed keyboard and programmatic evidence establishes the numbered scenarios in the supported viewport, including complete status and focus during recovery. Controlled fixtures establish their own custody scope. Any actual provider behavior, effective language output or speech claim requires evidence on that exact path.

## Scope and dependencies

This is a later tailored-materials feature for applicant letters. The first controlled application uses its existing plain CV. [Vacancy letter revision](https://github.com/Ejupi-Labs/kareero-harness/issues/48) keeps person-authored opening, motivation and closing local unless the applicant subsequently makes a separate explicit choice here. Real example capture and ordinary letter integration depend on that accepted authored-slot and Save-time lineage and the applicable [shared editor](https://github.com/Ejupi-Labs/kareero-harness/issues/38). [Native contract](contracts/writing-preference-custody.md) · [Verification guide](quickstart.md)
