# Save and revisit a private introduction

## Scope and vocabulary

Use one Linux command, `visit_open_application`, allowed only for the existing main window. Accept a strict object called `request`. Every operation identifies the live saved-goal child by `entry` and its shown company by `evidence`. Both are opaque UUIDs. Match caller and owner natively. Changing a displayed name, applicant, goal, entry, evidence, file list or saved form in the renderer cannot confer authority. Reject extra fields, invalid types, controls, oversize text or invalid UUIDs. A request never carries a filesystem path, destination, policy approval or company identity.

| Operation | Additional input | Authorized result |
| --- | --- | --- |
| prepare | None | A new request handle, expected head and a bounded choice of provided CV identities for these exact instructions, or a specific hold. No stored mutation. |
| save | Request handle, selected offered version, literal introduction | One new confirmed revision for this review, a definite refusal or an unresolved outcome. Never replace, retry or synthesize success. |
| check | Exact handle, selected version and frozen introduction | Passive confirmation of the original request and intent, a definitely absent result under intact custody, or unconfirmed. Never save again. |
| history | Optional exclusive earlier revision cursor | At most five original drafts and a continuation when appropriate, or unavailable. Show no other association or private applicant. |

The composer requires an invitation in the current confirmed, unchanged or positively changed observation. Use the same verified employer cue and the exact invitation shown on screen. Check both this-goal and all-goals exclusions under the active applicant before preparing and again at Save. On a stale review, ambiguous identity, unsupported channel, active exclusion, unavailable policy, no suitable documents or changed source or file, explain the reason without showing data from another scope. Hold a missing or unverifiable decision owner. No delivery authority is requested.

Limit the introduction to 4,096 UTF-8 bytes and require substantive text. Allow line breaks, preserve spaces and display literal text. Reject unsafe control and direction overrides. Use existing file-name, identity, digest and evidence bounds. Do not silently drop a candidate because another page is required. Bound response sizes and return an explicit limit if a safe listing or append cannot be completed. Enforce a single original request and frozen intent, including on malformed or delayed replies. No automatic replay. Checking an absent or disputed result cannot turn it into a fresh Save.

## Presentation

Announce the selected company and current instructions. The user chooses their own version, writes the introduction, reviews it in full and then acts. Return focus to the relevant control on Back, Check or validation feedback, and only while this detail still owns the interaction. A timeout is unconfirmed. Neither leaving the page nor pressing a held key submits a second request. Once the visit ends, an earlier response cannot open, clear or steal focus from a later one. After restart the history path verifies the stored association and historical source without requiring that today’s source or file is usable.

## Say when nothing was written

Not built yet: see [tasks](../../finish-a-stopped-first-save/tasks.md).

Linux allows a limited number of file watches. Today the watch needed after a save is opened after the first write was allowed, so a shortage can leave a result unconfirmed although nothing changed, and a shortage during Prepare says "Confirm the company’s official source before preparing a draft.", which blames the wrong thing.

- The watch which is needed after the save is opened before the first write is allowed.
- One spare group of watches is held during the save and released just before the receipt is read, which opens its own.
- The save answers `not_saved` when SQLite was never allowed to write. After the first write it stays `unconfirmed`, with **Check saved draft**.
- After a refusal Kareero tries to open one group of watches. If the system refuses, the answer of Prepare or Save is `watch_limit`. This changes only the words.

| Answer | Words |
| --- | --- |
| `not_saved` | "The draft was not saved. Nothing was changed. Your introduction is still here. Prepare it again to try once more." |
| `watch_limit` | "Linux has no free file watches for Kareero right now. Nothing was saved or changed. Close some programs, then try again." |

Both keep an introduction which was already written on the page as selectable text, as every refusal with nothing stored does.

Verify with watches refused at each point before the first write: the page says that the draft was not saved, the store is byte for byte unchanged and the introduction stays readable. A failure immediately after the first write still says unconfirmed, and Check gives the true answer. With exactly the spare watch free, the receipt is read and the draft is reported as saved. Prepare never blames the company's source for a shortage.

## Keep the page open after a shortage

Not built yet: see [tasks](../../finish-a-stopped-first-save/tasks.md).

Today a shortage of file watches can close the saved goal's company page as if something had changed. A shortage is not a change of the person's files. The page stays open when every watch it already holds is quiet: the refused visit shows nothing private, and the next command proves the whole route again. A real change still closes the page.

Verify that after a shortage, with watches free again, the person goes on without opening the goal again, and that a goal file or an applicant record replaced during the shortage still closes the page.

## Move between my private note and the introduction

When both ordinary actions appear on one saved company, keep the note separate from words intended for this employer. An explicit Prepare action must respect the note’s existing pending-change and discard decisions before asking for documents. A person can stay, save or explicitly discard. Never carry the private reason, an earlier experience or uncommitted note text into an introduction, document choice, draft request, status or history. Collapse a previously opened note when starting a new introduction and cancel any outstanding private read. A late reply cannot reopen it or take focus. The note can still be opened deliberately on the same live verified company. Its pending or unsaved changes also guard the separate draft Save. Losing the original child retires both views.

Verify a deliberate transition in the ordinary renderer with both commands available. Use a distinct private sentence, earlier reason and outward introduction, inspect exact request bodies, recover from a delayed read and keep focus and selection through the decision. Exercise the two command envelopes, Linux main-window permissions, withdrawn original and verified namesake in the enrolled restart case. This integration adds no way to disclose a note or deliver an application.
