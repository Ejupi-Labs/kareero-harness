# Feature Specification — Exclude an employer from active searches and new applications

**Feature branch** `specify-employer-exclusion` · **Created** 2026-12-12 · **Status** Draft

An applicant can explicitly exclude a verified employer from active searches and new applications, including spontaneous contacts. They choose the scope, find the original decision after restarting Kareero, consult their original applications in History and deliberately reinstate the employer.

## Availability

**Kareero offers a narrower decision than the one this specification designs: Never apply to this employer.** It is described in the next section and is available in every build. The rest of this document, from **User Scenarios & Testing** on, designs the larger feature with verified companies, private notes and filtered search. That feature is **not available**: an ordinary build shows no screen and registers no command for it, and its records are not read by anything that sends.

## Never apply to this employer

### The promise

Kareero will not send an application to an excluded employer or fill in its form. It applies to every route which sends: one Gmail application, a list of Gmail applications, a recurring approval, filling and submitting a form in the browser, the test portal, and a retry of any of them, including approvals given before the exclusion. Jobs stay visible. A [vacancy check](../persistent-campaigns/contracts/shortlist-application.md) sends nothing and lifts no exclusion, and when a check and an exclusion both refuse a send, the exclusion is the reason named. Kareero cannot recognise an employer which a listing does not name, a recruiter who posts on its behalf, or another legal name, board account and web domain.

### What a person does

