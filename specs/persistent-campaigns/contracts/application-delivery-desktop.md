# Review and deliver a saved application in Kareero

## Scope

From an adopted eligible publication, a saved campaign packet opens the application delivery view. It shows the verified posting identity, exact packet version and the reviewed member names and roles. The goal can reopen the same saved packet after restart. Windows Chrome pairing is reachable from Settings and from the browser channel. The renderer uses registered native commands. It handles neither filesystem access nor browser extension installation.

## Observable behavior

- Gmail opens the existing individual review for the saved packet. Show selected account, published recipient provenance, subject, body, original attachments, separate approval and send, and reload the native record from the goal after restart. A missing account or verified email route is an actionable state. Keep optional campaign send mandates separate.
- Browser starts with a passive lookup of the channel and any durable attempt for the exact goal, campaign, assessment and saved packet. Display the verified origin and publication, required controls and supported file types as observed by the native paired session. The renderer sends identifiers and explicit field choices only. It never supplies selectors, POST or completion URLs, file paths or bytes.
- Show a placement preview with actual answer text and exact selected file versions. An explicit placement action may send those data to the reviewed page. Review the resulting placements separately before the final approve-and-submit action. A stale packet, form or authority requires the native flow to withhold the effect.
- A lost effect response blocks another effect. Recover with a passive read for the same packet and attempt. On cold start, always read the native ledger before presenting an effect control. Confirmed delivery requires a correlated native provider receipt. Uncertain and awaiting the person remain visible and distinct.
- Chrome setup reports the verified Companion extension identity, whether the local host is paired, missing, conflicting or unavailable, and whether a Chrome site permission or the extension still needs attention where natively known. Local pairing and removal require explicit actions. Existing conflicting registration is preserved. Show the normal manual Chrome step only when required. Never imply that host registration proves the extension is loaded.
- Controls have accessible labels, visible focus, predictable keyboard order, fixed error copy and explicit Back navigation. Render external labels and values as inert text.

## Refused browser forms

A browser form step can be refused. A refusal says what happened and what the person can do, and it names only buttons which are on the screen at that moment.

**What is known.** A code which came back from Kareero's native side is a refusal. Inspecting, opening and reviewing send nothing and put nothing into the page, so no failure of those steps ever reads as unconfirmed. Placing and submitting read as unconfirmed only when there was no reply, the reply could not be used, the code is unknown, a save or a store failed (`write_outcome_unknown`, `store_unavailable`), or the connection to the browser host was lost (`companion_unavailable`). Once a submission is claimed, every later failure is reported as `write_outcome_unknown`. So is every failure after a placement has reserved the form, because part of the form may already be filled in.

**The browser host.** It sends its refusal before it ends. An unsupported form, a page which asks for something only the person can answer, another page in the attached tab, a changed page, an ended session, a Chrome which does not answer before anything was filled in and an imported earlier application therefore reach the page under their own codes. What the Companion answers about a form is read the same way at every step: a form it cannot fill in is never reported as a page which changed.

**After a refused placement or submission** the page reads the saved record once by itself. A record of a claimed or settled submission is shown. Otherwise the refusal stays on the screen. While the form stays reserved, the refusal of a placement says so: it is released when its session ends, within five minutes, and the person then chooses **Check browser status**.

| Reason | What the page says | What the person can use |
|---|---|---|
| A form is still open | An application form is still open in Chrome | Wait until it ends, then the same button again |
| An application is already recorded | An application for this job is already recorded. Nothing was sent now, and where that application is listed | The button which opens that place, and Back to packet |
| Imported history lists the job | Your imported application history lists this job. Nothing was sent | Look it up there |
| The session ended | The connection to Chrome ended | Review browser form again |
| Page, posting or files changed | Something changed. Nothing was submitted | Review browser form again; Back to packet |
| The form is not supported | Kareero cannot fill in this form | Apply on the site; Review with Gmail |
| The page asks the person | The page asks for something only you can answer, such as a captcha, a sign-in, a list or a tick box | Apply on the site; Review with Gmail; Review browser form once the page no longer asks |
| Another page is attached | The attached tab shows a different page from the application | Review browser form, then attach the application tab |
| The saved address has a query or a fragment | Kareero cannot check the address of this application page in the browser. Nothing was filled in or sent | Apply on the site, with Open the posting; Review with Gmail. No button asks for a tab |
| The tab is lost just after it is attached | Kareero lost the connection to the tab just after you attached it. Nothing was filled in or sent | Review browser form, with a tab whose address ends in “apply” and which stays in front while Kareero reads it |
| Documents or their facts changed | The saved documents, or the facts they were written from, changed since your review | Back to packet |
| The system is not supported | Browser forms work only on Windows in this version. No setup is offered | Apply on the site; Review with Gmail |
| Chrome does not answer before anything was filled in | Kareero could not reach Chrome. Nothing was filled in | The same step again |

