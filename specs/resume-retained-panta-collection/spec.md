# Resume a retained Panta vacancy search

**Status** Approved

**Created** 2026-12-12

**Product request** [Resume the second Panta page](https://github.com/Ejupi-Labs/kareero-harness/issues/64)

## User stories and acceptance

**P1 · Reopen my collection.** A person chooses **Keep this search on this device** for a new Panta brief in one goal. From Opportunities or the Agent's Panta tool, they inspect the retained search after closing Kareero. They recognize their goal, reviewed terms, filters and first observed page. A different goal has its own shelf. A normal search remains session-only apart from its existing budget and deliberate row actions.

**P1 · Decide whether to read page two.** When Panta reported more results, the person can review exactly what Panta will receive and confirm the second page. They can leave the review without sending. On reopening after a completed read, they see page two and the earlier page. A duplicate listing with positive identity appears once with the available page provenance. Different IDs remain distinct even if their titles match.

**P1 · Recover a read interrupted around dispatch.** The applicant can check the original attempt and still use the intact first page. A previously confirmed request with unknown outcome shows the original hold. A definitely rate-limited read can offer a newly reviewed retry after the applicable deadline. Changing goals or restarting never releases a new read by itself.

**P2 · Keep a row or forget a collection.** The person can save a matched vacancy or separately keep one identifiable unresolved source for verification. Both actions are deliberate. Forget removes the collection from its own shelf. Separately saved data and the original request budget survive.

## Functional requirements

- **FR-01** Start with retention unchecked beside **Review search**. Explain that this device will keep the reviewed terms, filters and observations for this goal. Show the choice, transmitted fields and local workplace filter in the existing review. **Search with Panta** confirms one page. Consent to retain does not authorize another GET.
- **FR-02** Show **Retained Panta searches** on Opportunities and at the top of the Agent Panta brief. Identify each entry by brief, provider, goal and first observation; distinguish identical labels with a stable collection reference. List, Open, Check, Back and review perform local reads without provider traffic. A held first-page attempt is identified by its original brief and attempt time even when it yielded no page.
- **FR-03** Retain each observed page's native read identity, original receipt time, provider snapshot date when known, parsed disposition, loaded, excluded, duplicate and unresolved counts, matched rows and safely identified unresolved references with reasons. Display **Snapshot time unknown** where applicable. A count without attributable row identity supplies no row action.
- **FR-04** Page one may expose **Review next page** when the original goal, provider, reviewed brief, read, returned cursor and current budget can be verified. **Read next page with Panta** requires a fresh review of the unchanged fields and exact original operation. A new search always has its own brief. A retained cursor has no age-based expiry.
- **FR-05** Distinguish page available, awaiting confirmation, original result unconfirmed, rate limited, budget exhausted, missing or changed authority, completed, and further coverage beyond two pages. Offer **Check page 2 result** against the exact attempt. Reserve **Review retry** for a positively retryable outcome. A failed, partial or missing page leaves earlier evidence at its last positively observed status. Show a currently authorized reader three distinct visible and announced charged dispositions using the [attempt evidence and wording](contracts/retained-search.md#charged-status-in-both-entries). Distinguish proven withdrawal before handoff, unknown handoff after debit, and positively handed-off request with unconfirmed result. Name actual provider receipt only with independent positive evidence available to the product. A debit alone supplies neither a sent claim nor retry eligibility.
- **FR-06** Show dates separately when a later page has a different provider snapshot or different composition. Combine rows only on positive Panta listing identity; retain corroborated provenance and the duplicate count. Do not infer changed fields from overlap or a closure from absence, age or partial coverage. Display a separately proven closure with its source and observation time.
- **FR-07** A matched row with verified custody can use **Save with this goal**. An attributable unresolved row can use **Keep source to verify** under its existing contract. Malformed or unidentifiable records contribute their permitted counts. These actions have independent identities; viewing the collection grants no assessment or application authority.
- **FR-08** **Forget retained search** names the brief, goal and affected pages and requires deliberate confirmation. On uncertainty, offer exact local readback. A late provider reply cannot restore a forgotten collection. Preserve independently saved vacancies, kept sources, charged attempts and provider holds.
- **FR-09** Open focuses the collection heading. Back returns to the initiating row or shelf heading. Cancel Forget returns to its initiating control. Confirmed removal focuses the next row or the shelf heading. On keyboard dismissal of the page-two preview, restore focus to the initiating **Review next page** control if still eligible, otherwise to that same collection's named heading. If a focused confirmation or Check disappears on settlement and still owns focus, move focus to the same operation's useful **Check page 2 result**, otherwise to that collection's named held or result heading. Use the same rule in Opportunities and Agent. Preserve a later deliberate focus target, reading position or text selection through delayed replies. Associate one visible and spoken status with the originating operation, including at the narrow supported width.
- **FR-10** Require current caller authority independently for each Direct and Agent read or write. Rejoin the app-owned profile, actual goal and exact collection. A renderer-provided provider URL, cursor, caller label or old review identifier supplies no authority. Opted-in Start/Next/Retry review and dismissal leave pristine and existing provider files, schemas, counters and holds untouched. Only an eligible Confirm can initialize or migrate. Old unretained searches remain unavailable as collections.

- **FR-11** If Forget, caller revocation or loss of the goal wins before charge, the request has no debit or dispatch. If it wins after charge and before native handoff, preserve the debit and withhold the request. Show a proved local withdrawal or the exact unresolved attempt to a currently authorized reader. If handoff wins, resolve only the original request, preserve any Forget and withhold stale disclosure. The operator’s actual authorization governs the outcome across the reservation and transport boundaries.

## Success criteria

1. Fresh processes traverse Opportunities → Agent and Agent → Opportunities. A separately counted synthetic receiver sees one page-one GET, zero on reopen and review, and one GET for the confirmed returned offset 7. Both directions show the same retained evidence.
2. A repeated A and new B remain distinguishable; a returned offset 14 leaves further coverage visible at the two-page limit. No third request occurs. Stored dates and unknown fields survive cold reopening.
3. Every failure cut in the [recovery matrix](quickstart.md) retains the original charged state or the committed original result. Confirmations competing for the same operation can produce at most one new dispatch. Protected data and response sizes stay within the [native contract](contracts/retained-search.md).
4. Keyboard, focus, ordinary status and controlled native evidence qualify their exact revisions separately. Collection Forget leaves earlier explicit Keeps intact and yields no automatic network traffic. See the [ordered tasks](tasks.md) and [coverage checklist](checklists/requirements.md).

Periodic collection, a third provider page, provider plugin activation and cross-goal reuse have their own acceptance. This behavior applies to the shared person-operated Panta tool in the two ordinary entries.

## First retained page after closing the application

For a person who has chosen retention, an interruption after Confirm must leave either an unchanged allowance or one identifiable attempt against the original allowance. Once a page is available, quitting and opening the same goal from the other entry shows its actual observations and date without repeating the request. A prior collection header can identify a search whose response is unknown. Never report that search as having zero results. Offer page two only from an eligible recorded first page with a verified continuation.

This first checkpoint covers the original charge, first-page evidence and its local recovery. Before enabling the choice, verify that a person can remove the collection and that a late response cannot restore it. Both entry directions, the second page, separate row actions and all existing recovery criteria remain in scope. Use the [first-page checks](quickstart.md#first-page-storage-and-reopen-checks).

## Keep the allowance when an older installation is still open

A person may have an ordinary search window open while another installation prepares the first saved search. An older client must never consume another request, discard a pending result or remove the upgraded store’s recovery material. If the upgrade cannot be made safely, keep the current allowance and earlier work intact. Explain that saving the search is unavailable and whether the original request needs checking. Never suggest that repeating Confirm restores a missing request.

Use the [upgrade comparison](quickstart.md#compare-ordinary-clients-across-the-upgrade) before making retention available. A closed older window alone cannot establish that it is safe to open a newer store.

## Start on a new Linux profile

Deliver the first useful recovery path separately from upgrading existing history. On a new Linux profile, let the person choose **Keep this search on this device** during the first review. Leave it unchecked. Explain that an ordinary first confirmation creates ordinary history, so saving searches on this profile will need upgrade support. Choosing the new format never opts later requests into retention. Explain before the choice that an older installation will be unable to search Panta on this profile. Do not promise specific wording in earlier installations.

This increment admits first use only when the current native review observes no provider directory and its confirmation wins creation. A later supported installation with a complete protected history can still search normally, or opt in again. A profile with ordinary history keeps its existing search and allowance. Explain that saving a search there is unavailable for now. Never ask anyone to clear their history, create another allowance or repeat an uncertain confirmation. Distinguish an unavailable history from a search with no matching jobs.

This increment does not enable migration. Keep the existing migration, second-page and removal acceptance criteria open. See [eligibility and interrupted setup](quickstart.md#compare-first-use-on-linux).

## Keyboard and pointer access to search choices

A person opening the search form can tell which filter will limit the results and which optional choice will store a search locally. The visible text of each choice operates only its own checkbox. The internships filter stays available throughout the history check. The retention box starts unchecked, hidden and disabled, appears only for eligible history, and remains separate from the local policy explanation. A late reply cannot transfer consent. Keep the existing Direct and Agent access boundaries and the default search without retention.