- Chooses **Never apply to this employer** on a reviewed application or on a saved vacancy, or **Excluded employers** on a goal, and saves a name with **This goal** or **All my goals**. Neither is preselected. A web domain is optional. The job board account is taken from the job when there is one.
- Reads the list of exclusions which apply to the goal, with scope and date, and removes one with **Allow this employer again**. Two entries of one name have distinct button names. Two panels for one job show the same typed text. Each **Never apply to this employer** button on a reviewed application or a saved vacancy is also named with the vacancy it belongs to, for a screen reader; the test portal screen has one such button, which keeps the plain name. After a save or a removal in one panel, every other open panel of the same job shows the new list; the focus stays where it is, and nothing typed there is lost, also what was typed while the save was on its way. An action in the panel moves the keyboard focus to the panel only when the focus was lost with what it redrew. On a job, each entry which matches the saved job says how: the job itself, the job board account, the web domain or the name. An entry which cannot be read is listed as such and can be removed; nothing is sent while it is there. Vacancies which automatic sending already passed by are not sent later.
- When Kareero asks whether a job belongs to an excluded employer, can answer **This job is not from an excluded employer**. The answer covers that job and the exclusions saved at that moment only. It never changes a match on the job itself, the job board account or the web domain. The answer is offered beside the refusal which asks for it: when a Gmail application is approved or sent, when a browser form is opened, reviewed or filled in, and on the test portal.
- A browser form asks when it is opened, before anything is typed into Kareero. A refusal at opening or at the review of the entries leaves the screen as it was, with what was typed. What was typed is filled in again when a new form of the same screen has a field with the same label and kind. When a form session ends while the person deals with a refusal, the screen says that the entries are kept. Every way out of that screen which would discard typed entries asks first, with the question used for other [unsaved wording](../career-campaign-documents/contracts/leave-with-unsaved-wording.md).
- On a recurring approval, reads which vacancies an exclusion or an unanswered question made automatic sending pass by, with title, employer, reason and the excluded name which the employer matched or resembles, the latest twenty. When twenty are listed, the list says that it keeps only the latest twenty and that the goal's vacancies are in its Campaign shortlist: what is saved does not say whether there were more. The list says that this approval does not send them later, also after the employer is allowed again, and that the person can review and send one from the goal.
- Reads in the panel that a recurring approval for new employers which accepts any email domain waits while an exclusion applies.
- After the browser form refuses to fill in, the form stays reserved until it expires, within five minutes, and the refusal says so: then the person checks the browser status and reviews the form again. After it refuses to submit, Kareero cannot submit that form again. The refusal says that what was filled in stays in the browser and that the person can submit it there, and offers no answer. While an application of the job is recorded, it says instead [not to submit it as well](../persistent-campaigns/contracts/application-delivery-desktop.md#packet-pages).

### Matching

One check, made where the sending record is claimed and therefore before any row is written or any personal data leaves, decides for every route. That check asks first whether an application to the job is already recorded, and by every route which claims a record that is then the reason named. The exclusions are a gate of their own, asked whenever no application is recorded. The reservation which a browser form holds for itself is not another application, so an exclusion still stops its submission. The questions asked earlier, when a form is opened or reviewed or an application is approved, know only the exclusions.

| What matches | A send the person reviews | An automatic send |
| --- | --- | --- |
| The job the exclusion was made on, its job board account, or its web domain (also a subdomain) in the recipient address or the posting address | Refused | Refused |
| The name alone, ignoring case, spacing, punctuation, accents and the other marks often left out in typing, and reading letters such as ß or ø as ss or o, and ä, ö or ü both without the dots and as ae, oe or ue, each such letter on its own | Asks | Waits |
| One name begins with the other as whole words and goes on, such as with a legal form, however short the name, also when one of the two is typed without its spaces | Asks | Waits |
| Another name which contains the excluded name, or is contained in it | Proceeds | Waits |
| The job names no employer while an exclusion applies | Says so and asks | Waits |
| A recurring approval for new employers which accepts any email domain, while an exclusion applies | Not applicable | Waits |
| The list cannot be read | Refused | Waits |

The name comparison has these limits. Only a letter written with its two dots is also read as ae, oe or ue: the letters ue, oe or ae in a name are never read as u, o or a, so **Muller** and **Mueller** stay two names, and so do ordinary words such as **Blue** and **Blu**. Each letter written with its dots is read by itself, so **Müller Köhler** also matches **Mueller Kohler** and **Muller Koehler**. This holds also where the next word begins with an e: **Malmoe** and **Malmö Energi** match in either order. The comparison never tries the spellings one after another: the time it takes grows in proportion to the length of the compared name, an excluded name having at most 200 characters. No other transliteration, abbreviation or translation is recognised. A SmartRecruiters web address names a job board account only as a company page or a posting of that company. Any other address form there names no account, and nothing is refused because of it.

Shared job boards, public mail providers and the endings which many organisations share, such as `co.uk` or `com.au`, never count as an employer's web domain, in whichever country's spelling the provider uses. A refusal or wait says what happened and what the person can do. For the background worker every one of them is a recorded hold on that approval: it goes on to other work. An excluded vacancy, or one which needs an answer, is passed by. A recurring approval which waits because it accepts any domain, or because the list cannot be read, keeps its place. A recurring approval which the check would always refuse or hold, also because every email domain it allows is excluded, does not read **Active**.

### Records

Exclusions and answers are stored with the application history on this device. The history gains schema version 5 when the first one is saved, in one transaction: every earlier record is kept, a stop at any point leaves either the old history or the new one, and an earlier Kareero refuses the newer history instead of sending without the exclusions. Below version 5 the list is empty. Every part of Kareero reads and writes the list in the folder which holds the application history. Saving and removing report the list as it was saved, so a saved change is never reported as failed. An entry whose stored text cannot be read, whatever it holds, stays listed and removable, and the refusal for it says to remove it.

### Limits

An application already claimed when the exclusion is saved can still leave. A form already filled in the browser keeps what was filled in; Kareero will not submit it, and the person still can.

### Acceptance

| Criterion | Verified by |
| --- | --- |
| On the single Gmail, list, recurring, form placement, form claim and test portal routes: approve, exclude, send. The exact refusal, no new sending row, no use counted and no provider call, while another employer is sent exactly once. | Native tests with counting transports; the test portal test connects to a counting loopback receiver |
| The desktop command which opens a browser form refuses an excluded employer itself. | On every system, a native test of the check which the command uses, for an excluded employer and one which is not. On Linux, the same test also calls the command. |
| The history of versions 1 to 4 upgrades without loss; a stop during the upgrade leaves a readable history; a version above 5 is refused. | Native tests |
| An unreadable list refuses to send. After a hold the worker serves the next approval. | Native tests |
| No command opens another data folder for the list than the one senders read. | Native source test |
| A source file which hands an application to a provider without claiming it fails a test. The test reads the application and its own crates, sees every way to post to a web address and does not depend on where the folder lies. | Native source test |
| The list, adding, removing and the answer can be reached and name their outcome. A refused send can be tried again after the answer. | Mounted interface tests |
| Typed form entries survive a refusal and a new form session. After an action in the panel the keyboard focus stays in the panel. | Mounted interface tests |
| A form is refused at opening before anything is typed. A vacancy passed by is listed on its approval. A job board account is recognised in every address form which official checks read. | Native tests |

## User Scenarios & Testing

### User Story 1 — Exclude the intended employer for my chosen scope (P1)

From a saved goal's **Opportunities → Excluded employers**, the applicant can review their decisions. From a qualifying company or official posting they can choose **Exclude employer**, review who and what will be affected, and confirm **This goal** or **All my goals**.

**Independent test.** Give applicant A two goals with opportunities from two verified employers sharing a name, a proven alias of the first employer and an unresolved candidate. Give applicant B their own goal and legitimate interest in the first employer. Compare active results, retained evidence and the exact saved decision across a full restart. In a separate shared-domain run, resolve both namesakes with distinct official organization evidence and inspect their visible and programmatic names.

1. Given the first verified employer, saving a private experience alone leaves both applicants' opportunities and contact eligibility as they were. An explicit **All my goals** decision suppresses that employer and its proven alias from A's active suggestions in both existing goals and a goal added later. B and the verified namesake retain their opportunities. The unresolved candidate remains separately identified.
2. Given a **This goal** decision on its own, only the named goal suppresses the employer. Both scopes can be active together. Each remains separately reviewable with its original company, applicant, scope and official source cue. The cold shelf shows the saved decision date and the verified owner's current private note, when present, with keyboard access to the exact earlier application in History.
3. Given unresolved employer identity, **Confirm employer identity** opens the identity correction path. Merely opening or completing that review creates no exclusion. A verified identity permits a fresh explicit exclusion review. The original source records remain readable throughout.

### User Story 2 — Prevent a queued contact from beginning delivery (P1)

The applicant can exclude an employer after preparing or queuing a contact. Kareero uses the current exclusion at the delivery owner's final eligibility boundary. The applicant can still read past applications and follow the actual outcome of an earlier handoff.

**Independent test.** Use controlled races on each covered delivery route, including the targeted path and the controlled spontaneous path. Observe durable admission and use of authority, actual consequential sender entry and independently counted receiver requests. Start each order with an independently eligible proposal, a committed prior application and a distinguishable pending contact.

1. When exclusion commits before durable claim, the proposal is denied as **Employer excluded** with zero new attempts, approval consumptions, mandate debits, consequential sender entries and receiver requests.
2. When exclusion commits after durable claim and before actual handoff entry, the same native denial stops delivery with zero sender entries and receiver requests. The delivery owner preserves the exact attempt and original approval consumption or mandate debit, as applicable, and reconciles that attempt from attributable evidence that handoff was prevented. A fresh process recovers the original attempt, accounting and disposition.
3. When actual handoff entry occurs first, exclusion can commit while the receiver still counts zero requests. The one attributable original arrival and disposition remain with the original attempt. Later covered proposals and replay yield zero additional sender entries and receiver requests. An arrival with a held reply and a lost reply each have a separate recovery case.
4. Given an unavailable current decision check, Kareero holds delivery and distinguishes that state from a saved exclusion or clear eligibility. An earlier application, its original outcome and any independent receiver evidence stay attributable to their original attempt.

### User Story 3 — Recover and reinstate a specific decision (P1)

The applicant can recover an uncertain operation and deliberately reinstate the selected employer for one exact scope. The private experience has its own edit and delete controls.

**Independent test.** Keep both scopes active, lose an acknowledgement and recover the original operation from a fresh process. Close each scope deliberately in sequence and exercise the first newly eligible proposal with fresh authorization.

1. Given both exclusions are active, reinstating **This goal** closes that decision alone. **All my goals** still applies. In a separate run, closing **All my goals** leaves the goal-specific decision effective for its goal and makes the other goal eligible again, subject to its normal checks.
2. When the last applicable decision closes, a fresh active search can consider the verified employer again. The first new proposal goes through its own current eligibility and authorization. A blocked or stale proposal stays closed to dispatch, including on replay and restart.
3. When a save or reinstatement response is lost, the applicant can check the original intent from its owning context after restart. A later operation for the same company and scope cannot explain the earlier outcome. A delayed response respects a subsequent focus or text selection and stays out of a replacement applicant or goal view. Editing or deleting the note leaves the explicit decision and original evidence intact.

### Edge Cases

- The same display name, shared domain, board tenant or recipient alone supplies insufficient evidence of company equivalence. A source change or newly discovered alias cannot silently retarget an original decision. A proven alias can be matched against the original stable employer.
- A retained or in-flight search result can arrive after exclusion, reinstatement, an applicant switch or leaving and reopening a goal. Current suggestions use current eligibility and the current view. An earlier snapshot remains inspectable as dated evidence.
- A missing or unreadable decision can mean unknown settlement. Only a positively established original outcome or definitive no-effect result settles the original request. A timed-out UI or an empty shelf establishes neither.
- Pending, prepared and queued work is distinct from an actual handoff. When the order or prior handoff is uncertain, hold any new effect and retain the original attempt's unresolved status for its delivery owner.

## Requirements

### Functional Requirements

| ID | Requirement |
| --- | --- |
| FR-001 | In the selected saved goal's **Opportunities**, offer **Excluded employers**. Offer **Exclude employer** from a qualifying company or official posting. Before confirmation show verified company, official distinguishing cue, current account and current applicant, selected goal and the chosen scope's effect. Neither scope is preselected. **This goal** names the goal. **All my goals** explicitly includes current and future goals for this applicant. |
| FR-002 | Admit an exclusion only against a positively verified original employer. Reuse native company identity and positively proven alias equivalence. Keep positively resolved namesakes as distinct employer references, including on a shared domain where distinct official organization cues identify them. Treat a name, shared domain or board tenant alone as insufficient proof. Offer **Confirm employer identity** for unresolved evidence without changing the note, exclusion or original records. |
| FR-003 | Resolve the applicable applicant and goal through current native authority before disclosure or change. Keep decisions, operations and notes isolated across applicants, even under the same account. A queued proposal uses its verified original applicant and applicable goal, under current authorization for that proposal. |
| FR-004 | Persist the original employer, confirming identity evidence, owner, exact scope, committed decision date and decision outcome. A goal-specific decision and an applicant-wide decision are distinct and may coexist. Either active decision suffices for its covered goal. Reopening Kareero restores the original decision, scope and committed date in the owning **Excluded employers** shelf. |
| FR-005 | Keep a private experience optional and independently editable and deletable. A note creates, changes or closes no exclusion. An exclusion requires no note. Show the current note, when present, in the shelf for its verified owner. Keep the note local to its owning applicant and out of public evidence, source requests, search and model inputs, worker payloads, delivery content, scoped user-data logs, diagnostic projections and the other applicant's views or data. |
| FR-006 | Apply current exclusion to active suggestions for person-operated and delegated search, including retained results reused as active suggestions and stale or late results. Omit a positively matched excluded employer before ranking or result limits can crowd out eligible results. Keep unresolved candidates separate, with identity uncertainty visible where presented. If current decisions cannot be established, hold affected active results without claiming a clear or complete result. |
| FR-007 | Preserve retained postings, source evidence, earlier search snapshots and original application attempts with their original authority, packet, outcome and receiver evidence. From the cold **Excluded employers** shelf, give the verified owner a keyboard route to the exact earlier application in the existing History surface. Present historical material as historical, with no route from that presentation to stale active eligibility. |
| FR-008 | At current admission and before actual handoff of a targeted or spontaneous proposal, use the same scoped decision as search. A covered exclusion denies a queued or new proposal that has yet to enter handoff, including a proposal with an earlier review or reservation. When exclusion precedes durable claim, the denial creates zero attempts, consumes zero approvals and debits zero mandate usage. Treat unproved employer identity or decision authority as a hold. Clear exclusion eligibility grants no delivery authorization. |
| FR-009 | Order durable exclusion with actual consequential sender entry, independently of receiver arrival. When exclusion wins after durable claim, preserve the exact attempt and its original use of authority, prevent sender entry, and reconcile that same attempt from attributable evidence that handoff was prevented. Recover the original attempt, accounting and disposition after restart. When sender entry wins, preserve the original attempt, its known or unresolved state and any later attributable receiver evidence, including arrival after exclusion. Later covered proposals and recovery yield zero new sender entries and receiver requests. |
| FR-010 | Let the applicant deliberately reinstate an exact decision after reviewing employer and scope. Close that decision only and retain the original and its closure. Fresh search and a newly reviewed or proposed contact may qualify under current evidence and authorization. Reopening, retrying or replaying a blocked or stale send cannot revive it, including a queued send whose authorization predates an applicable exclusion interval that has since closed. |
| FR-011 | Distinguish confirmed effect, definite refusal or confirmed no-effect, and unresolved settlement for exclusion and reinstatement. Provide a passive read of the exact original operation after delay or fresh-process recovery, including separate outcomes for a later same-scope winner. A new effect requires deliberate action under fresh authority and cannot be inferred from a missing response or an empty record. |
| FR-012 | Support keyboard review, scope selection, confirmation, the exact History route, Check, reinstatement and Back. Distinguish resolved namesakes by their official cues in visible and programmatic names at entry, confirmation and the shelf. Distinguish scope in action names or associations. When successful exclusion removes the active row that still owns focus, move focus to the named **Excluded employers** destination, with the enclosing goal heading as the fallback. Preserve later focus, selected text and position and give visible and programmatic settlement feedback only in the owning view. |
| FR-013 | Preserve existing goals, company evidence, notes on other surfaces, applications and retained results in supported workspaces. Establish positive ownership and supported durable state before enabling the feature. An unavailable or incompatible exclusion boundary holds affected new contact and the feature's sensitive actions. |
| FR-014 | Before exposing a broad search or contact claim, account for equivalent discovery and delivery routes. Require current eligibility at each included route or an enforced hold on that route. Qualify ordinary installed behavior on the platforms and routes actually observed. |

### Key Entities

- **Verified employer** — the stable native company identity and attributable evidence distinguishing it from other companies and supporting any recognized alias.
- **Employer exclusion** — one applicant's deliberate decision against the original employer with one exact scope, as well as its later closure if reinstated.
- **Private experience** — separately maintained applicant-owned text with no exclusion or delivery authority.
- **Original operation** — recoverable intent and attributable outcome for an exclusion or reinstatement.
- **Contact proposal and attempt** — delivery-owned authorization, admission and outcome records for an exact applicant, employer, goal where applicable and destination.

## Success Criteria

### Measurable Outcomes

| ID | Observable success | Verification |
| --- | --- | --- |
| SC-001 | Across two applicants, two original goals and a later goal, only applicable, positively matched active suggestions disappear. The other verified namesake, including on a shared domain, keeps its ordinary eligibility and distinct original reference. Unrelated results and unresolved evidence stay separate. | [AC-01 through AC-03](acceptance-matrix.md#acceptance-cases) |
| SC-002 | On each exercised delivery route, exclusion before claim yields native denial with zero new attempts, approval consumptions, mandate debits, actual consequential sender entries and independently observed receiver requests. Exclusion after claim and before handoff yields native denial with zero sender entries and receiver requests, and the same attempt, original use of authority and attributable disposition recover cold. When sender entry wins, exclusion commits with the receiver still at zero, then one original arrival and disposition are observed with zero subsequent sender entries and receiver requests. Separate held-reply and lost-reply cases preserve the same original. | [AC-04 and AC-05](acceptance-matrix.md#acceptance-cases) |
| SC-003 | Closing either scope first retains the other. After the last applicable closure, each unauthorized fresh proposal, retry of a blocked proposal, replay of a prior proposal and stale unsent proposal yields zero actual consequential sender entries and zero independently counted receiver requests, including when a worker slept through the entire exclusion interval. The first independently authorized fresh proposal yields exactly one actual sender entry and one independently counted receiver arrival matched to its new attempt. | [AC-06](acceptance-matrix.md#acceptance-cases) |
| SC-004 | A fresh process recovers the exact original result when proved and holds uncertain operations otherwise. The verified owner sees the committed decision date and current private note, when present, on the cold shelf and can reach the exact earlier History entry with its original authority, packet and outcome. Source evidence stays readable and note edits remain independent of the exclusion. | [AC-01, AC-07 and AC-08](acceptance-matrix.md#acceptance-cases) |
| SC-005 | Visible and programmatic names distinguish each employer and scope, including verified shared-domain namesakes. Keyboard focus reaches the named shelf destination or goal heading when the active row that owns it disappears. Delayed settlement preserves later focus and text selection. The other applicant and external boundaries receive zero private note content. Actual scoped user-data logs and diagnostic projections from normal operation and the covered refusal and error cases contain zero matches for the unique synthetic private-note sentinel. | [AC-02, AC-08 and AC-09](acceptance-matrix.md#acceptance-cases) |
| SC-006 | Ordinary installed checks exercise the claimed routes with current native authority or demonstrate their enforced hold. Older or unreadable state never silently enables an unguarded send. | [AC-03, AC-10 and AC-11](acceptance-matrix.md#acceptance-cases) |

## Assumptions

- Use [followed-company identity](https://github.com/Ejupi-Labs/kareero-harness/issues/66), [the saved-goal entry used by vacancy discovery](https://github.com/Ejupi-Labs/kareero-harness/issues/62) and [current applicant enrollment](https://github.com/Ejupi-Labs/kareero-harness/issues/59) through their native authorities. [Application History](https://github.com/Ejupi-Labs/kareero-harness/issues/67) and [delegated delivery](https://github.com/Ejupi-Labs/kareero-harness/issues/51) own original attempts and the final admission and settlement behavior. [Feasibility and open contracts](research.md) record the available seams.
- The scope covers Kareero's own active suggestions and contact flows. External actions taken independently of Kareero follow their own controls. Learning preferences about other employers from the private experience is a separate outcome.
- Existing posting-bound transport remains in scope, including the Gmail future-employer mode that requires a verified posting instruction. Employer-level spontaneous contact has a controlled proposal path for verification. An ordinary spontaneous journey requires its own integrated proposal, delivery and History.