**The address of the tab.** The Companion reports the address of the attached tab without its query and its fragment. Two addresses which differ in their query are never treated as the same page, because the query often names the job. A saved application address which has a query or a fragment can therefore not be compared. The status answer of the saved documents says so, so the page says it once, before it asks for a tab. While the saved address is like this, the page asks for no tab and offers no inspection, setup or form: not while the browser host starts, not after a refusal and not after **Check browser status**. A tab which has something after the saved address is reported as the saved one, and the Companion then ends the session. So when the session is lost at the first reading of the page, just after the attachment, the page does not blame Chrome alone: it says that the address of the tab must end in “apply”, with nothing after it, and that the tab must stay in front while Kareero reads it. This screen has no button which opens that address, so none is named.

**Review with Gmail** is named only while that button can be used. It cannot while a refused placement keeps its form reserved.

**The page in Chrome after a refused submission.** When the refusal says that the page could not be checked as the reviewed one (the session ended, Chrome did not answer, the page changed, can no longer be filled in or asks for the person), Kareero cannot know whether the person has already submitted the form by hand or closed the tab. The page says that Kareero did not submit the form and will not submit it, and tells the person to look at the page in Chrome first and to submit there only if it was not submitted already.

**The vacancy check.** The refusals for a last check older than 24 hours, a changed posting and a closed posting follow the [recent official check](shortlist-application.md).

- At the review of the entries nothing has left Kareero. The fields and what was typed stay, and the review can be tried again at once.
- At placement the page also says that the form stays reserved until its session ends.
- At submission the page says that Kareero did not submit the form and will not submit it, and that what it filled in is still in the browser.
- After a later check of the vacancy the page no longer says that the check is too old. It says that the posting is unchanged and names the next button, or names the changed or closed posting. While the last read of the browser status has failed, the next button is **Check browser status**.
- A form of a vacancy whose last check is already older than 24 hours says so before anything is typed.
- **Check this vacancy again** is named only while that button is shown. Otherwise the page tells the person to apply on the site.

Typed entries are said to be kept for a new form only when a new form can follow: not after a submission, a changed or closed posting, an unsupported form or system, or an application already recorded. While an application is recorded, a refused placement does not tell the person to review the form again either.

## Ways to apply a saved packet

A packet page offers only ways which work for its job. It asks one native read which ways there are. The read takes the saved packet, either the saved documents of a Campaign or Panta job (`operation`) or a saved version of a captured, typed or older packet (`version`). It writes nothing, also not into a saved store which was cut to nothing, and contacts nobody. Its answer is for showing only: no check before a send reads it, and an answer which reads ready never replaces the checks of the review and of the send.

A second native command opens the official posting. It takes the same saved packet, never an address sent by the page, opens only the `https` address saved with that packet and sends nothing. A packet without such an address is refused as `source_unavailable`, a browser which does not open as `open_unavailable`.

Each way is answered with a state. The page puts the state into words. The read does not look at excluded employers or at the Gmail account: the review of a message and the opening of a form ask about those, each with its own question.

**Gmail**

| State | Meaning and sentence | Usable |
|---|---|---|
| `ready` | The checked posting publishes this application address | yes |
| `unverified_address` | A captured or older packet. The person types the address. "Kareero has not verified an address for this job." | yes |
| `no_published_address` | "This posting publishes no application email address." | no |
| `typed_listing` | The person typed the listing in. Kareero sends nothing for it | no |
| `vacancy_closed` | The posting is closed | no |
| `vacancy_changed` | The posting changed since it was checked | no |
| `vacancy_check_needed` | The last check of the posting is older than 24 hours, so it has to be checked again first | no |
| `vacancy_unavailable` | Kareero can no longer confirm the vacancy from its saved assessment | no |
| `documents_changed` | The saved documents or the facts behind them changed, or a newer version exists | no |
| `unsupported_attachments` | Gmail sending cannot take these files. It takes at most 8 PDF or Word files, 10 MB together, whose names use only plain Latin letters, digits, spaces and common signs, without a semicolon or a quotation mark. The limit counts the message too, so files close to it can still be refused at the review | no |
| `documents_local` | The packet holds an edited copy which stays on this computer | no |
| `campaign_packet_needed` | An older packet of a vacancy from an official source, which is sent only with documents saved from a search for it | no |
| `unreadable` | "Kareero could not read the saved job or its documents, so it cannot offer Gmail." A store of saved jobs which is damaged, emptied or missing, or which no longer holds this job, reads like this and never as changed documents | no |

**Browser form.** The form runs the same check of the saved documents as Gmail, and asks what the browser host asks about the saved job before it requests a tab. A job which that host would refuse is never answered as needing setup or inspection, or as ready. When the form was inspected already, the read asks the host's own question with that inspection. Opening a form sends nothing, so an old check does not hold it back.

