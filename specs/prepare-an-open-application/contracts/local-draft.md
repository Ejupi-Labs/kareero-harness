# Save and revisit a private introduction

## Scope and vocabulary

Use one Linux command, `visit_open_application`, allowed only for the existing main window. Accept a strict object called `request`. Every operation identifies the live saved-goal child by `entry` and its shown company by `evidence`. Both are opaque UUIDs. Match caller and owner natively. Changing a displayed name, applicant, goal, entry, evidence, file list or saved form in the renderer cannot confer authority. Reject extra fields, invalid types, controls, oversize text or invalid UUIDs. A request never carries a filesystem path, destination, policy approval or company identity.

| Operation | Additional input | Authorized result |
| --- | --- | --- |
| prepare | None | A new request handle, expected head and a bounded choice of provided CV identities for these exact instructions, or a specific hold. No stored mutation. |
| save | Request handle, selected offered version, literal introduction | One new confirmed revision for this review, a definite refusal, nothing written or an unresolved outcome. Never replace, retry or synthesize success. |
| check | Exact handle, selected version and frozen introduction | Passive confirmation of the original request and intent, a definitely absent result under intact custody, or unconfirmed. Never save again. |
| history | Optional exclusive earlier revision cursor | At most five original drafts and a continuation when appropriate, or unavailable. Show no other association or private applicant. |

The composer requires an invitation in the current confirmed, unchanged or positively changed observation. Use the same verified employer cue and the exact invitation shown on screen. Check both this-goal and all-goals exclusions under the active applicant before preparing and again at Save. On a stale review, ambiguous identity, unsupported channel, active exclusion, unavailable policy, no suitable documents or changed source or file, explain the reason without showing data from another scope. Hold a missing or unverifiable decision owner. No delivery authority is requested.

Limit the introduction to 4,096 UTF-8 bytes and require substantive text. Allow line breaks, preserve spaces and display literal text. Reject unsafe control and direction overrides. Use existing file-name, identity, digest and evidence bounds. Do not silently drop a candidate because another page is required. Bound response sizes and return an explicit limit if a safe listing or append cannot be completed. Enforce a single original request and frozen intent, including on malformed or delayed replies. No automatic replay. Checking an absent or disputed result cannot turn it into a fresh Save.

## A refused save, and a shortage of file watches

Linux lets each person hold only a limited number of file watches, shared by every program. Review, preparation and saving need them.

A save answers that nothing was written only when the database was never allowed to change its contents during that attempt, and the answer belongs to the request which the review offered. It then answers `not_saved`, or `watch_limit` when the system refused a file watch during the attempt or refuses one immediately afterwards. The same cause replaces `stale`, `policy_unavailable` and `document_changed`. Once the database has been allowed to change its contents, every failure stays `unconfirmed` and only Check settles it. A request which was already submitted, or which no review offered, keeps its former answer. This changes no check: nothing which was refused before is accepted.

Preparation answers `watch_limit` instead of blaming the company source, the employer decision, the documents or the saved evidence when a file watch was refused.

`watch_limit` is answered only while the saved-goal visit is still open. When the refused check has closed the visit, preparation and save answer `watch_limit_closed` instead. It reveals nothing, and it tells the page that no further command of this visit can be answered, so the page must not offer one. The closed visit stays closed.

The watch which the database needs after a save is opened before the first change is allowed. One further watch is held during the write and released just before the saved draft is read back.

After `not_saved`, `watch_limit` or `watch_limit_closed` from a save, no later command can write that request: an offer which no save took is withdrawn, and a taken one stays submitted. The attempt can have ended the watch of the shown company, so a new preparation starts from the company read again. Every check of a new preparation applies.

The page says for `not_saved`: "The draft was not saved. Nothing was changed. Your introduction is still here. Prepare it again to try once more." For `watch_limit` it says: "Kareero cannot keep watch over your files right now, because the programs which are open use up what your computer allows. Nothing was saved or changed. Close some programs, then try again." After a refused save it adds that the introduction is still on the page, keeps the typed words and the chosen version, and moves focus to **Prepare again**. **Prepare again** reads the saved company again, takes the words and the chosen version to the new page and opens the form with both filled in, with focus on **Review draft**. If that version is no longer offered, it asks for one. If the company cannot be read, the words stay, the page says so, offers **Read saved company evidence** as well, and leaving still asks first. While a private note on the page needs a decision, **Prepare again** reads nothing and says that the note comes first. Words which the person discards do not return from a read or a preparation which was still running.

For `watch_limit_closed`, and whenever the visit is closed for any other reason while the introduction of a save which wrote nothing is on the page, everything read from the saved company is removed and no **Prepare again** is offered. The page says: "Kareero can no longer show this company. Your introduction was not saved. Copy it now if you want to keep it. Then open this goal again." After a shortage the last sentence is "Then close some programs and open this goal again." The introduction stays in a read-only field which has the focus with the whole text selected, and leaving asks first. Without an introduction, `watch_limit_closed` says: "Kareero cannot keep watch over your files right now, because the programs which are open use up what your computer allows. Nothing was saved or changed. Close some programs, then open this goal again."

Verified by counting every file watch which a save and a preparation open, refusing them from each one in turn, and comparing the stored bytes, the answer and a later Check; by leaving room for only a few watches, so that they are free again when the answer is made; by a save which has only the held watch free after the first change; by requiring of every refusal that its answer tells whether the visit is still open; and by the renderer tests of each message, of a visit closed during Prepare again, of a held private note, of a failed read and of words discarded while a read or preparation runs.

## Presentation

Announce the selected company and current instructions. The user chooses their own version, writes the introduction, reviews it in full and then acts. Return focus to the relevant control on Back, Check or validation feedback, and only while this detail still owns the interaction. A timeout is unconfirmed. Neither leaving the page nor pressing a held key submits a second request. Once the visit ends, an earlier response cannot open, clear or steal focus from a later one. After restart the history path verifies the stored association and historical source without requiring that today’s source or file is usable.

## Move between my private note and the introduction

When both ordinary actions appear on one saved company, keep the note separate from words intended for this employer. An explicit Prepare action must respect the note’s existing pending-change and discard decisions before asking for documents. A person can stay, save or explicitly discard. Never carry the private reason, an earlier experience or uncommitted note text into an introduction, document choice, draft request, status or history. Collapse a previously opened note when starting a new introduction and cancel any outstanding private read. A late reply cannot reopen it or take focus. The note can still be opened deliberately on the same live verified company. Its pending or unsaved changes also guard the separate draft Save. Losing the original child retires both views.

Verify a deliberate transition in the ordinary renderer with both commands available. Use a distinct private sentence, earlier reason and outward introduction, inspect exact request bodies, recover from a delayed read and keep focus and selection through the decision. Exercise the two command envelopes, Linux main-window permissions, withdrawn original and verified namesake in the enrolled restart case. This integration adds no way to disclose a note or deliver an application.
