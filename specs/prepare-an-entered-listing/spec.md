# Review a job entered by hand and prepare a local application packet

[User outcome](https://github.com/Ejupi-Labs/kareero-harness/issues/122) · [Plan](plan.md) · [Evidence and authority](contracts/entered-listing.md) · [Verification](quickstart.md) · [Work](tasks.md)

## User stories

1. **Consider one job offline.** I saved a posting under a goal. I can open the same listing in **Entered manually** or in my Agent session through **View saved listing**. Its original address and text help me distinguish similar jobs. I choose **Assess for this goal** to record my own reading of the evidence. Reading alone leaves my earlier work intact.
2. **Make a CV and cover letter.** I choose **Prepare application packet** on that job. I can start without an assessment or service account. I review my motivation and the profile facts I select, save a reviewed local version and export its CV and letter. Missing information prompts me to supply it. The saved version remains available from either entry after I restart.
3. **Keep the decision mine.** An address I pasted gives no authority to open the page, infer an employer, contact someone or let the Agent select or send anything. My work stays local and identifies the original entry as unverified. I can return to the same job, inspect an earlier version or recover a save without guessing whether to repeat it.

## Requirements

- **FR-01.** Only a deliberately linked, valid, native manual observation in an existing goal can be used. Keep title, literal address, optional employer and excerpt, entry time, listing identity and goal together. Make missing fields and unverified provenance clear in the editor, saved review and history. Treat all text as inert.
- **FR-02.** Offer separate local actions on the goal listing and after successful manual detail inspection in the Agent session. No automatic selection, invocation, effect on inspection, or replacement of Agent context. Preserve existing pagination, return target, keyboard ownership, disclosures and pending work. Back restores the originating job and control with visible focus. Ignore late responses after leaving or changing jobs.
- **FR-03.** Use the current deterministic assessment and its ordinary criteria, review, Save, Check and history. Show unknowns honestly. A quote against a manual item must match a literal passage of its retained excerpt. Identify personal interpretation and entered text separately. An absent excerpt supplies no quoted evidence. Disable provider-only claims, employer verification and assumptions based on the URL.
- **FR-04.** Use the existing deterministic packet editor and native review, Save, Check, version and local export operations. Require the same approved motivation and confirmed contribution revisions as for any other local packet. Blank, incomplete or stale work cannot become a completed packet. Present questions instead. Preserve the existing lifetime of unsaved inputs and distinguish them from saved versions. Keep the two exported documents bound to one exact reviewed version. Do not copy provenance labels or the full advert into the applicant's prose.
- **FR-05.** Preserve previous evidence bytes, hashes and versions. Refuse mismatched, cross-source, damaged or stale records, including on cold recovery. No fallback by URL, title or employer. Retain the single original operation on a lost response. Check is passive. Never write a second version on a replay.
- **FR-06.** The new authorization is human-initiated local preparation exclusively. Retain every existing refusal for model, selection, delegated tools, verified adoption and delivery. A manual packet has no application, upload, Gmail, portal, scheduled or Agent delivery action, including through a direct native request or a stale reference. Keep general file and delivery policies for independently sourced materials unchanged.

## Success criteria

From an isolated fresh profile the person can complete both stories without an external service. Verify two saved goals, same-title jobs, missing fields, stale facts, explicit Save and cold recovery from the other entry. Compare stored versions and exported contents. Require zero unauthorized actions or new disclosures, and no loss of existing Browser, verified or provider evidence. Validate the [walkthrough](quickstart.md) on the exact candidate before qualification.