| State | Meaning and sentence | Usable |
|---|---|---|
| `ready` | The form of this job was inspected and can be opened | yes |
| `to_inspect` | The form has to be inspected first | yes |
| `needs_setup` | Kareero Companion has to be set up in Chrome first | yes |
| `filled` | A form for this job is filled in, or may be, and was neither submitted nor stopped. The job is reserved for it, so it is also named as an earlier application. While the page of that form holds the placed or recorded form, it does not take this one entry for another application when it says what the person can do. A page which holds no such form counts it: the documents were filled in elsewhere | no new form |
| `attempt_recorded` | The person said that they may have submitted a form of these saved documents, or Kareero claimed its submission, which is then confirmed or unconfirmed: Kareero could not confirm that it arrived. The page of the form shows that record and opens no new form. No words call an unconfirmed submission submitted or confirmed. A stopped form does not count: a new one can follow | no new form |
| `not_offered` | Every packet which is not of a Campaign job | no |
| `unsupported_here` | A system without browser forms | no |
| `no_supported_form` | Kareero cannot fill in the application page of this job. It fills in only Lever pages outside Lever's European service, whose address has no query and no fragment | no |
| `search_plan_inactive` | The search plan which found this job allows no form now: it was paused, revoked or renewed | no |
| `documents_local` | As for Gmail | no |
| `documents_changed` | As for Gmail | no |
| `vacancy_closed` | As for Gmail | no |
| `vacancy_changed` | As for Gmail | no |
| `vacancy_unavailable` | As for Gmail. A changed fact which the assessment used is one cause | no |
| `unreadable` | As for Gmail: a store of saved jobs, documents or goals which cannot be read never reads as changed documents or as a lost vacancy | no |

**Official posting.** `ready` with the saved address, or `no_address`.

**Test portal.** The pairing is answered as `not_paired`, `damaged` or `paired`, as `documents_changed` when it is paired and the saved version is no longer current, as `not_offered` for the documents of a Campaign or Panta job and as `typed_listing`. Beside it, the read says whether an attempt for this goal and vacancy is `recorded`, `none` or `unreadable`. A page mentions the test portal only when it is paired or damaged, or when an attempt is recorded.

**Earlier applications.** Every application of the same job which keeps Kareero from sending another is named with where it is listed, the goal, and whether it was confirmed:

| `listed` | Where the person finds it |
|---|---|
| `goal_applications` | Applications of that goal: a reviewed Gmail application |
| `gmail_approvals` | Manage Gmail approvals of that goal: an application an automatic approval sent |
| `test_portal_applications` | Applications: a test portal attempt, while a test portal is paired |
| `form_page` | The page of the saved documents it was made from: a browser form. Today, Applications lists it too once Kareero submitted it or the person reported on it; a form which Kareero filled in and holds no report of is marked and said to have no record of a submission |
| `imported_history` | The imported application history |
| `unlisted` | Kareero keeps the job reserved and no list shows the attempt |

`complete` is false when a record could not be read. The page then never says that there is no earlier application.

## Packet pages

Every page which shows a saved packet asks the read above and leads only to ways which work.

**Where the ways are shown.**

- The browser form page of a Campaign job shows them beside the form. **Review with Gmail** is disabled, with the sentence of the table, while Gmail cannot be used.
- The packet page of a Panta job shows them beside **Use packet for Gmail review**, which is disabled in the same way.
- The page of a saved captured, typed or older packet shows them in the place of the former button which always opened the test portal. **Review with Gmail** leads into the Agent session of the goal with that saved version chosen. Campaign or Panta documents which that session had chosen for mail before are put aside, so that the email form shown is the one of this version. From a saved browser listing it first shows the Word attachments, which lead on to the Agent session. Inside the Agent session the button stays **Use this version in agent session**.

**What each page shows.**

- **Gmail:** the sentence of the state. A state which is not usable disables the button. While an earlier application keeps the job reserved, Gmail is disabled and the page says that Kareero will not send another application for this job.
- **Official posting:** **Open the posting**, or the sentence that no address of the posting is saved. The page says when the browser did not open.
- **Earlier applications:** each is named with where it is listed, its goal and whether it was confirmed, and with the button which opens that place. A form which was sent from other saved documents is opened from the browser form page and from [Today, Applications](../../goal-agent-session/contracts/list-sent-applications-under-today.md). A form which Kareero filled in and did not submit is not in that list, so the page does not say that it is: it says that Kareero has no record of submitting it, and that the browser form page of those saved documents shows what became of it. A filled form of other saved documents is also stopped there. Where the page on screen has the button **Open that browser form**, the sentence says no more than that. A packet page has no such button, so it says how to get there: **Review application channels** on the saved documents of this job in that goal, and **Open that browser form** where the page which opens offers it. It names the saved documents which were filled in by their **Packet version**, as the list of saved documents shows it. An earlier saved version has no button to its browser form page. The imported history and a reservation which no list shows are named without a button. When a record could not be read, the page says that there may be an earlier application it cannot show, and when it names none it asks the person first to check whether they have applied for this job already. Applications which the page named stay named, and keep Gmail disabled with the same sentence, when a later read fails, or cannot read every record and names none.
- **Test portal:** nothing at all, unless the pairing is `paired` or `damaged`, or an attempt is `recorded`. A recorded attempt always has its button, so that it can be settled.

