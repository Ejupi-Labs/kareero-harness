# Check the browser application from a saved packet

Part of [campaign continuity](../spec.md) and [the browser session](../../browser-session-host/spec.md). Covers [the saved receipt task](https://github.com/Ejupi-Labs/kareero-harness/issues/154).

## Person and authority

I reopened my campaign packet after trying to apply. I need to know what the portal last confirmed, which files I selected and whether I can safely choose a channel. I can check the same record or return to my packet. Opening or checking this view never approves another action.

Keep this behavior in Harness. Read the local Companion records already available to this packet. Preserve separate inspection, placement and submission decisions and the verified Gmail path when no attempt prevents it. Leave direct local assessments, independent mail and portal history, native storage, agent grants and the browser extension unchanged.

## Observable requirements

1. **Opening**. While checking a saved campaign packet, block any new disclosure. If the read fails, times out or returns unrelated data, explain that the status could not be checked. Offer Back to packet and Check browser status only. A successful no-attempt read can restore the appropriate channel choices, including Gmail for an unsupported form.
2. **Last reliable evidence**. Keep the last uncertain or confirmed attempt on screen through the next check and after failure. Label it as the last saved status and distinguish it from the check result. Keep the destination when known, exact attempt, selected files and their content identities, and any confirmed provider receipt. An absent destination after archival is not proof of failure. Keep the complete packet file list separate from what was selected for the attempt. Render all values as wrapping, selectable text.
3. **Identity and progression**. Bind to the goal, campaign, assessment, packet version and packet review digest. Treat the browser review digest as a separate identity. Require matching attempt and browser digest on packet and individual readback, or on live review and individual readback. A local request ID alone proves nothing about the portal. Reject missing or switched attempts, changed selected files or provider references, incompatible states and older revisions. Allow the same genuine uncertain submission to become confirmed. Confirmation cannot regress. Only a native stop for the same pre-submission work can end a known pre-submission hold. The one other change which ends an unconfirmed status is the person's correction of their own answer about a stopped form, on an attempt whose record carries that answer. After a stopped form a later attempt of the same packet may follow. Do not unlock an unconfirmed live effect on an unrelated read.
4. **Deliberate retry**. Each Check requests local status at most once through the adapter. Never inspect, attach, place, submit, invoke Gmail or acquire permission from a read. Prevent a second concurrent check. Preserve a failed check as a barrier to all effect controls including retained handlers, even if a cached review was actionable. Explicit successful placement still leads to a separate deliberate submission. A disposed view or late reply cannot affect a new selection.
5. **Refused placement**. The browser side can refuse a placement before recording any attempt, for example when the tab was closed. Keep the channel choice closed while the form session is current. Once the session has expired, the placement request has returned, and a status read started after expiry reports no attempt, drop the live review and resolve the packet again so the person can choose a channel. Stay closed while the request is outstanding, when the read reports an attempt, and when the answer cannot be read or validated.
6. **Status and navigation**. Group the current result with Check and the last receipt with its proof. Keep Back available during reads. Use one announcement per status transition, no synthetic success or repeated receipt announcement. Keep keyboard focus on Check during recheck and respect a move elsewhere. Preserve selection within retained evidence when only feedback changes. Make the receipt, status and visible focus readable at regular and compact widths, doubled text and both themes.

## A filled form on the packet page

A form which Kareero filled in, or may have filled in, and did not submit keeps its job reserved. The page of its saved documents says so and offers the next step. The words for a filled form never say that nothing was sent, because the person may have submitted the form in Chrome themselves. They say what Kareero itself did.

| What the record says | What the page offers |
|---|---|
| `placement_uncertain` | Stop this form |
| `placed`, while this window still holds the reviewed summary of this attempt and its session lives | Approve and submit once, and Stop this form |
| `placed` otherwise, or `approved` | Stop this form |
| `stopped` or `placement_stopped` | A new form as for a packet without an attempt, and Gmail |
| `uncertain`, claimed by Kareero | Check browser status only. Never Stop |
| `uncertain`, with the person's answer | The answer and its date, and Change my answer. No other way to apply |
| `confirmed` | The receipt |

7. **Submit after a check or on return.** Submit is offered only while this window holds the reviewed summary of exactly this attempt and digest, the record just read says `placed`, no submission was requested from this window for it, and the browser host answers that it holds this session and runs no command. It uses the revision just read. After a reload of the window or an ended session there is no Submit. A submission whose reply was lost, or which was refused before anything was saved, leaves the record as it was: the next check accepts that unchanged record and offers Stop, never a second Submit.
8. **The end of the session.** Every step which needs the live session says when the connection to Chrome ends. When that time passes, Submit leaves the page. Fields and typed entries stay. The page waits for a placement or a submission until the session ends, and five seconds more. Once it has ended, the sentence about a filled form no longer asks for an approval: it says that Kareero did not submit the form and can no longer submit it.
9. **While the browser works.** While a command may still be running for a filled form, the page says that Kareero may still be working in Chrome, offers only the check and does not say that the form was not submitted. The heading of the last saved status does not say it either.
10. **Stop with the question.** Stop this form asks: "The form in Chrome may still hold your information. Did you submit it there yourself?" The answers are **No, I did not submit it**, **Yes, I submitted it** and **I am not sure**, and **Do not stop the form** leaves everything as it is. Asking changes nothing. Before **No** is saved, the page asks once more in one sentence: if the form was submitted, a new application would reach the employer twice. **No, I did not submit it** then saves the answer, and it stands. Change my answer asks the same question. Focus goes to the question, and after an answer to the result. What the page says became of the answer stays when the ways to apply are read afterwards.
11. **After No.** The page says that the form is stopped and that the job is no longer reserved for it, and offers what the packet now allows: a new form and Gmail. A check after an answer whose reply was lost, or which was saved after the page was left, offers the same new form at once. The page says nothing about what an automatic approval does later with the job: an approval may meet the posting again, for example through a later search or a later check of the vacancy, and then it may send for it. Typed entries are offered to the new form.
12. **After Yes or I am not sure.** The page shows "You reported on *date* that …" and that Kareero has no confirmation from the employer's site. It offers no new form, no Gmail and no advice to apply another way.
13. **An answer which cannot be read** is said to be unreadable. The record keeps its state and no correction is offered. While the job stays reserved, also for a record which reads stopped, the page says so, tells the person to look at the employer's site and offers no new form and no Gmail. It never says of such a record that the job is no longer reserved. Until the ways to apply have answered, and while they cannot be read, the page does not know whether the job is reserved: it offers no new form and no Gmail for such a record, and says why.

A refusal which says that an application is already recorded names the other application, not the form which is on screen.
14. **A stop which did not happen.** Kareero still at work in Chrome, or a record which changed meanwhile, is answered with a sentence which says that the answer was not saved, and the record is read again. Any other failure is said to be unconfirmed and offers the check only.

A job whose form was stopped with No is ready for a new form again in the [ways to apply](application-delivery-desktop.md): a stopped form is no longer answered as `attempt_recorded`.

## What the saved record answers

The status of an attempt and the context of a saved packet add the person's last answer about a stopped filled form, with its time, when there is one. A report which cannot be read is answered as unreadable, never as absent. An attempt which reads `uncertain` with such a report was not claimed by Kareero. Stopping a filled form and the read of the live session are specified with [the delivery](companion-application-delivery.md). Reading any of these changes nothing.

## Implementation plan

Use the existing application delivery view, its native adapter and scoped presentation styles. Validate the existing read-only packet and attempt responses before projecting status. Keep the last validated receipt and the read outcome separately in view memory. Compare identity and progression across the two reads and across deliberate checks. Map only valid retained state into the displayed evidence. Keep both receipts and errors free of raw transport details. Maintain stable status, navigation and receipt elements during reads. Admit email only from current evidence, and recheck authority on invocation.

No disk format change or persistence of UI state. Reopen through the existing native lookup. The stop and the lookup of the live session are the commands of [the delivery](companion-application-delivery.md). Reuse campaign styles and source conventions. Keep this change independent of Applications history and the controlled email sender.

## Ordered tasks and verification

- [ ] Map the packet and attempt responses to the existing native state transitions. Cover requirement 3 with distinct packet and browser digests, same-title packets, missing or malformed proof, later confirmation, pre-submission stop, changed files, stale revision, changed receipt and regression.
- [ ] Exercise requirements 1, 2 and 4 through the mounted view and adapter. Use initial failure, retry, pending or failed refresh after placement and after confirmed or uncertain submission, recovery for that attempt, cold return, double activation, delayed resolution and disposal. Count commands and all email and external effects. Include valid no-form Gmail and deliberate two-step approval as positive controls.
- [ ] Exercise requirement 5 through the adapter and the mounted view: refusal, expiry and recovery; a check before expiry; an outstanding request; an attempt recorded late; an unreadable answer.
- [ ] Exercise requirements 7 to 14 through the mounted view and the adapter: place, check and submit with one native submission, also after leaving and returning and with a reply after 60 seconds; the end of the session; a reload; each answer of the question, its correction, an unreadable answer, a busy browser and a refused stop.
- [ ] Verify requirement 6 with real keyboard movement, text selection, long values, tab order, accessibility feedback and visible focus. Compare original and changed running views with inert peers at 960 × 700 light and 600 × 480 dark with doubled text. Exercise the installed cold read against synthetic saved data and confirm no writes or submissions. Record mounted, visual, installed and spoken evidence separately.
- [ ] Verify the production build, repository checks, applicable analysis and exact-candidate code and UX reviews. Keep integration and release acceptance open until supported by evidence.

## Review checklist

- [x] Each user-visible outcome has a positive path, a refusal boundary and a repeatable check.
- [x] Native authority, explicit approval and the no-attempt fallback remain distinct.
- [x] Opening or checking cannot initiate another application. No real employer or mailbox is required for verification.
- [x] Known failures and true unknowns stay distinguishable throughout recovery.