**Leaving a packet page.** A button which opens another place asks like every other way out. Unsaved edits and a kept draft are asked about first, and an unfinished email holds the person, with the sentence the Agent session uses for its own buttons. This is the same for a packet page opened inside the Agent session, also under a saved listing. The applications of the goal whose session is open are on that screen already: the button moves the focus to the heading of Applications and nothing is left. The same heading takes the focus when the button opens another goal.

**An earlier application on the browser form page.** While the ways name an earlier application, a new form cannot be placed. The page then offers no inspection, setup or form, and does not ask for a tab. It says that Kareero will not open a browser form for this job while an application for it is recorded.

**No advice to apply a second time.** While an application of this job is recorded, confirmed or not, no sentence of the browser form page or of its ways advises applying on the site, submitting the filled form by hand or copying the documents into another application. This holds from the moment the ways name it, also when a later read of them fails, or cannot read every record and names none, and when the page's own record is a claimed submission or a refusal which says that the job is recorded. It holds as well while a submission may be running: while a submission was asked for and has no answer, and while the record says that Kareero may still be working in Chrome on the form. This is the same right after a check which accepted the unchanged record, on returning to the page and after a reload. Until the page has read its record it cannot know this, so the vacancy check advises nothing either, also when that read fails. Such a refusal holds for as long as the page is open, also after the browser status was checked again, and the page then offers no new form either. In the states which otherwise say to apply on the site (no form on this system, no supported form, an address which cannot be checked) the page says that Kareero will not open a browser form for this job while an application for it is recorded. A filled form which Kareero will not submit is not to be submitted by hand either: the page says so, whatever the reason of the refusal. The block of the vacancy check keeps what it found and drops its advice.

**A form which cannot be filled in.** When the ways answer that Kareero cannot fill in the application page of this job, and the page's own record would offer an inspection, setup or a form, the page offers none of them. It says that Kareero cannot fill in the application page and what can be done instead. The ways are read again after an inspection.

**Beside the disabled button.** On the browser form page the sentence which disables **Review with Gmail** stands beside that button. A browser form of other saved documents which cannot be opened is said on the page, where it can be read.

A refusal which says that an application is already recorded reads the ways again and names the place where that application is listed, for opening, placement and submission. When the ways could not be read then, and are read later, the sentence follows what was read.

If the ways cannot be read, the packet page of a captured, typed or older job keeps its copies and its way back, says that the ways could not be read and offers to read them again. When they were never read for this page, it also asks the person first to check whether they have applied for this job already. The browser form page and the Panta packet page keep their own buttons, whose reviews check everything themselves, apart from Gmail while an application was named.

## Implementation and verification

1. Reuse the shortlist picker, review and saved-packet entry points. Keep the current Gmail account and mandate APIs. Mount delivery from an exact saved packet and add the Chrome setup entry.
2. Connect passive reads, placement and final authorization to the native reviewed application session contract. Use its durable status for lost responses and process-cold recovery. Use the same native pairing ownership as the installed host.
3. Exercise the normal app with a controlled browser and mail receiver, including changed identity/form, missing answers, explicit placement and approval, one permitted effect, loss of response and restart. Compare attachment digests to the reviewed originals. Exercise pairing, conflict and removal with a synthetic installation. Unit tests cover the renderer and never imply installed or provider acceptance.
4. For refused forms, a test collects the native codes which can reach the form and fails when one has no words. The mounted view is driven through each refusal at review, placement and submission, the single read after it, a later vacancy check and the unsupported system. The host's refusals on Windows are checked with the Windows lint and need a run on Windows before they count as tried.
5. For the ways to apply, native tests build saved packets of a Campaign, Panta, captured, typed and older job and compare each state, the earlier applications of a reviewed send and of an approval, a paired, damaged and missing portal pairing, and that the read leaves every saved file as it was. Opening the posting is tested with a stand-in for the browser. The answer on Windows, where the pairing of Kareero Companion is read through the installed program, needs a run on Windows before it counts as tried.
6. For the packet pages, interface tests drive each page with each answer: no mention of the test portal without one, each offered button, each disabled Gmail reason, each place of an earlier application, a failed read, and the way from a packet page into the Agent session.
